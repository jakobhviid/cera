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

**To decide (not built):** a search field at the top of the sidebar, as System Settings has, listing the core's
setting rows by Go To's rules with each row's place as its second line ("Mail · Reading", the path System Settings
shows). GNOME's Preferences has none today, so it is a feature for both platforms, not a look for one.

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
- **The sidebar in sections,** as Mail's: **Favorites**; **Mailboxes**, the merged places under a heading of their own
  (the core's word); then each account a section **headed by its label** (text, collapsible, the account's problem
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
