#!/usr/bin/env bash
# The word-dom done gate: user-outcome flows in a real browser + the native round-trip tests.
# The flows are the ones with a check manifest (gate/<flow>.labels) — a flow without a manifest is not
# a gate fact. Exit status is non-zero when ANY flow or test fails — the gate never rounds a failure up.
set -u
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"
[ -n "${WO_E2E_NODE_MODULES:-}" ] || { [ -d /tmp/wo-pw/node_modules/@playwright/test ] && export WO_E2E_NODE_MODULES=/tmp/wo-pw/node_modules; }

rc=0
# `common.sh` resolves its probe relative to the repository root.
HERE="$(git rev-parse --show-prefix)"
for labels in *.labels; do
  flow=${labels%.labels}
  [ -f "$flow.cjs" ] && { bash "$(pwd)/common.sh" "$HERE$flow.cjs" 2>&1 | grep 'FAIL\|FLOW\|error\[\|gate:'; r=${PIPESTATUS[0]}; } || { echo "FLOW $flow: no flow file yet"; r=1; }
  [ "$r" -ne 0 ] && rc=1
done

for test in model_roundtrip roundtrip; do
  rustup run stable cargo test --manifest-path ../Cargo.toml --test "$test" 2>&1 \
    | grep 'test result\|FAILED\|panicked'
  r=${PIPESTATUS[0]}
  [ "$r" -ne 0 ] && rc=1
done

echo "GATE word-dom: $([ "$rc" -eq 0 ] && echo OK || echo FAILED)"
exit "$rc"
