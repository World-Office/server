#!/usr/bin/env bash
# rollback-legion.sh — the way back: return production to the PREVIOUS editor-ui bundle.
#
# Companion to scripts/deploy-legion.sh. The deploy moves production forward by
# flipping the ~/editor-ui-latest symlink to a NEW release dir ("new release dir;
# never write through a symlink") and restarting the docserver so its ro bind
# mounts re-read the re-pointed dirs. The rollback is exactly that in reverse:
#
#   flip ~/editor-ui-latest  ->  editor-ui-<previous-sha>
#   docker compose restart docserver          (mounts re-read; NO image build,
#                                              NO compose edit, NO recreate)
#   verify the LIVE build-info.json of every staged editor reports the old sha
#
# "Previous" resolution, in order of trust:
#   1. the deploy history file (see below) — the exact flip order;
#   2. --to <sha> — the operator names the bundle (--list shows candidates).
# With NEITHER a history entry NOR --to the script REFUSES: guessing a previous
# bundle from directory mtimes is how the wrong bundle gets served. The dirs'
# mtimes come from `cp -a` of the staged tree (build time), not deploy time, so
# they order builds, not deploys — good enough for --list, not for production.
#
# Deploy history: deploy-legion.sh appends each deployed sha to
# ~/.editor-ui-history after its flip, and this script appends each sha it
# rolls TO, so the file is a complete flip log and repeated rollbacks walk
# backwards one bundle per run. Deploys older than this file have no history —
# name their bundle with --to.
#
# NOTHING here recreates a container, cuts a tag, or publishes anything. The
# only production mutation is the symlink flip + `docker compose restart
# docserver`, the same mutation a UI-only deploy makes. Run --dry-run first.
# --test proves the whole mechanism end-to-end against a sandbox (stub docker,
# stub curl, throwaway bundles) — it never touches the live symlink, the live
# compose project, or any container.
#
# Usage:
#   scripts/rollback-legion.sh                # roll back to the previous bundle
#   scripts/rollback-legion.sh --dry-run      # print every step, mutate nothing
#   scripts/rollback-legion.sh --to <sha>     # roll back to a NAMED bundle
#   scripts/rollback-legion.sh --list         # show the current + candidate bundles
#   scripts/rollback-legion.sh --test         # sandbox self-test (no live touch)
#   scripts/rollback-legion.sh --help
set -euo pipefail

# The compose file bind-mounts /home/weiss/editor-ui-latest/{word,...} LITERALLY
# (scripts/deploy-legion.sh 2d anchors on that exact path), so the flip must
# land on /home/weiss — flipping $HOME would flip a link nothing mounts when
# HOME differs (a runner shell, a service account). Override for --test.
ROOT="${WO_EDITOR_UI_ROOT:-/home/weiss}"
HISTORY="${WO_EDITOR_UI_HISTORY:-$ROOT/.editor-ui-history}"
LINK="$ROOT/editor-ui-latest"
COMPOSE_DIR="${WO_COMPOSE_DIR:-/home/weiss/opencloud-compose}"
COMPOSE="$COMPOSE_DIR/docker-compose.yml"
COMPOSE_PROJECT="${WO_COMPOSE_PROJECT:-opencloud-compose}"
PUBLIC_URL="${PUBLIC_URL:-http://192.168.42.42:8082}"
VERIFY_TRIES="${WO_VERIFY_TRIES:-60}"
VERIFY_SLEEP="${WO_VERIFY_SLEEP:-2}"
# scripts/ sits one level under the repo root; no git needed (rollback may run
# from any checkout on legion).
REPO="$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)"
MAKE_UI="$REPO/tests/parity/make-editor-ui.sh"

