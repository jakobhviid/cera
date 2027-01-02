#!/bin/bash
# What is true now, for a long-running role (docs/design/po-and-orchestrator.md, section 8): run by the heartbeat's
# text, by the hooks after a summary and on a prompt, and by hand. It reads; it changes nothing but its own note of
# which rule files this instance has had printed.
#
#   tools/agents/watch.sh             # the facts: the open decisions and what each blocks, the settled and not
#                                     # applied, the main checkout, develop against origin, the merge train, the
#                                     # free disk, the heartbeats, workspaces whose title and state disagree, and
#                                     # which rule files are due
#   tools/agents/watch.sh brief       # the decisions and the due rule files only (what the hooks print)
#   tools/agents/watch.sh rules       # the role card, whole, and the list of rule files that are due
#   tools/agents/watch.sh rules next  # the next due file, whole; run until it says nothing is due
#   tools/agents/watch.sh rules NAME [PART]   # one file, whole (a long one in parts), due or not
#   tools/agents/watch.sh who         # this agent's role, from the register's who.md
#   tools/agents/watch.sh due         # exit 1 and "name<TAB>why" for each due file (the hook's check before an act)
#
# A rule file is due when this instance has never had it printed, when it changed on disk since (by its hash), or
# when a summary was written since (the maintainer, 2027-01-02, D-0169: "after a compact, it MUST re-read it's
# associated skills"). A point-of-use file (use_files) is due when it changed on disk since it was printed, and for
# the orchestrator after every summary. Printing it here is the only thing that clears the notice: a rule is read
# from its file, never taken from a summary or a handover note. While anything is due, the hook refuses the role's
# acts (hook.py, "due"); reading and this script stay open, so the way out is never blocked.
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)
STATE=${CERA_AGENTS_STATE:-$HOME/.local/state/cera-agents}
MAIN=${CERA_MAIN:-/var/home/jakob/developer/Private/cera}
SKILLS=${CERA_GLOBAL_SKILLS:-$HOME/.agents/skills}
D=$HERE/decisions.sh
AGENT=${PASEO_AGENT_ID:-${CLAUDE_CODE_SESSION_ID:-nobody}}
ROLE=${CERA_ROLE:-$("$D" who 2>/dev/null)}
READ=$STATE/rules-read/$AGENT
PART=24000   # characters a part holds at most: a command's output past 30,000 is cut to a preview
mkdir -p "$STATE/rules-read"

