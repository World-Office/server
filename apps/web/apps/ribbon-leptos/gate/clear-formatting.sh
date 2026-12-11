#!/usr/bin/env bash
# Gate: #clear-formatting (Home > Font) — bold/italic/underline/strikethrough really land on the
# selection (the engine's runfmt), the clear really resets all of them, and the text survives.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/clear-formatting.cjs
