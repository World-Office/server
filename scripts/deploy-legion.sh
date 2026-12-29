#!/usr/bin/env bash
# deploy-legion.sh — deploy the current tree to legion production.
#
# Runs on legion (the self-hosted runner) because production is VPN-only.
# Stages all six wasm editors (word, sheet, slide, diagram, pdf, word-dom) from
# THIS tree, builds the docserver image from the staged UI, wires the compose
# docserver service (AI env, dataprovider URL, the word-dom editor-ui mount),
# upgrades OpenCloud to the pinned rolling version, flips ~/editor-ui-latest to
# the new bundle and brings the compose stack up. Verifies the live endpoints,
# then — since X30 — asserts that the DEPLOYED bundle equals the STAGED tree.
#
# ══ THE SAFE PATH — read before running anything ════════════════════════════
#
# 1. --dry-run — the rehearsal. Resolves the whole plan (staged-app set,
#    image-build decision, compose wiring deltas, the flip target, the AI-key
#    resolution) and verifies the staged tree, with ZERO production mutation:
#    containers are not touched, the compose file is not written, the
#    editor-ui symlink is not flipped, and nothing outside /tmp is written.
#    Add --stage to ALSO run the real (minutes-long) wasm staging and the
#    docserver image build — still with zero production mutation.
#
# 2. --apply — the ONLY flag that lets this script touch production. Without
#    it (and without --dry-run) the script REFUSES and exits 2. There is no
#    prompt on purpose: a campaign and CI run non-interactively, so the gate
#    is an explicit flag on the command line, not a keystroke. --dry-run and
#    --apply are mutually exclusive; every other argument is refused.
#    NOTE: .github/workflows/deploy-legion.yml (automated deploys) must pass
#    --apply explicitly; until it does, an automated trigger refuses here —
#    that refusal is the intended gate, not a regression.
#
# 3. POST-DEPLOY VERIFICATION — "deployed" means deployed, not "the container
#    restarted". A real run asserts the deployed bundle against the staged
#    tree twice: cheaply while the stack comes up (every live
#    /<app>/build-info.json must byte-equal the staged file — sha AND builtAt),
#    then authoritatively (EVERY staged file — wasm, js, css, html, fonts;
#    dotfiles excepted: build tooling, not the served surface — is fetched
#    from the live server and byte-compared). Any MISMATCH fails the deploy
#    loudly and non-zero, naming the file and both hashes.
#
# Usage:
#   scripts/deploy-legion.sh --dry-run           # plan + staged verification, mutates nothing
#   scripts/deploy-legion.sh --dry-run --stage   # + real staging/image build, still no prod mutation
#   scripts/deploy-legion.sh --apply             # the real deploy (needs the explicit flag)
#   OPENCLOUD_VERSION=9.2.0 scripts/deploy-legion.sh --apply
#
# The way back: scripts/rollback-legion.sh. A UI-only deploy is a symlink flip
# plus a docserver restart (step 3), so the rollback is the same two
# primitives in reverse: flip ~/editor-ui-latest to the PREVIOUS staged
# bundle, restart the docserver, verify the live build-info.json reports the
# old sha for every staged editor. This script appends each deployed sha to
# the flip history (step 1) so the rollback resolves "previous" exactly —
# the bundle dirs' mtimes order builds (cp -a preserves them), not deploys.
# Run its --dry-run first; it refuses when no previous bundle is on record.
#
# AI gateway wiring: the docserver's POST /ai/generate calls the litellm
# gateway (AI_BASE_URL, default http://192.168.42.20:4000/v1) and forwards
# AI_API_KEY as the bearer. The key never lives in this repo or in the compose
# file: it is resolved from the environment or from the ansible-managed secret
# file on legion (~/secrets/ai-api-key, 0600), then handed to docker compose
# as an interpolation variable for the docserver service.
#
# PRODUCTION RULE (2026-12-29): a campaign never touches production containers
# as a side effect of a code task. This script ships with its --dry-run and
# the rollback path FIRST; running --apply against production is the owner's
# explicit, separate step — never an automated side effect.
set -euo pipefail

usage() {
  cat <<'USAGE'
deploy-legion.sh — deploy the current tree to legion production.

Modes (exactly one):
  --dry-run       plan + staged-tree verification with NO production mutation:
                  containers untouched, compose file untouched, symlink
                  untouched, nothing written outside /tmp.
                  Add --stage to also run the real (minutes-long) wasm staging
                  and the docserver image build — still no prod mutation.
  --apply         the real deploy: stages, flips ~/editor-ui-latest, wires the
                  compose file, brings the stack up, then verifies
                  live-vs-staged (build-info sha+builtAt byte-equality, then a
                  per-file hash comparison). REFUSED without this flag —
                  there is no prompt.

Options:
  --stage         dry-run only: include staging + image build
  -h, --help      this text

Environment:
  OPENCLOUD_VERSION   OpenCloud rolling tag (default 9.2.0)
  PUBLIC_URL          docserver base URL for the live verification
  CLOUD_URL           opencloud base URL for the app-registry check
  WO_EDITOR_UI_ROOT   host root for the editor-ui bundles (default /home/weiss)
  WO_COMPOSE_DIR      compose dir (default /home/weiss/opencloud-compose)
USAGE
}

