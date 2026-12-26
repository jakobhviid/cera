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
- **Do not commit or push unless the maintainer asks.** Conventional Commit prefixes when you do.
- **Proton's code may be used and ported.** Cera is AGPL-3.0, so Proton's AGPL Rust SDK and GPL web clients are
  compatible. Keep the credit (CREDITS.md, once it exists) and keep Proton's notices where code is taken. The other
  way, Proton may take anything of Cera's under any terms (README.md, "For Proton"); an outside contribution is
  accepted only under that grant.
  Record every port and every SDK crate built on in `third_party/upstream.toml`, with the upstream files it follows,
  so `cera-upstream` can say what a change at Proton touches (`third_party/README.md`); the gate checks the record.
- **Say that we are unofficial.** The non-affiliation notice appears in the README, the About window on every
  platform, and every package description. Proton's logos are never our icon or branding.
- **The shared logic lives in Rust** (PRINCIPLES.md, 6). Anything not specific to one platform goes in `shared/`.
  No GTK, D-Bus, AppKit or other OS-specific code there: platform specifics go in adapters, behind traits.
- **Every account is a key.** No state in the core that assumes one account (ARCHITECTURE.md, "Accounts").
- **Keep a Flatpak possible.** Every design change states its Flatpak impact.
- **Only the lab's Proton accounts, never a person's own.** Two throwaway free accounts exist for Cera (made 2026-12-25,
  2FA by authenticator app on both): `CERA_LAB_A_*` and `CERA_LAB_B_*` in the gitignored `.env.local` (user, display
  name, password, TOTP secret, 2FA backup codes, recovery phrase); their recovery kits are in the gitignored
  `.lab-accounts/`. Neither file is ever committed, quoted in a commit, issue or log, or copied elsewhere. Reuse a kept session rather than signing in
  again each run, since repeated sign-ins bring CAPTCHAs and rate limits. Be gentle with Proton's API (PRINCIPLES.md,
  13). Automated tests run against a fake server, never Proton.
- **The macOS test VMs are shared** with Vox Nubis and Verso, one agent per VM across all three: take the VM's lock
  on the workstation before touching it, never break another's, and follow the Mac rules (the `mac-test-vm` skill).
  Building on the build Mac needs no lock.
- **Guard every trap in Proton's SDK where Cera meets it.** Proton's requests are not Cera's to change; how and when
  Cera makes them is. A call that panics, an error that hides its cause, a stale cache, a wasted request: guard it in
  `cera-core` (a helper, a check, a clearer error, fewer or coalesced calls), test it against the fake server where it
  can be shown, and add it to ARCHITECTURE.md, "Using the SDK". Fix one whenever it is found and the design is better
  for the person (maintainer, 2026-12-25): a client with fewer errors comes first, within PRINCIPLES.md, 13; never
  more requests to Proton than the person's own use would make.

## The docs

The docs are load-bearing: a behaviour change ships with its doc change. When code and docs disagree, the code wins
and the doc is the bug. Describe the current state, not the change; the docs are not a log.

| File | Holds |
|---|---|
| [README.md](README.md) | What Cera is, install, AI disclosure |
| [PRINCIPLES.md](PRINCIPLES.md) | The invariants. Changed only after discussing it with the maintainer |
| [ARCHITECTURE.md](ARCHITECTURE.md) | The model and every design decision with its reason |
| [ROADMAP.md](ROADMAP.md) | Only what is left: to build, to check, to decide. Finished work leaves it |
| [docs/parity.md](docs/parity.md) | Every user-facing feature on GNOME and the Mac, and why they differ. A change to one updates its row in the same commit |
| [docs/shortcuts.md](docs/shortcuts.md) | Every keyboard shortcut on both platforms, its source and status. A key changes here first |
| `docs/design/` | The design notes each platform's designer wrote, from which DESIGN.md is made, and `drag-and-drop.md`, every drag in, out and between the windows |
| [third_party/](third_party/README.md) | Proton's SDK as copied, Cera's patches, and `upstream.toml`: what Cera takes from Proton, at which revision |
| `.claude/skills/` | Procedures for agents: `follow-proton` (working through Proton's changes), `lab-desktop-vm`, `mac-test-vm` |

The procedures are skills in `.claude/skills/`; agents that do not load skills read the `SKILL.md` directly.

The rest of Vox Nubis's docs (SPEC.md, DESIGN.md, WORKFLOWS.md, SECURITY.md, CREDITS.md) are added
when first needed, on Vox Nubis's pattern. Decisions live in ARCHITECTURE.md; open questions in ROADMAP.md.

## Development environment

The repository is sorted by where the code runs: `shared/` (`cera-core`, `cera-calendar`, `cera-contacts`,
`cera-bridge`), `linux/` (`cera-linux`, the app `cera`), `mac/`, `tools/` (`cera-dev`), and `third_party/proton-sdk/`
(Proton's SDK, vendored and patched: `third_party/README.md` lists the revision and the patches; change it only through them).

Build in the Fedora 44 toolbox `cera` (`toolbox create -r 44 cera`), with `rust`, `cargo`, `clippy`, `gcc`,
`gcc-c++`, `cmake`, `perl`, `sqlite-devel` and `openssl-devel` (the SDK's SQLite is built as SQLCipher, on the
system's libcrypto), and for the window `gtk4-devel`, `libadwaita-devel` and `webkitgtk6.0-devel`. The window runs
on Erebus's GNOME VM (`lab/gnome-vm/`, the `lab-desktop-vm` skill), since this machine has no desktop or Secret
Service. A global cargo linker the toolbox lacks is overridden with
the environment, as in Vox Nubis:

```sh
toolbox run -c cera bash -c 'export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc \
  CC_x86_64_unknown_linux_gnu=cc CXX_x86_64_unknown_linux_gnu=c++ AR_x86_64_unknown_linux_gnu=ar; cargo test --workspace'
```

Keep `CARGO_TARGET_DIR` on disk (the default `target/`), never in `/tmp`: a debug build of the SDK fills a tmpfs.

**There is no CI service.** Everything runs locally: the gate before each push, the contract checks against the lab
accounts, and releases, built on the maintainer's machines and uploaded to GitHub releases with `gh`.

## The green gate

```sh
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace -- -D warnings
cargo test --workspace
```

The second clippy builds without the tests: the SDK's test features (`test-utils`) join the build only with them, so
code that leans on one (`ApiConfig::default`) passes the first and breaks the real build.

## Reference material

- **Proton's code, cloned for reading** in `../proton-ref/`: `clients` (the SDK's mirror, sparse), `WebClients` (the
  web apps, the reference for Calendar, contact editing and the desktop fork), `go-proton-api` and `proton-bridge`.
- **Vox Nubis and Verso** (`../vox-nubis`, `../verso`): the bridge to Swift, packaging, releases, the lab.

## Branches

`develop` is where work goes; `main` holds what is released and only moves forward to develop's commits.
