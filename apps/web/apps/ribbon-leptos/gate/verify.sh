#!/bin/bash
# The official verify of the Leptos ribbon port — every check the campaign landing rule needs, in one
# command: `bash apps/web/apps/ribbon-leptos/gate/verify.sh` from anywhere. Per-check logs go to
# /tmp/wo-verify-<name>.log; exit 0 only when every check passes. Auto-discovers gate/*.sh, so a new
# gate is verified the moment it exists (CI does not enumerate gates either).
set -u
APP="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
ROOT="$(cd "$APP/../../../.." && pwd)"
RIB="$APP"
CORE="$ROOT/core"
export PATH="$HOME/.cargo/bin:$PATH"
export WO_E2E_NODE_MODULES="${WO_E2E_NODE_MODULES:-/tmp/wo-pw/node_modules}"
[ -d "$WO_E2E_NODE_MODULES" ] || { echo "no playwright modules at $WO_E2E_NODE_MODULES" >&2; exit 2; }
cd "$ROOT" || exit 2
passed=0; failed=0; line() { printf '%-34s %s\n' "$1" "$2"; }
run() {  # run <name> <dir> <command…>
  local name="$1" dir="$2"; shift 2
  if (cd "$dir" && "$@") >"/tmp/wo-verify-$name.log" 2>&1; then passed=$((passed+1)); line "$name" "PASS"
  else failed=$((failed+1)); line "$name" "FAIL  (log: /tmp/wo-verify-$name.log)"; fi
}
# generators must be reproducible (committed .rs / icons are the source of truth)
run spec-check "$ROOT" node tools/gen-ribbon-spec.mjs --check
run icons-check "$ROOT" node tools/gen-lucide-icons.mjs --check
# host crate (ribbon-leptos)
run fmt "$RIB" cargo fmt --check
run clippy-host "$RIB" cargo clippy --lib --tests -- -D warnings
run clippy-wasm "$RIB" cargo clippy --target wasm32-unknown-unknown --lib -- -D warnings
run lib-tests "$RIB" cargo test --lib
# engine crates (the layer-2b/3 families touch wo-renderer-wasm + wo-ooxml)
run engine-fmt "$CORE" cargo fmt -p wo-renderer-wasm -p wo-ooxml --check
run engine-clippy "$CORE" cargo clippy -p wo-renderer-wasm -p wo-ooxml --lib -- -D warnings
run engine-tests "$CORE" cargo test -p wo-renderer-wasm -p wo-ooxml --lib
for sh in "$APP"/gate/*.sh; do
  stem="$(basename "$sh" .sh)"
  # common.sh is a helper (needs the probe path as $1), gaps.sh is the af `goal.done` gate
  # (exit 1 while measured gaps remain) — neither is a build check; verify.sh itself is the runner.
  [ "$stem" = verify ] && continue
  [ "$stem" = gaps ] && continue
  [ "$stem" = common ] && continue
  run "gate-$stem" "$APP" bash "gate/$stem.sh"
done
echo "----"; echo "VERIFY: $passed passed, $failed failed"
[ "$failed" -eq 0 ]
