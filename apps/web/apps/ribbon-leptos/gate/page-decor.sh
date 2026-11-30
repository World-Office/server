#!/usr/bin/env bash
# Gate: PAGE_DECOR (page background / theme colors / SdtMarker content controls / breaks panel).
# Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/page-decor.cjs
