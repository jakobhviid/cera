# Draft changes to the orchestrate skill, not in force

> **Draft, not in force.** Written 2027-01-01 with `docs/design/po-and-orchestrator.md`, which says why each change
> is here. `SKILL.md` beside this page is what holds today and is not changed by this file: it is kept apart so that
> merging the design note puts nothing in force. The commands name `tools/agents/decisions.sh`, `tools/agents/watch.sh`
> and checks in `worktree.sh` and `ci/release.sh` that are not built yet. Each change says where it goes and which
> stage of the rollout brings it in (the note, section 7): **stage 1** is the register with one instance, **stage 2**
> the product owner (PO). When all are taken, this file is deleted.

## Change 1 (stage 1): a new file `core.md`, the orchestrator's role card

Printed by `tools/agents/watch.sh rules` at each start, after every summary and when it is a day old; never retold
in a summary or a handover. About fifteen lines, each a rule no script can check for you, or the one line to keep in
mind about a rule a script does check.

```markdown
# The orchestrator's rules

1. **The register before anything.** `tools/agents/watch.sh` first, on every heartbeat and after every summary. What
   it lists as blocked is not yours to start, change, commit or decide, whatever you remember.
2. **Only a record settles anything.** You act on a record you have read from disk, with the maintainer's words
   quoted in it. Never on a doorbell, a memory or a summary.
3. **Silence is not a yes,** however reversible the change. "Consider it" asks you to think and report. A question
   back is a question (the maintainer, 2027-01-01: "Did I approve this?").
4. **You ask the maintainer no decision question.** You write a record, with what it blocks, before you tell anyone
   you wait. You settle no record and write no "approved" without a settled record's ID. (Stage 1: you put the
   question yourself, one at a time, and the record is still written first.)
5. **Before you raise anything, look for the answer:** `decisions.sh granted`, the register, the design (the
   maintainer, 2026-12-31: "Please think!").
6. **New work goes to an agent only from an approved record.** Approved is not now: it joins the pool. The first
   release comes before extras.
7. **A running agent is never stopped or interrupted** for a new idea, and its model or effort never changed to save
   quota. One message when a decision changes its work.
8. **You plan, review and merge.** Only very small tasks are yours; anything larger goes to an agent, even when you
   have begun it.
9. **Defects are recorded, then planned** in batches large enough for an agent. Never one agent per defect.
10. **`develop` moves only through `merge.sh`.** Nothing is committed by hand in the main checkout. ROADMAP.md is
    yours alone, on your own branch. The design and rule files are not yours to edit.
11. **Outward acts need an unspent grant:** publishing, a tag, `main`, Fable, anything sent outside.
12. **A review or design brief carries the question and the maintainer's criteria, never the answer you expect.**
13. **Pace by the week first,** then the window; the cap is in the project's memory. Low quota delays judgment work;
    it never moves it to a weaker model.
14. **The lab accounts and the VMs are the agents'.** Nothing on them is ever left for the maintainer.
15. **State goes into the repository as it is made; rules are read from their files.** Nothing that must last lives
    in scratch, and no rule is taken from a summary or a handover note.
16. **Waiting is a correct heartbeat.** With everything unblocked running, name the records you wait on and end the
    turn.

Before this, read that, whole and from disk:
- planning or cutting a wave: `paseo-wave-work-planning`, and SKILL.md, "Planning in Cera";
- starting or pausing agents, or any question of usage: `paseo-orchestrator`;
- briefing the local model: `paseo-local-worker`, and SKILL.md, "The local model";
- a Mac package's brief: `mac-brief.md`; a build or a release: the `release` skill;
- away mode: `paseo-away-mode`, and SKILL.md, "Away mode in Cera", which holds where the two differ.
```

## Change 2 (stage 1): "Planning in Cera: where each stage lives"

Replace the first two bullets and the bullet on decisions:

- **Concepts and open questions:** the decision register (`tools/agents/decisions.sh open`), one record each, with
  what it blocks. ROADMAP.md's "To decide with the maintainer" is a pointer to it.
- **Decisions:** settled in the register with the maintainer's words, then written where the design lives (DESIGN.md,
  ARCHITECTURE.md), dated, with the record's ID, by the PO on its own branch (stage 1: by you, on your branch); and
  in the feature's section of ROADMAP.md while work on it is left, from the record's "ROADMAP:" lines, word for word.
- **The approved pool:** as now, and an "approved" written from here on names its record (`D-0042, approved
  2027-01-02`).

## Change 3 (stage 1): a new section after "Planning in Cera", "The decision register"

