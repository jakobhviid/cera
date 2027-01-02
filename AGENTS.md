# AGENTS.md

Instructions for any AI coding agent and for humans. Read this first. `CLAUDE.md` is a symlink to this file, so
there is exactly one copy of the rules. Edit `AGENTS.md`, never the link.

This repository is Cera's: Cera for Proton, one native app for Proton Mail, Calendar and Contacts on Linux (GNOME)
and the Mac, on one core in Rust. It is built the way [Verso](../verso) and [Vox Nubis](../vox-nubis) are, and its
rules come from there; look there first for how something is done (the bridge to Swift, packaging, releases, the
lab).

## Hard rules

- **Never add AI attribution** to commits or pull requests: no `Co-Authored-By` trailer for an assistant, no
  "Generated with" line. AI use is disclosed once, in the README.
- **No em-dashes** in anything written here: docs, code comments, commit messages.
- **Do not commit or push unless the maintainer asks.** Conventional Commit prefixes when you do ("Versioning").
- **Proton's code may be used and ported.** Cera is AGPL-3.0, so Proton's AGPL Rust SDK and GPL web clients are
  compatible. Keep the credit (CREDITS.md, once it exists) and keep Proton's notices where code is taken. The other
  way, Proton may take anything of Cera's under any terms (README.md, "For Proton"); an outside contribution is
  accepted only under that grant.
  Record every port and every SDK crate built on in `third_party/upstream.toml`, with the upstream files it follows,
  so `cera-upstream` can say what a change at Proton touches (`third_party/README.md`); the gate checks the record.
- **Say that we are unofficial.** The non-affiliation notice appears in the README, the About window on every
  platform, and every package description. Proton's logos are never our icon or branding. A service's mark may
  identify that service where Cera links to it (Proton Meet beside a Proton Meet link, say), drawn simply to fit the
  design; it is never Cera's icon or branding (maintainer, 2026-12-31).
- **The shared logic lives in Rust** (PRINCIPLES.md, 6). Anything not specific to one platform goes in `shared/`.
  No GTK, D-Bus, AppKit or other OS-specific code there: platform specifics go in adapters, behind traits.
- **Every account is a key.** No state in the core that assumes one account (ARCHITECTURE.md, "Accounts").
- **Keep a Flatpak possible.** Every design change states its Flatpak impact.
- **Only the lab's Proton accounts, never a person's own.** Two throwaway free accounts exist for Cera (made 2026-12-25,
  2FA by authenticator app on both): `CERA_LAB_A_*` and `CERA_LAB_B_*` in the gitignored `.env.local` (user, display
  name, password, TOTP secret, 2FA backup codes, recovery phrase); their recovery kits are in the gitignored
  `.lab-accounts/`. Neither file is ever committed, quoted in a commit, issue or log, or copied elsewhere. Reuse a kept session rather than signing in
  again each run, since repeated sign-ins bring CAPTCHAs and rate limits. Be gentle with Proton's API (PRINCIPLES.md,
  13). Automated tests run against a fake server, never Proton. An agent cleans up what it made on a lab account
  (a test message, draft, event, calendar, subscription or contact, named so it is plainly a test's), and may delete
  those for good, never anything it did not make (maintainer, 2026-12-28). The lab accounts and VMs are the agents'
  alone: the maintainer neither has nor needs access, so nothing on them is ever left for the maintainer to do.
- **The macOS test VMs are shared** with Vox Nubis and Verso, one agent per VM across all three: take the VM's lock
  on the workstation before touching it, never break another's, and follow the Mac rules (the `mac-test-vm` skill).
  Building on the build Mac needs no lock.
- **Go To and every list on its engine follow DESIGN.md, "What Go To is for, and its rules".** Read them before
  touching Go To, a picker or the search field's suggestions (`goto.rs`, `pickers.rs`, `cera_core::pickers`,
  `cera_core::commands`, and their Mac counterparts), and quote the test in any brief that does. A brief, a design
  line or a review that asks for a checkbox, an Apply button, a modifier on Enter or a hidden key is wrong: raise it
  with the maintainer, never build it (maintainer, 2026-12-26).
