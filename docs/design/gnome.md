# Cera on GNOME: design guidelines

How Cera's GNOME edition looks and behaves: the Mail, Calendar and Contacts windows, the tray item, and what joins
them. Written 2026-12-26 for M2, as one of two platform notes (the Mac's is written apart; a reconciliation follows).
Once settled, the decisions move into DESIGN.md and each feature gets its row in `docs/parity.md`.

The maintainer's direction: native to GNOME everywhere; **where GNOME has no reference or the answer is unclear,
take the Mac's way** (Apple's Mail, Calendar and Contacts and the macOS conventions), adapted to libadwaita. Each
such place is marked **Mac's way** with the reason, and section 5 lists them together.

Targets: gtk4-rs 0.11 (GTK 4.18 floor), libadwaita-rs 0.9 with `v1_8` (libadwaita 1.8 floor, as Vox Nubis's
tarball; GNOME 50 ships 1.9), WebKitGTK 6 for message bodies. A widget newer than 1.8 is marked so.

Read with: PRINCIPLES.md (7, native; 3, never hang; 5, remote content blocked), ARCHITECTURE.md ("The process and
its windows", "Accounts", "Linux"), and the family's design notes: Vox Nubis's DESIGN.md (the GNOME interface,
running in the background, preferences), `vox-nubis/docs/palette.md` (Go To) and Verso's DESIGN.md ("How each
platform is used").

## 1. Principles

1. **A GNOME app first.** Header bars, split views, boxed lists, toasts, the system accent and fonts, Adwaita's
   icons. The identity comes from the app icon only, never from Proton's purple or restyled controls (Verso's and
   Vox Nubis's rule). Proton's colours appear only where they are data: a calendar's or a label's colour.
2. **The family's habits.** Same words for the same things as Vox Nubis and Verso: title case for buttons and
   titles, an ellipsis where a command asks for more, no em-dashes, Preferences as a window with a sidebar, Go To on
   Ctrl+K, Run in Background, the top bar icon's menu, the first close told once.
3. **Proton's words, Proton's settings.** Labels, folders, Snooze, Schedule Send, Almost All Mail, as Proton names
   them, so people coming from the web app find them. A setting Proton keeps (conversation mode, undo-send delay,
   auto-reply, the keyboard shortcuts switch) is read from and written to Proton, and says "the same on every
   device", as Vox Nubis marks Talk's.
4. **Better than the web app where a desktop can be:** one inbox and one week across accounts; several windows at
   once; the keyboard for everything; real notifications that withdraw themselves; GNOME's search; drag and drop
   with Files; running without a window; no page loads. Never a feature the web app lacks that would make Cera a
   second store or decide what Proton would decide (PRINCIPLES.md, 4).
5. **Security is shown, not hidden.** Encryption state, a blocked remote picture, a link's real address, a sender's
   verification are visible where the person acts, in words as well as icons, never colour alone.
6. **Honest and calm state.** What is pending looks pending; what failed says so with Retry; nothing waits on the
   network to draw (PRINCIPLES.md, 2 and 3).

## 2. The building blocks

### Windows and layout

- **`AdwApplicationWindow`** for Mail, Calendar and Contacts, opened by `app.mail`, `app.calendar`,
  `app.contacts`. Window titles "Cera Mail", "Cera Calendar", "Cera Contacts", so the overview and Alt+Tab tell
  them apart; the header bars show the content's title. More than one Mail window may be open (`app.new-window`,
  Ctrl+Shift+N, as Geary); Calendar and Contacts are single windows, raised when asked for again.
- **`AdwToolbarView`** for every pane: header bar on top, an action bar at the bottom where a narrow width moves
  actions there. Content panes use the `.view` background; sidebars keep the sidebar background.
