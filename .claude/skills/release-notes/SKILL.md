---
name: release-notes
description: Use to write the release notes for a stable release of Cera (docs/releases/VERSION.md), or a beta's when the maintainer wants more than the commit subjects, or when the maintainer says "write the release notes", "release this to stable" or "make a stable release" and no approved notes exist yet. Covers where the changes come from, what goes in and what stays out, how to word each line for someone who never saw the code, the known issues, the read-through test, and getting the maintainer's approval. The release skill publishes; this one writes what it publishes.
---

# Writing Cera's release notes

`ci/release.sh publish BUILD stable` refuses to run without `docs/releases/VERSION.md`, and the maintainer approves
that file before it ships. A beta takes the commit subjects unless given `--notes FILE`. The script adds the
Installing section and the non-affiliation notice itself: never write them into the notes.

**The reader is a person who uses Cera and never saw its code, its ROADMAP or its design notes.** Every line answers
one question for them: what can I now do, or what works differently, and where? A line only the people who built it
can follow is a failed line (the maintainer, 2026-12-30, on a first draft: "Does it make sense for someone that did
not make it?").

## 1. Gather the changes

- The range is the last stable tag to the build's commit: `git tag --sort=-creatordate | grep -v build | head -1`, the
  commit from `target/builds/VERSION-BUILD/manifest.json`, then `git log --no-merges LAST..COMMIT`.
- Read the commit **bodies**, not only the subjects: a subject says what moved in the code, the body says what the
  person sees. Where both are unclear, read DESIGN.md's section or docs/parity.md's row for it.
- Keep only what a person on a **released platform** can see or use. Today that is Linux (the tarball and the
  Flatpak); the Mac joins once its app ships. Leave out: refactors, tests, docs, the wire, CI, the lab, Mac-only work,
  and features with no window yet (built in the core, used only by `cera-dev`).
- Leave out what the last stable's notes already said (`docs/releases/LAST.md`), unless it changed again.
- **Check every claim.** A line you cannot tie to a commit body, the design or the code is dropped, not guessed at.

## 2. Shape

```
# Cera VERSION

One sentence: the three or four changes a person will notice most, in plain words.

## Calendar      (then Mail, Contacts, Go To, Preferences, Accounts, Launching: only sections with something in them)
- ...

## Known issues
- ...
```

Within a section, the change people will notice most comes first; small fixes are gathered into one line near the
end ("Many smaller fixes to ...", then the few worth naming).

## 3. Each line

- **Say "you", say where.** "Turn it off in Preferences, Mail" beats "the switch". Name a key with what it does the
  first time: "Go To (Ctrl+K)".
- **Say what it was before when that is the news:** "no longer asks", "now Ctrl+L", "happens at once, instead of
  waiting".
- **Show it with a real example** in quotes: "Add and Invite John", "5 march", "next friday".
- **Use the app's own words** for what is on the screen (Go To, Save Contacts In, Delete Forever, Add People), as the
  menus and buttons say them, and nothing else of ours. Never in the notes: package names (EV2a, 10B, batch 3), module
  or file names, "the core", "the wire", "the store", "the SDK", "the guard", "a row", "a level", "held", "follows",
  "read from the sentence", "the past is quieter", or any phrase from a commit subject that only makes sense beside
  the code.
- **Full, short sentences.** One change per bullet, two or three sentences at most. No em-dashes (AGENTS.md).
- **Proton's names for Proton's features** (Snooze, Schedule Send, Proton Meet), Cera's own for Cera's.

## 4. Known issues

- Only defects a person may meet in this build, from ROADMAP.md's "Found, to fix", each said as what the person
  sees, and "could not be reproduced" where that is so.
- **Never an example or a one-off as an issue,** and never an issue that no longer holds: check each against the
  build (2026-12-30: a website named once as an example of a missing picture stayed in a release's notes as an
  issue after it worked).
- Nothing outside Cera's control unless a person would otherwise think Cera is broken.

## 5. The read-through test

Before showing it, read the draft as a stranger, line by line:
1. Can I tell what changed and where to find it, without knowing how Cera is built?
2. Is any word one that only appears in our code, commits or ROADMAP?
3. Is every claim true of this build?
4. Is anything here that a person on Linux cannot see?

Fix what fails, then run `grep -cP '\x{2014}' docs/releases/VERSION.md` (no em-dashes: must be 0).

## 6. Approval and after

- Write `docs/releases/VERSION.md`, copy it to `~/developer/Private/Default/review/cera/cera-VERSION-notes.md`, and
  show the maintainer the **whole text** in the reply, with one question naming what publishing does (the build
  number, Latest, both casks, `main` moved to the commit).
- Change it as they say and show it again until they approve. Then commit it to develop
  (`docs(releases): VERSION's notes`) under the merge lock, push, and publish with the release skill
  (`ci/release.sh publish BUILD stable --dry-run` first, then without it).
- A beta's notes, when wanted: the same rules, in a file given with `--notes`, not committed.
