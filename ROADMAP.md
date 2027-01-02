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
1. Meet's native packages (D-0095) are merged, MN8 last (2027-01-02); left of them: the checks in "Proton Meet inside Cera".
2. W22 and W23 (under M3's waves): the found work on both platforms, side by side, and the core's unsteady tests.
3. The found work's next waves ("The found work's next waves"): FM1b, the Mac revamp's rest on
   FM3's frame, Settings and shared states (merged 2027-01-01) (high priority: in before the Mac's first stable release, D-0049), with FF and FE in
   the slots beside it.
4. What is left of the request tests ("Request tests: what is left"), with FE.
5. The live checks with a beta ("For the maintainer to check live").
6. What built work left, in its feature's section below (the first steps, M1, GNOME's packages, M2, After the basics,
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

- **From W27P3 (attachments previewed on GNOME, merged 2027-01-02):** to see on a VM: a HEIC picture where the system
  decodes HEVC (the lab's Fedora has none: install a decoder on the VM for the check, removed after), a PDF with CJK or
  unembedded fonts, Left, Up and Down in the video preview; the Flatpak built once with the new `poppler` module and a
  PDF previewed in it (at the next release build).
- **From W26P1 (reminders out of GNOME, merged 2027-01-02, wire protocol 86):** GNOME's window was not looked at on a VM
  after the removal: the calendar's sidebar, the new card
  without its Event | Reminder switch and Go To without reminder rows, with the next GNOME Calendar package.
- **From W25P2 (Find a Time, merged 2027-01-02):** `cera-dev update-contact A 1` given a photo and no address dropped
  the contact's email (the addresses given replace the card's, none given meaning none); fields not given should be
  left as they are. Putting the address back left lab A's John Smith card with a grouped `ITEM1.EMAIL` line where it
  had a plain `EMAIL`: see whether Cera writes a grouped line where the card had none.
- **From FE (the calendar across accounts and the Mac's Busy Times, merged 2027-01-01, wire protocol 57):** on the Mac, the Optional switch on the person's page (the wire has no edit for it yet).
- The same meeting shown once (D-0069, approved to explore 2027-01-01): a spike on merging two events found to be the same meeting (very high match in content, the same meeting link, one UID) in the calendar on both platforms: the matching, what a merged event shows and which copy acts on answer, edit and delete, within what Proton allows, reading the store only. Its result goes to the PO as a new record; nothing is built before the maintainer approves it. Its result shows each concept as images to compare side by side, in review/cera/ (D-0070, the maintainer, 2027-01-01: "i want images that i can compare of the concepts so i can cisualize the ideas").
- **The Mac apps as built look like a mess** (the maintainer, 2027-01-01, D-0048): "right now it looks like a mess with things just thrown in, but little consideration for moden design and design guidelines other thatn what was explicitly mentioned in the design. it's as if critical thinking was disabled during the building of it." They "will soon need a redesign to make it more modern", on the Mac's direction (D-0047 when settled). Built in FM3, FM1 and FM2 (merged 2027-01-01); its rest in FM1b.

Defects found in use or review are written here first, each with where it is and how it shows, and built in planned
packages of related fixes, never one agent per defect (maintainer, 2026-12-29). A package leaves this list when merged.

**From the maintainer's use of 2.5.0 (build 202612312139), approved to fix (maintainer, 2027-01-01), to plan into a
package when it suits:**


**From EV3d (the calendar in Mail, merged 2026-12-31), small:** the answer notice says "answered" without which
answer when the organiser's calendar store has not caught up with the reply mail (FI, 2027-01-01: the reply's subject
does not carry the answer, and reading the mail's `.ics` would cost a request; the list row is renamed once the store
changes); Proton's subjects in other languages stay generic.