- **Never more requests than the person's own use.** A window reads the store only, and a store change never causes
  a fetch: fetching is its own step per account, asking only for what is missing or stale (ARCHITECTURE.md, "Using
  the SDK", and "The request guard"). The store is a cache, not an archive: it may also fetch, a few at a time, what
  the person very likely opens next (the newest unread mail, the weeks around today), and keeps it fresh from the
  event loop (maintainer, 2026-12-27). Each account's mail is indexed for content search by default, and its
  calendars are filled whole: bodies and events fetched once, paced, nearest first, as docs/design/caching.md says
  (maintainer, 2026-12-28). Every path that reads from Proton is counted on the fake Proton, exactly, once the core
  says its work is done (ARCHITECTURE.md, "Counting requests"): a flow joins its window's test in
  `tests/core/requests.rs` with what it asks the first time and again, and a write there too, with its count and what
  each request is, not researched against Proton's web app (maintainer, 2027-01-01; the writes already in
  `tests/core/guard.rs` move to that form when their code next changes). A guard tripping in a test is a bug, never a limit to raise without the
  maintainer. On the
  VM, watch the log's per-minute request count and stop the app at once if it climbs with no reason (on 2026-12-27 a
  loop sent Proton several hundred requests in three minutes before anyone saw it).
- **Guard every trap in Proton's SDK where Cera meets it.** Proton's requests are not Cera's to change; how and when
  Cera makes them is. A call that panics, an error that hides its cause, a stale cache, a wasted request: guard it in
  `cera-core` (a helper, a check, a clearer error, fewer or coalesced calls), test it against the fake server where it
  can be shown, and add it to ARCHITECTURE.md, "Using the SDK". Fix one whenever it is found and the design is better
  for the person (maintainer, 2026-12-25): a client with fewer errors comes first, within PRINCIPLES.md, 13; never
  more requests to Proton than the person's own use would make.

## How the work is run, and writing a summary

The whole design is docs/design/workflow.md (the maintainer, 2027-01-02: "i insist on a single state of truth, this
is edited").
- **ROADMAP.md is the one state,** edited in place by the orchestrator alone: what runs now, what is next in order, the
  open questions for the maintainer, the grants, the pool of approved work, the live checks, the unsteady tests.
  Builders end their report with "ROADMAP: remove/add" lines instead of editing it.
- **The maintainer's decisions are written where the design lives** (DESIGN.md, ARCHITECTURE.md, this file,
  PRINCIPLES.md), dated, in their words, in the same commit as the work. Silence is never an answer; only their words
  settle anything. Every question reaches them reasoned through (what the design says, what the reference app does,
  what Proton supports, the options and their costs, a recommendation), one at a time, and only when it is theirs:
  how Cera works for them, or their taste.
- **A builder gets a goal, the design and room:** it decides the details inside its goal, writes them into the design
  docs as built, and reports with screenshots; the orchestrator reviews the design docs' diff at the merge.
- **The orchestrator is the one long-running instance.** It runs `tools/agents/watch.sh` at each start, on each
  heartbeat and after every summary, and does what it says is due; its rules are its card, printed by
  `tools/agents/watch.sh rules` (`.claude/skills/orchestrate/core.md`), never remembered. A new one names itself first:
  `tools/agents/watch.sh here $PASEO_AGENT_ID`. The project's hooks (`.claude/settings.json`,
  `tools/agents/hook.sh`) hold the real guards for it alone: no hand commit in the main checkout, nothing outward
  without a grant under ROADMAP.md's "Grants", no interrupt, the rules read again after a summary.
- **A new feature discussion** runs when the maintainer says "start a new feature discussion": one agent for that talk
  (`.claude/skills/new-feature-discussion/`), reporting its results to the orchestrator.
