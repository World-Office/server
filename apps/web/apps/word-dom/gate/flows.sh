#!/usr/bin/env bash
# The word-dom done gate: user-outcome flows in a real browser + the native round-trip tests.
# Exit status is non-zero when ANY flow or test fails — the gate never rounds a failure up.
set -u
cd "$(dirname "$0")"
export PATH="$HOME/.cargo/bin:$PATH"

rc=0
# `common.sh` resolves its probe relative to the repository root.
HERE="$(git rev-parse --show-prefix)"
for flow in gui letter report table paste mark; do
  bash "$(pwd)/common.sh" "$HERE$flow.cjs" 2>&1 | grep 'FAIL\|FLOW\|error\[\|gate:'
  r=${PIPESTATUS[0]}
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
