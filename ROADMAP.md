# ROADMAP

Only what is left: to build, to check, and waiting for the maintainer. Finished work leaves this file (git's history
keeps it).

## Where things stand, and what is next (2027-01-01)

**Built:** on GNOME, the whole app: the core (several accounts, Mail, Calendar and Contacts through Proton's SDK,
encrypted stores, the action queue, the request guard, the fake-Proton test harness with exact request counts), the
Mail, Calendar and Contacts windows, the composer, Preferences, Go To and the pickers, the tray, the system's
calendars and contacts, drag and drop, and the events overhaul but Busy Times (E6). On the Mac, three apps (Cera Mail,
Cera Calendar, Cera Contacts) over one core process (M3, `docs/design/mac-process-model.md`), Sparkle and the cask,
catching up with GNOME package by package ("After the first release: the Mac catches up", under M3). docs/parity.md
counts what each platform has.

**Released:** stable 2.4.0 (2026-12-30), GNOME's tarball and Flatpak; on beta 2.5.0 (build 202612312139,
2026-12-31), the first with the Mac's notarised disk image beside GNOME's, from one build. The next release is
`ci/release.sh build`, the VM checks, then `publish BUILD beta` once the maintainer says so (the `release` skill).

**Next, in order:**
1. The Mac's catch-up packages under M3 ("After the first release"): MP2 and MM are being built, then MR2, and MK
   last, since it touches every window.
2. What is left of the request tests ("Request tests: what is left"), with the next core package.
3. The found work's last package, E6 Busy Times ("The found work in waves"), and Insert Free Times on both platforms.
4. The live checks with a beta ("For the maintainer to check live").

**Left of the first steps** (each through the gate, on the VM, its docs and `docs/parity.md` in the same commit):
1. **Every command has a place outside Go To** (maintainer, 2026-12-27): Go To is a shortcut to commands, never their
   only home. The table records each command's places (`cera_core::commands`) and a test fails a command with none,
   except its `KNOWN_GAPS`. To build: the sidebar's context menus; a calendar row's menu. Hover actions on rows
   are built (2A, GNOME); the Mac's wait for M3.
2. **Done (V4): The rest of the composer** (step 5; the window and its drafts, recipients as tokens, sending, the inline reply,
   attachments, Password, Expiration, Attach Public Key, Plain Text and Rich Text, tokens dragged between fields and
   Forward as Attachment are built, below): the maintainer's answer on Request Read Receipt (an SDK patch; "To
   decide"), and what is left of each part below once the window it waits for is built. Insert ▸ Free Times… comes
   with Calendar.
3. **The rest of the Calendar window, then Contacts, then what is left of the tray** (M2), then KDE Plasma's checks. Calendar's first
   three parts, seeing the calendars, making and changing events, and invitations (answering them, the Invitations
   row, inviting and removing attendees, the card in Mail, New Event's one-line field), are built (below, M2); the
   calendars' own settings (Calendar Settings…) and Preferences' Calendar page are built too (below, M2). Contacts' first part on
   GNOME, seeing the contacts (the window, the merged list, search, the read-only card, Go To's Contacts rows and a
   person's Show Contact), and its second part, editing (Edit Contact, New Contact, Add to Contacts…, Delete with several
   selected, joining and leaving groups on the card, Undo), are built on GNOME; left are the card's pictures from the
   web, groups as Go To rows, the window's state kept across runs, the name's parts and each field's type, New
   Contact from pasted text, New Group, photos, import and export, and merge and duplicates; to
   check live: joining a group on a paid plan (the lab accounts are free).
   **The tray on GNOME is built** (built 2026-12-27; DESIGN.md, "The tray and the menu bar item"): the item and its
   menu, the icon's states, Run in Background and Show in Top Bar in Preferences, General, Quit in each window's main
   menu, the one "Cera is still running" notice, launching again raising the last window. Open at Login (the offer after the first
   sign-in, the switch, `--background`), Unread Count and Colour Icon are built on GNOME too (2026-12-27), and the desktop file's actions (New Message, New Event, New Contact, Mail, Calendar, Contacts, as command-line options; 2026-12-28). The menu lists the events with no Calendar window open, kept current by the background poll, and says "Not updated since 14:05", dimmed, while that poll is held back (2026-12-28; unseen on the VM). The Flatpak's Background portal is built (2026-12-28):
   the leave to run with no window, the status line in Background Apps and Open at Login through the portal, seen
   in the Flatpak on the lab VM. Left, in this order: the Colour Icon's look on a light top bar (on KDE Plasma's panel
   it keeps its colours, seen 2026-12-29), and to check: a real login start, the Invitations line live, the offline fade (the SDK's network monitor has been seen to say offline while reads worked),
   and the tray's sign-in and offline lines live, with the amber disc from Cera itself (seen on Plasma through a stand-in
   item only, since a lab account is never signed out for a check).
