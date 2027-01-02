#!/bin/bash
# What is true now, for the orchestrator (docs/design/workflow.md, section 5): run by the heartbeat's text, by the
# hooks after a summary and on a prompt, and by hand. It reads; it changes nothing but its own note of which rule
# files this instance has had printed, and `here`.
#
#   tools/agents/watch.sh             # the facts: ROADMAP.md's open questions and grants, the main checkout,
#                                     # develop against origin, the merge train, the free disk, the heartbeats,
#                                     # workspaces whose title and state disagree, and which rule files are due
#   tools/agents/watch.sh brief       # the open questions, the grants and the due rule files (what the hooks print)
#   tools/agents/watch.sh rules       # the card, whole, and the list of rule files that are due
#   tools/agents/watch.sh rules next  # the next due file, whole; run until it says nothing is due
#   tools/agents/watch.sh rules NAME [PART]   # one file, whole (a long one in parts), due or not
#   tools/agents/watch.sh here ID     # names the orchestrator (ID: $PASEO_AGENT_ID; "none" clears it)
#   tools/agents/watch.sh who         # this agent's role: orchestrator, or none
#   tools/agents/watch.sh due         # exit 1 and "name<TAB>why" for each due file (the hook's check before an act)
#
# A rule file is due when this instance has never had it printed, when it changed on disk since (by its hash), or
# when a summary was written since (the maintainer, 2027-01-02: "after a compact, it MUST re-read it's associated
# skills"). A point-of-use file (use_files) is due when it changed on disk since it was printed, and after every
# summary. Printing it here is the only thing that clears the notice: a rule is read from its file, never taken from a
# summary or a handover note. While anything is due, the hook refuses the orchestrator's acts (hook.py, "due");
# reading and this script stay open, so the way out is never blocked.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
STATE=${CERA_AGENTS_STATE:-$HOME/.local/state/cera-agents}
MAIN=${CERA_MAIN:-/var/home/jakob/developer/Private/cera}
SKILLS=${CERA_GLOBAL_SKILLS:-$HOME/.agents/skills}
ROADMAP=${CERA_ROADMAP:-$MAIN/ROADMAP.md}
AGENT=${PASEO_AGENT_ID:-${CLAUDE_CODE_SESSION_ID:-nobody}}
WHO=$STATE/orchestrator
role_of() { [ -n "${1:-}" ] && [ -f "$WHO" ] && [ "$(tr -d '[:space:]' < "$WHO")" = "$1" ] && echo orchestrator; }
ROLE=${CERA_ROLE:-$(role_of "${PASEO_AGENT_ID:-}")}
READ=$STATE/rules-read/$AGENT
PART=24000   # characters a part holds at most: a command's output past 30,000 is cut to a preview
mkdir -p "$STATE/rules-read"

# The orchestrator's rule files, "name<TAB>path", the card first. The rest of its reading is at the point of use
# (the card's "before this, read that"): those are printed by name, watched for changes, and read again after every
# summary.
rule_files() {
    [ "$ROLE" = orchestrator ] || return 0
    printf 'card\t%s\n' "$ROOT/.claude/skills/orchestrate/core.md"
    printf 'orchestrate\t%s\n' "$ROOT/.claude/skills/orchestrate/SKILL.md"
    printf 'paseo-orchestrator\t%s\n' "$SKILLS/paseo-orchestrator/SKILL.md"
    printf 'subagents\t%s\n' "$SKILLS/paseo-subagents/SKILL.md"
    printf 'usage\t%s\n' "$SKILLS/paseo-usage/SKILL.md"
    printf 'planning\t%s\n' "$SKILLS/paseo-wave-work-planning/SKILL.md"
    printf 'away\t%s\n' "$SKILLS/paseo-away-mode/SKILL.md"
}
use_files() {
    printf 'local-worker\t%s\n' "$SKILLS/paseo-local-worker/SKILL.md"
    printf 'mac-brief\t%s\n' "$ROOT/.claude/skills/orchestrate/mac-brief.md"
    printf 'release\t%s\n' "$ROOT/.claude/skills/release/SKILL.md"
    printf 'new-feature-discussion\t%s\n' "$ROOT/.claude/skills/new-feature-discussion/SKILL.md"
    printf 'design\t%s\n' "$ROOT/docs/design/workflow.md"
}
path_of() { { rule_files; use_files; } | awk -F'\t' -v n="$1" '$1 == n { print $2; exit }'; }
hash_of() { sha256sum "$1" 2>/dev/null | cut -d' ' -f1; }

