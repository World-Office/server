#!/usr/bin/env bash
# Gate: HEADERS (Header & Footer family + Watermark). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/headers.cjs
