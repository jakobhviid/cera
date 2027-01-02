#!/bin/bash
# The merge train: rebase a worktree's branch onto develop, gate it, and only when green fast-forward develop in the
# main checkout and push, all under the merge lock. What merges is exactly what was gated, and no other merge lands in
# between.
#
#   tools/agents/merge.sh <worktree> [<worktree> ...]
#
# A merge queue, as GitHub's and bors's are: every merge asked for while another runs waits in the queue, and the next
# run takes all of them at once, rebases them one on top of the other (the first onto develop, the second onto the
# first, ...), gates the top of that stack once, and when green fast-forwards develop through all of them. One gate
# for the lot, where one at a time cost a gate each (about ten minutes). A stack that will not rebase, or whose gate
# fails, is put back as it was and merged one at a time, so the one that breaks is refused alone and the rest land.
#
# Prints, per worktree, `MERGED <branch> at <commit>` or `MERGE-REFUSED: <why>`. Conflicts tools/agents/resolve.py
# has a rule for (the parity sheet, appended budget tests, ROADMAP's package rows, the wire's PROTOCOL) are resolved and listed as
# `AUTO-RESOLVED`; any other leaves the branch as it was (the rebase aborted): resolve by hand, then run this again.
# Pushing develop is the maintainer's standing permission; main, tags and releases never come from here.
set -u
MAIN=${CERA_MAIN:-/var/home/jakob/developer/Private/cera}
STATE=${CERA_AGENTS_STATE:-$HOME/.local/state/cera-agents}
LOCK=$STATE/merge.lock
QUEUE=$STATE/merge-queue
HERE=$(cd "$(dirname "$0")" && pwd)
GATE=${CERA_GATE:-$HERE/gate.sh}
GREEN=$STATE/green-trees
mkdir -p "$QUEUE"
# The disk guard (tools/agents/disk.sh): checked before a gate that builds, as gate.sh checks again.
. "$HERE/disk.sh"

# The result of the merge of worktree $1, the line $2, kept for the run that asked for it.
result() { echo "$2" >> "$QUEUE/result-$(basename "$1")"; case $2 in MERGED\ *) printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%MZ)" "$2" >> "$STATE/merged.log" ;; esac; echo "$2"; }