usage() {
  cat <<'USAGE'
rollback-legion.sh — the way back: return production to the PREVIOUS editor-ui bundle.

The deploy (scripts/deploy-legion.sh) flips ~/editor-ui-latest to a new release
dir and restarts the docserver so its ro bind mounts re-read it. This script is
that flip in reverse, with a live verification that the old bundle is serving.

Modes:
  (no args)   roll production back to the previous staged bundle:
                1. resolve previous (deploy history, else --to)
                2. ln -sfn editor-ui-<prev> ~/editor-ui-latest   (relative, as the deploy flips)
                3. docker compose -p opencloud-compose restart docserver
                4. poll /<app>/build-info.json for every staged editor until
                   it reports the previous sha (all six must agree)
              On a failed verification the symlink is flipped BACK to the
              bundle that was serving, so a bad rollback leaves production
              where it was.
  --dry-run   print every step (flip, restart command, verification) and
              mutate NOTHING: no symlink, no docker, no curl.
  --to <sha>  roll back to a NAMED staged bundle (editor-ui-<sha> must exist).
              Required when no deploy history records the previous bundle.
  --list      show the bundle the symlink serves now and the candidate
              previous bundles (by directory mtime, newest first), with the
              history file's verdict if one exists.
  --test      end-to-end self-test in a throwaway sandbox: proves the refusal
              when there is nothing to roll back to, the exact flip, the exact
              docker compose restart command (stubbed), the live-sha
              verification (stubbed) and the auto-restore on bad verification.
              Never touches the live symlink, compose project or containers.
  --help      this text.

Files / knobs (environment overrides, used by --test):
  WO_EDITOR_UI_ROOT     bundle root        (default /home/weiss — the path the
                                           compose file mounts literally)
  WO_EDITOR_UI_HISTORY  deploy history     (default $WO_EDITOR_UI_ROOT/.editor-ui-history)
  WO_COMPOSE_DIR        compose dir        (default /home/weiss/opencloud-compose)
  WO_COMPOSE_PROJECT    compose project    (default opencloud-compose)
  PUBLIC_URL            docserver base URL (default http://192.168.42.42:8082)

Exit status: 0 on a verified rollback, non-zero on every refusal or failure —
including "no previous staged bundle", a missing --to target, and a live
verification that never agreed.
USAGE
}

die() { echo "rollback: $*" >&2; exit 1; }

# ── resolution ───────────────────────────────────────────────────────────────
current_sha() {
  [ -L "$LINK" ] || die "no current deployment: $LINK is not a symlink (nothing to roll back from)"
  local t
  t="$(basename "$(readlink "$LINK")")"
  case "$t" in
    editor-ui-*) printf '%s\n' "${t#editor-ui-}" ;;
    *) die "$LINK points at '$t' — not an editor-ui bundle; refusing to guess" ;;
  esac
}

# The deploy history is a flip log (one sha per line, deploy-legion.sh appends
# on deploy, this script appends on rollback). Scan bottom-up: the first entry
# that differs from the sha being served now AND still exists on disk is the
# bundle to return to.
previous_from_history() {
  local cur="$1" sha
  [ -r "$HISTORY" ] || return 1
  while read -r sha; do
    if [ -n "$sha" ] && [ "$sha" != "$cur" ] && [ -d "$ROOT/editor-ui-$sha" ]; then
      printf '%s\n' "$sha"
      return 0
    fi
  done < <(tac "$HISTORY" 2>/dev/null)
  return 1
}

require_target() {
  local sha="$1"
  case "$sha" in
    ''|*[!0-9a-f]*) die "--to '$sha' is not a hex sha" ;;
  esac
  [ -d "$ROOT/editor-ui-$sha" ] || die "no staged bundle editor-ui-$sha under $ROOT — nothing to roll back to"
  [ "$(current_sha)" != "$sha" ] || die "editor-ui-$sha is what production serves NOW — nothing to roll back to"
}

# Candidates for --list: staged bundle dirs only. The name filter is strict hex
# (editor-ui-<hex>), which excludes editor-ui-backups-*, editor-ui-prev-* and
# editor-ui-tmp-* by construction. Mtime ordering is build order (cp -a
# preserves the staged tree's times), NOT deploy order — display only.
list_candidates() {
  local cur d sha
  cur="$(current_sha)"
  find "$ROOT" -maxdepth 1 -type d -name 'editor-ui-*' 2>/dev/null | sort \
    | while read -r d; do
        sha="${d##*/editor-ui-}"
        case "$sha" in ''|*[!0-9a-f]*) continue ;; esac
        [ "$sha" != "$cur" ] || continue
        printf '%s\t%s\n' "$(stat -c '%Y' "$d" 2>/dev/null || echo 0)" "$sha"
      done
}

# ── the mutation (identical primitives to deploy-legion.sh) ──────────────────
flip_to() {
  ln -sfn "editor-ui-$1" "$LINK"
}

restart_docserver() {
  docker compose -p "$COMPOSE_PROJECT" --project-directory "$COMPOSE_DIR" \
    -f "$COMPOSE" restart docserver
}

