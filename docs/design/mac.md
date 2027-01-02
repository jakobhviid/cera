# Cera on the Mac: design guidelines

How the Mac app (ROADMAP.md, M3) should look and behave, for a developer to build from and for the GNOME notes
(`docs/design/gnome.md`) to be reconciled with. It is guidance and decisions, not mockups. Each decision says why, so
it can be argued with. First draft, 2026-12-26; reviewed 2026-12-29 against DESIGN.md and the process model, when
"What is the Mac's, what is Proton's, and what is the same on both" was added and the places where this note had
drifted from the reconciled design were brought back to it.

**Three apps, one core process** (the maintainer, 2026-12-29): Cera Mail, Cera Calendar and Cera Contacts are three
Mac apps, each with its own Dock icon, menu bar and Settings, over one background process that owns the accounts, the
store, all fetching, the notifications and the menu bar item. Which process holds what, and why, is
[mac-process-model.md](mac-process-model.md); this file is how each window looks and behaves.

**How to read it.** The maintainer's direction decides: the Mac's conventions always; Contacts as Contacts.app,
Calendar as Calendar.app, Mail free to take the best of what leads now; then Proton's own features placed where they
belong on a Mac. Vox Nubis's Mac design (`vox-nubis/docs/mac-design.md`, `mac-ux-principles.md`) and Verso's DESIGN.md
("How each platform is used") are the family; where Cera keeps their rules it says "as Vox", and section 6 lists where
it differs.

**What is checked.** HIG guidance is quoted from Apple's pages as published (the Sidebars page was last updated
2026-06-08). Keyboard shortcuts of Apple's apps are as remembered from macOS 15 and 26; nothing here was looked at on
macOS 27 itself. Claims marked **unverified** are to be checked on the macOS 27 test VM before the design rests on them
(PRINCIPLES.md, 8), the way Vox's "macOS 27's look" section was. UI strings are Apple's US English ("Favorites",
"Organize"), as macOS writes them; the prose is British.

## 1. Principles

1. **Three Apple apps, one core.** Each app behaves as the Apple app it stands for: Cera Mail as Mail, Cera Calendar
   as Calendar, Cera Contacts as Contacts, each its own app in the Dock and ⌘Tab, with the same layout, the same menus
   and the same keys. A person who knows those apps knows Cera on the first day. Where Apple's app is weak (Mail's composer for long
   threads, Contacts' lack of context) Cera takes a better idea from a leading app, in Mac clothes. The maintainer's
   direction over this (2027-01-01, D-0047; DESIGN.md): the general look and feel of Apple's apps, improved where
   clear newer guidelines apply, Apple's newest guidelines looked up before each decision, button placement from
   Apple's apps; not every niche feature of theirs; Cera's own features (the menu bar icon, Proton Meet) kept.
2. **The menu bar is the map** (as Vox, principle 1). Every command is in the menu bar with its key, in a fixed place,
   dimmed where it does not apply. Toolbar, right click, hover and swipe are quicker ways to the same commands.
3. **One app's keys move with the window.** The menus' items keep their places; a key such as ⌘N or ⌘1 goes to the
   item of the key window's kind (⌘N is New Message in Mail, New Event in Calendar, New Card in Contacts), because
   each Apple app gives those keys to its own first act.
