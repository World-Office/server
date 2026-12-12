#!/usr/bin/env bash
# SHEET-LEPTOS effect probe: number-format — one control, real bus click, engine truth via woProbe.
cd "$(git rev-parse --show-toplevel)" && exec bash apps/web/apps/sheet-leptos/gate/effect-one.sh number-format
