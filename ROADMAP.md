# ROADMAP

The one state of Cera's work, edited in place (docs/design/workflow.md): what runs now, what is next, what waits on
the maintainer, and everything approved or left, by area. Nothing is appended as a log; finished work leaves this file
and git keeps it. Decisions are not kept here but where the design lives (DESIGN.md, ARCHITECTURE.md, AGENTS.md,
PRINCIPLES.md). The orchestrator alone edits it; builders end their report with "ROADMAP: remove/add" lines.
`python3 tools/roadmap-open.py` lists every open item, and `--diff BEFORE AFTER` the ones an edit took out.

## Now

- **Released:** stable 2.4.0 (2026-12-30); beta 3.0.0 (build 202701021457, 2027-01-02), the first with native Meet,
  GNOME's tarball and Flatpak. It does not start on Linux where the system's libvpx is not libvpx.so.9; the fix
  (W32P1) is merged, so the next beta carries it.
- **Merged 2027-01-02:** W32P1 (Linux starts whatever libraries the system has), W31P2 (GNOME's Mail and Contacts
  windows), W35P1 (the Go To review, `docs/design/goto-review.md`), W30P1's first two groups (the Mac Calendar beside
  Apple's; the Mac Mail's toolbar, message and rows, the person inspector gone), the disk guard (the gate and the
  train wait for space before building), W33P1 and W37P1 (the workflow restructured, `docs/design/workflow.md`).
- **Building:** W30P1 (the design pass: group 3, the composer), W36P1 (one warm build, gates by what changed;
  measures after the beta). The fixed beta 3.0.0 (build 202701022018) is built and being checked on the VMs.
- `tools/agents/progress.sh` prints the wave tables and what runs, from this file and the worktrees.

## Next, in order

1. One beta with W32P1's fix (the grant below), checked on a current Fedora and on Bazzite.
2. W36P1, the build workflow, merged at a quiet point with a note to the running builders.
3. The rest of W31 (P4, P5, P6) and W34 (W34P2 now free to start, W31P2 merged), as W36P1 frees the machine.
4. Go To rebuilt as the review recommends ("Go To", below): four packages, after Mail unified (W34P2).
5. The Mac design pass's connected fixes, in the audit's order (W30P1 goes on after its first group).
6. The live checks with the fixed beta ("Live checks").
7. The pool below, planned into packages of related work as slots free; the first release's basics before extras.

## Open questions for the maintainer

One line each, asked one at a time, removed when answered (the answer written where the design lives).

- **Review: W31P1's details** (the composer, in DESIGN.md as built): (1) a plain-text footer is written "Sent with
  Proton Mail secure email. <https://proton.me/mail/home>", the link in angle brackets (Proton's web client drops the
  link in plain text; Cera writes it out, as settled 2027-01-01); (2) a plain message holding only the footer counts as
  nothing written, and switching from rich to plain asks nothing about the footer; (3) hovering a mention opens the
  person's card after half a second without taking the focus, closing 0.35 s after the pointer leaves or on any edit;
  (4) the recipients' list puts an address match first when the typed text holds an "@"; (5) the Mac's mention rows
  take Proton's logo in its light form. Recommendation: confirm 1 to 4; change 5 so the Mac's mention rows take the
  logo for the window's appearance, as the Mail list does (`remote/composer.rs`, `mention_pictures`, asks
  `senders::kept_picture` with `dark = false` always), so a person looks the same in the list and in a mention in
  Dark mode.
- **Review: W27P4's details** (Quick Look on the Mac, in DESIGN.md and docs/shortcuts.md as built): (1) Space on a
  focused attachment opens Quick Look and ⌘Y is not bound; (2) a file over 40 MB is refused for preview in the core's
  words as one line, Open and Save still taking it. Recommendation: keep Space and bind ⌘Y as well, in a Quick Look
  Attachments item of the File menu as Apple Mail has it (the Mac's rule is every command in the menu bar, and
  docs/shortcuts.md listed ⌘Y first); confirm 2.
- **The Invitations popover's rows carry no note** (10E3, on the Mac; GNOME has none either, the core giving none):
  should a row show the invitation's note? Recommendation to be written with its package.
- **Signature in Replies and Forwards, not reproduced:** which address did the mail arrive on, and is the signature
  set on that address (a reply takes that address's)?
- **Cera for AI agents:** confirm what the orchestrator chose on 2026-12-28 (reversible): which accounts an agent sees
  is chosen per account, a switch each under Allow AI Agents, all off at first; mail, calendar and contacts tools
  came together.
- **"Reading a message (the generic row)"** in GNOME's window states (3A) is in no design text: what is it?
- **Drafts and Sent in message mode?** Proton's web app lists messages there (`ALWAYS_MESSAGE_LABELS` in WebClients'
  `packages/mail/helpers/location.ts`: Drafts, All Drafts, Sent, All Sent), Cera conversations.
- **A Mac session's Keychain item stays after `brew uninstall --zap`** (a cask cannot reach the Keychain; the cask's
  comment says Keychain Access removes it): enough, or should Cera offer to remove it on Sign Out?
- **The composer review's coordinator answers** (docs/design/review-composer.md, section 5) wait for the maintainer to
  confirm.
- **The release's library check on Ubuntu 26.04 too?** (W32P1) The check runs the window's libraries in containers of
  a current Fedora and of Bazzite; README.md names Ubuntu 26.04 as a floor too, with other package names. Recommend
  yes: one more container, a few seconds a build.
- **The Bazzite image for that check** is 10.9 GB kept on the workstation (W32P1): keep it (the check needs it each
  release), or pull it each time (slower builds)? Recommend keep.
- **K9, the recipients as NSTokenField, would lose each recipient's lock** (W30P1, group 3): AppKit's token field draws every token as plain text in one style, with no colour, symbol or tooltip per token, so the end-to-end state Proton reports (the blue lock, the orange warning, the red error) and each token's popover could not stay on the person. Options: keep Cera's tokens, restyled as NSTokenField's (PRINCIPLES.md, 7: Cera's own where none does the job); NSTokenField with the state in a line under the field; or a private cell subclass (fragile across macOS updates). Recommendation: keep Cera's tokens, restyled. K9 waits on this; the rest of group 3 goes on.
- **Review: the Mac design pass's choices so far** (review/cera/w30p1-g1-*.png and w30p1-g2-*.png beside Apple's):
  a selected event filled with its colour; the message's head and rules the pane's full width while its body keeps
  the 900-point column; the account's label dim, the tint a bar at the head's edge.

## Grants

One line per outward act the maintainer allowed once (`publish-beta`, `publish-stable`, `tag`, `move-main`,
`start-fable`), read by `tools/agents/grants.sh`, `ci/release.sh publish` and the hooks; spent when used, then taken
out.

- `publish-beta`: one beta build of develop with W32P1's fix in it (Linux's tarball starting on a system whose libvpx is not libvpx.so.9, checked on a current Fedora and Bazzite); not before that fix has merged (the maintainer, 2027-01-02: "a fixed beta can be released. approved.")

## Waves

A wave is a batch of packages on files that do not overlap, merged together; a package takes every pool line its row
names, and those lines leave with it. Waves W21 to W29 are merged or folded away; W38 is planned below; the next is **W39**.

**SDK patch numbers** reserved for packages not yet merged: W30P1 0124 to 0125, W31P4 0132 to 0133, W31P5
0134 to 0135, W31P6 0136 to 0137, W34P1 0140 to 0141, W34P2 0142 to 0143, W38P1 to W38P4 0144 to 0151; the next
free 0152. **Wire protocol numbers** (the `orchestrate` skill): W30P1 93 (taken by its Calendar group), W31P4 97, W31P5
98, W31P6 99, W34P1 101, W34P2 102, W38P1 103, W38P2 104, W38P3 105, W38P4 106 (reserved); the next free is 107.

**W30**: one designer with a 1-million-token context, so the Mac's design stays connected; Opus at high effort.

| ID | Place | Package | Items (from the lines below) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W30P1 | 1 of 1 | **The Mac app's design pass: the audit, then the connected fixes** | The Mac's design pass (the Calendar group merged); then the Mac Mail as Apple Mail, in the order the audit gives | `mac/Mail/`, `mac/Calendar/`, `mac/Contacts/`, `mac/Shared/`, the core's words and rows they draw | W28P1 | L | Opus, high, 1M context |

**W31**: syncing, Use SSL and GNOME's Meet, cut by files (P1 to P3 merged); their Mac halves go to the design pass or
follow it.

| ID | Place | Package | Items (from the lines below) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W31P4 | 4 of 6 | **Syncing: the contacts bond across computers, and the Mac following its system's changes** | The bond picked up by itself, stopping it cleanly; the Mac following EventKit's and Contacts' changes as they happen, as GNOME follows EDS's (`cera_core::system_changes`) | `cera_core`'s contacts sync and `system_changes`, both platforms' Sync page, the Mac core's EventKit and Contacts runners | | M | Opus, high |
| W31P5 | 5 of 6 | **The local DAV server's Use SSL** | Use SSL on both platforms | `cera_core`'s local DAV server, GNOME's Preferences, the Mac's Settings row | W30P1's Settings group | M | Opus, medium |
| W31P6 | 6 of 6 | **GNOME's Meet window: Vox Nubis's layout, MN4's details, VP9 on the GPU, the switches' note in the core** | Meet on GNOME, MN4's details; Vox Nubis's call layout; the dmabuf measure, GNOME's half; the note "Echo cancellation and noise suppression change from the next meeting" moved into the core's settings rows (the Mac's footer is the designer's) | `linux/cera/src/meet_*`, `shared/cera-call`, `linux/cera/src/preferences.rs`, the core's settings rows | W27P2 | M | Sonnet, high |

**W34**: GNOME's attachment preview after W32P1, which touches how Poppler is loaded; Mail unified on GNOME after
W31P2, which is in the same window; its Mac half goes to the design pass, so the Mac sidebar is built once.

