#!/usr/bin/env bash
# Gate: COMMENTS (Collaboration ▸ Comments panel: add / resolve / delete on the engine's
# anchored comment model; References ▸ Remove toggles the panel; the painter hangs the
# anchors' Start / End / Reference marks in the left margin — pixel-proved). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/comments.cjs
