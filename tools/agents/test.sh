#!/bin/bash
# The decision register, its three checks, watch.sh and the hooks, tried against a scratch repository with a state
# folder of its own: nothing here reads or writes the real register, the main checkout or Paseo. The gate runs it
# (tools/agents/gate.sh), and so does the merge train's docs-only gate, since these scripts count as docs there.
#
#   tools/agents/test.sh        # ends "agents-test: N passed", or lists what failed and exits 1
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d "${TMPDIR:-/tmp}/cera-agents-test.XXXXXX")
trap 'rm -rf "$T"' EXIT
export CERA_MAIN=$T/main CERA_AGENTS_STATE=$T/state CERA_DECISIONS_DIR=$T/state/decisions CERA_GLOBAL_SKILLS=$T/skills
export CERA_WATCH_NO_PASEO=1 CERA_WORKTREES=$T/worktrees CLAUDE_CONFIG_DIR=$T/claude
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.invalid
unset PASEO_AGENT_ID CERA_ROLE CLAUDE_CODE_SESSION_ID CERA_TRANSCRIPT CERA_DECISIONS_NOW CLAUDECODE
D=$HERE/decisions.sh
W=$HERE/watch.sh
ORCH=11111111-aaaa-4aaa-8aaa-111111111111
PO=22222222-bbbb-4bbb-8bbb-222222222222
BUILDER=33333333-cccc-4ccc-8ccc-333333333333
PASS=0; FAILED=()

ok() { local n=$1; shift; if "$@" >"$T/out" 2>&1; then PASS=$((PASS + 1)); else FAILED+=("$n (should pass): $(tail -n 2 "$T/out" | tr '\n' ' ')"); fi; }
no() { local n=$1; shift; if "$@" >"$T/out" 2>&1; then FAILED+=("$n (should be refused)"); else PASS=$((PASS + 1)); fi; }
# The last command's output holds (has) or lacks (hasnt) a pattern.
has() { if grep -q -- "$2" "$T/out"; then PASS=$((PASS + 1)); else FAILED+=("$1: no \"$2\" in: $(head -c 300 "$T/out" | tr '\n' ' ')"); fi; }
hasnt() { if grep -q -- "$2" "$T/out"; then FAILED+=("$1: \"$2\" in the output"); else PASS=$((PASS + 1)); fi; }
# A hook run: hook NAME EXPECTED-EXIT AGENT EVENT JSON
hook() {
    local n=$1 want=$2 agent=$3 event=$4 json=$5 got
    if [ -n "$agent" ]; then printf '%s' "$json" | PASEO_AGENT_ID=$agent "$HERE/hook.sh" "$event" >"$T/out" 2>&1; got=$?
    else printf '%s' "$json" | "$HERE/hook.sh" "$event" >"$T/out" 2>&1; got=$?; fi
    if [ "$got" = "$want" ]; then PASS=$((PASS + 1)); else FAILED+=("$n: exit $got, not $want: $(head -c 300 "$T/out" | tr '\n' ' ')"); fi
}
# Prints every due rule file for agent $1, as the role would after a start or a summary.
read_rules() {
    PASEO_AGENT_ID=$1 "$W" rules >/dev/null 2>&1
    for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14; do
        PASEO_AGENT_ID=$1 "$W" rules next >"$T/rules-out" 2>&1; grep -q "Nothing else is due\|Nothing is due" "$T/rules-out" && break
    done
}
bash_json() { python3 -c 'import json,sys; print(json.dumps({"hook_event_name":"PreToolUse","tool_name":"Bash","cwd":sys.argv[1],"tool_input":{"command":sys.argv[2]}}))' "$1" "$2"; }
tool_json() { python3 -c 'import json,sys; print(json.dumps({"hook_event_name":"PreToolUse","tool_name":sys.argv[1],"cwd":sys.argv[2],"tool_input":json.loads(sys.argv[3])}))' "$1" "$2" "$3"; }

# A scratch repository standing in for the main checkout, with a remote.
mkdir -p "$T/main" "$T/skills/paseo-orchestrator" "$T/skills/paseo-subagents" "$T/skills/paseo-usage" "$T/skills/paseo-wave-work-planning" "$T/skills/paseo-away-mode" "$T/worktrees"
git init -q -b develop "$T/main"
printf '# Design\n\nMonth pages: nothing is cut.\n' > "$T/main/DESIGN.md"
printf '# Roadmap\n\n- an old line (approved 2026-12-30)\n' > "$T/main/ROADMAP.md"
git -C "$T/main" add -A && git -C "$T/main" -c commit.gpgsign=false commit -q -m init
git init -q --bare "$T/remote.git" && git -C "$T/main" remote add origin "$T/remote.git" && git -C "$T/main" push -q origin develop
for s in paseo-orchestrator paseo-subagents paseo-usage paseo-wave-work-planning paseo-away-mode; do echo "the $s skill" > "$T/skills/$s/SKILL.md"; done

# 1. Before the register exists: nothing is blocked, and nothing outward is granted.
ok "open with no register" "$D" open; has "open with no register" "No register yet"
ok "nothing blocked with no register" "$D" blocked package:C7
no "nothing granted with no register" "$D" granted action:publish-beta
hook "no register: a role-less hook passes" 0 "$ORCH" pre "$(bash_json "$T/main" "git commit -m x")"

# 2. A record: what it must say. A decision's draft is in the fixed form (D-0162), each heading with text.
form_draft() { # the draft, leaving out the section named by $1 (or none)
    local name
    for name in "Question|Should Month scroll continuously?" \
        "What the design and the register say|DESIGN.md, Month: nothing is cut. No record bears on it." \
        "What the reference app does|Apple's Calendar scrolls by weeks." \
        "What Proton supports|Nothing applies: the events are fetched the same either way." \
        "Options|A. Keep paging: nothing to build.
B. Scroll: one package (M)." \
        "Recommendation|A: paging keeps today's week in view."; do
        [ "${name%%|*}" = "${1:-}" ] || printf '## %s\n%s\n\n' "${name%%|*}" "${name#*|}"
    done
}
form_draft > "$T/draft.md"
for left in "What the design and the register say" "What the reference app does" "What Proton supports" "Options" "Recommendation"; do
    form_draft "$left" > "$T/thin.md"
    no "a draft with no \"## $left\" is refused" "$D" new --by orchestrator --kind decision --title "Thin" --blocks none --file "$T/thin.md"
    has "the refusal names \"## $left\"" "no \"## $left\""
