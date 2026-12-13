#!/usr/bin/env bash
# Task acceptance for word-dom: a task is accepted when its own flow passes WITH every check named in
# gate/<flow>.labels (the manifest is the contract — the gate owner commits it, tasks never edit it),
# the other flows still read exactly as on the base branch, and nothing under gate/ was loosened.
#   bash apps/web/apps/word-dom/gate/accept.sh <flow>        (from anywhere inside the repository)
# Exit 0 = accepted. A rejection is printed as "ACCEPT <flow>: REJECTED — <reason>".
# This script belongs to the gate owner, not to the task it judges: tasks do not edit it.
set -u
cd "$(git rev-parse --show-toplevel)" || exit 2
export PATH="$HOME/.cargo/bin:$PATH"
# legion's Playwright checkout (af gates may not inherit WO_E2E_NODE_MODULES); local runs use server/tests.
[ -n "${WO_E2E_NODE_MODULES:-}" ] || { [ -d /tmp/wo-pw/node_modules/@playwright/test ] && export WO_E2E_NODE_MODULES=/tmp/wo-pw/node_modules; }
G=apps/web/apps/word-dom/gate
FLOW=${1:?usage: accept.sh <flow>}
BASE=${WO_ACCEPT_BASE:-leptos-port}
fail() { echo "ACCEPT $FLOW: REJECTED — $*" >&2; exit 1; }

[ -f "$G/$FLOW.cjs" ] || fail "no flow gate/$FLOW.cjs"
[ -f "$G/$FLOW.labels" ] || fail "no check manifest gate/$FLOW.labels (the gate owner writes it)"
# On the base branch itself (the campaign's done gate) there is no task diff to judge — only the
# flows and the manifests are. A task runs in a worktree on its own branch.
on_base=false; [ "$(git rev-parse --abbrev-ref HEAD)" = "$BASE" ] && on_base=true
if ! $on_base; then
mb=$(git merge-base HEAD "$BASE") || fail "no merge-base with $BASE"
[ -n "$(git diff --name-only "$mb" HEAD)" ] || fail "empty diff against $BASE"

# 1. Gate checks only ever grow: the task's own flow file, additions to lib.cjs and flows.sh — and
#    nothing else under gate/ (no check is edited by the task it judges; no manifest is rewritten).
for f in $(git diff --name-only "$mb" HEAD -- "$G"); do
  case "$f" in
    "$G/$FLOW.cjs" | "$G/lib.cjs" | "$G/flows.sh") ;;
    *) fail "$f: only $FLOW.cjs, lib.cjs and flows.sh under gate/ are a task's to change" ;;
  esac
done
lost=$(git diff "$mb" HEAD -- "$G/lib.cjs" | grep -E '^-' | grep -vE '^--- ')
[ -z "$lost" ] || fail "gate/lib.cjs lost lines — helpers may only be added: $(echo "$lost" | head -n 2 | tr '\n' ' ')"
fi

# 2. The task's own flow: exit 0, and every required check printed as PASS.
out=$(bash "$G/common.sh" "$G/$FLOW.cjs" 2>&1); rc=$?
echo "$out" | grep -E "^FAIL|^FLOW|^PASS $FLOW:|^gate:"
[ "$rc" -eq 0 ] || fail "flow $FLOW exits $rc"
while IFS= read -r label; do
  [ -n "$label" ] || continue
  # A check prints `PASS <label>` or `PASS <label> — <detail>`.
  pass=false
  while IFS= read -r line; do
    { [ "$line" = "PASS $label" ] || [ "${line%% — *}" = "PASS $label" ]; } && { pass=true; break; }
  done <<<"$out"
  $pass || fail "required check not passed: $label"
done < "$G/$FLOW.labels"

# 3. The other flows read as on $BASE: letter, report, table, gui and mark pass; paste keeps at most
#    its two known Phase-2 failures (rich HTML paste) and gains none.
for f in gui letter report table paste mark; do
  [ "$f" = "$FLOW" ] && continue
  out=$(bash "$G/common.sh" "$G/$f.cjs" 2>&1); rc=$?
  echo "$out" | grep -E '^FAIL|^FLOW'
  if [ "$f" = paste ]; then
    while IFS= read -r line; do
      label=${line#FAIL }; label=${label%% — *}
      case "$label" in
        "paste: bold from the web page is kept" | "paste: the link from the web page is kept") ;;
        *) fail "new failure in $f: $label" ;;
      esac
    done <<<"$(grep '^FAIL ' <<<"$out")"
    [ "$rc" -eq 0 ] || [ "$rc" -eq 1 ] || fail "flow $f exits $rc"
  else
    [ "$rc" -eq 0 ] || fail "regression: flow $f exits $rc"
  fi
done
echo "ACCEPT $FLOW: OK"