# ── 0. Mode gate — parse the flags BEFORE any side effect ──────────────────
REPO="$(git rev-parse --show-toplevel)"
SHA="$(git rev-parse --short HEAD)"

APPLY=0
DRY_RUN=0
STAGE_TOO=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --dry-run) DRY_RUN=1 ;;
    --apply)   APPLY=1 ;;
    --stage)   STAGE_TOO=1 ;;
    -h|--help) usage; exit 0 ;;
    *)
      echo "deploy: unknown argument '$1' — a run needs --dry-run or --apply" >&2
      usage >&2
      exit 2
      ;;
  esac
  shift
done
if [ "$DRY_RUN" = "1" ] && [ "$APPLY" = "1" ]; then
  echo "deploy: --dry-run and --apply are mutually exclusive" >&2
  exit 2
fi
if [ "$APPLY" = "0" ] && [ "$DRY_RUN" = "0" ]; then
  echo "deploy: refusing — a bare run is how production gets touched by accident." >&2
  echo "        pass --dry-run for the side-effect-free rehearsal," >&2
  echo "        or --apply for the real deploy (non-interactive, no prompt)." >&2
  exit 2
fi
if [ "$APPLY" = "1" ] && [ "$STAGE_TOO" = "1" ]; then
  echo "deploy: note — --stage is a --dry-run flag; a real run always stages" >&2
  STAGE_TOO=0
fi

# Host paths. Aligned with scripts/rollback-legion.sh: the compose file
# bind-mounts /home/weiss/editor-ui-latest/... LITERALLY, so the flip and the
# host state files must land on /home/weiss even when HOME differs (a runner
# shell, a service account, a worktree sandbox). Override for testing.
ROOT="${WO_EDITOR_UI_ROOT:-/home/weiss}"
HISTORY="${WO_EDITOR_UI_HISTORY:-$ROOT/.editor-ui-history}"
COMPOSE_DIR="${WO_COMPOSE_DIR:-/home/weiss/opencloud-compose}"
COMPOSE="$COMPOSE_DIR/docker-compose.yml"
OPENCLOUD_VERSION="${OPENCLOUD_VERSION:-9.2.0}"
# Verify the deployed containers from legion itself (the public host may be
# unreachable from the runner).
PUBLIC_URL="${PUBLIC_URL:-http://192.168.42.42:8082}"
CLOUD_URL="${CLOUD_URL:-http://192.168.42.42:9200}"

export PATH="$HOME/.cargo/bin:$PATH"

STAGE="/tmp/editor-ui-$SHA"
NEW="$ROOT/editor-ui-$SHA"
DS_SRC_MARKER="${WO_DOCSERVER_SRC_SHA:-$ROOT/.wo-docserver-src-sha}"

# ── AI gateway env (docserver /ai/generate) — read-only in every mode ───────
# Resolution order: AI_API_KEY env → ansible-managed secret file → legacy
# LITELLM_API_KEY env → empty (docserver then calls the gateway anonymously,
# exactly as before this wiring existed). The secret file is provisioned by
# ansible from the vault; this script only reads it, never writes keys.
AI_SECRET_FILE="${AI_SECRET_FILE:-$HOME/secrets/ai-api-key}"
AI_API_KEY="${AI_API_KEY:-}"
if [ -z "$AI_API_KEY" ] && [ -r "$AI_SECRET_FILE" ]; then
  AI_API_KEY="$(tr -d '\r\n' < "$AI_SECRET_FILE")"
fi
if [ -z "$AI_API_KEY" ] && [ -n "${LITELLM_API_KEY:-}" ]; then
  AI_API_KEY="$LITELLM_API_KEY"
fi
# AI_BASE_URL defaults to the docserver's built-in VPS gateway; a
# companion ansible-managed file can override it the same way.
AI_BASE_URL="${AI_BASE_URL:-}"
if [ -z "$AI_BASE_URL" ] && [ -r "$AI_SECRET_FILE.base_url" ]; then
  AI_BASE_URL="$(tr -d '\r\n' < "$AI_SECRET_FILE.base_url")"
fi
export AI_API_KEY AI_BASE_URL
if [ -n "$AI_API_KEY" ]; then
  echo "ai gateway: AI_API_KEY resolved (${#AI_API_KEY} chars), base ${AI_BASE_URL:-<docserver default>}"
else
  echo "ai gateway: no key yet (env/ansible-managed $AI_SECRET_FILE unset) — /ai/generate stays anonymous" >&2