- **Split views.** libadwaita's "Triple Pane Layouts" (adaptive layouts guide) give two shapes. Cera uses the
  second for Mail and Contacts: an **`AdwOverlaySplitView`** holding the sidebar, its content an
  **`AdwNavigationSplitView`** of list and detail. Wide, three panes; narrower, the sidebar overlays (toggled by
  `sidebar-show-symbolic` at the list's header start and F9, as GNOME Calendar toggles its sidebar); narrowest, one
  pane at a time with libadwaita's back button. Calendar uses an `AdwOverlaySplitView` alone, as GNOME Calendar.
- **`AdwBreakpoint`** on each window, in `sp`. The values below borrow GNOME Calendar's own (1000sp and 700sp) and
  GNOME Contacts' (560sp), so Cera folds where its neighbours do.
- **`AdwBottomSheet`** (1.6) is not needed for the main layouts. `AdwDialog`s become bottom sheets on their own when
  the window is narrow, which covers the event editor, Go To and pickers.

### Sidebars

- **`AdwSidebar`** (libadwaita 1.9, prefix and suffix 1.10) has flat sections, selection, context menus, drop
  targets and a suffix per item, but no nesting, no collapsible sections and no check buttons (read from the 0.9.2
  bindings' API). Mail needs nested folders and collapsible accounts; Calendar needs a check button per calendar. So
  Cera does not wait for it:
  - Mail's sidebar is a `GtkListView` over a `GtkTreeListModel` with `GtkTreeExpander`, styled
    `.navigation-sidebar`, section headers from the list view's header factory (GTK 4.12 sections).
  - Calendar's is a `GtkListBox` (`.navigation-sidebar`) with a check button and colour per row, as GNOME Calendar's
    calendar list.
  - Contacts' (All Contacts and the groups) is flat and is where `AdwSidebar` fits once the floor is 1.9 (open
    question 1).
- Counts are a dim numeric label at the row's end (`.dimmed`, `.numeric`), as Geary shows them; no accent capsules
  in sidebars.

### Feedback

- **`AdwBanner`**: window-level state that lasts (an account signed out, offline, Proton refusing this version,
  auto-reply on). One per window, the most pressing; never for one message's notices (those are inline, 3.1).
- **`AdwToast`** for the result of an action, with Undo where Proton can take it back (archive, move, label, mark,
  delete to Trash, send while the undo-send delay runs). The HIG's toast pattern; Ctrl+Z undoes the last too, as
  Geary binds it.
- **`AdwAlertDialog`** only for what cannot be undone or needs a decision: Delete Forever, Empty Trash, Sign Out,
  an unconfirmed link, discarding a composer that never saved. Cancel is the default; the action is
  `.destructive-action` where it destroys.
- **`AdwDialog`** for focused tasks (event editor, password for a message, expiry, labels picker when narrow, Go To).
- **`AdwStatusPage`** for empty, signed-out and error panes (2.4). **`AdwSpinner`** (1.6) for waiting, shown only
  after 300 ms so fast answers do not flash.
- **`AdwPreferencesDialog`** is not used for Preferences, which is a window with a sidebar as in Vox Nubis and
  Verso (3.6). Smaller settings dialogs (an account's signature, a filter) are `AdwPreferencesDialog`s.
- **`AdwAboutDialog`** with the non-affiliation notice in its comments, the licence (AGPL-3.0), and credits for
  Proton's SDK and WebClients.
- **`AdwShortcutsDialog`** (1.8; GTK's `GtkShortcutsWindow` is deprecated) on Ctrl+?, each window listing its own
  sections plus General.

### Controls and style

- Rows: `AdwActionRow`, `AdwEntryRow`, `AdwSwitchRow`, `AdwComboRow`, `AdwExpanderRow`, `AdwButtonRow` (1.6),
  `AdwSpinRow`, in `.boxed-list`s; read-only facts as `AdwActionRow` with `.property`.
- **`AdwToggleGroup`** (1.7) for small exclusive choices: Calendar's views, an invitation's Yes, Maybe, No.
- **`AdwWrapBox`** (1.7) for recipient chips, label chips and attachment cards.
- **`AdwSplitButton`** for Send with Schedule Send, and Reply with Reply All and Forward.
- **`AdwAvatar`** for people: initials and a generated colour; a picture only from the contact's own photo, or a
  sender image where Proton's "show sender images" setting is on, fetched through Proton's proxy like remote
  content.
- **Style classes:** `.suggested-action` (Send, Save, Sign In), `.destructive-action`, `.flat`, `.pill` (Status
  Page buttons), `.circular`, `.dimmed` (1.7, replaces `.dim-label`), `.heading`, `.caption`, `.title-1` to
  `.title-4`, `.numeric` (times, counts), `.monospace` (fingerprints), `.card` (invitation card, attachment cards),
  `.document` (1.8, the composer's body font), `.success`, `.warning`, `.error` for text only beside an icon.
- **Accent:** the system's (GNOME 47+). Cera sets none. Calendar and label colours are Proton's data: each event
  fill and chip is checked for WCAG AA text contrast in light and dark, adjusted in the core, as Vox Nubis measures
  its dots.
- **Icons:** Adwaita's. What Adwaita lacks (archive, label, snooze, hourglass, a shield) comes from GNOME's Icon
  Development Kit under `cera-*-symbolic` names, embedded as Vox Nubis does.

### Search, menus, drag and drop, keys

- **Search:** a `GtkSearchEntry` over the list pane, shown by a search button always at the window's top left, the start of the sidebar's header (maintainer,
  2026-12-29; DESIGN.md, "Search"), Ctrl+Shift+K and Ctrl+Alt+F to show and focus it (`docs/shortcuts.md`), and
  type to search when the list has focus. The maintainer first chose a field always in sight (2026-12-26), then a
  button that is, with the field shown on demand, as GNOME's own apps do.
- **Go To** (Ctrl+K), the family's palette (`vox-nubis/docs/palette.md`, its shared crate): folders, labels,
  messages by subject, contacts, events, calendars, commands and Preferences rows in one list, from any window; a
  pick opens in its own window. Modern mail and calendar apps (Superhuman, Notion Calendar) put the same on Cmd+K.
- **Menus** follow the HIG (Menus): the primary menu (`open-menu-symbolic`, "Main Menu") above the sidebar; 3 to
  12 items; submenus of 3 to 6, never nested. Context menus open on right click, long press, Shift+F10 and the Menu
  key, are for what was clicked (the selection if the click was in it), grouped by meaning in Verso's order: where
  it is seen and answered, what is done with it, then what takes it away, the destructive last.
- **Drag and drop** with `GtkDragSource` and `GtkDropTarget` (4.4): messages onto folders and labels, files in and
  out, `.ics` and `.vcf` files to import, events to move. Details per surface.
- **Keys:** GNOME's standard keys (HIG, Keyboard shortcuts reference) first, then GNOME's own mail and calendar apps
  (Geary, GNOME Calendar), then Apple's with Ctrl for Cmd. All listed in the shortcuts dialog and Go To.

### 2.4 Empty, loading, offline and error states

- **Empty:** an `AdwStatusPage` with the place's icon and a plain title: "No Messages", "No Message Selected" (or
  "3 Messages Selected" with batch actions, Apple Mail's way), "No Events", "No Contacts" with Add Contact…, "No
  Results" with "Search All Mail" when the search was in one folder.
- **Loading:** the window draws what the store has at once. A list waiting for its first page shows a spinner in
  its place after 300 ms; more rows load with a spinner row at the foot. A message body waiting for Proton shows its
  header at once and a spinner where the body goes. No skeleton rows (not a GNOME pattern).
- **Offline:** an `AdwBanner` "Offline. Changes are sent when Cera is back online." Actions still apply at once and
  queue (ARCHITECTURE.md, "How state reaches the windows"); a queued item shows a small clock in its row with "Waiting
  to send" in its tooltip. Sending, a calendar change with attendees and anything Proton must decide are refused
  offline with a toast saying why.
- **Errors:** an action Proton refuses is undone in place with a toast naming it and Retry. An account Proton signed
  out gets the banner built today ("Jane Doe must sign in again", Sign In…); two or more read "2 accounts must sign
  in again" and Sign In… asks which. Proton refusing this version of Cera: a banner "Proton no longer accepts this
  version of Cera" with Update. Proton in maintenance or asking Cera to slow down: a banner with no button, gone
  when it passes.

## 3. The surfaces

### 3.1 The Mail window

**Layout.** `AdwOverlaySplitView` (sidebar) around `AdwNavigationSplitView` (list, message). Breakpoints:
at most 1000sp the sidebar overlays; at most 700sp list and message show one at a time. Adaptive to 360sp. The
build today folds at 640sp with the sidebar and list as one split; it moves to this shape.

**The sidebar** (**Mac's way** for its structure: GNOME's Geary lists each account apart, and Apple Mail's merged
mailboxes are the better answer for several accounts):
- Header: the window switcher (section 4) as the title, the main menu at its end. The window's title stays "Cera Mail".
- With one account: Inbox, Snoozed, Scheduled, Drafts, Sent, Starred, Archive, Spam, Trash, and All Mail or Almost
  All Mail (whichever the person's Proton setting shows), then the sections **Folders** (nested, with expanders,
  each folder's colour where Proton has one) and **Labels** (a dot in the label's colour).
- With two or more: the same system places merged across accounts, each with an expander to the accounts' own
  ("Inbox" opens to "Work" and "Personal", as All Inboxes does in Apple Mail). Below, a section per account headed
  by its label, holding its Folders and Labels, collapsible by its header, remembered.
- Unread counts on Inbox, folders and labels with unread mail, Drafts and Scheduled as plain counts.
- Context menus: a folder has Mark All as Read, New Subfolder…, Rename…, Colour, Delete…; a label the same without
  subfolders; Empty Spam… and Empty Trash… on those. New Folder… and New Label… at the end of their section's
  header menu.
- Drops: a message dropped on a folder moves, on a label adds the label; a closed folder opens after hovering 1 s.

**The list pane.**
- Header: start, the sidebar toggle when the sidebar is hidden or overlaid; title the place ("Inbox"), subtitle
  the unread count or, merged, "All Accounts"; end, New Message (`mail-message-new-symbolic`), Search, and the
  filter menu button as Vox Nubis's (Show: All, Unread, Starred, With Attachments; Sort: Newest First, Oldest
  First), filled and accent-tinted while it hides anything.
- Rows (`GtkListView`, multiple selection): the sender (or recipients in Sent and Drafts) and, at the end, the time
  ("14:05", "Tue", "25 Dec", the desktop's clock format); under them the subject. On the second line's end, small
  icons in a fixed order: attachment, expiring (hourglass, the time left in its tooltip), scheduled or snoozed
  (with the time), the conversation's message count, star. Label chips (up to two, then "+3") under the subject.
  The account's label, dim, before the time when two or more accounts show, as built.
- **Unread is bold**, as built and as Vox Nubis on GNOME; no dot. Read rows are regular.
- No body preview by default: Proton's list carries no snippet and bodies are encrypted; a preview would mean
  fetching and decrypting every body. If the core can give one cheaply (from the local search index), it is a
  third dim line, a setting (open question 4).
- **Hover actions** (modern, from Spark and Mimestream; GNOME has none): on hover or keyboard focus the row's
  time gives way to Archive, Trash, Snooze and Mark as Read or Unread as flat icon buttons with tooltips naming
  their keys. Touch has the context menu by long press.
- Selection: click, Ctrl and Shift click, Ctrl+A. On touch, Select (`selection-mode-symbolic`) in the list's
  menu enters GNOME's selection mode with check buttons and an action bar at the bottom (HIG, Selection mode; as
  GNOME Contacts).
- No pull to refresh: the event loop keeps the list current; F5 checks now, as GNOME Calendar's
  Synchronize (its other key, Ctrl+R, is Reply in Mail).

**The message pane.**
- Header (`AdwToolbarView` top): start, back when folded; end, an `AdwSplitButton` Reply (menu: Reply All,
  Forward, Forward as Attachment), Archive, Move to… (a popover listing the account's folders with a search entry),
  Label As… (a popover of check buttons with colours and a search entry, "New Label…" at its foot), Snooze (Later
  Today, Tomorrow, This Weekend, Next Week, Choose a Time…), and a menu (Mark as Unread, Star, Move to Spam, Block
  Sender…, Report Phishing…, Unsubscribe, Print…, View Headers, Show Original, Save as File…, Open in New Window,
  Delete). Narrow (at most 500sp), Archive, Trash, Move and Reply go to a bottom bar and the rest to the menu.
- **Conversation mode** (when Proton's setting says so): messages stacked as cards, the newest and every unread one
  open, older ones folded to a one-line native row (sender, first words, date), as Geary and Apple Mail stack
  them. Only open messages have a web view; a long thread folds its middle into "5 more messages". Single-message
  mode shows one card.
- **A message's head:** `AdwAvatar`, the sender's name (click opens the person popover, section 4) with the
  address dim, and badges after the name: Proton's official badge for mail from Proton, a verified-signature mark
  for a PGP-signed sender whose key is trusted. To, Cc and Bcc fold to "to me and 3 others" (click opens them). The
  date, the label chips, the account label when merged.
- **The lock** (Proton's meanings, the core's state): a lock icon before the date, its tooltip and a popover on
  click in words: "End-to-end encrypted", "End-to-end encrypted and signed by the sender", "Encrypted with PGP",
  "Sent by Proton with TLS, stored encrypted", "Signature could not be verified" (warning). Shape and words carry
  the meaning; colour only adds. The popover shows the sender's key fingerprint and "Trust This Key" for PGP
  senders, as Proton's web app does.
- **Inline notices**, between head and body, one line each with an icon and a flat button, never one with a button
  left out and at most three lines of the others, in this order: phishing or spam warning (from Proton's verdict, `.warning`, "Not Spam" button); the message expires
  ("Expires in 2 days"); remote content hidden ("Pictures from the web are hidden", Load Pictures, with "Always for
  this sender" in its menu; Ctrl+I as Geary binds Show Images); trackers removed ("2 trackers removed", a popover
  listing them, Proton's tracker protection).
- **An invitation** shows a `.card` above the body (Gmail and Proton's web app do the same; Apple Mail only links):
  the event's title, when (in the person's zone, with the organiser's zone where it differs), where, the Proton
  Meet link with Join, the organiser and "4 attendees", the calendar it lands in (a dropdown of the account's
  writable calendars), a clash line ("Overlaps Design review"), an `AdwToggleGroup` Yes, Maybe, No, and Show in
  Calendar. An update or cancellation says what changed and offers Update Calendar or Remove from Calendar. A
  reply from an outside attendee says "Anna accepted" and that it was applied.
- **The body** in WebKitGTK 6 (JavaScript off, no network, Cera's scheme for inline pictures), its width clamped
  at about 800 px for reading, zoomable with Ctrl+plus, Ctrl+minus and Ctrl+0. Plain-text mail in the `.document`
  font. Quoted text and signatures folded behind "…".
- **Links:** the address shows in a tooltip on hover. Where Proton's link confirmation is on (it is by default),
  a click opens an `AdwAlertDialog` "Open Link?" with the full address and its domain in bold, Cancel the default,
  Open Link, and "Do not ask again for this domain", as Proton's own dialog. A link whose text names a different
  domain than its target says so in the dialog.
- **Attachments** as cards in an `AdwWrapBox` under the body: icon or thumbnail, name, size; click previews in a
  dialog (pictures, PDFs through the platform where available, text), double click opens with the default app
  through the OpenURI portal after saving to a private cache, Save… through the file chooser portal; Save All….
  Dragging a card out gives the file.

**Keys** (Geary's, GNOME's existing mail client, where it has one; Apple Mail's with Ctrl otherwise):
Ctrl+N new message; Ctrl+R reply; Ctrl+Shift+R reply all; Ctrl+L forward (Geary); Ctrl+U mark read or unread
(Geary); Ctrl+D star (Geary); Ctrl+E archive (Geary has Ctrl+K, which is Go To in the family; open question 2);
Ctrl+M move to; Ctrl+B label (Geary), and in the composer bold as everywhere; Ctrl+J spam (Geary; Apple's ⇧⌘J);
Delete trash; Shift+Delete delete forever (asks); Ctrl+I load pictures; Ctrl+F search mail; Ctrl+Shift+F find in
the open message (Geary's Ctrl+F; in a mail app the mailbox is searched far more); Ctrl+G and Ctrl+Shift+G next
and previous match; Ctrl+period and Ctrl+comma next and previous message (Geary); Space and Shift+Space page the
message; Alt+1 to Alt+4 the sidebar, the list, the message, the composer (the family's areas, Vox Nubis); F9 the
sidebar; Ctrl+Z undo; Ctrl+Shift+N new window. **Single-key shortcuts** (j, k, e, r, a, f, #, and so on) follow
Proton's own keyboard shortcuts setting and key map, read from Proton, so the web app's keys work in Cera; off
where Proton's is off. Geary offers the same as a preference.

### 3.2 The composer

**Where it opens.** A new message opens in a window of its own (`AdwWindow`, not modal, several at once; Apple Mail
and Geary). A reply opens inline at the foot of the conversation, with Pop Out (Ctrl+D, Geary's Detach) to its
own window; Mimestream, Spark and Geary do the same. Folded to one pane, the composer takes the whole window as a
pushed page. Closing a composer keeps the draft (it saves as one types; PRINCIPLES.md, 1) and says so in a toast,
"Draft saved", with Undo to reopen it; Discard (Ctrl+Shift+Delete, in the menu) asks only if the draft was ever
sent to Proton.

**Layout**, adaptive to 360sp:
- Header: start, Attach (`mail-attachment-symbolic`, Ctrl+T as Geary, Ctrl+O as GNOME's Open also bound); title
  the subject or "New Message"; end, `AdwSplitButton` **Send** (`.suggested-action`, Ctrl+Return) whose menu holds
  Schedule Send: Tomorrow Morning, Monday Morning, Choose a Time…; then the composer's menu.
- Fields as rows, no boxes around them, as Apple Mail and Geary: **From** (only when the account has more than one
  address, or always when merged: a dropdown of account, address and aliases, grouped by account, with Create an
  Alias… for a hide-my-email alias where the SDK offers it, else opening Proton Pass's page); **To**, with Cc and
  Bcc revealed by buttons at its end; **Subject**.
- Recipients are chips in an `AdwWrapBox` with an entry; suggestions from Contacts (across the sending account's
  contacts, groups included) in a popover as one types, Tab or Enter takes one. Each chip shows Proton's
  encryption state for that address: a lock for end-to-end (Proton) or PGP (pinned or published key), none for
  plain TLS, a warning for a broken key. A chip's menu: Edit, Copy Address, Show Contact, Remove. Pasting a list of
  addresses makes chips.
- **The body:** `GtkTextView` over the core's document model (ARCHITECTURE.md, "Mail"), `.document` font, spell
  checked through libspelling as Vox Nubis. Quoted original and forwarded parts are uneditable blocks shown dimmed
  with a fold. The signature from the sending address, replaced when From changes.
- **Formatting** (**Mac's way**: GNOME has no reference for rich text in mail apart from Geary's always-on
  toolbar): a format bar hidden by default behind an "Aa" toggle in the footer, as Apple Mail's, with Bold, Italic,
  Underline, Strikethrough, lists, Link… and Remove Formatting; the keys work without it (Ctrl+B, Ctrl+I, Ctrl+U,
  Ctrl+Shift+X as Vox Nubis, and Ctrl+L for Link…, Geary's key, active while the body has the focus).
- **The footer** (an action bar): the "Aa" toggle, then Proton's extras as toggle buttons that show their state:
  - **Password** (lock with a key): for non-Proton recipients. An `AdwDialog` "Password Protection": Password,
    Repeat, Hint (optional), with the expiry Proton gives such mail (28 days by default) stated. When set, chips of
    outside recipients change their lock to "Password protected".
  - **Expiration** (hourglass): an `AdwDialog` with In 1 Hour, In 1 Day, In 3 Days, In 1 Week, Choose…; the button
    shows the choice as text ("Expires in 1 day").
  - **Request Read Receipt** and **Attach Public Key** in the composer's menu, as Proton's web composer has them.
  - The draft's state at the end, dim: "Saved", "Saving…", "Not saved: offline" (PRINCIPLES.md, 2).
- **Attachments:** cards in an `AdwWrapBox` above the footer with remove buttons; files dropped anywhere on the
  composer attach; a picture dropped into the text goes inline; pasting a picture puts it inline. A file over
  Proton's limit is refused at once with why.
- **Sending:** the window closes, and the Mail window's toast says "Sending…" with Undo for Proton's undo-send
  delay (Proton's setting, 0 to 20 s), then "Message sent", or "Message not sent" with Open Draft and Retry. With no
  Mail window open, a notification carries the same Undo. Scheduled mail lands in Scheduled with its time.
- **Keys:** Ctrl+Return send; Ctrl+T attach; Ctrl+D pop out; Ctrl+Shift+C and Ctrl+Shift+B reveal Cc and Bcc
  (Apple Mail's ⌥⌘C, ⌥⌘B); Ctrl+W or Escape close (saved); Ctrl+bracketleft and Ctrl+bracketright quote level
  (Geary).

### 3.3 The Calendar window

**What to take from whom.** GNOME Calendar (49 and 50: `AdwOverlaySplitView` with a date chooser and the calendar
list, Month and Week, Agenda below 700sp, a bottom bar with previous, next, Today, the view switcher and Add Event,
an `AdwDialog` event editor, Quick Add popover) is the GNOME reference and its structure is kept. Calendar.app
brings Day view, an invitations inbox, the event popover that edits in place, and its keys. Fantastical brings the
natural-language entry and the list beside the grid; Notion Calendar (Cron) the second time zone in the gutter, a
command palette, and joining the next meeting from the menu bar; Amie the light touch and quick drag to create.

**Layout.**
- Sidebar (`AdwOverlaySplitView`, pinned, F9), its header the window switcher (section 4) with the main menu at its
  end (the window's title stays "Cera Calendar"): a month mini-calendar at the top (a custom grid drawn from the
  core's month layout, as GNOME Calendar draws its own; dots on days with events), then **Invitations** with a
  count when any wait, then the calendars grouped by account (headings only with two or more accounts): each row a
  check button in the calendar's colour, the name, and badges for shared ("Shared by Anna, can edit"), shared by
  link, subscribed (read-only) and holidays. Sections **Shared with Me**, **Subscribed** and **Holidays** under each
  account where present. Ctrl+click a check button shows only that calendar (**Mac's way**: Calendar.app's
  ⌥⌘-click; GNOME has none). A row's menu: Show Only This Calendar, Colour, Rename…, Share…, Notifications…,
  Calendar Settings…, and Delete Calendar…, which opens Proton's page (a password-scoped action).
- Content: an `AdwToolbarView`. Header: start, the sidebar toggle, Today, previous and next; title the period,
  short ("21 to 27 Dec", "December 2026"), in a space of fixed width so the views' toggle keeps its place; end, Search, New Event (`list-add-symbolic`), the main menu.
  An **`AdwToggleGroup`** Day, Week, Month in the header's centre when wide (where Calendar.app has its segmented
  control; GNOME Calendar keeps its switcher in the bottom bar), moving to a bottom bar at most 1000sp, as GNOME
  Calendar moves its own.
- Breakpoints: at most 1000sp the sidebar overlays; at most 700sp **Agenda** replaces Week and Month, as GNOME
  Calendar does, and Day stays: a phone shows the agenda list with the mini-month folding above it.

**Views.**
- **Week** (the default) and **Day**: an all-day row, then the hour grid, events in the calendar's colour (a
  light fill with a strong edge, text checked for contrast), the layout's columns from the core. A line at the
  current time in the accent colour (deliberately not Calendar.app's red: GNOME's accent). Business hours tinted
  from Proton's working hours where set. The **secondary time zone** (Proton's setting) as a second column of hours
  in the gutter, headed by the zone's short name (Notion Calendar, Outlook).
- **Month:** a grid scrolling by week continuously (GNOME Calendar 50 and Calendar.app both scroll), "+3 more"
  from the core opening a popover of that day.
- **Agenda:** a list of days with their events, also the shape of search results.
- **Year:** not at first (open question 6).
- Pending invitations draw hatched and outlined until answered; declined ones are hidden unless "Show Declined
  Events" is on (Calendar.app has the same switch). Events of a read-only calendar show a small lock in the popover,
  never in the grid.

**Making and changing events.**
- Drag in an empty part of the grid to make an event of that length (GNOME Calendar, Calendar.app, Amie); a double
  click makes an hour's event; either opens the popover with the title focused. Drag an event to move it, its edges
  to resize, with Alt to copy. Enter on a focused slot makes one too.
- **New Event** (Ctrl+N) opens a popover entry, "Lunch with Anna Friday at 13 at Mikkeller", parsed by the core
  into title, time, place and invitees, with the parsed result shown live under the field before Enter, and Add
  Details… for the full editor. **Mac's way**: Calendar.app's quick event and Fantastical's parser; GNOME
  Calendar's Quick Add has a title and a calendar only. Languages: open question 9.
- **The event popover** (click on an event): title, time with its zone when not the person's, calendar with its
  colour (changeable), place (a link to the map portal), Join for a Proton Meet link, the person's RSVP as a toggle
  group when invited, attendees summarised ("Anna, Bo and 3 others", expanding), notes, and Edit…, Duplicate,
  Delete in its menu. Simple fields edit in place (**Mac's way**: Calendar.app's popover inspector; GNOME
  Calendar's popover only shows).
- **The editor** (Edit…, or Ctrl+N's Add Details…): an `AdwDialog` with an `AdwNavigationView`, as GNOME
  Calendar's, a bottom sheet when narrow. Groups: title and place (`AdwEntryRow`s); **Proton Meet** (an
  `AdwSwitchRow` "Add Video Meeting", the link shown once made); time: All Day switch, Starts and Ends rows opening
  date and time pickers, Time Zone (per-event, hidden behind "Time zones" unless the event already has one), Repeat
  (`AdwComboRow` with Custom… as a subpage); **Calendar** (combo with colours, grouped by account; moving between
  accounts is not offered, as Proton cannot); **Notifications** (a list of reminders, Add Notification, each
  "10 minutes before" or "1 day before at 09:00 by email"); **Attendees** (an entry with contact suggestions, each
  attendee a row with avatar, name, RSVP state, Proton or outside, and remove; "Email Attendees…" at the foot);
  Notes. Save is `.suggested-action` (Ctrl+S, as GNOME Calendar); Delete Event is an `AdwButtonRow`
  `.destructive-action` at the foot. A change to a repeating event asks This Event, This and Following, All Events
  in an `AdwAlertDialog`, as GNOME Calendar and Calendar.app. A change that mails attendees asks first: "Send the
  update to 4 attendees?" Send, Don't Send, Cancel.
- **Invitations** (the sidebar row): a popover listing each waiting invitation (title, time, organiser) with Yes,
  Maybe, No and Show Invitation Mail; answering removes it. **Mac's way**: Calendar.app's Inbox; GNOME Calendar has
  none.
- **Sharing** a calendar (Share… in its menu): an `AdwPreferencesDialog` with People (Proton users, each with View
  or Edit, Remove), Invite Someone…, and Public Link (on or off, Full or Busy-only, Copy Link, Reset Link…).
  Subscribing to a calendar by URL and adding holiday calendars are in the main menu (Add Calendar ▸ New Calendar…,
  Subscribe to Calendar…, Add Holidays…).
- **Import and export:** an `.ics` dropped on the window or opened from Files asks which calendar (GNOME Calendar
  takes drops the same way). Export Calendar… in a calendar's menu.

**Keys** (GNOME Calendar's where it has them, then Calendar.app's): Ctrl+N new event; Ctrl+T or Home today
(both); Alt+Left, Page Up previous, Alt+Right, Page Down next (GNOME Calendar); Ctrl+1 Day, Ctrl+2 Week, Ctrl+3
Month, Ctrl+4 Agenda (**Mac's way**: Calendar.app's ⌘1 to ⌘4; GNOME Calendar's Alt+1 and Alt+2 would clash with
the family's Alt+digit areas); Ctrl+Shift+T go to date (Calendar.app); Ctrl+Page Down and Ctrl+Page Up next and
previous view (GNOME Calendar); Ctrl+F search; F5 or Ctrl+R refresh; Ctrl+plus and Ctrl+minus zoom the hours
(GNOME Calendar); arrows move between events, Enter opens the popover, Delete deletes (asks for a repeating or
shared event); F9 sidebar; Space toggles the selected calendar in the sidebar (Calendar.app).

**Accessibility:** the grid is custom drawing, so each event is an accessible object with title, time and
calendar in reading order, reachable by Tab and arrows (ARCHITECTURE.md, "Calendar").

### 3.4 The Contacts window

**What to take from whom.** GNOME Contacts (an `AdwNavigationSplitView` folding at 560sp, a list with Add and a
selection mode, a contact pane with Edit and Done, Mark as Favorite, Share as QR Code, import and export, link to
merge) is the reference and its shape is kept. Contacts.app adds the groups sidebar and smart filters. Cardhop
adds a typed entry that understands what was pasted and actions on each detail. Proton adds groups, encrypted and
signed fields and per-contact keys.

**Layout.** `AdwOverlaySplitView` (groups) around `AdwNavigationSplitView` (list, card). At most 860sp the groups
overlay; at most 560sp one pane at a time (GNOME Contacts' value). Adaptive to 360sp.
- **Sidebar header** (maintainer, 2026-12-27): the window switcher as its title and the main menu at its end, as Mail
  and Calendar (the HIG: with a sidebar, the primary menu goes above it). With no sidebar the list's header holds
  both, the switcher in the title's place and the main menu at its end.
- **Groups sidebar** (**Mac's way**: Contacts.app's lists; GNOME Contacts has no groups): All Contacts, Favorites,
  then each account's groups (headings with two or more accounts), with their colour. Groups need a paid Proton
  plan; on a free account the section is not shown, and Preferences says why. A contact dropped on a group joins
  it. With one account and no groups, the sidebar is not shown at all and the window is GNOME Contacts' two panes.
- **The list:** header with the sidebar toggle, Add (`list-add-symbolic`), the title with the count; Sort by First
  Name and Surname are in the main menu, as GNOME Contacts. Rows: avatar, name, and the account label when merged. Letter headings.
  Selection mode for batch actions: Add to Group…, Export…, Merge…, Delete….
- **The card:** a large avatar and the name at the top, under them quick actions as circular buttons: New
  Message, New Event (with this person invited), Copy Address. Then boxed lists: email addresses (each row: the
  address, its type, and its encryption state), phones, addresses, birthday, organisation, notes, URLs. Each row's
  menu has Copy and the action that fits (New Message, Open Map, Open Link). Below: **Recent Mail** (the last five
  messages from or to this person across accounts, from one server search when the card is shown, cached; Show All
  in Mail) and **Upcoming Events** with them (from the calendar store, no request). Both are the cross-window links
  (section 4); Cardhop's interaction history is the model.
- **Editing:** Edit (`document-edit-symbolic`; Ctrl+Return finishes, as GNOME Contacts) turns the
  card into `AdwEntryRow`s with Add Field…; Done saves (`.suggested-action`), Cancel leaves. Saving goes through the
  core's merge with Proton's fresh copy (ARCHITECTURE.md, "Contacts").
- **Proton's extras on the card:** a "Signed" or "Signature not verified" line at the foot for the card's signed
  fields, in words; **Encryption** (an expander row per address with keys): the pinned key's fingerprint, Encrypt
  by Default and Sign switches, PGP scheme (Inline or PGP/MIME) where the key is outside Proton, Import Key… and
  Remove; "Uses Proton's keys" for Proton addresses. These are the web app's per-contact settings, the same words.
- **New contact:** an entry at the top of a new card takes pasted text (a signature block, "Anna Berg
  anna@example.com +45 1234 5678") and fills the fields, shown before saving (**Mac's way**: Cardhop; GNOME has none);
  the fields below are the ordinary form. From Mail, Add to Contacts fills it from the sender.
- **Duplicates:** Merge… on two or more selected; a "Possible duplicates" row at the top of All Contacts when the
  core finds them (same address or same name), opening a dialog listing pairs with Merge and Not the Same, as GNOME
  Contacts' link suggestions.
- **Import and export:** Import From File… (vCard) in the main menu and by dropping a `.vcf` (asks which account
  when several); Export… for the selection, Export All Contacts… in the menu; dragging a contact out gives a `.vcf`.
  Share as QR Code from the card's menu, as GNOME Contacts.
- **Photos:** a click on the avatar in edit mode opens a file chooser and a crop, as GNOME Contacts' avatar
  selector.

**Keys** (GNOME Contacts', then Contacts.app's): Ctrl+N new contact; Ctrl+F search; Ctrl+Return finish editing;
Escape cancel; Ctrl+Delete delete (GNOME Contacts); Ctrl+Shift+M new message to the contact; F9 groups sidebar.

### 3.5 The tray item and its fallback

**With a tray** (KDE, or GNOME with the AppIndicator extension, which Ubuntu and Bazzite ship): a
StatusNotifierItem as Vox Nubis's, the same code path.
- **Icon:** Cera's symbolic mark in the top bar's colour, with Vox Nubis's badge language: a dot at the upper right
  for unread mail that notifies; an exclamation mark when an account must sign in again. A meeting about to start
  adds nothing to the icon (it is in the menu and a notification).
- **Menu** (a click opens it, as Vox Nubis):
  - a grey state line: "3 unread in Inbox" (merged), or "Not signed in" with Sign In…;
  - **Next event:** "Design review in 12 minutes" with Join when it has a Proton Meet link (Notion Calendar's and
    Fantastical's menu bar items); shown from 1 hour before;
  - New Message, New Event, New Contact;
  - Mail, Calendar, Contacts (open or raise each window);
  - Preferences… and Quit Cera.
- Activation tokens from the tray raise the window with focus (`ProvideXdgActivationToken`), as Vox Nubis does.
- Preferences, Appearance: Show in Top Bar and Colour, the same rows and words as Vox Nubis.

**Without a tray** (GNOME's default), Cera stays reachable the way GNOME's own background apps are:
- **Background portal:** `RequestBackground` with a reason ("Cera keeps checking for mail and reminders"), and
  `SetStatus` (version 2, one line, at most 96 characters) so GNOME's quick settings list shows Cera under
  Background Apps with "3 unread · Next: Design review at 14:00", updated at most once a minute.
- **Notifications** carry mail and reminders (3.7); clicking one opens the right window.
- **The desktop file's actions** (right click on the icon in the dash and app grid; built 2026-12-27): Calendar,
  Contacts, New Message, New Event (plain Cera is Mail). Each is a command-line option of the one program
  (`cera --calendar`, `--contacts`, `--new-message`, `--new-event`), handled by the running instance through
  GApplication's own forwarding (the same `app.*` actions as the menus), so the window comes forward with the
  launch's activation token. The file's generic name is "Mail, Calendar and Contacts", its categories Network, Email,
  Calendar and ContactManagement, so software centres and menus list Cera where a person looks for a calendar.
  Flatpak: none needed (the Exec lines of the actions are rewritten with the file's own). Launching Cera again raises
  the Mail window, or the window used last.
- **GNOME Shell search provider:** contacts (name, address), events (title, date), messages (subject, sender),
  never bodies, at most five rows, contacts first; a click opens the item in its window; the app icon beside the
  results opens Go To with the words. Answered from the running app only (ARCHITECTURE.md, "Linux"). Whether Cera
  appears is GNOME Settings, Search's own switch; Cera adds no switch of its own.
- **Default apps:** the desktop file declares `x-scheme-handler/mailto`, `text/calendar` and `text/vcard`, so Cera
  can be chosen in GNOME Settings, Default Apps for Mail and Calendar, and `.ics` and `.vcf` files open in it.
- **Unity launcher count** for docks that read it (Dash to Dock, Ubuntu's dock), as Vox Nubis; GNOME's dash shows
  none.
- **The first close** says once, in a low-priority notification, "Cera is still running" with how to quit and a
  Quit button, as Vox Nubis.
- **Not chosen:** feeding GNOME Shell's top bar calendar through Evolution Data Server. It would copy decrypted
  events into a second store outside Cera (PRINCIPLES.md, 4 and 5). Open question 12. (Settled otherwise: an
  opt-in mirror that says what it copies out, DESIGN.md, "Events in the system calendar".)

### 3.6 Preferences

A window of its own with a sidebar of pages, as Vox Nubis and Verso (an `AdwNavigationSplitView`, one page at a
time below 560sp). Ctrl+, from any window. Rows that are Proton's settings say so in their group's description:
"Saved in your Proton account, the same on every device".
- **Accounts:** a row per account (avatar, display name, address, plan), Add Account… (`AdwButtonRow`). An
  account's page: **Label** ("Work", used in merged views), its addresses with the default sending address and each
  one's display name and **Signature…**; **Auto-Reply** (Proton's: on or off, from and until, message), which also
  shows an `AdwBanner` in Mail while on ("Auto-reply is on for Work", Turn Off); **Filters** (Proton's: a list with
  on or off switches, Add Filter… for simple ones: from, to, subject contains, then move, label, mark read; complex
  Sieve filters shown read-only with Edit in Proton, which opens Proton's settings page); **Blocked Senders**;
  **Security** (Open Proton Account Settings for password, two-factor and recovery, Proton's page); **Sign Out…**
  (`AdwAlertDialog`: what is removed from this computer; Cancel the default).
- **General:** Run in Background, Open at Login (Background portal), the window to open at launch (Mail, or the
  last used).
- **Mail:** Conversation Mode and Undo Send delay (Proton's); Mark as Read (at once, after 2 seconds, manually);
  Single-Key Shortcuts (Proton's); After Archiving or Deleting (show the next message, the previous, the list);
  Search Message Bodies (the SDK's local encrypted index, off by default: its size on disk and Remove Index).
- **Calendar:** first day of the week (follows GNOME's since GNOME 50, overridable), Secondary Time Zone and
  Default Event Length (Proton's), Show Declined Events, Show Week Numbers, Default Calendar per account, Working
  Hours (Proton's where it has them).
- **Notifications:** New Mail (Inbox only, Inbox and chosen folders, none), per account; Calendar Reminders;
  Invitations; Sounds. GNOME Settings' own per-app switch still wins; a line says so.
- **Privacy and Security:** Load Remote Content (Ask, Always through Proton's proxy; Proton's setting), Block
  Email Trackers (Proton's), Confirm Links (Proton's), and Show Sender Images (Proton's); no Lock When the Screen Locks, the screen lock
  being enough (the maintainer, 2027-01-01, D-0025). A page header line: "Mail, events and contacts are decrypted on
  this computer only."
- **Appearance:** the app icon choice and Top Bar Icon rows, as Vox Nubis.
- **AI Agents:** the family's MCP page, when Cera's MCP server lands (ROADMAP.md), with Vox Nubis's words.

### 3.7 Accounts and sign-in

- **First run:** the window shows the sign-in `AdwStatusPage` as built (Cera's symbolic icon, "Sign In to
  Proton", a line saying Proton's page opens in the browser, Sign In… as a `.pill .suggested-action`), the
  non-affiliation notice under it in `.caption .dimmed`, under a flat header bar with no title, as GNOME's welcome
  pages and Vox Nubis's sign-in. While waiting: a spinner in the button's place, "Finish signing in in your
  browser", the code shown in `.title-2 .monospace` for the person to compare, Cancel, Open Again, Copy Link (Vox
  Nubis's set). No password field ever.
- **Adding an account:** Add Account… in the main menu and in Preferences opens the same page with a back button
  (built).
- **Signed out by Proton:** the banner (built), and the sign-in page titled "Sign In Again" naming the account when
  it was the only one (built).
- **Password-scoped actions** (delete a calendar, change the password, recovery): the item ends with an ellipsis
  and an external-link icon (`adw-external-link-symbolic`); a click opens Proton's page in the browser with a toast
  "Opened in your browser". Cera never asks for the password.
- **Which account:** a merged view's row carries the account label; acting on it uses that account. Making
  anything new in a merged view (a message, event, contact, folder) uses the account of the place selected, else
  the default account, shown in the From row, the Calendar row or the editor's account row before saving.

### 3.8 Notifications

Through `GNotification` (the Notification portal in the Flatpak). Withdrawn when read, answered or dismissed
elsewhere (the core says so; HIG, Notifications: "removes notifications that are no longer valid").
- **New mail:** title the sender, body the subject, the account label first when several ("Work: Lunch on
  Friday"). Default action opens the message in the Mail window; buttons Archive and Mark as Read. More than three
  at once from one poll become one, "5 New Messages", opening the Inbox (HIG: summarise high volume). Privacy: where
  the portal's version 2 is available, `display-hint` `hide-content-on-lock-screen` (unverified on GNOME 50; a
  check for ROADMAP.md); otherwise a setting "Show Message Subjects in Notifications".
- **Reminders:** title the event, body "In 10 minutes · Room 4" or "Now"; buttons Join (Proton Meet link) and
  Snooze (5 minutes); default opens the event's popover in Calendar. Priority high for reminders at the event's
  start. Not the portal's `alarm.ringing` category, which is for alarm clocks.
- **Invitations:** "Anna invited you to Design review", body the time; buttons Yes and No (Maybe in the window);
  default opens the invitation in Mail, where the card is.
- **Send results** only when no window shows them: "Message not sent" (Open Draft), the undo-send notification
  (3.2), a scheduled message sent.
- **Account:** "Jane Doe must sign in again" once, Sign In….

## 4. Moving between the windows

**One rule: everything has a home window, and every mention of it is a link there.** A person's home is Contacts,
an event's is Calendar, a message's is Mail. Each window can show a summary of the others' things without leaving,
and one click goes home.

- **The person popover** (**Mac's way** in part: Apple Mail's contact card on a name; Geary has a similar sender
  menu, so GNOME has a precedent): clicking a sender, recipient, chip or attendee anywhere opens a `GtkPopover`:
  avatar, name, the address clicked, its encryption state and the Proton badge, the account it is in Contacts
  under, and actions: New Message, New Event With…, Show in Contacts or Add to Contacts…, Search Mail From…, Copy
  Address, Block Sender…. This is how a sender becomes a contact.
- **Mail to Calendar:** the invitation card (3.1) answers in place; Show in Calendar raises Calendar at that day
  with the event selected and its popover open. A message's menu has Create Event… (title from the subject,
  participants invited, the message linked in the notes). Calendar's Invitations popover has Show Invitation Mail.
- **Calendar to Contacts and Mail:** attendee rows open the person popover; Email Attendees… (Calendar.app's
  "Email All Attendees") opens the composer with them and the event's title as subject. An event made from a
  message shows "From a message" with Show Message.
- **Contacts to Mail and Calendar:** the card's Recent Mail and Upcoming Events (3.4); New Message and New Event
  quick actions; Show All in Mail runs a Mail search for the person's addresses.
- **The window switcher** (maintainer, 2026-12-27, after an independent review of how a person finds Calendar and
  Contacts, `docs/design/review-finding-the-windows.md`): three linked icon toggles (Mail `mail-unread-symbolic`,
  Calendar `x-office-calendar-symbolic`, Contacts `system-users-symbolic`), the title of the header above each
  window's sidebar, the main menu at that header's end. The current window's toggle is on and inert; another's
  activates `app.mail`, `app.calendar` or `app.contacts`, from the click, so GNOME raises the window. Tooltips and
  accessible names carry the key from the core's table ("Calendar (Ctrl+Alt+2)"; the current one adds ", current
  window"). It goes with the sidebar at narrow widths, one tap behind the sidebar toggle. One widget
  (`window_switcher.rs`) serves the three windows; it reads nothing from Proton. Proton's own web app has its app
  grid in the same place, and GNOME apps put a view switcher in the header's title.
- **Between windows by key and menu:** each main menu's first section is Mail, Calendar, Contacts (the current one
  left out), with Ctrl+Alt+1, Ctrl+Alt+2, Ctrl+Alt+3 (open question 10); Go To lists them too; the tray, the dash
  icon's actions and the search provider open them from outside.
- **Mechanics:** every link is an application action with a parameter (`app.show-message`, `app.show-event`,
  `app.show-contact`, `app.compose` taking a `mailto:` URI, `app.new-event`), keyed by account and Proton's IDs.
  The same actions serve notifications, the tray, the search provider, Go To and the desktop file, so each place
  behaves the same. The target window is raised with the activation token of the click.
- **Not chosen:** one window with Mail, Calendar and Contacts as tabs (Proton's web app and Outlook). Separate
  windows let a week sit beside the inbox; a single window would also fight GNOME's one-window-per-task model and the
  Mac edition's three windows. A visible switcher that raises separate windows is a different thing and is chosen
  (above): GNOME's grouping of windows under one icon shows only the windows that are open, and offers no road to a
  Calendar that was never opened.

## 5. Where Cera takes the Mac's way, and where not

**Taken, because GNOME has no reference or a weaker one:**

| Where | The Mac's way | Why |
|---|---|---|
| Mail sidebar | Merged system mailboxes with expanders to each account, accounts as collapsible sections (Apple Mail) | Geary lists accounts apart; merged inboxes are Cera's point |
| Composer formatting | Format bar behind an "Aa" toggle (Apple Mail) | Geary's toolbar is always on; most mail is plain |
| Message selection | "3 Messages Selected" pane with batch actions (Apple Mail) | GNOME has selection mode for touch only |
| Person popover | Contact card on a name, with actions (Apple Mail) | Geary's is a menu only; this is the hub of section 4 |
| Calendar views | Day view, Ctrl+1 to Ctrl+4 (Calendar.app) | GNOME Calendar has Month and Week, and its Alt+digit keys clash with the family's |
| Calendar list | Ctrl+click shows only one calendar (Calendar.app's ⌥⌘-click) | No GNOME equivalent |
| Event popover | Edits simple fields in place (Calendar.app) | GNOME Calendar's popover only shows |
| Invitations | An inbox of waiting invitations (Calendar.app) | GNOME Calendar has none |
| Quick entry | Natural language for events and contacts (Calendar.app, Fantastical, Cardhop) | GNOME Calendar's Quick Add is title only |
| Contacts groups | A groups sidebar (Contacts.app) | GNOME Contacts has no groups; Proton does |
| Go to date | Ctrl+Shift+T (Calendar.app) | GNOME Calendar has none |

**Deliberately not the Mac's way:**
- **No menu bar, no toolbar of many buttons:** header bars with few buttons and the primary menu (HIG, Header
  bars and Menus); everything else in context menus, shortcuts and Go To.
- **Unread is bold, no blue dot** (GNOME's mail and chat apps; Vox Nubis's decision for Linux).
- **Search is hidden until asked** (HIG, Search), not a fixed field in the toolbar.
- **Undo in a toast** as well as Ctrl+Z, where the Mac relies on ⌘Z alone.
- **The now-line and selection in the accent colour**, not Calendar.app's red.
- **No Dock badge:** GNOME's dash has no counts; the tray dot, the background status and the Unity count stand in.
- **Preferences as a window with a sidebar**, the family's GNOME pattern, not the Mac's tabbed Settings.
- **Quit in the main menu**, against the HIG's advice to leave it out: closing the last window does not quit, and
  without a tray there is no other visible Quit (Vox Nubis keeps Quit in its menu for the same reason).
- **Folding to phone width:** libadwaita's adaptive layouts, which the Mac apps do not have.

## 6. Proton's features: where each lives

| Feature | Where on GNOME |
|---|---|
| End-to-end encryption, lock indicators | Message head lock with popover in words (3.1); recipient chips (3.2); contact email rows (3.4) |
| Password-protected mail to outsiders | Composer footer, Password dialog (3.2) |
| Expiring messages | Composer footer, Expiration; hourglass in rows; inline notice (3.1, 3.2) |
| Undo send, scheduled send | Toast with Undo; Send split button's Schedule Send; Scheduled place (3.1, 3.2) |
| Snooze | Header button, hover action, context menu; Snoozed place |
| Labels and nested folders | Sidebar sections; Label As… and Move to… popovers; chips in rows |
| All Mail, Almost All Mail | One sidebar place, following Proton's setting |
| Conversation or single message | Proton's setting, Preferences, Mail; the message pane follows |
| Several addresses, aliases | Composer From row, Create an Alias…; Preferences, the account's addresses |
| Filters, auto-reply | Preferences, the account's page; auto-reply banner in Mail |
| Remote content, trackers | Inline notices; Preferences, Privacy and Security |
| Link confirmation | "Open Link?" alert (3.1) |
| PGP, sender verification, Proton badge | Message head badges and lock popover; contact Encryption (3.4) |
| Spam and phishing reporting | Message menu, Move to Spam, Report Phishing…; inline warning |
| Encrypted local search | Preferences, Mail, Search Message Bodies; Mail search uses it when on |
| Attachment preview | Attachment cards and preview dialog (3.1) |
| Encrypted events, several calendars | Calendar sidebar by account (3.3) |
| Shared calendars, permissions | Sidebar badges; Share… dialog |
| Public links, subscribed ICS | Share… dialog; Add Calendar ▸ Subscribe to Calendar… |
| Invitations and replies | Invitation card in Mail; Invitations popover; editor's Attendees |
| Holiday calendars | Add Calendar ▸ Add Holidays…; Holidays section |
| Per-event and secondary time zones | Editor's Time Zone row; gutter column |
| Reminders | Editor's Notifications; notifications with Join and Snooze |
| Proton Meet links | Editor's Add Video Meeting; Join in popover, notification and tray menu |
| Encrypted and signed contact fields | "Signed" line on the card (3.4) |
| Contact groups | Groups sidebar (paid plans) |
| Per-contact keys, encryption preferences | Card's Encryption expander |
| vCard import and export, merging, photos | Contacts main menu, drops, selection actions, avatar editor |

## 7. Open questions for the maintainer

1. **libadwaita floor: 1.8 or 1.9?** 1.9 brings `AdwSidebar`, which only fits Contacts and Preferences. **Recommend
   staying on 1.8** with Vox Nubis's floor; the custom sidebar lists are needed for Mail and Calendar anyway.
2. **Ctrl+K: Go To (the family) or Archive (Geary)?** **Recommend Go To on Ctrl+K**, Archive on Ctrl+E (Gmail's and
   Superhuman's "e"). Either way Proton's single keys give "a" or "e" for those who want them.
3. **Inline reply or always a window?** **Recommend inline with Pop Out** (Geary, Mimestream, Spark); new messages
   in windows.
4. **Body previews in the list?** Only possible from decrypted bodies. **Recommend none at first**, then an opt-in
   third line if the local index provides it without extra requests (PRINCIPLES.md, 13).
5. **Hover actions on rows?** Not a GNOME pattern, common in modern mail. **Recommend yes**, on hover and keyboard
   focus only, four at most.
6. **A Year view?** Calendar.app has it, GNOME Calendar dropped it. **Recommend later**, after Day, Week, Month and
   Agenda; the mini-month covers navigation meanwhile.
7. **Account colour as well as the account label?** **Recommend the text label only** (built, Vox Nubis's design),
   with a tint per account in Preferences, on by default with two or more accounts, one switch turning every tint off (D-0166).
8. **A split or screened inbox** (HEY's Screener, Superhuman's and Spark's split inbox)? It would sort mail by rules
   Proton does not know, a second truth. **Recommend no**; Proton's own filters and labels, made easy to create
   from a message ("Always Move Mail From Anna to…"), give the same.
9. **Natural-language entry: which languages?** **Recommend English and Danish first** (the maintainer's and the
   lab's), the parser in the core with tests, others as translations come; the form always works.
10. **Window keys Ctrl+Alt+1 to 3?** Free in GNOME's lists but unusual. **Recommend yes**, listed and also in Go To.
11. **Recent Mail on a contact card** costs one server search per card shown. **Recommend yes**, made only when the
    card stays shown for 500 ms, cached for the session.
12. **GNOME Shell's top bar calendar** shows events only from Evolution Data Server. **Recommend no** (a second
    store of decrypted events); the tray's next-event line and reminders cover it.
13. **First day of the week:** follow GNOME 50's setting or Proton's? **Recommend Proton's** when set (it follows the
    person across devices), GNOME's otherwise.

## Sources

- GNOME HIG: [Sidebars](https://developer.gnome.org/hig/patterns/nav/sidebars.html),
  [Menus](https://developer.gnome.org/hig/patterns/controls/menus.html),
  [Notifications](https://developer.gnome.org/hig/patterns/feedback/notifications.html),
  [Keyboard shortcuts reference](https://developer.gnome.org/hig/reference/keyboard.html),
  [Search](https://developer.gnome.org/hig/patterns/nav/search.html),
  [Utility panes](https://developer.gnome.org/hig/patterns/containers/utility-panes.html),
  [Selection mode](https://developer.gnome.org/hig/patterns/controls/selection-mode.html),
  [Toasts](https://developer.gnome.org/hig/patterns/feedback/toasts.html),
  [Banners](https://developer.gnome.org/hig/patterns/feedback/banners.html),
  [Header bars](https://developer.gnome.org/hig/patterns/containers/header-bars.html).
- libadwaita: [Adaptive layouts](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/adaptive-layouts.html),
  [AdwSidebar](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/class.Sidebar.html) (1.9), the 1.8
  release (AdwShortcutsDialog, `.document`), the 0.9.2 Rust bindings' API read locally.
- Portals: [Background](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Background.html)
  (SetStatus, 96 characters),
  [Notification](https://flatpak.github.io/xdg-desktop-portal/docs/doc-org.freedesktop.portal.Notification.html)
  (version 2: priority, categories, display hints).
- GNOME apps, read from source on 2026-12-26: GNOME Calendar (`src/gui/gcal-window.blp`: overlay split view,
  breakpoints 1000sp and 700sp, bottom bar, F9; `shortcuts-dialog.blp`; the event editor as `AdwDialog`),
  GNOME Contacts (`contacts-main-window.blp`: split view at 560sp, selection mode, menus;
  `contacts-shortcuts-dialog.blp`), Geary (`ui/gtk/help-overlay.ui`: its mail keys; Alt+1 to 9, Ctrl+I, Ctrl+D).
  GNOME Calendar 49 and 50 release notes; [GNOME 50](https://release.gnome.org/50/) (first day of the week).
- Apple: [Calendar for Mac keyboard shortcuts](https://support.apple.com/guide/calendar/keyboard-shortcuts-ical002/mac);
  Apple Mail and Contacts for Mac (their user guides).
- Modern apps: [Cardhop](https://flexibits.com/cardhop), Fantastical (flexibits.com/fantastical),
  [Notion Calendar shortcuts](https://www.notion.com/help/notion-calendar-keyboard-shortcuts), Amie (amie.so),
  Mimestream (mimestream.com), Spark (sparkmailapp.com), Superhuman (superhuman.com), HEY (hey.com), Thunderbird
  and Evolution for what to leave out (a toolbar per feature, preferences for everything).
- The family: Vox Nubis's DESIGN.md, `docs/palette.md`, `docs/design-review-2026-12.md`; Verso's DESIGN.md.
