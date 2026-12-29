# The safe deploy path — `scripts/deploy-legion.sh`

Measured 2026-12-29: `scripts/deploy-legion.sh` staged all six wasm editors,
built the docserver image, flipped the compose containers and verified the live
endpoints — with **no dry-run mode** and **no confirmation gate**. Automating
that (to clear a stale-deploy item) without a safe path first is how a homelab
becomes an outage. This page documents the safe path that now fronts the
script: dry-run first, explicit flag for the real run, and a post-deploy
verification that makes "deployed" mean deployed.

## The three modes

| invocation | what happens | touches production? |
| --- | --- | --- |
| `scripts/deploy-legion.sh --dry-run` | resolves the whole plan (staged-app set, image-build decision, compose wiring deltas, flip target, AI-key resolution) and verifies the staged tree | **no** — no container op, no compose write, no symlink flip, nothing written outside `/tmp` |
| `scripts/deploy-legion.sh --dry-run --stage` | the same, plus the real (minutes-long) wasm staging and the docserver image build | **no** — still zero production mutation |
| `scripts/deploy-legion.sh` (no flag) | **refuses**, exit 2 | no |
| `scripts/deploy-legion.sh --apply` | the real deploy: stage → verify staged → flip → image (only when the server changed) → compose wiring → stack up → live verification | yes — this is the owner's explicit step |

There is no prompt, on purpose: a campaign and CI run non-interactively, so
the gate is an explicit flag on the command line, not a keystroke.
`--dry-run` and `--apply` are mutually exclusive; every other argument is
refused. `.github/workflows/deploy-legion.yml` (automated deploys) must pass
`--apply` explicitly — until it does, an automated trigger refuses in the
script's mode gate, which is the intended behavior, not a regression.

## Post-deploy verification — "deployed" means deployed

A `--apply` run asserts the deployed bundle against the staged tree twice:

1. **Cheap poll while the stack comes up** (60 x 2 s): every live
   `/<app>/build-info.json` must **byte-equal** the staged file — which
   asserts both `sha` **and** `builtAt`, not just the sha.
2. **Authoritative comparison**: every staged file (wasm, js, css, html,
   fonts; dotfiles excepted — `.trunk-lock` is build tooling, not the served
   surface) is fetched from the live server and byte-compared
   (`cmp`, binary-safe through a temp file). Any difference or unreachable
   file prints a `MISMATCH` line naming the file and both hashes and fails
   the deploy loudly with a non-zero exit.

The staged tree is also verified *before* anything points at it (same
`verify_staged_tree` check the dry-run runs), so a half-staged bundle can
never become the served one.

```console
$ bash scripts/deploy-legion.sh --dry-run
== deploy --dry-run: plan for b394ef451 ==
mode: --dry-run — containers untouched, compose file untouched,
      editor-ui symlink untouched, nothing outside /tmp written.
staging: would run make-editor-ui.sh for:word sheet slide diagram pdf word-dom  into /tmp/editor-ui-b394ef451
flip: /home/weiss/editor-ui-latest currently -> editor-ui-fa1d3a44; --apply would point it at editor-ui-b394ef451
image build: server-side paths changed since f174bbdb
compose: ai-env, dataprovider-url, word-dom-mount and version-pin all present — nothing to edit
verify: no staged tree for b394ef451 yet (/tmp/editor-ui-b394ef451 or /home/weiss/editor-ui-b394ef451 missing) —
        a real run stages it first; add --stage to rehearsal the staging + this check
dry-run complete: no container was touched, no compose edit, no flip.
```

(Measured 2026-12-29 on legion: the dry run above completed in 0.03 s with
exit 0; prod was serving `editor-ui-fa1d3a44` at the time and still is
afterwards — the dry run flips nothing.)

## Testing overrides

The host paths are overridable so the script can be exercised off-legion
(the same env vars `scripts/rollback-legion.sh` honours):

```sh
WO_EDITOR_UI_ROOT=/tmp/wo-test-home \
WO_EDITOR_UI_HISTORY=/tmp/wo-test-home/.editor-ui-history \
WO_COMPOSE_DIR=/tmp/wo-test-compose \
bash scripts/deploy-legion.sh --dry-run
```

## The way back

`scripts/rollback-legion.sh` — the symlink flip in reverse plus the docserver
restart, with its own `--dry-run` and a live verification that the previous
bundle is serving. Deploy history (`$ROOT/.editor-ui-history`) is appended by
every deploy and every rollback, so "previous" is resolved from fact, not
guessed from mtimes.
