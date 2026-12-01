#!/usr/bin/env bash
# Gate: REVISIONS (Collaboration ▸ Track Changes + the change walk; Home/Draw/Plugins answer
# the same commands). The probe asserts the commands AND the render: the painter underlines
# insertions / strikes deletions from the model's RevisionMarker spans (getImageData). Run
# from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/revisions.cjs
