# ROADMAP

Only what is left: to build, to check, and waiting for the maintainer. Finished work leaves this file (git's history
keeps it). `python3 tools/roadmap-open.py` lists every open item in it, and `--diff BEFORE AFTER` the ones a change
took out, so a cleanup can show nothing open was lost.

## Where things stand, and what is next (2027-01-01)

**Built:** on GNOME, the whole app, and the events overhaul, Busy Times last (E6, merged 2027-01-01). On the Mac, three apps (Cera Mail,
Cera Calendar, Cera Contacts) over one core process, caught up with GNOME but for MK, which is split into FM3, FM1 and
FM2 (merged 2027-01-01) and FM1b. docs/parity.md counts what each platform has; DESIGN.md and ARCHITECTURE.md say how it looks and how it is built.

**Waves and packages are named for progress** (D-0078, approved 2027-01-01): 20 waves have run so far (1 to 10, GNOME's
and the first Mac's; the found work's waves 1 to 4 of 2026-12-29; EV1 to EV3; the Mac's catch-up after the first
release; F1 and F2), so the next wave is **W21**, its packages W21P1, W21P2 and on, each with "k of m" beside it.
The packages planned before this under other names (FM1b, FF, FE, FG) have all merged. `tools/agents/progress.sh` prints
the standard tables.

**Released:** stable 2.4.0 (2026-12-30), GNOME's tarball and Flatpak; on beta 2.5.0 (build 202701011923,
2027-01-01), GNOME's tarball and Flatpak and the Mac's notarised disk image, from one build. The next release is
`ci/release.sh build`, the VM checks, then `publish BUILD beta` once the maintainer says so (the `release` skill).

**Next, in order:**
1. Meet's native packages, MN4 to MN7 ("Proton Meet inside Cera"), in the next free slots, ahead of the packages still planned, and in the Mac's first stable release (the maintainer, 2027-01-01, D-0095).
2. The found work's next waves ("The found work's next waves"): FM1b, the Mac revamp's rest on
   FM3's frame, Settings and shared states (merged 2027-01-01) (high priority: in before the Mac's first stable release, D-0049), with FF and FE in
   the slots beside it.
3. What is left of the request tests ("Request tests: what is left"), with FE.
4. The live checks with a beta ("For the maintainer to check live").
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

