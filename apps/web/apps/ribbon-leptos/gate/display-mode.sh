#!/usr/bin/env bash
# Gate: OPS-DISPLAY-MODE review module (Display Mode panel, Viewing refuses edits). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/display-mode.cjs
