#!/usr/bin/env bash
# Gate: #outdent (Home > Paragraph) — the list level really steps down in the engine and the
# laid-out marker follows; the plain-paragraph edge is the measured honest no-op.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/outdent.cjs