done
form_draft | sed 's/^B\. Scroll: one package (M)\./B. Scroll./' > "$T/thin.md"
no "an option with no cost is refused" "$D" new --by orchestrator --kind decision --title "Thin" --blocks none --file "$T/thin.md"; has "the refusal names the option" "has no cost"
form_draft | sed '/^B\. /d' > "$T/thin.md"
no "one option is no choice" "$D" new --by orchestrator --kind decision --title "Thin" --blocks none --file "$T/thin.md"; has "the refusal asks for two" "fewer than two options"
no "a decision with no draft is refused" "$D" new --by orchestrator --kind decision --title "Thin" --blocks none; has "a decision with no draft names the form" "## What Proton supports"
no "blocks must be written out" "$D" new --by orchestrator --kind decision --title "Month scrolling" --file "$T/draft.md"
no "a confirm blocks nothing" "$D" new --by orchestrator --kind confirm --title "A chip" --blocks package:C7
no "a grant names its act" "$D" new --by orchestrator --kind grant --title "A beta" --blocks none
ok "a new record" "$D" new --by orchestrator --kind decision --title "Month scrolling" --blocks package:C7,path:linux/month.rs --file "$T/draft.md" --from "from C3's leftovers"
has "a new record" "D-0001"
ok "the branch is made" git -C "$T/main" rev-parse --verify -q refs/heads/decisions
ok "the worktree is on it" test "$(git -C "$T/state/decisions" branch --show-current)" = decisions
ok "the main checkout stays on develop" test "$(git -C "$T/main" branch --show-current)" = develop
ok "the main checkout stays clean" test -z "$(git -C "$T/main" status --porcelain)"
ok "the register is sound" "$D" check

# 3. An open record blocks what it names and nothing else.
no "the package is blocked" "$D" blocked package:C7; has "the package is blocked" "blocked by D-0001"
no "the path is blocked" "$D" blocked path:linux/month.rs
ok "another package goes on" "$D" blocked package:C8
ok "another path goes on" "$D" blocked path:linux/week.rs
ok "the listing" "$D" open; has "the listing ends with what goes on" "do not name goes on"
ok "widened" "$D" widen D-0001 --by orchestrator path:mac/Month
no "the folder's files are blocked" "$D" blocked path:mac/Month/View.swift
no "take refuses a blocked package" "$HERE/worktree.sh" take feat/c7 Sonnet "C7 month"; has "take names the record" "D-0001"
"$HERE/worktree.sh" take feat/c8 Sonnet "C8 week" >"$T/out" 2>&1; has "take goes on for another package" "no spare worktree"

# 4. The orchestrator asks and records (D-0162). One question at a time, a recommendation first.
ok "a recommendation" "$D" recommend D-0001 --by orchestrator "A: paging keeps today's week in view"
no "a recommendation does not bend" "$D" recommend D-0001 --by orchestrator "B: on second thought"
ok "it changes with a new fact" "$D" recommend D-0001 --by orchestrator "B: the weeks can keep their height" --fact "the Mac's view scrolls by weeks"
ok "asked" "$D" move D-0001 asked --by orchestrator
ok "a second record" "$D" new --by orchestrator --kind decision --title "A preview line" --blocks none --file "$T/draft.md"
ok "its recommendation" "$D" recommend D-0002 --by orchestrator "A: as built"
no "one question at a time" "$D" move D-0002 asked --by orchestrator; has "one question at a time" "D-0001 is asked"
no "a builder moves nothing" "$D" move D-0002 queued --by MR2

# 5. The maintainer's words, and only they, settle it.
no "an answer is words" "$D" answer D-0001 --by orchestrator --read-as approves --said "2027-01-02 11:52 UTC, the chat" --outcome "x"
ok "consider is not a yes" "$D" answer D-0001 --by orchestrator --read-as consider --said "2027-01-02 11:40 UTC, the chat" --words "consider if it's right"
has "consider moves nothing" "stays asked"
no "still blocked after consider" "$D" blocked package:C7
no "a settlement says what is now so" "$D" answer D-0001 --by orchestrator --read-as approves --said "2027-01-02 11:52 UTC, the chat" --words "B, but keep today's week in view"
ok "approved with a change" "$D" answer D-0001 --by orchestrator --read-as changes --said "2027-01-02 11:52 UTC, the chat" --words "B, but keep today's week in view" --outcome "Month scrolls; today's week stays in view." --rules-out "paging"
has "the receipt is asked for" "receipt"
ok "the package is free" "$D" blocked package:C7
ok "shown" "$D" show D-0001; has "the words are quoted whole" "> B, but keep today's week in view"; has "the earlier words stay" "consider if it's right"
ok "the register is sound after a settlement" "$D" check
no "an unsettled record is not applied" "$D" applied D-0002 --by orchestrator --commit abc1234
ok "applied" "$D" applied D-0001 --by orchestrator --commit abc1234
ok "closed records are kept" test -n "$(ls "$T"/state/decisions/closed/*/D-0001-*.md)"
ok "a second may now be asked" "$D" move D-0002 asked --by orchestrator

# 6. A hold is released by their words alone.
no "never asked, so not settled without saying when it was put" "$D" new --by orchestrator --kind decision --title "x" --blocks none --file "$T/draft.md" --state settled
ok "a third record" "$D" new --by orchestrator --kind decision --title "Fetch ahead" --blocks action:fetch-ahead --file "$T/draft.md"
no "words settle a question that was put" "$D" answer D-0003 --by orchestrator --read-as approves --said "t, the chat" --words "yes" --outcome "built"
ok "approved and held" "$D" answer D-0003 --by orchestrator --read-as holds --said "t, the chat" --words "yes, but what about the count?" --outcome "Fetch ahead, once the count is answered." --asked "put in the chat that morning"
no "a held record blocks" "$D" blocked action:fetch-ahead; has "a held record blocks" "(held)"
no "reconsidering is no release" "$D" move D-0003 queued --by orchestrator
no "applied is not for a held record" "$D" applied D-0003 --by orchestrator --commit abc
ok "their words release it" "$D" answer D-0003 --by orchestrator --read-as releases --said "t2, the chat" --words "go ahead"
ok "released" "$D" blocked action:fetch-ahead

# 7. A grant is for one act, once.
ok "a grant raised" "$D" new --by orchestrator --kind grant --title "Publish build 202701021800 to beta" --blocks none --releases action:publish-beta
no "a grant not settled grants nothing" "$D" granted action:publish-beta
RELEASE=$HERE/../../ci/release.sh
no "release.sh asks an agent for its grant" env PASEO_AGENT_ID="$BUILDER" "$RELEASE" publish no-such-build-of-the-test beta
has "release.sh asks an agent for its grant" "no unspent grant for action:publish-beta"
no "the maintainer's own shell needs none" "$RELEASE" publish no-such-build-of-the-test beta
has "the maintainer's own shell needs none" "no build no-such-build-of-the-test"
no "a dry run needs none" env PASEO_AGENT_ID="$BUILDER" "$RELEASE" publish no-such-build-of-the-test beta --dry-run
has "a dry run needs none" "no build no-such-build-of-the-test"
ok "granted by their words" "$D" answer D-0004 --by orchestrator --read-as approves --said "t, the chat" --words "publish it to beta" --outcome "Build 202701021800 goes to beta." --asked "put in the chat"
ok "the grant is found" "$D" granted action:publish-beta; has "the grant is found" "granted by D-0004"
no "a grant for beta is none for stable" "$D" granted action:publish-stable
no "with its grant release.sh goes on to the build" env PASEO_AGENT_ID="$BUILDER" "$RELEASE" publish no-such-build-of-the-test beta
has "with its grant release.sh goes on to the build" "no build no-such-build-of-the-test"
no "and stable still asks for its own" env PASEO_AGENT_ID="$BUILDER" "$RELEASE" publish no-such-build-of-the-test stable
has "and stable still asks for its own" "no unspent grant for action:publish-stable"
ok "spent" "$D" applied D-0004 --by release --commit "Cera 0.2.0 (build 202701021800) on beta"
no "a spent grant is not used twice" "$D" granted action:publish-beta

