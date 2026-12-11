#!/usr/bin/env bash
# Gate: #insert-hyperlink (References > Links, command `link`) — the References tab's route into
# the Link dialog: the link lands on the selected word in the model and paints link blue.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/insert-hyperlink.cjs