4. **Proton's extras are first-class, never bolted on.** Encryption state, labels, expiry, password-protected mail,
   shared calendars and pinned keys sit where a Mac person would look for that kind of thing (the message header, the
   composer's toolbar, the calendar's Get Info sheet, the contact's card), in Proton's own words.
5. **Honest about security without shouting.** A lock or a shield says what Proton knows, with a popover in plain
   words. Nothing is green by default, and nothing is told by colour alone.
6. **Liquid Glass is the frame, never the content** (as Vox, principle 13; HIG, Materials: "Don't use Liquid Glass in
   the content layer"). System split views, toolbars, inspectors, sheets, popovers and menus; no hand-drawn glass, no
   restyled controls, no custom fonts. Messages, events and cards are content, solid.
7. **Better than Proton's web app where a desktop can be:** several accounts merged, windows side by side, Quick Look,
   drag and drop to and from Finder and between the three windows, native text editing with the system's spelling and
   Writing Tools, notifications with actions, reminders that fire with no window open, and full keyboard use.
8. **Calm, gentle and kind to the battery** (PRINCIPLES.md, 12 and 13). No pull-to-refresh rituals, no spinners for
   work the person did not ask for, no badges that shout. A refresh asks the core once; the core decides the pace.
9. **Accessible because native.** Every row, event and card is one VoiceOver element with its actions; Full Keyboard
   Access reaches every control; the week and month views, being custom, are accessible on purpose (ARCHITECTURE.md,
   "Calendar"). Checked with VoiceOver heard, not only the tree read.

## What is the Mac's, what is Proton's, and what is the same on both

Cera is pulled three ways: it must be a Mac app, it must feel like Proton, and a person who uses it on a Mac and on
Linux must never be lost (the maintainer, 2026-12-29: "native to the mac, and have the proton feel, but still make
it usable for people that switch between the mac and linux and use it on both. that's where it can become
expensive"). One rule each, then every area by it.

- **The frame is the Mac's.** Where a thing sits and how it is reached: the menu bar, toolbars, sheets, popovers,
  inspectors, the Dock, Settings, Quick Look, the modifier of a key, the manners of a drag. Apple's guidelines and
  Apple's three apps decide (PRINCIPLES.md, 7).
- **The content and its words are Proton's.** What a thing is called and what it does, where it is Proton's feature:
  folders and labels, Snooze, Schedule Send, Categories, the lock's meanings and colours, the tracker shield, the
  sharing sheet's words, Proton's own defaults (remote content blocked). Proton's feel is its model, its words and its
  honesty about encryption, never its purple or its chrome (DESIGN.md, principle 1; PRINCIPLES.md, 9).
- **The map is Cera's, and it is the same on both.** The names of things, the order of the main actions, Go To's rows
  and words, the settings' names and pages, the places and their order, the defaults, the letter of each key (its
  modifier the Mac's: Ctrl+K on GNOME is ⌘K on the Mac, maintainer, 2026-12-29), and
  what follows a person from one computer to the other. All of it is the core's, once (`cera_core::commands`,
  `one_list`, `goto`, `settings_rows`, `places`, `preferences`, `tray`, `notify`), so the Mac cannot drift from GNOME
  by accident: **a Mac view takes these from the core and never writes its own.**

**The test for a difference.** Someone who used Cera on GNOME this morning sits down at the Mac. Do they find the
thing under the name they know? Do the main actions come in the order their hand expects? Do the same words typed in
Go To give the same rows? Is the setting they changed called the same, on a page of the same name? A Mac convention
may change where a thing is and how it is reached (a menu for a header bar's button, a sheet for a dialog, ⌘ for
Ctrl), never those four. A difference that fails the test is a bug in this note, not a platform's own way.

| Area | The Mac's own | Proton's | The same on both |
|---|---|---|---|
| **Commands and menus** | Every command in the menu bar, in Apple's menus for that app (Mailbox, Message, Event, Card), dimmed where it does not apply; GNOME has header bars, menus and Go To instead | A Proton feature's command in Proton's word (Snooze, Schedule Send, Label As) | Each command's name and whether it applies: the core's table, read by the menus, Go To and Help ▸ Keyboard Shortcuts. Within a menu the commands of one thing come in the core's one order (`MESSAGE_ACTIONS`, an event's and a person's actions), the order Go To and the context menus show them in on both |
| **Toolbar and header bar** | A toolbar per pane in at most three groups, system symbols, customizable, folding into the system's overflow | none | The main actions and their default order, GNOME's built one (the maintainer's word of 2026-12-29 on people who use both; decision 7 of the process model confirms it or gives the Mac Apple Mail's): Reply, Reply All, Forward; Archive, Trash; Move To, Label As, Snooze. What the person rearranges is theirs |
| **Keys** | ⌘ where GNOME has Ctrl; Apple's own app's key where it has one for the act; ⌃⌘ for Mail's "put this somewhere" family | none (no single-letter keys, the maintainer, 2026-12-26) | One letter, one idea: ⌘X is Ctrl+X, ⇧⌘X is Ctrl+Shift+X, ⌥⌘X is Ctrl+Alt+X; every exception is a row of `docs/shortcuts.md` with its reason, and a key changes there first |
| **Go To** | The card's look (Spotlight's glass card), ⌘K, the symbol that marks a row opening a list | none | Everything else: the rows, their words, their order and ranking, what Enter does, what is learned (kept by the core, once for the three apps). DESIGN.md, "What Go To is for, and its rules", holds on the Mac word for word: no checkbox, no Apply button, no modifier on Enter, no hidden key |
| **The search field** | In the toolbar's trailing end, Mail's place, with the system's token field; GNOME shows it under the header | What Proton's server can search, said in Proton's terms | The suggestions are Go To's list, the core's rows (`cera_core::finding`): the same first row, tokens and names (From, To, Subject, Folder, Label, With Attachments, a date), the same scope ("All Mailboxes" or the place), the same keys by letter. They are drawn by Cera's one list, held to Go To's test, never by the system's own completion, which fills the field in on Return without saying so |
| **Sidebars and places** | The system's sidebar, its sections folding as Mail's, its icon size and selection the system's | Proton's places and how Proton names an account's All Mail | The places, their names and their order (Inbox, Snoozed, Scheduled, Drafts, Outbox, Sent, Starred, Archive, Spam, Trash, All Mail), Favorites first, then each account's Folders and Labels; what a count counts. The core's `places`, so both sidebars are one list drawn twice |
| **The list and the conversation** | Swipes on a trackpad, hover actions for the pointer, the system's row heights and text styles | Conversations as Proton groups them; the lock, the Proton badge, the shield; Proton's warnings in Proton's words | What a row shows and in which place; the conversation's order and its default (newest at the top, "Show Newest Message at the Top" on); where a reply opens; what is selected after a move; when a message is marked read. Each is one setting of the core's with one default |
| **Settings** | The name Settings and ⌘,; the window's tabs, sized to each; a line under each switch; System Settings for what is the system's (sounds, banners) | A setting Proton keeps says so and is written to Proton | Each setting's title, meaning and group: the core's catalog (`cera_core::settings_rows`), which Go To's setting rows read too. The pages too are GNOME's by name, drawn as the Mac's tabs (maintainer, 2026-12-29, decision 6 of the process model) |
| **The menu bar item and the tray** | A template image in the menu bar's colour; a menu, not a popover | none | The rows, their order and their words: the core's `Summary`. The icon's states mean the same (unread that alerts, must sign in, offline) |
| **Notifications** | `UNUserNotificationCenter`: grouping, Focus, time-sensitive reminders, the sender's picture; previews as System Settings says | none | What notifies and when it is withdrawn (the core decides), the title and lines, the buttons and their order (Mark as Read, Archive, Trash; Join, Snooze; Accept, Maybe, Decline), where a click lands |
| **Windows and what reopens** | Tabs for Mail's viewers, full screen, tiling, Stage Manager's sizes, a window's frame kept by AppKit; three apps where GNOME has one with three launchers | none | Three homes, one Calendar and one Contacts window, viewers and composers in windows of their own. Which windows come back and the place inside each (the mailbox and message, the view and day, the group and contact) are the core's (`cera_core::windows`), not SwiftUI's restoration, so both platforms reopen alike and a restart after an update needs no second memory |
| **The Dock, quitting and the background** | Three Dock icons with badges and Dock menus; ⌘Q quits one app; an app stays in the Dock with no window | none | Cera runs on with no window by default (Run in Background, Keep Running in the Background: one setting of the core's, two names); Quit Cera ends all of it on both; Open at Login is offered once, with the same words |
| **Drag and drop** | The pasteboard's types and file promises, a drop on a Dock icon, spring-loaded folders | none | Every drag of `docs/design/drag-and-drop.md` gives the same result on both, and each is also a command with a key |
| **Attachments** | Quick Look on Space, with the arrows; the system's Open With and share sheet | Proton's size limit, said before upload | Space previews, a click previews, a drag out is the file; nothing decrypted stays on disk beyond a run |
| **The desktop's search** | Spotlight's index through Core Spotlight, opt-in per kind, since it lives outside Cera's store; GNOME answers live from the running app | none | What may be found (contacts, event titles, a message's subject and sender, never a body) and where a result opens |
| **Sharing, Services, Shortcuts** | `ShareLink` for an event's `.ics` and a card's `.vcf`; the text view's Services; App Intents and a Focus filter, each running in the app it belongs to and asking the core as a window does. Cera Mail in other apps' Share menu (a sandboxed extension with no window, no App Group and no network: text or one web address with the page's title as Safari names it, the subject, handed to Cera Mail in a `cera-mail://share` address, the core making the message, `cera_core::outside::share`) and Services' "New Message with Selection" (MR2); macOS offers both only once the person turns them on, which Cera never does for them. A global key for Go To is recorded in Settings, off by default (MR2). No Handoff: there is no Cera for the iPhone | none | Nothing shared sends a message's plaintext unasked, on either platform |
| **The system's calendars and contacts** | EventKit and the Contacts framework, in the core process, the person asked by macOS; Proton's events out only into calendars in the Mac's local source, never one that may be iCloud's (process model, 6) | none | What is copied, which way, and its guards (the system's the truth, an empty book never empties Proton, deletions asked and backed up): the core's `contacts::sync` and `calendar::from_system`, and the same sentence saying that decrypted events leave Cera |
| **Words** | Apple's US English and title case ("Favorites", "Move To…"); Apple's word for the Mac's own frame (Settings, Get Info, Quick Look, Invitees) | Proton's word for Proton's features (Snooze, not Remind Me; Star, not Flag; Schedule Send, not Send Later; Groups, not Lists) | The same word for the same thing (DESIGN.md, "Words"), held in the core in English with a second form only where the platforms' spelling or title case differ (`commands::Platform`) |
| **Symbols and colour** | SF Symbols; the system's accent; Liquid Glass from system components only | Label, folder and calendar colours as data; the lock's blue and green as Proton's apps mean them, with the shape and the words carrying the meaning | The picture for a thing (a lock, a shield, an hourglass, a star, a paperclip) and what each state of it means |
| **Undo and what a window says** | ⌘Z and Edit ▸ Undo naming the act; notices as rows and the sidebar's foot, no toasts | none | What can be undone and for how long (the core's, ten minutes), and every notice's words and rank (`cera_core::states`) |
| **What follows the person** | Nothing of Cera's own is kept outside the core's folders: no rule or choice in `UserDefaults` beyond what AppKit keeps by itself (a window's frame, a toolbar's arrangement) | Everything Proton keeps is the same on both at once: mail, folders, labels, filters, signatures, calendars and their settings, contacts, and every setting marked as Proton's | Cera's own choices stay on the computer they were made on (an account's name and tint, Favorites, a mailbox's filter and order, density, hover actions, which calendars show, what Go To has learned), with the same defaults on both, so an untouched Cera behaves alike; each setting says whose it is. Their files are the core's, under the same names on both |

**What this costs, and where.** A person who uses both sets Cera's own choices twice. That is the price of Cera
keeping nothing at Proton that Proton does not offer to keep (PRINCIPLES.md, 4), and Settings is honest about it; the
files being the core's on both leaves carrying them over possible later, and promises nothing.

## 2. The building blocks

### Scenes and windows

| Scene | What | SwiftUI | Why |
|---|---|---|---|
| Mail viewer | Sidebar, list, message | `WindowGroup(id: "mail")` with `NavigationSplitView` (three columns) | Mail has several viewer windows (File > New Viewer Window) |
| Message window | One conversation, no sidebar | `WindowGroup(for: ConversationID.self)` | Mail opens a message in its own window on a double click |
| Composer | One draft | `WindowGroup(for: DraftID.self)`, `NSTextView` inside | Mail's composer is a window; drafts survive a closed window |
| Calendar | Sidebar, grid, the event's popover | `Window(id: "calendar")` | Calendar.app has one main window; ARCHITECTURE.md fixes one |
| Contacts | Sidebar, list, card | `Window(id: "contacts")`, `NavigationSplitView` | Contacts.app has one window |
| Settings | A sidebar of pages and the page, as System Settings (D-0050) | `Settings` scene, `NavigationSplitView` | HIG, Settings, Sidebars; ⌘, |
| Menu bar item | A menu | `MenuBarExtra(style: .menu)`, in the core process | As Vox and Verso: answers the keyboard and VoiceOver as menus do |
| Sign-in | First run and Add Account | `Window(id: "signin")`, in the app it was asked from | A small window of its own, as Mail's Add Account |

The Mail viewer, the message window and the composer are Cera Mail's scenes; the Calendar window Cera Calendar's; the
Contacts window Cera Contacts'; each app has its own Settings scene; the menu bar item is the core process's
(mac-process-model.md, 6). The sign-in runs in the core, whichever app shows its window.

- **Window state is restored** as Mail and Calendar restore theirs, from two keepers that never overlap: a window's
  frame is AppKit's (`NSWindow` autosave), and which windows come back with the selected mailbox, message, date and
  contact is the core's (`cera_core::windows`, as on GNOME), asked for at the app's start. SwiftUI's own scene
  restoration is not a second memory of the place. A launch at login opens no window.
- **Tabs:** Mail viewer and message windows share a tabbing identifier, so "Prefer tabs" and Window > Merge All Windows
  work as in Mail; Calendar and Contacts do not tab (`tabbingMode = .disallowed`), as there is one of each.
- **Minimum sizes** for tiling and Stage Manager (Vox's numbers as a start): Mail 640 by 420, Calendar 640 by 480,
  Contacts 560 by 400, composer 480 by 360. Below about 860 points the Mail sidebar hides by itself (HIG, Sidebars:
  "reducing the size of a Mail viewer window can automatically collapse its sidebar").

### The look on macOS 26 and 27

- Standard controls only, so the system draws Liquid Glass and honours Reduce Transparency, Increase Contrast and
  the person's glass setting. A floating sidebar on 26 and edge to edge on 27, as Vox measured on 27.2.1.
- **Two surfaces per window,** as Mail and Notes: the sidebar is the system's; the list, the message, the grid and the
  card sit on the text background (`NSColor.textBackgroundColor`). Content scrolls under the toolbar so its scroll edge
  effect applies (WWDC25 310, "Build an AppKit app with the new design").
- **Toolbars:** at most three groups of items over each pane (HIG, Toolbars; `ToolbarSpacer`), system symbols without
  borders, customizable (`toolbar(id:)`), folding into the system's overflow menu as the window narrows, never a
  hand-made More menu of leftovers (as Vox). The window title is the mailbox, the month or the group, never "Cera"
  (HIG, Toolbars: "Don't title windows with your app name").
- **Menus carry no images** of ours; macOS 27 decides (`preferredImageVisibility`, as Vox found).
- **Notices are list rows,** a symbol, one line and a small button, in the list's first section, as Mail shows its
  tips; no yellow banners, no toasts (as Vox, "macOS 27's look").
- **Colour:** the accent is the system's. Proton's label and calendar colours are content and appear as dots, chips and
  event fills, each checked for AA contrast against the text on it in both appearances (DESIGN principle "Measured").

### Components, by need

| Need | Use | Notes |
|---|---|---|
| Three panes | `NavigationSplitView` | Mail and Contacts: sidebar, list, detail. Calendar: sidebar and detail |
| Details beside content | `.inspector` | Mail's person inspector; ⌥⌘I (Finder's and Keynote's key, as Vox). Calendar's event details are its popover (D-0040) |
| Lists | `List` with selection, `contextMenu(forSelectionType:primaryAction:)` | Double click as the primary action opens in a window |
| Swipes | `swipeActions` on Mail rows | Trackpad two-finger swipe, as Mail; configurable in Settings |
| Search | `searchable(text:tokens:)` in the toolbar | Mail's place; tokens for From, To, Subject, Label, Date |
| Quick switching | A Go To card over the window (⌘K) | As Vox's: Spotlight's glass card on 27 |
| Empty and error panes | `ContentUnavailableView` | "No Message Selected", "No Results" |
| Sheets against windows | Sheet for a task tied to the window (Share Calendar, Filters); a window for work that lasts (composer) | HIG, Sheets: a sheet only for a modal task with custom content |
| Alerts | `NSAlert` / `.alert` | No default button where the choice deletes or trusts (as Vox) |
| Message body | `WKWebView`, JavaScript off, content rules blocking every load but Cera's scheme | ARCHITECTURE.md, "The Mac" |
| Composer text | `NSTextView` in an `NSViewRepresentable` | Spelling, substitutions, Writing Tools, Dictation, Services come with it |
| Week and day grid | A custom `NSView` (or `Canvas`) drawing the core's layout, with `NSAccessibilityElement`s | ARCHITECTURE.md: no toolkit has these views |
| Attachments | `quickLookPreview`, `QLPreviewPanel` for Space and arrows | Decrypted temp files, cleared as ARCHITECTURE.md says |
| Drag and drop | `Transferable`, `draggable`, `dropDestination` | Section 4 lists what goes where |
| Sharing | `ShareLink` | An event as `.ics`, a card as `.vcf`, never a message's plaintext unasked |
| Notifications | `UNUserNotificationCenter` with categories and actions | Section 3.8 |
| Login item | `SMAppService`, the core process as its own login item (mac-process-model.md, 5) | Offered once, never on unasked |
| Shortcuts and Focus | App Intents; `SetFocusFilterIntent` | New Message, New Event, New Contact, Find Contact; a Focus shows chosen accounts (Calendar's) |
| Spotlight | Core Spotlight, opt-in per kind (maintainer, 2026-12-26), written by the core process | Names and titles only; never bodies |
| Default apps | `NSWorkspace.setDefaultApplication(at:toOpenURLsWithScheme:)` for `mailto:`; `webcal:` | Mail's "Default email reader" setting. ARCHITECTURE.md needs a line: these are not the sign-in scheme it rules out |

**Handoff is left out:** there is no Cera for the iPhone, and Proton's own apps belong to another developer team, so
no activity can continue there. `NSUserActivity` is still set for restoration and Spotlight.

### The menu bar

Each app has its own menu bar, always the same set within the app (HIG, The menu bar: "Always show the same set of
menu items"), its Apple counterpart's:
- **Cera Mail:** Cera Mail, File, Edit, Format, View, Mailbox, Message, Window, Help.
- **Cera Calendar:** Cera Calendar, File, Edit, View, Event, Window, Help. Event is new (Calendar.app has none, but
  Accept, Join and Email Attendees need a menu).
- **Cera Contacts:** Cera Contacts, File, Edit, View, Card, Window, Help.

Items that do not apply to the key window are dimmed, never hidden. In the table an item marked "Mail:", "Calendar:"
or "Contacts:" is in that app's menu only, and an unmarked one in each app that has the menu. Since the three are
apps of their own, each View menu is its app's (HIG: a View menu customises "all an app's windows"), and keys that
differ between Apple's apps (⌘1 is a favourite mailbox in Mail and Day in Calendar) never meet. Cera Mail's Message
menu holds an invitation's Accept, Maybe, Decline, Join Meeting and Show in Calendar while one is shown.

| Menu | Items (key; "Mail:" and so on where the item belongs to one app) |
|---|---|
| **The app's** (Cera Mail, Cera Calendar, Cera Contacts) | About Cera · Check for Updates… · Settings… (⌘,) · Add Account… · Services · Hide Cera Mail (⌘H) · Hide Others (⌥⌘H) · Show All · Quit Cera Mail (⌘Q) · Quit Cera (no key: every app and the core process) |
| **File** | New Message (Mail: ⌘N) · New Event (Calendar: ⌘N) · New Card (Contacts: ⌘N) · New Viewer Window (Mail: ⌥⌘N) · New Calendar… (Calendar: ⌥⌘N) · New Calendar Subscription… (⌥⌘S) · Add Holidays Calendar… · New Group (Contacts: ⇧⌘N) · Open in New Window · Close (⌘W) · Save As… (⇧⌘S) · Save Attachments… · Quick Look Attachments (⌘Y) · Import… (⌘O; `.ics`, `.vcf`) · Export (Calendar as `.ics`, Cards as vCard) · Print… (⌘P) |
| **Edit** | Undo (⌘Z) · Redo (⇧⌘Z) · Cut, Copy, Paste, Paste and Match Style (⌥⇧⌘V) · Delete · Select All (⌘A) · Find (Search ⌥⌘F, Find in Message ⌘F, Find Next ⌘G, Find Previous ⇧⌘G, Use Selection for Find ⌘E) · Spelling and Grammar · Substitutions · Transformations · Speech · AutoFill, Start Dictation, Emoji & Symbols (the system's) |
| **Format** | Show Fonts (⌘T) · Bold (⌘B) · Italic (⌘I) · Underline (⌘U) · Add Link… (⌘K, while composing) · Lists (Bulleted, Numbered) · Indentation (Increase ⌘], Decrease ⌘[) · Quote Level · Make Plain Text (⇧⌘T) |
| **View** | *Mail:* Show Sidebar (⌃⌘S) · Show Person Inspector (⌥⌘I) · Organize by Conversation · Sort By · Show Categories · Accounts (All, or one) · Message (Raw Source ⌥⌘U, All Headers ⇧⌘H) · Make Text Bigger (⌘+) · Smaller (⌘−) · Normal Size (⌥⌘0). *Calendar:* Go To… (⌘K) · Day (⌘1) · Week (⌘2) · Month (⌘3) · Year (⌘4) · Go to Today (⌘T) · Go to Date… (⇧⌘T) · Previous (⌘←) · Next (⌘→) · Show Calendar List (⌃⌘S) · Show Secondary Time Zone · Show Declined Events · Accounts. *Contacts:* Go To… (⌘K) · Show Groups (⌃⌘S) · Sort By. *All:* Show Toolbar · Customize Toolbar… · Enter Full Screen (Globe-F) |
| **Mailbox** | Get New Mail (⇧⌘N) · Go to Favorite Mailbox (⌘1 to ⌘9) · Go To… (⌘K) · Mark All as Read (⌥⇧⌘C) · New Folder… · New Label… · Edit Folder or Label… · Delete… · Empty Trash · Empty Spam · Use Categories |
| **Message** | Send (⇧⌘D, ⌘Return) · Schedule Send… · Reply (⌘R) · Reply All (⇧⌘R) · Forward (⇧⌘F) · Mark as Read or Unread (⇧⌘U) · Star (⇧⌘L) · Snooze ▸ · Move To… (⌃⌘M) · Move to Favorite Mailbox (⌃⌘1 to ⌃⌘9) · Label As… (⌃⌘L) · Archive (⌃⌘A) · Move to Spam (⇧⌘J) · Not Spam · Report Phishing… · Block Sender… · Unsubscribe… · Load Remote Content · Encryption Details · Attach Files… (⇧⌘A) · Protect with Password… · Expire After ▸ · Sign · Attach Public Key · Open in New Window · Delete (⌘⌫) |
| **Event** | New Event from Text… · Edit Event (⌘E) · Duplicate (⌘D) · Accept · Maybe · Decline · Join Meeting (⌘J) · Add Proton Meet Link · Email Attendees… · Show Invitation in Mail · Invitations… · Delete (⌫) |
| **Card** | Edit Card (⌘L) · Add Field ▸ · New Message to Contact · New Event with Contact… · Show Recent Mail · Encryption Settings… · Look for Duplicates… · Merge Selected Cards · Add to Group ▸ · Export vCard… · Delete Card… |
| **Window** | Minimize (⌘M) · Zoom · the system's Fill, Center, Move & Resize · Cera Mail (⌥⌘1) · Cera Calendar (⌥⌘2) · Cera Contacts (⌥⌘3), each opening that app · Bring All to Front · the open windows |
| **Help** | Search · Keyboard Shortcuts · Report an Issue… · Proton Status · Open Proton on the Web · About This Unofficial App · Copy Troubleshooting Information |

Notes:
- **Keys from Apple's apps where they have the act** (Mail: ⌘R, ⇧⌘F, ⇧⌘D, ⌃⌘A, ⇧⌘U, ⇧⌘L, ⇧⌘J, ⌘1 to ⌘9, ⌥⌘F;
  Calendar: ⌘1 to ⌘4, ⌘T, ⇧⌘T, ⌘E; Contacts: ⌘L). All **unverified** against macOS 27's own menus: read Mail's,
  Calendar's and Contacts' menus on the VM and take theirs where they differ.
- **⌘K** is Mail's and Notes' Add Link while a text view has the focus (the text view takes the key first in
  `performKeyEquivalent`), and Go To elsewhere, as Vox's quick switcher. **Unverified** that SwiftUI lets the text view
  win; else Go To moves to ⇧⌘O ("Open Quickly", Xcode's).
- **New keys** chosen where Apple's apps have none: ⌃⌘M Move To…, ⌃⌘L Label As…, ⌘J Join Meeting, ⌥⌘1 to ⌥⌘3 for
  the windows. Check each against the system's and Services' keys on the VM.
- **No single-letter keys,** and no option for Proton's web keys (the maintainer, 2026-12-26): every command has a
  key with a modifier, the same letter as GNOME's (`docs/shortcuts.md`).
- **Help > Keyboard Shortcuts** is Vox's window that reads the menu bar, so it cannot disagree with it.

### The Dock and the app's life

- **Three Dock icons:** Cera Mail, Cera Calendar and Cera Contacts each have their own icon, running dot, menu and
  place in ⌘Tab; the core process has none (mac-process-model.md, 6).
- **Closing an app's last window does not quit it,** as Mail, Calendar and Contacts stay in the Dock;
  `applicationShouldTerminateAfterLastWindowClosed` is false. Notifications and reminders do not depend on it: the
  core process sends them with every app quit, while Keep Running in the Background is on (Settings, General, on by
  default).
- **The badges:** Cera Mail's counts unread conversations in the inboxes (Mail's default; Settings offers Inbox Only,
  All Unread or None), set on its own tile; Cera Calendar's counts invitations waiting, as Calendar.app's.
- **The Dock menus:** Cera Mail's New Message and New Viewer Window, Cera Calendar's New Event, Cera Contacts' New
  Card; in each the other two apps, an account to sign in again, and Quit Cera.
- **⌘Q quits the app** it is pressed in. It asks only while a message is sending in its undo window, offering Send
  Now or Wait; drafts and the outbox survive a quit (PRINCIPLES.md, 1). Quit Cera quits every app and the core.
- **Open at Login** is offered once, in an alert after the first sign-in, saying why: "New mail and reminders reach
  this Mac only while Cera is open." Turning reminders on offers it again (ARCHITECTURE.md, "Calendar").

## 3. The surfaces

### 3.1 The Mail window

**What leads now, and what Cera takes.** Apple's Mail is still the reference for Mac behaviour (menus, keys, windows,
swipes), but it no longer leads on the reading and triage experience.

| App | Best at | Cera takes |
|---|---|---|
| Apple Mail (macOS 26, 27) | Mac behaviour; categories; Remind Me; Send Later; Hide My Email in From | Its layout, menus, keys, swipe settings, Undo Send at the sidebar's foot, the merged mailboxes |
| Mimestream | A native SwiftUI client built around one provider's model (labels, filters, aliases, vacation responder edited natively) | Proton's model shown as it is, not squeezed into IMAP: labels as labels, filters and auto-reply edited in the app |
| Superhuman | Keyboard first, ⌘K for everything, a sender panel with context | Go To (⌘K), the person inspector, Snooze and Undo everywhere by key |
| Spark | Smart inbox, Send Later, hover actions on rows | Hover actions on list rows, a Send button with a menu |
| HEY | Calm defaults, screening new senders | Calm notifications (inbox only by default); screening is left out (Proton has no server side for it) |
| Notion Mail | Views (saved filtered inboxes), inserting free times into a message | "Insert Free Times…" from Calendar (saved searches are not planned) |
| Canary, Airmail | PGP in a desktop client; heavy customisation | Little: Proton already encrypts; customisation is the toolbar's |

**Layout.** Three columns: sidebar, message list, conversation. No "classic" layout (list above message) in the first
release (maintainer, 2027-01-01, D-0042).

**The sidebar** (Mail's structure, Proton's places):
- **Mailboxes,** merged across accounts as Mail merges them, in the core's one order, GNOME's too (DESIGN.md, "The
  sidebar"): Inbox, Snoozed, Scheduled, Drafts, Outbox, Sent, Starred, Archive, Spam, Trash, and All Mail or Almost
  All Mail as the account's Proton setting names it; Snoozed, Scheduled and Outbox show while an account holds mail in
  them. No triangles: an account is the list's filter, not a row under a mailbox (DESIGN.md, "The sidebar",
  D-0166).
- **Favorites:** any mailbox or label dragged up, first nine on ⌘1 to ⌘9 (Mail's).
- **Per account,** a section titled by the account's label: **Folders** (nested, disclosure triangles, at most two
  levels shown before the triangle, per HIG Sidebars) and **Labels** (a dot in the label's colour, then its name).
  Counts are unread counts, in the secondary colour; Drafts and Scheduled count all.
- **An account with a problem** shows a symbol at its section header (a key for signed out, a cloud with a slash for
  unreachable); a click opens a popover with the reason and the action.
- **At the sidebar's foot,** nothing critical (HIG, Sidebars: "Avoid putting critical information or actions at the
  bottom"), only Mail's transient lines: "Sending 1 Message… Undo" and the offline line.

**The toolbar,** over each pane:
- Sidebar: the system's sidebar button.
- List: the mailbox's title and count as the window title ("Inbox, 12 unread"), Filter (`line.3.horizontal.decrease`,
  Mail's: Unread, Starred, Has Attachments, To Me, an account), and New Message (`square.and.pencil`), over the list
  as Mail places it (mac-revamp.md, "Cera Mail").
- Conversation, three groups, in the order GNOME's header bar has them ("What is the Mac's, what is Proton's, and
  what is the same on both"; the process model's decision 7): Reply, Reply All, Forward; Archive, Trash; Move To, Label
  As, Snooze, each group a capsule of its own at the trailing end; the steps to the previous and next message stay in
  the View menu (HIG, Toolbars: three groups at most). The search field, then the person inspector's button, at the
  trailing end (Mail's place). Customizable: Move to Spam, Star, Print, Mark as Unread, Block Sender can be added.

**The list row.** Mail's: sender (semibold while unread, with the unread dot), date at the trailing edge, subject,
two lines of preview (Settings: None to 5, Mail's). Proton's additions, in fixed places so the eye learns them:
- the account's label at the trailing edge of the sender line, with two or more accounts (ARCHITECTURE.md, "Accounts");
- label chips under the preview: the first two, then "+3" (D-0043), each a small capsule in its colour;
- a thread count capsule, a paperclip, a star;
- an hourglass with "Expires in 3 days" for an expiring message, a clock with the time in Snoozed and Scheduled;
- a red exclamation and "Not Sent" for a failed send, with Retry in its context menu.
- **Categories:** when the account uses Proton's Categories (Primary, Social, Promotions, Newsletters, Transactions,
  Updates; Proton, August 2026), the merged Inbox shows them as a segmented control above the list, as Apple's Mail
  places its own categories. Hidden when no account uses them. **Unverified:** Mail's placement on macOS 27.
- **Hover actions** at the row's trailing edge for the pointer: Archive, Trash, Snooze, Mark as Unread (Spark,
  Gmail). Mail has none; Settings can turn them off, the same setting as GNOME's Hover Actions.
- **Swipes,** as Mail: right to mark read or unread, left to archive or trash (Settings, Reading). A swipe never deletes
  for good.
- **Context menu,** words grouped by meaning (Verso's rule): Open in New Window; Reply, Reply All, Forward; Mark as
  Unread, Star, Snooze; Move To, Label As, Archive; Move to Spam, Block Sender; Delete last.

**The conversation.** The newest at the top, as on GNOME and as Apple's Mail has it (the maintainer, 2026-12-26;
DESIGN.md, "The conversation"): the newest and the newest unread open, read ones folded to one line. Settings, Mail,
"Show Newest Message at the Top", on by default, is the same setting as GNOME's; off gives Proton's order, oldest at
the top. Each message:
- **Header:** the sender's picture and name (a click opens the person popover, section 4), the address in the
  secondary colour, recipients collapsed to "to Anna and 3 others", date. Then, in one line of symbols with tooltips:
  - the **lock** (always present, its form and words from the core): Proton's end-to-end encryption; PGP signed and
    verified; stored with zero-access encryption (sent to Proton unencrypted); signature could not be verified. Proton's
    colour meanings are kept (Proton blue for end to end, green for PGP) so a Proton user recognises them, with the
    shape and the popover's text carrying the meaning;
  - the **Proton badge** (a check seal) for verified official Proton mail;
  - the **shield** with the number of trackers removed and links cleaned; its popover lists them, as Proton's web does;
  - labels as chips, with × to remove on hover.
- **Rows above the body,** each one line with its button, never a yellow banner: "Remote content is blocked. Load"
  (fetched through Proton's proxy, ARCHITECTURE.md); Proton's warnings for suspected phishing and failed
  authentication in red, with Proton's words; "This message expires on 2 January at 14:00"; an invitation card
  (section 4); "Unsubscribe" where the message offers one.
- **Body** in the web view on the text background; Settings, Reading, Message Backgrounds (Automatic, Every Message Light, Every Message Dark: Standard on each message's switcher of three, DESIGN.md, "Message backgrounds").
- **Links:** hovering shows the full URL in a status bubble at the window's bottom leading corner, as Safari. With
  Proton's link confirmation on, a click asks in an alert: "Open “example.com”?" with the full address, the domain in
  bold, Open, Copy Link, Cancel (Cancel the default where the shown text and the address differ).
- **Attachments** as a strip of cards under the header: icon, name, size. Space or a click is Quick Look; the arrows
  move between them; a drag to Finder is the file; Save All… in the strip's menu.
- **Reply** opens inline at the newest end of the conversation (the top, or the foot with the oldest at the top), as
  on GNOME, with Open in Window to pop it out; Composing's "Reply in a New Window" opens it in a window at once, for
  Mail's habit.

**The person inspector** (⌥⌘I, the toolbar can carry it). The sender of the selected message, as Superhuman's
sidebar: the contact card's summary, their addresses with the key state, Recent Mail and Upcoming Events (section 4),
and actions. Closed by default; the window remembers.

**Search** in the toolbar's field, as Mail's: suggestions as tokens (From, To, Subject, Label, Folder, With
Attachments, a date, an account), a scope bar "All Mailboxes | Inbox" (Mail's). The suggestions are Go To's list, the
core's rows, each saying what Return does (DESIGN.md, "What Go To is for, and its rules"), drawn by Cera's own list
under the field and never by the system's completion. **Unverified** that the toolbar's field can hold that list; else
Go To's card opens under it. Proton's server searches sender, subject and
dates; bodies only with the local index on (Settings, Privacy). Without it the first result row says so: "Searching
subjects and senders. Search message content in Settings, Privacy." Results open the conversation at the message.
**Each Mail window has its own field** (a New Viewer Window too): its words, chips, suggestions, scope and results are
the window's (`MailModel.find`), a search field of its own in the core (`ToCore::Find`'s `field`), so a search started
in one window lists and opens in that window, whichever is in front when the core answers. The menus' Search Messages
and Go to the Search Field go to the front window's field. The sidebar's row menus are the window's too
(`MailModel.placeActions`): Rename…'s and Move to Folder…'s sheets show in the window whose row was asked, and what was
done shows at that window's foot.

**Keys.** The menus' (section 2). In the list: ↑ ↓ move, Space pages the message, Return opens it in a window,
⌫ deletes, ⌘Z undoes the last move, archive, label or delete (Mail's).

### 3.2 The composer

A window, as Mail's (ARCHITECTURE.md: `NSTextView` over the core's document model). Inline replies in the Mail window
use the same view. The text view holds the live text and typing never waits on the core process: the document
crosses to it at the core's save pace (mac-process-model.md, 3).

**Header fields,** Mail's: To, Cc, Bcc (shown by View-like toggles in the header's menu), Subject, and From.
- **From** is a pop-up of every address of every account, grouped by account under its label, the default first.
  Replying picks the address the message came to, never a guess (ARCHITECTURE.md, "Accounts"). With two accounts the
  composer's title names the account ("New Message, Work"), as Vox names the account where one speaks. Hide-my-email
  aliases appear where Proton lets Cera send from them; creating one is Proton Pass's (Mail's Hide My Email sits at
  the foot of its From menu; Cera would add "Create Hide-My-Email Address…" there if the SDK exposes it, **unverified**).
- **Recipient tokens** (`NSTokenField`): completion from Contacts across accounts and recent recipients, groups expand.
  Each token carries a small lock as the core's send preferences decide: end-to-end (Proton or pinned PGP key), PGP
  with an unverified key, or not encrypted. A token with a key problem is orange with the reason in its tooltip. A
  click opens the person popover.

**The toolbar,** three groups: Send (a button with a menu: Schedule Send, Proton's word, with Proton's choices
"Tomorrow, 08:00", "Monday, 08:00" and "Custom…", where Mail has Send Later); Attach (⇧⌘A), Format bar toggle; then Proton's: **Password**
(`lock`, filled when on) and **Expiration** (`hourglass`). Sign and Attach Public Key are in the Message menu and the
Send button's menu, for external recipients.

- **Protect with Password…** is a sheet: password, repeat, hint, and how long the message lives (Proton's default of
  28 days), with one line on what the recipient sees. Recipients outside Proton without a key get the protected
  message; the tokens show it.
- **Expire After** offers Proton's choices (1 hour, 1 day, 3 days, 1 week, Custom…). The header shows "Expires in 1
  day" while set.
- **Send:** ⇧⌘D (Mail's) and ⌘Return (Mimestream's, Spark's). During Proton's undo window the sidebar's foot of every
  Mail window shows "Sending… Undo", and Edit > Undo Send (⌘Z) takes it back to the composer, as Mail does.
- **Attachments:** ⇧⌘A, a drop on the window, a drop of files on the Dock icon (a new message), a paste. Inline
  pictures stay inline. Large files warn at Proton's limit, before upload.
- **Drafts** save as one types (PRINCIPLES.md, 1). Closing never asks: the draft is in Drafts, and a new draft with
  nothing written is discarded. Message > Delete (⌘⌫) in a composer deletes the draft.
- **Signatures** per address from Proton; the quoted original and forwarded message are opaque blocks
  (ARCHITECTURE.md), drawn as a quote bar with "Show Quoted Text", never rewritten.
- **The text view's system features stay:** spelling, substitutions, text replacements, Writing Tools, Dictation,
  Services, the Character Viewer (as Vox, principle 9). Writing Tools may send text to Apple's Private Cloud Compute;
  it runs only when the person asks (kept, the maintainer, 2026-12-26).

### 3.3 The Calendar window

**What leads now.** Calendar.app is the base, which the maintainer likes and which is still the most Mac-like. It has
barely changed for years (its only macOS 26 change was the look). The others add:

| App | Best at | Cera takes |
|---|---|---|
| Calendar.app | Day, Week, Month, Year; popover editing; Quick Event; the invitations inbox; Focus filters | All of it, as the base |
| Fantastical | Natural-language entry; calendar sets; Join buttons; a menu bar agenda | Natural language (parsed in the core); account filters with Focus; Join |
| Notion Calendar (Cron) | Keyboard first; time zones side by side; join from the menu bar; sharing free times as text | ⌘K; Proton's secondary time zone as a second ruler; Insert Free Times |
| BusyCal | An inspector beside the grid; list view | The event inspector (⌥⌘I) as an option |
| Amie | Drag mail into the calendar | Dropping a message on the grid makes an event linked to it |

**Layout.** Sidebar and grid, as Calendar.app.
- **Sidebar:** per account, under its label as the one level of headers (Apple's iCloud, D-0144), the calendars in
  their kinds' order (the person's own, shared with them, subscribed, holidays) with no kind headings. Each row a checkbox
  in the calendar's colour and its name; a shared calendar shows a person symbol, a subscribed one an antenna. Below,
  Calendar.app's mini month. Right-click: Get Info, Share Calendar…, Show Only This Calendar, Export…, Delete
  Calendar… (password-scoped, below).
- **Toolbar:** sidebar button; Invitations (the tray, with a count while any wait: Calendar.app's inbox); New Event
  (`plus`, which opens the Quick Event field); in the centre the Day | Week | Month | Year segmented control; at the
  trailing end ‹ Today › and the search field. Title: "December 2026".
- **Views:** Day, Week (7 or 5 days, Settings), Month (scrolling continuously), Year, as Calendar.app. No separate
  list view in M3; search results are a list, as Calendar.app's. Year as Calendar.app's (D-0144): twelve months of six
  weeks filling the window, the months' names in red, the days around each month dimmed, a week-number column where
  week numbers are shown, today a red circle, with Cera's shading of the days that have events.
- **Secondary time zone:** a second time ruler beside the first in Day and Week, labelled with both zones' short
  names, as Proton's web shows it and Notion Calendar shows several.
- **Event look:** filled in the calendar's colour at Calendar.app's strength (in the dark a deep shade of the colour,
  its words in the colour, 12 points: measured beside Calendar.app, D-0144), title and time; the event selected filled
  with its colour whole and its words white or black, as Calendar.app's (D-0157, to confirm); an unanswered invitation
  hatched with the colour as an outline until answered; a declined one hidden (View > Show Declined Events); an event
  waiting in the outbox (offline) with a small clock badge; one Proton refused with an exclamation and its reason in
  the popover (ARCHITECTURE.md: `refused_calendar_changes`).

**Making and editing events** (Calendar.app's gestures):
- Drag across empty time to make an event; double click empty time for a one-hour event; drag to move, drag the edge
  to resize, ⌥-drag to copy. Each change goes through the core at once (ARCHITECTURE.md, `edit::ahead`).
- **Quick Event:** New Event (⌘N, or the toolbar's +) opens Calendar.app's one-line field: "Lunch with Anna Friday
  12:30 at Café Noir". The parsing is the core's (PRINCIPLES.md, 6), so GNOME parses the same; it shows the parsed
  event as one types, as Fantastical does, before Return creates it.
- **The popover** (double click, Return, or ⌘E): title; location; all-day; starts and ends, each with its time zone
  when it differs from the calendar's or when Settings asks for zones per event (Proton allows different zones at
  start and end); repeat; calendar (a pop-up grouped by account, colours shown); invitees; reminders (notification or
  email, as Proton has them); video ("Add Proton Meet Link", or Proton's automatic link when invitees are added, as
  the Proton setting says); notes. Changes save as one leaves each field, as Calendar.app does.
- **No inspector:** an event's details open in the popover only, with no side panel, not on ⌥⌘I either (the
  maintainer, 2027-01-01, D-0040).
- **Repeating events:** a change asks Calendar.app's question: "Only This Event", "All Future Events", "All Events"
  (where Proton allows all three).
- **Invitees:** tokens with each one's answer (a check, a question mark, a cross); a click opens the person popover.
  An event with invitees says before saving who will get mail: "Send Update to 3 Invitees" or Cancel; deleting says
  "Delete and Notify" (ARCHITECTURE.md: deleting mails a cancellation first).
- **Join Meeting** (⌘J): the event's popover, its notification and the menu bar item show Join from 10 minutes
  before until it ends, for Proton Meet and any link the core recognises. It opens the link (Proton Meet's Mac app if it
  handles the link, else the browser; **unverified**).

**Proton's extras, placed:**
- **Get Info…** on a calendar is a sheet: name, colour, description, default reminders, default duration, and for
  shared calendars the owner and one's permission.
- **Share Calendar…** is a sheet with two sections, in Proton's words: **People** (Proton users, each with a pop-up
  "See all event details" or "Edit", Remove) and **Links** (Full view or Limited view, Copy Link, Delete Link). Calendar.app
  puts sharing in the same place.
- **New Calendar Subscription…** (⌥⌘S, Calendar.app's): a sheet with the URL, a name and a colour; Proton fetches it,
  so the sheet says how often Proton does. Read-only, as Proton has it.
- **Add Holidays Calendar…:** a sheet with country, language, colour and reminders.
- **Booking pages** (Proton's paid scheduling, `calendar.proton.me/bookings`): a "Copy Booking Link" item in the Event
  menu and the composer's Insert menu where the account has one; creating them stays Proton's web for now.
- **Delete Calendar…** needs Proton's password: an alert says "Deleting a calendar needs your Proton password, so
  Cera opens Proton's page for it in your browser", with Open Proton and Cancel (ARCHITECTURE.md; maintainer's rule).

**Invitations.** The toolbar's Invitations popover lists those waiting, each with Accept, Maybe, Decline and the
calendar it goes to; the same three are in the event's popover, the Event menu and the notification. Answering an
invitation from outside Proton asks which calendar first, once per account (then remembered).

**Account filter.** View > Accounts (All, or one) and a Focus filter, as Calendar.app filters calendars by Focus and as
Fantastical's calendar sets do, without a second concept of "sets".

### 3.4 The Contacts window

**What leads now.** Contacts.app is the base: three columns, a card that turns into a form with Edit. It knows nothing
about the person beyond the fields. Cardhop adds a natural-language field and quick actions; modern relationship
managers (Folk, Dex, Clay) add the history of contact. Cera takes the field, the actions, and a short history from mail
and calendar it already holds; it does not become a CRM (open question 1).

**Layout.** Sidebar, list, card, as Contacts.app.
- **Sidebar:** All Contacts (merged across accounts), then per account under its label: All, and its **Groups**. On
  a free plan the Groups header shows dimmed with one line: "Contact groups need a paid Proton plan." No upsell beyond
  that line.
- **List:** names in the system's order and sort (Contacts' own settings are not readable by Cera, so Settings,
  Contacts, offers First Last or Last, First, and Sort By); section letters; with two accounts the account's label at
  the trailing edge. The same person in two accounts is two rows: the merged list is a view, never a merge of cards.
- **Card,** read mode: picture, name, company; a row of action buttons as Contacts.app's (Mail, New Event, Copy); then
  the fields; Notes; Groups; then Cera's additions, each a section with a header:
  - **Encryption:** per address, Proton or external, the keys with their fingerprints, which are trusted (pinned),
    and the preferences (Encrypt, Sign, PGP/MIME or Inline) as Proton keeps them, edited in Card > Encryption
    Settings… (a sheet). Import a key by dropping an `.asc` file on the section or Upload Key….
  - **Recent Mail** and **Upcoming Events** (section 4).
  - A footnote "Signed by you on Proton" for a verified card. A card whose signature fails shows a row at its top, in
    Proton's words, and nothing is hidden.
- **Edit** (⌘L, or the Edit button at the card's foot as Contacts.app): the card becomes a form in place; Add Field ▸;
  Done saves through the core (ARCHITECTURE.md: the change is saved against Proton's current card).
- **New Card from Text…** (the + button's menu, and New Card's field): Cardhop's parser ("Anna Berg anna@berg.dk +45
  12 34 56 78 Acme"), in the core, showing the fields it found before Return.
- **Photos:** drop a picture on the photo well, or click it for the system's picture picker; Proton keeps it in the
  card.
- **Duplicates:** Card > Look for Duplicates… lists likely pairs within one account (never across), with Merge; Merge
  Selected Cards for a chosen set, as Contacts.app.
- **vCard:** File > Import… (⌘O) or a drop of `.vcf` files on the list; Export vCard…; a drag of cards to Finder is a
  `.vcf` file.

### 3.5 The menu bar item

As Vox and Verso, a menu (`MenuBarExtra` with the menu style), in the core process so it is there with every app
quit (mac-process-model.md, 6), each row opening the app it belongs to, on by default (Vox's decision, December 2026), because
reminders and the next meeting are what a person glances at. Its icon is Cera's mark as a template image in the menu
bar's colour, with Verso's states: a dot for unread mail that alerts, a key badge while an account must sign in again,
faded and struck through while Proton cannot be reached.

The menu, top to bottom:
- **Update Cera…**, alone at the top while Sparkle has found an update (11A), opening Sparkle's window; the windows
  show the same as their notice, "Cera 0.2.0 is available.", with the same button.
- **Now and next:** "Design review, 14:00 to 15:00, in 12 min" with **Join** as its own item where there is a link;
  the rest of today, up to three events; "Tomorrow: 2 events". Notion Calendar and Fantastical both lead with this.
- **Invitations (2)…**, which opens the Calendar window's Invitations popover.
- **Inbox: 12 Unread**, which opens Mail at the merged inbox.
- New Message, New Event.
- "Jane Doe Must Sign In Again…", one per account, only when needed.
- Mail, Calendar, Contacts; Settings…; Quit Cera (alone, last). No About row: each app's app menu has it.

A popover with a month and an agenda, as Fantastical's, was the alternative; the flat menu is settled (DESIGN.md, "The
tray and the menu bar item"). Showing the next meeting's title as text in the menu bar is an option, off by default.

### 3.6 Settings

The Mac's own Settings window (the `Settings` scene), laid out like macOS's System Settings (maintainer, 2027-01-01,
D-0050, which replaced the tabs of 2026-12-29): a sidebar of pages and the page, grouped forms, a line under each
setting saying what it changes, applied at once (HIG, Settings). Each app has its own Settings window (⌘,) over the
same core settings, opening on its own app's page. How it is drawn, and why, is `docs/design/mac-revamp.md`.

**Every setting's title, meaning and group are the core's catalog** (`cera_core::settings_rows`), the same as
GNOME's, so a setting is called one thing on both and Go To's setting rows open it by name in whichever app they are
picked. **The pages are GNOME's by name, in all three apps** (decided, 2026-12-29): General, Accounts, Mail,
Calendar, Notifications, Privacy and Security, AI Agents, where Mail holds the groups Reading, List and Composing, and
Filters sit under their account as on GNOME. The table below is this note's first draft, by Apple Mail's tabs; read
its Reading and Composing as groups of Mail, and Filters as a group of the account:

| Tab | Holds |
|---|---|
| **General** | Open at Login · Keep Running in the Background · Show in Menu Bar (and Show Next Event in Menu Bar) · Dock Badge (Inbox Only, All Unread, None) · Default Email App (Mail's) · Downloads folder for attachments |
| **Accounts** | Mail's list with + and −; for the chosen account: name, primary address, plan and storage used, its label in lists ("Work") and optional tint, Addresses (each address and alias, read-only, the default for sending), Auto-Reply (on, dates, message; dimmed with the plan line where the plan lacks it), Manage on Proton… (opens Proton's account page), and − as Sign Out… |
| **Notifications** | Whether macOS allows them, and Open Notification Settings… · New mail: Inbox Only, Inbox and Favorites, or chosen folders, per account · Reminders · Invitations. Sounds and banners are System Settings' (as Vox) |
| **Reading** | Organize by Conversation (Proton's setting, "the same in Proton's web app") · Message order · Preview lines · Show Contact Photos · Categories (Proton's) · Mark as Read · Swipe Left and Right · Hover Actions · Use Dark Backgrounds for Messages · Remote Content (Proton's: Ask, or Load through Proton's Proxy) · Embedded Images · Confirm Links (Proton's) |
| **Composing** | Default reply (Reply, Reply All) · Reply in a New Window · Undo Send delay (Proton's) · Signatures per address (Proton's, edited here, saved to Proton) · Sign Messages to Outside Recipients · Attach Public Key (Proton's) |
| **Filters** | Proton's filters for the chosen account, Mail's Rules pane: a list with on switches, + and −, the edit sheet ("If any/all of the following conditions are met… Perform the following actions"), Apply to Existing Mail…. Sieve filters Cera cannot edit show read-only with Edit on Proton… |
| **Calendar** | Default calendar per account · Week starts on · Days per week (7, 5) · Day starts and ends · Show week numbers · Secondary time zone (Proton's) · Ask for time zones per event · Add invitations from Proton users automatically (Proton's) · Add Proton Meet links automatically (Proton's) |
| **Privacy** | Search Message Content (the local encrypted index: on or off, its size, Delete Index) · Show in Spotlight (per kind, off). No Lock Cera When the Screen Locks: the screen lock is enough (the maintainer, 2027-01-01, D-0025) |
| **AI Agents** | Vox's tab, for Cera's MCP server (ROADMAP.md), off until switched on; which accounts an agent sees |

**Settings that are Proton's** say so in their line ("Your setting in Proton, the same on every device"), as Vox
marks Talk's, and are written to Proton, not kept by Cera. Settings that duplicate System Settings are left out (HIG,
Settings: "avoid including redundant versions" of systemwide settings).

**Sign Out…** asks in an alert with no default button (as Vox): "Sign out of jane@proton.me? Its mail, drafts not
yet saved to Proton, and its keys leave this Mac." Sign Out (destructive), Cancel. Opening Settings on Accounts puts the
focus on the list, never on −.

### 3.7 Accounts and sign-in

- **First run:** the sign-in window, small, centred: Cera's icon, one line ("Your Proton Mail, Calendar and Contacts on
  this Mac"), **Sign In with Proton…** as the default button, and the non-affiliation notice in the secondary colour
  (PRINCIPLES.md, 9). The button opens Proton's page in the default browser (ARCHITECTURE.md, "Signing in").
- **Waiting:** the window shows the eight-character code large and monospaced, "Check that Proton's page shows this
  code", a small spinner with "Waiting for Proton…", Open the Page Again, and Cancel. After nine minutes without an
  answer: "The sign-in request ended. Start Again". Never a password field.
- **Done:** the window closes and Mail opens on the merged inbox; then the Open at Login alert, then macOS's request
  for notifications (asked now, when the person knows why; as Vox).
- **Add Account…** (Cera menu, as Mail's; Settings, Accounts, +) opens the same window.
- **Already signed in:** the window says "jane@proton.me is already in Cera" and shows that account.
- **Signed out by Proton:** at once (`Core::signed_out`), the account's section in the Mail sidebar shows the key
  symbol; the merged lists drop its rows and the list's first row says "Jane Doe must sign in again. Sign In…"; the
  menu bar item and Dock menu gain the item; one notification is posted, "Sign in again to keep receiving Jane Doe's
  mail". Sign In… runs the browser flow for that account. When no account is left, every window shows the sign-in
  window's content in its place.
- **Password-scoped actions** (deleting a calendar; account security) are never in Cera's own forms: an alert says why
  and opens Proton's page (3.3).

### 3.8 Notifications

The core decides what notifies (ARCHITECTURE.md); the core process posts it under its own name, "Cera", withdraws it
when read elsewhere, and handles its buttons with no app open; a click opens the app it belongs to
(mac-process-model.md, 6).

| Kind | Title, subtitle, body | Actions | Level |
|---|---|---|---|
| New mail | Sender; subject; first line (the account's label in the subtitle with two accounts) | Mark as Read, Archive, Trash (the maintainer, 2027-01-01) | Active; grouped by conversation (`threadIdentifier`) |
| Reminder | Event title; time and place | Join (with a link), Snooze (5 minutes, or until it starts) | Time sensitive, as Calendar.app's |
| Invitation | "Anna invited you"; event and time | Accept, Maybe, Decline | Active |
| Reply to one's event | "Anna accepted Design review" | none | Passive |
| Sign in again | "Jane Doe must sign in again" | Sign In… | Active, once |
| Not sent | "Your message to Anna was not sent"; the reason | Show | Active |

- **Communication notifications** for mail (`INSendMessageIntent`), so the sender's picture shows and a Focus can let
  chosen people through, as Vox. **Unverified** whether Apple's own Mail does so on macOS 27; take its lead.
- Reminders for the next 24 hours are also scheduled with the system ahead of time, so they fire if Cera has quit
  (ARCHITECTURE.md).
- A click opens the right window at the message, event or account.

### 3.9 Empty, loading, offline and error states

Principle: show what is there, say what is awaited, and never block (PRINCIPLES.md, 2 and 3).
- **Empty:** `ContentUnavailableView` with the system's symbol and one line: "No Message Selected" with the mailbox's
  counts under it (Mail's); "No Mail" in an empty mailbox; "No Events" in an empty Day; "No Card Selected"; "No
  Results" with "Search All Mailboxes" when the scope was narrow.
- **Loading:** cached rows show at once. Where nothing is cached yet, a small spinner and "Loading Inbox…" centred in
  the list; never a full-window spinner, never skeleton rows that pretend to be mail. More rows load as one scrolls,
  with a spinner row at the foot.
- **Offline:** the sidebar's foot says "Offline" with a cloud and slash, and the list's first row "You are offline.
  Mail shown is from 14:02." Actions are queued and say so on their row (a clock badge); sending says "Will send when
  online" in Outbox. Changes Proton must answer (invitations, events with invitees) are dimmed with the reason in the
  tooltip.
- **Proton slow or refusing:** "Proton asked Cera to wait. Trying again at 14:05" as a row, never repeated attempts in
  the person's face (PRINCIPLES.md, 13).
- **One item failed:** on its row or in its popover, with the reason and Retry or Discard (a message: Retry, Edit,
  Delete; an event: Try Again, Undo Change).
- **The Keychain locked** (rare on a Mac): "The Keychain Is Locked" with Try Again in the window's place, as GNOME's
  "The Keyring Is Locked"; nothing kept is lost or made anew (ARCHITECTURE.md, "A locked keyring stops the start, and
  loses nothing"; mac-process-model.md, 6).
- **The core process not there:** "Starting Cera…" while it starts, "Reconnecting…" over what was last drawn if it
  stopped, and its own page if it does not start or is holding back (mac-process-model.md, 5).

## 4. Moving between the windows

The three windows share one store, so moving between them is a matter of opening the right view. How the best apps do
it: Fantastical and Cardhop share one subscription and one action ("schedule with this contact"); Superhuman puts the
sender's context beside the mail; Notion Mail inserts free times and Notion Calendar joins meetings; Outlook and
Mimestream show an invitation's day inside the message; Amie turns a dragged mail into an event. Apple's own apps link
through data detectors and "Siri Found" suggestions. Cera's way, from that:

1. **One person popover everywhere.** A click on a name (a sender, a recipient token, an invitee, an attendee, a row
   in search) opens the same popover: picture, name, the address clicked with its lock state and the Proton badge;
   actions **New Message**, **New Event with…**, **Show in Contacts** or **Add to Contacts…**, Copy Address; and two
   short lists, **Recent Mail** (the three newest conversations with any of their addresses) and **Upcoming** (the next
   three events they are invited to). Each line opens its window at that item. The Mail window's person inspector is
   the same at full height.
2. **An invitation in Mail is a calendar card.** Above the body: the event's title, time in the person's zone (and the
   organiser's if it differs), place, Join link, a strip of the person's own day around that time with conflicts
   outlined, Accept, Maybe, Decline, and Show in Calendar. Updates and cancellations show what changed ("New time:
   15:00"). An answer from an outside invitee is applied as the mail opens (ARCHITECTURE.md, `apply_reply`), and the
   card says "Anna accepted". Built in 10G3 (protocol 26): the card is drawn from the core's `InvitationCard` above
   the body of the message that holds it, its answers one segmented control, an answer held for the Undo Send delay with
   Undo in the card's own line (Mail has no toast on the Mac), Remove from Calendar for a cancellation.
3. **An event leads back to its mail.** An event that came by invitation has Show Invitation in Mail; an event made
   from a dropped message keeps the message's link in its notes and a "Show Message" button. **Email Attendees…**
   opens a composer to every invitee, the subject the event's title.
4. **A sender becomes a contact in one step.** Add to Contacts… in the popover opens the Contacts window's new card,
   filled with the name and address, in the account the message came to; the key the sender's mail was signed with is
   offered for pinning.
5. **A contact shows its context.** The card's Recent Mail and Upcoming Events lists come from what the store holds, so
   they cost Proton nothing; **Show All Mail** opens the Mail window with a From token search (one server search, only
   on that click: PRINCIPLES.md, 13).
6. **Free times go into a message.** In the composer, Insert > Free Times… opens a small week from Calendar: the person
   drags across free slots, and the text ("Tuesday 14:00 to 15:00, Wednesday 10:00 to 11:30 (Copenhagen)") is inserted
   (Notion Calendar's idea, no server needed). Where the account has a Proton booking page, Insert > Booking Link.
7. **Drag and drop between windows,** each also a menu item:
   - a message onto the Calendar grid: a new event at that time, titled by the subject, linked to the message;
   - a contact onto a composer's field: a recipient; onto the Calendar grid: a new event with them invited;
   - a contact or group onto Mail's New Message button or the Dock icon: a new message to them;
   - an event onto a composer: the event's details as text and its `.ics` attached;
   - files onto the Dock icon: a new message with them attached;
   - a message to Finder: an `.eml`; an event: an `.ics`; a card: a `.vcf`;
   - a message onto a folder in the sidebar: moved; onto a label: labelled, keeping its other labels (Mimestream's
     rule).
8. **Go To (⌘K) spans all three.** One card, from any window: mailboxes and labels, people (opening the popover's
   actions), calendars, dates ("next tuesday" goes to Calendar), events by title, and the menu bar's commands. The
   matching and ranking are the core's, so GNOME's equivalent finds the same things.
9. **The apps themselves:** each its own Dock icon; Window menu ⌥⌘1, ⌥⌘2, ⌥⌘3; the Dock menus; the menu bar item. An
   act that belongs to another app is routed to it through the core, which opens it or brings its window forward
   (mac-process-model.md, 4). A window already open is brought forward, never duplicated.

## 5. Where Cera diverges from Apple's apps, and why

| Apple's app does | Cera does | Why |
|---|---|---|
| Mail opens replies in a new window | Inline reply at the conversation's newest end, with Open in Window (setting for Mail's way) | Modern clients all reply in place; a long thread stays in view; as on GNOME |
| Mail's toolbar leads with Archive, Delete and Junk | Reply, Reply All, Forward; Archive, Trash; Move To, Label As, Snooze | One order of the main actions on the Mac and GNOME, for people who use both; the toolbar is the person's to rearrange |
| Mail has no hover actions on rows | Archive, Trash, Snooze, Unread on hover | Triage by pointer in one move; can be turned off |
| Mail's mailboxes are folders only | Folders and labels, both in the sidebar; Label As… beside Move To… | Proton's model; squeezing labels into folders loses messages in several places |
| Mail's Flag in seven colours | Star (one), on Mail's key ⇧⌘L | Proton has a star; colours are labels' job |
| Mail's Remind Me | Snooze (the message leaves the inbox until then) | Proton's feature and word, kept on the server so the web and phones agree |
| Mail's search over a local copy | Server search of subjects and senders; bodies with an opt-in local encrypted index | Proton's bodies are encrypted; an index is a choice to keep one on disk |
| Mail loads remote content by default (with Privacy Protection) | Blocked until allowed, then through Proton's proxy | PRINCIPLES.md, 5; Proton's default |
| Calendar.app has no Event menu | An Event menu | Accept, Join and Email Attendees need a home in the menu bar (principle 2) |
| Calendar.app has no secondary zone ruler | A second ruler | Proton has the setting; Notion Calendar shows it works |
| Calendar.app edits only in popovers | Popover only (D-0040; the inspector went with FM2) | Many invitees and long notes fit poorly in a popover |
| Contacts.app's card ends at the fields | Encryption, Recent Mail and Upcoming Events on the card | Proton keys belong to the person; context is what Contacts lacks |
| Contacts.app merges across accounts as linked cards | Never merges across accounts | Each card is Proton's in one account; a silent merge would hide where a change goes |
| Mail, Calendar and Contacts each keep their accounts | The three apps share one core process, signed in once | Proton's session is one per account, and one owner keeps requests to the person's own use (mac-process-model.md) |
| Mail has no menu bar item | One, on by default | Reminders and the next meeting want a glance; Vox's decision |

## 6. Where Cera differs from Vox Nubis and Verso

Kept from the family as is: the menu bar as the map, no toasts, ⌘Z for what can be undone and alerts with no
default button for what cannot, Settings as System Settings with a line under each setting, notices as list rows, Liquid Glass only
from system components, Open at Login offered once, the menu bar item as a menu, the Keyboard Shortcuts window that
reads the menus, the AI Agents tab, the non-affiliation notice.

Different, and why:
- **Three apps over one core process** where Vox is one app: Cera Mail, Cera Calendar and Cera Contacts
  (mac-process-model.md). Mail viewers are a `WindowGroup` as Mail's are; Calendar and Contacts are single `Window`s.
- **Mail's keys, not Messages'**: ⌘1 to ⌘9 are favourite mailboxes (Mail's), not pinned conversations; window
  switching is ⌥⌘1 to ⌥⌘3, not ⌘0.
- **The composer is Mail's window,** not Messages' capsule: mail is long, formatted and addressed.
- **Account marks are text labels** ("Work") per ARCHITECTURE.md, with an optional tint, where Vox uses a coloured
  mark: in mail the account is read beside a sender's name, where a word is clearer than a dot.
- **Notification Reply opens a composer** instead of replying in the banner: a mail reply quotes, addresses and may need
  encryption choices.
- **One Settings in three apps:** each app opens the same pages over the same core settings.
- **Three Dock icons that stay while their apps run,** with no "Stay in the Dock without a Window": the background
  work is the core process's, so no app has to hide in the menu bar to keep it going.

## 7. Open questions for the maintainer

The decisions that shape the build (distribution, the bundle, Settings' pages, the order of the main actions, ⌘Q,
the background) are settled (maintainer, 2026-12-29): mac-process-model.md, section 10. What is
left here is taste inside a window, the recommendation first.

1. **How far towards a relationship manager?** Recommend Recent Mail and Upcoming Events on the card and nothing more
   for M3; keep-in-touch reminders or "last contacted" later if wanted, computed from what the store holds.

Settled of the first four: an event's details in a popover, no inspector (DESIGN.md, D-0040); Mail's three columns only in the
first release, no classic layout (maintainer, 2027-01-01, D-0042); label chips in rows, the first two and a count
(DESIGN.md, "The list", D-0043).

**Settled since the first draft** (the maintainer; ROADMAP.md, "To decide with the maintainer"; DESIGN.md): replies
inline, with Reply in a New Window as a setting; no single-letter keys, and no option for Proton's; each app stays in
the Dock until ⌘Q; the next meeting's title in the bar an option, off (the flat menu bar item is reopened for a redesign, D-0064); hover actions
on, with their setting; Spotlight opt-in per kind; Smart Mailboxes not planned; Writing Tools kept in the composer.

## Sources

Apple:
- Human Interface Guidelines: [Toolbars](https://developer.apple.com/design/human-interface-guidelines/toolbars),
  [Sidebars](https://developer.apple.com/design/human-interface-guidelines/sidebars),
  [Split views](https://developer.apple.com/design/human-interface-guidelines/split-views),
  [The menu bar](https://developer.apple.com/design/human-interface-guidelines/the-menu-bar),
  [Settings](https://developer.apple.com/design/human-interface-guidelines/settings),
  [Materials](https://developer.apple.com/design/human-interface-guidelines/materials),
  [Search fields](https://developer.apple.com/design/human-interface-guidelines/search-fields),
  [Windows](https://developer.apple.com/design/human-interface-guidelines/windows),
  [Sheets](https://developer.apple.com/design/human-interface-guidelines/sheets),
  [Alerts](https://developer.apple.com/design/human-interface-guidelines/alerts),
  [Notifications](https://developer.apple.com/design/human-interface-guidelines/notifications),
  [Drag and drop](https://developer.apple.com/design/human-interface-guidelines/drag-and-drop),
  [Context menus](https://developer.apple.com/design/human-interface-guidelines/context-menus).
- WWDC25: [219 Meet Liquid Glass](https://developer.apple.com/videos/play/wwdc2025/219/),
  [356 Get to know the new design system](https://developer.apple.com/videos/play/wwdc2025/356/),
  [323 Build a SwiftUI app with the new design](https://developer.apple.com/videos/play/wwdc2025/323/),
  [310 Build an AppKit app with the new design](https://developer.apple.com/videos/play/wwdc2025/310/),
  [256 What's new in SwiftUI](https://developer.apple.com/videos/play/wwdc2025/256/).
- SwiftUI: [`inspector(isPresented:content:)`](https://developer.apple.com/documentation/swiftui/view/inspector(ispresented:content:)),
  [`MenuBarExtra`](https://developer.apple.com/documentation/swiftui/menubarextra),
  [`Settings`](https://developer.apple.com/documentation/swiftui/settings).
- Apple's Mail, Calendar and Contacts (macOS 15 and 26, from memory; to be read again on macOS 27). Coverage of iOS 27's
  Mail: [9to5Mac](https://9to5mac.com/2026/11/24/heres-everything-new-for-apple-mail-in-ios-27/).

Apps surveyed: [Mimestream](https://mimestream.com) and
[MacStories' review](https://www.macstories.net/reviews/mimestream-the-perfect-email-app-for-gmail-users-on-the-mac/);
[Spark](https://sparkmailapp.com); [Superhuman](https://superhuman.com); [HEY](https://www.hey.com);
[Notion Mail](https://www.notion.com/product/mail); [Canary](https://canarymail.io); [Airmail](https://airmailapp.com);
[Fantastical](https://flexibits.com/fantastical); [Cardhop](https://flexibits.com/cardhop);
[Notion Calendar](https://www.notion.com/product/calendar); [Amie](https://amie.so);
[BusyCal](https://www.busymac.com/busycal/).

Proton: [Categories](https://proton.me/support/mail-categories);
[Proton Meet](https://proton.me/blog/introducing-proton-meet);
[Appointment scheduling](https://proton.me/support/calendar-appointment-scheduling).

The family: `vox-nubis/docs/mac-design.md`, `vox-nubis/docs/mac-ux-principles.md`, `vox-nubis/docs/mac-ux-review.md`,
`vox-nubis/DESIGN.md`, `verso/DESIGN.md` ("How each platform is used").

## Summary

- Each window is its Apple app: Mail's three columns, menus and keys; Calendar.app's views, gestures, popovers and
  invitations inbox; Contacts.app's three columns and Edit card. Keys move with the window (⌘N, ⌘1).
- Three apps, each its own Dock icon and its own menus (Mail's with Mailbox and Message, Calendar's with Event,
  Contacts' with Card), over one core process. Every command there with its key.
- Mail takes the leaders' best: inline replies, hover actions, ⌘K Go To, a sender inspector, Schedule Send and Undo
  Send. Proton's model as it is: labels and folders, Snooze, Categories, encryption locks, trackers.
- Proton's extras placed: lock and shield in the message header; Password and Expiration in the composer's toolbar;
  Share Calendar, subscriptions and holidays in Calendar's sheets; keys and preferences on the contact's card.
- One person popover links the windows; an invitation is a calendar card in Mail; drag and drop between all three.
- Menu bar item: a menu in the core process, on by default, next meeting with Join first. Three Dock icons.
- The frame is the Mac's, the content and its words Proton's, and the map (names, the order of the main actions, Go
  To, the settings' names, the places, the defaults) the core's and the same as GNOME's.
- Open: CRM depth (the process model's decisions are settled, mac-process-model.md, section 10).