**Found on the VM (2026-12-28), left:** a sent message moved to Trash stays listed in Sent (the web app and the SDK both take label 7, Sent, off
on a move to Trash and keep 2, All Sent; Sent lists 2 when the account keeps moved messages in Sent, "Show Moved",
else 7: to check which place Cera opened and the lab account's setting, then refresh or event if both match); a keyring that locks while Cera
runs: the session key is now read from the keyring once, at the start, and held in memory (ARCHITECTURE.md, "Using the
SDK"), to check on the GNOME VM that an account's calendars then read rather than failing with "No user secret found".

**Releases** go out as Vox Nubis's do (the `release` skill, `ci/release.sh`; AGENTS.md, "Versioning"): Linux's
tarball and the Homebrew cask `jakobhviid/tap/cera@beta` for now.

**Before testing on the lab accounts:** opening a message marks it read at Proton, and triage moves mail. Put the lab
mail back as found afterwards (`cera-dev threads <account>` marks unread with `*`; `cera-dev act-thread <account> 1
unread <id>`), so the next round starts from the same 23 unread conversations (Jane's 9 and John's 14, every one
unread), no folders or labels, and Archive, Spam and Trash empty.

## Found, to fix (recorded, then planned into packages)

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

**From the Calendar review** (`docs/design/calendar-review.md`, 2026-12-30), each in its package there:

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
  after a move in Mail, Chosen Folders with real folders. Fixed with it: a new event made after 23:00 on GNOME lost its
  card, its time having no place in the grid shown.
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
- **The SDK's tracker pass can ask Proton's proxy twice for one message** (found with the unsteady-tests round 2,
  2026-12-31): an `open` that overlaps a pass not yet written as checked (`Privacy::checked`) starts a second, which
  asks about every picture again (`DryRun=1`, 2 more a picture). A trap of the SDK's where Cera meets it (AGENTS.md):
  coalesce the passes per message in `cera-core`, with a budget test on the fake opening a body twice at once. Rides
  with the next package in the core's bodies and pictures.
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

**Package V: the message viewer** (reviewed 2026-12-29, read only: `bodies.rs`, `links.rs`, `backgrounds.rs` and the
SDK transformer's options as Cera sets them, `body_view.rs`, `conversation.rs`, the viewer window, Print and Save as
File, `attachments.rs`, `invitation_card.rs`, `message_tools.rs`, `message_mode.rs`, `person_popover.rs` (defects only,
as it is being rebuilt) and Go To's rows for a message, against Proton's web app and DESIGN.md. "Certain": the code
says so; "likely": read, not run; "possible": it hangs on something not checked. Only the three link items were run on
the VM. Built after the maintainer has seen the plan.)

Done on `fix/links` (gated, with the VM check of 2026-12-29):
- **Written addresses are links** (maintainer's report): `https:` and email addresses in HTML and plain-text bodies,
  as Proton's web app makes them (`cera_core::linkify`), before the transformer, so they are cleaned and judged as any
  link; `http:`, `ftp:` and bare site names stay text. A plain-text body no longer goes through the SDK's own
  plain-text pass, which read a line with an address as HTML (ARCHITECTURE.md, "Using the SDK").
- **The composer links an address** typed (once finished) or pasted, by the same rules; Ctrl+Z straight after takes
  the link off. Proton's typed links (roosterjs's `matchLink`) also take `http:` and `www.` and leave email
  addresses; Cera follows the reading's rules in both: https and email, never `http:` (maintainer, 2026-12-29).
- **A link whose address cannot be read is refused** with a toast and Copy Link (`links::opening`).

Findings, most serious first:
1. **Done (V2): a conversation left takes its web views with it.** Closures kept on the pane's widgets hold the pane,
   the viewport, a body's holder and its area weakly; the view's drop lets go the tools' entries, the bodies and the
   cards; a viewer's conversation goes with its window (GTK test: `a_conversation_left_lets_its_web_views_go`).
2. **Most of a message cannot be reached by keyboard, and Space is taken from its buttons** (`conversation.rs:611-660`,
   the pane's keys in the capture phase; `areas.rs:139-153`). The notices' Load, Show, Not Spam and Unsubscribe, Show
   Quoted Text, Try Again, the attachment cards ("Click or press Space to preview", `attachments.rs:129`), the
   invitation's answers and the people's popovers are out of Tab's reach with no Go To row; Space on a focused card
   scrolls and the focus jumps to the head. Breaks DESIGN.md's "nothing in a message needs the pointer". Certain.
   Fix: let Space and Return through to a focused button or card; Go To rows for the message in view (DESIGN.md, "What
   Go To is for, and its rules": each row says what Enter does).
3. **Done (V3): each message is read as its body shows,** after Mark Messages as Read's delay, if it still shows then
   (`conversation.rs`, `Reads`): one unfolded later or arrived while the conversation is open too.
4. **Done (V3): a reopen marks nothing read,** and which are unread is the store's at that moment
   (`OpenAccount::read_as_opened`; guard: `READ_AS_OPENED`), so a viewer of a conversation read asks Proton nothing.
5. **Done (V4): The cap of three notices can drop the only Load or Show** (`conversation.rs:1574-1589`): Spam, a failed domain
   check and Auto-deleted leave remote content blocked with no button anywhere, and can drop Expires. Certain. Fix:
   never drop a notice with an action (one line for remote content and pictures with both buttons), and the actions in
   the message's menu and Go To too.
6. **Done (V1): a file that runs when opened asks first** (`cera_core::files::risk`, `attachments.rs`): a program,
   script, launcher, Java archive or web page, told from its name's last extension and its first bytes, asks "Open
   This File?" with Save… the default; Open, the preview's Open and Go To's row say "Open…" where the name tells it;
   the card's icon follows the name.
7. **Done (V1): the invitation is read once per opening** (`invitations::in_message`): afresh when the conversation
   opens, kept for a body shown again and updated by an answer from the card (guard: `CALENDAR_CARD_READ`).
8. **Done (V2): only a card's latest load shows** (`conversation.rs`, `Shown`): an earlier load answering late, and
   the files and invitation read for it, add nothing.
9. **Done (V1): one download per attachment at a time** (`files::FileLocks`, guard: `FILE_ASKED_FOR_AT_ONCE`).
10. **Done (V1): remote pictures are kept for the run** (`bodies::KeptPictures`, in memory, 64 MB an account; guard:
    `REMOTE_PICTURES_SHOWN`). The SDK's `load_image` keeps none (checked).
11. **Done (V5): The tracker count is always 0, and the shield is not built** (`bodies.rs`, `trackers_removed`; the SDK's
    `transformed` takes `utm_stripped` out of its output first, ARCHITECTURE.md, "Using the SDK", open): DESIGN.md's
    shield ("trackers removed and links cleaned") has nothing true to show. Certain. Fix: count from the SDK's tracker
    service or from the links before and after, then build the shield.
12. **Done (V1): a `mailto:` link writes from the account whose message it is**, in the Mail window it was clicked
    in (`MailWindow::new_message_from_link_as`).
13. **Done (V5): A file sent inline that is not a picture of the body gets no card** (`files.rs:72-74` drops every inline one):
    a PDF sent inline without a Content-ID (Apple Mail, phones) cannot be reached at all. Proton hides only inline
    files with a Content-ID (`getPureAttachments`). Likely. Fix: a picture of the body is inline with a Content-ID.
14. **Done (V5): The picture preview decodes on the main thread, any `image/*`, with no size cap** (`attachments.rs:327`,
    `377-382`): a big photo freezes the window; a small file declaring huge dimensions can take gigabytes; rare formats
    run gdk-pixbuf's decoders in the app. Likely for the freeze, possible for the rest. Fix: decode off the main
    thread (or through glycin), read the size first, accept png, jpeg, gif and webp.
15. **Done (V2): Print's page is let go** when the print is done, cancelled or failed, and Print reads the stored body
    opened light, so a message not yet scrolled to prints too. Left to check: a body with no background of its own
    printed in the dark style (the transformer's `prefers-color-scheme` colours may come on paper as light text).
16. **Done (V2): the wait for a body to come near ends** when the pane closes or the card goes (`when_near`; the
    frame held weakly). It goes on while the pane is folded away to the list, which shows it again as it was.
17. **Done (V5): Long or odd file names fail** (`files.rs:50` cuts at 200 characters, not bytes, so 86 CJK characters pass 255
    bytes; the SDK's `sanitize_filename` replaces only `/`, so `..`, `.` and long names break Open). Certain. Fix: cut
    to 255 bytes on a character boundary keeping the extension; Cera's rule in the SDK through a patch.
18. **Done (V1): the link question bolds the host where it stands** (`links::address_parts`).
19. **Done (V1): a clicked link finds its warning by the parsed address** (`links::warning_for`: exactly, decoded,
    then by host for a warning of the site or the text).
20. **Done (V1): Go To's link rows say "Open Link…" where Enter will ask** (`links::asks`, the click's own judgement)
    and "Open Link" elsewhere; a link the desktop cannot open says so in a toast with Copy Link.
21. **Done (V4): A screen reader likely hears nothing useful on a message's head** (`conversation.rs:1091`, `1096-1099`,
    `979-991`): the focused widget has no label, role or expanded state. Possible (not tried with Orca). Fix: the label
    and the Button role on the focused widget, `State::Expanded` kept in `toggle`.
22. Smaller, all low: done in V2, V4 and V5, but one, left on purpose unless it shows: each body is parsed four
    times as it opens (`paints_background`, `without_page_backgrounds`, `linkify`, the SDK).
- Known already, not in this package: the lock line on each message (encryption and signature, DESIGN.md "the lock,
  always present"), in "Left of step 2" below.

The plan, in order (each a package of its own, gated and merged alone):
- **V1, safety and requests** (findings 6, 7, 9, 10, 12, 18, 19, 20): built on `fix/viewer-v1`, 20's titles with it.
- **V2, memory and lifetimes** (1, 8, 15, 16, and 22's closed view): built on `fix/viewer-v2-v3`.
- **V3, read state** (3, 4): built on `fix/viewer-v2-v3`.
- **V4, keyboard and screen readers** (2, 5, 21, Show Quoted Text both ways): built on `fix/viewer-next`.
- **V5, files and the rest** (11, 13, 14, 17, and 22's remainder): built on `fix/viewer-v5`, the shield with it.

**Triage of Package V (the orchestrator, 2026-12-29).** All of V1 to V4 is worth building: V1 is safety and the
request rule, V2 a leak that grows with use, V3 wrong read state at Proton, V4 a promise DESIGN.md makes (nothing in
a message needs the pointer); finding 20's "…" on a row that will ask was decided and is built with V1. Of V5: findings 13 (an inline PDF unreachable), 14 (a photo freezes the window) and 17 (long
names break Open) are kept; 11 keeps the count's fix, and the shield was built with it in V5; 15's dark print
is checked, not built, unless seen; of 22, the cheap ones are kept and "each body parsed four times" is left unless a
measurement shows it matters.

**The next batch** (errors the maintainer finds in use, collected here and built together as one package when the
maintainer says; each with where it is and how it shows):
- **Done (Settings frame): a calendar's own settings by kind.** Every member changes their own, as the web calendar
  offers them for the kind (`CalendarInfo::changeable`; DESIGN.md, "Get Info / Calendar Settings"). Left: "Show
  others when I'm busy", which the web calendar offers only on a plan with busy slots, waits for Cera to read the
  plan's entitlements.
- **Done (Settings frame): Preferences comes up over the window it was asked from,** at its page, built on the core's
  accounts (DESIGN.md, "Settings and Preferences").
- **Done (fix/icon-bounds): the icon looks small where it is shown outside the desktop.** The shipped icon is drawn on
  GNOME's 128 grid with the empty margin GNOME's frame keeps, so shown as a picture it sat small inside its square
  beside the family's icons (maintainer's report, 2026-12-29). `draw.py` now also writes `linux/packaging/icons/picture/`
  (Ivory cut to its bounds and made square, and `-rounded`), and the page `ci/release.sh` builds
  (`site/build.py`) and the shared link's card use it (DESIGN.md, "The icon"). The software page's icon is the cut,
  rounded copy (the website's repository, 2026-12-29). Since 2026-12-30 the desktop's icons fill their square too.
- **gavekort.dk shows no website icon.** Its site answers Cera's request with an empty 202 (a bot check that wants
  a browser), and DuckDuckGo has no icon for it (404), so the fill keeps "none" a week (seen 2026-12-29 with
  `cera-dev website-icon`). Of the domains in the maintainer's report it is the one left; the others are found. Cera's
  registry (DESIGN.md, "Sender pictures", 4) is the way for a site that refuses every client but a browser.
- **Bright colours in the dark style, as a choice (maintainer, 2026-12-29: "both").** Two parts:
  2. *Colours:* **done on GNOME** (package Vivid colours): Preferences, Appearance, Colours, Soft or Vivid, in
     DESIGN.md, "The calendar's colours". Left: the Mac's (M3).
- **Making and managing events, a modern overhaul (the maintainer, 2026-12-29: "for a bit later, not this wave, but
  the next").** The whole experience of creating, editing and managing events (the popover, the quick form, the full
  form, invitees, Meet links, recurrence, reminders, moving and resizing) reviewed against modern calendar apps' design
  and interaction (Fantastical, Apple Calendar, Google Calendar, Notion Calendar, GNOME Calendar, Proton's own), then
  a design proposal in `docs/design/` for the maintainer's approval before anything is built. Planned for the wave
  after this one. **Proposal written (2026-12-29): `docs/design/events-overhaul.md`**, approved, reviewed and
  decided; its packages are in "Where things stand", Events.
- **A message is marked read as it is passed over.** Done (Settings frame, V3): After 3 Seconds is Mark Messages as
  Read's default (`cera_core::preferences::MarkRead`; an earlier After 2 Seconds reads as After 3, a kept When Opened
  stays), and each message is read once its body has shown for the delay. Checked on the VM (2026-12-29): a message
  passed over within the delay stays unread with the arrow keys and with Go To's Next.
- **To watch: one text wanted for two things in one view.** Go To's learning is keyed by the text alone (DESIGN.md,
  "One list, everywhere"), so with a message selected in the Inbox, "unread" meaning Mark as Unread or Show Unread
  Only is learned as one of them for both. Nothing to build unless it is met in use.
- **Done (Settings frame) on GNOME: Style,** Follow System, Light or Dark (Preferences, Appearance). Left: the Mac's
  (M3).

### The found work's next waves (planned 2027-01-01)

Everything in "Found, to fix" above and the smaller approved work ("After the basics", Busy Times, Insert Free Times,
"Request tests: what is left", the unsteady tests), grouped by the files they touch and by what belongs together, so
each agent's start-up is spent once on one area and each merge carries a whole area. Items joined existing packages
where they fit: Meeting links rides with the invitations (the same links and Join), the drafts' requests with the
composer (the same drafts module), the small tests with the package whose tests they sit beside, and MK, which touched
every Mac window, is split into the Mac packages that already touch those windows, its shared part first. A package
takes every line above it names, and those lines leave this file when it merges; the VM checks of a window ride with
the package that touches that window. How many run at once follows the week's pace (three or four builders).

| ID | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|
| FP | **GNOME's Preferences and the contacts area** | The Sync page's sections once, each account a row or area inside, and the "both ways" tag out of the description (approved 2027-01-01); Window at Launch goes (approved 2027-01-01); GNOME drawing the core's `rules::copy` and `rules::places` forms (from MG3); GNOME's Contacts from the System on the core's `system_contacts::Runner` (from MP); Save Contacts In's chosen account winning, as a core test on `FakeProton::with_user` (from EV1b); the Contacts window as one account while copies are on (approved 2027-01-01, DESIGN.md, "Accounts", One contacts area): no account line on rows or the card, one Groups section, New Contact and New Group… in the main account, "Only in Work (3)" in the sidebar for a follower's own contacts with Bring In and Delete, "Copied to Work" at the sidebar's foot opening Sync; the rule in the core's contact reads | `linux/cera/src/preferences/`, `linux/cera/src/system_contacts.rs`, `linux/cera/src/contacts/`, the core's `settings_page`, `settings_rows`, `contacts::area` and contacts tests | none | L | Sonnet, high |
| FR | **Requests: counted to the end, and the SDK's waste** | "Request tests: what is left": the uncounted requests counted (the core process's calendar reads for the Mac's apps, the calendar settings read, forgetting an account, a held start's first polls; the drafts' are FC's) and the quiet wait removed; "A body fetched once" shown; the two unsteady calendar-apps tests with them; the accounts test printing the core context's error cause; a conversation list's second page asking its last conversation again; the tracker pass run twice for one message, coalesced; gavekort.dk in the website-icon registry, beside the bodies and pictures code | `shared/cera-core/tests/core/` (`requests.rs`, `guard.rs`, its owner in this wave: the others add only their flows' lines), `cera_core::settle`, views, bodies and pictures, the core process's calendar serving | none | L | Opus, high |
| FC | **The composer and its drafts** | Insert ▸ Free Times… (DESIGN.md, "Calendar into a message"; the core's rule first, GNOME drawing it); "Sent from Proton Mail." shown as Proton's web app shows the free plan's footer, not as signature text (from 2.4.0's use); a draft's recipient key lookup asking `core/v4/keys/all` twice an address, guarded; the SDK drafts' key lookups and saves counted | `cera_core`'s composer and drafts, a free-times rule, `linux/cera/src/composer/` | none | M | Opus, medium |
| FI | **Invitations, Join and the event's card** | What an update changed on Mail's invitation card and Reply with a Note there (from EV3c, 10G3; DESIGN.md's card has both); overlaps in the Invitations list; the answer notice naming the answer, and a list row renamed when the calendar store changes (from EV3d); Meeting links, every service ("After the basics", approved 2026-12-31; Webex, found 2026-12-31), GNOME's side with the core's `links`; GNOME's zone page calling `zone_moved` (from 10E3); the event's card in Day with no room above or below (from EV1b: look, then place it as the new event's card is); the dark print check (Package V, 15) | `linux/cera/src/invitation_card.rs`, the Invitations popover, `cera_core::invitations` and `invite_names`, `cera_calendar::links`, GNOME's Join, zone page and card placement | none | M | Sonnet, high |
| E6 | **Busy Times** (the events overhaul's last) | Busy Times behind the plan's flag, with its count (DESIGN.md); "Show others when I'm busy" once the plan's entitlements are read (next batch); the pane's person sub-page (from EV3a) | `cera_calendar`'s new card and pane, the account's entitlements in the core | FI (the same calendar files) | M | Opus, high |
| FM3 | **The Mac's frame, Settings and build, and MK's shared part** | MK's shared part: `mac/Shared/States/` (empty, loading and one-failed states with Retry, the request guard's "Trying again at") and moving between the areas by keyboard, for FM1 and FM2 to use; notices withdrawn by a later core, the Dev build's icon, the test notification row gone (from 9C); the File menu in Mail's and Calendar's scenes (from 10F2); the Settings sheets' height, Copy Contacts To read at once after Main changes, "Just Now" going, Inherit Color dimmed, "Automatic" colour matched to GNOME, the accounts drawn on Sync (from MG3); Search Message Content's progress every 2 s (from MG2); the Intents files' warnings and `__eh_frame`; a Dev build's nested apps coming back in Launch Services after `audit --clean` (from MP); Settings' reduced motion, focus rings and VoiceOver; the Settings, Sync and frame VM checks of MG1, MG3, MP and MR | `mac/Core/`, `mac/Shared/`, `mac/Shared/Settings/`, the Intents, `ci/mac.sh` | MR2, MP2 | L | Sonnet, high |
| FM1 | **The Mac's Mail, finished** | Show Mail from a person, the card and Contacts (`act:show-mail`, `Route::Search`; from MD, MI2, 10F2); No Results' Search All Mailboxes; triage, Reply and the pickers on a message opened from the suggestions, with the focus (from MD); Show Message beyond the Inbox (from MI); Go To's New Folder… and the Next event row on time (from MA); Reply All left out or dimmed, not refused (from MC); Forward as Attachment in a viewer (from MV); the invitation card keeping its place (from 10G3); undo after an automatic link and the signature drawn twice (from MF); the person inspector's lists from `person_lists` (from MI2); FC's Mac half (Insert Free Times, the footer); MK in Mail's windows (FM3's states, VoiceOver over the list and cards, focus rings, reduced motion); the Mail VM checks of MC, MD, MF, MB, MB2 and MV | `mac/Mail/`, `cera_core::mac_menus` | MM, FM3, FC | L | Sonnet, high |
| FM2 | **The Mac's Calendar and Contacts, finished** | Open on found events and the zone picker's icon (from 10E3); the inspector's width and the empty time after a paste; "Invitees" in the alert, Email Attendees… and the popover, and `found::short_day` on `DateWords` (from MI); the booking page's Delete; ⌃⌘= on a US keyboard (from MH); `CalendarGrid.swift:750`'s main actor warning; Vivid, the Mac's choice (docs/parity.md); Contacts' row menu, the words still Swift's and "Not Now" keeping the import (from 10F2); the Contacts app as one account while copies are on, FP's Mac half (the sidebar's "Only in Work" and "Copied to Work", from the core's reads); FI's Mac half (what an update changed, overlaps, Meeting links and Join) and E6's if merged by then; MK in Calendar's and Contacts' windows; the Calendar and Contacts VM checks | `mac/Calendar/`, `mac/Contacts/`, the core's words for them | MM, FM3, FI | L | Sonnet, high |

**Waves:** **F1**, beside MP2, MM and MR2 (no file of theirs): FP, FR, FC and FI. **F2**: E6 after FI; FM3 once MR2
and MP2 have merged. **F3**: FM1 and FM2 side by side once MM and FM3 have merged. MK's row above is replaced by FM3,
FM1 and FM2. Then Meet's MN4 to MN7 (MN4 after FI, which settles the links and Join it builds on, and after the
maintainer's answer on the camera dot, "Proton Meet inside Cera"; Proton's Meet core sending the joining name in the
clear, from MN2, goes with MN4).

**Not in a package, and why:** questions for the maintainer, asked one at a time when their package comes: which
address the signature case arrived on (2.4.0's use, with FC), the Invitations rows' note (10E3, with FI), the
Favorites heading on the Mac (MB2, with FM1), warnings as errors in the Mac's build once clean (after FM3); the text
blinking while a reply is written waits for real hardware, which the lab lacks; `get_attachment` in the Mac's sandbox
and "one text for two things" are watched, nothing to build until met; a zone in the sentence is later (EV1b); Login
Items cannot be read on a VM without osascript or sudo, so it stays unread and said; `cera-dev`'s cancelled task waits
for a backtrace. The "Left" lines under M1, M2 and the earlier waves are not in this plan: they wait for the ROADMAP
cleanup the maintainer parked (2027-01-01).

### The found work in waves (planned 2026-12-29)

Everything above, in waves of packages that touch different files, so the agents of one wave never meet in a file;
the viewer's packages share `conversation.rs` and are one track, built by one agent one package after another.
Each package is gated and merged alone; a beta after each wave.

- **Wave 1** (5 packages, three agents at a time; Go To moved up, its files apart from the others, 2026-12-29):
  - *Viewer V1, safety and requests* (Opus): findings 6, 7, 9, 10, 12, 18, 19 and 20's toast.
  - *Pictures* (Opus): no contact photos, the website icons' search, the account's picture and its upload.
    `senders.rs`, `pictures.rs`, `preferences/account.rs`, `avatars.rs`.
  - *Go To's rows and ranking* (Opus): what is in view ranked one tier up (after a look at how VS Code, Raycast and
    others rank), richer person rows, the other kinds where rows look alike, the card's height.
    `one_list.rs`, `goto.rs`, `go_to_window.rs`, `cera_core::one_list`, `shared/quickpick`.
  - *Headers* (Sonnet): the top-left pair in all three windows and the reading header's groups.
    `mail_window.rs` (headers), `calendar/mod.rs`, `contacts/mod.rs`, `search_toggle.rs`, `header_fit.rs`.
  - *Settings frame* (Opus): a calendar's own settings by kind, Preferences from any window, and the Style
    choice (Follow System, Light, Dark).
    `calendar/properties.rs`, `cera_core::calendar::own_settings`, `application.rs`, `preferences.rs`.
- **Wave 2**: merged (the last, Pictures' third round, 2026-12-30).
- **Wave 3**: merged (Drafts, and the viewer: Standard, Light, Dark, a message's own actions, V4).
- **Wave 4**: merged (Viewer V5, files and the rest; the message viewer's review is done).
- **Events, a modern overhaul: the plan from both flow reviews (approved by the maintainer, 2026-12-30: "its approved
  to make the changes and plan all this in").** *E1*, *E2*, *E3*, *E5* and the calendar review's *C0* are merged. Two
  independent reviews of the whole flow, `docs/design/events-flow-review.md` (A) and `docs/design/events-flow-review-b.md`
  (B), agree that making an event starts modern and everything after it is old: changes wait for Proton, every deeper
  edit is a modal form, meetings ask modal questions, and the invitee is second class. They replace the rest of
  `events-overhaul.md`'s plan (E4a, E4b, E5b, E6) and fold in `calendar-review.md`'s C1 to C5. **Decided:**
  - **Work is first class in the new card** (maintainer): people are added in the card itself, as rows with
    suggestions from contacts (optional by a row's menu), and a Proton Meet link by a row, not only by typing them
    into the sentence; nothing a meeting needs sends the person to another window.
  - **The side pane replaces the form and Details… entirely** (A's question 2, B's 1); a bottom sheet under 600sp.
  - **Changes show at once,** marked while Proton is asked and moved back if it refuses; the grid follows a card
    still open; Escape discards a held change, and a held change is shown as held.
  - **Mail to the people of an event waits, with Undo, instead of asking** (A's question 1, B's 2): invitations,
    updates, cancellations and answers wait the account's Undo Send delay (at least 5 s); the card or pane says
    beforehand who will be told, the toast names them with Undo, and an undone change sends nothing. The series
    question becomes a small popover on the event. The four alerts go.
  - **The default button names what Enter does** ("Add and Invite John", "Send Update"; B's question 3).
  - **The invitee owns their copy:** their own reminders and calendar, what the invitation overlaps, "you" for
    themselves, a note with an answer (A's question 3: an SDK patch), what changed in an update, a mark for Maybe, a
    cancelled copy with Remove on its card.
  - **Join on every event with a meeting link,** stronger from ten minutes before (B's question 4).
  - **Busy times** behind the plan's flag, with their budget test, checked live once a paid account is there (B's
    question 5).
  - **The calendar review's four questions,** taken as recommended on the maintainer's approval of its plan
    (reversible): past events quieter (a paler fill, never faded words); a later event over an earlier one,
    indented, when it starts 30 minutes or more after it; the window opens on today unless closed less than an hour
    ago; in the Calendar window, Go To's last row and the main menu say Search Events, Search Mail just before it.

  **The waves** (the orchestrator's, 2026-12-30). Each package's brief names both reviews' sections it builds.
  - **EV1** merged 2026-12-30 (*EV1a* changes shown at once, *EV1b* the flow's defects, *EV1c* time zones); A's A5,
    A8 and A14 go with EV3a and EV3b.
  - **EV2, after EV1a:** *EV2a, The New Card* merged 2026-12-30 (`cera_calendar::new_card`: people rows, the Meet
    line, the default button naming Return, the title shown, the opaque placeholder dragged past midnight, the
    non-grabbing card, `popovers::unparent_when_closed`).
    *EV2b, C1* merged 2026-12-30 (`cera_calendar::layout::stack`). *EV2c, C4 and
    C5* merged 2026-12-30. *C2 and C3* merged 2026-12-30 (`colours::Soft`, the now-line over events,
    `view::lay_out_month`'s dot rows, the agenda opening at today with the earlier days folded). **A beta after EV2.**
  - **EV3, after EV2a:** *EV3a, The Pane* merged 2026-12-30 (`cera_calendar::pane`: the pane in place of the form and
    Details…, its sub-pages and the held bar, Delete as an icon in the card's and the pane's header).
    *EV3b, Telling People, with Undo* merged 2026-12-30 (the change waits the Undo Send delay in memory, the series
    popover, the pane's This Event | All Events, the core's `series_question`, `told_in`, `put_back`). *EV3c, The Invitee* merged 2026-12-31 (`cera_calendar::invitee`, SDK patches 0028 and 0029:
    a note with the answer, the person's own reminders kept by an answer). *EV3d, The Calendar in Mail* merged 2026-12-31 (`cera_core::invite_names`, `notify::once`,
    the card kept in place while answered, the calendar's dark marks lifted to 3:1). Last, *E6, Busy Times* (Opus).
  - **The Mac:** *10D* after EV2b (the core's layout settled), *10E* after EV3.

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
they cover are gone. Left:
- **The quiet wait goes** (the maintainer's rule of 2026-12-31: a test never measures by time). `settled_count` in
  `guard.rs` still ends with a quiet moment, since 11 tests see requests the core does not count yet;
  `cera-settle-late` names them: the SDK drafts' key lookups and saves; the core process's calendar reads for the
  Mac's apps (which keep `the_calendar_apps_changes_ask_what_gnomes_window_asks` unsteady, 1 of 9 under load); the
  calendar settings read; forgetting an account; a held start's first polls. Count each, then remove the wait.
- **A body fetched once:** the start-after-a-day-away scenario (`requests.rs`) shows the content index asks nothing for
  a body the SDK's prefetch of new mail stored (ARCHITECTURE.md, "Search Message Content"); with the next core package.
- **Wasted requests in the SDK** (guarded in `cera-core`, "Guard every trap in Proton's SDK"): a draft's recipient
  key lookup asks `core/v4/keys/all` twice for each address; a conversation list's second page starts at its last
  conversation and asks that conversation's messages again (R8, pinned in `requests.rs` as "the threads listed", 4
  the first time).

## Priority: following Proton's changes, the API's part

`cera-upstream` reports what changed in Proton's code by the part of Cera that uses it (`third_party/README.md`).
Left:
- **The API itself:** contract tests that make the requests Cera's mocks stand in for (sign-in, calendar, alarms)
  against the lab accounts and compare the answers' shapes with the mocks', so a change at Proton's servers shows
  before a person meets it. The reads Cera builds itself done (2026-12-26, `cera_core::contract`, `cera-dev
  contract <account> [record]`): settings, calendars, a calendar's bootstrap, events, one event, its change log and
  alarms, a series' chain by its UID, and a page of the contacts' cards (2026-12-27, for their fill), and the booking pages' list (2026-12-28; a page too where the account has one), eleven reads, each answer read with Cera's type and its shape (keys and JSON types, no values) compared
  with the one recorded in `shared/cera-core/tests/contract/`; the calendar tests check their mocks fit the
  recorded shapes. Recorded from lab account A, and clean on a second run. Cera's event writes the same day (`cera-dev
  contract <account> writes`: one event made a month ahead in the first calendar and deleted, both sync answers
  recorded, and the tests' sync mocks checked against them). Left: the SDK's own requests (sign-in, mail; Proton's
  SDK carries those, and its updates through `cera-upstream`), and Cera's other writes, which cannot be undone or
  need a paid plan (a calendar made, contact groups), checked by hand against the lab accounts so far.
- **Which SDK revisions to follow:** decided 2026-12-25, Proton's release tags (`mail-uniffi-v…`), never `main`
  between them, each update through a beta first since the SDK's migrations cannot be undone. Cera stays on 2ecb794
  (`main`, 2026-06-24, newer than the last tag) until a tag newer than it appears (`third_party/README.md`).

## Caching: the store fills a little ahead (docs/design/caching.md)

The maintainer's direction of 2026-12-27, decided in `docs/design/caching.md`. Built: step 1, every contact's card
kept on this computer (ARCHITECTURE.md, "Contacts"); checked on the fake Proton and the export's answer against lab
account A, not yet on the VM (both lab accounts held every card already, so the fill there asked nothing). Step 2,
attachments kept encrypted across runs (patch 0017; ARCHITECTURE.md, "Signing in"): a restart asks nothing for a
picture seen before. Step 3, the calendar's year (three months back, twelve ahead, paced; ARCHITECTURE.md, "Calendar"): built; on the VM a fill of six missing parts a calendar (24 requests) ran at 24 a minute and stopped by itself, and a start with the range kept asked nothing. Step 5, content search, on for every account by default (maintainer, 2026-12-28), its fill as Proton's web app's (patch 0020; ARCHITECTURE.md, "Mail" and "Using the SDK"): built; on the VM one lab account's 27 messages filled with four requests, and a restart asked nothing again; at 10,000 messages 667 requests by its pages of sixty (the web app's 668) and an index of 2.1 MB, measured on the fake Proton. Left, in this order, each with its request-budget test in `tests/core/guard.rs`:
4. *(built 2026-12-28: the refresh indicator, `states::Updating`; left: the Contacts card's)*
6. **A cap on kept bodies** (2 GB an account, oldest message first, never a draft's or the outbox's), only once the
   stores are measured on real use to need it.
Also left for step 1: a fill when an account is added while Cera runs (today, the next start), and Preferences
showing how many cards are kept, if wanted.

## Priority: the app icon

The maintainer's priority (2026-12-26). The new icon was approved on 2026-12-29 (DESIGN.md, "The icon"): one dot of
wax in three roles, on three grounds (Ivory, the default in both styles; Ink; Red), its dot red or violet, in GNOME's
frame and the Mac's rounded square, and the symbolic icon, a solid letter with its flap cut
(`linux/packaging/icons/draw.py`). It replaced the tablets and envelopes in 2.0.0 (released 2026-12-29), with the fixes of
the same days, as the rebrand is a new identity (maintainer, 2026-12-29). Left, in this order:
- **GNOME:** built (2026-12-29; DESIGN.md, "The icon"; ARCHITECTURE.md, "Linux"): Preferences, Appearance, App Icon
  (a ground for each style, Seal Wax, Frame), through the launcher entries' `Icon` as Vox Nubis's `app_icon`, hidden in
  the Flatpak; the top bar icon and its states, symbolic and in colour. Left: the dash and the app grid in the
  Flatpak, which only a VM with it can show.
- **The Mac** (8D, 2026-12-30): `mac/make-icons.py` draws `mac/Icons/` from draw.py (each app's Icon Composer
  documents and catalogue, every look, the core's mark as Mail's, the menu bar's four template images). Left: wiring
  them into the targets (each app takes `mac/Icons/<App>/`, the core `mac/Icons/Core/`; `AppIconDev` in Debug), and
  seeing the Dock, ⌘Tab, Login Items, notifications and the menu bar's key badge at 1x on the VM.
- **The Dev build's icon** (`dev.hviid.Cera.Dev`): drawn on GNOME as a blue dot, which marks the Dev build without
  adding anything to the drawing (Verso's has a blue corner, Vox Nubis's an orange tag); on the Mac
  `AppIconDev` (8D).

## M0: the core's foundation, proved end to end

The first real step: Rust that talks to Proton from end to end, with no window. Each item settles a claim
ARCHITECTURE.md marks *unverified*.

Checked against Proton on 2026-12-25 with the two lab accounts (`cera-dev`): the session reaches Mail, Calendar and
Contacts (`reaches`); each inbox lists, a message's body decrypts, a message sent from each account arrives in the
other's inbox (`inbox`, `read`, `send`). A short run must ask for events itself (`catch_up`) before it lists: the
SDK's list comes from its cache, and the loop's first poll would come after the run ends.

Threads, checked the same day (`cera-dev threads`, `thread`, `reply`): each inbox lists its threads, a thread opens
with its messages from All Mail, and a reply sent from one account joins the thread in both. Proton delivers a few
seconds after it confirms the send, so the other account's catch-up can come too early.

Calendar, checked the same day (`cera-dev calendars`, `week`, `calendar-changes`): the account's calendars list; one
week of events comes as the web calendar asks for it (four event kinds, pages of 100), each decrypted with the
calendar's key and its parts merged, a weekly event expanded by `cera_calendar::recurrence`; a calendar's change log
reports an event made in Proton's web calendar. Open: the person's zone must reach the core by its IANA name (the
platform's `Clock`); without one (a toolbox with no zone name) the range is asked for in UTC.

Patch 4 in a running loop, checked the same day (`cera-dev poll-interval`): with Jane's account open, polls came 45 s
apart; the interval set to 20 s at 21:52:08 brought the next poll at 21:52:28 and the one after at 21:52:48. Each poll
is three requests (core, mail and contacts events). The SDK also posted to `data/v1/stats/multiple` 30 s after the
account opened: its metrics reach Proton, which is the open question under "To decide".

Mail on disk encrypted the same day (patches 0008 and 0009, `cera_core::stores`): every store is SQLCipher under a
key derived from the keyring's session key; the lab's plain stores were encrypted in place and both accounts opened
from them with no new sign-in; a message read from Proton afterwards is nowhere on disk in the clear, and opened
attachments are cleared when the core opens and closes.

1. **Signing in again to an account already kept** (Sign In Again) against Proton. Against the fake server it is
   done (2026-12-25): a failed attempt leaves each account as it was, and a sign-in to a signed-in account gives
   `SignInError::AlreadySignedIn` and keeps its session (patch 0007, `SignIn::put_back`; ARCHITECTURE.md, "Using the
   SDK"). Against Proton the same for lab account A (2026-12-26: Proton's page in a browser where Jane was signed
   in on the web, Jane chosen and confirmed; Cera answered that the account is signed in already, both accounts
   opened from their kept sessions afterwards, and Jane's session list showed Cera's kept session alone, the new
   one ended). Done for an account Proton signed out too (2026-12-26, in the GNOME app on Cera's VM): Jane's VM
   session revoked on the web, the running window noticed at its next poll and named her, Sign In Again through
   Proton's page brought her inbox back (fetched again, since the SDK wipes a revoked account's mail), and her
   session list then held the new session, `cera-dev`'s and the web's, `cera-dev`'s still working.
2. **Mail's checks without Proton, what is left** (`cera-core/tests/core/mail.rs` covers the inbox's order and count, a
   body decrypted and kept, an undecryptable body, sends in the clear and encrypted to a Proton key, a refused and an
   unanswered send, an event's new message, a refused poll, and since 2026-12-25 a send with undo-send's delay, which
   Proton holds so the send returns at once, a body in MIME with attachments, and events in pages, all applied by one
   catch-up): the inbox without its label (the guard for `Mailbox::with_remote_id`) cannot be set up, as the SDK
   makes the system labels itself. An event poll with `Refresh` set is tried too (2026-12-25): the SDK starts mail
   over (settings, incoming defaults and each kind of label once more, each once; the lists from Proton on their
   next scroll), so the inbox shows what no event named. Nothing else is left here.
3. **The Mac check from Linux:** whether a C cross toolchain for `aarch64-apple-darwin` is worth having in the gate,
   or the Mac's own build is the check. So far the Mac's own build is the check: `mac/build-rust.sh test` there, about 4 minutes (7A,
   2026-12-30: 1,810 passed).

## M1: the core

- Accounts, sign-in and sign-out, the merged views, rows and their diffs, actions with their pending state.
  Lists kept open (2026-12-26): `OpenAccount::open_place` gives a `PlaceView` (the SDK's scroller kept open, its
  updates as `Changes` by key and fingerprint) and `MergedView` merges several accounts' (`views::merged`), each
  asking for more only when the window does, once at a time; tested against the fake (rows then a read in place,
  two accounts newest first, a page that brings nothing stops the asking). Their feed for a window, the same day
  (`views::feed::Feed`, for GNOME and the Mac alike: the view kept current on the core's runtime, the window woken
  once per burst and taking on its own thread what changed since its last take, only the inserted and changed rows
  handed over; tested with a window that keeps its list from the takes alone). Left: `cera-bridge`'s UniFFI
  wrapper of it (M3).
  Sign-out done in the core (2026-12-25): `OpenAccount::sign_out`, `cera-dev sign-out`, tested against the fake
  (not run against Proton, as signing a lab account in again costs a real sign-in).
- Mail: folders and labels, threads, bodies cleaned, the composer's document model and HTML, drafts, sending, search.
  Folders and labels started (2026-12-25): `OpenAccount::places` (the SDK's `Sidebar`: system places, the folder
  tree, labels, each with its count and, as the person's mail settings say, its colour; read from the store, no
  request) and `OpenAccount::messages(place)`; tested against the fake, and listed for lab account A (its drafts
  hold the send taken back). Actions on messages the same day: `OpenAccount::act` (read, unread, star, move, label,
  delete) returns once the SDK's store has the change, with a `Pending` that waits for Proton's answer (a refusal
  puts the store back); tested against the fake, and read then unread for lab account B with `cera-dev act`. On
  threads too (`act_on_threads`, as shown in a place; `cera-dev act-thread`, the same check for B). A move is taken
  back with `Pending::take_back` and `OpenAccount::take_back` (cancelled when Proton has not got it yet, moved back
  otherwise; tested). Folders and labels made, edited and deleted (`create_folder`, `create_label`, `edit_folder`,
  `edit_label`, `delete_place`, in Proton's 20 colours, `places::palette`); tested against the fake, and a label made
  and deleted again for lab account A. Each row's pending mark: decided (2026-12-25) that a window marks the rows it
  acted on while it holds their `Pending`; the SDK keeps no per-message flag, only its queue's private keys, so the
  core adds none (reversible: a queued action that outlives a restart then shows no mark). Search the same day:
  `OpenAccount::search` (the SDK's hybrid search, the store and Proton's `Keyword`), tested against the fake and run
  for lab account A with `cera-dev search`.
  Undo after a send, the core's part done (2026-12-25): `send` and `reply` return `Sent { id, undo_until }` (the
  result's `undo_timestamp`), and `OpenAccount::undo_send` queues the SDK's undo and waits for Proton's answer,
  `MailError::TooLateToUndo` once delivered (tested against the fake; against Proton, lab account A sent to B and
  took it back within its 10 s, and B never got it). Left: the window's undo bar.
  Drafts, the core's part done (2026-12-26): `OpenAccount::save_draft`, `draft`, `update_draft`, `send_draft` and
  `discard_draft` (`cera_core::drafts`, plain recipients, subject and body); tested against the fake (saved and read
  back, changed, sent, discarded), and saved, read and discarded for lab account A with `cera-dev`. Discarding goes by
  ID, as opening a synced draft fetches it from Proton first. The composer's document behind
  `DraftFields::body` the same day: written as HTML or, for an account that writes plain text, as text
  (`Document::from_text`, `to_text`), so text with `<` or `&` is no longer taken for markup (`send` and `reply`
  too; tested, and a draft with "A < B & C" saved, read back and discarded for lab account A). Cc and Bcc the same
  day (`DraftFields::cc`, `bcc`; tested). A draft held open (`OpenDraft`, from `new_draft` or
  `open_draft`), as a composer window holds it, so saving, attaching and listing ask Proton nothing past the one
  fetch when it opens; files attached and taken off from the SDK's queue (`attach`, `files`, `detach`; tested: the
  upload reaches Proton and the file shows uploaded). A new draft begins with the address's signature (the
  SDK writes it, and Proton's footer where the plan has it; tested through `OpenDraft::fields`). The From address
  chosen the same day (`OpenDraft::senders`, `sender`, `change_sender`: the SDK swaps the signature by its marked
  block, which the composer's document keeps as a block of its own, and the public key where the account attaches
  one; tested with two addresses; lab account A has one address, so `cera-dev senders` lists only it). Pictures in
  the body the same day (`OpenDraft::attach_picture`, `detach_picture`, `picture`: put in as Proton's apps put one,
  inline by a content ID the SDK makes, shown from the SDK's copy before it reaches Proton; `DraftFile::inline`
  keeps them out of the list of files; tested, and put in a draft, read back and discarded for lab account A with
  `cera-dev attach-picture`). Taking a picture out of the draft's files when the composer takes it out of
  the body is the window's call (`detach_picture`), so an undo can put it back. What the composer window needs, the
  same day: strikethrough and the person's own quotes in the document (`Marks::strike`, `Block::Quote`, written as
  RoosterJS writes them), the document as a text view's lines and back (`composer::lines`), a save with nothing
  changed asking nothing, a draft never saved thrown away with no request (`OpenDraft::discard`), Proton's
  "(No Subject)" read as none, the account's sending addresses with no draft (`sending_addresses`), a draft moved to
  another account's address with its signature (`new_draft_with`), a thread's draft (`draft_in`), and whether a save
  waits to be online (`Pending::settled`, `OpenDraft::online`); tested against the fake.
  Bodies cleaned, the core's part done (2026-12-26): `OpenAccount::open(id, Showing)` (`cera_core::bodies`) gives
  the body through the SDK's HTML transformer (scripts and tracking parameters out, remote content and embedded
  pictures as the person's mail settings say unless the window asks, the quote left out until asked for, as
  Proton's apps do) with its notices (`Notice`: phishing, spam, expiry, remote content hidden, the sender not
  authenticated, and the rest of the SDK's banners); tested against the fake with bodies encrypted to the test
  account, and opened for lab account A with `cera-dev open`. A body's pictures come from `OpenAccount::picture`
  for the window's own URL scheme: inline ones from the message, remote ones over `https` through Proton's image
  proxy when the person has it on (tested against the fake). A body hard to read in dark mode shown light on asking
  (`Showing::light`, Proton's light override: only the light colours put in; tested), the same day.
- Notifications' decisions and the background interval.
  The decisions done in the core (2026-12-26): `cera_core::notify` (new unread mail in the inbox or a chosen place,
  from when watching began, not in a muted thread or the one open and focused; posted once, withdrawn when read
  elsewhere, moved away or gone; more than three at once from an account make one summary, which shrinks as its mail
  is read), unit-tested, and `OpenAccount::arrivals` reads them from the store with no request (tested against the
  fake). Decided: a message read and marked unread again is not news; the next run starts from the newest notified
  (`Notifications::newest`). The loop on the store's changes too: `OpenAccount::notifier` follows the SDK's
  message watcher, one look per burst of changes, `focus` and `set_watch` for the windows (tested: mail in through
  an event is posted, read here is withdrawn). Kept across runs as well: `OpenAccount::kept_watch` (from after the
  newest decided on, or from now on a first run, so it does not bring up every unread message) and
  `Notifier::mute`, in two Cera tables in the account's own store. The interval behind the same day: 60 s, never
  sooner than Proton's `EventLoopInterval` flag asks (`cera_core::pace`, `cera-dev pace`; none set for lab account A).
  Posting on GNOME built 2026-12-27 (`linux/cera/src/notifications.rs`; ARCHITECTURE.md, "Notifications and running
  in the background"): new mail, reminders (Proton's alarms, kept by their own fetching step, read from the store; the store kept current by each account's calendar timer, every 30 s with a window open and every five minutes with none, "Calendar", "Kept current") and
  invitations from the calendar store, with their buttons, withdrawn by IDs of the account and Proton's IDs; an
  account to sign in again once; Preferences' Notifications page (New Mail per account, Calendar Reminders, New
  Invitations), found by Go To. Left: a sender's picture as the icon; the Mail window's focus told to the notifier
  (today a notification for the conversation being read is left out by the window); "Anna accepted Design review";
  invitations also from the invitation's mail; the call to `Core::poll_interval_for` as windows come and go; the Mac. Checked on the lab VM
  (2026-12-28): new mail and its buttons, the click, withdrawing when read elsewhere and at quit, no backlog
  after a restart, an invitation and Accept, a reminder at its minute and Snooze, the page and Go To, about four
  to six requests a minute per account throughout. To check: the lock screen (the headless session cannot be
  locked); Join on a reminder whose event has a link; a Calendar window opened by a click in GNOME Shell's
  notification list took no clicks or keys on the VM (the same action through D-Bus, with or without an activation
  token, works), to try with a real pointer before deciding it is Cera's.
- Each account's "Collect usage diagnostics" (`UserSettings.Telemetry`) read and changed, for Preferences: the SDK's
  reports to Proton follow it (decided 2026-12-25). The core's part done the same day: `OpenAccount::usage_diagnostics`
  and `set_usage_diagnostics` (the web app's `PUT core/v4/settings/telemetry`, its answer kept, so the SDK's
  `TelemetryService` and `UserMetricService`, which read the stored setting before each report, follow at once);
  tested against the fake, and turned off and on again for lab account A with `cera-dev diagnostics`; its switch is
  in Preferences, Privacy and Security, with the account's other settings at Proton.
- `cera-calendar`: the store, ranges, recurrence, the layout, creating and editing, reminders, invitations.
  Creating, changing and deleting an event done in the core (2026-12-26): `OpenAccount::create_event`,
  `update_event`, `delete_event` (`cera_core::calendar::edit`), one `PUT calendar/v1/{id}/events/sync` each, the
  event split into Proton's parts as the web calendar splits it (times and rule signed, the words encrypted, the
  calendar's status signed), signed with the member's address key; a change keeps the event's session key, its
  repetition, notifications and colour, and moves SEQUENCE on when the time changes. Tested against the fake (read
  back through the SDK's decryption, all-day dates) and for lab account A with `cera-dev create-event`,
  `update-event`, `delete-event` (timed, then all day, then gone; Proton reads the times as written). An event's
  fields for an edit window (`OpenAccount::event`), its repetition (an RRULE, read as Proton's iCal crate reads it;
  a new rule drops the old rule's exceptions) and its own reminders or the calendar's (`Reminder`, sent as the web
  calendar's `Notifications`), the same day: tested, and a weekly event with two reminders made, read back and
  deleted for lab account A. Moving an event to another calendar the same day (`move_event`, as the web calendar's
  calendar switch: made in the new calendar from the same event, its session key sealed to that calendar's key and
  Proton told its source, then deleted from the old one as moved; tested, reading back in the new calendar, and
  tried live with lab account A's second calendar, below). One occurrence of a series, or it and the following
  ones, or the whole series, changed or deleted the same day (`occurrence`, `update_occurrences`,
  `delete_occurrences` with `Occurrences`, as the web calendar's recurring actions: a single edit with the series'
  UID and a RECURRENCE-ID, an EXDATE, the series ended the day before with an UNTIL or a smaller COUNT and a new one
  split off with its own UID; the changes of one action in one request; a series given a new time loses its single
  edits): tested against the fake, and for lab account A with `cera-dev change-occurrence` and `delete-occurrence`
  (Proton's web calendar shows Cera's events, its single edit and its split series as its own, 2026-12-26: times,
  zone, reminders and rule; an event renamed and placed on the web reads back in Cera with its reminder)
  (one changed and moved, one deleted, the changed one deleted, a COUNT series split, both deleted; Proton read each
  back as written). The store the same day (`cera_core::calendar::store`, ARCHITECTURE.md, "Calendar"): the ranges
  a view read kept in Cera's tables in the account's store, events in Proton's sealed form; a range inside a kept
  one read without asking Proton; each calendar's change log followed from before its first fetch
  (`poll_calendar`: a deleted event forgotten, a changed one fetched again by itself when read, Proton's refresh
  starting the calendar over); Cera's own changes kept from Proton's answer. Tested against the fake, and for lab
  account A with `cera-dev week` and `poll` (a first look 5 requests, a second none; an event made shows with no
  fetch; the poll after Cera's own change fetches nothing again; a delete gone at once). A whole series
  changed in its words or reminders with its times and rule kept carries them into its single edits, which keep the
  rest of their own; one left as it was is not sent (the web calendar's "smart rules", `getUpdateSingleEditMergeVevent`;
  tested against the fake, and for lab account A with `cera-dev change-occurrence` and `update-event`: the changed
  occurrence took the series' new title). A series deleted takes its single edits with it, as the web calendar
  deletes all of a series' events (one with attendees keeps them; tested against the fake and for lab account A).
  The calendar's bootstrap kept in the store the same day, as the web calendar keeps it (fetched again on
  `CalendarKeys` in the change log, a refused change, or keys that no longer open): a view read, a change and the
  reminders no longer ask for it each time, and a kept week reads offline; tested against the fake, and live (a
  second `cera-dev week` asked Proton for the calendar list alone).
  Changes shown before Proton answers and kept while offline the same day (`edit::ahead`, the outbox and Cera's
  own IDs in the store; ARCHITECTURE.md, "Calendar"): tested against the fake, with a connection the test cuts (shown
  while the request is on its way, undone when refused; offline, a new event, a change to it and another's deletion
  shown at once and sent in order once back, the change folded into the one that made the event). Cera's own
  requests that never reach Proton now read as offline (`Problem::of` reads `muon`'s error as the SDK does). The
  first change after the connection drops waits out the connection's retries before it waits in the outbox (shown at
  once all the same); after that the SDK's network monitor knows. A change made offline that Proton refuses once
  back is undone and kept (`OpenAccount::refused_calendar_changes`, given once each; tested). Left: the window's
  notice for it (M2, M3). Cera's own IDs go with their event (deleted at Proton, refused, or made and deleted while
  waiting), and one gone is answered without asking Proton (tested).
  The poll's cadence and a watch on the store the same day
  (`PollPlan`, `poll_due`, `watch_calendar_store`: every calendar asked at Proton's interval, 30 s, while any of
  Cera's windows is open, as the web calendar asks each while its tab is open, and the shown ones every five minutes
  with none (maintainer, 2026-12-29), on one timer per account, a failed ask waiting its turn; a calendar no view read
  never asked; the watch rings after each change to the kept events): tested against the fake (`guard.rs`); the Mac's
  windows tell the same timer (M3). Reminders the same day
  (`reminders`, `DueReminder`, as the web calendar's alarms: Proton's own, the next two days of every calendar kept
  and fetched again two minutes before that runs out, kept current from the change log's `CalendarAlarms`, each with
  its event's words and its occurrence's start; one missed by more than a minute left out, one whose event is gone
  dropped, since Proton's log does not delete a deleted event's alarms): tested against the fake, and for lab account
  A with `cera-dev reminders` (an event with a 15-minute reminder made, its alarm brought by the poll with its
  title, then deleted and its alarm dropped). Left: each platform's posting at the time (M2, M3).
  Invitations read and answered the same day (`cera_core::invitations`, through the SDK's RSVP support as Proton's
  apps use it: an invitation or an event reminder found in a message from its headers or its `invite.ics`, its
  event looked up in the person's calendars; the window's state worked out as the SDK's bindings do, from answerable
  to cancelled, outdated, not in a calendar or a reminder only; an answer written into the event and mailed to the
  organizer): the states unit-tested; for lab account A, Proton's reminder mail of an event with an email reminder
  read with `cera-dev invitation` (its title, times, calendar, a reminder of an event to come; the message's body
  and pictures as opening it fetches, then the calendar's bootstrap and the event). To check: answering a real
  invitation (`cera-dev answer-invitation`), which needs a calendar for the one invited (below).
  Events with attendees the same day (`EventFields::attendees`, `Invitee`; `cera_core::calendar::edit`'s `invite`,
  as the web calendar: the event made alone, the invitation mailed, the attendees added with their tokens and the
  session key sealed to each Proton attendee; on a change an update, invitation or cancellation to each as it
  concerns them, a new time asking everyone again; a cancellation before a delete; the mails through the SDK's direct
  send, patch 0012): tested against the fake (a Proton and an outside attendee invited, the outside one taken off,
  the event deleted), and live from lab account A to lab account B with `cera-dev create-event`, `update-event`,
  `delete-event` (B got the invitation, the update and the cancellation, and B's `cera-dev invitation` read each
  through the SDK, the last as cancelled; an invited create costs the bootstrap, two syncs, one canonical lookup, one
  key lookup per attendee, the zones and the send). Answered the same day, once lab account B had a calendar (below):
  Proton put A's invitation in B's calendar by itself, B answered yes with `cera-dev answer-invitation`, and A's
  event read B's yes back; deleted by A, B's copy stayed marked cancelled (`EventOccurrence::cancelled`, as the web
  calendar strikes it through) until B removed it. To check: the web calendar showing the event with its attendees.
  Removing an invitation the person had said yes or maybe to declines it first, as the web calendar does (a
  `METHOD:REPLY` to the organizer, then the answer at Proton): tried live (B said yes, then removed it; A got the
  decline and read B's no). An outside attendee's answer by mail (`METHOD:REPLY`) applied when the organizer opens
  it, as the web mail app does (`apply_reply`, `cera-dev apply-reply`: the answer on their attendee at Proton with
  the reply's DTSTAMP; not for a later answer held already, another SEQUENCE, one occurrence, or a Proton account's
  reply, which Proton applied): tested against the fake. To check: live, which needs a mail account outside Proton
  to answer from. Left: one occurrence of a series with attendees (refused, as the web
  calendar changes such a series as a whole), moving an event with attendees (refused, as the web calendar refuses it).
  Calendars made the same day (`create_calendar`, `create_first_calendar`, as the web calendar: the calendar for the
  person's first address, then its key given to Proton apart, a new key locked with a random passphrase signed with
  the address's key and encrypted to it in a data and a key packet; a person's first named "My calendar" in one of
  Proton's colours, their zone kept as their calendar's): tested against the fake (the key opens through the SDK as
  Proton gives it back, and an event is made in it), and live: lab account B's first calendar, and a second one for
  lab account A ("Cera move check", kept for moving events), with `cera-dev create-calendar`. Moving an event
  between calendars tried live with it (made in one, moved, read back in the other). Left: a window making the first
  calendar when `calendars` finds none (M2, M3); deleting a calendar, which Proton refuses without the password
  (9101, `SCOPE_REAUTH_LOCKED`). Decided 2026-12-26: such rare, account-level actions go to Proton's own page, so
  the password and every kind of second factor stay with Proton: Cera's "Delete Calendar…" says so in a line and
  opens that calendar's settings (`account.proton.me/calendar/calendars/{id}`, the web's `getCalendarSubpagePath`),
  and the deletion reaches the windows through the change log. Everyday work never leaves Cera's windows.
- `cera-contacts`: creating and editing.
  The core's part done (2026-12-26, `cera_core::contacts`): the list from the SDK's store (`contacts`), one
  contact's card decrypted (`contact`: name, addresses, phones, postal addresses, organizations, notes), deleting
  through the SDK's queue (`delete_contacts`; Proton's answer was unreadable to the SDK, patch 0011), and creating
  and changing as the web app does (`create_contact`, `update_contact`: the name, UID and addresses in a card signed
  for Proton's server, the rest encrypted and signed with the user key, the groups in the clear; a change keeps every
  property Cera does not show, and an address kept keeps its group, so its sending preferences and contact groups).
  Tested against the fake (read back through the SDK's decryption) and for lab account A with `cera-dev
  create-contact`, `update-contact`, `delete-contact`. Postal addresses and birthdays in the fields too, the same
  day (`PostalAddress`, `Birthday`: an address left as it was keeps its type and post box; a birthday written
  `yyyyMMdd` as the web app writes it, `--MMdd` without a year, words as text; the SDK reads addresses sorted):
  tested, and made, changed and deleted for lab account A. Contact groups the same day (`contact_groups`,
  `contact_addresses`, `create_contact_group`, `edit_contact_group`, `delete_contact_group`, `set_contact_group`:
  a label of type 2 on a contact's addresses, as the web app keeps them, each change one request and kept in the
  store at once; `can_edit_contact_groups` says whether the plan allows them, as the web app's `hasPaidMail`):
  tested against the fake; Proton refuses them for lab account A's free plan (2027, "Cannot edit contact groups"),
  so not tried live (To check). A contact's picture the same day (`ContactPicture`: in the card as a `data:` URI,
  written as the web app writes it, a JPEG the window has shrunk to 180 pixels a side; a web one never loaded by a
  window; the picture left as it was keeps every PHOTO as written): tested, and made, kept through a change and
  deleted for lab account A. Pictures on the web (maintainer, 2026-12-29): fetched once by the contacts' fill through
  Proton's image proxy and kept in the store, read by every window from there, with vCard 3's inline pictures read
  too and the person's own picture in Preferences: tested against the fake, and checked on the VM for lab account A
  (2026-12-29). Proton's web app shows and edits a contact
  Cera made (2026-12-26, lab account A: its address, postal address and birthday; its edit form shows the first and
  last names empty, as Cera writes FN alone, which the web app reads and saves as its own, `prepareForEdition`). A
  change made on another device kept the same day: a change the web made was lost when Cera wrote its older card
  back before the event loop brought the new one, so `update_contact` now takes the fields the window read, reads
  the contact fresh from Proton, and keeps Proton's value for each field the person left alone: tested against the
  fake, and for lab account A (a phone number and a note added on the web, the name changed in Cera, all kept).
- `cera-dev` covering each, and contract tests against the lab accounts.
- **Errors the windows can act on:** the core's errors say what happened (offline, signed out, rate limited, refused
  by Proton with its code, worth retrying), not `Sdk(String)`, so each window words them and the core retries only
  what is safe (ARCHITECTURE.md, "Using the SDK"). The core's part done (2026-12-25): `cera_core::problem::Problem`
  and `MailError::Proton`, `worth_retrying()`, tested against the fake (refused, unavailable, slow down, a refused poll). A send's own
  failures typed too (2026-12-26): `MailError::Send(SendFailure)` (no recipients, an address that is not one or does
  not exist at Proton, too large, attachments, the sending address disabled, sent already, gone, schedule, expiry,
  password, else Proton's words), and no connection as `Problem::Offline`; tested (an address Proton says is
  missing, a refusal). The requests Cera builds itself carry Proton's code and words too (2026-12-26: a refusal
  read from `muon`'s status error, where they were a bare "403 Forbidden"; a 401 with Proton's code after `muon`'s
  refresh is a refusal, not a sign-out). Left: the windows' words for each; the core retries nothing itself, as
  `muon` already does.
- **Bodies ready before they are opened:** the SDK already does it: each page a scroller syncs from Proton queues a
  prefetch of every listed message's body (`mail_scroller`, `PrefetchJob`, at the lowest priority). A body opened while
  its prefetch is on its way is fetched once (2026-12-26, `third_party/patches/0010`, tested).
- **No limit on the person's own use** (decided 2026-12-25: a human is slow, and Proton limits accounts itself).
  `muon` already honours Proton's "slow down": a `429` waits for its `Retry-After` and tries again, as do server
  errors and dropped connections, each within the request's retry policy. Cera adds only the agents' budget (below),
  and fixes waste where it is seen (AGENTS.md: guard every trap). When the retries run out, the window says Proton
  asked to slow down ("Errors the windows can act on").

## Contacts across accounts: one area, and the Sync page (approved 2026-12-30, high priority, not critical)

The maintainer keeps every contact in one account (their private one, which syncs better and serves their work too)
and wants the others to have them as well, for the web interface used now and then. Approved as designed together on
2026-12-30; to be planned into a wave when it fits. Every account count below works for two accounts or more
(Private to Private 2 to Work).

- **The main account is Save Contacts In,** built on GNOME 2026-12-30 (`cera_core::save_in`; it holds with no bond):
  new contacts saved in the account chosen, details read from it first, the others as a fallback. The bond's main
  account is the one chosen there.
- **The bond: one direction only.** The main account may copy its contacts to others, a switch per account (**Copy
  Contacts To**). The main account and its followers are then **one contacts area**: Cera shows one list, one card per
  person, one row in Go To and in the suggestions; each follower holds a copy of everything, for its web interface.
  Never two-way. A change in the main account (new, edited, deleted, its photo, its groups by name) reaches every
  follower; editing a person in Cera edits the main account's card. Cera knows its copies by a link kept in its store
  and written into the card, so a reinstall finds them.
- **Making the bond asks first, and nothing happens before the person confirms.** A preview from the store alone (no
  request): how many are copied, how many already there by address, and the direction in words ("Private → Work. Cera's
  copies follow Private"). Taking the side with few contacts as the main one over a side with many is called out
  ("Private has 20 contacts and Work has 400. Did you mean Work as the main account?"). **A follower's own contacts**
  (those it held before the bond): **Bring Them Into Private** (the default: copied into the main account, matched by
  address so no one is there twice, then back to the follower as copies) or **Delete Them from Work** (the follower
  then holds exactly what the main account gives it), the count said plainly, after the backup. No third choice: a
  contact the area neither shows nor lets the person edit is not kept.
- **A backup first, of every account in the bond,** before anything is written: vCard files with every property Proton
  keeps (groups, notes, custom fields, keys and their trust) and **the photos embedded in the file, never a link**; a
  photo Cera does not hold yet is fetched once for it, paced, its count shown. Kept until the person removes it, with
  Restore beside it, and its place said.
- **Afterwards.** A contact added in a follower outside Cera (its web interface) is said on the Sync page ("1 contact
  added in Work outside Cera"), with **Move to Private** and **Delete**; an option, off by default, does one of them
  by itself (the default is to ask). An edit made to a copy outside Cera is replaced by the main account's version at
  that person's next change, and the Sync page says so. Turning a follower off asks whether Cera's copies are removed
  or kept as ordinary cards.
- **Encryption keys:** **Copy Encryption Keys Too**, a switch, off by default; without it a copy carries the card's
  ordinary details only, so a follower's keys and trust are never set by Cera unasked.
- **Pacing: eventually consistent.** The first copy goes a few cards a minute, nearest first, resumes after a restart,
  and is shown on the Sync page ("Copied 120 of 400"); after it, one write per change. The window reads the main
  account, so the pace is never seen in Cera. Budget tests on the fake Proton (`tests/core/guard.rs`) for the first
  copy's pace, a change's one write, the preview's and the backup's (none, but the photos not held).
- **Privacy:** copying private contacts into a company account is the person's choice and responsibility; the preview
  says where they go, plainly, and nothing more.
- **The Sync page** gathers everything that moves data between places, by direction: **Between Your Accounts** (Main
  Contacts Account, Copy Contacts To and its switches) and **With Other Apps on This Computer** (Show Events in the
  System Calendar, the contacts' counterpart, the CardDAV and CalDAV server), each group shown only where it applies.
  AI Agents stays its own page (who may read, not where data goes).
- **The Sync page explains itself, and nothing else in Preferences grows (maintainer, 2026-12-30).** There are several
  ways to run (one account, a main account alone, a bond with followers, the system calendar and contacts, the DAV
  server, imports), and without a word on each the page confuses. So above each kind of sync or import, a short line
  or two says what it does and in which direction; never a long block: where more is needed, a small drawing shows it
  instead (accounts as boxes, an arrow for the direction, "copies" on the follower). The page may also be guided:
  "How do you keep your contacts?" with the common ways as choices (each account its own; all in one account; one
  account copied to the others; also in other apps on this computer), each setting up the rows it needs and
  explaining itself, the rows still there to change one by one. Whether guided or plain is decided with a design
  pass in S3, shown to the maintainer first. Only this page is so; the rest of Preferences stays as it is.

**The packages.** *S1*, the core, merged 2026-12-30 (`cera_core::contacts::bond`, ARCHITECTURE.md "Contacts across
accounts: the bond"; `cera-dev bond-*`). *S2*, the one area, merged 2026-12-30 (`contacts/area.rs`, ARCHITECTURE.md
"The one contacts area", the runner per follower). *S3*, Preferences' Sync page on GNOME, merged 2026-12-31 (the plain page, the maintainer's choice of 2026-12-31;
`cera_core::contacts::bond::page` holds its words, what applies and the drawing; the preview as an `AdwAlertDialog`
with the core's pace line; the Contacts page dropped into it; `contacts_area::bond_changed` settling the area; another
computer's bond shown by the copies' IDs; the recorded main account checked against Save Contacts In's;
`CERA_DEV_BOND_ONLY` limiting a dev bond to test contacts). Left: the Mac's Sync page (the bond's bridge and the
preview sheet, and a Settings tab icon; the Mac shows only Main Contacts Account until then), with the Mac's Settings
follow-ups; Restore… of a backup checked live on the VM with a lab backup; a clearer title than "moved: 1 contact" for
the backup a Move makes. The local CardDAV server and the system's contacts still serve a follower's copies (outside
the area). Groups copied by name are tested on
the fake Proton only (the lab accounts are free): for the maintainer's live check.

## Typed times in Go To and the pickers (approved 2026-12-30)

`docs/design/typed-times.md`, with the maintainer's decisions in its "Decided". Snooze opens as today with Proton's
times listed, and what is typed in its field is read as a time, English and Danish (ISO 8601, `9am`, `fri 14`,
`5 days`, `3 days at 10`, `om 2 timer`, `halv 3`, `i aften`), each reading a row below, so Snooze is done from the
keyboard alone. Two packages, as the maintainer asked ("very small tasks that dont deserve an entire LLM run each"):
- **TT1** merged 2026-12-30 (`cera_calendar::typed`, `cera_core::times`, `snoozing::Level`, wire protocol 16's
  `GoTo::OpenSnooze`, `cera-dev typed`; the doc's "What TT1 built").
- **TT2** merged 2026-12-31 (GNOME's Snooze drawn from `snoozing::Level`, `time_dialog.rs` with the typed field for
  Snooze, Schedule Send and Expiration, Schedule Send held to 90 days, the Calendar's date mode, `snooze fri 14` at Go
  To's top level, `Picking` folded into `times::Purpose`). Left: the composer's Custom… dialogs start the week on
  Monday, having no week-start setting of their own; they are to follow the Calendar's.
- **The Mac** draws the same level in its pickers package (10A's "the pickers' destinations"): a cera-client call for
  `GoTo::OpenSnooze`, the Snooze picker drawing its rows and dimmed line, and Custom… once the Mac has the dialog.


## Proton Meet inside Cera (maintainer, 2026-12-30; spike done 2026-12-31)

Cera opens a Proton Meet link itself and joins with no second sign-in and no permission questions, in a window running
Proton's own Meet web client from `meet.proton.me`, the one exception to Cera holding no web content of Proton's. The
spike's findings are `docs/design/meet-spike.md` (its try-out code stays on `spike/meet-window`, never merged): WKWebView
on the Mac runs an end-to-end encrypted call; Fedora's and the GNOME runtime's WebKitGTK have no WebRTC; Electron, as
Proton's Meet desktop app pins it, runs the call (about 120 MB, Chromium's security updates becoming Cera's, zypak in
the Flatpak); the session fork costs one request at joining and one at closing; permissions are granted for
`meet.proton.me` alone.

**Decided (maintainer, 2026-12-31: "Approved. Plan it in."):** the Mac's Meet window on WKWebView first, then on
GNOME an optional Electron helper, so Meet stays inside Cera on both; `proton-meet:` registered on both. **Meet is an
explicit opt-in, marked Beta wherever it shows, even in a stable release:** off until the person turns it on (a switch
in Preferences or Settings, its line saying Beta), and with it off a Meet link goes where it goes today. **The GNOME
window is seamless:** no File, Edit or other menu bar, nothing of Electron's own chrome or menus, as close to Cera's
own windows as the helper allows (a header like Cera's, the meeting's name as its title, closing it ends the
meeting's session); it opens and closes as part of Cera, never as a second app in the dock or the app list.
Flatpak impact: the helper is an optional download into Cera's own data folder, run under zypak; the Flatpak needs the
camera, microphone and screen portals it already asks for, and nothing more.

**The order** (maintainer, 2026-12-31: the native spike before any web window, so no work is built twice; packages for
the first release keep their place ahead of all of it, and Meet takes only slots they leave free):
1. *MT1, what both routes need,* merged 2026-12-31 (wire protocol 22: Meet's opt-in in Settings, General, "Open Proton
   Meet in Cera" with its Beta mark, off by default; `cera_core::meet::route`, opening the browser for now; the Mac's
   Join in Calendar, Go To, the menu bar and reminders, Meet links in a message, and `proton-meet:` in the core
   process's Info.plist through it; GNOME's Join and links through it in `meeting.rs`). Left: the Mac's invitation card
   in Mail routes its Join through it when the card is built; GNOME registers `proton-meet:` with GNOME's Meet window;
   the Calendar's Join sends no account (the route needs none today).
2. *MT-native, the spike:* the reading is done, `docs/design/meet-native-spike.md` (2026-12-31). Proton's Meet core
   (`proton-meet-core`) is Rust, public under GPL-3.0 (`ProtonMeet/mobile-app`, `rust/crates/meet-core`), built natively
   by Proton's mobile apps and `meet-cli`; keys by MLS with the meeting password as a pre-shared key; LiveKit's frame
   encryption (AES-GCM-128, a trailer with the IV and key index) fits Vox's engine as two hooks; LiveKit's signalling
   from Rust is `livekit-signaling` (Apache-2.0, no libwebrtc); Meet's core cannot link into Cera's binary (its pinned
   `rusqlite` against Cera's SQLCipher), so it would run as a helper process; Meet's core changed about 60 times in
   16 months and the public Rust lags the web client by about three months. Estimate: native about 7 packages per
   platform (about 9 for both), against MT1b's 1 and MT2's 1 to 2. **The live try waits** for the maintainer's yes to
   build `proton-meet-core` and its git dependencies natively in the toolbox (Proton's `meet-cli` first, then a small
   program on Vox's engine joining lab A's Personal room, checked against Proton's web client on a GNOME VM, every
   request counted); the answers so far are from reading only.
3. **Decided (maintainer, 2026-12-31: "Native meet is approved. Schedule it in."): native Meet,** built the way Cera
   holds Proton's SDK: Proton's Meet core copied into `third_party/` at a pinned commit, Cera's changes as numbered
   patches, recorded in `third_party/upstream.toml` and followed with `cera-upstream` and the `follow-proton` skill;
   cryptography and MLS copied and patched, never rewritten; only the glue ported into `cera-core`. Vox Nubis's call
   engine and windows copied in with their notices. In the pool behind the first release's packages; Meet takes only
   slots they leave free.
4. **The native packages** (estimated from `docs/design/meet-native-spike.md`; each gated and merged alone; on MT1's
   switch and route):
   - *MN1, Meet's core in Cera, and the live try:* merged 2026-12-31. Proton's Meet core 1.3.11 and its git
     dependencies in `third_party/proton-meet/` (the paths Cera builds), 14 patches (its store on Cera's SQLCipher,
     so one binary holds both; a request observer), `shared/cera-meet` behind the feature `meet` (Cera's identity,
     a request count that stops at 40 a minute or 80 in all, a fork always ended with `Child=1`), its clippy line in
     the gate (67 s on a clean build). The live try (`tools/meet-try`, its own workspace, Vox Nubis beside Cera)
     joined lab A's Personal room and Proton's web client decrypted it both ways: 14 requests of Meet's core and 5 of
     its MLS service for a join and a leave.
   - *MN2, the meeting in the core:* merged 2026-12-31, wire protocol 29. `cera_core::meeting` (one meeting for one
     account: its phases, people, waiting room, chat, and every row and word a window draws), `cera_meet::meeting::run`
     (the join, epoch keys to the call, chat in the web client's envelope checked against the MLS sender, the end
     always leaving the call, the group, then the fork with `Child=1`), `cera_meet::live` on Proton's core and
     `cera_call::Room`; budget tests on a fake Meet core (13 requests of Meet's core for a join and a leave). Checked
     live twice, chat both ways. Until MN4 links Meet the core refuses to open a meeting.
   - *MN3, the call engine:* merged 2026-12-31. `shared/cera-call`, Vox's `vox-call` (76c9a3d) copied with its
     notices (`NOTICE.md`, THIRD-PARTY-NOTICES.md), behind the feature `engine` with two gate lines (about 50 s on a
     clean build); `cera_call::Room` on LiveKit's own protocol (`livekit-protocol`), one subscriber connection for
     every remote track, data packets, the frame encryption keyed per MLS epoch, frames rebuilt in sequence order,
     the DTLS role a setting. Checked live against Proton's web client with no frame failed either way.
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

Wanted by the maintainer (2026-12-25): Cera serves AI agents, **off until switched on**, the design Verso's widened as
Vox Nubis's. **Built on GNOME (2026-12-28, package 6F):** the server in the running app on a socket of the user's
own, `cera --mcp`, the tools' table in the core, the Read group (mail, calendars and contacts from the store, the
agents' budget spent only where Proton must be asked), the Interface group (Cera's state as data and a picture of a
window), Preferences, AI Agents with a switch per account; ARCHITECTURE.md, "Cera for AI agents", has the design and
DESIGN.md the page. Left:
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
- **The Mac** (M3, 8C, early, since agents check the Mac's windows through it): Settings' AI Agents page with the
  same rows; the core's server started by the core process, its socket in the App Group container (0600,
  `getpeereid`) and Cera's own tool in the bundle for an agent to start; the Interface group's windows said by each
  app over the wire, and a window's picture drawn by the app it belongs to.
- **To check on the VM:** `cera --mcp` starting Cera with no window; the page's rows and Copy clicked through; the
  Flatpak's socket shared between its sandboxes. (Seen on the GNOME VM, 2026-12-28: an MCP client over `cera --mcp`
  against the running app with both lab accounts seen read every account's inbox subjects, a message from the store,
  left unread, the state and a picture of the Mail window; Proton was asked nothing beyond the event loop's polls.)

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

For the coordinator to put into ROADMAP.md. Rows are `docs/parity.md` names (shortened). Order: wave 1 blocks daily
use of Mail and Calendar, wave 2 makes it feel complete, waves 3 to 5 are the rest. Within a wave the packages touch
different main files and can run at once. Each package ends with its docs, its parity rows, a request-budget test
where it reads from Proton, and the gate.

**Rules that hold for every package** (to keep two agents out of the same file):
- A new preferences page, dialog or window is a **new file** (`preferences/NAME.rs`, `NAME.rs`); the shared files
  (`preferences.rs`, `application.rs`, `mail_window.rs`, `conversation.rs`, `calendar/mod.rs`, `contacts/mod.rs`) get
  only the few lines that register it. Rebase on develop before the last commit.
- Commands go in the core's tables (`commands.rs`, `calendar_commands.rs`, `contacts_commands.rs`); a new Proton
  request is guarded in `cera-core` and added to ARCHITECTURE.md, "Using the SDK".
- Several parity rows are stale (drafts saved as one types, a new message in its own window, From over every address,
  the format bar, the sign-in waiting page, the account's already-added notice look built): the package that owns
  the row checks it in the code and VM and flips it, rather than rebuilding it.

### Wave 1: blocks daily use (6 packages)

| ID | Package | Rows | Main files | Proton API Cera lacks | VM | Model |
|---|---|---|---|---|---|---|
| 1A | **Files and the message itself (what is left)** | Built (2026-12-28); left: thumbnails on the attachment cards, Quick Look's Space and the plain-text form of a drag out (the Mac, M3); the light or dark switch on the Mac (M3) | the files it built are in the tree | none | yes (portal chooser, drag out, print) | Sonnet |
| 1B | **The sender and the clock (what is left)** | Built (2026-12-27); to check: Snooze's Custom… on a paid plan (the lab's accounts are free); Report Phishing and Unsubscribe on live mail (the lab has no outside mail, and a report goes to Proton for good); a phishing verdict's notice on a real message | the files it built are in the tree | none | yes (a paid account, or mail from outside) | Sonnet |
| 1C | **Accounts and signatures** | Sign an account out; Sign Out asks, no default button; Sign-in waiting page; Account already in Cera; Account labels (naming, tint); New items in a merged view use the selected account; Password-scoped actions open Proton's page; Signatures per address from Proton (an account page: name, signatures, Sign Out…) | `sign_in.rs`, `application.rs`, `preferences.rs` (accounts page, split into `preferences/account.rs`), `model.rs`, `sidebar.rs` (account labels only), composer's signature swap (read only, `composer/body.rs`) | writing an address's signature (`PUT core/v4/addresses/{id}`) if the SDK's account-api has no call: port from WebClients `packages/mail-settings` | yes (sign-in through Proton's page, two accounts) | Sonnet |
| 1D | **Finding in Mail** | Search: results open at the message in its conversation, To, Subject, Label and Folder tokens, triage keys on a message opened from suggestions; Go To's message mode; A search field in every window; Go To's commands act on the selection (what is left); Go To across Mail, Calendar and Contacts (Calendar's and Contacts' rows); A person's and an event's actions in Go To (the rest) | `goto.rs`, `search_field.rs`, `message_list.rs` (open at message), `mail_window.rs`, `calendar/goto.rs`, `contacts/goto.rs`, core `finding.rs`, `goto.rs`, `commands.rs` | none | yes | Sonnet, brief quotes DESIGN.md "What Go To is for, and its rules" and its test |
| 1E | **Calendar, the rest of events** | The Calendar window (what is left); Per-event time zones (a zone per end); Full event form (Repeat's Custom…); Repeating events; Undo of a change to following events; Events waiting offline or refused, marked; An invitation in Mail is a calendar card (day strip, Update Calendar, Remove from Calendar); Drag (top edge, onto another calendar or account, out of the window); Reminders; the DST gap check in "To check" | `calendar/form.rs`, `edit.rs`, `drag.rs`, `popover.rs`, `answers.rs`, `invitation_card.rs`, core `calendar/edit/*`, `cera-calendar` `recurrence.rs`, `editing.rs` | none (events are sealed, Cera already writes them); a note with an answer stays out (SDK patch, maintainer) | yes | Opus (time zones, recurrence, concurrency of writes) |
| 1F | **First look and scale (what is left)** | Built (2026-12-28); left, for the maintainer: two budgets that Proton's SDK asks over, their tests still ignored: the inbox in conversation mode opened again asks 3, not 2 (the first page, the messages of the conversations it lists, the counts), and a search's list asks 2 each time, not 1 (the page after a full first page, which the SDK asks at once though Proton's total says nothing is left); to check: a contacts' cards fill cut short starts again from Proton's first export page at the next start (`fill_contact_cards`, from the code), asking pages whose cards are kept | the files it built are in the tree | none | done (first paint, requests a minute) | Opus |

Why wave 1: attachments and a way to leave a spam sender are what a person hits in the first week; accounts and
signatures are the first things a second person asks for; search that opens the conversation is the main way back to
old mail; Calendar's gaps are the ones people meet with real events (time zones, repeats, undo); 1F keeps a large
inbox and contact list from making the app slow. Overlap: 1A, 1B and 1D each touch `conversation.rs` or
`mail_window.rs` for a few lines; the new files carry the work.

### Wave 2: feels complete (5 packages)

| ID | Package | Rows | Main files | Proton API Cera lacks | VM | Model |
|---|---|---|---|---|---|---|
| 2A | **The list and the sidebar, relaxed** | Built on GNOME (2026-12-28, `docs/design/review-mail-list.md` steps 1 to 8): row hierarchy, List Density, the divider, hover actions with their Preferences page, `.ics`-only paperclip, label chips, touch selection, account headings. Left: expiring and snoozed or scheduled row marks; Categories; Favorites in the sidebar, first nine on keys; Filter and sort (what is left); List header; touch selection and the hover fade checked only in screenshots, not by finger; the Mac (step 9, M3) | `message_list.rs`, `list_row.rs`, `row_hover.rs`, `divider.rs`, `sidebar.rs`, `place_menus.rs`, core `hover.rs`, `places.rs`, `views/*`, `settings.rs` (Categories) | none (Categories read from Proton's settings, already mapped) | yes | Opus |
| 2B | **Calendar management** | Built (2026-12-28): New calendar, subscribe by URL, holidays (`calendar/manage.rs`, core `calendar/adding.rs`); Share a calendar, people and links, and the calendar row's Share… (`calendar/share.rs`, core `calendar/sharing.rs`; to check on a paid lab account, the lab's two being free); Delete a calendar on Proton's page (its icon and toast); Show one account's calendars (the main menu's Show One Account, an account heading's menu). Export `.ics` and the calendar row's Export… (`calendar/export.rs`, core `calendar/exporting.rs`). Import `.ics`, from a calendar row's Import… and the main menu (`calendar/import.rs`, core `calendar/importing.rs`, the reading in `cera-calendar/src/import.rs`; checked on the GNOME VM with a lab account: a timed, an all-day and a weekly event with an exception and a changed occurrence, and a to-do named in the partial step). An `.ics` dropped on the grid or a calendar row opens Import… with it. | new `calendar/manage.rs`, `calendar/sidebar.rs`, `calendar/mod.rs` (menu lines), core `calendar.rs`, new `calendar/manage.rs` | yes, all four: the SDK's `calendar-api` has no share, subscribe, holidays or import; port from WebClients `packages/calendar` (`holidaysDirectory/`, `import/import.ts`, `import/encryptAndSubmit.ts`, `export/export.ts`) and `packages/shared/lib/api/calendars.ts`; record in `upstream.toml`; shape tests under `tests/contract/` | yes (a made calendar cannot be undone; use a throwaway name and delete it) | Opus (new APIs, encryption) |
| 2C | **Contacts, pictures and files (what is left)** | Built (2026-12-28, checked on the VM except the drag out): photos (choose, crop, 180 px JPEG), `.vcf` import (ten to a request, paced, Stop, Undo) and export (one or all), a row dragged out, Share as QR Code, New Contact from pasted text and from the clipboard; left: the card's pictures from the web, the name's parts and each field's type, a picture in the list rows, a `.vcf` dropped on a group, a drag out checked on the VM | `contacts/photo.rs`, `import.rs`, `export.rs`, `share.rs`, `drops.rs`, core `contacts/transfer.rs`, `photo.rs`, `pasted.rs`, `share.rs` | none | yes | Sonnet |
| 2D | **Composer, the last parts (what is left)** | Built (2026-12-28): Outbox among the places (after Drafts, while it holds a message), drafts saved on a pace with a budget test, the spelling language kept, Alt to ask Inline or Attach, a chip dragged out, Show Contact on tokens; the four stale rows (New message in a window, From over every address, Format bar, Drafts saved as one types) checked on the VM and flipped. Left: the composer's fold in a narrow Mail window and Outbox with a queued send seen live; Alt drop and the chip's drag dragged live from a second app (the VM has none) | the files it built are in the tree | none | yes | Sonnet |
| 2E | **Desktop search and the local index (what is left)** | Built (2026-12-28): GNOME Shell's search provider (checked in the VM's overview with both lab accounts), Search Message Content per account with its progress, Pause and Resume, the index's matches in the search field and its note, caching step 5 (patch 0020). Left: the first note's pointer to the setting ("Search message content in Settings."); Pause and a held-back fill seen live on a mailbox large enough to take minutes (the lab's fill took seconds); a word in every message took 2 s at 10,000 messages in a debug build, to measure in a release build | the files it built are in the tree | none | yes | Opus |

Why wave 2: the list is the first thing seen and the maintainer wants it less crowded; calendar and contact
management are what Proton users already do on the web; the composer's last parts and the search provider finish
what is already half there. 2A (`message_list.rs`, `sidebar.rs`) and 2D (`composer/`, `places.rs`) share only
`sidebar.rs`'s Outbox row: 2D lands it first or leaves it to 2A.

### Wave 3: one window, one language (5 packages)

| ID | Package | Rows | Main files | Proton API Cera lacks | VM | Model |
|---|---|---|---|---|---|---|
| 3A | **Window states and notices** | Built (2026-12-28; offline checked on the VM in Mail, Calendar and Contacts, with the sidebar marks): the one banner (`states.rs`, the core's `states`) in Mail, Calendar and Contacts with offline, Cera stopped, Proton waiting, Proton not answering and version refused (Update); an account's problem at its sidebar heading; every status page through one helper; a list held out of reach says "Offline", not "No Messages"; New Contact… on an empty list; caching step 4, "Updating…" in Mail's and the Calendar's headers. Left: "Updating…" and Proton waiting / version refused seen live (the spinner needs a read slower than a second, the others a Proton that asks to wait or refuses a version: only tests make them); auto-reply on seen live (read from Proton since 3C, but both lab accounts are free and cannot turn one on); the Contacts card's "Updating…" (a card opened whose contact the event loop is fetching: the core has no signal for it); Proton waiting is noted from the errors the windows meet, not from the SDK's own retries; "Reading a message (the generic row)" is in no design text (DESIGN.md has no such row), so it waits for the maintainer to say what it is | `linux/cera/src/states.rs`, `shared/cera-core/src/states.rs` | none | done | Sonnet |
| 3B | **Mail and events both ways** | Built on GNOME (2026-12-28): New Event from Message…, the event line naming its message, Show Message, New Event With… on a person and the card's New Event, Email Attendees… (DESIGN.md, "Moving between the windows"). Left: Insert Free Times | `conversation.rs` (one menu item), `calendar/form.rs`, `calendar/quick.rs`, `composer/mod.rs` (Insert menu), `contacts/card.rs` (one action), core `calendar/edit/invite.rs`, `cera-calendar` `quick/`, `composer_commands.rs` | none (free and busy come from the store) | yes | Opus (what an event keeps of a message is design judgment) |
| 3C | **Mail rules and aliases at Proton** | Built (2026-12-28; checked on the VM with lab account A, a free plan): the account's page has Mail Rules (`preferences/rules.rs`, the core's `filters` and `settings`): Filters listed with the web app's words, made with its builder or in Sieve (Proton's check first, its problems by line), turned on and off, ordered, applied to existing mail and deleted, a free plan's one filter on and Get more filters; Auto-Reply read from Proton and set with the web app's form, refused in its words on a free plan, and feeding 3A's notice; Folders and Labels (`preferences/folders.rs`) with the web app's editor (name, colour, Folder Location), Use Folder Colours and Inherit Colour from Parent Folder, which the sidebar's folder icons follow; Blocked Senders linked from the same group; Move to Folder… in the sidebar's row menu; a budget per path (`guard.rs`) and Proton's answers recorded (`tests/contract/`). Left: Hide-My-Email from From, postponed until Proton's SDK can make one (the maintainer, 2026-12-28: no stand-in link to Pass), so no `preferences/aliases.rs` and no composer line; the auto-reply's form seen on a paid plan (both lab accounts are free); folders and labels reordered, and nested by a drag; Go To's rows for the new pages | `preferences/rules.rs`, `preferences/folders.rs`, `sidebar.rs`, core `filters.rs`, `filters/sieve.rs`, `settings.rs`, `places.rs` | none left for what is built; Hide-My-Email needs Proton Pass's vault and item encryption, which the SDK lacks | yes | Opus (new APIs, Sieve) |
| 3D | **Open from outside, and defaults** | Built (2026-12-28): the desktop file declares `mailto:`, `webcal:`, `webcals:`, `.ics` and `.vcf` (`MimeType=`, `Exec=cera --mail %U`), so Cera is among the desktop's Default Apps and takes what is dropped on its icon; `cera_core::outside` reads a launch strictly (RFC 6068 `mailto:`, `webcal:` as `https:`, one of each kind per launch) and `application::open_from_outside` opens a composer filled in (`OpenAccount::new_draft_from_link`), Subscribe to Calendar… with the address, Import… and Contacts' import, none acting before the person says yes; the actions New Message, New Event, New Contact, Mail, Calendar, Contacts as command-line options (`DBusActivatable` stays false: Flatpak impact in ARCHITECTURE.md, "Linux"). Checked on the GNOME VM (a link with the app running and cold, `gio open` and `gio launch` with several links). A `mailto:` clicked in a message opens Cera's composer with its subject and text. Left: the right click on the dash icon and the overview's drop checked only as the same `Exec` with `%U` (the headless session has no dash) | `application.rs`, `calendar/mod.rs`, `mail_window.rs`, `composer/mod.rs`, core `outside.rs`, `drafts.rs`, `linux/packaging/` | none | yes | Sonnet |
| 3E | **KDE Plasma** | Built on KDE Plasma (2026-12-28; checked on `ind-cera-kde-1`, both lab accounts signed in, Plasma 6.8.4): the KDE lab VM (`lab/kde-vm/`, the `lab-kde-vm` skill, under the GNOME VMs' lock and reap timer); the same GTK window (Mail, Calendar, Contacts, light and Breeze Dark); the tray icon in the panel's colours on both; Cera's own copies of the icons Breeze lacks (the lists, picture, Archive and Preferences glyphs, beside the composer's five); notifications through Plasma's server with their buttons and history; a KRunner runner beside 2E's provider (`krunner.rs`, store-only, `krunners_search_asks_proton_nothing`); times in Plasma's clock's 12 or 24-hour choice; Plasma's global keys checked against Cera's (no clash, `docs/shortcuts.md`). Left: the Homebrew cask must link `share/krunner/dbusplugins/dev.hviid.Cera.desktop` into `~/.local/share/krunner/dbusplugins` (the tap is another repository; the tarball carries the file); the Flatpak's notifications through the portal and its runner export are unchecked (no Flatpak yet); the Fedora GNOME VM's key check (`docs/shortcuts.md`, point 8) | `tray.rs`, `icons.rs`, `clock.rs`, new `krunner.rs`, `linux/packaging/icons/`, new `lab/kde-vm/` | none | `ind-cera-kde-1` (lab-kde-vm skill) | Sonnet; the Akonadi mirror stays in 5D |

Why wave 3: 3A makes every window say the same things the same way, so it runs before polish; 3B is the maintainer's
asked-for link between mail and calendar and needs 1E's form and 2D's composer settled; 3C needs 2D (the From menu);
3D needs the imports; 3E needs the search provider. Overlap: 3A and 3B both touch `conversation.rs` and
`calendar/mod.rs` lightly: 3A merges first. 3C's auto-reply notice uses 3A's banner, so it comes last in 3C.

### Wave 4: polish and the rest of the basics (5 packages)

| ID | Package | Rows | Main files | Proton API Cera lacks | VM | Model |
|---|---|---|---|---|---|---|
| 4A | **Drag and drop, Mail** | Built (2026-12-28, checked on the VM): rows onto folders, labels, Starred and the system places, a merged place sending each account's to its own; folders nested and reordered, labels reordered, at Proton; a message onto another account refused, the reason on the drag's card; rows into a composer as `.eml`; Ctrl, Shift, and Alt or the middle button to ask; spring-loading; the card with a count; drops announced; with it, Move to… and Label As… across accounts making a missing folder or label. Left: Favorites by drag (with Favorites); a message's head dragged onto a place; the card's "1 Conversation (4 Messages)"; to try live: Ctrl and Shift at the drop, a drop onto a label (the lab accounts hold none), a row dragged out to another app, the announcements with a screen reader; an expiring row dragged out says why only to the app that asked | new `drag.rs` (the shared helpers: modifiers, icon, refusal, spring, announce), `message_list.rs`, `sidebar.rs`, `composer/attachments.rs`, `docs/design/drag-and-drop.md` sections 3 to 8 | none (a copy onto another account waits for an SDK import; `.eml` and `.mbox` import by drop stays Not built until the check "an SDK import") | yes | Opus (design judgment, GTK drag semantics) |
| 4B | **Contacts, groups and merging** | Built on GNOME (2026-12-28): Add to Group… and Merge… for several; duplicates found and merged by the web app's rules, the banner and Look for Duplicates…; New Group…, Rename…, Delete Group… and a contact dropped on a group; the card's Encryption section (keys pinned and removed, Encrypt, Sign, PGP scheme, Import Key…) and Signed; the person popover on the Calendar's attendees and organiser; a contact dragged to a composer, the form's Attendees, the grid or New Message. Left: groups on a paid plan checked live (the beta's list); the person popover on search rows and on tokens; the signed mail's key offered for pinning; words while a contact drag is refused | `contacts/mod.rs`, `card.rs`, `person_popover.rs`, `composer/recipients.rs` (drop), `calendar/form.rs` (drop, a line), core `contacts.rs`, `groups.rs` | merge is a create and delete in Proton's API (SDK's contacts-common has both); pinning keys needs the card's key fields | yes | Opus (merge rules, key pinning, crypto) |
| 4C | **Booking pages** | Built on GNOME (2026-12-28): booking pages listed under the calendars with Copy Booking Link, made, edited and deleted in their dialog, booked events marked; Insert ▸ Booking Link in the composer; Join Meeting's Ctrl+J and Go To row (DESIGN.md, "Booking pages"; ARCHITECTURE.md, "Booking pages"). Left: the live checks on a paid plan (above, "For the maintainer to check live"); a page's recorded shape from a paid account (`calendar-booking-page.json` is written from WebClients' types); Join on a reminder's notification seen on the VM; the Mac | new `calendar/booking.rs`, `calendar/sidebar.rs`, `calendar/views.rs` (a mark), `composer/mod.rs` (one line), core new `booking.rs` | yes, all of it: the SDK has nothing; port from WebClients (`packages/calendar`, find the booking API and its encryption first; record in `upstream.toml`) | yes | Opus |
| 4D | **The Flatpak** | Built (2026-12-28): `linux/flatpak/` (the manifest, the vendored source, the build in a container), `ci/release.sh build` making the bundle beside the tarball in one manifest; the Background portal's leave, its status line and Open at Login through it, the first close's notice naming Background Apps, a staged drag out through the FileTransfer portal, Preferences' word on GNOME's search; the Homebrew cask's desktop search with no step of the person's. Seen in the Flatpak on the lab VM: signing in, the three windows, the tray, notifications, the search provider, Open at Login, `--background`, Background Apps and the file chooser. Left: a drag out to another app from the Flatpak; a real login start from the portal's entry; KDE Plasma in the Flatpak (the tray, notifications). App Icon and its Appearance page are hidden in the Flatpak (built with 4E, 2026-12-28; not yet seen in the bundle) | `linux/flatpak/`, `background.rs`, `cera-linux/src/portal.rs` | none | yes (install and run the Flatpak in a VM) | Opus (sandbox permissions, portal behaviour) |
| 4E | **Preferences, the pages waiting** | Built (2026-12-28; checked on the GNOME VM with both lab accounts, a Dev build): **Appearance** (App Icon in the Light Style, App Icon in the Dark Style and Seal Wax, `preferences/appearance.rs`, `cera_core::app_icon`, `cera_linux::app_icon`, `icons.rs`: sixteen choices a style with each look drawn beside its name, the launcher entry's `Icon` written and written again when the desktop's style turns, the window's, About's and the sign-in page's icon following; the page left out of a Flatpak); **the Dev build's own icon** (the same looks with a blue seal, sixteen `dev.hviid.Cera.Dev-*.svg` from `draw.py`); **AI Agents** (`preferences/agents.rs`: the switch, off; its accounts and the server since, 6F); **Window at Launch** (General, Launch); an account's **Plan and Storage** (read from the SDK's store, no request, `cera_core::plan`, budget test in `guard.rs`). The Colour Icon and the colour tray icons were built earlier (2026-12-27). Left: **Categories** (Proton's `MailCategoryView`, read already in `Reading`) waits for the Inbox's switcher, a switch with nothing to show in Cera yet; **Lock When the Screen Locks** is to decide; **Show Events in the System Calendar** is 5D's, built on GNOME; **Time zones per event** is the event form's. No other plain Proton setting of the web app's is left that DESIGN.md lists. Not seen: the dash and app grid in a Flatpak, the KDE panel's change at once (the Plasma VM), the Seal Wax row on a release build (the VM runs the Dev build, where it is dimmed) | `preferences/appearance.rs`, `preferences/agents.rs`, `icons.rs`, `cera-linux/src/app_icon.rs`, `shared/cera-core/src/app_icon.rs`, `plan.rs`, `linux/packaging/icons/` | none | yes (the Seal Wax row and a release build's launcher entry on the Plasma VM) | Sonnet (done); the MCP server was its own package, 6F (built) |

### Wave 5: the long tail (5 packages)

| ID | Package | Rows | Main files | Proton API Cera lacks | VM | Model |
|---|---|---|---|---|---|---|
| 5A | **The windows themselves** | Built (2026-12-28; checked on the GNOME VM with both lab accounts, a Dev build): the three windows restore their size and maximized (`windows.json`, `cera_core::windows`, `window_state.rs`; GTK 4 cannot place a window on Wayland) and the windows open at quit come back at the next plain start, Window at Launch deciding when none was open and a start at login opening none; **Open in New Window** (Ctrl+O, the context menu) opens a message in a viewer window with Reply, the answers, the message tools and zoom, any number at once; Calendar and Contacts fold to phone width (Contacts' narrower breakpoint folds both panes); asking again for a window, from the launchers too, raises the one open; **a Next event row** at Mail's sidebar foot, from the tray's store-only reading, no request; **launchers for Calendar and Contacts** with their own icons (`linux/packaging/`, the tarball, the Flatpak manifest, the cask template). **New Viewer Window** (Ctrl+Alt+N), a second whole Mail window; **triage, Go To, search's hand-over and Undo inside a viewer**, with a banner when its message was moved or deleted elsewhere; **the place inside each window** restored at the next start (Mail's mailbox and message, Calendar's view and date, Contacts' contact and group, from `windows.json`, no request, a place gone falling back; request-budget test at 0). Left: the viewer's deleted state seen live; the launchers' install in a built Flatpak and a Homebrew cask not run; KDE Plasma looked at for the windows' size only (2026-12-29); the Mac (M3) | `application.rs`, `window_switcher.rs`, `mail_window.rs`, `calendar/mod.rs`, `contacts/mod.rs`, `sidebar.rs`, `linux/packaging/` | none | yes | Sonnet |
| 5B | **Drag and drop, Calendar and Contacts** | Built (2026-12-28, checked on the VM with the lab accounts): an event onto another account's calendar and cards onto another account's heading or group copied (never moved; Shift refused with the reason), the contact copy one request for up to ten cards as the web app's import, from the store, the event a plain make there, both undone; Calendar's spring over ‹ ›, the view control, the mini month and the grid's side (again each second held), also from a card dragged out of Contacts, and a move let go off the grid lands nowhere; Ctrl copies; text from another app on the grid makes an event; an event dragged into a composer adds its details and attaches its `.ics`; `.vcf` dropped on an account heading or group; files refused while they hover with the reason; drops announced; a card dragged from Contacts drawn with the first name and a count. Left: the Mac (M3); to try live: the announcements with a screen reader, `.vcf` onto a group on a paid plan (the lab accounts are free), an event dragged out of the grid into a composer (the VM's synthetic drag cannot cross windows: tested in code), a mini-month day's spring; Calendar's own grid drag still draws a ghost rather than a card, so its refusal shows in the calendar row's tooltip and a toast | `calendar/drag.rs`, `calendar/views.rs`, `contacts/drops.rs`, `contacts/mod.rs`, `drag.rs`, `composer/mod.rs`, core `drag.rs` and `contacts/transfer.rs`, `tests/core/guard.rs` | none | yes | Sonnet |
| 5C | **Keys and accessibility** | Built on GNOME (2026-12-28): no single-letter key, held by tests and `shortcuts-check.py --check` (in the gate); docs/shortcuts.md against the code, each key bound or marked not built (Escape clears Mail's selection, Calendar's Import… Ctrl+O and Next and Previous View, Ctrl+KP_Enter written down); the keys follow the keyboard's layout, read from GDK on GNOME and Plasma alike, with a Danish map (`cera_core::keymap`, docs/shortcuts.md, 7); the Calendar grid named for a screen reader, with GTK tests; the shortcuts dialog's missing lines (Go To, Preferences, the views, the composer's lists). Checked on the GNOME and Plasma VMs with Danish set. Left: heard with Orca; the keys still not built (Find in Message, Find Next and Previous, Redo outside text, Open in New Window, Get Info); a composer open across a switch of layout keeps its keys until opened again; the dialog shows Page_Down and Page_Up as GTK names them; the Mac | `commands.rs`, `*_commands.rs`, `goto.rs`, `calendar/canvas.rs`, `tools/shortcuts-check.py`, `docs/shortcuts.md` | none | yes (Danish layout on both VMs) | Opus for the Danish map; Nano for the shortcuts check |
| 5D | **The system's calendar** | Built on GNOME (2026-12-28; checked on the GNOME VM with lab account A, a Dev build: a lab event made, changed and deleted reached the top bar's clock within seconds, Cancel leaves it off, turning off removed the copies and their sources): the core's mirror (`calendar/mirror.rs`, behind the `SystemCalendar` trait), from the store only, with the guards and its budget test at 0; the EDS adapter (`eds.rs`: one read-only ICS file per chosen calendar, a `local` source pointed at it through `Sources5`); Preferences, Calendar, System Calendar (`preferences/system.rs`), the questions as a notification and Remove…. **Left: Plasma.** The seam is `SystemCalendar`: an Akonadi adapter beside `eds.rs` gives each chosen calendar an `akonadi_ical_resource` pointed at the same ICS file, read-only (through Akonadi's D-Bus, `org.freedesktop.Akonadi.AgentManager.createAgentInstance`, then the resource's settings: its path, read-only, its name), removes the instance on `clear`, and finds its own by the instances' names; the Plasma clock's Calendar plugin then needs the PIM events plugin on and the calendar ticked, which Cera cannot do, so the setting would say so. Unverified: whether a resource made over D-Bus shows in the clock with no restart, and the Flatpak names it needs (`org.freedesktop.Akonadi.*` on the session bus). **Left: the Mac** (EventKit, M3); the Flatpak build live (`--talk-name=org.gnome.evolution.dataserver.Sources5`, unchecked in a sandbox). | `linux/cera-linux/src/eds.rs`, `linux/cera/src/preferences/system.rs`, `linux/cera/src/system_calendar.rs`, core `calendar/mirror.rs` | none | yes (GNOME's top bar); Plasma later | Opus (concurrency, the guards of ARCHITECTURE.md "The system's calendars and contacts") |
| 5E | **Contacts into Proton from the system's** | Built on GNOME and checked on the GNOME VM with lab account A (2026-12-28): Evolution Data Server's address books synced one way into one account each, opt-in in Preferences, Contacts, Contacts from the System (`preferences/system.rs`, its own group), the system's book the truth; the guards of ARCHITECTURE.md, "Contacts in from the system", each tested against the fake Proton (`tests/core/system_contacts.rs`): Cera's mark and `Overwrite` by UID (nothing made twice, nothing of Proton's own touched), an empty or unreadable book stops the run, more than five deletions asked first, every deletion backed up first to `system-contacts/backups`, a change in Proton kept as a conflict with Use This Computer's and Keep Proton's, the record lost only adding; at the web app's counts (`guard.rs`: 120 contacts 12 requests, a change 2, deletions 1, nothing again; live the same). Left: a local book's pictures (EDS keeps them as `file:` URIs, left out now: to inline, shrunk as the web app's 180 pixels, in the GNOME app with GdkPixbuf); following the book's changes as they happen (EDS's book view signals) instead of every 15 minutes; KDE Plasma's Akonadi; the Mac's Contacts framework (iCloud's contacts) through `cera-bridge` with the same core. Calendars from the system are built beside it (the list above, 2) | new `linux/cera-linux/src/eds_contacts.rs`, core `contacts/sync.rs`, `preferences/system.rs`, new `linux/cera/src/system_contacts.rs` | none | yes | Opus |

**Left of the local CalDAV and CardDAV server** (built on GNOME, ARCHITECTURE.md, "The local CalDAV and CardDAV
server"): Apple Calendar and Apple Contacts as clients (the maintainer tests them with the Mac in view and reports, 2026-12-29; also possible from a shared macOS VM through an SSH tunnel to a Linux Cera's port), with three gaps expected: Calendar.app sends guests for the server to invite (RFC 6638 scheduling), which Cera refuses over DAV; Contacts.app keeps a group as a card of its own (`X-ADDRESSBOOKSERVER-KIND:group`), which Cera refuses; and whether macOS still accepts a plain `http` account on `localhost` (the Advanced setup); a look with Thunderbird, Evolution and DAVx5 themselves on the GNOME VM with a lab account (tested so far
with their requests against the fake Proton), making and deleting a test event and card; TbSync-style add-on clients (which send `Origin: moz-extension://`,
refused now as a browser's) checked on the VM; the Mac
(the core's server through the bridge, in Settings, Accounts); a Go To row for the setting, which lives on each
account's own page; a changed occurrence alone, or a series moved with its changed occurrences in one write, is
refused for now and could be taken apart into the window's edits.

### Wave 6: the core-heavy batch before the Mac (planned 2026-12-28, the maintainer: build it all before the Mac)

Built in the core where it can be, so the Mac takes it through the bridge. One to three agents at a time, paced to
the week. The Mac's plan (its first decision: three Dock icons and a background process owning the session) is
`docs/design/mac-process-model.md` and the waves under M3, waiting for the maintainer's approval before any Mac code.

| Package | What | Model |
|---|---|---|
| 6A | **Go To, one list** across every window and thing, context first, things leading to each other (running) | Opus |
| 6B | **App Icon for all three launchers**, Rounded Tablet among the looks (the sheet approved 2026-12-28; running) | Opus |
| 6C | **Sender logos on a plate** when they would vanish on their ground (running) | Sonnet |
| 6F | **Cera for AI agents (MCP)**: built (2026-12-28: the server, `cera --mcp`, the Read and Interface groups, Preferences, AI Agents); what is left is below, "Cera for AI agents (MCP)" | Opus |

### Order in one line

1A, 1B, 1C, 1D, 1E, 1F first (wave 1); then 2A to 2E; then 3A to 3E (3A before 3B and 3C merge); then 4A to 4E; then 5A to 5E.

### Left out, and why

- Mail: Smart Mailboxes (not planned), Request Read Receipt and Sign (the maintainer's call on an SDK patch), the
  warm set (review step 15, needs approval), caching steps 3 (running) and 6 (only once the stores are measured),
  `.eml` and `.mbox` import by drop (waits for an SDK import check), the Mac (M3).
- Calendar: a note with an answer (SDK patch, maintainer), Searching every week (the maintainer's word).
- Already running: notifications, the tray and Open at Login, top bar icon choice, unread count, the shortcuts
  dialog, Mail review 8 and 9, Contacts review 7 to 9, the wider calendar fill.
- Contacts: groups on a paid plan wait for the beta's live check (above), the lab's accounts being free.

### Where the local Nano model fits (tests and tools only)

- The contract shapes for 2B and 4C (`tests/contract/*.json` and their shape tests) once the API is known.
- Tests at the edges of a pure function a package has just added, with any wrong behaviour found reported, not
  recorded in a test.

## M2: GNOME

The app, the tray, the Mail window, then the Calendar window, then Contacts; the search provider; packaging as Vox
Nubis's (the tarball, the Homebrew casks and the Flatpak), released as below ("Releases: build once").

- Begun 2026-12-26: `linux/cera-linux` (the Secret Service keyring through `oo7`, the XDG folders) and `linux/cera`
  (`dev.hviid.Cera`, `app.mail` and `app.quit`; the Mail window as a split view with the inbox, every open account's
  merged and fed by the core's feed, the account's name on each row with two accounts or more; signing in through
  Proton's page with the code shown, and Sign In Again named for accounts Proton signed out). Builds and lints; the
  list's following of the feed unit-tested. Run the same day on Cera's GNOME VM on Erebus (`lab/gnome-vm/`, the
  `lab-desktop-vm` skill): lab account A signed in through Proton's page (the address opened in the Paseo browser,
  where its web session is), its inbox shown from Proton, a message marked read from `cera-dev` on Kairos shown read
  within 40 s and back as unread after, and the account opened from the keyring again after a restart. Then, the
  same day: an account Proton signs out while the window runs closes at once (`Core::signed_out`, tested against the
  fake; in the VM, Jane's session revoked on the web gave a banner "Jane Doe must sign in again" over John's mail
  within a poll, and its Sign In… brought her back); accounts named by display name; senders by name, the address
  for the pointer; a main menu with Add Account…, its sign-in page with a way back (lab account B added in the VM,
  the merged inbox labelled by account).
- Checked in the SDK the same day (ARCHITECTURE.md, Mail): Snooze is on conversations only, with Proton's times and
  Custom… on paid plans; Categories filter the Inbox; Proton's lists carry no preview text. `OpenAccount::reading`
  and `cera-dev reading` give Proton's conversation mode and Categories (both lab accounts: conversations,
  Categories on). So the Mail window lists conversations by default, as Proton does.
- The Mail window's order, each step checked on the VM: (1) each account's places in the sidebar, and Favourites;
  (2) a message read; (3) triage: actions, keys, undo, the next selection; (4) the search field and Go To, with the
  core's command list and the copy of `quickpick` (ARCHITECTURE.md, "Commands, Go To and typed times"); (5) the
  composer. Typed times in English and Danish come with Snooze's Custom… and the Calendar window.
- Step 5's first part built the same day (`linux/cera/src/composer/`): New Message (Ctrl+N, the list's header bar,
  the main menu, Go To) in an `AdwWindow` of its own, several at once, titled by the subject or "New Message" and
  the account with two or more; From over every address of every open account, grouped by account (a draft moved
  to another account's address is a new draft there, the old one thrown away), To with Cc and Bcc revealed, Subject;
  the body as the core's document in libspelling's GtkSourceView (GTK's text view where the system lacks it), the
  marks as tags and each line's kind in a table beside the text, list markers and quote bars drawn over its margin,
  kept blocks shown as their text and never rewritten; the format bar behind "Aa" and its keys; drafts saved a
  second and a half after typing stops and on closing, the state dim in the footer ("Saved", "Saving…", "Not saved:
  offline"); "Draft saved" with Open on closing, a new message with nothing written thrown away, Delete Draft asking
  only for a draft Proton has; a row of Drafts offering Open Draft (Return, a double click), the draft found in its
  conversation. Checked on the VM with Jane and John: each mark by key and bar, lists nested with Tab, a quote, a
  link, spelling, the draft at Proton read back with `cera-dev`, reopened from Drafts with its formatting, moved from
  Jane's address to John's, the toast's Open, Delete Draft, an empty message closed and gone, Ctrl+Alt+C and
  Ctrl+Alt+B, Escape; the drafts made were deleted.
- The composer's layout from its independent review (`docs/design/review-composer.md`, DESIGN.md, "The composer"),
  built 2026-12-26: the header bar down to the title and close; one bottom bar with "Aa", Attach, Password,
  Expiration and the menu at the start and the state and Send (a split button with Schedule Send) at the end; one
  left edge and one row height for the fields; a flat format bar that wraps, remembered across composers; failures
  in the error colour with a warning icon; Open on the "Draft saved" toast; Escape's order; keys for the lists and
  Remove Formatting. Checked on the VM with Jane and John at the default size and at 360 pixels, the bar shown and
  hidden, From over both accounts, "Not saved: offline" with the network cut, Escape's order, the toast's Open; the
  draft made was deleted. The coordinator's answers to the review's questions wait for the maintainer to confirm.
  Password, Expiration and the row above the body are built as the window's parts and wait for the core to hold
  them on a draft.
- Step 5's recipients built 2026-12-27 (DESIGN.md, "The composer"): To, Cc and Bcc as token fields completed from
  every open account's contacts and groups on Go To's engine and rules, each token with Proton's encryption state
  from the SDK's own checks (`cera_core::recipients`, the mapping unit-tested, the guards tested against the fake:
  ARCHITECTURE.md, "Using the SDK"), Edit, Copy Address and Remove, a pasted list as tokens, Backspace, a draft
  opened with its tokens; Send's tooltip saying when no recipient can be sent to. Left: Show
  Contact, the person popover on invitees, attendees and search rows (it is built on a message's names), picks learned (with Forget in Privacy), the Mac.
- Tokens dragged between fields built 2026-12-27 (DESIGN.md, "The composer"; `docs/design/drag-and-drop.md`, section
  3): moved to another field of the composer (Ctrl copies), copied to another composer, the field outlined while one
  hovers, "Name <address>" out of Cera, address text dropped from elsewhere as tokens; the token menu's Move to To,
  Cc or Bcc. Checked on the VM with Jane: a token dragged from To to Cc (moved, its lock kept, the field outlined
  while it hovered), dragged back with Ctrl (copied), Move to Bcc from its menu (Bcc opened), Proton's copy of the
  draft with the fields so (`cera-dev draft`); the draft deleted. Left: a token dropped at a place among the others (it goes last, as a token typed does); Shift to force
  a move to another composer (it copies, another container, and Proton holds each draft apart); the Mac.
- Step 5's sending built 2026-12-27 (DESIGN.md, "The composer", Sending and Schedule Send; `cera_core::sending`,
  `linux/cera/src/sending.rs`): Send and Ctrl+Return close the composer at once, the message through the action queue;
  "Sending…" with Undo (and Ctrl+Z) for Proton's undo-send delay, then "Sent"; offline it waits and says so, and goes
  once back; "Not Sent" with the reason, Open Draft and Retry where it may help; a notification in place of each toast
  with no Mail window open; Schedule Send at Proton's times with their dates, Custom… on a paid plan, Undo and Edit…
  to take a message out of Scheduled. The core's guards tested against the fake (ARCHITECTURE.md, "Using the SDK").
  Checked on the VM with Jane and John: a send and its toasts (Proton held it 20 s, Jane's delay), Undo by Ctrl+Z
  before Proton delivered (never reached John), an offline send that went once back, Schedule Send for tomorrow,
  cancelled by Undo and by Edit…; every test message and draft deleted after.
- Step 5's inline reply built 2026-12-27 (DESIGN.md, "The conversation" and "The composer"): Reply, Reply All and
  Forward (the conversation's header bar, its menu, Ctrl+R, Ctrl+Shift+R, Ctrl+Shift+F, Go To's commands on the
  selection) open the composer's view inline above the newest message, as the SDK's reply draft (the quote a kept
  block), the fields folded to "To …" and opened by a click or a key, a forward's open at To; Pop Out (Ctrl+D) moves
  it to a window with everything kept; Escape leaves it with the draft kept and gives the window its keys back; one
  per conversation, kept while another conversation shows. Checked on the VM with Jane: a reply written, saved,
  opened from Drafts and sent (quote kept), Reply All popped out, Forward, Delete Draft inline, BackSpace and Ctrl+B
  in the reply not reaching the Mail window, Go To's Reply.
- Step 5's attachments built 2026-12-27 (DESIGN.md, "The composer", Attachments; `composer/attachments.rs`): Attach
  (the file chooser, several at once; Ctrl+O, Ctrl+T), a drop anywhere on the composer, a paste of files, a picture
  dropped on the text or pasted as a picture going in inline; chips with the file's icon or thumbnail, size and upload
  state, Retry and Remove (Delete, BackSpace); files over Proton's limits refused at once, saying the limit; Send
  waiting until every file is up. The core's guards tested against the fake (ARCHITECTURE.md, "Using the SDK": the
  limits before anything is copied, a failed upload never sent, a send refused while a file is on its way, a picture
  gone from the text taken off). `cera-dev files` lists a message's files and copies them decrypted. Checked on the VM
  with Jane and John: two files by the button, a 26 MB file refused, a picture dropped as a file and one dropped on the
  text going inline, a file and a picture pasted, chips removed by × and by Delete, the draft closed and reopened with
  its files, the message sent from Jane and opened on John's side (in Spam, Proton's filter) with both files intact
  (the same SHA-256) and both pictures in the text, a forward of it beginning with its two files. Attach through the
  portal's file chooser was checked once Nautilus was in the VM (xdg-desktop-portal-gnome hands the chooser to it; before,
  the button was checked with GTK's own chooser, `GDK_DEBUG=no-portals`).
- Left of attachments: Alt to ask Inline or Attach, a chip dragged out, an upload's share done (the SDK tells none), thumbnails for a draft's pictures
  opened again (they would be fetched from Proton); a file's size once uploaded is the one Proton answers with, the
  encrypted size (a 740-byte note shows 793 bytes), shown as given; the Mac.
- Step 5's Password built 2026-12-27 (DESIGN.md, "The composer", Password; `cera_core::extras`): the popover with
  Password, Repeat, Hint and Proton's 28 days, Set and Remove; the button in the accent colour, the line above the
  body with Change and Remove, "Password protected" (the lock) on outside recipients' tokens. The core's guards tested
  against the fake (ARCHITECTURE.md, "Using the SDK": kept across the draft's opening again, a password too short
  refused in words, the tokens following the password; sent as Proton's password-protected package with the hint).
  Checked on the VM with Jane: set on a draft to John with an outside address in Cc (never sent to it), the outside
  token taking the lock and its words, the line and the button, the draft closed and opened again with its password
  and hint, Remove.
- Left of Password: the Mac; a password sent to an outside recipient seen only on the fake (the lab sends only between
  its two Proton accounts).
- Step 5's Expiration built 2026-12-27 (DESIGN.md, "The composer", Expiration; `cera_core::extras`): 1 hour, 1 day,
  3 days, 1 week and Custom… (the time dialog, 15 minutes to 28 days) each saying its time; "Expires in 1 day" in the
  accent colour; the line above the body with Change and Remove, naming recipients outside Proton it cannot reach;
  Send asking first ("Send Without Expiration to 1 Recipient?", with Set Password…). The core's guards tested against
  the fake (ARCHITECTURE.md, "Using the SDK": kept across the opening again, Proton's range refused in words, a send
  refused until the person accepts the recipients it misses, a password reaching them, a scheduled message's expiry
  counted from its time, the send carrying the expiry). Checked on the VM with Jane: the menu and its times, 1 Day set,
  the outside address in Cc named and Send asking, Set Password… from the question, Custom…'s dialog; one message
  with the password and 1 day sent to John, arriving with Proton's notice "Expires on 28 December at 02:37" (a day
  after the send, `cera-dev open`), its copy in Jane's Sent expiring at the same time. Fixed on the way: the time
  dialog (Schedule Send's Custom… too) kept the day chosen before when the month or year was turned.
- Left of Expiration: an expiring message to an outside recipient seen only on the fake; the Mac.
- Step 5's "…" menu and the small things left of the composer's parts, built 2026-12-27 (DESIGN.md, "The composer"):
  Attach Public Key, a check item from the account's Proton setting, the key a file of the draft (a chip), kept with it
  at Proton, sent, and kept across a From change (`OpenDraft::set_public_key`, `attaches_public_key`; the SDK's traps
  guarded and tested against the fake: ARCHITECTURE.md, "Using the SDK"); Expiration's choice in force marked in its
  menu; files over Proton's limits refused while a drag hovers, the reason on the composer. Checked on the VM with Jane
  and John: the item unchecked from the account's setting (off on both lab accounts), turned on (the chip, "attached
  when the draft is saved"), the draft closed and opened again with it, off and on again on a draft Proton has, the
  folded menu at 360 pixels with the item and Expiration's marks, 1 Week and then 1 Day marked, a 26 MB file refused
  while hovering and nothing attached on the drop, a small file's "Drop to Attach", Attach through the portal's chooser
  (Nautilus now in the VM); one message sent from Jane with the key and a note, arriving in John's Spam with the key as
  `application/pgp-keys`, the same 864 bytes (`cera-dev files`); both copies deleted after.
- Step 5's Forward as Attachment built 2026-12-27 (DESIGN.md, "The composer"; `cera_core::forwarding`): on the Reply
  button's arrow, the conversation's menu and Go To's commands, a new message with the newest message attached as an
  `.eml` of its own headers, body and files, nothing quoted, waiting in the SDK's encrypted cache for the first
  save. The core's guards tested against the fake (ARCHITECTURE.md, "Using the SDK"). Checked on the VM with Jane and
  John: Jane's sent "Cera lab test plain" forwarded as an attachment from the Reply button's arrow ("Fw: …", the
  `.eml` chip "attached when the draft is saved", nothing quoted), uploaded as `message/rfc822` once John was added,
  sent, and the file on John's side (in Spam, Proton's filter) the original message whole, read back with its
  headers and its plain body (`cera-dev files`); a forward closed with nothing written left no draft.
- Left of Forward as Attachment: a PGP/MIME message's `.eml` is written from its decrypted parts, not the MIME it
  came as; several messages at once from the menu (a drag of rows onto a composer attaches several); the Mac.
- Step 5's Plain Text and Rich Text built 2026-12-27 (DESIGN.md, "The composer"; `OpenDraft::set_plain`,
  `Document::plain_loss`): the radio pair in the "…" menu and Ctrl+Shift+T, a new message from the account's Proton
  setting (Format for New Messages in Preferences, Mail, Composing, the web app's `drafttype`), the question naming
  what plain text loses, the pictures in the text taken off, the format saved with the draft and kept across a From
  change. The core's guards tested against the fake (ARCHITECTURE.md, "Using the SDK"). Paste without formatting
  needs nothing on GNOME (GTK's text view pastes text alone). Checked on the VM with Jane and John: a rich message
  with bold switched by the menu and by Ctrl+Shift+T (the question, "The formatting is lost.", Cancel keeping Rich
  Text), Proton's copy of the draft `TextPlain`, reopened from Drafts as plain text with Plain Text marked, back to
  rich text with the text kept and the bar as left, back to plain with no question, sent and read on John's side as
  `TextPlain`; a new message with nothing written switched with no question and gone on closing; Format for New
  Messages set to Plain Text for Jane (Proton took the web app's `drafttype`), a new message beginning as plain
  text, and put back to Rich Text.
- Left of Plain Text and Rich Text: a signature turned to text by a switch is the person's text after it, so From
  swaps it only while it reads as the SDK wrote it (the SDK finds a plain signature by its text, and a rich one by its
  block, which plain text has not); a plain text's own markdown (`*bold*`) is not made formatting going to rich text,
  as Proton's web app makes it; the Mac.
- Left of the "…" menu: Request Read Receipt and Sign, left out because the SDK cannot do them for one message (the
  first needs an SDK patch, for the maintainer; the second no Proton app offers); the account's setting turned on,
  seen only on the fake (both lab accounts have it off, and changing it is a change at Proton); Insert ▸ Free Times…,
  with Calendar; the Mac.
- Left of the inline reply: a reply's draft sent by Undo back into a window, not inline; Alt+4 to the reply (the areas'
  keys); the conversation's view does not follow the store, so a reply sent shows in it only when it is opened again;
  the Mac.
- Left of sending: a send still queued when Cera quits goes
  at the next start without a word (its outcome is heard only by the window that sent it); the notifications seen
  only in code (the VM's session shows them, not checked); Custom… seen only in tests (the lab accounts are free);
  Not Sent seen only in tests (Proton refused nothing the checks sent); the Mac.
- Left of step 5's first part: the From change within one account's addresses seen only on the fake (each lab account
  has one address); the composer folded to a pushed page in a
  narrow Mail window; the spelling language kept (with the Settings window);
  the list markers read by the screen reader (they are drawn, not text); Undo of a formatting change (GTK's undo
  keeps text only; text deleted and put back by Undo takes its marks again); a draft whose conversation holds sent mail, opened from Drafts, seen on
  the lab.
- Step 1 built the same day: the sidebar (`linux/cera/src/sidebar.rs`, a `GtkListView` over a tree) with the system
  places merged across accounts, each opening to a row per account, then a section per account with its folders
  (nested) and labels, counts kept live by the core's `OpenAccount::watch_places`, the merge in the core
  (`places::merged`, unit-tested); a row opens its list beside it, titled, "All Accounts" when merged. The lists
  follow Proton's conversation mode (the core's views take conversations or messages per account, tested against the
  fake), rows carry the conversation's count, the star and attachments, and Sent, Drafts and Scheduled name the
  recipients. Checked on the VM with Jane and John: the merged Inbox with each account's count, All Sent by
  recipients, a folder and label made from `cera-dev` showing within a poll and gone again when deleted, the
  selection falling back to the Inbox. Fixed on the way: a store observer dropped by an async block's partial
  capture (the views stopped following the store), a list loading above its rows opening part-way down.
- Left of step 1: the sections' open state remembered across runs; the Categories switcher above the Inbox; folders' open state from Proton's
  (`Sidebar::expand_folder`); Snoozed and Scheduled show only when Proton lists them (it leaves them out empty).
- Step 2 built the same day: a row opens its conversation beside the list (`linux/cera/src/conversation.rs`), oldest
  first, each message a card that opens and folds (the last and the unread open, the view at the first unread),
  marked read at Proton on opening; the window as three panes (`AdwOverlaySplitView` around `AdwNavigationSplitView`)
  folding below 1000sp (the places over the list) and 700sp (the list and the conversation as pages). Bodies in
  WebKitGTK 6 (`linux/cera/src/body_view.rs`): no scripts of the page's own, a content filter blocking every load but
  the message's pictures (`cid:`, Proton's proxy) and `data:`, links through Proton's Open Link? dialog, a wide body
  shrunk to fit, each as tall as its body; Proton's notices with Load and Show, and Show Quoted Text. Checked on the
  VM with Jane and John: threads of two and three messages, Proton's own HTML mail with its pictures, a link opened
  and its address handed to the system, the wheel over a body scrolling the conversation, both folds, Back and the
  same row opened again; the eight conversations opened were marked unread again after. Fixed on the way: a changed
  row replaced its object, so the list lost its place and jumped to the top under the pointer (rows now change in
  place); a body measured before the page took a new width, or kept tall by WebKit's natural size, or scrolled inside
  itself while squeezed; the lab VM's GPU (`video` group; the VM's virtio-gpu has no 3D, so its bodies are drawn on
  the CPU, as Cera decides for itself where the GPU would paint them blank, ARCHITECTURE.md, "Linux").
- Long threads and broken bodies (review R7, R9, R10, P4) are built on GNOME: five bodies open, the rest behind "N
  more unread messages", four fetched at a time, web views made near the view; an undecryptable body shown with its
  notice; a body that crashes WebKit on the CPU says so with Try Again. To check on the VM with a thread of many unread
  messages (the lab has none; one needs sending), and a body that crashes WebKit (none known).
- Left of step 2: the lock line and its popover, attachment cards, the invitation card, a long thread's middle folded
  ("5 more messages"), Proton's link setting and Do not ask again, the Unsubscribe button, "to me and 3
  others", Hide Quoted Text, notices and remote content seen on live mail (the lab's mail has none blocked).
- A design review of the sidebar and list (`docs/design/review-mail-sidebar-list.md`, 2026-12-26), its points
  decided by the maintainer the same day and built (DESIGN.md, "The sidebar", "The list", "Accounts"): system places
  in Cera's words, Inbox ▸ an account titled "Inbox" with the account under it, account sections as section titles
  that close and open (a closed one counting its folders' unread), disclosures shown on hover, focus and while open,
  accounts labelled by their primary address (rows only in merged lists), avatars by initials, the conversation's
  count as a pill, marks on the subject line, time and account small and dim, rows dated Yesterday and by weekday in
  the desktop's clock format (`linux/cera/src/clock.rs`, copied from Vox Nubis), About with the non-affiliation
  notice, and the notice on the sign-in page. Checked on the VM.
- Sender pictures (DESIGN.md, "Sender pictures"; ARCHITECTURE.md, "Mail"): the contact's photo, Proton's logo with
  the verified mark, the website icon of a domain the person knows, else initials; lookalikes warned in the
  conversation ("This looks like paypal.com, but is not"); the account's avatar before its section title. Tested
  against the fake Proton (unchecked senders, a known domain's icon kept, a lookalike of a verified sender); Proton's
  logo and mark checked on the VM, in the list and the message head. Left: Cera's registry (prepared, empty); the
  website-icon and lookalike paths seen only in tests (the lab has no outside senders); avatars drawn again when
  the system turns dark or light (new rows already ask for the right look); a contact's photo changed while Cera
  runs shows after five minutes; the Mac.
- Left of the review: naming an account ("Work", Settings, Accounts) and its optional tint; folder colours; an invitation's calendar mark in place of the paperclip; rows drawn again when the clock format changes; the sections'
  open state remembered across runs (with Favorites, above).
- Step 3 built the same day (`linux/cera/src/triage.rs`): Archive (Ctrl+E), Move to Trash (Delete, BackSpace), Move
  to Spam or Not Spam in Spam (Ctrl+J), Mark as Read or Unread (Ctrl+U), Star or Unstar (Ctrl+D), Delete Forever…
  (Shift+Delete, in Trash and Spam only, asking first), over the rows selected: several with Shift or Ctrl and the
  arrows or clicks, the pane then saying "3 Conversations Selected". The next row is selected once the moved ones
  leave the list; Alt+Up and Alt+Down step from anywhere, with Shift to the next unread. Ctrl+Z undoes moves (the
  SDK's own undo, cancelling what Proton has not got yet) and marks (only the rows a mark changed), and a move's
  toast has Undo. Archive and Trash in the conversation's header bar, the rest in its menu, worded as the selection
  stands. The core gained `OpenAccount::system_place` and `kind_of` (tested on the fake Proton). Checked on the VM:
  each command, its undo, the next selection, several selected, the confirmation, the pane emptied when the list is.
- Left of step 3: Escape to clear
  a selection; opening a message marks it read with no Undo (as Proton's apps); the Mac.
- Decided with the maintainer the same day and built: a conversation shows its newest message at the top; links open in the browser at once, asking only with a
  reason, which the dialog states (`cera_core::links`, unit-tested; a misleading link's warning tested through
  `open` on the fake Proton). Designed, not built: the list's filter and Cera's own sorting over the store
  (DESIGN.md, "The list"), with how far the SDK's sync has come; the inline reply at the top, with the composer.
- Step 4 built the same day: **Go To** (`linux/cera/src/goto.rs`, Ctrl+K, or a letter typed in the list) over
  Vox Nubis's engine, copied whole as `shared/quickpick` (revision `ad7d15e`, its MIT notice), ranking every mailbox
  (merged and per account), the contacts of every account and the commands that apply, learning picks per typed
  text in `goto.json`; its last row searches mail. **The core's table of commands** (`cera_core::commands`): titles,
  words, GNOME's and the Mac's keys, when each applies; GNOME's accelerators are read from it. **The search field**
  over the list, shown by the window's top-left search button (Ctrl+Shift+K, Ctrl+Alt+F): Return lists Proton's search over every mailbox of every
  account (`OpenAccount::open_search`), triaged as any list; Escape or clearing gives the mailbox back. **Filter and
  Sort** (Ctrl+L): Unread (Proton's own filter on its pages), Starred, With Attachments, one account, Sort By Date,
  Sender, Subject, Size, Unread First, reversed; every shape but Proton's pages read from the store and read again
  as it changes (`views::shape`, `OpenAccount::open_shaped`), with a note while the store does not hold the whole
  place; kept per mailbox (`list-views.json`), the subtitle saying it. Tested: the shapes, the commands and a stored
  place sorted, filtered and changed on the fake Proton; on the VM, each part, including fast typing into Go To.
- **The rest of finding** built on 2026-12-27 (`cera_core::finding`, `linux/cera/src/search_field.rs`; DESIGN.md,
  "Search"): the search field's suggestions on Go To's own list (`RowList`, now shared by the dialog and the field's
  popover), "Search Mail for “…”" first, people as From tokens, With Attachments, dates read aloud, accounts, the
  messages on this computer, Proton's below once typing rests (one page per account per pause, an older answer
  dropped, an answer had given again, given up after 10 s), the states in words; tokens as chips (Backspace at the
  start takes one off); Return's results with the scope (All Mailboxes or the place shown), a switch over them and
  "Search All Mailboxes" from No Results; the note on what Proton searches; To Me in the filter (each account's own
  addresses, compared as Proton compares mailboxes). The SDK patched (0014: tokens and a place as Proton's own fields,
  no next page fetched after a short one). Tested: the tokens, periods, ranking and the pacing in the core; on the fake
  Proton, one request with its tokens, a place searched, a question never answered, a suggestion asked beside a listed
  search, what the store offers, To Me; on the VM with Jane and John, each kind of row and its Enter, the states,
  the scope and its switch, Search All Mailboxes, To Me across both accounts and in Sent, Escape; a typed word asked
  Proton once per account. `cera-dev find` shows what the field suggests, `cera-dev to-me` a place's mail To Me.
- Left of finding: the To, Subject, Label and Folder tokens; results opening the conversation at the message (they
  open the message alone); the triage keys on a message opened from the suggestions (the list's selection is let go,
  so they act on nothing); what the suggestions learn of picks (they rank by what is typed alone); the offline line,
  seen only in the core's code (`Problem::Offline` before any request), not on the VM; "Search message content in
  Settings." with the local index and the Settings window.
- Left of step 4: Calendar's and Contacts' rows; the Mac.
- **Move to… and Label As…** built the same day (`linux/cera/src/pickers.rs` over `cera_core::pickers`; DESIGN.md, "Go
  To and the keyboard"): Go To's list narrowed to one verb, the most used first and "Suggested" (Ctrl+Shift+M, Return),
  rows that say what Return does ("Label As Travel", "Remove Label Travel", both with how many each changes where
  some rows have it; rebuilt from a checklist on 2026-12-27 after the review against DESIGN.md's rules,
  `docs/design/review-goto.md`), New Folder and New Label, a selection across
  accounts merged by name (made in each account, found where an account has the name), the next row selected, Undo;
  in the conversation's header bar and menu, and in Go To ("Move to Receipts" before "Go to Receipts", "Label As
  Travel" or "Remove Label Travel"). The core gained `label_counts`, `label_as` (only the labels named change) and `made` (a new place usable
  at once), each tested on the fake Proton. Checked on the VM with Jane and John: one and several moved, across both
  accounts, New Folder in one account and then in both, labels made in both, added, taken off (out of the label's own
  list) and undone, Go To's rows, Escape, the header bar and menu; the lab mail put back as found after. Left:
  Favorites first (with Favorites), messages (the lab accounts list conversations, so message mode is tested only on
  the fake), the Mac.
- **Preferences** built on 2026-12-27 (`linux/cera/src/preferences.rs`; DESIGN.md, "Settings and Preferences"): the
  window with a sidebar of pages as Vox Nubis's (Preferences… in the main menu, Go To's Preferences… and Ctrl+comma,
  one at a time), Accounts (the accounts, Add Account…), Mail (Reading, Composing) and Privacy and Security; the
  other pages left out until they hold something. Cera's own settings in `settings.json` (`cera_core::preferences`:
  the defaults, a value that cannot be read costing that setting alone, kept whole or not at all, and After
  Archiving or Deleting's choice, unit-tested), each followed where it is used: the conversation's order (the
  inline reply at the foot when oldest first), what is selected after a move, Mark Messages as Read's timing, the
  bodies' dark colours, the Reply button's default, Reply in a New Window, Ask Before Opening Links' Always
  (`links::asks`, unit-tested), and Forget What Go To Has Learned. Each account's settings at Proton
  (`cera_core::settings::ProtonSettings`, `OpenAccount::set_proton`; tested on the fake Proton, each request and its
  answer kept, nothing asked for a value already so, the trackers' two flags in turn, a refusal leaving the setting,
  a logo hidden at once), one row per account with two or more, each followed by the Mail window (the lists in the
  other mode, the pictures drawn again, the conversation shown loading what it now may); `cera-dev mail-settings`
  reads and changes them. Go To finds each setting shown by name (`cera_core::settings_rows::goto_rows`, the words
  that find each unit-tested), Enter opening Preferences at the row, lit. Checked on the GNOME VM with Jane and John:
  each page; Show Sender Images off for one account (its logo gone at once, the other's kept, `cera-dev
  mail-settings` reading it back) and on again; Load Embedded Images off and on for the other; conversation mode off
  for one account (its rows single messages at once) and on again; oldest first and newest first again on the
  conversation shown; Mark Messages as Read Manually (opened mail stayed unread); dark backgrounds off and on in the
  dark style; Reply All as the default and Reply in a New Window (no draft left on closing it empty); Back to the List
  after Archive (then Ctrl+Z); Ask Before Opening Links Always; Forget…; Go To's "sender images" opening the row. Seen
  only in code: After 2 Seconds, Previous Message, a refusal's toast. Left: Categories, with the Inbox's switcher; the pages waiting for their features
  (Appearance and AI Agents are built since, with the MCP server), an
  account's own page (its name, signatures, Sign Out…), Hover Actions with hover actions, Search Message Content with
  the local index, the Mac.
- **The Calendar window's first part, seeing the calendars,** built on 2026-12-27 (`linux/cera/src/calendar/`; DESIGN.md,
  "The Calendar window", "Built on GNOME"): `app.calendar` (Ctrl+Alt+2, the main menu, Go To), one window over every
  open account's calendars; the sidebar's mini month (a dot on each day with events, a day going there, its arrows
  moving it alone) and the calendars per account grouped as the web calendar groups them, each a check in its colour
  that shows or hides it (a click, Space on the row; Ctrl+click and Go To's Show Only for that one alone), kept on this
  computer (`cera_core::calendar::shown`); the header with Today, ‹ ›, the period, and Day, Week and Month in a toggle
  group moving to a bottom bar at most 1000sp; Day and Week with the all-day row, the time grid with overlapping events
  side by side, the now-line in the accent colour and the working day in sight; Month with each day's events and its
  "3 more"; Agenda in Week's and Month's place at most 700sp; the popover, read only, with Join; Go To's calendars,
  events by title from every window (Open, Join Meeting) and the window's commands. What is not GTK is the core's:
  the period, its title and steps, the layout, the month's rows, the agenda's days and the mini month's dots
  (`cera_calendar::view`), the meeting link (`cera_calendar::links`), a period over several calendars with who is
  invited and what waits offline (`OpenAccount::period`), the calendars' kinds, and the timer that keeps them current
  (`calendar::Follower`); unit-tested and tested against the fake Proton (the kinds and the list kept, the person's
  answer by the calendar's address, the link, a long range asked in parts and once for two readers, what waits
  marked). Checked on the GNOME VM with both lab accounts: each view, overlapping events of two accounts, a repeating
  and an all-day event, the mini month, hiding a calendar, Space and Ctrl+click, the narrow Agenda, the popover, Go
  To's event row and its "›" list from the Calendar and the Mail window, the keys, and an event made with `cera-dev`
  showing within a poll and gone again when deleted. Left: one Proton refused marked; the calendars' list followed from the
  account's event loop rather than looked at again after five minutes; hearing the grid with a screen reader; the Mac.
- **The Calendar window's second part, making and changing events,** built on 2026-12-27 (`linux/cera/src/calendar/`:
  `drag`, `edit`, `popover`, `form`; DESIGN.md, "Making and changing events", "Built on GNOME"): a drag across empty
  time, a double click, Return on the empty time the arrows choose and Ctrl+N make an event in the default calendar,
  its popover open on the title; an event dragged to move it (across days and times, the all-day row, Month's days),
  its bottom edge, Ctrl to copy, springing at the grid's side, over ‹ › and the mini month; the popover's fields
  edited in place and its menu (Edit…, Duplicate, Delete); the form (`AdwDialog`); Copy, Paste, Duplicate, Delete and
  Alt+Shift+arrows; the questions for a repeating event and invitees in one alert; each change through the core at
  once, one at a time, with a toast and Undo (Ctrl+Z). Week numbers (Proton's Show Week Numbers) in the mini month,
  Month and Week's title; Preferences' Calendar page (Week Starts On, Days per Week, Day Starts and Ends, Show Week Numbers, the secondary time
  zone with its ruler in Day and Week, Default Calendar, Add Invitations Automatically, Add Proton Meet Links
  Automatically, Show Declined Events, and Show and Hide Calendars on Every Device, the maintainer's decision,
  2026-12-27: the checks this computer's unless it is on). Proton Meet links in the form and the popover, made as the
  web calendar makes them, and Proton's automatic link added as a new event with invitees is saved (`meet`,
  `cera_core::calendar::meet`, `cera_calendar::conference`). What is not GTK is the
  core's: what a drag, a double click and the keys mean in time, snapped to quarters, a moved, resized or nudged
  occurrence in its own zones, a typed time, Repeat's and the reminders' choices, a week's number
  (`cera_calendar::editing`); each change with its Undo, a copy, which occurrences a change offers and the alert's
  words (`cera_core::calendar::changes`); the calendar settings and a calendar's `Display` at Proton, the default
  calendar (`calendar::user_settings`); a deleted occurrence put back (`restore_occurrence`); zones Proton refuses
  written as the ones it keeps. Unit-tested and tested against the fake Proton (each change undone, an occurrence put
  back, the zones, the settings and `Display` asked once and written only when they change). Checked on the GNOME VM
  with lab account A: a drag making an event and its title typed, a double click (in the hours and in Month), Return
  on a chosen time, a move across days, a resize, a Ctrl-copy, the popover's title, place and time, the form (Repeat,
  a reminder), Delete of a one-off, of one occurrence of a repeating event and of a whole series, Undo of a resize,
  a deleted one-off, a deleted occurrence and a duplicate, Copy and Paste, Duplicate, Alt+Shift+Right twice as one move, week numbers off and on for both accounts (Proton's
  setting put back) and the show and hide option both ways (Proton's `Display` put back), each change looked at with
  `cera-dev`. Seen only in code: springing (the VM's synthetic drag cannot hold a second), Escape during a drag, a
  change asking about invitees (the lab adds none). Left: the Mac. (Dragging onto another calendar or account, out of the window,
  the top edge and springing over the view control were built after, packages 4A and 5B.)
- **The Calendar window's third part, invitations,** built on 2026-12-27 (`linux/cera/src/calendar/`: `answers`,
  `invitations`, the popover, the form, Go To; `linux/cera/src/invitation_card.rs`; DESIGN.md, "Invitations", "Built
  on GNOME"): Accept, Maybe and Decline in the popover, an event's "›" list and Go To's commands, the Invitations row
  under the mini month with every account's invitations waiting, the card in a message with Show in Calendar, Show
  Invitation in Mail, the organiser's view of each answer, attendees as a token field in the form, saving asking what
  it mails, Show Declined Events (Cera's own), the popover's All Day row with a calendar icon in place of the alarm
  clock. The core: answering from the calendar through the SDK's own answering (`calendar/edit/answer.rs`), the
  invitations waiting (`waiting_invitations`), what a change mails (`changes::mailing`), the invitation's message
  (`invitation_message`), and only the parts of a range not kept asked of Proton (`store::missing`); tested against
  the fake Proton (an answer sent once, mailed from the calendar's address, read again, Proton's refusal said; what a
  change mails; a second look asking nothing). Checked on the GNOME VM with lab accounts A and B (DESIGN.md has the
  steps). Left: a note with an answer (Proton keeps one; an SDK patch would send it); an invitation from outside
  Proton answered with a choice of calendar; the card's calendar chosen and Update Calendar (a port
  of the web app's write of an update into the person's copy, which the SDK's invitations lack); the Mac.
- **When Mail is taken up again** (maintainer, 2026-12-27; not before Calendar, Contacts and the tray): a more relaxed
  list, as today's can feel overwhelming, with room for quick actions on hover (Move, Archive, Trash, Star and the
  like) and larger sender pictures; and the list and the reading pane resized by a divider, the list keeping its width
  once set so only the reading pane follows the window (remembered across runs, as column widths are Cera's to keep).
  An independent modern UX designer reviews today's list first and recommends the layout, as the composer's review
  was done (`docs/design/review-composer.md`), before anything is built.
- Left for the Mail window: the accounts in the main menu (and signing
  one out), the
  composer, the event loop's pace from the windows (`Core::poll_interval_for`), translations as Vox Nubis's (`po/`),
  the desktop entry and metainfo, the app's own icons embedded as Vox Nubis's (Adwaita has no inbox icon, so the
  Inbox shows `mail-unread-symbolic` for now; the app icon is under "Priority: the app icon"); the MCP server's
  moving about in the windows ("Cera for AI agents (MCP)").

- Import and export with the basics: contacts as vCard, events as ICS, through the file chooser (ARCHITECTURE.md,
  "The system's calendars and contacts"), on both apps.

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

1. **Booking pages** (important): built on GNOME (4C, ported from WebClients and recorded in
   `third_party/upstream.toml`). Left: the Mac, and the live checks on a paid plan.
2. **Contacts synced one way into Proton** (the maintainer would use it, 2026-12-26): built on GNOME (5E, 2026-12-28;
   Evolution Data Server's address books, with the guards of ARCHITECTURE.md, "Contacts in from the system"). Left:
   the Mac's Contacts framework, iCloud's contacts among them (the core's `contacts::sync` is shared; the Mac reads the
   cards and hands them over), KDE Plasma's Akonadi, and what 5E's row names. **Calendars synced one way into Proton**
   are built on GNOME beside them (6H, 2026-12-29; EDS's calendars, ARCHITECTURE.md, "Calendars in from the system",
   the rules of `docs/design/system-calendars.md`, the orchestrator's choice pending the maintainer's word; checked on
   the GNOME VM with lab account A the same day). Left: how EDS's backends write "this and following" (a CalDAV or
   Google calendar on the VM; Cera's split is tested on the fake only); following the calendar's changes as they
   happen (EDS's view signals) instead of every 15 minutes; Contacts from the System's row says "Waiting for the
   first sync" after every start, as the calendars' did; Akonadi; the Mac's EventKit through `cera-bridge` with the
   same core.
3. **The system's calendar, opt-in:** built into EDS (GNOME's top bar, package 5D); Akonadi (Plasma's clock) and
   EventKit are left, off by default, per calendar (ARCHITECTURE.md, "The system's calendars and contacts").
4. **The rest of syncing with the system's own:** contacts and calendars out from Proton, two-way designed before it
   is built.
5. **Keys native to a Danish keyboard on the Mac** (maintainer, 2026-12-27): built on GNOME and checked on Plasma
   (2026-12-28; `docs/shortcuts.md`, 7: the layout read from GDK, the Danish map in `cera_core::keymap`). Left: the
   Mac, where AppKit is said to localise the menus' key equivalents for the input source itself; check that on the
   macOS VM with a Danish input source, and give the Mac the same map from the core where it does not.
6. **Finding the windows, the review's later items** (maintainer, 2026-12-27, `docs/design/review-finding-the-windows.md`,
   section 6; the switcher and the launcher's actions are built, the person popover on names in a message is
   DESIGN.md, "Moving between the windows", item 1):
   - The Next event row, the separate launchers and the restore of the windows open at quit are built (5A, 2026-12-28;
     DESIGN.md, "Moving between the windows"). Left: the launchers in a built Flatpak and cask, and Plasma.

## M3: the Mac

Three apps, Cera Mail, Cera Calendar and Cera Contacts, each its own Dock icon, over one core process that owns the
accounts, the store, all fetching, notifications, the menu bar item and Sparkle (maintainer, 2026-12-29:
`docs/design/mac-process-model.md`, approved before any Mac code is written; reviewed and corrected the same day);
their windows as `docs/design/mac.md` and the Mac column of `docs/parity.md` say; signed, notarised, updated with
Sparkle and installed by the cask. From here a feature reaches both apps in the same piece of work (PRINCIPLES.md,
11).

**How the waves are cut** (the review, 2026-12-29):
- **What is assumed is proved first.** Wave 7 builds nothing a person sees: it runs the core on a Mac for the first
  time, measures every point of the process model marked "to prove" on the VM with empty apps, lays the wire's frame
  with one slice through it, and moves what GNOME's windows still decide into the core. A finding goes back into the
  design before wave 8.
- **The wire is not a package of its own after its frame.** Each window's package adds its own messages
  (`cera-wire`), their handling (`cera_core::remote`), their calls (`cera-client`) and its Swift together, with the
  wire's part tested in the gate on Linux. No message is designed before the view that draws it.
- **Release signing comes early.** A Developer ID build of the empty tree is notarised and run on the VM in wave 7,
  and again at the end of wave 8, since a release-signed sandbox has been reported to refuse what a development build
  is given.
- **Agents must be able to look.** With no `osascript` over SSH, the windows are checked through the core's MCP
  server, so its Mac part is in wave 8, before the windows.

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

### Wave 7: what is assumed, proved (4 packages, at once)

| ID | Package | Rows | Main files | Proton API Cera lacks | VM | Model |
|---|---|---|---|---|---|---|
| 7A | **The core on a Mac** (merged 2026-12-30: `mac/build-rust.sh`; SQLCipher on CommonCrypto, no SDK patch; the open-file limit raised on the Mac; `cera-dev` against Proton not run, left for 8A) | none (M0, item 3: the core has never been built there) | `mac/build-rust.sh` (from Vox Nubis's: arm64, the version), whatever `cfg` the core and the SDK need for SQLCipher on CommonCrypto and the SDK's C code; the whole of `cargo test --workspace` run on the build Mac against the fake Proton, the request budgets among them; `cera-dev` built there and run once on a lab account's kept session | none | build Mac | Opus |
| 7B | **The process frame, proved** (merged 2026-12-30: rows 1 to 8 and 10 to 12 of mac-process-model.md, section 11, hold on test VM 2; row 9, Sparkle, is 11A's; the apps speak the wire's frame and hello through a Swift stub) | none yet (mac-process-model.md, section 11, in its order) | `mac/project.yml`, `mac/Config/` (the four Info.plists and entitlements, `Base.xcconfig`, Dev identities `dev.hviid.Cera.Dev.*`), `mac/Core/`, `mac/Mail/`, `mac/Calendar/`, `mac/Contacts/` (empty apps that connect and say hello), `mac/dev-app.sh`, `mac/check.py`, a first `mac/release.sh` that signs with Developer ID and notarises the empty tree | none | yes: each row of section 11 (the socket in the group's container from three sandboxed apps; one core from Launch Services and the lock; the peer check; the Keychain item refused to an app; a notification's click and buttons with the core running and not, and the app brought forward; Open at Login through `SMAppService.mainApp`; the nested apps in Spotlight, the Apps view and the Dock; `WKWebView` with and without `network.client`; Sparkle replacing the tree; the same on a release-signed build; translocation; the MCP tool from a terminal), written back into the design; the launchd agent measured only if row 1 fails | Opus |
| 7C | **The wire's frame, and one slice** (merged 2026-12-30: `cera-wire`, `cera_core::remote`, `cera-client`, `cera-dev serve` and `wire`; ARCHITECTURE.md, "The wire") | none (the frame every Mac row stands on) | new `shared/cera-wire/` (frames with a JSON head and a tail of bytes, hello and the build, a view's subscription with snapshot, changes and the snapshot again when behind, the one command message, routing to an app), new `shared/cera-core/src/remote.rs` and `remote/` (the service on a Unix socket, as `mcp::server`), new `shared/cera-client/` (no UniFFI yet), `cera-dev` speaking the wire; one slice end to end: the accounts and their standing, the sidebar's places with counts, Mark as Read; `tests/core/remote.rs`, `tests/core/guard.rs` (three clients ask what one window does; a reconnect asks nothing; a feed reads the store only; a held start asks nothing) | none | no (Linux, the gate) | Opus |
| 7D | **What GNOME's windows decide, into the core** (merged 2026-12-30: Mail's triage and its Undo, the selection after a move, a message's flight, the list's filter and order, `composer.json`, Go To's people, as `cera_core::triage`, `sending::flights`, `list_views`, `composer::remembered`, `one_list::people`) | none new (the rows stay Built on GNOME; checked again on the GNOME VM) | an inventory of every rule and kept state in `linux/cera/src` that is not drawing (a window's Undo and its ten minutes in `triage.rs`, the selection after a move, a message's flight in `sending.rs`, the mailbox's filter and order kept by `finding.rs`, `composer.json`, what `one_list.rs` gathers), each moved into `cera-core` with its test or named as drawing in the package's report; no behaviour changes | none | no (the GNOME VM, to see nothing changed) | Opus |

Why first, and together: each settles something everything later rests on, and they share no file. 7A and 7B are the
only packages that may change the design. 7D is sized by its inventory, which comes first in it: if it finds more
than a package holds, the rest is cut into wave 8 beside the window that needs it.

**What GNOME's windows still decide, moved with the package that needs it** (7D's inventory, 2026-12-30; each
package moves these into the core first, with tests and no behaviour change, before its Swift):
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
- *10A, left:* the search field with Go To's list under it (search over the wire, `search-messages` served); the
  Move to…, Label As… and Snooze… pickers (dimmed now); Mark All as Read and Empty; the chips drawn as chips; account
  sections as text headings; the merged places' disclosure only on hover and focus; Mail's `Looking.classify` for the
  viewer windows (with 10B). With 10B, as a package of its own or beside it.
- *10A, 10C, 10D* (from 9C): each shows the message, reply or event its app is routed to (`Route::Message`,
  `Route::Reply`, `Route::Event`, carried in the app's `place`).
- *10B* (from 9D): Show Mail in a person's Go To level (with MD's `act:show-mail`).
- *10D* (from 9D): an event's Open, answers, Duplicate, Email Attendees and New Event With… in Go To, the calendars'
  show and hide rows, and the grid's selection for Go To.
- *10D, 10E* (from 8B): each window's package adds its commands to `cera_core::mac_menus::SERVED` (Mail's triage is
  there); menu items titled only for what is selected (Accept, Maybe and Decline; Show All Calendars; New Booking
  Page) are left out until their window comes. *10B, 10C:* the notices as list rows.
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
- *The Mac's Calendar, left from 10D* (merged 2026-12-30, wire protocol 15, `cera_core::calendar_window`): Settings'
  Secondary Time Zone and Default Calendar pickers on `cera_core::zone_picker` (MG2).

### Wave 8: the core process and the apps' frame (5 packages; 8A first, then 8B, 8C and 8E at once; 8D any time)

| ID | Package | Rows | Main files | Proton API Cera lacks | VM | Model |
|---|---|---|---|---|---|---|
| 8A | **`cera-bridge` and the core process** (merged 2026-12-30: UniFFI bridge, the real core process, wire protocol 2 with sign-in, `cera_core::running`; lab account A signed in on test VM 2 as "Proton Mail for macOS") | Sign in through Proton's page (the core's side); A locked keyring at the start (the Keychain's side); Run in Background / Keep Running in the Background | new `shared/cera-bridge/` (UniFFI over `cera-core` and `remote`: the Keychain, the folders, opening a URL, the clock, the peer's check as foreign traits), `mac/CoreBridge/` (the generated Swift's module, Swift 5's checking), `mac/Core/` (the lock and the one instance, the socket, the Keychain in the core's own group with the locked lessons, the stores in its own container, the start held after three unclean ends, Keep Running in the Background, Quit Cera, Open at Login's switch) | none | yes | Opus |
| 8B | **`cera-client` for Swift, and the apps' model** (merged 2026-12-30: UniFFI `AppClient`, wire protocol 4 with the core's `Pages` and `Menus` views, each app's first window, sign-in, the states) | Sign-in waiting page; An account already in Cera; Add an account; An account Proton signs out shown at once; Window-level notices; Empty, loading, offline and error states | `shared/cera-client/` gains UniFFI (views with a listener each, reads, commands, Go To, routed commands), `mac/ClientBridge/`, `mac/Shared/Client/` (the connection, starting the core, hello, "Starting Cera…", "Reconnecting…", the build refused and the restart, another copy named), `mac/Shared/States/`, `mac/Shared/SignIn/`, each app's `App.swift` (scenes, the menus' frame read from the core's command tables, the Dock menu); a first window in each app showing its accounts | none | yes (the lab accounts' web sessions in the VM's browser) | Opus |
| 8C | **Agents can look: the MCP server on the Mac** (merged 2026-12-30: `mcp::server` on `mcp.sock`, `Cera --mcp` opens the core, `Look`, `Shown` and `Drawn` at wire protocol 3, a window drawn by its own app) | Cera for AI agents on the Mac; AI agents look at Cera itself | the core's `mcp::server` started by the core process on `mcp.sock` in the group's container, the stdio tool in the bundle, `mcp::server::Host` over the wire (each app says its windows and draws one when asked) | none | yes | Sonnet |
| 8D | **The icons** (merged 2026-12-30: `mac/Icons/`) | App icon choice (the Mac's part); The Dev build's own icon | new `mac/make-icons.py` (from `linux/packaging/icons/draw.py`: Ivory in the rounded square, the default in light and dark, for Cera Mail, Cera Calendar and Cera Contacts, and the core's mark for notifications; Icon Composer documents and an asset catalogue each; the Dev build's blue dot), the menu bar item's template images from the symbolic icon and its states | none | build Mac; the VM to look | Sonnet |
| 8E | **A release-signed frame** (merged 2026-12-30: `ci/release.sh build --mac` makes a notarised `cera-VERSION-BUILD-arm64.dmg` on the build Mac; installed from it on test VM 1 and signed in; `publish` takes it only with `--mac`) | none (the release) | `mac/release.sh`, `mac/release-profile.py` (Developer ID profiles for the core's Keychain group and notification entitlements), the disk image, `ci/release.sh build` calling the Mac's part on the build Mac; the notarised build of wave 8's frame installed from the disk image on the VM and signed in | none | build Mac; the VM to install | Sonnet |

8A opens the wave, since the core process is the bridge's first user and everything else connects to it. Overlap: 8A
is `shared/cera-bridge` and `mac/Core/`; 8B `shared/cera-client` and `mac/Shared/`; 8C the core's `mcp` and a folder
of `mac/Core/`; 8D `mac/make-icons.py` and the asset folders; 8E `mac/release.sh` and `ci/`.

### Wave 9: what every app needs (4 packages, at once)

Each brings its own messages through the wire with its Swift.

| ID | Package | Rows | Main files | Proton API Cera lacks | VM | Model |
|---|---|---|---|---|---|---|
| 9A | **Settings and accounts** (merged 2026-12-30: the Settings scene in all three apps, its seven tabs from the core's catalog `cera_core::settings_page`; Proton's settings one write per changed value, a refusal shown; Sign Out asks; account labels and tints; Open at Login offered once and in General; Keep Running and AI Agents in Settings; the Notifications page telling the running notices, the permission asked once; `undo`; the guard's word to every app; wire protocol 8) | Settings, one set of settings; Cera's own settings kept; Proton's settings read from and written to Proton; Sign an account out; Sign Out asks; Account labels; Open at Login offered once; Undo of the last action; the request guard's word | `mac/Shared/Settings/` (the pages from the core's catalog, `settings_rows`, as the maintainer settles decision 6), `mac/Shared/Settings/Accounts/` | none | yes | Sonnet |
| 9B | **The menu bar item** (merged 2026-12-30: `remote::menu_bar` from the core's `Summary`, each row routed and its app opened, wire protocol 5's routes, Show in Menu Bar and the next event's title as settings) | Tray or menu bar item, running with no window; the menu's rows; the icon's states; Show in Menu Bar; Next event's title in the bar | `mac/Core/MenuBar/` (from the core's `Summary`, each row routed, the app opened by the core) | none | yes | Sonnet |
| 9C | **Notifications** (merged 2026-12-30: every notice's words, buttons and route the core's, `notify::notice`, GNOME's too; posted by the core process, a contact's picture for mail, reminders handed to macOS 24 hours ahead and time-sensitive, the lock screen's words alone when previews are hidden; Archive, Mark as Read, Snooze and the answers done with no app open; notices kept after a quit; wire protocol 7 with `Route::Reply`; no request of its own) | Notifications posted, withdrawn, opening the right place; Notification content hidden on the lock screen; the reminders scheduled ahead | `mac/Core/Notifications/` (categories and actions, the communication notification, time-sensitive reminders, clicks routed, an answer with the core not running) | none | yes (a lab message sent between the two accounts, a lab event's reminder) | Opus |
| 9D | **Go To on the Mac** (merged 2026-12-30: Go To served by the core over wire protocol 6, `remote/goto.rs`, one session per app and what one learns the others have at once; `goto::order`, `goto::learned`, `one_list` and `calendar::found` moved into the core, GNOME unchanged; the Swift card in `mac/Shared/GoTo/`; Help's Keyboard Shortcuts read from the menus; `forget-go-to`; the rows that need a selection or a window wait for 10A, 10B and 10D) | Go To across Mail, Calendar and Contacts, one list; Go To's commands act on the selection; Go To's message mode; A person's, an event's and a message's actions; Move to… and Label As…; Forget What Go To Has Learned; Keyboard shortcuts list | `mac/Shared/GoTo/` (the card on ⌘K, levels, routed acts with the activation yielded), `mac/Shared/Shortcuts/` (Help ▸ Keyboard Shortcuts, read from the menus as Vox Nubis's) | none | yes | Opus, brief quotes DESIGN.md "What Go To is for, and its rules" and its test |

Why together: each is in its own folder, and each later window needs all four.

### Wave 10: the three apps' windows (7 packages; 10A first in Cera Mail, then 10B and 10C; 10D then 10E in Cera Calendar; 10F any time; 10G last)

Each window's package carries its share of the wire, which is why Mail and Calendar are two packages each where the
first plan had one.

| ID | Package | Rows | Main files | Proton API Cera lacks | VM | Model |
|---|---|---|---|---|---|---|
| 10A | **Mail: the sidebar, the list and triage** (merged 2026-12-30: `cera_core::mail_window`, wire protocol 11 with `View::Mailbox`, `Select`, `Follow`, `More` and `Windows`; the list an `NSTableView`, measured against SwiftUI's `List` on 5,000 rows; the core process's event loop paced by the apps' windows) | The Mail rows of docs/parity.md for the sidebar, the list, triage, search and the viewer windows (mac.md 3.1) | `mac/Mail/Viewer/` (sidebar, list, the Mailbox menu, swipes and hover, the search field with Go To's list under it); first of all the list's own check: 5,000 rows taking changes in SwiftUI's `List`, else `NSTableView` (mac-process-model.md, 3) | none | yes | Opus, brief quotes Go To's rules for the search field |
| 10B | **Mail: the conversation** (merged 2026-12-30: the conversation read over the wire, protocol 14, its words in the core; a card's Reply, Reply All and Forward by the message's id; a draft's row opens in the composer) | The reading rows (mac.md 3.1): the conversation, the body, the lock and shield, attachments and Quick Look, the person inspector, a conversation in its own window | `mac/Mail/Conversation/` (`WKWebView` and its scheme served through the wire, the rule list, the Message menu, the toolbar's order) | none | yes | Opus |
| 10B2 | **Mail: the inline reply** (merged 2026-12-30: the card at the newest end, folded fields and Pop Out handing over the live session, the bottom bar, one reply per conversation, `reply_in_window` followed, a Drafts row edited in the pane; protocol 17) | The inline reply hosting 10C's composer view: a host for `ComposerModel` in place of its window, so a gone composer removes the card; the fields folded to one line with Pop Out; the bottom bar with Send and Schedule Send, Attach, Password and Expiration; Pop Out handing the open session to a window without opening it again; one reply per conversation, kept while another shows, at the newest end; following the core's `reply_in_window`; a Drafts row edited in the pane in the same card (maintainer, 2026-12-29) | `mac/Mail/Composer/`, `mac/Mail/Conversation/` | none | yes | Sonnet |
| 10C | **The composer** (merged 2026-12-30: the core's composer rules with GNOME reading them, protocol 13, a window per message on `NSTextView` over the core's lines, the Discard group as decided, Undo Send and schedules at the sidebar's foot, Cera Mail's File menu) | The composer's rows (mac.md 3.2) | `mac/Mail/Composer/` (`NSTextView` over the core's document model crossing at the save pace, tokens, From, Send with Undo Send, Schedule Send, Password, Expiration, attachments, inline reply) | none | yes | Opus |
| 10D | **Calendar: seeing** (merged 2026-12-30: the sidebar, Day to Year, Search Events and Go To over wire protocol 15, `cera_core::calendar_window` with GNOME reading the same words; Month on `lay_out_month`, Soft's tints; the File menu) | The Calendar rows for the sidebar, the views, search and the secondary time zone (mac.md 3.3) | `mac/Calendar/` (sidebar, the grid as an `NSView` drawing the core's layout with accessibility elements, the View menu) | none | yes | Opus |
| 10E | **Calendar: making, changing and invitations** (merged 2026-12-31 in part, wire protocol 18, `remote::calendar_edit`, `calendar_edits` and `calendar_pane` with GNOME reading them: the card and inspector, the new event's card, drags in Day and Week, Edit, Duplicate, Join, Delete and Undo, telling people with Undo, the series question, the invitee's copy on the card; the rest is 10E2) | The Calendar rows for events, Quick Event, invitations and the sheets (mac.md 3.3) | `mac/Calendar/Event/` (popover, inspector, drags, the Event menu, Share Calendar, subscriptions, holidays) | none | yes | Opus |
| 10E2 | **Calendar: the rest of making** (merged 2026-12-31, wire protocol 21: `cera_core::calendar_sheets` and `remote::calendar_sheet` with GNOME's dialogs reading the same words: New Calendar, Subscribe, Add Holidays, Calendar Settings, Import, Export, Delete Calendar…; `.ics` and `webcal:` in Cera Calendar's Info.plist; the ⌃⌥-arrow moves held into one change, `calendar_edits::NUDGE_REST`; Copy and Paste of events, `calendar_edits::paste_when`; the event open in Go To's facts and the Event menu's answers; the week's heads on one line, ⌘, each time) | | `mac/Calendar/` | none | yes | Opus |
| 10E3 | **Calendar: the rest of making, part 3** (merged 2026-12-31, wire protocol 23: Share Calendar's sheet; the Invitations popover with its answers, Show Invitation, Show Message and Email Attendees…; the inspector's sub-pages (time zone, Repeat and Custom…, people and reminders); "Up next today" in Day; the keyboard's empty time with Return and Paste; drags from the top edge, in the all-day row and in Month; the card's More…; the move keys' ghost; ⌘I for Calendar Settings; the lists drawing `InviteName`; Go To's rows for the event in view; a held change drawn on the card; SDK patch 0030, a file the SDK writes in the Mac's sandbox keeping the system's quarantine) | | `mac/Calendar/` | none | yes | Opus |
| 10F | **The Contacts app** (merged 2026-12-30 in two parts: 10F the window, the form, delete, groups and Undo, wire protocols 9 and 10; 10F2 import and export, duplicates and merge, Share, Encryption, the paste box, the list's pictures, Go To over Contacts, Save Contacts In, protocol 12) | The Contacts rows (mac.md 3.4) | `mac/Contacts/` (sidebar, list, card, Edit, groups, keys, photos, vCard) | none | yes | Sonnet |
| 10G | **Between the apps** (merged 2026-12-31 in part, wire protocol 24: the person popover as a Go To session at a person's level, `GoTo::OpenPerson`, on a sender, a recipient and an event's people; `person_card::read_across` and `said` and `calendar::invitees` moved into the core, GNOME reading them; New Event With… carrying the account met in; New Event from Message… as `CalendarRequest::FromMessage`; the contact card's New Message in Cera Mail, New Event With… in Cera Calendar, Add to Contacts… filled in; `mac_menus::CARD_ACTS`) | | `mac/Shared/Person/` | none | yes | Opus |
| 10G2 | **Between the apps, the rest** (merged 2026-12-31, wire protocol 25: drops' meanings, an event's file name and which files are pictures moved into `cera_core::drag`, GNOME reading them; the drag message (what a drag carries, a file's bytes when asked, what a drop would do, the drop); the pasteboard type `dev.hviid.cera.items` holding kind, account and key alone; messages out as `.eml` and events as `.ics` by file promise, drops on the composer, contacts onto the grid and the composer's fields, Contacts' `.vcf` and text both ways, the drop line at the window's foot; the popover on the composer's tokens; Add to Existing Contact…; Contacts' rows no longer overlapping) | | `mac/Shared/Drag/` | none | yes | Opus |
| 10G3 | **Mail's invitation as a calendar card on the Mac** (merged 2026-12-31, wire protocol 26: `cera_core::invitation_card` holding GNOME's card's words, GNOME reading them; the card view with answer, settle, undo and remove; drawn in Cera Mail's conversation with the day strip, the answers as one control with Undo, Try Again, Remove from Calendar, Show in Calendar) | | `mac/Mail/Conversation/` | none | yes | Sonnet |

10G comes last in the wave, once the windows have the views it links. The Mac's window switcher in each sidebar
(the review `docs/design/review-finding-the-windows.md`, change 5) waits on mac-process-model.md's decision 12.

### Wave 11: the release (3 packages, at once)

| ID | Package | Rows | Main files | Proton API Cera lacks | VM | Model |
|---|---|---|---|---|---|---|
| 11A | **Sparkle and the restart** (merged 2026-12-31: Sparkle in the core replacing the outer bundle, proved in a Dev build on test VM 2; the notice and the menu bar row; `update_restart` holding for a message on its way or an editor open, the apps reopened after; Get Beta Versions as Sparkle's beta channel; `ci/sign-mac-update.sh`, the appcast in `site/build.py`, `SPARKLE = True`) | Get Beta Versions; A running Cera restarts as the new version after an update | `mac/Core/Updates/` | none | yes | Opus |
| 11B | **The cask** (merged 2026-12-31: `on_macos` in both casks, one `app "Cera Mail.app"`, `uninstall quit:` for the four bundle ids, `zap` by exact names, `--mac-sha256` and `--keep-mac-of`; installed, upgraded four ways and zapped on test VM 2) | none (the release) | `ci/cask.py` | none | yes | Sonnet |
| 11C | **The Mac's own integration** (merged 2026-12-31, wire protocol 20: `mailto:` and `.vcf` opened through the core, never offered as default; Shortcuts for New Message, New Event, New Contact and Find Contact; Calendar's Show Accounts Focus filter, in memory only; Spotlight opt-in per kind from the store alone; every Mac key reachable on a Danish keyboard, `keymap::danish_mac_reaches`) | Default app for `mailto:`, `.ics`, `.vcf`; Shortcuts and Focus filters; Desktop search (Spotlight, opt-in); Keys follow the keyboard's layout (Danish) | `mac/Core/Spotlight/`, App Intents | none | yes | Sonnet |

Later, after the first release: the Mac's catch-up waves below (MP for the system's calendars and contacts and the
local CalDAV and CardDAV server, MI for booking pages, MR for Share and Services and the Dock's date).

### After the first release: the Mac catches up (planned 2026-12-31)

Every feature built on GNOME is approved for the Mac too (maintainer, 2026-12-31), and none goes before the first
release. A pass over docs/parity.md (2026-12-31) found 130 rows where the Mac is behind: 12 whose status is stale
(the Mac has it), 13 waiting only on a VM check, and 105 real gaps, 63 of them named only by a "left" line of a merged
package above and 42 by nothing. These packages build them; each takes the "left" lines it covers, so those leave
this file when it merges, and the VM checks of the windows it touches. Nothing in Swift decides: where GNOME's window
still decides a rule, it moves into the core first, GNOME unchanged. MC and MD quote DESIGN.md, "What Go To is for,
and its rules", and its test. Sizes: S about 10B2, M about 10E2, L about 10A or 10F. 10G's leftovers are 10G2, before
the beta.

| ID | Package | Rows (docs/parity.md) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|
| MA | **Mail's sidebar, completed** (merged 2026-12-31, wire protocol 27: `cera_core::place_menus` holding the sidebar's menus and words, GNOME reading them; `cera_core::favorites`, the rule and its file, with `go-to-favorite-1` to `9` on ⌘1 to ⌘9; the Next event row from the core; the Mac's row menus and sheets, Colour as GNOME's, the account's problem mark, foot lines with Undo; docs/parity.md's Mac column checked against the code, 273 rows) | | `mac/Mail/Viewer/` | none | yes | Sonnet |
| MR2 | **The frame, the rest** (left by MR) | Go To from anywhere on the Mac (a global hotkey set in Settings, off by default, no key of Cera's own: docs/shortcuts.md); Cera in other apps' Share menu (a new target in `mac/project.yml`) and Services; Calendar's Dock date while the app is not running (a Dock tile plug-in); the restored Mail conversation's row selected in the list; which windows were open, restored | `mac/Core/CoreApp.swift`, `mac/Shared/Frame/`, `mac/project.yml`, a Settings row | MG3 | M | Sonnet, high |
| MH | **Calendar's grid, completed** (merged 2026-12-31, wire protocol 28: the zoom of the hours served by the core, `cera_wire::zoom`, ⌃⌘+, ⌃⌘− and ⌃⌘0 and pinch; Refresh on ⌥⌘R as GNOME's; tiles' heights and lines from the core; the Maybe, unanswered, declined, waiting and refused marks; ⌥⌘-click Show Only; dates in the person's language, `DateWords`, GNOME following its locale too) | | `mac/Calendar/` | none | yes | Sonnet |
| MP2 | **The system's calendars on the Mac** (left by MP, merged 2027-01-01; started 2027-01-01, wire protocol 49) | The mirror of Proton's events into a calendar of EventKit's local source ("On My Mac"), taken by its kind only, and Calendars from the System, with GNOME's 5E and 6H guards. MP's spike (docs/design/system-calendars.md, "On the Mac"): Swift gives EventKit's records, the bridge writes and reads iCalendar, a deleted occurrence is found by expanding the rule, the copy's mark kept in a mapping file | `mac/Core/SystemCalendars/`, `shared/cera-bridge/`; core `calendar::from_system`, `calendar::mirror` | MP | L | Opus, high |
| MK | **Areas, states and accessibility**, split (2027-01-01) into FM3 (the shared states and keyboard between the areas), FM1 (Mail's windows) and FM2 (Calendar's and Contacts'), the packages that already touch those windows ("The found work's next waves") | | | | | |

| MM | **Drag and drop, the rest** (left by 10G2, 2026-12-31; started 2027-01-01, wire protocol 48) | An event dragged onto a calendar row (`drag::event_onto`, `EventDragged.own_copy`); Mail's rows onto the sidebar's places; the inspector's Add People; a ghost on the grid while contacts hover; a count on Contacts' drags; a message's head and an attachment card dragged out; the refusal's words while files hover over Contacts and Calendar; tokens dragged between fields; spring-loading; the copy and move modifiers; New Message as a drop target once the Mail window has that button | `mac/Shared/Drag/` and each window's drop targets | MB, ME | M | Sonnet, high |

Waves: **P1** MP2 (MA, MH, MC, MG1 and MP merged); **P2** MR2 (MI, MB, MD, MB2, MG2, MI2, MR, MV and MG3 merged) (each after the P1 package that owns its files); **P3**
(ME and MF merged); **P4** MM (started); **P5** MK, now split into FM3, FM1 and FM2 ("The found work's next waves").

**Wire protocol numbers reserved** (the `orchestrate` skill): MI 32, MG1 33, MF 34, GD 35, MB 36, MD 37, GT 38,
MB2 39, MG2 40, MI2 41, ME 42, MR 43, MV 44, MG3 45 and MP 46 (unused), MR2 47, MM 48, MP2 49 (reserved); the next free is 50.

**Designed on both platforms, built on neither** (planned 2026-12-31 by the same pass): Insert Free Times in the
composer (out of 10G, 2026-12-31: the core's rule first). Recent Mail and Upcoming Events on the contact card are
built on both (MI2, `cera_core::person_lists`, the lists GNOME's person pane reads too). Built on GNOME by GD (merged 2027-01-01), the core's
rules first (`cera_core::mail_window::list_subtitle` and `several_selected`, `cera_core::lock`,
`cera_core::person_pane`): the list header, "3 Messages Selected" with its actions, the lock's words and popover with
Trust This Key, the Proton badge and the person pane; the Mac draws them from the same rules: the list header and
"3 Messages Selected" with MB2, the lock, the badge and the person pane with ME. Favorites' rule is the core's
(`cera_core::favorites`), built on the Mac (MA, MB2); GNOME reads it and does not decide it again.

### Order in one line

7A, 7B, 7C and 7D; then 8A, then 8B, 8C and 8E (8D beside them); then 9A to 9D; then 10A, then 10B and 10C, 10D then
10E, 10F, and 10G last; then 11A to 11C.

**The build Mac kept clean** (maintainer, 2026-12-31): the build Mac is the maintainer's work computer; it compiles,
signs and notarises, and nothing of Cera's is installed, started or left findable there (the rules: mac-brief.md, the
`orchestrate` skill, "The machine"; built 2027-01-01: `dev-app.sh` builds only, `ci/mac.sh drop`, `trim` and `audit
[--clean]`). Left: on the next release build, see that no `CeraMail-*` folder comes back in Xcode's DerivedData (the
archive now builds into `mac/build.noindex/ReleaseData`). Not chosen: a separate macOS user for building (the
maintainer, 2026-12-31: no). Considered by the maintainer: a build VM just for building.

**The first Mac beta is out:** 2.5.0 (build 202612312139), published on beta with GNOME's from one build
(2026-12-31), after its checks on a GNOME VM (tarball and Flatpak) and Mac test VM 1 (the notarised disk image).

## Releases: build once, publish the same files (approved)

Approved by the maintainer on 2026-12-25 for Vox Nubis, Verso and Cera; Cera's first release is built this way from
the start, with no release or Pages workflow ever added. Vox Nubis's 2.0.0 went out this way on 2026-12-25 and is the
worked example (`~/developer/Private/vox-nubis`: `ci/release.sh` with `build`, `builds`, `publish BUILD beta|stable`
and `vm`; ARCHITECTURE.md "Releases"; AGENTS.md "Versioning"; its `release` skill; `ci/cask.py`;
`mac/release-profile.py`; `docs/releases/`). The pattern:
- **A build is made once,** locally, from a clean worktree of a commit: Linux's packages here, the Mac's signed and
  notarized disk image on the Mac, in parallel. It lands in `target/builds/<version>-<build>/` with a manifest (commit,
  version, build number) and every file's sha256. Most builds are never published; the lab and the test VMs run them.
- **Publishing puts one build's files, byte for byte,** on beta and later on stable, with `gh`: nothing is built for a
  channel, so stable is exactly what beta tested. Sparkle's signature is made at publishing.
- **A version and a build number, nothing else:** "1.0.0 (build 202701051230)" in About, `--version`, Sparkle's window
  and the files' names; no "beta.N", no channel in the app. The build number is the build's UTC time to the minute. A
  beta is tag `vX.Y.Z-build.<build>` as a pre-release; stable is tag `vX.Y.Z` on the same commit, the same files,
  marked Latest. Casks carry `version "X.Y.Z,BUILD"`; the appcast has the build as `sparkle:version` and the version as
  `shortVersionString`, with the beta channel on beta items only.
- **A stable release's notes** are the story the maintainer approved, committed as `docs/releases/X.Y.Z.md` on develop
  before publishing; a beta's come from the commit subjects. The build's commit must be on the remote's `develop`.
- **The page and the feed** are pushed to a `gh-pages` branch by the publish (GitHub Pages from that branch).
- **GitHub keeps `ci.yml` alone** (pull requests from others, a weekly run against Proton's changes, if any).
- **On an update,** a running Cera restarts as the new version in the same mode (window or background), after what is
  in progress (a send, an editor open); one that was not running is not started. Built for Homebrew on Linux
  (`cera --restart-for-update`, 2026-12-28; ARCHITECTURE.md, "Restarting for an update"). Left: the Flatpak (the
  portal's update monitor and `Spawn`, as Vox Nubis does), the Mac (Sparkle and the cask's `uninstall quit:`), and the
  first upgrade from 1.1.0, which cannot be asked and must be restarted by hand once.
- **Provisioning profiles** are copied into `~/Library/Developer/Xcode/UserData/Provisioning Profiles` on the Mac and
  named by UUID, never installed by opening them.
- No Linux aarch64 builds unless a need shows.
- **Built for Linux (2026-12-26):** `ci/release.sh` (build, builds, vm, publish beta|stable), `ci/version.sh`,
  `ci/cask.py` (the `cera@beta` and `cera` casks, Linux's part alone), `linux/packaging/` (the tarball, its launcher,
  the desktop entry, the AppStream metadata, the license notices), `cera --version` and About from
  `cera_core::product`; the `release` skill. Cera's deploy key is on the tap (`cera-release`, the `TAP_DEPLOY_KEY`
  secret). The Flatpak bundle beside the tarball (4D). The page at `jakob.hviid.phd/cera` (`site/`, DESIGN.md, "The
  website"), built from the releases and pushed to `gh-pages` by `ci/release.sh page` and at the end of every publish
  (2026-12-28). Left for the page: GitHub Pages turned on for the repository once `gh-pages` exists (Settings, Pages,
  the branch `gh-pages`, as Vox Nubis's); its pictures of Mail (`linux-mail`: the merged inbox beside an open
  conversation), Contacts (`linux-contacts`: two accounts' contacts, a card open) and search (`linux-search`: results
  from this computer and from Proton), taken on the lab VM at 2x with no address showing, and `-dark` twins. Left: the packaging matrix on other distributions (Vox Nubis's `lab/packaging/`); a running
  Cera restarting as the new version after an upgrade; the Mac's disk image, Sparkle and its feed with the Mac app.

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

- `accounts::proton_ending_the_session_is_told_and_the_account_kept` panicked "failed to create core context" (the
  SDK's `test_context.rs:240`) in MF's merge gate (2027-01-01), on a tree that did not touch it: likely a resource
  limit under load (EAGAIN, the memory lock); the error's cause should be printed to know.
- `guard::the_calendar_apps_changes_ask_what_gnomes_window_asks` failed 1 of 9 under load after GT (2027-01-01), and
  `guard::the_calendar_apps_move_keys_copy_and_paste_ask_what_gnomes_window_asks` twice in MG2's gate (6 against 1; its
  two key presses 100 ms apart): the core process's calendar reads are not counted yet ("Request tests: what is left").
- `cera-dev` panicked "task 64 was cancelled" after `update-event` once (2026-12-29, an agent's run): looked at on
  2026-12-30, not reproduced offline, and no join of a task in Cera's path; needs the panic's backtrace from the next
  time (`RUST_BACKTRACE=1`).

## To decide with the maintainer

- **Faster builds and less disk, without sweeping** (a suggestion, 2027-01-01; not approved, no package; nothing in
  `tools/agents/` changes until it is). Measured that day: a busy worktree's `target/` (nano, 41 GB: 21 GB
  `debug/build`, 21 GB `debug/incremental`) held no stale builds; all of it was built within 40 minutes of one gate (16
  units of `cera-core`, 5 of `openssl-sys`, all in use), because the gate's six commands each resolve a different set
  of packages, features and profiles. A time-based sweep (`cargo sweep`) would free almost nothing and delete what the
  next gate rebuilds. The real waste: `worktree.sh take` and `release` both delete `target/`, so every task starts
  from a clean build (about 7 minutes and 15 GB, plus the gate's variants). Build output was about 280 GB of /var's
  784 GB used (147 GB free). The shape: each worktree's `target/` is a warm cache, live units are never deleted, and
  every cargo run in a worktree uses the same settings so units are reused, not duplicated. Steps, in order, each
  measured:
  1. Spare worktrees keep their builds: `take` and `release` stop deleting `target/`, so a new branch from develop
     rebuilds only what changed. The disk rule in `release`: below 100 GB free, delete the oldest spare's
     `target/debug/incremental` first (half the size, cheap to make again; dependency builds stay), and only then
     that spare's whole `target/`.
  2. One build environment for all: `gate.sh:52`, AGENTS.md's line for agents and `ci/release.sh:61` each set the
     linker and CC variables differently; one variable apart, they invalidate each other's units (OpenSSL's build
     script reruns on a CC change). First test whether it happens (a gate, then an agent's `cargo test`: does it
     recompile?), then put the settings in one place all three read.
  3. The gate's GTK step runs `cargo test -p cera --bin cera`, which selects one package and resolves shared
     dependencies' features differently, building some twice; `cargo test --workspace --bin cera` runs the same tests
     on the workspace's units. One line.
  4. mold only if measured: time relinking the test binaries after a small change; if linking is a real share of the
     gate, install mold in `cera`, `cera-2` and `cera-3` and add it to step 2's settings. Flatpak impact: the Flatpak
     builds in its own container with the default linker; verify before adopting.
  Left out on purpose: one target folder shared by the worktrees (agents would wait on each other's build locks),
  sccache (measured and not taken: about a minute saved), cargo-hakari (unifies features but adds a generated crate to
  keep), time-based sweeping. Steps 1 and 3 only prevent rebuilds; step 2 costs one rebuild per worktree when it
  lands. What is measured goes into the `orchestrate` skill's "The machine".

- **Rust on the build Mac** (7A, 2026-12-30): rustup's stable there is 1.99.1 against the toolbox's 1.100.1, and
  clippy 1.99 flags `async_trait`'s code, so `mac/build-rust.sh clippy` uses Homebrew's newer Rust. Update rustup on
  the Mac (`rustup update stable`), or keep it so.
- **The Mac's Apps view shows Cera Mail alone** (7B, 2026-12-30, mac-process-model.md decision 2): its search,
  Spotlight and the Dock find all three apps, but the Apps view's grid shows only Cera Mail, since Calendar and
  Contacts are nested in its bundle. Keep the nesting, or install three bundles side by side.
- **A preview line in Relaxed rows (DESIGN.md, "The list").** Proton's list carries no snippet (bodies are
  end-to-end encrypted), and only a message whose body the store already holds could show one, so a preview would be on
  some rows and not others, or would fetch bodies for it, which the request rule forbids. Left out; to decide whether
  to show one where the store holds the body.

- **Caching (docs/design/caching.md), two answers.** (1) The contacts' fill uses Proton's export
  (`contacts/v4/contacts/export`, fifty cards a request), which the web app calls only when the person exports:
  fifty times fewer requests than opening each card, so chosen over one request per contact (built; to confirm).
  (2) Step 3 widens the calendar's start-up fill from the mini month's six weeks to fifteen months (32 requests a
  calendar at most, once): "the weeks around today" read widely (built, as a smaller step than "Searching every
  week of the calendar" below; to confirm).

- **Searching every week of the calendar.** Calendar search reads the weeks already looked at, because Proton cannot
  search events on its server (they are sealed; DESIGN.md, "The Calendar window", Search). The web calendar answers by
  downloading and indexing every event once on the computer. Cera could offer that as a deliberate "Search Every Week"
  that says how many events it will load (one request for the count, then about one per hundred events, never
  automatic), after which a search finds events in weeks nobody has opened. Not built: it asks Proton more than the
  person's own looking would, so it needs the maintainer's word.
- Whether Cera locks itself (drops keys) when the screen locks.
- **The Mac plan (M3):** `docs/design/mac-process-model.md`, written 2026-12-29 on the maintainer's decision of three
  apps and reviewed the same day: one core process (an app with no Dock icon, started through Launch Services) owning
  every session, store and request, three apps as its clients each with its own Dock icon. Its fourteen decisions were
  settled by the maintainer on 2026-12-29 (its section 10); what is left to decide is taste inside a window, the four
  questions in `docs/design/mac.md`, section 7.
- The app ID: `dev.hviid.Cera`, with the windows as actions.
- The design (begun 2026-12-26): a Mac and a GNOME designer write `docs/design/mac.md` and `docs/design/gnome.md`
  apart, a third reconciles them into DESIGN.md and `docs/parity.md`, and the questions of taste come to the
  maintainer. Direction: on the Mac, Apple's Calendar and Contacts mirrored, Mail modern and open; GNOME native, the
  Mac's way where GNOME has none; every feature on both. Reconciled the same day (DESIGN.md, docs/parity.md).
  Settled by the maintainer then: no single-letter keys; Go To is Vox Nubis's palette with commands on the selection,
  Move to… a searchable picker on ⇧⌘M and Ctrl+Shift+M, and triage by keyboard a first aim. Then the rest: Writing
  Tools in the Mac composer, Spotlight opt-in, Smart Mailboxes not planned (allowed by the rules, far down the maintainer's list), an
  event's line naming its message, quick entry in English and Danish first, the Mac's Dock icon staying, "Groups".
- **Calendars filled whole, what is left** (built 2026-12-28; ARCHITECTURE.md, "Filled whole"): checked on the GNOME VM
  with the lab accounts only at their small size (the IDs listed once a calendar and nothing asked on a restart; an
  event made elsewhere seven months back found by the search after the calendar's timer brought it in; the foot's note), so
  the paced walk over years of events and the "n of N" note are seen only against the fake Proton (`CALENDAR_WHOLE`);
  to see on a large calendar at the beta. The Mac's note and fill (M3; `Filled::says` is the core's). A calendar
  shown while a fill runs waits for that pass to end, since one calendar is filled at a time.
- A selection spanning accounts in Move to… and Label As… (the maintainer, 2026-12-28; DESIGN.md, "Go To and the
  keyboard"): a name any selected account has is offered, made first where an account lacks it, the row saying "new
  in Work". To build with 4A (today only names every account has are offered).
- Request Read Receipt in the composer (DESIGN.md, "The composer"): Proton's SDK saves every draft with no flags, so
  it needs a patch (a receipt flag carried on the draft into its save, read back from the message's flags as a draft
  opens; about three SDK files and the save's queued form). The maintainer's choice (2026-12-28): Cera carries the
  patch, offered to Proton later, built in wave 4 or 5 beside other composer work.
- The sender's public key shown as a chip like any file (decided by the agent building it, 2026-12-27): it is a file
  the recipient gets, it counts towards Proton's limits and Send waits for its upload, so it is shown, its × the same
  as taking the menu's check off. Proton's web app attaches it at the send and shows nothing. To confirm, or hide it.
- Whether to ask Proton why the SDK labels and moves conversations one per request (ARCHITECTURE.md, "Using the
  SDK", open): twenty conversations moved are twenty requests.
- Whether and how to tell Proton about Cera, before 0.1.0 goes out as stable or Cera is announced anywhere, whichever
  comes first (recommended: tell them, now that each build names its own version to their API).

- **The rules for calendars synced in from the system** (`docs/design/system-calendars.md`, twelve rules for recurring
  events): the orchestrator's choice of 2026-12-29, to confirm.
- **AI agents and screenshots:** the MCP server's screenshot tool works only while every open account is visible to
  agents (the building agent's addition, 2026-12-28): to confirm.
- **The tray:** New Contact kept in the menu (the orchestrator, 2026-12-29: a removal needs the maintainer); message
  rows end with the account's full address when accounts have no names, which widens the menu (kept so two accounts
  never look the same). To confirm both.
- **The 1.1.0 release page** says `brew install --cask jakobhviid/tap/cera@beta` for stable and shows the notice twice
  (`ci/release.sh` is fixed from 1.2.0 on): whether to edit the published page.
