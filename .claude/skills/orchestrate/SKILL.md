---
name: orchestrate
description: Use when running Cera's work through several agents at once (the orchestrator) or when an agent must gate, merge or hand back a worktree - the worktrees and their names, the gate and the merge train (tools/agents/), the work packages in waves, briefs that work for Cera, the local model's place, the machine's limits, the decision register and what an open record blocks, the product owner's place, away mode's limits in Cera, and the traps met so far. The general rules are the paseo-orchestrator, paseo-subagents and paseo-usage skills; this page is what holds for Cera only.
---

# Orchestrating Cera

**Read the global skills first, and fresh from disk each time** (load them with the Skill tool, or read
`~/.agents/skills/NAME/SKILL.md`; ctmgr manages them as `context-registry:jakob/NAME`, and `tools/agents/watch.sh
rules` prints each): `paseo-orchestrator` (running many agents over a long stretch: long runs, gates and merge trains,
kept work, the plan in the project, reporting), `paseo-subagents` (delegating or not, the model, effort and paying
account, naming, briefs, subscriptions, messages, review, archiving) and `paseo-usage` (the 5-hour and weekly
windows, the budget and stop mark, pausing at a limit and resuming). This page adds only what holds for Cera: how its
work is cut, gated and merged on this one machine, and what went wrong before. Where they meet, this page gives
Cera's specifics of a general rule there; a lesson that would hold for any project goes into the global skill it
belongs to (`ctmgr upload NAME`), not here. AGENTS.md's hard rules come first, always.

**The rules of the role are the card beside this page, `core.md`,** printed whole by `tools/agents/watch.sh rules` at
each start and after every summary; this page is procedure and know-how, read at the point of use, and read whole
again after every summary with the card and every skill it names (D-0169; the hook refuses your acts until
`watch.sh rules next` says nothing is due). Where
a global skill and the card differ, the card holds in Cera. The design and its reasons are
`docs/design/po-and-orchestrator.md`.

## Planning in Cera: where each stage lives

The lifecycle (concept, spike, decision, the approved pool, packages, waves, built, merged or parked) and its rules
are the global **paseo-wave-work-planning** skill: read it before planning. In Cera every stage is written in
ROADMAP.md, which holds only what is left:
- **Concepts and open questions:** the decision register (`tools/agents/decisions.sh open`), one record each, with
  what it blocks. ROADMAP.md's "To decide with the maintainer" is a pointer to it.
- **Spikes:** in the feature's own section (as "Proton Meet inside Cera" does): the questions, the branch
  (`spike/<topic>`), the note in `docs/design/`, and "Where ... unmerged work is kept" with the kept branches and
  their commits.
- **Decisions:** settled in the register with the maintainer's words, then written where the design lives (DESIGN.md
  for how it looks and behaves, ARCHITECTURE.md for how it is built), dated, with the record's ID (by you on your
  branch; by a PO on its own branch for what the maintainer settled in its conversation); and in the feature's section
  of ROADMAP.md while work on it is left, from the record's "ROADMAP:" lines, word for word.
- **The approved pool:** the feature sections (each "approved" with its date and the maintainer's words, and from
  2027-01-01 on its record: `D-0042, approved 2027-01-02`), "Found, to fix" for defects, and "The next batch" for the
  maintainer's own finds collected until worth an agent.
- **Packages and waves:** the wave tables, one row per package (its items, files, model); "The found work in waves"
  for the defects, "GNOME: the work in packages" (M2) and the waves under "M3: the Mac".
- **The current goal and the order:** "Left before the first Mac beta" under M3, and each wave list's "Order in one
  line". Approved extras (Meet, spikes) take only slots the goal leaves free.
- **Live checks no lab can make:** "For the maintainer to check live, with the beta" (paid plans, mail from outside).
- **Unsteady tests:** "Tests unsteady under load", fixed in rounds.

