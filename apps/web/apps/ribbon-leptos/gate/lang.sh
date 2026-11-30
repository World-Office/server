#!/usr/bin/env bash
# Gate: LANG — Home/Plugins ▸ Language and Draw ▸ Language (setDocumentLanguage, a display
# value ops/lang.rs keeps), Insert ▸ Drop Cap (an honest refusal) and Layout ▸ Columns / Line
# Numbers / Hyphenation (not available, with their reasons). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/lang.cjs
