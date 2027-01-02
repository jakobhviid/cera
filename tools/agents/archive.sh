#!/bin/bash
# Copies the agents' state into the git-ignored archive/ at the main checkout's root, under today's date, for
# archaeology (docs/design/workflow.md, section 8). It copies, never moves: a running script may still use a file.
#
#   tools/agents/archive.sh [--dry-run]
#
# What it copies, from ~/.local/state/cera-agents (CERA_AGENTS_STATE):
#   register/   the retired decision register's records (open/, closed/, who.md, README.md), and its branch's log
#   state/      every plain file there but the locks and pids (away-log.md, merged.log, handover.md, rules.log,
#               hook.log, the merge logs, release logs, notes), and drafts/ with every brief
# Not copied: the orchestrator's roadmap worktree (its history is git's), the merge queue, rules-read/ (the rules'
# print marks). archive/README.md says what is where.
set -u
STATE=${CERA_AGENTS_STATE:-$HOME/.local/state/cera-agents}
MAIN=${CERA_MAIN:-/var/home/jakob/developer/Private/cera}
ARCHIVE=${CERA_ARCHIVE:-$MAIN/archive}
DAY=$(date -u +%F)
TO=$ARCHIVE/$DAY
dry=0; [ "${1:-}" = --dry-run ] && dry=1

run() { if [ $dry = 1 ]; then echo "would: $*"; else "$@"; fi; }

[ -d "$STATE" ] || { echo "no state folder at $STATE" >&2; exit 1; }
run mkdir -p "$TO/register" "$TO/state"

REG=${CERA_DECISIONS_DIR:-$STATE/decisions}
if [ -d "$REG" ]; then
    for part in open closed who.md README.md; do
        [ -e "$REG/$part" ] && run cp -a "$REG/$part" "$TO/register/"
    done
    if git -C "$MAIN" rev-parse -q --verify refs/heads/decisions >/dev/null 2>&1; then
        if [ $dry = 1 ]; then echo "would: write the branch decisions's log to $TO/register/log.txt"
        else git -C "$MAIN" log --stat decisions > "$TO/register/log.txt"; fi
    fi
fi

find "$STATE" -maxdepth 1 -type f ! -name '*.lock' ! -name '*.pid' -print0 | while IFS= read -r -d '' f; do
    run cp -a "$f" "$TO/state/"
done
[ -d "$STATE/drafts" ] && run cp -a "$STATE/drafts" "$TO/state/"

if [ $dry = 0 ]; then
    cat > "$ARCHIVE/README.md" <<'EOF'
# The archive

Copies kept for archaeology, never read by the workflow (docs/design/workflow.md, section 8). Git ignores this
folder; nothing here is published. Each dated folder is one copy made by `tools/agents/archive.sh`:

- `register/`: the decision register of 2027-01-01 and 02, retired that evening. `open/` and `closed/` hold one
  record per question, answer, grant or hold, with the maintainer's words quoted whole; `who.md` named the
  long-running instances; `log.txt` is the history of its branch `decisions`, which stays in the main checkout's
  repository, unmerged and unpushed.
- `state/`: the agents' state folder (`~/.local/state/cera-agents/`) as it was: `away-log.md` (the orchestrator's
  log in away mode), `merged.log` (every merge), `handover.md` (the last handover note), `rules.log` and `hook.log`
  (the rules printed and the hooks' refusals), the merge and release logs, notes, and `drafts/` with every brief an
  agent was started with.
EOF
    du -sh "$TO" | sed 's/^/archived: /'
fi