fi

# The checked app set is DERIVED from what make-editor-ui.sh stages, not hardcoded: a
# hardcoded list is how /word-dom/ sat at 404 while "wired in" -- add a seventh editor and a
# hardcoded loop simply never looks at it. Parse the staging pairs out of the script itself,
# so staging and verification cannot drift apart. Both modes need it: the dry-run reports it,
# the real run (and its post-deploy verification) is driven by it.
STAGED_APPS="$(sed -n '/^for pair in/,/do$/p' "$REPO/tests/parity/make-editor-ui.sh" 2>/dev/null \
  | grep -oE '"[a-z0-9-]+ [a-z0-9-]+"' | tr -d '"' | awk '{print $2}' | tr '\n' ' ')"
# A parse that yields nothing must FAIL LOUDLY, not fall back silently. The whole point of deriving the
# set is that verification cannot drift from staging; a quiet fallback to five hardcoded names would
# recreate exactly the hole that let /word-dom/ sit at 404 (a renamed staging loop -> the check silently
# stops looking at the sixth app). The old `|| STAGED_APPS="word sheet slide diagram pdf"` was worse than
# no check: it looks green while verifying less.
if [ -z "$STAGED_APPS" ]; then
  echo "deploy: could not derive the staged app set from tests/parity/make-editor-ui.sh" >&2
  echo "        (the 'for pair in' loop moved or changed shape?). Refusing to verify a guessed" >&2
  echo "        set -- fix the parse rather than letting the deploy check nothing." >&2
  exit 1
fi

# ── verification helpers ────────────────────────────────────────────────────
# bundle_files <bundle> — every file a browser can load under <bundle>, one
# relative path per line, sorted. Dotfiles are skipped: .trunk-lock is trunk's
# build lock, not the served surface (and a server may 404 dotfiles anyway).
bundle_files() {
  (cd "$1" && find . -type f ! -name '.*' -printf '%P\n' | LC_ALL=C sort)
}

# built_at <build-info.json> — the bundle's build date, via /usr/bin/python3.
built_at() {
  /usr/bin/python3 -c 'import json,sys;print(json.load(open(sys.argv[1])).get("builtAt",""))' "$1" 2>/dev/null || true
}

# verify_staged_tree <bundle> — the STAGED half of the deploy assertion: every
# staged app present, every build-info.json reporting THIS sha and a builtAt
# date, every staged file hashable. No live calls — this is what --dry-run
# runs, and what a real run asserts BEFORE anything points at the bundle.
verify_staged_tree() {
  local bundle="$1" app rel info bad=0 n=0
  # shellcheck disable=SC2086  # intentional word-splitting of the app list
  for app in $STAGED_APPS; do
    info="$bundle/$app/build-info.json"
    if [ ! -r "$info" ]; then
      echo "staged tree: /$app/build-info.json missing under $bundle" >&2
      bad=1
      continue
    fi
    grep -q "\"sha\":\"$SHA\"" "$info" || {
      echo "staged tree: /$app/build-info.json does not report sha $SHA: $(tr -d '\n' < "$info")" >&2
      bad=1
    }
    grep -q '"builtAt":"' "$info" || {
      echo "staged tree: /$app/build-info.json has no builtAt" >&2
      bad=1
    }
    n=0
    while IFS= read -r rel; do
      if sha256sum "$bundle/$rel" >/dev/null 2>&1; then
        n=$((n + 1))
      else
        echo "staged tree: cannot hash $rel" >&2
        bad=1
      fi
    done < <(bundle_files "$bundle" | grep -- "^$app/")
    if [ "$n" -eq 0 ]; then
      echo "staged tree: /$app has no files to serve" >&2
      bad=1
    fi
    reported="$(/usr/bin/python3 -c 'import json,sys;print(json.load(open(sys.argv[1])).get("sha",""))' "$info" 2>/dev/null || true)"
    echo "staged /$app: reported sha ${reported:-<missing>}, builtAt $(built_at "$info"), $n files hashable"
  done
  return "$bad"
}

