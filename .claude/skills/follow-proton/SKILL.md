---
name: follow-proton
description: Use when Proton has published something Cera takes from, or the maintainer asks to "check Proton for updates", "update the SDK", "follow WebClients", "Proton released calendar/mail X.Y", or when a report from cera-upstream needs working through. Covers making the checklist with `cera-upstream todo`, working each kind of item (a broken or affected patch, a ported part whose upstream changed, an SDK crate Cera builds on, something Cera matches, changes elsewhere in the copy, moved crates), what Cera keeps different from Proton on purpose, what needs the maintainer, how to close an update, and the traps met so far. third_party/README.md, "Following Proton's changes", has the commands; this is the procedure.
---

# Following Proton's changes

Cera takes from Proton in these ways, all recorded in `third_party/upstream.toml` with the revision taken:
- **`sdk`:** Proton's Rust Mail SDK, copied into `third_party/proton-sdk` with Cera's patches (`third_party/patches`).
- **`webclients`:** Proton's web apps, whose code Cera ports into Rust (recurrence, the calendar's layout, alarms,
  sign-in) or matches (the composer's markup, the fork payload).

- **Meet** (`meet` and its git dependencies, vendored in `third_party/proton-meet`; the web client's Meet parts, a
  use of `webclients`): "Following Meet" below.

Each `[[uses]]` entry says which part of Cera uses which upstream files, and how: `built on`, `ported`, `follows`,
`runs`. `cera-upstream` turns two revisions into a checklist; you work it. Run everything from Cera's root, in the
`cera` toolbox with AGENTS.md's environment.

## 1. Make the checklist

```sh
cargo run -q -p cera-upstream -- report webclients            # what changed since Cera's revision, to the newest
cargo run -q -p cera-upstream -- todo webclients --to <revision> > target/upstream/todo-webclients.md
```

`--to` takes a commit or a tag. WebClients tags its releases (`proton-calendar@5.0.149.0`, `proton-mail@...`); the
SDK's mirror has `main` (a snapshot) and release tags (`mail-uniffi-v0.167.4`), each its own snapshot. Pick the
revision with the maintainer if it is not given: ROADMAP.md, "Priority", says which the SDK follows once decided.

The checklist is complete by construction: every patch that broke or sits on changed files, every use whose upstream
changed, the dependencies, and the closing steps, numbered. Put its items in your task list as they are, one task an
item, and go in order. Do not drop an item because it looks harmless; close it with a one-line verdict instead.

If item 1 says **stop and ask**, the new revision is older than Cera's: ask the maintainer before anything else.

## 2. Work each item

Start every item by reading the change: `cargo run -q -p cera-upstream -- diff <source> <cera path> --to <revision>`
for a use, `git -C <clone> diff <from> <to> -- <file>` for a single file. Then read the part of Cera it concerns,
including its module comment, which says what it follows and where it differs on purpose.

How the checklist names a file:
- `M path`: changed in place. `A path`: new.
- `R old → new`: Proton moved it (often between packages: WebClients moved most of `packages/shared/lib/calendar`
  to `packages/calendar` in late 2026). The diff follows the move and shows only what changed in it; `bump` rewrites
  the record's path. Below 90% alike the likeness is printed: read a low one whole, as Proton merged other code in.
- `D path`: gone, and no file of the same name came. Not a reason to drop Cera's side: find where its code went
  among the files added (the clones are shallow, so `git log` cannot say), and point the record there.
- `imported, not recorded`: a helper the ported files import (relative or `@proton/<package>/…`, not `import
  type`), which no use records. `diff ... --imports` shows them. Proton rewrites these too (`date-fns-utc` in late
  2026); judge them like the port itself, and add one to the use's paths when Cera's side depends on what it does.

Every item ends in one of three verdicts, written in the task: **changed** (what and why, with the test that shows
it), **no change needed** (why: a refactor, a part Cera does not use, already handled), or **left** (why, and it goes
into ROADMAP.md at the end).

### A patch that does not apply (`Refresh ...`)

1. Read Proton's change to the files the patch touches, and the patch's row in `third_party/README.md`.
2. Ask first whether Proton now does what the patch did (0003's associated data, 0005's several EXDATEs). If so, the
   patch goes: delete it, its row, and say so in the commit; keep or move its tests if Cera relies on them.
3. Otherwise redo it on the new code in the copy, then `git diff --text --relative=third_party/proton-sdk --
   third_party/proton-sdk/<files>` into the patch file (`--text`, since `.gitattributes` keeps the copies out of
   plain diffs). Check it applies to a fresh export in order (`cera-upstream
   report sdk --to <revision>` shows every patch as applying once they all do).
4. Run the touched crates' tests inside the copy (third_party/README.md, "Updating the SDK", step 4).

### A patch that applies but whose files changed (`Check ...`)

Read the change around the patch. A patch can apply and still be wrong: the code it changes may now be bypassed, or
the behaviour it adds may now exist upstream. Verdict as above.

### A ported part (`ported`)

The port's tests are Proton's tests. When Proton's tests changed, port those changes to Cera's tests first and run
them: what fails is exactly the behaviour that moved. Then bring the Rust along until they pass. When only code
changed, decide whether behaviour changed (a different result for some input) or only the code's shape; port a
behaviour change with a test that shows it.

Keep where Cera differs on purpose; the module comments say where:
- `recurrence.rs`: EXDATE and RECURRENCE-ID match by moment, not wall time; floating times are read in the person's
  zone; DTSTART always counts as the first occurrence.
- `composer.rs`: the model holds only what Cera writes; everything else is kept as a block, never rewritten.
- `alarms.rs`: reminders' times come from Proton's server; Cera only works back to the occurrence's start.
If Proton's change touches one of these, say so in the verdict and ask the maintainer whether Cera should follow.

### An SDK crate Cera builds on (`built on`)

Cera calls the SDK from `shared/cera-core` (only it calls the SDK; ARCHITECTURE.md) and `shared/cera-calendar`
(`mail-ical`). The whole diff of a crate Cera builds on is too large to read (20,000 lines for two weeks of
`cera-core`'s crates), so go in this order:
1. `diff ... --named`: the changed files defining what Cera's code names from the crates (`MailContext`,
   `LoginFlow`, `EventPollConfigService`, ...). A few hundred lines; read all of it.
2. Build Cera on the new copy. A changed signature shows here.
3. The file list (`report --all`), by name, for what Cera's flows go through without naming it: sign-in and the
   session, the event loop, drafts and sending, the database migrations. Read those files' diffs.
A changed default or behaviour does not show at build time, so read for those (intervals, cache sizes, what a
function now does on error) and add a test where Cera's assumption was silent. New network calls and telemetry in the
SDK need the maintainer (ROADMAP.md, "To decide"). `BUILD.bazel` and `.bzl` files are Proton's other build system;
Cargo does not read them, and the checklist only counts them.

### Something Cera matches (`follows`)

A format, markup or constant Cera produces or reads to look like Proton (the composer's `<div>`s and classes, the
quote and signature classes, the fork payload's versions). Check Cera's side still matches; change it with its test.

### Elsewhere in the copy

Changes in SDK crates no use names, built as dependencies. Skim the list by folder (`report sdk --to <rev> --all`);
open what touches what Cera's crates call, the database migrations, or the network. If Cera turns out to rely on a
crate, add a `[[uses]]` entry for it.

### Dependencies

Copy the new SDK `Cargo.lock` over Cera's root `Cargo.lock`, then build. A crate Cera's own `Cargo.toml` names that
moved is listed apart: pinned ones must follow the SDK (`kuchikiki` and `html5ever` match `mail-html-transformer`),
and run the tests of what uses them.

### Meet's sources

Meet is followed with the same commands; what differs:
- **Where each comes from.** Meet's core is `ProtonMeet/mobile-app` (`meet`; `rust/crates/meet-*`), a public mirror that
  moves rarely, with its git dependencies (`meet-client`, `meet-common`, `meet-type`, `esdicawt`, `mls-rs`, `mimi-rs`,
  `mls-spec`, `ciborium`, `coset`), each a source of its own in `third_party/proton-meet/`. Meet's web client is
  `applications/meet/`, `applications/meet-desktop/` and `packages/meet/` in WebClients, followed through the
  `webclients` source: its Cera users (`cera-call` frames and room, `cera_core::meeting`, `cera-meet`'s meeting,
  `meet-try`'s web check, Calendar's Meet link) are uses of it.
- **Clones for reading** are in `../proton-ref/` (`meet-mobile-app`, `meet-deps/<name>`, `WebClients`); a worktree outside
  the repository's folder has no `../proton-ref`, so link it from outside the repository (`ln -s
  ~/developer/Private/proton-ref <worktree's parent>/proton-ref`). To read a newer revision, `report`/`todo`/`diff` fetch
  it by themselves; by hand, `git -C <clone> fetch --depth=1 origin HEAD` (or the commit) and read with `git -C <clone>
  diff <from> <to> -- <path>`. Fetching public source repositories is fine; nothing here signs in or asks Proton.
- **A dependency goes where the mobile app's lock pins it** (`pinned_by` in `upstream.toml`), so `report <dependency>`
  with no `--to` is empty until the mirror moves, and that is the answer: do not follow a dependency's branch head.
  After the mirror moves, read `report meet`, then each dependency the new lock moved.
- **The web client runs a newer core** than the mirror (1.4.3 against 1.3.11 on 2026-12-31). A change in
  `applications/meet/src/app/wasm/`, the `proton-meet-core` version in its `package.json`, or in what it sends or reads
  on the wire is the signal that Proton's servers may soon refuse what Cera's copy sends: read it first.
- **What Cera keeps different on purpose:** `cera-call`'s room opens one WebSocket and never rejoins by itself (the web
  client's `rejoinAttempts`, `retryJoinStep` and connection health check are not ported; AGENTS.md, "Never more
  requests than the person's own use"); Cera sends one video layer, no simulcast, no audio DTX, no screen-share
  layers (ROADMAP.md, "Later for native Meet"); the client identity is Cera's (`linux-mail-cera@<version>`), never a
  Meet app's; the meeting's session is a fork ended with `DELETE core/v4/auth?Child=1`. A change that touches one of
  these goes in the verdict, and to the maintainer if Cera would follow it.
- **A change to `third_party/proton-meet/`** (a new revision vendored, a patch redone), `cera-call` or
  `cera_core::meeting` is planned around whoever builds the Meet window at that time: write it as **left**, with the
  verdict and what it needs.

## 3. Close

The closing items are in the checklist: `bump`, `check --clones`, the gate, the copy's tests, a beta first for the SDK
(its migrations cannot be undone). Then:
- Every item not finished goes into ROADMAP.md with why (AGENTS.md; the maintainer reads the roadmap, not the chat).
- Commit on a branch, one commit for the update or one per item where they are large; the report's summary in the
  message. Do not push unless the maintainer asks; signed commits (if the agent has no key, ask the maintainer to run
  `just auth`, never `--no-gpg-sign`).
- Tell the maintainer, in a few lines: the revisions, what changed in Cera, what was left and why, and anything to
  decide.

## Needs the maintainer

- Which revision to follow, and any comparison that goes backwards.
- Proton changing something Cera differs from on purpose (above).
- New network calls, telemetry or reports to Proton in the SDK; a change to the client identity or sign-in.
- Dropping a patch whose behaviour Cera depends on, or carrying a new one.
- Anything that would make Cera store more, or less safely, than it does (PRINCIPLES.md, 5).

## Traps

- A move is a deletion plus an addition unless something pairs them. `cera-upstream` pairs a gone file with an added
  one of the same name (or `x/index.ts` with `x.ts`) at 20% alike or more; a file moved under a new name stays `D`.
- A ported file's behaviour can change without the file changing, through a helper it imports. The checklist lists
  changed imports one step deep; helpers reached through an `index.ts` that only re-exports, and anything deeper,
  are not followed.
- The clones in `../proton-ref/` are shallow and partial; `cera-upstream` fetches a revision it lacks. Plain `git log`
  across revisions there shows little: compare trees, as the tool does.
- The mirror's `main` and its release tags are separate snapshots; a newer tag number is not always a newer date. The
  report prints both dates.
- Clippy inside the copy fails on Proton's own code with a newer toolchain than Proton's: check the patched files
  with `cargo clippy -p <crate> --all-targets -- --cap-lints warn` and read only what concerns them.
- `git apply` inside Cera's tree reads paths from Cera's root; export to a folder that is its own repository (the
  tool does: `target/upstream/<source>`).
- `cargo test` inside the copy with `INSTA_UPDATE=always` also rewrites each snapshot's `source:` line; put those back
  so a patch carries only its real change.
- Run the SDK's own tests with `CARGO_TARGET_DIR=target/sdk` from Cera's root, never in `/tmp` (a debug build of the
  SDK fills a tmpfs).
- A dependency of Meet's core is followed by the mobile app's lock, not its branch head: the dependency's own newest can
  be newer or older than what Proton ships (`ciborium`'s and `coset`'s branch heads are older than the pinned commits,
  so a report on them with an explicit older `--to` says it compares backwards).
- The gate's `cera-upstream` test fails when a file cites WebClients without a use recorded: record new ports in
  `third_party/upstream.toml` as you make them.