| ID | Place | Package | Items (from the lines below) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W34P1 | 1 of 2 | **GNOME's attachment preview: PDF in a helper process, the player's test** | GNOME's PDF preview moved out of Cera's process; "Unsteady tests": `preview_player::a_sound_in_memory_plays_seeks_and_ends` | `linux/cera/src/preview*.rs`, a helper binary, the Flatpak manifest | W32P1 | M | Opus, medium |
| W34P2 | 2 of 2 | **Mail unified on GNOME, and the core's part** | Mail unified, the core's rules and GNOME's sidebar, list, filter menu and Go To rows; the Mac's half is the designer's | `cera_core`'s places, filters and Go To rows, `linux/cera/src/` (the sidebar, `finding.rs`, the list's header) | W31P2 | L | Sonnet, high |

**W36**: the build service, the gate's choice by what changed, the merge train and the release's build, all in
`tools/agents/` and `ci/`; it changes the tools every agent uses, so it merges at a quiet point, with a note to the
running builders.

| ID | Place | Package | Items (from the lines below) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W36P1 | 1 of 1 | **One warm build for the machine, gates by what changed** | The build workflow | `tools/agents/` (gate.sh, merge.sh, worktree.sh, a build service), `ci/release.sh`, AGENTS.md's build lines, the `orchestrate` skill's "The machine" | W32P1 | L | Opus, high |

**W38** (cut 2027-01-02 as the Go To review cuts it: docs/design/goto-review.md, "The packages"). After Mail unified (W34P2), which changes the same Go To rows; packages 3 and 4 run side by side. Judgment in the split and the person's row, so Opus; the completing of each platform inside the new paths, Sonnet.

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W38P1 | 1 of 4 | **Go To's path apart: the split, the guards** | The Go To rebuild line: `one_list` into `goto/`, `things/`, `addresses.rs` with no behaviour change; the five guard tests with today's gaps listed; DESIGN.md's two purposes and rule 12; AGENTS.md's sentence | `cera_core::one_list`, `goto`, `pickers`, `commands`, the tests | W34P2 | L | Opus, high |
| W38P2 | 2 of 4 | **One row per person** | The Go To rebuild line: people one row per person, the level per address, both platforms | `cera_core::goto`, `linux/cera/src/goto.rs`, the Mac's Go To | W38P1 | M | Opus, medium |
| W38P3 | 3 of 4 | **Go To complete on GNOME** | The Go To rebuild line, GNOME's half: the composer, Preferences, dates everywhere, the keys shown doing their rows, mail search as a level | `linux/cera/src/goto.rs`, `pickers.rs`, the composer, Preferences | W38P2 | L | Sonnet, high |
| W38P4 | 4 of 4 | **Go To complete on the Mac** | The Go To rebuild line, the Mac's half: one table of what the Mac does, the composer's ⌘K, the same levels | `mac/Shared/` Go To, `mac/Mail/Composer/` | W38P2 | L | Sonnet, high |

## The pool, by area

Approved work not yet in a package, and what built work left, each line with where it is and how it shows. A line
names its package when one holds it. Defects are written here first and built in planned packages of related fixes,
never one agent per defect (the maintainer, 2026-12-29).

### The machine and the workflow

- **(W36P1) The build workflow reworked** (the maintainer: "i dont care how it's built", held to far less space, the
  build output shared as on the Mac, and "faster and more efficient than what we do today"): one warm build for the
  machine in place of one build of Proton's SDK per worktree; the gate chosen by what changed (docs checks for
  Markdown, the scripts' own tests for tools/, ci/ and mac/ scripts, the Mac build for Swift, the changed crates and
  their dependents for Rust, the whole workspace only for Cargo.lock, the SDK or a shared crate); one full gate per
  branch, at the merge; builders limited by memory; the release building from a merged commit without a second gate;
  mold kept if it helps; each step measured in time and bytes written before it is kept.

### Mail and the composer

- **(W34P2) Mail unified on both platforms:** the disclosure triangles under the merged places removed (each account's
  folders and labels stay); an Accounts section in the list's filter; filter and sort revert to newest first, nothing
  hidden, whenever the place is visited again, a filtered list saying so as information with Clear; a notification
  opens the Inbox unfiltered; Go To's Go to Inbox goes to the Inbox, filters with rows of their own (DESIGN.md, "What
  Go To is for, and its rules", its test quoted in the brief); Pinned no longer takes an account's own place, the pins
  of one dropped; account tints on by default with two or more accounts, one switch off; no request to Proton added,
  counted in tests/core/requests.rs; docs/parity.md and both Go To lists with it. The Mac's half with the design pass
  so the Mac sidebar is not rebuilt twice. Views (a kept filter) wait for their questions. Flatpak impact: none.
- **The Mac's halves of what W31P2 built on GNOME** (the core's parts are merged: `cera_core::deleting`,
  `cera_core::colour_picker`, the row's words): every delete action marked red, the Mac drawing their menu items in the
  destructive style (menu bar and context menus) and a swipe action red, toolbar items as Apple's Mail; a Relaxed
  row's accessibilityLabel ending with its preview line, the core's words; one colour picker for folders and labels
  (New Folder, New Label, the editor, the folder menu), round swatches of about 24 px in Proton's twenty, Automatic
  first as a multicoloured dot, the chosen one ringed, names in tooltips and for VoiceOver. Flatpak impact: none.
- **Inherit Colour from Parent Folder** is shown only while Use Folder Colours is on, under it, as Proton's web app
  does: the core's form (cera_core::rules::places) gives the row only when folder colours are on, and GNOME's
  Preferences and the Mac's sheet draw it so, the note row "Turn on Use Folder Colours first" gone.
- **A selection spanning accounts in Move to… and Label As…** (DESIGN.md, "Go To and the keyboard"): a name any
  selected account has is offered, made first where an account lacks it, the row saying "new in Work"; with the next
  package in the pickers (`cera_core::pickers`, GNOME's and the Mac's). Today only names every account has are offered.
- **gavekort.dk shows no website icon.** Its site answers Cera's request with an empty 202 (a bot check that wants a
  browser), and DuckDuckGo has no icon for it (404), so the fill keeps "none" a week (`cera-dev website-icon`). Cera's
  registry (DESIGN.md, "Sender pictures", 4) is the way for a site that refuses every client but a browser; fetching
  the icon posing as a browser was refused by an agent's permission check, so the registry's entry waits for the icon
  file supplied another way.
- **To watch: one text wanted for two things in one view.** Go To's learning is keyed by the text alone (DESIGN.md,
  "One list, everywhere"), so with a message selected in the Inbox, "unread" meaning Mark as Unread or Show Unread
  Only is learned as one of them for both. Nothing to build unless it is met in use.
- **The answer notice says "answered" without which answer** when the organiser's calendar store has not caught up
  with the reply mail (the reply's subject does not carry the answer, and reading the mail's `.ics` would cost a
  request; the list row is renamed once the store changes); Proton's subjects in other languages stay generic.
- **`cera-dev update-contact A 1` given a photo and no address dropped the contact's email** (the addresses given
  replace the card's, none given meaning none); fields not given should be left as they are. Putting the address back
  left lab A's John Smith card with a grouped `ITEM1.EMAIL` line where it had a plain `EMAIL`: see whether Cera writes
  a grouped line where the card had none.
- **Signature in Replies and Forwards: not reproduced** (the open question above). With a rich signature on lab A, a
  reply and an inline reply both began with it (`a_rich_signature_begins_a_reply_and_a_forward_whole`). Known gaps: a
  plain-text original flattens a rich signature and loses its links; unbalanced signature HTML swallows the quote.
  `cera-dev signature` and `cera-dev reply-start` show what the core starts a reply with.
- **The message's text blinks while a reply is written:** cause not found. A draft's save neither reloads nor restyles
  the other bodies and fetches nothing, and 30 frames sampled on the VM with saves running were the same. The leading
  guess is WebKitGTK repainting on a GPU path the VM lacks: to look at on real hardware.
- **The message viewer, Finding 22,** left on purpose unless it shows: each body is parsed four times as it opens
  (`paints_background`, `without_page_backgrounds`, `linkify`, the SDK).

### Calendar

- **The same meeting shown once:** a spike on merging two events found to be the same meeting (very high match in
  content, the same meeting link, one UID) in the calendar on both platforms: the matching, what a merged event shows
  and which copy acts on answer, edit and delete, within what Proton allows, reading the store only. Its result goes
  to the maintainer as a question, with each concept as images to compare side by side in review/cera/ (the
  maintainer, 2027-01-01: "i want images that i can compare of the concepts so i can cisualize the ideas"); nothing is
  built before they approve it.
- **A zone in the sentence** ("call with Ann 15:00 New York", R8's last line): later, with a pick for a city name that
  is more than one place.
- **Calendars filled whole, what is left** (ARCHITECTURE.md, "Filled whole"): checked on the GNOME VM with the lab
  accounts only at their small size, so the paced walk over years of events and the "n of N" note are seen only
  against the fake Proton (`CALENDAR_WHOLE`); to see on a large calendar at the beta. The Mac's note and fill
  (`Filled::says` is the core's). A calendar shown while a fill runs waits for that pass to end, since one calendar is
  filled at a time.
- **GNOME's Calendar window was not looked at on a VM after reminders were taken out of it** (W26P1, wire
  protocol 86): the calendar's sidebar, the new card without its Event | Reminder switch and Go To without reminder
  rows, with the next GNOME Calendar package.
- **Typed times:** the composer's Custom… dialogs start the week on Monday, having no week-start setting of their own;
  they are to follow the Calendar's. On the Mac, Custom… once the Mac has the dialog (the core and GNOME are built,
  `docs/design/typed-times.md`).

### Contacts and syncing

- **(W31P4) The contacts bond across computers:** a computer that finds an account holding Cera's marked copies (UID
  cera-copy-<main>-<original>) picks the bond up by itself, Save Contacts In set to the account they name, the copies
  linked with no request, a backup first, the own-contacts question only if there are any; turning a follower off
  removes the copies or keeps them as the account's own cards written again with a plain UID (checked first on the lab
  accounts whether Proton changes a UID in place, else made anew and the old deleted), paced as the first copy; a
  computer whose follower's marked copies are gone stops by itself and recreates none. Both platforms; each write
  counted in tests/core/requests.rs; checked with two VMs as two computers on the lab accounts.