# verify_live_matches <bundle> <base_url> — the AUTHORITATIVE post-deploy
# assertion that "deployed" means the staged tree: every staged file (hidden
# files excepted, see bundle_files) is fetched from the live server and
# byte-compared; build-info.json is in that set, so sha AND builtAt are both
# asserted. Binary bytes go through a temp file — command substitution would
# corrupt NULs and hash a lie. Prints a MISMATCH line per difference and
# fails non-zero if anything differs or is unreachable.
verify_live_matches() {
  local bundle="$1" base="$2" app rel tmp bad=0 n=0 n_app=0
  tmp="$(mktemp /tmp/x30-live.XXXXXX)"
  # shellcheck disable=SC2086  # intentional word-splitting of the app list
  for app in $STAGED_APPS; do
    n_app=0
    while IFS= read -r rel; do
      if curl -fsS --max-time 20 -o "$tmp" "$base/$rel" 2>/dev/null && cmp -s "$bundle/$rel" "$tmp"; then
        n=$((n + 1))
        n_app=$((n_app + 1))
      else
        if [ -s "$tmp" ] && curl -fsS --max-time 20 -o /dev/null "$base/$rel" 2>/dev/null; then
          echo "MISMATCH: /$rel — live $(sha256sum "$tmp" | awk '{print $1}')" \
               "!= staged $(sha256sum "$bundle/$rel" | awk '{print $1}')" >&2
        else
          echo "MISMATCH: /$rel unreachable at $base" >&2
        fi
        bad=1
      fi
    done < <(bundle_files "$bundle" | grep -- "^$app/")
    if [ "$n_app" -eq 0 ]; then
      echo "MISMATCH: /$app — nothing staged under $bundle to compare against" >&2
      bad=1
      continue
    fi
    echo "live /$app: $n_app files byte-equal to the staged tree" \
         "(build-info: $(tr -d '\n' < "$bundle/$app/build-info.json" 2>/dev/null || echo '?'))"
  done
  rm -f "$tmp"
  if [ "$bad" = "0" ]; then
    echo "live-vs-staged: $n files, all byte-equal — deployed IS the staged tree (sha $SHA)"
  fi
  return "$bad"
}

# decide_image_build — the SERVER-changed rule, as a function so the dry-run
# reports the SAME decision the real run would make, evaluated read-only
# (image inspect + git diff; no build, no marker write). Prints the reason on
# stderr and the decision (1/0) on stdout.
decide_image_build() {
  if [ "${UI_DEPLOY_FORCE_IMAGE:-0}" = "1" ]; then
    echo "image build: forced (UI_DEPLOY_FORCE_IMAGE=1)" >&2
    echo 1
    return 0
  fi
  if ! docker image inspect worldoffice/documentserver:latest >/dev/null 2>&1; then
    echo "image build: none present on this host" >&2
    echo 1
    return 0
  fi
  local prev
  prev="$(cat "$DS_SRC_MARKER" 2>/dev/null || true)"
  if [ -n "$prev" ] && [ "$prev" != "$SHA" ]; then
    if git diff --quiet "$prev" "$SHA" -- \
        core/crates/wo-docserver services core-enterprise services-enterprise \
        Cargo.toml Cargo.lock assets 2>/dev/null; then
      echo "image build: server-side paths unchanged since $prev — skip" >&2
      echo "             (the UI is volume-mounted; a docserver restart re-reads the mounts)" >&2
      echo 0
    else
      echo "image build: server-side paths changed since $prev" >&2
      echo 1
    fi
  elif [ -z "$prev" ]; then
    # No record (an image built by hand, or the first deploy under this rule): build once.
    echo "image build: no recorded source sha — building once to establish the baseline" >&2
    echo 1
  else
    echo "image build: this sha is the recorded build ($prev) — skip" >&2
    echo 0
  fi
}

# build_docserver_image <bundle-src> — the real build. Writes frontend-dist in
# the repo (removed after), tags worldoffice/documentserver:latest. The src-sha
# marker is written ONLY by a real run (--apply): recording it from a rehearsal
# would make the next real run believe this image matches that tree.
build_docserver_image() {
  local src="$1" record="${2:-0}"
  cd "$REPO"   # frontend-dist and the Dockerfile path are repo-relative
  rm -rf frontend-dist
  mkdir -p frontend-dist
  cp -a "$src/." frontend-dist/
  docker build -t worldoffice/documentserver:latest \
    -f core/crates/wo-docserver/Dockerfile . >/tmp/docserver-build.log 2>&1
  rm -rf frontend-dist
  if [ "$record" = "1" ]; then
    echo "$SHA" > "$DS_SRC_MARKER"
  fi
}

