#!/usr/bin/env bash
# Gate: PARA-TEXT (Home > Paragraph > Change Case, Multilevel List, Text Direction). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/text-ops.cjs
