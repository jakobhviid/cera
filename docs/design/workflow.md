# How Cera's work is run

How the maintainer, the orchestrator and the builders work together on Cera: where the state is, where decisions are
written, what a builder decides, and which guards are scripts. Written 2027-01-02 on the maintainer's word ("i agree,
this is a better design. [...] implement it as soon as possible so we can get out of this disaster"), in place of the
decision register and the second long-running instance beside the orchestrator, which it retires. Flatpak impact: none; nothing in the app changes.

## Why

From 2027-01-01 to 02 every question and answer was a record file in a register, checked by scripts, with a second
long-running instance keeping it. It kept decisions from being lost, and it cost more than it saved: about 180 record
files in two days, 103 questions to the maintainer in two days (47 of them a builder's details, 38 of which stood as
built), and checks that refused wording. The maintainer (2027-01-02): "i think the real state gets lost in all those
files we create with decision. [...] in other repos, i insist on a single state of truth, this is edited, as you cannot
read through 200 files to figure out what is relevant. [...] what is the right thing to do for getting agility, less
build time, more reason and freedom for the agents to do GOOD design work instead of these things where they are
constantly restricted."

## The short of it

1. **One state file, edited in place: ROADMAP.md.** What is running now, what is next in order, the open questions
   for the maintainer, the grants, the live checks only the maintainer can make, the unsteady tests, and the pool of
   approved work by area. Nothing is appended as a log; history is git.
2. **Decisions live in the design docs.** DESIGN.md (how it looks and behaves), ARCHITECTURE.md (how it is built),
   AGENTS.md and PRINCIPLES.md (rules). A decision of the maintainer's is written there, dated, in their words, in the
   same commit as the work it shapes. There is no file per decision.
3. **Builders get a goal, the design and room.** They decide the details inside their goal and write them into the
   design docs as built. The maintainer sees the result at the merge and is asked only what changes how Cera works for
   them, or is their taste.
4. **Only the real guards are scripts.** Proton's and the lab's limits, nothing outward without the maintainer's word,
   no Fable without their yes, the gate, no hand commit in the main checkout, and the rules read again after a
   summary. Nothing refuses wording.
5. **Waves are batches over one warm build,** on files that do not overlap, merged together; one connected design area
   goes to one lead agent, in order.

## 1. ROADMAP.md, the one state file

Sections, in this order, each edited in place:

| Section | Holds | Who edits |
|---|---|---|
| Now | What runs (the packages building, the release in flight), one line each | The orchestrator |
| Next, in order | The next packages or areas, numbered | The orchestrator |
| Open questions for the maintainer | One line each: the question, where its reasoning is, the recommendation. Removed when answered, the answer written where the design lives | The orchestrator |
| Grants | One line per outward act the maintainer has allowed once, removed when spent | The orchestrator |
| Waves | The wave tables (ID, "k of m", package, items, files, after, size, model); a wave leaves once merged whole | The orchestrator |
| The pool, by area | Approved work not yet in a package, and what built work left, each line saying what to build and why, in words | The orchestrator |
| Live checks | What only the maintainer's paid account or outside mail can show | The orchestrator |
| Unsteady tests | Tests seen failing only under load | The orchestrator |

A line says what to build and why, in words a new agent understands without opening anything else. No record IDs, no
"approved" citations: the maintainer's words that matter are quoted where the design lives, and a line in the pool is
approved by being there. `tools/roadmap-open.py --diff BEFORE AFTER` shows what an edit took out, so a cleanup can show
nothing open was lost.

**One writer.** The orchestrator edits ROADMAP.md, in its own worktree (`tools/agents/worktree.sh roadmap`), each
edit committed at once and landed by `merge.sh`. Builders end their report with "ROADMAP: remove ..." and "ROADMAP:
add ..." lines, applied word for word. One file, one writer ended the merge conflicts of 2026-12-29.

## 2. Decisions in the design docs

When the maintainer settles something, the orchestrator writes it where the design lives, dated, with their words
where the words carry the reason: `**Week numbers on the left** (the maintainer, 2027-01-02: "...")`. The commit that
writes it is the work's, or a docs commit of the orchestrator's; its subject names the maintainer and the date. The
open question's line leaves ROADMAP.md in the same edit, and the work it releases enters the pool or a wave.

