# Gate baseline — verified after the Cloud tab landed

Regression-proof record for the ribbon chrome gates on `leptos-port`. The
Online/Cloud tab (`f1c7cbc8` CR-CONTEXT, `bd3843d5` CR-COMMANDS) renders only
in a WOPI boot (`when: ctx.isWopi` at tab AND control level, see
`src/ribbon/tabbar.rs`), so a plain browser-gate boot never renders it — the
static census counts must not move. Verified 2026-12-08 against HEAD
`73bb8734` (CR-COMMANDS), i.e. the first state carrying the cloud tab:

| gate | result | expected baseline |
|---|---|---|
| `gate/view.sh` | 54 PASS / 0 FAIL | 54 / 0 |
| `gate/tabbar.sh` | 64 PASS / 0 FAIL | 64 / 0 |
| `gate/sweep.sh` | 202 PASS / 0 FAIL | 202 / 0 |
| `gate/theme.sh` | 18 PASS / 0 FAIL (`THEME: 0 failed`) | 18 / 0 |
| `tests/parity/parity-report.sh` | `TOTAL gaps=0 across 5 editors` | gaps=0 |
| `cargo test --lib` (in-crate) | 284 passed, 0 failed | all green |

All counts EXACTLY match the pre-cloud-tab baseline (`f2600e1c`): the
isWopi-gated tab is invisible to every static gate, so no gate expectation was
updated. The 12 gates with pre-existing FAILs (review, insert-text,
display-mode, lang, page-decor, shapes, editor, port-fixes, deco,
docroundtrip, font, headers, text-ops, ai-roundtrip, fields) are stale
expectations for ops that came alive — NOT chrome, out of scope here, do not
"fix" them in chrome campaigns.

## Reproduce

```sh
export PATH="$HOME/.cargo/bin:$HOME/.rustup/bin:$PATH"
export WO_E2E_NODE_MODULES=/tmp/wo-pw/node_modules
bash scripts/build-editor-wasm.sh ribbon-leptos /tmp/ui-check
/usr/bin/python3 -m http.server 8800 --bind 127.0.0.1 --directory /tmp/ui-check &
for g in view tabbar sweep theme; do bash gate/$g.sh; done   # counts ^PASS/^FAIL
bash tests/parity/parity-report.sh                            # TOTAL gaps=0
```

Gates are judged on OUTPUT (`^PASS`/`^FAIL` lines, summary lines), never on
exit codes.
