#!/usr/bin/env bash
# Publish the Leptos ribbon demo (https://world-office.graphwiz.ai/demo/wo/) from the newest
# commit of a branch. Run by the systemd user timer wo-demo-deploy.timer every 5 minutes.
#
# Never touches a developer checkout: the commit is built in its own detached worktree
# ($WO_DEMO_BUILD), so campaigns / af merges are unaffected and nothing is ever reset — the
# two sins of the removed wo-demo-sync. Writes ONLY wo-website/demo/wo/ on the website host
# (a directory bind mount: live at once). Prod /word/ (editor-ui-latest) is not its business
# (ADR-F1: frozen React until WOPI).
#
#   WO_DEMO_SRC     source repo                 (default ~/git/World-Office/server)
#   WO_DEMO_BRANCH  branch whose tip ships       (default main — the verified promotion point)
#   WO_DEMO_BUILD   detached build worktree      (default ~/git/wo-demo-build; keeps target/)
#   WO_DEMO_HOST    rsync target host            (default weiss@192.168.42.20)
#   WO_DEMO_DIR     target dir on the host       (default /home/weiss/git/wo-website/demo/wo)
#   WO_DEMO_STATE   stamp dir                    (default ~/.local/state/wo-demo-deploy)
#   WO_DEMO_APP     app directory to build       (default apps/web/apps/ribbon-leptos)
#   WO_DEMO_URL     public URL prefix            (default /demo/wo/)
#   WO_DEMO_COPY    "repo/path:name ..." extra files copied into dist/ (default none)
#
# A failure (build, host unreachable) leaves the stamp untouched, so the next tick retries.
# The deployed revision is public: curl https://world-office.graphwiz.ai/demo/wo/build-info.json
set -euo pipefail
SRC=${WO_DEMO_SRC:-$HOME/git/World-Office/server}; BRANCH=${WO_DEMO_BRANCH:-main}
BUILD=${WO_DEMO_BUILD:-$HOME/git/wo-demo-build}; HOST=${WO_DEMO_HOST:-weiss@192.168.42.20}
DIR=${WO_DEMO_DIR:-/home/weiss/git/wo-website/demo/wo}; STATE=${WO_DEMO_STATE:-$HOME/.local/state/wo-demo-deploy}
export PATH="$HOME/.cargo/bin:$PATH"
APP=${WO_DEMO_APP:-apps/web/apps/ribbon-leptos}; URL=${WO_DEMO_URL:-/demo/wo/}

rev=$(git -C "$SRC" rev-parse --verify -q "$BRANCH^{commit}") || { echo "no such branch: $BRANCH" >&2; exit 1; }
mkdir -p "$STATE"
[ "$(cat "$STATE/deployed.rev" 2>/dev/null)" = "$rev" ] && exit 0          # already live

if [ -d "$BUILD" ]; then
  git -C "$BUILD" checkout -q --detach "$rev" && git -C "$BUILD" clean -fdq -e target
else
  git -C "$SRC" worktree add -q --detach "$BUILD" "$rev"
fi
rm -rf "$BUILD/$APP/dist"
(cd "$BUILD/$APP" && trunk build --release --public-url "$URL")
for pair in ${WO_DEMO_COPY:-}; do cp "$BUILD/${pair%%:*}" "$BUILD/$APP/dist/${pair##*:}"; done
printf '{"sha":"%s","builtAt":"%s","source":"%s tools/deploy-demo.sh (trunk release of %s %s, public-url %s)"}\n' \
  "${rev:0:8}" "$(date -u +%FT%TZ)" "$HOSTNAME" "$BRANCH" "${rev:0:8}" "$URL" > "$BUILD/$APP/dist/build-info.json"

# ponytail: in-place rsync --delete — a ~2 s window where index.html and hashed assets may
# mismatch for a client loading right then. Swap a symlink demo/wo -> wo-<sha> if it matters.
rsync -a --chmod=D755,F644 --delete --exclude=.trunk-lock "$BUILD/$APP/dist/" "$HOST:$DIR/"
echo "$rev" > "$STATE/deployed.rev"
echo "deployed ${rev:0:8} ($BRANCH) -> $HOST:$DIR"
