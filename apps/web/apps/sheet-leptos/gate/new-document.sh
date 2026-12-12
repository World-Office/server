#!/usr/bin/env bash
# SHEET-LEPTOS effect probe: new-document — one control, real bus click, engine truth via woProbe.
cd "$(git rev-parse --show-toplevel)" && exec bash apps/web/apps/sheet-leptos/gate/effect-one.sh new-document
