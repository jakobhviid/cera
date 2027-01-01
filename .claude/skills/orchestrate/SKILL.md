---
name: orchestrate
description: Use when running Cera's work through several agents at once (the orchestrator) or when an agent must gate, merge or hand back a worktree - the worktrees and their names, the gate and the merge train (tools/agents/), the work packages in waves, briefs that work for Cera, the local model's place, the machine's limits, and the traps met so far. The general rules are the paseo-orchestrator skill; this page is what holds for Cera only.
---

# Orchestrating Cera

**Read the global `paseo-orchestrator` skill first, and fresh from disk each time** (load it with the Skill tool, or
read `~/.agents/skills/paseo-orchestrator/SKILL.md`; it is managed by ctmgr as `context-registry:jakob/paseo-orchestrator`).
It holds the general rules: usage and budgets, models, pausing and resuming, delegating, running many agents, keeping
unmerged work and the plan in the project. This page adds only what holds for Cera: how its work is cut, gated and
merged on this one machine, and what went wrong before. Where the two meet, this page gives Cera's specifics of a
general rule there; a lesson that would hold for any project goes into the global skill (`ctmgr upload
paseo-orchestrator`), not here. AGENTS.md's hard rules come first, always.

## Planning in Cera: where each stage lives

The lifecycle (concept, spike, decision, the approved pool, packages, waves, built, merged or parked) and its rules
are the global **paseo-wave-work-planning** skill: read it before planning. In Cera every stage is written in
ROADMAP.md, which holds only what is left:
- **Concepts and open questions:** "To decide with the maintainer", asked one at a time.
- **Spikes:** in the feature's own section (as "Proton Meet inside Cera" does): the questions, the branch
  (`spike/<topic>`), the note in `docs/design/`, and "Where ... unmerged work is kept" with the kept branches and
  their commits.
- **Decisions:** dated, in the maintainer's words, in DESIGN.md (how it looks and behaves) or ARCHITECTURE.md (how it
  is built), and in the feature's section of ROADMAP.md while work on it is left.
