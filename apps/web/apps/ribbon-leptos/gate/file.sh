#!/usr/bin/env bash
# Gate: FILE (the File menu: Open / Save docx through Doc::open / Doc::to_docx, plus textFromFile picker).
# Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/file.cjs
