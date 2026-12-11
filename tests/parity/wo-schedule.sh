#!/usr/bin/env bash
# wo-schedule.sh — queue the OPEN roadmap points as SEQUENTIAL af campaigns.
# All server-repo campaigns merge into the same leptos-port branch -> they MUST run
# one after another (concurrent = worktree/merge collisions). Each campaign only
# starts after the previous one's done gate is green on the merged tree.
# USER DIRECTIVE 2026-12-06: Android + desktop editor DEFERRED INDEFINITELY — the
# chain is CLOUD-FOCUSED (BEH-29 measurement, chart 3D engine, then the cloud
# surfaces: plugin store, auth, collab durability, helm self-host).
#
#   bash wo-schedule.sh [--dry-run] [--from <name>] [--only <name>]
#
# The done gate for each campaign is its OWN goal.done command (run verbatim from tasks.json)
# — the single source of truth, exactly what af itself executed.
# HUMAN-GATE (never auto-run; printed at the end): the v1.0.0 TAG + desktop publish.
set -uo pipefail
DRY=0; FROM=""; ONLY=""
while [ $# -gt 0 ]; do case "$1" in
  --dry-run) DRY=1;; --from) FROM="$2"; shift;; --only) ONLY="$2"; shift;; *) echo "unknown arg $1" >&2; exit 2;; esac; shift; done
export PATH="$HOME/.cargo/bin:$HOME/.rustup/bin:$PATH"
SERVER=/home/weiss/git/World-Office/server-leptos-port
HARNESS=/home/weiss/git/World-Office/wo-test-harness
CAMPS=$HOME/.local/share/agentflow/campaigns
LOG=/tmp/wo-schedule.log
STATE=/tmp/wo-schedule.state
log() { echo "$(date +%m-%d\ %H:%M:%S) $*" | tee -a "$LOG"; }

