# Release v1.0.0 withdrawal — evidence and disposition (2026-12-29)

Task X22-TAG. This file is the measured record for the withdrawal of the
`v1.0.0` tag and its GitHub Release. The correction of the false claims
themselves is already on `main` (2026-12-28): `CHANGELOG.md` carries the
"v1.0.0 — WITHDRAWN" section and the Release is retitled
"v1.0.0 — WITHDRAWN (do not install)". What this record covers is the
remaining remote state: the tag and the "Latest" marker.

## Evidence (quoted, committed before any destructive step)

The v1.0.0 tag -> commit `a830e962` (2026-12-06), **540 commits behind
main**, 22 days BEFORE the X1-X11 completion block (see `CHANGELOG.md`,
"v1.0.0 — WITHDRAWN 2026-12-28"). Two headline claims did not survive
measurement: "parity rig at 0 command gaps" (X11 measures TOTAL gaps = 4:
sheet 1, presentation 2, visio 1) and "ODT as the standard format" (keep-rate
15/94 at tag time; 57/94 after X6). A real v1.0.0 requires X23 (advisory
containment), X24 (auth audit) and X15's verdict — this task REMOVES a false
claim and must not add a new one.

## Measured pre-state (commands run 2026-12-29, before any change)

| probe | result |
| --- | --- |
| `git ls-remote --tags origin \| grep v1` | `4ef67179e…  refs/tags/v1.0.0` (annotated), peeled `a830e96227…` — tag LIVE on the remote |
| `curl -s …/repos/World-Office/server/releases/latest` | `id 471570585`, `tag_name v1.0.0`, `name "v1.0.0 — WITHDRAWN (do not install)"`, `draft: false`, `prerelease: false`, `published_at 2026-12-06T21:56:04Z` — GitHub **still serves the withdrawn release as Latest**; it is the repo's ONLY release |
| `gh release list` / `gh release view v1.0.0` | exit **4**, "not logged into any GitHub hosts"; no `GH_TOKEN`/`GITHUB_TOKEN` in the environment — the `gh` release API is unreachable from this worktree |
| `git push --dry-run origin :refs/tags/v1.0.0` | rc=0, GitHub would accept the deletion — **git push credentials exist; only the gh CLI scope is missing** |

## Disposition plan (destructive op AFTER this evidence commit)

1. **Tag** — delete the remote tag: `git push origin :refs/tags/v1.0.0`
   (the honest reading: it marks nothing that ships today), then delete the
   local tag, then VERIFY with `git ls-remote --tags origin` that the remote
   changed.
2. **Release / "Latest" marker** — un-setting Latest
   (`gh release edit v1.0.0 --latest=false`) and deleting the Release both
   require the `gh` API, which is **refused** in this environment (exit 4,
   no token). Per the acceptance criteria, a refused step is recorded as the
   finding rather than faked. Post-deletion state of `releases/latest` will
   be measured and quoted in the verification section below.
3. **No new tag** — none will be created.

## Verification (filled in after the destructive step)

Pending — this section is completed by the follow-up commit that records the
measured post-state.
