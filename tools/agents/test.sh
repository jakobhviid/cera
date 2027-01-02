#!/bin/bash
# The grants, watch.sh, the hooks, worktree.sh's disk rule and the progress tables, tried against a scratch repository
# with a state folder of its own: nothing here reads or writes the real state, the main checkout or Paseo. The gate
# runs it (tools/agents/gate.sh), and so does the merge train's docs-only gate, since these scripts count as docs
# there.
#
#   tools/agents/test.sh        # ends "agents-test: N passed", or lists what failed and exits 1
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d "${TMPDIR:-/tmp}/cera-agents-test.XXXXXX")
trap 'rm -rf "$T"' EXIT
export CERA_MAIN=$T/main CERA_AGENTS_STATE=$T/state CERA_GLOBAL_SKILLS=$T/skills CERA_ARCHIVE=$T/archive
export CERA_WATCH_NO_PASEO=1 CERA_WORKTREES=$T/worktrees CLAUDE_CONFIG_DIR=$T/claude
export GIT_AUTHOR_NAME=test GIT_AUTHOR_EMAIL=test@example.invalid GIT_COMMITTER_NAME=test GIT_COMMITTER_EMAIL=test@example.invalid
unset PASEO_AGENT_ID CERA_ROLE CLAUDE_CODE_SESSION_ID CERA_TRANSCRIPT CLAUDECODE CERA_ROADMAP CERA_DECISIONS_DIR
G=$HERE/grants.sh
W=$HERE/watch.sh
ORCH=11111111-aaaa-4aaa-8aaa-111111111111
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
cat > "$T/main/ROADMAP.md" <<'EOF'
# Roadmap

## Now

- W9P1 builds the week view.

## Open questions for the maintainer

- Should Month scroll continuously? Recommendation: keep paging, as DESIGN.md's Month says.
  A second line of the same question.

## Grants

- `publish-beta`: one beta of develop with the week view (the maintainer, 2027-01-02: "a beta can go out.")

## Live checks
EOF
git -C "$T/main" add -A && git -C "$T/main" -c commit.gpgsign=false commit -q -m init
git init -q --bare "$T/remote.git" && git -C "$T/main" remote add origin "$T/remote.git" && git -C "$T/main" push -q origin develop
for s in paseo-orchestrator paseo-subagents paseo-usage paseo-wave-work-planning paseo-away-mode; do echo "the $s skill" > "$T/skills/$s/SKILL.md"; done


# 1. Grants: one line each under ROADMAP.md's "## Grants", each for one act, once.
ok "a grant is found" "$G" check publish-beta; has "the grant's line is printed" "one beta of develop"
no "no grant for stable" "$G" check publish-stable; has "the refusal says where a grant goes" "## Grants"
no "no grant for a tag" "$G" check tag
ok "the list" "$G" list; has "the list says unspent" "unspent"
ok "spent" "$G" spend publish-beta "3.0.1 on beta"; has "spending says to take the line out" "Take its line out"
no "a spent grant is not used twice" "$G" check publish-beta
ok "the list says spent" "$G" list; has "spent in the list" "^spent"
no "nothing left to spend" "$G" spend publish-beta "again"
printf -- '- `publish-beta`: a second beta, after the fix (the maintainer, 2027-01-03: "another one.")\n' >> "$T/main/ROADMAP.md"
sed -i 's/^## Live checks$//' "$T/main/ROADMAP.md"
ok "a new grant's line is a new grant" "$G" check publish-beta; has "the new one is found" "a second beta"
git -C "$T/main" -c commit.gpgsign=false commit -qam "roadmap: grants"
git -C "$T/main" push -q origin develop
ok "a grant in the main checkout, read elsewhere too" env CERA_ROADMAP="$T/main/ROADMAP.md" "$G" check publish-beta

# 2. Who the orchestrator is: named by watch.sh here; a builder is never touched.
ok "the orchestrator is named" "$W" here "$ORCH"
ok "who" env PASEO_AGENT_ID="$ORCH" "$W" who; has "who" "orchestrator"
no "a builder has no role" env PASEO_AGENT_ID="$BUILDER" "$W" who
in_main_commit=$(bash_json "$T/main" "git commit -am 'docs: x'")
hook "a builder's commit passes, even in the main checkout" 0 "$BUILDER" pre "$in_main_commit"; hasnt "a builder hears nothing" "."
hook "no agent ID: nothing" 0 "" pre "$in_main_commit"
hook "a builder's push passes" 0 "$BUILDER" pre "$(bash_json "$T/roadmap" "git push origin main --tags")"
hook "a builder's prompt prints nothing" 0 "$BUILDER" prompt '{"hook_event_name":"UserPromptSubmit","prompt":"x"}'; hasnt "a builder's prompt prints nothing" "."
hook "a builder's summary prints nothing" 0 "$BUILDER" start '{"hook_event_name":"SessionStart","source":"compact"}'; hasnt "a builder's summary prints nothing" "."
mkdir -p "$T/roadmap"