Small items ride with the package nearest them (the maintainer: "pair it with some real work that's close instead of
making tasks too small"); a check alone is never a task; within a wave, packages touch different files. **An item is
not a package** (maintainer, 2027-01-01: "a package is grouped related work (or stuff that touches the same files), so
we have more effective merges and agents and dont loose tokens on wind up"): cut a batch by the reasoning in
paseo-wave-work-planning, "Cutting packages": each item with its files, existing packages first, then shared files,
then area, the model's fit, sizes, and waves that may be a single package. "The found work's next waves" in ROADMAP.md
(2027-01-01) is the worked example: Meeting links joined the invitations for the same links and Join, the drafts'
requests the composer, MK split into the Mac packages that already touch its windows.

**Waves and packages are named for progress** (maintainer, 2027-01-01, D-0078: "i loose track of progress
understanding"): waves are W1, W2 and on, counting on from the waves run so far (ROADMAP.md, "Where things stand",
gives the count; never from 1); a package's ID is its wave and place, `W21P3`, fixed for its life, and "3 of 5" is
shown beside it in its ROADMAP row, its agent's and workspace's title (`Cera [Sonnet] W21P3 (3 of 5) the composer on
the Mac`) and every status, never inside the ID, so a wave that grows changes only the display. A split package takes
the next number. The branch carries the ID (`mac/w21p3-composer`), which is how `progress.sh` finds it in
`merged.log`; the ID is the first word of `worktree.sh take`'s task, as before. Packages planned before D-0078 keep
their names until they merge. **Progress is given in the standard tables** (the same decision: "standardized tables
of progress"): `tools/agents/progress.sh` prints them from ROADMAP.md, `merged.log` and the register, the same
columns every time; a status to the maintainer uses its output, never a table written by hand.

**Keep GNOME's work and the Mac's going side by side** (maintainer, 2027-01-01: "there is a benefit in keeping both
mac an linux fixes going at the same time, as they dont depend on the same test and build servers"): the Mac's
packages share the build Mac and the two macOS test VMs, GNOME's the gate's toolboxes and the GNOME VMs. So a wave
holds work of both, and an item for both platforms is cut into its core-and-GNOME half and its Mac half when the Mac
side's files are taken by a running package (the halves then merge apart, the core's first).

**The other platform's half is planned at the merge.** A feature built on one platform is approved for both
(maintainer, 2026-12-31). When a package merges that leaves docs/parity.md's other column behind ("Designed", "not
yet"), plan that half in the same ROADMAP edit: onto the nearest package of the other platform, or into the pool for
its next wave. A parity row with nothing behind it on one side is a planning gap.

## The decision register

**The register** is a branch of its own (`decisions`, never merged and never pushed: a hook in the repository refuses
the push), its worktree in `~/.local/state/cera-agents/decisions/`, written only through `tools/agents/decisions.sh`
under its own lock, which never waits for a gate. The design note, section 2, has a record's fields and its states;
`decisions.sh` with no argument lists every command.

```sh
tools/agents/watch.sh                                  # every heartbeat: what is open and blocked, what is due
tools/agents/decisions.sh show D-0042                  # the record, before acting on it
tools/agents/decisions.sh new --by orchestrator --kind decision --title "..." --blocks package:MK,path:mac/Month --file DRAFT
tools/agents/decisions.sh new --by orchestrator --kind heard --title "..." --blocks none --words-file FILE --said "TIME, WHERE"
tools/agents/decisions.sh note D-0042 --by orchestrator "a fact"     # or: --dispute "why the words do not say this"
tools/agents/decisions.sh blocked package:MK           # exit 1 and the record's line when something open blocks it
tools/agents/decisions.sh granted action:publish-beta  # the unspent grant, or exit 1
tools/agents/decisions.sh applied D-0042 --by orchestrator --commit COMMIT
```

- **Raise a record when** a choice is not operational: behaviour, design, a rule, scope, the goal, new work, or
  anything outward. A decision's draft (`--file`) is in the fixed form (D-0162), every heading with text, and
  `decisions.sh new` refuses it with the missing heading named; `move ... asked` and `ask` refuse a record made
  before the form until `decisions.sh form D-0042 --by orchestrator --file DRAFT` adds what it lacks:

  ```markdown
  ## Question
  One question, answerable in a word by someone who has seen nothing before.
  ## What the design and the register say
  DESIGN.md, ARCHITECTURE.md, the settled records and the grants on it, quoted with their place; "nothing yet" if so.
  ## What the reference app does
  Proton's own app (`../proton-ref/WebClients`), and Apple's or GNOME's where the design follows them.
  ## What Proton supports
  What the SDK and Proton's API give, and what each option would ask of Proton; "nothing applies" and why if so.
  ## Options
  A. What it is: what it costs (packages, files, requests, what the person loses).
  B. ...
  ## Recommendation
  A: the reasons.
  ```

  Then `--blocks`: the packages
  (`package:MK`), paths (`path:linux/month.rs`, a folder covers what is under it) and acts (`action:publish-beta`)
  that a wrong guess would waste. `none` is written out when nothing waits. Blocks are widened (`widen`), never
  narrowed: only the answer frees them.
- **What is blocked waits, and nothing else does.** `worktree.sh take` refuses a blocked package (the task's first
  word is the package's ID); `merge.sh` refuses your own branch when it touches a blocked path or writes "approved"
  with no settled record beside it; `ci/release.sh publish` asks for its grant; the hooks refuse the acts that pass
  through no script (a commit by hand in the main checkout, a tag, an agent on a blocked package or with no model,
  effort or worktree, Fable without a grant, an interrupt). A refusal is the rule, said at the moment it applies.
- **A running agent whose package an open record bears on** gets one message: build what every outcome needs, park
  the rest. It is not stopped.
- **Asking and recording are yours** (D-0162), also while a PO is named for the maintainer's own conversation:
  `move D-0042 queued`, then `asked` (one at a time in your chat, the form whole), the question put to the
  maintainer as `decisions.sh ask D-0042` prints it, with no default for silence, and their answer recorded in their
  own words, whole:
  `answer D-0042 --by orchestrator --read-as approves|changes|refuses|parks|holds|question|consider|unclear|not-this
  --said "TIME, WHERE" --words-file FILE --outcome "what is now so"`. "Consider it", a question back and a yes to
  something else settle nothing (`consider`, `question`, `not-this`). After a settlement, one line back to the
  maintainer as the receipt (`decisions.sh receipt D-0042`): what was recorded, and what happens next. The
  product-owner skill has the whole of this ("Putting a question", "Reading an answer", "Writing what was
  settled"): its procedure is yours, its refusals (planning, merging, ROADMAP.md) are not.
- **A settled record:** read it from disk. Check that the quoted words plainly say what the outcome says; if they do
  not, add a dispute and do not act. Otherwise apply its effects exactly: the design's text, dated and in their
  words, and the "ROADMAP:" lines word for word, on your branch; a PO's branch through `merge.sh`; the one message
  to a running agent. Then `applied`, with the commits.
- **A grant is for one act, once.** `ci/release.sh publish` marks its grant spent when it is done, and the hook does
  for a Fable agent once it is started; for any other act, `applied` when it is done. An earlier grant for something
  like it is not a grant.
- **A builder's report** with "To decide:" or "Decided by me, to confirm:" lines, sorted at review by one test: **does
  it change what a person sees or how something behaves?** (D-0162). If it does, a `decision` record in the form,
  asked in its turn. If it does not (a name inside the code, an order no one sees, a value the design already gives),
  settle it against the design yourself: a `confirm` record (`new --kind confirm --blocks none --file DRAFT`, its
  `## Question` saying what was chosen and the design's words it follows). `decisions.sh to-confirm` is the list the
  maintainer can overturn. It lives in the register, not in ROADMAP.md: each detail already has its record there, an
  overturning is recorded as an answer like any other, and ROADMAP.md holds only what is left to do. Show it when the
  maintainer asks what was settled for them, and at the end of a wave; an overturned one is an answer
  (`--read-as changes|refuses`), its effect a ROADMAP line. A detail that touches only VoiceOver or Orca is settled
  `from-the-record`, quoting D-0102 as the product-owner skill's "The wrong door" does.

## The product owner

A PO runs only when the maintainer says **"start a PO"** (the maintainer, 2027-01-02, D-0162: "when i want to talk
about something new, i will go to the orchestrator and say start a PO, and there i talk about the new features
without getting disturbed constantly"). Their word is the start: no record, no grant. Start it with `create_agent`:
titled `Cera [PO]`, `detached: true` (it is not your subagent, so archiving you never archives it), in a worktree
of its own from `develop` (`workspaceId`), Opus at high effort on the account you run on, the prompt "Read
`.claude/skills/product-owner/SKILL.md` and start as it says." Then tell the maintainer in one line that it is up.

- **It holds the maintainer's own conversation only:** new features, or whether something works as intended. It
  takes none of your questions, and nothing of yours goes to it (D-0168): your questions stay in your chat, asked as
  before, and the register's one-at-a-time holds in each chat.
- **What it settles reaches you as any record:** a queued doorbell (`D-0042 approved.`), read from disk, its
  effects applied as above, its branch `po/d-NNNN` merged with the next run and reviewed for one thing: the text
  matches the record's quoted words. A refused rebase is the PO's to resolve in its own worktree.
- **Messages to it are queued** (`activeTurnBehavior: "queue"`, the hook refuses a steer): they wait for a pause in
  the maintainer's talk, never interrupt it.
- **When the maintainer is done,** the PO runs `decisions.sh here po none`; you archive it once it is idle.

## Worktrees and their names

Agents work in Paseo's worktrees (`~/.local/share/paseo/worktrees/2ju219xu/claude-*`), never in the main checkout,
which stays on `develop` for merges. A workspace at work is titled `Cera [Model] task` (the agent the same); one
waiting is `Cera [spare] worktree <name>`.

```sh
tools/agents/worktree.sh list                              # titles, branches, build sizes, clean or not
tools/agents/worktree.sh take feat/x "Sonnet" "3D open from outside"   # a spare one, on a new branch, renamed;
                                                           # the task begins with the package's ID, and a package
                                                           # an open record blocks is refused
tools/agents/worktree.sh roadmap                           # your own worktree for ROADMAP.md, this skill and the
                                                           # scripts (below, "The gate and the merge train")
tools/agents/worktree.sh release <worktree>                # after its merge: detached, its build kept, its build Mac checkout and build kept (the Mac's 1 TB cache rule run), spare
tools/agents/worktree.sh disk [--dry-run]                  # the disk rule alone (below, "The machine"); release runs it too
```

None spare: make one with Paseo's `create_workspace` (isolation worktree, branch-off from `refs/heads/develop`).
A fresh agent per task, in a freed worktree; archive an agent once its work is merged (Nano's too).

**Work stays kept until it is in the app.** A spike's try-out code, or work stopped because a decision changed (a
package cut down mid-course), stays on a named local branch: `spike/<topic>` for a spike, `<area>/<topic>-parked`
for parked work, each commit's message saying what it holds, what is tested and what is missing. The agent parks it
itself (told in one message); nothing written is deleted. ROADMAP.md names each such branch with its commits where
the work it serves is planned ("Where ... unmerged work is kept"). A kept branch becomes redundant only once its work
is implemented in the app (or the maintainer drops that route): then it is deleted and leaves ROADMAP. `worktree.sh release` refuses an unmerged branch: detach the worktree first
(`git -C <worktree> checkout --detach develop`), then release; the branch stays. A spike's note reaches develop as
its own commit, cherry-picked under the merge lock; the rest of the branch never merges. The branches live in the
main checkout's repository on this workstation only.

## The gate and the merge train

- `tools/agents/gate.sh` (in a worktree) is AGENTS.md's green gate under the machine's one gate lock, with the GTK
  tests under broadway and at most six test threads. It prints `GATING <dir> at <commit> on <branch>` and ends
  `GATE-GREEN`. Read that in its own step before acting on it; a gate's exit code alone has misled before.
- `tools/agents/merge.sh <worktree>...` is the only way work reaches `develop`: under the lock it rebases the branch
  onto `develop`, gates it, and only when green fast-forwards `develop` in the main checkout and pushes. What merges
  is exactly what was gated, and merges never send each other back to gate. A refused rebase is left aborted:
  resolve by hand in the worktree (`git rebase develop`), then run it again.
- **merge.sh merges the branch the worktree was on when it was asked,** and refuses if the agent has moved to another
  while the merge waited on the lock. Still: tell an agent to stay on its branch until you say MERGED before giving it
  a next task on a new branch, or put the next task on the same branch. If `develop` moved during the gate, it rebases
  and gates once more by itself.
- **merge.sh is a merge queue** (as GitHub's and bors's are): a merge asked for while another runs waits in
  `~/.local/state/cera-agents/merge-queue/`, and the next run takes every one queued, rebases them one on another,
  gates the top once and fast-forwards develop through all (`MERGED ... (in a stack of N, one gate)`). A stack that
  will not rebase or fails its gate is put back and merged one at a time, so only the broken one is refused. Ask for
  every ready merge at once; the run's whole log is `merge-run.log`.
- **No tree is gated twice.** gate.sh writes down each clean tree that passed (`~/.local/state/cera-agents/green-trees`);
  merge.sh merges a tree that passed at once, and gates only the docs checks when the rebased tree differs from a
  passed one in `.md` files alone (develop moved by docs commits). So an agent's own green gate, on a branch already on
  develop's tip, needs no second gate. It refuses at once, before any gate, when the main checkout has an uncommitted
  change to a tracked file (that stops the fast-forward at the end: 2026-12-29, an orchestrator's ROADMAP edit cost
  three gates).
- **Nothing is committed by hand in the main checkout.** ROADMAP.md, this skill and `tools/agents/` are edited in
  your own worktree (`tools/agents/worktree.sh roadmap` makes it and brings it to develop's tip:
  `~/.local/state/cera-agents/roadmap/`, branch `orchestrator/roadmap`), committed at once, and landed by
  `merge.sh` with the next run (a docs-only gate, which also runs `tools/agents/test.sh`). An edit is in the
  repository from the moment it is written, and the main checkout is only what `merge.sh` lands on. For a commit
  that must be made there all the same (a spike's note cherry-picked), the old rule holds and the hook lets it
  through: only under `flock ~/.local/state/cera-agents/merge.lock`, after checking that `origin/develop` equals
  HEAD, so it lands between two merges and never under one that is gating.
- **ROADMAP.md has one writer, you.** Builders and the PO end with "ROADMAP: remove/add" lines; apply them word for
  word.
- Editing ROADMAP.md by script after a merge: remove an entry by its own bounds (its first line to the line before
  the next `- **` or `**` at its level), never from one named entry to another named later: entries added between them
  since are cut too (2026-12-30: four new entries were lost that way and restored from history). Dry-run on a copy
  and count what is removed.
- `tools/agents/resolve.py parity|guard|wire|rows FILE|both FILE` resolves the conflicts that recur (the parity sheet,
  appended budget tests, the wire's `PROTOCOL`, the branch's reserved number kept, ROADMAP's package rows, lists); `merge.sh` runs
  the first four by itself. Read `git diff` after it; then check that every row a branch
  added survived (`git show <commit> -- docs/parity.md`, each `+|` row present).
- A branch cut from another branch that has since been rebased and merged: move only its own commits
  (`git rebase --onto develop <its first commit>~1`), never a plain rebase, which replays the other branch's old
  commits and conflicts on all of them.
- A finished agent whose work waits in the train: rename its workspace `Cera [merge] <task>`, so its title does not
  read as an orphaned workspace to the maintainer.
- In the orchestrator's Bash tool the shell is zsh, which does not split `$VAR` into words: run loops over a list of
  worktrees or files with `bash -c '...'`.
- A gate that fails on a test no branch touched: rerun once; a test failing only under load goes on the flaky list
  (below), never `#[ignore]`, never a looser assertion.
- `tools/agents/progress.sh` prints the standard progress tables (D-0078): `wave [W21]`, `packages`, `register [--all]`, or all three; read-only, from ROADMAP.md, `merged.log`, the register and the worktrees: a package is building when a worktree is on a branch named by its ID (or its row says "(building"), and `wave` lists beneath the wave's table the running packages planned under older names and every other worktree at work on a branch no row names (Meet's MN packages, a spike), by its workspace's title.

## Briefs that work here

A brief is the agent's only context. Every Cera brief carried, and should carry:
- the package's row from ROADMAP.md and the DESIGN.md sections to follow, the files, and what not to touch (another
  agent's files, the Go To rules, quoting DESIGN.md's test for Go To when a picker or list is involved);
- AGENTS.md's rules that bite: what a new flow asks Proton, counted exactly (ARCHITECTURE.md, "Counting requests"): a
  read joins its window's test in `tests/core/requests.rs` as an `again.flow(name, first, again, ...)` with both
  counts, each explained where it is not nothing (a new window gets a test of its own, a whole start or fill a
  scenario); a write the same way, its count and what each request is, not researched against Proton's web app (maintainer,
  2027-01-01); a new per-flow budget for a
  read is not added; SDK changes only through numbered patches, shared logic in `shared/`, docs with the change, no
  em-dashes, no AI attribution, Conventional Commits, commit on the branch and never push;
- **agents never edit ROADMAP.md** (2026-12-29: every branch editing its wave list and "Found, to fix" made a
  conflict on every merge): the report ends with "ROADMAP: remove ..." for each entry the work finishes and "ROADMAP:
  add ..." for what was found and not fixed, and the orchestrator edits ROADMAP after the merge, on its own branch.
  DESIGN.md, ARCHITECTURE.md, docs/parity.md and docs/shortcuts.md still change with the code;
- the gate (`tools/agents/gate.sh`), and for a live check the VM lock taken as its own command, acting only on TAKEN,
  with `CERA_VM_HOLDER` and the main checkout's lab scripts, released after; lab cleanup is the agent's;
- "never run CPU burners, never hold the gate lock for a loop of your own" (other agents share the machine);
- the gate run in the foreground with a long limit (up to 7200000 ms), never started in the background with the turn
  ended to wait for it: a session that closes while idle takes its background commands with it (2027-01-02, MN5's
  gate died after its second clippy when its session closed);
- a product question met on the way goes in the report under "To decide:" (build what every outcome needs) or
  "Decided by me, to confirm:" (a detail inside the package, written in DESIGN.md as built, with the design's words
  it follows); the agent asks nobody and waits for nothing. Only a detail that changes what a person sees or how
  something behaves reaches the maintainer as a question; the rest is settled against the design at review and
  listed by `decisions.sh to-confirm` for them to overturn (D-0162);
- what to report: built, gate line, the flows' counts, VM check with screenshots, left.

**The wire protocol number is reserved in the brief.** `cera_wire::PROTOCOL` must only differ from every number
used before (the core also holds the build to the app's), not grow in order, so each package that may change the wire
gets its own number in its brief, never "the next free": on 2026-12-31 MH, MC, MG1 and MI each took a number another
had taken, and each cost a rebase and a gate. ROADMAP.md, under the Mac's waves, lists the numbers reserved and the
next free; a package that does not change the wire leaves its number unused.

A Mac package's brief points to `mac-brief.md` beside this page (the Mac's rules, the build Mac, the test VMs, the
report), and adds the package's row, its files and who else is at work.

A decision reaches a running agent as one message, from a settled record and only when it changes the agent's work;
nothing else mid-course.

## The local model (Nano)

`opencode/cawl/mistral-5-95b-a7b-nano-q4kxl`, mode `build`, free of Claude quota, on one machine that runs one task at
a time well: one Nano instance at a time, and every brief says "do not start subagents" (never a restriction in the
opencode config): both only slow it down. It is about Haiku's level but good at coding and tests (maintainer,
2026-12-31): fit for less demanding tasks of every kind, not tests alone: a small, well-specified implementation
inside existing patterns (a screen drawn from rules the core already has, a `cera-dev` command, a docs check), tests
at the edges of what a package just added, small tools, read-only research written up as a note. Not for judgment
work, Proton's API, the lab accounts, the VMs or publishing. It needs a well-defined task and exact instructions
(maintainer, 2026-12-31): the files it owns, an existing example to follow, what done means, the commands to run and
what to report; leave nothing to discover or decide. Review all of it as any agent's. Brief it to test the code's actual behaviour and to report what it thinks is wrong instead of
writing a test that records it: about half its findings are real bugs worth fixing (a parser's lines, a title's
prefixes, a postal code). It stops to wait on a lock sometimes: tell it `flock` waits by itself.

## The machine

- The toolbox `cera` allows 2048 tasks per container and 8 MiB of locked memory per process: the core tests at
  fourteen threads beside other builds ran out of both (EAGAIN, SQLCipher's mlock). Hence six test threads, and one
  gate per toolbox: `tools/agents/gate.sh` takes whichever of two slots is free, the toolboxes `cera-2` (gate-slot-2.lock)
  and `cera-3` (gate-slot-3.lock), clones of `cera`, so two gates run at once and never beside an agent's own builds (in
  `cera`, where a gate once died of EAGAIN); merges go one at a time under merge.lock. Remake the clones after a package
  is added to `cera` (`podman container commit cera <image>`, `toolbox create -i <image> cera-2`, the same for cera-3).
- **Memory is the limit before the cores:** the workstation has 22 GB. Two gates at once beside several agents'
  own builds got rustc SIGKILLed mid-compile on 2027-01-02 (a gate that fails with "could not compile" and no error
  line, or rustc killed by a signal): three times that day, each time with two or three heavy builds at once. Rerun
  such a gate alone, and keep the agents building Rust to what memory allows (`free -g`: about 4 GB free is the edge).
- **A spare worktree keeps its build** (`worktree.sh take` and `release` never delete `target/`; D-0018, measured
  2027-01-01 on a loaded machine, load 4 to 20, 14 cores): a clean gate is 1282 s and about 25 GB of files written
  under `target/` (clippy 213 + 91 + 135 + 29 s, tests 652 + 31 s, the GTK step 131 s; 1696 s and 31 GB with the GTK
  step as it was); the same gate on a kept build, at a commit 72 files of code away, is 835 s and 12.5 GB, and at one 12
  files away 803 s and 12.5 GB. (Bytes are the sizes of the files a step wrote under `target/`: the block device's
  counter also ran, but counts every agent on the machine.) Rerun the measure when the gate
  changes: cold, then warm on an older commit of develop, from one `cp -a --reflink=always target target.snap` of the
  warm state (xfs shares the blocks; delete the snapshot before the gate, it is an untracked folder). A clean build
  alone is about 15 GB and 7 minutes (split debug info and line tables, measured 2026-12-28); a busy worktree grows to
  40 to 90 GB over a day of rebuilds, half of it `target/debug/incremental`. **The disk rule:** below
  `CERA_MIN_FREE_GB` (100) free on /var, `worktree.sh release` (or `worktree.sh disk`) drops the oldest spare's
  `target/debug/incremental` first, one spare at a time, and only when no spare has one left that spare's whole
  `target/`; never a busy worktree's, never by age alone (a time-based sweep frees almost nothing: every unit of the
  gate's six commands is in use). Check `df -h /var/home` at each heartbeat (`watch.sh` prints it); below 60 GB free
  clear `~/scratch` leftovers too. sccache was measured and not taken: Proton's SDK and Cera's crates build
  incrementally, so it saved a minute.
- **The gate's GTK step selects the workspace** (`cargo test --workspace --bin cera`, not `-p cera --bin cera`): the
  same 293 tests on the units the workspace's test run built. `-p cera` resolved the features of shared dependencies
  on its own and built them again: on a warm build 342 s and 6.2 GB written against 131 s and none (the 127 s of the
  tests themselves).
- **One build environment, measured and not needed.** `gate.sh`, AGENTS.md's command and `ci/release.sh` (and
  `cera-tarball.sh`) already set the same four variables (linker, CC, CXX, AR); `ci/release.sh` adds `NO_COLOR=1` and a
  `TMPDIR`, which invalidate nothing (a run on a warm build: 0 units, 2 s), and it builds in a target folder of its own
  anyway. With none of them set the build does not recompile, it fails at the first build script (the global cargo
  config names zig, which the toolbox lacks), so the settings never part silently. What does invalidate everything:
  a different linker path (676 units rebuilt, 256 s).
- **Linking, measured, and mold left out.** Touching `cera-core` and rebuilding the workspace's tests (6 units, 11
  links): 73 s, of which the links took 219 s added up and 32 s for the longest, with GNU ld; the same with mold 2.40
  (Fedora's rpm unpacked in `~/scratch`, not installed), on a busier machine, 50 s, the links 31 s added up and 4 s
  for the longest. A warm gate spends about 150 s compiling its nine changed units, so mold would save some 25 to 60 s
  of a gate of 800 s, and no bytes (7.3 GB against 7.9 GB written). It needs the package in `cera`, `cera-2` and
  `cera-3` (remake the two clones), changes the linker path (every worktree rebuilds once) and makes the gate differ
  from the Flatpak's default linker, so it waits for the maintainer's word.
- The locks (`merge.lock`, `gate.lock`, `gate-slot-2.lock`, `gate-slot-3.lock`) and the merge train's logs
  (`merge-WORKTREE.log`) are in `~/.local/state/cera-agents/` (`CERA_AGENTS_STATE` moves the folder, `CERA_GATE_LOCK`
  the gate's lock alone), never in `~/scratch`, which is wiped now and then; the scripts make the folder.
  Background commands that wait on the gate lock need a long limit (`timeout` up to 7200000 ms); the default 30
  minutes killed queued gates. A `merge.sh` started from the orchestrator's Bash tool runs the whole queue, later branches'
  merges too, and can outlive the tool's limit: the limit's SIGTERM then kills a gate midway ("Terminated", 2027-01-01,
  a stack of two). Start it detached (`setsid nohup tools/agents/merge.sh ... > LOG 2>&1 &`) and wait on its log or
  pid in a command of its own.
- **The build Mac at each heartbeat:** `ci/mac.sh audit` from the main checkout; `ci/mac.sh audit --clean` deletes the
  apps agents' builds left in their build folders and then unregisters them, since an app left on disk is registered
  again within a second of being unregistered and Spotlight lists it (`mac/tidy-apps.sh`; D-0140). It deletes no
  source, keeps a build in use or made in the last 10 minutes (run it again later for those), and never touches the
  maintainer's own install in /Applications, which it lists as theirs. An agent's `xcodebuild` outside
  `mac/dev-app.sh` that does not end with `mac/tidy-apps.sh` leaves apps: tell it.

## Flaky tests

ROADMAP.md, "Tests unsteady under load", lists tests seen failing only under load (each passing alone). Collect them as gates
meet them and fix them in rounds. A test that fails only under load measures by time, which is a design defect: the
brief asks to fix what it measures (a signal from the code that its work is done, a clock the test drives), never a
longer wait, a quiet period or a looser bound (maintainer, 2026-12-31: the budget tests that settled on 100 to 400 ms
of quiet failed on every loaded day). The same test failing twice on one branch is run alone on that branch before it
is called unsteady: on 2026-12-31 MG1 was queued three times on a "flake" that failed there 3 of 3.

## Away mode in Cera

The global `paseo-away-mode` skill holds, with these differences, which win in Cera:

- **The heartbeat's text** (`create_heartbeat` with the name of an existing heartbeat changes that one in place and keeps its id, so a delete afterwards removes the new text too: on 2027-01-01 it left the orchestrator with none for a minute; change it by its name, and check `nextRunAt` after):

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
- **Idle means nothing unblocked is left,** and idle heartbeats never end away mode in Cera: it ends only when the
  maintainer says to disable it (maintainer, 2026-12-26: "Away mode ends only when the maintainer explicitly says to
  disable it, not on idle heartbeats"). An idle heartbeat names the records it waits on and ends its turn; a settled
  record (the maintainer's next message, or a PO's doorbell) starts the work again. The heartbeat's text below
  carries that sentence after the card's text.
- **The log** is `~/.local/state/cera-agents/away-log.md`, never `/tmp`, and holds operational steps only. A decision
  of the maintainer's kind goes in the register; a ROADMAP line goes into ROADMAP.md on your branch, at once.
- **"Waiting for the maintainer"** is the register's open records, not a list of your own.

## Starting as a new orchestrator

An orchestrator is not replaced on a schedule (the maintainer, 2027-01-02, D-0169: "it should not necessarily be
killed and respawned, but, after a compact, it MUST re-read it's associated skills"): after a summary it reads its
rules again and goes on. It is replaced when a session ends, or when a fresh start helps (a context worn by many
summaries, say). Nothing it needs lives outside the repository,
the register and the project's memory; `~/scratch` and `/tmp` are wiped. On starting:

1. Write yourself into the register: `tools/agents/decisions.sh here orchestrator $PASEO_AGENT_ID`. From then on the
   hooks know you, and `tools/agents/watch.sh rules` prints your card; run `watch.sh rules next` until nothing is
   due. Read AGENTS.md and ROADMAP.md: "Where things stand, and what is next", "Tests unsteady under load", and the
   wave tables. Then `tools/agents/watch.sh` and every open record (`decisions.sh show`), and the handover note
   (`~/.local/state/cera-agents/handover.md`), checked against Paseo and `worktree.sh list`, which are the truth.
2. See what runs: Paseo's `list_agents` and `list_workspaces`, `tools/agents/worktree.sh list` (a workspace titled
   `Cera [Model] task` has an agent at work; `[merge]` waits in the train; `[spare]` is free), and `git log` on
   `develop` against `origin/develop` and `main`. An agent you did not start is yours to review and merge when it
   reports; its brief is in its first message (`get_agent_activity`). Subscribe to every running builder
   (`subscribe_agent`). Archive every Cera agent that is closed or idle with its work merged (`list_agents`, its
   branch an ancestor of `develop`): left in the sidebar, it reads as forgotten work to the maintainer (2027-01-01,
   "unsteady tests round 3 has been sitting there for a while? is it forgotten?").
3. Read the usage (`paseo usage --refresh --json`: a list of sources, the Claude one's `report.windows` a list of
   `{id, usedPct, resetsAt}`, times UTC) and pace by the project memory's rule (the week must last).
4. Away mode only when the maintainer asks, or when the one before you ran in it: one Paseo heartbeat with the text
   above, made after the earlier orchestrator's is deleted, so two never wake (`watch.sh` counts each role's
   heartbeats).
5. Releases: `ci/release.sh builds` lists the builds made; a build is published only on a grant for that release
   (`decisions.sh granted action:publish-beta`), and stable's notes are `docs/releases/VERSION.md`.
6. Archive the one before you, by yourself, once you have taken over (registered, subscribed, heartbeat made) and it
   is done (idle), without being asked; but first read its last work (`get_agent_activity`, the last 60 or so
   entries) and check each step landed: its records applied, its ROADMAP edits on `develop` and its own worktree
   clean, the agents it started archived or subscribed to by you, its heartbeat gone, anything it promised or left
   half done in your handover note. What did not land is yours to finish or write down before it goes (maintainer,
   2027-01-01: "automatically archive the old one once it's done. But check the last work from the other agent
   first, so you are secure that work is carried over").

**Rules are never retold; state is.** A summary, a handover note and a doorbell carry state. A rule is read from its
file every time: after a summary the hook prints the role card and `tools/agents/watch.sh rules next` prints each
file that is due, and that is the only thing that clears its notice. When you write a summary, write state only; for
decisions write "see the register", for rules "run `tools/agents/watch.sh rules`".

## Handing over

When a session is ending or a fresh start helps, at a quiet point (no merge running, no review half done), by
yourself: it needs no question.

1. Everything that must last is where it lives: ROADMAP.md on your branch and landed, records in the register,
   know-how in this skill or the scripts, the maintainer's preferences in the project's memory.
2. Write `~/.local/state/cera-agents/handover.md`, state only: each running agent, its package, its worktree and what
   it waits on; merges in flight; what you have promised a builder ("stay on your branch until I say MERGED"); what
   you were about to do; the usage reading and the week's cap. No rule goes in it.
3. Start your successor (`create_agent`, titled as you are, `detached: true`, the model and effort you run on, the
   prompt: "Read `.claude/skills/orchestrate/SKILL.md`, 'Starting as a new orchestrator', and start as it says"),
   and delete your heartbeat.
4. Before you are archived, detach each builder still running (`paseo agent detach <id>`: it keeps running, in its
   place, and only loses the link to you), since archiving an agent archives its subagents with it. The successor
   archives you once it has written itself into `who.md`, subscribed to the builders (`subscribe_agent`), made its
   heartbeat and checked your last work ("Starting as a new orchestrator", 6). Builders are made as your subagents (`create_agent` without `detached`), so the maintainer sees them
   nested under you in Paseo (maintainer, 2027-01-01: "i cannot see that they are related easily"); Paseo cannot move
   a subagent to another parent, so a builder detached at a handover shows on its own until it is done.

## The maintainer

Decision questions go one at a time from you, each from a record written first in the fixed form, with a reasoned
recommendation, never as a list to answer and never with a default for silence; a PO the maintainer started holds
their own conversation and none of your questions (D-0162, D-0168). A
clarification of something they have just written to you is asked in place. Updates are a few lines on what moved.
What only a paid account or mail from outside Proton can show goes on ROADMAP.md's "For the maintainer to check live,
with the beta"; lab chores are the agents' own (the maintainer has no access to the lab accounts or VMs). No links
out to Proton's website as a stand-in for a missing feature.