# ══ DRY RUN — plan + staged verification, zero production mutation ══════════
if [ "$DRY_RUN" = "1" ]; then
  mode_label="--dry-run"
  if [ "$STAGE_TOO" = "1" ]; then mode_label="$mode_label --stage"; fi
  echo "== deploy --dry-run: plan for $SHA =="
  echo "mode: $mode_label — containers untouched, compose file untouched,"
  echo "      editor-ui symlink untouched, nothing outside /tmp written."

  if [ "$STAGE_TOO" = "1" ]; then
    echo "staging: running make-editor-ui.sh for:$STAGED_APPS (real trunk builds, /tmp only)"
    if bash "$REPO/tests/parity/make-editor-ui.sh" "$SHA" >/tmp/editor-ui-stage.log 2>&1; then
      echo "staging: OK (/tmp/editor-ui-$SHA)"
    else
      echo "staging FAILED — last 20 lines of /tmp/editor-ui-stage.log:" >&2
      tail -n 20 /tmp/editor-ui-stage.log >&2 || true
      exit 1
    fi
  else
    echo "staging: would run make-editor-ui.sh for:$STAGED_APPS into /tmp/editor-ui-$SHA"
    echo "         (not run here — add --stage; it is minutes of trunk builds)"
  fi

  # The flip the real run would make (read-only here).
  cur_link="$(readlink "$ROOT/editor-ui-latest" 2>/dev/null || echo '<none>')"
  echo "flip: $ROOT/editor-ui-latest currently -> $cur_link; --apply would point it at editor-ui-$SHA"
  if [ -e "$NEW" ]; then
    echo "flip: $NEW already exists — a real run reuses it, never writes through the link"
  fi

  # Same image-build rule as the real run, evaluated read-only.
  SERVER_CHANGED="$(decide_image_build)"
  if [ "$STAGE_TOO" = "1" ] && [ "$SERVER_CHANGED" = "1" ]; then
    echo "image build: running (rehearsal; the src-sha marker stays untouched)"
    if ! build_docserver_image "$STAGE" 0; then
      echo "image build FAILED — last 20 lines of /tmp/docserver-build.log:" >&2
      tail -n 20 /tmp/docserver-build.log >&2 || true
      exit 1
    fi
  elif [ "$STAGE_TOO" = "1" ]; then
    echo "image build: skipped by the SERVER-changed rule (see above)"
  fi

  # Compose wiring deltas — detected by the same greps the real run edits with.
  if [ ! -r "$COMPOSE" ]; then
    echo "compose: $COMPOSE not readable here — --apply needs it (is this host legion?)"
  else
    compose_deltas=""
    grep -q 'AI_API_KEY:' "$COMPOSE" || compose_deltas="$compose_deltas ai-env"
    grep -q 'STORAGE_USERS_DATA_SERVER_URL:' "$COMPOSE" || compose_deltas="$compose_deltas dataprovider-url"
    grep -q 'editor-ui-latest/word-dom:/app/editor-ui/word-dom:ro' "$COMPOSE" || compose_deltas="$compose_deltas word-dom-mount"
    grep -q "opencloud-rolling:$OPENCLOUD_VERSION" "$COMPOSE" || compose_deltas="$compose_deltas version-pin:$OPENCLOUD_VERSION"
    if [ -n "$compose_deltas" ]; then
      echo "compose: would wire:$compose_deltas (idempotent greps, backup taken first — only with --apply)"
    else
      echo "compose: ai-env, dataprovider-url, word-dom-mount and version-pin all present — nothing to edit"
    fi
  fi

  # The staged half of the post-deploy assertion, when a staged tree exists.
  staged_bundle=""
  if [ -d "$NEW" ]; then
    staged_bundle="$NEW"
  elif [ -d "$STAGE" ]; then
    staged_bundle="$STAGE"
  fi
  if [ -n "$staged_bundle" ]; then
    echo "verify: staged tree at $staged_bundle (no live calls in a dry-run)"
    if ! verify_staged_tree "$staged_bundle"; then
      echo "dry-run: staged-tree verification FAILED (see above)" >&2
      exit 1
    fi
  else
    echo "verify: no staged tree for $SHA yet (/tmp/editor-ui-$SHA or $NEW missing) —"
    echo "        a real run stages it first; add --stage to rehearsal the staging + this check"
  fi

  echo "dry-run complete: no container was touched, no compose edit, no flip."
  exit 0
fi

# ══ REAL RUN (--apply) — everything below touches production ════════════════

# ── 1. Stage the six wasm editors fresh from the tree, verify, then flip ────
bash "$REPO/tests/parity/make-editor-ui.sh" "$SHA" >/tmp/editor-ui-stage.log 2>&1
if [ ! -e "$NEW" ]; then
  cp -a "$STAGE" "$NEW"          # new release dir; never write through a symlink
fi
# Pre-flight: the staged half of the assertion, BEFORE anything points at the
# bundle. A half-staged tree must never become the served one (2026-12-05).
if ! verify_staged_tree "$NEW"; then
  echo "deploy: staged tree failed verification — refusing to flip production to it" >&2
  exit 1
fi
ln -sfn "editor-ui-$SHA" "$ROOT/editor-ui-latest"

# Deploy history for the rollback path (scripts/rollback-legion.sh): a flip
# log, one sha per line, this deploy appended on top. The rollback reads it
# bottom-up to find the bundle that was serving before the current one; a
# missing or stale entry makes the rollback REFUSE and ask for --to rather
# than guess. Idempotent: re-running the same deploy does not duplicate.
if [ "$(tail -n 1 "$HISTORY" 2>/dev/null)" != "$SHA" ]; then
  echo "$SHA" >> "$HISTORY"
fi