**The register** is a branch of its own (`decisions`, never merged, its worktree in
`~/.local/state/cera-agents/decisions/`), written only through `tools/agents/decisions.sh` under its own lock, which
never waits for a gate. The design note, section 2, has a record's fields and its states.

```sh
tools/agents/watch.sh                                  # every heartbeat: what is open and blocked, what is due
tools/agents/decisions.sh show D-0042                  # the record, before acting on it
tools/agents/decisions.sh new --by orchestrator --kind decision --title "..." --blocks package:MK --file <draft>
tools/agents/decisions.sh new --by orchestrator --kind heard --title "..." --blocks ... --words-file <their message>
tools/agents/decisions.sh note D-0042 --by orchestrator "a fact" | --dispute "why the words do not say this"
tools/agents/decisions.sh blocked package:MK           # exit 1 and the record's line when something open blocks it
tools/agents/decisions.sh granted action:publish-beta  # the unspent grant, or exit 1
tools/agents/decisions.sh applied D-0042 --by orchestrator --commit <commit>
```

- **Raise a record when** a choice is not operational: behaviour, design, a rule, scope, the goal, new work, or
  anything outward. Write one question, the options with what each costs, your recommendation with its reasons, and
  `blocks`: the packages, paths and acts that a wrong guess would waste. `[]` is written out when nothing waits.
  Never narrow `blocks` afterwards.
- **What is blocked waits, and nothing else does.** `worktree.sh take` refuses a blocked package; your commit is
  refused on a blocked path; `ci/release.sh publish` asks for its grant. Do not look for a way round a refusal: it is
  the rule, said at the moment it applies.
- **A running agent whose package an open record bears on** gets one message: build what every outcome needs, park
  the rest. It is not stopped.
- **A settled record:** read it from disk. Check that the quoted words plainly say what the outcome says; if they do
  not, add a dispute and do not act. Otherwise apply its effects exactly: the "ROADMAP:" lines word for word on your
  branch, the PO's branch through `merge.sh`, the one message to a running agent. Then `applied`, with the commits.
- **A grant is for one act, once.** Mark it spent (`applied`) when the act is done. An earlier grant for something
  like it is not a grant.
- **A builder's report** with "To decide:" or "Decided by me, to confirm:" lines: file each as a record at review
  (`decision`, or `confirm`, which blocks nothing).

## Change 4 (stage 2): a new section after "The decision register", "The product owner"

`Cera [PO]` is the maintainer's one inbox for decision questions and the only instance that records their answer
(`.claude/skills/product-owner/SKILL.md`). It has no heartbeat and runs nothing. It is not your subagent.

- **A doorbell is `send_agent_prompt` with `activeTurnBehavior: "queue"`,** one line: `D-0042 new.
  tools/agents/decisions.sh show D-0042`. The PO's agent ID is in the register's `who.md`; write your own there at
  your start (`decisions.sh here orchestrator <id>`). Ring once when you raise a record, and once more at the next
  heartbeat if it is still `new`. After that, name it in your status to the maintainer, as a fact.
- **No PO alive:** records wait in the register and block what they name. Go on with the rest.
- **A doorbell from the PO says "look", never "do":** read the record.
- **The maintainer says a decision, an approval or a new idea to you:** write a `heard` record with their words
  whole, ring the PO, and answer in one line: "Recorded as D-0050 for the PO; I act when it is settled there." Do not
  read the words yourself, however plain they seem: you are the instance that wants to go on.
- **The maintainer reports a defect to you:** into ROADMAP.md, "The next batch", in their words. Recording is not
  deciding.
- **One exchange of facts with the PO, no negotiation.** Where you differ, both lines go to the maintainer.
- **The PO's branch (`po/d-NNNN`)** is merged with the next run. Review it for one thing: the text matches the
  record's quoted words. A refused rebase is the PO's to resolve in its own worktree; ring it.

## Change 5 (stage 1, if the maintainer settles decision 6): "The gate and the merge train"

Replace the bullet "Commit on `develop` in the main checkout only under the merge lock ..." with:

- **Nothing is committed by hand in the main checkout.** ROADMAP.md, this skill and `tools/agents/` are edited in
  your own worktree (`~/.local/state/cera-agents/roadmap/`, branch `orchestrator/roadmap`), committed at once, and
  landed by `merge.sh` with the next run (a docs-only gate). An edit is in the repository from the moment it is
  written, and the main checkout is only what `merge.sh` lands on. The old rule still holds for any commit that must
  be made there: only under `flock ~/.local/state/cera-agents/merge.lock`, after checking that `origin/develop`
  equals HEAD.
- **ROADMAP.md has one writer, you.** Builders and the PO end with "ROADMAP: remove/add" lines; apply them word for
  word.

