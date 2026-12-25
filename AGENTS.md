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
  compatible. Keep the credit (CREDITS.md, once it exists) and keep Proton's notices where code is taken.
- **Say that we are unofficial.** The non-affiliation notice appears in the README, the About window on every
  platform, and every package description. Proton's logos are never our icon or branding.
- **The shared logic lives in Rust** (PRINCIPLES.md, 6). Anything not specific to one platform goes in `shared/`.
  No GTK, D-Bus, AppKit or other OS-specific code there: platform specifics go in adapters, behind traits.
- **Every account is a key.** No state in the core that assumes one account (ARCHITECTURE.md, "More than one
  account").
- **Keep a Flatpak possible.** Every design change states its Flatpak impact.
- **Never test against a real person's Proton account.** Lab accounts are throwaway, their credentials in a
  gitignored `.env.local`. Be gentle with Proton's API (PRINCIPLES.md, 13).

## The docs

The docs are load-bearing: a behaviour change ships with its doc change. When code and docs disagree, the code wins
and the doc is the bug. Describe the current state, not the change; the docs are not a log.

| File | Holds |
|---|---|
| [README.md](README.md) | What Cera is, install, AI disclosure |
| [PRINCIPLES.md](PRINCIPLES.md) | The invariants. Changed only after discussing it with the maintainer |
| [ARCHITECTURE.md](ARCHITECTURE.md) | The model and every design decision with its reason |
| [ROADMAP.md](ROADMAP.md) | Only what is left: to build, to check, to decide. Finished work leaves it |

The rest of Vox Nubis's docs (SPEC.md, DESIGN.md, WORKFLOWS.md, SECURITY.md, CREDITS.md, docs/parity.md) are added
when first needed, on Vox Nubis's pattern. Decisions live in ARCHITECTURE.md; open questions in ROADMAP.md.

## Branches

`develop` is where work goes; `main` holds what is released and only moves forward to develop's commits.