# The rule files of a role, "name<TAB>path", the card first. The rest of a role's reading is at the point of use
# (the card's "before this, read that"): those are printed by name, watched for changes, and for the orchestrator
# read again after every summary.
rule_files() {
    case $ROLE in
    orchestrator)
        printf 'card\t%s\n' "$ROOT/.claude/skills/orchestrate/core.md"
        printf 'orchestrate\t%s\n' "$ROOT/.claude/skills/orchestrate/SKILL.md"
        printf 'paseo-orchestrator\t%s\n' "$SKILLS/paseo-orchestrator/SKILL.md"
        printf 'subagents\t%s\n' "$SKILLS/paseo-subagents/SKILL.md"
        printf 'usage\t%s\n' "$SKILLS/paseo-usage/SKILL.md"
        printf 'planning\t%s\n' "$SKILLS/paseo-wave-work-planning/SKILL.md"
        printf 'away\t%s\n' "$SKILLS/paseo-away-mode/SKILL.md"
        ;;
    po)
        printf 'card\t%s\n' "$ROOT/.claude/skills/product-owner/SKILL.md"
        ;;
    esac
}
use_files() {
    printf 'local-worker\t%s\n' "$SKILLS/paseo-local-worker/SKILL.md"
    printf 'mac-brief\t%s\n' "$ROOT/.claude/skills/orchestrate/mac-brief.md"
    printf 'release\t%s\n' "$ROOT/.claude/skills/release/SKILL.md"
    printf 'product-owner\t%s\n' "$ROOT/.claude/skills/product-owner/SKILL.md"
    printf 'design\t%s\n' "$ROOT/docs/design/po-and-orchestrator.md"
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
# for the orchestrator after a summary (never before the first one, since it is read at the point of use).
due() {
    local name=$1 path=$2 kind=${3:-} line sha sums n
    [ -f "$path" ] || { [ "$kind" = use ] || echo "missing on disk ($path)"; return; }
    line=$(grep -s "^$name " "$READ" | tail -n 1)
    n=$(summaries)
    if [ -z "$line" ]; then
        if [ "$kind" != use ]; then echo "never printed for this instance"
        elif [ "$ROLE" = orchestrator ] && [ "$n" -gt 0 ]; then echo "not read since the last summary"; fi
        return
    fi
    read -r _ sha _ sums <<<"$line"
    if [ "$sha" != "$(hash_of "$path")" ]; then echo "changed on disk since you read it"; return; fi
    [ "$kind" = use ] && [ "$ROLE" != orchestrator ] && return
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

decisions() { # $1: --brief for the hooks' short form
    echo "== Decisions (tools/agents/decisions.sh show D-NNNN reads one)"
    "$D" open ${1:-} 2>&1
}

case ${1:-} in
who)
    [ -n "$ROLE" ] && { echo "$ROLE"; exit 0; }
    echo "no role: the register's who.md does not name this agent (${PASEO_AGENT_ID:-no PASEO_AGENT_ID})" >&2; exit 1
    ;;
due)
    [ -n "$ROLE" ] || exit 0
    list=$(due_list | grep -v 'missing on disk')
    [ -z "$list" ] && exit 0
    echo "$list"; exit 1
    ;;
brief)
    decisions --brief
    if due_list | grep -q .; then echo "== Rule files due: read each whole, now, before anything else"; due_lines; fi
    exit 0
    ;;
rules)
    if [ -z "$ROLE" ]; then
        echo "This agent holds no long-running role (who.md does not name ${PASEO_AGENT_ID:-it}). A builder's rules are AGENTS.md and its brief."
        echo "A new orchestrator or PO registers first: tools/agents/decisions.sh here orchestrator|po \$PASEO_AGENT_ID"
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
*) sed -n '2,24p' "$0" | sed 's/^# \{0,1\}//'; exit 2 ;;
esac

# The facts.
echo "Cera, $(date -u '+%F %H:%M UTC'). This agent: ${PASEO_AGENT_ID:-no PASEO_AGENT_ID}, role: ${ROLE:-none}."
decisions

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
    WHO_FILE="${CERA_DECISIONS_DIR:-$STATE/decisions}/who.md" AGENTS=$agents SPACES=$spaces python3 - <<'PY'
import json, os, re, subprocess
agents = json.loads(os.environ["AGENTS"] or "[]"); spaces = json.loads(os.environ["SPACES"] or "[]")
who = {}
try:
    for line in open(os.environ["WHO_FILE"]):
        m = re.match(r"(orchestrator|po): (\S+)", line)
        if m and m.group(2) != "none":
            who[m.group(1)] = m.group(2)
except OSError:
    pass
for role in ("orchestrator", "po"):
    rid = who.get(role)
    if not rid:
        print("%s: none written in who.md" % role); continue
    a = next((x for x in agents if x.get("id") == rid), None)
    if not a:
        print("%s: %s, which Paseo no longer lists" % (role, rid[:7])); continue
    beats = (a.get("backgroundWork") or {}).get("heartbeatCount", 0)
    note = ""
    if role == "po" and beats:
        note = " (the PO has no heartbeat: delete it)"
    if role == "orchestrator" and beats > 1:
        note = " (more than one wakes it more than once: delete the older)"
    print("%s: %s %s, %s, heartbeats: %d%s" % (role, rid[:7], a.get("name"), a.get("status"), beats, note))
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
    echo "no role: nothing is due for a builder beyond AGENTS.md and its brief"
elif due_list | grep -q .; then
    echo "DUE, each to be read whole now, before anything else:"; due_lines
else
    echo "no rule file is due"
fi
