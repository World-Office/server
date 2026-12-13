#!/usr/bin/env bash
# Task acceptance for word-dom: a task is accepted when its own flow passes WITH every check named in
# gate/<flow>.labels (the manifest is the contract — the gate owner commits it, tasks never edit it),
# every other flow still reads as on the base branch, and nothing under gate/ was loosened.
#   bash apps/web/apps/word-dom/gate/accept.sh <flow>   (from anywhere inside the repository)
#   bash apps/web/apps/word-dom/gate/accept.sh --all    (the campaign's done gate, on the base branch)
# Manifest grammar: one full check label per line; "#" starts a comment; "~<label>" is a known failure
# that is tolerated until the gate owner drops the "~". A manifest whose flow is not written yet waits.
# Exit 0 = accepted. A rejection is printed as "ACCEPT <flow>: REJECTED — <reason>".
# This script belongs to the gate owner, not to the task it judges: tasks do not edit it.
set -u
cd "$(git rev-parse --show-toplevel)" || exit 2
export PATH="$HOME/.cargo/bin:$PATH"
# legion's Playwright checkout (af gates may not inherit WO_E2E_NODE_MODULES); local runs use server/tests.
[ -n "${WO_E2E_NODE_MODULES:-}" ] || { [ -d /tmp/wo-pw/node_modules/@playwright/test ] && export WO_E2E_NODE_MODULES=/tmp/wo-pw/node_modules; }
G=apps/web/apps/word-dom/gate
BASE=${WO_ACCEPT_BASE:-leptos-port}
ALL=false
if [ "${1:-}" = --all ]; then ALL=true; FLOW=--all; else FLOW=${1:?usage: accept.sh <flow> | accept.sh --all}; fi
fail() { echo "ACCEPT $FLOW: REJECTED — $*" >&2; exit 1; }

# judge <flow> <own 1|0>: every required check is PASS; no check fails unless its manifest says "~".
judge() {
  local f=$1 own=$2 out rc label pass
  if [ ! -f "$G/$f.cjs" ]; then
    [ "$own" = 0 ] && [ "$ALL" = false ] && { echo "flow $f: not written yet (its manifest waits)"; return; }
    fail "no flow gate/$f.cjs"
  fi
  out=$(bash "$G/common.sh" "$G/$f.cjs" 2>&1); rc=$?
  if [ "$own" = 1 ]; then echo "$out" | grep -E "^FAIL|^FLOW|^gate:|^PASS $f:"; else echo "$out" | grep -E "^FAIL|^FLOW|^gate:"; fi
  [ "$rc" -lt 2 ] || fail "flow $f could not run (exit $rc): $(echo "$out" | grep '^gate:' | head -n 1)"
  while IFS= read -r label; do
    [ -n "$label" ] || continue; [ "${label:0:1}" = "#" ] && continue; [ "${label:0:1}" = "~" ] && continue
    pass=false
    while IFS= read -r line; do
      # A check prints `PASS <label>` or `PASS <label> — <detail>`.
      { [ "$line" = "PASS $label" ] || [ "${line%% — *}" = "PASS $label" ]; } && { pass=true; break; }
    done <<<"$(echo "$out" | grep '^PASS ')"
    $pass || fail "required check not passed: $label"
  done < "$G/$f.labels"
  while IFS= read -r line; do
    [ -n "$line" ] || continue
    label=${line#FAIL }; label=${label%% — *}
    { [ "$own" = 1 ] || ! grep -qxF "~$label" "$G/$f.labels"; } && fail "check failed in flow $f: $label"
  done <<<"$(echo "$out" | grep '^FAIL ')"
  [ "$own" = 0 ] || [ "$rc" -eq 0 ] || fail "flow $f exits $rc"
}

if $ALL; then
  for m in "$G"/*.labels; do judge "$(basename "$m" .labels)" 0; done
  echo "ACCEPT --all: OK"; exit 0
fi

[ -f "$G/$FLOW.cjs" ] || fail "no flow gate/$FLOW.cjs"
[ -f "$G/$FLOW.labels" ] || fail "no check manifest gate/$FLOW.labels (the gate owner writes it)"

# On the base branch itself there is no task diff to judge. A task runs in a worktree on its own branch.
on_base=false; [ "$(git rev-parse --abbrev-ref HEAD)" = "$BASE" ] && on_base=true
if ! $on_base; then
mb=$(git merge-base HEAD "$BASE") || fail "no merge-base with $BASE"
[ -n "$(git diff --name-only "$mb" HEAD)" ] || fail "empty diff against $BASE"

# 1. Gate checks only ever grow: the task's own flow file (added, or grown if it exists) and additions
#    to lib.cjs — nothing else under gate/ (no check is edited by the task it judges; no manifest is
#    rewritten; flows.sh is not a task's because it discovers the manifests).
for f in $(git diff --name-only "$mb" HEAD -- "$G"); do
  case "$f" in
    "$G/$FLOW.cjs" | "$G/lib.cjs") ;;
    *) fail "$f: only $FLOW.cjs and additions to lib.cjs under gate/ are a task's to change" ;;
  esac
done
for file in lib.cjs "$FLOW.cjs"; do
  git cat-file -e "$mb:$G/$file" 2>/dev/null || continue
  lost=$(git diff "$mb" HEAD -- "$G/$file" | grep -E '^-' | grep -vE '^--- ')
  [ -z "$lost" ] || fail "gate/$file lost lines — helpers and checks are only ever added: $(echo "$lost" | head -n 2 | tr '\n' ' ')"
done
fi

# 2. The task's own flow.
judge "$FLOW" 1

# 3. Every other manifest's flow reads as on $BASE.
for m in "$G"/*.labels; do
  f=$(basename "$m" .labels); [ "$f" = "$FLOW" ] && continue
  judge "$f" 0
done
echo "ACCEPT $FLOW: OK"