# How many summaries this session has had: the transcript's own marks, or the count the SessionStart hook keeps,
# whichever is more (either alone is enough).
summaries() {
    local t=${CERA_TRANSCRIPT:-} n=0 h=0
    if [ -z "$t" ] && [ -n "${CLAUDE_CODE_SESSION_ID:-}" ]; then
        t=$(ls "${CLAUDE_CONFIG_DIR:-$HOME/.claude}"/projects/*/"$CLAUDE_CODE_SESSION_ID".jsonl 2>/dev/null | head -n 1)
    fi
    [ -n "$t" ] && [ -f "$t" ] && n=$(grep -c '"subtype":"compact_boundary"' "$t" 2>/dev/null)
    [ -f "$READ.summaries" ] && h=$(cat "$READ.summaries" 2>/dev/null)
    n=${n:-0}; h=${h:-0}
    [ "$h" -gt "$n" ] 2>/dev/null && n=$h
    echo "$n"
}

# Why file $1 (path $2) is due, or nothing when it is not. $3: "use" for a point-of-use file: due once changed, and
# after a summary (never before the first one, since it is read at the point of use).
due() {
    local name=$1 path=$2 kind=${3:-} line sha sums n
    [ -f "$path" ] || { [ "$kind" = use ] || echo "missing on disk ($path)"; return; }
    line=$(grep -s "^$name " "$READ" | tail -n 1)
    n=$(summaries)
    if [ -z "$line" ]; then
        if [ "$kind" != use ]; then echo "never printed for this instance"
        elif [ "$n" -gt 0 ]; then echo "not read since the last summary"; fi
        return
    fi
    read -r _ sha _ sums <<<"$line"
    if [ "$sha" != "$(hash_of "$path")" ]; then echo "changed on disk since you read it"; return; fi
    [ "$sums" != "$n" ] && echo "not read since the last summary"
}
mark() { # $1 name, $2 path: printed whole, now
    grep -sv "^$1 " "$READ" > "$READ.tmp"; mv "$READ.tmp" "$READ"
    echo "$1 $(hash_of "$2") $(date +%s) $(summaries)" >> "$READ"
    echo "$(date -u +%FT%TZ) $AGENT ${ROLE:-none} printed $1" >> "$STATE/rules.log"
}
due_list() { # "name<TAB>why" for every due file
    local name path why
    while IFS=$'\t' read -r name path; do
        why=$(due "$name" "$path"); [ -n "$why" ] && printf '%s\t%s\n' "$name" "$why"
    done < <(rule_files)
    while IFS=$'\t' read -r name path; do
        why=$(due "$name" "$path" use); [ -n "$why" ] && printf '%s\t%s\n' "$name" "$why"
    done < <(use_files)
}
due_lines() {
    local name why n=0
    while IFS=$'\t' read -r name why; do
        [ "$name" = card ] && { echo "  the role card ($why): tools/agents/watch.sh rules"; n=$((n + 1)); continue; }
        echo "  $name ($why): tools/agents/watch.sh rules $name"; n=$((n + 1))
    done < <(due_list)
    [ $n -gt 0 ]
}

# Prints file $1 whole, a long one in parts of $PART characters cut at line ends, and marks it once all is out.
print_file() {
    local name=$1 part=${2:-1} path size parts
    path=$(path_of "$name")
    [ -n "$path" ] || { echo "no rule file named $name; the names: $({ rule_files; use_files; } | cut -f1 | tr '\n' ' ')" >&2; return 2; }
    [ -f "$path" ] || { echo "$name is missing on disk: $path" >&2; return 1; }
    size=$(wc -c < "$path"); parts=$(((size + PART - 1) / PART)); [ "$parts" -lt 1 ] && parts=1
    echo "===== $name: $path$([ "$parts" -gt 1 ] && echo " (part $part of $parts)") ====="
    if [ "$parts" -eq 1 ]; then
        cat "$path"
    else
        awk -v want="$part" -v max="$PART" '{ n += length($0) + 1; p = int((n - 1) / max) + 1; if (p == want) print }' "$path"
        grep -sv "^part:$name " "$READ" > "$READ.tmp"; mv "$READ.tmp" "$READ"
        if [ "$part" -lt "$parts" ]; then
            echo "part:$name $part $(hash_of "$path")" >> "$READ"
            echo "===== $name continues: tools/agents/watch.sh rules $name $((part + 1)) ====="
            return 0
        fi
    fi
    echo "===== end of $name ====="
    mark "$name" "$path"
}

# A section of ROADMAP.md, whole: $1 its heading's text.
section() { awk -v h="## $1" '$0 == h { p = 1; next } /^## / { p = 0 } p' "$ROADMAP" 2>/dev/null | sed '/^[[:space:]]*$/d'; }
state() {
    local q g
    q=$(section "Open questions for the maintainer" | grep '^- ')
    g=$(section "Grants" | grep '^- `')
    echo "== Open questions for the maintainer (ROADMAP.md): $(printf '%s' "$q" | grep -c '^- ')"
    [ -n "$q" ] && printf '%s\n' "$q" | cut -c1-220
    echo "== Grants (ROADMAP.md; tools/agents/grants.sh list says which are spent): $(printf '%s' "$g" | grep -c '^- ')"
    [ -n "$g" ] && printf '%s\n' "$g" | cut -c1-220
    return 0
}

case ${1:-} in
here)
    [ -n "${2:-}" ] || { echo "usage: $0 here \$PASEO_AGENT_ID|none" >&2; exit 2; }
    mkdir -p "$STATE"
    if [ "$2" = none ]; then rm -f "$WHO"; echo "no orchestrator named"; exit 0; fi
    echo "$2" > "$WHO"; echo "the orchestrator is $2: the hooks act for it, and its rules are due until printed"
    exit 0
    ;;
who)
    [ -n "$ROLE" ] && { echo "$ROLE"; exit 0; }
    echo "no role: $WHO does not name this agent (${PASEO_AGENT_ID:-no PASEO_AGENT_ID})" >&2; exit 1
    ;;
due)
    [ -n "$ROLE" ] || exit 0
    list=$(due_list | grep -v 'missing on disk')
    [ -z "$list" ] && exit 0
    echo "$list"; exit 1
    ;;
brief)
    state
    if due_list | grep -q .; then echo "== Rule files due: read each whole, now, before anything else"; due_lines; fi
    exit 0
    ;;
rules)
    if [ -z "$ROLE" ]; then
        echo "This agent is not the orchestrator ($WHO does not name ${PASEO_AGENT_ID:-it}). A builder's rules are AGENTS.md and its brief."
        echo "A new orchestrator names itself first: tools/agents/watch.sh here \$PASEO_AGENT_ID"
        [ -n "${2:-}" ] && [ "${2:-}" != next ] && print_file "$2" "${3:-1}"
        exit 0
    fi
    case ${2:-} in
    "")
        print_file card
        echo
        if due_list | grep -v '^card' | grep -q .; then
            echo "Due, each to be read whole before you go on (printing is what clears it; run tools/agents/watch.sh rules next until nothing is due):"
            due_lines | grep -v 'the role card'
        else
            echo "No other rule file is due."
        fi
        ;;
    next)
        due_list | grep 'missing on disk' | sed 's/\t/: /; s/^/NOT FOUND, so not read: /'
        name=$(due_list | grep -v '^card' | grep -v 'missing on disk' | head -n 1 | cut -f1)
        if [ -z "$name" ]; then
            [ -n "$(due card "$(path_of card)")" ] && { print_file card; exit 0; }
            echo "Nothing is due."; exit 0
        fi
        part=$(grep -s "^part:$name " "$READ" | tail -n 1 | cut -d' ' -f2); part=$((${part:-0} + 1))
        print_file "$name" "$part"
        left=$(due_list | grep -v '^card' | grep -vc 'missing on disk')
        [ "$left" -gt 0 ] && echo "Still due: $left. Run tools/agents/watch.sh rules next again." || echo "Nothing else is due."
        ;;
    *) print_file "$2" "${3:-1}" ;;
    esac
    exit 0
    ;;
"") ;;
*) sed -n '2,22p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac

# The facts.
echo "Cera, $(date -u '+%F %H:%M UTC'). This agent: ${PASEO_AGENT_ID:-no PASEO_AGENT_ID}, role: ${ROLE:-none}."
state

echo "== The main checkout and the train"
if [ -d "$MAIN/.git" ] || [ -f "$MAIN/.git" ]; then
    dirty=$(git -C "$MAIN" status --porcelain --untracked-files=no 2>/dev/null | tr '\n' ' ')
    branch=$(git -C "$MAIN" branch --show-current 2>/dev/null)
    echo "main checkout: on ${branch:-no branch}, $([ -z "$dirty" ] && echo clean || echo "NOT CLEAN (merge.sh refuses until it is): $dirty")"
    if git -C "$MAIN" rev-parse -q --verify origin/develop >/dev/null 2>&1; then
        read -r ahead behind < <(git -C "$MAIN" rev-list --left-right --count develop...origin/develop 2>/dev/null)
        echo "develop: $(git -C "$MAIN" rev-parse --short develop), against origin/develop as last fetched: ${ahead:-?} ahead, ${behind:-?} behind"
    fi
else
    echo "main checkout: not found at $MAIN"
fi
if [ -e "$STATE/merge.lock" ] && ! flock -n "$STATE/merge.lock" true 2>/dev/null; then echo "merge train: running"; else echo "merge train: idle"; fi
[ -s "$STATE/merge-queue/pending" ] && echo "merge queue: $(grep -c . "$STATE/merge-queue/pending") waiting"
free=$(df -BG --output=avail "$HOME" 2>/dev/null | tail -n 1 | tr -dc 0-9)
echo "free disk: ${free:-?} GB$([ "${free:-999}" -lt 60 ] && echo " (below 60: tools/agents/worktree.sh disk, and ~/scratch leftovers)")"

if command -v paseo >/dev/null 2>&1 && [ -z "${CERA_WATCH_NO_PASEO:-}" ]; then
    echo "== Paseo"
    agents=$(timeout 15 paseo ls --json 2>/dev/null) || agents="[]"
    spaces=$(timeout 15 paseo workspace ls --json 2>/dev/null) || spaces="[]"
    WHO_ID=$(cat "$WHO" 2>/dev/null) AGENTS=$agents SPACES=$spaces python3 - <<'PY'
import json, os, re, subprocess
agents = json.loads(os.environ["AGENTS"] or "[]"); spaces = json.loads(os.environ["SPACES"] or "[]")
rid = os.environ.get("WHO_ID", "").strip()
a = next((x for x in agents if x.get("id") == rid), None) if rid else None
if not rid:
    print("orchestrator: none named (tools/agents/watch.sh here $PASEO_AGENT_ID)")
elif not a:
    print("orchestrator: %s, which Paseo no longer lists" % rid[:7])
else:
    beats = (a.get("backgroundWork") or {}).get("heartbeatCount", 0)
    note = " (more than one wakes it more than once: delete the older)" if beats > 1 else ""
    print("orchestrator: %s %s, %s, heartbeats: %d%s" % (rid[:7], a.get("name"), a.get("status"), beats, note))
live = {}
for a in agents:
    if a.get("status") in ("running", "idle", "initializing") and not a.get("archivedAt"):
        live.setdefault(a.get("workspaceId"), []).append(a)   # an agent's cwd is written with ~, a workspace's whole
odd = []
for w in spaces:
    name, cwd, wid = w.get("name", ""), w.get("cwd", ""), w.get("workspaceId")
    if not name.startswith("Cera [") or "/worktrees/" not in cwd or not os.path.isdir(cwd):
        continue
    git = lambda *a: subprocess.run(["git", "-C", cwd, *a], capture_output=True, text=True).stdout.strip()
    branch, dirty = git("branch", "--show-current"), bool(git("status", "--porcelain"))
    base = os.path.basename(cwd)
    if name.startswith("Cera [spare]"):
        if branch or dirty:
            odd.append("%s is titled spare and is %s" % (base, "on " + branch if branch else "not clean"))
        if live.get(wid):
            odd.append("%s is titled spare and has an agent in it (%s)" % (base, live[wid][0].get("name")))
    elif not name.startswith("Cera [merge]") and not live.get(wid):
        odd.append("%s is titled \"%s\" and no agent is in it (waiting in the train: [merge]; done: release it)" % (base, name))
print("workspaces whose title and state disagree: " + ("none" if not odd else ""))
for o in odd:
    print("  " + o)
PY
fi

echo "== Rules"
if [ -z "$ROLE" ]; then
    echo "not the orchestrator: nothing is due for a builder beyond AGENTS.md and its brief"
elif due_list | grep -q .; then
    echo "DUE, each to be read whole now, before anything else:"; due_lines
else
    echo "no rule file is due"
fi
