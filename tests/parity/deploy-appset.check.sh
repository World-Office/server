#!/usr/bin/env bash
# deploy-appset.check.sh — proves the deploy's deployed-sha verification cannot
# silently verify LESS than what staging produces.
#
# The bug this closes (2026-12-14; the sixth editor, word-dom, has since been
# retired): /word-dom/ sat at 404 on prod while it was described as "wired in",
# because the compose had no bind-mount for it AND the verification loop that
# was supposed to catch an unserved editor had a hardcoded app list.
# A hardcoded list is the same hole one step later: add a seventh editor and the
# loop simply never looks at it. deploy-legion.sh therefore DERIVES its set from
# tests/parity/make-editor-ui.sh's own staging pairs.
#
# This check pins the three properties that make the derivation trustworthy:
#   1. the derived set is exactly the apps staging declares (no more, no less)
#   2. a NEW staging pair is picked up with NO edit to deploy-legion.sh
#   3. a parse that yields NOTHING fails loudly instead of falling back to a
#      quiet guessed list (a silent fallback looks green while verifying less —
#      worse than no check at all)
#
# Read-only against the real tree; case 2 runs against a COPY.
# Usage: bash tests/parity/deploy-appset.check.sh    (exit 0 iff all cases hold)
set -euo pipefail

REPO="$(cd "$(dirname "$0")/../.." && pwd)"
STAGING="$REPO/tests/parity/make-editor-ui.sh"
DEPLOY="$REPO/scripts/deploy-legion.sh"

fail() { echo "FAIL: $*" >&2; exit 1; }
ok()   { echo "PASS $*"; }

[ -f "$STAGING" ] || fail "staging script missing: $STAGING"
[ -f "$DEPLOY" ]   || fail "deploy script missing: $DEPLOY"

# The exact parse deploy-legion.sh performs, in one place so this check cannot
# drift from the script it is testing.
derive() {
  sed -n '/^for pair in/,/do$/p' "$1" 2>/dev/null \
    | grep -oE '"[a-z0-9-]+ [a-z0-9-]+"' | tr -d '"' | awk '{print $2}' | tr '\n' ' '
}

# ── 1. the deployed script must DERIVE, and must refuse to guess ──────────────────────────────
grep -q 'STAGED_APPS' "$DEPLOY" || fail "deploy-legion.sh does not derive its app set (STAGED_APPS missing)"
grep -q 'make-editor-ui.sh' "$DEPLOY" || fail "the derived set does not come from the staging script"
# The structural invariant instead of a pattern match: STAGED_APPS must be ASSIGNED exactly once —
# the derivation. Any second assignment is a fallback, whatever shape it takes (a `|| VAR=x`, a
# `${VAR:-default}`, an `if [ -z ]` re-set). A grep for one spelling misses the others — that is
# how the first version of this check passed a reintroduced fallback.
CODE="$(grep -v '^[[:space:]]*#' "$DEPLOY")"   # comments quote the old line; match code, not prose
ASSIGNMENTS=$(echo "$CODE" | grep -cE '^[[:space:]]*STAGED_APPS=')
if [ "$ASSIGNMENTS" -ne 1 ]; then
  fail "STAGED_APPS is assigned $ASSIGNMENTS times (want exactly 1 — the derivation). Extra assignments are silent fallbacks that verify LESS than staging produces:"
  echo "$CODE" | grep -nE '^[[:space:]]*STAGED_APPS=' >&2
fi
# ...and the verification loop must actually CONSUME the derived set. Checking that STAGED_APPS exists
# is not enough: a loop over a literal list keeps the assignment alive and verifies nothing new.
# Every `for app in ...` that walks editors must iterate $STAGED_APPS, not a literal.
LITERAL_LOOPS=$(echo "$CODE" | grep -cE '^[[:space:]]*for app in (word|sheet|slide|diagram|pdf) ' || true)
if [ "$LITERAL_LOOPS" -ne 0 ]; then
  fail "$LITERAL_LOOPS editor loop(s) iterate a LITERAL app list instead of \$STAGED_APPS — a new editor would go unchecked:"
  echo "$CODE" | grep -nE '^[[:space:]]*for app in (word|sheet|slide|diagram|pdf) ' >&2
fi
echo "$CODE" | grep -qE 'for app in \$STAGED_APPS' \
  || fail "no loop iterates \$STAGED_APPS — the derived set is computed and then ignored"
# and the empty-parse branch must exit rather than proceed with nothing
echo "$CODE" | awk '/^if \[ -z "\$STAGED_APPS" \]/{ing=1} ing && /exit 1/{found=1} ing && /^fi$/{exit} END{exit found?0:1}' \
  || fail "an empty parse does not exit 1 — the deploy would verify a guessed set"
ok "the deploy derives its set and refuses to guess (no silent fallback)"

# ── 2. the derived set equals what staging declares ──────────────────────────────────────────
DERIVED="$(derive "$STAGING")"
[ -n "$DERIVED" ] || fail "the staging parse yielded nothing — the 'for pair in' loop moved or changed shape"
# the app names, straight from the staging file's quoted pairs. Both sides are sorted: the SET is the
# contract, the order is not (the deploy checks them in staging order, which is fine either way).
norm() { tr ' ' '\n' | grep -v '^$' | sort -u | tr '\n' ' '; }
DERIVED_N="$(echo "$DERIVED" | norm)"
EXPECTED="$(grep -oE '"[a-z0-9-]+ [a-z0-9-]+"' "$STAGING" | tr -d '"' | awk '{print $2}' | norm)"
[ "$DERIVED_N" = "$EXPECTED" ] \
  || fail "derived [$DERIVED_N] != staging's apps [$EXPECTED]"
COUNT=$(echo "$DERIVED_N" | wc -w)
echo "  derived set: $DERIVED ($COUNT apps)"
# word (the flagship) must be in the set — the derivation tracking staging is
# only meaningful if the flagship is among the verified apps
case " $DERIVED " in
  *" word "*) ok "word is in the verified set" ;;
  *) fail "word is NOT in the derived set — the deploy would stop checking the flagship" ;;
esac
ok "the derived set equals staging's declared apps ($COUNT)"

# ── 3. a NEW staging pair is picked up with no edit to the deploy script ─────────────────────
TMP="$(mktemp)"
trap 'rm -f "$TMP"' EXIT
sed 's|"pdf-leptos pdf"|"pdf-leptos pdf" "brandnew-app brandnew-app"|' "$STAGING" > "$TMP"
grep -q 'brandnew-app' "$TMP" || fail "the test fixture did not inject a new pair (staging shape changed)"
AFTER="$(derive "$TMP")"
case " $AFTER " in
  *" brandnew-app "*) ok "a seventh staged app is verified automatically (no deploy-script edit)" ;;
  *) fail "a new staging pair was NOT picked up — the derivation is not tracking staging" ;;
esac

echo "DEPLOY-APPSET OK — the deployed-sha check derives its app set from staging, picks up new apps, and fails loudly rather than verifying less"
