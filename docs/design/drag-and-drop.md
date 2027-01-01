# Drag and drop

Every drag in Cera, on GNOME (gtk4-rs, libadwaita 1.8, also on KDE Plasma and as a Flatpak) and the Mac (SwiftUI,
AppKit where needed, macOS 26 and 27): within each window, between the three, in from other apps and out to them.
Adopted 2026-12-26 into DESIGN.md ("Moving between the windows", point 7), with each recommendation below taken. The
maintainer's rules hold: Apple's apps and the Mac's conventions on the Mac, GNOME's on GNOME, the Mac's side when
unsure; every drag on both; every drag has a menu item or key; only Proton's features for content.

Keys are `docs/shortcuts.md`'s; a key marked *new* is proposed here and is unverified until the lab VMs check it.
Facts and their sources are in section 12; anything not read there is marked unverified.

## 1. Rules every drag follows

1. **Move within a container, copy between containers, always copy between apps** (Apple HIG, "Drag and drop").
   Proton's model decides what a move can be: a message lives in one folder but may carry many labels; a card may be
   in many groups; nothing moves between two Proton accounts, so across accounts a drop either copies or is refused.
2. **Modifiers, read at the drop:**

   | Meaning | Mac | GNOME (Mutter) | KDE Plasma (KWin) |
   |---|---|---|---|
   | Copy | ⌥ | Ctrl | Ctrl |
   | Move (forces it where the default is copy) | ⌘ | Shift | Shift |
   | Ask (a menu of what this target can do) | none | Alt, or the middle button | none |

   Inside Cera's own grids (Calendar), where the drag is Cera's gesture rather than a system drag, Cera reads the
   same keys: ⌥ on the Mac, Ctrl on GNOME. Where a target has two meanings and Ask is not available (the Mac,
   Plasma), the default happens and the other meaning is in the target's context menu and Go To.
3. **Several items:** dragging a selected row drags the whole selection; dragging an unselected row drags that row
   alone and leaves the selection as it was (Finder, Mail, Files). The drag image carries the count: on the Mac the
   system's stack (`dragPreviewsFormation(.stack)`) with its count badge; on GNOME a `GtkDragIcon` showing the first
   item as a small card ("Budget for 2027", "Anna Berg") with a count badge for more ("3").
4. **Feedback while over a target:** a highlight only while the drag is over a target that accepts it (HIG): on
   GNOME libadwaita's `:drop(active)` inset accent outline, on the Mac the sidebar's and list's own drop highlight.
   An insertion line for reordering. Spring-loading: a closed folder, a collapsed account, the sidebar toggle,
   Calendar's Day, Week, Month and Year control, its ‹ › buttons and a mini-month day open after a hover (GNOME 1
   second, as DESIGN.md sets; the Mac the system's spring-loading delay, and a force click). Lists and the grid
   scroll when the drag nears their edge.
5. **Refused, in words:** no highlight, and the reason shown while hovering, never a dialog. On GNOME the drag
   icon's second line turns to the reason ("Proton can't move mail between accounts"), since GTK's cursor stays
   the default on X11 and the compositor draws it on Wayland. On the Mac the not-allowed badge on the pointer and
   the reason in the window's passing line (the Mail sidebar's foot; the foot of Calendar's and Contacts'
   sidebars). A refused drop slides back to its source (HIG).
6. **Undo:** each drop that changes Proton is one action, undone with ⌘Z or Ctrl+Z, and on GNOME also by the
   toast's Undo ("Moved 3 messages to Receipts", Undo). What mailed someone cannot be unmailed: undoing a moved
   event with invitees moves it back and asks again before sending the second update.
7. **Nothing mails anyone on a drop.** A drop that would send an invitation or update opens its confirmation
   first, as DESIGN.md's "Invitees told first" says, with Cancel putting everything back.
8. **Internal drags carry references, never content:** a private type (`application/x-cera-items` on GNOME, a
   UTType `dev.hviid.cera.items` on the Mac) holding the account and Proton's IDs. Moving 200 messages decrypts
   nothing. Formats for other apps (`.eml`, `.ics`, a file) are written only when the receiving app asks for them.
9. **Offline,** as DESIGN.md's States: a drop that Proton's queue can hold applies and shows its clock; one that
   needs Proton (sending, invitees, other occurrences, an import) is refused with the reason.
10. **The content-risk test** (ARCHITECTURE.md, "What Cera may keep itself"): every drop is Proton's own action, or
    carries content between two stores that each keep it (import, export, copying to another account). No drop
    leaves content kept only by Cera, and a long import shows as waiting work.
11. **The web view takes no drops.** WebKitGTK and `WKWebView` would load a dropped file or URL; Cera turns their
    own drop handling off. Text selected in a message still drags out as text.

## 2. Mail within itself

