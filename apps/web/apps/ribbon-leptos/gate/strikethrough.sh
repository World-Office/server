#!/usr/bin/env bash
# Gate: #strikethrough (Home > Font, command `strike`) — the toggle really writes/clears the
# engine run property (runfmt + model), and the measured rendering limit is declared.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/strikethrough.cjs
