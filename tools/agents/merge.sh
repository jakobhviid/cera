#!/bin/bash
# The merge train: rebase a worktree's branch onto develop, gate it, and only when green fast-forward develop in the
# main checkout and push, all under the gate lock. What merges is exactly what was gated, and no other merge lands in
# between, so one merge never sends the others back to gate again.
#
#   tools/agents/merge.sh <worktree> [<worktree> ...]     # one after another; a refused one is skipped
#
# Prints, per worktree, `MERGED <branch> at <commit>` or `MERGE-REFUSED: <why>`. Conflicts tools/agents/resolve.py
# has a rule for (the parity sheet, appended budget tests, ROADMAP's package rows) are resolved and listed as
# `AUTO-RESOLVED`; any other leaves the branch as it was (the rebase aborted): resolve by hand, then run this again.
# Pushing develop is the maintainer's standing permission; main, tags and releases never come from here.
set -u
MAIN=${CERA_MAIN:-/var/home/jakob/developer/Private/cera}
# Merges one at a time under their own lock; the gate takes a free gate slot (tools/agents/gate.sh).
LOCK=${CERA_AGENTS_STATE:-$HOME/.local/state/cera-agents}/merge.lock
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$(dirname "$LOCK")"

merge_one() {
    local W=$1 EXPECT=$2 BR
    cd "$W" || { echo "MERGE-REFUSED: no worktree $W"; return 1; }
    BR=$(git branch --show-current)
    [ -n "$BR" ] || { echo "MERGE-REFUSED: $W is on no branch"; return 1; }
    # The branch asked for, not one the agent moved to while this waited on the lock (2026-12-29: a queued merge took
    # an agent's next branch, half done).
    [ "$BR" = "$EXPECT" ] || { echo "MERGE-REFUSED: $W is on $BR now, not $EXPECT as when this was asked"; return 1; }
    [ -z "$(git status --porcelain)" ] || { echo "MERGE-REFUSED: $W has uncommitted changes"; return 1; }
    if ! git rebase -q develop >/dev/null 2>&1; then
        # Conflicts with a rule (tools/agents/resolve.py) are resolved and listed; any other stops the merge.
        while :; do
            local f left=""
            for f in $(git diff --name-only --diff-filter=U); do
                case $f in
                    docs/parity.md) python3 "$HERE/resolve.py" parity >/dev/null || left="$left $f" ;;
                    shared/cera-core/tests/core/guard.rs) python3 "$HERE/resolve.py" guard >/dev/null || left="$left $f" ;;
                    ROADMAP.md) python3 "$HERE/resolve.py" rows ROADMAP.md >/dev/null || left="$left $f" ;;
                    *) left="$left $f" ;;
                esac
                [ -n "$left" ] || echo "AUTO-RESOLVED: $f in $(git rev-parse --short REBASE_HEAD)"
            done
            if [ -n "$left" ]; then
                git rebase --abort
                echo "MERGE-REFUSED: $BR conflicts with develop in:$left (resolve by hand, then run this again)"
                return 2
            fi
            git add -A
            GIT_EDITOR=true git rebase --continue >/dev/null 2>&1 && break
            [ -n "$(git diff --name-only --diff-filter=U)" ] || { git rebase --abort; echo "MERGE-REFUSED: the rebase of $BR stopped for another reason"; return 2; }
        done
    fi
    if ! "$HERE/gate.sh" "$W"; then echo "MERGE-REFUSED: the gate failed"; return 3; fi
    cd "$MAIN" || return 1
    [ "$(git branch --show-current)" = develop ] || { echo "MERGE-REFUSED: the main checkout is not on develop"; return 4; }
    if ! git merge -q --ff-only "$BR"; then
        # develop moved during the gate (a docs commit on develop that did not wait for the lock): once more from the top.
        if [ "${CERA_MERGE_AGAIN:-1}" = 1 ]; then
            echo "develop moved during the gate: rebasing and gating once more"
            CERA_MERGE_AGAIN=0 merge_one "$W" "$EXPECT"; return $?
        fi
        echo "MERGE-REFUSED: develop cannot fast-forward to $BR"; return 5
    fi
    git push -q origin develop || { echo "MERGE-REFUSED: the push failed (develop is merged locally)"; return 6; }
    echo "MERGED $BR at $(git rev-parse --short HEAD)"
}

for W in "$@"; do
    EXPECT=$(git -C "$W" branch --show-current 2>/dev/null)
    (
        exec 9>"$LOCK"
        flock 9
        merge_one "$W" "$EXPECT" 2>&1 | tee "$(dirname "$LOCK")/merge-$(basename "$W").log" | grep -E '^(GATING|GATE-GREEN|MERGED|MERGE-REFUSED|AUTO-RESOLVED)|FAILED|panicked'
    )
done
