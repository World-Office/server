#!/usr/bin/env bash
# Gate: FIELDS (Insert > Field dialog and Insert > Page Number). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/fields.cjs