# 8. Answered from the record: only word for word.
ok "a fourth record" "$D" new --by orchestrator --kind decision --title "Month cut short" --blocks none --file "$T/draft.md"
no "a quote that is not there" "$D" from-the-record D-0005 --by orchestrator --file DESIGN.md --quote "Month may be cut" --outcome "x"
ok "a quote that is there" "$D" from-the-record D-0005 --by orchestrator --file DESIGN.md --quote "Month pages: nothing is cut." --outcome "Nothing is cut."

# 9. The orchestrator's own commit: no blocked path, no approval without a settled record.
git -C "$T/main" worktree add -q -b orchestrator/try "$T/roadmap" develop
ok "a sixth record, blocking a file" "$D" new --by orchestrator --kind decision --title "The tray" --blocks path:tray.md --file "$T/draft.md"
commit_line() { git -C "$T/roadmap" reset -q --hard develop; printf '%s\n' "$1" >> "$T/roadmap/${2:-ROADMAP.md}"; git -C "$T/roadmap" add -A; git -C "$T/roadmap" -c commit.gpgsign=false commit -q -m edit; }
commit_line "- Month scrolling (approved 2099-01-02)"
no "approved with no record" "$D" check-commit develop...orchestrator/try --repo "$T/roadmap"; has "approved with no record" "names no record"
commit_line "- The preview line (D-0002, approved 2099-01-02)"
no "approved citing an open record" "$D" check-commit develop...orchestrator/try --repo "$T/roadmap"; has "approved citing an open record" "not settled"
commit_line "- Month scrolling (D-0001, approved 2027-01-02)"
ok "approved citing a settled record" "$D" check-commit develop...orchestrator/try --repo "$T/roadmap"
commit_line "- a suggestion, not approved, no package"
ok "not approved is no approval" "$D" check-commit develop...orchestrator/try --repo "$T/roadmap"
commit_line "- an old plan moved (approved 2026-12-30)"
ok "an approval from before the register keeps its date" "$D" check-commit develop...orchestrator/try --repo "$T/roadmap"
commit_line "the tray, changed" tray.md
no "a blocked path" "$D" check-commit develop...orchestrator/try --repo "$T/roadmap"; has "a blocked path" "blocked by D-0006"
ok "the orchestrator's worktree" env CERA_AGENTS_STATE="$T/state2" "$HERE/worktree.sh" roadmap; has "the orchestrator's worktree" "orchestrator/roadmap"

# 10. The register never leaves the workstation; everything else is pushed as before.
no "the register is not pushed" git -C "$T/main" push -q origin decisions
no "nor with --all" git -C "$T/main" push -q --all origin
ok "develop is pushed as before" git -C "$T/main" push -q origin develop
ok "nothing of it is on the remote" test -z "$(git -C "$T/remote.git" for-each-ref refs/heads/decisions)"

# 11. Who is who: a builder is never touched.
ok "the orchestrator is written" "$D" here orchestrator "$ORCH"
ok "who" env PASEO_AGENT_ID="$ORCH" "$D" who; has "who" "orchestrator"
no "a builder has no role" env PASEO_AGENT_ID="$BUILDER" "$D" who
in_main_commit=$(bash_json "$T/main" "git commit -am 'docs: x'")
hook "a builder's commit passes, even in the main checkout" 0 "$BUILDER" pre "$in_main_commit"; hasnt "a builder hears nothing" "."
hook "no agent ID: nothing" 0 "" pre "$in_main_commit"
hook "a builder's push passes" 0 "$BUILDER" pre "$(bash_json "$T/roadmap" "git push origin main --tags")"
hook "a builder's prompt prints nothing" 0 "$BUILDER" prompt '{"hook_event_name":"UserPromptSubmit","prompt":"x"}'; hasnt "a builder's prompt prints nothing" "."
hook "a builder's summary prints nothing" 0 "$BUILDER" start '{"hook_event_name":"SessionStart","source":"compact"}'; hasnt "a builder's summary prints nothing" "."

# 11b. Rules due: no act until they are read, and the way out never blocked (D-0169).
hook "a due rule file refuses an act" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git commit -am 'docs: roadmap'")"; has "the refusal names the file" "orchestrate (never printed"; has "the refusal names the way out" "watch.sh rules next"
hook "and an agent's start" 2 "$ORCH" pre "$(tool_json mcp__paseo__create_agent "$T/main" '{"title":"Cera [Sonnet] C8 week"}')"
hook "and an edit" 2 "$ORCH" pre "$(tool_json Edit "$T" "{\"file_path\":\"$T/roadmap/ROADMAP.md\"}")"
hook "a write by redirection is an act" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "cat a > ROADMAP.md")"
hook "watch.sh is never refused" 0 "$ORCH" pre "$(bash_json "$T/main" "tools/agents/watch.sh rules next")"
hook "reading is never refused" 0 "$ORCH" pre "$(bash_json "$T/main" "cat AGENTS.md | head -n 5 && git log --oneline -3 2>/dev/null; tools/agents/decisions.sh open")"
read_rules "$ORCH"
hook "printing them lifts the refusal" 0 "$ORCH" pre "$(bash_json "$T/roadmap" "git commit -am 'docs: roadmap'")"