# Same derivation the deploy verifies against (it parses the staging loop out
# of make-editor-ui.sh so staging and verification cannot drift). A parse that
# yields nothing must fail loudly, never silently check nothing.
staged_apps() {
  local apps
  apps="$(sed -n '/^for pair in/,/do$/p' "$MAKE_UI" 2>/dev/null \
    | grep -oE '"[a-z0-9-]+ [a-z0-9-]+"' | tr -d '"' | awk '{print $2}' | tr '\n' ' ')"
  [ -n "$apps" ] || die "could not derive the staged app set from tests/parity/make-editor-ui.sh (the 'for pair in' loop moved?)"
  printf '%s\n' "$apps"
}

# Poll the live docserver until EVERY staged editor reports the expected sha.
verify_live_sha() {
  local want="$1" app apps missing live i
  apps="$(staged_apps)"
  # shellcheck disable=SC2086  # intentional word-splitting of the app list
  for i in $(seq 1 "$VERIFY_TRIES"); do
    missing=""
    # shellcheck disable=SC2086
    for app in $apps; do
      live="$(curl -fsS --max-time 10 "$PUBLIC_URL/$app/build-info.json" 2>/dev/null || true)"
      echo "$live" | grep -q "\"sha\":\"$want\"" || missing="$missing $app"
    done
    if [ -z "$missing" ]; then
      return 0
    fi
    if [ "$i" -eq "$VERIFY_TRIES" ]; then
      break
    fi
    sleep "$VERIFY_SLEEP"
  done
  echo "rollback: live build-info never reported sha $want for:$missing" >&2
  # shellcheck disable=SC2086
  for app in $missing; do
    echo "  live /$app/build-info.json -> $(curl -sS --max-time 10 -w ' [%{http_code}]' \
      "$PUBLIC_URL/$app/build-info.json" 2>&1 | tr -d '\n' | head -c 160)" >&2
  done
  return 1
}

# ── modes ────────────────────────────────────────────────────────────────────
do_list() {
  local cur verdict="" cand
  cur="$(current_sha)"
  echo "serving now:  editor-ui-$cur  ($LINK -> $(readlink "$LINK"))"
  if verdict="$(previous_from_history "$cur")"; then
    echo "history says: editor-ui-$verdict is the previous bundle (from $HISTORY)"
  else
    echo "history says: nothing — $HISTORY has no entry for a bundle before $cur (deploy it once, or name one with --to)"
  fi
  echo "candidates by bundle mtime (build order, NOT deploy order — name one with --to):"
  list_candidates | sort -rn | head -10 | while IFS=$'\t' read -r _ sha; do
    echo "  editor-ui-$sha"
  done
}

do_rollback() {
  local to="${1:-}" cur prev t0 t1 swap_ms restart_ms
  cur="$(current_sha)"

  if [ -n "$to" ]; then
    require_target "$to"
    prev="$to"
    echo "rollback: target named explicitly (--to): editor-ui-$prev"
  elif prev="$(previous_from_history "$cur")"; then
    echo "rollback: previous bundle from $HISTORY: editor-ui-$prev"
  else
    echo "rollback: refusing — no previous staged bundle to roll back to." >&2
    echo "  $HISTORY records no bundle before editor-ui-$cur and no --to was given." >&2
    echo "  The bundle dirs' mtimes order BUILDS, not deploys, so none is trusted as" >&2
    echo "  'previous'. Pick the bundle that was serving before with:" >&2
    echo "    $0 --list            # see candidates" >&2
    echo "    $0 --to <sha>        # name it explicitly" >&2
    exit 1
  fi

  echo "rollback: editor-ui-$cur -> editor-ui-$prev"
  t0="$(date +%s%N)"
  flip_to "$prev"
  t1="$(date +%s%N)"
  swap_ms=$(( (t1 - t0) / 1000000 ))
  echo "rollback: symlink flipped in ${swap_ms}ms ($LINK -> editor-ui-$prev)"

  [ -f "$COMPOSE" ] || die "compose file $COMPOSE not found — cannot restart the docserver"
  t0="$(date +%s%N)"
  restart_docserver
  t1="$(date +%s%N)"
  restart_ms=$(( (t1 - t0) / 1000000 ))
  echo "rollback: docserver restart issued (returned in ${restart_ms}ms); mounts re-read on restart"

  echo "rollback: verifying the live docserver serves editor-ui-$prev (all staged editors)…"
  if verify_live_sha "$prev"; then
    printf '%s\n' "$prev" >> "$HISTORY"
    echo "rollback: VERIFIED — /<app>/build-info.json reports $prev on every staged editor"
    echo "rollback: done in $(( ( $(date +%s%N) - t0 ) / 1000000 ))ms since the flip; serving editor-ui-$prev"
  else
    echo "rollback: verification FAILED — flipping the symlink BACK to editor-ui-$cur" >&2
    flip_to "$cur"
    restart_docserver
    echo "rollback: restored — production is serving editor-ui-$cur again (the bundle that was live before this attempt)" >&2
    exit 1
  fi
}