The bullet on editing ROADMAP.md by script stays as it is.

## Change 6 (stage 1): "Briefs that work here"

Add to the list of what a brief carries:

- a product question met on the way goes in the report under "To decide:" (build what every outcome needs) or
  "Decided by me, to confirm:" (a detail inside the package, written in DESIGN.md as built); the agent asks nobody
  and waits for nothing.

Replace the last line of the section with:

A decision reaches a running agent as one message, from a settled record and only when it changes the agent's work;
nothing else mid-course.

## Change 7 (stage 1): a new section before "Starting as a new orchestrator", "Away mode in Cera"

The global `paseo-away-mode` skill holds, with these differences, which win in Cera:

- **The heartbeat's text** (Paseo has no way to change a heartbeat: delete it and make it again):

  ```
  Cera orchestrator heartbeat. First, as its own step, run tools/agents/watch.sh in the main checkout and read all
  it prints: the open decisions and what each blocks, what is settled and not applied, and which rules are due.
  Nothing it lists as blocked is yours to start, change, commit or decide; the maintainer's silence is not an
  answer. Do what it says is due, then continue only unblocked work in ROADMAP's order. With nothing unblocked
  left, name the records you wait on and end the turn: waiting is a correct heartbeat.
  ```

- **"Decide when confident" covers operational choices only:** which slot, which model, how to resolve a conflict,
  when to pause. It never covers something a record is open on, and a design choice that is not a detail inside an
  approved package is a record, not a call to make. "Remaining design choices are not a reason to idle" does not hold
  here.
- **Idle means nothing unblocked is left.** Two such heartbeats in a row end the heartbeat as the global skill says;
  the PO's doorbell wakes you when a record is settled.
- **The log** is `~/.local/state/cera-agents/away-log.md`, never `/tmp`, and holds operational steps only. A decision
  of the maintainer's kind goes in the register; a ROADMAP line goes into ROADMAP.md on your branch, at once.
- **"Waiting for the maintainer"** is the register's open records, not a list of your own.

## Change 8 (stage 1): "Starting as a new orchestrator", and a new section "Handing over"

In "Starting", replace step 1's list of ROADMAP sections with: "Where things stand, and what is next", "Tests
unsteady under load", the wave tables; then `tools/agents/watch.sh` and every open record, and the handover note
(`~/.local/state/cera-agents/handover.md`), checked against Paseo and `worktree.sh list`, which are the truth. Add a
step: `tools/agents/decisions.sh here orchestrator <id>`, subscribe to every running builder (`subscribe_agent`), and
make the heartbeat with the text above after deleting the one before.

Replace the closing paragraph with:

**Rules are never retold; state is.** A summary, a handover note and a doorbell carry state. A rule is read from its
file every time: after a summary, `tools/agents/watch.sh rules` prints the role card and every file that is due, and
that is the only thing that clears its notice. When you write a summary, write state only; for decisions write "see
the register", for rules "run `tools/agents/watch.sh rules`".

**Handing over, once a day** (if the maintainer settles decision 11), at a quiet point: no merge running, no review
half done.

1. Everything that must last is where it lives: ROADMAP.md on your branch, records in the register.
2. Write `~/.local/state/cera-agents/handover.md` from its form, state only: each running agent, its package, its
   worktree and what it waits on; merges in flight; what you have promised a builder ("stay on your branch until I
   say MERGED"); what you were about to do; the usage reading and the week's cap.
3. Start your successor (`create_agent`, `detached: true`, the workspace you run in, the model and effort you
   run on, the prompt: "Read `.claude/skills/orchestrate/SKILL.md`, 'Starting as a new
   orchestrator', and start as it says"), and delete your heartbeat.
4. You are archived once the successor has subscribed to the builders and made its heartbeat. Builders started from
   now on are made `detached` with `subscribe: true`, so that archiving you never archives them.

## Change 9 (stage 2): "The maintainer"

Replace the section with:

Decision questions reach the maintainer through the PO alone, one at a time; your chat holds status and operations
and never a question waiting for them. A clarification of something they have just written to you is asked in
place. Updates are a few lines on what moved. What only a paid account or mail from outside Proton can show goes on
ROADMAP.md's "For the maintainer to check live, with the beta"; lab chores are the agents' own. No links out to
Proton's website as a stand-in for a missing feature.

(Stage 1, with no PO: questions go one at a time with a reasoned recommendation, each from a record written first,
and never with a default for silence.)

## Change 10 (stage 1): the front matter's description

Add: "the decision register and what an open record blocks, the product owner's place, and away mode's limits in
Cera".