# ── 2. Build the docserver image ONLY when the SERVER changed ───────────────
# Measured 2026-12-12: the compose file bind-mounts ~/editor-ui-latest/{word,sheet,slide,
# diagram,pdf,word-dom} over /app/editor-ui, so the image's own COPY frontend-dist layer is SHADOWED
# on every deploy (verified: the image layer carries the files, the running container serves
# the mounts). Rebuilding the image for a UI-only change therefore re-bakes ~15 MB nothing
# reads. Two paths, one rule — the image is rebuilt when the SERVER can change:
#   * the docserver crate / workspace manifests / its assets changed, or
#   * no image exists yet (first deploy on this host), or
#   * UI_DEPLOY_FORCE_IMAGE=1 (the manual escape hatch).
# A UI-only deploy just re-points the symlink and restarts the docserver: seconds, not minutes.
# .github/workflows/build-docserver-image.yml still bakes the UI into an image on demand, so
# the mount-less deployment path keeps working — this only stops the AUTOMATED deploy from
# paying for it every time.
cd "$REPO"
SERVER_CHANGED="$(decide_image_build)"
if [ "$SERVER_CHANGED" = "1" ]; then
  echo "image build: running (server can have changed)"
  build_docserver_image "$NEW" 1
else
  echo "image build: SKIPPED — the UI is volume-mounted; a docserver restart re-reads the mounts"
fi
echo "docserver image: $(docker images worldoffice/documentserver --format '{{.ID}} {{.CreatedSince}}')"

# ── 2b. Wire the AI env into the compose docserver service ──────────────────
# The compose file gets interpolation placeholders ("${AI_API_KEY:-}") only —
# docker compose substitutes the resolved values from the environment above at
# `up` time, so no secret is ever written into the compose file. Idempotent.
if ! grep -q 'AI_API_KEY:' "$COMPOSE"; then
  cp -a "$COMPOSE" "$COMPOSE.bak-ai-$SHA-$(date +%Y%m%d%H%M%S)"
  /usr/bin/python3 - "$COMPOSE" <<'PY'
import re, sys
path = sys.argv[1]
lines = open(path).read().splitlines(True)
out, in_docserver, inserted = [], False, False
for line in lines:
    out.append(line)
    if re.match(r"^  docserver:\s*$", line):
        in_docserver = True
    elif re.match(r"^  \S", line):
        in_docserver = False
    elif in_docserver and not inserted and re.match(r"^(\s+)environment:\s*$", line):
        ind = line[: -len(line.lstrip())]
        out.append(ind + "  # AI gateway — values are interpolated by docker compose from\n")
        out.append(ind + "  # scripts/deploy-legion.sh; the key itself never lands in this file.\n")
        out.append(ind + '  AI_API_KEY: "${AI_API_KEY:-}"\n')
        out.append(ind + '  AI_BASE_URL: "${AI_BASE_URL:-}"\n')
        inserted = True
if not inserted:
    sys.exit("docserver environment block not found in compose")
open(path, "w").write("".join(out))
PY
fi

# ── 2c. Wire the WOPI dataprovider URL into the compose opencloud service ───
# The collaboration container dials the dataprovider URL the storage registry
# advertises. The default (http://localhost:9158) is loopback INSIDE the
# opencloud container — cross-container GetFile/PutFile dial nothing and the
# WOPI contents read/write seam 500s (ocis-e2e check editor-save / editor-load).
# Bind the dataprovider on all interfaces and advertise the compose-net name.
# Idempotent, same pattern as 2b.
if ! grep -q 'STORAGE_USERS_DATA_SERVER_URL:' "$COMPOSE"; then
  cp -a "$COMPOSE" "$COMPOSE.bak-dataprovider-$SHA-$(date +%Y%m%d%H%M%S)"
  /usr/bin/python3 - "$COMPOSE" <<'PY'
import sys
path = sys.argv[1]
text = open(path).read()
anchor = "      NATS_NATS_HOST: 0.0.0.0\n"
if anchor not in text:
    sys.exit("opencloud environment anchor (NATS_NATS_HOST) not found in compose")
add = anchor + (
    "      # WOPI GetFile/PutFile: the collaboration container dials the dataprovider\n"
    "      # URL the storage registry advertises (see scripts/deploy-legion.sh 2c).\n"
    "      STORAGE_USERS_HTTP_ADDR: \"0.0.0.0:9158\"\n"
    "      STORAGE_USERS_DATA_SERVER_URL: \"http://opencloud:9158/data\"\n"
)
open(path, "w").write(text.replace(anchor, add, 1))
PY
fi