- **(W31P5) The local DAV server's Use SSL switch,** both platforms, the maintainer's design: off by default; turning it
  on explains that a certificate is created on this computer and added to and trusted in the system's keychain, not
  recommended unless the person knows what that means; Cera makes the certificate (localhost) and adds and trusts it
  itself, the person only typing their password in the system's prompt (the Mac: Keychain trust settings; GNOME: the
  system trust store through pkexec), and the server speaks https on its port; turning it off removes the certificate
  and trust; on the Mac the line says Apple's Contacts needs it; checked on a Mac VM with Apple's Contacts adding the
  server (lab accounts). In the Flatpak the switch is dimmed, its line saying Use SSL needs Cera outside the sandbox and
  pointing to that version; no sandbox escape. (Contacts.app's CardDAV sheet refuses plain http on every local port
  tried, and its manual mode tries https and fails with TLS error -9836.)
- **Contacts across accounts, left:** Restore… of a backup checked live on the VM with a lab backup (Restore… of a bond
  backup unchecked on the Mac too); a clearer title than "moved: 1 contact" for the backup a Move makes. The local
  CardDAV server and the system's contacts still serve a follower's copies (outside the area). Groups copied by name
  are tested on the fake Proton only (the lab accounts are free): for the maintainer's live check.
- **The local CalDAV and CardDAV server, left** (ARCHITECTURE.md, "The local CalDAV and CardDAV server"): Apple
  Calendar and Apple Contacts as clients (the maintainer tests them with the Mac in view and reports; also possible
  from a shared macOS VM through an SSH tunnel to a Linux Cera's port), with three gaps expected: Calendar.app sends
  guests for the server to invite (RFC 6638 scheduling), which Cera refuses over DAV; Contacts.app keeps a group as a
  card of its own (`X-ADDRESSBOOKSERVER-KIND:group`), which Cera refuses; and whether macOS still accepts a plain
  `http` account on `localhost` (the Advanced setup); a look with Thunderbird, Evolution and DAVx5 themselves on the
  GNOME VM with a lab account (tested so far with their requests against the fake Proton), making and deleting a test
  event and card; TbSync-style add-on clients (which send `Origin: moz-extension://`, refused now as a browser's)
  checked on the VM; a Go To row for the setting, which lives on each account's own page; a changed occurrence alone,
  or a series moved with its changed occurrences in one write, is refused for now and could be taken apart into the
  window's edits.

### The Mac

Three apps, Cera Mail, Cera Calendar and Cera Contacts, each its own Dock icon, over one core process that owns the
accounts, the store, all fetching, notifications, the menu bar item and Sparkle (`docs/design/mac-process-model.md`);
their windows as `docs/design/mac.md` and the Mac column of `docs/parity.md` say. A feature reaches both platforms in
the same piece of work (PRINCIPLES.md, 11); every feature built on GNOME is approved for the Mac too. When a package
merges that leaves docs/parity.md's other column behind, its other half is planned at the merge.

**Rules that hold for every package** (beside GNOME's, below):
- The Mac's code is `mac/`: `mac/Core/` (the core process), `mac/Mail/`, `mac/Calendar/`, `mac/Contacts/` (the three
  apps), `mac/Shared/` (what the three apps share: the client model, Settings, Go To's card, the person popover, the
  states), `mac/Config/` and `mac/project.yml`. A new view is a new file; the shared files get only the lines that
  register it. The wire is not a package of its own: each window's package adds its own messages (`cera-wire`), their
  handling (`cera_core::remote`), their calls (`cera-client`) and its Swift together, the wire's part tested in the
  gate on Linux.
- **Nothing in Swift decides.** What a row says, what notifies, what Go To ranks, which request is made, a command's
  name, a setting's title, the order of the main actions: the core's, through `cera-wire`. A Swift rule found in
  review moves to the core. `docs/design/mac.md`, "What is the Mac's, what is Proton's, and what is the same on both",
  is the test a Mac view is reviewed against.
- **No new request from the Mac.** The apps ask the core process, which reads the store; a package that makes the core
  fetch something new counts it in `tests/core/requests.rs` like any other.
- **The VM:** the two macOS test VMs are shared with Vox Nubis and Verso, one agent per VM across all three projects,
  the lock first (the `mac-test-vm` skill). Building is on the build Mac and needs no lock. The lab accounts' kept
  sessions only; the log's per-minute request count watched; **Quit Cera before the lock is released,** since the core
  runs on with no app open. Apple's own Mail, Calendar and Contacts may be set up with a demo account on the test VMs
  to study them for the design (the maintainer, 2027-01-01).
- **Go To:** any package touching Go To, a picker or the search field's suggestions quotes DESIGN.md, "What Go To is
  for, and its rules", and its test in its brief.

**The design** (the maintainer, 2027-01-01: "right now it looks like a mess with things just thrown in, but little
consideration for moden design and design guidelines other thatn what was explicitly mentioned in the design. it's as
if critical thinking was disabled during the building of it."): Apple's newest guidelines for the latest macOS, controls
placed as Apple's apps place them, Settings as macOS's System Settings; high priority, in before the Mac's first stable
release.
- **(W30P1) The Mac app's design pass:** one designer, started with a 1-million-token context so it is not summarised
  mid-pass, audits every Mac window on a VM beside Apple's Mail, Calendar and Contacts (what is wrong, what does not
  work, where Cera drew its own in place of a native control), reports to the maintainer with screenshots, then builds
  the design fixes itself so they are connected ("i dont think we should do this expensive design pass for everything
  we do, but i think it's important when we fix design issues that they are connected"). Audit done
  (docs/design/mac-design-audit.md); fixes built in its order. Its audit lists each of the Mac app's own interface
  components beside the native one it could be, and replaces it where the native one does the job (PRINCIPLES.md, 7);
  GNOME is not audited or reworked for this rule. The Mac Mail's next fixes: K9 the recipients as NSTokenField fed by the core (its completion off, the address-matching
  suggestions with pictures under it); one filter menu with the filters, the sort and the view's choices laid out as Photos'
  (sections, headings, check marks), no "…"; the merged places' disclosures on hover, focus and while open only;
  accounts exactly as GNOME draws them (linux/cera/src/list_row.rs, conversation.rs) (the filter menu, the disclosures and the account marking after W34P2, with Mail unified's Mac half).
- **(W30P1) The Mac's Cera Mail as Apple Mail:** the composer with
  no title, a format strip opened from the toolbar, no bottom trash, no More menu, Send as Apple's, Cc and Bcc folded
  away, the signature undimmed and sent in the text's colour. And, outside the pass, the menu bar item's Check for
  Updates… and a notification when an update is found.
- **The Mac's Settings, General, Proton Meet:** GNOME's note "Echo cancellation and noise suppression change from the
  next meeting" shown as the group's footer, its words moved into the core's settings rows so both platforms read one
  line (the core's part with W31P6).
- **The Mac's Meet window, from MN5's details:** the tiles grow to fill the window (16:9, at least 220 points), as
  GNOME's do, starting from Vox Nubis's SwiftUI layout; quitting Cera Mail during a meeting asks "Leave the Meeting and
  Quit?" (the core's words), as Quit While Syncing does; the speaking outline seen live on a VM.
- **The Mac's reminders, from W21P8's details:** a click selects a reminder and a double click, force click or Return
  opens its popover, as events; a repeating reminder shows its future instances dimmed in the period shown, the next
  completable only once the current one is (the core's cera_calendar::reminders rows), as Apple's Calendar does.
- **The Mac's Cera Mail, from W22P7's details:** a composer-alone route starts Cera Mail with no main window, so none
  flashes on a cold launch (the window made at start and closed 0.3 s later goes); a recipient chip's tooltip and
  VoiceOver label carry the lock's words from Proton ("End-to-end encrypted to verified recipient" for a pinned key)
  beside "Actions for NAME".
- **The Optional switch on an invitee's page,** on the Mac, once the wire carries its edit. Flatpak impact: none.
- **The Mac's Cera Mail, from W21P6, W22P7, W23P2 and W24P1, on a VM:** the list's rows draw no focus ring as Tab
  moves between the list and the message; the composer's mention panel under VoiceOver (it has its label now, but
  closes when the VoiceOver cursor leaves the text); the refused microphone and screen-recording lines in Meet's window
  (`tccutil reset` for Cera's bundle, then a meeting between lab A and lab B, Don't Allow); the rest of MV's, MM's and
  MF's checks and the list's one-row replies; a search narrowed to Sent, Drafts, Scheduled or Outbox naming the
  recipients (built and unit-tested, not seen). An inline picture dragged out lands as `Unknown.png`: the core now
  gives its name, but WebKit ignores it for a `cid:` picture, and a file-promise drag of Cera's own ended with
  operation 0 (reverted). Swift still decides red by the act's name in `ComposerView.swift`, `RecipientsLine.swift`,
  `MailList.swift` and `ContactsWindow.swift`, where the core's `destructive` flag should decide it. With the next Mac
  Mail package.
- **From MR (the frame):** on a Mac VM, the "Updating…" spinner's look in the title bar (shown about half a second,
  too brief to catch; the notification banner covers the corner).
- **From MI2:** on test VM 2, the Mac contact card's Recent Mail and Upcoming Events read again at once on a mail or
  event change.
- **`cera-core` took `#![recursion_limit = "256"]`** for the Mac's rustc (the DAV write's future, 10F2).

**What GNOME's windows still decide, and what the Mac's merged packages left** (each package moves a rule into the
core first, with tests and no behaviour change, before its Swift):
- *The first Mac beta* (from 11A and 11B, to check at its publish): `publish BUILD beta --mac` is the Mac part's first
  real publish: afterwards the tap's own audit, `brew install --cask jakobhviid/tap/cera@beta` on a test VM, the page
  offering the Mac, and row 9 in a Developer ID build (an installed release updating from the live feed, the cask's
  `auto_updates true` leaving it to Sparkle). `--mac` on `build` and `publish` goes away when the Mac app is released.
- *The Mac's updates, left from 11A* (wire protocol 19, `cera_core::updates`, `remote/restart.rs`): release notes in
  the appcast items (Sparkle's window shows none; Vox Nubis's `mac_notes`); while a restart waits for an editor,
  Sparkle's window still offers Install and Relaunch and nothing says it waits (the core could say Linux's words,
  "…once the event or contact being edited is closed"); the update notice wraps over four lines in Mail's narrow
  sidebar (the build number could go for a stable item). To check on the VM: a composer's draft across an update's
  restart (cleaning up the test draft), and Get Beta Versions switched in the Mac's Settings.
- *10A, left:* account sections as text headings; the merged places' disclosure only on hover and focus; Mail's
  `Looking.classify` for the viewer windows (with 10B); opening a list or a selection, reply rules, New Message's
  account; Snooze's choices and the sender dialogs' words.
- *10D* (from 9D): an event's Open, answers, Duplicate, Email Attendees and New Event With… in Go To, the calendars'
  show and hide rows, and the grid's selection for Go To.
- *10D, 10E* (from 8B): menu items titled only for what is selected (Accept, Maybe and Decline; Show All Calendars; New
  Booking Page) are left out until their window comes. *10B, 10C:* the notices as list rows.
- *10D* (from 8C): the Calendar window says what it shows through `Looking.shows` (only the accounts the agent sees)
  and classifies itself through `Looking.classify` (Mail's and Contacts' do).
- *The Mac's composer, left from 10C* (wire protocol 13): an inserted picture drawn (a placeholder mark now), addresses
  made links as they are typed, Insert (booking links), the person popover and dragging on tokens, the ⌘' quote keys,
  composers reopened after the core restarts, a notification for a send finishing with no Mail window. Not run on the
  VM yet: Password, Expiration, attachments, Attach Public Key, the Plain or Rich switch, a reply with Signature in
  Replies, From with several addresses.
- *The Mac's conversation, left from 10B* (ME, wire protocol 42, built the rest but these): GNOME's rule that leaves
  messages opened by a restored opening unread (with a Mac restore of the open row); drag out (MM); Block Email
  Trackers… in the shield's popover opening Settings at the Privacy row once the Mac's Settings can open at a row. Not
  seen on a VM yet: a crashed web view, the notices, a deleted conversation seen live, Show Contact, Edit Contact and
  Add to Contacts…, the shield's popover, background switching, Save as File, Report Phishing, Block Sender, Trust This
  Key, attachment thumbnails, and the Proton badge (it needs Proton's own mail). MV (wire protocol 44) built the viewer
  windows and tabs; not seen on a VM: the ⌥⌘N key, Go To's New Viewer Window, two viewers at once, the Drafts pane with
  two windows, Pop Out from a viewer's inline reply, and Go To and Undo in a viewer.
- *The Mac's inline reply, left from 10B2* (wire protocol 17): the inline composers reopened after the core restarts;
  Pop Out has no key, only its button; a core test for `Close { quiet }` (no "Draft saved", the draft kept). To check on
  the VM: Attach and Password in the card, ⌘⌫'s gating while the list has focus, and the 22 to 25 attachment reads a
  minute seen twice after opening a reply to Proton's welcome mail (its pictures, likely; compare with GNOME and with a
  build before 10B2).
- The Mac's window switcher in each sidebar (the review `docs/design/review-finding-the-windows.md`, change 5) waits on
  mac-process-model.md's decision 12.

**The build Mac kept clean** (the rules: mac-brief.md, the `orchestrate` skill, "The machine"). Left: on the next
release build, see that no `CeraMail-*` folder comes back in Xcode's DerivedData (the archive now builds into
`mac/build.noindex/ReleaseData`). Not chosen: a separate macOS user for building (the maintainer, 2026-12-31: no).
Considered by the maintainer: a build VM just for building.

