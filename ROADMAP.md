# ROADMAP

Only what is left: to build, to check, and waiting for the maintainer. Finished work leaves this file (git's history
keeps it). `python3 tools/roadmap-open.py` lists every open item in it, and `--diff BEFORE AFTER` the ones a change
took out, so a cleanup can show nothing open was lost.

## Where things stand, and what is next (2027-01-01)

**Built:** on GNOME, the whole app, and the events overhaul but Busy Times (E6). On the Mac, three apps (Cera Mail,
Cera Calendar, Cera Contacts) over one core process, caught up with GNOME but for MK, which is split into FM3, FM1 and
FM2. docs/parity.md counts what each platform has; DESIGN.md and ARCHITECTURE.md say how it looks and how it is built.

**Released:** stable 2.4.0 (2026-12-30), GNOME's tarball and Flatpak; on beta 2.5.0 (build 202612312139,
2026-12-31), the first with the Mac's notarised disk image beside GNOME's, from one build. The next release is
`ci/release.sh build`, the VM checks, then `publish BUILD beta` once the maintainer says so (the `release` skill).

**Next, in order:**
1. The found work's next waves ("The found work's next waves"): FP and FC, and FM3, the Mac revamp's first part; then
   FM1 and FM2, the revamp's rest (high priority: in before the Mac's first stable release, D-0049), with FI and E6 in
   the slots beside them.
2. What is left of the request tests ("Request tests: what is left"), with FC and FI.
3. The live checks with a beta ("For the maintainer to check live").
4. Meet's native packages, MN4 to MN7 ("Proton Meet inside Cera"), in the slots the first release's packages leave.
5. What built work left, in its feature's section below (the first steps, M1, GNOME's packages, M2, After the basics,
   M3), planned into packages of related work when it suits.

**Left of the first steps** (each through the gate, on the VM, its docs and `docs/parity.md` in the same commit):
1. **Contacts on GNOME:** left are groups as Go To rows and the name's parts and each field's type; to
   check live: joining a group on a paid plan (the lab accounts are free).
2. **The tray on GNOME** (DESIGN.md, "The tray and the menu bar item"): the menu's "Not updated since 14:05", dimmed
   while the background poll is held back, is unseen on the VM (2026-12-28). Left, in this order: the Colour Icon's look
   on a light top bar (on KDE Plasma's panel it keeps its colours, seen 2026-12-29), and to check: a real login start,
   the Invitations line live, the offline fade (the SDK's network monitor has been seen to say offline while reads
   worked), and the tray's sign-in and offline lines live, with the amber disc from Cera itself (seen on Plasma through
   a stand-in item only, since a lab account is never signed out for a check).

**Found on the VM (2026-12-28), left:** a keyring that locks while Cera runs: the session key is now read from the
keyring once, at the start, and held in memory (ARCHITECTURE.md, "Using the SDK"), to check on the GNOME VM that an
account's calendars then read rather than failing with "No user secret found".

**Before testing on the lab accounts:** opening a message marks it read at Proton, and triage moves mail. Put the lab
mail back as found afterwards (`cera-dev threads <account>` marks unread with `*`; `cera-dev act-thread <account> 1
unread <id>`), so the next round starts from the same 23 unread conversations (Jane's 9 and John's 14, every one
unread), no folders or labels, and Archive, Spam and Trash empty.

## Found, to fix (recorded, then planned into packages)

- **The Mac apps as built look like a mess** (the maintainer, 2027-01-01, D-0048): "right now it looks like a mess with things just thrown in, but little consideration for moden design and design guidelines other thatn what was explicitly mentioned in the design. it's as if critical thinking was disabled during the building of it." They "will soon need a redesign to make it more modern", on the Mac's direction (D-0047 when settled). Planned: the Mac revamp (D-0049) in FM3, FM1 and FM2.
- **A stale pointer in code:** `shared/cera-core/src/contacts/bond/backup.rs` points to ROADMAP.md's "A backup first, of every account in the bond", which is gone; its design is DESIGN.md's Sync entry. Point it there with the next package in the core's contacts (FM2's core part).

Defects found in use or review are written here first, each with where it is and how it shows, and built in planned
packages of related fixes, never one agent per defect (maintainer, 2026-12-29). A package leaves this list when merged.