# ── 2d. Wire the word-dom editor-ui mount into the compose docserver service ─
# word-dom is the sixth editor: step 1 stages ~/editor-ui-<sha>/word-dom and wo-docserver
# registers the /word-dom/ routes, but a route without a mount serves nothing -- on
# 2026-12-14 https://editor.cloud.graphwiz.ai/word-dom/ 404'd while the bundle sat staged,
# because the compose listed the five original mounts only. The five were written by hand;
# this one is wired like 2b/2c: idempotent, backed up first, same shape as its siblings.
# A NEW bind-mount is a compose CONFIG change, not a UI-only flip: step 3's `up -d` then
# gives the docserver a fresh container, because a `restart` keeps the mount set the
# container was created with and would go on serving the old five.
WORD_DOM_MOUNT_ADDED=0
if ! grep -q 'editor-ui-latest/word-dom:/app/editor-ui/word-dom:ro' "$COMPOSE"; then
  cp -a "$COMPOSE" "$COMPOSE.bak-word-dom-$SHA-$(date +%Y%m%d%H%M%S)"
  /usr/bin/python3 - "$COMPOSE" <<'PY'
import sys
path = sys.argv[1]
text = open(path).read()
anchor = "      - /home/weiss/editor-ui-latest/pdf:/app/editor-ui/pdf:ro\n"
if text.count(anchor) != 1:
    sys.exit("docserver pdf editor-ui mount anchor not found (or ambiguous) in compose")
add = anchor + "      - /home/weiss/editor-ui-latest/word-dom:/app/editor-ui/word-dom:ro\n"
open(path, "w").write(text.replace(anchor, add, 1))
PY
  WORD_DOM_MOUNT_ADDED=1
  echo "compose: word-dom editor-ui mount added (backup $COMPOSE.bak-word-dom-*)"
fi

# ── 3. Pin OpenCloud rolling version and bring the stack up ────────────────
if ! grep -q "opencloud-rolling:$OPENCLOUD_VERSION" "$COMPOSE"; then
  cp -a "$COMPOSE" "$COMPOSE.bak-deploy-$SHA-$(date +%Y%m%d%H%M%S)"
  sed -i "s|opencloud-rolling:[0-9.]*|opencloud-rolling:$OPENCLOUD_VERSION|g" "$COMPOSE"
fi
DS_BEFORE="$(docker compose -p opencloud-compose --project-directory "$COMPOSE_DIR" \
  -f "$COMPOSE" ps -q docserver 2>/dev/null || true)"
docker compose -p opencloud-compose --project-directory "$COMPOSE_DIR" \
  -f "$COMPOSE" up -d >/tmp/compose-up.log 2>&1
# `up -d` is a NO-OP when the image tag did not change (same :latest id) — and a UI-only
# deploy flips the editor-ui-latest symlink WITHOUT rebuilding the image, so the container
# would keep serving the previous bundle. Restart the docserver explicitly in that case: the
# bind mounts are re-read on restart, which is the whole point of the volume-mounted UI.
# A NEW mount (2d) is different: it only exists for a container CREATED after the compose
# edit, which `up -d` does because the service config changed. Prove it did — a container
# that kept its id kept its old mount set, and a later 404 on /word-dom/ would be the
# first symptom. The check is scoped to the deploy that added the mount, so a restart-only
# UI flip (same id, by design) is not mistaken for it.
if [ "$WORD_DOM_MOUNT_ADDED" = "1" ]; then
  DS_AFTER="$(docker compose -p opencloud-compose --project-directory "$COMPOSE_DIR" \
    -f "$COMPOSE" ps -q docserver 2>/dev/null || true)"
  if [ -z "$DS_AFTER" ] || [ "$DS_AFTER" = "$DS_BEFORE" ]; then
    echo "compose gained the word-dom mount but the docserver container was NOT replaced" \
         "(id ${DS_AFTER:-none}, was ${DS_BEFORE:-none}) — a restart cannot pick up a new bind-mount" >&2
    tail -n 20 /tmp/compose-up.log >&2 || true
    exit 1
  fi
  echo "docserver container replaced for the word-dom mount (${DS_BEFORE:-none} -> $DS_AFTER)"
fi
if [ "$SERVER_CHANGED" != "1" ]; then
  docker compose -p opencloud-compose --project-directory "$COMPOSE_DIR" \
    -f "$COMPOSE" restart docserver >>/tmp/compose-up.log 2>&1
  echo "docserver restarted so the re-pointed editor-ui mounts are re-read"
fi

# ── 4. Verify the live deployment — endpoints, then live-vs-staged ─────────
for i in $(seq 1 30); do
  if curl -fsS --max-time 5 "$PUBLIC_URL/health" 2>/dev/null | grep -q "ok"; then break; fi
  sleep 2
  [ "$i" -eq 30 ] && { echo "health never came up" >&2; exit 1; }