### GNOME

**Rules that hold for every package** (to keep two agents out of the same file):
- A new preferences page, dialog or window is a **new file** (`preferences/NAME.rs`, `NAME.rs`); the shared files
  (`preferences.rs`, `application.rs`, `mail_window.rs`, `conversation.rs`, `calendar/mod.rs`, `contacts/mod.rs`) get
  only the few lines that register it. Rebase on develop before the last commit.
- Commands go in the core's tables (`commands.rs`, `calendar_commands.rs`, `contacts_commands.rs`); a new Proton
  request is guarded in `cera-core` and added to ARCHITECTURE.md, "Using the SDK".

- **(W34P1) GNOME's PDF preview moved out of Cera's process:** Poppler in a small helper process with no network, no
  file but the one PDF and no account's session or keys, its pages sent back as pictures; in the Flatpak inside the
  same sandbox, narrowed further (seccomp or bubblewrap as glycin does); a test that the helper has no network and no
  account's secrets; the pages drawn as before.
- **The attachment preview, to see on a VM** (from W27P3): a HEIC picture where the system decodes HEVC (the lab's
  Fedora has none: install a decoder on the VM for the check, removed after), a PDF with CJK or unembedded fonts, Left,
  Up and Down in the video preview; the Flatpak built once with the new `poppler` module and a PDF previewed in it (at
  the next release build).