# ── the chain (order = measurement first, then engine depth, then cloud surfaces) ──
# USER DIRECTIVE 2026-12-06: defer Android + desktop editor indefinitely, focus on cloud.
# A campaign is SKIPPED (already satisfied) if its done gate is ALREADY green on the current tree.
ALL=(wo-beh29-reference wo-chart3d wo-pluginstore wo-cloudauth wo-collab-durable wo-helm-selfhost)
CHAIN=("${ALL[@]}")
if [ -n "$ONLY" ]; then CHAIN=("$ONLY"); elif [ -n "$FROM" ]; then
  CHAIN=(); seen=0
  for c in "${ALL[@]}"; do [ "$c" = "$FROM" ] && seen=1; [ $seen = 1 ] && CHAIN+=("$c"); done
  [ ${#CHAIN[@]} -gt 0 ] || { echo "unknown campaign '$FROM' (have: ${ALL[*]})" >&2; exit 2; }
fi

done_cmd() {  # the campaign's goal.done, verbatim
  /usr/bin/python3 -c 'import json,sys; print(json.load(open(sys.argv[1]))["goal"]["done"])' "$CAMPS/$1/tasks.json" 2>/dev/null
}
orch_alive() { pgrep -f "release/af run" >/dev/null 2>&1; }

# ── reconcile: af merges each task onto a per-task "*-stage" branch but NEVER advances
# the base (leptos-port / harness main) — that was done by hand in prior campaigns. The
# chain must merge those stage branches into the base and push, else the next campaign
# branches from a stale base.
# repo <path> <base-branch> <task-ids...> — merges any local branch that is ahead of base
# and carries one of the campaign's task-commit forms (af: <ID> / feat(ID) / fix(ID) /
# chore(ID)), skipping the base itself, main, and tf/*-rejected archives.
reconcile() {
  local rp="$1" base="$2"; shift 2
  local ids="$*"
  git -C "$rp" rev-parse --git-dir >/dev/null 2>&1 || { log "  reconcile: no repo at $rp"; return; }
  ( cd "$rp" || return
    git fetch origin --quiet 2>/dev/null || true
    for b in $(git for-each-ref --format='%(refname:short)' refs/heads); do
      case "$b" in "$base"|HEAD|*rejected*|*main) continue;; esac
      git merge-base --is-ancestor "$base" "$b" 2>/dev/null || continue   # B must be ahead of base
      if git log --format='%s' "$base".."$b" 2>/dev/null | grep -qE "(af: |feat\(|fix\(|chore\().*($ids)"; then
        log "  -> merge $b into $base"
        git checkout -q "$base" || return 2
        git merge --no-edit -m "reconcile: merge $b (scheduled chain)" "$b" >/dev/null 2>&1 || {
          log "  ! merge conflict on $b — STOP (resolve by hand, rerun --from)"; return 3; }
      fi
    done
    git checkout -q "$base" 2>/dev/null || true )
}

: > "$LOG"; echo "running" > "$STATE"
trap 'echo "interrupted" > "$STATE"' INT TERM
log "chain: ${CHAIN[*]}  (base: $(git -C "$SERVER" rev-parse --short HEAD) on leptos-port)"

for NAME in "${CHAIN[@]}"; do
  LAUNCH="$CAMPS/$NAME/launch.sh"; TASKS="$CAMPS/$NAME/tasks.json"
  if [ ! -f "$LAUNCH" ] || [ ! -f "$TASKS" ]; then log "SKIP  $NAME: no launch.sh/tasks.json under $CAMPS/$NAME"; echo "$NAME" > "$STATE"; exit 2; fi
  CMD=$(done_cmd "$NAME")
  [ -n "$CMD" ] || { log "FATAL $NAME: no goal.done in tasks.json"; echo "$NAME" > "$STATE"; exit 2; }

  # already satisfied? (idempotent re-runs)
  if [ "$DRY" = 0 ] && (cd "$SERVER" && eval "$CMD") > "/tmp/$NAME-predone.log" 2>&1; then
    log "SKIP  $NAME: done gate ALREADY green on the merged tree"; continue
  fi
  if [ "$DRY" = 1 ]; then log "DRY   $NAME: would launch ($LAUNCH)"; continue; fi

  while orch_alive; do log "wait  another orchestrator is live; sleeping 60s"; sleep 60; done
  [ -z "$(git -C "$SERVER" status --porcelain)" ] || { log "FATAL $NAME: server tree is dirty — commit first"; echo "$NAME" > "$STATE"; exit 2; }

  log "LAUNCH $NAME"
  setsid nohup bash "$LAUNCH" --detach > "/tmp/$NAME-launch.log" 2>&1
  for _ in $(seq 1 120); do grep -qE "detached:|FATAL" "/tmp/$NAME-launch.log" 2>/dev/null && break; sleep 10; done
  if ! grep -q "detached:" "/tmp/$NAME-launch.log" 2>/dev/null; then
    log "FATAL $NAME: preflight failed/timeout -> STOP"; sed 's/\x1b\[[0-9;]*m//g' "/tmp/$NAME-launch.log" | tail -n 4 | while read -r l; do log "      $l"; done
    echo "$NAME" > "$STATE"; exit 4
  fi
  PID=$(grep -oE "detached: pid [0-9]+" "/tmp/$NAME-launch.log" | grep -oE "[0-9]+$")
  log "      pid $PID — waiting for the orchestrator to settle (campaign can take hours)"
  while kill -0 "$PID" 2>/dev/null; do sleep 60; done
  log "      orchestrator exited. reconciling stage branches into the base branch:"
  case "$NAME" in
    wo-beh29-reference)
      reconcile "$HARNESS" main "BEH29|REFERENCE" && \
        (GIT_SSH_COMMAND="ssh -i $HOME/.ssh/id_github -o IdentitiesOnly=yes" git -C "$HARNESS" push origin main >/dev/null 2>&1 \
          && log "      pushed harness main" || log "      ! harness push failed (needs id_github ssh)")
      ;;
    *)
      reconcile "$SERVER" leptos-port "CHART3D|PLUGIN|AUTH|COLLAB|HELM" && \
        (git -C "$SERVER" push codeberg HEAD:leptos-port >/dev/null 2>&1 && log "      pushed codeberg leptos-port" || log "      ! codeberg push failed")
      ;;
  esac
  [ -z "$(git -C "$SERVER" status --porcelain)" ] || log "      ! server tree dirty after reconcile"
  log "      verdict = goal.done on the merged tree:"
  if (cd "$SERVER" && eval "$CMD") > "/tmp/$NAME-done.log" 2>&1; then
    log "DONE  $NAME ✓ (goal.done exit 0)"
  else
    log "STOP  $NAME ✗ goal.done NOT met — not starting the next campaign on this base"
    sed 's/\x1b\[[0-9;]*m//g' "/tmp/$NAME-done.log" | grep -E "^(GAP|TOTAL|FINISH|PARITY|[A-Z]+ gaps)" | head -n 12 | while read -r l; do log "      $l"; done
    echo "$NAME" > "$STATE"; exit 5
  fi
done
[ "$DRY" = 1 ] && { echo "done" > "$STATE"; exit 0; }

log "ALL CAMPAIGNS GREEN"
echo "done" > "$STATE"
cat <<'EOF'

════════ HUMAN-GATE: the v1.0.0 TAG + desktop publish (never auto-run) ════════
Publish actions with CI side effects (.github/workflows/release.yml builds Rust+web, creates a
GitHub Release). Run by hand once you decide the release is ready — release-checklist.md walks it:
  cd /home/weiss/git/World-Office/server-leptos-port && git checkout leptos-port && git pull codeberg leptos-port
  bash tests/parity/parity-report.sh | tail -1          # TOTAL gaps=0
  git tag -a v1.0.0 -m "v1.0.0: native-wasm 5-editor suite, ODT standard, 0-gap command parity"
  git push codeberg v1.0.0 && git push origin v1.0.0   # <- triggers release.yml
EOF
exit 0