# 12. The orchestrator: the acts that pass through no script of Cera's.
hook "a hand commit in the main checkout" 2 "$ORCH" pre "$in_main_commit"; has "the refusal says the rule and why" "merge.sh"
hook "the same with git -C" 2 "$ORCH" pre "$(bash_json "$T" "git -C $T/main commit -m x")"
hook "the same after cd" 2 "$ORCH" pre "$(bash_json "$T" "cd $T/main && git add -A && git commit -m x")"
hook "a hand push in the main checkout" 2 "$ORCH" pre "$(bash_json "$T/main" "git push origin develop")"
hook "under the merge lock it passes" 0 "$ORCH" pre "$(bash_json "$T/main" "flock $T/state/merge.lock git commit -m x")"
hook "a commit in its own worktree passes" 0 "$ORCH" pre "$(bash_json "$T/roadmap" "git commit -am 'docs: roadmap'")"
hook "reading the main checkout passes" 0 "$ORCH" pre "$(bash_json "$T/main" "git status && git log --oneline -3")"
hook "talking about a commit passes" 0 "$ORCH" pre "$(bash_json "$T/main" "echo git commit is refused here")"
hook "the merge train passes" 0 "$ORCH" pre "$(bash_json "$T/main" "setsid nohup tools/agents/merge.sh $T/roadmap > log 2>&1 &")"
hook "publishing with no grant" 2 "$ORCH" pre "$(bash_json "$T/main" "ci/release.sh publish 202701021800 beta")"; has "publishing names the grant" "action:publish-beta"
hook "a dry run needs none" 0 "$ORCH" pre "$(bash_json "$T/main" "ci/release.sh publish 202701021800 beta --dry-run")"
hook "a build needs none" 0 "$ORCH" pre "$(bash_json "$T/main" "ci/release.sh build")"
hook "a tag with no grant" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git tag -s v0.2.0 -m x")"
hook "listing tags passes" 0 "$ORCH" pre "$(bash_json "$T/roadmap" "git tag -l 'v*'")"
hook "main with no grant" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git push origin abc123:main")"
hook "the register is never pushed" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git push origin decisions")"
hook "a record is not edited by hand" 2 "$ORCH" pre "$(tool_json Edit "$T" "{\"file_path\":\"$T/state/decisions/open/x.md\"}")"
hook "its own files are its own" 0 "$ORCH" pre "$(tool_json Edit "$T" "{\"file_path\":\"$T/roadmap/ROADMAP.md\"}")"
agent() { tool_json mcp__paseo__create_agent "$T/main" "$1"; }
hook "an agent with no title form" 2 "$ORCH" pre "$(agent '{"title":"fix the tray","provider":"claude/claude-sonnet-5-5","workspaceId":"w1","settings":{"thinkingOptionId":"medium"},"initialPrompt":"x"}')"
hook "an agent with no model named" 2 "$ORCH" pre "$(agent '{"title":"Cera [Sonnet] C8 week","provider":"claude","workspaceId":"w1","settings":{"thinkingOptionId":"medium"},"initialPrompt":"x"}')"
hook "an agent with no effort" 2 "$ORCH" pre "$(agent '{"title":"Cera [Sonnet] C8 week","provider":"claude/claude-sonnet-5-5","workspaceId":"w1","initialPrompt":"x"}')"
hook "an agent with no worktree" 2 "$ORCH" pre "$(agent '{"title":"Cera [Sonnet] C8 week","provider":"claude/claude-sonnet-5-5","settings":{"thinkingOptionId":"medium"},"initialPrompt":"x"}')"
hook "an agent as it should be" 0 "$ORCH" pre "$(agent '{"title":"Cera [Sonnet] C8 week","provider":"claude-work/claude-sonnet-5-5","workspaceId":"w1","settings":{"thinkingOptionId":"medium"},"initialPrompt":"x"}')"
hook "the local model needs no effort" 0 "$ORCH" pre "$(agent '{"title":"Cera [Nano] C8 tests","provider":"opencode/cawl/nano","workspaceId":"w1","initialPrompt":"x"}')"
ok "a package blocked again" "$D" new --by orchestrator --kind decision --title "Week numbers" --blocks package:C9 --file "$T/draft.md"
hook "an agent on a blocked package" 2 "$ORCH" pre "$(agent '{"title":"Cera [Sonnet] C9 week numbers","provider":"claude/claude-sonnet-5-5","workspaceId":"w1","settings":{"thinkingOptionId":"medium"},"initialPrompt":"x"}')"; has "the record is named" "D-0007"
fable='{"title":"Cera [Fable] C8 review","provider":"claude/claude-fable-5-2","workspaceId":"w1","settings":{"thinkingOptionId":"high"},"initialPrompt":"x"}'
hook "Fable with no grant" 2 "$ORCH" pre "$(agent "$fable")"; has "Fable names the grant" "action:start-fable"
ok "a Fable grant" "$D" new --by orchestrator --kind grant --title "One Fable instance for the C8 review" --blocks none --releases action:start-fable
ok "granted" "$D" answer D-0008 --by orchestrator --read-as approves --said "t, the chat" --words "yes, use fable for that one" --outcome "One Fable instance reviews C8." --asked "put in the chat"
hook "Fable on its grant" 0 "$ORCH" pre "$(agent "$fable")"
hook "the grant is spent once the agent is started" 0 "$ORCH" post "$(python3 -c 'import json,sys; print(json.dumps({"hook_event_name":"PostToolUse","tool_name":"mcp__paseo__create_agent","tool_input":json.loads(sys.argv[1]),"tool_response":{"agentId":"44444444-dddd-4ddd-8ddd-444444444444"}}))' "$fable")"
hook "a second Fable needs a new grant" 2 "$ORCH" pre "$(agent "$fable")"
send() { tool_json mcp__paseo__send_agent_prompt "$T/main" "$1"; }
hook "an interrupt to a builder" 2 "$ORCH" pre "$(send "{\"agentId\":\"$BUILDER\",\"prompt\":\"new idea\",\"activeTurnBehavior\":\"interrupt\"}")"; has "the interrupt's reason" "wasted tokens"
hook "a queued message to a builder" 0 "$ORCH" pre "$(send "{\"agentId\":\"$BUILDER\",\"prompt\":\"MERGED\",\"activeTurnBehavior\":\"queue\"}")"
hook "a builder's model is not changed" 2 "$ORCH" pre "$(tool_json mcp__paseo__update_agent "$T/main" "{\"agentId\":\"$BUILDER\",\"settings\":{\"model\":\"claude-haiku-5-5\"}}")"
hook "a builder is renamed freely" 0 "$ORCH" pre "$(tool_json mcp__paseo__update_agent "$T/main" "{\"agentId\":\"$BUILDER\",\"name\":\"Cera [merge] C8\"}")"
hook "a successor is detached" 2 "$ORCH" pre "$(agent '{"title":"Cera [Orchestrator] away mode","provider":"claude-work/claude-opus-5-5","settings":{"thinkingOptionId":"high"},"initialPrompt":"x"}')"
hook "a successor, detached, in its own workspace" 0 "$ORCH" pre "$(agent '{"title":"Cera [Orchestrator] away mode","provider":"claude-work/claude-opus-5-5","detached":true,"settings":{"thinkingOptionId":"high"},"initialPrompt":"x"}')"
po_agent='{"title":"Cera [PO]","provider":"claude-work/claude-opus-5-5","workspaceId":"w9","detached":true,"settings":{"thinkingOptionId":"high"},"initialPrompt":"x"}'
hook "a PO is started on \"start a PO\", with no record" 0 "$ORCH" pre "$(agent "$po_agent")"
hook "a PO is detached" 2 "$ORCH" pre "$(agent '{"title":"Cera [PO]","provider":"claude-work/claude-opus-5-5","workspaceId":"w9","settings":{"thinkingOptionId":"high"},"initialPrompt":"x"}')"
hook "a PO has a worktree of its own" 2 "$ORCH" pre "$(agent '{"title":"Cera [PO]","provider":"claude-work/claude-opus-5-5","detached":true,"settings":{"thinkingOptionId":"high"},"initialPrompt":"x"}')"

