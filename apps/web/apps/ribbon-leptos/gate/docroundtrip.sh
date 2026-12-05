#!/usr/bin/env bash
# E2E gate: the WASM editor round-trips a REAL wo-docserver (native wasm b2b, end to end).
#
#   1. builds the ribbon dist with trunk (the wasm editor the docserver serves) — same step as
#      gate/common.sh, so a fresh checkout just works;
#   2. builds the wo-docserver binary (cargo build -p wo-docserver, from the repo root);
#   3. runs it on a free port with a TEMP EDITOR_UI_DIR staging that dist (+ its own
#      DOCSERVER_DATA_DIR) — no ambient state, safe next to the parallel static-serve gates
#      (this gate owns 8800-8899, common.sh's static server owns 8700-8799);
#   4. creates a document (POST /api/documents/new), snapshots the pre-edit contents
#      (GET /api/documents/{id}/contents);
#   5. opens the wasm editor AT the docserver — http://127.0.0.1:PORT/word/?doc_id=<id> — with
#      Playwright (docroundtrip.cjs, the sweep.cjs launch idiom incl. clipboard perms), waits
#      for #status ready, types text, clicks File > Save, re-reads the contents from the
#      docserver and asserts the saved docx bytes DIFFER from the pre-edit snapshot.
#
# Exit 0 iff the round-trip persisted through the real docserver.
set -euo pipefail
ROOT="$(git rev-parse --show-toplevel)"
CRATE="$ROOT/apps/web/apps/ribbon-leptos"
E2E_NM="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -d "$E2E_NM/@playwright/test" ] || { echo "gate: playwright not found at $E2E_NM (set WO_E2E_NODE_MODULES)"; exit 2; }

# ── 1. the wasm editor dist (what the docserver serves as its word editor UI) ──────────────
cd "$CRATE"
LOG="$(mktemp)"
if ! trunk build --release >"$LOG" 2>&1; then
  grep -E "^error|ERROR|error\[" -A6 "$LOG" | head -60
  echo "gate: TRUNK BUILD FAILED"
  exit 1
fi
grep -E "wasm-bindgen version|success" "$LOG" | tail -1 || true

# ── 2. the real docserver binary (root workspace member — build from the repo root) ─────────
DS_LOG="$(mktemp)"
if ! (cd "$ROOT" && cargo build -p wo-docserver) >"$DS_LOG" 2>&1; then
  grep -E "^error|ERROR|error\[" -A6 "$DS_LOG" | head -60
  echo "gate: WO-DOCSERVER BUILD FAILED"
  exit 1
fi
DS_BIN="$ROOT/target/debug/wo-docserver"
[ -x "$DS_BIN" ] || { echo "gate: docserver binary missing at $DS_BIN"; exit 1; }

# ── 3. a port nobody listens on (the common.sh /dev/tcp idiom, own range) ───────────────────
PORT=""
for p in $(shuf -i 8800-8899); do
  if ! (exec 3<>"/dev/tcp/127.0.0.1/$p") 2>/dev/null; then PORT=$p; break; fi
done
[ -n "$PORT" ] || { echo "gate: no free port in 8800-8899"; exit 2; }

# Stage the dist as the docserver's editor UI: word/ (the /word/{*asset} routes) AND the flat
# root (the ui_fallback — trunk asset refs are absolute when public_url=/, and the fallback
# serves editor_ui_dir/<path>). Own data dir — the store must start empty.
TMP="$(mktemp -d /tmp/wo-docroundtrip.XXXXXX)"
mkdir -p "$TMP/editor-ui/word" "$TMP/data"
cp -a dist/. "$TMP/editor-ui/word/"
cp -a dist/. "$TMP/editor-ui/"

# ── the real docserver, serving the wasm editor ─────────────────────────────────────────────
JWT_SECRET=docroundtrip-gate \
DOCSERVER_HOST=127.0.0.1 \
DOCSERVER_PORT="$PORT" \
EDITOR_UI_DIR="$TMP/editor-ui" \
DOCSERVER_DATA_DIR="$TMP/data" \
  "$DS_BIN" >"$TMP/docserver.log" 2>&1 &
DS=$!
PROBE_PID=
trap 'kill "$DS" "${PROBE_PID:-$DS}" 2>/dev/null || true; rm -rf "$TMP" "$LOG" "$DS_LOG"' EXIT
# A TERM/INT/HUP to THIS pid alone must not leave the docserver behind (common.sh idiom).
trap 'exit 143' TERM INT HUP

READY=""
for _ in $(seq 1 150); do
  if curl -sf "http://127.0.0.1:$PORT/api/documents" >/dev/null 2>&1; then READY=1; break; fi
  kill -0 "$DS" 2>/dev/null || { echo "gate: docserver died during boot:"; tail -20 "$TMP/docserver.log"; exit 1; }
  sleep 0.2
done
[ -n "$READY" ] || { echo "gate: docserver never became ready:"; tail -20 "$TMP/docserver.log"; exit 1; }
echo "gate: docserver up on http://127.0.0.1:$PORT (pid $DS, ui $TMP/editor-ui)"

# ── 4. a real document in the docserver + the pre-edit contents snapshot ────────────────────
NEW="$(curl -sf -XPOST "http://127.0.0.1:$PORT/api/documents/new")"
DOC_ID="$(printf '%s' "$NEW" | /usr/bin/python3 -c 'import json,sys; print(json.load(sys.stdin)["doc_id"])')"
[ -n "$DOC_ID" ] || { echo "gate: POST /api/documents/new returned no doc_id: $NEW"; exit 1; }
curl -sf "http://127.0.0.1:$PORT/api/documents/$DOC_ID/contents" -o "$TMP/pre.docx"
echo "gate: docserver doc $DOC_ID created (pre-edit $(stat -c%s "$TMP/pre.docx") B)"

# ── 5. the browser drives the wasm editor; the probe diffs the persisted bytes ──────────────
NODE_PATH="$E2E_NM" timeout -k 5 240 node "$CRATE/gate/docroundtrip.cjs" \
  "http://127.0.0.1:$PORT/word/?doc_id=$DOC_ID" "$DOC_ID" "$TMP/pre.docx" &
PROBE_PID=$!
wait "$PROBE_PID" && rc=0 || rc=$?
[ "$rc" -ne 124 ] || echo "gate: probe did not exit within 240s — killed"
exit "$rc"