- **(W31P6) Meet on GNOME, from MN4's details:** Open Meet Links In's value seen whole (the line under the title
  shortened further if mn4-three-choices.png's "Defa…" is still so); a choice no longer offered says on its row
  "Proton Meet is not installed; links open in your browser" (the core's words); your own camera's tile mirrored; keys
  for mute, camera, chat and leave, in docs/shortcuts.md first (no single letter), before MN4's Mac twin.
- **(W31P6) GNOME's Meet window takes Vox Nubis's call layout,** adapted from its code (../vox-nubis, DESIGN.md's call
  window and its GTK code), not built anew: a grid of 16:9 tiles two to four across by count, one to a line below 600
  points (mn6-share-on.png's one-column stretch fixed); a shared screen on the stage, whole, with the people in a strip
  beside it on a wide window or under it on a narrow one; device choices kept per computer, not per account; the
  core's picker words Microphone, Camera and Speakers (both platforms); the 5-second device look only while a Meet
  window is open.
- **(W31P6) A GPU-decoded picture drawn without a copy to memory** (a dmabuf texture on GNOME), measured, taken if it
  saves power.
- **Contacts on GNOME:** left are groups as Go To rows and the name's parts and each field's type; to check live:
  joining a group on a paid plan (the lab accounts are free).
- **The tray on GNOME** (DESIGN.md, "The tray and the menu bar item"): the menu's "Not updated since 14:05", dimmed
  while the background poll is held back, is unseen on the VM. Left, in this order: the Colour Icon's look on a light
  top bar (on KDE Plasma's panel it keeps its colours), and to check: a real login start, the Invitations line live,
  the offline fade (the SDK's network monitor has been seen to say offline while reads worked), and the tray's sign-in
  and offline lines live, with the amber disc from Cera itself (seen on Plasma through a stand-in item only, since a
  lab account is never signed out for a check).

**Left of GNOME's packages** (waves 1 to 6 merged), to be planned into packages of related work:
- *1F, first look and scale:* to check: a contacts' cards fill cut short starts again from Proton's first export page
  at the next start (`fill_contact_cards`, from the code), asking pages whose cards are kept.
- *2A, the list and the sidebar:* Left: expiring and snoozed or scheduled row marks; Categories; Filter and sort (what
  is left); touch selection and the hover fade checked only in screenshots, not by finger.
- *2C, contacts' pictures and files:* left: a picture in the list rows, a drag out checked on the VM.
- *2D, the composer's last parts:* Left: the composer's fold in a narrow Mail window and Outbox with a queued send seen
  live; Alt drop and the chip's drag dragged live from a second app (the VM has none).
- *2E, desktop search and the local index:* Left: Pause and a held-back fill seen live on a mailbox large enough to
  take minutes (the lab's fill took seconds); a word in every message took 2 s at 10,000 messages in a debug build, to
  measure in a release build.
- *3A, window states and notices:* Left: "Updating…" and Proton waiting / version refused seen live (the spinner needs
  a read slower than a second, the others a Proton that asks to wait or refuses a version: only tests make them);
  auto-reply on seen live (read from Proton since 3C, but both lab accounts are free and cannot turn one on); the
  Contacts card's "Updating…" (a card opened whose contact the event loop is fetching: the core has no signal for it);
  Proton waiting is noted from the errors the windows meet, not from the SDK's own retries; "Reading a message (the
  generic row)" waits for the maintainer to say what it is (the open question above).
- *3C, mail rules and aliases at Proton:* Left: Hide-My-Email from From, postponed until Proton's SDK can make one (the
  maintainer, 2026-12-28: no stand-in link to Pass), so no `preferences/aliases.rs` and no composer line; the
  auto-reply's form seen on a paid plan (both lab accounts are free); Go To's rows for the new pages.
- *3D, open from outside:* Left: the right click on the dash icon and the overview's drop checked only as the same
  `Exec` with `%U` (the headless session has no dash).
- *3E, KDE Plasma:* Left: the Homebrew cask must link `share/krunner/dbusplugins/dev.hviid.Cera.desktop` into
  `~/.local/share/krunner/dbusplugins` (the tap is another repository; the tarball carries the file); the Flatpak's
  notifications through the portal and its runner export are unchecked; the Fedora GNOME VM's key check
  (`docs/shortcuts.md`, point 8).
- *4A, drag and drop in Mail:* Left: Favorites by drag (with Favorites); a message's head dragged onto a place; the
  card's "1 Conversation (4 Messages)"; to try live: Ctrl and Shift at the drop, a drop onto a label (the lab accounts
  hold none), a row dragged out to another app, the announcements with a screen reader; an expiring row dragged out
  says why only to the app that asked. A copy onto another account waits for an SDK import; `.eml` and `.mbox` import
  by drop stays Not built until the check "an SDK import".
- *4B, contacts, groups and merging:* Left: groups on a paid plan checked live (the beta's list); the person popover on
  search rows and on tokens; the signed mail's key offered for pinning; words while a contact drag is refused.
- *4C, booking pages:* Left: the live checks on a paid plan ("Live checks"); a page's recorded shape from a paid
  account (`calendar-booking-page.json` is written from WebClients' types); Join on a reminder's notification seen on
  the VM.
- *4D, the Flatpak:* Left: a drag out to another app from the Flatpak; a real login start from the portal's entry; KDE
  Plasma in the Flatpak (the tray, notifications). App Icon and its Appearance page are hidden in the Flatpak (not yet
  seen in the bundle).
- *4E, Preferences, the pages waiting:* Left: **Categories** (Proton's `MailCategoryView`, read already in `Reading`)
  waits for the Inbox's switcher, a switch with nothing to show in Cera yet; **Lock When the Screen Locks** is not
  built (the maintainer, 2027-01-01: the screen lock is enough). Not seen: the dash and app grid in a Flatpak, the KDE
  panel's change at once (the Plasma VM), the Seal Wax row on a release build (the VM runs the Dev build, where it is
  dimmed).
- *5A, the windows themselves:* Left: the viewer's deleted state seen live; the launchers' install in a built Flatpak
  and a Homebrew cask not run; KDE Plasma looked at for the windows' size only.
- *5B, drag and drop in Calendar and Contacts:* to try live: the announcements with a screen reader, `.vcf` onto a
  group on a paid plan (the lab accounts are free), an event dragged out of the grid into a composer (the VM's
  synthetic drag cannot cross windows: tested in code), a mini-month day's spring; Calendar's own grid drag still
  draws a ghost rather than a card, so its refusal shows in the calendar row's tooltip and a toast.
- *5C, keys and accessibility:* Left: heard with Orca; the keys still not built (Find in Message, Find Next and
  Previous, Redo outside text, Open in New Window, Get Info); a composer open across a switch of layout keeps its keys
  until opened again; the dialog shows Page_Down and Page_Up as GTK names them.
- *5D, the system's calendar:* **Left: Plasma.** The seam is `SystemCalendar`: an Akonadi adapter beside `eds.rs`
  gives each chosen calendar an `akonadi_ical_resource` pointed at the same ICS file, read-only (through Akonadi's
  D-Bus, `org.freedesktop.Akonadi.AgentManager.createAgentInstance`, then the resource's settings: its path,
  read-only, its name), removes the instance on `clear`, and finds its own by the instances' names; the Plasma clock's
  Calendar plugin then needs the PIM events plugin on and the calendar ticked, which Cera cannot do, so the setting
  would say so. Unverified: whether a resource made over D-Bus shows in the clock with no restart, and the Flatpak
  names it needs (`org.freedesktop.Akonadi.*` on the session bus). Left: the Flatpak build live
  (`--talk-name=org.gnome.evolution.dataserver.Sources5`, unchecked in a sandbox).
- *5E, contacts into Proton from the system's:* Left: KDE Plasma's Akonadi.

**Left of GNOME's steps** (DESIGN.md's "Built on GNOME" notes, docs/parity.md):
- **The composer** (DESIGN.md, "The composer"):
  - Recipients: the person popover on invitees, attendees and search rows (it is built on a message's names), picks
    learned (with Forget in Privacy).
  - Tokens dragged between fields: a token dropped at a place among the others (it goes last, as a token typed does);
    Shift to force a move to another composer (it copies, another container, and Proton holds each draft apart).
  - Attachments: an upload's share done (the SDK tells none), thumbnails for a draft's pictures opened again (they
    would be fetched from Proton); a file's size once uploaded is the one Proton answers with, the encrypted size (a
    740-byte note shows 793 bytes), shown as given.
  - Password: a password sent to an outside recipient seen only on the fake (the lab sends only between its two Proton
    accounts).
  - Left of Expiration: an expiring message to an outside recipient seen only on the fake.
  - Left of Forward as Attachment: a PGP/MIME message's `.eml` is written from its decrypted parts, not the MIME it came
    as; several messages at once from the menu (a drag of rows onto a composer attaches several).
  - Left of Plain Text and Rich Text: a signature turned to text by a switch is the person's text after it, so From
    swaps it only while it reads as the SDK wrote it (the SDK finds a plain signature by its text, and a rich one by its
    block, which plain text has not); a plain text's own markdown (`*bold*`) is not made formatting going to rich text,
    as Proton's web app makes it.
  - The "…" menu: the account's setting turned on, seen only on the fake (both lab accounts have it off, and changing
    it is a change at Proton).
  - Left of the inline reply: a reply's draft sent by Undo back into a window, not inline; Alt+4 to the reply (the
    areas' keys).
  - Left of sending: a send still queued when Cera quits goes at the next start without a word (its outcome is heard
    only by the window that sent it); the notifications seen only in code (the VM's session shows them, not checked);
    Custom… seen only in tests (the lab accounts are free); Not Sent seen only in tests (Proton refused nothing the
    checks sent).
  - Left of step 5's first part: the From change within one account's addresses seen only on the fake (each lab
    account has one address); the list markers read by the screen reader (they are drawn, not text); Undo of a
    formatting change (GTK's undo keeps text only; text deleted and put back by Undo takes its marks again); a draft
    whose conversation holds sent mail, opened from Drafts, seen on the lab. The coordinator's answers to the review's
    questions wait for the maintainer to confirm (the open question above).
- **The sidebar:** Left of step 1: the sections' open state remembered across runs; the Categories switcher above the
  Inbox; folders' open state from Proton's (`Sidebar::expand_folder`); Snoozed and Scheduled show only when Proton
  lists them (it leaves them out empty).
- **The conversation** (step 2): a long thread's middle folded ("5 more messages"), Proton's link setting and Do not
  ask again, "to me and 3 others". To check on the VM with a thread of many unread messages (the lab has none; one
  needs sending), and a body that crashes WebKit (none known).
- **Sender pictures:** Left: Cera's registry (prepared, empty); the website-icon and lookalike paths seen only in tests
  (the lab has no outside senders); avatars drawn again when the system turns dark or light (new rows already ask for
  the right look); a contact's photo changed while Cera runs shows after five minutes.
- **The list** (the review of the sidebar and list): an invitation's calendar mark in place of the paperclip; rows
  drawn again when the clock format changes.
- **Triage** (step 3): opening a message marks it read with no Undo (as Proton's apps).
- **Finding:** what the suggestions learn of picks (they rank by what is typed alone); the offline line, seen only in
  the core's code (`Problem::Offline` before any request), not on the VM.
- **Move to… and Label As…:** messages (the lab accounts list conversations, so message mode is tested only on the
  fake).
- **Preferences:** Categories, with the Inbox's switcher. Seen only in code: After 2 Seconds, Previous Message, a
  refusal's toast.
- **The Calendar window:** the calendars' list followed from the account's event loop rather than looked at again
  after five minutes; hearing the grid with a screen reader. Seen only in code: springing (the VM's synthetic drag
  cannot hold a second), Escape during a drag, a change asking about invitees (the lab adds none).
- **The Mail window:** the accounts in the main menu (and signing one out), translations as Vox Nubis's (gettext
  catalogues), the app's own icons embedded as Vox Nubis's (Adwaita has no inbox icon, so the Inbox shows
  `mail-unread-symbolic` for now).

**Left out, and why:**
- Mail: Smart Mailboxes (not planned), Sign (no Proton app offers it for one message), the warm set (review step 15,
  needs approval), `.eml` and `.mbox` import by drop (waits for an SDK import check).
- Calendar: Searching every week (the maintainer's word).

### Go To

- **Go To rebuilt as the review recommends** (`docs/design/goto-review.md`; approved by the maintainer
  2027-01-02: "Approved."; the why, in their words: "so one of the MAIN selling points of cera USING IT WITH A DAMN
  KEYBOARD is never compromised!!!"): two clear paths, Go To's own and the window's, sharing only code of the same
  purpose; one row per person with its level acting per address; mail search as a level inside Go To in every window;
  messages behind the message level and DESIGN.md's "messages by subject" corrected; rule 12 "Go To is complete" held
  by a coverage test; one sentence in AGENTS.md's Go To rule; four packages, after Mail unified (W34P2). Rules out: Go
  To bent again by another list's needs; a window's action Go To cannot reach.
- **Go To across the family's apps** (decided with the maintainer on 2026-12-29, not planned into a wave): with Vox
  Nubis installed, Go To has a tab for it (Tab and Shift+Tab), and Vox Nubis's Go To one for Cera; the app that owns a
  list delivers it and the other draws it. DESIGN.md, "The family's apps in Go To", and docs/design/goto-apps.md have
  the design. Direct integration, no standard. Cera's orchestrator builds it, given one Vox Nubis workspace through
  Paseo for this work alone, each side in its own repository and by its own rules; Linux first; the Mac once Cera is
  mature there. It is 3.0-scoped: its first commit on develop is marked breaking (`feat!:`), and nothing of it ships in
  a 2.x release.
  - **To build, in order:** (1) the messages crate and its file of example messages, in Vox Nubis beside `quickpick`
    (MIT), copied into Cera with its revision and recorded as `quickpick` is; (2) Cera answering for its list: Go To's
    one list as seen from outside (no selection commands, no keys), from the store only, with a request test and a fake
    of the other app for the tests; (3) Cera showing another app's list on GNOME: the strip, Tab and Shift+Tab, the
    waiting Enter, "Open Vox Nubis", the sentences for an app that does not answer or is too old, the D-Bus interface
    beside the search provider, and Preferences' switch; (4) the same two sides in Vox Nubis; (5) on the same channel:
    Add Talk Meeting in New Event, and Join Meeting opening a Talk link in Vox Nubis; (6) the Mac, with its Go To (9D).
  - **With it, when built:** docs/shortcuts.md (Tab and Shift+Tab in Go To), docs/parity.md, ARCHITECTURE.md (the
    channel, its Flatpak impact), the Flatpak manifest's `--talk-name`. Preferences gets a Go To section with it (the
    maintainer, 2027-01-01): the apps' switches ("Show Vox Nubis in Go To") and the Go To Shortcut, moved from
    Shortcuts Outside Cera; Forget What Go To Has Learned stays in Privacy and Security.
  - **To verify before building on it:** what Tab does in Go To today, and that a screen reader still reaches the rows
    once Tab switches apps; in a Flatpak, starting the other app from the sandbox, and reading its symbolic icon from
    the icon theme; whether Cera gets a D-Bus service file so that "Open Cera" works from Vox Nubis's Flatpak (it has
    none today); on the Mac, that two of the family's sandboxed apps reach each other through a shared App Group.
  - **To check on the VM:** both apps on one GNOME VM and on Plasma, each with a lab account (Vox Nubis's lab has its
    own); the text carried over, Enter typed ahead of the answer, the other app closed, stopped and too old.

### Proton Meet

Native Meet is built (ARCHITECTURE.md, "Proton Meet natively"; DESIGN.md, "Proton Meet in Cera";
`docs/design/meet-native-spike.md`); 3.0.0 is the release that first ships it.
- Left of MT1: the Mac's invitation card in Mail routes its Join through it when the card is built; GNOME registers
  `proton-meet:` with GNOME's Meet window; the Calendar's Join sends no account (the route needs none today).
- Left of MN4, to check: the Flatpak builds and installs with meet (38 MB), and a meeting joined from it shared the
  screen through GNOME's ScreenCast chooser; the Mac's Open Meet Links In row and the Meet app opening, seen on a Mac
  test VM (Cera was seen offered and chosen there; the Meet app's choice is left).
- When Meet in Cera is called stable by the maintainer, its Beta comes off and Cera becomes Open Meet Links In's
  default for anyone who has not chosen, on both platforms.
- Later for native Meet: the audio-level header extension (who is speaking), simulcast layers, resuming after a
  dropped signalling socket, LiveKit's protocol 20 (Cera speaks 16, the web client 20); and when Meet's mirror moves,
  `cera-upstream report meet`, then each dependency its lock moved (`pinned_by`), through the `follow-proton` skill's
  Meet section.
- The web route stays the fallback, not planned: *MT1b* (the Mac's WKWebView window, from `meet/web-window-parked`) and
  *MT2* (GNOME's Electron helper), if the native route fails or the maintainer chooses again.
- Proton's Meet core sends the joining name in the clear (patched by meet/0007); the maintainer reports it to Proton
  himself, from the draft in review/cera/d-0114-report-to-proton.md; no agent sends it.

**Where Meet's work not yet in the app is kept** (local branches in the main checkout's repository, on this workstation
only; each kept until its work is implemented in the app or its route is dropped, then deleted and taken out of this
list; a worktree is detached from them before it is released, the branch kept):
- `spike/meet-window`: the first spike's try-out code (95d4f733 the WebKitGTK, WKWebView and fork tries; b9ab73de the
  Electron helper and `proton-meet:` on GNOME). Its note is on develop, `docs/design/meet-spike.md`. The source for
  MT1b and MT2 if the web route is chosen.
- `meet/web-window-parked`: 9a8f75e8, on top of MT1 (b66b146e): the session fork (`POST auth/v4/sessions/forks`,
  child `web-meet`) and its ending, always `DELETE core/v4/auth?Child=1` (with the page script forcing the page's own
  sign-out to use it), the window's rules (meet.proton.me only, its camera and microphone), the guard counting both,
  the route's window option, the wire's `InCera` answer and the bridge's Meet window record. Clippy and its unit and
  fake-Proton tests passed before MT1's last rebase; nothing has been built on 9a8f75e8 itself since. Missing: the
  Swift window, a whole meeting's request test, docs, the switch's words, a VM check. The source for MT1b.
- `spike/meet-native`: the native spike's note only so far (1b32ec0d, on develop as 3e65201f).

**Traps, for ARCHITECTURE.md "Using the SDK" when it is built:** a forked session is ended with
`DELETE core/v4/auth?Child=1`; without `Child=1` the parent session ends too (lab A's kept session was lost so for five
minutes on 2026-12-31). Proton's web page refuses a fork under an Electron user agent (422), so a Chromium window
presents itself as Chrome. A forked session does not appear in `GET auth/v4/sessions`. The public npm package
`@proton-meet/proton-meet-core` is a bug-bounty placeholder, not Proton's (Proton's is on its own registry); the source
is `ProtonMeet/mobile-app`.

### The core, Proton and the store

- **Sign-out** (`OpenAccount::sign_out`): not run against Proton, as signing a lab account in again costs a real
  sign-in.
- **Notifications on GNOME** (ARCHITECTURE.md, "Notifications and running in the background"). Left: a sender's
  picture as the icon; the Mail window's focus told to the notifier (today a notification for the conversation being
  read is left out by the window); "Anna accepted Design review"; invitations also from the invitation's mail. To
  check: the lock screen (the headless session cannot be locked); Join on a reminder whose event has a link; a Calendar
  window opened by a click in GNOME Shell's notification list took no clicks or keys on the VM (the same action
  through D-Bus, with or without an activation token, works), to try with a real pointer before deciding it is Cera's.
- **Invitations:** To check: the web calendar showing the event with its attendees. Left: one occurrence of a series
  with attendees (refused, as the web calendar changes such a series as a whole), moving an event with attendees
  (refused, as the web calendar refuses it).
- **Calendars made:** Left: a window making the first calendar when `calendars` finds none (GNOME and the Mac).
- **Errors the windows can act on** (`cera_core::problem`): Left: the windows' words for each; the core retries
  nothing itself, as `muon` already does.
- **Following Proton's changes, the API's part** (high priority): `cera-upstream` reports what changed in Proton's
  code by the part of Cera that uses it (`third_party/README.md`), and `cera-dev contract <account> [record]` and
  `writes` compare the answers to the reads and event writes Cera builds itself with the shapes recorded in
  `shared/cera-core/tests/contract/`. Left: the API itself: the SDK's own requests (sign-in, mail; Proton's SDK carries
  those, and its updates through `cera-upstream`), and Cera's other writes, which cannot be undone or need a paid plan
  (a calendar made, contact groups), checked by hand against the lab accounts so far. Which SDK revisions to follow
  (`third_party/README.md`): Cera stays on 2ecb794 (`main`, 2026-06-24, newer than the last tag) until a tag newer than
  it appears.
- **Caching: the store fills a little ahead** (docs/design/caching.md; steps 1, 2, 3 and 5 built). Step 1 is checked on
  the fake Proton, not yet on the VM (both lab accounts held every card already). Left, in this order, each counted in
  `tests/core/requests.rs`: 4. the refresh indicator (`states::Updating`), left: the Contacts card's; 6. **a cap on
  kept bodies** (2 GB an account, oldest message first, never a draft's or the outbox's), only once the stores are
  measured on real use to need it. Also left for step 1: a fill when an account is added while Cera runs (today, the
  next start), and Preferences showing how many cards are kept, if wanted.
- **The Mac check from Linux:** whether a C cross toolchain for `aarch64-apple-darwin` is worth having in the gate, or
  the Mac's own build is the check. So far the Mac's own build is the check: `mac/build-rust.sh test` there, about 4
  minutes.

### Cera for AI agents (MCP)

Built on GNOME and the Mac, off until switched on (ARCHITECTURE.md, "Cera for AI agents"; DESIGN.md the page). Left:
- The agents' screenshot tool is refused while an account is hidden from agents; it is to work whenever agents are
  allowed (the maintainer, 2027-01-01: "It's the users responsibility if it is enabled. We should not restrict
  functionality"): drop Needs::EveryAccount from screenshot, with its test.
- **Act, as two modes** (the maintainer, 2026-12-30; low priority, planned in when it makes sense): what an agent may
  do is one choice, **Read Only** (the default, and all there is today) or **Ask Before Each Change**: an agent may then
  ask to send, move, delete, answer or change anything, and each ask is shown in the app for the person to allow or
  refuse before it goes; nothing but reading ever happens without that yes, since an agent that reads mail and can
  send is a path for prompt injection (Vox Nubis's design: a confirmation per act, its own limits, an activity list).
  Its tools read the core's command table (`cera_core::commands`), as Go To and the menus do.
- **Interface, moving about:** going to a place, opening a message or a day, answering once the window has settled
  (Verso's `navigate`, `open_photo`), for checking the windows without synthetic input. Each start of a window's own
  fetch counts as the person's click would, through the same gate.
- **Read, what is left:** a search the store cannot answer asked of Proton (one click a page, through the gate); a
  whole conversation in one call; each tool's cost in clicks calibrated in the lab against the web app's requests for
  the same step, and the budget's own numbers (`Budget::default()`, a first choice) with them.
- **To check on the VM:** `cera --mcp` starting Cera with no window; the page's rows and Copy clicked through; the
  Flatpak's socket shared between its sandboxes.

### After the basics

In this order, once Mail, Calendar and Contacts work on both apps (the maintainer, 2026-12-26):
1. **Contacts and calendars synced one way into Proton** (built on GNOME and the Mac; ARCHITECTURE.md, "Contacts in
   from the system" and "Calendars in from the system", the rules of `docs/design/system-calendars.md`). Left: KDE
   Plasma's Akonadi; on the Mac, following EventKit's and Contacts' changes as they happen, as GNOME follows EDS's,
   where the Mac still runs every 15 minutes (W31P4).
2. **The system's calendar, opt-in:** built into EDS (GNOME's top bar) and on the Mac; Akonadi (Plasma's clock) is
   left, off by default, per calendar (ARCHITECTURE.md, "The system's calendars and contacts").
3. **The rest of syncing with the system's own:** contacts and calendars out from Proton, two-way designed before it
   is built.
4. **Spike: Vox Nubis as a provider of the event card's Add Video Call menu:** one provider interface, Proton Meet
   first, on the family's channel (docs/design/goto-apps.md); Vox Nubis making a Nextcloud Talk conversation with its
   own login and returning its link to Cera's card, on GNOME and the Mac, with the Flatpak cost; a report for the
   maintainer before anything is built. Work in Cera and Vox Nubis both.

### Releases, the icon and the website

The pattern is AGENTS.md, "Versioning", and the `release` skill.
- **On an update,** a running Cera restarts as the new version (ARCHITECTURE.md, "Restarting for an update"). Left:
  the Flatpak (the portal's update monitor and `Spawn`, as Vox Nubis does); a running Cera restarting as the new
  version after an upgrade.
- **The page** (`site/`, DESIGN.md, "The website"). Left: GitHub Pages turned on for the repository once `gh-pages`
  exists (Settings, Pages, the branch `gh-pages`, as Vox Nubis's); its pictures of Mail (`linux-mail`: the merged
  inbox beside an open conversation), Contacts (`linux-contacts`: two accounts' contacts, a card open) and search
  (`linux-search`: results from this computer and from Proton), taken on the lab VM at 2x with no address showing,
  and `-dark` twins.
- **The website brought up to date for the Mac going public:** new pictures and new text where needed on
  jakob.hviid.phd/cera (site/, DESIGN.md "The website"), for the features built since and the new designs on both
  platforms (the Mac after its redesign); the Mac shown as it is, no longer as coming. Before or with the Mac's first
  stable release. Publishing the page is an outward act: a grant then. Flatpak impact: none.
- Left: the packaging matrix on other distributions (Vox Nubis's `lab/packaging/`).
- **The app icon** (DESIGN.md, "The icon"; `linux/packaging/icons/draw.py`, `mac/make-icons.py`). Left: on GNOME, the
  dash and the app grid in the Flatpak, which only a VM with it can show; on the Mac, seeing the Dock, ⌘Tab, Login
  Items, notifications and the menu bar's key badge at 1x on the VM.

### To check

**On the lab accounts:** opening a message marks it read at Proton, and triage moves mail. Put the lab mail back as
found afterwards (`cera-dev threads <account>` marks unread with `*`; `cera-dev act-thread <account> 1 unread <id>`),
so the next round starts from the same 23 unread conversations (Jane's 9 and John's 14, every one unread), no folders
or labels, and Archive, Spam and Trash empty.

- **A keyring that locks while Cera runs:** the session key is now read from the keyring once, at the start, and held
  in memory (ARCHITECTURE.md, "Using the SDK"), to check on the GNOME VM that an account's calendars then read rather
  than failing with "No user secret found".
- **The Mac's integration, under real input** (11C; synthetic input on the VM did not reach these): a click on a
  Spotlight result opening its item in its app, and Spotlight's own search finding the three kinds; the Shortcuts app
  running Cera's intents and a real Focus using Show Accounts with two accounts; the Settings toolbar's overflow menu
  ("»": Privacy and Security, AI Agents). Find a way to drive them (another input tool, or the accessibility API)
  before the Mac's first beta. Later, with message zoom and Quote More served on the Mac, ⌘+, ⌘− and ⌘' on a Danish
  keyboard.
- **After a drag from the Mac's Contacts list, the first click in another window brought Contacts forward** (10G2,
  test VM 2, synthetic clicks only): check it with a real pointer.
- **The Mac Calendar's marks and gestures not seen on the VM** (MH): the declined, Maybe, unanswered, offline and
  refused tiles and ⌥⌘-click Show Only (on a lab account with a second calendar and invitations), pinch zoom on a real
  trackpad, VoiceOver over the grid and a notification's click opening its event (VoiceOver needs a setup the VM's
  rules forbid), and a secondary zone shown once MG2's picker exists.
- **Show in Calendar and Join from Mail's invitation card on the Mac** (10G3, not checked on the VM).
- **`ind-cera-gnome-1` holds an old tarball install** in tester's `~/.local` (the plain "Cera" entry) with the old
  icon: remove it or reinstall, so it is not taken for the new one.
- **A popover measures about a fifth short before it is first shown** (GTK 4.22, met with the message menu): any side
  or size chosen for a popover before it opens must allow for it (the message menu keeps the shown to measured ratio
  for its next open).
- **Settings on the Mac, not seen live** (9A): the Open at Login offer after a sign-in; a real Sign Out (a throwaway
  account, never lab A's); a Proton setting written on a live account; the guard's word; Return in an account's Name
  field (it kept the name only on leaving the tab under synthetic input); Keep Running off; the menu bar item's
  Settings… on a build with all of wave 9; the notification permission after a first sign-in; a Reminders or
  Invitations switch reaching a running notice.
- **The menu bar item, not seen live** (9B): the sign-in and offline icon states, the Join, invitations and tomorrow
  rows, and the icon at 1x.
- **A Developer ID profile after a new capability** (8E): `mac/release-profile.py make` does not redo an existing
  profile, so a capability turned on later needs a regenerate step.
- **The Mac's frame on the test VMs** (8B): the Dev build's Dock icon showed as a blank square on test VM 2 (perhaps
  the VM's icon cache); VM 2's notifications list "Login Item Added" for Cera and for Cera Dev, so look in Login Items
  that neither is left registered. Live: an account Proton signs out, seen at once on the Mac (tested only on the
  fake), and the sign-in page's nine-minute end. Login Items cannot be read on a VM without osascript or sudo, so it
  stays unread and said.
- **Two seen in 7D's sweep, not confirmed:** a new event made by a drag may take its colour (`calendar/drag.rs`,
  `new_colour`) from another calendar than the one `new_event_calendar` picks; the conversation's head time
  (`conversation.rs`, `when`) may ignore the 12-hour clock.
- **The reading pane's header bar cut off on KDE Plasma after a login start** (seen on `ind-cera-kde-1`, not fixed):
  Mail made hidden by `cera --background` and shown later (`cera --mail`, the tray) at 1050 pixels kept Move to, Label
  As and Snooze in the bar, and Plasma's close button was cut off at the window's edge; a window shown at once fits
  (`header_fit.rs` measures the bar when it maps). Find why the narrow breakpoint does not apply there.
- **Shortcuts Outside Cera with a real keyboard** (ARCHITECTURE.md, "Shortcuts Outside Cera"): the keys were checked
  with synthetic input only (on Plasma 6.8 after a later Set… and three restarts, on GNOME 50 after a Set… that took a
  new session and a restart). Whether a real Meta+K reaches Cera on Plasma (a first try, before the fix, opened
  KRunner), and whether a key survives Cera's restart once a person has changed it in System Settings.
- Go To from anywhere and its shortcuts in a built Flatpak (the portal knows the app's ID there; not yet tried).
- Proton's rate limits for the event loop with several accounts.
- **Proton Meet where an account may not use it** (the maintainer, 2026-12-27: fine for now): the web calendar offers
  Add Proton Meet Link and the automatic link only where the account's organization allows Meet (its allowed products
  and Meet's feature flags, `useProtonMeetIntegration.ts`). Cera reads neither, so such an account is shown Proton's
  refusal when the meeting is made. Check with an organization's account what Proton answers, and whether the button
  should hide instead.
- Message bodies and the GPU (ARCHITECTURE.md, "Linux") on the setups the lab lacks: only `CERA_WEBKIT_GPU=on` needs
  checking on other GPUs now, including NVIDIA's proprietary driver, a laptop with two GPUs or a remote desktop
  session.
- Whether WebKitGTK 6 can refuse every network load for a message body while serving Cera's own scheme.
- The alarms endpoint (`calendar/v1/{id}/alarms`) with a lab account: its fields recorded
  (`tests/contract/calendar-alarms.json`: `Occurrence`, `EventOccurrence`, `Trigger`, `Action`), and the alarm changes
  in a calendar's change log seen (an alarm comes a moment after its event, as a `CalendarAlarms` create; none is
  deleted with its event). Proton gives an alarm only for an event's next occurrence near at hand (`cera-dev alarms`: a
  monthly series gave its next occurrence's alarm alone, an event three months ahead none). Left: that `Occurrence`
  keeps the trigger on the clock across a change to summer time, which can be seen only in the days before one (the
  next, 28 March 2027); Cera takes the occurrence's start from `EventOccurrence` and works it out
  (`cera_calendar::alarms`) only without one.
- Contact groups against Proton: needs an account with a paid Mail plan (the lab's are free); the label calls'
  answers' shape is assumed from the web app, which reads none of it.
- What Proton's web composer (RoosterJS) actually writes in a draft, with a lab account: if its paragraphs carry spans
  of the default font or list items hold `<div>`s, the composer's model keeps them as blocks it cannot edit, and its
  reading should widen to them.
- `get_attachment` in the Mac's sandbox is watched, nothing to build until met.
- The design's unverified points (DESIGN.md, "Facts this design rests on"), before what rests on them is built:
  - on the macOS 27 VM: Mail's keys Apple's pages do not list (⌘1 to ⌘9, ⌃⌘1 to ⌃⌘9, ⌥⌘F, ⇧⌘L, ⇧⌘H, ⌥⌘U, ⌥⌘C) and
    Calendar.app's ⌥⌘N; whether SwiftUI lets the composer's text view take ⌘K before Go To; where Mail puts its
    category buttons; whether Mail posts communication notifications;
  - the keys `docs/shortcuts.md` marks unverified: Mail's, Calendar.app's and Finder's keys read in their menus on the
    macOS 27 VM; whether macOS 27 takes ⌃1 to ⌃4 (Mission Control) and ⌃⌘↓, ⌃⌘↑, ⌃⌘H; the Ctrl+Alt letters on the
    Fedora GNOME and Plasma VMs; the punctuation keys (Ctrl+', Ctrl+?, brackets) on a Danish input source on the Mac;
  - on GNOME 50: whether it honours the notification portal's hint to hide content on the lock screen; whether
    Ctrl+Alt+I and Shift+Alt+arrows are free in GNOME Shell and Plasma;
  - on Plasma: whether its clock reads Akonadi's events through its events plugin; the Flatpak permissions Akonadi
    needs; in a Flatpak on GNOME, that `--talk-name=org.gnome.evolution.dataserver.Sources5` is enough for the mirror
    (the files are in the app's own data folder, which EDS outside the sandbox reads by its real path);
  - in the SDK and Proton's API: whether Proton keeps working hours and a default event length per calendar; where
    Proton's apps show mail waiting to be sent.

## Live checks

The lab accounts are free and get no mail from outside Proton, so these are built and tested against the fake Proton
but never run against Proton itself. The maintainer checks them on their own paid account with a beta (the
maintainer, 2026-12-28). An agent adds a line here whenever a feature can only be checked that way, and takes it off
once it is checked.

- **Meet's hardware codecs on a real GPU** (W27P1): Intel or AMD through va, NVIDIA through nvcodec; the probe's table
  and a meeting sending VP9 or H.264 from hardware. The lab's VMs have no GPU, so W27P1 saw software only.
- **Meet on real hardware, with W27P2:** GNOME's VP9 decoded on an Intel, AMD or NVIDIA GPU; on a real Mac with a
  microphone and speakers, Echo Cancellation on and off heard in a call; VP9 from another client decoded on the Mac's
  media engine (Proton's VP9 flag on); the VP8 backup from the Mac to a client without H.264.
- **The tarball with the echo canceller built in and the Flatpak with the llvm22 extension** (W27P1): each built once
  and run in a meeting between the lab accounts (an agent's check, at the next release build).
- **"This and following" on a Google calendar in GNOME's Online Accounts** (W25P1): how EDS's Google backend writes the
  split, seen on the local and CalDAV backends only (they cut the old series by `COUNT` and make a new one under a new
  UID), since Google needs a person's own account.
- **Find a Time on a paid plan** (W25P2): the line in GNOME's event pane and on the Mac's event card, with real busy
  slots; seen only on the fake Proton and with canned slots, the lab accounts being free.
- **The first beta's findings**, each fixed or decided since: the selection staying in place after a move, delete or
  archive (no jump to the top); the message's text zoom growing its box, not only the text inside it; a reply sent
  showing in its conversation at once, a pop-out's too; a reply's background the window's own; Go To one list in every
  window (built on GNOME; left: the composer's recipient menu and the event popover's own layout still in their own
  order, the Mac); the tray icon telling new mail at a glance, and its click showing what it should with no second
  step.
- **Busy Times and Show others when I'm busy on a paid plan** (E6 on GNOME, FE on the Mac): the invitees' busy slots on
  the grid in Day and Week, each person's dot and Availability unknown, the one entitlements read and the busy-schedule
  counts, and the Calendar Settings switch writing MakesUserBusy (checked on the fake only; the lab accounts are free);
  on the Mac, the busy blocks W21P7 drew on the grid as GNOME draws them; Show or Hide Busy Times per person and the
  card's dots (W21P4); the Mac's card rows and Show or Hide per person (W22P6).
- **The Mac composer's booking link** (MF, W22P2): Insert's booking link, which needs a booking page (a paid plan).
- **The Mac's Meet window** (MN5): a real camera, microphone and speakers (the VMs have none); the camera prompt's app
  name; the speaking outline; the waiting room against a paid room.
- **The Flatpak's camera and microphone in a meeting** (W22P4): the Camera portal's prompt and a real camera and
  microphone (the GNOME VMs have neither).
- **A person's Files From Them** (W22P5): a file row seen from a sender outside the lab accounts (between the lab
  accounts every file comes from a My Card).
- **The Mac's Meet devices** (MN8): a real camera, and choosing between several real microphones and speakers; the
  refused camera's line (the VMs have no camera).
- **GNOME's Meet window** (MN4): the waiting room against a paid room (a guest asking, the host admitting and
  denying); the window with a real camera, microphone and speakers on GNOME (the VMs have none).
- **Booking pages on the Mac** (MI): made, edited, copied and deleted from Cera Calendar's sidebar, the booked mark and
  "Booked through…" line on an event booked through one, and Delete in the booking page's dialog (FM2) (a paid plan;
  checked on the fake only).
- **Trust This Key** (GD on GNOME; the Mac with ME): on mail from outside Proton from a PGP sender whose key is
  published (WKD or KOO), the lock's popover offers Trust This Key; trusted, the key is pinned in the sender's contact
  (made in one request if none), and Undo takes it back.
- **The Mac's mail rules and Proton's settings** (MG2): the Sieve editor, Apply to Existing Mail, the auto-reply (a paid
  plan), unblocking a sender, Search Message Content's progress with Pause and Resume, and a Secondary Time Zone picked
  and written (the lab account has no way back to none, so not tried there).
- **EventKit's local source with iCloud on** (MP): on a Mac with iCloud's calendars on, "On My Mac" is still offered, so
  the mirror (MP2) has a place that is not iCloud's (the test VMs have no iCloud).
- **A start after a day away** (GT, patch 0033): on the next beta, on Mac test VM 1 with its kept session after a day
  or more, the first minute asks each label counter and `core/v4/settings` once; the rest of that minute is the event
  pages, new mail by ID with its fetch ahead, and the calendar's changed events (2.5.0 asked about 205).
- **Calendar sharing** (2B): Share… with a Proton user and by link, the invitation accepted, a link's access changed
  and revoked; then, as the one it was shared with (read-only and with Edit), Calendar Settings… changing its name,
  colour, description and notifications, the owner's own unchanged (seen on the VM on a subscription and a holiday
  calendar, which follow the same rules, as the lab's free accounts cannot share).
- **A note with an answer** (EV3c): one written in Proton's web calendar shows in Cera, and one sent from Cera shows on
  the web (the lab's accounts show it between themselves only).
- **Snooze's Custom…** (1B) and **Schedule Send's Custom…**: times picked on a paid plan, on GNOME and the Mac (10C).
  Typed times (TT1, TT2): a typed Snooze time (`fri 14:30`, `2 timer`, `3 days at 10`) sent on a paid plan comes back
  at that minute, and GNOME's Snooze and Schedule Send Custom… dialogs with a typed time (the lab's free accounts reach
  Expiration's only).
- **Contact groups** (4B on GNOME; the Mac's 10F and 10F2): New Group…, Rename… and Delete Group…; Add to Group… for
  several contacts and its Undo; a contact dropped on a group; the card's Add to Group and Remove from Group; a merge of
  contacts in groups keeping them. Each is tested against the fake Proton only, the lab accounts being free.
- **Mail from outside Proton:** Report Phishing and Unsubscribe on a real message (1B; a report goes to Proton for
  good), a phishing verdict's notice, remote content blocked and loaded, the lock line on outside mail.
- **Reply All in a message's head:** the button is live only where a message has someone besides its sender and the
  account's own addresses, which two lab accounts cannot make (a third person is needed); tested on the core's rule
  and the widgets, and seen dimmed on the VM. Check it on a message to several people.
- **Pictures from Gravatar and Libravatar:** with Preferences, Privacy and Security, Pictures From Gravatar and
  Libravatar on, a second message from an outside sender who keeps a Gravatar (at Gmail, say) shows their picture
  plainly, without the verified mark, a while after it arrives; the first shows initials; turning it off brings the
  initials back. The lab's mail is all from Proton's domains, which ask nothing, so it was seen on the VM only as the
  switch and its words, with no request to Libravatar; the picture is tested on a fake Libravatar
  (`tests/core/avatars.rs`).
- **Website icons on the list:** a second message from a shop one has had mail from (deltahub.io, proshop.dk, ewii.dk,
  ikea.dk, proteingiganten.dk, balolo.de) shows its site's icon, plainly, within the fill's twenty minutes; turning
  Preferences, Privacy and Security, Website Icons off brings the initials back. The search was run on the lab account
  for those domains (`cera-dev website-icon`, each found) and the rows are tested on the fake Proton and a fake web,
  but the lab gets no outside mail, so the list with them was not seen.
- **EWII's picture:** a long-time sender is now known by its newest earlier mail, every known domain's icon is
  searched, and a "none" kept under earlier rules is asked once more. If EWII still shows initials,
  `CERA_LOG=info,cera_core::senders=debug,cera_core::site_icons=debug cera`, then
  `grep 'org="ewii.dk"' ~/.cache/cera/logs/cera.log` names the step that decided it (`cera-dev why-picture` the same).
- **Invitations from outside Proton** (1E): answered with a choice of calendar, and a reply from an outside attendee
  applied to the event.
- **Content search on a large mailbox** (2E and the index by default): the fill's pace, Pause, a word in every message.
- **Booking pages** (4C on GNOME): a page made in Cera (weekly times, a Proton Meet link, a minimum notice, conflicts
  checked) opening at its link in a browser with the same words and times; a page made in the web calendar listed, its
  link copied, edited in Cera and still opening; a page of single dates shown read-only in its dates; deleted; a second
  page on a one-page plan (Mail Plus) refused in Proton's words, the dialog kept; a time booked through it arriving
  with its mark and the popover's line; Insert ▸ Booking Link sent and opening; the list's and a page's shapes recorded
  (`cera-dev booking-pages <account> record`, and the `calendar-booking-page` probe of `cera-dev contract`). Each is
  tested against the fake Proton only, the lab accounts being free (a free plan lists none and may make none).

## Unsteady tests

Each passes alone and has failed in a gate while other agents built on the machine. A test that fails only under load
measures by time: it is fixed by what it measures (a signal from the code that its work is done, a clock the test
drives), never by a longer wait or a looser bound (the maintainer, 2026-12-31). A test fixed leaves this list.

- `cera-dev` panicked "task 64 was cancelled" after `update-event` once (2026-12-29, an agent's run): not reproduced
  offline, and no join of a task in Cera's path; needs the panic's backtrace from the next time (`RUST_BACKTRACE=1`);
  `cera-dev` prints a backtrace with every panic since W23P1. It waits for that backtrace.
- `views::a_feed_says_a_page_is_asked_until_it_comes` (cera-core): failed once in W27P2's gate under load, passed alone
  three times and in the next two gates (2027-01-02).
- `preview_player::a_sound_in_memory_plays_seeks_and_ends` (linux/cera, W27P3; W34P1 takes it): the "played to its end"
  assert timed out at 20 s in W30P1's gate, and failed once in three runs alone in the toolbox (2027-01-02), so it is
  not load alone: a test that waits on the player's clock, to be driven by a signal of its end.