# 13. What the hooks print: the decisions on a prompt, the card after a summary, and not twice in a row.
hook "a prompt prints the decisions" 0 "$ORCH" prompt '{"hook_event_name":"UserPromptSubmit","prompt":"heartbeat"}'; has "a prompt prints the decisions" "Open records"
hook "and is quiet the next time" 0 "$ORCH" prompt '{"hook_event_name":"UserPromptSubmit","prompt":"again"}'; hasnt "quiet the next time" "Open records"
ok "a record changes" "$D" note D-0002 --by orchestrator "a fact"
hook "a changed register is printed again" 0 "$ORCH" prompt '{"hook_event_name":"UserPromptSubmit","prompt":"again"}'; has "printed again" "Open records"
hook "a summary prints the card" 0 "$ORCH" start '{"hook_event_name":"SessionStart","source":"compact"}'; has "the card" "The orchestrator's rules"; has "the order to read the rest" "watch.sh rules next"
ok "the hook's output fits" test "$(wc -c < "$T/out")" -lt 9500
hook "after a summary an act waits for the rules" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git commit -am 'docs: roadmap'")"; has "the skill is due again" "orchestrate (not read since the last summary"; has "and a point-of-use file too" "mac-brief (not read since the last summary"
read_rules "$ORCH"
hook "read again, the act goes on" 0 "$ORCH" pre "$(bash_json "$T/roadmap" "git commit -am 'docs: roadmap'")"

# 14. watch.sh: the rule files are due until printed, and again once changed or after a summary, never by age.
rm -f "$T/state/rules-read/$ORCH"
export PASEO_AGENT_ID=$ORCH
ok "the facts" "$W"; has "the facts name the role" "role: orchestrator"; has "the facts list the decisions" "Open records"; has "the main checkout is read" "main checkout: on develop, clean"
ok "rules" "$W" rules; has "the skill is due" "rules orchestrate"
for _ in 1 2 3 4 5 6 7 8 9 10 11 12 13 14; do "$W" rules next >"$T/out" 2>&1; grep -q "Nothing else is due\|Nothing is due" "$T/out" && break; done
has "everything printed" "Nothing"
ok "nothing is due" "$W" brief; hasnt "nothing is due" "Rule files due"
echo "changed" >> "$T/skills/paseo-away-mode/SKILL.md"
ok "a changed file" "$W" brief; has "a changed file is due" "away (changed on disk"
ok "read again" "$W" rules away; has "printed whole" "changed"
mkdir -p "$T/claude/projects/p"; printf '%s\n' '{"type":"system","subtype":"compact_boundary"}' '{"type":"system","subtype":"compact_boundary"}' > "$T/claude/projects/p/s1.jsonl"
ok "after a summary" env CLAUDE_CODE_SESSION_ID=s1 "$W" brief; has "a summary makes them due" "not read since the last summary"; has "a point-of-use file is due after a summary" "release (not read since the last summary"
no "due says so" env CLAUDE_CODE_SESSION_ID=s1 "$W" due
sed -i "s/^\(card [0-9a-f]* \)[0-9]*/\11/" "$T/state/rules-read/$ORCH"
ok "a card read long ago is not due by age" "$W" brief; hasnt "not due by age" "the role card"
python3 -c 'print("\n".join("line %d of a long rule file, with some words to fill it" % i for i in range(1200)))' > "$T/skills/paseo-orchestrator/SKILL.md"
ok "a long file, first part" "$W" rules paseo-orchestrator; has "a long file comes in parts" "part 1 of"; has "the first part says how to go on" "rules paseo-orchestrator 2"
ok "the first part fits a command's output" test "$(wc -c < "$T/out")" -lt 29000
ok "not read until the last part" "$W" brief; has "not read until the last part" "paseo-orchestrator"
ok "the rest" "$W" rules paseo-orchestrator 2; "$W" rules paseo-orchestrator 3 >>"$T/out" 2>&1; has "the end" "end of paseo-orchestrator"
unset PASEO_AGENT_ID
read_rules "$ORCH"
ok "a builder's rules" env PASEO_AGENT_ID="$BUILDER" "$W" rules; has "a builder is told it has no role" "no long-running role"

# 15. A PO for the maintainer's own conversation (D-0162): the orchestrator's moves go on, refused nothing.
ok "the PO is written" "$D" here po "$PO"; has "the PO is told what it holds" "here po none"
hook "the PO acts only once its card is read" 2 "$PO" pre "$(bash_json "$T/po" "git commit -am x")"; has "the PO's card is named" "card (never printed"
read_rules "$PO"
hook "its card read, it acts" 0 "$PO" pre "$(bash_json "$T/po" "git commit -am x")"
ok "a record to settle" "$D" new --by orchestrator --kind decision --title "Smart mailboxes" --blocks none --file "$T/draft.md"
ok "the orchestrator still moves records" env PASEO_AGENT_ID="$ORCH" "$D" move D-0009 queued --by orchestrator
no "nor says it is the PO" env PASEO_AGENT_ID="$ORCH" "$D" move D-0009 asked --by po
no "one question at a time in its chat" env PASEO_AGENT_ID="$ORCH" "$D" move D-0009 asked --by orchestrator; has "one question at a time in its chat" "D-0002 is asked"
ok "the orchestrator still settles" env PASEO_AGENT_ID="$ORCH" "$D" answer D-0009 --by orchestrator --read-as approves --said "t, the orchestrator's chat" --words "yes" --outcome "Smart mailboxes are built." --asked "put in the orchestrator's chat"
ok "a record the design answers" "$D" new --by orchestrator --kind decision --title "Month cut short again" --blocks none --file "$T/draft.md"
ok "the orchestrator still answers from the record" env PASEO_AGENT_ID="$ORCH" "$D" from-the-record D-0010 --by orchestrator --file DESIGN.md --quote "Month pages: nothing is cut." --outcome "Nothing is cut."
ok "the PO raises one in the maintainer's talk" env PASEO_AGENT_ID="$PO" "$D" new --by po --kind decision --title "Snooze" --blocks none --file "$T/draft.md"
ok "and asks it in its own chat" env PASEO_AGENT_ID="$PO" "$D" move D-0011 asked --by po
ok "one asked in each chat is sound" "$D" check
ok "and settles it on their words" env PASEO_AGENT_ID="$PO" "$D" answer D-0011 --by po --read-as approves --said "t, the PO's chat" --words "yes" --outcome "Snooze is built."
ok "the orchestrator disputes the reading" "$D" note D-0011 --by orchestrator --dispute "the yes answered another question"
ok "a dispute shows" "$D" open; has "a dispute shows" "DISPUTED"
no "a disputed record is not applied" "$D" applied D-0011 --by orchestrator --commit abc; has "a disputed record is not applied" "disputed"
hook "a message to the PO is queued" 2 "$ORCH" pre "$(send "{\"agentId\":\"$PO\",\"prompt\":\"D-0010 new.\"}")"
hook "a queued message" 0 "$ORCH" pre "$(send "{\"agentId\":\"$PO\",\"prompt\":\"done?\",\"activeTurnBehavior\":\"queue\"}")"
hook "the orchestrator writes the rule files, with a PO named" 0 "$ORCH" pre "$(tool_json Edit "$T" "{\"file_path\":\"$T/main/DESIGN.md\"}")"
hook "a builder's DESIGN.md in its own worktree is merged as before" 0 "$ORCH" pre "$(tool_json Edit "$T" "{\"file_path\":\"$T/worktrees/claude-x/DESIGN.md\"}")"

