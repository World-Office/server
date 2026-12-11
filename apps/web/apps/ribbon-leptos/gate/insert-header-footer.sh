#!/usr/bin/env bash
# Gate: #insert-header-footer (Insert > Header & Footer, command `editHeader`) — the Insert
# tab's route into the header editor: the typed header lands in body.header and paints in the
# band above the content box.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/insert-header-footer.cjs
