#!/bin/bash
# The agents' worktrees (Paseo's, under ~/.local/share/paseo/worktrees/<project>/), named by the orchestrator's rule:
# a workspace at work is "Cera [Model] task", one waiting is "Cera [spare] worktree <name>".
#
#   tools/agents/worktree.sh list                       # each worktree: its title, branch, build size, clean or not
#   tools/agents/worktree.sh take <branch> "<Model>" "<task>"
#                                                       # a spare one, on a new branch from develop, renamed; prints
#                                                       # the path, the workspace id and the gate's command. The
#                                                       # task begins with the package's ID ("MR2 the frame"): a
#                                                       # package an open decision blocks is refused, with the
#                                                       # record's line (tools/agents/decisions.sh)
#   tools/agents/worktree.sh release <worktree>         # after its merge: develop detached, its build removed,
#                                                       # renamed spare, its checkout on the build Mac dropped
#                                                       # (ci/mac.sh drop: apps unregistered, folder deleted; an
#                                                       # unreachable Mac is said and the release goes on)
#
#   tools/agents/worktree.sh roadmap                    # the orchestrator's own worktree (branch orchestrator/roadmap,
#                                                       # in ~/.local/state/cera-agents/roadmap), made if missing
#                                                       # and brought to develop's tip: ROADMAP.md, the orchestrate
#                                                       # skill and tools/agents/ are edited and committed there and
#                                                       # landed by merge.sh, never by hand in the main checkout
#
# A worktree is spare only when its workspace's title says so AND it is clean and detached; `take` never touches
# another. New worktrees are made with Paseo (create_workspace, isolation worktree), not here.
set -u
ROOT=${CERA_WORKTREES:-$HOME/.local/share/paseo/worktrees/2ju219xu}
HERE=$(cd "$(dirname "$0")" && pwd)
PROJECT=${CERA_TITLE_PREFIX:-Cera}

workspaces() { paseo workspace ls --json 2>/dev/null; }
title_of() { # $1 path
    workspaces | python3 -c 'import json,sys; p=sys.argv[1]; print(next((w["name"] for w in json.load(sys.stdin) if w.get("cwd")==p),""))' "$1"
}
id_of() { # $1 path
    workspaces | python3 -c 'import json,sys; p=sys.argv[1]; print(next((w["workspaceId"] for w in json.load(sys.stdin) if w.get("cwd")==p),""))' "$1"
}
size_of() { [ -e "$1/target" ] && du -sh "$1/target" 2>/dev/null | cut -f1 || echo 0; }
short() { basename "$1" | sed 's/^claude-//'; }

case ${1:-} in
list)
    for w in "$ROOT"/*/; do
        w=${w%/}
        b=$(git -C "$w" branch --show-current 2>/dev/null); b=${b:-detached}
        c=clean; [ -n "$(git -C "$w" status --porcelain 2>/dev/null)" ] && c=dirty
        printf '%-28s %-45s %-32s %6s %s\n' "$(basename "$w")" "$(title_of "$w")" "$b" "$(size_of "$w")" "$c"
    done
    ;;
take)
    [ $# -eq 4 ] || { echo "usage: $0 take <branch> <Model> <task>" >&2; exit 2; }
    branch=$2 model=$3 task=$4
    # An open decision blocks what it names and nothing else: a blocked package is not started.
    if ! why=$("$HERE/decisions.sh" blocked "package:${task%% *}" 2>&1); then
        echo "refused: package ${task%% *} waits." >&2; echo "$why" >&2; exit 1
    fi
    for w in "$ROOT"/*/; do
        w=${w%/}
        case "$(title_of "$w")" in "$PROJECT [spare]"*) ;; *) continue ;; esac
        [ -z "$(git -C "$w" branch --show-current)" ] || continue
        [ -z "$(git -C "$w" status --porcelain)" ] || continue
        git -C "$w" checkout -q -b "$branch" develop || exit 1
        rm -rf "$w/target"
        id=$(id_of "$w")
        paseo workspace rename "$id" "$PROJECT [$model] $task" >/dev/null || echo "warning: the rename failed" >&2
        echo "path:      $w"
        echo "workspace: $id"
        echo "gate:      tools/agents/gate.sh   (in the worktree)"
        exit 0
    done
    echo "no spare worktree: make one with Paseo (create_workspace, isolation worktree, branch-off from refs/heads/develop)" >&2
    exit 1
    ;;
release)
    [ $# -eq 2 ] || { echo "usage: $0 release <worktree>" >&2; exit 2; }
    w=$(cd "$2" && pwd) || exit 1
    [ -z "$(git -C "$w" status --porcelain)" ] || { echo "refused: $w has uncommitted changes" >&2; exit 1; }
    b=$(git -C "$w" branch --show-current)
    if [ -n "$b" ] && ! git -C "$w" merge-base --is-ancestor "$b" develop; then
        echo "refused: $b is not merged into develop" >&2; exit 1
    fi
    git -C "$w" checkout -q --detach develop || exit 1
    rm -rf "$w/target"
    # The Mac's checkout of this worktree goes too; the Mac away is no reason to keep the release back.
    macsh=$(cd "$(dirname "$0")/../.." && pwd)/ci/mac.sh
    if ! timeout 120 "$macsh" drop "$w"; then
        echo "warning: the build Mac's checkout of $(basename "$w") was not dropped (Mac unreachable or unset); run: ci/mac.sh drop $(basename "$w")" >&2
    fi
    paseo workspace rename "$(id_of "$w")" "$PROJECT [spare] worktree $(short "$w")" >/dev/null || echo "warning: the rename failed" >&2
    echo "released $(basename "$w")"
    ;;
roadmap)
    MAIN=${CERA_MAIN:-/var/home/jakob/developer/Private/cera}
    W=${CERA_AGENTS_STATE:-$HOME/.local/state/cera-agents}/roadmap
    if [ ! -e "$W/.git" ]; then
        git -C "$MAIN" worktree prune
        if git -C "$MAIN" rev-parse -q --verify refs/heads/orchestrator/roadmap >/dev/null; then
            git -C "$MAIN" worktree add -q "$W" orchestrator/roadmap || exit 1
        else
            git -C "$MAIN" worktree add -q -b orchestrator/roadmap "$W" develop || exit 1
        fi
    fi
    [ "$(git -C "$W" branch --show-current)" = orchestrator/roadmap ] || { echo "refused: $W is not on orchestrator/roadmap" >&2; exit 1; }
    ahead=$(git -C "$W" rev-list --count develop..orchestrator/roadmap)
    if [ -n "$(git -C "$W" status --porcelain)" ]; then
        echo "note: $W has uncommitted changes: commit them (an edit is in the repository from the moment it is committed)"
    elif [ "$ahead" -eq 0 ]; then
        git -C "$W" merge -q --ff-only develop || exit 1
    else
        echo "note: $ahead commit(s) here are not on develop yet: tools/agents/merge.sh $W lands them"
    fi
    echo "path:   $W (orchestrator/roadmap at $(git -C "$W" rev-parse --short HEAD), develop at $(git -C "$W" rev-parse --short develop))"
    echo "commit: git -C $W commit -am \"docs: ...\""
    echo "land:   tools/agents/merge.sh $W   (a docs-only gate; an \"approved\" names its settled record)"
    ;;
*)
    sed -n '2,25p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
