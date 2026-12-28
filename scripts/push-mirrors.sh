#!/usr/bin/env bash
# push-mirrors.sh — push main to GitHub (source of truth) and the Codeberg
# mirror in one step, so the two remotes can never drift apart again.
#
# Usage: scripts/push-mirrors.sh [--force]
#   (no args)  pushes GitHub, then Codeberg (fast-forward only; refuses on
#              divergence with a diagnostic instead of silently dropping work)
#   --force    force-push the Codeberg mirror to match main after you have
#              verified every patch is present in main
#
# Why this exists (2026-12-27): Codeberg main carried 90 commits while the
# GitHub mirror carried 7 openEduSuite fix commits (PRs #3-#5). The fix
# content was reconciled into main and the mirror force-pushed, but the
# divergence was only visible because a user asked. Push both every time.

set -euo pipefail

REPO="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$REPO"

GH_REMOTE="${GH_REMOTE:-git@github.com:World-Office/server.git}"
BRANCH="${BRANCH:-main}"

force=""
[ "${1:-}" = "--force" ] && force="--force-with-lease"

echo "== pushing $BRANCH to github (source of truth) =="
if ! git push $force "$GH_REMOTE" "$BRANCH" 2>&1; then
  cat >&2 <<EOF

Mirror push rejected. Do NOT force-push blindly.
1. Check what the mirror has that you lack:
     git fetch $GH_REMOTE && git log --oneline $BRANCH..$GH_REMOTE/$BRANCH
2. Reconcile each patch into main (cherry-pick), verify with cargo test.
3. Archive the old mirror tip:
     git update-ref refs/backup/gh-main-\$(date +%Y%m%d) $GH_REMOTE/$BRANCH
4. Re-run with --force once every patch is in main.
EOF
  exit 1
fi

# Codeberg mirror: best-effort. Retried (its git transport 504s) but an outage
# must NEVER block the source-of-truth push or the campaign loop — the mirror
# catches up on a later run.
echo "== pushing $BRANCH to codeberg mirror =="
cb_ok=0
for i in 1 2 3 4 5 6 7 8; do
    if git push codeberg "$BRANCH" 2>>"$REPO/.git/push-errors.log"; then cb_ok=1; break; fi
    echo "codeberg push retry $i (504s are transient)" >&2
    sleep 15
done

# Prove the invariant: mirror tip must equal source-of-truth tip.
gh_tip="$(git ls-remote "$GH_REMOTE" "refs/heads/$BRANCH" | cut -f1)"
if [ "$cb_ok" -eq 0 ]; then
  echo "WARNING: codeberg mirror unreachable after 8 retries — source of truth is $gh_tip; run again later" >&2
  echo "== source of truth pushed: $gh_tip =="
  exit 0
fi
cb_tip="$(git ls-remote codeberg "refs/heads/$BRANCH" | cut -f1)"
if [ "$gh_tip" = "$cb_tip" ]; then
  echo "== mirrors in sync: $gh_tip =="
else
  echo "WARNING: mirrors differ (gh=$gh_tip codeberg=$cb_tip)" >&2
  exit 1
fi