# 16. The PO: it records, asks and recommends, and runs nothing.
hook "the PO edits no ROADMAP" 2 "$PO" pre "$(tool_json Edit "$T" "{\"file_path\":\"$T/po/ROADMAP.md\"}")"
hook "the PO writes design text in its worktree" 0 "$PO" pre "$(tool_json Edit "$T" "{\"file_path\":\"$T/po/DESIGN.md\"}")"
hook "the PO stays out of the main checkout" 2 "$PO" pre "$(tool_json Write "$T" "{\"file_path\":\"$T/main/DESIGN.md\"}")"
hook "the PO runs no merge" 2 "$PO" pre "$(bash_json "$T/po" "tools/agents/merge.sh .")"
hook "the PO publishes nothing" 2 "$PO" pre "$(bash_json "$T/po" "ci/release.sh publish 202701021800 beta")"
hook "the PO commits on its own branch" 0 "$PO" pre "$(bash_json "$T/po" "git commit -am 'docs: month scrolls (maintainer, 2027-01-02, D-0001)'")"
hook "the PO writes records" 0 "$PO" pre "$(bash_json "$T/po" "tools/agents/decisions.sh open")"
hook "the PO starts no builder" 2 "$PO" pre "$(agent '{"title":"Cera [Sonnet] C8 week","provider":"claude/claude-sonnet-5-5","workspaceId":"w1","settings":{"thinkingOptionId":"medium"},"initialPrompt":"x"}')"
hook "the PO starts its successor" 0 "$PO" pre "$(agent "$po_agent")"
hook "the PO messages no builder" 2 "$PO" pre "$(send "{\"agentId\":\"$BUILDER\",\"prompt\":\"x\",\"activeTurnBehavior\":\"queue\"}")"
hook "the PO rings the orchestrator, queued" 0 "$PO" pre "$(send "{\"agentId\":\"$ORCH\",\"prompt\":\"D-0010 approved.\",\"activeTurnBehavior\":\"queue\"}")"
hook "a steer is not a doorbell" 2 "$PO" pre "$(send "{\"agentId\":\"$ORCH\",\"prompt\":\"D-0010 approved.\"}")"
hook "every wake of the PO begins with the records" 0 "$PO" prompt '{"hook_event_name":"UserPromptSubmit","prompt":"x"}'; has "the PO sees the records" "Open records"
hook "and the next one too" 0 "$PO" prompt '{"hook_event_name":"UserPromptSubmit","prompt":"y"}'; has "the PO sees them each time" "Open records"
hook "a summary tells the PO to hand over" 0 "$PO" start '{"hook_event_name":"SessionStart","source":"compact"}'; has "the PO hands over" "successor"

# 16b. The trial report and the tally for measures a script cannot see.
ok "a trial note" "$D" trial note 2 "the trial note is visible" --by orchestrator
no "a trial measure out of range" "$D" trial note 12 "not a measure" --by orchestrator
ok "the trial report" "$D" trial
has "the trial report names measure 2" "2. questions about what was granted or answered"
has "the trial report holds the note" "the trial note is visible"
has "the trial report names measure 9" "9. packages merged per day"

# 17. The way back, the audit, and the whole still sound; the stand-in main checkout was never written to.
ok "the PO leaves when the maintainer is done" "$D" here po none
ok "the orchestrator puts its question back" "$D" move D-0002 queued --by orchestrator
ok "and asks the next" "$D" move D-0007 asked --by orchestrator
no "one asked at a time, still" "$D" move D-0002 asked --by orchestrator
ok "what it asks is printed in the form" "$D" ask D-0007; has "the form's blocks are printed" "What the reference app does:"; has "and the options with their costs" "| Scroll | one package (M) |"
# A record made before the form: not asked until it is completed, a section written once.
legacy="$T/state/decisions/open/D-0012-legacy.md"
printf -- '---\nid: D-0012\ntitle: Legacy\nkind: decision\nstate: new\nraised: t\nblocks: []\nreleases: []\n---\n## Question\nOld?\n\n## Options\nA. Yes: x.\nB. No: y.\n\n## Recommendation\nA: as before.\n' > "$legacy"
git -C "$T/state/decisions" add -A && git -C "$T/state/decisions" -c commit.gpgsign=false commit -q -m "D-0012 legacy (test)"
ok "a PO queues a record in the maintainer's talk" env PASEO_AGENT_ID="$PO" "$D" move D-0012 queued --by po
no "a record from before the form is not asked" "$D" move D-0012 asked --by po; has "the refusal names the heading" "no \"## What the reference app does\""
no "nor printed as a question" "$D" ask D-0012; has "nor printed: the heading named" "no \"## What Proton supports\""
form_draft | awk '/^## What the design/{p=1} /^## Options/{p=0} p' > "$T/form.md"
ok "form completes it" "$D" form D-0012 --by orchestrator --file "$T/form.md"; has "form says it is whole" "in the fixed form"
no "form writes a section once" "$D" form D-0012 --by orchestrator --file "$T/form.md"; has "form names what is there" "holds ## What the design"
ok "now it prints" "$D" ask D-0012
# The builder's details settled against the design: the list the maintainer can overturn.
printf '## Question\nThe chip is blue, as DESIGN.md gives the account colour.\n' > "$T/confirm.md"
ok "a detail settled against the design" "$D" new --by orchestrator --kind confirm --title "W33P9: the chip's colour" --blocks none --file "$T/confirm.md"
ok "the list" "$D" to-confirm; has "the list names it" "W33P9: the chip's colour"; has "the list says how to overturn" "yours to overturn"
ok "the open records as ROADMAP entries" "$D" roadmap; has "the way back lists them" "Week numbers"
ok "the audit" "$D" audit; has "the audit" "Grants spent"
ok "the register is sound at the end" "$D" check
ok "the main checkout is still clean" test -z "$(git -C "$T/main" status --porcelain)"
ok "and still on develop" test "$(git -C "$T/main" branch --show-current)" = develop
ok "develop never moved" test "$(git -C "$T/main" rev-list --count develop)" = 1

# 13. Spare worktrees keep their builds (D-0018): take and release never delete target/, and only below the free-space
# floor does the disk rule drop the oldest spare's incremental folder, then, with none left, its whole target/.
mkdir -p "$T/bin"
printf 'target/\n' >> "$T/main/.git/info/exclude"
cat > "$T/bin/paseo" <<'PASEO'
#!/bin/bash
[ "$1 $2" = "workspace ls" ] && { cat "$FAKE_PASEO_WORKSPACES"; exit 0; }
exit 0
PASEO
chmod +x "$T/bin/paseo"
export FAKE_PASEO_WORKSPACES=$T/workspaces.json
spare() { # $1 = folder; made one after another, a second apart, so the reflog's seconds tell the oldest
    sleep 1.1
    git -C "$T/main" worktree add -q -b "tmp-$1" "$T/worktrees/$1" develop
    git -C "$T/worktrees/$1" checkout -q --detach develop
    mkdir -p "$T/worktrees/$1/target/debug/incremental" "$T/worktrees/$1/target/debug/deps"
    echo unit > "$T/worktrees/$1/target/debug/incremental/unit"; echo dep > "$T/worktrees/$1/target/debug/deps/dep"
}
spare one; spare two; spare three
git -C "$T/main" worktree add -q -b feat/busy "$T/worktrees/busy" develop; mkdir -p "$T/worktrees/busy/target/debug/incremental"
python3 - "$T" > "$T/workspaces.json" <<'PY'
import json,sys
t=sys.argv[1]
print(json.dumps([{"cwd":f"{t}/worktrees/{n}","workspaceId":n,"name":f"Cera [spare] worktree {n}"} for n in ("one","two","three")]
  + [{"cwd":f"{t}/worktrees/busy","workspaceId":"busy","name":"Cera [Sonnet] FB builds"}]))
