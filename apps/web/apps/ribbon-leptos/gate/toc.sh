#!/usr/bin/env bash
# Gate: TOC (References > Table of Contents / Add Text / Update Table / Mark Entry /
# Insert Index / Update Index / Table of Figures). Run from anywhere.
cd "$(git rev-parse --show-toplevel)" && bash apps/web/apps/ribbon-leptos/gate/common.sh apps/web/apps/ribbon-leptos/gate/toc.cjs