do_dry_run() {
  local cur prev apps app
  cur="$(current_sha)"
  if prev="$(previous_from_history "$cur")"; then
    echo "[dry-run] previous bundle (from $HISTORY): editor-ui-$prev"
  else
    echo "[dry-run] NO PREVIOUS staged bundle on record: $HISTORY has no entry before" >&2
    echo "[dry-run] editor-ui-$cur and no --to was given — a live run would REFUSE." >&2
    echo "[dry-run] candidates (build order only): $(list_candidates | sort -rn | head -5 | cut -f2 | tr '\n' ' ')"
    echo "[dry-run] a real rollback needs: $0 --to <sha>"
    return 0
  fi
  echo "[dry-run] 1. ln -sfn editor-ui-$prev $LINK      # flip (relative target, as the deploy does)"
  echo "[dry-run] 2. docker compose -p $COMPOSE_PROJECT --project-directory $COMPOSE_DIR -f $COMPOSE restart docserver"
  echo "[dry-run]    (restart, NOT recreate: the ro bind mounts re-read on restart — no image build, no compose edit)"
  echo "[dry-run] 3. verify, polling up to $VERIFY_TRIES x ${VERIFY_SLEEP}s:"
  # shellcheck disable=SC2086  # intentional word-splitting of the app list
  for app in $(staged_apps); do
    echo "[dry-run]      curl -fsS $PUBLIC_URL/$app/build-info.json  ->  \"sha\":\"$prev\""
  done
  echo "[dry-run] 4. on failure: flip back to editor-ui-$cur and restart again"
  echo "[dry-run] nothing was mutated — no symlink flip, no docker call, no curl."
}

