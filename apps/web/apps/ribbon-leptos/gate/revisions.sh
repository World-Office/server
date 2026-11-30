#!/usr/bin/env bash
# Gate: REVISIONS (Collaboration ▸ Track Changes + the change walk; Home/Draw/Plugins answer
# the same commands). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/revisions.cjs