PY
ok "above the floor the disk rule does nothing" env PATH="$T/bin:$PATH" CERA_MIN_FREE_GB=1 "$HERE/worktree.sh" disk; hasnt "above the floor nothing is said" "dropping"
ok "a dry run says which and deletes nothing" env PATH="$T/bin:$PATH" CERA_MIN_FREE_GB=99999999 "$HERE/worktree.sh" disk --dry-run
has "the oldest spare's incremental is named first" "dropping the spare's incremental: $T/worktrees/one/target/debug/incremental"
ok "a dry run deleted nothing" test -d "$T/worktrees/one/target/debug/incremental"
# Below the floor every time, so the rule drops all it can, oldest first: incremental folders first, then whole targets.
ok "the rule under the floor" env PATH="$T/bin:$PATH" CERA_MIN_FREE_GB=99999999 "$HERE/worktree.sh" disk
order=$(grep -o 'worktrees/[a-z]*/target[a-z/]*' "$T/out" | tr '\n' ' ')
ok "the incremental folders go first, oldest first" test "$order" = "worktrees/one/target/debug/incremental worktrees/two/target/debug/incremental worktrees/three/target/debug/incremental worktrees/one/target worktrees/two/target worktrees/three/target "
ok "a busy worktree's build is never touched" test -d "$T/worktrees/busy/target/debug/incremental"
ok "the spares' builds are gone at the end" test ! -e "$T/worktrees/three/target"
# A spare with dependencies but no incremental folder: its whole target is what is left to drop.
mkdir -p "$T/worktrees/one/target/debug/deps"
ok "the whole target when no incremental folder is left" env PATH="$T/bin:$PATH" CERA_MIN_FREE_GB=99999999 "$HERE/worktree.sh" disk --dry-run
has "the whole target is named" "dropping the spare's target: $T/worktrees/one/target"
rm -rf "$T/worktrees/one/target"
spare four; spare five
python3 - "$T" > "$T/workspaces.json" <<'PY'
import json,sys
t=sys.argv[1]
print(json.dumps([{"cwd":f"{t}/worktrees/{n}","workspaceId":n,"name":f"Cera [spare] worktree {n}"} for n in ("four","five")]))
PY
ok "take keeps a spare's build" env PATH="$T/bin:$PATH" "$HERE/worktree.sh" take feat/keeps Sonnet "FB1 keeps"
has "take names the worktree it used" "worktree"
ok "a taken spare kept its target" test -f "$T/worktrees/four/target/debug/deps/dep"
ok "the gate runs the GTK step on the workspace's units" grep -q -- 'cargo test -q --workspace --bin cera' "$HERE/gate.sh"
no "and not on the package's" grep -q -- 'cargo test -q -p cera --bin cera' "$HERE/gate.sh"
# The build Mac's checkouts stay with their builds at release (D-0045): the Mac's cache rule runs, never a drop.
cat > "$T/bin/mac.sh" <<'MACSH'
#!/bin/bash
echo "$*" >> "$FAKE_MAC_CALLS"
MACSH
chmod +x "$T/bin/mac.sh"
export FAKE_MAC_CALLS=$T/mac-calls
git -C "$T/worktrees/five" checkout -q -b feat/merged develop
ok "release of a merged worktree" env PATH="$T/bin:$PATH" CERA_MIN_FREE_GB=1 CERA_MAC_SH="$T/bin/mac.sh" "$HERE/worktree.sh" release "$T/worktrees/five"
ok "release runs the Mac's cache rule" grep -qx "caches --clean" "$FAKE_MAC_CALLS"
no "release never drops the Mac's checkout" grep -q "^drop" "$FAKE_MAC_CALLS"
ok "a released worktree kept its build" test -f "$T/worktrees/five/target/debug/deps/dep"
ok "the Mac's cache rule holds at 1 TB by default" grep -q 'CERA_MAC_CACHE_GB:-1000' "$HERE/../../ci/mac.sh"
ok "sync brings the signing files on the Mac" grep -q '^  signing_files$' "$HERE/../../ci/mac.sh"
ok "neither script deletes a build by hand" test -z "$(grep -n 'rm -rf "\$w/target"' "$HERE/worktree.sh")"

# 18. Progress tables: waves, old packages, the register, and usage errors.
cat > "$T/progress-roadmap.md" <<'EOF'
# Progress fixture

| ID | Place | Package | Items | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W21P1 | 1 of 3 | **First package** | one | one.rs | - | S | Sonnet, high |
| W21P2 | 2 of 3 | **Second package** (building) | two | two.rs | - | M | Opus, high |
| W21P3 | 3 of 3 | **Third package** | three | three.rs | - | L | Sonnet, medium |