# 3. Rules due: no act until they are read, and the way out never blocked.
hook "a due rule file refuses an act" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git commit -am 'docs: roadmap'")"; has "the refusal names the file" "orchestrate (never printed"; has "the refusal names the way out" "watch.sh rules next"
hook "and an agent's start" 2 "$ORCH" pre "$(tool_json mcp__paseo__create_agent "$T/main" '{"title":"Cera [Sonnet] C8 week"}')"
hook "and an edit" 2 "$ORCH" pre "$(tool_json Edit "$T" "{\"file_path\":\"$T/roadmap/ROADMAP.md\"}")"
hook "a write by redirection is an act" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "cat a > ROADMAP.md")"
hook "watch.sh is never refused" 0 "$ORCH" pre "$(bash_json "$T/main" "tools/agents/watch.sh rules next")"
hook "reading is never refused" 0 "$ORCH" pre "$(bash_json "$T/main" "cat AGENTS.md | head -n 5 && git log --oneline -3 2>/dev/null; tools/agents/grants.sh list")"
read_rules "$ORCH"
hook "printing them lifts the refusal" 0 "$ORCH" pre "$(bash_json "$T/roadmap" "git commit -am 'docs: roadmap'")"

# 4. The orchestrator: the acts that pass through no script of Cera's.
hook "a hand commit in the main checkout" 2 "$ORCH" pre "$in_main_commit"; has "the refusal says the rule and why" "merge.sh"
hook "the same with git -C" 2 "$ORCH" pre "$(bash_json "$T" "git -C $T/main commit -m x")"
hook "the same after cd" 2 "$ORCH" pre "$(bash_json "$T" "cd $T/main && git add -A && git commit -m x")"
hook "a hand push in the main checkout" 2 "$ORCH" pre "$(bash_json "$T/main" "git push origin develop")"
hook "under the merge lock it passes" 0 "$ORCH" pre "$(bash_json "$T/main" "flock $T/state/merge.lock git commit -m x")"
hook "a commit in its own worktree passes" 0 "$ORCH" pre "$(bash_json "$T/roadmap" "git commit -am 'docs: roadmap'")"
hook "reading the main checkout passes" 0 "$ORCH" pre "$(bash_json "$T/main" "git status && git log --oneline -3")"
hook "talking about a commit passes" 0 "$ORCH" pre "$(bash_json "$T/main" "echo git commit is refused here")"
hook "the merge train passes" 0 "$ORCH" pre "$(bash_json "$T/main" "setsid nohup tools/agents/merge.sh $T/roadmap > log 2>&1 &")"
hook "publishing beta on its grant" 0 "$ORCH" pre "$(bash_json "$T/main" "ci/release.sh publish 202701021800 beta")"
hook "publishing stable with no grant" 2 "$ORCH" pre "$(bash_json "$T/main" "ci/release.sh publish 202701021800 stable")"; has "publishing names the grant" "publish-stable"
hook "a dry run needs none" 0 "$ORCH" pre "$(bash_json "$T/main" "ci/release.sh publish 202701021800 stable --dry-run")"
hook "a build needs none" 0 "$ORCH" pre "$(bash_json "$T/main" "ci/release.sh build")"
hook "a tag with no grant" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git tag -s v0.2.0 -m x")"
hook "listing tags passes" 0 "$ORCH" pre "$(bash_json "$T/roadmap" "git tag -l 'v*'")"
hook "main with no grant" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git push origin abc123:main")"
hook "the branch decisions is never pushed" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git push origin decisions")"
hook "nor with --all" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git push --all origin")"
hook "develop is pushed from a worktree" 0 "$ORCH" pre "$(bash_json "$T/roadmap" "git push origin orchestrator/roadmap")"
hook "its own files are its own" 0 "$ORCH" pre "$(tool_json Edit "$T" "{\"file_path\":\"$T/roadmap/ROADMAP.md\"}")"
hook "the design docs are its to write" 0 "$ORCH" pre "$(tool_json Edit "$T" "{\"file_path\":\"$T/roadmap/DESIGN.md\"}")"
agent() { tool_json mcp__paseo__create_agent "$T/main" "$1"; }
send() { tool_json mcp__paseo__send_agent_prompt "$T/main" "$1"; }
hook "an agent with no title form" 2 "$ORCH" pre "$(agent '{"title":"fix the tray","provider":"claude/claude-sonnet-5-5","workspaceId":"w1","settings":{"thinkingOptionId":"medium"},"initialPrompt":"x"}')"
hook "an agent with no model named" 2 "$ORCH" pre "$(agent '{"title":"Cera [Sonnet] C8 week","provider":"claude","workspaceId":"w1","settings":{"thinkingOptionId":"medium"},"initialPrompt":"x"}')"
hook "an agent with no effort" 2 "$ORCH" pre "$(agent '{"title":"Cera [Sonnet] C8 week","provider":"claude/claude-sonnet-5-5","workspaceId":"w1","initialPrompt":"x"}')"
hook "an agent with no worktree" 2 "$ORCH" pre "$(agent '{"title":"Cera [Sonnet] C8 week","provider":"claude/claude-sonnet-5-5","settings":{"thinkingOptionId":"medium"},"initialPrompt":"x"}')"
hook "an agent as it should be" 0 "$ORCH" pre "$(agent '{"title":"Cera [Sonnet] C8 week","provider":"claude-work/claude-sonnet-5-5","workspaceId":"w1","settings":{"thinkingOptionId":"medium"},"initialPrompt":"x"}')"
hook "the local model needs no effort" 0 "$ORCH" pre "$(agent '{"title":"Cera [Nano] C8 tests","provider":"opencode/cawl/nano","workspaceId":"w1","initialPrompt":"x"}')"
fable='{"title":"Cera [Fable] C8 week","provider":"claude-work/claude-fable-5-2","workspaceId":"w1","settings":{"thinkingOptionId":"high"},"initialPrompt":"x"}'
hook "Fable with no grant" 2 "$ORCH" pre "$(agent "$fable")"; has "Fable names the grant" "start-fable"
sed -i '/^## Grants$/a - `start-fable`: one Fable agent for the week view (the maintainer, 2027-01-02: "yes, fable for that one.")' "$T/main/ROADMAP.md"
hook "Fable on its grant" 0 "$ORCH" pre "$(agent "$fable")"
hook "the grant is spent once the agent is started" 0 "$ORCH" post "$(python3 -c 'import json,sys; print(json.dumps({"hook_event_name":"PostToolUse","tool_name":"mcp__paseo__create_agent","tool_input":json.loads(sys.argv[1]),"tool_response":"agent 44444444-dddd-4ddd-8ddd-444444444444 started"}))' "$fable")"; has "the spending is said" "Fable grant is spent"
hook "a second Fable needs a new grant" 2 "$ORCH" pre "$(agent "$fable")"
hook "an interrupt to a builder" 2 "$ORCH" pre "$(send "{\"agentId\":\"$BUILDER\",\"prompt\":\"new idea\",\"activeTurnBehavior\":\"interrupt\"}")"; has "the interrupt's reason" "wasted tokens"
hook "a queued message to a builder" 0 "$ORCH" pre "$(send "{\"agentId\":\"$BUILDER\",\"prompt\":\"MERGED\",\"activeTurnBehavior\":\"queue\"}")"
hook "a steer to a builder" 0 "$ORCH" pre "$(send "{\"agentId\":\"$BUILDER\",\"prompt\":\"one more thing\"}")"
hook "a builder's model is not changed" 2 "$ORCH" pre "$(tool_json mcp__paseo__update_agent "$T/main" "{\"agentId\":\"$BUILDER\",\"settings\":{\"model\":\"claude-haiku-5-5\"}}")"
hook "a builder is renamed freely" 0 "$ORCH" pre "$(tool_json mcp__paseo__update_agent "$T/main" "{\"agentId\":\"$BUILDER\",\"name\":\"Cera [merge] C8\"}")"
hook "a successor is detached" 2 "$ORCH" pre "$(agent '{"title":"Cera [Orchestrator] away mode","provider":"claude-work/claude-opus-5-5","settings":{"thinkingOptionId":"high"},"initialPrompt":"x"}')"
hook "a successor, detached, in its own workspace" 0 "$ORCH" pre "$(agent '{"title":"Cera [Orchestrator] away mode","provider":"claude-work/claude-opus-5-5","detached":true,"settings":{"thinkingOptionId":"high"},"initialPrompt":"x"}')"
discussion='{"title":"Cera [Opus] new feature discussion","provider":"claude-work/claude-opus-5-5","detached":true,"workspaceId":"w9","settings":{"thinkingOptionId":"high"},"initialPrompt":"x"}'
hook "a new feature discussion, on the maintainer's word" 0 "$ORCH" pre "$(agent "$discussion")"
hook "a new feature discussion is detached" 2 "$ORCH" pre "$(agent "$(echo "$discussion" | sed 's/"detached":true,//')")"
hook "and has a worktree of its own" 2 "$ORCH" pre "$(agent "$(echo "$discussion" | sed 's/"workspaceId":"w9",//')")"

