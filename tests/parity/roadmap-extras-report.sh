#!/usr/bin/env bash
# roadmap-extras-report.sh — done gate for the OPEN roadmap points, each a SEQUENTIAL
# campaign (same merges into leptos-port). USER DIRECTIVE 2026-12-06: "defer android
# and desktop editor indefinitely, focus on cloud". So the non-editor hooks are the
# CLOUD surface (wo-docserver). Column-0 PASS/GAP + EXTRAS gaps=N.
#   B1 BEH-29 OO-reference (harness)   C1 chart 3-D (engine render)   P1 cloud plugin store
#   I1 cloud auth (SSO/API token)      D1 cloud collab (persistence)  O1 cloud helm (self-host)
# Plus R1 (5-app parity) + R2 (word lib) as regression guards.
set -uo pipefail
# Paths are overridable via env so af acceptance gates can scan the AGENT'S WORKTREE
# (the committed task branch), not just the canonical base checkout.
SERVER=${WO_EXTRAS_SERVER:-/home/weiss/git/World-Office/server-leptos-port}
HARNESS=${WO_EXTRAS_HARNESS:-/home/weiss/git/World-Office/wo-test-harness}
cd "$SERVER"
export PATH="$HOME/.cargo/bin:$HOME/.rustup/bin:$PATH"
export WO_E2E_NODE_MODULES="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
GAPS=0
note() { if [ "$1" = ok ]; then echo "PASS $2 — $3"; else echo "GAP $2 — $3"; GAPS=$((GAPS+1)); fi; }
# count total matching LINES across one or more files (robust: not grep -c's per-file output)
cnt() { local pat="$1"; shift; grep -E "$pat" "$@" 2>/dev/null | wc -l; }
DOC=core/crates/wo-docserver/src