| ID | Package | Items | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|
| FM1b | **Old package** | old | old.rs | FM1 | L | Sonnet, high |
EOF
cat > "$CERA_AGENTS_STATE/merged.log" <<'EOF'
2027-01-01T17:24Z MERGED mac/w21p1-first at bddab572
2027-01-02T10:00Z MERGED linux/w22p1-next at abc9876
EOF
ok "progress wave" "$HERE/progress.sh" wave W21 --roadmap "$T/progress-roadmap.md"
has "progress wave heading" "## W21: 1 of 3 merged, 1 building, 1 planned"
has "progress merged row" "| W21P1 | 1 of 3 | First package | merged |"
has "progress building row" "| W21P2 | 2 of 3 | Second package | building |"
has "progress planned row" "| W21P3 | 3 of 3 | Third package | planned |"
has "progress place" "1 of 3"
ok "progress latest wave" "$HERE/progress.sh" wave --roadmap "$T/progress-roadmap.md"
has "progress latest wave heading" "## W22: 1 of 1 merged, 0 building, 0 planned"
has "progress merged only topic" "| W22P1 | 1 of 1 | next | merged |"
ok "progress old packages" "$HERE/progress.sh" packages --roadmap "$T/progress-roadmap.md"
has "progress old package row" "| FM1b | Old package | planned | - | Sonnet, high |"
hasnt "progress old packages omit waves" "| W21P1 |"
# What runs is read from the worktrees too: a branch named by the package's ID, with no marker in ROADMAP.md.
git -C "$T/main" worktree add -q -b mac/w21p3-third "$T/progress-w3" develop
git -C "$T/main" worktree add -q -b mail/fm1b-old "$T/progress-old" develop
ok "progress wave with running worktrees" "$HERE/progress.sh" wave W21 --roadmap "$T/progress-roadmap.md"
has "progress counts a worktree's package as building" "## W21: 1 of 3 merged, 2 building, 0 planned"
has "progress names the worktree's package building" "| W21P3 | 3 of 3 | Third package | building | progress-w3 |"
has "progress lists old names that run" "| FM1b | Old package | building | progress-old | Sonnet, high |"
ok "progress old packages with a worktree" "$HERE/progress.sh" packages --roadmap "$T/progress-roadmap.md"
has "progress old package building" "| FM1b | Old package | building | progress-old |"
# A package planned outside the wave tables (Meet's MN4, say) shows too, by its branch when Paseo gives no title.
git -C "$T/main" worktree add -q -b linux/mn9-meet-thing "$T/progress-mn9" develop
ok "progress wave with work outside the tables" "$HERE/progress.sh" wave W21 --roadmap "$T/progress-roadmap.md"
has "progress names work outside the tables" "Also at work, planned outside the wave tables ("
has "progress shows its branch and state" "| linux/mn9-meet-thing | linux/mn9-meet-thing | building | progress-mn9 | linux/mn9-meet-thing |"
hasnt "progress leaves a wave package out of that list" "| W21P3 | W21P3"
hasnt "progress leaves the orchestrator's own branch out" "orchestrator/"
git -C "$T/main" worktree remove --force "$T/progress-mn9"
git -C "$T/main" worktree remove --force "$T/progress-w3"
git -C "$T/main" worktree remove --force "$T/progress-old"
ok "progress wave without old names running" "$HERE/progress.sh" wave W21 --roadmap "$T/progress-roadmap.md"
hasnt "progress shows no old section when none runs" "Also building"
old_id=$(env CERA_DECISIONS_NOW="2026-12-31 23:00 UTC" "$D" new --by orchestrator --kind decision --title "Old progress record" --blocks none --file "$T/draft.md")
ok "an old progress record is made" test -n "$old_id"
ok "the old progress record is settled" env CERA_DECISIONS_NOW="2026-12-31 23:01 UTC" "$D" answer "$old_id" --by orchestrator --read-as approves --said "2026-12-31 23:01 UTC, the chat" --words "yes" --outcome "Settled." --asked "put in the chat"
ok "the old progress record is closed" env CERA_DECISIONS_NOW="2026-12-31 23:02 UTC" "$D" applied "$old_id" --by orchestrator --commit old123
ok "progress register" "$HERE/progress.sh" register
has "progress register open record" "D-0010"
has "progress register open title" "Smart mailboxes"
has "progress register says what it shows" "the last"
closed_rows=$(grep -c "| applied\|| withdrawn\|| superseded" "$T/out")
ok "progress register shows at most ten closed" test "$closed_rows" -le 10
ok "progress register all" "$HERE/progress.sh" register --all
has "progress register all closed" "D-0001"
has "progress register all open" "D-0010"
has "progress register all old record" "$old_id"
expected_ids=$(grep -h '^id: D-' "$CERA_DECISIONS_DIR"/open/*.md "$CERA_DECISIONS_DIR"/closed/*/*.md | awk '{print $2}' | sort -u)
actual_ids=$(awk -F'|' '/^\| D-/{gsub(/ /, "", $2); print $2}' "$T/out" | sort -u)
ok "progress register all lists every record" test "$expected_ids" = "$actual_ids"
ok "progress all tables" "$HERE/progress.sh" --roadmap "$T/progress-roadmap.md"
has "progress all tables have a wave" "## W22:"
has "progress all tables have packages" "| FM1b | Old package |"
has "progress all tables have register" "## The register:"
"$HERE/progress.sh" unknown >"$T/out" 2>&1; progress_status=$?
has "unknown progress command usage" "usage:"
ok "unknown progress command exits 2" test "$progress_status" -eq 2

# 19. Receipts and questions are printed from records in the PO's layout.
ok "ask prints a question" "$D" ask D-0002
has "ask names the record" "### D-"
has "ask quotes the question" "> **"
has "ask prints the options table" "| | Option | Cost |"
has "ask prints the recommendation" "**I recommend"
has "ask says nothing waits" "Nothing waits on it"
ok "ask names a block" "$D" ask D-0006
has "ask uses the last path part" "tray.md"
has "ask says the block waits" "tray.md waits"
ok "ask omits an absent options table" "$D" ask D-0013
hasnt "ask has no table without options" "| | Option | Cost |"
ok "receipt prints a settlement" "$D" receipt D-0001
has "receipt has the recorded heading" "#### Recorded"
has "receipt names the record" "**D-"
hasnt "receipt has no next without effects" "*Next:"
no "ask refuses a settled record" "$D" ask D-0001
no "receipt refuses an open record" "$D" receipt D-0002

# 20. The disk guard: no build starts that would fill /var (2027-01-02: 371 MB free, a write failed).
cat > "$T/bin/free-gb" <<'FREE'
#!/bin/bash
# Prints the next line of $FAKE_FREE (the free GB, one a call), the last one again once all are used.
n=$(cat "$FAKE_FREE.n" 2>/dev/null || echo 1); line=$(sed -n "${n}p" "$FAKE_FREE"); [ -n "$line" ] || line=$(tail -n 1 "$FAKE_FREE")
echo $((n + 1)) > "$FAKE_FREE.n"; echo "$line"
FREE
printf '#!/bin/bash\necho "disk $*" >> "$FAKE_DISK_CALLS"\n' > "$T/bin/fake-worktree.sh"
chmod +x "$T/bin/free-gb" "$T/bin/fake-worktree.sh"
export FAKE_FREE=$T/free FAKE_DISK_CALLS=$T/disk-calls
guard() { rm -f "$FAKE_FREE.n" "$FAKE_DISK_CALLS"; printf '%s\n' "$@" > "$FAKE_FREE"
    env CERA_FREE_GB_CMD="$T/bin/free-gb" CERA_WORKTREE_SH="$T/bin/fake-worktree.sh" CERA_DISK_POLL=0 bash -c '. "$1/disk.sh"; disk_guard' _ "$HERE"; }
ok "plenty of space" guard 200; hasnt "plenty of space says nothing" "disk:"
ok "and drops nothing" test ! -e "$FAKE_DISK_CALLS"
ok "under 80 GB" guard 60 60; has "under 80 GB says why" "under 80 GB"
ok "under 80 GB the spares' builds go" grep -qx "disk disk" "$FAKE_DISK_CALLS"; hasnt "above 40 GB it does not wait" "waiting"
ok "under 40 GB it waits" guard 30 30 35 50; has "it says why it waits" "under 40 GB: waiting"
has "then builds" "50 GB free on /var: building"; ok "it waited until there was room" test "$(grep -c waiting "$T/out")" -eq 2
ok "the gate runs the guard before building" grep -q '^disk_guard$' "$HERE/gate.sh"
ok "the merge train runs it before a gate" grep -q 'disk_guard' "$HERE/merge.sh"

if [ ${#FAILED[@]} -gt 0 ]; then
    printf 'agents-test FAILED: %s\n' "${FAILED[@]}"
    echo "agents-test: ${#FAILED[@]} failed, $PASS passed"
    exit 1
fi
echo "agents-test: $PASS passed"
