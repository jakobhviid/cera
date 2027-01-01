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
#   tools/agents/worktree.sh release <worktree>         # after its merge: develop detached, its build KEPT (a warm
#                                                       # cache: the next branch rebuilds only what changed), renamed
#                                                       # spare; its checkout on the build Mac and that build kept too
#                                                       # (D-0045), and the Mac's cache rule run (ci/mac.sh caches
#                                                       # --clean: at 1 TB of Cera's build caches there, the oldest
#                                                       # builds go; an unreachable Mac is said and the release goes
#                                                       # on); then the disk rule
#   tools/agents/worktree.sh disk [--dry-run]           # the disk rule alone: while /var/home has less than
#                                                       # CERA_MIN_FREE_GB (default 100) free, the oldest spare's
#                                                       # target/debug/incremental goes, and only when no spare has
#                                                       # one left, the oldest spare's whole target/. Never a busy
#                                                       # worktree's, never by age alone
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
free_gb() { df --output=avail -BG "$ROOT" | tail -n 1 | tr -dc '0-9'; }
# The disk rule (D-0018): a spare's build is a warm cache, kept. Only below CERA_MIN_FREE_GB free does the oldest spare
# lose its incremental folder (half of a build, cheap to make again, dependencies stay), and only when none has one left,
# its whole target/. "Oldest" is the last move of its HEAD (its release). A busy worktree is never touched.
disk_rule() { # $1 = --dry-run to say only
    local min=${CERA_MIN_FREE_GB:-100} dry=${1:-} list w t kind
    while [ "$(free_gb)" -lt "$min" ]; do
        list=$(for w in "$ROOT"/*/; do
            w=${w%/}
            case "$(title_of "$w")" in "$PROJECT [spare]"*) ;; *) continue ;; esac
            [ -z "$(git -C "$w" branch --show-current)" ] || continue
            [ -z "$(git -C "$w" status --porcelain)" ] || continue
            printf '%s %s\n' "$(git -C "$w" log -g -1 --date=unix --format=%gd HEAD 2>/dev/null | sed -n 's/.*@{\([0-9]*\)}.*/\1/p' | grep . || echo 0)" "$w"
        done | sort -n | cut -d' ' -f2-)
        t=; kind=
        while IFS= read -r w; do
            [ -n "$w" ] && [ -d "$w/target/debug/incremental" ] && { t=$w/target/debug/incremental; kind=incremental; break; }
        done <<< "$list"
        if [ -z "$t" ]; then
            while IFS= read -r w; do
                [ -n "$w" ] && [ -d "$w/target" ] && { t=$w/target; kind=target; break; }
            done <<< "$list"
        fi
        [ -n "$t" ] || { echo "disk: $(free_gb) GB free, under $min, and no spare has a build to drop" >&2; return 0; }
        echo "disk: $(free_gb) GB free, under $min: dropping the spare's $kind: $t"
        [ -n "$dry" ] && return 0
        rm -rf "$t"
    done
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
    # The Mac's checkout of this worktree stays with its build, a warm cache as target/ is here (D-0045); only Cera's
    # build caches there reaching 1 TB together make the oldest go. The Mac away is no reason to keep the release back.
    macsh=${CERA_MAC_SH:-$(cd "$(dirname "$0")/../.." && pwd)/ci/mac.sh}
    if ! timeout 300 "$macsh" caches --clean; then
        echo "warning: the build Mac's cache rule did not run (Mac unreachable or unset); run: ci/mac.sh caches --clean" >&2
    fi
    paseo workspace rename "$(id_of "$w")" "$PROJECT [spare] worktree $(short "$w")" >/dev/null || echo "warning: the rename failed" >&2
    echo "released $(basename "$w")"
    disk_rule
    ;;
disk)
    disk_rule "${2:-}"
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
    sed -n '2,30p' "$0" | sed 's/^# \{0,1\}//'
    exit 2
    ;;
esac
