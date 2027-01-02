# The Mac revamp: the frame, Settings and Cera Mail

The first part of the Mac revamp (D-0049), on the Mac's direction (DESIGN.md, "The maintainer's direction", D-0047):
the general look and feel of Apple's own apps, improved where clear newer guidelines apply, Apple's newest Human
Interface Guidelines read before each decision, controls placed as Apple's apps place them. This note covers the
frame shared by the three apps (Settings, the menus, the menu bar item, the windows' common parts, the states and
moving between areas). Each app's own window (its sidebar, list, toolbar and content) is FM1's (Mail) and FM2's
(Calendar, Contacts), which take the rules of "Toolbars" and "States" below. Written 2027-01-01 (FM3), before the
build; DESIGN.md holds what was built.

## What was read

Apple's pages, read on 2027-01-01 from developer.apple.com/design/human-interface-guidelines (their own change logs
give the dates):

| Page | Last changed | What it settles here |
|---|---|---|
| [Settings](https://developer.apple.com/design/human-interface-guidelines/settings) | 2024-06-10 | ⌘, and the app menu; no settings button in a toolbar; the window's title is the pane shown; the last pane shown comes back; minimize and zoom dimmed; systemwide settings never repeated |
| [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars) | 2026-06-08 | familiar symbols; icon colours only where they serve a purpose; at most two levels; nothing critical at the sidebar's foot |
| [Split views](https://developer.apple.com/design/human-interface-guidelines/split-views) | 2025-06-09 | the selection stays lit in the pane that leads to the detail; the thin divider |
| [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars) | 2025-12-16 | a useful title, never the app's name, under 15 characters; the standard Back button, no "Back" in words; system symbols without borders; one prominent action at the trailing end; leading, centre and trailing groups; every item also in the menu bar |
| [Windows](https://developer.apple.com/design/human-interface-guidelines/windows) | | the system's window frame; nothing critical in a bottom bar; "window" in what the person reads |
| [The menu bar](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar) | 2025-06-09 | the system's menus in the system's order (the app's, File, Edit, Format, View, the app's own, Window, Help); the same items always, dimmed not hidden; a menu bar extra shows a menu, not a popover; the person decides whether it is in the menu bar; the Dock menu as another way |
| [Loading](https://developer.apple.com/design/human-interface-guidelines/loading) | 2025-06-09 | show something at once; the system's progress indicators; the person may do other things meanwhile |
| [Accessibility](https://developer.apple.com/design/human-interface-guidelines/accessibility), [Keyboards](https://developer.apple.com/design/human-interface-guidelines/keyboards) | | Full Keyboard Access reaches everything; Reduce Motion honoured; Control-Tab moves between groups of controls |

Apple's own apps, looked at on test VM 2 (macOS 27.2.1, build 26B131): System Settings (Keyboard, Notifications,
Internet Accounts, and its search), and Cera's own Settings as built before this revamp. No demo account was needed:
System Settings is the pattern the maintainer chose for Settings (D-0050), and the three apps' windows are FM1's and
FM2's.

## Settings

**What System Settings does on macOS 27.2.1.** A window of fixed width (about 715 points: a sidebar of about 215, the
page beside it), as tall as the person makes it. The sidebar: a search field at the top, the account, then the pages
in runs with a space between the runs, each page a small rounded square tile in its own colour with a white symbol,
and its name. The page: the window's toolbar holds Back and Forward together in one capsule and the page's name as
the title. The page's rows sit in grouped boxes; a box's title is bold, outside and above it, with a line of
secondary text under the title where the group needs saying. Each row: its title, a secondary line under the title
where it needs one, and its control at the trailing end (a switch, a pop-up button with its value, a value in
secondary text with Edit…). A button that stands alone sits at the trailing end of its own row ("Keyboard
Shortcuts…", "Text Replacements…"). A list of things (Internet Accounts, each app under Notifications) is a box of
rows, each with its picture, its name, a secondary line and a chevron, opening that thing's page in place, with Back
in the toolbar; "Add Account…" sits at the trailing end under the box. Search lists results in the sidebar's place,
each with its page's path ("General → Sharing").

**What Cera's did.** The `Settings` scene as a toolbar of tabs, 600 by 520 points. At that width the tab row
overflowed: Privacy and Security, Shortcuts and AI Agents were behind a » chevron, so a person saw seven of ten pages.
Every account's rows were on one long Accounts page, one after another. A row's line of meaning was drawn under its
whole control, so under a button standing at the trailing end; per-account settings listed the accounts with no
indent, under the title, with Proton's note after the meaning; Mail Rules (Auto-Reply, Filters, Folders and Labels,
Blocked Senders, Signatures) opened a sheet of a fixed 520 by 440 with its own Back and Done. The window's title was
the tab's name; the sidebar's symbols were plain.

**What changes** (built in FM3):

- **The window is System Settings':** the `Settings` scene (⌘,, the app menu's Settings…, minimize and zoom dimmed by
  the system) holding a split view of the same proportions: 715 by 600 points, the pages scrolling within it. It is not
  resized (Settings: "a settings window accommodates the size of the current pane, people don't need to expand the
  window"), and SwiftUI's Settings window cannot be. The toolbar is System Settings' one row, Back and the page's
  title, where SwiftUI's Settings window would put the title above its items. The sidebar lists the core's pages in the core's order (`settings_rows::Page`), in GNOME's runs with a
  space between them (Accounts and General; Appearance and Notifications; Mail, Calendar and Sync; Privacy and
  Security; Shortcuts Outside Cera and AI Agents), each page with a tile as System Settings draws them. The Sidebars
  page asks that icon colours "serve a clear purpose" and follow the accent colour otherwise; System Settings itself,
  the pattern the maintainer chose, keeps a fixed colour for each page, and here the colour is what tells ten pages
  apart at a glance, so each page keeps one (Accounts blue, General grey, Appearance black, Notifications red, Mail
  blue, Calendar red, Sync green, Privacy and Security blue, Shortcuts grey, AI Agents purple), as System Settings'
  own pages of the same kind do.
- **The page:** the toolbar's title is the page's name (Settings: "update the window's title to reflect the currently
  visible pane"); the rows in grouped boxes as now, each box titled by the core's group. Each row is System Settings'
  row: the title, the core's line of meaning under it in secondary text, and the control at the trailing end; a
  Proton setting's "Your setting in Proton, the same on every device" under the meaning with its shield. A setting
  with a control for each account is a row with its title and meaning, then one indented row per account, its label
  and its control (System Settings' "Show Notifications:" and its rows under it). A button whose words say what the
  row does stands at the trailing end of the row, with the row's title and meaning at the leading end.
- **Accounts as System Settings' Internet Accounts:** a box listing each account (its tint's dot, its label, its
  address, a key symbol and "Must sign in again" where Proton signed it out) with a chevron, each opening that
  account's page in place, titled with its label, Back in the toolbar; "Add Account…" at the trailing end under the
  box, with the core's line. The account's page has the core's rows in GNOME's groups: the account's own (Name, Tint,
  Address), Plan and Storage, Mail Rules, Security, and Sign Out… apart at the end.
- **Mail Rules open in place,** as System Settings' drill-downs do: Auto-Reply, Filters, Folders and Labels, Blocked
  Senders and Signatures are rows with a chevron, each pushing its page onto the account's, Back in the toolbar. What
  such a page opens to edit one thing (a filter's builder, a Sieve filter, a folder or label, a signature) is a modal
  task with Save and Cancel, so it stays a sheet (HIG, Sheets), now as tall as its form up to the window's height
  rather than a fixed 440 points.
- **The page shown comes back:** the window opens at the page Go To named, else the app's own page (Mail's, Calendar's,
  Sync for Contacts, as GNOME's Preferences opens at the window's page), else the last page shown in the run.
- **Moving by keyboard:** the sidebar takes the arrows; Tab moves through the page's controls as every form does, with
  the system's focus ring (Full Keyboard Access); Back is ⌘[ as in System Settings and Finder.
- **Reduced motion:** scrolling to the row Go To named animates only when Reduce Motion is off.

**Left as they are:** a Settings window in each app over the same settings (the process model, decision 6); the
core's words and order, untouched by the layout; Go To finding every setting by name.

**The search field at the top of the sidebar** (FF, D-0059, the maintainer, 2027-01-01: "Yes. Go to also stays. They
are complimentary for different purposes and scope"), written 2027-01-01 before the build. What System Settings does
on macOS 27.2.1: a search field above the account and the pages, "Search" its placeholder; typing replaces the sidebar's
pages with the results, each a row with its page's tile, the setting's name and its place under it ("General →
Sharing"), the best first; a click opens that page with the setting in view; clearing the field brings the pages back.
The HIG's Search fields page (2026-06-08): the placeholder says what is searched; search as the person types; the most
relevant results first. Cera's, on both platforms, from one filter in the core (`cera_core::settings_rows::find`, over
the same words Go To finds a setting by: its title, its keywords, its group and its page's title):

- **The field** at the sidebar's top, above the first run of pages, its placeholder "Search Settings" (GNOME:
  "Search Preferences"); ⌘F on the Mac and Ctrl+F on GNOME put the focus in it, as in System Settings and GNOME
  Settings.
- **As the person types** the pages give way to the results in the sidebar's place: a page whose title matches first (its
  tile and its title, opening the page), then each setting found, its page's tile, its title, and its place under it in
  the dim text ("Mail · Reading"; "Accounts · Work · Blocked Senders" for an account's own, so two accounts' rows differ),
  in the order of how well the words match (Go To's tiers), then the catalog's order. **No Results** with the words
  typed where nothing matches (the shared empty state).
- **Choosing a result** (a click, or Return on the one selected; the first is selected as the results come, so from the
  list alone a person can tell what Return opens, Go To's test) opens its page beside the results and brings the row
  into view, lit for two seconds as Go To's result lights it; the results stay, so a second result is one more click.
  Escape in the field, or clearing it, brings the pages back with the page shown selected.
- **Go To's settings rows stay** as they are: Go To finds a setting from any window and opens Settings at it; the field
  filters within the Settings window.

## The menus

**What Apple's guidelines and apps do.** The system's menus in the system's order: the app's menu, File, Edit,
Format (Mail), View, the app's own menus, Window, Help. An item that does not apply is dimmed, never hidden.

**What Cera's did.** The core's menus, with their titles, keys and order, right; but Cera Mail's and Cera Calendar's
menu bars read the app's menu, Edit, View, File, Mailbox…: SwiftUI shows no File menu for a `Window` scene, so the
core's File went in as a menu of the app's own, after View.

**What changes:** File comes back to its place after the app's menu in all three apps, put there once the system has
made the menu bar and again whenever SwiftUI makes it anew.

## The menu bar item

**What the guidelines say.** A template symbol in the menu bar's colour; a menu, not a popover; the person decides
whether it shows (Settings, General, Show in Menu Bar, on by default as decided); a Dock menu as another way to the
same acts. Cera's follows all four.

**What Cera's did beyond them:** a last group headed "Checks, until Settings has them", with Post a Test Notification,
Open at Login and Show Next Event in Menu Bar.

**What changes:** the group goes; Settings, General has Open at Login and Show Next Event in Menu Bar, and the test
notification stays a launch argument for the checks on the test VMs (`-postTestNotification YES`).

## The menu bar item redesigned (FF, D-0064)

The maintainer, 2027-01-01 (D-0064): "on the Mac specifically we need to redesign the menu bar interaction in general.
The Mac is not constrained here. This means that the idea of showing next up and more functions here like modern
calendar apps do is. Possible. Just as easy join buttons in a modern interface." Written 2027-01-01 (FF), before the
build; DESIGN.md holds what was built. GNOME's and Plasma's tray stay the flat menu (a StatusNotifierItem gives them
nothing else).

**What was read** (developer.apple.com/design/human-interface-guidelines, 2027-01-01, through the pages' own data):

| Page | Last changed | What it settles here |
|---|---|---|
| [The menu bar](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar), Menu bar extras | 2025-06-09 | "Display a menu, not a popover, when people click your menu bar extra. **Unless the app functionality you want to expose is too complex for a menu**, avoid presenting it in a popover"; a symbol in black and clear, which the system colours; the menu bar is 24 points tall; the person decides whether it shows; never rely on it being there (the Dock menu as another way) |
| [Popovers](https://developer.apple.com/design/human-interface-guidelines/popovers) | | a small amount of information or functionality, a few related tasks; closes on a click outside or once an item is chosen; only as big as its content; one at a time; never a warning in one; "avoid using the word popover" in what people read |
| [Materials](https://developer.apple.com/design/human-interface-guidelines/materials) | | Liquid Glass's regular variant for "components [that] have a significant amount of text, such as alerts, sidebars, or popovers", which the system's own components take by themselves: nothing of Cera's draws glass |

**How modern calendar apps do it** (their own help pages, 2027-01-01): Fantastical's menu bar item opens its Mini
Window, today's and the coming days' events with the next one first, and can show the upcoming call's Join button in the
bar itself; Notion Calendar's lists the upcoming events with a Join on each meeting and can show the next event's title
or time beside its icon, with how far ahead it warns as a setting; MeetingBar's whole purpose is the next meeting and its
Join. What they share: **the next meeting first, with its Join one click away, never behind a submenu; the rest of the day
under it; the event's own colour; the app a click away.**

**Why a popover, against the Menu bar page's default.** Cera's flat menu (9B) had to split what a glance needs into rows
that each do one thing: the next event, then a row of its own for Join; three messages as one line each, cut at 48
characters, the account's full address after them (D-0038). Two acts on one thing (open the event, join its meeting) and
two lines of one message are "too complex for a menu", the exception the page names; every modern calendar app's item
is a panel for the same reason. It is still a menu bar extra's panel: it opens under the icon on one click, closes on a
click outside, Escape or a choice, and is only as tall as what it holds.

**The panel** (SwiftUI's `MenuBarExtra` in its window style, 340 points wide, the system's material; every word, row,
order, colour and destination the core's, `cera_core::remote::menu_bar::Panel`, from the same reading as the tray's):

1. **Alerts**, only while there are any, each a row with its symbol, its words and, where something can be done, a
   button at the trailing end: an account to sign in again ("Jane Doe must sign in again", **Sign In…**); Proton out of
   reach ("Offline: Cera cannot reach Proton", no button); an update found ("Cera 0.2.0 is available", **Update…**).
2. **Up Next:** the next timed event not over, today's, else tomorrow's first, as a box of its own: a bar of its calendar's
   colour along its leading edge, the title in bold, the times and how soon under it ("14:00 to 15:00 · in 8 min",
   "until 15:00 · now", "Tomorrow 09:00 to 09:30"), its place on a third line where it has one, and **Join** at the
   trailing end, named by its service as the Calendar names it ("Join Proton Meet", "Join Zoom Meeting"). Join is there
   whenever the event has a meeting link, prominent (the accent's filled button) from ten minutes before it starts until
   it ends, as the tray's Join row is offered, and a plain bordered button before that, so an early join is one click
   too. A click on the box opens the event in Cera Calendar, its popover open. With no event left today or tomorrow, the
   box is not there. Prominent only for a service Cera names (an unknown link's Join stays plain, since Cera cannot tell
   it is a meeting's). **The Up Next box and the Today and Tomorrow rows are one list in the core,
   `cera_calendar::up_next`** (D-0072, the maintainer, 2027-01-01: the Calendar's sidebar's Up Next, planned, is "the
   same list"): which events are still to come today and tomorrow, in what order, which is next, and each one's Join;
   the panel and the sidebar draw it, neither decides it.
3. **Today and Tomorrow:** the rest of today after the next, then tomorrow's, each under its heading, timed first and
   all-day after (at most five today and three tomorrow, as the store holds the two days); a row is the calendar's colour
   as a dot, the time ("14:00", "All Day") in a fixed column, the title, and a small Join where the event has a link.
   Under them, the invitations waiting ("Invitations (2)…", opening Cera Calendar's Invitations) and, dimmed, "Not
   updated since 14:05" while the calendar's poll is held back.
4. **Mail:** the Inbox's head, "Inbox" with the count at the trailing end ("12 Unread"), opening the Inbox; then the three
   newest unread messages over every open account, each two lines: the sender (by their card's name) in bold and the time
   at the trailing end ("14:05", "Yesterday", "28 Dec"), the subject under it, one line, cut at its end by the layout
   rather than at 48 characters. **How a row names its account (D-0038):** with two accounts or more open, the row leads
   with the account's tint as a small dot (the mark that stands for the account everywhere, "Account names") and ends
   its second line with the account's label, its name else its address, in the dim text, cut in its middle where it is
   long ("jane.doe…@proton.me"), whole in the row's tooltip and in what VoiceOver reads. Two accounts never look the same
   (their tints and labels differ), and a long address no longer widens the panel. With one account, no dot and no label.
5. **New:** New Message, New Event and New Contact as one row of three buttons of one width, each its symbol over its
   words, as Control Center's buttons.
6. **The foot:** Mail, Calendar and Contacts at the leading end, each the app's icon as a button with its name as its
   tooltip and label; at the trailing end a menu button (`ellipsis.circle`) holding Settings… and, apart, Quit Cera (the
   menus' rule: what ends the app last, in a group of its own).

**Keyboard and VoiceOver:** the panel takes the keyboard focus when it opens; Tab and Shift+Tab move through its
controls in the order above, Return or Space presses the one with the focus ring, Escape closes it. Each row is one
element with the core's spoken words (the event "Design review, 14:00 to 15:00, in 8 min, Work"; a message "Anna Berg,
Re: Budget, 14:05, Work"), its Join a button of its own after it.

**Left as they are:** the icon and its four states; Show in Menu Bar and Show Next Event in Menu Bar (the next event's
title beside the icon) in Settings, General; what the reading asks of Proton (nothing: the store alone,
`tests/core/guard.rs`); each row's destination (the app it belongs to, at its place). **Left out:** a right click's other
menu (a menu bar extra has one click); a mini month (Cera Calendar is a click away); Mark All as Read or any change to
mail from a panel that shows three messages of many, as the tray leaves it out.

## The windows' common parts

- **Titles:** a window's title is its place ("Inbox", the month, the group), never the app's name (Toolbars). FM1
  and FM2 hold each window to it; Settings' is its page's.
- **Toolbars** (for FM1 and FM2): the leading group is the sidebar's button and the title; actions in at most three
  groups of system symbols without borders, those with text kept apart from those with symbols; one prominent action
  at most, at the trailing end; the search field and the inspector's button at the trailing end; every item also in
  the menu bar; items fold into the system's overflow as the window narrows.
- **"Updating…"** stays a small spinner at the title bar's trailing end, as built (MR).

## States (`mac/Shared/States/`, for FM1 and FM2)

From DESIGN.md, "States", and the Loading page: show what is there at once; a spinner only where nothing is there yet,
and only after a moment so an answer from the store never flashes one; one line for what is awaited; Retry only where
trying again can help.

- **Empty:** `EmptyState`, the system's `ContentUnavailableView` with the core's title, symbol kind, words and offers.
- **Loading:** `LoadingState`, a small spinner with the core's words centred in the pane, shown after 300 ms; and a
  spinner row for a list's foot.
- **One item failed:** `FailedLine`, the reason in words with Retry (or the core's other offers) beside it, for an item's
  row or popover.
- **Notices:** `NoticeRow`, a row in a list's first section (a symbol, one line, a small button), as Mail shows its
  tips; the request guard's "Proton asked Cera to wait. Trying again at 14:05" is one with no button, the core's words.

## Moving between the areas by keyboard (`mac/Shared/States/Areas.swift`, for FM1 and FM2)

DESIGN.md, "Moving between the areas": Tab and Shift+Tab move between a window's areas, the arrows pick inside one,
Return acts; Tab stops only at the areas, never at the toolbar's buttons; an area hidden is skipped; a window opens
with the focus in its list; inside a text field, the composer, a form, a popover or a dialog Tab keeps its own
meaning. The Mac's version: a window's areas are marked in SwiftUI (`.area(_:order:)`); one keyboard watcher per app
takes Tab and Shift+Tab in a window with areas, when the focus is in an area or on no text, and gives the focus to the
next area in sight, in order, round again; from a toolbar's button to the area after the one last in. The order rule
is pure and checked (`mac/Tests/AreasChecks.swift`, run by `mac/check.py`).

## Cera Mail (FM1)

Cera Mail's own window on the frame above, written 2027-01-01 (FM1) before the build; DESIGN.md holds what was built.

**What was read** (developer.apple.com/design/human-interface-guidelines, 2027-01-01, through the pages' own data, their
change logs giving the dates): Toolbars (2025-12-16), Search fields (2026-06-08), Sidebars (2026-06-08), Split views
(2025-06-09), Lists and tables (2023-06-21), Context menus (2023-12-05), Token fields, Drag and drop (2023-10-24),
Buttons (2025-12-16), Motion (2025-09-09), Focus and selection (2023-10-24), Panels. What they settle here:

- **Toolbars:** the leading edge holds the sidebar's button and the title; "Mail provides the essential New Message
  action in a toolbar button at the top of the Inbox view"; at most three groups; "system-provided symbols without
  borders (like outlined circle symbols)"; the trailing edge holds the search field and the inspector's button, and
  stays at every width; every item is also in the menu bar.
- **Sidebars:** disclosure groups for a long hierarchy, at most two levels shown; icons in the accent colour unless a
  fixed colour serves a purpose (a label's or a folder's colour is the person's data, so it stays); nothing critical at
  the foot.
- **Search fields:** a scope bar over the results, the broader scope first; tokens with suggestions.
- **Context menus:** "Hide unavailable menu items, don't dim them"; the frequent first; no keys shown in them.
- **Token fields:** Mail's recipients "drag to reorder them or move them into a different field".
- **Motion, Focus and selection:** Reduce Motion honoured; the system's focus ring on what the keyboard reaches.

Apple's Mail was not set up on a test VM: it asks for an account before it shows a window, and a demo account was not
made; its layout on macOS 26 and 27 is the one the pages above describe (Toolbars names it) and docs/design/mac.md,
3.1, already records.

**What Cera's did** (test VM 2, MV's and MM's screenshots of 2026-12-31 and 2027-01-01):
- **No New Message in the window.** The list's column had one circled filter symbol; New Message was only ⌘N and the
  File menu, where Mail puts it at the top of the list.
- **One long row of symbols over the message:** Reply, Reply All, Forward; Archive, Trash; Move To, Label As, Snooze;
  the two steps up and down; then the search field and the inspector's button: four groups and eleven bordered symbols
  before the field.
- **The sidebar read as one list.** Favorites had a small heading, and the merged places under it had none, so Inbox,
  Drafts and Sent read as Favorites; each account was a row with a person symbol among the places, one level of the
  outline, so its folders were a third level.
- **The list's states were rows:** "No Messages" a row of 120 points inside the table, a spinner row at once, the late
  accounts' line a row like a message.
- **Every message head carried seven controls at all times:** the background switcher, the shield, the lock, Reply,
  Reply All, Forward and a circled menu, over every card of a conversation.
- **The row's context menu dimmed** what did not apply (Delete Forever in Trash).
- **"No Message Selected" and "3 Messages Selected"** were plain text, the second over a column of unequal buttons.

**What changes** (built in FM1):
- **The toolbar** in the three places the Toolbars page names. Leading: the sidebar's button, then the list's title
  (the place) and its subtitle (the core's count and filter). Over the list: **Filter** (`line.3.horizontal.decrease`,
  accent-tinted while a filter or an order is on) and **New Message** (`square.and.pencil`), which also takes a drop:
  files dropped on it start a message with them attached, as a drop on the Dock icon does. Over the message, the core's
  **three groups**: Reply, Reply All, Forward; Archive, Trash; Move To, Label As, Snooze. The steps to the previous and
  next message leave the toolbar: they stay in the View menu on their keys, as Mail has them. Trailing: the search
  field in the system's capsule shape, then the person inspector's button.
- **The sidebar in sections,** as Mail's: the merged places with no heading (those the person hid folded under a **More**
  row at their end, which reads **Less** while open, D-0071); **Pinned** after them while something is pinned (and as the
  target of a drag of a place while none is); then each account a section **headed by its label** (text, collapsible, the account's problem
  beside it), its folders and labels under it, folders opening by their disclosure. A closed folder or section opens
  after a second of a drag held over it (spring-loading, the Drag and drop page). The icons keep the accent colour; a
  folder's or label's colour stays, being the person's.
- **The list's states are the shared ones** (`mac/Shared/States/`): an empty list is the system's empty view with the
  core's title, words and offers ("No Results" offers **Search All Mailboxes** where the search was narrow); a list
  waiting for its first rows shows the spinner only after a moment; a late account's line or a partial order's is a
  notice row in the list's first section.
- **Message heads carry what they say, and act on hover:** the picture, the sender's name and address, the recipients,
  the time, and the lock and the shield (what Proton knows, always there); Reply, Reply All, Forward, the background
  switcher and the message's menu (`ellipsis`, no circle) show while the pointer is over the card or the card holds the
  focus, hidden by opacity otherwise, so nothing moves and VoiceOver still reads them.
- **The row's context menu leaves out** what does not apply, as the Context menus page asks; the menu bar still dims.
- **"No Message Selected"** is the system's empty view; **several selected** is the same view with the core's title and
  its actions as buttons of one width in a column.
- **Keyboard, VoiceOver and motion:** the sidebar, the list, the conversation and the inspector are the window's areas
  in Tab's round (`mac/Shared/States/Areas.swift`); a list row is one element with its hover acts and its menu's acts as
  VoiceOver actions; rows come and go with a fade and the conversation scrolls to a message with animation only while
  Reduce Motion is off.

**Left as they are:** the core's words, orders and rules; the three columns (D-0042); the row's measures (MB); the
conversation's cards and their order; the composer's window (its tokens, Insert and footer are FC's and MM's items,
built beside this).

# Cera Mail, finished (W21P1)

Written 2027-01-01 while building; DESIGN.md holds what was built.

- **The toolbar is customizable** (D-0067): SwiftUI's `toolbar(id:)` with one `ToolbarItem` per default command and the
  offered items `showsByDefault: false`, so View, Customize Toolbar… opens the system's palette with Star, Mark as
  Unread, Move to Spam, Print and the steps. The offered list is the core's (`mac_menus`, "toolbar-offered"); Swift
  draws it. SwiftUI leaves `allowsUserCustomization` off on this system, so a watcher sets it when the window has its
  toolbar, and the View item is the core's own act, `customize-toolbar`, which sets it and opens the palette. The
  toolbar's right-click menu does not offer the command on test VM 2 (only Icon and Text, Icon Only); the View item is
  the way.
- **The row's context menu** follows the Mac's order, frequent first, Snooze in it (`mail_window::MAC_ROW_MENU`);
  GNOME's menu is unchanged.
- **A message opened from the suggestions** has no list row, so the conversation acts on its own selection
  (`ConversationModel.found`); Reply, the flags and the pickers work as on a row, and the conversation takes the focus.
- **Forward as Attachment** opens as Forward does.
- **The footer** (`KeptKind::Footer`) is drawn as its own, smaller block apart from the quote.
- **An automatic link** is applied as an edit (`shouldChangeText`, `didChangeText`), so Undo takes it back.

# Cera Calendar and Cera Contacts (FM2)

The second part of the revamp on the same direction, for the two windows FM2 owns. Written 2027-01-01, before the
build; DESIGN.md holds what was built. The frame's rules above hold (titles, toolbars, states, moving between areas);
what follows is each window's own.

## What was read

Apple's pages, read on 2027-01-01 (the guidelines' own data, `developer.apple.com/tutorials/data/design/human-interface-guidelines/<page>.json`,
since the pages draw their text in the browser); the dates are their change logs':

| Page | Last changed | What it settles here |
|---|---|---|
| [Popovers](https://developer.apple.com/design/human-interface-guidelines/popovers) | (no log shown) | "a calendar event popover makes it easy for people to change the date or time of an event, or to move it to another calendar"; always save work when a popover closes by itself, discard only on an explicit Cancel; one popover at a time, never one out of another; nothing over a popover but an alert; only as big as its content; a smooth change of size; "avoid using the word popover" in what people read; a popover may be detachable on the Mac |
| [Segmented controls](https://developer.apple.com/design/human-interface-guidelines/segmented-controls) | 2023-06-21 | a segmented control switches views in a toolbar; text or symbols, never both; nouns; spring loading |
| [Lists and tables](https://developer.apple.com/design/human-interface-guidelines/lists-and-tables) | 2023-06-21 | the selected row stays lit where it leads to a detail; short row text |
| [Context menus](https://developer.apple.com/design/human-interface-guidelines/context-menus) | 2023-12-05 | the commands most likely needed, few; every item also in the menu bar; **hide unavailable items, don't dim them**; no keyboard shortcuts in them; about three groups at most |
| [Search fields](https://developer.apple.com/design/human-interface-guidelines/search-fields) | 2026-06-08 | placeholder text says what is searched; search as one types; the most relevant results first, in categories |
| [Drag and drop](https://developer.apple.com/design/human-interface-guidelines/drag-and-drop) | 2023-10-24 | "Calendar lets people drag an event to the Finder as a file"; a destination shows it accepts only while held over; ⌥ at drop time copies; spring loading on Calendar's view segments; undo a drop |
| [Sheets](https://developer.apple.com/design/human-interface-guidelines/sheets) | 2026-03-24 | a Done button is paired with Cancel; one sheet at a time; a self-contained task may be better in place than in a sheet |
| [Pop-up buttons](https://developer.apple.com/design/human-interface-guidelines/pop-up-buttons) | 2023-10-24 | a choice among several, its value shown (the event's calendar) |
| Toolbars, Sidebars, Split views | as FM3 read them | above |

Apple's own apps, looked at on test VM 2 (macOS 27.2.1, build 26B131) with no account at all, since both work on
"On My Mac" (so no demo account was set up; a test event and a test card were made there and deleted):

- **Calendar.** The toolbar: at the leading end the sidebar's button and the inbox (invitations) together in one
  capsule, then New Event (+) alone; in the centre Day | Week | Month | Year as text segments; at the trailing end
  search as a round button that opens its field. The period's title is not in the toolbar: it is drawn large at the
  content's top leading corner ("**January** 2027"), with ‹ Today › at the trailing end of the same line. The sidebar:
  "On My Mac" and "Other" as section headings, each calendar a check in its colour, a subscribed calendar's antenna at
  the trailing end, the mini month at the sidebar's foot with ‹ month ›. Today's number in a red disc. **A click on an
  event selects it** (drawn solid); **a double click opens its popover** by it, pointing at it. The popover, about 290
  points wide, is a column of rounded boxes, each a part of the event: the title (with the calendar's colour as a bar
  along the title's and time's boxes); the time, one bold line with "Add Alert, Repeat, or Travel Time" dimmed under
  it, which a click opens into labelled rows (All-day, Starts, Ends, Repeat, Travel Time, Alert: labels trailing-aligned
  on the left, values on the right); "Add Location or Video Call"; "Add Invitees"; the calendar as a pop-up with its dot;
  "Add Notes, URL, or Attachments"; and Delete at the foot's leading end. An event that cannot be changed shows only
  what it has (its title, "1 Jan 2027", "Repeats yearly" with the repeat symbol, its calendar), and its foot's one
  button ("Unsubscribe") at the trailing end. Empty boxes are prompts in secondary text, never headings over nothing.
- **Contacts.** Three columns. The sidebar: All Contacts, then the lists. The list column has its own top: the search
  field over the list and a round + at its trailing end, which is a menu (New Contact, New List, then Add Field to
  Card). The rows: the picture or initials, the name, a second line. The card: the picture large and centred, the name
  under it, a row of round action buttons (message, call, video, mail), then rounded boxes (Notes with its label over
  the text, then Share Contact, Block Contact as rows); **Edit** at the card's top trailing corner. New Contact and Edit
  turn the card into its form **in place** (the picture with First, Last and Company beside it, then rows with the
  field's kind as a pop-up on a trailing-aligned label column and the value on the right), with **Done** (prominent)
  where Edit was. Delete asks in an alert ("Are you sure you want to delete the selected card?", Cancel, Delete).

## Cera Calendar

**What Cera's did.** The toolbar held New Event at the leading end, the views in the centre, then Invitations, ‹ Today ›
and the search field crowded at the trailing end, with the period's title as the window's title in the toolbar. A
click on an event opened a small card, and a second, fuller view of the same event lived in an inspector beside the
grid (⌥⌘I, Show or Hide Details), so the event had two forms that said different amounts; the card's parts were caption
headings over plain controls, with a ⋯ menu beside a trash can in its header. A notice above the grid was a yellow
strip; Search Events' "No Results" its own drawing; a context menu dimmed what did not apply.

**What changes:**

- **The toolbar is Calendar.app's:** the sidebar's button and Invitations (the tray symbol, with the count of those
  waiting) together at the leading end, then New Event (+); Day | Week | Month | Year in the centre (text segments,
  the core's nouns, spring-loaded as now); search at the trailing end. ‹ Today › leaves the toolbar for the period's
  line.
- **The period's line:** the core's title of the period, large and bold, at the content's top leading corner, with ‹
  Today › at the trailing end of the same line, as Calendar.app draws them; the window's title stays the period (the
  Window menu reads it) but is not drawn again in the toolbar.
- **A click selects, a double click opens** (Calendar.app's; docs/design/mac.md, 3.3: "double click, Return, or
  ⌘E"): a click on an event selects it, filled with its colour whole and its words white or black as Calendar.app
  selects (the design pass, D-0157; the accent's ring, DESIGN.md's "Grid", where no fill is given), and what acts on "the
  event" (Delete, the move keys, Copy, Duplicate, Join, the answers, Get Info) acts on it; a double click, Return, ⌘E
  (Edit Event) or ⌘I (Get Info) opens its popover. A click elsewhere lets the selection go.
- **One popover, no inspector** (D-0040, the maintainer, 2027-01-01): the popover holds everything the inspector held,
  and the inspector, its ⌥⌘I and View's Show or Hide Details go. It is Calendar.app's column of rounded boxes, in the
  core's order (`cera_calendar::pane::ORDER`), each box a part of the event and only those the event has or can be
  given:
  - the **title**, a large field where it can change, with the calendar's colour as a bar along the title's and the
    time's boxes; for a series with no one invited, This Event | All Events as a segmented control above it, in the
    place Calendar.app keeps its Event | Reminder switch;
  - for an invitation, the **answer**: who invited, Accept, Maybe and Decline as one segmented row, and Reply with a
    Note under it;
  - the **time**: the day in bold and the core's line under it; where the event can change, a click opens it into
    labelled rows, labels trailing-aligned on the left as Calendar.app's: starts, ends, time zone (Go To's zone
    picker, as now), repeat (the core's named choices, Custom… in place), reminders (each its time and kind, side by
    side where they fit, else the kind under the time; Add Reminder, Use the Calendar's). Closed, the box says under its line what is set, in the core's words, or what can be
    added;
  - the **meeting and the place**: the place's field ("Add Place"), the meeting's line with Join, the prominent button
    from ten minutes before;
  - the **calendar**, a pop-up with each calendar's dot;
  - the **invitees**, a row each (their answer's mark, their name opening the person popover, a remove button where the
    person organises), Add Invitees under them, the answers counted in the box's foot;
  - the **notes**, a field of several lines;
  - a change made offline or refused, as a notice at the top; a change kept until the popover closes (a series, an
    event with invitees), its words and Discard and Send Now at the foot; and at the foot's leading end the event's
    Delete (or Remove from Calendar), as a button in words, where Calendar.app puts it. The ⋯ menu goes: its items are
    the event's context menu and the Event menu's (Context menus: every item also in the menu bar).
- **How the popover behaves:** it points at the event, beside it; it stays while the person works in another app or in
  Go To's zone picker (so Contacts can be dropped on Add Invitees, MM), and closes on a click elsewhere in the window,
  Escape, or another event opened (Popovers: one at a time). What was typed is kept when it closes (the core's held
  change goes then, as the inspector's did when it left the event); nothing is thrown away but by Discard. Custom
  Repeat opens **in the popover**, a page with the core's Cancel and Done, never a sheet over it; the series question ("Only This
  Event", "All Future Events", "All Events") is an **alert**, the one thing the guidelines allow over a popover.
- **Context menus hide** what does not apply, rather than dimming it (Context menus, 2023-12-05), on events, calendars
  and booking pages; the Event menu keeps every item and dims (The menu bar).
- **States** from FM3's shared pieces: the core's notice above the grid as a `NoticeRow`; Search Events' no-results
  as an `EmptyState` with the core's words.
- **Moving between areas:** the sidebar's calendars and the period (the grid, or the search's results) are the
  window's areas for Tab and Shift+Tab (`.area`), the grid first at opening.
- **Colours:** the Mac draws Vivid where Settings, Appearance, Colours says so (the core's `colours::Fill`, light and
  dark), Soft otherwise, the same rule as GNOME's.

- **Busy Times and a person's page (FE, D-0077, 2027-01-01).** Calendar.app has no invitee availability in its popover
  (it shows "Availability" only from its own, Exchange-style Scheduling pane), so this is Cera's own, drawn with the
  popover's parts: the invitees box gets a **Busy Times** disclosure row under the people, opened by the person (so the
  core asks Proton only then), each invitee's lines in caption text; a person's row is a button with a chevron (Popovers:
  one at a time, never one out of another, so the person popover is not opened from it) that opens **their page in the
  popover's place**, as Custom Repeat does, with a back button named as the box; the page is the person's card, the
  "In This Event" box (answer, Optional, busy times), the person popover's actions as rows, and a destructive bordered
  **Remove from Event** last. A dot in the person's colour ends a row where their times are drawn, and the new event's card's
  people rows carry it and "Availability unknown" too. The grid does not yet draw the blocks.

**Left as they are:** the grid, Month, Year, the mini month and the sidebar's rows (built to Calendar.app's look in
MH and 10D); the foot line with Undo; the new event's card (a sentence with its parsed lines, Return to make it).

**Dropped with the inspector:** "Up next today" with no event chosen in Day (the inspector's own; GNOME's pane keeps
it), and the new event's card's More…, which moved the card into the inspector: Return makes the event, whose popover
then holds the rest.

## Cera Contacts

**What Cera's did.** The window's title was the app's name ("Contacts"); the search field and a + (New Contact) sat in
the window's toolbar at its trailing end; the card was a column of sections with its Edit at the foot; New Contact and
Edit opened a sheet over the window; the list's and the groups' context menus, the import's Stop, the duplicates'
Merge All and Done, and the dialogs' OK were Swift's words.

**What changes:**

- **The window's title** is the place shown (All Contacts, the group's name), not drawn in the toolbar, as
  Calendar's.
- **The list's column has its own top** (Contacts.app's): the search field over the list, the core's placeholder; a +
  at the column's trailing end, a menu of New Contact and New Group… (the core's words and order, as File has them).
- **A row:** the picture or initials, the name, the first address under it, and with two accounts or more the
  account's label as a third line in the dim text (the list's column is narrow: at the trailing edge a whole address
  wrapped over three lines).
- **The card** (Contacts.app's): the picture or initials large and centred, the name and company under it, the core's
  actions as a row of round symbol buttons with their names as tooltips (New Message, New Event With…, Copy Address);
  then each section of fields a rounded box, the field's kind in small secondary text over its value; Notes, Groups,
  Encryption, Recent Mail and Upcoming Events as boxes after, each with its heading. **Edit** at the card's top
  trailing corner.
- **Edit in place:** Edit and New Contact turn the card into its form where it stands (the picture and the name's
  fields at the top, then the sections as now), with Cancel and **Done** (prominent, Return) where Edit was (Sheets: a
  Done is paired with Cancel); Escape cancels. A group's name stays a small sheet (one field, a modal task).
- **Every word the core's:** the list's and the groups' context menus (from the core, hiding what does not apply), the
  + menu, Stop, Merge, Merge All, Done, OK, Cancel and Save.
- **One account while copies are on** (FP's Mac half): the sidebar as the core's reads give it, with "Only in Work
  (3)" under All Contacts, which shows a notice above its list with Bring In and Delete… for the contacts selected,
  and the dim "Copied to Work" at the sidebar's foot opening Settings at Sync (the core passes `follows`, so the Mac's
  list is GNOME's).
- **States** from FM3's shared pieces: "No Contact Selected" and an empty list as `EmptyState`, the duplicates'
  banner and the only-in notice as `NoticeRow`s.
- **Moving between areas:** the sidebar, the list and the card, in that order; the window opens in the list.
- **Drops:** cards onto a group join it, onto another account's All copy them there, as the core words it (MM).
- **The groups' sidebar starts collapsed** with one account or bound ones (FE, D-0076), open with several accounts of
  their own, the core's rule (`open_at_first` on the All Contacts row); the person shows it with the sidebar toggle or ⌃⌘S as before.

**Left as they are:** the sheets for import, duplicates, a card's QR code and choosing a group (each a modal task);
the Encryption section's rows.