- Reminders in the Calendar window (D-0082, approved 2027-01-01): Reminders in the Calendar window (DESIGN.md, 'Reminders, planned'): Apple's Reminders on the Mac through EventKit and Evolution Data Server's task lists on GNOME, the rules in the core; after D-0081's package, which holds the Mac's Calendar window. Flatpak impact: none new.
- In the contact card's package (D-0062, W22P5), two columns when wide, fields left and history right (D-0072, approved 2027-01-01; the row's account label was built by W21P4). Flatpak impact: none.
- **From FM2 (the Mac's Calendar and Contacts revamp, merged 2027-01-01, wire protocol 54):** an undone invitee kept in the event's popover was not reproduced (the popover now reads again after Undo).
- **From FE (the calendar across accounts and the Mac's Busy Times, merged 2027-01-01, wire protocol 57):** on the Mac, the Optional switch on the person's page (the wire has no edit for it yet); Contacts' sidebar collapsed at first seen on a Mac VM.
- The same meeting shown once (D-0069, approved to explore 2027-01-01): a spike on merging two events found to be the same meeting (very high match in content, the same meeting link, one UID) in the calendar on both platforms: the matching, what a merged event shows and which copy acts on answer, edit and delete, within what Proton allows, reading the store only. Its result goes to the PO as a new record; nothing is built before the maintainer approves it. Its result shows each concept as images to compare side by side, in review/cera/ (D-0070, the maintainer, 2027-01-01: "i want images that i can compare of the concepts so i can cisualize the ideas").
- **From FM3 (the Mac's frame and Settings, merged 2027-01-01, wire protocol 52):** not reached: MR2's Dock tile seen
  drawing the date with the app not running once the Dock tile extension is allowed (Login Items & Extensions, on a
  test VM), else another route.
- **From FF (the Mac's menu bar panel and Settings' search, merged 2027-01-01, wire protocol 56):** to check on a Mac
  VM: Safari's page title handed over by Share; the menu bar panel's
  alerts, Join and Today with an event carrying a meeting link. With the next Mac package there.
- **The Mac apps as built look like a mess** (the maintainer, 2027-01-01, D-0048): "right now it looks like a mess with things just thrown in, but little consideration for moden design and design guidelines other thatn what was explicitly mentioned in the design. it's as if critical thinking was disabled during the building of it." They "will soon need a redesign to make it more modern", on the Mac's direction (D-0047 when settled). Built in FM3, FM1 and FM2 (merged 2027-01-01); its rest in FM1b.
- **GNOME drawing the core's `rules::copy` and `rules::places` forms** (from MG3; left by FP, 2027-01-01): GNOME has
  no renderer for the core's `SettingsRow` forms, and the acts (`folders_change`, `place_change`, `copy_on_change`) are
  private to `remote::rules`, the copy needing `remote::Inner`: a renderer plus a session driver, with no change the
  person sees; GNOME keeps its own layout of those two pages until it is built. With the next GNOME Preferences work.
- **GNOME's Contacts and Calendars from the System on the core's runners, run on the VM** (FP, 2027-01-01, checked by
  the core's tests and the Sync rows drawn, no run turned on): a run against a real address book and calendar in the
  GNOME VM's Evolution Data Server, made, changed and deleted, with the next GNOME package that touches them.

Defects found in use or review are written here first, each with where it is and how it shows, and built in planned
packages of related fixes, never one agent per defect (maintainer, 2026-12-29). A package leaves this list when merged.

**From the maintainer's use of 2.5.0 (build 202612312139), approved to fix (maintainer, 2027-01-01), to plan into a
package when it suits:**


**From EV3d (the calendar in Mail, merged 2026-12-31), small:** the answer notice says "answered" without which
answer when the organiser's calendar store has not caught up with the reply mail (FI, 2027-01-01: the reply's subject
does not carry the answer, and reading the mail's `.ics` would cost a request; the list row is renamed once the store
changes); Proton's subjects in other languages stay generic.

**From 10E2 (the Mac's calendars' sheets, merged 2026-12-31):** on test VM 2 the first keys typed into a sheet opened from the File menu once went to the window behind it (a Space
pressed "+"), not seen again; Delete Calendar…'s Open in Browser, followed by a sign-in on Proton's page, lands on the
web calendar's view rather than the calendar's settings (to check with a web session already signed in).

**From 10E3 (the Mac's Calendar, part 3, merged 2026-12-31), left by MI:** the Invitations popover's rows carry no note, the core giving none, and GNOME has none
either (a design question for the maintainer before it is built).

**From 9C (the Mac's notifications, 2026-12-30), small:** a later run of the core does not withdraw an earlier run's
mail notices once the mail is read elsewhere; the Dev build's notices show a blank square for the icon (8D's icon
not found).

**From EV1b (the events flow's defects, merged 2026-12-30):**
- **A zone in the sentence** ("call with Ann 15:00 New York", R8's last line): later, with a pick for a city name
  that is more than one place.
- **From MN2 (native Meet, merged 2026-12-31):** Proton's Meet core (1.3.11, `fetch_access_token`) sends the joining
  name in the clear (`DisplayName`) beside `EncryptedDisplayName` when it asks for the call's token: Proton's, to
  report or patch; MN4 (merged 2027-01-02) did not take it up, so it goes with MN6.
- **From MA (the Mac's Mail sidebar, merged 2026-12-31), with MB:** the account's problem mark is built but not seen
  live (the VM could not be taken offline).
- **From MC (Go To on the Mac's selection, merged 2026-12-31, wire protocol 31):** a list row showed no label chip
  after Label As though the core had the label (seen once on test VM 2; MB's row height likely fixes it, to see on a VM with MB2); Reply All from Go To on a message
  with no one else on it is refused as "not served" rather than left out or dimmed; `snooze fri 14` typed whole in Go
  To and a viewer window's selection in Go To are built (MD), to see on a VM.
- **From MG1 (the Mac's Settings and accounts, merged 2027-01-01, wire protocol 33):** on a VM: Sync with both lab accounts, ⌘Z
  after a move in Mail, Chosen Folders with real folders.
- **From MB (the Mac's Mail list, merged 2027-01-01, wire protocol 36):** on a Mac VM, Compact and Relaxed, Back to the List and the
  label chip after Label As (MB2's VM check).
- **From MN5 (the Mac's Meet window, merged 2027-01-02, wire protocol 69):** Cera Mail crashes at launch now and then in
  `CustomizableToolbar.Watcher.enable` (NSToolbar's setAllowsUserCustomization assertion; seen on VM 2 on develop's build
  202701012321 and on MN5's; a second launch runs). GNOME's `meet_media.rs` onto `cera_meet::media` (one media loop for
  both platforms). `mac/build-rust.sh`'s bindings generator builds a dev cdylib of the whole bridge even in a release
  run; a small crate of its own for uniffi-bindgen would save minutes. The Dev links' `__eh_frame` note waits on D-0108.
- **From W21P5 (the preview line and the whole drag, merged 2027-01-02, wire protocol 68):** on the Mac, a row dragged
  with ⌘ or ⇧ held still gives only its first message's file (the table's own drag; low priority).
- **From MN4 (GNOME's Meet window, merged 2027-01-02, wire protocol 66):** with a non-default App Icon, Cera writes its
  own launcher entry into ~/.local/share/applications. That copy shadows the installed one, and that folder has no
  mimeinfo.cache, so GIO lists no app for mailto:, webcal: or proton-meet: (seen on the GNOME VM; it predates MN4).
  Possible fix: refresh that folder's cache after writing.
- **From W21P7 (Cera Calendar on the Mac as Apple's, merged 2027-01-01, wire protocol 63):** Go To's zone picker opens
  partly under the event's popover; Invitations' Replied list beside New (the core keeps no list of answered
  invitations); a count of changes on a shared calendar's sidebar row; the organiser's contact picture in Invitations
  in place of initials; Busy Times' card rows and Show or Hide per person drawn from W21P4's core (merged 2027-01-01, wire 67: a line in the person's row menu and on the person's page worded by `BusyPerson.hide` or `show`, offered only where `colour` is set; a hidden set per window, cleared when the event changes; a hidden person's dot a ring and their `BusyPerson.blocks` skipped on the grid); whether Cera's move
  keys give way to VoiceOver's (D-0102); `ci/mac.sh audit --clean` cannot keep a Dev build's records away, macOS
  registering them again from `build.noindex` within a minute. With the next Mac Calendar package.
- **From MN7 (following Meet's core, merged 2027-01-01):** `cera-upstream check --clones` finds `shared/cera-core/src/settle.rs`
  recording `project/mail/rust/core/core-common/src/background_work.rs`, absent from the SDK at 2ecb794d (the gate's
  offline check passes). With the next `follow-proton` round.
- **From W21P2 (the composer on the Mac, merged 2027-01-01, wire protocol 65):** text typed at the edge of the kept
  footer block (a click below the text puts the caret at the footer line's end) joins the kept paragraph and is lost
  from the document, so a mention typed there adds no one to To (`BodyText.lines()`); the key chip's tooltip unseen (the VM's screenshots catch no tooltip; the core's `file_tip` test holds its text); the mention rows' pictures by DESIGN.md's rule (the contact's photo, else what the list drew, else initials), Backspace over a mention asked of the core's shortened instead of Swift's loose address check, and the mention panel checked with VoiceOver (W21P2's gaps, the maintainer, 2027-01-01, D-0096). Flatpak impact: none. With the next Mac composer work.
- **From W21P6 (the Mac's Cera Mail, the rest, merged 2027-01-01, wire unchanged):** recipient tokens: the Option key's copy and a drop into another composer unseen, and a list
  row dropped on the Desktop (the VM shows no desktop icons); an inline picture dragged out; `one_list::needs` on the
  Mac (a wire field); VoiceOver and focus rings in Mail's windows; Safari's page title through Share; adding a toolbar
  item by drag in Customize Toolbar (unverified); the new-mail notification's buttons (D-0046); the Mail VM checks of
  MC, MD, MF, MB, MB2, MV and MM, and the list's one-row replies. With the next Mac Mail package.
- **From MF (the Mac's composer, merged 2027-01-01, wire protocol 34):** a kept signature once drawn twice after a few
  edits (test VM 2; not seen again by W21P6 on a reply and a `mailto:` composer, a forward not tried); Show Contact, the booking link (a paid plan) and spelling not yet seen on a VM.
- **From MD (the Mac's Mail search, merged 2027-01-01, wire protocol 37):** No Results' Search All Mailboxes on the
  Mac (the list's file, with the next Mac list package); a person's Show Mail (`act:show-mail`) opening Mail's search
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
- **From MP (the system's contacts and the local DAV server on the Mac, merged 2027-01-01):** On a Mac VM: Contacts from the
  System syncing a test card made in On My Mac into lab account A (made, changed, deleted), then the copy of the VM
  user's own card deleted through Cera Contacts; Contacts.app's CardDAV account against the local server. The build
  Mac: a Dev build's nested apps come back in Launch Services seconds after `ci/mac.sh audit --clean`.
- **From MB2 (Favorites and Colour on the Mac, merged 2027-01-01, wire protocol 39):** On a Mac VM: a
  place dropped between two Favorites, a Favorite dragged within them, the Colour swatches on a folder or label row
  (the lab accounts have none: make one, then delete it), ⌃⌘1 itself, the "N Selected" pane's buttons, the
  list's subtitle count following the sidebar, Move Up and Move Down in a Favorite's row menu, Move to… with the
  Favorites first, and the Favorites section and its heading's tooltip beside GNOME's (GF).
- **From MG3 (Sync and Folders and Labels on the Mac, merged 2027-01-01):** the "Just Now" result row stays until the next act
  or the look; Inherit Color from Parent Folder is a note while folder colours are off where GNOME dims it; the Sync page lacks GNOME's drawing of
  the accounts with arrows. GNOME's Preferences to draw the core's `rules::copy` and `rules::places` forms, so the
  last duplicate layout goes. On a VM with both lab accounts: moving and deleting what was added outside, in Sync, and
  the label editor in Folders and Labels.
- **From MI2 (Recent Mail and Upcoming Events on the card, merged 2027-01-01, wire protocol 41):** the Mac's person
  inspector (ME) draws its Recent Mail and Upcoming Events from `cera_core::person_lists`, as DESIGN.md says; on test VM 2, the Mac card's lists read again
  at once on a mail or event change.
- **The SDK's `get_attachment` fails in the Mac core's sandbox** ("Operation not permitted"), cause not found; it
  matters for any Mac path that still opens files through the disk (found with 10B).
- **From EV3c (the invitee, merged 2026-12-31):** the Mac does not use
  `EventDragged` yet, so its invitation-copy drag needs the core's rule (`drag::event_onto`, `own_copy`; with 10G2).

**From 10F2 (the rest of the Mac's Contacts app, merged 2026-12-30):** `cera-core` took `#![recursion_limit = "256"]`
for the Mac's rustc (the DAV write's future).

**From the maintainer's use of 2.4.0 (build 202612301246), left after Linux batch 3 (merged 2026-12-30):**
- **Signature in Replies and Forwards: not reproduced.** With a rich signature on lab A, a reply and an inline reply
  both began with it (`a_rich_signature_begins_a_reply_and_a_forward_whole`). Ask the maintainer which address the
  mail arrived on and whether the signature is set on that address (a reply takes that address's). Known gaps: a
  plain-text original flattens a rich signature and loses its links; unbalanced signature HTML swallows the quote.
  `cera-dev signature` and `cera-dev reply-start` show what the core starts a reply with.
- **The message's text blinks while a reply is written:** cause not found. A draft's save neither reloads nor
  restyles the other bodies and fetches nothing, and 30 frames sampled on the VM with saves running were the same.
  The leading guess is WebKitGTK repainting on a GPU path the VM lacks: to look at on real hardware.

**Left of Package V, the message viewer** (reviewed 2026-12-29; V1 to V5 merged):
- Send Read Receipt (D-0058, approved 2027-01-01): a notice on a message that asks for a read receipt, with Send Read Receipt, on GNOME and the Mac, sent only when pressed, one request per receipt counted in tests/core/requests.rs (DESIGN.md, the message view's notices). Flatpak impact: none.
- Finding 22, left on purpose unless it shows: each body is parsed four times as it opens (`paints_background`,
  `without_page_backgrounds`, `linkify`, the SDK).

**The next batch** (errors the maintainer finds in use, collected here and built together as one package when the
maintainer says; each with where it is and how it shows):
- **A calendar's own settings by kind** (built; DESIGN.md, "Get Info / Calendar Settings").
- **gavekort.dk shows no website icon.** Its site answers Cera's request with an empty 202 (a bot check that wants
  a browser), and DuckDuckGo has no icon for it (404), so the fill keeps "none" a week (seen 2026-12-29 with
  `cera-dev website-icon`). Of the domains in the maintainer's report it is the one left; the others are found. Cera's
  registry (DESIGN.md, "Sender pictures", 4) is the way for a site that refuses every client but a browser. FR
  (2027-01-01) could not add it: fetching the icon posing as a browser was refused by the agent's permission check, so
  the registry's entry waits for the icon file supplied another way.
- **To watch: one text wanted for two things in one view.** Go To's learning is keyed by the text alone (DESIGN.md,
  "One list, everywhere"), so with a message selected in the Inbox, "unread" meaning Mark as Unread or Show Unread
  Only is learned as one of them for both. Nothing to build unless it is met in use.
- on the Mac, the Optional switch on an invitee's page once the wire carries its edit (FE's gaps, the maintainer, 2027-01-01, D-0085). Flatpak impact: none.
- a plain-text message's footer in Proton's desktop words, 'Sent with Proton Mail secure email.' with its link written out, in place of the SDK's 'Sent from Proton Mail.' (cera_core's footer, both platforms; who gets it stays Proton's; the maintainer, 2027-01-01, D-0092). Flatpak impact: none.
- @mentions in a plain-text draft as clean names (Enter writes 'Anna Berg' with no '@' or link, the person added to To; the run known while the composer is open, for To's removal and Backspace), and hovering a mention in a plain or rich draft showing the person popover with the card, taking no focus (cera_core::mentions, GNOME now, the Mac with its composer; the maintainer, 2027-01-01, D-0093). Flatpak impact: none.
- a calendar hidden on this computer stays out of Up Next, GNOME's tray, the Mac's menu bar panel and Go To's next event (the core's one list; reminders and busy times unchanged; the maintainer, 2027-01-01, D-0099). Flatpak impact: none.
- on the Mac VM with a Danish input source, see what System Settings and Safari use for Back and whether ⌘< switches windows (the key left of Z on an ISO keyboard); Settings' Back then uses Apple's own key there (cera_wire::keys::settings_back, docs/shortcuts.md section 7); and widen every_mac_key_is_reached_on_a_danish_mac_keyboard to every key the Mac binds in Swift outside the tables (the maintainer, 2027-01-01, D-0100). Flatpak impact: none.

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

**W21** (cut 2027-01-01, D-0078's naming; GNOME's work and the Mac's side by side): what FM1, FM1b, FM2, FC and FI left, the approved pool's items by the files they touch, each half on the platform whose files are free.

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W21P8 | 8 of 8 | **Reminders in the Calendar window** | D-0082 (above): Apple's Reminders on the Mac through EventKit and Evolution Data Server's task lists on GNOME, the rules in the core (DESIGN.md, "Reminders, planned") | `cera_calendar` (reminders), `mac/Calendar/`, GNOME's Calendar window | W21P7 | L | Opus, high (two new system APIs) |

**W22** (cut 2027-01-02 from "Found, to fix" above, by the files each item touches; GNOME's work and the Mac's side by side; Meet's MN6 and MN8 and W21P8 keep their files: `cera_meet`, `cera_core::meeting`, GNOME's Meet window and `linux/flatpak/`; `cera_calendar`'s reminders, `mac/Calendar/` and GNOME's Calendar window). Why these together: every Mac Mail window's gaps and VM checks are one agent's start-up in `mac/Mail/Viewer`, `Conversation` and `mac/Shared/`; the composer's are apart in `mac/Mail/Composer`; Settings, the frame and the core app's checks share `mac/Shared/Settings`, `Frame` and `mac/Core/`; GNOME's Preferences forms, the launcher's cache and the system's calendars run are GNOME's own files; Send Read Receipt rides with the Mac Mail package, the nearest message view; the two-column card is the contact card's history package's ("After the basics", 5); the Mac Calendar's rest waits for W21P8, which holds its folder.

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W22P1 | 1 of 6 | **The Mac's Cera Mail: its gaps and VM checks** | From W21P6 (every item); from MC, MG1 (⌘Z after a move, Chosen Folders), MB, MB2, MD (No Results' Search All Mailboxes, a person's Show Mail, its VM checks), MV (the search field, Go To's card and the place sheets per window; Forward as Attachment in a viewer), MA, MR (the spinner, ⌥⌘R), 9C (the notices withdrawn by a later run, the Dev icon), MN5 (Cera Mail's crash at launch in `CustomizableToolbar.Watcher.enable`), W21P5 (a modified press's drag); Send Read Receipt (D-0058: the core's notice, GNOME's message view and the Mac's, one request per receipt) | `mac/Mail/Viewer`, `mac/Mail/Conversation`, `mac/Shared/` (GoTo, Frame, Drag), `mac/Core/Notifications`, `cera_core`'s message notices, GNOME's message view | | L | Opus, medium (the crash and the per-window search need judgment; the rest are checks and small fixes) |
| W22P2 | 2 of 6 | **The Mac's composer, the rest** | From W21P2 (every item, D-0096); from MF (a kept signature drawn twice, Show Contact, spelling on a VM) | `mac/Mail/Composer`, `cera_core::mentions` (Backspace's rule) | | M | Sonnet, high |
| W22P3 | 3 of 6 | **The Mac's Settings, frame and core app: the rest** | From MG3 (the Just Now row, Inherit Color from Parent Folder dimmed as GNOME does, the Sync page's arrows, its VM checks); from FM3 (the Dock tile drawing the date with the app not running); from FF (Share's page title, the menu bar panel's alerts, Join and Today, on a VM); from MG1 (Sync with both lab accounts); from MP (the system's contacts and the local DAV server on a VM); the SDK's `get_attachment` in the Mac core's sandbox | `mac/Shared/Settings`, `mac/DockTile`, `mac/Core/` (MenuBar, SystemContacts), `mac/Share` | | M | Sonnet, high |
| W22P4 | 4 of 6 | **GNOME: Preferences on the core's forms, the launcher's cache, the system's calendars run** | GNOME drawing the core's `rules::copy` and `rules::places` forms (and MG3's last duplicate layout); from MN4 (the launcher entry shadowing the installed one, no mimeinfo.cache); GNOME's Contacts and Calendars from the System run on the VM (FP) | `linux/cera/src/` (Preferences, the launcher), `cera_core::remote::rules` | | M | Sonnet, high |
| W22P5 | 5 of 6 | **A person's history on the contact card, in two columns** | "After the basics", 5 (D-0041 and D-0062, with its designer's pass first); the card's two columns when wide, fields left and history right (D-0072) | `cera_core` (the card's lists), GNOME's contact card, `mac/Contacts/`, `mac/Shared/Person` | | L | Opus, high (the designer's pass, derived lists on both platforms) |
| W22P6 | 6 of 6 | **The Mac's Calendar, the rest** | From W21P7 (every item but the audit's, D-0102's move keys by its outcome when settled); from EV3c (`EventDragged` on the Mac); from 10E2; from FE (Contacts' sidebar collapsed at first, on a VM); from FM2 | `mac/Calendar/` | W21P8 | M | Sonnet, high |

**Waves:** **F1** merged (FB, FR, FP, FC, FM3 and FI, 2027-01-01; SDK patches: FC 0039 to 0041, FI 0042 to 0044, FP 0045 to 0046, FM3 0047 (unused), FM1 0048 to 0049, FM2 0050 to 0051, E6 0052 to 0053 (unused), FF 0054 to 0055 (unused), FE 0056 to 0057 (unused), FG 0058 to 0059 (unused), W21P1 0060 to 0061 (unused), W21P3 0062 to 0063 (unused), W21P6 0064 to 0065 (unused), W21P7 0066 to 0067, W21P8 0068 to 0069, W21P2 0070 to 0071, MN4 0072 to 0073, W21P4 0074 to 0075 (unused), W21P5 0076 to 0077, MN5 0078 to 0079 (unused), MN6 0080 to 0081, W22P1 0082 to 0083; the next free 0084). **F2**: FM1, FM2, E6, FM1b, FF, FE and FG merged (2027-01-01). **F3**: W21 (above), its packages started as their "After" merge; the Mac Calendar parts of W21P3 and W21P4 go with W21P7 (D-0081), and Reminders (W21P8) follows it. MK's row above is replaced by FM3,
FM1 and FM2. Then Meet's MN4 to MN7 (MN4 after FI, which settles the links and Join it builds on, and after the
maintainer's answer on the camera dot, "Proton Meet inside Cera"; Proton's Meet core sending the joining name in the
clear, from MN2, goes with MN6, MN4 having merged without it).

**Not in a package, and why:** questions for the maintainer, asked one at a time when their package comes: the Invitations rows' note (10E3, with FI);
the text blinking while a reply is written waits for real hardware, which the lab lacks; `get_attachment` in the Mac's sandbox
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
- **Busy Times and Show others when I'm busy on a paid plan** (E6, built on GNOME 2027-01-01; the Mac's by FE, 2027-01-01): the invitees' busy slots on the grid in Day and Week, each person's dot and Availability unknown, the one entitlements read and the busy-schedule counts, and the Calendar Settings switch writing MakesUserBusy (checked on the fake only; the lab accounts are free); on the Mac, the busy blocks W21P7 drew on the grid (2027-01-01) as GNOME draws them; Show or Hide Busy Times per person and the card's dots (W21P4, 2027-01-01).
- **The Mac's Meet window** (MN5, 2027-01-02): a real camera, microphone and speakers (the VMs have none); the
  camera prompt's app name; the speaking outline; the waiting room against a paid room.
- **GNOME's Meet window** (MN4, 2027-01-02): the waiting room against a paid room (a guest asking, the host
  admitting and denying); the window with a real camera, microphone and speakers on GNOME (the VMs have none).
- **Booking pages on the Mac** (MI, 2026-12-31): made, edited, copied and deleted from Cera Calendar's sidebar,
  the booked mark and "Booked through…" line on an event booked through one, and Delete in the booking page's dialog
  (FM2) (a paid plan; checked on the fake only).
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
- **Calendar-write tests whose fake gives the incomplete sync answer** count a re-read Proton's answer would not cause:
  onto `answers_sync_as_proton` (FR). FI moved `a_new_event_dismissed…` (its counts unchanged); giving every calendar
  test the whole answer broke about 40 that lean on the fake's `ev1`-only answer for other reasons, so each needs a
  look of its own. FE (merged 2027-01-01) counted 77 calendar-write tests still on the `ev1`-only answer: a test round
  of their own.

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
**The order** (maintainer, 2026-12-31: the native spike before any web window, so no work is built twice; Meet's MN4 to MN7 are first-release work and take the next free slots ahead of the packages still planned (the maintainer, 2027-01-01, D-0095: "It’s A. Approved.")).

Left of MT1: the Mac's invitation card in Mail routes its Join through it when the card is built; GNOME registers
`proton-meet:` with GNOME's Meet window; the Calendar's Join sends no account (the route needs none today).

**The native packages left** (estimated from `docs/design/meet-native-spike.md`; each gated and merged alone; on MT1's
switch and route):
   - *MN6, screen share and devices, the core and GNOME* (Sonnet, high: Proton's Meet core's request and the portals'
     threads): screen share through the ScreenCast portal, device choice, the camera and microphone permissions, the
     Flatpak's portals, and the Flatpak built and run with meet (MN4's check); with it, Proton's Meet core sending the
     joining name in the clear (from MN2, above). Cut from MN6 as first planned, whose Mac half is MN8, since MN5 holds
     the Mac's Meet window (2027-01-02).
   - *MN8, screen share and devices on the Mac* (Sonnet, medium, after MN5 and MN6): screen share through the Mac's
     picker, device choice, the camera and microphone permissions, in MN5's window, on MN6's core.
   Left of MN4 (GNOME's Meet window and Open Meet Links In, merged 2027-01-02, wire protocol 66), to check: the Flatpak
   builds and runs with meet (GStreamer and libvpx from org.gnome.Platform 51; with MN6); the Mac's Open Meet Links In row and the
   Meet app opening, seen on a Mac test VM (MN5 saw Cera offered and chosen there; the Meet app's choice is left). MN4 turned native Meet on by default in GNOME's build, so the
   next release ships it.
   **The release that first ships native Meet is 3.0.0** (maintainer, 2026-12-31: "once meet is released natively,
   that will be a marker for v3.0"): built with `ci/release.sh build --version 3.0.0`, whatever the commit subjects
   since the last stable would count to.
   Later for native Meet: the audio-level header extension (who is speaking), simulcast layers, resuming
   after a dropped signalling socket, LiveKit's protocol 20 (Cera speaks 16, the web client 20); and when Meet's mirror
   moves, `cera-upstream report meet`, then each dependency its lock moved (`pinned_by`), through the `follow-proton`
   skill's Meet section (MN7, merged 2027-01-01, taught the tool Meet's sources; its first round changed nothing).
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
  tools all came together, since all three windows exist.
- The agents' screenshot tool is refused while an account is hidden from agents; it is to work whenever agents are allowed (D-0036, the maintainer, 2027-01-01: "It's the users responsibility if it is enabled. We should not restrict functionality"): drop Needs::EveryAccount from screenshot, with its test.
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

1. **Contacts and calendars synced one way into Proton** (built on GNOME and the Mac, 5E, 6H and MP; ARCHITECTURE.md,
   "Contacts in from the system" and "Calendars in from the system", the rules of `docs/design/system-calendars.md`,
   confirmed by the maintainer, 2027-01-01, D-0035). Left: KDE Plasma's Akonadi, and what 5E's row names; how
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
5. **A person's history on the contact card (D-0041 and D-0062, approved 2027-01-01):** Recent Events, Often Interacting With, Files From Them, Also at Their Organisation and My Card found automatically, all derived from Proton's data, as DESIGN.md, the contact card, "A person's history, planned", says; one package on both platforms, starting with a modern interface designer's pass over the card written in docs/design/ before it is built. After the first release's basics. Flatpak impact: none.
6. **Find a Time (D-0077, approved 2027-01-01):** the earliest time all invited are free, from the busy slots already fetched, no request more; GNOME and the Mac; checked on a paid plan.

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
MB2 39, MG2 40, MI2 41, ME 42, MR 43, MV 44, MG3 45 and MP 46 (unused), MR2 47, MM 48, MP2 49 (unused), FP 50 (unused), FC 51 (unused), FM3 52, FI 53, FM1 51 (reserved, FC's unused number), FM2 54, E6 55 (unused), FF 56, FE 57, FG 58 (unused), FM1b 59, W21P1 60 (unused), W21P3 61, W21P6 62 (unused), W21P7 63, W21P8 64 and W21P2 65, MN4 66, W21P4 67, W21P5 68 and MN5 69, MN6 70 and W22P1 71 (reserved); W21P8's 64 stands; the next free is 72.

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

- `requests::an_account_proton_signed_out_is_forgotten_asking_nothing` (2027-01-01, FM2's full run): the SDK's
  background sign-out requests counted before they settle; it passed alone three times.

- `guard::a_mailbox_in_three_apps_asks_what_one_list_does_and_more_the_next_page` (`tests/core/guard.rs:9457`,
  2027-01-01, MN7's gate at load 15, a branch touching only `tools/`): three apps' lists asked more than GNOME's one
  list alone; the count is read after the lists show a page, not once the core says its work is done.

- `scale::twenty_thousand_contacts_read_and_search_within_their_bounds` (`tests/core/scale.rs:226`, the same gate):
  a test of time (the read under 600 ms, a keystroke under 60 ms) that failed on a loaded machine.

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