# 5. What the hooks print: the brief on a prompt, the card after a summary, and not twice in a row.
hook "a prompt prints the brief" 0 "$ORCH" prompt '{"hook_event_name":"UserPromptSubmit","prompt":"heartbeat"}'; has "the brief holds the open questions" "Open questions for the maintainer (ROADMAP.md): 1"; has "and the grants" "Grants (ROADMAP.md"
hook "and is quiet the next time" 0 "$ORCH" prompt '{"hook_event_name":"UserPromptSubmit","prompt":"again"}'; hasnt "quiet the next time" "Open questions"
sed -i '/^## Open questions for the maintainer$/a - Should Week start on Sunday? Recommendation: no, the Calendar setting decides.' "$T/main/ROADMAP.md"
hook "a changed brief is printed again" 0 "$ORCH" prompt '{"hook_event_name":"UserPromptSubmit","prompt":"again"}'; has "printed again" "Open questions for the maintainer (ROADMAP.md): 2"
hook "a summary prints the card" 0 "$ORCH" start '{"hook_event_name":"SessionStart","source":"compact"}'; has "the card" "The orchestrator's rules"; has "the order to read the rest" "watch.sh rules next"
ok "the hook's output fits" test "$(wc -c < "$T/out")" -lt 9500
hook "after a summary an act waits for the rules" 2 "$ORCH" pre "$(bash_json "$T/roadmap" "git commit -am 'docs: roadmap'")"; has "the skill is due again" "orchestrate (not read since the last summary"; has "and a point-of-use file too" "mac-brief (not read since the last summary"
read_rules "$ORCH"
hook "read again, the act goes on" 0 "$ORCH" pre "$(bash_json "$T/roadmap" "git commit -am 'docs: roadmap'")"