# The checks before a worktree is touched: on the branch asked for, nothing uncommitted.
ready() {
    local W=$1 EXPECT=$2 BR
    cd "$W" 2>/dev/null || { result "$W" "MERGE-REFUSED: no worktree $W"; return 1; }
    BR=$(git branch --show-current)
    [ -n "$BR" ] || { result "$W" "MERGE-REFUSED: $W is on no branch"; return 1; }
    # The branch asked for, not one the agent moved to while this waited on the lock (2026-12-29: a queued merge took
    # an agent's next branch, half done).
    [ "$BR" = "$EXPECT" ] || { result "$W" "MERGE-REFUSED: $W is on $BR now, not $EXPECT as when this was asked"; return 1; }
    [ -z "$(git status --porcelain)" ] || { result "$W" "MERGE-REFUSED: $W has uncommitted changes"; return 1; }
    # The orchestrator's own commits (ROADMAP.md, its skill, these scripts) pass the decision register: no path an
    # open record blocks, no "approved" without a settled record (docs/design/po-and-orchestrator.md, section 2).
    # A builder's branch is not checked: an open record never stops work in flight.
    case $BR in orchestrator/*)
        local why
        why=$("$HERE/decisions.sh" check-commit "develop...$BR" --repo "$W" 2>&1) || {
            echo "$why"; result "$W" "MERGE-REFUSED: $BR: $(echo "$why" | head -n 1)"; return 1; } ;;
    esac
}

# Rebases the current directory's branch onto $1; resolves the conflicts with a rule. 0 when done, 2 when left aborted
# (the reason in REASON).
rebase_onto() {
    local BASE=$1 f left
    REASON=
    git rebase -q "$BASE" >/dev/null 2>&1 && return 0
    while :; do
        left=""
        for f in $(git diff --name-only --diff-filter=U); do
            case $f in
                docs/parity.md) python3 "$HERE/resolve.py" parity >/dev/null || left="$left $f" ;;
                shared/cera-core/tests/core/guard.rs) python3 "$HERE/resolve.py" guard >/dev/null || left="$left $f" ;;
                ROADMAP.md) python3 "$HERE/resolve.py" rows ROADMAP.md >/dev/null || left="$left $f" ;;
                shared/cera-wire/src/lib.rs) python3 "$HERE/resolve.py" wire >/dev/null || left="$left $f" ;;
                *) left="$left $f" ;;
            esac
            [ -n "$left" ] || echo "AUTO-RESOLVED: $f in $(git rev-parse --short REBASE_HEAD)"
        done
        if [ -n "$left" ]; then
            git rebase --abort
            REASON="conflicts with $BASE in:$left (resolve by hand, then run this again)"
            return 2
        fi
        git add -A
        GIT_EDITOR=true git rebase --continue >/dev/null 2>&1 && return 0
        [ -n "$(git diff --name-only --diff-filter=U)" ] || { git rebase --abort; REASON="the rebase onto $BASE stopped for another reason"; return 2; }
    done
}

# Gates the current directory's tree, $1 the tree before the rebase. No tree is gated twice (gate.sh writes down each
# clean tree that passed): a tree that passed already is green at once, and one that differs from a passed tree in
# Markdown alone (develop moved by docs commits only) needs only the checks that read the docs, since no code, build
# script or test reads a .md file.
# Whether tree $2 differs from tree $1 in Markdown alone (or the merge train's own scripts, which no build reads), $1 having passed the gate: from the branch before its
# rebase (develop moved by docs commits only), or from develop's newest passed tree (a branch of docs alone, a
# design proposal, on develop's docs commits).
md_only() {
    grep -qx "$1" "$GREEN" && [ -z "$(git diff --name-only "$1" "$2" | grep -v -e '\.md$' -e '^tools/agents/')" ]
}

# The tree of develop's newest commit that passed the gate (develop's docs commits since then pass none).
green_develop() {
    local c t
    for c in $(git rev-list --first-parent -n 30 develop); do
        t=$(git rev-parse "$c^{tree}"); grep -qx "$t" "$GREEN" && { echo "$t"; return; }
    done
}

gate_here() {
    local before=$1 after
    after=$(git rev-parse 'HEAD^{tree}')
    if [ -f "$GREEN" ] && grep -qx "$after" "$GREEN"; then
        echo "GATE-GREEN (this tree passed the gate already)"
    elif [ -f "$GREEN" ] && { md_only "$before" "$after" || md_only "$(green_develop)" "$after"; }; then
        echo "GATING the docs only: the tree differs from a passed one in Markdown alone"
        python3 tools/parity-count.py --check >/dev/null && python3 tools/shortcuts-check.py --check || return 1
        # The train's own scripts count as docs here, so their test runs here.
        [ ! -f tools/agents/test.sh ] || bash tools/agents/test.sh || return 1
        echo "GATE-GREEN (docs only)"; echo "$after" >> "$GREEN"
    else
        disk_guard
        "$GATE" "$(pwd)"
    fi
}

# Fast-forwards develop in the main checkout to branch $1 and pushes. 0 when pushed, 5 when develop cannot
# fast-forward, other codes as named.
land() {
    local BR=$1 why
    cd "$MAIN" || { REASON="no main checkout"; return 1; }
    [ "$(git branch --show-current)" = develop ] || { REASON="the main checkout is not on develop"; return 4; }
    git merge -q --ff-only "$BR" 2>/dev/null || { REASON="develop cannot fast-forward to $BR"; return 5; }
    git push -q origin develop || { REASON="the push failed (develop is merged locally)"; return 6; }
}

main_clean() {
    # A file changed and not committed in the main checkout stops the fast-forward at the end, after the whole gate
    # (2026-12-29: an orchestrator's ROADMAP edit cost three gates): refused at once instead.
    local dirty
    dirty=$(git -C "$MAIN" status --porcelain --untracked-files=no | tr '\n' ' ')
    [ -z "$dirty" ] || { REASON="the main checkout has uncommitted changes (commit or set them aside): $dirty"; return 1; }
}

merge_one() {
    local W=$1 EXPECT=$2 BR before rc
    ready "$W" "$EXPECT" || return 1
    BR=$EXPECT
    main_clean || { result "$W" "MERGE-REFUSED: $REASON"; return 1; }
    before=$(git rev-parse 'HEAD^{tree}')
    rebase_onto develop || { result "$W" "MERGE-REFUSED: $BR $REASON"; return 2; }
    gate_here "$before" || { result "$W" "MERGE-REFUSED: the gate failed"; return 3; }
    land "$BR"; rc=$?
    if [ $rc -eq 5 ] && [ "${CERA_MERGE_AGAIN:-1}" = 1 ]; then
        # develop moved during the gate (a commit on develop that did not wait for the lock): once more from the top.
        echo "develop moved during the gate: rebasing and gating once more"
        CERA_MERGE_AGAIN=0 merge_one "$W" "$EXPECT"; return $?
    fi
    [ $rc -eq 0 ] || { result "$W" "MERGE-REFUSED: $REASON"; return $rc; }
    result "$W" "MERGED $BR at $(git rev-parse --short HEAD)"
}

# Merges the queued worktrees ("W EXPECT" lines in $1) as one stack, falling back to one at a time.
merge_queue() {
    local -a WS=() BRS=() ORIG=()
    local W EXPECT i n base before top rc
    while read -r W EXPECT; do
        [ -n "$W" ] || continue
        ready "$W" "$EXPECT" || continue
        WS+=("$W"); BRS+=("$EXPECT"); ORIG+=("$(git -C "$W" rev-parse HEAD)")
    done < "$1"
    n=${#WS[@]}
    [ "$n" -gt 0 ] || return 0
    if [ "$n" -eq 1 ]; then merge_one "${WS[0]}" "${BRS[0]}"; return; fi
    main_clean || { for W in "${WS[@]}"; do result "$W" "MERGE-REFUSED: $REASON"; done; return 1; }
    echo "STACKING ${BRS[*]}"
    base=develop; rc=0
    for ((i = 0; i < n; i++)); do
        cd "${WS[$i]}" || { rc=1; break; }
        before=$(git rev-parse 'HEAD^{tree}')
        rebase_onto "$base" || { echo "the stack will not rebase: ${BRS[$i]} $REASON"; rc=2; break; }
        base=${BRS[$i]}
    done
    if [ $rc -eq 0 ]; then
        top=${WS[$((n - 1))]}
        cd "$top" && gate_here "$before" || { echo "the stack's gate failed"; rc=3; }
    fi
    if [ $rc -eq 0 ]; then
        land "${BRS[$((n - 1))]}" || { echo "the stack will not land: $REASON"; rc=5; }
    fi
    if [ $rc -eq 0 ]; then
        for ((i = 0; i < n; i++)); do
            result "${WS[$i]}" "MERGED ${BRS[$i]} at $(git -C "${WS[$i]}" rev-parse --short HEAD) (in a stack of $n, one gate)"
        done
        return 0
    fi
    # Put every branch back as it was, then one at a time: the one that breaks is refused alone.
    echo "one at a time instead"
    for ((i = 0; i < n; i++)); do
        git -C "${WS[$i]}" rebase --abort >/dev/null 2>&1
        git -C "${WS[$i]}" reset -q --hard "${ORIG[$i]}"
    done
    for ((i = 0; i < n; i++)); do merge_one "${WS[$i]}" "${BRS[$i]}"; done
}

# Ask: each worktree's line goes in the queue, with its branch now (the one merged), and its old result cleared.
for W in "$@"; do
    W=$(cd "$W" 2>/dev/null && pwd || echo "$W")
    rm -f "$QUEUE/result-$(basename "$W")"
    (
        exec 8>"$QUEUE/pending.lock"; flock 8
        echo "$W $(git -C "$W" branch --show-current 2>/dev/null)" >> "$QUEUE/pending"
    )
done
# Run: whoever holds the lock merges everything queued, this run's asks and any that came while it waited.
(
    exec 9>"$LOCK"
    flock 9
    TAKEN=$QUEUE/taken.$$
    ( exec 8>"$QUEUE/pending.lock"; flock 8; [ -f "$QUEUE/pending" ] && mv "$QUEUE/pending" "$TAKEN" )
    if [ -f "$TAKEN" ]; then
        NAMES=$(while read -r W _; do basename "$W"; done < "$TAKEN" | tr '\n' ' ')
        LOG=$STATE/merge-run.log
        merge_queue "$TAKEN" > "$LOG" 2>&1
        for N in $NAMES; do cp "$LOG" "$STATE/merge-$N.log"; done
        grep -E '^(STACKING|GATING|GATE-GREEN|AUTO-RESOLVED|the stack|one at a time)|FAILED|panicked' "$LOG"
        rm -f "$TAKEN"
    fi
)
# Report: this run's worktrees' results, whoever merged them.
for W in "$@"; do
    W=$(cd "$W" 2>/dev/null && pwd || echo "$W")
    R=$QUEUE/result-$(basename "$W")
    if [ -f "$R" ]; then cat "$R"; else echo "MERGE-REFUSED: no result for $W (see $STATE/merge-run.log)"; fi
done