**From the maintainer's use of 2.5.0 (build 202612312139), approved to fix (maintainer, 2027-01-01), to plan into a
package when it suits:**
- **The Sync page repeats whole sections for each account on GNOME.** With two accounts, Serve to Other Apps shows
  twice, heading, description and all, one group per account ("Private", then "Work"), so many accounts make the page
  absurdly long. Wanted: one section, with each account a row or area inside it. The agent picks the right fix
  (shape and where the layout's rule lives: the core's `settings_page` forms, GNOME's `preferences/sync.rs`), checks
  the page's other per-account sections the same way, and the Mac's Sync page for the same fault. Seen in the same
  screenshot (the orchestrator): the "both ways" tag sits inside the description's text ("Only both ways apps"),
  squeezed between its lines.
- **Window at Launch goes** (maintainer, 2027-01-01, approved): every launcher already names its window (`cera
  --mail`, `--calendar`, `--contacts`, and their actions), and on the Mac each app opens its own, so the setting
  decides only a bare `cera`. Remove the row from Preferences, General (and from `settings_rows`, DESIGN.md and
  docs/parity.md, its Mac row included); a start with nothing to restore and no window asked for opens Mail; the
  windows open at quit still come back first; a kept value is ignored. Built with the Sync page's fix, both in
  GNOME's Preferences.


**From EV3d (the calendar in Mail, merged 2026-12-31), small:** a list row is named when the list is read, so a calendar-store change renames it only at the next
read (a row whose event was not there yet is retried after 60 s); the answer notice says "answered" without which
answer; Proton's subjects in other languages stay generic.

**From 10E2 (the Mac's calendars' sheets, merged 2026-12-31):** on test VM 2 the first keys typed into a sheet opened from the File menu once went to the window behind it (a Space
pressed "+"), not seen again; Delete Calendar…'s Open in Browser, followed by a sign-in on Proton's page, lands on the
web calendar's view rather than the calendar's settings (to check with a web session already signed in).

**Found 2026-12-31 (the orchestrator, answering the maintainer):** DESIGN.md's Join Meeting names Webex among the
services, but `cera_calendar::links` recognises only Proton Meet, Zoom, Google Meet, Teams and Slack huddles, so an
event with a Webex link shows no Join: built with *Meeting links* ("After the basics").

**From 10E3 (the Mac's Calendar, part 3, merged 2026-12-31), left by MI:** events found by search have no Open in
their Go To level, and the zone picker's rows show a ⌘ icon (Go To's files, with MD or MR); GNOME's zone page does not
call the core's `zone_moved`; the Invitations popover's rows carry no note, the core giving none, and GNOME has none
either (a design question for the maintainer before it is built); minor: the inspector widens with a long repeat
label, and the empty time stays drawn after a paste.

**From MI (the Mac's Calendar events and booking pages, merged 2026-12-31, wire protocol 32):** "Invitees" is said
in the Mac's pane only, not yet in its alert ("Send Update to 3 Invitees"), Email Attendees… or the person popover;
`found::short_day` (English `strftime`) still feeds the Invitations rows and `found::when_words`; Show Message
selects only Inbox messages, since the Mac's Mail list opens only `all:inbox` (with MB); the booking page's dialog
has no Delete button, only the row's menu (which asks first): GNOME's dialog is the reference.

**From 9C (the Mac's notifications, 2026-12-30), small:** a later run of the core does not withdraw an earlier run's
mail notices once the mail is read elsewhere; the Dev build's notices show a blank square for the icon (8D's icon
not found); the menu bar's "Post a Test Notification" row is to go.

**From EV1b (the events flow's defects, merged 2026-12-30):**
- **A zone in the sentence** ("call with Ann 15:00 New York", R8's last line): later, with a pick for a city name
  that is more than one place.
- **Save Contacts In's chosen account winning over the account met** has no core test yet (unit tests cover the
  order); `FakeProton::with_user` (S1) now gives each fake its own user id, so one can be written.
- **The event's card in Day, to check on the VM** (found with Linux batch 5, 2026-12-31, which fixed the new event's
  card closing for want of room, `placeholder::point`): for an event that spans the grid the card opens below, and for
  a mid-day event in an 800 px tall window there may be room neither below nor above for its height, so GTK would
  close it as it closed the new event's card. If so, place it over the tile's right part as the new event's card is.
- **From MN2 (native Meet, merged 2026-12-31):** Proton's Meet core (1.3.11, `fetch_access_token`) sends the joining
  name in the clear (`DisplayName`) beside `EncryptedDisplayName` when it asks for the call's token: Proton's, to
  report or patch with MN4.
- **From MH (the Mac's Calendar grid, merged 2026-12-31):** plain ⌃⌘= does not zoom in on a US keyboard, only ⌃⌘⇧= (`+` is
  unshifted on a Danish one).
- **From MA (the Mac's Mail sidebar, merged 2026-12-31), with MB:** Go To's New Folder… left out on the Mac; the Next event row can
  come up to a minute after the core starts (it follows the menu bar summary's tick); the account's problem mark is
  built but not seen live (the VM could not be taken offline).
- **From MC (Go To on the Mac's selection, merged 2026-12-31, wire protocol 31):** a list row showed no label chip
  after Label As though the core had the label (seen once on test VM 2; MB's row height likely fixes it, to see on a VM with MB2); Reply All from Go To on a message
  with no one else on it is refused as "not served" rather than left out or dimmed; `snooze fri 14` typed whole in Go
  To and a viewer window's selection in Go To are built (MD), to see on a VM.
- **From MG1 (the Mac's Settings and accounts, merged 2027-01-01, wire protocol 33):** on a VM: Sync with both lab accounts, ⌘Z
  after a move in Mail, Chosen Folders with real folders.
- **From MB (the Mac's Mail list, merged 2027-01-01, wire protocol 36):** on a Mac VM, Compact and Relaxed, Back to the List and the
  label chip after Label As (MB2's VM check).
- **From MF (the Mac's composer, merged 2027-01-01, wire protocol 34):** tokens dragged between fields (MM); undo after an automatic link; a kept signature once drawn twice after a few
  edits (test VM 2); Show Contact, the booking link (a paid plan) and spelling not yet seen on a VM.
- **From MD (the Mac's Mail search, merged 2027-01-01, wire protocol 37):** No Results' Search All Mailboxes on the
  Mac (the list's file, with the next Mac list package); the triage keys, Reply and the pickers acting on a message
  opened from the suggestions, and the focus going to it (GNOME has both; with ME); a person's Show Mail (`act:show-mail`) opening Mail's search
  (`Route::Search`, with ME's person Go To level). To check: in Sent, search results show the sender where the Sent
  list shows the recipients (compare with GNOME). On a VM: message mode's card from Calendar and Contacts, `snooze fri
  14` in Go To, Go To over a viewer window, ⌫ taking the last chip off. Search results are not filtered or sorted, as
  DESIGN.md has it.
- **From MR (the frame, merged 2027-01-01, wire protocol 43):** on a Mac VM, the "Updating…" spinner's look in the
  title bar (shown about half a second, and the notification banner covers the corner), and Calendar's ⌥⌘R pressed
  (only the View menu's Refresh was seen to run).
- **From MV (New Viewer Window and tabs on the Mac, merged 2027-01-01, wire protocol 44):** the search field, Go To's
  card and the place menus' sheets are the app's, not a window's, so their results show in the front window; Forward
  as Attachment is not handled in a viewer's Message menu.
- **From MP (the system's contacts and the local DAV server on the Mac, merged 2027-01-01):** GNOME's Contacts from
  the System still runs its own sync (`linux/cera/src/system_contacts.rs`); it should run on the core's
  `system_contacts::Runner`, as the Mac does (the state and words are shared already). On a Mac VM: Contacts from the
  System syncing a test card made in On My Mac into lab account A (made, changed, deleted), then the copy of the VM
  user's own card deleted through Cera Contacts; Contacts.app's CardDAV account against the local server. The build
  Mac: a Dev build's nested apps come back in Launch Services seconds after `ci/mac.sh audit --clean`.
- **From MB2 (Favorites and Colour on the Mac, merged 2027-01-01, wire protocol 39):** to decide: the Mac draws the Favorites heading always (it is the drop target), or another empty state. On a Mac VM: a
  place dropped between two Favorites, a Favorite dragged within them, the Colour swatches on a folder or label row
  (the lab accounts have none: make one, then delete it), ⌃⌘1 itself, the "N Selected" pane's buttons, the
  list's subtitle count following the sidebar, Move Up and Move Down in a Favorite's row menu, Move to… with the
  Favorites first, and the Favorites section and its heading's tooltip beside GNOME's (GF).
- **From MG3 (Sync and Folders and Labels on the Mac, merged 2027-01-01):** the Settings window is about 350 points
  high, so the Sync preview and the Folders list scroll in its sheets (make it taller, or size a sheet to its
  content); after Main Contacts Account changes, the Copy Contacts To rows show only after the 30-second look (the
  change should ring the page's read at once, seen on test VM 2); the "Just Now" result row stays until the next act
  or the look; Inherit Color from Parent Folder is a note while folder colours are off where GNOME dims it; a new
  place's colour offers "Automatic" beside Proton's twenty, which GNOME lacks; the Sync page lacks GNOME's drawing of
  the accounts with arrows. GNOME's Preferences to draw the core's `rules::copy` and `rules::places` forms, so the
  last duplicate layout goes. On a VM with both lab accounts: moving and deleting what was added outside, in Sync, and
  the label editor in Folders and Labels.
- **From MI2 (Recent Mail and Upcoming Events on the card, merged 2027-01-01, wire protocol 41):** the Mac's person
  inspector (ME) draws its Recent Mail and Upcoming Events from `cera_core::person_lists`, as DESIGN.md says; the
  Mac's Show All Mail waits on `show-mail` in `mac_menus::CARD_ACTS`; on test VM 2, the Mac card's lists read again
  at once on a mail or event change.
- **From MG2 (the Mac's mail rules and Proton's settings, merged 2027-01-01, wire protocol 40):** Search Message Content's
  progress on the Mac follows the window's 30-second look, not GNOME's 2 seconds.
- **The Mac build's warnings** (the maintainer, 2026-12-31: warnings mean something is wrong; Linux has none, clippy
  runs with `-D warnings`): in 2.5.0's build, `mac/Calendar/CalendarGrid.swift:750` calls the main actor's `press` and
  `grid` from VoiceOver's non-isolated `accessibilityPerformPress` (twice; an error in Swift 6: `@MainActor`); a `var`
  never changed in each of the three Intents files; the linker's `__eh_frame section too large` for the core, to look
  at. With the next Mac package; once clean, `SWIFT_TREAT_WARNINGS_AS_ERRORS` in the Mac's build, as `-D warnings` is
  Linux's (to propose to the maintainer).
- **From 10G3 (the Mac's invitation card, merged 2026-12-31):** the card does not keep its place while an answer's
  reply joins the thread above it (it moves down a row; with ME); Reply with a Note is on neither platform's Mail
  card, only in Calendar's pane (with E6 or a later events package).
- **The SDK's `get_attachment` fails in the Mac core's sandbox** ("Operation not permitted"), cause not found; it
  matters for any Mac path that still opens files through the disk (found with 10B).
- **From EV3c (the invitee, merged 2026-12-31):** Mail's invitation card does not say what an update changed, and the
  Invitations list does not show overlaps (design work, with E6 or a later events package); the Mac does not use
  `EventDragged` yet, so its invitation-copy drag needs the core's rule (`drag::event_onto`, `own_copy`; with 10G2).
- **From EV3a (the pane, merged 2026-12-30):** a person sub-page, as E4a drew it, is left.

**From 10F2 (the rest of the Mac's Contacts app, merged 2026-12-30):** Show Mail on the card (with Mail's search, MD, after
the first release); the list rows' context menu; Stop, Merge All, Done and OK are still Swift's words, to come
from the core as the rest do; "Not Now" on an import's retry keeps the core's import session until a restart; Mail's
and Calendar's `Window` scenes show no File menu (Contacts needed `CoreMenu(key: "file")`): check and fix with 10B
and 10D; Login Items not read on VM 2 without sudo, so Open at Login being off after a check is unconfirmed: find a
way to read it; `cera-core` took `#![recursion_limit = "256"]` for the Mac's rustc (the DAV write's future).

**From the maintainer's use of 2.4.0 (build 202612301246), left after Linux batch 3 (merged 2026-12-30):**
- **Signature in Replies and Forwards: not reproduced.** With a rich signature on lab A, a reply and an inline reply
  both began with it (`a_rich_signature_begins_a_reply_and_a_forward_whole`). Ask the maintainer which address the
  mail arrived on and whether the signature is set on that address (a reply takes that address's). Known gaps: a
  plain-text original flattens a rich signature and loses its links; unbalanced signature HTML swallows the quote.
  `cera-dev signature` and `cera-dev reply-start` show what the core starts a reply with.
- **The message's text blinks while a reply is written:** cause not found. A draft's save neither reloads nor
  restyles the other bodies and fetches nothing, and 30 frames sampled on the VM with saves running were the same.
  The leading guess is WebKitGTK repainting on a GPU path the VM lacks: to look at on real hardware.
- **"Sent from Proton Mail." shows as signature text** in a new message and a reply on lab A, whose address
  signature is empty: find where it comes from (likely the free plan's footer, Proton's, which the web app shows
  apart from the signature) and show it as Proton's web app does.

**Left of Package V, the message viewer** (reviewed 2026-12-29; V1 to V5 merged):
- Finding 15, Print: Left to check: a body with no background of its own printed in the dark style (the transformer's
  `prefers-color-scheme` colours may come on paper as light text).
- Finding 22, left on purpose unless it shows: each body is parsed four times as it opens (`paints_background`,
  `without_page_backgrounds`, `linkify`, the SDK).

**The next batch** (errors the maintainer finds in use, collected here and built together as one package when the
maintainer says; each with where it is and how it shows):
- **A calendar's own settings by kind** (built; DESIGN.md, "Get Info / Calendar Settings"). Left: "Show
  others when I'm busy", which the web calendar offers only on a plan with busy slots, waits for Cera to read the
  plan's entitlements.
- **gavekort.dk shows no website icon.** Its site answers Cera's request with an empty 202 (a bot check that wants
  a browser), and DuckDuckGo has no icon for it (404), so the fill keeps "none" a week (seen 2026-12-29 with
  `cera-dev website-icon`). Of the domains in the maintainer's report it is the one left; the others are found. Cera's
  registry (DESIGN.md, "Sender pictures", 4) is the way for a site that refuses every client but a browser. FR
  (2027-01-01) could not add it: fetching the icon posing as a browser was refused by the agent's permission check, so
  the registry's entry waits for the icon file supplied another way.
- **Vivid colours, the Mac's** (the maintainer, 2026-12-29: "both"; built on GNOME, DESIGN.md, "The calendar's
  colours"). Left: the Mac's (M3).
- **To watch: one text wanted for two things in one view.** Go To's learning is keyed by the text alone (DESIGN.md,
  "One list, everywhere"), so with a message selected in the Inbox, "unread" meaning Mark as Unread or Show Unread
  Only is learned as one of them for both. Nothing to build unless it is met in use.

### The found work's next waves (planned 2027-01-01)

Everything in "Found, to fix" above and the smaller approved work ("After the basics", Busy Times, Insert Free Times,
"Request tests: what is left", the unsteady tests), grouped by the files they touch and by what belongs together, so
each agent's start-up is spent once on one area and each merge carries a whole area. Items joined existing packages
where they fit: Meeting links rides with the invitations (the same links and Join), the drafts' requests with the
composer (the same drafts module), the small tests with the package whose tests they sit beside, and MK, which touched
every Mac window, is split into the Mac packages that already touch those windows, its shared part first. A package
takes every line above it names, and those lines leave this file when it merges; the VM checks of a window ride with
the package that touches that window. How many run at once follows the week's pace (three or four builders).

**The Mac revamp** (D-0049, approved 2027-01-01): Cera Mail, Cera Calendar, Cera Contacts and Settings redesigned on the Mac's direction (DESIGN.md, D-0047): Apple's newest guidelines for the latest macOS looked up first, controls placed as Apple's apps place them; fixes D-0048. Settings laid out like macOS's System Settings, a sidebar of pages and the page beside it (D-0050). Apple's own Mail, Calendar and Contacts may be set up with a demo account on the macOS test VMs, to study them for the design (the maintainer, 2027-01-01); the lab's two Proton accounts serve Cera's testing. High priority: in before the Mac version's first stable (public) release (the maintainer, 2027-01-01). Flatpak impact: none. Planned into the Mac packages that already touch each window: FM3 the frame and Settings (and the shared states), FM1 Cera Mail, FM2 Cera Calendar and Cera Contacts; each at Opus, high, for the design judgment; a polish item the revamp makes moot is dropped by its agent with a line in the report.

| ID | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|
| FP | **GNOME's Preferences and the contacts area** | The Sync page's sections once, each account a row or area inside, and the "both ways" tag out of the description (approved 2027-01-01); Window at Launch goes (approved 2027-01-01); GNOME drawing the core's `rules::copy` and `rules::places` forms (from MG3); GNOME's Contacts from the System on the core's `system_contacts::Runner` (from MP); GNOME's Calendars from the System on the core's `system_calendars::Runner` as the Mac's, in place of its own runner in `linux/cera/src/system_calendars.rs` (from MP2); Save Contacts In's chosen account winning, as a core test on `FakeProton::with_user` (from EV1b); the Contacts window as one account while copies are on (approved 2027-01-01, DESIGN.md, "Accounts", One contacts area): no account line on rows or the card, one Groups section, New Contact and New Group… in the main account, "Only in Work (3)" in the sidebar for a follower's own contacts with Bring In and Delete, "Copied to Work" at the sidebar's foot opening Sync; the rule in the core's contact reads | `linux/cera/src/preferences/`, `linux/cera/src/system_contacts.rs`, `linux/cera/src/system_calendars.rs`, `linux/cera/src/contacts/`, the core's `settings_page`, `settings_rows`, `contacts::area` and contacts tests | none | L | Sonnet, high |
| FC | **The composer and its drafts** | Insert ▸ Free Times… (DESIGN.md, "Calendar into a message"; the core's rule first, GNOME drawing it); "Sent from Proton Mail." shown as Proton's web app shows the free plan's footer, not as signature text (from 2.4.0's use); a draft's recipient key lookup asking `core/v4/keys/all` twice an address, guarded; the SDK drafts' key lookups and saves counted, so the quiet wait goes from the drafts' tests too, and the sign-out's trailing requests counted (from FR); New-mail notification buttons (D-0046, changed by the maintainer 2027-01-01): Mark as Read, Archive, Trash, in that order, Reply dropped, no setting; in the core's notice, so GNOME, Plasma and the Mac follow; DESIGN.md's Built notes and docs/parity.md's row "New-mail notification: Archive, Mark as Read, Reply" updated with it. Flatpak impact: none; Request Read Receipt, Cera carrying the SDK patch (D-0031; the maintainer, 2026-12-28: a receipt flag on the draft into its save, read back as a draft opens) | `cera_core`'s composer and drafts, a free-times rule, `linux/cera/src/composer/`, the core's new-mail notice and GNOME's notification | none | M | Opus, medium |
| FI | **Invitations, Join and the event's card** | What an update changed on Mail's invitation card and Reply with a Note there (from EV3c, 10G3; DESIGN.md's card has both); overlaps in the Invitations list; the answer notice naming the answer, and a list row renamed when the calendar store changes (from EV3d); Meeting links, every service ("After the basics", approved 2026-12-31; Webex, found 2026-12-31), GNOME's side with the core's `links`; GNOME's zone page calling `zone_moved` (from 10E3); the event's card in Day with no room above or below (from EV1b: look, then place it as the new event's card is); the dark print check (Package V, 15); `the_calendar_apps_window_asks…` into `requests.rs`, and the calendar-write tests onto `answers_sync_as_proton` (from FR) | `linux/cera/src/invitation_card.rs`, the Invitations popover, `cera_core::invitations` and `invite_names`, `cera_calendar::links`, GNOME's Join, zone page and card placement | none | M | Sonnet, high |
| E6 | **Busy Times** (the events overhaul's last) | Busy Times behind the plan's flag, with its count (DESIGN.md); "Show others when I'm busy" once the plan's entitlements are read (next batch); the pane's person sub-page (from EV3a) | `cera_calendar`'s new card and pane, the account's entitlements in the core | FI (the same calendar files) | M | Opus, high |
| FM3 | **The Mac revamp's frame and Settings, MK's shared part, and the build Mac** (building) | The revamp of the frame and Settings (D-0049, D-0050), from a design note (`docs/design/mac-revamp.md`); MK's shared part: `mac/Shared/States/` (empty, loading and one-failed states with Retry, the request guard's "Trying again at") and moving between the areas by keyboard, for FM1 and FM2 to use; notices withdrawn by a later core, the Dev build's icon, the test notification row gone (from 9C); the File menu in Mail's and Calendar's scenes (from 10F2); the Settings sheets' height, Copy Contacts To read at once after Main changes, "Just Now" going, Inherit Color dimmed, "Automatic" colour matched to GNOME, the accounts drawn on Sync (from MG3); Search Message Content's progress every 2 s (from MG2); the Intents files' warnings and `__eh_frame`; a Dev build's nested apps coming back in Launch Services after `audit --clean` (from MP); Settings' reduced motion, focus rings and VoiceOver; the agents' Mac checkouts given the git-ignored signing files (`mac/Config/Local.xcconfig`, `mac/.env.local`) by `ci/mac.sh sync` or a documented step, which MM and MP2 each copied by hand (from MM and MP2); from MR2: Calendar's Dock tile seen drawing the date with the app not running once the Dock tile extension is allowed (Login Items & Extensions, on a test VM), else another route; Safari's page title handed over by Share (the subject is empty; the extension's attributed title); a first-run hint or a docs note that macOS offers Share and Services only once the person turns them on, which Cera never does; the hotkey's key names on a Danish keyboard; the Dock plug-in's date from the core's words rather than the system locale; whether a start at login clearing the open list is meant; composers from another app and Go To's Settings result shown by `orderFrontRegardless` with the app left inactive (the menu bar unchanged); `one_list::needs` used on the Mac too; Agents' builds on the build Mac (D-0045, changed by the maintainer 2027-01-01): each worktree's Mac checkout and build kept between tasks, worktree.sh release no longer drops it; when Cera's build caches on the Mac reach 1 TB together, a clean; no limit on builds at once; measure how much of a Mac build repeats the Linux gate (the shared core's tests) and stop repeating it; the Mac audit still removes registered apps. Flatpak impact: none (the Mac only). The Settings, Sync and frame VM checks of MG1, MG3, MP, MR and MR2 | `mac/Core/`, `mac/Shared/`, `mac/Shared/Settings/`, the Intents, `ci/mac.sh`, `mac/build-rust.sh`, `tools/agents/worktree.sh`'s release | none | L | Opus, high |
| FM1 | **The Mac revamp's Cera Mail, and its Mail finished** | Cera Mail's revamp (D-0049) on FM3's design note and shared states; Show Mail from a person, the card and Contacts (`act:show-mail`, `Route::Search`; from MD, MI2, 10F2); No Results' Search All Mailboxes; triage, Reply and the pickers on a message opened from the suggestions, with the focus (from MD); Show Message beyond the Inbox (from MI); Go To's New Folder… and the Next event row on time (from MA); Reply All left out or dimmed, not refused (from MC); Forward as Attachment in a viewer (from MV); the invitation card keeping its place (from 10G3); undo after an automatic link and the signature drawn twice (from MF); the person inspector's lists from `person_lists` (from MI2); FC's Mac half (Insert Free Times, the footer); MK in Mail's windows (FM3's states, VoiceOver over the list and cards, focus rings, reduced motion); from MM (merged 2027-01-01, wire protocol 48): recipient tokens dragged between fields (AppKit's `NSFilePromiseReceiver.m:300` assertion cancels every drag that starts on a token), a list row dragged to the Desktop writing no file, Delete Forever greyed in Trash for a draft or a conversation, spring-loading the sidebar's disclosures (SwiftUI's outline shows no expansion state), New Message as a drop target once the window has that button, an inline picture dragged out; the Mail VM checks of MC, MD, MF, MB, MB2 and MV, and MM's attachment-card drag and ⌘ move; the new-mail notification's buttons (Mark as Read, Archive, Trash, D-0046) seen on the Mac once FC has them in the core's notice | `mac/Mail/`, `cera_core::mac_menus` | MM, FM3, FC | L | Opus, high |
| FM2 | **The Mac revamp's Cera Calendar and Cera Contacts, and both finished** | Cera Calendar's and Cera Contacts' revamp (D-0049) on FM3's design note and shared states; An event's details in a popover on the Mac (D-0040, changed by the maintainer 2027-01-01): a popover by the event, as Apple's Calendar does, holding what the inspector holds now (time zone, Repeat, people, reminders, the Meet link); the inspector beside the grid goes, not kept on ⌥⌘I. Flatpak impact: none (the Mac only). The items below that name the inspector follow the popover; Open on found events and the zone picker's icon (from 10E3); the inspector's width and the empty time after a paste; "Invitees" in the alert, Email Attendees… and the popover, and `found::short_day` on `DateWords` (from MI); the booking page's Delete; ⌃⌘= on a US keyboard (from MH); `CalendarGrid.swift:750`'s main actor warning; Vivid, the Mac's choice (docs/parity.md); Contacts' row menu, the words still Swift's and "Not Now" keeping the import (from 10F2); the Contacts app as one account while copies are on, FP's Mac half (the sidebar's "Only in Work" and "Copied to Work", from the core's reads); from MM: the event card's popover closing when another app is active, so Contacts cannot drop on its Add People (the inspector's is the only target), the inspector keeping an undone invitee until the event is reselected, Month's bars as system drags, `.ics` files onto calendar rows, cards onto Contacts' groups and accounts, and the `.ics` drag out checked; FI's Mac half (what an update changed, overlaps, Meeting links and Join) and E6's if merged by then; MK in Calendar's and Contacts' windows; the Calendar and Contacts VM checks | `mac/Calendar/`, `mac/Contacts/`, the core's words for them | MM, FM3, FI | L | Opus, high |

**Waves:** **F1**: FP, FC and FM3 (FB and FR merged 2027-01-01; SDK patches: FC 0039 to 0041, FI 0042 to 0044, FP 0045 to 0046, FM3 0047; the next free 0048). **F2**: FM1 and FM2 side by side once FM3 has merged (the revamp, high priority), FI beside them, E6 after FI. MK's row above is replaced by FM3,
FM1 and FM2. Then Meet's MN4 to MN7 (MN4 after FI, which settles the links and Join it builds on, and after the
maintainer's answer on the camera dot, "Proton Meet inside Cera"; Proton's Meet core sending the joining name in the
clear, from MN2, goes with MN4).

**Not in a package, and why:** questions for the maintainer, asked one at a time when their package comes: which
address the signature case arrived on (2.4.0's use, with FC), the Invitations rows' note (10E3, with FI), the
Favorites heading on the Mac (MB2, with FM1), warnings as errors in the Mac's build once clean (after FM3); the text
blinking while a reply is written waits for real hardware, which the lab lacks; `get_attachment` in the Mac's sandbox
and "one text for two things" are watched, nothing to build until met; a zone in the sentence is later (EV1b); Login
Items cannot be read on a VM without osascript or sudo, so it stays unread and said; `cera-dev`'s cancelled task waits
for a backtrace. The "Left" lines under M1, M2 and the earlier waves are not in this plan: they are planned into
packages of related work when it suits.

## For the maintainer to check live, with the beta

The lab accounts are free and get no mail from outside Proton, so these are built and tested against the fake Proton
but never run against Proton itself. The maintainer checks them on their own paid account with a beta once the waves
are done (maintainer, 2026-12-28). An agent adds a line here whenever a feature can only be checked that way, and takes
it off once it is checked.

- **The first beta's findings** (the maintainer, 2026-12-28, on 0.1.0 build 202612271735), each fixed or decided since:
  the selection staying in place after a move, delete or archive (no jump to the top); the message's text zoom
  growing its box, not only the text inside it; a reply sent showing in its conversation at once, a pop-out's too;
  a reply's background the window's own; Go To one list in every window (built on GNOME, 2026-12-28; left: the
  composer's recipient menu and the event popover's own layout still in their own order, the Mac); the tray
  icon telling new mail at a glance, and its click showing what it should with no second step.
- **Booking pages on the Mac** (MI, 2026-12-31): made, edited, copied and deleted from Cera Calendar's sidebar,
  the booked mark and "Booked through…" line on an event booked through one (a paid plan; checked on the fake only).
- **Trust This Key** (GD, built on GNOME 2027-01-01; the Mac with ME): on mail from outside Proton from a PGP sender
  whose key is published (WKD or KOO), the lock's popover offers Trust This Key; trusted, the key is pinned in the
  sender's contact (made in one request if none), and Undo takes it back.
- **The Mac's mail rules and Proton's settings** (MG2, 2027-01-01): the Sieve editor, Apply to Existing Mail, the
  auto-reply (a paid plan), unblocking a sender, Search Message Content's progress with Pause and Resume, and a
  Secondary Time Zone picked and written (the lab account has no way back to none, so not tried there).
- **EventKit's local source with iCloud on** (MP, 2027-01-01): on a Mac with iCloud's calendars on, "On My Mac" is
  still offered, so the mirror (MP2) has a place that is not iCloud's (the test VMs have no iCloud).
- **A start after a day away** (GT, patch 0033, 2027-01-01): on the next beta, on Mac test VM 1 with its kept session
  after a day or more, the first minute asks each label counter and `core/v4/settings` once; the rest of that minute is
  the event pages, new mail by ID with its fetch ahead, and the calendar's changed events (2.5.0 asked about 205).
- **Calendar sharing** (2B): Share… with a Proton user and by link, the invitation accepted, a link's access changed
  and revoked; then, as the one it was shared with (read-only and with Edit), Calendar Settings… changing its name,
  colour, description and notifications, the owner's own unchanged (built on GNOME, 2026-12-29; seen on the VM on a
  subscription and a holiday calendar, which follow the same rules, as the lab's free accounts cannot share).
- **A note with an answer** (EV3c): one written in Proton's web calendar shows in Cera, and one sent from Cera shows
  on the web (the lab's accounts show it between themselves only).
- **Snooze's Custom…** (1B) and **Schedule Send's Custom…**: times picked on a paid plan, on GNOME and the Mac (10C).
  Typed times (TT1, TT2): a typed Snooze time (`fri 14:30`, `2 timer`, `3 days at 10`) sent on a paid plan comes
  back at that minute, and GNOME's Snooze and Schedule Send Custom… dialogs with a typed time (the lab's free
  accounts reach Expiration's only).
- **Contact groups** (4B, built on GNOME): New Group…, Rename… and Delete Group…; Add to Group… for several contacts
  and its Undo; a contact dropped on a group; the card's Add to Group and Remove from Group; a merge of contacts in
  groups keeping them. Each is tested against the fake Proton only, the lab accounts being free. The Mac's (10F and
  10F2, built 2026-12-30) the same: New Group, Rename and Delete Group, Add to Group for one contact or several.
- **Mail from outside Proton:** Report Phishing and Unsubscribe on a real message (1B; a report goes to Proton for
  good), a phishing verdict's notice, remote content blocked and loaded, the lock line on outside mail.
- **Reply All in a message's head** (built on GNOME, 2026-12-29): the button is live only where a message has someone besides
  its sender and the account's own addresses, which two lab accounts cannot make (a third person is needed); tested
  on the core's rule and the widgets, and seen dimmed on the VM. Check it on a message to several people.
- **Pictures from Gravatar and Libravatar** (built on GNOME, 2026-12-29): with Preferences, Privacy and Security,
  Pictures From Gravatar and Libravatar on, a second message from an outside sender who keeps a Gravatar (at Gmail,
  say) shows their picture plainly, without the verified mark, a while after it arrives; the first shows initials;
  turning it off brings the initials back. The lab's mail is all from Proton's domains, which ask nothing, so it was
  seen on the VM only as the switch and its words, with no request to Libravatar; the picture is tested on a fake
  Libravatar (`tests/core/avatars.rs`).
- **Website icons on the list** (built on GNOME, 2026-12-29): a second message from a shop one has had mail from
  (deltahub.io, proshop.dk, ewii.dk, ikea.dk, proteingiganten.dk, balolo.de) shows its site's icon, plainly, within
  the fill's twenty minutes; turning Preferences, Privacy and Security, Website Icons off brings the initials back.
  The search was run on the lab account for those domains (`cera-dev website-icon`, each found) and the rows are
  tested on the fake Proton and a fake web, but the lab gets no outside mail, so the list with them was not seen.
- **EWII's picture** (Pictures' third round, 2026-12-30): a long-time sender is now known by its newest earlier mail,
  every known domain's icon is searched, and a "none" kept under earlier rules is asked once more. If EWII still shows
  initials, `CERA_LOG=info,cera_core::senders=debug,cera_core::site_icons=debug cera`, then
  `grep 'org="ewii.dk"' ~/.cache/cera/logs/cera.log` names the step that decided it (`cera-dev why-picture` the same).
- **Invitations from outside Proton** (1E): answered with a choice of calendar, and a reply from an outside attendee
  applied to the event.
- **Content search on a large mailbox** (2E and the index by default): the fill's pace, Pause, a word in every message.
- **Booking pages** (4C, built on GNOME): a page made in Cera (weekly times, a Proton Meet link, a minimum notice,
  conflicts checked) opening at its link in a browser with the same words and times; a page made in the web calendar
  listed, its link copied, edited in Cera and still opening; a page of single dates shown read-only in its dates;
  deleted; a second page on a one-page plan (Mail Plus) refused in Proton's words, the dialog kept; a time booked
  through it arriving with its mark and the popover's line; Insert ▸ Booking Link sent and
  opening; the list's and a page's shapes recorded (`cera-dev booking-pages <account> record`, and the
  `calendar-booking-page` probe of `cera-dev contract`). Each is tested against the fake Proton only, the lab
  accounts being free (a free plan lists none and may make none).

## Request tests: what is left (GT merged 2027-01-01)

GT built the counting the maintainer approved on 2026-12-31 (ARCHITECTURE.md, "Counting requests"): the core says
when its work is done in every core a test opens (`cera_core::settle`, SDK patches 0031 to 0033), the test holds the
event loops' clock, the properties and scenarios are exact (`tests/core/requests.rs`), and the per-flow read tests
they cover are gone; FR (merged 2027-01-01) counted the rest but the drafts, removed the quiet wait elsewhere and
guarded the SDK's waste it found (patches 0034 to 0038; the next is 0039). Left:
- **The quiet wait, for the drafts alone** (FC): eight drafts tests still end on `settled_after_a_quiet_moment`, since
  the core does not count the SDK drafts' key lookups and saves yet; once FC counts them they move to `settled_count`
  and the quiet moment is deleted. A draft's recipient key lookup asks `core/v4/keys/all` twice for each address
  (FC guards it).
- **The sign-out's trailing requests are not counted:** after Proton ends a session with a 401, the SDK's network
  monitor takes itself to be offline and makes 2 requests (its own session and a ping); the forget test waits for them
  by their requests. With FC.
- **`the_calendar_apps_window_asks…`** in `guard.rs` still keeps a Budget and sleeps: into `requests.rs` with FI.
- **Calendar-write tests whose fake gives the incomplete sync answer** count a re-read Proton's answer would not cause:
  onto `answers_sync_as_proton` (FR) with FI.

## Priority: following Proton's changes, the API's part

`cera-upstream` reports what changed in Proton's code by the part of Cera that uses it (`third_party/README.md`), and
`cera-dev contract <account> [record]` and `writes` compare the answers to the reads and event writes Cera builds
itself with the shapes recorded in `shared/cera-core/tests/contract/`. Left:
- **The API itself:** the SDK's own requests (sign-in, mail; Proton's
  SDK carries those, and its updates through `cera-upstream`), and Cera's other writes, which cannot be undone or
  need a paid plan (a calendar made, contact groups), checked by hand against the lab accounts so far.
- **Which SDK revisions to follow** (`third_party/README.md`): Cera stays on 2ecb794 (`main`, 2026-06-24, newer than
  the last tag) until a tag newer than it appears.

## Caching: the store fills a little ahead (docs/design/caching.md)

Steps 1 (every contact's card kept), 2 (attachments kept encrypted), 3 (the calendar's year) and 5 (content search on
for every account) are built (ARCHITECTURE.md, "Contacts", "Signing in", "Calendar" and "Mail"). Step 1 is checked on
the fake Proton, not yet on the VM (both lab accounts held every card already, so the fill there asked nothing).
Left, in this order, each with its request-budget test in `tests/core/guard.rs`:
4. The refresh indicator (`states::Updating`), left: the Contacts card's.
6. **A cap on kept bodies** (2 GB an account, oldest message first, never a draft's or the outbox's), only once the
   stores are measured on real use to need it.
Also left for step 1: a fill when an account is added while Cera runs (today, the next start), and Preferences
showing how many cards are kept, if wanted.

## Priority: the app icon

The icon is DESIGN.md, "The icon" (approved 2026-12-29; `linux/packaging/icons/draw.py`, `mac/make-icons.py`). Left:
- **GNOME:** the dash and the app grid in the Flatpak, which only a VM with it can show.
- **The Mac:** seeing the Dock, ⌘Tab, Login Items, notifications and the menu bar's key badge at 1x on the VM.

## M0: the core's foundation, proved end to end

Proved against Proton with the lab accounts (2026-12-25 and 26, `cera-dev`). Left:
- **The Mac check from Linux:** whether a C cross toolchain for `aarch64-apple-darwin` is worth having in the gate,
   or the Mac's own build is the check. So far the Mac's own build is the check: `mac/build-rust.sh test` there, about 4 minutes (7A,
   2026-12-30: 1,810 passed).

## M1: the core

The core is built (ARCHITECTURE.md). Left, by part:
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
- **Calendars made:** Left: a window making the first calendar when `calendars` finds none (M2, M3).
- **Errors the windows can act on** (`cera_core::problem`): Left: the windows' words for each; the core retries
  nothing itself, as `muon` already does.

## Contacts across accounts: one area, and the Sync page (approved 2026-12-30, high priority, not critical)

Built on GNOME and the Mac (S1 to S3, MG3; ARCHITECTURE.md, "Contacts across accounts: the bond" and "The one contacts
area"; DESIGN.md, Preferences' Sync). Left: Restore… of a backup checked live on the VM with a lab backup; a clearer
title than "moved: 1 contact" for the backup a Move makes. The local CardDAV server and the system's contacts still
serve a follower's copies (outside the area). Groups copied by name are tested on the fake Proton only (the lab
accounts are free): for the maintainer's live check. The Mac's Sync page's follow-ups are FM3's.

## Typed times in Go To and the pickers (approved 2026-12-30)

Built in the core and on GNOME (TT1, TT2; `docs/design/typed-times.md`), and Snooze's level on the Mac through Go To.
Left: the composer's Custom… dialogs start the week on Monday, having no week-start setting of their own; they are to
follow the Calendar's. On the Mac, Custom… once the Mac has the dialog.

## Proton Meet inside Cera (maintainer, 2026-12-30; spike done 2026-12-31)

**Native Meet** (maintainer, 2026-12-31: "Native meet is approved. Schedule it in."), built the way Cera holds
Proton's SDK: ARCHITECTURE.md, "Proton Meet natively"; DESIGN.md, "Proton Meet in Cera"; the spikes
`docs/design/meet-spike.md` and `docs/design/meet-native-spike.md` (MT-native). MT1 (the opt-in and the one route for Meet links),
MN1 (Meet's core in Cera, and the live try), MN2 (the meeting in the core) and MN3 (the call engine) are merged.
**The order** (maintainer, 2026-12-31: the native spike before any web window, so no work is built twice; packages for
the first release keep their place ahead of all of it, and Meet takes only slots they leave free).

Left of MT1: the Mac's invitation card in Mail routes its Join through it when the card is built; GNOME registers
`proton-meet:` with GNOME's Meet window; the Calendar's Join sends no account (the route needs none today).

**The native packages left** (estimated from `docs/design/meet-native-spike.md`; each gated and merged alone; on MT1's
switch and route):
   - *MN4, GNOME's Meet window, and where Meet links open* (Opus, medium): from Vox's GTK call window, drawn as Cera's
     other windows are (DESIGN.md; a native window needs no extra work to be seamless), the meeting's name as title,
     the lobby, the grid, chat, mute, camera, drawn from `cera_core::meeting`'s rows; `proton-meet:` registered on GNOME;
     the waiting room checked against Proton (a guest asking, the host admitting or denying), which needs a room with
     a waiting room, not the lab's free Personal room; `libvpx-devel` in the toolbox and
     the gate, `cera-call`'s `video` feature built, and the room's opened frames decoded (`ReceivedFrame`: keyframe,
     after a loss). With it, on both platforms, MT1's
     switch becomes the person's choice **"Open Meet links in"** (maintainer, 2026-12-31: "Let's have it on both
     platforms. Approved."): the default browser (the default), Cera (marked Beta, offered once Cera's window exists on
     that platform), or the Proton Meet app (offered only where it is installed, found by asking the system which apps
     open `proton-meet:` rather than where it lives, so the Homebrew tap's install, a Flatpak or a download all count:
     GIO's `AppInfo::all_for_type("x-scheme-handler/proton-meet")` on GNOME, `NSWorkspace.urlsForApplications(toOpen:)`
     on the Mac; Cera leaves itself out of that list, since it registers the scheme too, and launches that app by name,
     never "the default", so a link is never handed back to Cera; on Linux an app without a desktop file declaring the
     scheme is not found, and the fix then belongs in its package, the tap's cask included; it signs in on its own). One setting in the core, its words and what is offered decided there, the
     route following it; Settings on the Mac and Preferences on GNOME draw it. Meet's own icon, in Cera's family
     (DESIGN.md, the icon: one dot of wax, the seal on Mail, today on Calendar, the head on Contacts), never Proton's
     camera: what the dot is in a meeting is to be found, a design question for the maintainer before MN4 is built
     (the maintainer, 2026-12-31: "that is our future problem").
   - *MN5, the Mac's Meet window* (Sonnet, medium, after MN4): from Vox's SwiftUI call window, through the wire; "Cera"
     offered in the Mac's "Open Meet links in" once it is built.
   - *MN6, screen share and devices* (Sonnet, medium): screen share through the portal and the Mac's picker, device
     choice, the camera and microphone permissions, the Flatpak's portals.
   - *MN7, following Meet's core* (Sonnet, medium): `cera-upstream` and the `follow-proton` skill taught the Meet core
     and the Meet web client as sources; the first round worked through.
   **The release that first ships native Meet is 3.0.0** (maintainer, 2026-12-31: "once meet is released natively,
   that will be a marker for v3.0"): built with `ci/release.sh build --version 3.0.0`, whatever the commit subjects
   since the last stable would count to.
   Later for native Meet, after MN7: the audio-level header extension (who is speaking), simulcast layers, resuming
   after a dropped signalling socket, LiveKit's protocol 20 (Cera speaks 16, the web client 20).
   The web route stays the fallback, not planned: *MT1b* (the Mac's WKWebView window, from `meet/web-window-parked`)
   and *MT2* (GNOME's Electron helper), if MN1's live try fails or the maintainer chooses again.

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
  Swift window, a whole meeting's budget test, docs, the switch's words, a VM check. The source for MT1b.
- `spike/meet-native`: the native spike's note only so far (1b32ec0d, on develop as 3e65201f); the live try's code
  goes here.

**Traps, for ARCHITECTURE.md "Using the SDK" when it is built:** a forked session is ended with
`DELETE core/v4/auth?Child=1`; without `Child=1` the parent session ends too (lab A's kept session was lost so for five
minutes on 2026-12-31). Proton's web page refuses a fork under an Electron user agent (422), so a Chromium window
presents itself as Chrome. A forked session does not appear in `GET auth/v4/sessions`. The public npm package `@proton-meet/proton-meet-core` is
a bug-bounty placeholder, not Proton's (Proton's is on its own registry); the source is `ProtonMeet/mobile-app`.

## Cera for AI agents (MCP)

Built on GNOME and the Mac, off until switched on (6F, 8C, 9A; ARCHITECTURE.md, "Cera for AI agents"; DESIGN.md the
page). Left:
- **To confirm with the maintainer** (decided by the orchestrator, 2026-12-28, reversible): which accounts an agent
  sees is chosen per account, a switch each under Allow AI Agents, all off at first; mail, calendar and contacts
  tools all came together, since all three windows exist; a picture of a window is offered only while every open
  account is seen.
- **Act, as two modes (maintainer, 2026-12-30; low priority, planned in when it makes sense):** what an agent may do is
  one choice, **Read Only** (the default, and all there is today) or **Ask Before Each Change**: an agent may then ask
  to send, move, delete, answer or change anything, and each ask is shown in the app for the person to allow or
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

## Go To across the family's apps (decided 2026-12-29, not planned into a wave)

Decided with the maintainer on 2026-12-29: with Vox Nubis installed, Go To has a tab for it (Tab and Shift+Tab), and
Vox Nubis's Go To one for Cera; the app that owns a list delivers it and the other draws it. DESIGN.md, "The family's
apps in Go To", and docs/design/goto-apps.md have the design. Direct integration, no standard. Nothing is built, and
no package is cut: the orchestrator plans it with Vox Nubis's side (its ROADMAP.md, "Go To across the family's apps").
**Who builds it (maintainer, 2026-12-29):** Cera's orchestrator, given one Vox Nubis workspace through Paseo for
this work alone, so the two sides' packages, merges and fixes are planned and run together, each in its own repository
and by its own rules. Linux first; the Mac once Cera is mature there.
**It is 3.0** (maintainer, 2026-12-29: a scope addition; 2.x is expected to be short lived): its first commit on
develop is marked breaking (`feat!:`), so `ci/version.sh` gives 3.0.0, and nothing of it ships in a 2.x release.

- **To build, in order:**
  1. The messages crate and its file of example messages, in Vox Nubis beside `quickpick` (MIT), copied into Cera
     with its revision and recorded as `quickpick` is.
  2. Cera answering for its list: Go To's one list as seen from outside (no selection commands, no keys), from the
     store only, with a request-budget test (`tests/core/guard.rs`) and a fake of the other app for the tests.
  3. Cera showing another app's list on GNOME: the strip, Tab and Shift+Tab, the waiting Enter, "Open Vox Nubis",
     the sentences for an app that does not answer or is too old, the D-Bus interface beside the search provider, and
     Preferences' switch.
  4. The same two sides in Vox Nubis.
  5. On the same channel: Add Talk Meeting in New Event, and Join Meeting opening a Talk link in Vox Nubis.
  6. The Mac, with its Go To (9D).
- **With it, when built:** docs/shortcuts.md (Tab and Shift+Tab in Go To), docs/parity.md, ARCHITECTURE.md (the
  channel, its Flatpak impact), the Flatpak manifest's `--talk-name`.
- **Preferences gets a Go To section with it** (maintainer, 2027-01-01): the apps' switches ("Show Vox Nubis in Go
  To") and the Go To Shortcut, moved from Shortcuts Outside Cera; Forget What Go To Has Learned stays in Privacy and
  Security. Until then Go To's two settings stay with their kind, since a page of two rows would pull each from its
  neighbours.
- **To verify before building on it:**
  - What Tab does in Go To today, and that a screen reader still reaches the rows once Tab switches apps.
  - In a Flatpak: starting the other app from the sandbox, and reading its symbolic icon from the icon theme.
  - Whether Cera gets a D-Bus service file so that "Open Cera" works from Vox Nubis's Flatpak (it has none today).
  - On the Mac: that two of the family's sandboxed apps reach each other through a shared App Group.
- **To check on the VM:** both apps on one GNOME VM and on Plasma, each with a lab account (Vox Nubis's lab has its
  own); the text carried over, Enter typed ahead of the answer, the other app closed, stopped and too old.

## GNOME: the work in packages (planned 2026-12-27, maintainer asked for related work built together)

Waves 1 to 6 are merged. What their packages left is below, by package, to be planned into packages of related work.

**Rules that hold for every package** (to keep two agents out of the same file):
- A new preferences page, dialog or window is a **new file** (`preferences/NAME.rs`, `NAME.rs`); the shared files
  (`preferences.rs`, `application.rs`, `mail_window.rs`, `conversation.rs`, `calendar/mod.rs`, `contacts/mod.rs`) get
  only the few lines that register it. Rebase on develop before the last commit.
- Commands go in the core's tables (`commands.rs`, `calendar_commands.rs`, `contacts_commands.rs`); a new Proton
  request is guarded in `cera-core` and added to ARCHITECTURE.md, "Using the SDK".

**Left of the packages:**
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
  generic row)" is in no design text (DESIGN.md has no such row), so it waits for the maintainer to say what it is.
- *3C, mail rules and aliases at Proton:* Left: Hide-My-Email from From, postponed until Proton's SDK can make one (the
  maintainer, 2026-12-28: no stand-in link to Pass), so no `preferences/aliases.rs` and no composer line; the
  auto-reply's form seen on a paid plan (both lab accounts are free); Go To's rows for the new pages.
- *3D, open from outside:* Left: the right click on the dash icon and the overview's drop checked only as the same
  `Exec` with `%U` (the headless session has no dash).
- *3E, KDE Plasma:* Left: the Homebrew cask must link `share/krunner/dbusplugins/dev.hviid.Cera.desktop` into
  `~/.local/share/krunner/dbusplugins` (the tap is another repository; the tarball carries the file); the Flatpak's
  notifications through the portal and its runner export are unchecked (no Flatpak yet); the Fedora GNOME VM's key
  check (`docs/shortcuts.md`, point 8).
- *4A, drag and drop in Mail:* Left: Favorites by drag (with Favorites); a message's head dragged onto a place; the
  card's "1 Conversation (4 Messages)"; to try live: Ctrl and Shift at the drop, a drop onto a label (the lab accounts
  hold none), a row dragged out to another app, the announcements with a screen reader; an expiring row dragged out
  says why only to the app that asked. A copy onto another account waits for an SDK import; `.eml` and `.mbox` import
  by drop stays Not built until the check "an SDK import".
- *4B, contacts, groups and merging:* Left: groups on a paid plan checked live (the beta's list); the person popover on
  search rows and on tokens; the signed mail's key offered for pinning; words while a contact drag is refused.
- *4C, booking pages:* Left: the live checks on a paid plan (above, "For the maintainer to check live"); a page's
  recorded shape from a paid account (`calendar-booking-page.json` is written from WebClients' types); Join on a
  reminder's notification seen on the VM.
- *4D, the Flatpak:* Left: a drag out to another app from the Flatpak; a real login start from the portal's entry; KDE
  Plasma in the Flatpak (the tray, notifications). App Icon and its Appearance page are hidden in the Flatpak (built
  with 4E, 2026-12-28; not yet seen in the bundle).
- *4E, Preferences, the pages waiting:* Left: **Categories** (Proton's `MailCategoryView`, read already in `Reading`)
  waits for the Inbox's switcher, a switch with nothing to show in Cera yet; **Lock When the Screen Locks** is not
  built (the maintainer, 2027-01-01, D-0025: the screen lock is enough). Not seen: the dash and app grid in a Flatpak,
  the KDE panel's change at once (the Plasma VM), the Seal Wax row on a release build (the VM runs the Dev build, where
  it is dimmed).
- *5A, the windows themselves:* Left: the viewer's deleted state seen live; the launchers' install in a built Flatpak
  and a Homebrew cask not run; KDE Plasma looked at for the windows' size only (2026-12-29).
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
- *5E, contacts into Proton from the system's:* Left: a local book's pictures (EDS keeps them as `file:` URIs, left out
  now: to inline, shrunk as the web app's 180 pixels, in the GNOME app with GdkPixbuf); following the book's changes as
  they happen (EDS's book view signals) instead of every 15 minutes; KDE Plasma's Akonadi.

**Left of the local CalDAV and CardDAV server** (built on GNOME and the Mac, ARCHITECTURE.md, "The local CalDAV and
CardDAV server"): Apple Calendar and Apple Contacts as clients (the maintainer tests them with the Mac in view and
reports, 2026-12-29; also possible from a shared macOS VM through an SSH tunnel to a Linux Cera's port), with three gaps
expected: Calendar.app sends guests for the server to invite (RFC 6638 scheduling), which Cera refuses over DAV;
Contacts.app keeps a group as a card of its own (`X-ADDRESSBOOKSERVER-KIND:group`), which Cera refuses; and whether
macOS still accepts a plain `http` account on `localhost` (the Advanced setup); a look with Thunderbird, Evolution and
DAVx5 themselves on the GNOME VM with a lab account (tested so far with their requests against the fake Proton),
making and deleting a test event and card; TbSync-style add-on clients (which send `Origin: moz-extension://`, refused
now as a browser's) checked on the VM; a Go To row for the setting, which lives on each account's own page; a changed
occurrence alone, or a series moved with its changed occurrences in one write, is refused for now and could be taken
apart into the window's edits.

**Left out, and why:**
- Mail: Smart Mailboxes (not planned), Sign (no Proton app offers it for one message), the warm set (review step 15,
  needs approval), `.eml` and `.mbox` import by drop (waits for an SDK import check).
- Calendar: Searching every week (the maintainer's word).

## M2: GNOME

The app is built on GNOME (DESIGN.md's "Built on GNOME" notes, docs/parity.md). What its steps left:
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
  - Left of Forward as Attachment: a PGP/MIME message's `.eml` is written from its decrypted parts, not the MIME it came as;
    several messages at once from the menu (a drag of rows onto a composer attaches several).
  - Left of Plain Text and Rich Text: a signature turned to text by a switch is the person's text after it, so From swaps it
    only while it reads as the SDK wrote it (the SDK finds a plain signature by its text, and a rich one by its block,
    which plain text has not); a plain text's own markdown (`*bold*`) is not made formatting going to rich text, as
    Proton's web app makes it.
  - The "…" menu: the account's setting turned on, seen only on the fake (both lab accounts have it off, and changing
    it is a change at Proton).
  - Left of the inline reply: a reply's draft sent by Undo back into a window, not inline; Alt+4 to the reply (the areas'
    keys).
  - Left of sending: a send still queued when Cera quits goes at the next start without a word (its outcome is heard only by
    the window that sent it); the notifications seen only in code (the VM's session shows them, not checked); Custom…
    seen only in tests (the lab accounts are free); Not Sent seen only in tests (Proton refused nothing the checks
    sent).
  - Left of step 5's first part: the From change within one account's addresses seen only on the fake (each lab account has one
    address); the list markers read by the screen reader (they are drawn, not text); Undo of a formatting change (GTK's
    undo keeps text only; text deleted and put back by Undo takes its marks again); a draft whose conversation holds
    sent mail, opened from Drafts, seen on the lab. The coordinator's answers to the review's questions wait for the
    maintainer to confirm.
- **The sidebar:** Left of step 1: the sections' open state remembered across runs; the Categories switcher above the Inbox;
  folders' open state from Proton's (`Sidebar::expand_folder`); Snoozed and Scheduled show only when Proton lists them
  (it leaves them out empty).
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
- **The Mail window:** the accounts in the main menu (and signing one out), translations as Vox Nubis's (`po/`), the
  app's own icons embedded as Vox Nubis's (Adwaita has no inbox icon, so the Inbox shows `mail-unread-symbolic` for
  now).

## After the basics

In this order, once Mail, Calendar and Contacts work on both apps (maintainer, 2026-12-26):

- **Meeting links, every service, both platforms** (approved 2026-12-31: "all this is approved and should be scheduled
  with the rest"; after the first release; Sonnet, medium, one package): every meeting link stays reachable: a link
  to a service Cera does not know (in the event's place, or Proton's conference) gets a meeting line named by its host
  ("Meeting on whereby.com"), never the whole link (it may hold a password), with Copy Link; how prominent its Join is
  the agent decides from what Proton's web calendar, Outlook and Google Calendar do (most people know Outlook well);
  links in the notes stay plain links. The known services are not limited to today's five: Webex, Jitsi, Whereby,
  GoTo Meeting, Skype, Zoho and the like, each link form in a test (`cera_calendar::links`). Each known service shows
  a small, simple mark beside its name (never instead of it) in the card, Mail's invitation card, notifications and
  the tray, drawn as simple SVGs in Cera's own style for consistency (AGENTS.md: a service's mark may identify it);
  an unknown service a generic video mark. Words and recognition in the core, both platforms drawing them.

1. **Contacts and calendars synced one way into Proton** (built on GNOME and the Mac, 5E, 6H and MP; ARCHITECTURE.md,
   "Contacts in from the system" and "Calendars in from the system", the rules of `docs/design/system-calendars.md`,
   the orchestrator's choice pending the maintainer's word). Left: KDE Plasma's Akonadi, and what 5E's row names; how
   EDS's backends write "this and following" (a CalDAV or Google calendar on the VM; Cera's split is tested on the
   fake only); following the calendar's changes as they happen (EDS's view signals) instead of every 15 minutes;
   Contacts from the System's row says "Waiting for the first sync" after every start, as the calendars' did.
2. **The system's calendar, opt-in:** built into EDS (GNOME's top bar, package 5D) and on the Mac; Akonadi (Plasma's
   clock) is left, off by default, per calendar (ARCHITECTURE.md, "The system's calendars and contacts").
3. **The rest of syncing with the system's own:** contacts and calendars out from Proton, two-way designed before it
   is built.
4. **Keys native to a Danish keyboard on the Mac** (maintainer, 2026-12-27): built on GNOME and checked on Plasma
   (`docs/shortcuts.md`, 7), and every Mac key reachable on a Danish keyboard (11C, `keymap::danish_mac_reaches`).
   Left: the Mac, where AppKit is said to localise the menus' key equivalents for the input source itself; check that
   on the macOS VM with a Danish input source, and give the Mac the same map from the core where it does not.

## M3: the Mac

Three apps, Cera Mail, Cera Calendar and Cera Contacts, each its own Dock icon, over one core process that owns the
accounts, the store, all fetching, notifications, the menu bar item and Sparkle (maintainer, 2026-12-29:
`docs/design/mac-process-model.md`, approved before any Mac code is written; reviewed and corrected the same day);
their windows as `docs/design/mac.md` and the Mac column of `docs/parity.md` say; signed, notarised, updated with
Sparkle and installed by the cask. From here a feature reaches both apps in the same piece of work (PRINCIPLES.md,
11).

**How the work is cut:** the wire is not a package of its own. Each window's package adds its own messages
(`cera-wire`), their handling (`cera_core::remote`), their calls (`cera-client`) and its Swift together, with the
wire's part tested in the gate on Linux. No message is designed before the view that draws it.

**Rules that hold for every package** (beside GNOME's, above):
- The Mac's code is `mac/`: `mac/Core/` (the core process), `mac/Mail/`, `mac/Calendar/`, `mac/Contacts/` (the three
  apps), `mac/Shared/` (what the three apps share: the client model, Settings, Go To's card, the person popover, the
  states), `mac/Config/` and `mac/project.yml`. A new view is a new file; the shared files get only the lines that
  register it.
- **Nothing in Swift decides.** What a row says, what notifies, what Go To ranks, which request is made, a command's
  name, a setting's title, the order of the main actions: the core's, through `cera-wire`. A Swift rule found in
  review moves to the core. `docs/design/mac.md`, "What is the Mac's, what is Proton's, and what is the same on both",
  is the test a Mac view is reviewed against.
- **No new request from the Mac.** The apps ask the core process, which reads the store; a package that makes the core
  fetch something new adds its request-budget test (`tests/core/guard.rs`) like any other.
- **The VM:** the two macOS test VMs are shared with Vox Nubis and Verso, one agent per VM across all three projects,
  the lock first (the `mac-test-vm` skill). Building is on the build Mac and needs no lock (Verso's and Vox Nubis's
  `mac-dev` rules). The lab accounts' kept sessions only, signed in once on each VM; the log's per-minute request count
  watched (AGENTS.md); **Quit Cera before the lock is released,** since the core runs on with no app open.
- **Go To:** any package touching Go To, a picker or the search field's suggestions quotes DESIGN.md, "What Go To is
  for, and its rules", and its test in its brief.

**What GNOME's windows still decide, and what the Mac's merged packages left** (each package moves a rule into the
core first, with tests and no behaviour change, before its Swift):
- *The first Mac beta* (from 11A and 11B, to check at its publish): `publish BUILD beta --mac` is the Mac part's first
  real publish: afterwards the tap's own audit, `brew install --cask jakobhviid/tap/cera@beta` on a test VM, the page
  offering the Mac, and row 9 in a Developer ID build (an installed release updating from the live feed, the cask's
  `auto_updates true` leaving it to Sparkle). `--mac` on `build` and `publish` goes away when the Mac app is released.
- *The Mac's updates, left from 11A* (merged 2026-12-31, wire protocol 19, `cera_core::updates`, `remote/restart.rs`):
  release notes in the appcast items (Sparkle's window shows none; Vox Nubis's `mac_notes`); while a restart waits for
  an editor, Sparkle's window still offers Install and Relaunch and nothing says it waits (the core could say Linux's
  words, "…once the event or contact being edited is closed"); the update notice wraps over four lines in Mail's
  narrow sidebar (the build number could go for a stable item). To check on the VM: a composer's draft across an
  update's restart (cleaning up the test draft), and Get Beta Versions switched in the Mac's Settings.
- *10A, left:* account sections as text headings; the merged places' disclosure only on hover and focus; Mail's
  `Looking.classify` for the viewer windows (with 10B).
- *10D* (from 9D): an event's Open, answers, Duplicate, Email Attendees and New Event With… in Go To, the calendars'
  show and hide rows, and the grid's selection for Go To.
- *10D, 10E* (from 8B): menu items titled only for what is selected (Accept, Maybe and Decline; Show All Calendars; New
  Booking Page) are left out until their window comes. *10B, 10C:* the notices as list rows.
- *10D* (from 8C): the Calendar window says what it shows through `Looking.shows` (only the accounts the agent
  sees) and classifies itself through `Looking.classify` (Mail's and Contacts' do).
- *10A, left:* opening a list or a selection, reply rules, New Message's account; Snooze's choices and the
  sender dialogs' words.
- *The Mac's composer, left from 10C* (merged 2026-12-30, wire protocol 13): an inserted picture drawn (a placeholder
  mark now), addresses made links as they are typed, Insert (booking links), the person popover and dragging on
  tokens, the ⌘' quote keys, composers reopened after the core restarts, a notification for a send finishing with no
  Mail window. Not run on the VM yet: Password, Expiration, attachments, Attach Public Key, the Plain or Rich switch, a
  reply with Signature in Replies, From with several addresses.
- *The Mac's conversation, left from 10B* (merged 2026-12-30; ME merged 2027-01-01, wire protocol 42, built the
  rest but these): GNOME's rule that leaves messages opened by a restored opening unread (with a Mac restore of the open row);
  drag out (MM); Block Email Trackers… in the shield's popover opening Settings at the Privacy row once the Mac's
  Settings can open at a row. Not seen on a VM yet: a crashed web view, the notices, a deleted conversation seen live,
  Show Contact, Edit Contact and Add to Contacts…, the shield's popover, background switching, Save as File, Report
  Phishing, Block Sender, Trust This Key, attachment thumbnails, and the Proton badge (it needs Proton's own mail). MV (merged 2027-01-01, wire protocol 44) built the viewer windows
  and tabs; not seen on a VM: the ⌥⌘N key, Go To's New Viewer Window, two viewers at once, the Drafts pane with two
  windows, Pop Out from a viewer's inline reply, and Go To and Undo in a viewer.
- *The Mac's inline reply, left from 10B2* (merged 2026-12-30, wire protocol 17): the inline
  composers reopened after the core restarts; Pop Out has no key, only its button; a core test for `Close { quiet }`
  (no "Draft saved", the draft kept). To check on the VM: Attach and Password in the card, ⌘⌫'s gating while the list
  has focus, and the 22 to 25 attachment reads a minute seen twice after opening a reply to Proton's welcome mail
  (its pictures, likely; compare with GNOME and with a build before 10B2).

The Mac's window switcher in each sidebar (the review `docs/design/review-finding-the-windows.md`, change 5) waits on
mac-process-model.md's decision 12.

### After the first release: the Mac catches up (planned 2026-12-31)

Every feature built on GNOME is approved for the Mac too (maintainer, 2026-12-31), and none goes before the first
release. Each package takes the "left" lines it covers, so those leave this file when it merges, and the VM checks of
the windows it touches. Nothing in Swift decides: where GNOME's window still decides a rule, it moves into the core
first, GNOME unchanged. Sizes: S about 10B2, M about 10E2, L about 10A or 10F. MA, MH, MC, MG1, MP, MP2, MI, MB, MD,
MB2, MG2, MI2, MR, MV, MG3, MR2, ME, MF and MM are merged; MK is split into FM3, FM1 and FM2 ("The found work's next
waves").

**Wire protocol numbers reserved** (the `orchestrate` skill): MI 32, MG1 33, MF 34, GD 35, MB 36, MD 37, GT 38,
MB2 39, MG2 40, MI2 41, ME 42, MR 43, MV 44, MG3 45 and MP 46 (unused), MR2 47, MM 48, MP2 49 (unused), FP 50 (reserved), FC 51 (reserved), FM3 52 (reserved); the next free is 53.

**Designed on both platforms, built on neither:** Insert Free Times in the composer (FC, the core's rule first; the
Mac's with FM1).

**The build Mac kept clean** (maintainer, 2026-12-31; the rules: mac-brief.md, the `orchestrate` skill, "The
machine"). Left: on the next release build, see that no `CeraMail-*` folder comes back in Xcode's DerivedData (the
archive now builds into `mac/build.noindex/ReleaseData`). Not chosen: a separate macOS user for building (the
maintainer, 2026-12-31: no). Considered by the maintainer: a build VM just for building.

## Releases: build once, publish the same files (approved)

The pattern is AGENTS.md, "Versioning", and the `release` skill (approved by the maintainer on 2026-12-25; Vox Nubis's
is the worked example). Left:
- **On an update,** a running Cera restarts as the new version (ARCHITECTURE.md, "Restarting for an update"). Left:
  the Flatpak (the portal's update monitor and `Spawn`, as Vox Nubis does).
- **The page** (`site/`, DESIGN.md, "The website"). Left for the page: GitHub Pages turned on for the repository once
  `gh-pages` exists (Settings, Pages, the branch `gh-pages`, as Vox Nubis's); its pictures of Mail (`linux-mail`: the
  merged inbox beside an open conversation), Contacts (`linux-contacts`: two accounts' contacts, a card open) and
  search (`linux-search`: results from this computer and from Proton), taken on the lab VM at 2x with no address
  showing, and `-dark` twins.
- **The website brought up to date for the Mac going public** (D-0051, approved 2027-01-01): new pictures and new text where needed on jakob.hviid.phd/cera (site/, DESIGN.md "The website"), for the features built since and the new designs on both platforms (the Mac after its revamp, D-0049); the Mac shown as it is, no longer as coming. Before or with the Mac's first stable release. Flatpak impact: none. (Publishing the page is an outward act: a grant then.)
- Left: the packaging matrix on other distributions (Vox Nubis's `lab/packaging/`); a running Cera restarting as the
  new version after an upgrade.

## To check

- **The Mac's integration, under real input** (11C, 2026-12-31; synthetic input on the VM did not reach these): a
  click on a Spotlight result opening its item in its app, and Spotlight's own search finding the three kinds; the
  Shortcuts app running Cera's intents and a real Focus using Show Accounts with two accounts; the Settings toolbar's
  overflow menu ("»": Privacy and Security, AI Agents). Find a way to drive them (another input tool, or the
  accessibility API) before the Mac's first beta. Later, with message zoom and Quote More served on the Mac, ⌘+, ⌘−
  and ⌘' on a Danish keyboard.

- **After a drag from the Mac's Contacts list, the first click in another window brought Contacts forward** (10G2,
  test VM 2, synthetic clicks only): check it with a real pointer.

- **The Mac Calendar's marks and gestures not seen on the VM** (MH, 2026-12-31): the declined, Maybe, unanswered,
  offline and refused tiles and ⌥⌘-click Show Only (on a lab account with a second calendar and invitations), pinch
  zoom on a real trackpad, VoiceOver over the grid and a notification's click opening its event (VoiceOver needs a
  setup the VM's rules forbid), and a secondary zone shown once MG2's picker exists.

- **Show in Calendar and Join from Mail's invitation card on the Mac** (10G3, not checked on the VM).

- **A Mac session's Keychain item stays after `brew uninstall --zap`** (11B): a cask cannot reach the Keychain; the
  cask's comment says Keychain Access removes it. Enough, or should Cera offer to remove it on Sign Out?

- **`ind-cera-gnome-1` holds an old tarball install** in tester's `~/.local` (the plain "Cera" entry) with the old
  icon: remove it or reinstall, so it is not taken for the new one.
- **A popover measures about a fifth short before it is first shown** (GTK 4.22, met with the message menu): any
  side or size chosen for a popover before it opens must allow for it (the message menu keeps the shown to measured
  ratio for its next open).

- **Settings on the Mac, not seen live** (9A, 2026-12-30): the Open at Login offer after a sign-in; a real Sign Out
  (a throwaway account, never lab A's); a Proton setting written on a live account; the guard's word; Return in an
  account's Name field (it kept the name only on leaving the tab under synthetic input); Keep Running off; the menu
  bar item's Settings… on a build with all of wave 9; the notification permission after a first sign-in; a Reminders
  or Invitations switch reaching a running notice.
- **The menu bar item, not seen live** (9B, 2026-12-30): the sign-in and offline icon states, the Join, invitations
  and tomorrow rows, and the icon at 1x.
- **A Developer ID profile after a new capability** (8E, 2026-12-30): `mac/release-profile.py make` does not redo an
  existing profile, so a capability turned on later needs a regenerate step.
- **The Mac's frame on the test VMs** (8B, 2026-12-30): the Dev build's Dock icon showed as a blank square on test VM
  2 (perhaps the VM's icon cache); VM 2's notifications list "Login Item Added" for Cera and for Cera Dev, so look in
  Login Items that neither is left registered. Live: an account Proton signs out, seen at once on the Mac (tested only
  on the fake), and the sign-in page's nine-minute end.
- **Two seen in 7D's sweep, not confirmed:** a new event made by a drag may take its colour (`calendar/drag.rs`,
  `new_colour`) from another calendar than the one `new_event_calendar` picks; the conversation's head time
  (`conversation.rs`, `when`) may ignore the 12-hour clock.
- **The reading pane's header bar cut off on KDE Plasma after a login start** (seen 2026-12-29 on `ind-cera-kde-1`,
  not fixed): Mail made hidden by `cera --background` and shown later (`cera --mail`, the tray) at 1050 pixels kept
  Move to, Label As and Snooze in the bar, and Plasma's close button was cut off at the window's edge; a window shown
  at once fits (`header_fit.rs` measures the bar when it maps). Find why the narrow breakpoint does not apply there.
- **Shortcuts Outside Cera with a real keyboard** (ARCHITECTURE.md, "Shortcuts Outside Cera"): the keys were checked
  with synthetic input only (2026-12-29: on Plasma 6.8 after a later Set… and three restarts, on GNOME 50 after a Set…
  that took a new session and a restart). Whether a real Meta+K reaches Cera on Plasma (a first try, before the fix,
  opened KRunner), and whether a key survives Cera's restart once a person has changed it in System Settings.
- Go To from anywhere and its shortcuts in a built Flatpak (the portal knows the app's ID there; not yet tried).
- Proton's rate limits for the event loop with several accounts.
- **Proton Meet where an account may not use it** (maintainer, 2026-12-27: fine for now): the web calendar offers Add
  Proton Meet Link and the automatic link only where the account's organization allows Meet (its allowed products and
  Meet's feature flags, `useProtonMeetIntegration.ts`). Cera reads neither, so such an account is shown Proton's
  refusal when the meeting is made. Check with an organization's account what Proton answers, and whether the button
  should hide instead.
- Message bodies and the GPU (ARCHITECTURE.md, "Linux") on the setups the lab lacks: only `CERA_WEBKIT_GPU=on`
  needs checking on other GPUs now, including NVIDIA's proprietary driver, a laptop with two GPUs or a remote
  desktop session.
- Whether WebKitGTK 6 can refuse every network load for a message body while serving Cera's own scheme.
- The alarms endpoint (`calendar/v1/{id}/alarms`) with a lab account: its fields recorded (2026-12-26,
  `tests/contract/calendar-alarms.json`: `Occurrence`, `EventOccurrence`, `Trigger`, `Action`), and the alarm changes
  in a calendar's change log seen (an alarm comes a moment after its event, as a `CalendarAlarms` create; none is
  deleted with its event). Proton gives an alarm only for an event's next occurrence near at hand (seen 2026-12-26
  with `cera-dev alarms`: a monthly series gave its next occurrence's alarm alone, an event three months ahead
  none). Left: that `Occurrence` keeps the trigger on the clock across a change to summer time, which can be seen
  only in the days before one (the next, 28 March 2027); Cera takes the occurrence's start from `EventOccurrence`
  and works it out (`cera_calendar::alarms`) only without one.
- Contact groups against Proton: needs an account with a paid Mail plan (the lab's are free); the label calls'
  answers' shape is assumed from the web app, which reads none of it.
- Whether Drafts and Sent list messages in conversation mode, as Proton's web app does (`ALWAYS_MESSAGE_LABELS` in
  WebClients' `packages/mail/helpers/location.ts`: Drafts, All Drafts, Sent, All Sent), rather than conversations as
  now (for the maintainer).
- What Proton's web composer (RoosterJS) actually writes in a draft, with a lab account: if its paragraphs carry
  spans of the default font or list items hold `<div>`s, the composer's model keeps them as blocks it cannot edit,
  and its reading should widen to them.

- The design's unverified points (DESIGN.md, "Facts this design rests on"), before what rests on them is built:
  - on the macOS 27 VM: Mail's keys Apple's pages do not list (⌘1 to ⌘9, ⌃⌘1 to ⌃⌘9, ⌥⌘F, ⇧⌘L, ⇧⌘H, ⌥⌘U,
    ⌥⌘C) and Calendar.app's ⌥⌘N; whether SwiftUI lets the composer's text view take ⌘K before Go To; where Mail
    puts its category buttons; whether Mail posts communication notifications;
  - the keys `docs/shortcuts.md` marks unverified: Mail's, Calendar.app's and Finder's keys read in their menus on
    the macOS 27 VM; whether macOS 27 takes ⌃1 to ⌃4 (Mission Control) and ⌃⌘↓, ⌃⌘↑, ⌃⌘H; the Ctrl+Alt letters on
    the Fedora GNOME and Plasma VMs; the punctuation keys (Ctrl+', Ctrl+?, brackets) on a Danish input source on the Mac;
  - on GNOME 50: whether it honours the notification portal's hint to hide content on the lock screen; whether
    Ctrl+Alt+I and Shift+Alt+arrows are free in GNOME Shell and Plasma;
  - on Plasma: whether its clock reads Akonadi's events through its events plugin; the Flatpak permissions Akonadi
    needs; in a Flatpak on GNOME, that `--talk-name=org.gnome.evolution.dataserver.Sources5` is enough for the
    mirror (the files are in the app's own data folder, which EDS outside the sandbox reads by its real path);
  - in the SDK and Proton's API: whether Proton keeps working hours and a default event length per calendar; where Proton's apps show mail waiting to be sent.

## Tests unsteady under load

- **EAGAIN in the core tests** (`views::`, `public_key::`, 2026-12-30): the gate's toolbox reached podman's 2048
  tasks (the SDK's runtimes start blocking threads for SQLite). The gate toolboxes now allow 8192 (`gate.sh`); seen
  green since. If it comes back, count `pids.peak` in the toolbox's cgroup.
Each passes alone and has failed in a gate while other agents built on the machine. A test that fails only under
load measures by time: it is fixed by what it measures (a signal from the code that its work is done, a clock the
test drives), never by a longer wait or a looser bound (maintainer, 2026-12-31). A test fixed leaves this list.

- `frame::each_apps_frame_says_what_is_its_own` (`tests/core/frame.rs:42`, 2027-01-01, a gate while other agents
  built): an app's frame had "Updating…" on though it had asked nothing yet; it passed alone three times running.

- `cera-dev` panicked "task 64 was cancelled" after `update-event` once (2026-12-29, an agent's run): looked at on
  2026-12-30, not reproduced offline, and no join of a task in Cera's path; needs the panic's backtrace from the next
  time (`RUST_BACKTRACE=1`).

## To decide with the maintainer

The open questions are records in the decision register, not lines here: `tools/agents/decisions.sh open` lists
them with what each blocks, and `tools/agents/decisions.sh show D-NNNN` reads one, with the maintainer's words
(docs/design/po-and-orchestrator.md). A new question is raised there (`decisions.sh new`), never added to this
file. What a record settles is written where the design lives, and here in the feature's section while work on it
is left, with the record's ID.

Kept below until each is planned into its own section (their work is written nowhere else in this file):

- **Calendars filled whole, what is left** (built 2026-12-28; ARCHITECTURE.md, "Filled whole"): checked on the GNOME VM
  with the lab accounts only at their small size (the IDs listed once a calendar and nothing asked on a restart; an
  event made elsewhere seven months back found by the search after the calendar's timer brought it in; the foot's note), so
  the paced walk over years of events and the "n of N" note are seen only against the fake Proton (`CALENDAR_WHOLE`);
  to see on a large calendar at the beta. The Mac's note and fill (M3; `Filled::says` is the core's). A calendar
  shown while a fill runs waits for that pass to end, since one calendar is filled at a time.
- A selection spanning accounts in Move to… and Label As… (the maintainer, 2026-12-28; DESIGN.md, "Go To and the
  keyboard"): a name any selected account has is offered, made first where an account lacks it, the row saying "new
  in Work". Settled (D-0030); in the pool for the next package in the pickers (`cera_core::pickers`, GNOME's
  and the Mac's), none planned yet (today only names every account has are offered).
