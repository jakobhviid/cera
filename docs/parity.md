# Feature parity: GNOME and the Mac

Every user-facing feature of the GNOME app (`linux/`, M2) and the Mac app (`mac/`, M3), side by side, and why they
differ where they do, as Vox Nubis's `docs/parity.md`. Both apps are to have every feature (maintainer, 2026-12-26):
a difference is the platform's own way of doing the same thing, never a feature one of them lacks for good.

**States:** Built; Partly (what is missing is in the notes); Not built; N/A (not applicable on that platform); In
work (on a branch now); Designed (in DESIGN.md, not built). "(unchecked)" after Built: built, but not checked on
that platform's lab VM.

**Why they differ:**
- **on purpose:** the platform's own way (Ctrl and ⌘, the menu bar, the top bar icon), with the reason.
- **not yet (M2, M3):** a milestone of ROADMAP.md brings it.
- **gap:** nothing plans it yet; each gap gets a recommendation below the tables.
- **not planned:** allowed by the rules but kept off the list by the maintainer's choice.

A blank "why" means both apps are the same there.

**Kept current:** a change that adds or changes a user-facing feature on either app updates its row here in the same
commit, and before each release the list is read against both apps.

**Design:** how each platform does it is decided in DESIGN.md (from the design notes in `docs/design/`). On the Mac
Cera follows Apple's own apps (Mail, Calendar, Contacts) where they lead and the Mac's conventions always; on GNOME
it is native to GNOME, and where GNOME has no answer it takes the Mac's (maintainer, 2026-12-26). The GNOME column
covers KDE Plasma too, where the same GTK app runs; rows for Plasma alone say so. Rows marked Designed were added
from DESIGN.md on 2026-12-26. Keys are in `docs/shortcuts.md` and not repeated here: Ctrl on GNOME, ⌘ on the Mac, each
platform's own apps' keys (on purpose).

## Summary

| State | GNOME | Mac |
|---|---|---|
| Built | 78 | 0 |
| Partly | 45 | 0 |
| Designed | 82 | 179 |
| Not built | 4 | 24 |
| N/A | 9 | 15 |

Of the 218 rows, 114 are **not yet** (built on GNOME and the Mac's in M3, or later on both; 37 of them
differ **on purpose** too), 1 **not planned**, 57 more **on purpose**, 7 for another reason (a check they wait
on, what Proton cannot give, what is left out on both), and 39 are the same on both. No gaps.

## Accounts and the app

