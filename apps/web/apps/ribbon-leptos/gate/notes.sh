#!/usr/bin/env bash
# Gate: NOTES (References > Footnote / Endnote). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/notes.cjs
