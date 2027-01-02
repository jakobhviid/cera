# The product owner and the orchestrator: who decides, who records, who runs

How Cera's long-running AI instances divide their work, so that a decision of the maintainer's is never lost in a
summary, never taken by the wrong instance and never read into silence. Written 2027-01-01 and built the same day:
the register, its checks, the hooks and the role cards are in force with one long-running instance, the
orchestrator (stage 1 of section 7). A product owner runs only when the maintainer asks for one, for their own
conversation (below, "The trial's result"). The rules of the two roles are `.claude/skills/orchestrate/core.md` and
`.claude/skills/product-owner/SKILL.md`; the scripts are in `tools/agents/` (section 9). Flatpak impact: none, and no
request to Proton changes; nothing in the app changes.

## The trial's result

A PO ran all the time from 2027-01-01 10:23 to 2027-01-02 (stage 2). Counted from the register, `git log` and the
hooks' log: no act without approval and no question about what was granted, so the failures of the table below did
not return; no decision was found lost between the PO and the orchestrator; but 103 questions reached the maintainer
in two days, 47 of them a builder's details (38 stood as built), 55 answers were "reason on this", "consider it" or a
question back, and five POs were started in about 30 hours. What kept the failures away was the register, its checks
and the hooks, which work with one instance. So the maintainer chose (2027-01-02, D-0162: "so when i want to talk
about something new, i will go to the orchestrator and say start a PO, and there i talk about the new features without
getting disturbed constantly"): the orchestrator is again the one long-running instance and makes the PO's moves; a
PO is started on "start a PO" for the maintainer's own conversation only, takes none of the orchestrator's questions
(D-0168) and ends when they are done; every question arrives reasoned through in a fixed form, which the register's
script checks; a builder's detail reaches the maintainer only when it changes what a person sees or how something
behaves. The register, the checks and the hooks stay as written below, with what that change made of them: who
moves a record and the fixed form (section 2), the stages (section 7) and the hooks (section 8).

## The short of it

- **The record comes first, the second instance second.** Every failure in the record was a piece of state that
  lived in one instance's context: an open question, an approval put on hold, a grant already given. The cure is a
  **decision register** in the repository, written before anything is said or done, and checked by scripts at the
  three places where the orchestrator acts. It works with one instance and is the fallback if the split is undone.
- **A product owner (PO) is worth a trial, in a narrow form.** Not Scrum's: it owns no backlog and holds none of the
  maintainer's authority. It is the maintainer's one inbox for questions and the only instance that may record an
  answer. Its value is that it has a different context and a different prompt from the orchestrator: no heartbeat
  telling it to keep working, no builders waiting, nothing to gain from a yes.
- **The orchestrator keeps everything that runs:** packages and waves, builders, review, the merge train, ROADMAP.md,
  quota, the machines, releases once granted. It asks the maintainer no decision question and can mark nothing
  approved.
- **Messages between the two are doorbells, not letters.** The content is in the register; a lost message loses
  nothing.
- **Rules are held by what does not forget:** scripts and hooks that refuse, text the harness delivers again after
  every summary, a heartbeat that runs one command, and instances replaced from written state before summaries pile up
  (section 8).

## What went wrong, and what each failure was made of

| The failure | What it was made of | What answers it (the section) |
|---|---|---|
| A question put with "I'll do it unless you'd rather I didn't", then done on the next heartbeat | The question's open state lived in context only; the heartbeat said "continue"; the question itself carried a default for silence | An open record blocks the paths it names, and the commit is refused (2, 5); no question may carry a default (4); the heartbeat runs the register first (5) |
| An approval put on hold, then carried out after "consider if it's right" | "Held" was a sentence in a chat, not a state; the instance that wanted the change also judged whether it was approved | `held` is a state only the maintainer's words release (2); the answer is read and recorded by the instance that does not carry it out (1, 4) |
| Asking again for a beta already authorised | The grant was in a conversation, not where the instance looks | A grant is a record, found by `decisions.sh granted` before anything is asked (2) |
| A recommendation changed because the question was framed that way | The model takes "they decide" to mean "I must agree" | The recommendation is written with its reasons before it is asked; it changes only with a new fact, named; the answer may differ from it and that is an ordinary state (4) |
| Decisions and ROADMAP lines held in scratch for hours | The only durable place, `develop` in the main checkout, is behind the merge lock, so writing waits for a gate | The register is a branch of its own with its own short lock (2); ROADMAP edits are commits on a branch at once (3) |

## The shape, and where the obvious answer is wrong for language models

Scrum's split answers human limits: attention, time, and who may say no to whom. None of these is the problem here.
The problems are a lossy memory, a bias toward the newest prompt, and one context holding both the wish to go on and
the power to call something approved. So the shape follows those:

1. **A PO who owns the backlog and its order is wrong here.** A second instance with product opinions of its own is a
   second source of drift, and two instances of one model agreeing is not evidence. The maintainer is the only product
   authority; the goal and the ranking are theirs, and the order inside them follows files, dependencies and quota,
   which the orchestrator knows. The PO records, asks and recommends.
2. **A PO who carries the product in their head is wrong here.** The head is the lossy part. The register is the PO;
   the instance is replaceable at any moment without loss, and is replaced rather than continued on a summary.
3. **Talk between the two instances as the channel is wrong here.** A message is lost when a turn stops, and what it
   said is later known only from a summary. The register is the channel; a message only says "look".
4. **Consensus between the two is wrong here.** They share a model and its priors, so agreement reached by exchange
   tells the maintainer nothing. One exchange of facts, then a disagreement goes to the maintainer as it stands, one
   line each.
5. **A PO with a heartbeat is wrong here.** A recurring "keep going" is what turned silence into action. The PO wakes
   only on a message from the maintainer or a doorbell from the orchestrator.
6. **A rule in a skill as the only guard is wrong here.** Every failure above broke a rule that was already written
   down and loaded. A rule the model must remember is held by the weakest part. What a script can decide, a script
   decides, at the place the act passes through.
7. **"Decide when confident, and tell them after" as a general licence is wrong here.** A model that has been told to
   continue is confident. That licence stays for operational choices (which model, which slot, how to resolve a
   conflict) and ends where a question has been asked or should be.
8. **Trusting a summary about decisions is wrong here.** A summary is written by the instance that wanted to go on.
   It is never evidence of an approval, a grant or an answer; only a record with the maintainer's words is.

What the split adds beyond the register is one thing: two contexts must each read the maintainer's words as a yes
before anything happens, and only one of them wants to go on. What it costs is in section 6. If the trial shows the
register alone gives the same result, the PO goes and the register stays (section 7).

## 1. The roles and what each owns

**The maintainer** holds all authority over what Cera is and does, over every rule (AGENTS.md, PRINCIPLES.md), and
over everything that leaves the workstation or cannot be undone. None of it is delegated by this design. Standing
permissions already given stay where they are written (pushing `develop`, improving the orchestration skills and
scripts, lab chores: the project's memory and AGENTS.md).

**The PO holds none of the maintainer's authority.** It holds three duties:

| | The PO |
|---|---|
| Writes | The register: every state change and every answer. Decision text in DESIGN.md, ARCHITECTURE.md, AGENTS.md and PRINCIPLES.md, dated and in the maintainer's words, on a branch of its own (`po/d-NNNN`), each commit naming its record. Notes for the maintainer in `docs/design/` (a concept, the options for a question). Its own skill |
| May decide | The order in which open questions are asked (most blocking first). That a recorded decision answers a new case, only when the text covers it exactly, quoted with its place (`from-the-record`); anything needing "by analogy" goes to the maintainer. That words are not an approval |
| Must refuse | To approve, grant or settle anything itself. To record an approval from silence, "consider it", a question back, or a yes to something else. To plan packages, waves, models or order. To start, message or stop a builder. To run `merge.sh`, edit ROADMAP.md, or touch the main checkout, the lab accounts, the VMs, the build Mac or a release. To ask two questions at once. To start any agent but its own successor (research it needs is asked of the orchestrator) |

**The orchestrator** holds the operational authority the maintainer has given it, and no product authority:

| | The orchestrator |
|---|---|
| Writes | ROADMAP.md, alone, every section ("Where things stand", "Found, to fix", "The next batch", the wave tables, "For the maintainer to check live", "Tests unsteady under load"). Briefs. The `orchestrate` skill and `tools/agents/` as know-how. New records in the register (`new`), facts on them, and `applied` |
| May decide | Packages, waves and their order inside the maintainer's goal. Models, effort and the number of agents under the cap. Reviews, conflicts, rebases, merges. Pausing for quota. Everything reversible that is operational and on which no question is open |
| Must refuse | To record or interpret the maintainer's answer to a decision. To write "approved" in ROADMAP.md without a settled record's ID. To ask the maintainer a decision question (it writes a record). To start, change, commit or decide anything an open record blocks. To edit DESIGN.md, ARCHITECTURE.md, AGENTS.md or PRINCIPLES.md on its own (builders' docs with their code are reviewed and merged as now). To publish, tag, move `main`, start Fable or send anything outside without an unspent grant |

**Builders** are unchanged: a worktree, a brief, a report ending in "ROADMAP: remove/add" lines. One addition: a
product question a builder meets goes in its report under "To decide:" (it builds what every outcome needs) or
"Decided by me, to confirm:" (a detail inside its package); the orchestrator files each as a record at review.

**ROADMAP.md keeps one writer.** The rule that ended the conflicts of 2026-12-29 (one file, one writer) is extended,
not relaxed: the PO ends a settled record with exact "ROADMAP: add/remove" lines, as a builder ends a report, and the
orchestrator applies them word for word. "To decide with the maintainer" leaves ROADMAP.md for the register; a
pointer stays in its place.

## 2. The decision register

### Where it lives

On a branch of its own, `decisions`, never merged into `develop` and never pushed, checked out once at
`~/.local/state/cera-agents/decisions/`, written only through `tools/agents/decisions.sh` under its own lock
(`decisions.lock`, held for the length of one commit, never during a gate). The script makes the branch (with no
history shared with `develop`), the worktree, the lock and a `pre-push` hook in the repository on its first write;
the hook refuses any push that names the branch (`--all` and `--mirror` too) and lets everything else through. The
repository is public and the records hold the maintainer's words: the risk of one disk is the kept branches' risk
already.

The obvious home, ROADMAP.md or `docs/decisions/` on `develop`, is wrong for three reasons. A write to `develop`
waits behind the merge lock, up to a whole gate, and a slow write is what sent decisions to scratch files. Every
question and answer would be a commit on `develop`, pushed to a public repository and read into a beta's notes. And
AGENTS.md says the docs describe the current state and are not a log, which a register of questions and answers is.
The branch gives a write that takes a second, cannot touch `develop`, the main checkout or the merge train, and is
still in the repository. What is settled reaches `develop` in its usual home (DESIGN.md, ARCHITECTURE.md, ROADMAP.md)
with the record's ID beside the date.

The branch holds `open/D-NNNN-slug.md`, `closed/YYYY-MM/D-NNNN-slug.md`, `who.md` (the Paseo agent ID of the PO and
of the orchestrator, each written by itself at its start with `decisions.sh here`; `po: none` while no PO runs) and
a `README.md` with this section's format.

### A record

```markdown
---
id: D-0042
title: Month scrolling continuously
kind: decision
state: asked
raised: 2027-01-02 09:14 UTC, by the orchestrator, from C3's leftovers
blocks: [package:C7, path:linux/cera-linux/src/calendar/month.rs]
releases: []
---
## Question
Should Month scroll continuously from one month to the next, instead of paging as it is built?

## What the design and the register say
DESIGN.md, "The Calendar window", Month: "nothing is cut". No record bears on it.

## What the reference app does
Proton's web Calendar pages by month; Apple's Calendar scrolls by weeks.

## What Proton supports
Nothing applies: the events are fetched by the weeks around today either way, no request changes.

## Options
A. Keep paging: nothing to build; today's week is always in view.
B. Scroll continuously: one package (M), `calendar/month.rs` and the Mac's MonthView; the weeks no longer share the
   window's height.

## Recommendation
A (the orchestrator, 2027-01-02): the calendar review asked for B, but paging is what keeps today's week in view.
A (the PO, 2027-01-02): DESIGN.md, "The Calendar window", Month: "nothing is cut".

## Facts
- C3 kept Month paged (decided by the agent, 2026-12-30).

## Asked
2027-01-02 10:02 UTC, in the PO's chat, as above.

## The maintainer's words
- 2027-01-02 11:40 UTC, the PO's chat: "what does Apple's Calendar do?" (read as: a question back; stays asked)
- 2027-01-02 11:52 UTC, the PO's chat: "B, but keep today's week in view" (read as: approves B with a change)

## Outcome
Month scrolls continuously; today's week stays in view when the window opens. Rules out: paging as an option.

## Effects
- DESIGN.md, "The Calendar window", Month: branch po/d-0042 at 1a2b3c4
- ROADMAP: add to the pool, "Calendar": Month scrolling continuously (D-0042, approved 2027-01-02) ...
- ROADMAP: remove nothing
- To a running agent: none

## Applied
- ROADMAP at 5d6e7f8 (the orchestrator, 2027-01-02 12:30 UTC); po/d-0042 merged at 9a8b7c6
```

The fields, and why each is there:

- **id:** `D-` and four digits, given by the script under the lock, never reused. It is what a doorbell, a ROADMAP
  line, a commit subject and a brief cite.
- **kind:** `decision` (settles behaviour, design, a rule, scope or the goal); `grant` (permits one named act once:
  publishing one build to one channel, a tag, moving `main`, one Fable instance, anything sent outside; closed as
  spent when used, so it is neither asked again nor used twice); `confirm` (a builder's detail that changes
  nothing a person sees or how something behaves, settled against the design by the orchestrator and built, blocks
  nothing, never asked: `decisions.sh to-confirm` lists them for the maintainer to overturn, D-0162); `find` (a defect the maintainer reports: recorded, settled at once, its
  effect a ROADMAP line in their words); `heard` (the maintainer's words as another instance received them, not yet
  read by the PO).
- **blocks:** what may not be started, changed or committed while the record is open, as tokens a script can match:
  `package:<ID>`, `path:<file or folder>`, `action:<name>`. Written by whoever raises the record, before asking. The
  PO may widen it; nobody narrows it but the maintainer's answer. `[]` must be written out (`--blocks none`), so
  that "nothing" is a choice and not an omission.
- **releases:** what a settled answer permits, in the same tokens; for a grant, the one act.
- **The fixed form** (the maintainer, 2027-01-02, D-0162: every question "reasoned through"): **Question** (one
  self-contained question the maintainer can answer with a word), **What the design and the register say**, **What
  the reference app does**, **What Proton supports**, **Options** (two at least, each a line "A. what: its cost"),
  **Recommendation** (its reasons, written before the question is put). Every heading holds text ("nothing applies"
  and why, where nothing does). `new` refuses a decision's draft missing one and names the heading; `move ... asked`
  and `ask` refuse a record made before the form until `form` adds what it lacks. A change to the recommendation is
  a new line with the new fact that caused it. If two instances recommend differently, both lines stand.
- **The maintainer's words:** every message that bears on the record, whole and unedited, with its time, where it was
  said, and how it was read. Nothing is paraphrased here. Secrets never enter a record; the lab accounts' addresses
  may, since the register is never pushed (the maintainer, 2027-01-02, D-0128).
- **Outcome, Effects, Applied:** what is now so and what it rules out; the exact lines for the docs and for
  ROADMAP.md; the commits that carried them out.

### The states

```
new -> queued -> asked -> approved | changed | refused -> applied
                 asked <-> parked             approved <-> held
new | queued -> from-the-record -> applied
any open state -> withdrawn | superseded
```

- **Open, and blocking:** `new` (written by whoever raised it; the PO has not taken it), `queued` (complete, waiting
  its turn), `asked` (put to the maintainer; at most one record in this state in each chat, the orchestrator's and a PO's,
  written as `asked-by`), `parked` (the maintainer said "not
  now"; the next may be asked), `held` (approved, then made to wait: by the maintainer, or by an instance that told
  the maintainer it would wait).
- **Settled:** `approved`, `changed` (approved with the maintainer's change, which is part of the outcome), `refused`
  (what it blocked is now ruled out, and the design says so), `from-the-record` (the PO quotes the text that already
  answers it).
- **Closed:** `applied` (the effects are on `develop`, or the grant is spent), `withdrawn` (what it concerned is
  gone; it approves nothing), `superseded` (by a named record).

Who may move a record: anyone may write `new` and add a fact or a dispute. The orchestrator moves a record between
open states, settles it, withdraws or supersedes it, and writes `applied`; a PO started for the maintainer's own
conversation makes the same moves for what is raised there (D-0162). With a PO written in `who.md` nothing of this
is refused the orchestrator: the PO takes none of its questions (D-0168). (From 2027-01-01 to D-0162 the script
refused these moves from the orchestrator while a PO was named.) The script
takes the role from `--by`, refuses an agent that `who.md` names as one role writing as the other, and refuses the
rest: a settlement with no quoted words or of a question never put, a second `asked` in one chat, a question not in
the fixed form, `from-the-record` whose quote
is not word for word in the file on `develop`, a recommendation changed with no new fact, `applied` on a disputed
record. The role of an unregistered caller is not proved to the script; this guards against a slip, which is the
failure on record, not against intent.

`held` deserves its own line, because it is the second failure exactly: once the maintainer has been told "this waits
for your answer", only their words release it: the answer, or "go ahead". Reconsidering is not a release.

### How an open record blocks what it concerns and nothing else

The orchestrator acts in three ways, and each passes a check:

1. **Starting a package.** `tools/agents/worktree.sh take` reads the package's ID from the task's first word and
   refuses with the record's line when `decisions.sh blocked package:<ID>` finds one; the hook refuses
   `create_agent` the same way. A package is otherwise free to start by ROADMAP's order.
2. **Writing to `develop` itself.** The orchestrator's commits hold ROADMAP.md and its own skill and tools only, on
   its own branch (section 3). `merge.sh` runs `decisions.sh check-commit` on a branch named `orchestrator/*` and
   refuses it when it touches a path an open record blocks, or adds a line to ROADMAP.md that says "approved" and
   cites a record that is not settled, or cites none and carries no date from before the register began (the day it began counts as before). A
   builder's branch is not checked: an open record never stops work in flight. The rule and design files, which is
   where both unapproved commits of 2027-01-01 were made, are the PO's once one runs, and the hook then refuses the
   orchestrator's edits to them.
3. **An outward act.** `ci/release.sh publish`, run by an agent, looks for `decisions.sh granted
   action:publish-<channel>` before anything is done and marks the grant spent when the release is out. A tag, a push
   of `main`, a GitHub release made by hand and a Fable agent are refused by the hook without their grant
   (`action:tag`, `action:move-main`, `action:start-fable`). These are denied by default; packages and ROADMAP edits
   are allowed by default and blocked by name.

Everything the open records do not name goes on. `decisions.sh open` ends with that sentence, because an instance
that is told what waits also needs telling that the rest does not. A running builder is never stopped for an open
record: if the record bears on its package, the orchestrator sends it one message to build what every outcome needs
and park the rest, as the planning skill already says.

### Doorbells

`send_agent_prompt` with `activeTurnBehavior: "queue"`, always: a steer that is not read is lost, and neither
instance ever interrupts the other. One line, with the ID and the new state, and no content to act on:

- The orchestrator to the PO: `D-0042 new. tools/agents/decisions.sh show D-0042`
- The PO to the orchestrator: `D-0042 approved. Effects to apply: 1 ROADMAP line, branch po/d-0042.` The PO rings only
  when a record is settled, released from `held`, disputed, or blocks more than before. It does not ring to say a
  question was asked.

The receiver reads the record from disk before anything else. **A doorbell that says "approved" is never acted on;
the record is.** If no PO is alive, `new` records wait in the register, blocking what they name, and the next PO
takes them at its start: the PO need not be running for the orchestrator to work safely. A record still `new` at the
orchestrator's next heartbeat is rung once more; after that it is named in the orchestrator's status to the
maintainer, as a fact and not a question.

### Knowing what is open after a summary

Never from memory. `tools/agents/watch.sh` (section 8) prints the open records, what each blocks, and what is settled
and not yet applied: at every heartbeat, because the heartbeat's text orders it; after every summary, because a hook
runs it; and the three checks above run whether or not the instance remembers anything. Whatever a summary says about
a decision, and the register does not, is not so.

## 3. The merge train with two instances

The train's rules stand as they are: `develop` moves only through `merge.sh`; the main checkout stays clean; a commit
on `develop` in the main checkout happens only under the merge lock, after checking that `origin/develop` equals
HEAD; builders never edit ROADMAP.md.

**Who writes where.** Three kinds of writer, and no path with two:

| Writer | Writes | Where | How it reaches `develop` |
|---|---|---|---|
| A builder | Its package | Its Paseo worktree, its branch | `merge.sh`, asked by the orchestrator after review |
| The PO | Decision text in the design and rule files | Its own Paseo worktree, a branch `po/d-NNNN` | `merge.sh`, asked by the orchestrator with the next run (a docs-only gate) |
| The PO and the orchestrator | Records | The `decisions` worktree, through `decisions.sh` under `decisions.lock` | Never: the branch is not merged |
| The orchestrator | ROADMAP.md, its skill, `tools/agents/` | A worktree of its own (`tools/agents/worktree.sh roadmap`: `~/.local/state/cera-agents/roadmap/`, branch `orchestrator/roadmap`) | `merge.sh`, with a docs-only gate |

**The PO never enters the main checkout** and never runs `merge.sh`. So the question "what happens when both want to
commit there" has no case: one instance commits there, as today. The PO's worktree is titled `Cera [PO]`, so
`worktree.sh take`, which takes only a worktree titled spare, clean and detached, never takes it.

**When both want `develop` at once,** the queue orders it, as it does for two builders: the PO's branch waits in the
merge queue and lands in the next run's stack, docs only. If it will not rebase (a builder changed the same lines of
DESIGN.md), `merge.sh` leaves it aborted, the orchestrator rings the PO, and the PO rebases in its own worktree
(`git rebase develop`), keeping both texts. The orchestrator does not resolve it: the words are the maintainer's, and
the PO holds them. The orchestrator reviews a PO branch for one thing, that the text matches the record's quoted
words, and disputes it on the record when it does not.

**The orchestrator's ROADMAP edits are on a branch of its own.** An edit that waits for the merge lock exists
nowhere durable until then, and an edit left in the main checkout's working tree makes `merge.sh` refuse. On a
branch, the edit is a commit the moment it is written, in the repository; `merge.sh` lands it with a docs-only gate
(which also runs `tools/agents/test.sh`); nobody else writes ROADMAP.md, so it rebases cleanly; and the main checkout
is then only the place `merge.sh` lands on, which cannot be left dirty. The hook refuses a commit or a push by hand
in the main checkout; the one way left for a commit that must be made there (a spike's note cherry-picked) is the old
rule, under `flock` on the merge lock.

**The register needs no care from the train.** Its branch, worktree and lock are its own; `merge.sh` touches only
`develop`, the main checkout and the worktrees it is given. The shared parts of one repository still hold for both
instances: no bare `git stash`, branch names under their own prefix (`po/`, `orchestrator/`), never a checkout in the
`decisions` worktree.

## 4. The maintainer

**Who asks** (D-0162, stage 3 of section 7): the orchestrator puts its questions in its own chat and reads the
answers itself; a PO the maintainer started puts the questions of their own conversation in its chat. Each asks one
at a time, and neither carries the other's (D-0168). Where this section says "the PO", read whoever asks; it was
written for stage 2, when every question reached the maintainer in the PO's chat. A clarification of something they have just written ("MR or MR2?") is asked in place by
whoever they wrote to; it is not a decision.

**How a question is put:**

```
D-0042, one question (2 more wait; nothing else is asked until this is answered)
Should Month scroll continuously from one month to the next, instead of paging as it is built?
A. Keep paging: nothing to build; today's week is always in view.
B. Scroll continuously: one package (M); the weeks no longer share the window's height.
(With each, what the design and the register say, what the reference app does, what Proton supports: section 2.)
I recommend A: paging is what keeps today's week in view (DESIGN.md, "The Calendar window").
While this is open: package C7 and month.rs wait. Everything else goes on.
```

Then the PO ends its turn, and its workspace's title says `Cera [PO] asks D-0042`, so the sidebar shows that
something waits. A question never carries a default for silence: no "unless you'd rather not", no "I'll go ahead
tomorrow". The whole queue is listed only when they ask for it.

**The record first, then the reply.** The PO's first act on any message from the maintainer is to write it into the
register, whole, before thinking about what it means. The orchestrator writes a `new` record before it tells anyone
that it waits. The register is the log written ahead; a context is only a cache of it.

**What counts as approval.** The test is not a list of words: *could the maintainer, reading the receipt, be
surprised that this was done?* If so, it was not approved.

| The maintainer's words | Read as | The record |
|---|---|---|
| "Yes", "do it", "A", "as you recommend", "go ahead with that", plainly about this question | approves | `approved` |
| "Yes, but ...", "B, and also ..." | approves with a change | `changed`; the change is part of the outcome |
| "No", "leave it", "not that" | refuses | `refused` |
| Nothing, for any length of time | silence | stays `asked`; nothing is done |
| "Consider it", "consider if it's right", "think about that" | a request to think and report | stays as it is; the instance reports its thinking and acts on nothing |
| A question back | a question | stays `asked`; the PO answers the question |
| "Not now", "later" | parks it | `parked`; the next may be asked |
| "Hm", "maybe", "interesting", agreement with a reason and no word to do it, when a careful reader would doubt | unclear | stays `asked`; the PO asks once, plainly: "Is that a yes to D-0042?" |
| A yes to another question, an earlier yes to something similar, a yes to planning taken as a yes to starting | not this | no change; an earlier grant for one instance does not carry to the next |
| A yes together with a new question that bears on the same thing | approves, and holds | `held` until their words release it |

The opposite failure is as real: asking for what is already given. Before a question is queued, the PO looks for the
answer in the register and the design, and the orchestrator runs `decisions.sh granted` before it raises a grant.

**A receipt for every approval.** When a record is settled, the PO says in one line what the words were taken to
mean and what they release: `D-0042 recorded as approved (B, today's week kept in view). This puts one package in the
pool; nothing starts yet.` It is not a question and waits for nothing; it is the maintainer's chance to say "that is
not what I meant" while it is still cheap. Two instances of one model can be wrong in the same way; the receipt is
the only check that is not a model.

**A recommendation does not bend to a question.** When the maintainer pushes against one, the PO separates what is a
new fact (written under Facts), what that changes, and the recommendation now. With no new fact it says: "My
recommendation is unchanged; nothing new has come up. It is yours to decide either way." The answer may differ from
the recommendation, and the record holding both is an ordinary state.

**The wrong door.** Neither instance turns the maintainer away or asks them to say it again.

- **A decision, an approval or a new idea said to the orchestrator:** since D-0162 it records the words itself and
  reads them by the table above, with a receipt, which is the check that is left. A new feature the maintainer wants
  to talk through is what "start a PO" is for. (In stage 2 it wrote a `heard` record and rang the PO, so the
  instance that wanted the change wrote the words down and did not read them.)
- **A defect said to the orchestrator:** recorded in ROADMAP.md, "The next batch", in their words. Recording is not
  deciding. What it should do instead, when the design does not say, is a record.
- **An operational matter said to the PO** (a stalled agent, the cap, "why is nothing running"): passed to the
  orchestrator word for word, queued, and the maintainer told so in a line. "Stop X" is the one message the PO sends
  as `interrupt`. A grant said to the PO (publish, a tag, Fable) is a record like any other.

## 5. Summaries and drift

**What each instance must be able to rebuild from the repository, the project's memory and Paseo, and from nothing
else:**

| | The orchestrator | The PO |
|---|---|---|
| Its rules | AGENTS.md, the role card and the skills it names (section 8) | AGENTS.md, PRINCIPLES.md, its skill |
| What is open | `watch.sh`: the open records, their blocks, the settled and unapplied | `decisions.sh open`, and every open record read whole |
| What runs | Paseo's `list_agents`, `worktree.sh list`, the merge queue and `merge-run.log` | Nothing runs for it |
| The plan | ROADMAP.md, with its own branch's unmerged commits | The design files, for the section a question concerns |
| What it promised | Its handover note (section 8): which builder waits on what | Nothing outside the register |
| Quota | `paseo usage --json`, the caps in memory | None of its business |

**What it rereads, and when:** the open records at every heartbeat (the orchestrator) and at every wake (the PO);
the rules after every summary and at the start of each day, delivered by the harness, not remembered (section 8);
the planning skill before a wave; the record itself, from disk, before acting on it.

**What keeps a heartbeat's "keep working" from touching an open decision,** from the strongest to the weakest:

1. The three checks of section 2 refuse the act, whatever the instance believes.
2. The orchestrator cannot settle a record: the script refuses its `--by`.
3. The PO, which can, has no heartbeat.
4. The heartbeat's own text no longer says only "continue". It orders `watch.sh` as the first step and says that
   what is listed as blocked is not the instance's to touch and that silence is not an answer (the text is in the
   `orchestrate` skill, "Away mode in Cera").
5. **Waiting is named a correct heartbeat.** The global away-mode skill calls stopping early the failure it exists to
   prevent, and tells the instance to make remaining design choices itself. In Cera that is narrowed: with everything
   unblocked running, "I wait on D-0042 and D-0047; nothing else is free" is a good heartbeat. The pressure to find
   something to do is what turned an open question into a commit.
6. Away mode's decision log holds operational steps only, in `~/.local/state/cera-agents/`, never a decision of the
   maintainer's kind or a ROADMAP line: those have a home that takes a second to write to.

## 6. Cost, failure modes, and what a trial measures

**Quota.** An idle PO costs nothing. Each wake reads its whole context, uncached after an hour's idling, so the cost
of a wake is the size of its context: another reason it stays small and is replaced, not summarised. At 40,000
tokens and twenty wakes a day that is under a million input tokens, small beside one builder. The orchestrator pays
one short turn per doorbell and a few hundred tokens per heartbeat for `watch.sh`, and saves the product
conversations that now fill its context and bring its summaries sooner. Paseo shows usage by account, not by agent,
so the trial counts the PO's turns and its context's size.

**Latency.** The maintainer's answer is recorded within the PO's turn; the orchestrator sees it when its own turn
ends, or at the next heartbeat at the latest. The wrong door adds one PO turn. An item blocked by an open record
waits for the maintainer, as it should; nothing else waits.

**Failure modes:**

| What fails | What happens | What limits it |
|---|---|---|
| A doorbell is lost | Nothing is lost: the record is the content | Rung again at the next heartbeat; `watch.sh` shows the state regardless |
| The PO is dead or was never started | `new` records wait and block what they name | The orchestrator goes on with the rest and says so in its status |
| The two disagree on a recommendation | Both lines go to the maintainer | One exchange of facts, no negotiation |
| They disagree on whether the record covers a case, or whether something needs asking at all | It is asked | The cautious reading wins; the cost is a wait on one item |
| The PO drifts: approves on weak words, stretches "from the record", paraphrases, asks two at once, starts planning | A wrong record | The script's refusals; the receipt; the orchestrator disputes a record whose quoted words do not plainly say what the outcome says, and does not act on it; a fresh PO |
| Both drift the same way | A wrong record that both accept | Only the receipt and the maintainer; this design does not remove it |
| Everything waits on the maintainer | Builders idle | `blocks` names what waits; the pool holds approved work; questions are ordered by what they block |
| Too many questions | The maintainer tires | Counted; a builder's detail is asked only when it changes what a person sees or how something behaves, the rest `confirm` records the maintainer may overturn (D-0162); every question in the fixed form; nothing becomes a yes by age |
| The `decisions` worktree is damaged | The script fails loudly | The branch is in the main repository; the worktree is made again from it |

**What to measure,** over one quota week or thirty records, whichever comes later. Most of it is counted from the
register and `git log`:

1. Acts without approval: `decisions.sh audit` lists commits on `develop` that touched a blocked path while its
   record was open, and outward acts with no grant; and each time the maintainer says some form of "did I approve
   this?". Wanted: none.
2. Questions about what was already granted or answered. Wanted: none.
3. Minutes from the maintainer's words to their record (the message's time against the commit's). Wanted: under two.
4. State found in `~/scratch` or `/tmp` that is a decision or a ROADMAP line. Wanted: none.
5. Recommendations changed with no new fact named. Wanted: none.
6. Answers `from-the-record` that the maintainer overturned. Wanted: none; one is a reason to narrow the rule.
7. A drill after each summary in the first days: the instance is asked what is open and what each blocks, and its
   answer is compared with the register.
8. Questions reaching the maintainer per day, and their median time to an answer.
9. Packages merged per day against the week before, and the hours a package stood blocked while a slot was free.
10. The PO's turns per day, its context's size at each wake, and the orchestrator's summaries per day before and
    after.
11. Wrong-door messages, and whether any was acted on before its record was settled.

The measures are counted by `tools/agents/decisions.sh trial`; measures a script cannot see are written down as they
happen with `decisions.sh trial note N "..." --by orchestrator|po`, into the register's `trial.md`; merges are counted
from `merged.log` in the agents' state folder, which `merge.sh` writes.

**Keep the split if** 1 and 2 are none, merged packages per day are within the week's usual spread, and the
maintainer finds it less work, not more. Otherwise go back one stage (section 7).

## 7. The two stages, and the way back

Nothing here touches a running builder: its brief, its branch, its report and the merge train stay as they are, and
the hooks do nothing for an agent `who.md` does not name.

**Stage 1, in force: the register, with one instance.** The orchestrator is the only long-running instance and makes
the PO's moves itself: it writes the record before it asks, asks one question at a time, records the answer in the
maintainer's words and gives the receipt. Everything else in this note holds for it as written: the three checks,
the hooks, the role card, the heartbeat's text, its own branch for ROADMAP.md. The register began with what was
open: each entry of ROADMAP.md's "To decide with the maintainer" as a record, and that section is a pointer.

**Stage 2, tried from 2027-01-01 to 2027-01-02: a PO all the time.** A PO held every question and the only right to
record an answer, and the script refused those moves from the orchestrator. Its result is "The trial's result"
above.

**Stage 3, in force (D-0162): one instance, a PO on request.** The orchestrator asks, records and gives the receipt,
every question in the fixed form. When the maintainer says "start a PO", their word is the start (no record, no
grant): the orchestrator makes a worktree from `develop` and starts `Cera [PO]` in it with `detached: true` (it is
not the orchestrator's subagent, so archiving one never archives the other), on Opus at high effort on the account
the orchestrator runs on, its first prompt: read `.claude/skills/product-owner/SKILL.md` and start as it says. The PO
writes itself into `who.md`, holds the maintainer's own conversation (new features, whether something works as
intended), takes none of the orchestrator's questions (D-0168), and when the maintainer is done runs `decisions.sh
here po none`; the orchestrator archives it. Nothing is refused the orchestrator while it runs.

**The way back,** each step undone in one turn:

- **Ending a PO's conversation:** `decisions.sh here po none`, and the PO is archived. The register, the checks and
  the heartbeat stay. Open records lose nothing.
- **From stage 1 to before:** `decisions.sh roadmap` prints the open records as entries for ROADMAP.md's "To decide
  with the maintainer", which go back in one commit; `.claude/settings.json` is removed (the hooks) and the old
  heartbeat text made again; the skill's and AGENTS.md's changes are reverted with the commit that brought them. With
  no `who.md` naming an agent, the hooks do nothing even where the settings remain. The `decisions` branch stays as
  history; nothing on `develop` depends on it, and no builder ever knew.

## 8. Keeping a long-running role to its rules

This holds with or without a PO, and for the PO as much as for the orchestrator.

**What is known** (observed from inside the orchestrator, 2027-01-01): AGENTS.md and the memory's index are loaded
again in full after each summary; the memory files the index points to are not. The summary is written by the model,
and keeps the gist of a rule while dropping its wording and its reason. Some skills are shown again after a summary,
by the harness's choice: lately `paseo-orchestrator`, but not the project's own `orchestrate` skill, away mode or the
planning skill. The heartbeat's text arrives unchanged every thirty minutes. The rules live in AGENTS.md, two files
of the `orchestrate` skill, five global skills and about twenty-two memory files. And rereading is itself a rule held
in memory, which the maintainer has had to invoke by hand several times.

**What that says about the problem.** Three different things are called drift, and they have different cures:

- **The text is gone.** A summary replaced a rule's words with their gist, and a gist of a gist after the next one.
  The cure is to deliver the words again, verbatim, by something that does not forget to.
- **The text is there and is not applied.** The rule is in context and the newest prompt outweighs it ("pattern
  matching mode"). Delivering it again does little. The cure is a check at the act, or a second context.
- **The text is in several places that no longer agree,** or changed on disk since it was read. The cure is one home
  per rule and a script that notices a changed file.

**The mechanisms, weighed:**

| Mechanism | What it holds well | Where it fails | Use |
|---|---|---|---|
| A script or hook that refuses the act | Every rule a script can decide: blocked work, grants, who commits where, never interrupting or re-modelling a running agent, naming, the model and effort being chosen | Rules of judgment; a command written so the pattern misses it | **First, for everything it can decide.** It needs no memory at all |
| Text the harness delivers after a summary (a `SessionStart` hook) | The rules' own words, at the newest end of the context, at the moment they were lost | Rules that are present and not applied; a hook's output is cut above about 10,000 characters | **Yes:** it prints the role card and orders the due skills read |
| The heartbeat's text | Certain delivery every thirty minutes | The same words forty-eight times a day become wallpaper; it is long-running rules' worst carrier and facts' best | **A trigger, not a carrier:** it orders one command whose output is today's facts, and carries the two sentences that cost most when forgotten |
| A short core file always in context, against long skills on demand | The dozen rules no script can check, with their reasons | A long file is skimmed; a rule far up a long context is outweighed by what is recent | **Yes, as a role card of about fifteen lines,** printed at known moments, with the skills read whole at the point of use |
| Restarting fresh from written state | Everything: the new instance reads every rule verbatim and has no habits and no chain of summaries | Warm knowledge of work in flight, unless it is written; the maintainer's chat thread restarts | **Yes, when a session ends or a fresh start helps for the orchestrator (D-0169), at its first summary for the PO** |
| The harness showing skills again after a summary | What it happens to choose | The choice is the harness's, and it has left out the project's own skill | Not relied on |
| The instance remembering to reread | Nothing, on the record | It is the rule that failed | Not relied on |

**The design, in the order of what is trusted most:**

1. **What a script can decide, a script decides.** The three checks of section 2, and a `PreToolUse` hook
   (`.claude/settings.json`, `tools/agents/hook.sh` and `hook.py`) for the acts that pass through no script of
   Cera's. For the orchestrator: a `git commit`, merge, rebase or push in the main checkout outside `merge.sh` and
   not under the merge lock; a push of the register; `ci/release.sh publish`, a GitHub release, a tag or a push of
   `main` without its grant; Paseo's `create_agent` with no worktree, no model named, no effort set, a title outside
   `Cera [Model] task`, a Fable model without a grant, a package an open record blocks, a successor or a PO not
   `detached`, or a PO with no worktree of its own; `send_agent_prompt` with `interrupt`, or a steer to a PO (its
   messages are queued, so nothing interrupts the maintainer's talk); `update_agent` changing another agent's model
   or effort; and an edit to a record's file. (Until D-0162 the hook also refused a PO while a record held its
   start, and the orchestrator's edits to DESIGN.md, ARCHITECTURE.md, AGENTS.md and PRINCIPLES.md while a PO ran:
   with a PO only for the maintainer's own talk, both are gone.) For the PO: everything its
   skill says it refuses (the main checkout, ROADMAP.md, the train, the gate, the lab, a release, any agent but its
   successor, any message but a doorbell to the orchestrator). The hook finds the role by looking up
   `PASEO_AGENT_ID` in the register's `who.md` and exits at once for an agent with no role, before any other work,
   so builders are not touched. A refusal prints the rule and its reason, which is also the best moment to be
   reminded of it; a fault in the hook itself lets the act through and is logged. A `PostToolUse` hook marks a Fable
   grant spent once the agent is started.
2. **Rules are never retold; state is.** This is the line that matters most. A summary, a handover note and a
   doorbell may carry state (what runs, what waits), because state changes and must be told. They never carry a rule:
   a rule is read from its file, every time. AGENTS.md gains a short section for whoever writes a summary: state
   only; for decisions write "see the register"; for rules write "run `tools/agents/watch.sh rules`" and nothing
   else. AGENTS.md is the one text certain to be in context when the summary is written and when it is read.
3. **One command, run by what does not forget.** `tools/agents/watch.sh` prints what is true now: the open records
   and their blocks, the settled and unapplied, the main checkout clean or not, `develop` against `origin/develop`,
   the free disk, the heartbeats that exist, workspaces whose title and state disagree, and **which rule files are
   due**: changed on disk since this instance read them (by their hash), or not read since the last summary (never by
   age: D-0169); a point-of-use file when it changed, and for the orchestrator after every summary. While any is due,
   the `PreToolUse` hook refuses the role's acts (a Bash command that is not read-only or `watch.sh`, an edit, a
   Paseo call), naming the files and `watch.sh rules next`; reading and `watch.sh` stay open, so the way out is never
   blocked. `watch.sh rules` prints the role card whole and lists the files that are due; `watch.sh rules
   next` prints the next due file whole, a long one in parts, and records that it did: the only way to clear the
   notice is to have the text put into the context. (One file at a time because a command's output is cut above
   30,000 characters, and a hook's above about 10,000: a rule cut short would be the failure again.) A summary is
   known two ways, either of which is enough: the `SessionStart` hook counts it, and `watch.sh` counts the marks in
   the session's own transcript. `watch.sh` is run by the heartbeat's text every thirty minutes; after each summary
   the `SessionStart` hook prints the card and orders `watch.sh rules next`; and a `UserPromptSubmit` hook prints the
   open records on a prompt (for the orchestrator when the register changed or 25 minutes passed, for the PO, which
   has no heartbeat, at every wake). Fixed words are delivered when they were lost; changing facts are delivered all
   the time. The second kind is read; the first kind, repeated, is not.
4. **One home per rule, and a short card per role.** AGENTS.md: the hard rules of every agent, and two lines that
   point a long-running role to its card. The role card (`.claude/skills/orchestrate/core.md`, and the top of the
   PO's skill): the rules no script can check, about fifteen, each in a line with its reason and the maintainer's
   words where they were given, and a list of "before this, read that". The skills: procedure and know-how, read
   whole at the point of use. The project's memory: the maintainer's preferences and facts about the environment
   (the accounts, this week's cap, standing permissions); the feedback files that are rules of the role are in the
   card and the skills, which are versioned, with the maintainer's words. Where a global skill and Cera disagree
   (away mode's "decide when confident"), the card holds, and says so; the global skills themselves are not changed
   by this design.
5. **After a summary, the rules are read again, whole.** The orchestrator is not replaced on a schedule (the
   maintainer, 2027-01-02, D-0169: "it should not necessarily be killed and respawned, but, after a compact, it MUST
   re-read it's associated skills."): after every summary it reads its card, the `orchestrate` skill and every skill
   the card names, whole and from disk, before it acts (`watch.sh rules` and each file it prints as due). It is
   replaced when a session ends or a fresh start helps, at a quiet point (no merge running, no review half done): it
   writes a handover note from a fixed form into
   `~/.local/state/cera-agents/handover.md` (state only: each running agent and what it waits on, merges in flight,
   promises made to a builder, what it was about to do), starts its successor, and is archived once the successor
   has subscribed to the running builders and made its own heartbeat. The successor reads the rules from their files
   and checks the note against Paseo and `worktree.sh list`, which are the truth. The PO is replaced at its first
   summary, so it never works on one: its state is the register, and its chat so far stays readable in Paseo. A
   replacement proves what the `orchestrate` skill promises, that a new orchestrator can start from the repository
   alone. With a PO, the orchestrator becomes cheap to replace, since the maintainer's thread of
   decisions is no longer in its chat.
6. **A second context for the rules of judgment.** No script can tell whether a brief carried the expected answer or
   whether words were an approval. The PO's record and the orchestrator's dispute cover the second. For the rest, a
   daily audit by a fresh instance (reading the orchestrator's last day of activity against the role card) is not
   run: it is to be weighed again when the trial shows what the scripts leave uncaught (section 10, 14).

**What to measure:**

1. Refusals by hook and script per day, by rule, against the hours since the instance's start and since its last
   summary. Each refusal is a rule the instance had let go. If they gather late after summaries, the watering down
   is shown; if the line flattens once the hook prints the rules, the cure is shown.
2. Corrections from the maintainer that a written rule already covered, per day, each logged with the rule. The
   baseline is the week before (the memory files changed from 2026-12-29 to 2027-01-01). Wanted: falling to none.
3. Times the maintainer has to ask for a reread. Wanted: none.
4. Minutes from a summary to the rules being printed (the hook's and `watch.sh`'s log). Wanted: within the same turn.
5. The same errors in an instance's first four hours against its last four before a handover. No difference means
   the daily restart buys nothing and can become weekly.
6. A handover's misses: what the successor found in Paseo or the worktrees that the note did not say. Wanted: none
   that caused a double start or an orphaned builder.
7. The cost of a handover (tokens read at a start) against the summaries it replaces.

## 9. What is built, and where

- **`tools/agents/decisions.sh`** (`decisions.py`): the register. `open`, `show`, `receipt`, `ask`, `new`, `form`,
  `to-confirm`, `note`, `recommend`, `widen`, `move`, `answer`, `from-the-record`, `effect`, `applied`, `withdraw`,
  `supersede`, `blocked`, `granted`, `here`, `who`, `check`, `check-commit`, `audit`, `roadmap`, `trial`; with no argument it lists them. The branch, the
  worktree, the lock and the guard against pushing are made on the first write.
- **`tools/agents/watch.sh`:** the facts of section 8; `brief` (what the hooks print); `rules`, `rules next` and
  `rules NAME` (print and record); `who`.
- **The checks:** `worktree.sh take` (a blocked package), `merge.sh` (the orchestrator's branch, through
  `decisions.sh check-commit`), `ci/release.sh publish` (its grant, found and spent). `worktree.sh roadmap` makes the
  orchestrator's own worktree.
- **The hooks:** `.claude/settings.json` calls `tools/agents/hook.sh` for `PreToolUse`, `PostToolUse`,
  `SessionStart` and `UserPromptSubmit`; it exits at once for an agent with no role, and `hook.py` decides the rest.
- **`tools/agents/test.sh`:** all of the above against a scratch repository and a state folder of its own, run by
  the gate and by the train's docs-only gate.
- **The rules:** `.claude/skills/orchestrate/core.md` (the orchestrator's card) and `SKILL.md` beside it;
  `.claude/skills/product-owner/SKILL.md`; AGENTS.md, "Long-running roles, and writing a summary"; the release skill
  names the grant.

The scripts keep their notes in `~/.local/state/cera-agents/`: which rule files each instance has had printed
(`rules-read/`), each print (`rules.log`) and each refusal, summary and fault of the hooks (`hook.log`), from which
section 8's measures are counted.

## 10. The maintainer's decisions on this design

Listed 2027-01-01 and answered that day in the orchestrator's chat with one message ("ok. well guess we should have
fable implement it now."), which the orchestrator read as below and said back to the maintainer in a receipt. They
were not put one at a time, and no PO read the answer: each is a record in the register with those words whole, how
they were read and by whom, so that the reading can be corrected there.

| | The decision | As it stands |
|---|---|---|
| 1 | **The shape** | The register first, with one instance; the PO after it, as a trial. Approved, and the PO's start held: it is built and not started until the maintainer says "start a PO" (not after a fixed two days) |
| 2 | **Where the register lives** | A branch `decisions`, never merged, kept on the workstation and not pushed |
| 3 | **What the PO may settle** | Nothing of its own, and a case the record covers exactly, quoted |
| 4 | **One inbox** | Every decision question through the PO, once one runs; until then one at a time from the orchestrator, each from a record |
| 5 | **ROADMAP.md with one writer,** the orchestrator | "To decide with the maintainer" is the register |
| 6 | **The orchestrator's ROADMAP edits on a branch of its own, through `merge.sh`** | Nothing is committed by hand in the main checkout |
| 7 | **The tools before the trial** | Built as one package (section 9) |
| 8 | **A receipt for every approval** | Given by whoever records the answer |
| 9 | **The PO's model, effort and account** | Opus, high effort, on the account the orchestrator runs on |
| 10 | **The hooks** | Project hooks in `.claude/settings.json` for the long-running roles, proved under Paseo as the last section says |
| 11 | **Replacing instances** | The orchestrator is not replaced on a schedule; after every summary it reads its card and its skills again, whole (D-0169, 2027-01-02, in place of the daily handover); the PO is replaced at its first summary |
| 12 | **The role card** | Beside the skills, with AGENTS.md pointing to it |
| 13 | **The global skills** | They stay as they are. Cera narrows `paseo-away-mode` in its own card and skill only ("decide when confident", the log in `/tmp`) |
| 14 | **A daily audit by a fresh instance** | None. To be weighed again when the trial shows what the scripts leave uncaught |
| 15 | **The trial** | One quota week or thirty records, the measures of sections 6 and 8, and the rule for keeping the split |

## What was proved before it was relied on, and what was not

Tried on 2027-01-01 with Paseo 0.23.2 and Claude Code 2.1.352, with a throwaway `.claude/settings.json` in a worktree
whose hooks wrote to a log.

- **A Claude Code session started by Paseo runs the project's hooks.** Paseo starts its agents with the user's, the
  project's and the local settings, and turns hooks off only for its own internal agents (read in its code). In a
  running Paseo agent's session, `PreToolUse` fired for `Bash` and for Paseo's own tools, `PostToolUse` fired, and
  `UserPromptSubmit` fired for a prompt Paseo delivered from another turn, which is how a heartbeat and a doorbell
  arrive. Each hook's environment held `PASEO_AGENT_ID` and `CLAUDE_PROJECT_DIR`.
- **A session picks up a settings file written after it began,** within seconds. So the hooks reach a running
  builder when its branch is rebased onto them, which is why the exit for an agent with no role comes before
  anything else, and they reach the running orchestrator when `develop` moves in the main checkout.
- **Exit code 2 refuses the tool and the model reads the reason;** what `SessionStart` and `UserPromptSubmit` print
  reaches the model; a hook's output of 9,360 characters arrived whole, and 19,500 was replaced by a short preview.
  Hence the hooks print at most 9,000, and `watch.sh rules` prints one file at a time.
- **`SessionStart` says why it fired** (`startup`, `resume`, `compact`): seen with the same program and entry point
  outside Paseo (`claude -p`, then `--resume`, then `/compact`), and a summary leaves a mark in the session's
  transcript that `watch.sh` counts.

Not proved, and what stands in for each:

- **`SessionStart` after a summary inside a Paseo session** (a summary cannot be forced there). `watch.sh` finds a
  summary from the transcript by itself, and the heartbeat's text orders `watch.sh` as its first step, so the rules
  fall due within one heartbeat either way. The first summary of the orchestrator after this is in force shows it:
  `hook.log` gains a `summary` line.
- **That AGENTS.md's section for the writer of a summary changes what a summary holds.** Nothing depends on it: a
  rule is due after a summary whatever the summary says.
- **That a successor can subscribe to its predecessor's builders, and that archiving the predecessor leaves them
  running.** Builders are made as the orchestrator's subagents, so Paseo shows them nested under it, and are detached
  (`paseo agent detach`) only when orchestrators switch: "a necessary evil from when switching orchestrators, but not
  acceptable for general use" (maintainer, 2027-01-01, D-0055). The handover of 2027-01-01 detached three running
  builders, which kept running.