**From 10E3 (the Mac's Calendar, part 3, merged 2026-12-31), left by MI:** the Invitations popover's rows carry no note, the core giving none, and GNOME has none
either (a design question for the maintainer before it is built).

**From EV1b (the events flow's defects, merged 2026-12-30):**
- **A zone in the sentence** ("call with Ann 15:00 New York", R8's last line): later, with a pick for a city name
  that is more than one place.
- **From W21P6, W22P7, W23P2 and W24P1 (the Mac's Cera Mail, merged 2027-01-01 and 02):** on a VM: the list's rows
  draw no focus ring as Tab moves between the list and the message; the composer's mention panel under VoiceOver (it
  has its label now, but closes when the VoiceOver cursor leaves the text); the refused microphone and
  screen-recording lines in Meet's window (`tccutil reset` for Cera's bundle, then a meeting between lab A and lab B,
  Don't Allow); the rest of MV's, MM's and MF's checks and the list's one-row replies; a search narrowed to Sent,
  Drafts, Scheduled or Outbox naming the recipients (D-0121, built and unit-tested, not seen). An inline picture
  dragged out lands as `Unknown.png`: the core now gives its name, but WebKit ignores it for a `cid:` picture, and a
  file-promise drag of Cera's own ended with operation 0 (reverted). Swift still decides red by the act's name in
  `ComposerView.swift`, `RecipientsLine.swift`, `MailList.swift` and `ContactsWindow.swift`, where the core's
  `destructive` flag (W24P1) should decide it. With the next Mac Mail package.
- **From MR (the frame, merged 2027-01-01, wire protocol 43):** on a Mac VM, the "Updating…" spinner's look in the
  title bar (shown about half a second, too brief for W23P2 to catch; the notification banner covers the corner).
- **From MP and W22P3 (the system's contacts and the local DAV server on the Mac, merged 2027-01-01 and 02):**
  Contacts.app's CardDAV sheet refuses plain http on every local port tried, and its manual mode tries https and fails
  (TLS error -9836), so it can add the local server only if the server speaks TLS (W24P1; the Use SSL switch, D-0134,
  in The next batch); Restore… of a bond backup unchecked.
- **From MG3 (Sync and Folders and Labels on the Mac, merged 2027-01-01):** Inherit Colour from Parent Folder is shown only
  while Use Folder Colours is on, under it, as Proton's web app does: the core's form (cera_core::rules::places) gives
  the row only when folder colours are on, and GNOME's Preferences and the Mac's sheet draw it so, the note row "Turn
  on Use Folder Colours first" gone (D-0118, approved 2027-01-02).
- **From MI2 (Recent Mail and Upcoming Events on the card, merged 2027-01-01, wire protocol 41):** the Mac's person
  inspector (ME) draws its Recent Mail and Upcoming Events from `cera_core::person_lists`, as DESIGN.md says; on test VM 2, the Mac card's lists read again
  at once on a mail or event change.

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
- Finding 22, left on purpose unless it shows: each body is parsed four times as it opens (`paints_background`,
  `without_page_backgrounds`, `linkify`, the SDK).

**High priority, not critical** (the maintainer, 2027-01-02, D-0136: "This is high priority btw. (Not critical)"),
ahead of the ordinary next batch:
- Attachments previewed in the app, as Proton's web app does (D-0136, approved 2027-01-02; GNOME's built by W27P3, 2027-01-02, the Mac's Quick Look left, W27P4): on GNOME pictures with HEIC (the system's image loading, Vox Nubis's heif.rs), PDF (the system's PDF library), video and sound (Vox Nubis's player, GStreamer), text; on the Mac Quick Look for every attachment; one fetch, as Open; Flatpak impact of the PDF library to be checked.
- The Mac app's design pass (D-0148, the maintainer 2027-01-02): one designer, started with a 1-million-token context so it is not summarised mid-pass, audits every Mac window on a VM beside Apple's Mail, Calendar and Contacts (what is wrong, what does not work, where Cera drew its own in place of a native control, D-0149), reports to the maintainer with screenshots, then builds the design fixes itself so they are connected: D-0142 and D-0144 (Calendar) and D-0147 (Mail) are its first. Not a review of every package: "i dont think we should do this expensive design pass for everything we do, but i think it's important when we fix design issues that they are connected". Audit done (docs/design/mac-design-audit.md, 2027-01-02); fixes built in its order; M3, M4 and K9 settled by D-0156 (below). Its audit lists each of the Mac app's own interface components beside the native one it could be, and replaces it where the native one does the job (PRINCIPLES.md, 7, D-0149); GNOME is not audited or reworked for this rule. The Mac Mail's next fixes (D-0156, approved 2027-01-02): M3 the reading pane full width with Apple's larger head; K9 the recipients as NSTokenField fed by the core (its completion off, D-0147's suggestions with pictures under it); M4 the rows' look with the preview as D-0106 settled it; the hover actions hiding the account's label and the time; one filter menu with the filters, the sort and the view's choices laid out as Photos' (sections, headings, check marks), no "…"; the merged places' disclosures on hover, focus and while open only; accounts exactly as GNOME draws them (D-0156's outcome names the rule and linux/cera/src/list_row.rs, conversation.rs), the Mac no longer colouring the label (mac/Mail/Viewer/MailList.swift's account.textColor).
- The build workflow reworked (D-0174, approved 2027-01-02; the maintainer: "i dont care how it's built", held to far less space, the build output shared as on the Mac, and "faster and more efficient than what we do today"): one warm build for the machine in place of one build of Proton's SDK per worktree; the gate chosen by what changed (docs checks for Markdown, the scripts' own tests for tools/, ci/ and mac/ scripts, the Mac build for Swift, the changed crates and their dependents for Rust, the whole workspace only for Cargo.lock, the SDK or a shared crate); one full gate per branch, at the merge; builders limited by memory; the release building from a merged commit without a second gate; mold kept if it helps; each step measured in time and bytes written before it is kept.

**The next batch** (the maintainer's finds in use and the settled details of the register, each with where it is and
how it shows, collected until worth an agent, then cut by the orchestrator into packages by their files, as the
`orchestrate` skill says; the wave tables below say which package holds which line):
- **Critical:** Beta 3.0 does not start on Linux (D-0163, the maintainer 2027-01-02): "if a file is missing, we cannot accept that everything dies, this would make cera very fragile." libexec/cera needs the system's libvpx.so.9, which Bazzite 45 (libvpx 1.17.0, libvpx.so.12) lacks, and the launcher does not check it, so from the app grid nothing shows. The fix: libvpx built into the Linux tarball as the Mac builds it (static, pinned 1.17.0), or shipped with it; no library beyond the launcher's checked base left as a hard link of libexec/cera (Poppler's glib library too, which D-0158's helper process takes out); the launcher checks every library libexec/cera still needs and says which is missing in its dialog; the release refuses a tarball whose libexec/cera has a library not found on a current Fedora and on Bazzite (ldd before publishing). Then a beta with the fix, once the maintainer grants it.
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
- one colour picker for folders and labels on both platforms (New Folder, New Label, the editor, the folder menu): round swatches of about 24 px in Proton's twenty, Automatic first as a multicoloured dot, the chosen one ringed, names in tooltips and for screen readers; in place of the dropdown of names and the editor's small dots (the maintainer, 2027-01-02, D-0104). Flatpak impact: none.
- Find a Time counts the organiser's own busy events (their own calendars' events that make them busy, from the store, no request more) as busy like an invitee's, in cera_calendar::busy::find_a_time, on both platforms, with a test that a time clashing with the person's own event is not offered and its count unchanged in tests/core/requests.rs (D-0132, approved 2027-01-02).
- Meet on GNOME, from MN4's details (D-0105, approved with the maintainer's change 2027-01-02): Open Meet Links In's value seen whole (the line under the title shortened further if mn4-three-choices.png's "Defa…" is still so); a choice no longer offered says on its row "Proton Meet is not installed; links open in your browser" (the core's words); your own camera's tile mirrored; keys for mute, camera, chat and leave, in docs/shortcuts.md first (no single letter), before MN4's Mac twin.
- A Relaxed row's screen-reader label ends with its preview line, after sender, subject and time, on GNOME (the row's accessible label) and the Mac (its accessibilityLabel), the words the core's (D-0106, 2027-01-02).
- The Mac's Meet window, from MN5's details (D-0107, approved 2027-01-02): the tiles grow to fill the window (16:9, at least 220 points), as GNOME's do; quitting Cera Mail during a meeting asks "Leave the Meeting and Quit?" (the core's words), as Quit While Syncing does; the speaking outline seen live on a VM.
- The Mac's reminders, from W21P8's details (D-0109, approved 2027-01-02): a click selects a reminder and a double click, force click or Return opens its popover, as events; a repeating reminder shows its future instances dimmed in the period shown, the next completable only once the current one is (the core's cera_calendar::reminders rows), as Apple's Calendar does.
- GNOME's Meet window takes Vox Nubis's call layout, adapted from its code (../vox-nubis, DESIGN.md's call window and its GTK code), not built anew (D-0113, approved with the maintainer's change 2027-01-02): a grid of 16:9 tiles two to four across by count, one to a line below 600 points (mn6-share-on.png's one-column stretch fixed); a shared screen on the stage, whole, with the people in a strip beside it on a wide window or under it on a narrow one; device choices kept per computer, not per account; the core's picker words Microphone, Camera and Speakers (both platforms); the 5-second device look only while a Meet window is open. The Mac's tiles (D-0107) start from Vox Nubis's SwiftUI layout likewise.
- A mention row's picture is read by address from what the sender pictures keep (the contact's photo, else the kept logo, website icon or Gravatar picture, by the list's rules), asking nothing, in place of the 500-address memory of what the list drew (Inner::drawn goes); its count unchanged in tests/core/requests.rs (D-0115, approved 2027-01-02).
- The Mac's Cera Mail, from W22P7's details (D-0120, approved 2027-01-02): a composer-alone route starts Cera Mail with no main window, so none flashes on a cold launch (the window made at start and closed 0.3 s later goes); a recipient chip's tooltip and VoiceOver label carry the lock's words from Proton ("End-to-end encrypted to verified recipient" for a pinned key) beside "Actions for NAME".
- The local DAV server's Use SSL switch, both platforms (D-0134, approved with the maintainer's design 2027-01-02): off by default; turning it on explains that a certificate is created on this computer and added to and trusted in the system's keychain, not recommended unless the person knows what that means; Cera makes the certificate (localhost) and adds and trusts it itself, the person only typing their password in the system's prompt (the Mac: Keychain trust settings; GNOME: the system trust store through pkexec), and the server speaks https on its port; turning it off removes the certificate and trust; on the Mac the line says Apple's Contacts needs it; checked on a Mac VM with Apple's Contacts adding the server (lab accounts). In the Flatpak the switch is dimmed, its line saying Use SSL needs Cera outside the sandbox and pointing to that version; no sandbox escape (D-0138).
- Every delete action marked red (D-0135, approved 2027-01-02), as Discard Draft is: the core names which acts delete (Move to Trash, Delete, Delete Forever, Remove, Discard) on its rows and commands; GNOME draws their buttons and icons grey at rest and in libadwaita's destructive red on hover and keyboard focus (the list's hover actions, the header bar, the message head, Calendar and Contacts); the Mac draws their menu items in the destructive style (menu bar and context menus) and a swipe action red, toolbar items as Apple's Mail.
- From W26P1's details (D-0137, approved 2027-01-02): a named Cargo profile for a local debugging session (inheriting dev, opt-level 0, full debug info, chosen with --profile), written in ARCHITECTURE.md beside dev's opt-level 1; cera_calendar::reminder_text deleted (no caller since D-0130).
- From W27P1's details (D-0141, approved 2027-01-02; VP9 on the GPU built by W27P2): later, measured: a GPU-decoded picture drawn without a copy to memory (a dmabuf texture on GNOME), taken if it saves power.
- The Mac Calendar beside Apple's Calendar (D-0142 and D-0144, the maintainer's screenshots 2027-01-02). Already so on develop, keep as it is: the calendar list and Invitations as a pair by the window's buttons, Invitations in the sidebar, + alone, search a round button at rest, back, Today and forward as separate buttons, the title's month bold and year regular, the week titled by its month, W53 in the corner, the event time "12.30–13.00" with its clock, the shared and subscribed glyphs at a row's end (the maintainer's beta was built before W21P7). To build: (1) the sidebar with the account as its one header and no kind headings (cera_core::calendar_sidebar::kind_headings stays for GNOME), the calendars ordered by kind as now; (2) Year as Apple's: large numbers, the months' names in red, a week-number column, the days outside the month dimmed, today ringed, keeping the activity shading (mac/Calendar/CalendarGrid.swift, YearView); (3) events' text size and fill measured beside Apple's Week on the same VM with the same events (now 11 points and 22 per cent) and matched. Checked on a VM side by side with Apple's Calendar. Approved to be fixed, the way the builder finds best (D-0145, 2027-01-02).
- The Mac's Cera Mail as Apple Mail (D-0147, approved 2027-01-02), built by the designer's pass (D-0148): Get Mail and New Message in a capsule at the content's start; Move to Spam beside Archive and Trash; the person inspector removed (the popover and Cera Contacts serve); the composer with no title, a format strip opened from the toolbar, no bottom trash, no More menu, Send as Apple's, Cc and Bcc folded away, the signature undimmed and sent in the text's colour. And, outside the pass, the menu bar item's Check for Updates… and a notification when an update is found.
- Recipients' suggestions match a typed address as well as the name, an exact or starting match first and highlighted, each row with the person's picture where the store has one (D-0147; seen wrong on the Mac and on GNOME by the maintainer).
- GNOME's person pane removed (D-0150, approved 2027-01-02: "remove it."): the pane, Ctrl+Alt+I and Go To's Show and Hide Person Pane; the person popover and the Contacts window's card serve instead, as on the Mac (D-0147); cera_core::person_pane goes where nothing else uses it, person_lists stays for the card and the popover; DESIGN.md's "The person pane" and docs/parity.md's row updated.
- GNOME's contact card draws a missing icon beside "Signed" (emblem-ok-symbolic, which GNOME 50's Adwaita seems not to have; D-0151, 2027-01-02): an icon the theme has or Cera's own; and every icon name GNOME's windows use checked against the icon theme on the VM, emblem-shared-symbolic and emblem-synchronizing-symbolic among them, with a test that lists the names used against the theme and Cera's own icons.
- The contacts bond across computers (D-0152 and D-0155, approved 2027-01-02): a computer that finds an account holding Cera's marked copies (UID cera-copy-<main>-<original>) picks the bond up by itself, Save Contacts In set to the account they name, the copies linked with no request, a backup first, the own-contacts question only if there are any; turning a follower off removes the copies or keeps them as the account's own cards written again with a plain UID (checked first on the lab accounts whether Proton changes a UID in place, else made anew and the old deleted), paced as the first copy; a computer whose follower's marked copies are gone stops by itself and recreates none. Both platforms; each write counted in tests/core/requests.rs; checked with two VMs as two computers on the lab accounts.
- GNOME's PDF preview moved out of Cera's process (D-0158, approved 2027-01-02): Poppler in a small helper process with no network, no file but the one PDF and no account's session or keys, its pages sent back as pictures; in the Flatpak inside the same sandbox, narrowed further (seccomp or bubblewrap as glycin does); a test that the helper has no network and no account's secrets; the pages drawn as before.
- The Mac's Settings, General, Proton Meet: GNOME's note "Echo cancellation and noise suppression change from the next meeting" shown as the group's footer, its words moved into the core's settings rows so both platforms read one line (D-0161, changed by the maintainer 2027-01-02).
- Mail unified on both platforms (D-0166, approved 2027-01-02): the disclosure triangles under the merged places removed (each account's folders and labels stay); an Accounts section in the list's filter; filter and sort revert to newest first, nothing hidden, whenever the place is visited again, a filtered list saying so as information with Clear; a notification opens the Inbox unfiltered; Go To's Go to Inbox goes to the Inbox, filters with rows of their own (DESIGN.md, "What Go To is for, and its rules", its test quoted in the brief); Pinned no longer takes an account's own place, the pins of one dropped; account tints on by default with two or more accounts, one switch off; no request to Proton added, counted in tests/core/requests.rs; docs/parity.md and both Go To lists with it. Ordered with the Mac's design pass (D-0148, D-0156) so the Mac sidebar is not rebuilt twice; the pass's other parts stand. Views (a kept filter) wait for their questions. Flatpak impact: none.
- One long-running instance again (D-0162, approved 2027-01-02): the orchestrator's card and skill make the PO's moves again (asks one at a time, records the maintainer's words, gives the receipt); every question in a fixed form (what the design and the register already say, what the reference app does, what Proton supports, options and costs, the recommendation), tools/agents/decisions.sh refusing to ask one with a block missing; a builder's detail asked only when it changes what a person sees or how something behaves, the rest settled against the design in a list the maintainer can overturn; the orchestrator starts Cera [PO] on the maintainer's "start a PO" with no grant record, for their own conversation only, taking none of the orchestrator's questions, and the PO ends with decisions.sh here po none when they are done; merged together with branch po/d-0162.
- A review of Go To, both platforms (D-0175, approved 2027-01-02, the maintainer: "so one of the MAIN selling points of cera USING IT WITH A DAMN KEYBOARD is never compromised!!!"): one agent, read-only, given the notes on D-0175 in the register, DESIGN.md ("What Go To is for, and its rules", its test quoted in the brief; "One list, everywhere"; rule 11; principle 9), docs/parity.md's Go To rows, docs/shortcuts.md and the history from 70eb5a3d on, reports what Go To was, what happened to it and when, what is lost on GNOME and on the Mac as the keyboard's mouse-free way to everything, and a plan for the code with two clear paths, the ordinary window and Go To, each with its purpose written, sharing code only where the purpose is the same ("it can have shared code, but only shared code for the same purpose"), and the guards (tests, design text) that keep it so. Known already: Go To's people became one row per address as a side effect of the one list (70eb5a3d, 2026-12-28), the row then reused for @mentions; the Mac drops Search Mail over the Calendar window; the maintainer reports Go To's mail search not working on the Mac. No code changed; the plan goes to the maintainer through the register before anything is built.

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

**W21** merged whole (W21P1 to W21P8, 2027-01-01 and 02).

**W22** merged whole (W22P1 to W22P7, 2027-01-02).

**W23** merged whole (W23P1 to W23P3, 2027-01-02).

**W24** merged whole (W24P1, 2027-01-02).

**W25** merged whole (W25P1 and W25P2, 2027-01-02).

**W26** merged whole (W26P1, 2027-01-02, wire protocol 86).

**W27** (cut 2027-01-02 from "High priority, not critical", D-0136, to start as W26P1 frees the one builder the week's pace allows, in this order). Why cut so: Meet's codecs are one core crate (`cera-call`'s `CodecPlan` and `video::probe`) with a platform half each, the core's and GNOME's first since the Mac's builds on what it settles (the codecs Proton's clients take, measured first), and judgment work on hardware, so Opus; attachments previewed are one viewer per platform on the fetch Open already makes, routine inside existing patterns and Vox Nubis's code, so Sonnet, GNOME's and the Mac's apart so each can run beside the other platform's work.

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W27P4 | 4 of 4 | **Attachments previewed in the app: the Mac** | The same line's Mac half: Quick Look for every attachment, one fetch as Open | `mac/Mail/` (attachments) | | S | Sonnet, medium |

**W28** merged whole (W28P1, 2027-01-02): the build Mac keeps no built app, so Spotlight lists only the installed Cera apps, Cera Calendar and Cera Contacts found once each as D-0020 chose (D-0140, D-0153).

**W29** (cut 2027-01-02, D-0145) is folded into the designer's pass (W30P1): D-0148 gives the Mac Calendar's D-0144 fixes to the designer, not to a builder of their own. W29P1 was never started; its wire number 92 and patches 0122 to 0123 are unused.

**W30** (cut 2027-01-02 from "High priority, not critical", D-0148: one designer, 1-million-token context). One package by the maintainer's words: the audit of every Mac window and the connected fixes are one instance's, so the design stays connected; Opus at high effort (judgment on Apple's design language and native controls, D-0149).

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W30P1 | 1 of 1 | **The Mac app's design pass: the audit, then the connected fixes** | "High priority", the design pass line (D-0148); then The next batch's Mac Calendar line (D-0142, D-0144, D-0145) and the Mac Mail line (D-0147), in the order the audit gives | `mac/Mail/`, `mac/Calendar/`, `mac/Contacts/`, `mac/Shared/`, the core's words and rows they draw | W28P1 | L | Opus, high, 1M context |

**W31** (cut 2027-01-02 from The next batch's core and GNOME lines; their Mac halves go to the designer's pass, W30P1, or follow it). Why cut so, by files: the composer's lines (the footer, plain-text mentions, a mention's picture, the recipients' suggestions) are the core's composer and GNOME's composer; GNOME's Mail and Contacts windows (the person pane out, the icon names, the delete actions' red, the Relaxed row's label, the colour picker) are the list rows, the headers and the editors there with the core's words; the calendar's core lines (hidden calendars out of Up Next, Find a Time counting the organiser, reminder_text deleted, the debugging profile) are small and in `cera-calendar` and the core; the contacts bond across computers is the sync core and needs two VMs and judgment; Use SSL is the local DAV server and the system trust stores, security work, and its Mac row waits for the designer's Settings group; GNOME's Meet lines share `cera-call` with W27P2 and follow it.

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W31P1 | 1 of 6 | **The composer: the footer, plain-text mentions, a mention's picture, recipients' suggestions** | The next batch: the plain-text footer; @mentions in a plain-text draft; a mention row's picture (D-0115, with the PO's ARCHITECTURE.md text on `po/d-0115`); recipients' suggestions by address with pictures (D-0147), the core's list for both platforms | `cera_core`'s composer and suggestions, `linux/cera/src/composer*` | | M | Sonnet, high |
| W31P2 | 2 of 6 | **GNOME's Mail and Contacts windows: the person pane out, icons, red deletes, the Relaxed label, the colour picker** | The next batch: GNOME's person pane removed (D-0150); the missing icon and every icon name checked (D-0151); every delete action marked red, the core's part and GNOME's (D-0135); the Relaxed row's screen-reader label, the core's words and GNOME's (D-0106); one colour picker, the core's part and GNOME's (D-0104) | `linux/cera/src/` (the list rows, the mail window, the contact card, the folder and label editors), the core's words | | L | Sonnet, high |
| W31P3 | 3 of 6 | **The calendar's core: hidden calendars, Find a Time's organiser, the debugging profile** | The next batch: a hidden calendar out of Up Next and its kin (D-0099); Find a Time counts the organiser (D-0132); a named debugging profile and `reminder_text` deleted (D-0137) | `shared/cera-calendar`, `cera_core` (Up Next, busy), `Cargo.toml` | | S | Sonnet, medium |
| W31P4 | 4 of 6 | **Syncing: the contacts bond across computers, and the Mac following its system's changes** | The next batch: the bond picked up by itself, stopping it cleanly (D-0152, D-0155); "After the basics", 1: the Mac following EventKit's and Contacts' changes as they happen, as GNOME follows EDS's (W25P1's `cera_core::system_changes`) | `cera_core`'s contacts sync and `system_changes`, both platforms' Sync page, the Mac core's EventKit and Contacts runners | | M | Opus, high |
| W31P5 | 5 of 6 | **The local DAV server's Use SSL** | The next batch: Use SSL on both platforms (D-0134, D-0138) | `cera_core`'s local DAV server, GNOME's Preferences, the Mac's Settings row | W30P1's Settings group | M | Opus, medium |
| W31P6 | 6 of 6 | **GNOME's Meet window: Vox Nubis's layout, MN4's details, VP9 on the GPU, the switches' note in the core** | The next batch: Meet on GNOME (D-0105); Vox Nubis's call layout (D-0113); the dmabuf measure (D-0141), GNOME's half; the note "Echo cancellation and noise suppression change from the next meeting" moved into the core's settings rows (D-0161's core part; the Mac's footer is the designer's) | `linux/cera/src/meet_*`, `shared/cera-call`, `linux/cera/src/preferences.rs`, the core's settings rows | W27P2 | M | Sonnet, high |

**W32** (cut 2027-01-02 from The next batch's critical line, D-0163: the maintainer, "this is critical btw."), started at once beside W31. One package: the Linux build's links, the tarball, the launcher and the release's check are one agent's start-up in the packaging scripts and the build's features; Opus, for the linking and the release's safety.

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W32P1 | 1 of 1 | **Linux starts whatever libraries the system has** | The next batch's critical line (D-0163): libvpx built in or shipped; no hard link beyond the launcher's checked base (Poppler's glib library among them); the launcher's check and dialog; the release's ldd check on Fedora and Bazzite | `linux/packaging/` (`cera-tarball.sh`, the launcher), `shared/cera-call`'s libvpx link, `ci/release.sh`, `linux/cera`'s PDF preview's link | | M | Opus, high |

**W33** (cut 2027-01-02 from The next batch's D-0162 line). One package: the orchestrator's card and skill, the register's script and its tests are one agent's start-up in `tools/agents/` and `.claude/skills/orchestrate/`, merged together with the PO's branch `po/d-0162`, never before it; judgment on the register's rules, so Opus.

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W33P1 | 1 of 1 | **One long-running instance again** | The next batch's D-0162 line, with `po/d-0162` (91e6328b) cherry-picked into the branch | `tools/agents/decisions.py`, `tools/agents/test.sh`, `tools/agents/hook.sh`, `.claude/skills/orchestrate/core.md` and `SKILL.md` | | M | Opus, medium |

**W34** (cut 2027-01-02 from the pool, each where the files already being worked on lead). The PDF helper (D-0158) and the unsteady player test are GNOME's attachment preview (`preview*.rs`), after W32P1, which touches how Poppler is loaded; Mail unified (D-0166) on GNOME is the mail window, the list and Go To that W31P2 is in, so it follows W31P2; its Mac half goes to the designer's pass with its Mail group, so the Mac sidebar is built once.

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W34P1 | 1 of 2 | **GNOME's attachment preview: PDF in a helper process, the player's test** | The next batch: GNOME's PDF preview moved out of Cera's process (D-0158); "Tests unsteady under load": `preview_player::a_sound_in_memory_plays_seeks_and_ends` | `linux/cera/src/preview*.rs`, a helper binary, the Flatpak manifest | W32P1 | M | Opus, medium |
| W34P2 | 2 of 2 | **Mail unified on GNOME, and the core's part** | The next batch: Mail unified (D-0166), the core's rules and GNOME's sidebar, list, filter menu and Go To rows; the Mac's half is the designer's | `cera_core`'s places, filters and Go To rows, `linux/cera/src/` (the sidebar, `finding.rs`, the list's header) | W31P2 | L | Sonnet, high |

**W35** (cut 2027-01-02 from The next batch's Go To review, D-0175, started at once: a read-only review, no builds). One package: the review is one agent's reading of the whole of Go To's design, history and code on both platforms; judgment, so Opus.

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W35P1 | 1 of 1 | **Go To reviewed: what it was, what was lost, two clear paths** | The next batch's Go To review line (D-0175) | read only: `cera_core::goto`, `pickers`, `commands`, `linux/cera/src/goto.rs`, `pickers.rs`, the Mac's Go To; a report in `docs/design/` | | M | Opus, high |

**W36** (cut 2027-01-02 from the High priority line of D-0174, right after the Linux beta). One package: the build service, the gate's choice by what changed, the merge train and the release's build are all `tools/agents/` and `ci/`, one agent's start-up; judgment on the machine's limits and measuring, so Opus. It changes the tools every agent uses, so it merges at a quiet point, with a note to the running builders.

| ID | Place | Package | Items (from the lines above) | Main files | After | Size | Model, effort |
|---|---|---|---|---|---|---|---|
| W36P1 | 1 of 1 | **One warm build for the machine, gates by what changed** | High priority: the build workflow (D-0174) | `tools/agents/` (gate.sh, merge.sh, worktree.sh, a build service), `ci/release.sh`, AGENTS.md's build lines, the `orchestrate` skill's "The machine" | W32P1 | L | Opus, high |

**Waves:** **F1** merged (FB, FR, FP, FC, FM3 and FI, 2027-01-01; SDK patches: FC 0039 to 0041, FI 0042 to 0044, FP 0045 to 0046, FM3 0047 (unused), FM1 0048 to 0049, FM2 0050 to 0051, E6 0052 to 0053 (unused), FF 0054 to 0055 (unused), FE 0056 to 0057 (unused), FG 0058 to 0059 (unused), W21P1 0060 to 0061 (unused), W21P3 0062 to 0063 (unused), W21P6 0064 to 0065 (unused), W21P7 0066 to 0067, W21P8 0068 to 0069, W21P2 0070 to 0071, MN4 0072 to 0073, W21P4 0074 to 0075 (unused), W21P5 0076 to 0077, MN5 0078 to 0079 (unused), MN6 0080 to 0081 (unused; its patch is Meet core's meet/0007), W22P1 0082 to 0083 (unused), W22P2 0084 to 0085 (unused), W22P6 0086 to 0087 (unused), MN8 0088 to 0089, W22P3 0090 to 0091 (unused), W22P4 0092 to 0093 (unused), W22P7 0094 to 0095 (unused), W22P5 0096 to 0097 (unused), W23P1 0098 (0099 unused), W23P2 0100 to 0101 (unused), W23P3 0102 to 0103 (unused), W24P1 0104 to 0105 (unused), W25P1 0106 to 0107 (unused), W25P2 0108 to 0109 (unused), W26P1 0110 to 0111, W27P1 0112 to 0113, W27P2 0114 to 0115, W27P3 0116 to 0117, W27P4 0118 to 0119, W28P1 0120 to 0121, W29P1 0122 to 0123 (unused), W30P1 0124 to 0125, W31P1 0126 to 0127, W31P2 0128 to 0129, W31P3 0130 to 0131, W31P4 0132 to 0133, W31P5 0134 to 0135, W31P6 0136 to 0137, W32P1 0138 to 0139, W34P1 0140 to 0141, W34P2 0142 to 0143; MN8 0088 to 0089 unused; the next free 0144). **F2**: FM1, FM2, E6, FM1b, FF, FE and FG merged (2027-01-01). **F3**: W21 (above), its packages started as their "After" merge; the Mac Calendar parts of W21P3 and W21P4 go with W21P7 (D-0081), and Reminders (W21P8) follows it. MK's row above is replaced by FM3,
FM1 and FM2. Then Meet's MN4 to MN7 (MN4 after FI, which settles the links and Join it builds on, and after the
maintainer's answer on the camera dot, "Proton Meet inside Cera"; Proton's Meet core sending the joining name in the
clear, from MN2, patched by MN6 (meet/0007), the maintainer reports it to Proton himself, from the draft in review/cera/d-0114-report-to-proton.md; no agent
sends it (D-0114, approved with his change 2027-01-02)).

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

- **Meet's hardware codecs on a real GPU** (W27P1, merged 2027-01-02): Intel or AMD through va, NVIDIA through
  nvcodec; the probe's table and a meeting sending VP9 or H.264 from hardware. The lab's VMs have no GPU, so W27P1 saw
  software only.
- **Meet on real hardware, with W27P2** (merged 2027-01-02): GNOME's VP9 decoded on an Intel, AMD or NVIDIA GPU; on a
  real Mac with a microphone and speakers, Echo Cancellation on and off heard in a call; VP9 from another client decoded
  on the Mac's media engine (Proton's VP9 flag on); the VP8 backup from the Mac to a client without H.264.
- **The tarball with the echo canceller built in and the Flatpak with the llvm22 extension** (W27P1): each built once
  and run in a meeting between the lab accounts (an agent's check, at the next release build).
- **"This and following" on a Google calendar in GNOME's Online Accounts** (W25P1, merged 2027-01-02): how EDS's
  Google backend writes the split, seen on the local and CalDAV backends only (they cut the old series by `COUNT` and
  make a new one under a new UID), since Google needs a person's own account.
- **Find a Time on a paid plan** (W25P2, merged 2027-01-02): the line in GNOME's event pane and on the Mac's
  event card, with real busy slots; seen only on the fake Proton and with canned slots, the lab accounts being free.
- **The first beta's findings** (the maintainer, 2026-12-28, on 0.1.0 build 202612271735), each fixed or decided since:
  the selection staying in place after a move, delete or archive (no jump to the top); the message's text zoom
  growing its box, not only the text inside it; a reply sent showing in its conversation at once, a pop-out's too;
  a reply's background the window's own; Go To one list in every window (built on GNOME, 2026-12-28; left: the
  composer's recipient menu and the event popover's own layout still in their own order, the Mac); the tray
  icon telling new mail at a glance, and its click showing what it should with no second step.
- **Busy Times and Show others when I'm busy on a paid plan** (E6, built on GNOME 2027-01-01; the Mac's by FE, 2027-01-01): the invitees' busy slots on the grid in Day and Week, each person's dot and Availability unknown, the one entitlements read and the busy-schedule counts, and the Calendar Settings switch writing MakesUserBusy (checked on the fake only; the lab accounts are free); on the Mac, the busy blocks W21P7 drew on the grid (2027-01-01) as GNOME draws them; Show or Hide Busy Times per person and the card's dots (W21P4, 2027-01-01); the Mac's card rows and Show or Hide per person (W22P6, 2027-01-02).
- **The Mac composer's booking link** (MF, W22P2, 2027-01-02): Insert's booking link, which needs a booking page (a paid plan).
- **The Mac's Meet window** (MN5, 2027-01-02): a real camera, microphone and speakers (the VMs have none); the
  camera prompt's app name; the speaking outline; the waiting room against a paid room.
- **The Flatpak's camera and microphone in a meeting** (W22P4, 2027-01-02): the Camera portal's prompt and a real
  camera and microphone (the GNOME VMs have neither).
- **A person's Files From Them** (W22P5, 2027-01-02): a file row seen from a sender outside the lab accounts (between
  the lab accounts every file comes from a My Card).
- **The Mac's Meet devices** (MN8, 2027-01-02): a real camera, and choosing between several real microphones and
  speakers; the refused camera's line (the VMs have no camera).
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
guarded the SDK's waste it found (patches 0034 to 0038). W23P1 (2027-01-02) moved every calendar-write test onto
Proton's whole answer. Nothing is left here.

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

**The native packages** (from `docs/design/meet-native-spike.md`, on MT1's switch and route) are all merged, MN8 last
(the Mac's screen share and devices, 2027-01-02, wire unchanged); what is left of them is below.
   Left of MN4 (GNOME's Meet window and Open Meet Links In, merged 2027-01-02, wire protocol 66), to check: the Flatpak
   builds and installs with meet (MN6, 38 MB), and a meeting joined from it shared the screen through GNOME's ScreenCast chooser (W22P4, 2027-01-02); the Mac's Open Meet Links In row and the
   Meet app opening, seen on a Mac test VM (MN5 saw Cera offered and chosen there; the Meet app's choice is left). MN4 turned native Meet on by default in GNOME's build, so the
   next release ships it.
   **The release that first ships native Meet is 3.0.0** (maintainer, 2026-12-31: "once meet is released natively,
   that will be a marker for v3.0"): built with `ci/release.sh build --version 3.0.0`, whatever the commit subjects
   since the last stable would count to.
   When Meet in Cera is called stable by the maintainer, its Beta comes off and Cera becomes Open Meet Links In's
   default for anyone who has not chosen, on both platforms (D-0105).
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
- *5E, contacts into Proton from the system's:* Left: KDE Plasma's Akonadi.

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
   confirmed by the maintainer, 2027-01-01, D-0035). Left: KDE Plasma's Akonadi; on the Mac,
   following EventKit's and Contacts' changes as they happen, as GNOME follows EDS's (W25P1), where the Mac still
   runs every 15 minutes.
2. **The system's calendar, opt-in:** built into EDS (GNOME's top bar, package 5D) and on the Mac; Akonadi (Plasma's
   clock) is left, off by default, per calendar (ARCHITECTURE.md, "The system's calendars and contacts").
3. **The rest of syncing with the system's own:** contacts and calendars out from Proton, two-way designed before it
   is built.
4. **Spike: Vox Nubis as a provider of the event card's Add Video Call menu** (D-0139, approved 2027-01-02): one
   provider interface, Proton Meet first, on the family's channel (docs/design/goto-apps.md); Vox Nubis making a
   Nextcloud Talk conversation with its own login and returning its link to Cera's card, on GNOME and the Mac, with
   the Flatpak cost; a report for the maintainer before anything is built. Work in Cera and Vox Nubis both.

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
MB2 39, MG2 40, MI2 41, ME 42, MR 43, MV 44, MG3 45 and MP 46 (unused), MR2 47, MM 48, MP2 49 (unused), FP 50 (unused), FC 51 (unused), FM3 52, FI 53, FM1 51 (reserved, FC's unused number), FM2 54, E6 55 (unused), FF 56, FE 57, FG 58 (unused), FM1b 59, W21P1 60 (unused), W21P3 61, W21P6 62 (unused), W21P7 63, W21P8 64 and W21P2 65, MN4 66, W21P4 67, W21P5 68, MN5 69, MN6 70 and W22P1 71; W22P2 72 and W22P6 73; MN8 74, W22P3 75, W22P7 77; W24P1 85 (82 unused), W25P2 84 (W25P1's 83 unused), W23P2 79, W23P1 80 and W23P3 81 unused; MN8 left 74 unused, W22P4 76, W22P5 78; W21P8's 64 stands; W26P1 86, W27P1 87, W27P2 88, W27P3 89, W27P4 90, W28P1 91 (unused), W29P1 92 (unused), W30P1 93, W31P1 94, W31P2 95, W31P3 96, W31P4 97, W31P5 98, W31P6 99, W32P1 100, W34P1 101, W34P2 102 (reserved); the next free is 103.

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

Each passes alone and has failed in a gate while other agents built on the machine. A test that fails only under
load measures by time: it is fixed by what it measures (a signal from the code that its work is done, a clock the
test drives), never by a longer wait or a looser bound (maintainer, 2026-12-31). A test fixed leaves this list.

- `cera-dev` panicked "task 64 was cancelled" after `update-event` once (2026-12-29, an agent's run): looked at on
  2026-12-30, not reproduced offline, and no join of a task in Cera's path; needs the panic's backtrace from the next
  time (`RUST_BACKTRACE=1`); `cera-dev` prints a backtrace with every panic since W23P1 (2027-01-02).
- `views::a_feed_says_a_page_is_asked_until_it_comes` (cera-core): failed once in W27P2's gate under load, passed alone three times and in the next two gates (2027-01-02).
- `preview_player::a_sound_in_memory_plays_seeks_and_ends` (linux/cera, W27P3): the "played to its end" assert timed out at 20 s in W30P1's gate, and failed once in three runs alone in the toolbox (2027-01-02), so it is not load alone: a test that waits on the player's clock, to be driven by a signal of its end.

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
