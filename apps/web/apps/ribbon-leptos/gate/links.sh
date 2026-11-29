#!/usr/bin/env bash
# Gate: LINKS (Insert > Link and Insert > Bookmark). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/links.cjs
