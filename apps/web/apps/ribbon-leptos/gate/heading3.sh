#!/usr/bin/env bash
# Gate: #heading3 (Home > Styles) — the engine writes outline level 3 into the model and the
# live layout carries it (what the navigation pane and the TOC read); the measured rendering
# and persistence limits are declared.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/heading3.cjs
