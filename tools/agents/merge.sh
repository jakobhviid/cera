#!/bin/bash
# The merge train: rebase a worktree's branch onto develop, gate it, and only when green fast-forward develop in the
# main checkout and push, all under the gate lock. What merges is exactly what was gated, and no other merge lands in
# between, so one merge never sends the others back to gate again.
#
#   tools/agents/merge.sh <worktree> [<worktree> ...]     # one after another; a refused one is skipped
#
# Prints, per worktree, `MERGED <branch> at <commit>` or `MERGE-REFUSED: <why>`. A branch that does not rebase
# cleanly is left as it was (the rebase aborted): resolve its conflicts by hand, then run this again.
# Pushing develop is the maintainer's standing permission; main, tags and releases never come from here.
set -u
MAIN=${CERA_MAIN:-/var/home/jakob/developer/Private/cera}
LOCK=${CERA_GATE_LOCK:-$HOME/scratch/cera-away/gate.lock}
HERE=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$(dirname "$LOCK")"

merge_one() {
    local W=$1 BR
    cd "$W" || { echo "MERGE-REFUSED: no worktree $W"; return 1; }
    BR=$(git branch --show-current)
    [ -n "$BR" ] || { echo "MERGE-REFUSED: $W is on no branch"; return 1; }
    [ -z "$(git status --porcelain)" ] || { echo "MERGE-REFUSED: $W has uncommitted changes"; return 1; }
    if ! git rebase -q develop; then git rebase --abort; echo "MERGE-REFUSED: $BR does not rebase cleanly onto develop"; return 2; fi
    # The gate, without taking the lock again (this process holds it).
    if ! "$HERE/gate.sh" "$W" --held; then echo "MERGE-REFUSED: the gate failed"; return 3; fi
    cd "$MAIN" || return 1
    [ "$(git branch --show-current)" = develop ] || { echo "MERGE-REFUSED: the main checkout is not on develop"; return 4; }
    git merge -q --ff-only "$BR" || { echo "MERGE-REFUSED: develop cannot fast-forward to $BR"; return 5; }
    git push -q origin develop || { echo "MERGE-REFUSED: the push failed (develop is merged locally)"; return 6; }
    echo "MERGED $BR at $(git rev-parse --short HEAD)"
}

for W in "$@"; do
    (
        exec 9>"$LOCK"
        flock 9
        merge_one "$W" 2>&1 | tee "$HOME/scratch/cera-away/merge-$(basename "$W").log" | grep -E '^(GATING|GATE-GREEN|MERGED|MERGE-REFUSED)|FAILED|panicked'
    )
done