| Drag | Does | Modifiers | Refused when, and why | Key or menu |
|---|---|---|---|---|
| Messages onto a folder (own account) | Moves | ⌥, Ctrl: refused ("Proton keeps a message in one folder; use a label") | Mixed accounts in the selection; Drafts, Sent, Scheduled, All Mail as targets | Move to… ⇧⌘M, Ctrl+Shift+M; Move to Pinned ⌃⌘1 to 9 |
| Messages onto Inbox, Archive, Spam, Trash | Moves there (Archive, Move to Spam, Move to Trash) | none | As above | Archive ⌃⌘A, Ctrl+E; Spam ⇧⌘J, Ctrl+J; Trash ⌫, Delete |
| Messages onto a label | Adds the label, keeps the others (Mimestream's rule) | ⌘, Shift while a label is shown: moves the label (removes the shown one) | Already labelled: no highlight | Label As… ⌃⌘L, Ctrl+B |
| Messages onto Starred | Stars them (Proton's Starred is a label) | none | | Star ⇧⌘L, Ctrl+D |
| Messages onto Snoozed | Refused: a snooze needs a time | | Always, "Use Snooze… (⌃⌘H, Ctrl+H)" | Snooze… |
| Messages onto another account's folder or label | Refused now; a copy (import) once the SDK has Proton's import (question 1) | ⌘, Shift: refused (never a move) | "Proton can't move mail between accounts" | Copy to Account ▸ *new*, when import exists |
| A folder, label or an account's own place into Pinned | Pins it at the insertion line (Pinned shows for the drag, as the target, while none is pinned) | none | A merged place (always shown); already pinned: the line moves it | Pin (context menu, Go To) |
| A pinned row within Pinned | Reorders | none | | Move Up, Move Down (context menu) |
| A pinned row dragged out of the sidebar | Nothing: it slides back | | | Unpin |
| A folder onto a folder | Nests it there, at Proton | none | Another account; onto itself or its child; deeper than Proton allows (unverified depth) | Move Folder to… *new* (the picker) |
| A folder or label between rows | Reorders at Proton ("Saved in your Proton account") | none | Into the other kind's section | Move Up, Move Down |
| A row onto Trash (folder, label) | Refused: deleting asks | | Always, "Use Delete…" | Delete… |

- **Conversations against messages.** In conversation mode a list row drags the conversation, and Proton moves or
  labels all its messages as the web app does (which messages Proton leaves in Sent and Drafts: unverified). A
  message's head in the conversation pane drags that message alone. The drag image says which: "1 Conversation (4
  Messages)" or "Re: Budget".
- **Merged places.** Dropping on a merged row ("Inbox", "Trash") sends each message to its own account's place. A
  per-account row ("Inbox ▸ Work") or any folder and label is one account's: a selection with another account's
  messages is refused whole, naming how many ("2 of 5 messages are in Personal"), never moved in part.
- **Drafts** drag only onto Trash; a draft is not a message yet, so it does not drag out or onto other places.
- **The list is a target only for files** (section 7): rows do not reorder, as Proton sorts them.
- **On the Mac,** the system sidebar's outline, with AppKit's `NSOutlineView` where SwiftUI's sidebar cannot nest
  drops or spring-load a disclosure (unverified in SwiftUI on 26 and 27). Mail's own rules: ⌥ copies in Mail
  (Apple's Mail guide), which Proton's one-folder model cannot do, hence the refusal with its reason.
- **On GNOME (built 2026-12-28),** the sidebar's `GtkListView` rows each carry a `GtkDropTargetAsync` for the
  private type, answering MOVE on folders and the system places and COPY on labels and Starred; a
  `GtkDropControllerMotion` opens a closed row after 1 second. What a drop means, and every refusal's words, are the
  core's (`cera_core::drag::answer` for rows, `cera_core::drag::reorder` for a folder or label); the window draws
  them. The private type's bytes name nothing: what is dragged is held in the app while the drag lasts. A list row
  drags with any button but the secondary (its menu); one begun with the middle button asks, as Alt does, read from
  the drag itself rather than the compositor's chosen action (on the VM, GNOME 50, a drag offering only Ask reached
  no target). A drop
  is one change with one Undo, in a toast and announced. A selection spanning accounts dropped on a per-account place
  is refused whole; a drag makes no folder (Move to… does, DESIGN.md, "A selection spanning accounts"). A folder
  between rows: the top or bottom quarter of a folder's row (half of a label's) puts it before or after, the middle
  nests it, an account's heading puts it at the top level, last; Proton's order is the web app's request
  (`PUT core/v4/labels/order`, the folders' parent with them), the SDK having none (ARCHITECTURE.md, "Using the
  SDK"). Pinned is built on GNOME (GF, reshaped with D-0071: a folder, label or account's own place dragged into it pins it at the line, a pinned row dragged within them reorders, local; a drag held over More opens it). Not yet: a message's head dragged onto a place, the drag image's "1
  Conversation (4 Messages)" (the card says the subject and the count of rows).

## 3. The composer

| Drag | Does | Modifiers | Refused when | Key or menu |
|---|---|---|---|---|
| Files onto the composer, anywhere but the text | Attached as cards | none | Over 25 MB in all or over 100 files (Proton's limits), folders: the reason names the size | Attach Files… ⇧⌘A; Ctrl+O, Ctrl+T |
| A picture into the text | Inline at the drop point | GNOME Alt: asks Inline or Attach; Mac: drop on the cards to attach | As above | Paste; Attach Files… |
| Contact, group or address text onto To, Cc, Bcc | A token at the drop point (a group as Proton's group token) | none | A contact with no address: "Anna has no email address" | Typing with completion; Contacts' New Message |
| A token between To, Cc and Bcc | Moves it; to another composer, copies it (another container) | ⌥, Ctrl: copies | Onto its own field: no drop | Token menu: Move to To, Cc, Bcc (built on GNOME, 2026-12-27) |
| A contact onto the text | Attaches the card's `.vcf` (Mail's) | none | | Contacts' Export…, then attach |
| An event onto the composer | Its details as text at the drop point (or at the end), its `.ics` attached (built on GNOME, 2026-12-28, into a composer window or an inline reply; the hover says "Add its details and attach the event") | none | | Email Event… *new*, in the event's menu |
| An event onto To, Cc or Bcc | Its invitees as tokens | none | No invitees | Email Attendees… |
| A message onto the composer | Attached as `.eml` (`message/rfc822`), several as several, a conversation each of its messages | none | A draft | Forward as Attachment (built on GNOME, 2026-12-27); the drop built on GNOME 2026-12-28, into an inline reply or a composer window (a dialog composer takes no drag from behind it) |
| An attachment card from a message | Attached (the file) | none | Over the limits | Forward |
| Text or a link into the text | Inserted at the drop point; rich text kept as far as the core's model holds | ⌥, Ctrl within the composer: copies rather than moves | Into a quoted, forwarded or signature block: lands after it | Paste, Paste and Match Style |
| Text dragged out of the composer | Text (plain and HTML) | | A quoted, forwarded or signature block drags out as a copy only, never moved | Copy ⌘C, Ctrl+C |
| An attachment card out of the composer | The file, to Finder, Files or another composer | | | Save… in the card's menu |

- **The limit is checked as the drag enters,** from the files' sizes, so the refusal shows before the drop;
  inline pictures count, being attachments at Proton. Proton's own guidance for larger files is Proton Drive, which
  Cera does not reach; the reason says "Proton sends at most 25 MB in one message".
- **A drop while a draft saves** joins the draft; the cards show upload progress, and the draft's state says
  "Saving…" until Proton has them, so a quit then says what is waiting (ARCHITECTURE.md).
- **Mixed drops** (files and text) attach the files and insert the text.

## 4. Between the windows

| Drag | Does | Refused when | Key or menu |
|---|---|---|---|
| A message onto the Calendar grid | An event made at once at the drop time, titled by the subject, the default length, the message's account's default calendar, with DESIGN.md's line naming the message; the popover opens on it; no one is invited | Read-only calendars only in that account | New Event from Message… (Go To) |
| A contact onto the grid | The new event's card at the drop time, with them invited, not yet made: its Add ("Add and Invite Anna") sends the invitation; Escape discards | No address | New Event With… (card, popover, Go To) |
| A contact onto the event pane's Add People | Invites them as Add People does: the change asks "Send Invitation to Anna?" before anyone is mailed, and for an event that repeats or has invitees it is held with the pane's other changes and sent as the pane leaves it (built on GNOME, 2026-12-30) | Not the organiser; an event that cannot be changed; already invited | Add People in the pane |
| A contact onto an existing event | Adds them as invitee, after "Send Invitation to Anna?" | Not the organiser; a read-only calendar | Edit Event ⌘E, Ctrl+E, Invitees |
| A contact or group onto New Message | A new message to them | | New Message on the card; Go To |
| An event onto a composer | Section 3 | | Email Event… *new* |
| An attendee or invitee chip onto Contacts | Add to Contacts…, filled in; if already a card, shows it | | Add to Contacts… (person popover) |
| An attendee onto a composer field | A token | | Email Attendees… |
| A message onto a contact's row or card | Adds the sender's address to that card, after "Add anna@work.com to Anna Berg?" (an edit of the card at Proton) | The address is on the card already; another account's card | Add to Existing Contact… *new*, in the person popover |
| A message onto Contacts' list (not a row) | Add to Contacts… for the sender | | Add Sender to Contacts (Go To) |
| A recipient token or sender name onto Contacts | As an attendee | | As above |

- **Where on the grid:** Day and Week take the time at the pointer, rounded to 15 minutes; the all-day row and a
  Month cell make an all-day event on that day. The drop's time and calendar show in the drag image's line
  ("Friday 14:00, Work") before release.
- **Why a message makes its event at once and a contact does not:** the first mails no one and is undone with ⌘Z,
  as Calendar.app's drag-to-create; the second would send an invitation, which waits for the person's word.
- **Raising the other window:** a drop needs the target visible. On the Mac a hover over the Dock icon shows the
  app's windows (the system's); on GNOME a hover over a window in the overview raises it after 750 ms (GNOME
  Shell's `DND_WINDOW_SWITCH_TIMEOUT`), and on Plasma a hover over the task raises it after 250 ms. Cera adds no
  spring-loading of its own between windows.

## 5. Calendar within itself

| Drag | Does | Modifiers | Refused when | Key or menu |
|---|---|---|---|---|
| Across empty time | A placeholder of that length on this computer, popover open; made at Proton only once something is changed (no change, no event; DESIGN.md, 2026-12-27) | none | A read-only calendar is the only one shown | New Event ⌘N, Ctrl+N; Return on an empty slot *new*, Shift+arrows to lengthen first *new* |
| An event, in Day or Week | Moves it, also across days | ⌥ (Mac), Ctrl (GNOME): copies | Not the organiser; read-only; offline with invitees or other occurrences | ⌃⌥ arrows; Alt+Shift+arrows (15 minutes, a day) |
| An event's top or bottom edge | Changes start or end | none | As above | The popover's Starts and Ends (Return, then Tab) |
| An event in Month | Moves it to that day, keeping its time | ⌥, Ctrl: copies | As above | ⌃⌥←→; Alt+Shift+Left, Right |
| A timed event onto the all-day row, and back | All-day, or timed at the drop time with its former length (or the default) | | | All Day in the popover |
| An event held at the grid's side edge, over ‹ ›, over Day/Week/Month/Year, or over a mini-month day | Springs: the next period, the view, or that day, so the drag goes on there (Calendar.app, Apple HIG) | | | Go to Date… ⇧⌘T, Ctrl+Shift+T |
| An event onto another calendar of the same account | Moves it to that calendar | ⌥, Ctrl: copies | Read-only target; with invitees (unverified that Proton allows) | Move to Calendar ▸ (context menu, Go To) |
| An invitation's own copy onto another calendar of the same account | Moves the person's copy there (the calendar is theirs to change); dropped anywhere else it does nothing, its time being the organiser's | Ctrl: copies | Read-only target; another account's calendar ("would make a second organiser") | The card's calendar line, Move to Calendar ▸ |
| An event onto another account's calendar | Copies it as a new event (Finder's rule across volumes) | ⌘, Shift: refused (never a move) | Invitees or an invitation: refused, "would make a second organiser" | Copy to Account ▸ *new* |
| Calendars within an account's section | Reorders them, a view kept on this computer (Calendar.app) | | Across accounts | Move Up, Move Down |
| Copy and paste | Copy ⌘C, Ctrl+C on an event, Paste at the focused slot (Calendar.app's) *new* | | | Duplicate ⌘D, Ctrl+D |

- **Repeating events:** after the drop, for a series with no one invited, Proton's choice in a popover at the
  dropped ghost: "Only This Event", "All Future Events", "All Events" (where Proton allows each); Escape puts the
  event back. A series with people moves whole. A copy of an occurrence is a single event.
- **Invitees:** nothing asks: the move shows at once and its update waits the account's Undo Send delay, the toast
  naming who is told, "Anna Berg is told in 10 s", with Undo, which sends nothing (DESIGN.md, "Telling people, with
  Undo"). Ctrl+Z after the wait moves it back and tells them again, waiting the same way.
- **An invitation from someone else** does not move in time: dragged across the grid it shows no ghost and lands
  nowhere, and its edges do not resize (the organiser's to change). Its own copy does drag onto another calendar of
  the person's account in the sidebar, which moves it as the card's calendar line does (built on GNOME, LB4,
  2026-12-31; the rule is `cera_core::drag::event_onto`'s `own_copy`, so the Mac's is the same). A press that does not
  move still opens its card. Subscribed, holiday and see-only shared calendars cannot be dragged.
- **Escape** during a drag cancels it, on both. The time being set shows beside the event as it moves ("14:15 to
  15:15"), and the accessible element says it.
- **On GNOME** the grid is custom drawing with a `GtkGestureDrag`, not a system drag, inside the window; a drag
  that leaves the window becomes a `GtkDragSource` drag carrying the event (to a composer, Files). **On the Mac** an
  `NSView` with `NSDraggingSource` once it leaves the grid, the same.
- **Built on GNOME (2026-12-27):** one `GtkGestureDrag` on the view's lasting holder, in the capture phase, which
  takes a press on an event that can be changed or on empty ground and leaves the rest (a day's number, "3 more", an
  event that cannot be changed, whose click opens its popover); a press that does not move is a click. Across empty
  time, an event moved (across days and times, onto the all-day row and back, in Month to another day), its bottom
  edge, Ctrl as it drops to copy, the ghost with its time, the hours scrolling near their edge, springing after a
  second at the grid's side, over ‹ › and over a mini-month day, Escape cancelling, a repeating event's question and
  the invitees' after the drop, and Undo. The times are the core's (`cera_calendar::editing`). Since 2026-12-28 also
  the top edge (on an event tall enough for two), a drop on a calendar's row in the sidebar (moved within its
  account, Ctrl copying; copied into another account; refused for a read-only calendar and, into another account,
  for an event with attendees or an invitation; the row lit, its tooltip saying what the drop does or why not), and a
  drag past the window's edge, which becomes a system drag (`gdk::Drag`) giving the event's `.ics` as a file and its
  words as text, written only when the drop asks (a `GdkContentProvider` of Cera's, the file in the runtime folder).
  Since 2026-12-28 (5B): Shift onto another account is refused, in the row's tooltip and the toast; the row's words
  are the core's (`cera_core::drag::event_onto`) and are announced when they change; Ctrl within the grid or onto a
  calendar of the same account copies; held over the view control a drag springs to the view under it, and a drag
  held over a day of the mini month, ‹ › or the grid's side springs again each second it stays; a drag let go off the
  grid (over ‹ ›, the view control, the toolbar) lands nowhere and the event stays; text from another app dropped on
  the grid makes an event through quick entry's parser (a time in the words) or a titled new event at the drop time;
  a moved, copied or resized event is announced. A card dragged from Contacts springs the Calendar window's ‹ ›, view
  control and mini month the same way. Copied into another account is a plain make there (the web app's create), undone with Undo.
  Not yet: the drag image's line naming the calendar.
- **Copy on GNOME is Ctrl, not Alt** as DESIGN.md has it: Files and the compositors copy with Ctrl, Mutter gives
  Alt to Ask, and Alt with a drag moves the window on several desktops (Xfce; Plasma before 6; GNOME when its
  window modifier is set to Alt).

## 6. Contacts within itself

| Drag | Does | Modifiers | Refused when | Key or menu |
|---|---|---|---|---|
| Cards onto a group (same account) | Join it, keeping their other groups | ⌘, Shift while a group is shown: moves them from it | Free plan: "Contact groups need a paid Proton plan"; another account's group | Add to Group… |
| Cards onto another account's heading or group | Copied as new cards there (Contacts.app copies between accounts) | ⌘, Shift: refused (never a move) | Free plan, onto a group: "Contact groups need a paid Proton plan" | Copy to Account ▸ *new* |
| A picture onto the card's photo | Sets the photo, cropped, kept at Proton | | Not a picture | Choose Photo… |
| An `.asc` onto the card or its Encryption section | Import Key…, showing the fingerprint and its addresses before pinning | | The key names none of the card's addresses: says so and offers to pin anyway | Import Key… |
| Cards onto a composer, New Message, the grid | Section 4 | | | New Message, New Event With… |
| A card's field value dragged out | Its text | | | Copy on the row |

- **Built on GNOME (2026-12-28):** each account's heading in the sidebar (when several are signed in) and each of
  its groups take cards: dropped on a group of the same account they join it (and announce it); onto another
  account's heading or group they are copied there, one request for up to ten cards as the web app's import asks,
  the cards read from the store so the source account is asked for nothing it already holds, and the group joined in
  one more request. Shift is refused with its reason on the drag's card; Undo deletes the copies by their Proton
  ids. The words are the core's (`cera_core::drag::cards_onto`). A row dragged gives a card with the first name and
  a count. `.vcf` files dropped on a heading or a group import there, the count asked first, a group's members added
  after; other files are refused while they hover, the reason in a toast kept up until they leave.
- A copy to another account is a new card that Proton keeps, undone by deleting it; duplicates are then found as
  DESIGN.md's Look for Duplicates finds them, within that account.
- Removing from a group is Delete in a group's list (Contacts.app's Remove from List); no drag removes.

## 7. In from outside

| Target | Accepts and does | Refuses |
|---|---|---|
| Mail: a folder row, or the list of a folder or Inbox | `.eml`, `.mbox`: imported there, the count shown first ("Import 214 messages to Receipts?"), paced, waiting work shown; once the SDK exposes Proton's import (question 1) | Everything else; in a merged place it asks the account |
| Mail: New Message button | Files: a new message with them; contacts; text: the body | |
| Mail: the conversation pane | An open inline reply takes what the composer takes | Elsewhere in the pane, all |
| Composer | Files, pictures, text, links, `.eml`, `.ics`, `.vcf`, `.asc` (all attached as files, the composer being for sending), contacts | Folders; over the limits |
| Calendar: the grid | `.ics`: Import, asking the calendar (the drop point is ignored: events keep their times); text: a new event at the drop time titled by the text, through quick entry's parser ("Lunch with Anna" plus the drop's time) | Other files: Proton's events carry no attachments |
| Calendar: a calendar row | `.ics`: imported into that calendar, the count first | Read-only calendars |
| Contacts: the list or All Contacts | `.vcf`: Import, asking the account with several; text: New Contact with the pasted-text field filled | Other files |
| Contacts: a group | `.vcf`: imported into that account and added to the group | Free plan |
| Contacts: a card | A picture (photo), an `.asc` (key) | |
| Search fields, Go To, any text field | Text, as the toolkit's field does | Files |
| The Dock icon (Mac); the task or launcher (Plasma) | Section 9 | |

- **From a browser:** a dragged link is its URL as text (a link in the composer's text, an address in To when it
  is `mailto:`); a dragged picture offers image data and its URL, and the picture wins, as Vox Nubis takes it.
- **From Photos (Mac):** a file promise; the composer receives it into Cera's container
  (`NSFilePromiseReceiver`), attaches it, and deletes the local copy once Proton has the draft's attachment.
- **Imports are carrying, not keeping:** content goes into Proton, which keeps it; nothing waits in Cera beyond the
  queue that shows it. An import is not undone with ⌘Z; the count shown first is its guard.

## 8. Out to outside

| Drag | Gives | Formats offered, richest first |
|---|---|---|
| A message (head or row) | One `.eml` per message, named by subject; a conversation gives each of its messages | File (Mac: file promise; GNOME: file list, through the portal in a Flatpak); plain text "Budget for 2027 (Anna Berg, 26 December 2026)" (on GNOME the file list only, built for the head and the row) |
| An attachment card, an inline picture | The file | File; for a picture also image data |
| An event | Its `.ics`, a repeating one with the whole series and its exceptions | File; plain text "Design review, Friday 2 January 14:00 to 15:00, Room 4" |
| Cards, a group | One `.vcf` holding all (Contacts.app's) | File; plain text "Anna Berg <anna@example.com>" per card |
| A token, sender, attendee | Plain text "Name <address>" | Text |
| Text selected in a message or card | Text | Plain and HTML, the web view's own |
| Folders, labels, calendars, groups as places | Nothing: they drag only within Cera | |

**Security: plainly allowed, with three limits.** Dragging out is an explicit act with a destination the person
chose, the same as Save…, Save as File… and Export…, which DESIGN.md already offers and Proton's web app offers
too (attachments and `.eml` download without a warning). The content stays in Proton either way, so the
content-risk test is untouched. A warning on every drag would be noise and train people to click through. The
limits:
1. **No plaintext for nothing:** a file is written only when the receiving app asks for it (section 1, rule 8), so
   a drag within Cera, or one cancelled, writes nothing.
2. **Where it is staged:** on the Mac a file promise is written straight to the destination, never staged. On
   GNOME the receiving app needs a real file, so it is written to `$XDG_RUNTIME_DIR/dev.hviid.Cera/drag/` (memory,
   mode 0700, inside the Flatpak's own runtime folder there), removed at quit and at the next start; never the disk
   cache.
3. **Expiring messages** (Proton's expiration, set by the sender or the person) do not drag out: the drag image
   says "Expires on 2 January; use Save as File…", and Save as File… asks first: "A saved copy will not expire."
   (question 3).

A line in Help says that an `.eml` holds the message as sent, so another mail app opening it may load the remote
content Proton blocked.

## 9. The Dock, the launcher, the tray and the menu bar item

| Target | Does | Notes |
|---|---|---|
| Mac Dock icon | Files: a new message with them attached; if every file is `.ics`, Calendar's import; every file `.vcf`, Contacts' import; every file `.eml` or `.mbox`, Mail's import (once it exists, else attached) | Mail's own behaviour for files; the Info.plist declares the types so the Dock highlights (`public.item` as a viewer, for attaching anything) |
| Plasma task manager | The same: Plasma starts the app with the files as URLs (`requestOpenUrls`), which GTK delivers to the running instance's `open` | Verified in Plasma's source; checked on the Plasma VM before release |
| GNOME's dash | Nothing: the Shell's app icons take only app drags | Not Cera's to change; the window and its New Message button serve |
| Dash to Dock and other docks | As Plasma where they pass the files to the app (unverified) | |
| The tray (StatusNotifierItem) | Not a target: the protocol has no drop | |
| The Mac menu bar item | Not a target: `MenuBarExtra` has none, and Apple's menu extras take none | |

**Not chosen: a contact onto the Dock icon starting a message to them** (DESIGN.md, point 7). The Dock hands an app
files, not Cera's drag, so the card would arrive as a `.vcf` and could not be told from one to import. New Message
in the Mail window, the card's New Message and Go To do it.

## 10. Accessibility

- **Every drag has its command** (the "Key or menu" columns), each also in Go To and, for rows, cards and events,
  as an accessible action on the element (GTK's accessible actions, AppKit's `accessibilityCustomActions`), so
  Orca and VoiceOver users never need a drag. Orca has no drag-and-drop command; VoiceOver does (VO-Comma marks,
  VO-Period drops), which reaches Cera's AppKit and SwiftUI drag sources where they are standard views
  (unverified for the custom grid).
- **A drop is announced** in the words of its toast or passing line ("Moved 3 messages to Receipts"; "Event moved
  to Friday 14:00"), through `gtk_accessible_announce` (GTK 4.14) and the Mac's announcement notification. A
  refusal is announced with its reason. Built on GNOME for Mail, Calendar (a moved, copied or resized event, a drop
  on a calendar, a file refused) and Contacts (cards joined or copied, a file refused); not yet tried with Orca.
- **Nothing by colour alone:** a highlight is an outline, an insertion line has width, and the reason is words.
- **Keyboard moves in the grid** announce the new time as each key moves the event.

## 11. Platform notes

**GNOME.** `GtkDragSource` with a `GdkContentProvider` union: the private type, then a lazily written
`GdkFileList` and `text/uri-list`, then text. The file is written by a provider whose `write_mime_type_async`
waits until the decrypted file exists, which is GTK's nearest thing to a file promise; the receiver waits (how long
Files and Dolphin wait: unverified). `GtkDropTarget` for sync values, `GtkDropTargetAsync` where a drop needs to
read files (imports, attachments), `GtkDropControllerMotion` for spring-loading. The actions offered: MOVE and COPY
within Cera, COPY to other apps (Vox Nubis's `DragAction::COPY` for files out), ASK honoured where section 1 says.

**KDE Plasma.** KWin picks Copy with Ctrl and Move with Shift and has no Ask modifier; Dolphin asks Move, Copy or
Link itself on a drop, offering only what Cera allows (Copy). Breeze draws the cursors.

**Flatpak.** No extra permission (Calendar's and Contacts' drops, the spring and the copies change none: they use the
same drag and the same portals as Mail's). In: Files and other portal-aware apps offer `application/vnd.portal.filetransfer`,
which GTK reads into document-portal paths valid for the session; Cera reads them at once (uploads, parses) and
keeps no path. Out: GTK registers the staged file with the FileTransfer portal when the receiver asks, so the file
must exist then (hence the waiting provider). The exported desktop file forwards files dropped on a launcher
through the document portal (`flatpak run --file-forwarding`).

**The Mac.** `Transferable` with `ProxyRepresentation` and `DataRepresentation` for the private type and text;
`FileRepresentation` where SwiftUI's own drags suffice; AppKit's `NSFilePromiseProvider` for messages, attachments,
events and cards dragged to Finder, Mail-style, so nothing is staged (Vox Nubis's direction). `DragConfiguration`
(macOS 26) declares move within the app and copy outside it; `dropDestination(for:isEnabled:action:)` and
`dropConfiguration` choose the operation per target; `springLoadingBehavior` on buttons and the view control; the
sandbox grants access to dropped files and received promises.

As built (10G2): the private type is `dev.hviid.cera.items`, exported in each app's `Info.plist`, carrying the core's
`Carried` strings (kind, account, key) and nothing the store can give (ARCHITECTURE.md, "The wire", Drag and drop).
Mail's list and Calendar's grid are AppKit views and give `NSFilePromiseProvider`s, written only when the other app
asks; Contacts' SwiftUI list gives an `NSItemProvider` (`onDrag`) whose `.vcf` is written, when asked, into the app's
own temporary folder, since a SwiftUI list row cannot hand a file promise, emptied at the next drag and at quit. The
refusal reason is the passing line at the window's foot, in the core's words, announced to VoiceOver; the Mac's Mail
window has no New Message button, so that drop waits for one.

As built (MM, checked on test VM 2 on 2027-01-01): Mail's rows dropped on a sidebar row, an event on a calendar's row,
a contact on the inspector's Add People and the files hovering over Calendar and Contacts all read the core's words
while they hover and ask it again at the drop (ARCHITECTURE.md, "The rest of the drags"); the key is read from the
event when the drop lands, ⌥ copy and ⌘ move, and sent as `DragModifier`. Three traps of AppKit and SwiftUI, each
guarded where it is met: a drag SwiftUI gets from AppKit (the Mail list's rows, a file promise) reaches `onDrop` as a
provider with no types, so `CeraDrag.carried(in:)` reads the drag's own pasteboard then; Finder takes the first type an
item offers that it can write, so the file is registered first, with a type that conforms to data (an `.eml` alone is
not data to it), and Cera's own item last; the scroll view's `visibleRect` starts under the sidebar (about -220), so the
grid decides an event has left it toward the sidebar from its `bounds`. The event card's popover is a transient
`NSPopover` that closes when another app activates, so a contact cannot be dropped on its Add People from Cera
Contacts; the inspector's is the target. Not built on the Mac: spring-loading of the sidebar's disclosures (SwiftUI's
outline exposes no expansion state), the month view's event bars as system drags to the calendar rows, `.ics` files on
the calendar rows, cards on Contacts' groups and accounts, an inline picture dragged out, and New Message as a target.
A recipient token dragged between the composer's fields runs (W21P6, seen on test VM 2, 2027-01-01): SwiftUI's `onDrag`
item provider trips an assertion in `NSFilePromiseReceiver` (line 300) when the drop is in the same process, whatever
the provider holds, so the token is dragged by AppKit itself: `DragSourceView` (`mac/Shared/Drag/DragSource.swift`,
`.dragSource`) is an `NSDraggingSource` overlay that takes no clicks (`hitTest` is nil, so the token's menu and Delete
work), starts `beginDraggingSession` after 4 points of travel with an `NSPasteboardItem` carrying Cera's own item, draws
a capsule of the token's text, and offers move inside Cera and copy outside. A list row's files are promised by a drag of the list's own (W21P5, seen on test VM 2, 2027-01-02): AppKit takes one
writer a row, calls no public method that could add more (an override of `beginDraggingSession` on the table was
never called), and a promise written onto the pasteboard after the drag began is one Finder never asks for. So
`ListTable.mouseDown` takes a plain press on a message row (no modifier, one click): it chooses the row as the table
does, and after 4 points of travel begins the session itself with `CeraDrag.out` and `CeraDrag.writers` for each row
dragged (the chosen rows, when the row is one of several), the row's picture on its first file and a further item with
no picture at the same place for each other file, so a conversation of three messages gives three `.eml` in Finder,
named by the core (a repeated name gets Finder's " 2"). A press without the travel is the click it was; a press with a
modifier is the table's own drag, the row's first file alone (`pasteboardWriterForRow`).

## 12. Facts checked, 2026-12-26

- **GTK 4:** `GdkDragAction` is COPY, MOVE, LINK, ASK (and NONE since 4.20); `GtkDropTarget` takes GType values
  synchronously, `GtkDropTargetAsync` gives full control, `GtkDropControllerMotion` tracks a drag for UI only, and
  an active target gets `GTK_STATE_FLAG_DROP_ACTIVE` (docs.gtk.org). GTK's drag cursors map COPY, MOVE, LINK, ASK to
  `copy`, `dnd-move`, `alias`, `dnd-ask` and no action to `default` (`gdk/gdkdrag.c`). `gtk_accessible_announce`
  since 4.14 (`gtk/gtkaccessible.c`). libadwaita styles `:drop(active)` with an inset accent outline
  (`_common.scss`).
- **Mutter:** Shift is Move, Ctrl is Copy, Alt or the middle button is Ask (`meta-wayland-data-device.c`).
  **KWin:** Ctrl is Copy, Shift is Move, no Ask (`src/wayland/datadevice.cpp`).
- **FileTransfer portal:** `application/vnd.portal.filetransfer`, `StartTransfer`, `AddFiles`, `RetrieveFiles`;
  the receiver gets document-portal paths that do not last across sessions (portal docs); GTK serializes only files
  with a path (`gdk/filetransferportal.c`).
- **GNOME Shell:** dash icons accept app drags only (`appDisplay.js`, `dash.js`); a drag hovering a window in the
  overview activates it after 750 ms (`overview.js`). **Plasma's task manager:** dropped URLs open with the task's
  app; a hovered task is raised after 250 ms (`applets/taskmanager`). **StatusNotifierItem** has only ContextMenu,
  Activate, SecondaryActivate, Scroll (freedesktop spec).
- **Apple:** HIG "Drag and drop": move within a container, copy between, always copy between apps; Option checked
  at the drop; spring-loading, with Calendar's view control as Apple's example; Calendar drags an event to Finder
  as `.ics`; undo; a not-allowed image. `DragConfiguration` (macOS 26): ⌥ proposes copy, ⌘ move, ⌥⌘ alias.
  `DropSession`, `dropDestination(for:isEnabled:action:)`, `dragPreviewsFormation` (macOS 26),
  `springLoadingBehavior` (macOS 14), `FileRepresentation` (macOS 13), `NSFilePromiseProvider` (macOS 10.12)
  (Apple's documentation). Mail: ⌥-drag copies messages and mailboxes (Apple's Mail guide, "Move or copy emails").
  VoiceOver: VO-Comma marks, VO-Period drops (Apple's VoiceOver guide, macOS 27).
- **Proton:** 25 MB of attachments out, 50 MB in, 100 files (Proton's support page).
- **Unverified:** Mail's other drag habits (across accounts, a message into a composer), Calendar.app's sidebar as
  a drop target, Contacts.app copying between accounts, all from memory and to be read on the macOS 27 VM; Proton's
  folder depth, its conversation move in Sent and Drafts, moving an event with invitees between calendars, and an
  SDK import; SwiftUI's sidebar nesting drops; the Dock resolving file promises; how long Files and Dolphin wait
  for a lazy file; Dash to Dock's file drops; VoiceOver with the custom grid.

Sources: docs.gtk.org (`flags.DragAction`, `class.DropTarget`); gitlab.gnome.org GTK, Mutter, GNOME Shell and
libadwaita sources; invent.kde.org KWin and plasma-desktop; flatpak.github.io/xdg-desktop-portal (FileTransfer);
developer.apple.com (HIG Drag and drop; SwiftUI and AppKit pages named above); support.apple.com (Mail mlhlp1000,
VoiceOver vo14056); proton.me/support/attaching-multiple-documents-to-a-message; wiki.freedesktop.org
(StatusNotifierItem); Vox Nubis's DESIGN.md "Drag and drop" and `docs/mac-design.md`.

## Parity rows to add

| Feature | GNOME | Mac | Why they differ |
|---|---|---|---|
| Copy and move modifiers on drops | Partly | Designed | on purpose: Ctrl copies, Shift moves (Files, Mutter, KWin); ⌥ copies, ⌘ moves (Apple) |
| A drop's other meaning asked in a menu | Built | N/A | on purpose: Mutter's Alt or middle-button Ask; the Mac has none, so the context menu and Go To serve |
| Refusal reason shown while dragging | Partly | Designed | on purpose: in GNOME's drag icon (GTK draws no refusal cursor); the not-allowed badge and the passing line on the Mac |
| Spring-loading of folders, the sidebar, Calendar's views and periods | Partly | Designed | on purpose: a fixed 1 second on GNOME (no system setting); the system's delay and force click on the Mac |
| Drag images with a count | Partly | Designed | on purpose: a `GtkDragIcon` card; the system's stack and badge |
| Message onto another account: refused, a copy once import exists | Built | Designed | |
| Cards and events onto another account: copied, never moved | Built | Designed | not yet: the Mac (M3). Built on GNOME 2026-12-28: events onto a calendar in the sidebar, cards onto an account's heading or group |
| Folders nested and reordered by drag, Pinned by drag | Partly | Designed | Pinned by drag built on GNOME (GF) and the Mac (MB2) |
| Recipient tokens dragged between fields | Built | Designed | not yet: the Mac (M3); built on GNOME with the token menu's Move to (2026-12-27) |
| Message into a composer attached as `.eml`; event as details and `.ics` | Built | Designed | not yet: the Mac (M3) |
| Calendar spring-loading over the views, ‹ ›, mini month, edges | Built | Designed | not yet: the Mac (M3) |
| Calendar copy-drag | Built | Designed | on purpose: Ctrl on GNOME (Alt is Mutter's Ask and a window move on some desktops); ⌥ on the Mac. Not yet: the Mac (M3) |
| `.eml` and `.mbox` import by drop | Not built | Not built | depends on a check: an SDK import |
| Drag out written only when asked; staging | Built | Designed | on purpose: a waiting content provider and a file in the runtime folder on GNOME; a file promise on the Mac. Built on GNOME for an attachment card and a message's head |
| Expiring messages kept from drag out | Built (unchecked) | Designed | on GNOME for a card and a head; the toast says to use Save… |
| Files dropped on the app's icon | Designed (Plasma, docks that pass files) | Designed | on purpose: GNOME's dash takes no file drops; the Dock does |
| Tray and menu bar item as drop targets | N/A | N/A | neither protocol has drops |
| Drops announced to screen readers | Partly | Designed | on purpose: `gtk_accessible_announce`; the Mac's announcement notification |

The existing rows "Drop a message on a folder to move, on a label to add it", "Drag to make, move, resize, copy",
"Drag a contact to a composer, the grid or New Message" and "vCard import and export, drag out" keep their places;
the third loses "the dock icon".

## Changes proposed to DESIGN.md

1. **Point 7 replaced by:** "**Drag and drop,** each with a menu item or key (`docs/design/drag-and-drop.md` has
   every drag): messages onto folders move, onto labels add, onto another account are refused until Proton's
   import, never moved; a message onto the grid makes an event at that time, titled by the subject; a contact onto
   the grid opens a new event with them invited, sent only on Add; a contact onto a composer's field or New Message
   addresses it; an event onto a composer inserts its details and attaches its `.ics`; a message onto a composer is
   attached as `.eml`; an attendee or sender onto Contacts adds them; cards and events onto another account are
   copied; files onto the Dock icon (or Plasma's task) start a message; a message out is an `.eml`, an attachment
   its file, an event an `.ics`, cards a `.vcf`; `.ics`, `.vcf`, `.asc` (and `.eml` once Proton's import is
   there) are imported in their own window. Copy is ⌥ or Ctrl, move ⌘ or Shift; what a drop cannot do is said in
   words while dragging."
2. **"Making and changing events":** "with ⌥ or Alt to copy" becomes "with ⌥ (Mac) or Ctrl (GNOME) to copy"; add
   Return on an empty slot, Copy and Paste, spring-loading, and the alert that joins the repeat and invitee
   questions.
3. **"The sidebar" (Mail), Drops:** add Starred, Archive, Spam, Trash, refusals with their reasons, folders nested
   and reordered at Proton, Favorites reordered by drag; "a closed folder opens after a second's hover" gains "(the
   system's delay on the Mac)".
4. **"The composer", Attachments:** state Proton's 25 MB and 100 files, the check as the drag enters, tokens dragged
   between fields, messages attached as `.eml`.
5. **"Calendar", Making and changing events:** "Calendar (moving between accounts is not offered, as Proton
   cannot)" gains "a copy is, for events without invitees".
6. **"Contacts", Sidebar:** add copying to another account by drag.
7. **"The tray and the menu bar item":** add "Neither is a drop target."
8. **"Facts this design rests on":** add the Mutter and KWin modifiers, the FileTransfer portal, and HIG's move or
   copy rule.
9. `docs/shortcuts.md` gains the *new* items: Save as File… ⇧⌘S, Ctrl+Shift+S (both HIGs' Save As); Return and
   Shift+arrows on an empty slot; Copy and Paste of events; and menu items without keys (Copy to Account ▸, Move
   Folder to…, Email Event…, Add to Existing Contact…, Move to To, Cc, Bcc).

## Questions, decided 2026-12-26 as recommended (the maintainer may still change 1 to 3)

1. **Mail across accounts:** refuse now, and once the SDK exposes Proton's import offer the drop as a copy (Finder's
   rule across volumes), never a move? **Recommend yes:** a copy keeps both in Proton; a move would be an import
   plus a delete that Cera alone joins, the kind of feature that loses mail.
2. **Cards and events across accounts copied by a plain drop** (Contacts.app, Finder), events only without invitees?
   **Recommend yes,** with ⌘ or Shift refused so a move is never implied.
3. **Expiring messages:** keep them from dragging out and have Save as File… ask? **Recommend yes:** the sender
   chose an end; a drag would quietly outlive it.
4. **Copy-drag of events on GNOME:** Ctrl instead of DESIGN.md's Alt? **Recommend Ctrl** (Files, both compositors;
   Alt is Ask in Mutter and a window move on some desktops).
5. **A contact onto the Dock icon:** drop it from point 7? **Recommend dropping it:** the Dock passes files, so it
   cannot be told from a `.vcf` to import; New Message and Go To serve.
6. **Message onto the grid made at once, contact onto the grid only on Add?** **Recommend as written:** one mails
   nobody and undoes, the other sends an invitation.
7. **Text dropped on the grid or Contacts' list through quick entry's and pasted-text's parsers?** **Recommend
   yes:** the parsers exist, and the result shows before saving.
8. **GNOME staging in the runtime folder (memory) rather than the cache:** **Recommend the runtime folder:**
   decrypted files never reach the disk unless the receiving app writes them; Proton's 50 MB limit keeps it small.