A builder writes its own details into the same docs as it builds them ("the 40 MB refusal is one line", "Space opens
Quick Look"). They are the design from then on, until the maintainer changes them.

## 3. The maintainer

- **Asked only what is theirs:** what changes how Cera works for them, and their taste. A builder's detail inside its
  goal is not asked; it is written in the design docs and seen at the merge.
- **One question at a time,** reasoned through first: what the design already says, what the reference app does (Proton's
  web app, Apple's or GNOME's where the design follows them), what Proton supports, the options with their costs, and a
  recommendation with its reasons. A recommendation changes only with a new fact, named.
- **Never acted on silence,** "consider it" or a question back. "Consider it" asks for thinking and a report. Only
  their words settle anything, and those words are written where the design lives.
- **A review, not a stream.** The details builders decided that the maintainer may want to see are gathered into one
  review in ROADMAP.md's open questions ("Review: W31's details, with screenshots"), shown when the wave merges, not
  one question each.
- **A new feature discussion** when they ask for one (section 6).

## 4. Builders

A brief holds the goal, the design to follow, the files, who else is at work, and the real guards (the `orchestrate`
skill, "Briefs that work here"). Within its goal the builder decides: names, layout details the design leaves open, the
order of steps, the tests. It writes what it decided into DESIGN.md, ARCHITECTURE.md, docs/parity.md and
docs/shortcuts.md with the code, reports with screenshots, and ends with its ROADMAP lines. A question only the
maintainer can answer goes in the report as one line, with what it built meanwhile (what every answer needs). It asks
nobody and waits for nothing.

The orchestrator reviews the branch and the design docs' diff at the merge: that the design text says what was built,
that no rule was broken, and whether anything in it is the maintainer's to see (then one line in the review).

## 5. The guards

What a script can decide, a script decides, at the place the act passes through. Everything else is judgment, written
in the orchestrator's card (`.claude/skills/orchestrate/core.md`).

| Guard | Held by |
|---|---|
| Proton's and the lab's limits: never more requests than the person's own use; every flow counted | AGENTS.md, the request tests in `tests/core/requests.rs`, the gate |
| Nothing outward without the maintainer's word: a publish, a tag, `main`, a GitHub release | A line under ROADMAP.md's "Grants", read by `tools/agents/grants.sh`; `ci/release.sh publish` and the hook refuse without one, and spend it when done |
| No Fable without the maintainer's yes for that one instance | A `start-fable` grant, spent by the hook once the agent starts |
| The gate green before `develop` moves | `tools/agents/merge.sh` (the `orchestrate` skill) |
| No hand commit or push in the main checkout, outside the merge lock | The hook |
| The branch `decisions` never pushed (it holds the maintainer's words; the repository is public) | The hook |
| A running agent never interrupted, its model or effort never changed | The hook |
| An agent started with a title, a model, an effort and a worktree | The hook |
| After a summary, the card and the skills read again, whole, before any act (the maintainer, 2027-01-02: "after a compact, it MUST re-read it's associated skills") | `tools/agents/watch.sh` and the hook |

**A grant** is one line under ROADMAP.md's "Grants": the act in backticks, then what it covers and the maintainer's
words with the date:

```markdown
- `publish-beta`: one beta build of develop with Linux's library fix in it (the maintainer, 2027-01-02: "a fixed beta can be released. approved.")
```

The acts are `publish-beta`, `publish-stable`, `tag`, `move-main` and `start-fable`. `tools/agents/grants.sh check
ACT` finds an unspent one (in the main checkout's ROADMAP.md); `grants.sh spend ACT WHAT` writes it spent at once
(`~/.local/state/cera-agents/grants-spent.log`, by the line's text), so it is never used twice even before the
orchestrator takes the line out of ROADMAP.md. A person at their own shell needs none.

**The hooks** (`.claude/settings.json`, `tools/agents/hook.sh` and `hook.py`) act for the orchestrator only: the agent
named in `~/.local/state/cera-agents/orchestrator`, written by `tools/agents/watch.sh here $PASEO_AGENT_ID`. Builders
and a new feature discussion pass untouched. A refusal prints the rule and its reason; a fault in the hook lets the
act through and is logged (`hook.log`).

**The rules after a summary.** `watch.sh` knows which rule files the orchestrator has had printed, by their hash and
the number of summaries since (from the session's transcript, and a count the `SessionStart` hook keeps). After a
summary every rule file is due again, and the hook refuses any act that is not reading until `watch.sh rules next`
has printed each whole; a file that changed on disk is due again too. Never by age. A summary written of the
orchestrator's conversation holds state only: what runs, what waits on what, what was about to be done; for rules it
says "run `tools/agents/watch.sh rules`".

## 6. A new feature discussion

When the maintainer says "start a new feature discussion", the orchestrator starts one agent for that talk:
`create_agent`, titled `Cera [Opus] new feature discussion`, `detached: true`, in a worktree of its own, Opus at high
effort, the prompt "Read `.claude/skills/new-feature-discussion/SKILL.md` and start as it says." It reasons with the
maintainer about new features, or whether something works as intended, with the same care as any question: the design,
the reference app, Proton, the options and costs, a recommendation. It changes no code and starts no agent. When they
are done it reports to the orchestrator (queued): what was settled, in the maintainer's words, and what it proposes
for the pool. The orchestrator writes the decisions into the design docs and the work into ROADMAP.md, and archives
it.

## 7. Waves

A wave is a batch of packages whose files do not overlap, built at once, each in a light worktree over the one warm
build, and merged together as one stack (the build service and merge by wave are the build workflow's, W36P1). A
connected design area (the Mac's windows, Go To) goes to one lead agent that works through it in order, so the design
stays connected. No two workers share one worktree. Waves are named W1, W2 and on, counting on; a package's ID is
`W12P3`, with "3 of 5" beside it (the maintainer, 2027-01-01: "make sure that the orchestrator and you can give me
standardized tables of progress"); `tools/agents/progress.sh` prints the tables.

## 8. The archive

The register's records and the agents' state files of the earlier workflow are copied into `archive/` at the
repository's root, which git ignores, under a dated folder, with `archive/README.md` saying what is where
(`tools/agents/archive.sh` makes a copy; it never moves what a running script still uses). The branch `decisions`
stays in git, unmerged and unpushed, as history. Nothing in the workflow reads either; they are there for archaeology
(the maintainer: "make a git igored archive folder for all the files about decisions etc. that might end up being
lost, so we dont loose it and can do some archeology from time to time").

## 9. What is built, and where

- `ROADMAP.md`: the state.
- `.claude/skills/orchestrate/core.md`: the orchestrator's card; `SKILL.md` beside it: procedure.
- `.claude/skills/new-feature-discussion/SKILL.md`: the discussion agent's page.
- `tools/agents/watch.sh`: the facts (the main checkout, the train, the disk, Paseo, ROADMAP.md's open questions and
  grants) and the rule files due; `here` names the orchestrator.
- `tools/agents/grants.sh`: the grants, checked and spent.
- `tools/agents/hook.sh`, `hook.py`: the guards of section 5.
- `tools/agents/archive.sh`: the archive's copy.
- `tools/agents/progress.sh`: the progress tables.
- `tools/agents/test.sh`: all of the above against a scratch repository.