# ── B1: BEH-29 — OO behavioral reference captured + joined vs WO per type (harness) ──
B1F=$(ls "$HARNESS/census/ledger/" 2>/dev/null | grep -iE "beh29|beh-29|oo.?reference|oo-golden" | wc -l)
B1J=$(grep -lE "BEH-29" "$HARNESS"/census/ledger/*.test.mjs 2>/dev/null | wc -l)
if [ "$B1F" -ge 2 ] && [ "$B1J" -ge 1 ]; then
  note ok B1 "BEH-29 OO reference committed (${B1F} files) + probe joins WO vs OO"
else
  note gap B1 "BEH-29 OO behavioral reference not captured/joined (files=$B1F probes=$B1J; rig :8099 is up)"
fi

# ── C1: chart 3-D — real projection render in wo-chart (not a string stub) ─────────
C1A=$(cnt "fn render_3d|perspective|projection|fn project|depth|extrude|rotation" "$SERVER/core/crates/wo-chart/src/render.rs")
C1B=$(cnt "chart3DRotation" "$SERVER/apps/web/apps/ribbon-leptos/src/ribbon/ops/chart.rs")
C1C=$(grep -rhoE "\"chart3DRotation ok \(the 3-D view is rotated" "$SERVER/apps/web/apps/ribbon-leptos/src/ribbon/ops/chart.rs" | wc -l)
if [ "$C1A" -ge 2 ] && [ "$C1B" -ge 1 ] && [ "$C1C" -eq 0 ]; then
  note ok C1 "chart 3-D renders via real projection math (render.rs: $C1A refs; stub string gone)"
else
  note gap C1 "chart 3-D still a stub (render projection=$C1A, rotation ctl=$C1B, stub-string=$C1C)"
fi

# ── P1: CLOUD plugin store — docserver installs/enables/serves plugin bundles ──────
P1A=$(cnt 'e "/api/plugins"|api/plugins' "$DOC/lib.rs" "$DOC/editor_docs.rs")
P1B=$(cnt "manifest|bundle|install_plugin|plugin_install|upload_plugin|PluginManifest|plugin_dir" "$DOC/editor_docs.rs" "$DOC/plugins.rs")
P1C=$(cnt "enable_plugin|disable_plugin|uninstall|serv.*bundle|plugin.*zip|install.*plugin|POST.*plugin" "$DOC/lib.rs" "$DOC/editor_docs.rs" "$DOC/plugins.rs")
if [ "$P1A" -ge 1 ] && [ "$P1B" -ge 2 ] && [ "$P1C" -ge 1 ]; then
  note ok P1 "cloud plugin store: install/serve enabled over /api/plugins (list=${P1A} store=${P1B} install=${P1C})"
else
  note gap P1 "cloud plugin store not built (list=${P1A} store-code=${P1B} install/serve=${P1C})"
fi

# ── I1: CLOUD auth — docserver enforces an API token / SSO on its /api routes ──────
I1A=$(cnt "fn.*auth|require_auth|check_auth|authenticate|Authorization|Bearer|api_token|X-API|ApiKey" "$DOC/lib.rs" "$DOC/auth.rs")
I1B=$(cnt "auth|token|secret" "$DOC/config.rs")
I1C=$(cnt '"/api/(auth|session|login|token)' "$DOC/lib.rs" "$DOC/auth.rs")
if [ "$I1A" -ge 1 ] && [ "$I1B" -ge 1 ] && [ "$I1C" -ge 1 ]; then
  note ok I1 "cloud auth enforced (auth-code=$I1A config=$I1B auth-routes=$I1C)"
else
  note gap I1 "cloud auth missing — docserver is unauthenticated (auth-code=$I1A config=$I1B routes=$I1C)"
fi

# ── D1: CLOUD collab — durability + tombstone-RGA withIN collab.rs (not the doc store) ─
D1A=$(cnt "tombstone|RgaNode|rg_|struct.*Rga|fn.*clone|CRDT" "$DOC/collab.rs")
D1B=$(cnt "persist|snapshot.*(save|load)|restore|tokio::fs|WriteExt|durable|persist_path|state_path" "$DOC/collab.rs")
D1C=$(cnt "Arc<CollabHub>|collab_state|collab_sync" "$DOC/api_ext.rs")
if [ "$D1A" -ge 1 ] && [ "$D1B" -ge 1 ] && [ "$D1C" -ge 1 ]; then
  note ok D1 "cloud collab durable within collab.rs (tombstone-RGA=$D1A persist=$D1B wired=$D1C)"
else
  note gap D1 "cloud collab not durable — in-memory full-text snapshots in collab.rs (rga=$D1A persist=$D1B wired=$D1C)"
fi

# ── O1: CLOUD helm/self-host — Chart.yaml packaging docserver + editors ────────────
O1A=$(find "$SERVER" -path '*/target' -prune -o -path '*/node_modules' -prune -o -name 'Chart.yaml' -print 2>/dev/null | wc -l)
O1B=$(find "$SERVER" -path '*/target' -prune -o -path '*/node_modules' -prune -o -name 'values.yaml' -path '*helm*' -print 2>/dev/null | wc -l)
if [ "$O1A" -ge 1 ] && [ "$O1B" -ge 1 ]; then
  note ok O1 "cloud helm chart present (Chart.yaml=$O1A values=$O1B)"
else
  note gap O1 "cloud helm/self-host missing (Chart.yaml=$O1A values=$O1B)"
fi

# ── guards ───────────────────────────────────────────────────────────────────────
TG="$(timeout 1500 bash "$SERVER/tests/parity/parity-report.sh" 2>/dev/null | grep -oE 'TOTAL gaps=[0-9]+' | tail -1 | grep -oE '[0-9]+')"
if [ -n "$TG" ] && [ "$TG" -eq 0 ]; then note ok R1 "5-app command parity intact (TOTAL gaps=0)"; else note gap R1 "5-app command parity regressed (gaps=${TG:-?})"; fi
if (cd "$SERVER/apps/web/apps/ribbon-leptos" && timeout 400 cargo test --lib > /tmp/ext-w-$$.log 2>&1) \
   && ! grep -E "test result:" /tmp/ext-w-$$.log | grep -v " 0 failed" | grep -q .; then
  note ok R2 "word lib tests green"; else note gap R2 "word lib tests failed"; fi

# ── W1: CLOUD WOPI load/save bridge — docserver mints a WOPI-backed doc session and routes the editor's /api/documents/{id}/contents through it ────────────
W1BRIDGE=$(grep -rlE 'wopi_(backed|session)|fn.*wopi.*doc|WopiDoc|wopi_backing|backing_wopi|file_id.*access_token' "$SERVER/core/crates/wo-docserver/src/" 2>/dev/null | grep -v 'target' | wc -l)
W1REDIR=$(grep -cE 'doc_id=\?' "$SERVER/core/crates/wo-docserver/src/hosting.rs" 2>/dev/null | awk '{print $1+0}')
W1TEST=$(grep -rlE 'wopi.*round.?trip|wopi_backed|doc_id.*wopi|WopiDoc' "$SERVER/core/crates/wo-docserver/src/" 2>/dev/null | grep -v target | wc -l)
if [ "$W1BRIDGE" -ge 1 ] && [ "$W1REDIR" -ge 1 ] && [ "$W1TEST" -ge 1 ]; then
  note ok W1 "WOPI load/save bridge wired (docserver WOPI-backed doc session: bridge=$W1BRIDGE redirect-doc_id=$W1REDIR test=$W1TEST)"
else
  note gap W1 "WOPI->editor load seam not wired (docserver WOPI-backed doc session: bridge=$W1BRIDGE redirect-doc_id=$W1REDIR round-trip-test=$W1TEST)"
fi

# ── W2: CLOUD WOPI discovery advertises the contract (policy + action requires) the host needs to enable editing ──
W2POLICY=$(grep -cE '<policy>|UserCanSaveAs|Locks|RefreshToken|requires=' "$SERVER/core/crates/wo-docserver/src/wopi.rs" 2>/dev/null | awk '{print $1+0}')
if [ "$W2POLICY" -ge 1 ]; then
  note ok W2 "WOPI discovery advertises policy/requires contract (refs=$W2POLICY)"
else
  note gap W2 "WOPI discovery has no policy/requires (host may not enable edit/save; refs=$W2POLICY)"
fi

# ── W3: CLOUD WOPI round-trip e2e asserts the LOADED FILE TEXT (not just a canvas) + is CI-wired ────────────
W3CONTENT=$(grep -rlE 'toContain.*[A-Z][a-z]+|innerText|textContent|bodyText' "$SERVER/tests/" 2>/dev/null | grep -iE 'wopi' | wc -l)
W3CI=$(grep -rlE 'test-wopi-full|wopi.*e2e|ocis-wopi|playwright.*wopi' "$SERVER/.github/workflows/" 2>/dev/null | wc -l)
if [ "$W3CONTENT" -ge 1 ] && [ "$W3CI" -ge 1 ]; then
  note ok W3 "WOPI e2e asserts loaded file text + is CI-wired (content-assert=$W3CONTENT ci=$W3CI)"
else
  note gap W3 "WOPI e2e does not assert loaded file text and/or not CI-wired (content-assert=$W3CONTENT ci=$W3CI)"
fi

echo "EXTRAS gaps=$GAPS (B1 beh29 / C1 chart3d / P1 plugin-store / I1 auth / D1 collab / O1 helm / R1 parity / R2 word)"
[ "$GAPS" -eq 0 ] || exit 1