- **The approved pool:** the feature sections (each "approved" with its date and the maintainer's words), "Found, to
  fix" for defects, and "The next batch" for the maintainer's own finds collected until worth an agent.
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

**The other platform's half is planned at the merge.** A feature built on one platform is approved for both
(maintainer, 2026-12-31). When a package merges that leaves docs/parity.md's other column behind ("Designed", "not
yet"), plan that half in the same ROADMAP edit: onto the nearest package of the other platform, or into the pool for
its next wave. A parity row with nothing behind it on one side is a planning gap.

## Worktrees and their names

Agents work in Paseo's worktrees (`~/.local/share/paseo/worktrees/2ju219xu/claude-*`), never in the main checkout,
which stays on `develop` for merges. A workspace at work is titled `Cera [Model] task` (the agent the same); one
waiting is `Cera [spare] worktree <name>`.

```sh
tools/agents/worktree.sh list                              # titles, branches, build sizes, clean or not
tools/agents/worktree.sh take feat/x "Sonnet" "3D open from outside"   # a spare one, on a new branch, renamed
tools/agents/worktree.sh release <worktree>                # after its merge: detached, build removed, its build Mac checkout dropped, spare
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
- Commit on `develop` in the main checkout only under the merge lock (`flock ~/.local/state/cera-agents/merge.lock git commit ...`),
  so a commit lands between two merges and never under one that is gating (its fast-forward would be refused).
- Editing ROADMAP.md by script after a merge: remove an entry by its own bounds (its first line to the line before
  the next `- **` or `**` at its level), never from one named entry to another named later: entries added between them
  since are cut too (2026-12-30: four new entries were lost that way and restored from history). Dry-run on a copy
  and count what is removed.
- `tools/agents/resolve.py parity|guard|rows FILE|both FILE` resolves the conflicts that recur (the parity sheet,
  appended budget tests, ROADMAP's package rows, lists). Read `git diff` after it; then check that every row a branch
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
  add ..." for what was found and not fixed, and the orchestrator edits ROADMAP after the merge, under the merge lock.
  DESIGN.md, ARCHITECTURE.md, docs/parity.md and docs/shortcuts.md still change with the code;
- the gate (`tools/agents/gate.sh`), and for a live check the VM lock taken as its own command, acting only on TAKEN,
  with `CERA_VM_HOLDER` and the main checkout's lab scripts, released after; lab cleanup is the agent's;
- "never run CPU burners, never hold the gate lock for a loop of your own" (other agents share the machine);
- what to report: built, gate line, the flows' counts, VM check with screenshots, left.

**The wire protocol number is reserved in the brief.** `cera_wire::PROTOCOL` must only differ from every number
used before (the core also holds the build to the app's), not grow in order, so each package that may change the wire
gets its own number in its brief, never "the next free": on 2026-12-31 MH, MC, MG1 and MI each took a number another
had taken, and each cost a rebase and a gate. ROADMAP.md, under the Mac's waves, lists the numbers reserved and the
next free; a package that does not change the wire leaves its number unused.

A Mac package's brief points to `mac-brief.md` beside this page (the Mac's rules, the build Mac, the test VMs, the
report), and adds the package's row, its files and who else is at work.

Decisions from the maintainer reach a running agent as one message when they change its work; nothing else mid-course.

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
- A clean build is about 15 GB and 7 minutes (split debug info and line tables, measured 2026-12-28); a worktree grows
  to 40 to 90 GB over a day of rebuilds. Release a worktree's build once merged; check `df -h /var/home` at each
  heartbeat and clear spare worktrees' builds and `~/scratch` leftovers below 60 GB free. sccache was measured and
  not taken: Proton's SDK and Cera's crates build incrementally, so it saved a minute.
- The locks (`merge.lock`, `gate.lock`, `gate-slot-2.lock`, `gate-slot-3.lock`) and the merge train's logs
  (`merge-WORKTREE.log`) are in `~/.local/state/cera-agents/` (`CERA_AGENTS_STATE` moves the folder, `CERA_GATE_LOCK`
  the gate's lock alone), never in `~/scratch`, which is wiped now and then; the scripts make the folder.
  Background commands that wait on the gate lock need a long limit (`timeout` up to 7200000 ms); the default 30
  minutes killed queued gates. A `merge.sh` started from the orchestrator's Bash tool runs the whole queue, later branches'
  merges too, and can outlive the tool's limit: the limit's SIGTERM then kills a gate midway ("Terminated", 2027-01-01,
  a stack of two). Start it detached (`setsid nohup tools/agents/merge.sh ... > LOG 2>&1 &`) and wait on its log or
  pid in a command of its own.
- **The build Mac at each heartbeat:** `ci/mac.sh audit` from the main checkout; `ci/mac.sh audit --clean` unregisters
  what agents' builds left registered (it deletes no source and never touches the maintainer's own install in
  /Applications, which it lists as theirs). An agent's build outside `mac/dev-app.sh` leaves records: tell it.

## Flaky tests

ROADMAP.md, "Tests unsteady under load", lists tests seen failing only under load (each passing alone). Collect them as gates
meet them and fix them in rounds. A test that fails only under load measures by time, which is a design defect: the
brief asks to fix what it measures (a signal from the code that its work is done, a clock the test drives), never a
longer wait, a quiet period or a looser bound (maintainer, 2026-12-31: the budget tests that settled on 100 to 400 ms
of quiet failed on every loaded day). The same test failing twice on one branch is run alone on that branch before it
is called unsteady: on 2026-12-31 MG1 was queued three times on a "flake" that failed there 3 of 3.

## Starting as a new orchestrator

An orchestrator is replaced now and then (a new session, newer rules). Nothing it needs lives outside the repository
and the project's memory; `~/scratch` and `/tmp` are wiped. On starting:

1. Read AGENTS.md, this page, the `release` skill, and ROADMAP.md: "Where things stand, and what is next", "To decide
   with the maintainer" (the open questions, asked one at a time), "Tests unsteady under load", and the wave tables
   (the next packages; M3, the Mac, is planned in `docs/design/mac-process-model.md` and waits for the maintainer's
   approval before any Mac code).
2. See what runs: Paseo's `list_agents` and `list_workspaces`, `tools/agents/worktree.sh list` (a workspace titled
   `Cera [Model] task` has an agent at work; `[merge]` waits in the train; `[spare]` is free), and `git log` on
   `develop` against `origin/develop` and `main`. An agent you did not start is yours to review and merge when it
   reports; its brief is in its first message (`get_agent_activity`).
3. Read the usage (`paseo usage --refresh --json`: a list of sources, the Claude one's `report.windows` a list of
   `{id, usedPct, resetsAt}`, times UTC) and pace by the project memory's rule (the week must last).
4. Away mode only when the maintainer asks: one Paseo heartbeat (the `away-mode` skill), its own decision log, and a
   heartbeat left by an earlier orchestrator deleted (`list_schedules` or the heartbeat list) so two never wake.
5. Releases: `ci/release.sh builds` lists the builds made; a build is published only on the maintainer's word for that
   release, and stable's notes are `docs/releases/VERSION.md`.

Write the state where the next one finds it: decisions in the docs (ROADMAP for what is open), know-how here or in the
scripts, preferences in the project's memory. A handoff file outside the repository is lost.

## The maintainer

Questions go one at a time with a reasoned recommendation, never as a list to answer. What only a paid account or
mail from outside Proton can show goes on ROADMAP.md's "For the maintainer to check live, with the beta"; lab chores
are the agents' own (the maintainer has no access to the lab accounts or VMs). No links out to Proton's website as a
stand-in for a missing feature.