# ── self-test: prove the mechanism in a sandbox, never against production ────
do_test() {
  local sb stub cur prev out rc t0 t1 flip_ms
  sb="$(mktemp -d /tmp/rollback-selftest.XXXXXX)"
  stub="$sb/bin"
  mkdir -p "$stub"
  SELFTEST_SB="$sb"
  # Stub docker: log the exact argv a live run would execute, succeed.
  cat > "$stub/docker" <<EOF
#!/usr/bin/env bash
printf '%s\n' "\$*" >> "$sb/docker.log"
exit 0
EOF
  # Stub curl: serve the sha the scenario wants from every build-info.json.
  cat > "$stub/curl" <<'EOF'
#!/usr/bin/env bash
echo "{\"sha\":\"${WO_TEST_BUILD_SHA:-unknown}\",\"builtAt\":\"selftest\"}"
EOF
  chmod +x "$stub/docker" "$stub/curl"
  export PATH="$stub:$PATH"
  export WO_EDITOR_UI_ROOT="$sb" WO_EDITOR_UI_HISTORY="$sb/history"
  export WO_VERIFY_TRIES="${WO_VERIFY_TRIES:-3}" WO_VERIFY_SLEEP="${WO_VERIFY_SLEEP:-0}"
  echo "== self-test sandbox: $sb (stub docker + stub curl; the live symlink, compose project and containers are untouched)"

  echo "== PROOF 1: refuses when there is nothing to roll back to"
  ln -sfn editor-ui-aaa "$sb/editor-ui-latest"
  set +e
  out="$(bash "$0" 2>&1)"; rc=$?
  set -e
  if [ "$rc" -eq 0 ]; then
    die "self-test: a run with no previous bundle exited 0 — the refusal is broken"
  fi
  printf '%s\n' "$out" | grep -qi "no previous staged bundle" \
    || die "self-test: refusal did not name the missing previous bundle"
  [ ! -e "$sb/docker.log" ] || die "self-test: the refusal still called docker"
  [ "$(readlink "$sb/editor-ui-latest")" = "editor-ui-aaa" ] || die "self-test: the refusal moved the symlink"
  echo "   PROVEN: exit=$rc, message '$(printf '%s\n' "$out" | grep -i 'no previous staged bundle' | head -1 | sed 's/^rollback: //')'; no docker call, symlink untouched"

  echo "== PROOF 2: history-driven rollback flips to the previous bundle and restarts the docserver"
  printf 'bbb\naaa\n' > "$sb/history"          # flip log: bbb deployed first, aaa serving now
  ln -sfn editor-ui-aaa "$sb/editor-ui-latest"
  mkdir -p "$sb/editor-ui-aaa" "$sb/editor-ui-bbb"
  WO_TEST_BUILD_SHA=bbb
  export WO_TEST_BUILD_SHA
  t0="$(date +%s%N)"
  set +e
  out="$(bash "$0" 2>&1)"; rc=$?
  set -e
  [ "$rc" -eq 0 ] || { printf '%s\n' "$out" >&2; die "self-test: history-driven rollback failed (exit $rc)"; }
  [ "$(readlink "$sb/editor-ui-latest")" = "editor-ui-bbb" ] \
    || die "self-test: symlink did not flip to editor-ui-bbb"
  grep -q "restart docserver" "$sb/docker.log" \
    || die "self-test: the docserver restart was not issued"
  t1="$(date +%s%N)"
  flip_ms=$(( (t1 - t0) / 1000000 ))
  echo "   PROVEN: sandbox $LINK flipped to editor-ui-bbb (readlink: $(readlink "$sb/editor-ui-latest")); docker compose issued: $(tail -1 "$sb/docker.log")"
  echo "   PROVEN: full rollback (flip + restart + verify) took ${flip_ms}ms against the stubbed sandbox"
  grep -q '^bbb$' "$sb/history" || die "self-test: the rolled-to sha was not appended to the history"

  echo "== PROOF 3: --to names a bundle when no history records the previous one"
  rm -f "$sb/history"
  ln -sfn editor-ui-aaa "$sb/editor-ui-latest"
  set +e
  out="$(bash "$0" --to bbb 2>&1)"; rc=$?
  set -e
  [ "$rc" -eq 0 ] || { printf '%s\n' "$out" >&2; die "self-test: explicit --to rollback failed (exit $rc)"; }
  [ "$(readlink "$sb/editor-ui-latest")" = "editor-ui-bbb" ] || die "self-test: --to flip did not land"
  echo "   PROVEN: --to bbb flipped editor-ui-aaa -> editor-ui-bbb without any history file"

  echo "== PROOF 4: a --to target that does not exist is refused"
  set +e
  out="$(bash "$0" --to deadbee 2>&1)"; rc=$?
  set -e
  [ "$rc" -ne 0 ] || die "self-test: a missing --to bundle exited 0"
  printf '%s\n' "$out" | grep -q "nothing to roll back to" \
    || die "self-test: missing-bundle refusal was not worded as 'nothing to roll back to'"
  echo "   PROVEN: exit=$rc — '$(printf '%s\n' "$out" | head -1)'"

  echo "== PROOF 5: a failed live verification auto-restores the previous state"
  ln -sfn editor-ui-bbb "$sb/editor-ui-latest"   # bbb serving; rollback to aaa via history
  printf 'aaa\nbbb\n' > "$sb/history"
  WO_TEST_BUILD_SHA=zzzznotthesha                # the live docserver never agrees
  export WO_TEST_BUILD_SHA
  set +e
  out="$(bash "$0" 2>&1)"; rc=$?
  set -e
  [ "$rc" -ne 0 ] || die "self-test: a failed verification exited 0"
  [ "$(readlink "$sb/editor-ui-latest")" = "editor-ui-bbb" ] \
    || die "self-test: the failed rollback did not restore editor-ui-bbb"
  printf '%s\n' "$out" | grep -q "restored" || die "self-test: no restore notice"
  echo "   PROVEN: exit=$rc; serving restored to editor-ui-bbb ($(readlink "$sb/editor-ui-latest")) after the bad verification"

  echo "== self-test PASS: refusal, flip, restart command, --to, missing-target refusal, auto-restore"
  echo "== sandbox left for inspection: $sb"
}

main() {
  local to=""
  while [ $# -gt 0 ]; do
    case "$1" in
      -h|--help) usage; exit 0 ;;
      --dry-run) do_dry_run; exit 0 ;;
      --list) do_list; exit 0 ;;
      --test) do_test; exit 0 ;;
      --to)
        [ $# -ge 2 ] || die "--to needs a sha argument"
        to="$2"; shift 2 ;;
      *) usage >&2; die "unknown argument: $1" ;;
    esac
  done
  do_rollback "$to"
}

main "$@"