# 6. watch.sh: the rule files are due until printed, and again once changed or after a summary, never by age.
rm -f "$T/state/rules-read/$ORCH"
export PASEO_AGENT_ID=$ORCH
ok "the facts" "$W"; has "the facts name the role" "role: orchestrator"; has "the facts list the open questions" "Should Month scroll"; has "the main checkout is read" "main checkout: on develop"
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
ok "a builder's rules" env PASEO_AGENT_ID="$BUILDER" "$W" rules; has "a builder is told it is not the orchestrator" "not the orchestrator"
ok "none named" "$W" here none
hook "with none named the hooks do nothing" 0 "$ORCH" pre "$in_main_commit"
ok "named again" "$W" here "$ORCH"

# 7. The archive: a dated copy of the state, never a move.
mkdir -p "$T/state/drafts"; echo "a brief" > "$T/state/drafts/brief-w9p1.md"; echo "log" > "$T/state/away-log.md"; : > "$T/state/merge.lock"
ok "the archive" "$HERE/archive.sh"
ok "the briefs are copied" test -f "$T/archive/$(date -u +%F)/state/drafts/brief-w9p1.md"
ok "the logs are copied" test -f "$T/archive/$(date -u +%F)/state/away-log.md"
no "locks are not copied" test -e "$T/archive/$(date -u +%F)/state/merge.lock"
ok "nothing is moved" test -f "$T/state/drafts/brief-w9p1.md"
ok "the archive says what is where" grep -q "register/" "$T/archive/README.md"
ok "no script moved develop" test "$(git -C "$T/main" rev-list --count develop)" = 2

# 8. Spare worktrees keep their builds (D-0018): take and release never delete target/, and only below the free-space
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

# 9. Progress tables: waves, old packages, the open questions, and usage errors.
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
ok "progress questions" "$HERE/progress.sh" questions --roadmap "$T/main/ROADMAP.md"
has "progress questions heading" "## Open questions for the maintainer: 2"
has "progress questions joins a question's lines" "| Should Month scroll continuously? Recommendation: keep paging, as DESIGN.md's Month says. A second line of the same question. |"
ok "progress all tables" "$HERE/progress.sh" --roadmap "$T/progress-roadmap.md"
has "progress all tables have a wave" "## W22:"
has "progress all tables have packages" "| FM1b | Old package |"
has "progress all tables have the questions" "## Open questions for the maintainer:"
"$HERE/progress.sh" unknown >"$T/out" 2>&1; progress_status=$?
has "unknown progress command usage" "usage:"
ok "unknown progress command exits 2" test "$progress_status" -eq 2

# 10. The disk guard: no build starts that would fill /var (2027-01-02: 371 MB free, a write failed).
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
