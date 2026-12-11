#!/usr/bin/env bash
# Gate: one dialog's OO contract — trunk release build + serve + dialog-contract.cjs for
# WO_DIALOG=<dialog> (the golden is apps/web/apps/ribbon-leptos/gate/dialogs/oo-contract.json;
# the probe opens the dialog by REAL clicks and writes tests/parity/dialog-contract-results.json).
#   usage:  bash apps/web/apps/ribbon-leptos/gate/dialogs.sh <dialog>
cd "$(git rev-parse --show-toplevel)" && WO_DIALOG="${1:-search}" bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/dialog-contract.cjs