done
curl -fsS --max-time 10 "$PUBLIC_URL/api/auth/status" | grep -q "auth_enabled"
curl -fsS --max-time 10 "$PUBLIC_URL/hosting/discovery" | grep -q "<policy>"
curl -fsS --max-time 10 "$PUBLIC_URL/word/" | grep -qE "_bg.wasm|data-trunk"
if curl -fsS --max-time 10 "$PUBLIC_URL/word/" | grep -q 'id="root"'; then
  echo "live /word/ is the retired React editor" >&2
  exit 1
fi
# The deployed bundle must be what the LIVE server serves — from ALL staged editors, on
# EVERY file. On a UI-only deploy the docserver was RESTARTED a moment ago (step 3), and
# /health answers "ok" from a container that is still coming up -- so polling /health alone
# lets the build-info check below race the restart and read the PREVIOUS bundle. Poll the
# assertion itself instead: 60 x 2s is generous for a container that took ~10s to come back,
# and a wrong bundle after that is a real failure. A 404 that never clears names the app:
# that is a mount the compose lacks (2026-12-14, /word-dom/) or a route the running image
# predates, never a race.
# Cheap poll first: every live build-info.json must BYTE-EQUAL the staged one — sha AND
# builtAt, not just the sha (X30: a bundle with the right sha and the wrong build date is
# still not the tree this deploy staged).
LIVE_TMP="$(mktemp /tmp/x30-poll.XXXXXX)"
for i in $(seq 1 60); do
  pending=""
  # shellcheck disable=SC2086  # intentional word-splitting of the app list
  for app in $STAGED_APPS; do
    if ! curl -fsS --max-time 10 -o "$LIVE_TMP" "$PUBLIC_URL/$app/build-info.json" 2>/dev/null \
        || ! cmp -s "$NEW/$app/build-info.json" "$LIVE_TMP"; then
      pending="$pending $app"
    fi
  done
  if [ -z "$pending" ]; then break; fi
  if [ "$i" -eq 60 ]; then
    # shellcheck disable=SC2086  # intentional word-splitting of the app list
    for app in $pending; do
      echo "live /$app/build-info.json -> $(curl -sS --max-time 10 -w ' [%{http_code}]' \
        "$PUBLIC_URL/$app/build-info.json" 2>&1 | tr -d '\n' | head -c 160)" >&2
      echo "staged                       -> $(tr -d '\n' < "$NEW/$app/build-info.json" 2>/dev/null || echo missing)" >&2
    done
    echo "live build-info never byte-matched the staged tree (sha+builtAt) for:$pending" >&2
    rm -f "$LIVE_TMP"
    exit 1
  fi
  sleep 2
done
rm -f "$LIVE_TMP"
# Authoritative: EVERY staged file byte-compared against what the server serves.
# This is the check that makes "deployed" mean deployed — a container that restarted
# but kept (or mixed) an old bundle fails here, with the file and both hashes named.
if ! verify_live_matches "$NEW" "$PUBLIC_URL"; then
  echo "POST-DEPLOY VERIFICATION FAILED: what the server serves is NOT the staged tree" >&2
  exit 1
fi
# AI gateway: POST /ai/generate must answer 200 end-to-end (real litellm call).
# Warn-only so a provisioned-but-down upstream never blocks the stack deploy.
ai_status="$(curl -sS -o /tmp/deploy-ai.out -w '%{http_code}' --max-time 60 \
  -X POST -H 'Content-Type: application/json' \
  -d '{"prompt":"Reply with the single word: ok","format":"markdown"}' \
  "$PUBLIC_URL/ai/generate" 2>/dev/null || true)"
if [ "$ai_status" = "200" ]; then
  echo "ai/generate: 200 ($(head -c 60 /tmp/deploy-ai.out | tr -d '\n')…)"
else
  echo "ai/generate: HTTP ${ai_status:-none} — key $([ -n "$AI_API_KEY" ] && echo 'set, upstream failing' || echo "missing (provision $AI_SECRET_FILE)")" >&2
fi
curl -fsS --max-time 15 "$PUBLIC_URL/demo/document" -o /tmp/deploy-demo.docx
/usr/bin/python3 - <<'PY'
import zipfile, sys
z = zipfile.ZipFile("/tmp/deploy-demo.docx")
sys.exit(1 if z.testzip() else 0)
PY
for i in $(seq 1 20); do
  if curl -fsS --max-time 10 "$CLOUD_URL/app/list" 2>/dev/null | /usr/bin/python3 -c '
import json, sys
d = json.load(sys.stdin)
providers = [p for t in d.get("mime-types", []) for p in t.get("app_providers", [])]
sys.exit(0 if providers else 1)'; then break; fi
  sleep 3
  [ "$i" -eq 20 ] && { echo "app registry never populated" >&2; exit 1; }
done
docker ps --format '{{.Names}} | {{.Image}}' | grep -q "opencloud-rolling:$OPENCLOUD_VERSION"
echo "deployed $SHA with OpenCloud $OPENCLOUD_VERSION — live endpoints verified AND the served bundle byte-matches the staged tree"