| Feature | GNOME | Mac | Why they differ |
|---|---|---|---|
| Sign in through Proton's page in the browser, the code shown | Built | Not built | not yet (M3) |
| Several accounts, merged in one inbox, each row labelled by account | Built | Not built | not yet (M3) |
| Add an account from the window | Built (main menu) | Not built | not yet (M3) |
| An account Proton signs out shown at once, with Sign In Again | Built (banner) | Not built | not yet (M3); on purpose: a banner on GNOME, a list row and the sidebar's key on the Mac (no banners in the Mac's look) |
| Accounts named by Proton's display name | Built | Not built | not yet (M3) |
| Sign an account out | Designed | Designed | |
| Tray or menu bar item, running with no window open | Partly | Designed | on purpose: a StatusNotifierItem where there is a tray and the Background portal without one in a Flatpak on GNOME; `MenuBarExtra` on the Mac. Not yet: the Background portal (its leave to run with no window, which a Flatpak needs; the portal refuses a program outside a sandbox). Built and seen in GNOME 50's top bar with the AppIndicator extension: the item, Run in Background (on by default), the one "Cera is still running" notice where no tray shows the icon, launching again raising the last window |
| Run in Background (GNOME) / Stay in the Dock without a Window (Mac), in General | Built | Designed | on purpose: closing the last window keeps Cera running on GNOME (on by default); the Mac's Dock icon stays by default |
| Show in Top Bar (GNOME) / Show in Menu Bar (Mac), in General | Built | Designed | on purpose: the tray's item is passive when off, and the desktop hides it |
| Launching Cera again raises the window last used | Built | Designed | on purpose: GApplication's one instance on GNOME; the Mac's reopen of the running app |
| Sign-in waiting page: code, Open the Page Again, Copy Link, Cancel, ends after nine minutes | Designed | Designed | |
| An account already in Cera said so when added again | Designed | Designed | |
| Open at Login offered once after the first sign-in, saying why | Built | Designed | on purpose: an XDG autostart entry running `cera --background` on GNOME, the Background portal's autostart in a Flatpak (GNOME 50's portal refuses a program outside a sandbox; the Flatpak path is unchecked until there is one), `SMAppService` on the Mac. Built and seen on the lab VM: the offer, the switch in Preferences, General (found by Go To), the entry, a start with no window |
| Account labels in merged views (the primary address until the person names the account), optional tint per account | Partly | Designed | not yet: the primary address built on GNOME (merged lists' rows, the sidebar's sections); naming and the tint later |
| New items in a merged view use the selected place's account, shown before saving | Designed | Designed | |
| Three windows (Mail, Calendar, Contacts), each restoring its place | Designed | Designed | on purpose: titles "Cera Mail" and so on on GNOME (the overview tells them apart); the content as title on the Mac (HIG) |
| A window switcher in each window's sidebar header: Mail, Calendar and Contacts as three icon toggles, the current one on, the keys in the tooltips | Built (unchecked) | Designed | on purpose: GNOME's linked toggles as the header's title, with the main menu at its end (Contacts' menu moved above its sidebar, and both in the list's header with no sidebar); the Mac's segmented control in the sidebar column's toolbar. Not yet: the Mac (M3) |
| Several Mail viewer windows; a conversation in its own window | Designed | Designed | on purpose: Mail's viewer tabs on the Mac ("Prefer tabs"); GNOME windows do not tab |
| Windows fold to phone width | Partly | N/A | not yet: the Mail window folds (the places over the list below 1000sp, the list and the conversation as pages below 700sp), Calendar's and Contacts' later; on purpose: libadwaita's adaptive layouts; the Mac has minimum sizes for tiling instead |
| Moving between the windows by key, menu, tray and dock | Partly | Designed | on purpose: the main menu's first section and the desktop file's actions on GNOME; the Window menu and the Dock menu on the Mac. Not yet: on GNOME Mail, Calendar and Contacts by Ctrl+Alt+1, 2 and 3, each main menu's first section and Go To ("Go to Calendar", "Go to Mail", "Go to Contacts"), one window of each raised when asked for again; the tray is built (its Calendar, Contacts and Mail items); the desktop file's actions (Calendar, Contacts, New Message, New Event, as options of the one program, run by the same mechanism as the tray's items) are built; the Mac (M3) |
| Every command in a fixed menu bar | N/A | Designed | on purpose: GNOME has header bars, context menus and Go To; the Mac's menu bar holds every command in eleven fixed menus |
| Go To across Mail, Calendar and Contacts (Vox Nubis's palette: ranked, learning, kinds and keys on every row, `>` for commands, held to DESIGN.md's rules) | Partly | Designed | not yet: built in Mail on GNOME ("Go to Inbox" and the other places, people, commands, learning, a letter typed in the list opens it, a "›" on rows that open a list in place, Escape and Backspace back, Home and End, Ctrl+K closing, the last row and Ctrl+Shift+K handing the text to the search field with its key shown), on `quickpick` copied from Vox Nubis and one list (`linux/cera/src/goto.rs`) whose rows are the core's (`cera_core::goto`); settings found by name, Enter opening Preferences at the row lit (`cera_core::settings_rows`); in the Calendar window its calendars (Hide, Show and Show Only, as each stands), events by title from every window, and its commands from the core's table (`cera_core::calendar_commands`); in the Contacts window every contact (Enter opens their actions, Show Contact first) and its commands from the core's table (`cera_core::contacts_commands`); Forget in Preferences, Privacy and Security; the Mac's in M3 |
| Go To's commands act on the selection (move, label, archive, trash, spam, snooze, read, star, reply) | Partly | Designed | not yet: archive, trash, spam, read, star, delete, Move to…, Label As…, filter and sort built on GNOME from the core's table (`cera_core::commands::rows`, only what would do something), with rows selected "Move to <folder>" before "Go to <folder>", "Label As <label>" and "Remove Label <label>", and Star and Unstar, Mark as Read and Unread each in its own direction, both on a mixed selection with how many each changes and the toggle key on the one it does; Reply, Reply All, Forward and Forward as Attachment built on GNOME (one row selected, not in Drafts or Scheduled), opening the inline reply; snooze with Snooze |
| Calendar Go To settings | Built | Designed | GNOME: opens Preferences through Mail; Mac: not yet (M3) |
| Go To's message mode (search mail from any window) | Designed | Designed | |
| A search field always shown in every window, its suggestions Go To's message mode, Return listing all results | Partly | Designed | not yet: built in Mail on GNOME (the suggestions under the field on Go To's own list, from the core's `cera_core::finding`: "Search Mail for “…”" first, people as From tokens, With Attachments, dates, accounts, the messages on this computer, Proton's below once typing rests, the states in words; Return's results with the scope "All Mailboxes" or the place shown and a switch between them, "Search All Mailboxes" from No Results, the note on what Proton searches; Escape gives the mailbox back); To, Subject, Label and Folder tokens, Calendar's and Contacts' fields later; on purpose: a `GtkSearchEntry` with chips and a popover over the list on GNOME, the scope an `AdwToggleGroup`; the toolbar's search field with Mail's tokens and scope bar on the Mac |
| Move to… and Label As… as searchable pickers (most used first, Suggested, New Folder and New Label, Label As or Remove Label per row, a selection across accounts merged by name, Undo) | Built | Designed | not yet: the Mac (M3); the targets, the merge, the counts and the rows are the core's (`cera_core::pickers`, `cera_core::goto`), the labels counted from the store as the list opens; on purpose: Go To's list narrowed to one verb on GNOME, opened by its key or in Go To's place from "Move to…  ›" and "Label As…  ›" |
| A person's and an event's actions in Go To, a "›" list opened with Enter | Partly | Designed | not yet: a person's in Mail on GNOME (the person at the top, Show Mail, New Message with them in To, Copy Address, most used first, filtered by typing, Escape or Backspace back); an event's from every window on GNOME (the event at the top with its time and calendar, Open, which shows it in the Calendar window with its popover, Join Meeting when it has a link, and for an invitation Accept, Maybe and Decline but the answer given and Show Invitation in Mail; GNOME's go-next arrow marks the row); Email Attendees and Duplicate there, Edit Contact (or Add to Contacts… for a person who is not a contact) there, and in the Contacts window a contact's list has Show Contact, Edit Contact, then New Message, Show Mail and Copy Address; New Event With comes with the Calendar window's form; the Mac (M3) |
| The next message selected after a triage action (Next, Previous, Back to the List) | Built | Designed | not yet: the Mac (M3); on GNOME Preferences, Mail, Reading, After Archiving or Deleting, the choice the core's (`cera_core::preferences::AfterMove`) |
| Message stepping | Built | Designed | GNOME: header arrows and conversation menu; Mac: not yet (M3) |
| Several rows selected (Shift and Ctrl with arrows or clicks), the pane saying how many, the commands acting on all | Built | Designed | not yet: the Mac |
| No single-letter keys; every command on a key with a modifier | Designed | Designed | |
| Tray or menu bar menu: next event with Join, today, invitations, unread, New Message, Event, Contact, windows, sign in again, Quit | Built | Designed | seen in GNOME 50's top bar with the AppIndicator extension: the next event with Join, the unread line, every action, the focus a click's window takes. Unseen live: the invitations and sign-in lines (tested only). The events come from the store, while the Calendar window is open and 30 minutes after |
| Tray or menu bar icon states: unread, must sign in, offline | Built | Designed | on purpose: the family's exclamation mark on GNOME, a key on the Mac. Seen in GNOME 50's top bar with the AppIndicator extension: the unread dot from the real item; the sign-in and offline icons through a stand-in item with Cera's icon files (no account is signed out for a check). Their colour versions wait for the tray's colour option |
| Next event's title as text in the bar (option, off) | N/A | Designed | on purpose: GNOME's tray shows icons only; the Background portal's status line shows the next event instead |
| Status line in GNOME's Background Apps | Designed | N/A | on purpose: GNOME's way for an app with no tray; the menu bar item covers it on the Mac. Not yet: the Flatpak, since GNOME 50's portal refuses `SetStatus` to a program outside a sandbox (checked 2026-12-27); the tray's tooltip carries the line meanwhile |
| Unread count of the top bar icon (Inbox Only, All Unread, None), in General | Built | Designed | on purpose: GNOME's tray dot and status line; the Mac's Dock badge is the next row. Read from the store alone, with no request |
| Unread count on the dock icon (Inbox Only, All Unread, None) | Designed | Designed | on purpose: the Unity count for docks that read it on GNOME (GNOME's dash shows none); the Dock badge on the Mac |
| Dock icon with no window open | N/A | Designed | on purpose: stays by default, as Mail's, with "Stay in the Dock without a Window" (maintainer, 2026-12-26); GNOME's dash shows running apps on its own |
| First close says once that Cera still runs, with Quit | Designed | N/A | on purpose: a GNOME app usually quits with its window; on the Mac staying open is the norm |
| Quit in the main menu | Built | N/A | on purpose: without a tray GNOME has no other visible Quit; the Mac has ⌘Q and the Cera menu |
| Desktop search: contacts, events, messages by subject and sender, never bodies | Designed | Designed | on purpose: GNOME Shell's search provider, answered from the running app and switched in GNOME Settings; Spotlight on the Mac, opt-in, since its index lives outside Cera |
| Default app for `mailto:`, `.ics` and `.vcf`; `webcal:` subscribes | Designed | Designed | on purpose: chosen in the desktop's Default Apps on GNOME and Plasma; Mail's Default Email App setting on the Mac |
| Events mirrored into the system calendar (opt-in, off, per account and calendar; says it copies decrypted events out) | Designed | Designed | on purpose: Evolution Data Server on GNOME (the top bar's calendar), Akonadi on KDE Plasma (its clock; unverified), EventKit on the Mac |
| Syncing contacts and calendars with the system's own (per account and address book or calendar, off, one way from Proton first) | Not built | Not built | not yet: later, after the basics; where its settings live is in DESIGN.md |
| Times in the desktop's clock format | Partly | Designed | not yet: the Mail list follows it on GNOME, rows drawn already when it changes keep theirs until drawn again; on purpose: GNOME's setting; on KDE Plasma its clock's 12 or 24-hour choice, else the region's; the system's on the Mac |
| Shortcuts and Focus filters | N/A | Designed | on purpose: App Intents and Focus are the Mac's; GNOME has no equivalent |
| Settings or Preferences, one set of settings (DESIGN.md's table) | Partly | Designed | not yet: on GNOME the window (Preferences…, Go To, Ctrl+comma) with Accounts (the accounts, Add Account…), Mail (Reading, Composing) and Privacy and Security; the pages and rows still waiting for their features later (DESIGN.md, "Settings and Preferences"); the Mac's in M3; on purpose: a window with a sidebar of pages on GNOME (the family's); Mail's tabbed Settings on the Mac |
| Cera's own settings kept on this computer (`settings.json`), each applied as it changes | Built | Designed | not yet (M3); the model and its defaults are the core's (`cera_core::preferences`) |
| Mark Messages as Read: When Opened, After 2 Seconds, Manually | Built | Designed | not yet (M3) |
| Default Reply: Reply or Reply All on the conversation's Reply button, the keys unchanged | Built | Designed | not yet (M3); on purpose: the split button's main act on GNOME; the toolbar's Reply on the Mac |
| Forget What Go To Has Learned (Go To, Move to…, Label As…), asking first | Built | Designed | not yet (M3) |
| Get Beta Versions, a setting | N/A | Designed | on purpose: the Mac's in-app updates (Sparkle) need a channel; GNOME chooses by what it installs (`cera@beta` or the stable cask, a release's Flatpak), as Vox Nubis's does |
| Proton's settings read from and written to Proton, marked so | Partly | Designed | not yet: on GNOME Group Messages into Conversations, Show Sender Images, Undo Send, Sign Messages to Outside Recipients, Attach Public Key, Load Remote Content, Load Embedded Images, Block Email Trackers, Collect Usage Diagnostics and Show Week Numbers, Week Starts On, Default Calendar, Show a Secondary Time Zone, Secondary Time Zone, Add Invitations Automatically and Add Proton Meet Links Automatically, each account's own (one row per account with two or more); Categories with the Inbox's switcher; the Mac's in M3. Which calendars show is this computer's unless Show and Hide Calendars on Every Device is on (maintainer, 2026-12-27) |
| Notifications posted, withdrawn when handled elsewhere, opening the right place | Designed | Designed | on purpose: `GNotification` on GNOME, `UNUserNotificationCenter` on the Mac |
| Notification content hidden on the lock screen | Designed | Designed | on purpose: the portal's display hint (unverified on GNOME 50) or a setting on GNOME; the system's previews setting on the Mac |
| Keyboard shortcuts list | Built | Designed | not yet VM-checked on GNOME; on purpose: GNOME uses `AdwShortcutsDialog` (Ctrl+?), built from the core's command tables; Help ▸ Keyboard Shortcuts read from the menus on the Mac. VM check pending |
| Undo of the last action | Built | Designed | not yet: the Mac; on purpose: a toast with Undo and Ctrl+Z on GNOME (moves and marks; Delete Forever asks instead); ⌘Z alone on the Mac (no toasts in the Mac's look). Both: ten minutes at most, refused with its reason when the rows moved or were deleted elsewhere since (`OpenAccount::undoable`, the core's) |
| Window-level notices (offline, Proton waiting, version refused, auto-reply on) | Designed | Designed | on purpose: one `AdwBanner` on GNOME; rows in the list and the sidebar's foot on the Mac |
| Empty, loading, offline and error states as DESIGN.md says | Designed | Designed | |
| A kind of request the core's request guard stops (a loop in Cera), said once with the account and the counts | Built | Not built | not yet: the Mac (M3); a toast in the window in use on GNOME (Mail's, the Calendar's or the Contacts', whichever is in front) (ARCHITECTURE.md, "The request guard") |
| Password-scoped actions open Proton's page | Designed | Designed | on purpose: an external-link icon on the item and a toast on GNOME; an alert first on the Mac, whose menus carry no icons |
| Sign Out asks, with no default button | Designed | Designed | |
| AI Agents page for the MCP server | Designed | Designed | |
| App icon choice: any of the thirty-two looks (eight designs, day or night, red or violet seal) for the light style and for the dark | Designed | Designed | on purpose: Preferences, Appearance on GNOME, through the launcher entry's icon, hidden in the Flatpak; Settings, General on the Mac, the Dock's icon while Cera runs; defaults Tablet on GNOME, Square Tablet on the Mac (DESIGN.md, "The icon") |
| Top bar icon choice (Colour Icon: the envelope in colour, or the bar's own colour) | Built | N/A | on purpose: in Preferences, General beside Show in Top Bar on GNOME (not Appearance); on the Mac the menu bar item's template icon follows the system |
| KDE Plasma: the same GTK window, no Plasma interface of its own | Designed | N/A | on purpose: as Vox Nubis; a Kirigami frontend stays possible later |
| KDE Plasma: tray icons in the panel's colours (KDE's `current-color-scheme`) | Designed | N/A | on purpose: Plasma's tray; the Mac's template image follows the menu bar |
| KDE Plasma: Cera's own copies of the Adwaita icons Breeze lacks | Designed | N/A | on purpose: Breeze is Plasma's theme; the Mac uses SF Symbols |
| KDE Plasma: notifications through Plasma's own server, buttons included | Designed | N/A | on purpose: outside a sandbox GLib talks to Plasma's server; the portal in the Flatpak |
| KDE Plasma: a KRunner runner beside the search provider | Designed | N/A | on purpose: KRunner is Plasma's search; Spotlight on the Mac |

## Mail

| Feature | GNOME | Mac | Why they differ |
|---|---|---|---|
| Each place's list, newest first, conversations in Proton's conversation mode, unread in bold, more as one scrolls | Built | Not built | not yet (M3); on purpose: bold alone on GNOME (GNOME's mail apps), semibold with Mail's blue dot on the Mac |
| Senders by name, the address on hover | Built | Not built | not yet (M3) |
| Each account's folders (nested) and labels, with live counts | Built | Not built | not yet (M3) |
| A message read | Designed | Designed | |
| The composer | Partly | Designed | not yet (M2, M3): on GNOME a new message or a draft in its own window, From over every account, the format bar (flat, wrapping, its choice remembered), drafts saved as one types with a failure shown as one, Delete Draft, a draft opened from Drafts; the layout from the review (`docs/design/review-composer.md`): title and close above, everything about sending in one bottom bar with Send at its end; recipients as tokens with Proton's encryption state; Send through the action queue with Undo Send and Schedule Send; the inline reply with Pop Out; attachments (their row below); Password and Expiration with the lines above the body; Send's tooltip says when no recipient can be sent to, or which file it waits for. Attach Public Key in the "…" menu (its row below). Not yet: Insert (with Calendar); left out: Sign and Request Read Receipt (their row below). The Mac's layout differs on purpose (Mail's toolbar) |
| Merged places with a disclosure to each account, shown on hover and focus and while open | Built | Not built | not yet (M3) |
| Account sections: a heading with the account's avatar that closes and opens, a closed one counting its folders' unread | Built | Not built | not yet (M3); remembered across runs later, on both |
| About, with the non-affiliation notice | Built | Not built | not yet (M3) |
| Sent, Drafts and Scheduled name the recipients | Built | Not built | not yet (M3) |
| Favorites in the sidebar, first nine on keys | Designed | Designed | |
| Folder and label management: new, subfolder, rename, colour, delete | Built | Designed | not yet: the Mac. On GNOME: New Folder… and New Label… at the section headers, in Go To and from Move to…'s and Label As…'s last row; New Subfolder…, Rename…, Colour and Delete… in the sidebar's row menu |
| Empty Spam, Empty Trash, Mark All as Read | Built | Designed | not yet: the Mac. On GNOME in the sidebar's row menu and Go To; Mark All as Read is one request to Proton and is undone |
| Drop a message on a folder to move, on a label to add it | Designed | Designed | |
| Account problem shown in the sidebar | Designed | Designed | on purpose: in the banner on GNOME; a symbol at the account's header on the Mac |
| Smart Mailboxes (saved searches kept on this computer) | Not built | Not built | not planned: far down the list; allowed by ARCHITECTURE.md, "What Cera may keep itself" |
| List header: place, unread count, New Message, Search, filter | Designed | Designed | |
| Filter: Unread, Starred, With Attachments, To Me, one account; Sort By Date, Sender, Subject, Size, Unread First (Cera's own, over the store), per mailbox | Partly | Designed | not yet: built on GNOME (Unread by Proton's own filter, the rest, To Me by each account's own addresses, and every other order over the store, kept per mailbox); the Mac's in M3 |
| Row marks: account, attachment, expiring, snoozed or scheduled, count, star, label chips (two and "+3") | Partly | Not built | not yet: account, attachment, count (a pill beside the senders) and star built on GNOME; the rest, and the Mac's in M3 |
| Row avatars: sender pictures by DESIGN.md's rules (contact photo, Proton's logo with the verified mark, a known domain's website icon, initials) | Built | Designed | not yet: the Mac; the rules are the core's (`cera_core::senders`); Show Sender Images (Proton's) in Preferences, Mail, Reading on GNOME, followed at once |
| A lookalike sender's warning in the conversation | Built | Designed | not yet: the Mac |
| Rows dated: the time today, Yesterday, the weekday, the day, the date | Built | Not built | not yet (M3) |
| Body preview lines | N/A | N/A | Proton's list carries no preview: bodies are end-to-end encrypted (checked 2026-12-26) |
| Categories (Primary, Social, Promotions, Newsletters, Transactions, Updates) | Designed | Designed | on purpose: an `AdwToggleGroup` on GNOME; Mail's category buttons and View ▸ Show Mail Categories on the Mac |
| Hover actions: Archive, Trash, Snooze, Read or Unread | Designed | Designed | |
| Swipes on rows | N/A | Designed | on purpose: GTK lists have no swipe-action pattern; Mail's trackpad swipes on the Mac |
| Selection mode with check buttons for touch | Designed | N/A | on purpose: GNOME's selection mode; the Mac selects with the pointer and keys |
| "3 Messages Selected" with batch actions | Designed | Designed | |
| Row context menu, grouped by meaning | Built | Designed | not yet: the Mac. On GNOME for list rows, the Mail sidebar's rows and the Calendar sidebar's rows (Show Only This Calendar, Calendar Settings…, Delete Calendar…; Share… and Export… wait for their windows) |
| Conversation newest at the top (Mail's default), oldest first as a setting | Built | Designed | not yet (M3): on GNOME read ones folded, Preferences, Mail, Reading, Show Newest Message at the Top; oldest first, the view goes to the first unread and the inline reply sits at the foot |
| A long thread opens its newest and four unread messages, the other unread ones behind "N more unread messages"; a body that cannot be decrypted shows its text under a notice; a body that crashes the web view says so with Try Again | Built | Not built | not yet (M3); on GNOME the bodies are read four at a time and the web views made near the view |
| A conversation shown follows its thread: new messages added at the newest end, flags changed in place, a deleted conversation said so in words with the way back to the list | Built | Not built | not yet (M3); on GNOME a banner over what was read, or a page when it was never read, in place with no request |
| Conversation or single-message mode, Proton's setting | Built | Not built | not yet (M3); on GNOME followed by the lists and changed in Preferences, Mail, Reading, the lists following at once |
| Conversation actions: Reply, Archive, Trash, Move to, Label As, Snooze, the rest in menus | Partly | Designed | not yet: Reply (a split button with Reply All, Forward and Forward as Attachment), Archive, Trash, Move to…, Label As… and the menu (Reply, Reply All, Forward, Forward as Attachment, Mark as Read or Unread, Star, Spam or Not Spam, Move to…, Label As…, Delete Forever… in Trash and Spam) built on GNOME; Snooze later; on purpose: header bar and menu on GNOME; toolbar groups and the Message menu on the Mac |
| Snooze: Proton's times (Tomorrow, Later This Week, This Weekend, Next Week), Custom… on a paid plan; conversation mode only | Designed | Designed | |
| Forward as Attachment | Built | Designed | not yet: the Mac (M3); on GNOME on the Reply button's arrow, in the conversation's menu and among Go To's commands: a new message with the newest message attached as an `.eml`, nothing quoted; a message dragged from the list onto a composer waits for the list's drag of messages |
| Lock with words and popover, key fingerprint, Trust This Key | Designed | Designed | |
| Proton badge; trackers shield with its list | Designed | Designed | |
| Notices above the body: phishing verdict, expiry, remote content, unsubscribe | Partly | Designed | not yet: up to three shown on GNOME, Proton's verdict first, with Load and Show; Unsubscribe's button later; not yet seen on live mail (the lab's mail has none) |
| Remote content blocked, loaded through Proton's proxy | Built (unchecked) | Not built | not yet (M3); built on GNOME, not yet seen on live mail with blocked content; Load Remote Content, Load Embedded Images and Block Email Trackers in Preferences, Privacy and Security on GNOME |
| Links open at once; asked only with a reason (misleading text, lookalike, hidden address, another app, suspect message), the reason said; Proton's confirmation setting not followed | Built | Designed | not yet: the Mac's in M3; on GNOME the reasons the core's, and Preferences, Privacy and Security, Ask Before Opening Links (Only When Suspicious, Always) |
| A message's body sandboxed: no scripts, nothing loaded but its own pictures; a wide body shrunk to fit | Built | Not built | not yet (M3); on purpose: WebKitGTK with a content filter on GNOME, WKWebView on the Mac; on GNOME drawn on the GPU where it works and on the CPU where WebKit's GPU path would paint it blank (`CERA_WEBKIT_GPU`), which the Mac's WKWebView does not need |
| Link address on hover | Designed | Designed | on purpose: a tooltip on GNOME; Safari's status bubble on the Mac |
| Attachments: preview, open, save, save all, drag out | Built | Designed | on purpose: a preview dialog on GNOME; Quick Look on the Mac. On GNOME cards under the body (icon, name, size; no file fetched to draw one), a click or Space previews (a picture, or text, in a dialog with Open and Save…), the card's menu has Preview, Open and Save…, Save All… asks for a folder; save writes from memory to the chosen place, open uses the private folder of decrypted files; drag out in the row below. Not yet: thumbnails |
| Dark backgrounds for messages, off by default; a sun or moon on the open message, in its menu and in Go To (Light or Dark Message) flips just that message | Built | Designed | not yet: the Mac (M3: Mail's Show with Light Background is the model); on GNOME the switch shows only in the dark style |
| Message text zoom | Built | Designed | not yet: the Mac (M3) |
| Show Headers, Show Original, Save as File, Print | Built | Designed | not yet: the Mac (M3); on GNOME each message's "…" menu, the conversation's menu, the keys and Go To; Show Headers and Show Original read the store (Show Original is the headers and the body as sent, no file), Save as File writes an `.eml` and asks first for a message that expires, Print goes through the print dialog with the subject, From, To and date above the body |
| Spam, Report Phishing, Block Sender, Unsubscribe | Designed | Designed | |
| Person pane beside the conversation | Designed | Designed | on purpose: an end-side split view on wide windows on GNOME; Mail's inspector on the Mac |
| Search: server search, filters as tokens, scope, results open at the message, the field always shown | Partly | Designed | not yet: built on GNOME (Proton's search with From, attachments and dates as its own fields, every mailbox or the place shown); results open the message alone, not its conversation at it; the Mac in M3 |
| Message bodies searched with the local encrypted index (opt-in) | Designed | Designed | |
| Reply inline with Pop Out; "Reply in a New Window" setting | Built | Designed | not yet: the Mac (M3); built on GNOME: Reply, Reply All and Forward inline at the top of the conversation (at the foot when it reads oldest first), the fields folded to one line, Pop Out, Escape, one per conversation kept while another shows; Preferences, Mail, Composing, Reply in a New Window opens each in a window at once |
| New message in a window of its own | Designed | Designed | |
| From: every address and alias, grouped by account | Designed | Designed | |
| Create a Hide-My-Email alias from From, if the SDK offers it | Designed | Designed | |
| Recipient tokens with encryption state and a menu | Built | Designed | not yet (M3): on GNOME To, Cc and Bcc as tokens completed from every open account's contacts and groups (Go To's engine and rules), the SDK's lock, warning or error on each, a menu with Edit, Copy Address, Move to the other fields and Remove, tokens dragged between fields (their row below); the person popover and the token menu's Show Contact later |
| Schedule Send: Tomorrow at 08:00, Monday at 08:00 (each with its date), Custom… on a paid plan; Edit… on a scheduled message | Built | Designed | not yet: the Mac (M3); on purpose: a split button on GNOME; Send's menu and the Message menu on the Mac. Custom… seen only in code and tests (the lab accounts are free) |
| Format bar behind "Aa", keys work without it | Designed | Designed | |
| Password protection for outside recipients | Built | Designed | not yet: the Mac (M3); on purpose: a footer button and popover on GNOME (Password, Repeat, Hint, the 28 days stated), the line above the body and "Password protected" on outside tokens; a toolbar item and sheet on the Mac |
| Expiration | Built | Designed | not yet: the Mac (M3); on GNOME 1 hour, 1 day, 3 days, 1 week and Custom… each with its time, the choice in force marked, "Expires in 1 day" on the button, the line above the body naming recipients it cannot reach, Send asking first; on purpose: as Password |
| Plain Text and Rich Text, one message and the account's default | Built | Designed | not yet: the Mac (M3); on GNOME a radio pair in the composer's "…" menu and Ctrl+Shift+T, asking first when formatting or pictures would be lost, saved with the draft; Format for New Messages (Proton's) in Preferences, Mail, Composing; on purpose: a radio pair in the menu on GNOME, Mail's Make Plain Text and Make Rich Text in the Format menu on the Mac |
| Attach Public Key | Built | Designed | not yet: the Mac (M3); on GNOME a check item in the composer's "…" menu, from the account's Proton setting, the key a chip like any file, kept with the draft and sent, kept across a From change; the account's setting in Preferences, Mail, Composing |
| Sign, Request Read Receipt | Not built | Not built | left out on both: Proton's SDK keeps no read-receipt flag on a draft (a patch, for the maintainer) and signs mail to outside recipients only as the account's setting says, which none of Proton's apps offers per message (DESIGN.md, "The composer") |
| Insert Free Times, Insert Booking Link | Designed | Designed | |
| Attachments by button, drop, paste; inline pictures; size refused at once | Built | Designed | not yet: the Mac (M3); on GNOME Attach (the file chooser, several at once), a drop anywhere, a paste, a picture dropped or pasted into the text going inline, chips with upload state, Retry and Remove, refused at once over Proton's 25 MB and 100 files, Send waiting for every upload, a forward's files kept, files over the limits refused while a drag hovers, saying why. Left: Alt to ask Inline or Attach |
| Drafts saved as one types; close never asks; draft state shown | Designed | Designed | on purpose: in the footer and a "Draft saved" toast on GNOME; in the window's subtitle on the Mac |
| Undo send | Built | Designed | not yet: the Mac (M3); on purpose: a toast with Undo and Ctrl+Z on GNOME (a notification with no Mail window open); the sidebar's foot and ⌘Z on the Mac; the delay (Off, 5, 10, 20 seconds) in Preferences, Mail, Composing on GNOME |
| Not sent: Open Draft, Retry; offline sends wait and go | Built | Designed | not yet: the Mac (M3); Retry only where sending again may help; Outbox rows not built on either |
| Signatures per address from Proton | Designed | Designed | |
| Writing Tools in the composer | N/A | Designed | on purpose: Apple Intelligence is the Mac's; GNOME has none |
| Spelling in the composer | Built | Designed | on purpose: libspelling on GNOME, where the system has it (the tarball runs without it); the system's text services on the Mac. not yet (M3) |
| Filters, auto-reply, blocked senders edited in the app | Designed | Designed | on purpose: the account's page on GNOME; a Filters tab and the Accounts tab on the Mac (Mail's Rules) |
| New-mail notification: Archive, Mark as Read, Reply | Designed | Designed | on purpose: many at once summarised on GNOME (HIG); grouped by conversation on the Mac |

## Calendar

| Feature | GNOME | Mac | Why they differ |
|---|---|---|---|
| The Calendar window | Partly | Designed | not yet: reading, making and changing, and invitations built on GNOME (every open account's calendars merged, followed from Proton within a poll; events made, moved, copied, changed and deleted, each undone; invitations answered, the Invitations row, attendees invited and removed; Year; the weeks around today filled ten seconds after start-up, so it opens on its events, then three months back and twelve ahead paced in the background); the calendars' settings and Search next; the Mac (M3) |
| Sidebar: mini month, calendars by account with checks, shared, subscribed, holidays | Built | Designed | not yet: the Mac (M3); on GNOME the calendars grouped per account as the web calendar groups them, a person mark for shared and a feed mark for subscribed, checks remembered on this computer (a calendar not yet chosen shows as Proton's web calendar shows it), or with Show and Hide Calendars on Every Device read from and written to Proton's `Display` (maintainer, 2026-12-27); week numbers before the mini month's days with Proton's setting; a row's menu comes with the calendars' settings |
| Show only one calendar | Built | Designed | on purpose: Ctrl+click on GNOME (and Go To's Show Only); Calendar.app's ⌥⌘-click on the Mac. Not yet: the Mac (M3) |
| Day, Week (7 or 5 days), Month, Year | Partly | Designed | on purpose: a toggle group moving to a bottom bar when narrow on GNOME; Calendar.app's segmented control on the Mac. Not yet: Day, Week (7 days, or 5 from Preferences' Days per Week: Monday to Friday), Month and Year built on GNOME, with the core's layout (a busy week capped at three all-day rows and four columns, the rest counted and opening the day; Year's twelve mini months, the days shaded by how many events they hold, a click on a day opening Day and on a month's name Month, its events read from the store with a year's first look asking Proton once; the header's short title from the core, `Period::short_title`, in the locale's names, which the Mac will take from its date formatter; a view drawn again in place); the Mac (M3) |
| Agenda when narrow | Built | N/A | on purpose: GNOME Calendar's narrow layout (at most 700sp, Day stays, the month's days with events and today); the Mac has no narrow window |
| Search events (title, place and notes) as a list by day | Built | Designed | on purpose: a search bar under the header (Ctrl+F) on GNOME, finds in the grid's place, Escape giving it back; Calendar.app's toolbar field on the Mac. Both search what the computer holds (the weeks already looked at), as Proton cannot search events on its server. Not yet: the Mac (M3) |
| Secondary time zone as a second ruler | Built | Designed | not yet: the Mac (M3). On GNOME a column of hours before the main one with both zones' cities, from Proton's Show a Secondary Time Zone and Secondary Time Zone (each account's own; the first account's shows) |
| Working hours tinted, where Proton has them | Built | Designed | on purpose: Proton keeps no working hours, so GNOME tints the hours outside Preferences' Day Starts and Day Ends (Cera's own, 08:00 to 18:00 at first) and opens scrolled to the start; not yet: the Mac (M3) |
| Now-line | Built | Designed | on purpose: the accent colour on GNOME; Calendar.app's red on the Mac. Not yet: the Mac (M3) |
| Pending invitations hatched; declined hidden unless shown | Partly | Designed | not yet: on GNOME an unanswered invitation hatched with an outline, declined ones hidden, or faded and struck through with Preferences' Show Declined Events (Cera's own, off); the Mac (M3) |
| Events waiting offline or refused, marked | Partly | Designed | not yet: on GNOME an event waiting offline has a clock and says so; one Proton refused with changing events; the Mac (M3) |
| Drag to make, move, resize, copy | Partly | Designed | on purpose: Ctrl copies on GNOME, ⌥ on the Mac. Not yet: built on GNOME (across empty time and a double click, each a placeholder on this computer that is made at Proton only once something is changed, an event moved across days and times, onto the all-day row and back, in Month to another day, its bottom edge, Ctrl to copy, a ghost with its time, springing at the grid's side, over ‹ › and the mini month, Escape); onto another calendar or account, out of the window, the top edge, the view control's spring later; the Mac (M3) |
| Move a selected event by keys | Partly | Designed | on purpose: Alt+Shift+arrows on GNOME (its Ctrl+Alt+arrows switch workspaces), ⌃⌥ arrows on the Mac. Not yet: built on GNOME, a burst of presses one change; the Mac (M3) |
| New Event in natural language, parsed by the core, English and Danish first | Partly | Designed | not yet: built on GNOME (the header's "+" and Ctrl+N open one line, read live in the core: title, time, place and invitees from contacts, shown part by part before Return; Add Details… opens the form filled in; Go To's "New Event “…”" row in the Calendar window); the same row in Mail's Go To, date ranges and "tonight" later; the Mac (M3) |
| Event popover that edits simple fields in place | Partly | Designed | not yet: built on GNOME (title, All Day, the start's and end's date and time, calendar, place and notes, each saved as one leaves it, a repeating event's or one with invitees' once as it closes; its menu Edit…, Duplicate, Delete; read only for one that cannot be changed, saying why; for an invitation Accept, Maybe and Decline and Show Invitation in Mail; for the organiser each attendee's answer and Invite or Edit Attendees… opening the form); the Mac (M3) |
| Full event form | Partly | Designed | on purpose: GNOME Calendar's editor dialog on GNOME; Calendar.app's inspector (⌥⌘I) on the Mac. Not yet: built on GNOME (title, place, All Day, times, the time zone, Repeat in Proton's choices, calendar, notifications, attendees as tokens completed from contacts with each one's answer, a Proton Meet link, notes, Delete Event); Repeat's Custom… and Email Attendees… later; the Mac (M3) |
| Get Info for a calendar or event | Built | Designed | on purpose: Calendar Settings… on GNOME (a calendar's name, colour, description, length and notifications for new events, read-only with its reason for one that is not the person's own); Calendar.app's Get Info (⌘I) on the Mac. Not yet: the Mac (M3); an event's Get Info is its popover on GNOME |
| Per-event time zones | Partly | Designed | not yet: on GNOME the form's Time Zone (one for the event, among the zones Proton keeps); a zone per end and the Mac later |
| Repeating events: this, all future, all | Partly | Designed | not yet: built on GNOME, each change and delete asking as the web calendar offers (no All Future Events from the first event); the Mac (M3) |
| Invitees told before an update or delete is mailed | Partly | Designed | not yet: built on GNOME, asking what the change mails ("Send Invitation to 1 Invitee?", "Send Update to 3 Invitees?", "Send Cancellation to 1 Invitee?", "Send Mail to 4 Invitees?", nothing for a change that mails no one), "Delete and Notify", a repeating one with invitees both in one alert, Undo asking again; the Mac (M3) |
| Undo of a change to an event, by key and toast | Partly | Designed | not yet: built on GNOME (Ctrl+Z and the toast's Undo: an event made, changed, moved, copied, deleted, an occurrence deleted alone; not a change to following events or a series deleted whole); the Mac (M3) |
| Copy and Paste, Duplicate of events | Partly | Designed | not yet: built on GNOME (Ctrl+C, Ctrl+V at the empty time chosen, Ctrl+D); the Mac (M3) |
| Invitees named | Designed | Designed | on purpose: "Attendees" as GNOME Calendar says; "Invitees" as Calendar.app says |
| Reminders by notification or email | Partly | Designed | not yet: an event's own reminders set in the form on GNOME (or the calendar's); the notifications themselves and the Mac later |
| Add Proton Meet Link; automatic links as Proton's setting says | Built | Designed | not yet: the Mac (M3). On GNOME in the event form and the popover, made as the web calendar makes them; Proton's automatic link added when a new event with invitees is saved, the form saying so first with Turn Off and Don't Add (maintainer, 2026-12-27); Remove Meet Link |
| Join Meeting in the popover, notification and tray | Partly | Designed | not yet: on GNOME in the popover and Go To, for Proton Meet and the links the web calendar recognises; the notification later; the tray's Join item is built and seen in the top bar; the Mac (M3) |
| Invitations list: Accept, Maybe, Decline, Show Invitation in Mail | Partly | Designed | on purpose: a sidebar row on GNOME; Calendar.app's toolbar inbox on the Mac. Not yet: built on GNOME (the row with its count under the mini month, a popover of every account's invitations waiting, half a year ahead, each answered there or shown in the grid); the Mac (M3) |
| An invitation in Mail is a calendar card; Show in Calendar; Show Invitation in Mail | Partly | Designed | not yet: built on GNOME (the card above the body with the event, the answers and Show in Calendar; an outside attendee's answer applied as it opens and said; Show Invitation in Mail from the popover, Go To and the Invitations row); the day's strip, Update Calendar and Remove from Calendar later; the Mac (M3) |
| A note with an answer | Designed | Designed | not yet: Proton keeps one (the attendee's encrypted comment); the SDK's answering sends none |
| Share a calendar: people and links, in Proton's words | Designed | Designed | on purpose: a dialog on GNOME; a sheet on the Mac |
| New calendar, subscribe by URL, holidays | Designed | Designed | |
| Delete a calendar on Proton's page | Designed | Designed | |
| Booking pages: listed with Copy Booking Link, booked events marked, editing where Proton's API allows | Designed | Designed | the first step after the basics, on both (maintainer, 2026-12-26) |
| Import and export `.ics` (a basic) | Designed | Designed | |
| Show one account's calendars | Designed | Designed | on purpose: also a Focus filter on the Mac |
| Calendar settings: default calendar, week start, days, day hours, week numbers, zones, declined, automatic invitations | Built | Designed | not yet: the Mac (M3). On GNOME Preferences' Calendar page: Week Starts On, Show Week Numbers, Default Calendar, Show a Secondary Time Zone, Secondary Time Zone, Add Invitations Automatically and Add Proton Meet Links Automatically (Proton's, each account's own), Days per Week, Day Starts, Day Ends, Show Declined Events (off: Proton keeps none) and Show and Hide Calendars on Every Device (off; maintainer, 2026-12-27) (Cera's own); Time zones per event is the event form's |
| Reminder notifications: Join, Snooze | Designed | Designed | on purpose: the next 24 hours also handed to the system on the Mac, so they fire after a quit; GNOME has no such service |
| Invitation notifications: Accept, Maybe, Decline | Designed | Designed | |
| Grid accessible by screen reader and keyboard | Partly | Designed | not yet: on GNOME each event a button with its title, time, calendar and state, in reading order by Tab, Return opening its popover; not yet heard with a screen reader; the Mac (M3) |

## Contacts

| Feature | GNOME | Mac | Why they differ |
|---|---|---|---|
| The Contacts window | Partly | Designed | not yet: built on GNOME, seeing the contacts (every open account's contacts merged and grouped by letter, sorted by first name or surname, written First Last or Last, First, searched by name and address, the card with New Message, Show Mail and Copy Address, following Proton with no request of its own, a card that is not whole saying what it lacks in a line at its top with no Edit on it, one banner when offline and changes that cannot be sent saying why with Try Again, Undo for ten minutes and asking first when the contact changed elsewhere, a card fetched only once the selection has rested, every card and picture kept on this computer by a paced fill after start-up, a contact or group deleted or changed elsewhere told in words and followed through Proton's refresh by its Proton ID, a form for it keeping what was typed; editing, below); the card's other sections and the rest below later; the Mac (M3) |
| Groups sidebar by account; free plans told why in one line | Partly | Designed | on purpose: hidden with one account and no groups on GNOME (GNOME Contacts' two panes); always there on the Mac (Contacts.app). Not yet: built on GNOME (All Contacts and each account's groups with their members; the line for a free plan); a contact dropped on a group, making and renaming groups |
| List: sort, name order, letter headings, account label | Built | Designed | not yet: the Mac; kept for the window's life, not across runs |
| Batch: Add to Group, Export, Merge, Delete | Partly | Designed | not yet: Delete… is built on GNOME (several contacts selected in the list with Ctrl and Shift clicks, asked first, one request however many; no Undo, as Delete Forever in Mail); Add to Group, Export and Merge later |
| Card with actions: New Message, New Event, Copy Address | Partly | Designed | not yet: built on GNOME with New Message, Show Mail and Copy Address; New Event waits for the Calendar window's form and a contact dragged there; the Mac (M3) |
| Encryption section: keys, pinning, Encrypt and Sign, PGP scheme, import key | Designed | Designed | on purpose: expander rows on GNOME; a sheet from the Card menu on the Mac |
| Recent Mail and Upcoming Events on the card, from the store | Designed | Designed | |
| Signed card shown; failed signature said | Designed | Designed | |
| Edit in place, Add Field, saved against Proton's copy | Partly | Designed | on purpose: on GNOME the card becomes a form in place with Cancel and Save in its header (Ctrl+L, Ctrl+S or Ctrl+Return, Escape), the list out of reach meanwhile as in GNOME Contacts, every field shown with Add rows rather than an Add Field… menu; Save writes against Proton's fresh copy, keeps what the form does not show, and is taken back with Ctrl+Z or the toast's Undo. Not yet: each address's and number's type (the core keeps a type unchanged, `ContactFields` has none), the name's parts, the picture; the Mac (M3) |
| New Contact (header button, Ctrl+N, Go To), Add to Contacts… | Built | Designed | not yet: the Mac. On GNOME the same form, the account asked with two accounts (the first choice the group shown's, else the card's), Add to Contacts… from a person's list in Mail's Go To filled with name and address (the row waits for people who are not contacts: Mail's Go To lists only contacts as people so far); Undo deletes it |
| Join and leave groups from the card | Partly | Designed | not yet: built on GNOME (a Groups section with Remove from Group and Add to Group, dimmed with the reason on a free plan, Undo); not tried live, since the lab accounts are free plans; the Mac (M3) |
| New contact from pasted text | Designed | Designed | |
| Photos | Designed | Designed | on purpose: a file chooser and crop on GNOME; the system's picture picker on the Mac |
| Duplicates within one account, merge | Designed | Designed | on purpose: also a "Possible Duplicates" row on GNOME (GNOME Contacts); Look for Duplicates… on the Mac (Contacts.app) |
| vCard import and export, drag out (a basic) | Designed | Designed | |
| Share a card | Designed | Designed | on purpose: a QR code on GNOME (GNOME Contacts); the system's sharing on the Mac |
| Person popover from any name, Add to Contacts | Partly | Designed | not yet: built on GNOME for the sender's and each recipient's name in a message's head (the core's `person_actions`: Show Mail, New Message, Show Contact and Edit Contact or Add to Contacts…, Copy Address; the New Contact form filled in the message's account; Enter or Space opens it); not on invitees, attendees or search rows, and without the lock, New Event With…, Block Sender…, Recent Mail, Upcoming or the pinned key; the Mac (M3) |
| Drag a contact to a composer, the grid or New Message | Designed | Designed | |

## Drag and drop

Every drag is in `docs/design/drag-and-drop.md`, adopted 2026-12-26.

| Feature | GNOME | Mac | Why they differ |
|---|---|---|---|
| Copy and move modifiers on drops | Designed | Designed | on purpose: Ctrl copies, Shift moves (Files, Mutter, KWin); ⌥ copies, ⌘ moves (Apple) |
| A drop's other meaning asked in a menu | Designed | N/A | on purpose: Mutter's Alt or middle-button Ask; the Mac has none, so the context menu and Go To serve |
| Refusal reason shown while dragging | Designed | Designed | on purpose: in GNOME's drag icon (GTK draws no refusal cursor); the not-allowed badge and the passing line on the Mac |
| Spring-loading of folders, the sidebar, Calendar's views and periods | Designed | Designed | on purpose: a fixed 1 second on GNOME (no system setting); the system's delay and force click on the Mac |
| Drag images with a count | Designed | Designed | on purpose: a `GtkDragIcon` card; the system's stack and badge |
| Message onto another account: refused, a copy once import exists | Designed | Designed | |
| Cards and events onto another account: copied, never moved | Designed | Designed | |
| Folders nested and reordered by drag, Favorites by drag | Designed | Designed | |
| Recipient tokens dragged between fields | Built | Designed | not yet: the Mac (M3); on GNOME a token dragged moves to another field of the composer (Ctrl copies), copies to another composer, goes out as "Name <address>", the field outlined while it hovers; the token menu's Move to To, Cc or Bcc for the keys; address text dropped from elsewhere becomes tokens |
| Message into a composer attached as `.eml`; event as details and `.ics` | Designed | Designed | |
| Calendar spring-loading over the views, ‹ ›, mini month, edges | Partly | Designed | not yet: on GNOME the grid's side, ‹ › and a day of the mini month (a fixed second); the view control and the Mac later |
| Calendar copy-drag | Partly | Designed | on purpose: Ctrl on GNOME (Alt is Mutter's Ask and a window move on some desktops); ⌥ on the Mac. Not yet: built on GNOME; the Mac (M3) |
| `.eml` and `.mbox` import by drop | Not built | Not built | depends on a check: an SDK import |
| Drag out written only when asked; staging | Built | Designed | on purpose: a waiting content provider and a file in the runtime folder on GNOME; a file promise on the Mac. Built on GNOME for an attachment card and a message's head (an `.eml`); not for the list's rows (the Mail drag package). In a Flatpak the file-transfer portal is still to build (the Flatpak package) |
| Expiring messages kept from drag out | Built (unchecked) | Designed | on GNOME a card or head of a message that expires does not drag, and says when it expires and to use Save…; Save as File… asks first |
| Files dropped on the app's icon | Designed | Designed | on purpose: on Plasma's task and docks that pass files; GNOME's dash takes no file drops; the Dock does |
| Tray and menu bar item as drop targets | N/A | N/A | neither protocol has drops |
| Drops announced to screen readers | Designed | Designed | on purpose: `gtk_accessible_announce`; the Mac's announcement notification |