- **Whoever writes a summary of the orchestrator's conversation** (when the context is compacted, or a handover note)
  writes state only: what runs, what waits on what, what was about to be done. Never a rule: for rules write "run
  `tools/agents/watch.sh rules`" and nothing else. A summary is never evidence of a decision or a grant: those are in
  the design docs and ROADMAP.md.
- **Waves and packages are named for progress** (the maintainer, 2027-01-01): waves are W1, W2 and on, counting on
  from the waves already run, never from 1; a package's ID is its wave and place, `W12P3`, fixed for its life, with
  "3 of 5" shown beside it in ROADMAP.md, agent titles and status, never inside the ID; a split package takes the
  next number. Packages planned before this keep their names until they merge.
- **Progress is reported in standard tables** (the same decision: "make sure that the orchestrator and you can give me
  standardized tables of progress"): the wave and its packages (ID, "k of m", what it is, state, agent, merged) and the
  open questions, the same columns every time, made by `tools/agents/progress.sh` from ROADMAP.md rather than written
  by hand.
- **The archive:** the retired decision register and the agents' old state files are copied into the git-ignored
  `archive/` (`tools/agents/archive.sh`, `archive/README.md`), for archaeology only; nothing reads them.

## The docs

The docs are load-bearing: a behaviour change ships with its doc change. When code and docs disagree, the code wins
and the doc is the bug. Describe the current state, not the change; the docs are not a log.

| File | Holds |
|---|---|
| [README.md](README.md) | What Cera is, install, AI disclosure |
| [PRINCIPLES.md](PRINCIPLES.md) | The invariants. Changed only after discussing it with the maintainer |
| [ARCHITECTURE.md](ARCHITECTURE.md) | The model and every design decision with its reason |
| [DESIGN.md](DESIGN.md) | How each window looks and behaves on both platforms, made from `docs/design/`; the maintainer's decisions dated |
| [ROADMAP.md](ROADMAP.md) | Only what is left: to build, to check, to decide. Finished work leaves it; `tools/roadmap-open.py` lists its open items, and with `--diff` those a cleanup took out |
| [docs/parity.md](docs/parity.md) | Every user-facing feature on GNOME and the Mac, and why they differ. A change to one updates its row in the same commit |
| [docs/shortcuts.md](docs/shortcuts.md) | Every keyboard shortcut on both platforms, its source and status. A key changes here first |
| `docs/design/` | The design notes each platform's designer wrote, from which DESIGN.md is made, and `drag-and-drop.md`, every drag in, out and between the windows |
| [docs/design/workflow.md](docs/design/workflow.md) | How the work is run: the one state file, decisions in the design docs, builders' room, the guards, a new feature discussion, waves, the archive, and why |
| [third_party/](third_party/README.md) | Proton's SDK as copied, Cera's patches, and `upstream.toml`: what Cera takes from Proton, at which revision |
| `.claude/skills/` | Procedures for agents: `follow-proton` (working through Proton's changes), `lab-desktop-vm`, `lab-kde-vm`, `mac-test-vm`, `orchestrate` (several agents at once: worktrees, the gate and the merge train in `tools/agents/`, the maintainer's questions and grants, and the orchestrator's card `core.md`), `new-feature-discussion` (the agent for the maintainer's own talk about new features), `release`, `release-notes` (the notes a stable release ships with) |

After changing a row, run `python3 tools/parity-count.py --check`; it fails when the summary no longer matches. After
changing a key or docs/shortcuts.md, run `python3 tools/shortcuts-check.py --check`; it fails when a key the doc
lists is not bound, a bound key is not in the doc, or a key is a single letter. The gate runs both.

The procedures are skills in `.claude/skills/`; agents that do not load skills read the `SKILL.md` directly.

The rest of Vox Nubis's docs (SPEC.md, WORKFLOWS.md, SECURITY.md, CREDITS.md) are added
when first needed, on Vox Nubis's pattern. Decisions live in ARCHITECTURE.md; open questions in ROADMAP.md.

## Development environment

The repository is sorted by where the code runs: `shared/` (`cera-core`, `cera-calendar`, `cera-contacts`,
`cera-bridge`), `linux/` (`cera-linux`, the app `cera`), `mac/`, `tools/` (`cera-dev`), and `third_party/proton-sdk/`
(Proton's SDK, vendored and patched: `third_party/README.md` lists the revision and the patches; change it only through them).

Build in the Fedora 44 toolbox `cera` (`toolbox create -r 44 cera`), with `rust`, `cargo`, `clippy`, `gcc`,
`gcc-c++`, `cmake`, `make`, `perl`, `sqlite-devel`, `libvpx-devel` and `dbus-daemon` (the gate's GTK tests run on a session bus of their own, `dbus-run-session`) (the SDK's SQLite is built as SQLCipher, on an OpenSSL built
from source with perl and make and linked in: ARCHITECTURE.md, "Linux"), and for the window `gtk4-devel`, `libadwaita-devel`, `webkitgtk6.0-devel`, `gstreamer1-devel` and `gstreamer1-plugins-base-devel` (Meet's microphone, speakers and camera, and the attachment preview's video and sound), `poppler-glib-devel` (the attachment preview's PDF), `webrtc-audio-processing-devel` and `clang-devel` (Meet's echo canceller and its bindings), and for the tarball, which builds the echo canceller and libvpx in, `meson`, `ninja-build` and `nasm`. The window runs
on Erebus's GNOME VMs (`lab/gnome-vm/`, the `lab-desktop-vm` skill), since this machine has no desktop or Secret
Service. A global cargo linker the toolbox lacks is overridden with
the environment, as in Vox Nubis:

```sh
toolbox run -c cera bash -c 'export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc \
  CC_x86_64_unknown_linux_gnu=cc CXX_x86_64_unknown_linux_gnu=c++ AR_x86_64_unknown_linux_gnu=ar; cargo test --workspace'
```

Keep `CARGO_TARGET_DIR` on disk (the default `target/`), never in `/tmp`: a debug build of the SDK fills a tmpfs.

**There is no CI service.** Everything runs locally: the gate before each push, the contract checks against the lab
accounts, and releases, built on the maintainer's machines and uploaded to GitHub releases with `gh`.

## Versioning

**A release is a build published to a channel; nothing is built for a channel** (Vox Nubis's pattern, ROADMAP.md,
"Releases", approved for Cera). A **build** is made once, on the maintainer's machine, from a clean worktree of a
commit: `ci/release.sh build`, with a manifest of the commit, the version, the build number and every file's sha256.
**Publishing** puts one build's files, byte for byte, on beta (`ci/release.sh publish BUILD beta`) and later, usually
the same build, on stable (`publish BUILD stable`), so stable is exactly what beta tested. The procedure is the
`release` skill.

**A build has a version and a build number, nothing else:** "0.1.0 (build 202612261800)" in About, `cera --version`
and the files' names (`cera-0.1.0-202612261800-x86_64.tar.gz`); no channel, no "beta.N" anywhere. The build number is
the build's UTC time to the minute. A beta's tag is `v0.1.0-build.202612261800` (a pre-release), stable's `v0.1.0` on
the same commit; the casks carry `version "0.1.0,202612261800"`. The code reads them from `CERA_VERSION` and
`CERA_BUILD` (`cera_core::product`); a build of one's own says 0.0.0 with no build number, and Cargo.toml stays at
0.0.0.

`ci/version.sh` numbers a tree from the tags: the last stable tag with one bump, by the largest kind among the commit
subjects since it (a breaking `type!:` the major, the minor while the major is 0; a `feat:` the minor; anything else
the patch). A beta tag since that release is the least it gives. The first release, 0.1.0, had no tag to count from
(`build --version 0.1.0`). Subjects are Conventional Commits from 0.1.0 on (`feat(linux): ...`, `fix: ...`), since a
beta's notes are made from them; earlier subjects ("Mail: triage (step 3)") are not.

## The green gate

```sh
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace -- -D warnings
cargo test --workspace
```

`tools/agents/gate.sh` runs the three in the toolbox, under the machine's one gate lock, with the app's GTK tests under
a broadway display; `tools/agents/merge.sh` rebases, gates and fast-forwards `develop` (the `orchestrate` skill).

The second clippy builds without the tests: the SDK's test features (`test-utils`) join the build only with them, so
code that leans on one (`ApiConfig::default`) passes the first and breaks the real build. Proton Meet's core
(`third_party/proton-meet/`, cera-meet's feature `meet`) and Meet's call engine with video (`shared/cera-call`,
webrtc-rs, libopus and the system's libvpx, its features `engine` and `video`) are in all three: the app `cera` turns
them on by default for GNOME's Meet window, and a workspace run builds one set of features. The toolbox needs
`libvpx-devel`, `gstreamer1-devel`, `gstreamer1-plugins-base-devel`, `webrtc-audio-processing-devel` and `clang-devel` for them.

**Warnings are fixed, on every platform** (the maintainer, 2027-01-01, D-0073): "warnings are clear indicators of being
lazy or that something is wrong that should be fixed, so there must be good and strong reasons to not fix a warning."
Linux's gate refuses them (`-D warnings`); the Mac's build does not treat them as errors ("not strictly, no"), so a
package fixes every Swift warning it brings or meets, and one left says its reason where it is left.

## Picking up the work

Start with ROADMAP.md, "Where things stand, and what is next": what is built, and the next steps in order. Then:
- **Run the app on KDE Plasma** on `ind-cera-kde-1` with the `lab-kde-vm` skill (`lab/kde-vm/`, the same lock as the
  GNOME VMs, taken by name: `lab/gnome-vm/lock.sh take NAME ind-cera-kde-1`).
- **Run the app** on Erebus's GNOME VM with the `lab-desktop-vm` skill (`lab/gnome-vm/`: `deploy.sh`, then
  `run-in-session.sh -d /opt/cera/cera`, `shot.sh`, `input.sh`). Build first (`cargo build -p cera`): the gate's
  clippy and tests leave no binary. There are several VMs, one agent on each: take a lock first (`lock.sh take NAME`),
  and release it when done, leaving the VM running; a timer stops a VM free for 2 hours.
- **Drive the core with no window** with `cera-dev` (`./target/debug/cera-dev`, `--help`), on the lab accounts' kept
  sessions ("Jane Doe", "John Smith"). Never `sign-out` them. Their addresses are masked only in what is
  published, the public repository (docs, code, tests, commits) and the website; reports, chats, review notes and
  screenshots, gitignored folders and the archive are not masked: "Stop masking when it does not go into
  the public repo (it goes to a girignored folder) or the website" (maintainer, 2027-01-02, D-0128; D-0074 for review
  screenshots). Secrets are never quoted anywhere, as the hard rules say.
- **Release** with the `release` skill (`ci/release.sh build`, then `publish BUILD beta`).
- **Design** is DESIGN.md, made from `docs/design/`; a behaviour the maintainer settles is written there with its date.
- Screenshots for the maintainer go to `~/developer/Private/Default/review/cera/`, linked relatively
  (`review/cera/NAME.png`).

## Reference material

- **Proton's code, cloned for reading** in `../proton-ref/`: `clients` (the SDK's mirror, sparse), `WebClients` (the
  web apps, the reference for Calendar, contact editing and the desktop fork), `go-proton-api` and `proton-bridge`.
- **Vox Nubis and Verso** (`../vox-nubis`, `../verso`): the bridge to Swift, packaging, releases, the lab.

## Branches

`develop` is where work goes; `main` holds what is released and only moves forward to develop's commits.
