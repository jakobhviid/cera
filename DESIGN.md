# DESIGN.md

How Cera looks and behaves: one design, drawn natively on GNOME and the Mac. It joins the two platform notes,
`docs/design/gnome.md` (gtk4-rs, libadwaita 1.8, GNOME 50) and `docs/design/mac.md` (SwiftUI and AppKit, macOS 26
and 27), which hold each platform's widgets, sizes and sources; this file holds what the person meets, the same on
both, and says in "On GNOME" and "On the Mac" where the platforms do it their own way, and "On KDE Plasma" where
the GTK app behaves differently there. Each such difference has its
row and reason in `docs/parity.md`. The platforms' own guidelines (GNOME's HIG, Apple's HIG) govern everything this
file does not. Reconciled 2026-12-26.

**The maintainer's direction:** every feature on both platforms, a difference being only the platform's own way of
doing the same thing. **On the Mac** (the maintainer, 2027-01-01, D-0047): the general look and feel of Apple's Mail,
Calendar and Contacts, improved where clear newer design guidelines apply, so each app feels like Mail.app,
Calendar.app or Contacts.app expanded; not every niche feature of Apple's apps, and Cera's and Proton's features that
Apple lacks kept in the same modern style (the menu bar icon, Proton Meet). The guidelines are Apple's newest, for
the latest macOS, looked up before each design decision ("most models are trained on a version that is a version
older"), and the placement of buttons and controls starts from Apple's apps. On GNOME, native to GNOME, its windows and tray included; where GNOME
has no reference, the Mac's way; **when unsure, the Mac's side.** Moving between Mail, Calendar and Contacts is
first-class on both.

**KDE Plasma** runs the GNOME app as it is, as Vox Nubis does, with no Plasma interface of its own; only the
integration changes there (tray icons, icons Breeze lacks, notifications, KRunner, the clock format).

**Checked facts** are at the end; **unverified** claims are checked on the lab VMs first (PRINCIPLES.md, 8).

## Principles

1. **Native first** (PRINCIPLES.md, 7). Each edition looks like its platform's own apps: header bars, split views,
   boxed lists and toasts on GNOME; the menu bar, toolbars, inspectors, sheets and Liquid Glass from system
   components on the Mac. The identity is the app icon, never Proton's purple or restyled controls. Proton's colours
   appear only as data: a label's or a calendar's colour, each checked for WCAG AA contrast in light and dark.
2. **One app's concepts, two platforms' idioms.** The same places, commands, words and flows on both; the widgets
   differ. A person who moves from one edition to the other finds the same things in the places their platform
   puts them.
3. **Three windows, three homes.** Everything has a home window (a message in Mail, an event in Calendar, a person in
   Contacts), and every mention of it elsewhere is a link there. Each window can show a summary of the others'
   things without leaving.
4. **Proton's words for Proton's features.** Labels, folders, Snooze, Schedule Send, Almost All Mail, booking pages,
   Categories, as Proton names them. A setting Proton keeps is read from and written to Proton and says so ("Saved
   in your Proton account, the same on every device"); Cera keeps none of its own copy. One departure, the
   maintainer's (2026-12-27): which calendars the Calendar window shows is kept on this computer, a calendar not yet
   chosen following Proton's, with "Show and Hide Calendars on Every Device" to keep them in step with Proton instead
   ("The Calendar window").
5. **Better than the web app where a desktop can be:** accounts merged, windows side by side, drag and drop with the
   file manager and between the windows, the keyboard for everything, notifications that withdraw themselves,
   reminders with no window open, the desktop's search. Never a feature that makes Cera a second store or decides
   what Proton would (PRINCIPLES.md, 4).
6. **Security shown in words.** A lock, a shield or a badge says what Proton knows, with a popover in plain words;
   nothing is told by colour alone, and nothing is green by default.
7. **Honest and calm.** What is pending looks pending, what failed says so with Retry, nothing waits on the network
   to draw (PRINCIPLES.md, 2 and 3). No spinners for work nobody asked for, no badges that shout, no
   pull-to-refresh: the core keeps lists current and sets the pace (PRINCIPLES.md, 12 and 13). **Refresh** asks now
   what the core would ask next, for the person who wants it this moment ("Refresh").
8. **Accessible because native, as best effort.** Every row, event and card is one accessible element with its
   actions; the week and month grids, being custom, are made accessible on purpose and work from the keyboard alone.
   Checked with the screen reader heard, not only the tree read. Screen readers never win over the design: "screen
   readers are fine to support, but they dont win over design in this app. so, figure it out, but not at the cost of
   the design. nobody uses the screen readers actively, it's a best effort engangement with screen readers"
   (maintainer, 2027-01-02, D-0167). Labels, reading order and what is announced are made where they cost nothing a
   sighted person sees; where the two pull apart, the design wins. The keyboard (9) is not a screen reader's, and
   keeps its weight.
9. **Keyboard first** (maintainer, 2026-12-26). Everything can be done from the keyboard, triage above all, as
   Superhuman and the modern mail apps do it and Proton's web app and Gmail do not: Go To reaches every command by
   name, and every command has a key with a modifier ("Go To and the keyboard").
10. **Unofficial, always said.** The non-affiliation notice shows on the sign-in page and in About (PRINCIPLES.md, 9).

## Words

- Buttons and titles in title case, an ellipsis where a command asks for more, no em-dashes (the family's rules).
  On the Mac, Apple's US English as macOS writes its strings ("Color"); on GNOME the family's British
  English ("Colour"). GNOME lowercases short prepositions in titles ("Move to…"), the Mac capitalises a phrasal verb's
  ("Move To…"): each platform's title case.
- The same word for the same thing on both: **Move to Spam**, **Star**, **Snooze**, **Schedule Send**, **Label
  As…**, **Archive**, **Accept, Maybe, Decline**, **Show Invitation in Mail**, **Show in Calendar**, **Show in
  Contacts**, **Add to Contacts…**, **Email Attendees…**, **Add Proton Meet Link**, **Groups**, **Refresh**.
- Where Apple's app names a thing differently from Proton, Proton's word wins for Proton's features (Snooze, not
  Remind Me; Star, not Flag; Schedule Send, not Send Later; Groups, not Contacts.app's Lists), and Apple's word wins
  for the Mac's own frame (Settings, Get Info, Quick Look, Invitees in the event's popover as Calendar.app says it).
- Custom times are **Custom…** everywhere (snooze, schedule send, expiry), as Proton's web app says it.

## The icon

One dot of wax in three roles: *cera* is the wax the Romans wrote their letters on and the wax that seals a letter, and
a sealed letter is what Proton's encryption is. On Mail the dot is the seal at the flap's point, on Calendar it is
today among the days, on Contacts it is the person's head, on Meet it is the person's head in one tile of a meeting's
grid of four (the maintainer, 2027-01-01, D-0101: "A it is", from `review/cera/meet-icon-concepts.png`); the dot is the identity (approved by the maintainer,
2026-12-29, replacing the wax tablets and envelopes, which read as old and dated: a picture rather than a mark, and a
red dot on a brown rectangle at 16 pixels). The name stays Cera. The drawings are `linux/packaging/icons/dev.hviid.Cera.svg`
and `dev.hviid.Cera-<look>.svg` for Mail, and `dev.hviid.Cera.Calendar[-<look>].svg` and
`dev.hviid.Cera.Contacts[-<look>].svg`, written by `linux/packaging/icons/draw.py`, which also lays every look side by
side at 128, 48 and 16 pixels and at 16, 24, 32 and 48 enlarged, on light and dark, with the top bar icon's states
(`--sheet`, all three launchers or those named). The sheet the maintainer approved is `review/cera/icon-rebrand-round3.png`
(the concepts before it `icon-rebrand-concepts.png` and `icon-rebrand-round2.png`); a change to the drawings needs the
maintainer.

- **Flat and geometric:** soft gradients and one soft shadow under what lies on the ground, no texture, no wood, no
  cord, no glass.
- **No letter in the seal** (maintainer, 2026-12-29): drawings of a C pressed into the wax read as the copyright sign,
  most of all in one colour. Nothing is pressed into the dot.
- **Never Proton's shapes** (PRINCIPLES.md, 9): no gradient envelope like Proton Mail's, no calendar page with a
  day's number, nothing like Proton's mark (a P). Proton's violet (`#6d4aff`) is used only on the dot, a nod to the
  service that keeps the letter sealed, as Verso takes Immich's colours and Vox Nubis Nextcloud's blue; **never a
  violet ground**, since a violet envelope is Proton Mail's shape.
- **Two frames, one drawing.** On GNOME each launcher is its own object with a lower edge: a landscape letter, a
  page with its band, a portrait card. On the Mac all three stand in Apple's rounded square, as Vox Nubis's icon is
  framed. **On Linux the Mac's frame is a choice too** (maintainer, 2026-12-29), in every ground and wax, as Rounded
  Tablet was offered; the Mac is held to its rounded square by Apple's design, so GNOME's objects are not offered there.
- **Three grounds:** **Ivory** (warm white paper, its dot red) is the default on both platforms and the only one used
  for branding (the README, About, the packages, the releases); **Ink** (near black, a grey-violet body on Contacts)
  and **Red** (sealing wax's red, its dot ivory) are choices under App Icon. **The wax:** red (`#c62a26`, lighter at its
  upper left) or violet on Ivory and Ink; Red's dot is ivory whatever wax is chosen.
- **Contacts' body is a tone of the ground** (sand on Ivory, grey-violet on Ink), so the dot stays the only wax. The
  other body, the whole person in the dot's wax, is kept in `draw.py` (`icon(..., body="wax")`, drawn on the sheet) as
  the maintainer asked (2026-12-29), and not offered unless the maintainer says so.
- **No empty margin: each launcher fills its square** (maintainer, 2026-12-29 and 2026-12-30). The icons beside
  Cera's in a dash, an app grid or a listing (Proton's, Claude's, Discord's) fill theirs, and GNOME's own margin made
  Cera's sit small and out of step among them, so the drawing itself is made to the square's edge, not cut afterwards:
  Mail's letter spans the whole width of the 128 grid, Calendar's page and Contacts' card with their lower edge the
  whole height, each in the proportions approved, and Linux's rounded square is the whole square. No shadow falls
  outside it. Filling the square comes before holding the outline to the 16 pixel grid. **On the Mac** the rounded
  square stays on Apple's grid (824 of 1024, drawn 12 to 116 of 128, its soft shadow round it), since every Mac app's
  icon shares that grid and so stands the same size beside it.
- **A look's name** is its ground's, with `-violet` for a violet dot (not on Red) and `-rounded` for the Mac's frame
  (`ink-violet-rounded`): ten looks for each launcher.
- **Defaults: Ivory, its dot red, in both styles on both platforms** (maintainer, 2026-12-29: "on dark mode, we still
  use the ivory version there as default, the user can change it as wanted"), in GNOME's frame on Linux and the
  rounded square on the Mac; no day and night drawing by default. `dev.hviid.Cera.svg`, `dev.hviid.Cera.Calendar.svg`
  and `dev.hviid.Cera.Contacts.svg`, Ivory in GNOME's frame, are the three launchers' icons in the icon theme.
- **On the Mac** the rounded square is on Apple's grid (the square 824 wide on a 1024 canvas). On macOS 26 and later the
  app icon is an Icon Composer document with the dot as its own layer.
- **App Icon:** in Preferences, Appearance on GNOME, and Settings, General on the Mac (Mail has no Appearance tab): a
  ground for the light style and one for the dark, the dot's wax, and on Linux the frame, defaulting to Ivory, red, in
  the platform's frame. On GNOME it names the icons of all three launchers at once, Mail's, Calendar's and Contacts',
  each in its own drawing of the look (maintainer, 2026-12-28), so the dash, the overview and the app grid show them,
  and the windows (each its launcher's), About and the sign-in page show them too; the Flatpak hides it, with the
  Appearance page showing Style alone, and shows Ivory, since a sandbox cannot change its exported entry
  (ARCHITECTURE.md, "Linux"). On
  the Mac it is the icon in the Dock and the app switcher while Cera runs. **Built on GNOME (2026-12-29):**
  Preferences, Appearance, App Icon holds **App Icon in the Light Style** and **App Icon in the Dark Style**, each
  Ivory, Ink or Red, drawn beside its name in the wax and frame chosen and the one chosen drawn before the row for
  Mail, Calendar and Contacts; **Seal Wax** (Red, Violet); and **Frame** (Own Shapes, GNOME's objects; Rounded Square). A
  choice is kept at once, with no Apply: the windows', About's and the sign-in page's icon turn at once, the three
  launcher entries are written at once, and the dash shows it when Cera starts again (KDE Plasma's panel at once). **The
  app grid keeps the icon it drew** until GNOME Shell starts again, which on Wayland is the next login (checked on the
  VM, 2026-12-30: the entry's `Icon=` is the new look's own file, a new name for each look so no cache can serve the
  old, and the Shell's own app info reads it, yet its grid shows Ivory after Ink was chosen and Cera restarted, and Ink
  after the Shell restarted). That is the Shell's: it keeps the grid's icons it has built when an entry changes, and
  Cera has nothing to ask it. Preferences says so beside the choice. The icon follows the desktop's style: the look of the style now is the one named, and it is named
  again when the style turns, while Cera runs (also with its window hidden). Go To finds each row. A look kept from
  the earlier icon (a tablet or an envelope) is no ground any more, and Ivory shows; the wax chosen is kept.
- **As a picture** (the website's page and the shared link's card, the release page, a listing, the maintainer's
  software page) the icon is the same drawing: `draw.py` also writes `linux/packaging/icons/picture/`, Ivory, its dot
  red, for each launcher and `-rounded` beside them, kept as their own files for the pages that show them
  (`site/build.py`, `site/social-preview.html`); a page that wants a shadow draws its own. They are never installed as
  icons: the tarball and the Flatpak carry `dev.hviid.Cera.svg`, and the Mac's assets are made from the rounded
  drawings on Apple's grid (`mac/make-icons.py`).
- **The Dev build's icon:** a build run from the checkout (`dev.hviid.Cera.Dev`) draws every look with a blue dot
  (`#1c74c4`, lighter at its upper left), Red's too, whichever wax is chosen, so it is never taken for the release
  beside it and nothing is added to the drawing; Seal Wax is dimmed there and says so. Six drawings for each launcher,
  `dev.hviid.Cera.Dev[.Calendar|.Contacts][-<ground>][-rounded].svg` (Ivory in GNOME's frame is
  `dev.hviid.Cera.Dev.svg` and so on), written by `draw.py`. On the Mac the Dev build's icon is an Icon Composer
  document with the same blue dot (`AppIconDev.icon`), written by `mac/make-icons.py` into `mac/Icons/`.
- **The symbolic icon** (`dev.hviid.Cera-symbolic.svg`), for the top bar, the menu bar (as a template image),
  notifications, empty states and Cera's tab in another app's Go To ("The family's apps in Go To", always the plain
  icon, never a state): a solid letter, 14 by 11 on the 16 pixel grid with its top and bottom edges on whole
  pixels, its flap cut as one line from corner to corner down to a point at the middle (candidate 1 of the round 3
  sheet, approved by the maintainer, 2026-12-29: "yours was better than what exists now, so approved"). The same
  whichever look is chosen. No seal in it: a dot in a letter at 16 pixels reads as the copyright sign or a camera.
  Its states are in "The tray and the menu bar item": new mail is the desktop's red dot at its upper right, the letter
  cut away round it. One evenodd path with KDE's `current-color-scheme` stylesheet, as Vox Nubis's are. The Mac's menu
  bar template images are made from it by `mac/make-icons.py` (`mac/Icons/Core/`: the letter, unread, must sign in and offline).
- **One icon per action, across Cera (maintainer, 2026-12-29):** an action wears the same icon wherever it shows: the
  header bar, a message's head, menus, the sidebar, the list's hover buttons, the touch bar. On GNOME: **New**
  (a message, an event, a contact; the create button of each window) is `list-add-symbolic`, the plus, and Mail's
  tooltip is "New Message (Ctrl+N)"; **Archive** is `cera-archive-symbolic`, Cera's own, a lidded box with an arrow
  down into it as Proton, Gmail, Apple Mail and Thunderbird draw it (Adwaita's read as a grid or a calendar, and
  `package-x-generic-symbolic`, a package, had crept into the list's hover buttons and the touch bar); **Label As** is
  `cera-tag-symbolic`, Cera's own tag, Proton's icon for labels (Adwaita has none, and its bookmark reads as "save for
  later"); **Move to** the folder, **Trash** the bin, **Snooze** the alarm clock, **Spam** the junk mark, **Star** the
  star, **Reply**, **Reply All** and **Forward** the three mail arrows. Both own icons are drawn by
  `linux/packaging/icons/draw.py` on the 16 pixel grid GNOME's and Breeze's symbolic icons share (two pixel lines on whole
  pixels, one evenodd path in Adwaita's ink, which GTK recolours) and written to the icon cache with the others (`icons.rs`).
  Two icons are not one action's: Mark as Read or Unread shows the state it will make (open or closed envelope), and
  Contacts' New Message beside a person is "write to this one", an envelope with a pencil. **On the Mac** each action
  keeps Apple's own symbol: Mail's compose is `square.and.pencil`, Calendar and Contacts' create buttons the plus.

## Information architecture

### Accounts

Several Proton accounts from the first release (ARCHITECTURE.md, "Accounts"). Merged views (one inbox, one week, one
contact list) are views over each account's state, never copies.
- **Which account a thing belongs to is a text label** ("Work"), shown only with two or more accounts: at a row's
  end (in merged lists only), in a message's head, in the composer's title and From, in notifications, as the
  sidebar's section title. It is the account's primary address until the person names the account ("Work",
  "Private"; Settings, Accounts), as Mail's account Description; a display name does not do, since one person's
  accounts often share it (maintainer, 2026-12-26). The name is kept on this computer, never at Proton. A tint per account, on by default with two
  or more accounts, with one switch that turns every tint off (maintainer, 2027-01-02, D-0166: "account color must be
  on if more than one account is added yes. but they should be able to just not care and just disable it, but it
  should be on by default."); the bar at the row's edge is told from labels by its shape, labels being dots and chips,
  and the account's name stays beside the time, so colour is never the only cue. **Built on GNOME (2026-12-28):** the name and the tint (blue,
  teal, green, orange, red, purple) are set on the account's page in Preferences, Accounts; a name is trimmed, at most
  24 characters, and no two accounts share one (compared without case); the tint is **never text's colour**
  (maintainer, 2026-12-29: it read as one more coloured folder or label, and was low in contrast on the dark
  sidebar, and "also happens on the emails themselves"): where messages of several accounts mix, an account with a
  tint has **a bar 3 pixels wide at the leading edge of its list rows**, rounded, inset 8 pixels from the row's top and
  bottom so it is not the row's selection or focus ring, and the account's name beside the time stays in the normal
  dim text. A bar and not a dot (labels are dots, and folders carry colour), and only where accounts mix: with one
  account, or with no tint chosen, no mark. The six tints are chosen to be at least 3:1 against every background of
  the light and dark styles (tested in `cera_core::account_names`), the bar being a graphic and not text. Go To's
  "new in Work" says the account in plain words, never coloured. Kept in `account-names.json` in the data folder, one entry per
  Proton user ID, and gone with the account when it is signed out.
- **An account's mark on a message's head (maintainer, 2026-12-29):** the rule is the list rows': a tint never
  colours text (not the sender, the subject, a label), and where it shows it is a mark that is not a label. On GNOME
  every message's head in the conversation, open or folded, where several accounts show and the account has a tint,
  carries the list rows' bar: 3 pixels wide at the head's leading edge, rounded, inset 8 pixels from top and bottom,
  in the tint (`list_row::head_mark`, the same CSS class and colours as the rows'); the account's name stays in the
  dim text at the date's corner. One account, or none tinted: no mark. On the Mac, the same bar on the head.
- **Making something new in a merged view** (a message, event, contact, folder) uses the account of the selected
  place, else the default account, and shows it before saving (the From row, the event's calendar, the card's
  account). Replying uses the address the message came to, never a guess. **Built on GNOME:** a new message from
  the mailbox shown, else the first account, its From row there before it is sent; a new event in the default calendar
  of the account whose calendar was last chosen in the sidebar (else the first account's), the popover naming the
  calendar before it is saved; a new contact in the account of the group or card shown, the form asking when there are
  two.
- **Never merged across accounts:** the same person in two accounts is two cards; duplicates are looked for within
  one account only. A silent merge would hide where a change goes.
- **One contacts area while an account copies its contacts to another** (ROADMAP, "Contacts across accounts"; built in
  the core and on GNOME 2026-12-30): while a follower and its main account (Save Contacts In's) are both open, Cera's
  copies in the follower are never shown. The person card, a sender's name and picture, the composer's suggestions,
  Go To's people, the Contacts window's list and groups, Merge's duplicates and the desktop's search show the main
  account's card alone, one per person, so editing a person edits the main account's card, which the bond copies on.
  The follower's own contacts (not yet brought in, or added in its web interface) still show as its own; a group of
  the follower's holding copies alone is the bond's copy of the main account's and is not listed. With the main
  account signed out, the copies show as the follower's cards, so no one vanishes; a follower turned off keeping its
  copies shows them as ordinary cards. Without a bond nothing changes: the main account's order (Save Contacts In's).
  The rule is the core's (`cera_core::contacts::area`), in its reads, so the Mac's apps follow it as they are; making
  and leaving a bond is the Sync page's ("Sync", built on GNOME 2026-12-31). Flatpak impact: none.
  **The Contacts window looks like one account while copies are on** (maintainer, 2027-01-01; built on GNOME as FP,
  on the Mac as FM2, 2027-01-01): one address book is edited, the main account's, so no row and no card names an account,
  the sidebar has one Groups section, and New Contact, New Group… and an import make theirs in the main account
  without asking. A follower's own contacts (not brought in yet, or added in its web interface) are not mixed in: a
  sidebar row "Only in Work (3)" under All Contacts lists them, and goes once none is left. With that list shown a bar
  above it says what they are ("Only in Work, not in Private. Bring In moves what you select into Private, which
  copies it back.") with **Bring In** and **Delete…** for the contacts selected (both off until one is; Bring In is
  the Sync page's Move to the main account, Delete asks first and writes a backup first, "Preferences, Sync, Backups"
  holds it). On GNOME the note is above the buttons, which sit at its right, and the sidebar row wraps a long account
  name rather than cutting it, so its count always shows; a card chosen in another list is never one the buttons
  act on. One dim line at the sidebar's foot, "Copied to Work" ("Copied to Work and Family", "Copied to Work,
  Family and Home", then "Copied to Work, Family and 2 more"; "Copying to Work…" while the first copy goes), opens
  Preferences, Sync at Copy Contacts To. The rule is the core's (`contacts::book::merge` with `Source::follows`,
  `book::apart`, `contacts::sidebar::lines` with `Account::follows`, `own` and `copying`, `OpenAccount::in_area_of`),
  and reads the stores alone. On the Mac the core process reads the same (`remote::contacts`): the "Only in Work" row
  is in the sidebar, its list has the notice first as a notice row with Bring In and Delete… (the core's question
  first, `ContactsRequest::OnlyIn`, the same bond acts as the Sync page's), and the foot line opens Settings at Copy
  Contacts To on the Sync page. With three accounts, one of them following another, the two that
  follow none are address books and keep their labels; a follower's groups of its own (the bond's copy-only groups are
  never listed) close the books' Groups section. Without copies several accounts keep their labels.

### The three windows

| Window | Holds | How many |
|---|---|---|
| **Mail** | Sidebar of places, the message list, the conversation | Several viewer windows; a conversation and a composer may each open in a window of their own |
| **Calendar** | Sidebar (mini month, invitations, calendars by account), the grid | One, raised when asked for again |
| **Contacts** | Sidebar (All Contacts, groups by account), the list, the card | One, raised when asked for again |

Plus a **sign-in** page, **Settings** (Mac) or **Preferences** (GNOME), **About**, and the keyboard shortcuts list.
Closing the last window does not quit: mail notifies and reminders fire.

**Where the windows were is kept** (`cera_core::windows`, in `windows.json` in the data folder; Cera's own, never at
Proton, an account only as its user ID, the key). Each kind of window, Mail, Calendar, Contacts and the viewer, opens at the size it had and
maximized if it was; a maximized window keeps the size it returns to, and a size no screen could show (under the
window's minimum, or past 8192) is dropped. **The windows open at quit are open again at the next plain start**: quit
with Calendar and Mail up and both come back, quit with only Calendar up and only Calendar comes back, a start with
none open (the first run, or Cera quit with every window closed) opens Mail (a launcher that names its window, `cera
--calendar` say, opens that one; there is no setting for the window of a bare start, maintainer, 2027-01-01). A start at login opens none, as it always has, and leaves what was kept as it was: the person's next plain start (the first app they open, on the Mac with the core already running from the login start) opens the windows open at the last quit (D-0061; the Mac cleared its list at a login start until FF, 2027-01-01). Closing the last
window with Run in Background off quits Cera and counts as closing it. A viewer is never opened again: a message
opened to be read is not what someone returns to. **On GNOME** the compositor places a window itself and GTK 4 cannot
ask it where, so the size and the maximized state are what is kept; the Mac restores a window's place too, as its
windows always do (AppKit's frame), and **the place inside it** as well, from the same file: Mail's folder and the
conversation shown, the Calendar's view and the day (today again after an hour away, as GNOME's), Contacts' group and
contact, put back at the app's start and left out where what was kept is gone (`cera_core::remote::kept`). The size is kept a moment after each change and when a window closes or is hidden, so a quit, a
logout or the restart after an update never loses it. **A window kept unmaximized stays so:** GNOME maximizes a new
window that covers more than four fifths of the screen by itself (mutter's auto-maximize), and unmaximizing it then
gives a size of its own, so a large Mail window came back maximized at every start and had to be sized again
(maintainer's report, 2026-12-29); Cera undoes a maximize in a window's first moment when it was kept unmaximized,
and asks for its kept size again. A window never resized is left to the desktop.

**The place inside each window is kept too** (built on GNOME, 2026-12-28; read from that file, never from Proton: no
request, and a start asks for no more than a start without it): **Mail** the mailbox or place whose list showed (a folder,
a label, a merged Inbox, one account's) and the conversation or message shown in it; **Calendar** the view chosen (Day,
Week, Month or Year; Agenda is the narrow window's own, never kept) and the day it was on with when it was left, and it
**opens on today with the view kept, unless it was closed less than an hour ago**, when it opens on that day (the
calendar review's question 3, maintainer, 2026-12-30: a calendar is opened to see today, and a quick restart lands where
it was; `CalendarPlace::opening`, the Mac's the same); **Contacts** the group listed (All Contacts or a group) and the contact shown. A kept
place that is gone falls back and says nothing about it: a folder, label or group deleted since, or one of an account
no longer open, gives the first place (Mail's Inbox, All Contacts) and an empty pane; a message no longer in that list
(moved, deleted, or older than what the list loaded) leaves the pane empty, as any start does; a contact deleted or
changed to another name or address is not shown, the list as it was. A message put back is not marked read by being
shown again (it was left as it was), and it is selected where the list shows it with the newest mail at the top, the
list scrolled only as far as it takes to show it, so newer mail is in sight above it and mail coming in shows at the top
(a start put it at the list's top, the newer mail out of sight above with no scroll bar to say so, and new mail did not
show either; fixed 2026-12-29); and a contact's card is shown from what the store holds, fetched only when the
person selects it. A contact is found again by its account, name and address, never by the store's own ID, which
Proton's refresh numbers anew. The place is written a moment after it changes and when a window closes or Cera quits.
The first start after an update, with nothing kept, opens at the Inbox, the week and All Contacts. Another Mail window
(New Viewer Window) and a viewer start at the Inbox and are not kept.

**After an update** (GNOME, built 2026-12-28; the maintainer: "like Vox, it kills it, and starts it again after upgrade
if it was open before"): a running Cera restarts as the new version once Homebrew has installed it, and comes back as
it was: the windows that were open, in their places, or no window where none was shown (the icon and the notifications
only, as a login starts it); a composer that was open is open again on its draft, as it was saved a moment before.
Cera does not restart while a message is going out (Undo is still offered), nor while an event or a contact is being
edited: it restarts when the message has gone or the editor is closed, and asks nothing and shows nothing meanwhile.
Not running, Cera is not started by an update. Details in ARCHITECTURE.md, "Restarting for an update".

**Not chosen:** one window with the three as tabs (Proton's web app, Outlook): separate windows let a week sit
beside the inbox, and each can be its platform's own app.

- **On GNOME:** `AdwApplicationWindow`s titled "Cera Mail", "Cera Calendar", "Cera Contacts", each an app of its own to the
  desktop (the three launchers' names, the dock's three icons: see "Calendar and Contacts have launchers of their own"),
  so the dock, the overview and Alt+Tab tell them apart; the content headers show the content's title. Each window's sidebar header shows no
  title, with the main menu at its end (it follows the sidebar: under "Search"); the window switcher was removed (maintainer, 2026-12-28: each window is its own
  app in the dock with its own launcher, so the toggles are no longer needed). At a width where the sidebar is hidden,
  the sidebar header goes with it. Each folds to phone width (360sp) through
  libadwaita's adaptive layouts, from the width the window has been given to one pane at a time: Mail's places overlay
  at most 1000sp and its list and conversation become pages at most 700sp; the Calendar's sidebar overlays at most
  1000sp and its views give way to Day and Agenda at most 700sp; Contacts' groups overlay at most 860sp and its list
  and card become pages at most 560sp. **Mail's sidebar ends in the Next event row** ("Mail's sidebar", below), and a
  message may be **opened in a viewer window of its own** (Open in New Window).
- **On the Mac:** three apps, Cera Mail, Cera Calendar and Cera Contacts, each with its own Dock icon, menus and
  Settings, over one core process that owns the accounts and all fetching (maintainer, 2026-12-29;
  `docs/design/mac-process-model.md`). Mail viewers are a `WindowGroup` that tabs as Mail's ("Prefer tabs", Merge All
  Windows); Calendar and Contacts are single windows that do not tab. Window titles are the content ("Inbox", "December
  2026"), never "Cera". Minimum sizes for tiling: Mail 640 by 420, Calendar 640 by 480, Contacts 560 by 400.
- **On KDE Plasma:** the same libadwaita windows (Mail, Calendar and Contacts, with the light and the dark style
  following Plasma's colour scheme at once, checked on Plasma 6.8 with Breeze and Breeze Dark, 2026-12-28). Adwaita's icons that Breeze (Plasma's theme,
  which GTK takes there) lacks or keeps only in Adwaita's `legacy` folder come with Cera from GNOME's adwaita-icon-theme
  under `cera-*-symbolic` names, embedded in the program as Vox Nubis's are, so every desktop draws the same icons: the
  composer's quote level, link, Remove Formatting, expiration and the two lists, the picture glyph and the Preferences
  pages' (Appearance, Notifications, Privacy); Archive and Label As are Cera's own drawings ("One icon per action"). The window's buttons are libadwaita's, as
  on GNOME, with no Plasma title bar of their own.

### The tray and the menu bar item

One small flat menu (on the Mac a panel), one click from the icon, for a glance and for reaching the windows with none
open: an account that must sign in again, the Inbox's unread count and its three newest unread messages, the next
event with Join, the rest of today and waiting invitations, New Message, New Event, New Contact, the three windows,
Settings or Preferences, Quit; new mail is a red dot on the icon. Details under "The tray and the menu bar item"
below.

### How the windows link

- **One person popover** on every name; **an invitation is a calendar card** in Mail; **events lead back to their
  mail**; **a contact's card shows recent mail and upcoming events**; **drag and drop** between all three; **Go To**
  (⌘K, Ctrl+K) spans all three; each window opens the others by key, menu, tray and dock.
- Every link is one command with a parameter (show message, show event, show contact, compose to, new event with),
  keyed by account and Proton's IDs. Notifications, the tray, Go To, the desktop's search and the dock all call the
  same commands, so each place behaves the same. Details under "Moving between the windows".

### Refresh (maintainer, 2026-12-29)

One command, the same in Mail, Calendar and Contacts: **Ctrl+Alt+R** on GNOME, **⌥⌘R** on the Mac (never Ctrl+R,
which is Reply, nor Ctrl+Shift+R, Reply All), the **Refresh** item of each window's main menu, and Go To's Refresh
row, which "fetch", "sync", "reload" and "check for new mail" find too (`cera_core::refresh`, `linux/cera/src/refresh.rs`).
- **What it asks:** for each open account, once, now, what its loops would ask next and nothing else: the event loop's
  next poll (mail, contacts and the account's settings come through it) and the change log of each calendar the person
  shows, one asked in the last five seconds left out, since its answer is the one the store has. The loops go on from
  it: the event loops' next poll comes one interval later, and each calendar's next ask one interval after its log was
  asked. A second press while it runs asks nothing more. It is the person's own act, so it counts as their use
  (PRINCIPLES.md, 13).
- **What it shows:** every window's "Updating…" indicator ("States") at once, while any account is being asked;
  nothing when it is done. An account whose ask failed is said in a toast in the window the press came from ("Anna
  could not be refreshed: …", with the reason); offline it asks nothing and says so.
- **Built on GNOME** (2026-12-29); the Mac with the Mac app (M3).

### A person's name (maintainer, 2026-12-29)

**Wherever a person is named, a person whose address is on a contact card is shown by the card's name; with no card,
the name the sender or the event gave stays**, and with none, the address. One rule in the core
(`cera_core::card_names`), used by every place, so they never disagree:
- **Where:** Mail's list rows (the sender, a conversation's senders, Sent's and Drafts' recipients), a message's head
  (the sender and each recipient), the person popover, Calendar's attendees and organiser (the event's popover, its
  form's tokens, the invitations list), the invitation card in a message, the notifications (new mail, invitations;
  a reminder names no one), the tray's rows, the composer's recipient tokens, Go To's person rows for the message or
  the event in view, the search field's message suggestions and the desktop's search.
- **Which card:** the account the mail came to (or the event is in, or the composer writes from) first, then the
  person's other open accounts in their order, so a colleague saved in the work account shows by the card's name when
  they write to the personal address. Proton's own apps look in the one account only; the fallback is the
  maintainer's choice. The address matches exactly, without regard to case, any of the card's addresses; Proton's
  folding of dots and `+tags` is not the card's address. A card with no name names no one.
- **Which name:** the card's display name (FN) as the person saved it, which the form fills from the name's parts, so
  "Prof. Jane Doe, PhD" shows as saved. The avatar's initials still leave titles and degrees out (`cera_core::initials`:
  "JD").
- **The name given is not lost:** the person popover says it under the card's name when it differs, dimly: **Named
  "Jane D." here** (a message's or an event's own words, so the same phrase serves a sender, a recipient and an
  attendee). The address stays in the head and in the popover. A message sent keeps the names the composer was given;
  only the token shows the card's. The lookalike and DMARC rules look at the address, never at the name, and are
  untouched.
- **Live:** renaming a card, adding or deleting one, here or at Proton, names the rows and heads already shown again
  within a moment, from the store's change, asking Proton nothing; a popover or an event's popover already open says
  the new name at its next opening. Sorting a list by sender sorts by the name the message gives.
- **Built on GNOME** (2026-12-29); the Mac with the Mac app (M3).

## The Mail window

**What it takes from whom.** Apple Mail for the Mac's behaviour; Mimestream for showing Proton's model as it is;
Superhuman for keyboard first and a sender panel; Spark for hover actions; HEY for calm defaults; Geary for GNOME's
mail keys. Left out: a screened or split inbox (it would sort by rules Proton does not know).

**Layout:** three columns, sidebar, list, conversation. No list-above-message layout in the first release.
- **On GNOME:** `AdwOverlaySplitView` (sidebar) around `AdwNavigationSplitView` (list, message); at most 1000sp the
  sidebar overlays, at most 700sp one pane at a time. **The places are 200 to 260 wide** (fraction 0.22: 242 at 1100,
  260 at 1280; 2026-12-28). **The divider is a handle of Cera's own** over the list's trailing edge (a 6 pixel hit
  area over the 1 pixel separator, the `col-resize` cursor), not a `GtkPaned`: it pins the split view's minimum and
  maximum sidebar width to the list's width, so the breakpoints and the one tree stay and nobody "fixes" the divider
  by changing the widget (maintainer, 2026-12-28, review-mail-list.md, E2). **The list is 380 wide until the person
  drags it, 320 to 560, and never so wide that the reading pane keeps under 420** (`cera_core::windows::Column`);
  in a window too small for both the list holds 320 and the pane takes the rest. The window growing or shrinking
  changes the pane alone. The width is kept across runs in `windows.json` with the window's size, one for the window
  kind, not per place. **The places hide and show with F9** (Go To's Hide Sidebar and Show Sidebar, as in Contacts and
  Calendar; the header's toggle, there while they overlay or are hidden): the choice is kept in `windows.json` with the width, a fold to a
  narrow window closes them without losing it, and a window made wide again has them as the person left them (shown
  until hidden). Flatpak impact: none (the data folder). A
  drag, Left and Right on the focused handle (16, with Shift 64) and a double click (back to 380) move it; it is a
  separator to a screen reader, with its value. It is hidden while the split view shows one pane. **On the Mac** the
  three-column `NavigationSplitView` is resizable by the system; the width is remembered across runs the same way
  (how, with an `NSSplitView` autosave name or a stored ideal width, to check).
- **On the Mac:** `NavigationSplitView` of three columns; below about 860 points the sidebar hides by itself, as
  Mail's.

- **Accounts closing (GNOME, 2026-12-27).** When Proton signs an account out with the mail shown, the window is not
  built again: the sidebar, the place shown, the list and the conversation of the accounts still open stay (a merged
  list the account was in is listed again on the same row, with the conversation shown selected again once it is
  listed; the banner names the account that must sign in again). What belonged to the closed account goes: Ctrl+Z's
  changes, the inline replies, and the messages being written, which close without saving (a draft Proton has stays in
  Drafts) while one toast per account says so ("Jane was signed out; its message was closed, and the draft is in
  Drafts"). With no account left the window shows the sign-in, and New Message, Ctrl+Z, Go To, search and the filter
  are off until one is signed in. A sign-in builds the mail as before.

### The sidebar

Apple Mail's structure on both (GNOME's Geary lists accounts apart; merged places are Cera's point):
- **The sidebar's order (built 2027-01-01, D-0071; the maintainer: "great, then we agree. make it so.", replacing
  Favorites on top):** (1) the merged places first, with no heading on either platform; any but Inbox can be hidden
  (**Hide from Sidebar** in its menu) and folds under one **More** row at their end, which opens them in place (below it,
  on the same level) and reads **Less** while open, **Show in Sidebar** bringing one back; nothing hidden at first;
  a drag of Mail's rows hovering over More opens it (spring-loading); Go To, the keys and Move to… reach hidden places
  as before (on GNOME, Go To or a key that lists a hidden place opens More as it does, and More folded while a hidden
  place is the list shown leaves the list and highlights no row). (2) **Pinned**: the folders, labels and an account's
  own places (the Inbox under Inbox ▸ Work) the person pins (**Pin** and **Unpin** in the menu, a drag into it,
  reordered by a drag or by Move Up and Move Down), shown only while something is pinned, and while a place is
  dragged, when an empty Pinned appears as the target that pins the first, its hint ("Drag a folder or a label here to
  pin it") under it; a merged place is never pinned, being always shown or under More. The keys 1 to 9 (⌘1 to ⌘9,
  Ctrl+1 to Ctrl+9) open pinned 1 to 9 and Move to… lists them first. (3) Each account's section, as below. A view
  kept on each computer (`favorites.json`: what is pinned and what is hidden; whether More is open is the windows'
  view while the app runs); the rule the core's (`cera_core::favorites`: `can_pin`, `can_hide`, `split_hidden`, the
  More row's words and the places' order in the Mac's rows, `remote::views::sidebar_rows`), so both platforms draw the
  same. A file from before that holds a merged place as a favorite keeps it and shows it nowhere. The commands keep
  their ids (`go-to-favorite-1` to `-9`, `move-to-favorite-1` to `-9`, which keymaps and settings already name) and
  are worded **Go to Pinned 1 to 9** and **Move to Pinned 1 to 9**. Flatpak impact: none.
- **Places**, merged across accounts: Inbox, Snoozed, Scheduled, Drafts, Outbox, Sent, Starred, Archive, Spam, Trash,
  and All Mail or Almost All Mail as the account's Proton setting names it. Snoozed, Scheduled and Outbox show while an
  account holds mail in them, as in Proton's apps (Outbox: a message queued to send, or refused; built 2026-12-28). Named in Cera's words by kind: Proton's stored
  names follow its "show moved" setting ("All Drafts", "All Sent"), which in a merged sidebar read as every
  account's. Drafts and Sent are always Proton's Drafts and Sent folders, never All Drafts or All Sent: under Proton's
  "Keep messages in Drafts/Sent" a draft moved to Trash stayed listed in Drafts, so Move to Trash (the Delete key)
  seemed to do nothing (2.2.0). A draft or a sent message moved to Trash, Spam, Archive or a folder leaves Drafts or
  Sent, Trash lists it, and Undo puts it back (2026-12-29). A merged place has no rows per account and no
  disclosure (maintainer, 2027-01-02, D-0166: "it's unified, we make a small color at the edge of each email that
  tell us where it's from, and the filter can allow us to see which account we want to filter it to."): an account
  is a filter of the list (the header's filter, below), not a place. Each account's own folders and labels stay in
  its section, since they belong to one account at Proton.
- **Pinned:** folders and labels pinned under the merged places, never an account's own place (maintainer,
  2027-01-02, D-0166: "i would say drop it. this is the workflow."; the pins of one made before are dropped); the first nine on keys (⌘1 to ⌘9, Ctrl+1 to Ctrl+9 in the Mail window). A
  view kept on this computer, never state. Which places, their order and the nine keys are the core's
  (`cera_core::favorites`, the commands `go-to-favorite-1` to `-9`), which both windows draw and neither decides
  again (the Mac, MA and MB2; GNOME, GF). **Move to Pinned 1 to 9** (`move-to-favorite-1` to `-9`, ⌃⌘1 to ⌃⌘9 on the
  Mac, in the Message menu and in Go To as command rows; on GNOME Go To's rows only, with **no key**: Ctrl+Shift+digit
  types a symbol on most layouts, and Move to… lists the pinned rows first) sends the rows selected where a drop of them
  on that pinned row would go, by the drop's own rules (`cera_core::drag::answer`, so a key and a drag cannot
  differ):
  a folder or Inbox, Archive, Spam or Trash moves them, each account's rows to its own place; a label adds the label
  and keeps the others; Starred stars them; Drafts, Sent, Scheduled, Outbox, All Mail and Snoozed refuse, as does a
  place the rows are in already ("Already in Inbox") and, for one account's own pinned place, a selection with another
  account's rows, whole. It asks Proton what the same move or label asks, and nothing when refused. Its rows are
  dimmed until as many pinned rows are listed as the number. Pinning, hiding and reordering are local (no request).
  **A place is pinned by dragging it into Pinned**, at the line where it is dropped (a drop on the heading pins it
  first), and **a pinned row is reordered by dragging it within them**; one already pinned is moved, a pinned row
  dragged out does nothing; a merged place dragged there is refused ("Only a folder, a label or an account's own place
  can be pinned."). **Without dragging:** Pin and Unpin in a row's menu, Hide from Sidebar and Show in Sidebar in a
  merged place's, and **Move Up and Move Down** in a pinned row's own menu (the first dimmed on the first, the second
  on the last; the same act as a drag one line over, `Favorites::place_at`, and the same two items, from the core's
  menu, on the Mac). Flatpak impact: the file is in Cera's own data folder; none otherwise.
  **On GNOME (GF, 2027-01-01; reshaped with D-0071):** Pinned is a section after the merged places, headed like the
  accounts' sections (a dim caption heading, collapsible, its rows lined up with the places'), open at first. A pinned
  row is its place's row drawn again, with the place's icon, colour and unread count, named for whose it is where that
  is not clear ("Receipts · Work", "Inbox · Work"); its tooltip is its key, Ctrl+1 to Ctrl+9 for the first nine.
  Choosing one lists what its place lists and highlights the pinned row, so Go To's places list each place once. A
  pinned row taken off while it is the row selected leaves the person on its place, opening nothing again, and one
  whose place is not listed (an account signed out, a folder deleted elsewhere) is kept and not shown, and takes no key;
  deleting a folder or label in Cera takes its pin with it. **More** is a row of its own (an ellipsis icon, no chevron)
  whose click or Return opens and folds the places under it, in place and on the level of the places. The drags use
  the window's own (`docs/design/drag-and-drop.md`): a folder, a label or an account's own place drags (a merged place
  does not), the card saying "Add Receipts to Pinned" or "Move Receipts here", a line above or below a pinned row by the
  pointer's half, and the same row dropped outside Pinned refused, so it slides back. Ctrl+1 to Ctrl+9 open the pinned
  row, with the list focused as Go To's places do. **Move to…** puts the pinned rows first, in their order, among the
  places not picked yet, then the rest as before; a place picked lately still ranks above them, as the next line says
  (`cera_core::pickers::favorites_first`, on the Mac too).
- **Per account**, a section headed by its label, collapsible and remembered: **Folders** (nested; each folder's
  icon in its colour when Proton's Use Folder Colours is on, a subfolder in its top folder's colour with Inherit
  Colour from Parent Folder, as the web app draws them; 2026-12-28) and **Labels** (a dot in the label's colour). The heading is a section's
  title, not a place (drawn as `AdwSidebarSection` draws its titles: a caption heading, dim, so a heading is never
  the boldest text in the column; 2026-12-28): never selected, no leading arrow, its rows lined up with the places above; a click or Return
  closes and opens it, and a button at its end shows on hover and focus and while closed. A closed section shows
  its folders' unread count (maintainer, 2026-12-26). **The title is text alone, drawn as Calendar's section headings
  are ("My Calendars", "Shared with Me"): small, dim and bold, with no avatar and no tint (maintainer, 2026-12-29).**
  It stands at the tree's left edge, in the column of the folders' chevrons and outside the folders' indentation, so
  it reads as one level above what it names, with about a row's gap more above it than below it, so it binds to its
  group; and it is kept with one account. Why: the avatar sat in the folder icons' column and read as one more row;
  a round picture with a label has a folder's shape; Proton accounts have no picture, so it could only show initials;
  and the tint coloured the heading's text, low in contrast on the dark sidebar, and read as one more coloured folder
  or label (an account named "Private" above a folder named "Private"). Contacts' sidebar headings ("Work: Groups")
  are drawn the same way.
- **Counts** are unread counts in a dim numeric label; Drafts, Scheduled and Outbox count all. **Drawn once, in place
  (2026-12-27):** a count that changes (a message read, a new one, a move) changes its label and nothing else: the
  rows keep their hover, the keyboard's focus, the scroll, the sections closed and the row selected, and a context menu
  open on a row stays open. Only a place that came or went adds or removes its row, and a burst of changes (fifty
  messages marked read) is read once, after a moment.
- **Context menus** (right click, the Menu key, Shift+F10 on the focused row), by what the row is: a folder has Mark
  All as Read, New Subfolder…, Rename…, Colour and Delete…; a label the same but for New Subfolder…; Spam and Trash
  Mark All as Read and Empty Spam… or Empty Trash…; Inbox and the other places Mark All as Read; a merged place
  (All Accounts) acts in every account. A folder's menu also has **Move to Folder…** (2026-12-28), after Rename…:
  a small dialog with the web app's parent picker, "No Parent Folder" first, then the folders at the top and one
  level down (Proton nests three deep), never the folder itself or one inside it; Move sends the one change, as the
  web app's folder editor does. Mark All as Read is dimmed when nothing is unread and is undone by the toast
  and Ctrl+Z, as triage's marks are. Rename… and New Subfolder… ask for a name in a small dialog that refuses an empty
  name or one a folder (or label) already has; Colour opens a grid of Proton's twenty colours (a colour off Proton's
  palette becomes the nearest one when edited); the current colour is marked when the store has it (not for a folder
  while folder colours are off). **Colour is always in a folder's menu, and says what a choice does where the colour
  does not show** (maintainer, 2026-12-31, replacing 2026-12-29's "offered only where it shows", under which an
  account with Proton's Use Folder Colours off, `EnableFolderColor`, showed no Colour and nothing said why): on such
  an account the submenu's colours sit under "Folder colours are off in this account. Choosing one turns Use Folder
  Colours on."; choosing one sets it and turns Use Folder Colours on for that account (one request), so its folders
  draw their colours at once, and a toast, "Folder colours turned on for Work", offers Undo, which turns it off again.
  A subfolder that takes its top folder's colour (Inherit Colour from Parent Folder) has in its submenu, in place of
  the colours, "Takes the colour of “Receipts”. Change it there, or turn Inherit Colour from Parent Folder off in
  Preferences, Folders and Labels." A label's colour always shows. Delete…, Empty Spam… and Empty Trash… ask first, with no default button, and say how
  many messages: a label is taken off its messages, which stay where they are; a folder is deleted with its subfolders
  and its messages stay in All Mail; Empty is for good. An empty place says so in a toast instead of asking.
  **New Folder… and New Label…** are a "+" button at their section's header (shown on hover and focus, as the
  section's toggle is), made for that account; from Go To or Ctrl+Shift+N (a folder) they are made in each account
  the selection touches (2026-12-27).
- **Drops:** a message dropped on a folder moves; on a label it gains the label and keeps its others; on Starred it
  is starred; on Archive, Spam or Trash it goes there; on Snoozed or another account's place it is refused, with the
  reason shown while dragging. Folders nest and reorder by drag (at Proton; not built: until then a folder nests with
  Move to Folder… and Folder Location in Preferences), the pinned rows reorder by drag (here; built on the Mac, MB2, and GNOME, GF). A
  closed folder opens after a second's hover (the system's delay on the Mac).
  **Built on GNOME (2026-12-28),** the meaning of every drop the core's (`cera_core::drag`), the window only drawing
  it. A row, or the selection when the row is in it, drags with a card: its subject, a count badge past one, and under
  it what the drop will do ("Move to Receipts", "Label Travel", "Star") or, in red, why it will not. Refused, with
  the reason on the card: an account's own place for rows of another ("Proton can't move mail between accounts"; for
  a mixed selection "1 of 2 conversations is in Work"); a merged place an account dragged from lacks; Drafts, Sent,
  Scheduled, Outbox and All Mail ("Mail can't be moved to Sent"); Snoozed ("A snooze needs a time: use Snooze…"); a
  draft anywhere but Trash; the place the rows are already in; Sent mail onto Inbox; and Ctrl (copy) onto a folder
  ("Proton keeps a message in one folder; use a label"). A merged place (the top's Inbox, Archive) sends each
  account's rows to its own. A label dropped on with a label shown offers a second meaning, "Move from Later to
  Travel" (the label shown taken off), which Shift picks and Alt asks for. **Alt held at the drop, or a drag begun
  with the middle button, asks:** a menu at the drop of every meaning with Cancel. A drop is one change with one
  Undo, said in a toast and to the screen reader ("3 conversations moved to Receipts"). **A folder or label row
  drags too:** onto the middle of a folder of its account it goes inside it; onto the top or bottom quarter of a row
  (half for labels) it goes before or after it, a line showing where; onto the account's heading it goes to the top
  level, last. Refused: another account, the other kind ("A folder stays among the folders"), a folder into itself
  or below itself, and Trash ("Use Delete… to delete it"). The order is Proton's (its order request, as the web app
  sends it), the toast saying "saved in your Proton account". A closed folder or section opens after a second's
  hover. Not yet: a message's head in the conversation dragged onto a place.
  Flatpak impact: none within Cera (the private type never leaves the app); a row dragged out to another app is
  written as a head's is, to the sandbox's own staging folder when that app asks, the file-transfer portal still to
  build with the Flatpak.
- **The Next event row** (built on GNOME, 2026-12-28; the review `docs/design/review-finding-the-windows.md`, option
  G, limited to one row): at the foot of the sidebar, under the places, a calendar icon and the next event in a line,
  "Next: Design review, 14:00", opening the Calendar window at that event with its popover open (the same open as a
  reminder's notification). It names the first timed event of today that is not over; once it has begun,
  "Now: Design review, until 15:00"; with none left today, tomorrow's first ("Next: Standup, tomorrow 09:00"); with
  none, the row is not there. An all-day event is never the next event, and a cancelled or declined one is left out,
  as the tray's menu leaves it out. The words are `cera_core::tray::Summary::next_row`, made from the reading the
  tray already makes, so **the row asks Proton nothing**: it reads the store, once a minute and whenever the store
  rings, and says only what the store holds (before Calendar's weeks have been read there is none). The title is cut
  with an ellipsis at the sidebar's width and said in full in the tooltip and to a screen reader ("…, show in
  Calendar"). The time is in the desktop's clock format. It is a flat button, so Tab reaches it and Enter or Space
  opens the event; no key is added. Flatpak impact: none.
- **Smart Mailboxes:** not planned; far down the list (maintainer, 2026-12-26). Allowed by the rules, should they
  ever come: saved searches kept on this computer as the pinned rows are, run as Proton's search each time, holding no
  mail (ARCHITECTURE.md, "What Cera may keep itself").
- **On GNOME:** a `GtkListView` over a tree model styled `.navigation-sidebar`; `AdwSidebar` (libadwaita 1.9) has no
  nesting or collapsible sections. The main menu sits above it. An account with a problem shows in the window's
  banner.
- **On the Mac, in sections (the revamp, D-0049, 2027-01-01; docs/design/mac-revamp.md, "Cera Mail"; the order of
  D-0071):** the merged places with no heading, More folding the hidden ones, **Pinned** after them while something is
  pinned, then one section per account headed by its name, each opening and closing with the system's section
  disclosure (open at first), its folders and labels under it with their own disclosures (closed at first). A heading
  closed shows the account's unread count. A drag held over a closed section or folder opens it (spring-loading, none
  while Reduce Motion is on), and the same over More.
- **On the Mac:** the system sidebar; an account with a problem shows a symbol of its notice beside its name (the
  short words as its help, the line in a popover; a signed-out account is a row with a key and Sign In…). Pinned is a
  section after the places, open (a place's row stays where it is); Pin and Unpin, Hide from Sidebar and Show in
  Sidebar are in a row's menu (a pinned row's own also has Move Up and Move Down), ⌘1 to ⌘9 in the Mailbox menu and Move to Pinned 1 to 9 on ⌃⌘1 to ⌃⌘9 in the Message menu. Every row has the context menu the core words (Mark All as Read,
  New Subfolder…, Rename…, Move to Folder…, Color, Delete…, Empty…), a name asked in a sheet that checks it as it is
  typed, the parent in a picker, Delete… and Empty… asking first. The sidebar's foot carries the passing lines:
  Mail's ("Sending 1 Message… Undo", "Offline"), what the last row act did ("4 messages marked as read", "Folder
  colors turned on for Work", each with Undo, which ⌘Z also does) and, last, the Next event row. The Color submenu
  shows each of Proton's colours as a swatch beside its name, the one now ticked: a row's menu is an `NSMenu` (SwiftUI's
  context menus draw no coloured image, and macOS 27's `NSMenuItem.image` is not drawn at all, so the swatch is a
  picture in the item's attributed title; MB2, W22P7).

### The list

- **Header:** the place as title, whose it is under it ("All Accounts" when merged, the account named while the
  filter shows one); New Message; the search
  button at the window's top left, which shows the field ("Search"); a **filter** (with two or more accounts an Accounts section, All Accounts and each account; Unread, Starred, With Attachments, To Me: mail where one of the
  account's own addresses is in To or Cc, a conversation where one is among its messages' recipients, each account by
  its own in a merged mailbox; one account) and **Sort
  By** (Date, Sender, Subject, Size, Unread First; ascending or descending), shown as active while either differs
  from Date, newest first, nothing hidden: the button highlighted and the subtitle saying so ("Inbox · Unread"),
  with Clear, said as information, not a warning. **Both last until the place is left** (maintainer, 2027-01-02,
  D-0166: "filters revert when they are re-visited. and we add a clear filter option somewhere so the user is warned
  they are seeing a filtered list (it's not a warning, but you know, information)."; "sort should always revert to
  newest first, if not, we end up with a whole mess of problems. the filter is temporary. Defaults should be what help
  the user with what they do the most there. Newst mail is simply most useful."): a place visited again shows newest
  first, nothing hidden, every account. A notification opens the Inbox unfiltered ("new in work should just open the
  inbox i guess, no need to filter thats just confusing."). Go To's "Go to Inbox" goes to the Inbox, and filters have
  rows of their own, under Go To's rules ("goto should just to go the inbox, and have new entries for filters i
  think."). A filter kept on purpose, with a name, is a **View** ("saved filters could be moving unread up to the top,
  and then going newest first, or stared, or pinned up top, that works well in filters, and can be saved."; named
  View, since Filters are Proton's rules), a feature whose details wait for the maintainer (D-0166). Nothing here asks
  Proton anything: the filter and Views read the store. **The subtitle** (`cera_core::mail_window::list_subtitle`,
  built on GNOME 2026-12-31) says whose and how many are unread, then the filter and the order: "All Accounts, 21
  unread", "21 unread · Unread", the count dropped at none, and following the sidebar's own counts as they change (the
  store's, so it asks Proton nothing); Drafts and Scheduled count all ("2 drafts", "1 scheduled").
- **Sorting is Cera's** (maintainer, 2026-12-26): a view, so Cera's to keep ("What Cera may keep itself"). Date
  follows Proton's pages; every other order is read from the account's mail on this computer, whose metadata the
  SDK keeps whole (its backward sync of All Mail), so the order is right for the whole mailbox, not for the pages
  loaded. Until that sync has finished the list says so ("Sorting 1,200 of 3,400 messages, the rest still
  coming"). Merged places sort across accounts. Subjects sort without "Re:" and "Fwd:"; senders by name, else
  address; a conversation by its first sender, its subject, its size together, its newest date.
- **A row, in three densities (maintainer, 2026-12-28, review-mail-list.md; Relaxed 2026-12-29).** Preferences, Mail, List Density:
  **Comfortable** (the default), **Compact** and **Relaxed**, Cera's own setting, not Proton's `Density` (a merged list spans
  accounts whose Proton settings may differ; density is a view, like the sort order). The same numbers in logical
  pixels and in points: Comfortable is **72 high** (14 above, the sender's line 20, 4, the subject's line 20, 14 below)
  with a **40 picture**, 12 at the start, 12 to the text and 12 at the end, 2 between rows; with label chips a third
  line of 20 after a gap of 4 makes it **96**. Compact is **56 high** (6, 20, 4, 20, 6) with a **32 picture**, and
  its chips are one inline at the subject's end, then "+N", so Compact rows keep one height. **Relaxed (2026-12-29,
  maintainer) is 112 high** with a **48 picture**: 20 above, the sender's line 20, 6, the subject's line 20, 6, the
  **preview line** 20, 20 below, the three lines centred beside the picture, 16 at the start, 16 to the text and 12 at
  the end; with label chips (as in Comfortable, a line under the subject and the preview) a line of 20 after a gap of 6
  makes it **138**. The numbers are the same on the Mac in points. **The preview line in Relaxed** (built 2027-01-01,
  W21P5; the maintainer, 2027-01-01, D-0021: "i agree, and as far as i remember, inbox items are prioritized for
  fetching, so it should go fast anywy."): one line of the message's text (a conversation's newest message's) under
  the subject, in the dim colour, where the store holds its body, ellipsized at the row's width; its place is held
  whether the message has a line or not, so the row is the same height and nothing moves when the body arrives; never
  a body fetched for it (`cera_core::previews` reads the store's `raw_message_body` as the content search's index
  does, and the SDK's prefetch of a list's first page and of new mail, and content search newest first, fill it; a
  watch on that table reads the lines a row lacks again, once for a burst of bodies). The line is the body's text with
  the markup, the quoted lines of an earlier message and invisible padding taken out, at most 200 characters (the
  core's `previews::line`, so GNOME and the Mac show the same). Only Relaxed draws it; a row in Comfortable or Compact
  carries none. A screen reader hears it last in the row's label, after the sender, the subject and the time, where
  Relaxed shows it, as Apple Mail and Gmail read theirs (a screen-reader detail, Cera's to settle by the maintainer's word of 2027-01-02, D-0102; D-0106); one
  line, the height and the order confirmed (the maintainer, 2027-01-02, D-0106: "Approved."). Proton's list carries no snippet, bodies being end-to-end encrypted, so this is Cera's own. The verified mark grows with the picture (14 at 48, 12 at 40, 10 at 32). Unread is bold on **the sender and the time alone**; the subject is never
  bold, at full colour when unread and at 75 % when read, so the eye has a step between the two lines. On the first
  line **the sender has priority for the width**: the time keeps what it needs, the sender takes what it wants of the
  rest, and the account's label gets what is left, at most 14 characters, ellipsized at its end, in the dim text (the
  account's tint is a bar at the row's leading edge, "Accounts"), and left out when too little is left to read. The attachment mark is for files a person would look for
  (Proton's `is_listable`: pictures, documents, sheets, slides, PDFs, audio and video), never for an invitation's
  `.ics` or a public key. The row as before: an avatar ("Sender pictures" below), sender
  (recipients in Sent and Drafts) with the conversation's count beside it as a pill (a bare number would read as
  an unread count; Proton's and Apple's mail apps draw it so), time at the end in the desktop's clock format (GNOME's
  setting; on KDE Plasma its clock's 12 or 24-hour choice, else the region's; the system's on the Mac): the time
  today, then "Yesterday", the weekday within the week, the day, the date. Time and account label small and dim.
  Then the subject with the marks at its end, in fixed places: attachment, expiring (hourglass with the time left),
  snoozed or scheduled (clock with the time), star (maintainer, 2026-12-26); label chips (Comfortable: a line under
  the subject, 20 tall and 8 apart, the first two then "+3"; Compact: one inline at the subject's end, then "+N");
  "Not Sent" with Retry for a failed send; a clock for an action still queued. **On the Mac** (MB, seen on test VM 2,
  2026-12-31) the row is the core's measures in points (the list's head carries them, `ListMetrics`), the chips are
  pills, the sender and the time semibold while unread and the subject in full colour when unread, three-quarters
  when read; the filter and sort menu is a button in the list's header (accent-tinted while a filter or an order is
  on, the subtitle "Sorted by Sender") and ⌘L, the same words as GNOME's.
- **No preview in Comfortable and Compact**, as in Proton's apps: the preview line is Relaxed's alone (above), and a
  list never fetches a body to draw one (PRINCIPLES.md, 13).
- **Categories** (Proton's: Primary, Social, Promotions, Newsletters, Transactions, Updates), when an account uses
  them: the Inbox shows them as a switcher above the list, as Apple Mail places its own; hidden when no account uses
  them. Proton's setting decides which show. Only the Inbox has them. Free accounts have them too, on by default
  (both lab accounts, 2026-12-26).
- **Hover actions** (Spark, Gmail, Proton's web app; neither GNOME nor Mail has them; maintainer, 2026-12-28): up to
  **three buttons at the row's top right**, taking the time's place on the first line, as Gmail and Spark do: while
  they show, the first line's trailing items (the account's label and the time) are hidden by opacity, so nothing
  moves and a screen reader still reads them, and the bar has the row's own colour in each state (hovered, selected;
  light and dark) as a band over the first line, with a short fade at its leading edge so a long sender fades under it
  (maintainer, 2026-12-30). They show once the pointer has stayed on the row
  **120 ms** and hide at once when it leaves; never on keyboard focus (a person moving down the list with the arrows
  would lose the time of every row they pass, and the keys already do the acts), never on touch (a long press is
  selection). **Which three is the person's choice** (Preferences, Mail, Hover Actions: one switch for the whole
  feature, and a switch for each action, at most three on: a fourth is insensitive until one is turned off, with
  "Up to three" under it; Go To finds the page). **Their order is fixed**, left to right: Mark as Read or Unread, Star,
  Snooze, Move to…, Archive, Move to Trash, Move to Spam (Not Spam in Spam); whatever three are chosen show in that
  order, so Unread is always before Snooze and Trash after Archive. The default is Mark as Read or Unread, Archive and
  Trash. **An action that does not apply to the row is not shown at all** (not dimmed): Snooze only in the Inbox and
  only for a conversation (Proton snoozes from the Inbox alone, and a snoozed conversation comes back to the Inbox by
  design), no Archive in Archive, no Trash in Trash; the rest keep the fixed order, so fewer buttons can show in some
  places. The hover actions are mainly for the Inbox. Tooltips name the action and its key. Each button **acts on that
  one row**, never the selection even inside a multi-selection, as its key would, with the toast and Ctrl+Z the key
  gives; it never selects or opens the row and never marks it read. If the row is the one being read, the row After
  Archiving or Deleting names is followed as the keys do; otherwise the selection is left as it is. **Move to…** opens
  the Go To bar narrowed to Move (the same picker as Ctrl+Shift+M, "Move to… and Label As… are searchable pickers"),
  acting on the hovered row only. As that row is not selected, the bar names what Enter will move in its title and its
  placeholder ("Move “Lunch on Friday” to…"), which passes Go To's test: from what is on the screen, the person can
  tell exactly what Enter will do, without remembering anything done earlier in the list. Escape leaves with nothing
  moved and the focus on the list. **Snooze** opens its times the same way, naming the row. The order, the default
  and which actions apply belong to the core (`cera_core::hover`), which the Mac reads; GNOME draws them.
- **The row being read keeps the selection when it moves** (a new message in its conversation, a conversation read
  under Unread First, a reply sent from Sent or All Mail): the pane, a narrow window's page and an inline reply being
  typed stay as they are, and the keyboard's focus goes with the row if it was in the list. A row that leaves the list
  (archived, deleted, filtered out) is not selected again.
- **A list made anew keeps the conversation** (2026-12-27): the same mailbox listed again (a filter or the sort
  changed, Show Sender Images toggled) leaves the conversation in its pane and, in the new list's first answer, selects
  its row and scrolls to it. If the row is not in the answer (filtered out) the pane says "No Message Selected" as when
  nothing is selected. Another mailbox, or search results, empty the pane as before.
- **A merged list shows within 1.5 s** (2026-12-28, review-mail-robustness.md, P2): rows show only once no account
  could still bring one above them, but an account that has brought nothing after 1.5 s holds the others back no
  more: their rows show, a line under the list names the late account ("Still loading the mail of …"), and its rows
  come in where they belong when they come, never taking a row shown away.
- **Several selected:** the conversation pane says "3 Messages Selected" ("3 Conversations Selected" for conversations)
  with the actions for all (`cera_core::mail_window::several_selected`; built on GNOME 2026-12-31): Mark as Read or
  Unread, Star or Unstar, Move To…, Label As…, Snooze or Unsnooze, Move to Spam or Not Spam, Archive, Move to Trash and
  Delete Forever, each the row context menu's entry of the same name and key, a button in a column under the words. On the Mac (MB2) the core sends the title and the actions with the selection's reply (`Selection.several`) and the detail pane draws them; a button runs its command on the rows selected.
- **Every delete is marked red** (the maintainer, 2027-01-02, D-0135: "moving to trash is a delete function too, but
  can be undone, but i would expect it to be red too (with red i mean, the button, on hover, the text, the icon,
  whatever fits the design)"): the control of each act that deletes (Move to Trash, Delete, Delete Forever, Remove,
  Discard), in every window, as Discard Draft's is: on GNOME grey at rest and libadwaita's destructive red on hover
  and keyboard focus; on the Mac in the menu's destructive style in the menu bar and context menus, a swipe action
  red, a toolbar item as Apple's Mail draws it. Which acts delete is the core's (`cera_core::deleting`). A question's red button is another
  thing: it says the act cannot be undone, so Move to Trash, undone from its toast, asks none. **Built on GNOME 2027-01-02
  (W31P2):** the list's hover buttons, the header bar's and the selection bar's Move to Trash, Calendar's Delete,
  Remove and Remove Time buttons and Contacts' Delete, Remove Key and Remove from Group buttons are grey at rest and red
  on hover and keyboard focus (`button.cera-discard`); a GTK menu item cannot be coloured, so the menus keep the order
  (the destructive last, in a group of its own) and no red.
- **Context menu:** rows have the selection's commands in sections, in the message's one order, ordered for a menu
  (maintainer, 2026-12-29: a menu opens at the pointer, so its top costs least; the frequent first, the destructive
  last in a group of its own, as GNOME's and Apple's guidelines and Files, Finder and Thunderbird have it): **Open in
  New Window** (Ctrl+O; built on GNOME 2026-12-28, "Viewer windows" below, offered where one conversation or message
  is selected that is not a draft or a scheduled message); Reply, Reply All, Forward, Forward as Attachment; Mark as
  Read or Unread, Star or Unstar; Move to…, Label As…, Snooze… (Unsnooze in Snoozed); New Event from Message…; Move
  to Spam or Not Spam, Block Sender…, Report Phishing…, Unsubscribe ("I do not want this sender"); Archive, Move to
  Trash, the two ways of "done with this", together at the end; and where it applies (Trash, Spam, Drafts and Sent,
  as Proton's web app offers its Delete, asking first) Delete Forever… last of all. Each where it applies: Archive is not offered in Archive, nor Move to Trash in Trash (a draft listed in Trash too: it is deleted forever, not moved), and both are off there in the menu bar and by key (2026-12-30). Opened by a right click, the Menu key or Shift+F10. A right click on
  an unselected row selects it alone first. A right click never marks mail read.
- **On GNOME:** unread is bold on the sender and the time, no dot (GNOME's mail and chat apps, Vox Nubis). **Touch
  selection has no check buttons** (maintainer, 2026-12-28; a checkbox column is the same kind of mode-in-a-list the
  Go To rules forbid, and libadwaita's selection colour says "selected" without one): a long press on a row enters
  selection mode and selects it; taps then add and remove rows, which take the accent selection colour; the header
  says "3 Selected" with Cancel, and a bottom bar carries the actions for them (Archive, Move to Trash, Mark as Read
  or Unread, Move to…); Escape and Cancel leave it. With the pointer nothing changes: click, Ctrl and Shift click,
  Ctrl+A. No swipes: GTK lists have no swipe-action pattern.
- **On the Mac:** unread is semibold with Mail's blue dot. Mail's two-finger swipes (right: read or unread; left:
  archive or trash; chosen in Settings; never deletes for good).
- **On the Mac, the list's toolbar and states (the revamp, D-0049, 2027-01-01):** Filter
  (`line.3.horizontal.decrease`, tinted while the list is shaped) and New Message (`square.and.pencil`) sit over the
  list, as Apple's Mail places New Message; New Message takes files dropped on it, a new message with them attached.
  An empty, held or loading list is the shared states' view over the list (the system's empty view, its title and
  words the core's), never a row in it; a search with no results in one mailbox offers Search All Mailboxes there
  (`NoteLine::offers`, the act `search-all-mailboxes`). The rows' context menu leaves out what does not apply and
  shows no keys (Apple's Context menus page), while the menu bar dims the same items; Reply, Reply All, Forward and
  Forward as Attachment are in it for one row, as in the Message menu. Built (the maintainer, 2027-01-01, D-0067,
  W21P1; the core's `mail_window::MAC_ROW_MENU`, the Mac's alone, GNOME's menu keeps the one order): the menu has
  Snooze where Proton snoozes (a conversation in the Inbox or Snoozed), and orders the frequent first: Open in New
  Window; Reply, Reply All, Forward, Forward as Attachment; Archive, Trash, Snooze; Mark as Unread, Star; Move To,
  Label As; Move to Spam, Block Sender, Report Phishing; New Event from Message; Delete Forever… last. Delete Forever… asks first in
  the core's words (`MenuItem::confirm`, "Delete Forever?"), from the context menu, the Message menu, the pane for
  several, a message's own menu, a viewer's menu and Go To, which hands it to the window to ask.

### Sender pictures

Who sent a message, at a glance, for big companies and small ones alike (maintainer, 2026-12-26). The picture is the
first of these that the rules below allow:

1. **The contact's photo**, when a contact with that exact address has one: the person's own data at Proton, and the
   way to fix any sender, since it shows in Proton's apps too. It is read from this computer's store, never fetched
   for a row: a photo in the card in any form a card holds it (vCard 4's `data:` URI, as Proton's web app writes it
   with its comma escaped too, vCard 3's inline base64), and
   one the card gives as a web address once the contacts' fill has fetched it through Proton's proxy (The Contacts
   window, "Pictures on the web", maintainer, 2026-12-29). A row drawn before the card or its photo reached the store
   is drawn again once the contacts change (a contact's event, the contacts' fill, a picture on the web kept), so a
   photo shows without restarting Cera, and one removed goes. With several accounts open the picture comes from the
   same contact as the name does ("A person's name"): the mail's own account's card first, then the other open
   accounts' in their order, the first account with a card for the address deciding, so a contact saved in one account
   gives the sender its photo on the other account's copies of the mail too, and one person looks the same on every
   row of the merged Inbox (maintainer, 2026-12-29). A card with no photo gives none, whatever another account's card
   has. Mail that failed its check gets no contact's photo, in whichever account the card is. Read from the stores, no
   request.
2. **Proton's logo** (its logo service, BIMI among its sources), with a **verified mark** on the avatar's corner: the
   one picture Proton vouches for.
3. **The sender's own picture from Gravatar and Libravatar**, strictly opt-in (the maintainer's decision,
   2026-12-29): Preferences, Privacy and Security, Sender Pictures, "Pictures From Gravatar and Libravatar", off until
   turned on, its subtitle saying the cost: "A sender's own picture, where they keep one. Cera sends a hash of each
   sender's address to Libravatar, which asks Gravatar too, so the service can tell whom you correspond with." Never
   for an address at one of Proton's own domains (proton.me, pm.me, protonmail.com and the like, and Proton's
   aliases), where none is kept. No other service that finds pictures or profiles of people, in any form (the
   maintainer, 2026-12-29).
4. **Cera's registry**, a curated set shipped with the app, keyed by domain: prepared, empty until it is built (after
   the basics).
5. **The domain's website icon**, so small companies one knows have theirs too: the icon the company's home page
   declares (the maintainer's decision, 2026-12-29), as "Fetching" says below. Preferences, Privacy and Security,
   Sender Pictures, "Website Icons", on by default, its subtitle saying what it asks: "The icon of a sender you know,
   from their website. Cera asks the sender's own website, and DuckDuckGo through Proton when the website refuses."
   Turned off, no website and no DuckDuckGo is asked, and what was kept is removed.
6. **Initials**, in libadwaita's colours. One rule for every avatar (the list, a message's head, Contacts, the
   sidebar's accounts; `cera_core::initials`): the first letter of the name's first word and of its last, after what
   is in brackets, a title before the name ("Dr.") and the degrees and suffixes after it ("Jakob Hviid, PhD", "John
   Smith Jr.") are left out, so "Jakob Hviid, PhD" is JH in the head as in the list (maintainer's report,
   2026-12-29). A degree that is also a surname ("Do", "Ma") goes only after a comma.

The rules, since a picture that vouches for an identity nobody checked helps phishing. A picture says two things:
that the mail comes from its domain, which Proton checks (DMARC), and that the domain is the company one thinks,
which only a certificate (Proton's logo) or one's own history with it shows. So:

1. **Authenticated or nothing.** Any picture but initials needs the message to have passed its domain's DMARC check
   (or to be Proton-to-Proton mail, or the account's own sent mail, which Proton marks sent and no one outside can),
   and Proton not to have marked it phishing or spam.
2. **Website icons, the registry and pictures from Gravatar and Libravatar only for senders one knows:** someone at
   the domain is a contact, one has written to it, or it mailed one earlier (outside Spam). A company's first message
   shows initials, its later ones its icon. A new domain never gets a picture, however good the icon it copied. A
   picture from Gravatar or Libravatar is whatever the address's holder chose, so at a shared mail provider (rule 5),
   whose domain says nothing, the address itself must be one one knows: a contact has it, one wrote to it, or it
   mailed one earlier with its check passed, outside Spam, as this computer holds that mail. A first message from a
   Gmail address shows initials, its later ones the sender's picture.
3. **A lookalike gets a warning, never a picture:** a domain one does not know that passes itself off as one one
   knows or one with a verified logo. It is held against those alone, never a list of popular sites, by four tests
   taken from prior work (Chromium's lookalike checks, Unicode's UTS #39, dnstwist's permutations, the studies of
   names with words added; `docs/design/review-lookalikes.md`):
   - its name reads the same with lookalike letters (`paypa1.com`, `pаypal.com` with a Cyrillic а, `rnicrosoft.com`);
   - it writes the known domain in front of its own (`paypal.com.evil.net`; with hyphens or run together,
     `paypal-com.evil.net`, `paypalcom.net`, for names of five letters or more);
   - its name is one character from a known name, both of five letters or more (`paypall.com`, `pyapal.com`), or
     the known name with a hyphen or a dot put in (`pay-pal.com`, `pay.pal.com`);
   - a known name of five letters or more with a word that asks for a password or money, with or without a hyphen
     (`paypal-login.com`, `securepaypal.com`, `paypal.secure-login.net`).

   A name with any other word added is a company of its own (`domain-name.com` is not `name.com`,
   `paypal-community.com` is PayPal's), and so are the shared mail providers (`mail.com` is not `gmail.com`) and the
   same name under another suffix (`paypal.de`: no picture, being unknown, but no warning either). Mail whose domain
   had no check is told too, from what Cera keeps alone, with nothing asked of Proton. The conversation says "This
   looks like paypal.com, but is not." and why, in one more sentence: "Some of its letters only look the same.",
   "Its name differs by a single character.", "It adds “login” to the name." or "Its address is at evil.net, with
   paypal.com written in front." (Maintainer asked for a robust check, 2026-12-27, after `domain-name.com` was taken
   for `name.com`.)
4. **Only the verified logo is marked.** Website icons, registry icons, pictures from Gravatar and Libravatar and
   contact photos show plainly. The lock and
   Proton's verdict stay the trust signals; the picture never replaces the address.
5. **Shared mail providers never give a domain icon** (gmail.com, outlook.com, Proton's own domains and aliases and the
   like): their
   senders are millions of people. A sender's own picture from Gravatar and Libravatar is the address's, not the
   domain's, and may show (rule 2).
6. **The display name counts for nothing.** "PayPal <x@random.com>" is judged by random.com alone.
7. **A domain is its organisation:** `mail.shop.dk` is `shop.dk`, by the public list of domain suffixes (so
   `amazon.co.uk` is one).
8. **A picture that would vanish gets a plate** (maintainer, 2026-12-28, after GitHub's black octocat on a transparent
   ground was lost on the dark list). Any picture with a transparent ground (less than 85 per cent opaque on average)
   is measured against the ground it sits on at rest, a list row's or a message card's: the mean luminance of its
   opaque pixels, each weighted by its opacity, against the ground's. Under 3:1 (WCAG's floor for what is not text),
   the picture is drawn on a plate filling the avatar: white behind a dark logo, a dark grey behind a light one,
   whichever the logo stands out on better. A picture with enough contrast at rest, or a solid one (a photo, an icon
   on its own square), is drawn as it is, in every state: a hovered or selected row is not asked, so a mid-tone brand
   colour such as a blue keeps no plate, its contrast a little lower while hovered. One plate decision for a picture
   and a style, so a row does not change as the pointer crosses it; chosen again when the style turns light or dark.
   It is drawn from the picture already kept, asking nothing of Proton, and everywhere a sender's picture shows (the
   list and the conversation's headers; Go To and notifications show none). The maths is the core's
   (`cera_core::picture_contrast`).

Fetching: a row never asks anything; it draws what is kept. Proton's logos come through Proton, kept for the process.
Website icons are fetched by their own step, a few domains at a time in the background, two seconds apart, not on a
metered network, never when a message opens or arrives: the domains of the account's own addresses, of the authenticated senders one
knows among the newest mail, and of every other domain a row found known, however old its mail (a monthly bill's
sender), once per domain, the icon kept a month and "none" a week, the same for every sender of the domain. They are asked from the person's computer, since Proton's image proxy answers no page, only pictures,
and a company declares its icon only in its page (seen 2026-12-29 on every site in the report: Shopify's and
other shops' icons sit on their own content servers). What is asked is fixed by the domain, never by the message:
the organisation's domain, then `www.`, `shop.` and `store.` under it, never the sender's own host, which could be
made per recipient and act as a read receipt. Only the page's head is read (at most 256 KB, ten seconds, no scripts),
its declared icons taken the largest square first (`icon`, `apple-touch-icon`, `shortcut icon`; no SVG), wherever
they live, and `/favicon.ico` when it declares none. Where the site refuses (401, 403, 429, 503: bot protection) or
gives no icon, or no host of the domain answers at all, DuckDuckGo's icon service is asked for the domain, through
Proton's image proxy, so DuckDuckGo sees Proton and not the computer; offline, nothing is kept and the next fill asks
again. A "none" an earlier version kept, by rules since changed, is searched once more. Pictures from Gravatar and Libravatar are asked from the person's computer too, once
they turn them on, and only of Libravatar's own server (`seccdn.libravatar.org`), which answers from Gravatar
itself where it has none, so Gravatar never sees the computer; never of a server the sender's domain names for
itself (Libravatar's federation), which would be the sender learning who received its mail. Asked by their own step,
never when a row shows: a few at a time in the background, two seconds apart, for the senders of the newest mail on
this computer that the rules give one, once per address, the answer (a picture, or none) kept for a month; turning
the switch off stops all asking and removes what was fetched (`cera_core::avatars`). Proton's "hide sender images"
setting (Show Sender Images in Reading) turns off every picture but contact photos, at once, Proton's logos,
website icons and pictures from Gravatar and Libravatar included. Whether one
knows a domain is answered from the contacts, then from the mail on this computer (earlier mail from it that passed
its check, outside Spam, or mail one sent to it), and only then from two small questions to Proton (whether one wrote
to it, and its newest messages before this one: the newest, since a company that has mailed one for years may have
mailed before it had a DMARC record, its oldest mail passing no check; the maintainer's report on EWII, 2026-12-29),
kept on this computer and asked again at most daily while the answer is no; a "no" found by an earlier version's
rules is asked once more. All of it is a cache that can be built again (ARCHITECTURE.md, "What Cera may keep
itself"). Why a sender shows initials is said by `cera-dev why-picture`, and in the log at debug level
(`CERA_LOG=info,cera_core::senders=debug,cera_core::site_icons=debug`), by the organisation's domain, never the
address.

### The conversation

- **Order:** the newest at the top (maintainer, 2026-12-26; Apple Mail's default, Outlook's too), the view starting
  there; the newest and the newest unread messages open, five at most, read ones folded to one line, a long thread's
  middle folded to "5 more messages". Reading's "Show Newest Message at the Top" ("Settings and Preferences"), on by default; off
  gives Proton's order, oldest at the top, the view going to the first unread.
  Conversation or single-message mode follows Proton's setting (conversations by default); Drafts, Sent, Scheduled and
  Outbox always list single messages, as Proton's apps do, so Move to Trash on a reply's draft or a reply in Sent moves
  that message alone, never the conversation it belongs to (2026-12-29).
- **It follows the store, in place** (2026-12-27): a message that arrives while the conversation is open is added at
  the newest end (the top, or the foot with Show Newest Message at the Top off), folded, outlined in the accent for a
  moment and not drawn over what is being read: with the view scrolled away from the top, the cards below do not move
  under the eye. A message read, unread, starred or unstarred elsewhere changes its marks (below) and nothing else; a
  message deleted loses its card. Nothing is read again that is shown already, so an open body, the focus, the scroll
  and an inline reply being typed stay. A draft the person is writing inline, or saved from another window, never
  appears as a message. None of this asks Proton anything: the pane reads the store, which Proton's events keep
  current.
- **A conversation shows the messages of its place** (2026-12-29, as Proton's web app's conversation view): read
  outside Trash it leaves out its messages in Trash, read in Trash it shows only those, and All Mail, a search's result
  and a message opened alone show them all. Where it leaves some out a line above it says "This conversation has
  messages in Trash" (in Trash, "This conversation has messages outside Trash") with **Show Messages**, which puts
  them in their places by time, and then Hide Messages. A conversation with none to show where it is read shows them
  all. A message come back (a move to Trash undone) goes in its place by time too, not lit as one that arrived. Read
  from the store, asking Proton nothing.
- **A message is read as it is read** (2026-12-29): each message whose body shows is marked read at Proton once it has
  shown for Mark Messages as Read's delay (After 3 Seconds, the default; When Opened at once; Manually never), if it
  still shows then. One passed over within the delay (the arrow keys in the list, Go To's Next Message), folded, or out
  of sight stays unread; one unfolded later, or one that arrived while the conversation is open, is read the same way
  once the person opens it, and the unread ones behind "12 more unread messages" stay unread until opened, as Proton's
  web app marks each message read as its body loads. The conversation opened again as Preferences change, or put back
  at a start, marks nothing read by opening, so a message marked unread stays so. Which are unread is the store's at
  that moment, so a message read already asks Proton nothing; those due together go in one request.
- **A long thread opens a few messages, not all** (2026-12-27). The newest message opens, and with it the four newest
  unread ones; the unread ones left, if any, stay folded (each keeps its dot) behind one row, "12 more unread
  messages", in the column where the first of them is; one click opens them all, and the row goes. Every open
  message is a body fetched from Proton where the store lacks it, so a mailing-list thread of sixty unread messages
  asks for five bodies, not sixty, and for the rest only when the person opens them: a click on a head opens that one,
  the row all that were folded. A conversation reads its bodies four at a time, and a pane closed before a body's turn
  asks for nothing. A message's web view is made when its card comes within one screen of what is shown; until then
  the card holds the body's height (the one it was measured at, or a guess), so nothing moves as the views are made.
- **A body that cannot be decrypted** (a key the account lacks, a damaged message) opens like any other: the head and
  the actions as usual, "This message could not be decrypted: Cera does not have the key it was sealed with. What shows
  is the text as Proton has it." first among the notices, and under it the encrypted text as plain text (2026-12-27;
  Proton's apps show the same under their banner). Never a bare error, and never the SDK's own words.
- **A body that crashes WebKit** on the CPU leaves its card with a line in the body's place, "This message could not
  be shown." and **Try Again**, which loads it once more, offered in Go To and the "…" menu as "Open the Message
  Again", as after a body that failed to open (2026-12-29). If it crashes again the line says "This message could not
  be shown, and trying again did not help." with nothing to press. The head and the actions stay; the log names the
  message's local ID, never its content. A crash on the GPU (an opt-in) moves the run to the CPU and loads the body
  again, as before.
- **A conversation deleted elsewhere says so:** the pane keeps what was read, with a banner over it, "This
  conversation was deleted at Proton, or from another device. What shows is what was here.", Back to the List on it,
  and an inline reply being typed stays where it is. Opened after the deletion (a notification, Show in Mail, an old
  search result) the pane is a page, "This Conversation Was Deleted" (a message alone, "This Message Was Deleted"),
  with Back to the List; never an ID ("no thread 123"), never an empty pane. Its row leaving the list does not clear
  the pane; Back to the List does, and shows the list on a narrow window. A conversation merely moved elsewhere still
  exists, so the pane stays as it is; the row leaving the list clears the pane as before.
- **On the Mac, to be changed as Apple Mail's** (the maintainer, 2027-01-02, D-0147: "i do think this is what i wanted", "147 approved"): Get Mail and New Message in a capsule at the content's
  start (New Message no longer over the list), Move to Spam beside Archive and Trash in the default group, and no
  person inspector's button (the pane goes, "The person pane"). The rest of this paragraph is as built.
- **On the Mac, the conversation's toolbar (the revamp, D-0049, 2027-01-01):** three groups at the trailing end, each
  a capsule of its own (Reply, Reply All, Forward; Archive, Trash; Move To, Label As, Snooze), then the search field
  and the person inspector's button, as Apple's Toolbars page asks (three groups at most, search and the inspector at
  the trailing edge). The steps to the previous and next message are in the View menu on their keys, not the toolbar.
  Built (the maintainer, 2027-01-01, D-0067, W21P1): the toolbar is customizable (View ▸ Customize Toolbar…,
  `toolbar(id:)`), the three groups its default, with Star, Mark as Unread, Move to Spam, Print and the previous and next
  steps offered (the core's `toolbar-offered` row, `viewer-toolbar-offered` for a viewer, which has no steps; a verb
  with its opposite is one item showing the one that applies).
  No message selected is the system's empty view, "No Message Selected".
- **Actions over the conversation:** Reply (with Reply All, Forward, Forward as Attachment), Archive, Trash, Move to,
  Label As, Snooze (Proton's times as the day allows: Tomorrow, Later This Week, This Weekend, Next Week; Custom… on
  a paid plan; in conversation mode only, as Proton's SDK offers it), and the rest in menus: Mark as Unread,
  Star, Move to Spam, Block Sender…, Report Phishing…, Unsubscribe, Print…, Show Headers, Show Original, Save as
  File…, New Event from Message…, Open in New Window, Delete.
- **Viewer windows** (built on GNOME, 2026-12-28): **Open in New Window** (Ctrl+O, ⌘O; the conversation's menu, the
  row's context menu, Go To) opens the conversation shown in a window of its own, titled by its subject, and as many
  as are asked for open, each beside the Mail window, which goes on to other mail. The viewer is the reading pane in a
  window: the same conversation (cards, bodies, attachments, the person popover, message tools), a header with Reply
  (and Reply All, Forward, Forward as Attachment on its arrow, as Preferences' Default Reply puts them; the replies
  are the inline ones, or composer windows with Reply in a New Window), the conversation's buttons for Archive, Move
  to Trash, Move to…, Label As… and Snooze, and a "…" menu with the same sections as the conversation's menu (the replies,
  the marks, Move to…, Label As…, Snooze…, the message's own tools, the text size, Move to Spam, Block Sender…,
  Unsubscribe, Archive, Move to Trash; no steps, which need a list).
  **Inside a viewer** the commands, their keys and their words are the Mail window's, over the one message it shows
  (`cera_core::commands`, one table; the viewer's rows are `VIEWER_COMMANDS`): Archive (Ctrl+E), Move to Trash, Move to
  Spam, Mark as Read or Unread (Ctrl+U), Star (Ctrl+D), Move to… (Ctrl+Shift+M), Label As… (Ctrl+B), Snooze… (Ctrl+H),
  Delete Forever…, Reply, the answers, and Undo (Ctrl+Z, and the toast's Undo): every change is in the store at once
  and sent by the queue, costs the requests the same act costs in the Mail window, and is taken back by the viewer's
  own Ctrl+Z, honest by the same rules ("The triage flow"; the viewer's Undo is its own, not the Mail window's).
  **Go To** (Ctrl+K) in a viewer is the one list ("What Go To is for, and its rules", "One list, everywhere", 2026-12-28)
  with its message in view: what is done to it first (its actions in the message's one order, with the keys, and its
  sender, whose actions open in place), typing finding "Move to Receipts", "Label As Travel" and the rest, then the
  places, people, events, the app's commands and the settings as every window has them (a place goes there in the Mail
  window); what needs a list (the filter, the steps) is not offered. **Search's keys** (Ctrl+Shift+K, Ctrl+Alt+F) hand over to
  the Mail window: it is raised with its search field focused and what Go To had typed in it (rule 11), and a search
  from Go To's last row is run there. The filter and the steps between messages (Alt+Down, Alt+Up) are off in a viewer.
  **A viewer says where its message went:** moved by the person or another device, it stays (the message still exists,
  and a conversation moved elsewhere is not deleted) with a banner under the header, "This conversation is now in
  Archive." (a message: "This message is now in Archive."), read from the store; put back (Undo, or elsewhere) the
  banner goes. The commands then act from where it is now: Archive is not offered in Archive. Deleted at Proton or on
  another device, it says what the Mail window's pane says ("This conversation was deleted at Proton, or from another
  device. What shows is what was here."), its commands go off, and the one button on it is **Close** (there is no list
  to go back to). **Next or Previous after triage:** After Archiving or Deleting is the Mail window's list's rule
  (select the next row), and a viewer has no list, so it stays on its message with the banner; closing is Ctrl+W.
  A viewer reads the store as the pane does and asks Proton for nothing more than the pane does (marking read follows
  Preferences' Mark Messages as Read). It closes when its account signs out; its size is kept as one for all viewers
  and it is not opened again at the next start ("The three windows"). On the Mac the viewers are `WindowGroup` windows
  that tab ("Prefer tabs"). **New Viewer Window** (Ctrl+Alt+N, ⌥⌘N; Mail's main menu and Go To) opens a second whole
  Mail window on the same mailboxes (the Mac's name for it, Mail.app's File ▸ New Viewer Window): its own places,
  list, selection and conversation, at the size viewers are kept at, any number, reading the store as the first does
  (no request more than the first window's own); it is not opened again at the next start. It is the Mail window's
  keys and menus in full, so a person can look at the Inbox in one and a folder in the other. Flatpak impact: none.
  **On the Mac** (built 2027-01-01): Return on the one row selected opens it in a viewer window, as a double click
  and ⌘O do (a draft's in its composer); the viewer's Reply, Reply All and Forward are the inline ones, as the
  pane's, with Pop Out, and its Message menu and toolbar are on or dimmed as the core says for its one message
  (`ToCore::Select` on its view). The search field is the app's one: its suggestions and results show in the Mail window
  in front.
- **The sender and the clock** (built on GNOME, 2026-12-27; Proton's requests, one each):
  - **Snooze…** (Ctrl+H, the alarm button, the menu, Go To) opens the picker on Go To's engine, "Snooze until":
    Proton's times as the day allows, each with its date ("Snooze Until Tomorrow", "Mon 28 December, 09:00"), and
    **Custom…** on a paid plan. **A time typed in its field is read as a time, in English and Danish together**
    (typed times, built on GNOME 2026-12-31, docs/design/typed-times.md; the reader is `cera_calendar::typed`, the
    rows and words `cera_core::times` and `cera_core::snoozing::Level`, the same on the Mac): `fri 14`, `2 hours`,
    `3 days at 10`, `2027-01-01 14:00`, `9am`, `i morgen`, `halv 3`. Every reading is a row saying the whole moment
    ("Snooze Until Fri 1 January, 14:00", "In 2 days" under it), the likeliest first and highlighted, so `9` is
    09:00 tomorrow, 21:00 today and the 9th as three rows and Return does the highlighted one; a reading that is one of
    Proton's times is Proton's row, once. Return snoozes until the moment the row shows, never the text read again. On
    a free plan only Proton's own times are offered, reached by any words that mean them (`friday` is Later This
    Week); another time typed is one dimmed row, "Needs a paid Proton plan", and Return does nothing on
    it. A time that has passed, or is under two minutes ahead, is one dimmed row saying so. Text read as nothing gives
    no row and one dim line under the field ("Not read as a time. Try “fri 14”, “2 hours” or “3/1 9:00”."), which
    takes no Return. **Custom…** opens the dialog with a calendar, a time and a field of its own to type a time in
    (the same reader), what the time means said under it, the button off until Proton would take it. **`snooze fri
    14`** typed whole at Go To's top level (`udsæt fredag 14`) shows the same rows first, with Snooze… for the
    selection; a bare `fri 14` there is a search and nothing else. It applies to the Inbox and Snoozed only, in
    conversation mode, and is one request for any number selected, and typing asks Proton nothing. Toast
    "Conversation snoozed until Mon 28 December, 09:00" with Undo; **Unsnooze** is in the Snoozed place and its Undo is
    the snooze's.
  - **Block Sender…** asks first ("Block This Sender?": Proton deletes what the address sends from now on, before it
    reaches any mailbox; mail already here stays) and blocks the newest message's sender; toast with Undo, which
    unblocks. **Report Phishing…** asks first, says the message is sent to Proton and cannot be undone, moves it to
    Spam and reports it. **Unsubscribe** shows only where the message's list can be left by a web link (a list with
    a mail address alone gives no button); it says "Unsubscribing…" and the notice changes when Proton has marked it. The notice reads "This message is from a mailing list" with the
    button, then "Unsubscribed from this mailing list".
  - **Undo** is the one Undo: Block Sender's (Unblock) and Snooze's (Unsnooze) are kept with Mail's other changes, for
    ten minutes and by the same rule: the store is asked first, and if the conversation was moved out of Snoozed
    elsewhere, or the address unblocked elsewhere, nothing is done and a toast says why ("Not undone: the conversation
    was moved elsewhere since", "Not undone: ana@example.com was unblocked elsewhere since").
  - **Not Spam**, the notice's button on a message in Spam or with Proton's spam verdict, moves it to the Inbox and
    tells Proton it is not spam, which also allows the sender from now on (the toast says so).
  - **Preferences, an account's page, Mail Rules, Blocked Senders**: the addresses the account has blocked, **Unblock** on
    each (a toast, no ask); a domain blocked at Proton's web app is listed and lifted there; "No blocked senders" when
    empty. Go To finds it as a setting: one row with one account, one row for each with several, its second line naming the
    account ("Accounts · Work · Blocked Senders · Proton"), and Enter opens that account's list. The list is read from the store: the page asks Proton nothing.
  - **Go To** has Snooze…, Unsnooze, Block Sender…, Report Phishing… and Unsubscribe as commands where they apply;
    Block Sender… and Report Phishing… ask first, so Go To shows them only once something is typed.
- **A message's head:** avatar, sender's name (opens the person popover) with the address dim, recipients folded to
  "to me and 3 others" (on GNOME the first three by name, each opening it, then "and N more"), date (on GNOME with a
  dot before it while the message is unread and a star while it is starred, changing in place), label chips (× to remove), the account label when merged, and one line of marks:
  - **the lock**, always present, its form and words from the core: "End-to-end encrypted", "End-to-end encrypted and
    signed by the sender", "Encrypted with PGP", "Stored with zero-access encryption" (sent to Proton unencrypted),
    "Signature could not be verified". Its popover shows the sender's key fingerprint and Trust This Key for PGP
    senders, as Proton's web app does. Proton's colours kept so a Proton user recognises them; shape and words
    carry the meaning (`cera_core::lock`; built on GNOME 2026-12-31: the lock sits with the shield and the background's
    switch, read once the body shows, as the SDK builds it from the body, so a folded message fetches nothing; Trust This
    Key pins the key a lookup finds in the sender's contact, or in a contact it makes, with an Undo toast that takes it
    back; offered only for a sender of PGP whose key is not pinned, never for the person's own address);
  - **the Proton badge** (beside the sender's name on GNOME) for verified mail from Proton; **the shield** with trackers removed and links cleaned, its
    popover listing them. On GNOME (built 2026-12-29) it sits beside the background's switch once the body shows, as
    Proton's web app shows it: filled with the number of trackers blocked and links cleaned beside it while Block Email
    Trackers is on, empty while it is off. Its popover has Proton's words ("We protected you from 3 trackers", "No
    trackers found", "Protect yourself from trackers") and two rows that unfold, "2 trackers blocked" (each company
    with the addresses of its pictures) and "1 link cleaned" (each link as it opens now, with what it was and Copy);
    with the protection off, Block Email Trackers… opens that setting in Preferences. Show Trackers and Cleaned Links
    in the "…" menu and Go To opens it. It is read from the store, which the SDK's tracker service fills as the body
    opens, and follows it there: the shield asks Proton nothing.
- **Notices between head and body,** one line each with its button, in this order: Proton's phishing
  or spam verdict (Not Spam); "Expires on 2 January at 14:00"; "Remote content is blocked" (Load, fetched through
  Proton's proxy, each picture once a run: kept in memory, a body shown again asks nothing); Unsubscribe where the message offers one (the button leaves the list; when it is done, "Unsubscribed from this mailing list"). Never a yellow banner.
  **A read receipt asked for** (the maintainer, 2027-01-01, D-0058; built 2027-01-02): a received message that asks
  for one (`Disposition-Notification-To`, not one the person sent) shows a notice after Unsubscribe, "The sender has
  asked for a read receipt", with Send Read Receipt, on GNOME and the Mac; the receipt is sent only on that press,
  never by itself, one request (`POST mail/v4/messages/{ID}/receipt`, as Proton's web app sends it, counted in
  `tests/core/requests.rs`), and the notice then says "Read receipt sent", as it does once Proton has marked the
  message. Reading the notice asks nothing (`cera_core::read_receipt`). The other half of the composer's Request Read
  Receipt. Flatpak impact: none.
  **A notice with a button is never left out**: those without one (Expires, Auto-deleted, the sender not verified)
  fill what is left of three lines, so Spam, a failed check and Auto-deleted never take Load away. Remote content and
  pictures both hidden are one line, "Remote content and pictures in this message are hidden", with Load and Show.
  What the notices' buttons do is in the message's "…" menu (Load Remote Content, Show Pictures in the Message, beside
  Show Headers) and in Go To too ("Moving between the areas").
- **An invitation** shows a calendar card above the body ("Moving between the windows", 2), read when the
  conversation opens; a body shown again (Load, Show Quoted Text, the background's switcher) shows the card as it was
  read, with any answer given from it, asking Proton nothing. **Answering leaves the card where it is, and the focus
  on it** (the events flow review, D10; built on GNOME 2026-12-31): the answer's own reply joins the thread a moment
  later, above the card in the newest-first order, and the pane then keeps what is read where it is, as it does for
  a pane scrolled down (a card in the middle of being answered counts as work in a body, from the choice until 20 s
  after the answer went), so the card does not move down by the reply's height; the answer's toggle keeps the focus
  through the card's redrawing. Tested: `keeps_its_place`, `working_in_a_body` (`conversation.rs`).
- **A message that is an invitation names its event** (the review's R12; built on GNOME 2026-12-31): Proton's subject
  is the same for every invitation ("Invitation for an event starting on Monday, December 28th, 2026 at 10:00 AM
  (GMT+01:00)", and "Update for…", "Cancellation of…", "Re: Invitation for…" for an answer). A list row says
  **"Invitation · Thu 14:00 · Design sync"** (the kind, then the time, then the title, so a narrow list cuts the
  title and not the time; "Updated", "Cancelled", "Answer" the others), and the row's accessible name says it too. The
  event is found in the person's own calendars on this computer by the subject's time and the sender (the organiser;
  for an answer, an attendee), never from the message's `invite.ics`, which is an encrypted attachment not kept until
  the message is opened; two events that fit name nothing (the subject stays Proton's). It asks Proton nothing
  (`cera_core::invite_names`; `naming_an_invitations_mail_asks_nothing`). The time is said short and near ("Today
  14:00", "Tomorrow 14:00", "Thu 14:00" within a week, "Sat 20 Jun, 14:00", with the year in another year; an all-day
  event no clock). A row is named when the list shows it, and again after a minute if its event was not known yet.
- **The body** in the platform's web view, JavaScript off, no network, Cera's scheme for inline pictures; quoted text
  folded, Show Quoted Text under the body showing it and Hide Quoted Text folding it again (in the "…" menu and Go To
  too). **Message text zoom** changes only the body, never the list, the headers or the window. It offers 50%, 67%,
  80%, 90%, 100%, 110%, 120%, 133%, 150%, 170%, 200%, 240% and 300%. Ctrl+plus or Ctrl+equal, and ⌘+, zoom in;
  Ctrl+minus and ⌘− zoom out; Ctrl+0 and ⌘0 restore 100% ("Actual Size"). The conversation's "…" menu has a
  "− 100% +" row: minus, the current percentage as a reset button, and plus, each with its key in the tooltip.
  Preferences, Mail, Reading has **Message Text Size** with the same steps. The choice is kept on this computer and
  applies at once to bodies already shown and to bodies opened later, with no request to Proton. A wide body still
  shrinks to fit the pane; that fit is multiplied by the chosen text size. A fixed-width table (a newsletter's 600
  pixels) in a pane of 550 keeps fitting up to about 180%; past that the text size wins, the body never shrinking below
  half the chosen size, and it scrolls sideways. The row in the menu is made again each time the menu opens, since a
  popover menu loses a custom child when its model is refilled. **The body's box takes the height its text needs at
  the chosen size** (beta feedback, 2026-12-28), measured again whenever the page's size changes (a zoom, the body
  loaded, a picture arriving, the pane made wider or narrower, a quote unfolded), so a conversation scrolls as one
  page and a body never scrolls inside itself. **The conversation's column grows wider with the text size too**
  (maintainer, 2026-12-28): at most 900 pixels at 100% and below, 1350 at 150%, 2700 at 300%, and never wider than the
  pane that holds the conversation, so a larger text keeps about as many words to a line and a wide screen is used
  rather than left as a thin column.
- **Message backgrounds** (maintainer, 2026-12-29, the switcher of three settled): in the dark style each open
  message has a **switcher of three, Standard, Light and Dark**, on every message, HTML or plain text. **Light** shows
  it on a white page in its own light colours, as it was made (its white backgrounds kept); **Dark** on the window (a
  body with no background of its own on the window's background, one with its own in Proton's dark colours);
  **Standard** as Preferences, Mail, Reading, **Message Backgrounds** says, for all messages: **Automatic** (the
  default: a body with a background of its own light, the rest on the window, as Cera judges each below; maintainer,
  2026-12-27: dark bodies always on is bad for someone who lives in dark mode), **Every Message Light** (every message
  on white in the dark style, plain text and replies with no background of their own included) or **Every Message
  Dark**. The switcher is a sun or moon at the end of the message's head (the sun while the message shows light, the
  moon while dark; its tooltip "Message Background", its menu the three with the one chosen marked) and the
  message's "…" menu has the three under "Background"; both show only in the dark style, once the body is shown.
  **Light or Dark Message** (Ctrl+Alt+L, ⌥⌘L; in the conversation's menu and Go To, which lists it only in the dark
  style) flips the newest message between Light and Dark. What is chosen on a message is **remembered for its
  sender**, on this computer (`message-backgrounds.json` in the data folder): the sender's next messages open so,
  and Standard chosen forgets the sender. Nothing is asked of Proton: the body is read again from the store; Print
  is always light, as paper is. An earlier switch, "Use Dark Backgrounds for Messages", on, reads as Every Message
  Dark. **How Cera judges a body** (Standard's Automatic): **a body that sets no background of its own** (plain
  text, and HTML whose page and text sit on no colour: most replies) is drawn on the window's own background in both
  styles, its text in the window's colours, never in a box of another shade (beta feedback, 2026-12-28); nor any of
  its parts: a white or near-white background on an element (a signature's lines carry `background-color: rgb(255,
  255, 255)` as Proton's composer writes them) is left out, as Proton would paint it in its own dark page colour, a
  violet-navy band on the grey card (maintainer's report, 2026-12-29), and the body's links are in the window's link
  colour (libadwaita's accent on GNOME), not Proton's violet. Only a body that paints its page, or puts most of its
  text on a colour (a newsletter), keeps its background, light. The quoted part does not count. A mail that colours
  its own blocks but no page (a navy banner, grey cells, as a car maker's receipt) is judged to have none and shows on
  the window; Light shows it as it was made, and its sender is remembered. **Flatpak impact:** none; the file is in
  the sandbox's own data folder.
- **Links** open in the person's browser at once (maintainer, 2026-12-26): asking every time trains people to click
  through the question, so it is asked only with a reason, and says the reason. The address shows on hover. The
  reasons, the core's (`cera_core::links`): the link's text names another site than it goes to ("The link says
  paypal.com but goes to paypa1-login.net"; the text a whole site name or address on a real suffix, never a file's
  name such as `README.md`); it goes to a lookalike of a site the person knows ("Sender pictures", rule 3, the
  question saying why); its address hides where it goes (a name before `@`, a bare network address, a site name
  mixing scripts as browsers refuse to show one, such as Latin with Cyrillic, Greek or Armenian, or one written
  wholly in Cyrillic letters that pass for Latin ones under a suffix that is not Cyrillic; 2026-12-27, maintainer
  asked for a robust check); it opens another app (`tel:`); or the message is suspect (Proton's phishing or spam verdict, a failed
  domain check, a lookalike sender). The question: Cancel the default, Copy Link, Open Anyway; the address in
  full as Cera reads it, its host in bold where the host stands (in `https://bank.example@evil.example/` the last
  name, never the first place a name appears), in its own letters unless they deceive; no "do not ask again", as
  each is about one link. A clicked link is matched to its warning by the parsed address, so the web view writing an
  address in another form (its encoding, a fragment, a host in `xn--`) never loses the warning (2026-12-29). A link
  the desktop cannot open says so in a toast, "The link could not be opened", with Copy Link. A sender with no domain check at all
  is not suspect by that alone. `mailto:` opens Cera's composer, from the account whose message it is (2026-12-29). Privacy's "Ask Before Opening Links": Only When
  Suspicious (the default) or Always, which asks before every web link with "You chose to be asked before any link
  opens." Proton's own confirmation setting is not followed, being on for everyone who never chose it
  (`docs/parity.md`). A link whose address Cera cannot read is not opened at all, since nothing can be said of where
  it goes: a toast says "This link was not opened: its address cannot be read" with Copy Link (2026-12-29).
  **Addresses written out** in a message's text are links, as in Proton's web app (maintainer's report, 2026-12-29):
  an `https:` address and an email address, in HTML and plain-text mail alike, a sentence's full stop or a closing
  bracket left outside; never a bare site name (`example.com`), nor an `http:` or `ftp:` address, which Proton leaves
  as text on purpose (the maintainer accepts following Proton here), nor text in code or preformatted blocks. Such a
  link asks or opens as any link does, and Go To lists it.
- **Attachments** as cards: icon or thumbnail, name, size; preview on a click or Space, open with the default app,
  Save…, Save All…; dragging a card out gives the file. Decrypted files live in a private cache, cleared.
- **Attachments, built on GNOME (2026-12-27):** under the body, a strip of cards, one for each file that is not a
  picture of the body ("1 Attachment", "3 Attachments" with **Save All…**; a picture of the body is a file sent inline
  with a Content-ID, as Proton's web app tells them, so a PDF sent inline without one, as Apple Mail and phones send
  it, has its card): the file type's icon, its name (cut in the
  middle), its size as Proton's apps say it, and a "…" menu with Preview, Open and Save…. No thumbnail: a file is not
  fetched to draw its card. A click or Space (Return) previews it in a dialog titled by its name, with **Open** and
  **Save…** in its bar, and shows what Proton's web app previews, in the app (the maintainer, 2027-01-02, D-0136:
  "Approved. This is high priority btw. (Not critical)"; built 2027-01-02, W27P3): a **picture** (PNG, JPEG, GIF, WebP
  and HEIC, shown scaled down to fit), a **PDF** (its pages one under the other, each as wide as the dialog, on white
  as paper is, drawn by the system's Poppler; a PDF locked with a password or damaged says so), a **video** or a
  **sound** (played, with play and pause, the time line, the time and the volume under its picture; **Space** plays or
  pauses, **Left** and **Right** step five seconds, **Up** and **Down** the volume, and a click on the picture plays or
  pauses; a sound shows a sound's icon, and a video stops at its last picture), and a plain-text file as monospace
  text (the first 200 KB, said when cut). A video or a sound the system lacks a part to play says "Cannot Be Played"
  with the part's name as GStreamer gives it ("H.264 decoder") and offers Open and Save…; one whose sound alone lacks
  a decoder plays, with a banner saying what is not played. HEIC is decoded by the system's image loading, which on a
  system without HEVC (Fedora's own packages; the Flatpak has it through its runtime's codecs) says "No Preview: This
  system cannot read this kind of picture"; anything else with no preview says "No Preview" and offers Open. A file
  over 40 MB says "Too Large to Preview" and is not fetched for it, and the preview is one fetch, as Open's: the same
  bytes, asked of Proton once and kept, so looking again, or Open after a look, asks Proton nothing. What a file
  previews as is told by its declared type, and by its extension only where the sender declared none
  (`application/octet-stream`); a picture previews only as a PNG, JPEG, GIF, WebP or HEIC told by its bytes (never by
  the type the sender declared, so no rare format reaches a decoder), of at most 50
  megapixels by its header, decoded on a worker thread and scaled as it decodes to 2048 pixels on its longer side, so
  a large photo never stops the window. Closing the dialog stops what plays and lets go of the file. **Open** decrypts the file into the account's
  private folder (`0700`, cleared when Cera starts and stops) and hands it to the default app through the portal
  (`gtk::FileLauncher`); **Save…** asks where with the file chooser (the portal in a Flatpak), the name proposed, and
  writes the file there from memory, so no other decrypted copy is made; **Save All…** asks for a folder and writes each
  card under its own name, a taken name getting " 2" before its extension (nothing is written over), and says how many
  went where and the first that failed and why. A file's name is written as the disk takes it, for Open, Save and a
  drag alike: no folder in it, no leading dot, at most 250 bytes cut between characters with its extension kept, so a
  long name in Chinese or Japanese opens and saves. **A file that runs when opened asks first** (2026-12-29): a program
  (Windows', Linux's, the Mac's, an installer), a script, a launcher (a desktop entry, a shortcut), a Java archive or
  a web page, told from its name's last extension and its first bytes as the desktop tells it, never from the type the
  sender declared (`report.pdf.exe` is a program; a program named `invoice.pdf` is one too). Open, the preview's Open
  and Go To's row then say "Open…" where the name tells it, and the question "Open This File?" says what the file is
  and that it could change the computer, with Save… the default, Open Anyway and Cancel. Proton's web app only
  downloads such files. The card's icon follows the name too. Two asks for one file at once (a preview still loading
  and then Open, a double click) fetch it once. A file is fetched from Proton once, when one of these is done, and is
  kept encrypted as Proton sent it; showing the cards fetches nothing. Dragging a card out gives the file to Files, an
  email or an editor: the file is written only when the receiving app asks for it (a waiting content provider), into
  the runtime folder's `dev.hviid.Cera/drag` (memory, `0700`, the sandbox's own in a Flatpak), cleared at each start and
  stop, never the disk cache; a drag within Cera or one cancelled before any app asked writes nothing. **A message that
  expires does not drag out** (its card, or its head): the window says "This message expires on 2 January at 14:00: use
  Save… to keep its files" (Save as File… for the message), since a copy would outlive the sender's end; Save… and Open
  do work, as in Proton's web app. **Flatpak impact:** the file chooser and Open go through the file chooser and
  open-URI portals with no extra permission, and so does Print's dialog; the drag folder is inside the sandbox's own
  `$XDG_RUNTIME_DIR`. A receiving app outside the sandbox cannot read a path there from a `text/uri-list`, so in a
  Flatpak the drag also offers the file-transfer portal's type and, when the receiver asks for it, stages the file
  and hands it to the portal (GTK does the same for an event's or a contact's file list); built, not yet tried with
  another app on the lab VM. The preview adds Poppler (PDF) and GStreamer's playbin (video and sound) to the Flatpak: the
  manifest builds Poppler as a module and takes GStreamer, its codecs (`org.freedesktop.Platform.codecs-extra`, for H.264,
  AAC and HEVC) and its VA-API drivers from the runtime and its extensions, as Meet already does (no new permission). **On the Mac** (built 2027-01-02, W27P4) a click or Space on a card (Space on a card that has the focus, as in Apple Mail) opens
  Quick Look, the system's own panel, which draws every kind itself (pictures with HEIC, PDFs, video, sound, text,
  Office files, archives); the core decides only whether to fetch: a file over 40 MB says "Too Large to Preview" in the
  core's words and is not fetched (Open and Save take any size). The preview is one fetch, as Open's (the same store
  bytes, so a second look asks Proton nothing). The decrypted file is written only where Quick Look needs a file: a
  folder of Cera's own in the app container's temporary folder (`tmp/previews/`), never one a person browses, removed
  when the panel closes and when the conversation does.
- **A message's answers (maintainer, 2026-12-29):** each open message has its own Reply, Reply All and Forward in its
  head, as Proton's web app and Thunderbird have them; the header bar's Reply keeps acting on the conversation's
  newest message. **On GNOME** they are flat icon buttons (`mail-reply-sender-symbolic`, `mail-reply-all-symbolic`,
  `mail-forward-symbolic`, each tooltip naming its key) right-aligned on the recipients' line, before the "…":
  only on an open message (a folded one shows none, a draft none), each acting on its own message (the same commands
  as the "…" menu's and the header bar's). Reply All is always in its place, insensitive with the tooltip "No one else
  to reply to" while the message has no one besides its sender and the account's own addresses (read from the store),
  so Forward never moves. In a card too narrow for them (measured as the reading pane's header is, `header_fit`) the
  three go, and the "…" menu, which always holds Reply, Reply All and Forward at its top, is how they are reached.
  Archive, Delete and Move are the conversation's, in the header bar, and stay out of the head. Ctrl+R, Ctrl+Shift+R
  and Ctrl+Shift+F, and Forward as Attachment, act on the message with focus in the conversation (its head or its
  body), else the newest; the conversation has one inline reply, so one already begun takes the focus whichever
  message was answered. **On the Mac:** Apple Mail's buttons, shown on hover over the message's head or while the
  message has the focus, with its background switcher and its "…" (`ellipsis`, no circle), the lock and the shield
  always there (the revamp, 2027-01-01); under Reduce Motion they appear without fading. Reply All is dimmed with "No
  one else to reply to" in the menus, and left out of Go To, where no one else is on the message (Go To reads it from
  the store). Forward as Attachment opens a new message in a window of its own on GNOME; on the Mac (the maintainer,
  2027-01-01, D-0067, W21P1) it opens as Forward does, in the conversation, or in a window under Reply in a New
  Window.
- **A message's own tools, built on GNOME (2026-12-27):** each message's head ends with a "…" menu and, in the dark
  style, the sun or moon of its background ("Message backgrounds"), at the far end of the recipients' line, under the date with their right edge at the date's,
  at every width (on GNOME a grid of the head's two lines, 2026-12-29: the "…" had floated left of the date's edge);
  the conversation's menu, the keys and Go To run the same on the newest message (the tools, unlike the answers, do not
  follow the focus).
  **Show Headers** (Ctrl+Shift+H) opens a dialog with the message's headers as Proton keeps them; **Show Original**
  (Ctrl+Alt+U) the headers, a blank line and the body as it was sent (HTML or text, uncleaned, no file fetched; the
  first megabyte, said when cut), each with **Copy**; both read the store and ask Proton nothing. **Save as File…**
  (Ctrl+Shift+S) writes the message as an `.eml` named by its subject, where the file chooser says; a message that
  expires asks first, "Save a Copy? A saved copy will not expire." (Cancel the default), and its files are fetched, once
  each, as Forward as Attachment's are. **Print…** (Ctrl+P) prints the message through the print dialog (the portal in a
  Flatpak) with its subject, From, To and date above the body, on a page of its own made as bodies are (no script, no
  network), from the body the store holds, opened light as paper is (never the window's colours: the page's own
  `color-scheme:light`, black on white, whatever the window's style, `cera_core::reading::print_page`, also the Mac's Print), whether or not its
  card has been scrolled to; the page is let go when the print is done or cancelled. Dragging a message's head out gives its `.eml`, written when the receiving app asks, as a card's file is,
  and not for a message that expires. Not yet: the plain-text form of that drag.
- **A message's own actions** (maintainer's report, 2026-12-29; Proton's web app offers them on each message of a
  conversation, as Gmail's "Delete this message"): each message's "…" menu holds, in the one order of a message's
  actions (`cera_core::one_list::MESSAGE_ACTIONS`, "One list, everywhere"), Reply, Reply All and Forward; **Mark as
  Unread** (Mark as Read while it is unread); **Move to…** and **Label As…** (their lists, as for a conversation);
  Show Headers, Show Original, Save as File…, Print…; the Background's three in the dark style; **Archive** and **Move
  to Trash**; and **Delete Forever…** last, alone, on a message in Trash read in Trash. Each acts on that message
  alone, one request as Proton's web app makes it, with the toast and Undo a conversation's has ("Message moved to
  Trash", Undo); the list's selection stays, and the conversation stays while other messages remain: the message
  leaves the pane as a message in Trash does ("A conversation shows the messages of its place"). Once it was the
  conversation's last message in this place (the others in Sent, say), the row leaves the list as a moved
  conversation's does, After Archiving or Deleting's row selected next, never an empty pane (2026-12-29). Where the pane shows
  that one message only, the actions are the conversation's own, as the header bar's, and it leaves the list as a
  conversation does. A draft has Move to Trash alone. Archive is not offered in Archive, nor Move to Trash on a
  message in Trash. On GNOME the menu opens below its button where the window has room for it whole, and beside it,
  to its left, where it has not: a popover keeps its side unless the other holds it whole, so a head low in a short
  window opened it cut, scrolling to reach Archive and Move to Trash; beside its button it slides along the screen
  whole (`message_tools.rs`, `side_for`; 2026-12-30).
- **Reply** opens inline at the top, above the newest message (at the foot with the oldest at the top), with Pop
  Out to a window; Composing's "Reply in a New Window", for Mail's habit, opens it in a window at once. A new message
  always opens in a window. Composing's "Default Reply" (Reply or Reply All) is what the Reply button does, the other
  on its arrow with Forward; the keys never change with it.
- **Reply, built on GNOME (2026-12-27):** Reply (Ctrl+R) heads the header bar as a split button with Reply All
  (Ctrl+Shift+R) and Forward (Ctrl+Shift+F) on its arrow, and the three lead the menu and Go To's commands with one
  row selected (not in Drafts or Scheduled). Each opens the composer's view as a card at the top of the conversation,
  to its newest message that is not a draft, begun as Proton's apps begin one ("Re:" or "Fw:", the quoted original
  as a kept block, a forward to no one). Its fields fold to one line, "To Anna Berg", with Pop Out (Ctrl+D) at its
  end; a click on the line, or Return on it, opens them; a forward's start open, at To. Escape (after the format bar)
  leaves it: the draft is saved and stays, and the focus goes to the conversation below. While the reply has the
  focus the Mail window's keys that are the text's (Delete and BackSpace, Ctrl+B, Ctrl+U, Ctrl+D, Ctrl+Z) are the
  reply's; Go To's Ctrl+K is not one of them (Add Link… is Ctrl+L, 2026-12-30). One reply per conversation: Reply again goes to it; opening another conversation keeps it, and it
  is there when its conversation is opened again (its draft not shown a second time as a message). Pop Out moves it
  to a window of its own with everything kept. Sending or deleting it takes it out of the conversation.
- **On GNOME:** the head's actions are in the header bar (Reply as an `AdwSplitButton`, Archive, Trash, Move to,
  Label As, Snooze, the menu, and Next and Previous Message arrows at the end); Next and Previous Message and Next and
  Previous Unread Message are in the menu. Move to, Label As and Snooze, which the menu has too, leave the bar while the pane is narrower than
  the whole bar, measured in the window since the desktop's window buttons differ (one on GNOME, three on KDE Plasma,
  where the full bar overflowed the pane at the default width and cut off the close button; fixed 2026-12-29,
  `header_fit.rs`, `review/cera/kde-reading-header-fits.png`); the head's account name is shortened in its middle
  like the sender's, never pushing the date out. At most 500sp the main four move to a bottom bar. Previews in a dialog; links' hover in a tooltip.
  **The header bar shows its three groups** (maintainer, 2026-12-29), the settled order (Reply; Archive, Trash; Move to,
  Label As, Snooze) as GNOME's own apps space groups in a header bar: flat buttons, close together within a group, a
  wider gap between the groups, no linked boxes. The gap stays when Move to, Label As and Snooze leave the bar, so Reply
  and the pair after it are still two groups. In a pane narrower than 440 pixels (a folded window) the gaps close, the bar
  having no room for them; narrower than the bar is then (measured in the window, about 420 on GNOME), Next and
  Previous Message and the title leave it too (a header bar keeps its title centred, and so asks twice its heavier side
  besides it; the title is a few letters by then), so the bar fits the narrowest window, 360 (`header_fit.rs`;
  2026-12-30).
- **On the Mac:** the toolbar's three groups in the header bar's own order (Reply, Reply All, Forward; Archive,
  Trash; Move To, Label As, Snooze), so the main actions come alike on both for a person who uses both (the
  maintainer, 2026-12-29; `docs/design/mac-process-model.md`, decision 7, until confirmed), customizable, with Move to
  Spam and Star to add; every command also in the Message menu with its key. Quick Look for attachments;
  links' hover in Safari's status bubble.

### The person pane

There is no person pane on GNOME (the maintainer, 2027-01-02, D-0150: "remove it."): pressing a person opens the person
popover, and the person's card with its history (Recent Mail, Upcoming Events) is the Contacts window's, as Geary's and
Evolution's do without a side panel. There is no Ctrl+Alt+I in Mail and Go To offers no Show or Hide Person Pane. The
Mac's inspector is the designer's pass's to remove (below); the core's rows for it (`cera_core::person_pane`, the two
commands) stay until then, and `person_lists` stays for the card and the popover.
- **On the Mac: none, to be removed** (the maintainer, 2027-01-02, D-0147: "i do think this is what i wanted", "147 approved"): Apple's Mail has no side panel; pressing a person opens the
  person popover, and the person's card with its history is Cera Contacts'. What follows is what was built.
- **On the Mac, as built** (2027-01-01, ME): an `.inspector` of the same 320, on ⌥⌘I (View's Show and Hide Person Pane, one
  shown at a time) and a toolbar button, only where the window is 1400 points wide or more (`person_pane_fits`); it
  follows the message with focus in the conversation, else the newest, and holds the card, the key section (the lock's
  words and fingerprint as the head's lock read them) and the popover's rows, on a Go To session of its own so a popover
  beside it never closes it. Left open by the person, it is kept for the next launch and closed while the window is
  narrow. Under the actions, Recent Mail and Upcoming Events (FM1): the Contacts card's rows from `cera_core::person_lists`
  (`ReadingRequest::PersonLists`, the stores alone), each line opening where its route says (a message wherever it
  is kept, an event in Cera Calendar), a list with none saying the core's words. Show Mail on the person's rows (the
  pane's, the popover's, Go To's) is Mail's search for their address, as GNOME's.

### Search

**Always in sight, through a button** (maintainer, 2026-12-26: every window shows a search field, so nobody has to know
a key to find search; changed 2026-12-29: the field shows on demand, the button that shows it is always in sight, see
"On GNOME" below). Mail's field sits over the message list; Calendar's and Contacts' in the same place over their grid
or list.

- **Typing in it shows Go To's message mode under the field** (Vox Nubis's engine, Mail's habit of suggestions under
  its field), a list on the engine that follows Go To's rules: the filters as tokens (From, To, Subject, Label,
  Folder, Has Attachment, Date, Account), local results at once, Proton's below. A suggestion picked goes there. Built
  on GNOME (2026-12-27, decided by the coordinator's agent from the rules, for the maintainer to confirm), in fixed
  sections that hold still:
  - **First, "Search Mail for “budget”",** with where it searches under it ("in All Mailboxes", "From: Anna Berg · in
    Inbox"), highlighted from the start, so Return lists every result, as a search field's Return always does (rules 7
    and 11). Go To keeps its search row last, as searching is one of many places it goes; in the field searching is
    the field's own act, and a first row that opened a message would make Return do something else as the list
    filled.
  - **Then the tokens the words find,** each a row of kind Filter saying the token ("From: Anna Berg" with the address
    under it, "With Attachments", "Date: This Week" with what it was read as, "Since Monday 21 December" (rule 8), a
    year typed as its number, "Account: Work" with several accounts): Enter puts it in the field as a chip before the
    words, in place of the words that found it, and a token of the same kind replaces the one there. People are the
    contacts and the senders of the mail on this computer, each once. Backspace at the field's start takes the last
    chip off; its × does too. **To, Subject, Folder and Label** (built on GNOME, 2026-12-28) are tokens the same way: "To:
    Anna Berg" for the same people as From (at most three, after the From rows), "Subject: budget" for the words typed
    (two letters at least, "In the subject" under it, Proton's `Subject`), "Folder: Receipts" and "Label: Travel" for
    the words that name one (at most three of each, each name once across the accounts; the system folders Inbox, Drafts,
    Sent, Archive, Spam, Trash and Starred, and the person's own, inside ones by their own name). A Folder or Label
    token names the place searched, in each account that has one so named and no other (the SDK searches one place at a
    time, so one such chip at a time: a second replaces the first), and takes the scope's switch away from the results,
    the chip saying where.
  - **Then the messages already on this computer** that match (every word in the subject, the sender's name or
    address), the best match first, then the newest, at most eight: the subject, then who sent it, when, and whose
    account; Enter opens its conversation in the conversation's pane at that message (opened and scrolled to, however
    old, read, or folded among the unread; an account that lists messages, or a message the store has no conversation
    for, opens it alone), the list's selection let go, and the focus goes to the message. The triage keys, Reply and
    the pickers then act on that message (built on GNOME, 2026-12-28), as they do on the list's selection, until a row
    of the list is chosen or the pane is cleared; the keys' menu words say which way each turns.
  - **Then what the content index finds** on this computer (two letters at least, a pause of 120 ms, at most eight per
    account, in the place searched and kept to the tokens), appended.
  - **Proton's matches below them** once typing rests (two letters at least or a token, a pause of 250 ms, one page of
    ten per account), appended and never between. Enter on one the store lacks fetches that one message and opens it.
  - **One search over the sources** (maintainer, 2026-12-28; built on GNOME, `cera_core::searching`, which the Mac
    uses too): each account is asked its sources, this computer and Proton, and the results are one list, each
    message once: one found by both is one row. Each message row says where it was found in its tooltip and to a
    screen reader, "Found on this computer", "Found at Proton" or "Found on this computer and at Proton", changed in
    place when Proton finds a message already shown. No mark on the row itself, since a row's marks say what Enter
    does (rule 2).
  - **The line under the list** says what is awaited, in words: "Type two letters to search Proton", "Searching
    Proton…", "No messages found", "Not connected: only mail on this computer is searched", "Proton did not answer:
    only mail on this computer is searched".
  - Escape empties the field (chips too) and gives the place back, the focus going to the list; a click elsewhere
    closes the suggestions and keeps what is typed.
- **Return shows all the results in the list,** with the scope "All Mailboxes" or the current place, so they can be
  triaged as any list is (select all, archive, label). Escape or the field's clear button gives the place back. The
  scope shows in the subtitle ("“budget” · From: Anna Berg in Inbox") and in a switch over the results, Mail's scope
  bar: All Mailboxes or the place searched. The place searched is the place in each account it is of (a
  merged Inbox searches every account's Inbox); the choice holds for the window's life, All Mailboxes at first.
  **The sidebar shows and sets the scope** (maintainer, 2026-12-29, Apple Mail's way): while results show, the
  sidebar's highlight is the scope, no place for All Mailboxes and the place searched otherwise; a click on any
  place in the sidebar narrows the search to it (one new search, the query and its tokens kept, as the switch's does),
  and the switch's All Mailboxes widens it again. The switch's second button names the place exactly as the subtitle
  does (`cera_core::finding::scope_name`): "Inbox" for the merged Inbox, the top row, which the highlight explains, and
  for one account's place among several open accounts the account after it ("Receipts · Work"). Before any place is
  chosen it is the place the results replaced; after, the last chosen. Escape or the clear button ends the search and
  leaves the person in the last place chosen. A search whose Folder or Label token names the place has no scope, so a
  place clicked leaves it, and Go To's "Go to Inbox" is a way there, not a scope: it ends the search. No request more
  than the search in that scope already makes. Flatpak impact: none.
- **The same search everywhere:** ⇧⌘K or Ctrl+Shift+K shows Mail's field and focuses it when Mail is in front, and opens Go To's
  message mode from Calendar and Contacts, as Vox Nubis's does (built on GNOME, 2026-12-28: Go To's window holding the
  search field, its suggestions as Mail's; Return lists every result in the Mail window, with the query in its field, and
  Enter on a message opens it there, as from the field; with no Mail window open, one is made for the results and shown
  only when one opens in it, 2026-12-29); ⌥⌘F or Ctrl+Alt+F shows and focuses the window's own field. A
  letter typed in a list opens Go To, as Vox Nubis's.
- Proton's server search over subjects, senders and recipients, with the tokens as Proton's own fields (sender,
  attachments, dates), and bodies from the local encrypted index, on for every account by default (maintainer,
  2026-12-28; Preferences, Privacy and Security, Search Message Content, to turn it off). Return lists both in one
  list, as the suggestions do (2026-12-28): the index's matches and Proton's, each message once, newest first across
  every account searched, the tokens keeping what the index finds; Proton's come in pages as the list scrolls. Each
  row says where it was found ("Found on this computer", "Found at Proton", "Found on this computer and at Proton") in
  its tooltip and to a screen reader, never as a mark on the row (a row's marks say only what Enter does, "What Go To
  is for, and its rules"). The line over the results says "Searching message content on
  this computer, and subjects, senders and recipients at Proton." With the index off for every account searched it
  says "Proton searches subjects, senders and recipients, not what messages say." (Proton's web app's own search
  guide says the same of its search). "No Results" offers "Search All Mailboxes" when the scope was narrow. Results open the
  conversation at the message. A result reads as its row does in its own list: searched in Sent, Drafts or Outbox, it
  names the recipients, not the sender, who is always the person (maintainer, 2027-01-02, D-0121: "Agree. Approved."),
  on both platforms, from the core's row words, with no request more.
- **In Calendar** the field finds events (title, place, attendee) and Return lists them; **in Contacts** it finds
  people and filters the list as one types (Ctrl+F, Find Contacts, shows it and focuses it; Escape empties and hides it).
- **On GNOME, search is seen through a button, and the field shows on demand (maintainer, 2026-12-29: "the search bar
  here is out of place, it's fine, but should not be constantly visible", for Calendar, then "same in contacts and same
  in mail").** Every window has a **search button** (`system-search-symbolic`, a flat toggle that shows pressed while
  the field is open, its key in the tooltip) that is always visible, **and after it the sidebar's toggle
  (`sidebar-show-symbolic`, always shown too): one pair, fixed in the window's top-left corner** (settled 2026-12-29,
  the same in Mail, Calendar and Contacts): at the start of the sidebar's header while the sidebar is in sight, as
  GNOME Settings puts its search button (search at the sidebar header's start, the menu at its end), and at the start
  of the next header while the sidebar is hidden (F9), also in a folded window while the sidebar is away; a folded
  window's sidebar, opened over the list, has the pair in its header, so the pair is at the same place on screen
  either way and never goes with the sidebar (one `search_toggle` follower moves both together).
  **What the window creates** (Mail's New Message, Calendar's New Event, Contacts' New Contact) is the first thing of
  the content's own header, right after the pair when the pair is there, in both states. Contacts with no groups, where
  there is no sidebar and so no toggle, has the search button alone at the list header's start. In a window folded to
  the reading page the list's header is not on screen, and neither is the pair. Pressing the button, or the window's key,
  **shows the field** under the header of **what is searched**, in a revealer that slides down and pushes the list or
  the grid down (the headers' buttons and titles stay where they were, and the first row and the all-day row are never
  covered): the list pane's width with the pane's margins in Mail and Contacts, centred over the grid with its width
  capped in Calendar. The field takes the focus; pressed again, or Escape, it empties and hides, the focus going back
  to the list or the grid (Mail's one Escape does all of it, as it always cleared and left in one press). **A field
  holding words or chips, or results showing, stays shown** until then: a click elsewhere never hides it. **No window
  opens with the focus in a search field:** the list or the grid has it, so the arrow keys work at once. Not a hidden
  `GtkSearchBar` that nothing shows: search must be seen, and the always-visible button is how it is seen (GNOME's own
  Settings, Files, Contacts and Calendar do the same: a magnifier in the header that reveals the bar). Placeholder
  "Search Mail" ("Add words" beside chips); the tokens as chips before the words; the suggestions in a popover under
  the field that leaves the focus in it, drawn by Go To's own list; the scope as an `AdwToggleGroup` over the results.
  Go To's message mode (Search Mail from Calendar and Contacts) keeps its field always shown, as a dialog's own.
- **The main menu follows the sidebar too (maintainer, 2026-12-29).** The ☰ main menu is at the end of the sidebar's
  header while the sidebar is in sight, as Settings has it, and at the **end** of the next header while the sidebar is
  hidden (F9), also in a folded window while the sidebar is away, the rightmost control, so that header never loses its menu. With the sidebar open
  the headers read, left to right, `[search] [toggle] ··· [☰]` over the content's `[+] Contacts (443) …`; closed,
  Contacts `[search] [toggle] [+] Contacts (443) [☰]`, Mail `[search] [toggle] [compose] Inbox [sort] [☰]`, Calendar
  `[search] [toggle] [+] [‹ Today ›] period [Day Week Month Year] [☰]`. The pair and the menu **cross-fade** to their
  new place, out of the sidebar's header as it closes and in at the new place (about 90 ms out, 110 ms in, timed with
  the sidebar's slide), and the other way when it opens; with the system's animations off (`gtk-enable-animations`)
  they move at once, and the window's first drawing never animates. The sidebar's shown or hidden state is kept per
  window in `windows.json` (Mail, Calendar and Contacts alike), as the person left it; the window's own hiding of it
  when folded is not kept.
- **On the Mac:** Mail's permanent toolbar search field, with its suggestions and tokens under it and Mail's scope
  bar over the results; Calendar.app's and Contacts.app's fields in the same place. The Mac keeps search at the
  toolbar's trailing end, as Apple's three apps show it, and its sidebar button fixed where the system puts it; the
  GNOME pair of search and the sidebar's toggle in the window's top-left corner is not built there (maintainer,
  2026-12-29). Built in Mail (MD, 2026-12-31): the field is a rounded field of its own in the toolbar's trailing end,
  after the conversation's toolbar, its chips (the token's words and an × saying "Remove …") before the words, and
  its suggestions in a glass panel under it at the window's trailing end, drawn by Go To's own row (the found tooltip
  on message rows), the line under them in the core's words; the focus stays in the field, and the system's token
  field and completion are not used, since they fill the field in on Return without saying so. Return's results
  replace the list, titled "Search" with the question as the subtitle, Mail's scope bar (a segmented control, All
  Mailboxes and the place) over them; the sidebar's highlight is the scope. ⇧⌘K and ⌥⌘F focus the field. From
  Calendar and Contacts, Search Mail (⇧⌘K, in the View menu under Go To…) opens message mode as a card like Go To's,
  titled "Search Mail", with the same field and suggestions; Return and a message go to Cera Mail.

## The composer

A window of its own (Apple Mail, Geary), several at once; a reply inline uses the same view. The body is the core's
document model in the native text view (`GtkTextView`, `NSTextView`), with the system's spelling.
- **Fields:** From (every address and alias of every account, grouped by account, the default first; shown always
  when merged, else only with more than one address; "Create Hide-My-Email Address…" at its foot if the SDK offers
  it: it does not, Proton makes one through Proton Pass, so it waits until the SDK can (the maintainer, 2026-12-28:
  no link to Pass in its place)), To, Cc and Bcc (revealed by buttons or keys), Subject. The window's title names the account
  with two or more ("New Message, Work"), for the overview; the header shows the subject alone.
  **Tab goes To, Subject, the body (maintainer, 2026-12-29):** the Cc and Bcc buttons are out of the Tab order
  (`set_focusable(false)`), still clickable, still in the accessibility tree and still opened by their keys (the
  composer's show-cc and show-bcc). Once shown, the Cc or Bcc field takes the focus and is in the Tab order, since the
  person asked for it: To, Cc, Bcc (those shown), Subject, the body.
- **Recipients** as tokens completed from Contacts across accounts, groups and recent recipients; each shows
  Proton's encryption state: a lock for end to end (Proton or a pinned or published key), none for plain, a warning
  with its reason for a key problem, "Password protected" once a password is set. A token's menu: Edit, Copy
  Address, Show Contact, Remove; a click opens the person popover. A pasted list becomes tokens.
- **Recipients, built on GNOME (2026-12-27):** To, Cc and Bcc are token fields (`linux/cera/src/composer/
  recipients.rs`). Typing completes from the contacts of every open account and their contact groups, the SDK's
  suggestions for a composer (Proton addresses first, then the most recently written to: Proton keeps when each was
  last written to and, with its "save contacts" setting, makes a contact of each new recipient, so recent
  recipients are among them), ranked by Go To's engine on what is typed. The list under the field is a list on the
  engine and keeps Go To's rules: the first row highlighted, Up and Down (Page Up, Page Down) move, Enter or a click
  takes the highlighted row, Escape closes the list and only a second Escape is the composer's; each row a person
  (their picture, the name, the address under it, "Person" dim at the end) or a group ("3 members", "Group"); an
  address typed that no row has shows as the last row ("Address"), so what Enter makes is on the screen; no checkboxes.
  **A typed address is matched as well as a name** (the maintainer, 2027-01-02, D-0147: "when i write the email, the
  autocomplete is useless as it shows and marks the wrong email"; built in the core, 2027-01-02, for both platforms):
  with an "@" in what is typed, the row whose address is the text typed comes first and is the highlighted one, then
  the rows whose address it begins, then the rest as the engine ranks them, so "jakob@hviid.phd" highlights that
  address of "Jakob Hviid, PhD", never another address of the same name; the same for the @mention list. **Each person's
  row carries their picture** where the store has one: the contact's photo, else what the sender pictures keep for the
  address by the Mail list's rules (the kept logo, website icon or Gravatar picture), else their initials, read from
  what is kept with nothing asked of Proton (D-0115, "Sender pictures"), so a person looks the same as in the list. Return makes a
  token of an address typed when no row shows; a comma or a semicolon after an address makes it a token; a pasted
  list becomes tokens, anything in it that is no address left as text; leaving the field makes a token of an
  address typed in it. An address already in the field is not added again. A token is a pill: the lock (end to end;
  its tooltip says Proton's words, "End-to-end encrypted to verified recipient" for a pinned key; on the Mac the
  chip's own tooltip and its VoiceOver label carry those words beside its actions, D-0120), no icon for
  plain, a warning with the reason for a key problem, an error and the error colour where mail cannot go to it (not
  an address, no such Proton address), a spinner while being checked, dimmed when not checked (offline; checked once
  online); a group shows its worst member's and lists each member's in its tooltip. A click selects a token;
  Backspace at the field's start selects the last, a second removes it, Delete too; Left and Right move between
  tokens; a letter typed goes back to the text. Its menu on a secondary click, the Menu key or Shift+F10: Edit (the
  token back as text), Copy Address, Move to To, Cc or Bcc (the two other fields, the keys' way to the drag), Remove.
  A token dragged to another field of the composer moves there, its state kept (with Ctrl held at the drop it is
  copied, GNOME's copy key); dragged to another composer it is copied, being another container; dropped back on its
  own field nothing happens and no drop shows. On the Mac (seen on test VM 2, 2027-01-02) the copy key is Option, and
  a token drag lets every composer's recipient fields give up the focus first, so a drop into another composer's To
  makes a token and is never taken as text by the field's editor. While a token hovers over a field that takes it, the field shows
  GNOME's accent outline, the token dragged stays faint where it was and a copy of it goes with the pointer; a Cc or Bcc folded away opens when a token
  is moved there by the menu. Out of Cera a token is the text "Name <address>"; address text dropped on a field
  from another app becomes tokens, as a paste does (`docs/design/drag-and-drop.md`, section 3). A token's menu has **Show Contact** for a person who is a contact of an open account (as the Mail window already holds them, no request), opening the Contacts window at the card; a group's token and an address that is no contact have none (built 2026-12-28). A click on a person's token (one with no drag), or Enter or Space with it focused, opens the person popover with its card ("Moving between the windows", 1; built 2026-12-29), Add to Contacts… among its rows for an address that is no contact; the menu stays the token's own. Each token goes on the draft as it is made, so Proton is asked about it at once and once (ARCHITECTURE.md,
  "Mail"); a draft opened shows its tokens with their states. Send's tooltip says "add a recipient mail can go to
  first" until one is there, and Send and Schedule Send are offered only then. Not learned yet: picks in the list
  are not remembered, since what is learned must go with Forget in Privacy (for the maintainer).
- **Send** with a menu: **Schedule Send** (Tomorrow at 08:00, Monday at 08:00, Custom…). **Attach.** A **format
  bar** hidden behind "Aa" (Apple Mail's; the keys work without it): Bold, Italic, Underline, Strikethrough; the
  lists, Indent and Outdent; the quote level; Link…; Remove Formatting.
- **Proton's extras, as toggles that show their state:** **Password** (Password, Repeat, Hint, and the 28 days Proton
  gives such mail, stated) and **Expiration** (1 hour, 1 day, 3 days, 1 week, Custom…; the button reads "Expires in
  1 day"). In the composer's menu: **Attach Public Key**, a check item, from the account's setting; **Insert ▸ Booking Link** where the
  account has a booking page ("Moving between the windows", 6; built on GNOME, 2026-12-28: "Here is my
  availability:" and the page's name linked to it, as the web composer inserts it; the link alone in plain text; one
  line per page, by name, with several); **Insert ▸ Free Times…**, always there ("Moving between the windows", 6;
  built on GNOME, 2027-01-01: the seven days from today, 08:00 to 20:00 in half hours, the times the person's own and
  shared calendars hold shaded from what this computer keeps, asking Proton nothing; a declined or cancelled event
  and an all-day one leave the time free, unless the event itself says busy (its `TRANSP`, which then shades its whole days), and a timed one marked free leaves it free too (the maintainer, 2027-01-01, D-0056; built in the core, 2027-01-01, `free_times::own_free`, read from the event as the store keeps it); the past is not markable; a click, Space or a drag marks a cell and a drag
  clears when it starts on a marked one; Insert puts "Tuesday 14:00 to 15:00, Wednesday 10:00 to 11:30 (Copenhagen)"
  at the caret, a space first after a word, in the desktop's clock, the city from the zone; the rule is the core's
  `free_times`); and **Request
  Read Receipt**, a check item, the draft's state (built on GNOME, 2027-01-01: carried by the draft's next save,
  read back when a draft opens; Proton's SDK carries it through Cera's patch). **Sign** is left out (below).
- **Attachments:** a button, a drop anywhere, a paste; a picture dropped in the text goes inline; a file over
  Proton's limit is refused at once with why.
- **Drafts save as one types, paced (2026-12-28; `cera_core::save_pace`).** A keystroke never makes a request: the draft
  is saved when typing pauses for 1.5 seconds, at the latest 15 seconds after the first change not yet saved (typing on
  for a minute is kept in Proton on the way), and never sooner than 5 seconds after the last save began; closing and
  sending save at once. The SDK's queue replaces a save waiting behind one in flight, and a save of what was saved last
  asks nothing. Budget tests: `tests/core/guard.rs`, a paragraph typed. Closing never asks: the draft is in Drafts, and one with nothing written is
  discarded. The draft's state shows dim: "Saved", "Saving…"; a failure ("Not saved: offline") with a warning icon in
  the error colour, since not asking on close rests on the draft being safe. **Discard** (a trash button at the far
  left of the footer with the draft's state beside it, `[trash  Saved]`, one group set apart from the formatting
  tools by clear space and not by a line, as far from Send as it can be; grey at rest and GNOME's destructive red on
  hover and on keyboard focus; tooltip "Discard Draft (Ctrl+Shift+Delete)", in a window and in the inline reply
  alike; Discard Draft in the "…" menu too) never asks (maintainer, 2026-12-30). The composer closes at once and the Mail window says "Draft discarded" with Undo; the
  draft goes, at Proton too, only once the toast has gone, so Undo opens it again in a window as it was, with what was
  written since the last save (maintainer, 2026-12-29). A new message with nothing written goes at once, with no toast.
  A discard Proton refuses says so in a toast. With the Mail window hidden (Cera in the background, a message begun
  with `cera --new-message`) a toast would never be seen, so "Draft saved" with Open and "Draft discarded" with Undo
  are desktop notifications then, with the same buttons; Open brings the draft up in front of the Mail window.
- **Signatures** per address from Proton, replaced when From changes; quoted and forwarded parts are opaque blocks
  shown with a quote bar, never rewritten. **In a reply or a forward** (Reply, Reply All, Forward) the From address's
  signature sits between the place to write and the quoted part, as the SDK begins one and as Proton's web app does
  (its composer puts the signature before the quote); it is replaced when From changes, and a reply with only its
  signature counts as nothing written (no draft is saved, no question asked on closing). Preferences, Mail, Composing:
  **Signature in Replies and Forwards**, on, takes it out of the replies and forwards begun after the switch is
  turned off (built on GNOME, 2026-12-30; the Mac follows, the rule is the core's `reply_draft_with`). On a free
  plan, Proton's footer stays either way: the line the SDK writes under the signature is shown as Proton's web app
  shows it, a block of its own under the signature, "Sent with Proton Mail secure email." with Proton Mail linked,
  not as words of the signature (built on GNOME, 2027-01-01; `KeptKind::Footer`). Its link follows the person's
  Proton setting as the web app's does (the maintainer, 2027-01-01, D-0056; built in the core, 2027-01-01, so both
  platforms have it): their referral link while `PMSignatureReferralLink` is on, else Proton Mail's home page, read
  from what the store keeps of their mail and user settings, asking Proton nothing (`composer::proton_footer`). Proton's
  own footer text (`PMSignatureContent`) would come first, but Proton's SDK keeps no such setting, so Cera cannot know
  it and asks nothing more for it; it follows when the SDK carries it. A footer already saved with a draft is kept as
  written. A plain-text draft keeps it as a plain line in the same words as an HTML one ("Sent with Proton Mail
  secure email."), its link written out after it, never the SDK's "Sent from Proton Mail." (the maintainer,
  2027-01-01, D-0092: "Then it’s approved"). Who gets the footer is Proton's alone: a free plan always, a paid one
  while Proton's setting is on; Cera chooses no default of its own.
- **Sending:** the window closes; during Proton's undo-send delay (Proton's setting, Undo Send in Composing) Undo takes it back to the
  composer; then sent, or "Not Sent" with Open Draft and Retry. With no Mail window open, a notification carries the
  Undo. Scheduled mail waits in Scheduled with its time.
- **Drafts made by replying** save as one types, as a window's do; a reply with nothing written leaves no draft.
- **Escape on an empty composer** (the maintainer, 2027-01-01, D-0066: "when opening a new compose window, if i dont
  add anything to it and press escape, it should delete the draft as its empty and close the window. if its an in
  conversation reply, it sohuld do the same."): Escape in a new message window with nothing added closes it and leaves
  no draft; Escape in a reply inside the conversation with nothing added closes the reply and leaves no draft, at Proton
  too when it had been saved (something written and taken out again); a reply with something written is left as
  before, saved, the focus on the conversation. "Nothing added" is the core's `nothing_written` (nothing, or only
  what the message began with: the quote, the signature, Proton's footer, a forward's files, the sender's key), and
  what Escape does is the core's `window::escape`, so both platforms do the same. Built on GNOME (2027-01-01: the new
  message window already closed and threw its draft away; the inline reply was left and kept, now closed) and on the
  Mac (W21P2, 2027-01-01: the text view, the fields and the card all ask the core, `ComposerRequest::Escape`, and do
  what it answers: the window closes as its close button does, the empty reply is closed through `Close` so the core
  throws the draft away, a reply with something written is left with the focus on the list; a list of people under an
  "@" or a token's list takes its own Escape first).
- **An @mention adds the person to To** (the maintainer, 2027-01-01, D-0065: "i would like to be able to write
  @contactname and it then sets them in to, and autocompletes them. this is a fairly common feature. if the entire
  name is filled, backspace will remove an entire part of the name, so what is a word. (the lastname, then the middle
  name, etc. this can be simple matching) but keep it linked to the person. it should feel a bit like outlook in this
  case. i am sure others might do it even better, we should learn from that."). Designed from Outlook's @mentions
  (Windows, Mac and the web: the full name written and the person put in To, the name shortened by deleting part of
  it, a space after "@" to write "@" alone), Teams' (Backspace on a mention takes its last name, then its middle name,
  still a mention), and Gmail's (a mention is a `mailto:` link to the person; removing it takes the
  person out of To again, where Outlook leaves them and its own help warns to check To). The rules are the core's
  (`cera_core::mentions`), the same on both platforms:
  - **When the list opens:** "@" at a word's start (the line's start, after a space, an opening bracket or quote)
    followed by a letter, in the person's own text of a rich draft, never in a link or a kept block. So
    "anna@example.com" opens nothing, "@ " opens nothing (the sign alone, as in Outlook), and the name may run on over
    spaces as a name does, four words at most; a comma, a line's end or two spaces end it. In a plain-text draft too
    (the maintainer, 2027-01-01, D-0093: "@should also work in text, output just becomes the clean name (think fancy
    autocomplete for names"): the same list, and Enter writes the person's clean name ("Anna Berg", no "@" and no link,
    the address where the contact has no name), adds them to To as in a rich draft, and while the composer is open
    Cera knows the name's run, so the last one removed takes them out of To and Backspace shortens it by words as
    below; a plain draft opened again holds plain words.
  - **The list** is a list on Go To's engine under the "@" and keeps Go To's rules: the people of every open account
    (the recipients' suggestions, read from the store, asking Proton nothing), ranked by what follows the "@" as the
    recipient fields rank them, one row per address, eight at most, groups left out (a mention is one person); the
    first row highlighted from the start, Up and Down (Page Up, Page Down) move, Enter or a click takes the highlighted
    row, Escape closes the list and the "@" stays text (that "@" opens nothing more; a new one does), no modifier on
    Enter, no checkbox; the rows follow the text typed before Return acts (rule 7). Each row is a person's row as in
    every list ("One list, everywhere"): the picture (the contact's photo where the store holds one, else the picture the
    sender pictures keep for the address, by the Mail list's rules, whether or not the list drew that sender this run:
    D-0115; else their initials; the row carries it, so the window fetches nothing), the name,
    their work and the address under it, "Person" dim at its end; someone already a recipient has "In To", "In Cc" or "In Bcc" beside it, since Enter then puts no one in
    To. A row that matches nothing is not shown; with no row the list closes and the text stays as typed. The text
    keeps the focus throughout.
  - **What Enter writes:** "@" and the contact's name ("@Anna Berg", the address where the contact has no name) over
    what was typed, linked to the person (`mailto:` their address, drawn as a link), and a space after it unless a
    space or a mark that ends a phrase follows; the caret after it. One step of Undo takes it back.
  - **To:** a person mentioned who is not a recipient goes in To as a token, checked as any token is; someone already
    in To, Cc or Bcc stays where they are. When the last mention of someone a mention put in To leaves the text
    (deleted, cut, taken back by Backspace), they leave To too, and Undo bringing the mention back puts them back; a
    token taken out of To by hand is the person's choice, and the mention left in the text puts no one back. What a
    mention put in To is known while the composer is open; a draft opened again keeps its recipients as they are.
  - **Backspace** at a mention's end takes its last word and the space before it while it has two words or more
    ("@Anna Maria Berg", "@Anna Maria", "@Anna"), the rest still linked to the person; with one word left it takes the
    whole mention. A word is what spaces part ("Anne-Marie" is one). Anywhere else, and with a selection, Backspace is
    the text's own, and text typed within a mention stays part of it. Whether a run is a mention is the core's
    answer alone (Proton's address check, `cera_core::mentions::kept_units`), asked of it per key press
    (`ComposerRequest::Backspace`); keys pressed while it answers wait their turn and are never lost.
  - **The link to the person is the draft's own HTML:** a mention is a run of text linked to `mailto:` an address whose
    words begin with "@" (`<a href="mailto:anna@example.com">@Anna Berg</a>`), kept at Proton as any link, read back as
    a mention when the draft opens, and sent as it is: every mail app shows it as a link that writes to the person.
    Outlook's and Gmail's mentions are the same kind of link, so a mention in a reply's own text reads as one.
  - **On GNOME** (built 2027-01-01; a plain-text draft's names and the hover card 2027-01-02): a popover under the "@" that takes no focus, the rows drawn as Go To's person rows
    (the picture, the name over their work and the address, the note and the kind), the link in the accent colour as
    every link of the text. **On the Mac** (built 2027-01-01, W21P2): a panel under the "@" that never takes the focus (a child window of the
    composer's, so the text keeps the caret and the keys), not `NSTextView`'s own completion panel, which shows words
    only; its rows the same as Go To's person rows (the picture's initials in a circle, the name over the address, the
    note and "Person" dim at the end), the first highlighted, ↑ ↓ and ⇞ ⇟ moving, Return or a click taking the
    highlighted row, Escape closing it with the "@" left as text; what Return takes is what is on the screen for the
    text as it is (a list not yet caught up with the text is brought up first, rule 7); the mention a link in the
    accent colour; Backspace as above, read from the core's `shortened` (`mentionKept`), with one step of Undo for a
    mention written and for a word taken back. Text typed or pasted at the edge of a kept block (a click below the
    text puts the caret at the end of the Proton footer or a signature) starts a paragraph of its own and is part of
    the document like any other: nothing typed is ever lost, and a mention typed there adds its person to To.
    Mentions in a plain-text draft and a mention's card on hover (below)
    come to the Mac after the core's plain-text half (D-0093).
  - **Hovering a mention** (the same decision: "Hovering it should also show the contact card if possible"), in a
    plain or a rich draft while the composer is open, shows the person popover after a short pause, taking no focus
    so the typing goes on: the contact's card for a contact of an open account, Add to Contacts… for an address that
    is none, as a token's click shows it ("Moving between the windows", 1).
  Flatpak impact: none.
- **Sending, built on GNOME (2026-12-27):** Send (Ctrl+Return, taken before the text view's own new line) closes the
  window at once; the message goes through the action queue (`linux/cera/src/sending.rs`). The Mail window shows
  "Sending…" with Undo for as long as Proton holds the message (its undo-send delay, which Proton's answer to the send
  gives), and Ctrl+Z does the same while the toast shows; then "Sent". The message is in its conversation at once,
  open with its text, from the moment Send is pressed and through the delay, as in Proton's web app, whether it was
  written in the conversation or in a composer window (beta feedback, 2026-12-28); it is shown from the store, with
  nothing asked of Proton but the send. Undo before the message has left (offline, or
  still queued) cancels it in the queue, with nothing asked of Proton; while Proton holds it, Proton gives it back;
  after the delay, "Too late to undo: the message was delivered". Undo opens the message in a composer window as it
  was. Offline the toast says "Offline: the message is sent when Cera is back online", and the message goes, then
  says "Sent", once Cera is. Refused, the toast says "Not Sent:" and Proton's reason in words, with Open Draft, and
  Retry only where sending it again as it is may help (not for an address that does not exist, a message too large,
  a time that passed: those need the draft changed first). With no Mail window open, a notification stands for each
  toast ("Sending “…”" with Undo; "Message not sent" with the reason, Open Draft and Retry), and Cera stays running
  until the outcome is known; a message sent says nothing then, as the person asked for it. Outbox (queued and
  failed sends as rows) is a place of the sidebar after Drafts, listed while it holds a message.
- **Schedule Send, built on GNOME (2026-12-27):** Send's arrow lists Proton's times with the day they mean
  ("Tomorrow, 28 December at 08:00", "Monday, 4 January at 08:00", in the desktop's clock format), Monday left out on
  a Sunday, when it is tomorrow's, as Proton's web app does; **Custom…** only where Proton allows a time of one's own,
  a paid plan (the SDK's `is_custom_datetime_available`, the web app's upsell): a dialog with a field to type a time
  in (English and Danish, `fri 14`, `in 3 days at 10`, `om 2 dage kl. 10`; every reading a row under it where a text
  reads two ways), a calendar and the time of day in the desktop's clock format, the time it means said below before
  Schedule ("Sends Monday 28 December at 08:00"), Schedule offered only for a time from two minutes to 90 days ahead
  (Proton's web app stops at 90; typed times, 2026-12-31: "Proton schedules a message at most 90 days ahead"). A free plan schedules at Proton's times
  (checked with the lab accounts, 2026-12-27). The toast says "Scheduled for Monday 28 December at 08:00" with Undo
  (and Ctrl+Z), which takes it out of Scheduled into the composer. A scheduled message in Scheduled shows its notice
  "Scheduled to send on 28 December at 08:00" with **Edit…**, which asks first ("Edit Scheduled Message?": it moves to
  Drafts and is not sent until sent or scheduled again, Proton's web app's "Edit and reschedule"), then opens it in
  the composer. Cancelling needs Proton at once, so offline it says so and nothing changes.
- **Attachments, built on GNOME (2026-12-27):** Attach (the paper clip; Ctrl+O, Ctrl+T) opens the file chooser for
  several files at once. Files dropped anywhere on the composer attach ("Drop to Attach" over it while they hover), and
  files pasted attach; a picture (PNG, JPEG, GIF, WebP) dropped on the text goes in where it is dropped, and a picture
  pasted as a picture (a screenshot) goes in at the caret; in a plain-text draft both are files. Files show as chips in
  a strip between the text and the bottom bar: the file's icon, or a thumbnail for a picture attached here; its name;
  its size as Proton's apps say it (1024 bytes to the kilobyte); a spinner while it uploads (the SDK tells no share
  done, so there is no bar), the network's mark while offline, or a warning in the error colour with Retry, the reason
  in its tooltip, when it failed; and × to remove it. Delete or BackSpace on a focused chip removes it, as on a token;
  Escape keeps the composer's Escape order, since the key that closes the window should not be one that throws a file
  away (decided by the agent building it, for the maintainer to confirm). Files over Proton's limits (25 MB in all,
  pictures in the text counted; 100 files) and folders are refused at once, every file of the drop or choice, with a
  note over the composer naming the limit ("report.zip would make the message 26 MB: Proton sends at most 25 MB in one
  message"), before anything is copied. Send waits for the files: while one is being attached, uploading or failed,
  Send and Schedule Send are not offered and Send's tooltip says which ("wait for report.pdf to upload", "report.pdf
  did not upload; retry or remove it"). A new message with files is not one with nothing written; a forward's own
  files leave it so. Files save with the draft and show when it opens again; a forward begins with the original's
  files (its pictures in the quote). A picture deleted from the text leaves the draft on closing or sending, not at
  once, so an undo can put it back. Files over Proton's limits, or a folder, are refused as the drag comes over the
  composer: in place of "Drop to Attach", the hint says why in the refusal's words while they hover, in the error
  colour and with no accent ("big.bin would make the message 26 MB: Proton sends at most 25 MB in one message"), and
  the drop is declined, nothing attached. The drag's icon is the file manager's, which Cera cannot word, so the reason
  is on the composer (`docs/design/drag-and-drop.md`, rule 5). **Alt to ask (built 2026-12-28):** a picture dropped on the text of a rich draft with Alt held (Mutter's Ask; the
  key is read at the drop) opens a small menu at the drop, **Inline** (in the text where it was dropped) and **Attach**
  (as a file); a choice acts on a click or Enter, there is no modifier on Enter, and Escape or a click away does neither.
  Without Alt the picture goes inline as before; files that are no picture are attached either way. **A chip dragged
  out (built 2026-12-28):** an uploaded file's chip drags out as the file, written to the person's own staging folder
  only when the receiving app asks, as a message's attachment card does (the file is read from the SDK, decrypted into
  memory, one request at most); a chip still uploading, failed or waiting for the draft's first save does not drag. Flatpak impact of both: none (the staging folder is the sandbox's own runtime folder, as a card's; the language is kept in the data folder).
- **Password, built on GNOME (2026-12-27):** the lock in the bottom bar (or Password… in the "…" menu when narrow)
  opens a popover, "Password Protection": what outside recipients get ("Recipients outside Proton get a link and open
  the message on Proton's page with this password, for 28 days. Tell them the password another way. Proton users get
  it as usual."), Password and Repeat (hidden as typed, each with its eye), Hint
  (optional), a line saying what Set would do or why it cannot yet ("At least 8 characters", "The two passwords
  differ"), Set (Return in Repeat too) and, when there is a password, Remove. Set, the button shows the accent colour
  and "Password"; the line above the body says "Password protected: recipients outside Proton open it on Proton's page
  with the password (hint: “…”), for 28 days." with Change (the popover again, the password typed afresh, the hint
  kept) and Remove; the tokens of every recipient the password reaches take the lock (an outside address with no key, one signed only, one
  with a PGP key of its own, and a Proton address that has turned end-to-end encryption off; a Proton address with its
  keys keeps its own), their tooltip "Password protected:
  opened with the password on Proton's page". The password stays with the draft (in Cera's store, never at Proton,
  which keeps none for a draft) and is there when it opens again; the password itself is never shown again, only that
  there is one and its hint. The 28 days are Proton's for the message's page; Cera sets no expiration of its own with
  a password (Proton's web app puts one of 28 days in Expiration; Proton's SDK, which Cera follows, does not).
- **Expiration, built on GNOME (2026-12-27):** the hourglass (or Expiration in the "…" menu when narrow) opens its
  menu, each choice saying the time it means as the menu opens: "1 Hour, until 15:04", "1 Day, until tomorrow at
  14:04", "3 Days, until Wednesday 30 December at 14:04", "1 Week, until Sunday 3 January at 14:04", Custom…, and
  Remove Expiration while one is set. 1 hour, 1 day and 3 days are Proton's own and count from the send, so the time
  is the one a send now gives; 1 week and Custom… are a time (the SDK has no week of its own). Custom… is the time
  dialog Schedule Send's Custom… uses (`crate::time_dialog`, one for Snooze, Schedule Send and Expiration, with its
  typed field: `3 dage`, `fredag 12`), "Expires At", the time it means said under it ("Expires Monday 28 December at
  08:00"), Set only for a time from 15 minutes to 28 days away (Proton's). Set, the button shows the accent colour and
  "Expires in 1 day" (for a time, how long until it: "Expires in 6 days"), and the line above the body says when and
  whom it reaches, with Change (the menu again) and Remove: "Expires 1 day after it is sent, for every recipient and
  in your Sent." An expiry reaches Proton's own addresses, and outside recipients only while the message has a
  password, so a recipient outside Proton without one is named: "bo@example.com is outside Proton and cannot receive
  an expiring message: it stays in their mailbox. Set a password to include them."; one still being checked, "Not
  known yet for …". Send then asks first, as Proton's web app does: "Send Without Expiration to 1 Recipient?", naming
  them, with Cancel, Set Password… and Send Anyway (destructive). A scheduled message's 1 day counts from its scheduled
  time, not from when it is handed to Proton. The expiry stays with the draft as the password does. The choice in
  force is marked in the menu, a radio item each (1 Week stays marked in the window that chose it; opened again, its
  time is a time, and Custom… is marked).
- **Attach Public Key, built on GNOME (2026-12-27):** in the "…" menu, a check item (GNOME's toggle in a menu: the
  mark is the draft's state), above Discard Draft…. A draft begins with the sender's public key attached when the
  account's Proton setting says so (Attach Public Key in Composing), and without it otherwise; the item puts
  the key on this draft or takes it off. The key is a file of the message ("publickey - jane@proton.me -
  0x1A2B3C4D.asc"), so it shows as a chip like any file, its × the same as taking the check off, and it is kept with
  the draft and goes with the send as Proton's own apps attach it; before the draft is first saved it says "attached
  when the draft is saved", with no spinner, and holds no Send. Changing From keeps the choice for the new address,
  within an account or to another account's address; a key forwarded with a message is not the sender's and leaves
  the item unchecked. Turning it on in a new message asks Proton nothing until the draft is saved, and the key alone is
  not something written: a new message with only the key still goes on closing. Checked with the lab accounts: the
  key sent from Jane arrived on John's side as `application/pgp-keys`, the same key.
  **The key's chip** (decided on the maintainer's word, 2027-01-01, D-0032: "I want a moden and
  sleek feel. Reason on what is and make the decision."): a key icon and **Your public key**, the file's name in its
  tooltip, instead of the file's name; a spinner while it uploads, a warning with Retry when it fails and × as every
  chip has; no tick when uploaded, since a file is done when its spinner goes, as in the common mail apps. No size
  either: a key is a few kilobytes, and its size stays in the tooltip (decided by the agent building it, for the
  maintainer to confirm). Only the sender's own key is drawn so; a key forwarded with a message is a file like any
  other. Built on GNOME (2027-01-01; the words are the core's `window::file_title` and `file_spoken`, Adwaita's key)
  and on the Mac (W21P2, 2027-01-01: SF Symbols' filled key, the title and the spoken line from the core, the size
  left out, a small spinner after the name while it goes as every file's chip has, and the file's name in the tooltip).
  Flatpak impact: none.
- **Plain Text and Rich Text, built on GNOME (2026-12-27):** a radio pair in the "…" menu, Rich Text and Plain Text
  (GNOME's radio items: the mark is the draft's format; a menu, not a list on Go To's engine), and Ctrl+Shift+T
  switches to the other. A new message begins as the account's Proton setting says (Format for New Messages, in
  Preferences, Mail, Composing), a reply as the message it answers is written (the SDK's), a draft as it was saved.
  To plain text, Cera asks first when something would be lost, saying what: "Switch to Plain Text?", "The formatting
  is lost, and the 2 pictures in the text are removed." (or "the quoted message becomes plain text" for a quote
  written as HTML), with Cancel and Switch to Plain Text (destructive); with nothing to lose (plain words, the
  signature) it switches at once, and so does a new message with nothing written yet (Proton's "Sent from Proton
  Mail" with its link is the account's, not the person's), which stays one with nothing written. The text becomes what a plain message says: a line per paragraph, a list item
  after "- " or its number, a quote after "> ", a link's address after its text, the quoted original by its lines
  under Proton's "Original Message" line, still kept as it was; the pictures in the text leave the draft at once, as
  Proton's web app takes them (else Proton would send them as files no one sees). To rich text nothing is asked: the
  text is kept as it is, a paragraph per line, the quote still kept. In plain text "Aa" and the format bar hide and the
  format keys do nothing; a picture dropped or pasted is a file; back in rich text the bar is as "Aa" was last left.
  The format is saved with the draft (its MIME type at Proton), so a draft opens again as it was left, and the send
  writes it. Changing From keeps the format, to another account's address too. Paste without formatting
  needs nothing of its own on GNOME: GTK's text view pastes text alone, never another app's formatting, and what is
  pasted takes the marks of the text where it goes, as typing does, so Ctrl+V is already without it.
- **Forward as Attachment, built on GNOME (2026-12-27):** on the Reply button's arrow and in the conversation's menu,
  beside Forward, and among Go To's commands on the selection (one row, not in Drafts or Scheduled, as Forward). It
  opens a new message in a window of its own from the account's default address, its subject "Fw: …" as Proton's
  forward writes it, nothing quoted, and the conversation's newest message (the one Forward would quote) attached as
  a file named by its subject ("Budget for 2027.eml", `message/rfc822`): the message's own headers as Proton keeps
  them, its body as it was sent (not as cleaned for showing) and its files. The file shows as a chip like any other,
  "attached when the draft is saved" with no spinner until then, and is one the message began with, so closing with
  nothing written throws the message away; nothing goes to Proton until the draft is first saved (adding a recipient
  saves it), it holds no Send, and nothing is written to the disk in the clear. A message too large to send
  attached is refused before anything is fetched, in the attachments' words. Rows dragged from the list onto a
  composer (built 2026-12-28) attach as `.eml` files, one per message, a conversation each of its messages, written
  when dropped and not while hovering; the card says "Attach as a file" (or "Attach its messages as files" for a
  conversation), and a draft is refused ("A draft is not a message yet") (`docs/design/drag-and-drop.md`, sections
  3 and 8). A composer that is a dialog over the window takes no drag from the list behind it; an inline reply or a
  composer in its own window does.
- **Sign, left out (2026-12-27):** signing mail to outside recipients follows the account's setting ("Sign external
  messages", Sign Messages to Outside Recipients in Composing) and a contact's own, which the SDK reads at each send;
  none of Proton's apps, the web app included, offers it for one message, so neither does Cera. Request Read Receipt,
  which Proton's SDK could not carry, is built through Cera's patch (the maintainer chose to carry one, 2026-12-28).
- **On GNOME:** an `AdwWindow` whose header bar holds only the title (the subject, or "New Message") and the close
  button. Everything about sending is in one bottom bar, so the inline reply, which has no header bar, has the same
  layout: at the start "Aa", Attach, Password, Expiration and the "…" menu; at the end the draft's state and Send, an
  `AdwSplitButton` with Schedule Send's choices on its arrow (GNOME puts the affirmative action at the end). The format
  bar, when shown, sits just above it on the same surface: flat buttons in groups (B, I, U, S as letters; the lists,
  Indent, Outdent; Quote More and Quote Less with a quote glyph; a chain for Link…; a T with a cross for Remove
  Formatting), wrapping to a second line in a narrow window, so the window always reaches its least width of 360
  pixels. The fields have one left edge: the labels left-aligned in a column whose edge is the body's, every value
  starting at the same place, every row the same height (44 pixels) with its label on the first line, so a row grown
  by tokens keeps it there. From's address is in the text's weight with a chevron; Cc and Bcc are small, quiet and
  side by side. When Password or Expiration is on, its button shows the accent colour and its words ("Password",
  "Expires in 3 days"), and a slim row above the body says what the recipient gets, with Change and Remove. Below
  540 pixels Password and Expiration fold into the "…" menu, which then shows the accent colour while either is on.
  The draft's state ellipsizes rather than widen the window, its whole text in a tooltip. Undo Send in a toast;
  "Draft saved" on close with Open (closing was not destructive: there is nothing to undo, and the button reopens the
  draft). Escape closes an open popover, the spelling menu, a mention's list or a dialog first, then the format bar,
  and only then the window (an inline reply: closed when nothing is written, else left, D-0066 above); hiding the bar
  with Escape is not remembered. Folded to one pane, a pushed page. libspelling for spelling; the language chosen in its menu (Languages) is kept in `composer.json` with the
  format bar's state, for every composer and run (checked on the VM, 2026-12-28), and the system's is used if its
  dictionary is gone.
- **The layout on GNOME follows the independent review** (`docs/design/review-composer.md`; "we follow the
  recommendations here", maintainer, 2026-12-26). Its open questions, **decided by the coordinator, 2026-12-26, for
  the maintainer to confirm:** (1) Send at the end of the bottom bar, GNOME's convention, as a split button with
  Schedule Send; (2) the format bar hidden at first, and shown or hidden as "Aa" was last left in any composer (kept
  on this computer, a view of Cera's own); (3) Send disabled until there is a valid recipient, its tooltip saying why;
  (4) Password and Expiration as buttons with their state, and the row above the body while one is on; (5) Escape
  closes a popover or the format bar before the window; (6) the account's colour in the composer waits for account
  tints; (7) the inline reply's collapsed fields come with it; the view needs nothing of the window but its title and
  closing; (8) Discard Draft stays in the "…" menu with its key, and the footer has a trash button for it at the far
  left with the draft's state beside it, apart from Send (maintainer, 2026-12-29 and 2026-12-30). **Built:** Attach, Password,
  Expiration and Attach Public Key (above).
- **Settled with the first part on GNOME (2026-12-26):** New Message on Ctrl+N (the window's new item), in the list's
  header bar, the main menu and Go To, from the account whose mailbox shows (the first when merged). The title is the
  subject, else "New Message", with ", <account>" in the window's title when two or more are open. Choosing another
  account's address in From moves the draft there: a new draft with what is written, the old one thrown away.
  "Nothing written" is nothing, or only what the message began with (the signature, Proton's "Sent from Proton
  Mail"); such a message is never saved and goes on closing. A row of Drafts shows the draft in the reading pane, open
  for writing in the inline reply's card: its fields folded to one line ("To Anna Berg") with Pop Out beside them, the
  body below and the footer with Discard and Send, so a draft is edited where it is selected (maintainer, 2026-12-29).
  It opens once the selection rests on the row, the focus staying on the list, so rows passed with the arrow keys open
  nothing; another row chosen saves it if it changed, with no toast, since it is still in Drafts. Return or a double
  click moves it to a window of its own, everything in it kept, and the pane says "Being written in a window of its
  own" with Show Window, and shows the draft again once that window has closed and saved it; the "Draft saved"
  toast's Open, or any other way to the draft, brings up the composer that has it, never a second. A draft written as
  an inline reply in its conversation says so instead. A row with no recipient shows the generic person picture in
  one steady colour, never initials. In the body: Shift+Return breaks a line within a paragraph; Tab and Shift+Tab (and Indent and Outdent) nest
  a list item and take it out; Ctrl+Shift+7 and Ctrl+Shift+8 make a numbered and a bulleted list, and Ctrl+Shift+Y
  removes formatting (`docs/shortcuts.md`); Return on an empty item ends the list; BackSpace at the start of an item
  or a quoted line takes it out a step; a link takes `http`, `https` or `mailto` (an address with "@" becomes
  `mailto:`, anything else `https://`). An `https:` address or an email address typed becomes a link once a space
  or a line's end finishes it, and each one in text pasted, as Proton's composer links them, by the reading's rules
  (2026-12-29); Ctrl+Z straight after takes the link off and leaves the text, and Link… edits or removes it as any
  link. A plain-text message stays plain text. Kept parts show as their text, dimmed, a quote with its bar; the signature
  undimmed; none can be edited. Spelling where the system has libspelling.
- **On the Mac, the composer to be as Apple Mail's** (the maintainer, 2027-01-02, D-0147: "i do think this is what i wanted", "147 approved"): no window title; the formatting opened from the
  toolbar as a format strip at the text's top, in place of the small bar at the bottom; no trash at the bottom left
  (Discard Draft stays in the menu bar); Send as Apple's; no "…" menu ("we have nothing for it"); Cc and Bcc folded
  away by default, as on GNOME; the signature undimmed, as on GNOME, and sent in the text's own colour. The designer's
  pass (D-0148) does this with the rest of the Mac app. What follows is what was built.
- **On the Mac (built with 10C, 2026-12-30):** a window per message, Mail's toolbar: Attach and Password, Expiration,
  a "…" menu of the core's offers, and Send at the end with Schedule Send's choices and Attach Public Key in its menu;
  From, To, Cc (Bcc on ⌥⌘B) and Subject as labelled rows above the text. The bottom bar groups the trash and the
  draft's state as `[trash  Saved]` at the far left, plain, set apart from the formatting tools at its end (B, I, U, S,
  the lists, Outdent and Indent, Link…, Remove Formatting), which show in a rich message only; Discard Draft is in the
  menu bar in the menu's destructive style (maintainer, 2026-12-30). Undo Send, a scheduled message's Undo, "Draft
  saved" with Open and "Draft discarded" with Undo are rows at the Mail window sidebar's foot, the newest Undo on ⌘Z.
  The text is an NSTextView over the core's lines (`mac/Mail/Composer/BodyText.swift`): kept parts refuse edits, list
  markers are the core's, a paste is plain text. It keeps spelling, substitutions, Dictation, Services and Writing
  Tools (maintainer, 2026-12-26), which run only when asked. Not yet: Insert, the person popover on tokens, dragging
  tokens, linking an address as it is typed.
- **On the Mac, the inline reply and a draft in the pane (10B2, 2026-12-30):** the same view, hosted by the conversation
  (`mac/Mail/Composer/ComposerView.swift`, `InlineReply`). Reply, Reply All and Forward open a card at the newest end
  of the conversation (the top, the foot when it reads oldest first), its fields folded to one line ("To Anna Berg")
  with Pop Out beside them (a click on the line unfolds them; Forward starts unfolded, having no one to answer), the
  text, the format tools and the bottom bar `[trash  Saved]` ... Attach, Password, Expiration, "…", Send with Schedule
  Send in its menu: the card has no toolbar. The reply's own draft is not also shown as a message (the core tells the
  draft's id with the state). One reply per conversation: another Reply goes to the one begun, and it stays while
  another conversation shows. Escape leaves the card with the draft kept; Pop Out hands the open session to a window
  without opening it again; with Reply in a New Window on (Settings, Mail, Composing) each opens in a window at once.
  Cmd+K stays Go To's in the card (Add Link is its button there). Closing the card's session in the core (Discard,
  Send, an account gone) removes the card and never the Mail window. A draft selected in Drafts shows in the pane in
  the same card after a short rest on the row, so a list scrolled with the arrow keys opens none; a draft being
  written in a window or as a reply says so, with Show Window (the core's pages `draft-in-window` and
  `draft-in-reply`). Pop Out and a double click on the row move it to a window; closing that window brings the card
  back. Not yet: Return on a row, Pop Out on a key, reopening the inline composers after the core restarts.

## The Calendar window

**What it takes from whom.** Calendar.app is the base on the Mac and leads where GNOME has none (Day and Year, the
invitations inbox, the popover that edits in place, its keys); GNOME Calendar gives GNOME's structure and editor.
Fantastical brings natural-language entry; Notion Calendar the second time zone and Join from the menu bar; Amie
dragging mail in.

**Layout:** sidebar and grid.
- **Up Next** (the maintainer, 2027-01-01, D-0072; built on GNOME as W21P3): a list in the Calendar's sidebar, above the
  mini month, of today's events still to come, in the order `cera_calendar::up_next` gives (timed ones by their start, an
  event that began and has not ended first among them, all-day ones after; a declined or cancelled one is not there).
  Each row is the calendar's colour as a bar, the title, the time ("14:00 to 15:00"; the next event alone adds " · in 8
  min", or " · now" once begun), the place, and **Join**, named by its service ("Join Proton Meet"), under them on every
  event with a meeting link: the accent's filled button from ten minutes before until it ends for a service Cera names, a
  plain one otherwise. A click on an event opens it in the window; with nothing more today the list says "Nothing more
  today". **Off by default** (it rules out Up Next on by default, D-0072), turned on from the main menu's **Show Up Next**
  (GNOME's Calendar has no View menu; the entry is a check in the main menu, and Go To offers "Show Up Next" or "Hide Up
  Next" over the window) and in Preferences, Calendar, View (Show Up Next); the setting is Cera's own, on this computer
  (`Preferences::show_up_next`, `settings_rows`' `show-up-next`). It is the store's reading alone (the tray's, once a
  minute and as the store changes: `OpenAccount::tray_reading`) and asks Proton nothing; it is drawn again every half
  minute for the countdown and the events that ended. The same list serves the Mac's menu bar panel (D-0064). The core's
  rows for it (`cera_core::calendar_up_next`, every word and order) are also what the Mac's Calendar receives as its
  period's `up-next` and `up-next-event` rows (`cera_wire::calendar::PeriodRow`), today's whatever period is shown, read
  from the store, present only while the setting is on, with Join's words, link and prominence on each row and the
  event's key as any event row's (so opening one is an event's). The Mac's Calendar draws them in its sidebar above the
  mini month (W21P7): the heading with the count at its trailing end, each event a bar of its calendar's colour, the
  title, the time and the place, Join under it as a small button, filled where the core says prominent; a click selects
  the event with its card open, today shown first where the period does not show it. Its Show Up Next is in Settings,
  Calendar, View, and the View menu's **Show Up Next** or **Hide Up Next**, worded by the core from the period's head
  (`calendar_window::MENU_COMMANDS`, after the zoom items' words), sends the `show-up-next` command (it turns the
  setting over, for every window at once). Flatpak impact: none.
- **Reminders** (the maintainer, 2027-01-01, D-0082: "The reminders stuff is approved"; built 2027-01-02 on both):
  Cera Calendar on the Mac shows Apple's Reminders as Apple's Calendar does (EventKit, in the core process). **Not on
  GNOME:** GNOME's own Calendar shows no tasks, so Cera on GNOME shows none; data that is not Proton's is shown only
  where the platform's own app of that kind shows it (PRINCIPLES.md, 14; the maintainer, 2027-01-02, D-0130: "I
  concur with your conclusion. Approved."), and Evolution Data Server's task lists, built on GNOME on 2027-01-02, come
  out. **The platform's own, within its
  limits:** reminders are an outside feature shown in Cera, so on each platform Cera shows and changes only what that
  platform's reminder store keeps and its own apps show, and adds no field of its own; where the stores differ, the
  platforms differ (the maintainer, 2027-01-02, D-0110: "just accept the limits of each platform and move on. It’s an
  outside feature that is sown inside, that should respect the apps limit on each platform"). So there is no flag:
  EventKit exposes none (Reminders' own flag is set there, through Show in Reminders). **Only reminders with a date**, at
  their time as a rounded pill with a ring and the time before the title, or in the all-day row when they have no
  time, in their list's colour; a done one dimmed and struck through with its ring filled, an overdue one's time in
  red, a high priority's "!!!" before the title, a repeating one with the repeat glyph, its future instances shown
  dimmed, the next one completable only once the current one is completed, as Apple's Calendar shows them (the
  maintainer, 2027-01-02, D-0109: "Approved."). Completed ones are read back a year (D-0109). **The ring completes it at once**, with Undo ("Completed “Water the
  plants”"); a repeating one with a plain rule moves on to its next date instead ("…, next Thursday 7 January, 18:00"),
  as Reminders does (D-0109). **A click selects it; a double click, a force click or Return opens its popover**, as
  Apple's Calendar opens a reminder in Week and Month and as Cera's events open in every view (D-0109), the ring's own
  click completing it:
  title, date, At a Time and its time (09:00 when turned on, `rules::AT_A_TIME`; D-0109), list,
  priority, repeat (Never, Every Day, Week, Month, Year, and a rule of the store's own shown as Custom and
  kept), URL and notes, each written as it changes with Undo; then Mark as Completed (or Not Completed), Show in
  Reminders and Delete, with Undo.
  A read-only list's reminder shows its popover with the fields dimmed. **A drag moves it** (quarter hours in the
  hours, a day in the all-day row or Month; dropped on the all-day row it loses its time, dropped in the hours it gains
  one), with Undo. **New Reminder:** + makes a new event, as Apple's Calendar's does, with no menu, and the new
  event card's **Event | Reminder** switch makes a reminder of what is typed at the time chosen (the maintainer,
  2027-01-02, D-0130: "I think it’s just add event like on Mac. Then there is a “switch to being a reminder” thing on the layover just like Apple calendar. That removes the need for a button extra."). A new reminder is made at once ("New Reminder" where it has no title;
  decided by the agent) at the time chosen, else the next whole hour, in Reminders' default list, and its popover
  opens with the title selected. **The sidebar's group for this computer** ("On My Mac")
  holds one row, **Scheduled Reminders** (decided by the agent, as Apple's Calendar names it), off until the person
  turns it on; turning it on asks the system the first time (macOS's question in Cera's words).
  Turning it off hides them and reads nothing more. **Go To** has **New Reminder** and **Show Reminders** or **Hide
  Reminders** (each says what Enter does; the second is the sidebar row's other state, `cera_core::calendar_commands`,
  with no key). **In Month a timed reminder is a row
  as an event's is** (the core lays it out in the `dot` area: its ring where an event has its dot, its time light and
  small, its title semibold, no fill; the ring completes it), and an all-day one a bar. EventKit says when its store changed. Cera sends no
  notification of its own for a reminder (Reminders already does) and nothing of them to Proton, which has no tasks.
  Left out: undated reminders, subtasks, tags, smart lists, location reminders, copying them into Proton. The rules
  (which show, where, the words, the ring, a drop, a repeat moving on) are the core's (`cera_calendar::reminders`,
  `cera_core::reminders`); the Mac's store is an adapter. Flatpak impact: none (GNOME shows no reminders).
- **Sidebar:** a mini month (dots on days with events; **the period shown marked** (built on GNOME 2026-12-30, the
  calendar review's finding 9): Week's days a band of the accent's tint across the week, rounded at its ends, Day's day
  ringed, nothing in Month, Year and Agenda, whose period is the month or year itself; today the accent's filled
  circle, so today and the day shown never look alike, and a day's name for a screen reader says "today" and "in the
  week shown"; `cera_core::calendar_sidebar`), then per account (headings with two or more accounts): My Calendars,
  Shared with Me, Subscribed, Holidays, **a kind's heading only where the account has calendars of two kinds or more**
  (two headings over one group say nothing), and over a lone account's list, which has no heading of its own (decided by
  the agent, 2026-12-30, as Calendar.app heads a lone account's list); each row a check in the calendar's colour and its name, a person
  mark for shared, an antenna for subscribed. Space toggles the selected calendar; Ctrl+click (GNOME) or ⌥⌘-click
  (Mac) shows only that one. A row's menu (right click, the Menu key, Shift+F10): Show Only This Calendar, Get Info or
  Calendar Settings…, Share…, Import…, Export…, Delete Calendar… (asks first, then opens Proton's page for the calendar
  in the browser; password-scoped, with the external-link icon and the toast "Opened in your browser"; a holiday
  calendar's is removed in Cera after a question, as the booking section's note says). Built on
  GNOME: Show Only This Calendar, Calendar Settings…, Share… (for a calendar of the person's own), Import… (for one the
  person may write to), Export… (for one of the person's own or shared with them) and Delete Calendar….
- **Header (GNOME, maintainer, 2026-12-29):** at the **start** the search button and the sidebar's toggle, the pair
  of the window's top-left corner (here while the sidebar is hidden, in the sidebar's header otherwise, a folded window's overlay included: the
  rule under "Search"), then **New Event** (a "+", tooltip "New Event (Ctrl+N)": what the window creates is the
  content header's first thing, the rule under "Search"), and ‹ Today › as **one linked control** (previous, Today, next); in the **centre** the
  period's title, **in full** where there is room ("December 2026", "Week 53 · 28 Dec to 3 Jan 2027", "Tuesday 29
  December") and never cut by the view switcher; at the **end** Day, Week, Month, Year as a toggle group, then the
  ☰ main menu while the sidebar is hidden (the window's close button after it, the desktop's). **The title shortens
  in steps, never to an ellipsis:** "Week 53 · 28 Dec to 3 Jan", then "28 Dec to 3 Jan", then "Week 53"; "Tuesday 29
  December", then "Tue 29 Dec"; "December 2026", then "Dec 2026" (`Period::title_steps`, `calendar/step_title.rs`: the
  header takes the longest step that fits, the long title its tooltip). Folded (at most 1000sp) the toggle group
  moves to a bottom bar's middle; **tight** (at most 500sp, where the header cannot hold both) ‹ Today › moves to the
  bottom bar's start with the group at its end, so the header keeps its title and buttons and nothing clips at 360sp.
  Invitations with a count while any wait (the sidebar's row). **Against GNOME Calendar** (its source read, 2026-12-29):
  it puts the sidebar toggle and a sync indicator at the content header's start, the date as a button in the middle,
  ☰ and search at its end, the sidebar's header empty, and ‹ › Today and the view switcher with Add Event in a bottom
  bar. Cera matches the date in the middle; it differs on purpose: search and the sidebar's toggle as a pair in the
  window's top-left corner, as Settings has its search (the toggle always shown, in the sidebar's header while that is
  open), New Event at the content header's start (the create rule), the stepping controls and the views in the header
  on a desktop-width window, the bottom bar kept for narrow widths.
- **Views:** Day; Week (7 or 5 days); Month, its whole weeks sharing the window's height with today's in sight (built 2026-12-30; paged, ‹ › a month at a time); Year. Search results are a list (below). Year is built
  on GNOME (2026-12-27, below) and waits for the Mac with the rest of its window.
- **The calendar's colours (built 2026-12-29, maintainer, 2026-12-29: "both"):** Preferences, Appearance, **Colours**
  draws a calendar's colour Soft or Vivid, in both styles, and a label's with it. **Soft** (the default) is a 22% tint
  of the colour with a 3 point edge in it (32% when hovered) and the theme's text; in the dark style the colour is
  lifted first ("Soft in the dark", below).
  **Vivid** fills an event with the colour itself, with a 3 point edge 25% darker, its title and time in white or black,
  whichever has the higher WCAG contrast on it (the check mark's rule; `cera_core::colours`), and a hovered event a
  step (12%) *away* from its text, so it only gains contrast. **Every text meets AA (4.5:1):** white and black meet at a
  fill of relative luminance 0.179 with 4.58:1 each, so on any colour the better one is never under that, and no
  colour needs a lighter or darker fill to carry its text (tested over the whole sRGB cube, and Proton's twenty); the
  time is drawn at full opacity, never faded, since a faded word would not keep it. An **unanswered invitation** keeps
  its hatching (30% of the colour) with a heavier outline (2 points, 4 on the edge) and the theme's text, which the
  hatching leaves above AA; a **declined event** (Show Declined Events) is outlined with a strikethrough and the
  theme's text, not faded, since fading a fill drops its text under AA. A **label's chip** in a message list is the
  name in the label's colour on a quiet pill in Soft, and a pill of the colour with white or black text in Vivid. What
  was solid stays: the agenda's dot, the sidebar's check mark and its labels' dots, the mini month and the year's
  heat (the accent's, never a calendar's colour). Proton's colours stay data: Cera only chooses the text on them. The
  choice is Cera's own, and the Mac's Cera Calendar draws it the same way from the core's fills (FM2, 2027-01-01). *Looked at (source read 2026-12-29):* Proton's
  web calendar fills an event with the colour and always white text, with an edge 5% darker; an unanswered invitation is
  outlined and hatched on the window's ground, and a declined or cancelled one is outlined on the window's ground with
  the theme's text, struck through. GNOME Calendar fills an event with the calendar's colour and sets its text light or
  dark by a fixed intensity threshold of the colour (`gcal-event-widget.c`), not a contrast. Taken: Proton's fill with a
  darker edge, its outlined declined and hatched unanswered events, and GNOME Calendar's choice of white or black text by
  the colour, by WCAG contrast instead (Proton's always-white fails on its light colours).
- **Soft in the dark (built on GNOME 2026-12-30, the calendar review's finding 4; decided by the agent, 2026-12-30, on the
  review's recommendation):** a tint of a dark colour on a dark window is a dark shape on a dark ground (Proton's
  default blue `#273eb2` had 1.8:1 for its edge and 1.1:1 for its fill on libadwaita's `#222226`; six of Proton's twenty
  were under the 3:1 WCAG asks of a graphic). In the dark style only, Soft's colour is **lifted**: the calendar's colour
  mixed toward white by the least whole percent that gives it 3:1 against the window (at most 20% for Proton's twenty:
  `#273eb2` becomes `#5265c1`), and **the lifted colour makes every Soft fill**: the edge and its 3 point line, **32%**
  of it in the window's ground as the fill (**37%** hovered, as far as white text allows at AA), 10% (18% hovered) of it
  for an event that has ended, the opaque ghost's fill, and the dot of a list row and a Month dot row. The words are
  the theme's, which keep AA on every colour (tested over the whole sRGB cube). Light Soft and the colours' other
  uses are as they were (the mini month keeps the colour itself). **Every other mark of a calendar's colour on the dark window is the lifted colour
  too** (the events flow review, D18; built on GNOME 2026-12-31): the sidebar's check (its box and tick), an unanswered
  invitation's hatching and outline, and the dashed outline of an event waiting for Proton. Light keeps the colour
  itself. The figures, against `#222226`, tested over Proton's twenty colours and the default blue
  (`a_calendars_marks_have_three_to_one_in_the_dark`): the raw colours go as low as **1.77:1** (Soil), and seven of
  the twenty-one are under 3:1 (the default blue 1.83:1); the lifted colours are all **3.01:1 or more**, and the
  tick on a lifted check keeps 4.5:1. **The same rule for the rest** (LB4, built on GNOME 2026-12-31): **Vivid's fill is the lifted
  colour in the dark** (`Fill::styled(colour, dark)`: `#273eb2` is `#5265c1` there, its text, hover and edge made of
  that, the text at 4.58:1 or more as before, tested over the whole sRGB cube and Proton's twenty; Proton's colour
  itself in the light style); a **label's dot in Mail's sidebar**, a folder's coloured icon and the colour menu's
  swatches there, the **swatches in Calendar Settings**, and the **dots of Preferences' Folders and Labels and of
  Contacts' groups** and their editors' swatches (2026-12-31), are graphics and drawn in the lifted colour (3:1 on
  the window, the lowest of the twenty-one 3.01:1); and a **label's name on its chip is text**, so in either style it is
  the label's colour moved toward the window's text colour (black in light, white in dark) by the least step that
  gives it **4.5:1** on the chip at its worst (a row selected and hovered, 13% of the text colour under the chip's
  10%; `colours::chip_text`): the colours themselves are under 4.5:1 for 18 of the twenty-one in light (the lowest 1.60:1,
  Fern) and all twenty-one in dark (1.12:1, Cobalt), and moved they are 4.50:1 or more
  (`a_labels_name_on_its_chip_has_four_and_a_half_to_one`). It is `cera_core::colours::Soft` (`Soft::of(colour, dark)`), tested
  over Proton's twenty, so the Mac draws the same; GNOME makes every colour's styles again when the style changes, and
  **Preferences' Soft and Vivid samples are drawn by the same rule** (a sample is the default blue, an orange and a
  green, as the grid draws them in the style shown).
- **The event on the grid (built on GNOME 2026-12-30, the review's V8, `docs/design/events-overhaul-review.md`;
  maintainer, 2026-12-29: "much of my issues are with design"):** an event reads title first, and the day's number is
  what a head is scanned by. The **title is semibold** (600) and the **time is smaller (0.8em) and regular**, dimmed
  to 80% in Soft and **never dimmed in Vivid**, where a faded word on the colour's fill would drop under AA, so there
  weight and size alone set the time apart. A tile too short for two lines (under 36 pixels) is **one line, "Standup ·
  09:30"**: the title, then its start, light and small, and a line cut short loses the time first, so the title is
  what stays (a narrow column of an overlap shows "Standup" before it shows a time); Month's bars put the start
  before the title ("09:30 Standup"), light and dim, the title after it semibold; the all-day row has the title
  alone. A **day's head in Day and Week** is the weekday small and dim and the **date's number large** (1.5em,
  semibold), today's number in the accent's circle (as Month's number is) with its weekday in the accent. Month's
  numbers are semibold, those of other months regular and dim. **The event selected** (the one the focus is in, while
  its popover is open too) is **outlined in the accent**, 2 points and a point outside its edge, in Soft and in Vivid,
  light and dark, whatever the calendar's colour; the fill only changes on hover. Looked at on the GNOME VM, Day, Week
  and Month, both styles, Soft and Vivid.
- **Titles wrap, the past is quieter (built on GNOME 2026-12-30, the calendar review's findings 2 and 3; question 1
  taken as recommended by the maintainer, 2026-12-30):** a tile tall enough for two lines **wraps its title by word**
  (by character only for a word longer than the tile) over the lines it holds less the time's, then the time on a line
  of its own; a tile under two lines' height stays "Standup · 09:30". The lines are counted above the first event drawn
  over the tile, so a stacked event never covers a wrapped line (`cera_core::calendar_zoom::tile_lines`, each
  platform measuring its own font; `Block::covered_from`). **An event that has ended** is drawn quieter in Day, Week
  and Month, the same in Soft and Vivid: its fill drops to 10% of its colour (18% hovered), with its colour's edge and
  the window's text, **never faded words**, so every word keeps AA (tested over the sRGB cube on libadwaita's light
  and dark grounds, `cera_core::colours::PAST_FILL`). Vivid's past is drawn as Soft's past, not Soft's present: one
  look for "done" in both styles, the quietest that still shows the colour (decided by the agent, 2026-12-30). An
  unanswered invitation keeps its hatching and a declined event its outline. It changes the minute the event ends.
  Agenda, search and the cards are lists and stay as they are. Soft's fills are mixed into the window's ground, not
  laid over it, so an event drawn over another hides the one under it.
- **Month's dot rows (built on GNOME 2026-12-30, the calendar review's finding 5; the details decided by the agent,
  2026-12-30):** Month shows the month's whole weeks (five or six) sharing the window's height, so today's week is
  always in sight, and each day holds more than a bar's rows: an **all-day or several-day event stays a bar**, across
  its days and above everything else, and a **timed event is a dot row** in its day below the bars: the calendar's dot
  (the lifted colour in the dark), its start light and small, its title semibold, **no fill**, one line at 0.85em in
  16 points (a bar takes 24), so about **one and a half times as many events fit a day** (four dot rows and a count where
  two bars were). An event that has **ended** has a **ring** for its dot (its words never fade), an **unanswered
  invitation** a hatched ring, a **declined** event its struck title, one waiting for Proton a dashed outline; hovered, a
  row takes a faint wash. What does not fit is counted in the day's last row ("4 more", which opens the day); the bars
  leave one dot row, and overflow into their own "N more". The rule is the core's, in the platform's own unit, so the
  Mac's Month takes it as it is: `cera_calendar::view::lay_out_month` (`MonthSizes`: what a week has under its number, a
  bar's row, a dot row; per day its dot rows' top, the events shown, the count). The room is counted in steps of 8
  points, and a week is drawn again in place only when a step changes. **Paged, not scrolled** (maintainer, 2027-01-01): the
  review asked for a continuous scroll from month to month; Month steps by a month (‹ ›) so today's week is always
  whole in view, and the weeks already fit, so nothing is cut at the window's foot. Changed only if the maintainer
  asks.
- **The narrow window's Agenda and Today (built on GNOME 2026-12-30, the calendar review's finding 7):** Agenda opens with
  **today's heading at the top** and the month's earlier days folded into one row above it, **"Earlier this month: 3
  days"** (`cera_calendar::view::agenda_from`, `earlier_words`), reached by scrolling up, a press unfolding the days in
  place with the scroll following so today stays where it was; a month that does not hold today opens at its first
  day with no row. A day gone by has its **heading in the secondary dim** (70%), its times the list's own secondary
  line and its titles at full strength. A list drawn again by a poll's answer **keeps its place** (the list's content
  replaced no longer leaves it at the top; the Year list likewise). **Today** is dimmed only while today is in what the
  window shows, in every view: Day, Week, Month and Year by their period, **Agenda by whether today's heading is in
  sight**, so scrolled away it works, and pressed it scrolls the list back to today's heading (and in another month
  shows today's month, then does the same); Today always does something visible. The past days in Week, Day and
  Month are drawn as "Titles wrap, the past is quieter" says.
- **Grid:** events in their calendar's colour, title and time; the secondary time zone (Proton's setting) as a
  second ruler, headed by both zones' names; a now-line; the hours outside the day the person keeps tinted (Day Starts
  and Day Ends, Cera's own: Proton's web calendar keeps no working hours). **Built on GNOME (2026-12-27):** the
  secondary ruler is a column of hours before the main one, each hour read in the secondary zone (the time at that
  hour of the period's first day, so summer time is its first day's), with both zones' cities over the two columns;
  it shows where any open account has Show a Secondary Time Zone on (the first account's zone, by ID). Day and Week
  open scrolled to the day's start (the whole hour before now, when later, on a period holding today) with that
  hour's label shown whole, 10 pixels below the all-day row (`cera_core::calendar_zoom::opening_scroll`; the
  calendar review's finding 6), and keep their hours from one period to the next, as GNOME Calendar does. Today's
  column is tinted in Week; Day, one column, has no tint (the review's finding 8). **The now-line is drawn over the events**
  (built 2026-12-30, as Google's and Apple's calendars draw it), so an event in progress never hides it. **Zoom of the hours** (maintainer, 2026-12-28, on a 1440p
  screen where the whole day was squeezed into the window and a daily stand-up was a thin strip with its name cut):
  Day and Week show a number of hours at once, one of 24 (the whole day), 20, 16, **12 (the first choice)**, 10, 8, 6, 5
  and 4, and the grid is as tall as the day needs for that, so it scrolls when it holds less than the day. Ctrl+plus or
  Ctrl+equal (Danish: Ctrl+plus) shows fewer hours, Ctrl+minus more, Ctrl+0 returns to 12; Ctrl with the scroll wheel
  and a pinch on a touchpad do the same; the main menu has a "− 12 hours +" row in Day and Week, made again each time
  the menu opens as Mail's text size row is (minus and plus are the two commands, the hours between them reset), and
  Go To has the three commands, each saying the hours it gives ("Zoom In to 10 Hours", "Zoom Out to the Whole Day",
  "Reset Zoom to 12 Hours") and each left out where it would do nothing. **The hour under the pointer stays under it**
  for the wheel and the pinch; the keys and the menu keep the view's centre. The choice is kept on this computer
  (Cera's settings, as the message text size is), applies at once to every Calendar window, and asks nothing of Proton.
  **The day always ends at the grid's foot**: with 24 hours shown the day fills the view exactly, at any window height,
  with no blank band below 24:00 (an hour is never drawn shorter than 20 pixels, so a window too small for the day
  scrolls instead), and when the window is made taller or shorter the hour at the top stays at the top. **Short events
  keep their title:** an event is never drawn shorter than 20 pixels, so a 15 or 30 minute event shows its title on one
  line at any zoom; below 36 pixels it shows the title and its start on one line ("Standup · 09:30"), taller the title and, under it, its time. On the Mac
  the keys are ⌃⌘+, ⌃⌘− and ⌃⌘0 and the View menu says what each does ("Zoom In to 10 Hours"); Calendar.app's ⌘+ and ⌘−
  stay its text size, the trackpad's pinch zooms about the pinch point, and the wheel scrolls (no wheel zoom there;
  the Danish-keyboard rule: no key needs ⌥). **Drawn once, in place (2026-12-27):** a view drawn again (a
  poll's change, a calendar shown or hidden, the next week) keeps its page, its scroll and the focus and changes only
  the events in it, never painting another place first; a step draws the new period at once from the events the window
  holds (the mini month's six weeks), and a period it holds nothing of shows its empty days, with a spinner beside the
  title when the read takes more than a moment; a quick run of steps asks Proton only for the periods the person stops
  on: a step that comes within 300 ms of the one before waits that long before asking, so held keys or quick clicks ask
  for the period stepped from and the one stopped on (`Steps::settle`, 2026-12-30; one account's events had been asked
  64 times in a minute with Alt+Right held). **Ready before it opens:** ten seconds after Cera starts, with the Calendar window not yet open, the weeks
  around today are filled in the background (the shown calendars' mini month and the invitations' half year, nothing
  more), so the window opens on its events; it asks Proton what the window's own first look would, only earlier, and
  the window then asks nothing. **One read per change:** a change rings the
  store two or three times (written before Proton answers, then with its answer), and the window reads once the rings
  have been quiet for 400 ms, at most 1.5 s after the first, so a change is read once; the Invitations row reads again on a ring at most
  every 10 seconds (an answer reads it at once). A dragged or nudged event's ghost stays where it was put until the
  change shows the event there (at most 3 seconds, at once on a refusal), so it never vanishes or jumps back. An unanswered invitation hatched with an outline; declined ones hidden unless Show Declined
  Events is on; an event waiting offline with a clock; one Proton refused with an exclamation and its reason.
- **Offline or Proton out of reach (GNOME, 2026-12-27):** the period shows what this computer holds of it, never
  nothing, with one banner under the header ("Offline: showing what this computer has. Changes are sent when Cera is
  back online.", or "Proton cannot be asked now: ..." when Proton is busy or the request guard has stopped a kind),
  not a toast for each read; the calendars listed are the last Proton gave. Once the account is back online the
  window reads again by itself.
- **Overlapping events (built on GNOME 2026-12-30, the calendar review's finding 1; question 2 taken as recommended by
  the maintainer, 2026-12-30):** events that **start within 30 minutes of each other go side by side**, each taking
  the first free column and the columns to its right that are free for its own span, not the group's. An event that
  **starts 30 minutes or more after every event it overlaps is drawn over the deepest of them**, from a third of the
  way into it to the right edge of the events it sits among, set off by a 1-point edge of the window's ground, so the
  earlier event keeps its width and its title (Google Calendar's stagger; Proton's web calendar, which Cera's layout
  followed, splits the columns for as long as the group lasts, and a three-hour block cut by two half-hour meetings
  was a sliver for all three hours). Stacks go three deep; a fourth goes beside the one it would cover. **An event
  counts as tall as it is drawn:** a tile is never under 20 pixels, so with most of the day shown a 15-minute event
  takes more minutes than it lasts; the layout counts those minutes (`cera_core::calendar_zoom::least_minutes`), and
  the 30 minutes become those minutes when they are more, so a short event never covers the next one's title. The
  keyboard's and the screen reader's order stay by start, and a later event is drawn over an earlier one. Decided by
  the agent, 2026-12-30: the indent is a third of the event under it (not of the day), so a stack inside a narrow
  column stays inside it; a tie between events as deep goes over the first. Written in the core
  (`cera_calendar::layout::stack`), so the Mac's grid (10D) is the same.
- **A busy week keeps its shape (2026-12-27):** the all-day row shows three rows and a day's "2 more" below them;
  the time grid shows four events side by side at most, a busier hour three and "+3" in the fourth over the hours of
  those it counts; each opens the day, where Day shows them all. The core lays it out (`cera_calendar::view`), so the
  Mac's is the same.
- **A calendar deleted or made elsewhere (GNOME, 2026-12-27):** one deleted at Proton (or left) leaves the window
  once its next poll hears so, its events with it; the window lists the calendars again when it comes back into use
  five minutes or more after it last did, so one made in the web app appears then.
- **An account signed out (GNOME, 2026-12-27):** its calendars, events and invitations leave the window at once, with
  Ctrl+Z's changes and the event copied from it; a card open on one of its events closes, and the pane lets it go, and a toast
  names the account. When the last account is signed out the window stops asking Proton and "No Accounts" shows; an
  account signed in again brings the grid back, as it does to every window.
- **On GNOME:** `AdwOverlaySplitView`; Day, Week, Month, Year as an `AdwToggleGroup`, moving to a bottom bar at most
  1000sp; at most 700sp **Agenda** (a list of days) replaces Week, Month and Year, as GNOME Calendar does. The
  now-line in the accent colour. Invitations as a sidebar row under the mini month.
- **On the Mac:** Calendar.app's toolbar (FM2, 2027-01-01): the sidebar's button, Invitations (Calendar.app's inbox,
  the tray symbol with the count) and New Event at the leading end, Day | Week | Month | Year in the centre, the search
  field at the trailing end; the period's title large and bold at the top of the period, with ‹ Today › at the same
  line's end, the window's title (the Window menu's) the period still but not drawn in the toolbar. The core's notice
  over the period is a row of the window's bar; Search Events' "No Results" the system's empty state; the period and
  the sidebar are the window's areas for Tab. Context menus show only what applies. The now-line red, as Calendar.app.
  No narrow layout.
- **On the Mac, Apple's Calendar as the measure** (the maintainer, 2027-01-01, D-0081: "On the question i
  agree with what you said to it"): Cera Calendar's window follows Apple's Calendar on macOS 26 in every difference the
  maintainer's screenshots showed. The sidebar a translucent glass panel inset with its own rounded corners, a divider
  above the mini month; the toolbar's controls large glass circles and a glass capsule: by the window's buttons a pair,
  the calendar list and Invitations with its count, Invitations opening in the sidebar itself (the invitations
  waiting for an answer, each with the sender's picture; no Replied list, since an answer is changed from the event's
  popover and an invitation asked again comes back: the maintainer, 2027-01-02, D-0122: "Approved."), New Event alone at the sidebar's edge, Day | Week | Month | Year centred
  and larger, search one round button that opens its field. The title the month and year, the month bold and the year
  regular, below the toolbar, with ‹ Today › at its line's end, Today never dimmed. With Show Week Numbers, "W53" in
  the corner above the hours on the days' line and a column before the mini month's days with a thin rule after it.
  Week's days scroll sideways continuously, so the seven shown may start on any day; the day heads larger and of
  regular weight, the weekend's dimmer. The all-day row labelled "all-day" in the hours' gutter, each event a rounded
  capsule in its calendar's tint with coloured text and its calendar's glyph, stacked, a heavier rule under the row.
  The hours with a leading zero ("06.00"), centred on their lines, opening at the morning, no shading outside the
  working day, the grid's lines faint. An event a light tint of its calendar's colour with a bright edge, its title
  bold in the calendar's colour and wrapping, a place line with a pin and a time line with a clock, "09.30–11.25",
  the repeat glyph on a repeating event and the people glyph on one with invitees, overlapping events side by side.
  The sidebar's calendars under one level of group headers, the account as Apple's iCloud, with no kind headings (My
  Calendars, Shared with Me, Subscribed, Holidays are GNOME's): the calendars ordered by kind, each kind told by its
  glyph at the row's end; and Year as Apple's, large numbers, the months' names in red, a week-number column, the days
  outside the month dimmed, today ringed, keeping Cera's shading of days with activity (the maintainer, 2027-01-02,
  D-0144: "icloud at the top is an account. the rest is ordered yes we have that, but differentiated by their icon on the side to understand what it is, and what the state is. Apples year view also looks much better than ours. (i like we show activity)."). Larger rows, the selected one highlighted, a shared one's
  and a subscribed one's glyphs at the row's end, with no count of others' changes (Proton keeps who last wrote an
  event but not who deleted one, nor what was seen: the maintainer, 2027-01-02, D-0123: "Approved."). The mini month's name centred between its
  arrows, one-letter weekdays, as wide as the sidebar, no dots and no band on the period shown, following the day selected, its arrows paging it on their own (the maintainer, 2027-01-02,
  D-0103: "There the month depends on what day is selected").
  **Built on the Mac (W21P7, 2027-01-01),** every rule the core's (`calendar_window`, wire protocol 63): the pair by
  the window's buttons (the calendars, and Invitations with its count) in place of the system's sidebar button,
  Invitations in the sidebar itself (each row the organiser's initials, the title, the time, "From" and the calendar,
  its overlaps, Accept, Maybe and Decline, Show Invitation in Mail), New Event alone, the views' control larger, and
  search a round button whose field opens in its place and folds back to it left empty; the period's line (the core's
  `parts`: the month bold, the year regular) with ‹ Today › as glass buttons; "W53" in the corner (the head's
  `detail`) and the mini month's week column after a thin rule, its name centred between its arrows, one-letter
  weekdays, today a red circle and the day shown in Day ringed, no band or dots; the day heads larger and regular, the
  weekend's secondary (a day row's `weekend`); the all-day row labelled "all-day" (`words`), each event a capsule in
  its calendar's tint with its text in the tint's ink (`Tint::ink`: the edge darkened or lightened until it reads at
  4.5:1 on the tile) and its calendar's glyph, a 1.5-point rule under the row; the hours "06.00" on a 24-hour clock
  (`padded`), 11 points, no shading, the lines faint; a tile's title semibold in the ink, a place line with a pin where the
  core gives it one (`place-line`: a tile with two title lines or more gives one to its place), a time line with a
  clock, "09.30–11.25" (the row's `detail`), the repeat glyph (`repeats`) and the people glyph (`invitees`) at its top;
  the sidebar's calendars under one level of headers, the row chosen highlighted, a shared calendar's and a subscribed
  one's glyph at the row's end. **Built on the Mac (W30P1, the design pass, 2027-01-02, wire protocol 93; measured
  beside Apple's Calendar on the same VM with the same events, docs/design/mac-design-audit.md, C1 to C3):** the
  sidebar's one level of headers is the account's, one account or several (`calendar_window::sidebar_rows`), the
  calendars in their kinds' order under it with no kind headings; Year fills the window, four months across and three
  down, each month six weeks so the rows line up (`year_rows`: 42 cells, the days of the months around numbered and
  dimmed, `other-month`, never shaded; `weekend` dimmer), the month's name in red, one-letter weekdays, a week-number
  column where week numbers are shown, today a red circle, the days with events shaded in the accent by how many
  (Cera's, kept); a tile's title 12 points semibold and its place and time 12 regular, as Apple's Week
  (`CalendarModel.tileFont`), and in the dark style its fill a deep shade of the colour, 31 per cent of it on black
  (38 hovered), its words in the colour lifted only as far as 4.5:1 needs (`colours::AppleTile`, `Tint::ground`); an
  ended event's fill stays Soft's in the window's ground. **The event selected is filled with its colour whole, its
  words white or black** (`Tint::selected`, Vivid's rule), as Apple's Calendar selects, in place of the accent's ring
  (decided by the designer, to confirm with the maintainer, D-0157); the ring stays where no fill is given. **Week scrolls sideways:** a
  touchpad's swipe moves the days with the fingers and settles on the nearest day, a mouse wheel's notch moves one
  day; the core lays out seven days either side of the seven shown (`View::CalendarPeriod`'s `first` and `lead`, at
  most `MOST_LEAD`) and reads the weeks around them whole (`calendar_window::read_days`), so a week scrolled through
  asks Proton once, as a step to it does (`tests/core/requests.rs`, "the Mac's week scrolled sideways"); ‹ and › then
  step seven days from the first day shown. Busy Times' blocks are drawn on the grid as GNOME draws them (D-0085):
  each person drawn has their lane of blocks (`BusyPerson::blocks`, the core's `cera_calendar::busy::blocks`, which
  GNOME's grid now takes too), a light fill and a stronger edge in their colour. The sidebar shown or hidden, and which
  of the pair it shows, are kept on this computer between runs (D-0085, "the Calendar's layout kept"). Up Next is drawn
  above the mini month (see Up Next above). **Built on the Mac (W22P6, 2027-01-02, wire protocol 73):** Show or Hide
  Busy Times per person (`BusyPerson::hide` and `show`) in the context menu of a person's row in the event's popover and
  on the new event's card, and as a line on the person's page, offered only where their times are drawn (`colour` is
  set); the app keeps the hidden people per window, cleared when the event changes or the new card closes, a hidden
  person's dot a ring and their blocks left off the grid; the organiser's own contact picture in Invitations' rows in
  place of their initials (`InvitationRow::picture`, from the store of the invitation's account, then the others', no
  request; a contact with no picture, or no contact, keeps the initials); the invitation's own copy dragged out of its
  bar onto another calendar's row of the same account (the core's `drag::event_onto`, `own_copy`: the copy moves, its
  time stays the organiser's, and across the days it goes nowhere; two writes, `tests/core/requests.rs`); the event
  popover's time zone picker (Go To's) shown with the popover unseen while it is open, and the popover back as it goes.
  **Decided by W21P7, to confirm:** a week's title is the month of the day it holds, as Apple's titles the week of 28
  December "January 2027" on New Year's Day, not "Dec – Jan"; the mini month follows the day shown (the first day once
  scrolled) and its arrows move it alone; the sidebar's layout is kept per computer, not at Proton; search's field
  folds back into its button when it loses focus empty. The glass on the test VMs draws opaque, Apple's own Calendar's
  too, so the translucency is seen only on a Mac with its GPU.
- **Built on GNOME (2026-12-27), seeing the calendars:** the window opens by Ctrl+Alt+2, "Calendar" in the main menu's first
  section and Go To's "Go to Calendar", one window raised when asked for again ("Mail" and Ctrl+Alt+1 back). Every
  open account's calendars merged. The header (as "Header" above, reworked 2026-12-29): the period's title in the
  locale's month and weekday names, in steps (`Period::title_steps`), the long title ("Week 50, December 2026") its
  tooltip and what a screen reader says; at most 1000sp the
  sidebar overlays and the toggle group moves to a bottom bar; at most 700sp Agenda takes
  Week's, Month's and Year's place (the month's days with events, and today), Day staying. A week has 7
  days from the person's week start (Proton's setting, else the locale's); 5 days come with Days per Week. The mini
  month's day goes to that day in the view shown, as Calendar.app's and GNOME Calendar's do, and its arrows move it
  alone; a day's head in Week, a day's number in Month and "3 more" open that day in Day. **Which calendars show
  (maintainer, 2026-12-27):** the checks are kept on this computer, a calendar not yet chosen showing as Proton's web
  calendar shows it (Proton's `Display`, which the web calendar's own checks write), so hiding one here leaves the
  person's other devices as they were, as Calendar.app's checks do; the one choice for every list of events on this
  computer: a hidden calendar stays out of Up Next, the tray, the Mac's menu bar panel and Go To's next event too, its
  reminders still notify and its busy times still count (the maintainer, 2027-01-01, D-0099: "Approved."; built in `OpenAccount::tray_reading`, the one list the sidebar's Up Next, GNOME's tray, the Mac's panel and Go To's next event read); Preferences, Calendar has the opposite as an
  option, **Show and Hide Calendars on Every Device** (off), which when on reads the checks from Proton's `Display`
  and writes each show and hide there, only a calendar Proton shows otherwise costing a request. **Week numbers**
  follow Proton's Show Week Numbers (its calendar settings' `DisplayWeekNumber`, whatever Proton has; on where any
  open account has it on): a column before the mini month's days, a narrow column at the start of each week in
  Month, and "Week 5" in Week's title, each the ISO week of the row's Monday as the web calendar numbers it; off, none
  of them. Times in the desktop's clock format and the system's zone, followed while the window is open (a change of
  zone shows within a few minutes, every time moved into it). An event is its calendar's
  light fill and strong edge with its title and time; one invited to and not answered hatched and outlined, a declined
  one hidden, one whose change Proton does not have yet outlined dashed ("Changes show at once", below), one waiting
  offline with a clock (its popover: "Waiting to be sent"), one whose change made offline
  Proton refused once back put back as Proton keeps it and marked with an exclamation in the warning colour, its
  tooltip and popover saying Proton's reason with Dismiss (which takes the mark off and asks Proton nothing; a later
  change Proton takes does too), the refusal said once in a toast as the window hears of it ("Proton refused a
  change made offline, so the event is as it was: …"; an event made offline and refused is only told, being gone).
  A change at Proton (an event made, moved or deleted on another device or the web) shows within about 30 s while
  any of Cera's windows is open, Mail, Contacts or a message as well as Calendar: every calendar's change log is
  asked at Proton's own interval, as the web calendar asks each while its tab is open, and every five minutes with no
  window open, for the reminders and the tray (maintainer, 2026-12-29). Go To in the window: each calendar as "Hide Work" or "Show Work" and "Show Only Work" (kind
  Calendar), "Calendar Settings for Work" (kind Calendar; where two calendars of one account share a name, one's own
  and one shared with the person, the shared one's rows say "Shared by Anna Berg" on the second line, after the account
  where several are open, the name the card gives the owner's address, from the store), the events by title (rule 3, below), and the window's commands; settings are found from Mail's Go To,
  where Preferences belongs for now.
- **Changes show at once** (the events plan, EV1a, approved by the maintainer 2026-12-30; built on GNOME
  2026-12-30): every change to an event (a move or a resize, a line of its card, an answer, Delete, Remove from
  Calendar) shows on the grid and in its card as it is made, before Proton has it, and its tile is outlined dashed in
  its calendar's colour until Proton has it, 2 points in both styles (Soft: the edge's colour; Vivid: the text's, the
  left edge the edge's; the same in light and dark; 2 points since 1 in Soft was easy to miss, decided by the
  orchestrator, 2026-12-30), its tooltip and screen reader saying "not yet at Proton" and its card "Not yet at Proton:
  shown as it will be once Proton has it". A meeting's change goes with the same mails as before, but the event shows
  first, then the invitees are mailed, then Proton is given the change, so a meeting moved never jumps back while its
  mails go; the order is the core's, the Mac's too. A change that tells people waits first, shown all the while
  ("Telling people, with Undo", below). A drop that asks which occurrences keeps its ghost where it was dropped while
  the question is open. Refused, the event is back as Proton keeps it and a toast says why, naming it, with **Try
  Again** (the change once more; one that tells people waits again): "“Design review” is back as it was: Proton did
  not take the change (…)", "“…” is back: Proton did not take its removal (…)", "“…” was not made: Proton refused it
  (…)", "“…” is as it was: Proton did not take it (…)" (an answer). The toasts name the event and who is told:
  "Moved “Design review”, Friday 2 January, 14:00. Anna Berg is told in 10 s", "Anna Berg and Bo Lund are told in
  10 s", "Anna Berg and 3 others are told in 10 s", "No one was told" (a change that mails no one), an answer
  "Accepted “Design review”. Jane Doe is told in 10 s" (the organiser, from the card, Go To and a notification
  alike); Undo where the change has it. The
  grid goes on being drawn while a card is open: the card follows its event where its tile goes, the tile outlined in
  the accent while its card is open, the focus staying in the card. A change the card keeps (one that repeats or has
  invitees, sent as one change as the card closes) is said at its foot, "Not sent yet: the time and the place" ("Not
  saved yet: …" for a repeating event with no invitees) over who is told and when ("Anna Berg and Bo Lund are told
  when the card closes", "Saved when the card closes"; ", with a Proton Meet link added," where one is made with it),
  with **Send Now** (Save Now) at its end, which sends it now and keeps the card open; a time kept shows on the grid,
  dashed, where it puts the event ("Not sent yet" under the title). Escape closes the card and lets what it keeps go
  ("“Design review” is as it was: the change was let go"); any other way of leaving it (a click outside, Send Now,
  Edit…) sends it, waiting for Undo where it tells people, and a series with no one invited asks which of its events
  first, in a popover at Send Now where it was pressed, else on the event. A card in the bottom
  sheet, or opened from the agenda, has the view wait while it is open. **Requests:** the same writes as before, shown
  earlier; a refused change costs one (`tests/core/guard.rs`, "at once").
- **Telling people, with Undo** (the events flow's reviews, EV3b, approved by the maintainer 2026-12-30; built on
  GNOME 2026-12-30): mail to an event's people waits instead of asking. A change that tells anyone (an invitation, an
  update, a cancellation, an answer, Remove from Calendar where the organiser is told) shows at once as it will be,
  outlined dashed as on its way, and waits the account's Undo Send delay (Proton's setting, at least 5 s where it is
  off), its toast naming who is told and when, "Moved “Design review”, Friday 2 January, 14:00. Anna Berg is told in
  10 s", with **Undo** for as long as it waits (the toast in front at once, never queued behind another while the
  wait runs out unseen, and gone once the change has gone, found on the VM 2026-12-30); a card or pane open on the
  event shows the change as it will be and leaves it waiting; Undo (or Ctrl+Z) inside the wait puts it back with nothing sent,
  "Put back “Design review”. No one was told" ("Took back your answer to “Design review”. No one was told" for an
  answer). Once the wait is over it goes as it always went, and Ctrl+Z then puts it back as any change made, which
  tells them again and waits again. The card, the pane and the new event's card say beforehand who will be told (the
  held line, "Add and Invite John"), so nothing asks: the alerts "Send Update to 3 Invitees?", "Delete and Notify",
  "Send Invitation?" and "Remove from Calendar?" went. A second answer while the first waits takes its place, so the
  organiser gets one reply. A series deleted whole waits too, though it tells no one, since nothing could put it back
  once Proton has it. A change to an event whose earlier change still waits sends that one first, so the second is
  made on what Proton will have; quitting sends what waits (for up to 15 s) rather than losing it; a crash loses a
  change still waiting, which never reached Proton (decided by the agent, 2026-12-30). There is no Don't Send: Cera's
  changes mail what changed (ARCHITECTURE.md, "Invitations"). **Which events of a series:** a change to a series
  with no one invited asks in a small popover on the event (at the ghost of a drag, at Send Now where it was
  pressed), "Move “Standup”:" ("Change", "Delete") with Only This Event (selected, what Return does), All Future
  Events (not from its first event) and All Events, Escape changing nothing; a series with people is changed or
  deleted whole without a question, as Proton changes such a series (`cera_core::calendar::series_question`, so the
  Mac asks the same). **Requests:** an undone change asks Proton nothing; one sent after the wait asks exactly what it
  asked before the wait existed (`tests/core/guard.rs`, "held"). Flatpak impact: none.
- **Year, built on GNOME (2026-12-27):** the year's twelve months as mini months in a flow of two to four columns (a
  month's weeks from the person's week start, week numbers beside them where Show Week Numbers is on, the days of
  other months left blank), January first, a year with this month in it opening scrolled to it. A day is shaded by how
  many events touch it, from every calendar shown: none unshaded, one lightly, two or three more, four or more most
  (`cera_calendar::view::heat`, so the Mac shades the same); today is marked in the accent colour, and so is this
  month's name. The shade is never the only word: a day's tooltip and its name for a screen reader say "Friday 5
  March 2027, 3 events". A click on a day opens Day on it, a click on a month's name opens Month on it (a view the
  person can come back from with Ctrl+4), ‹ › and Alt+Left, Alt+Right move a year, Today goes to this year, and Ctrl+4
  (Ctrl+3 and Ctrl+Page Up and Down move among the others) chooses it; "Year View" is a Go To command. At most 700sp
  Agenda takes its place, as it takes Week's and Month's. **Its events cost nothing the person did not ask:** the
  year is read from the store like any period, so a year's first look asks Proton for the parts of its days the store
  lacks, once (six parts of 62 days, four kinds of event each: 24 requests for a calendar, tested in
  `tests/core/guard.rs`), and the second look, a month or a week of the same year, and the same year after a restart
  ask nothing. There is no per-day dot: the shade carries the count, and the sidebar's mini month keeps its dots.

- **Where the window opens, and going to a date** (the calendar review's C4 and C5, built on GNOME 2026-12-30):
  - **On today, the view kept,** unless the window was closed less than an hour ago ("The three windows": the place
    kept).
  - **The focus is the grid's, and nothing is selected** until the person presses a key or clicks: an event GTK gives
    the focus to as the window fills is let go and the grid takes the focus back, so no event looks chosen at the
    first look (it did: the period's first event outlined). Go To's Open and a notification's click choose their event
    themselves.
  - **Go to a date by the keyboard.** Text in Go To that reads as a day alone ("5 march", "next friday", "i morgen",
    "2027-03-05") gives "Show Friday 5 March 2027" over "Week, in this window" (the view shown), and Enter shows that
    day there; a week ("week 12", "uge 12", "week 12 2027") gives "Show Week 12" over its days ("22 to 28 March 2027, in
    Week"), and Enter shows it in Week (decided by the agent, 2026-12-30: a week is read in Week). The year shows only
    where it is not this one, as the card's dates. The row comes after the ranked rows and before "New Event “…”",
    which shows for text that reads as an event with a title or a time in it ("lunch friday", "friday 15:00") and
    never beside a date row: a day or a week alone has no title to make an event with, and a row saying "New Event
    “New Event”" of a date it names without the year would not tell what Enter does (rule 1; 2026-12-30). Text with
    anything more in it ("lunch friday") or reading as no date gives no date row (rule 8). A date with no year is this year's, or next year's once passed, as
    the sentence reads it, and the row says which. **Ctrl+Shift+T** (⇧⌘T on the Mac) opens Go To in its date mode, "Go
    to Date", the field's placeholder "Type a date: 5 March, next Friday, week 12", its rows the days the text
    reads as, as Ctrl+Shift+K is its message mode; **Go to Date…** in Go To (with "›") and in the main menu does the
    same. **The date mode is a time field with a day wanted** (typed times, 2026-12-31; `cera_calendar::typed::
    read_days`), so it reads more than the top level does: a bare `14` is the 14th, `mar` March, `3/4` both ways round
    as two rows (the locale's order first), `5 days` and `1 uge` the day they fall on, a day gone ("yesterday",
    `2026-12-01`) still a day to go to, half-typed and misspelt words, ISO dates and weeks; each reading is a row
    saying where Enter goes, and text read as nothing gives one dim line ("Not read as a date. Try “5 March”, “next
    friday” or “week 12”.", or "31 February is not a date.") and no row. The top level stays as careful as it was (a
    day or a week written whole). The words are the core's (`cera_core::calendar_commands::date_row`, `date_mode_rows`,
    `cera_calendar::quick::date_alone`).
  - **Search Events is the window's search** (question 4, maintainer, 2026-12-30): Go To's last row in the Calendar
    window is "Search Events for “lunch”" with Ctrl+F, which shows the events found, and "Search Mail for “lunch”"
    with Ctrl+Shift+K just before it (`calendar_commands::typed_rows`); the main menu has Search Events and Go to Date…
    where the other windows have Search Mail. The rows are the same as in every other window otherwise.
  - **Every menu shows its keys** (the events flow review's "Across the flow" C): an event's right click and the
    card's menu show each entry's key dimmed at its end, as GNOME's menus show an accelerator: Open Return, Join Meeting
    Ctrl+J, Edit… Ctrl+E, Duplicate Ctrl+D, Copy Ctrl+C, Delete Delete; the answers and Remove from Calendar have
    none (`cera_core::one_list::event_menu_key`, a key the window's and acting on the event the menu selects). The main
    menu's entries show theirs as before.
  - **The card's focus ring is the keyboard's:** a card opened by a click shows no ring on its title's line; one
    opened by the keyboard does, and so does one opened by a click once a key moves in it.
- **Search, built on GNOME (2026-12-27; a button and a field on demand 2026-12-29):** a search button (`system-search-symbolic`,
  tooltip "Search Events (Ctrl+F)", a toggle shown pressed while the field is open) is always at the window's top
  left, the start of the sidebar's header, before the sidebar's toggle (the start of the content's header, in the same
  place, while the sidebar is hidden); it shows the field under the content's header (a revealer, the field centred and
  capped at 560 pixels, pushing the grid down), with the focus in it. Ctrl+F and Go To's "Search Events" do the same.
  The maintainer, 2026-12-29: "the search bar here is out of place, it's fine, but should not be constantly visible."
  The window never opens with the focus in the field: the grid takes it. A field holding words stays shown; Escape
  (in the field or the list of finds) empties it, hides it and gives the focus back to the grid, and choosing a find
  does the same before showing the event; the button pressed again hides it. The finds replace the grid while it holds words,
  until Escape (in the field or the list) empties it and gives the grid back. What
  is found is every shown calendar's events by **title, place and notes**, each word of the line in one of them, case
  and accents ignored (the Danish letters as the one line reads them, `cera_calendar::search`), as a list grouped by
  day: the days from today on first, nearest first, then "Earlier", the day before today first, each find a row with
  its time, place, calendar and invitation state, the calendar with its account where two or more are open ("My
  calendar · Work", as the card says it: two accounts' calendars often share a name; 2026-12-30). Return on the first find, or a click on any, closes the search and
  shows the event in the grid with its popover open (in Year, in Week, which has events to open); the arrow down from
  the field reaches the list. At most 200 finds are listed, the next ones first, and the rest counted. **What is
  searched is what the store holds,** which is every event of every shown calendar (built 2026-12-28): each calendar
  is filled whole in the background after the first look (ARCHITECTURE.md, "Filled whole"), and the list's foot says
  so in the window's own words, "Searching every event on this computer. Proton cannot search calendar events on its
  server, as they are encrypted." While a fill runs the search shows what is there and never waits for the rest: the
  foot says how far it has come, "Searching 640 of 900 events on this computer so far, the rest still coming.", and
  before a calendar's events are counted, the weeks already loaded ("Searching the weeks already loaded, March 2026 to
  May 2027, while every event is brought onto this computer."). Typing, opening the search and every change at Proton
  read the store only and cost Proton nothing (`OpenAccount::loaded_occurrences`, tested to ask nothing). **There is no
  "Search Proton" row, because Proton cannot search events on its server** (found 2026-12-27 in the SDK's calendar API,
  which has no query for text, and in WebClients: its calendar search is encrypted search, which downloads every event
  of every calendar through the paginated listing, decrypts them and indexes them in the browser,
  `applications/calendar/.../encryptedSearch`; the server sees only ranges, never words). The maintainer's answer
  (2026-12-28): no "Search Every Week" button; every shown calendar is filled whole by default, every event once
  (fewer requests than the web calendar's search makes), paced, nearest weeks first where the events are dense, as the
  mail index is, held back offline, metered or on Power Saver, and kept current by the change log. A calendar shown
  later starts its own fill.

**Making and changing events.**
- Drag across empty time to make an event; double click for an hour; drag to move, drag an edge to resize, with ⌥ (Mac) or
  Ctrl (GNOME) to copy (Alt is Mutter's Ask and moves windows on some desktops); dragging to the grid's edge, ‹ ›,
  the view control or a mini-month day springs there (after a second, again each second it stays; let go over ‹ ›
  or the view control, the event stays where it was); an event dropped on another account's calendar in the sidebar is
  **copied** there (never moved; Shift is refused with the reason in the row's tooltip and a toast); text dropped
  from another app makes an event at the drop time; an event dragged into a composer adds its details to the text and
  attaches its `.ics`; each drop is announced to a screen reader (built 2026-12-28; Flatpak impact: none); a repeating event with invitees asks both questions in one
  alert; Copy and Paste of events, and Return on an empty slot to make one; keys move a selected event by 15 minutes or a day (Calendar.app's ⌃⌥-arrows; GNOME's keys
  **unverified** as free, see the shortcuts table). Each change goes through the core at once.
- **New Event** opens the new event's card, whose title reads a sentence: "Lunch with Anna Friday 12:30 at Café
  Noir", parsed by the core into title, time, place, invitees, repeat, reminders and a Proton Meet link, the result
  shown live as the event's own lines (its people and Proton Meet link added there too, by typing or by picking), its default button naming what Return does; More… for the event's pane. English and Danish first (maintainer, 2026-12-26; one card to
  create, the review's Decision 3, 2026-12-30; below, "The new event's card").
- **The event line** (the review's visual language, built on GNOME 2026-12-30): every surface that shows an event's
  details is made of one part, the line, so the card, the new event's card and the event's pane look and act
  alike. A line is a row of a list: a 16-pixel symbolic icon, dimmed, in a column of its own (a calendar's 10-pixel
  dot in the same column; nothing for the title, whose words start at the card's edge), 12 pixels to the words; a
  primary line at body size and, where needed, a dimmed secondary line 2 pixels under it, both starting at one edge
  and wrapping; at its end, what pressing it does (Go To's rule 2): **no mark** where it edits in place, with a pencil
  shown on hover only, or does its act now ("Add Proton Meet Link"); **"›"** where it opens more (the event's pane at that
  group; a list in place); nothing where it only reads, and then it has no hover. Rows are 7
  pixels above and below, 8 at the sides, with 8-pixel rounded corners and 1 pixel between them: libadwaita's own
  navigation-sidebar rows (`navigation-sidebar`), so hover and the focus ring are the platform's. Two type sizes and one
  step of weight: the title in `title-2`, everything else at body size, secondary words `dimmed`. No boxed lists, no
  grey pills: text until pressed, and a field (libadwaita's entry, the date buttons, the calendars' drop-down, the
  notes' box) only while its line is being edited, the line then tinted with the accent and outlined, so a field always
  means "you are typing here". Colour has two jobs: the calendar's colour shows only as its dot; the accent only as
  focus, the line being edited and the one prominent button (Join). An "add" is a dimmed line in the words' place
  ("Add Place", "Add Notes", "Add Attendees ›", "Add Proton Meet Link"), never a link-styled button. **For the
  keyboard and screen readers** the lines are one list (GTK's `GtkListBox`, named "Event"): each line is named by its
  words and described "Edit" or "Opens the details"; the arrows go from line to line, Return or Space presses one, and
  Tab leaves the list for the card's buttons, so a card is one Tab stop, not one per line. **A field closes** keeping
  what was typed at Return (in a one-line field), at Escape, and when the focus leaves its line (Tab out of its last
  field, a click elsewhere); a second Escape is the card's. Escape keeping what was typed departs from GTK's editable
  label, whose Escape puts the text back: Cera saves as a field is left and offers Undo (`linux/cera/src/calendar/line.rs`).
  Flatpak impact: none.
- **The event's card** (click, Return; the review's read-first popover, built on GNOME 2026-12-30): a popover beside
  the event, 360 pixels wide, or under 600sp a bottom sheet (the event's pane as a sheet, below). It reads first:
  nothing is selected and nothing is a field until a line is pressed, and the focus starts on the title's line, so a
  key typed to do something else replaces nothing. Its lines, in order: the title as a heading (edits in place), for
  an invitation "Jane Doe invited you" under it; for an invitation the answer first, Accept, Maybe and Decline as one
  toggle group (choosing another sends it and closes the card), then what an update changed and Reply with a Note
  ("An invitation is yours", below), and "Cancelled by Jane Doe" for one called off, which then has no meeting line,
  counts no answers (its people are named, nothing says "1 going") and has **Remove from Calendar** in the answers'
  place, and whose row in a list says "Cancelled", never "Invitation, not answered"; as a bottom sheet the card scrolls where the window is shorter than it, never cut at the foot
  (2026-12-30); **When** as one sentence, "Wednesday 30 December" over "10:00 to 11:00 · 1 hour · every week on
  Wednesday", the year only where it is not this one, the event's own zone under it where it differs (edits in place:
  the start's day, its time "to" the end's time, the end's day only where it differs, All Day, and the length beside
  the end, "1.5 h", as Proton's end list says it; a day's button says "Wed 30 Dec", the year only where it is not
  this one); for an invitation what it overlaps under it ("Overlaps “Standup” 13:15 to 14:00", or "Nothing else
  then"); the **meeting** right under it, named by its service ("Proton Meet", "Zoom Meeting", "Microsoft Teams",
  "Google Meet") and never by its link, which carries the meeting's password, with **Join Proton Meet** always, a
  plain button, and the card's one prominent button with "starts in 6 min" beside it from ten minutes before until
  the end (B's question 4, maintainer, 2026-12-30; `cera_calendar::links::meeting_line`), pressing the line joining
  too, and its own menu (Copy Link, Remove Meet Link where the person organises it; also the Menu key and Shift+F10
  on the line); a place that is only the meeting's link is not shown again as the place
  (`cera_calendar::links::place_shown`), or "Add Proton Meet Link" where the person organises an event with
  none, made at once while the card waits ("Adding a Proton Meet link…"); the **place** (edits in place); the
  **calendar** with its dot and its account with two or more (where the account has other calendars the event can go
  to, pressing it opens their list in place and one chosen moves the event at once); the **invitees** summarised,
  "Jane Doe, John Smith (optional) and 3 others" over "2 going · 1 maybe · 2 not answered" (an invitation's with
  "Organised by …" first; one optional rather than required says so after their name, decided by the orchestrator,
  2026-12-30), "›" opening the event's pane at its people for the organiser ("Add Attendees ›" with none) and, for an
  invitation, their list in the card (the organiser first, each attendee with their answer, each name opening the
  person popover; Back or Escape returns to the lines); the **reminders** in words ("15 minutes before, 1 day before
  at 09:00 by email"; "From the calendar" under the calendar's own, which Cera keeps with the calendar, so they are
  said from the first reading; a store kept before Cera kept them says "Reminders from the calendar" until the
  window's warm-up has read the calendar's settings, once, in the one request its bootstrap is, or they change; never
  guessing them), "›" opening the pane at them, for an invitation too
  ("Yours to set" under them); the **notes**, cut at four lines with "…", pressed to
  edit them whole ("Add Notes" with none); then the marks of a booked, waiting or refused event. **Its header**, at its
  top end: **Delete** as an icon (a trash, grey, red on hover and on the keyboard's focus as the composer's Discard),
  then **Edit…** (the event's pane, Ctrl+E) and the event's menu (maintainer, 2026-12-30: "I need delete often. The
  others stay in the menu"). The icon follows the event (`cera_calendar::pane::delete_button`): "Delete (Delete)" for
  a one-off or one with people, deleted at once with Undo (the cancellations waiting for it, "Telling people, with
  Undo"); "Delete… (Delete)" for a series with no one invited, which asks which of its events in a popover on the
  event; "Remove from Calendar (Delete)" for an invitation the person did not organise, and for a cancelled one,
  which tells no one (`cera_calendar::pane::delete_button_of`); none for an event that cannot be changed. The menu
  is the right click's list without what
  the card shows (Open, Edit…, Join Meeting, the answers while they show, and Delete or Remove from Calendar, which
  are the icon): Duplicate, Copy; Show Invitation in Mail, Show Message, Email Attendees…. One that cannot be changed
  has the same lines, read only (the place and notes whole, to be selected and copied), and says why at its foot.
  **Its keys:** the arrows from line to line, Return or Space presses one, Tab goes to the header's buttons (Shift+Tab
  to the menu), Escape closes a line's field and then the card, the focus going back to the event in the grid; with
  no field open the event's keys act on it as in the grid (Delete, Ctrl+D, Ctrl+C, Ctrl+J, Ctrl+E). Each change is
  saved as its line closes: a one-off at once with Undo; one that repeats or has invitees keeps its changes until the
  card closes and sends them as one change, said at the card's foot ("Not sent yet: the time and the place", who is
  told and when) with **Send Now** (Save Now for one with no invitees), which sends now and keeps the card open;
  Escape lets them go ("Changes show at once"). Delete… of a series closes the card first for its popover.
  **Requests:** opening and reading it asks Proton nothing; the repeat in words, the event's reminders and the
  calendar's own are read from the store (`tests/core/guard.rs`, "an event's popover read"). Where Cera differs from
  GNOME Calendar: its preview popover reads only and opens the editor for any change; Cera's edits the simple lines in
  place, as Calendar.app's does.
- **An invitation is yours** (the events plan's EV3c, the maintainer's "the invitee owns their copy", A's question 3,
  2026-12-30; built on GNOME 2026-12-30, every word and rule `cera_calendar::invitee`'s for the Mac's 10E). What the
  organiser wrote is theirs and reads only; the copy in the person's calendar is the person's:
  - **Their calendar:** the calendar line edits in place as an organiser's does, "Yours to move" under it, moving the
    copy (every occurrence) to another of the account's calendars at once, with Undo. Proton's web calendar moves an
    attendee's copy the same way: made in the other calendar from the same event, without the organiser's parts, and
    deleted from the first as moved; no one is told. A drag onto another calendar in the sidebar moves it too (the
    person's copy only: its time is the organiser's, so on the grid it shows no ghost and lands nowhere; built on
    GNOME 2026-12-31, `docs/design/drag-and-drop.md`, 5; refused for a read-only calendar and another account's).
  - **Their reminders:** the reminders' line (the pane's rows) for an invitation too, "Yours to set" under it; a change
    goes at once with Undo, never held and never mailed ("Changed your reminders for “Lunch”"), to the copy's own part
    at Proton, as the web calendar sets an attendee's. An answer keeps them: Accept or Maybe after them never puts the
    calendar's in their place (Decline clears them, as Proton's answer does).
  - **Who:** "Jane Doe invited you" under the title, and in the people's rows and the card's list the person themself
    as "John Smith (you)", by the address the calendar was invited at.
  - **What it overlaps,** under When: "Overlaps “Standup” 13:15 to 14:00" ("… and 2 more"), or "Nothing else then",
    from the events the window holds (no request), the person's own event kept in two accounts counted once and the
    invitation's own copy in another account not counted at all; none for an all-day invitation, or one outside the
    period shown (decided by the agent, 2026-12-30: said for every timed invitation, as Mail's card says it, so the
    answer can be given from the card alone).
  - **What changed:** after an update from the organiser, a line under the answers says what changed since the copy
    the person last had ("Moved to 13:00 (was 10:00)", "Moved to Fri 1 Jan, 13:00 (was Thu 31 Dec, 10:00)", "Now
    at Room 4 (was Room 2)", "Renamed from “Planning”", "The notes changed", then "You had said Maybe; Proton asks
    again" where the update took the answer back), until they answer it, in the card, the pane or Mail. Read from the
    store, which keeps the copy it held before the update (ARCHITECTURE.md, "Invitations"); nothing asked.
  - **A note with the answer:** "Reply with a Note" under the answers (Proton's web calendar's "Reply with a note")
    opens a field in its line: "Leave a note for all participants", at most 128 characters, counted beside it ("12/128"),
    and **Send**, the line's default, which sends the answer chosen with the note; while the field is open the answers
    choose the answer for Send rather than send it (pressing one leaves the field open, what was typed kept), and Send waits until an answer is chosen and the note or the answer
    differs from what Proton holds. Leaving the field sends nothing and keeps what was typed (decided by the agent,
    2026-12-30: a note mails every participant, so it goes only when Send or Return says so). A note already written
    (kept from before, or the one Proton holds) opens **selected**, so typing replaces it as in the web calendar, and an
    arrow key keeps it to add to (built 2026-12-31). Sent, the line says
    "Note: Running ten minutes late". The note waits with the answer, as every answer waits ("Telling people, with
    Undo": "Accepted “Lunch” with a note. Jane Doe is told in 10 s", Undo taking both back), and goes with it: sealed
    with the event's key in the answer's own request, and in the reply mailed to the organiser (SDK patch 0028). Each
    attendee's note shows under their answer in quotes, in the pane's rows (the organiser's pane too) and the
    invitation card's list.
  - **Maybe** is marked on the grid, Cera's own (Proton's web calendar draws Maybe as Yes): the tile filled at half
    Soft's tint in both colour styles with the window's text, and "?" before its time ("? 10:00"; before its title
    where no time shows), so it is never told by colour alone; a screen reader hears "you said maybe" (decided by the
    agent, 2026-12-30).
  - **A cancelled copy** says "Cancelled by Jane Doe" and has one button in the answers' place, **Remove from
    Calendar**, which takes it off at once with no question: nothing is lost and no one is told (the first review's
    step 7). The header's icon, Delete and Go To do the same.
  Flatpak impact: none.
- **An event's menu** (maintainer, 2026-12-29; built on GNOME 2026-12-29): a right click on an event in Day, Week,
  Month and the agenda, or the Menu key or Shift+F10 on the event with the focus, selects it and opens its menu, by
  the menus' rule (the frequent first, Delete last in a group of its own): Open (its popover), Join Meeting where it
  has a link; Edit…, Duplicate and Copy (Edit… and Duplicate where the calendar takes them, Copy always); for an
  invitation Accept, Maybe and Decline, each but the answer given; Show Invitation in Mail, Show Message (for one made
  from a message), Email Attendees… (where it invites anyone); Delete, or "Delete…" for a series with no one invited,
  which asks which occurrences as the card's does (where the person may change the event); for an invitation the
  person may take off their calendar (one they did not organise, in a calendar they can write to), **Remove from Calendar**
  in Delete's place, alone at the end (below). The event's one list
  ("One list, everywhere") with the window's Edit…, Copy and Delete (`cera_core::one_list::event_menu`); each does what
  the popover's, Go To's or the key's does, and asks Proton nothing more.
- **The event's pane** (the events plan's EV3a, maintainer, 2026-12-30: "the side pane replaces the form and Details…
  entirely"; built on GNOME 2026-12-30; on the Mac the event's popover holds it all, below): the event's card grown, at the window's end,
  360 wide, where every change to an event is made; there is no other form. **Where it is:** beside the grid while
  the window is wide (an `AdwOverlaySplitView`'s sidebar at the end), the left sidebar folding below 1360sp while it
  shows so the grid keeps its room; over the grid at 1000sp and below; under 600sp a bottom sheet in its place, the
  card's sheet being this one too. **Showing it:** Ctrl+Alt+I, the header's **Details** toggle (beside the views) and
  Go To's "Show Details" or "Hide Details" show and hide it, remembered per window apart for Day and the other views
  (`cera_core::windows::Layout`); under 600sp, where it has no place of its own, the toggle hides and Ctrl+Alt+I opens
  the selected event's sheet (decided by the agent, 2026-12-30). In Day it shows by itself (the review's A2), elsewhere only when asked; where it
  would lie over the grid (1000sp and below, or the sheet) it never opens by itself, only when asked (decided by the
  agent, 2026-12-30). Edit…, Ctrl+E, the card's "›" lines and the new event's card's More… open it at their group,
  the pane then staying shown; while it shows, a click on an event, Return or Go To's Open shows it there instead of
  in a popover (decided by the agent, 2026-12-30: the pane is the card, so two at once would say one thing twice).
  With nothing chosen it says "Choose an event to see it here", and in Day today the event going on now, else the
  next to start ("Up next today"; "Nothing more today" with none), **only while the sidebar's Up Next is off** (the maintainer,
  2027-01-01, D-0098, built W21P4): with the sidebar's on, one Up Next shows on the screen, so the pane in Day with
  nothing chosen says "Details" and "Choose an event to see it here", as it does in the other views, and turning the
  sidebar's on or off changes it at once. **What it holds** (`cera_calendar::pane::ORDER`):
  the card's lines in the card's order, with the groups the card leaves out: Title, the answer, When, **Time Zone**
  ("Time Zone · Copenhagen", or "Copenhagen to Tokyo" for a flight; a sub-page with Time Zone, or Start Time Zone and
  End Time Zone, each a row of the time zone picker, and Set End Time Zone; a zone chosen keeps the clock, 19:00
  there as it was 19:00 here, for the start and the end alike: the core's `calendar_edits::zone_moved`, which GNOME's
  page calls for each end, an end left where it was when only the other is chosen; built 2027-01-01), **Repeat** (the named choices in place, below; Custom…
  a sub-page with Done; one occurrence of a series changed alone says "One event of every weekday, 5 times"), the
  meeting, the place, the calendar, **People** (below), **Reminders** (a row per reminder in words, pressed to choose
  its time and its kind, Notification or Email, with a trash to remove it; Add Reminder; "From the calendar" while the
  event has none of its own, or "Reminders from the calendar" where Cera does not hold the calendar's yet, and Use
  the Calendar's once it has its own, which puts the calendar's back) and the notes whole.
  People come where the card has them, after the calendar, rather than second as the second review drew them (decided
  by the agent, 2026-12-30: one order for the card and the pane, so a line is where it was when the card grows). Each
  sub-page has a back arrow and Escape goes back. **People** are rows: the organiser first, "Organiser" under the name,
  then each invitee with their answer in words ("Going", "Maybe", "Not going", "Not answered yet", "Optional ·" first
  for one optional), the person themself with "(you)"; for the organiser each row has a menu (Make Optional or Make
  Required, Remove: its ⋮, the Menu key and Shift+F10). **Pressing a row pushes the person's sub-page** (E4a's drawing,
  built on GNOME 2027-01-01, E6), for the organiser's rows and an invitation's alike, with its back arrow: the person's
  card (the person popover's: picture, name, title, address with its lock and badge), then **In This Event**: their
  answer in words with the note they sent under it ("Organiser" for the organiser), for the organiser's own event an
  **Optional** switch ("Invited, but not needed for the event to go ahead"), and their busy times in the days shown
  where Busy Times show ("Busy Times", below); then the person popover's actions in its order (Show Mail, New
  Message, the contact's rows, New Event With…, Copy Address), so a name in the pane does what a name does everywhere
  ("Moving between the windows", 1), on a page rather than a popover over the pane; and last, in a group of its own
  and in the destructive colour, **Remove from Event** for the organiser, which goes back to the rows (decided by the
  agent, 2027-01-01, to confirm). An invitation's sub-page reads only.
  **Add People** under them is the composer's recipients field, completed from the account's
  contacts; contacts dropped from Contacts onto Add People are invited. An invitee's note with their answer is EV3c's.
  **Changes** are kept as each line is left, as the card's are: a one-off at once with Undo; one that repeats or has
  invitees holds them, said in the bar at the pane's foot ("Not sent yet: the time and the place", "Anna Berg is told
  when you leave this event") with **Discard** and **Send Now** (Save Now with no invitees: under the words, at the
  bar's end, so the words keep the pane's whole 360 width; the card's own bar has Send Now beside its words), and sends them as one
  change when the pane leaves the event (another shown, the pane hidden, the window closed), waiting for Undo where
  it tells people ("Telling people, with Undo"). The header's Delete icon is the card's, in the pane's header too,
  rather than a button at its foot (decided by the agent, 2026-12-30: one place for it on both). **A series with no
  one invited** has the scope first, at the pane's top (the reviews' scope-first control): **This Event | All
  Events**, This Event chosen as the pane opens, since the occurrence shown is what was opened, and the changes held
  then go to the events chosen with no question; the choice stays while the pane shows the same event again after a
  change is saved or Discard, and another event opens at This Event (built 2026-12-31); All Future Events is not among them, staying in the popover on the
  event, which a change of Repeat asks with This Event chosen (decided by the agent, 2026-12-30: a two-way switch reads
  at a glance, as Calendar.app's and Fantastical's do, and from-here-on is the rarer choice). A series with people
  has no switch: it changes whole. **People added to one event of a series** are Proton's to keep on the series, not
  on one event of it: with This Event chosen, adding or removing a person makes the change to All Events and says so
  ("People belong to the whole series", the core's, `calendar_edits::series_said`), on both platforms, so nothing is
  dropped without a word (2026-12-31, MI). **The Delete key** acts on the event chosen, which is the one the pane shows; a pane
  that empties because its event is gone (removed elsewhere, another week shown) leaves nothing chosen, so Delete
  never reaches it unseen when it comes back (built 2026-12-31). A new event's card moved here by More… keeps its sentence and its fields, Return
  making the event, which the pane then shows for what the card leaves out. **Requests:** the pane reads the store
  only, as the card does: opening it, its sub-pages and Up next ask Proton nothing (`tests/core/guard.rs`). Flatpak
  impact: none.
- **The pane's Repeat:** the web calendar's own named choices for the event's start (`FrequencyInput.tsx`): Does Not
  Repeat, Every Day, Every Weekday (only where the start is one), Every Week on Wednesday, Every Month on Day 30,
  Every Month on the Second Wednesday (not the fifth), Every Month on the Last Wednesday (only where it is the last),
  Every Year, and Custom… last; the names follow the start as it moves, and the choice a rule is, is the one shown
  (the working week weekly is Every Weekday, not Custom; said in a sentence, with an end, "Every weekday, 5 times",
  never the five days listed). **Every Weekday follows the week's start** (2026-12-30): the five days from
  the first day of the week the person chose, Monday to Friday for a Monday week, Sunday to Thursday for a Sunday
  week, as the web calendar takes them (`cera_calendar::custom::working_days`). Custom Repeat: Every so many days,
  weeks, months or years, a week's days with the start's always one (shown on and locked, never dimmed, which would
  read as off; pressing it leaves it on), a month's day as the start's date, its weekday's place ("the second
  Tuesday") or the last such weekday, and Ends Never, After so many times (49 at most, Proton's) or On a day (2037 at
  the latest), the rule said in words under it as it is chosen; Done gives it to Repeat, Back leaves it as it was; a
  rule beyond the choices is kept as it is until another is chosen.
- **Busy Times** (the overhaul's Decision 5, built on GNOME 2027-01-01, E6; `cera_calendar::busy` holds the words,
  colours and rules, `OpenAccount::read_busy_times` the asking): while the person invites, the people's busy times in
  the days shown are drawn behind the events, as Proton's web calendar draws them, only where the account's plan has
  Proton's busy slots (a plan for several people with Mail: Duo, Family, Visionary, the business plans with Mail;
  ARCHITECTURE.md, "The plan's entitlements"), and hidden, not greyed, where it has none: a free plan never sees a
  trace of them. **While the person invites** is: the event's pane showing an event they organise, once they go to
  its people (the pane opened at People, the focus in a person's row or in Add People, someone added, a person's
  sub-page opened), and the new event's card once the people its sentence names are settled (the last word typed
  followed by a space or a comma, as the placeholder's time is) or one is added in the card; never an event merely
  looked at (a click with the pane open, Up next in Day, an invitation), never as a word is typed, never in the
  background. It ends as the pane or card leaves the event; the same event shown again after a change keeps them.
  **Where:** Day and Week, beside the pane, as the web calendar shows them (not in Month, Year or Agenda, nor under
  600sp, where the person's sub-page says "Shown on the grid in Day and Week"). **On the grid:** each busy time a
  light block across its day in its person's colour, with an edge of the colour at its start, one edge's width
  further in for each person, so two people busy at once show both; behind the events, never taking a column; an
  all-day busy time covers its day; at most ten people drawn (the web calendar's ten), the first ten whose times
  Proton can give. **Colours:** each person the first of Proton's calendar colours that none of the account's
  calendars and no one before them has (the web calendar's rule), kept while the same event is invited to. **On the
  rows:** in the pane each drawn person's row has a dot in their colour at its end; a person whose times Proton
  cannot give (someone outside Proton, or one who does not share them) says "Availability unknown" after their
  answer ("Going · Availability unknown"); the person's sub-page says their busy times in words, "Tue 09:00 to 10:30",
  "Wed all day", at most eight lines, "Free in the days shown", "Asking Proton…" while asked, or "Availability
  unknown". The new event's card's rows say them as the pane's do, once the
  people its sentence names are settled: the dot in their colour and "Availability unknown" after their address
  (`Card::said_busy`, built 2027-01-01, W21P4, D-0077). **Show Busy Times and Hide Busy Times** (the maintainer,
  2027-01-01, D-0077; the web calendar's own for each participant, `BusyParticipantRow.tsx`), for one person alone and
  never for all: first in the menu of their row (the organiser's ⋮, in the pane and on the new event's card) and as a
  line of their sub-page ("Hide Busy Times" while shown, "Show Busy Times" once hidden: each says the action it does,
  and Enter on it does exactly that), offered only where their times are drawn (none for someone Proton cannot give
  times for, nor past the ten drawn). Hidden, the person's blocks leave the grid and their dot becomes a ring in the
  same colour; the others' stay where they were, and nothing is asked of Proton (a view choice, kept while the same
  event is invited to; `cera_calendar::busy::toggle_words`). No switch turns them all off (the maintainer, D-0077).
  **Find a Time** (D-0077, approved 2027-01-01; built 2027-01-02, W25P2): under Add People in the event's pane, where the
  person organises a timed event and its people's busy times are shown (so never on a free plan, in Month, Year or
  Agenda, under 600sp, or while Proton is asked), a line "Find a Time" with the answer under it: the earliest time all
  invited are free, "Tue 09:00 to 10:30", or why there is none. It is worked out from the slots already held, no
  request more, by one function of the core (`cera_calendar::busy::find_a_time`, its words `find_words`): the
  invitees whose times are known, the event's length (as the time box has it now, a held change of the time included),
  the days shown, the working hours (Preferences' Day Starts and Day Ends, 8 to 18 until the person chooses), and no
  sooner than now, a start a whole five minutes; each day in order, the first gap the organiser and all known invitees are free for the
  event's length, an all-day busy time taking its day, the event's own slot (an invitee who already accepted) counting
  as busy like any other. **The organiser's own busy events count the same** (the maintainer, 2027-01-02, D-0132: "Approved."):
  the events of the person's calendars that make them busy (each calendar's "Show others when I'm busy"; a timed event
  unless it says free, an all-day one only where it says busy; never a cancelled one or one the person declined), read
  from the store for the days shown (`OpenAccount::own_busy_slots`, no request more), so a time that clashes with one of
  them is never offered. **When it says no time:** "No time in the days shown is free for everyone" (the line is
  dimmed, pressing does nothing), "Longer than the working day", or, where no invitee's times are known,
  "Availability unknown for everyone invited". **Where some invitees' times are not known** (outside Proton, not
  sharing, past the ten asked) the time found says so after it, "Tue 09:00 to 10:30 · Availability unknown for 2
  people": they are counted, never taken for free or busy. **Pressing it** sets the event's times to the time
  shown, as the time box would (the event's zones kept, the change held and told as any time change, with Undo where
  it tells people); it says what it does, and Enter does exactly that. **The organiser's own events count too:** their
  own calendars' events that make them busy, read from the store with no request more, are busy like an invitee's, so
  the time found is free for the person as well (the maintainer, 2027-01-02, D-0132: "Approved."). Not on the new event's card, whose time is its sentence: More… takes it to
  the pane, which has the line (the maintainer, 2027-01-02, D-0131: "Approved."). Asks Proton nothing: the list and the
  line are made from the same read (`tests/core/requests.rs`, "busy times from the calendar app"). The lab accounts
  are free plans, so it is checked on the fake; on a paid plan with the beta (ROADMAP.md, "For the maintainer to
  check live"). Flatpak impact: none. **On the Mac** the same words come with each person's words (`BusyPerson::hide` and `show`, set where their
  times are drawn; the app keeps which people it has hidden and shows the one of the two the state needs); the Mac Calendar
  draws them on its card's rows and person page (W22P6, above; the person's page inside the event's popover was built by FE).
  **Requests:** the plan's entitlements once,
  on a plan that may have busy slots (none on a free plan); then for each person and days shown four requests, one
  for each kind of busy slot, as the web calendar asks (`tests/core/requests.rs`, "busy times"): two people, a week,
  8; the same week again, or the event opened again within a quarter of an hour, 0; the next week 8, back 0; a person
  added 4, for them alone; an address that could not be asked about, 0. Unlike the web calendar, which asks for
  every person, Cera stops once ten it can draw are known. **Screen reader:** the blocks are drawing only; the
  sub-page says each person's times in words. **Mac** (FE, 2027-01-01; the same core, `cera_core::calendar_busy`, `CalendarRequest::Busy` and `BusyNew`): in the
  event's popover the people box carries **Busy Times**, a line that opens to each invitee's busy times in words (the
  sub-page's words above), asking Proton only once the person opens it (and for the people and days the core does not
  keep: the counts below); a person's row has the dot in their colour and "Availability unknown" after their answer
  once read. **Pressing a person's row opens their page inside the popover** (D-0077: never a popover over the popover),
  in the event's place as Repeat's Custom… is, with a back button named as the box: the person's card (the person
  popover's, Go To's person level), **In This Event** (their answer, Optional, their busy times), the person popover's
  actions, and for the organiser **Remove from Event**, last. The new event's card's rows get the dot and "Availability
  unknown" once the people its sentence names are settled (`NewCard::people_settled`, `CalendarRequest::BusyNew`).
  The days are those the grid shows in Day and Week, and in Month, Year and Agenda the event's own day (decided by the
  agent, 2027-01-01, to confirm: the Mac does not draw the busy blocks on its grid yet, so the words carry them). The
  Mac's Calendar Settings sheet has the **Show others when I'm busy** switch where the plan has busy slots, as the store kept it (the core's
  sheet field `busy`; opening the sheet asks Proton nothing more, the first Busy Times list opened reads the plan). Not built on the Mac: the blocks on the grid, and the Optional switch of the organiser's person
  page (the wire has no edit for it yet). Flatpak impact: none (in-process requests to Proton, no file, port or permission). The lab accounts are
  free plans, so Busy Times are checked live on a paid plan with the beta (ROADMAP.md, "For the maintainer to check
  live").
- **Time zones: one picker wherever a zone is chosen** (built on GNOME 2026-12-30; the second events review's D5, D6
  and R8): the event's pane (Time Zone, Start Time Zone, End Time Zone), the secondary time zone in Preferences and the
  auto-reply's Time Zone are a row whose value is the zone ("New York · UTC-05:00"; "UTC" for UTC) with a "›"; Enter or a
  click opens the picker, Go To's list in its dialog over the row, under Go To's rules ("What Go To is for, and its
  rules": Enter is the only key that acts on a row, no checkbox, Apply or modifier; its test is met because a row is
  the zone it chooses, the dialog's title names what is being chosen and Escape closes with nothing changed). A row
  is the city as its title ("New York", "Buenos Aires"), kind Time Zone dim at the end, and a second line: **the time
  there now, its offset from UTC, and its country** ("07:00 · UTC-05:00 · United States"; the time with its weekday
  where the date there is not today's here, "Sat 01:00"; the clock the desktop's, 12 or 24 hours; a zone with no
  country in the tz database says its region). **Typing finds any word:** of the city ("york", "buenos"), of the zone's
  name ("indiana", "europe/cop"), of the country ("denmark", "united states", "usa", "south korea"), the offset as
  people type it ("utc+2", "+2", "gmt-5", "+5:30") and the abbreviation worn in winter or summer ("cet", "cest",
  "pst"); case, accents and "_" do not matter, and the city typed whole comes first, the rest a tier below, as
  everywhere on the engine (`cera_core::zone_picker`; the countries are the tz database's own `zone.tab` and
  `iso3166.tab`, kept in the build so both platforms find the same words, with a few of the words people use). **Before
  anything is typed:** this computer's zone first (the thing in view), then the zones chosen most lately (what the
  picker learned, in `pickers.json`, forgotten with the rest in Privacy), then every other from west to east by its
  offset, so a time difference is read off the list. The field's current zone says "Current" and this computer's "This
  computer" at the row's end. **UTC is offered and shown as UTC**, and a zone Proton keeps under another name
  (`Etc/UTC`) is shown as the name it keeps, never as the first zone of the list. **One place is one row** (2026-12-30):
  a zone held under an old name (`Asia/Calcutta`, by the field or the computer) is Kolkata's row, marked, never a second
  row; a place is found by its old names too ("calcutta", "saigon"), and one Proton keeps under its old name is shown
  by its current one (`Europe/Kiev` as "Kyiv", found by "kiev"; `cera_calendar::zones::place_name`, `other_names`). Only the zones Proton
  keeps are offered (`cera_calendar::zones::offered`); the zone data is local, so the picker asks Proton for nothing.
  The picker is a function of a row that holds a zone (`crate::zones::ZoneRow`) and gives the zone chosen to whatever
  asked, the event's pane's Time Zone page among them. On the Mac the picker is Go To's list on the same
  rows, each with the globe symbol, opened from the Time Zone row of the event popover's time box (built 2026-12-31,
  10E3; the popover's, FM2). Flatpak impact: none (the zone data is in the build, the clock the desktop's).
- **Repeating events** ask "Only This Event", "All Future Events", "All Events" (where Proton allows each), in a
  popover on the event, and **people are told with Undo**, never asked ("Telling people, with Undo").
- **Join Meeting** on every event with a meeting link (Proton Meet, Zoom, Teams, Google Meet, Slack, Webex and the
  like, `cera_calendar::links`), a plain button in the card and in Mail's invitation card at any time, the prominent
  one from 10 minutes before until the end (maintainer, 2026-12-30), and from then in the notification and the tray. Ctrl+J and Go To's "Join “Standup”" join the event selected where it has a
  link, else the soonest shown whose Join is on offer now; with neither, a toast says there is no meeting to join
  (built on GNOME, 2026-12-28).
  **Every service is known by name and drawn beside it** (built on GNOME, 2027-01-01; `cera_calendar::links::service`):
  Proton Meet, Zoom, Google Meet, Teams, Slack, Webex (its `meet`, `join`, `j.php` and personal-room forms), Jitsi,
  Whereby, GoTo Meeting, Skype, Zoho Meeting, BlueJeans, Chime and RingCentral, in a line "Zoom Meeting" with Join
  "Join Zoom Meeting" and the service's small mark before its name: a one-colour symbol drawn for Cera (a letter in a
  rounded square, `linux/packaging/icons/draw_meetings.py`), never instead of the name, and never a service's or
  Proton's logo as Cera's own branding (the mark only identifies the service where its link is, as AGENTS.md allows).
  **A link to a service Cera does not know** is a meeting where Proton's calendar makes it one (the event's conference
  link) or where the place is only an explicit link: it is named "Meeting on example.org", the host and never the whole
  link, with a generic camera mark and a plain Join Meeting, never the prominent one (decided by the agent, 2027-01-01:
  Proton's web calendar, Outlook and Google Calendar give Join only to services they know, so one that Cera cannot
  vouch for is never pushed at the person; a link in the notes that no service owns stays a plain link). A place that
  is only the meeting link is not shown, and a reminder's notification says the service in its place. The tray says
  "Join Proton Meet" in words only: the shell draws its menu and cannot see Cera's marks. Each service's link forms
  are tested in `cera_calendar::links`.
- **Proton Meet links,** made as the web calendar makes them (maintainer, 2026-12-27: "it is nothing new, so port
  it"). Add Proton Meet Link, the meeting's line in the card and the pane of an event the person organises with none,
  makes the meeting at once, as the person asked for it (with the change itself, once its wait is over where
  invitees are told, so a change undone makes none), and puts its link into the event, and the card stays open, saying "Adding a Proton Meet link…", then shows the meeting's line, named "Proton Meet" and never by
  its link (maintainer's report, 2026-12-29: it closed instead); a series with no one invited closes it for the
  popover asking which of its events, and one cancelled or refused offers Add Proton Meet Link
  again. Where Proton's Add Proton Meet Links Automatically is on, an event given its first people in the pane gets
  its link **as the change is sent**, not as the first person is typed: the held line says who is told ", with a
  Proton Meet link added," (`cera_calendar::pane::held_under`), so the person reads it before invitations go out,
  and a change let go or undone leaves nothing at Proton, a spare meeting included (maintainer,
  2026-12-27); Remove Meet Link takes it out after, and the setting is Calendar Settings' (the form's Turn Off and
  Don't Add went with the form, decided by the agent, 2026-12-30). An event made from the new event's card with invitees gets its link as it is made, the card's Proton Meet
  line saying so before Return ("Added as the event is made, as your Proton setting asks", with × to leave it out) ("…then adds it with a Proton Meet link") and a toast after with Turn Off; "on Meet" in its
  sentence adds one whatever the setting. Removing a link takes it and its block in the notes out of the event, and Proton deletes the meeting
  itself; the meeting's name follows the event's title. A link only written in the notes is the person's text, not
  removed by Remove Meet Link.
- **Other providers of meeting links** (the maintainer, 2027-01-02, D-0139): the event's Add Video Call menu lists
  Proton Meet first and a provider's entries after it. Nextcloud Talk comes from Vox Nubis where it is installed and
  signed in, over the family's channel ("The family's apps in Go To"), Vox Nubis making the conversation with its own
  login and handing the link back; a spike works out the interface on both platforms first. FaceTime is not offered:
  Apple gives other apps no way to make a FaceTime link. A provider added later, none planned, follows one design:
  "for the others, i would say the route is to let the user login, we save the token securely, and then pressing the button acts as if it’s them creating a meeting link (like the teams web app does). teams is not on the roadmap right now, this is more about design, only facetime, nextcloud and proton meet is interesting right now, so this is more about how to do it in the future if more should be added. if facetime is not natively supported by apple that one just goes out the window too, and we investigate cera to vox now, and then let the rest be design decisions if it gets planed in the future.": the person signs in to it in Cera, the token kept in the platform's keyring, and the
  button makes the link as the person would in that provider's web app, with no app registered on its service.
- **On GNOME:** the event's pane is an `AdwOverlaySplitView`'s end sidebar, its sub-pages an `AdwNavigationView`,
  under 600sp an `AdwDialog` bottom sheet; Ctrl+Alt+I; "Attendees" as GNOME Calendar names them on the card.
- **On the Mac: the event's popover** (the maintainer, 2027-01-01, D-0040: "i generally want it to lean on mac
  calendar, but with the improvements and capabilities added in from it being proton (adding meetings etc) so so we
  pick the apple calendar way, the moden way, not the old style panels"; built 2027-01-01, FM2,
  docs/design/mac-revamp.md, "Cera Calendar"): an event's details open in a popover by the event, as Apple's Calendar
  does, with no side panel and nothing on ⌥⌘I. **A click selects** an event (outlined in the accent, as "Grid" says),
  and what acts on "the event" (Delete, the move keys, Copy, Duplicate, Join, the answers) acts on it; **a double
  click, Return, ⌘E (Edit Event) or ⌘I (Get Info) opens its popover**, and so do Open in its menu, Go To's Open and a
  find chosen in Search Events; a click on empty time or Escape lets the selection go. A right click selects it and
  shows its menu (the event's one list above), only the items that apply. **What the popover holds**, as
  Calendar.app's column of rounded boxes in the core's order: the title (the calendar's colour as a bar beside it and
  the time); for a series with no one invited This Event | All Events above it; for an invitation the answers as one
  segmented row, Reply with a Note under it; **the time**, the day in bold and the core's line under it, then the
  reminders it has in words, or "Add Reminder, Repeat or Time Zone" where none of them is set and the event can
  change; a click opens it into labelled rows, Starts and Ends (date pickers), Time Zone (Go To's zone picker), Repeat
  (the core's named choices; Custom… opens in the popover in the event's place, with Cancel and Done) and Reminders
  (each its time and kind and a remove button, Add Reminder, Use the Calendar's); the meeting (its service's mark and
  name, GNOME's drawings as template images) with Join, and the place;
  the calendar as a pop-up with each calendar's dot; the invitees ("Invitees" as Calendar.app names them) with their
  answers' marks, each name opening the person popover, a remove button where the person organises, Add Invitees
  (contacts dropped there are invited); the notes. A change made offline or refused shows at the top, a held change
  (Discard, Send Now) and the event's Delete (or Remove from Calendar), in words, at the foot. **It stays while
  another app is in front** (so Contacts can be dropped on Add Invitees) and closes on a click elsewhere in the window,
  Escape or another event opened; closing it sends what it held, the event staying selected. The series question
  ("Only This Event", "All Future Events", "All Events") is an alert. The toolbar's Invitations (the tray symbol with
  the count) opens a popover of the core's rows, each with what it overlaps and answered there, Open showing the event
  with its popover. "Up
  next today" and the new event's card's More… went with the inspector (decided by the agent, 2027-01-01: the
  popover shows one event, and Return on the card makes the event, whose popover then holds the rest). The move keys
  draw a dashed ghost until they rest. Flatpak impact: none.
- **Built on GNOME (2026-12-27):** a drag across empty time in Day or Week makes an event of the quarters it
  touches, its ghost in the default calendar's colour showing its time as it goes ("10:00 to 11:30"); across the
  all-day row or Month's days an all-day event; a double click on empty time an hour from the quarter clicked, in
  Month or the all-day row an all-day event; a click chooses that hour (in Month the day), which the arrows move
  (Up and Down half an hour, Left and Right a day; in Month a day or a week), Shift+Up and Shift+Down shorten or
  lengthen by 15 minutes, and Return makes an event over (Ctrl+N too). A new event is
  first a **placeholder**, on this computer only (maintainer, 2026-12-27: "an event never named is never saved", then
  "no changes means no event"): in the grid with the ghost's look, titled "New Event", in the default calendar
  (Proton's default calendar where the person may write to it and it shows, else the first of their own that shows,
  of the first account with one), with the new event's card beside it (below). It becomes a real event at Proton
  only by Return in the card, once something is changed or read; Escape or a click elsewhere removes it, with nothing
  sent and nothing to undo. The card's words are the window's size, not the smaller size of the event (or the ghost)
  it points at. **The placeholder drags and resizes** as an event does while its card is open (built 2026-12-30):
  pressed, it moves by quarters across days and times; its top and bottom edges change its start and end; its foot
  held at the hours' foot goes on past midnight; the card's When line takes the time dropped, which stands until the
  sentence says another; a click on it puts the focus back in the card; a drag on empty time beside it makes a new
  placeholder (the old card closing as a click elsewhere does). An event that can be changed drags to move it, across days and times, snapped to quarters, its
  ghost showing where it goes; onto the all-day row it becomes all day, an all-day one dropped in the hours an hour's
  event; in Month to another day at its time; its bottom edge changes its end and its top edge its start (the pointer
  shows both; the top only on an event tall enough for two edges), the other end and its zone kept; Ctrl as it drops
  makes a copy there instead (a single event, no one invited). Dropped on a calendar in the sidebar it moves there
  (every occurrence of one that repeats; Ctrl copies it), and onto another account's calendar it is copied, never
  moved; the row lights while held over it, and its tooltip says what the drop does or why it is refused ("“Holidays”
  is read-only"; an event with attendees, or an invitation, goes to no other account, where it would have a second
  organiser). Dragged past the window's edge it becomes a system drag that gives its `.ics` (a repeating one whole,
  named by its title) to Files or another app, and its words as text ("Design review, Friday 2 January, 14:00 to
  15:00, Room 4"), read from the store as the drag begins and written only when the drop asks. Checked on the GNOME
  VM with lab accounts A and B (2026-12-28): the top edge, a drop on A's other calendar (moved) and on B's (copied),
  Repeat's Custom… (Tuesdays and Wednesdays until a date) and Undo of All Future Events joining the series back, at 2
  to 4 requests a minute per account; the drag out of the window is not yet seen there. Held a second at the grid's side, over ‹ › or over a
  day of the mini month, a drag springs to the next period or that day and goes on; the hours scroll near their edge;
  Escape cancels it. One invited to (Only the organiser can change it), in a subscribed, holiday or see-only shared
  calendar does not drag: its click opens its popover, which reads only and says why. A press that does not move
  is a click, opening the popover, beside the event where there is room and below it (above near the window's foot) where the event spans the grid, as one does in Day. The popover reads first, as "The event's card" above says.
  The view behind goes on being drawn while a card or the pane is open, each following its event ("Changes show at
  once"), the pane showing it again as the store has it where nothing in it is being edited or held.
  The pane's Tab goes only to what one edits: the All Day row and its switch are one stop, and a When row none (its
  date, time and lists are). A change to a repeating
  event with no one invited asks which of its events in a popover on the event ("Delete “Standup”:", "Move
  “Standup”:") with Only This Event (what Return does), All Future Events (not from its first event) and All Events
  (one giving it a new rule not for one event), the narrowest first, Escape changing nothing; one with invitees asks
  nothing and tells them with Undo ("Telling people, with Undo"), a repeating one changing or deleting all its events
  together, as Proton changes such a series as a whole. A one-off with no invitees asks nothing: Undo puts it back. Each change goes through the core at once, one after another (a second waits for the
  first, so two quick ones never cross), and a toast says it with Undo ("Moved “Lunch”, Friday 5 February, 14:15");
  Ctrl+Z undoes the last (and takes that toast away, as what it offered is done), the window's after a text field's own: an event made is deleted, a change written back, a
  deleted one made again, an occurrence deleted alone put back, a change to an event and those after it, or their
  deletion, joined back into the series as it was (its rule again, the new series gone, the single edits from there
  made again, in one request); a series deleted whole says it cannot be undone; undoing a change to an event with invitees asks
  before mailing them again. Copy (Ctrl+C) and Paste (Ctrl+V) make the event again at the empty time chosen, its
  length kept (in Month at its time that day), else at its own time on the day shown; Duplicate (Ctrl+D) at the same
  time; Delete deletes the event selected (the grid's key); Alt+Shift+Up and Down move it 15 minutes, Left and Right a
  day, shown at once with a ghost and said by the screen reader, a burst going to Proton as one change once the keys
  rest. Go To lists New Event, Undo Move (what Undo puts back), and for the event selected Edit “Lunch”…, Duplicate,
  Copy, Delete and the four moves, and Paste “Lunch” once one is copied. Checked on the GNOME VM with lab account A
  (2026-12-27). **The ghost says its length, and an end can go past midnight (built on GNOME 2026-12-30):** a
  drag, resize or key's ghost says, under its title (semibold), the times and the length, "10:00 to 11:30 · 1.5 hours"
  ("· Copy" last while Ctrl is held; "Thu 31 Dec, 20:00 to Fri 1 Jan, 02:00 · 6 hours" over midnight; "3 days" for
  several all-day days), or the times and length alone where the ghost is too short for two lines; what is dragged
  leaves its place as a faint shape with no words, so the ghost reads clean. **An end past midnight:** a bottom edge
  (or a sweep from the hours) held at the hours' foot, the hours scrolled to it and the pointer in their last 10
  pixels or below them (a window that fills the screen leaves the pointer no room below, so the foot is the place),
  waits half a second and then goes on into the next day, a quarter of an hour each quarter of a second, to twelve
  hours; moved up it follows the pointer again; the ghost goes on in the next days' columns as a tint of its colour
  (as far as the view shows them). Escape cancels it as any drag, and it makes the one request any resize makes, with
  Undo. The new event's placeholder goes on past midnight the same way, dragged or read ("Friday 21 to 2"), its tails in
  the next days' columns. A Week event continued past midnight is a drag target in the next day's column too (a move
  by its block there; its foot is the event's end, its top the day's, so it moves rather than resizes there); in
  Month, a bar in a later week likewise.
- **The grid to a screen reader, built on GNOME (2026-12-28):** each grid is a named group: "Days" (Week's and Day's
  heads), "All-day events", "Events by the hour; the arrows choose a time, Return makes an event" and, in Month, "Days of the week". The empty time chosen is the
  hours' description ("Chosen: Wednesday 30 December, 16:00 to 17:00"), changed as the arrows move it, and the same
  words are what the keys say as they move it. A day's head and a day's number say the whole day ("Monday 28
  December, today"), never the short "Mon 28" drawn; "3 more" says "3 more events on Friday 1 January"; an event says
  its title, time, calendar and state, as its tooltip does. GTK tests check the
  roles and names (`calendar/views.rs`); the tree was read with AT-SPI on the GNOME and Plasma VMs (2026-12-28).
  Left: heard with Orca, which Principle 8 asks for; the Mac's grid (M3).
- **The new event's card, built on GNOME (2026-12-30; the review's Decision 3):** one card to create, whichever
  way an event is begun: a drag across empty time, a double click, Return on a chosen time, the header's "+" (at the
  header's start since 2026-12-29) and Ctrl+N all make the placeholder and open the same card beside it, 360 pixels
  wide and made of the event line, as the event's own card is. It goes to the placeholder's right, else its left,
  where that side has room for the card whole; where neither has, as in Day, where the placeholder spans the grid, it
  lies over the placeholder's right part, pointing at its left, whose title still shows (a card placed where it does
  not fit is closed by GTK as it opens, and in Day none showed, 2026-12-31; **the event's own card is placed the same
  way** (built 2027-01-01): beside the event, else below it or above it where that side holds the card's height, and where
  none has room, as in Day at 800 pixels with an event in the middle of the hours, over the event's right part pointing at its left, the event's
  title showing; `calendar/popover.rs`, `placed`); under 600sp it is a bottom sheet inside the window, as
  the event's card is, never a popover pointing off it (2026-12-30). A time chosen in another week, or one let go
  when an event was selected, is no time a new event begins at (the next whole hour, or 9:00 of a day shown, instead),
  and a new event added takes the focus in the grid, never a day's header. Its **title reads a sentence**, in English or Danish
  ("Lunch with Anna Friday 12:30 at Café Noir", "Frokost med Anna fredag kl. 12 på Café Noir"), as it is typed
  (`cera_calendar::quick`; ARCHITECTURE.md, "Commands, Go To and typed times"); with nothing typed, a dimmed line
  under it says what may be typed. **The sentence grows:** repeats ("every Tuesday", "every other week", "daily
  until 3 March", "on weekdays 10 times", "hver mandag"), said in Repeat's own names ("Every Week on Tuesday");
  reminders ("remind me 10 min before", "alerts 1 day and 1 hour before", "påmind mig 15 min før"), an all-day
  event's whole days at 09:00 that day; ranges of days ("3-5 March", "March 3 to 5", "fra 3. til 5. marts"), all day
  or from the first's start to the last's end; "tonight" (19:00, or the evening's time typed), "in 2 hours" (from
  now, to the minute) and "in 3 days" (a day); and a Proton Meet link from its own words only ("on Meet", "via Proton
  Meet", "with Proton Meet", "med Meet", "på Meet"), never a bare "meet" ("Meet Anna" is a title). In the field the
  words read are underlined and the people invited bold. **Under the field, the title it will save** (the events
  plan's EV2a, 2026-12-30; the calendar review's finding 11, both reviews' first step), in the heading's size, read
  live ("Design review with John"), its tooltip "The title it will save, read from what you typed"; with nothing
  typed, a dimmed line in its place says what may be typed. The field stays one line, as Fantastical's and
  Calendar.app's Quick Event are (decided by the agent, 2026-12-30): the title line shows what the field's tail
  hides. What cannot be read stays in the title and is never guessed: a date that does not exist ("31 February"), a
  weekday that is not the date beside it, a name that is no contact, and a first name two contacts share are each
  said under the title, and invite no one. Names are looked up among the account's contacts in the store.
  Where the sentence gives no day or time the event keeps the placeholder's (the drag's, the chosen time's, else an
  hour from the next whole hour); a day with no time is an all-day event; a time with no day is today while it is
  still ahead, else tomorrow; a bare weekday is the next one from today ("next friday" the Friday of next week); the
  rest of what is settled where a sentence could go either way is the parser's header and tests.
  **The placeholder** has the drag's ghost's look and words (its title, semibold, over its times and length, or
  those alone where it is short), **opaque** (in Soft its colour's tint laid on the window's ground; Vivid's fill is
  opaque already) and above the events it covers, so its words never mix with theirs (the second review's D15), and
  **follows** the time read once its word is settled (a space, a comma, or a short pause: "at 1" may
  become "at 13"), moving within the hours in 150 ms, the hours scrolled to a time out of sight, and a screen reader
  hears its new time once; it goes on past midnight in the next days' columns as a drag's ghost does, and it drags
  and resizes in the grid while the card is open ("Built on GNOME (2026-12-27)", below). A day outside the
  period shown does not move the grid while typing: the placeholder stays where it was, faint, and the When line says
  "Monday 15 March, not in this week"; Return makes it, and the toast offers **Show** (Ctrl+Z still undoes).
  **Its lines are the event** (the second review's R2; the maintainer, 2026-12-30: "work is first class in the new
  card"), always in one order (`cera_calendar::new_card::lines`, so the Mac's card has it): **When** as the event's
  card says it ("Wednesday 30 December" over "10:00 to 11:00 · 1 hour"), edited in place, a time set there (or by
  dragging the placeholder) standing until the sentence says another; under it, where the time overlaps the person's
  own events in the period shown (not cancelled, not declined), "Overlaps “Standup” 09:30 to 10:15" (and "and 2
  more"), read from the store, an event the person holds in two of their accounts (organised in one, invited to in
  the other) counted once; **Repeat** where one was read, in Repeat's own names ("Every Week on Tuesday", "Every
  Weekday, 5 times"); **the people**, a row each, the name over the address ("Optional · …" where so), the sentence's
  first in the order typed, then those added in the card, each row's menu (its ⋮, a press on the row, the Menu key or
  Shift+F10) **Make Optional** or **Make Required** and **Remove** (one the sentence read is taken back, the name
  staying in the title); then **Add People**, which pressed becomes a field in place completed from the account's
  contacts and groups as the composer's recipients are (Go To's list engine: the first row highlighted, Enter or a
  click takes it, an address typed becomes a person, a group its members), each person picked a row of their own at
  once and the field waiting for the next, Return with nothing typed, Escape or leaving it closing it; **Reminders**
  where read ("10 minutes before"); the **calendar** with its dot, chosen in the card from the account's calendars
  that can be written and show (never typed in the sentence); **Proton Meet**: "Add Proton Meet Link", which pressed
  makes the line "Proton Meet" over "A link is made as the event is added" (the link is made with the event, at
  Return, as "on Meet" makes it), with × to leave it out; where Proton's Add Proton Meet Links Automatically is on and
  the event has people (and no other service's meeting in its place or notes), "Proton Meet" over "Added as the event
  is made, as your Proton setting asks", with × (this event only); **Add Place** and **Add Notes**, each edited in
  place, a place typed there standing until the sentence says another. **A line the sentence filled** (When, Repeat,
  Reminders, Proton Meet, the place) says **"from your words ×"** at its end, in the accent's colour: pressed, the
  reading is taken back, its words staying in the title and read as title words ("Call with Anna at Café Noir" then
  has no place), and the sentence is read again around them; the chips of the first card went with this (the second
  review's R2: what was read showed twice). A person needs no such mark: their row's Remove does it. The keys move
  the time as they move an event: Alt+Shift and the arrows anywhere in the card, and in the title Up and Down half an
  hour, Shift+Up and Shift+Down shorter or longer by 15 minutes. Tab goes from the field to the lines (one stop, the
  arrows within), then More… and the default button.
  **The default button names what Return does** (the second review's question 3, decided by the maintainer
  2026-12-30), at the foot's end, in the accent: **"Add"**, **"Add and Invite John"** (the first name, or the address),
  **"Add and Invite 3 People"** (`cera_calendar::new_card::add_words`), its tooltip and what a screen reader hears
  after it the whole of it ("Adds the event with a Proton Meet link and sends John Smith the invitation"); off while
  nothing is changed or read, when Return does nothing. **More…** at the foot's start. **Return** in the field, or the
  button, makes the event, with a toast "Added “Lunch”, Friday 5 February, 12:30" and Undo, as any change, naming
  those told ("… John Smith is told in 10 s", Undo inside the wait sending nothing); **no question follows** (the old "Send Invitation?" alert went): the button
  said who is told before Return, which is Go To's test (DESIGN.md, "What Go To is for, and its rules"). Go To's New
  Event row asks nothing either: one that invites anyone waits for Undo, its toast naming them ("Telling people, with
  Undo"). The foot's sentences went with the button
  ("Return: …", "Escape: nothing is added"). **Escape** with no line's field open closes the card, adding nothing; **a
  press elsewhere in the window** closes it too and adds nothing, and does what it does there (a drag on empty time
  makes a new placeholder; a press on an event opens its card), and where something was typed a toast says "“Lunch”
  was not added" with **Reopen**, which brings the card back as it was, its people and Meet line too. The card asks
  for no pointer grab, so the placeholder under it can be dragged (decided by the agent, 2026-12-30, as Google
  Calendar's and Notion Calendar's quick cards let the block be moved while open); it closes itself at a press
  outside it and its own lists (the calendars', the people's completions, a person's menu). **More…** moves the card
  into the event's pane as it is (its sentence, its lines, its people and its Meet line), where Return makes the
  event and the pane then shows it, for the zone, Repeat's Custom… and the reminders one by one (decided by the agent,
  2026-12-30: the one card grown, rather than a second form); another event shown or the pane hidden leaves it as the
  card's Escape does, Reopen bringing it back. Under 600sp, where the card is a sheet, More… is not offered. Where Cera differs from GNOME Calendar: its
  new-event popover has a title, a calendar list and an Add button; Cera's card reads a sentence and Return adds it,
  as Fantastical's does, with the event's lines under it, as Fantastical's preview and Google Calendar's quick card
  ("Add guests") show. **Requests:** typing and adding people ask Proton nothing (the contacts are the store's); Return
  asks exactly what making the same event (and its Meet link) by hand asks (`tests/core/guard.rs`, "a sentence
  typed"). Go To shows a last row "New Event “Lunch with Anna”", its time, place and people under it, only where the
  text reads as an event with a day, a time, a length or "all day" in it (rule 8: text that reads as nothing gives no
  row, and nothing acts on a guess the person cannot see; rule 9: it is a creation row, last); Enter makes it, asking
  first where it invites people. Checked on the GNOME VM with lab account A in light and dark (2026-12-30): a drag
  and Ctrl+N, English and Danish, Return with a repeat, a reminder and a Meet link, the overlap, "not in this week",
  Reopen and Escape, at the event loop's 8 to 14 requests a minute per account. Flatpak impact:
  none. Left: the same row in the Mail window's Go To; time zones typed ("15:00 New York"); the Mac (10D and 10E take
  `cera_calendar::new_card` as it is).

**Invitations.** One list of those waiting (title, time, organiser, the calendar it goes to) with Accept, Maybe,
Decline and Show Invitation in Mail; answering removes it. The same three are in the event's popover, the
invitation card in Mail and the notification. Answering one from outside Proton asks which calendar once per account.
- **Overlaps and names in the Invitations list (built on GNOME, 2027-01-01):** a row says what its invitation overlaps
  among the person's own events under its time, in red ("Overlaps “Standup” and “Lunch”"), read from the store of the
  row's own account and nothing asked (`OpenAccount::clashes_of`, the row's `overlaps` on the wire for the Mac).
  **Across accounts** (built 2027-01-01, D-0063, FE; GNOME and the Mac): read from every open account's calendars, each
  from its own store and nothing asked (`OpenAccount::clashes_across`, `invitation_card::others_across`), so a work
  invitation over a personal appointment says so; the same meeting kept in two accounts (one UID, at the same time) is
  named once, and the invitation's own copy in another account, or one of its UID, not at all. An event with no UID yet
  (only just made) is never taken for another's. **An
  answer's notice and its row in Mail's list name the answer** ("Jane Doe accepted “Lunch”", "answered Maybe to",
  "declined"; a row's subject "Accepted: Lunch"), from the attendee's answer in the calendar store, and a row shown is
  named again, a second after the store changes, where the store now names what Proton's subject only hinted at.
- **Built on GNOME (2026-12-27):** an invitation not answered is hatched and outlined in its calendar's colour; one
  declined is hidden, or with Preferences' Show Declined Events (Cera's own, off: Proton's web calendar keeps no such
  setting) shown faded and struck through. **The Invitations row** under the mini month shows while any wait, with
  their count; chosen, a popover lists them, every account's, from each one's own calendars shown or not, half a year
  ahead, soonest first: the title, the time, "From" the organiser and the calendar, Accept, Maybe and Decline, and
  Show Invitation in Mail (the mail icon); an answer takes the row off, and a row chosen (a click, Return) shows the
  event in the grid with its popover. **The popover** of an invitation reads only ("Only the organiser can change
  this event") and has the person's answer in words, Accept, Maybe and Decline as one toggle group with the answer
  given chosen (choosing another sends it and closes the popover), and Show Invitation in Mail, then alone at its end
  **Remove from Calendar** (decided 2026-12-29, as Proton's web calendar lets an invitee delete their own copy).
  It asks nothing and waits for Undo ("Telling people, with Undo"), whether or not the event repeats: an invitee
  cannot take out one occurrence of the organiser's series, so the whole series goes with its changed occurrences,
  which nothing could put back once Proton has it. Where they had said yes or maybe (and it was not cancelled) the
  toast names the organiser, "Removed “Lunch” from your calendar. Jane Doe is told in 10 s", and once the wait is over
  it declines first as the web calendar does (the reply mailed, the answer put at Proton) and then deletes in the one
  sync; otherwise it tells no one and only deletes. A cancelled one goes at once, no one told ("An invitation is
  yours"). Undo inside the wait puts it back with nothing sent; after it,
  there is no Undo. Each answer shows at once, waits for Undo the same way and is said in a toast naming the organiser
  ("Accepted “Lunch”. Jane Doe is told in 10 s"; the Mail card's buttons too, Undo choosing the answer before); the
  organiser gets Proton's reply mail, as the web calendar sends it; the answer given already sends nothing. An event's "›" list in Go To has Accept, Maybe and
  Decline but the answer given, and Show Invitation in Mail; with an invitation selected in the window, Go To has
  "Accept “Lunch”" and the others (rule 4), with no keys. **The organiser** sees each attendee and their answer in the
  popover ("Anna: going"; counted past six), and "Invite Attendees…" or "Edit Attendees…" there opens the event's pane at its people, in view and
  focused (maintainer's report, 2026-12-29: it opened at the top). **The pane's People** are rows ("The event's
  pane"), Add People a field completed from the account's contacts as the composer's recipients are (rule 6).
  Sending mails only those the change concerns, as the core works it out (`cera_core::calendar::told`): those newly
  invited get the invitation, the others an update, those taken off a cancellation, and the toast names them all
  (two named, more counted); a change only to the reminders mails no one; a repeating event with invitees changes
  all its events. Checked
  on the GNOME VM with lab accounts A and B (2026-12-27): A invited B, B saw it hatched, in Invitations
  and as a card in his mail (Proton filed that mail as spam), answered Maybe in the popover, Accept on the card and
  Maybe from Go To's "›" list, A saw each answer, and A took B off, B's copy then showing cancelled. A note with an
  answer is built ("An invitation is yours"). Left: answering an invitation from outside Proton, which
  asks which calendar; the invitation notification. Email Attendees… is built (Moving between the windows, 3).

**Calendars, Proton's extras:**
- **Get Info / Calendar Settings:** name, colour, description, default reminders, default event length, and for a
  shared calendar the owner and one's permission. **Built on GNOME (2026-12-27):** Calendar Settings… in a calendar
  row's menu and Go To's "Calendar Settings for Work" open one `AdwDialog`: Name and Description, Colour (Proton's
  twenty, the calendar's own marked), Length of New Events (30, 60, 90 or 120 minutes, as Proton's apps offer) and
  the notifications a new timed event and a new all-day event start with (each by notification or email, as the
  event pane's). Save (Ctrl+S, Ctrl+Return) writes only what differs, the web calendar's requests (the member's name,
  colour and description in one, the length and notifications in another); Cancel or Escape changes nothing. **Every
  member keeps these for themselves (maintainer, 2026-12-29),** read-only access to the events or not, so each kind
  offers what Proton's web calendar offers for it: the person's own calendar all of them; one **shared with them** or
  a **subscription** its name, description, colour and both notifications, not the length of new events (the web
  calendar's `getShowDuration`: an owned calendar's only); a **holiday calendar** its colour and its notifications
  (all-day, so titled just Notifications), its name and description shown dimmed, as Proton names them. A calendar
  not the person's own also shows This Calendar: a line on whose it is ("This calendar was shared with you by Anna.
  Its name, colour, description and notifications here are yours alone."), the kind, for a shared one the owner and
  what the person may do with its events (a subscription's owner at Proton is the person's own address, so it names
  none, as the web calendar names none). **"Show others when I'm busy"** (`MakesUserBusy`; built on GNOME
  2027-01-01, E6): a switch for every kind, as the web calendar offers it, only on a plan with busy slots ("Busy
  Times") and hidden on one without, "Others in your organisation see when this calendar’s events make you busy,
  never what they are." under it; Save sends it in the settings' one request with the length and notifications, and
  nothing where it is as it was. The plan's entitlements are read with the calendar's settings as the dialog opens,
  once (none on a free plan); Save refuses it unsent where the plan has no busy slots (`tests/core/requests.rs`).
- **Share…,** in Proton's words: **People** (Proton users, each "See all event details" or "Edit", Remove, Invite)
  and **Links** (Full view or Limited view, Copy Link, Delete Link). **Built on GNOME (2026-12-28):** an `AdwDialog`
  from a calendar row's menu, for a calendar of the person's own, with the web calendar's two sections. "Share with
  Proton Users" lists each person (a member, or "Invite sent" or "Declined") with a Permissions choice ("See all event
  details" or "Edit event details") and Remove, Revoke or Delete; under them, addresses separated by commas, a
  Permissions row ("View (see all event details)" first, as the web calendar starts, or "Edit (view, create or edit
  event details)"; "You can change or remove permissions at any time.") and Share. An address that is not a Proton
  account, one's own, one already invited, or past the 49 people a calendar may have is refused under the header in
  the web calendar's words, with nothing sent. "Share with Anyone" lists each link by its label ("Unlabeled") and its
  view, with Copy Link, Add Label… or Edit Label… and Delete Link… (asking first, in the web calendar's words); under
  them, an Access row (Limited view first, its subtitle saying what the link shows), the label ("only you can see
  the label") and Create Link, which copies the new link. Five links at most. Each change is said in a toast in the
  web calendar's words ("Member added", "Permissions changed for…", "Link deleted"). On a free plan Share… is the web
  calendar's notice, "Upgrade to a Mail paid plan to share your calendar.", with Open in Browser for Proton's page.
- **New Calendar…, Subscribe to Calendar…** (a URL and a colour; read-only), **Add Holidays…** (country, language,
  colour, reminders). **Built on GNOME (2026-12-28):** the main menu's Add Calendar submenu and Go To hold all three,
  each an `AdwDialog` with an Account row when more than one account is open (the chosen calendar's account first).
  New Calendar… (Ctrl+Shift+N) asks a name, a description and one of Proton's twenty colours (a random one chosen,
  as the web calendar chooses), and makes it with the web calendar's defaults (30-minute events, a notification 15
  minutes before a timed event and at 9:00 the day before an all-day one), the account's default calendar if it had
  none. Subscribe to Calendar… (Ctrl+Alt+S) asks the address and a colour, no name: Proton names the calendar by its
  address, then as the calendar names itself once fetched. Proton checks the address first, and one it will not
  fetch is refused in the web calendar's words under the field, with nothing made. Add Holidays… lists Proton's
  holiday calendars by country, the one for the time zone chosen ("Based on your time zone"; with none, no country
  until the person chooses one), a Language row
  when the country has more than one, a colour and the all-day notifications (none to start, as the web calendar
  starts them); a country already added says "You already added this holidays calendar". An account at its plan's
  limit (three calendars of every kind on a free plan, 25 on a paid one, one place kept for a calendar of one's own)
  says so in the web calendar's words above the fields as the dialog opens, and its action waits. Removing a holiday
  calendar needs no password, but a subscription's or one's own calendar's removal does, so those go to Proton's
  page (Delete Calendar…). **A holiday calendar's Delete Calendar… removes it in Cera on both platforms (2026-12-31,
  MI):** the core asks ("Remove Holidays?") and, on the yes, makes the request the web calendar makes
  (`OpenAccount::remove_holidays`); no page of Proton's opens.
- **Booking pages** (Proton's paid scheduling; important to the maintainer, **the first step after the basics**;
  built on GNOME, 2026-12-28, checked against the fake Proton only, the lab accounts being free). Under the calendars
  in the sidebar, as the web calendar puts them, a **Booking Pages** section per account that has a page or room for
  one, its + making a new one. Each page is a row in its calendar's colour with its name (a warning mark where its
  signatures do not hold); choosing it copies its link ("Link copied to clipboard", the web calendar's words), and
  its menu (right click, the Menu key, Shift+F10) has Copy Booking Link, Edit Booking Page… and Delete Booking
  Page…, which asks in the web calendar's words ("Previously booked events won’t be deleted"). The page's dialog,
  GNOME Calendar's editor's way, has Title and Description; Proton Meet Link (each booking its own meeting) or a
  Location; Calendar (one of the person's own, fixed once made, as Proton keeps a page in its calendar); Length (15,
  30, 60, 90 or 120 minutes, 30 to start); Minimum Notice (none, 2 hours, 48 hours, not on the same day); Available
  Times, each a weekday with a from and a to by the quarter hour in the page's zone, repeating every week (the
  working days from 9:00 to 17:00 to start, as the web calendar starts them); and Check for Conflicts, a switch per
  calendar **(maintainer, 2026-12-29, as the web form keeps them apart, `BookingFormCalendarField.tsx`)**: Calendar
  offers only the person's own writable calendars (never shared, subscribed or holidays, never a disabled one), while
  Check for Conflicts offers every calendar the person sees, shared with them and subscribed to included, in the
  sidebar's order, except disabled calendars (the member's `Flags`, `CalendarInfo::disabled`) and the holiday ones. The
  calendars a page already checks that the list does not offer are kept as the page has them when it is saved. Proton
  computes the busy times from the page's `ConflictCalendarIDs`, so offering more calendars asks nothing more of it. A page of single dates made in the web calendar keeps its dates as they are, which the dialog says. Save
  is refused with the web calendar's words ("Add a title", "Add a time slot", "You’ve reached the limit of booking
  slots (n/200)"). New Booking Page… is also in Go To where an account's plan has room; a plan without booking pages
  shows no section and no command, and Go To's row is not offered. An event booked through a page carries the
  booking mark (a person added) in every view, says "booked through your booking page" to a screen reader, and its
  popover says "Booked through your booking page “Name”". Insert ▸ Booking Link is in the composer ("The
  composer"). **The Mac draws the same from the core** (`cera_core::booking_form`, MI): the heading and rows in the
  sidebar under each account's calendars (the heading's + is New Booking Page…, a row's click copies its link, its
  context menu has the three acts), the page's dialog as a sheet of the calendars' sheet kind (Title, Description;
  Proton Meet Link as a switch, else Location; Calendar, Length, Minimum Notice; Available Times as rows of a day and
  two times, Add Time; a switch per calendar to check), the booked mark on tiles and the pane's line "Booked through
  your booking page “Name”". The words, the checks and the choices are the core's, so the two windows cannot drift;
  GNOME's dialog reads the same helpers. The Mac's dialog has no Delete Booking Page… button inside it: the row's
  menu deletes, asking in the same words.
- **Import and export, a basic:** an `.ics` dropped, opened or chosen with Import… asks which calendar and shows
  how many events it holds before adding them; Export… writes one calendar, or the selected events, as `.ics`.
  Syncing with the system's calendars is later ("The desktop's integration"). **Export… built on GNOME
  (2026-12-28):** from a calendar row's menu, for one of the person's own or shared with them (Proton keeps a
  subscription's and a holiday calendar's), an "Export calendar" dialog that starts at once, as the web calendar's
  does, with a bar and its words ("Loading events", then "Decrypting events from your calendar: 3/40"); then the
  count ("40/40 events exported") and the web calendar's summary ("Calendar successfully exported. You can now save
  the ICS file.", or that some or none could be, with the first ten left out named), and Save ICS File… opens the
  file chooser on the web calendar's name for it ("Work-2026-12-28.ics"); "Calendar exported" when written. Cancel
  stops it, asking Proton nothing more. The selected events go out as a drag (an event's `.ics`). **Import… built on
  GNOME (2026-12-28):** from a calendar row's menu, for one the person may write to (one's own, or shared with them
  to edit), and from the main menu under Add Calendar; "Import events" says the web calendar's limits (10 MB, 15,000
  events), Choose File… opens the file chooser, and the file is read at once, saying how many events it holds
  ("“Work.ics” holds 12 events to import.") or why it cannot be imported in the web calendar's words ("Your file
  “Work.ics” has no events to be imported."); Import to: offers the calendars it can go to when there are several.
  Then, as the web calendar asks: a file of invitations, "Import as simple events?"; a file with parts that cannot be
  imported, "Continue with partial import?" (or "Import failed"), each part named behind an expander ("Event Lunch:
  Recurring rule not supported"); then "Encrypting and adding events to your calendar: 7/12" with a bar, and the
  summary ("Events successfully imported. The imported events will now appear in your calendar.", or what failed,
  each named). Cancel stops it, sending nothing more; what Proton took stays, as in the web calendar. An event keeps
  only what Proton keeps (no attendees or organizer, its reminders when the file publishes, the calendar's own for
  invitations), and a calendar hidden at Proton is shown there once anything was added. An `.ics` dropped on a
  calendar row the person may write to opens it for that calendar, the count first; dropped on the grid, for the
  first such calendar, Import to: offering the others (the drop point is ignored: events keep their times); another
  file is refused, "Only an .ics file can be imported: Proton's events carry no attachments". Cera's own drag out
  (an event's `.ics`) is not taken back. An `.ics` opened from Files or dropped on Cera's icon (the default app for
  it) opens Import… the same way as one dropped on the grid (built on GNOME, 2026-12-28; "The desktop's integration").
- **One account only:** a filter to show all accounts or one. On the Mac, also a Focus filter, **built (11C, seen on test
  VM 2, 2026-12-30):** Calendar's Show Accounts, in System Settings, Focus, Focus Filters, names the accounts a Focus
  shows; the core holds that choice for the run as an overlay on the calendars the person shows (the core's
  `focus-accounts` command), never writing it to Proton or to that choice, and the end of the Focus, or no accounts
  named, shows them all again; it asks Proton nothing (`a_focus_filter_asks_proton_nothing`). **Built on GNOME
  (2026-12-28):** with two accounts or more, the main menu's Show One Account lists them, and a right click on an
  account's heading in the sidebar offers Show Only This Account and Show All Calendars; either shows that account's
  calendars and hides the others' as Show Only This Calendar does (kept on this computer, or with Show and Hide
  Calendars on Every Device written to Proton), and Show All Calendars brings them back.

## The Contacts window

**What it takes from whom.** Contacts.app on the Mac, GNOME Contacts on GNOME; Cardhop's pasted-text entry and
actions on each detail; a short history from the mail and calendar Cera holds, never a relationship manager.

**Layout:** groups sidebar, list, card. **The list's edge is dragged as Mail's is** (the same handle, `divider.rs`): the
list is 320 wide until the person drags it, 260 to 480, and never so wide that the card keeps under 380; in a window too
small for both the list holds 260. **The groups hide and show with F9**, the toggle after the search button (the pair of the window's top-left corner) and Go To's
Hide Sidebar and Show Sidebar (only while there is a sidebar); **built** (the maintainer, 2027-01-01, D-0076; FE): with one
account, or with the accounts bound (one main, the others copies), the sidebar starts collapsed, on GNOME and the Mac,
and opens as ever; with several unbound accounts it starts open (`cera_core::contacts::sidebar::starts_open`; the Mac
has it as the All Contacts row's `open_at_first`). Only until the person shows or hides it: what they chose is kept
(`Layout::sidebar` is none until then) and a hidden sidebar stays hidden when the groups come again (a second account, a
first group) and across runs (on GNOME; the Mac's windows keep nothing of their layout between runs yet). Both are kept in `windows.json` with the window's size
(`cera_core::windows::Layout`), one for the window, not per place; a window made narrow, where the groups overlay and
the list and card are pages, keeps what the person chose for the wide one. Flatpak impact: none (the data folder).
- **Sidebar:** All Contacts (merged), then per account (headings with two or more accounts) its **Groups**, each with
  its colour. On a free plan the account's Groups heading shows dimmed with one line, "Contact groups need a paid
  Proton plan", and nothing more. A contact dropped on a group joins it. **Cards dragged between accounts (built
  2026-12-28):** each account's heading (shown with several accounts) takes cards, and so does each of its groups: onto
  another account's heading or group they are **copied** there (a copy, never a move: the original is untouched;
  Shift is refused with the reason on the drag's card), as the web app's import makes them, ten to a request, then
  joined to the group in one more; Undo deletes the copies. A `.vcf` dropped on a heading or a group imports there,
  asking the count first. Flatpak impact: none.
- **List:** avatar, name, the account label when merged; letter headings; sort by first name or surname, name
  order First Last or Last, First. Several selected: Add to Group…, Export…, Merge…, Delete…. **A row's right
  click** (built on GNOME, ordered for a menu, maintainer 2026-12-29): with one contact the person's order (Show Mail,
  New Message, Edit Contact, New Event With…, Copy Address); Add to Group…, Merge…; Share as QR Code… (one contact)
  and Export…, which send the card on; Delete… last in a group of its own.
- **Card:** picture, name (with its prefix and suffix, as the card has it), job title and organisation; actions New
  Message, New Event (with this person invited), Copy Address; then the fields (each row with Copy and its own action:
  New Message, Open Map, Open Website): Email, Phone, Address, Work, Birthday, Other; Notes; Groups; then
  Cera's sections:
  - **Encryption,** per address: Proton's keys ("Uses Proton's keys") or the pinned key's fingerprint, Encrypt and
    Sign by default, PGP/MIME or Inline for keys outside Proton, Import Key… (also by dropping an `.asc`), Remove.
    Proton's per-contact settings in the same words.
  - **Recent Mail** and **Upcoming Events,** from what the store already holds, at no cost to Proton; **Show All
    Mail** runs one server search on that click. One rule for the card and the Mac's person inspector, the core's
    (`cera_core::person_lists`): *Recent Mail* is the **three newest conversations** with any of the person's
    addresses (the card's, and every other address of a contact who holds one), each once at its newest message with
    them, mail from them or mail the person wrote to them on To or Cc, in every open account, newest first, never a
    draft or what is in Trash or Spam; a line is the subject, then who wrote it ("You" for the person) and when, in
    the list's own words of a day, unread in bold. *Upcoming Events* is the **next three events** they organise or
    are invited to, in a calendar the person shows, each once at its next occurrence not over, over the **coming 84
    days** (the weeks Go To's events read), soonest first, never one cancelled or one the person declined; a line is
    the title, then when and which calendar (with the account's label where several are open). A line opens its
    window at that item (Mail at the message, Calendar at the event with its card open), as a notification's click
    does. A list the store holds nothing for is there with a dimmed line saying so ("No recent mail on this
    computer", "No upcoming events"), so nobody wonders where it would be; both sit between Encryption and
    "Signed". The lists follow the stores: mail that comes, and an event that arrives, show within a moment with
    the card open (and the Mac's inspector, until the designer's pass removes it), read from the store and never fetched. On the Mac the same lines are the card's rows. Built 2027-01-01 on GNOME's card and the Mac's card;
    Show All Mail on the Mac since FM2, Cera Mail's search for the person's first address. Flatpak impact: none.
  - **The card uses its width** (the maintainer, 2027-01-01, D-0072; built on GNOME and the Mac, 2027-01-02, W22P5, laid
    out in `docs/design/contact-card.md`): where the card's own pane is 720 wide or more (sp on GNOME, points on the
    Mac: the pane's width, so the list's dragged edge and a shown sidebar count), two columns of equal width under the
    head, 24 apart, the whole at most 1040 and centred: the person's fields on the left (Email to Other, Groups, Notes,
    Encryption) and their history on the right (Recent Mail, Upcoming Events, Recent Events, Files From Them, Often
    Interacting With, Also at Their Organisation); "Signed" at the foot under both. Narrower, one column at most 520, the
    history under the fields. The head (picture, name, work line, the round actions) spans the card at either width.
    GNOME's is an `AdwBreakpointBin` round the card's pane; the Mac's reads the card's width. A card with no history (My
    Card, or before the lists are read) is one column at any width. **A contact's row in the list names its account with a short
    dim label at the end of the name's line, as Mail's rows do** (built on GNOME and the Mac, 2027-01-01, W21P4), at
    most 14 characters and cut at its end, the name keeping the width it needs, where accounts are several and not
    bound, never a third line.
  - **A person's history** (the maintainer, 2027-01-01, D-0041 and D-0062; built on GNOME and the Mac, 2027-01-02,
    W22P5): everything the card shows is derived from Proton's data alone, nothing kept on one machine, so every
    computer shows the same; Cera is not a relationship manager ("It must be derivable from the data we have"). No
    settings of its own; it asks Proton nothing (`tests/core/requests.rs`, "the contact card's lists and history", 0 and
    0). One rule in the core (`cera_core::person_lists::read_card`), its words the core's. After Recent Mail and
    Upcoming Events:
    - *Recent Events:* the **last three events** with the person that have ended, over the **past year** (365 days), in
      a calendar the person shows, newest first, never one cancelled or declined by either (the account, or the person
      as a guest); a series once, at its last occurrence ended; a line is the title, then when and which calendar,
      opening Calendar at the event with its card open; "No recent events on this computer" when there are none.
    - *Files From Them:* the **last three files** the person sent, attachments of Proton's listable kinds (a picture
      in the text, a signature's logo, is not one), newest first, never from a draft or what is in Trash or Spam; a line
      is the file's name, then the message's subject and when it came, opening Mail at the message; "No files from them
      on this computer" when there are none. A message whose attachments the store does not know yet adds none.
    - *Often Interacting With:* one line of up to **three people** who share two or more mail threads or events with
      the person in the past year, counting only threads and events of ten people or fewer (a thread's people are
      every address on its messages with the person, from, To and Cc; an event's its organiser and guests), a series
      once, a guest who declined left off it; the most shared first, then the most recently, then by name; a contact by
      name (all their addresses one person), opening their card, anyone else by address, opening Mail's search for it
      as Show Mail does; the names written "Anna Berg, Bob Smith and carl@example.org", each a link. Not shown when
      nobody qualifies.
    - *Also at Their Organisation:* one line, "3 other contacts at acme.example": the other contacts (under All
      Contacts) with an address at exactly the domain of the person's first address that is not free mail
      (`cera_core::senders::SHARED_PROVIDERS`, the list sender pictures use); a click puts "@acme.example" in the list's
      search over All Contacts, so the list shows them (and the person). Not shown for free mail or with nobody else.
    - **My Card:** a contact holding any address of an open account (as Proton compares addresses) is the person's
      own, found automatically with no marking, listed first under a "My Card" heading, before the letters and not
      again under its letter, following the search and the groups as any row; every address on it, and every address
      of the open accounts, is left out of Often Interacting With. My Card's own card shows no history (the history of
      you with yourself says nothing). On GNOME and the Mac alike (`contacts::Book::with_own`).
    The Mac's inspector (GNOME has no person pane) keeps Recent Mail and Upcoming Events only (`person_lists::read`).
    Left out: "last contacted" (contact happens where Cera cannot see), keep-in-touch reminders and any history or
    nudge kept on one computer, an unanswered mail's line, a time zone guessed from mail, a setting to exclude
    colleagues, and any hiding for a screen share (what the card shows is the person's own to show). Flatpak impact:
    none.
  - "Signed" at the foot for a verified card, a checkmark (`object-select-symbolic`) before it on GNOME, not the `emblem-ok-symbolic` GNOME 50's Adwaita lacks (D-0151); a failed signature is a line at the top in Proton's words, nothing
    hidden.
- **Edit** turns the card into a form in place: the name in its parts and the work fields always, Add Field for the
  rarer fields; Done saves against Proton's fresh copy
  (ARCHITECTURE.md, "Contacts").
- **New Contact** has a field that takes pasted text ("Anna Berg anna@example.com +45 1234 5678 Acme") and fills the
  fields, shown before saving; parsing is the core's.
- **Photos:** drop a picture on the avatar or choose one; cropped; kept in the card at Proton.
- **Pictures on the web (maintainer, 2026-12-29):** "if its web links then we download them to the database (that is
  local) as a part of the download. the images should be used on both contacts, and the mail overview." A card whose
  PHOTO is a web address (as Google and other clients write it) has its picture fetched once, by the contacts' fill
  after the cards, through Proton's image proxy whatever the person's proxy setting (the site never sees who looks,
  and nothing is asked of it from the person's computer), at the address as the card writes it (`http` as `http`, as
  the web app asks), and kept in the account's store when its bytes are a picture of at most 2 MB, whatever type the
  site named; the list, the card, the form, Mail's rows and the message head all read it from there and never fetch
  it, and a row already drawn shows it as it is kept. It is fetched again only when the card names another address;
  one the proxy could not get stays initials and is asked again after a week, or once at the next start when Cera's
  rules for taking one changed since. So Load
  Remote Content ("Ask before loading") does not gate a contact's own picture, as it does in Proton's web app
  (`useLoadContactImage`): Proton fetches it, not the person's computer, and only once. A card's picture is read in
  every form cards hold it: vCard 4's `data:` URI with or without `VALUE=uri`, its comma escaped or not (Proton's web
  app writes a photo uploaded there as `data:image/jpeg;base64\,…`; read so, it showed initials, the maintainer's
  report, 2026-12-29), vCard 3's and 2.1's inline base64 (`ENCODING=b;TYPE=JPEG`, which the SDK's reader drops), a web
  address, folded lines and a group's `item1.PHOTO`; the preferred one (`PREF`) first.
- **The account's picture (maintainer, 2026-12-29):** Proton accounts have no profile picture, so wherever Cera
  draws the account itself (Preferences, Accounts, and the top of each account's page) it shows the first of these:
  1. **A picture chosen in Cera**, with Choose Picture… on the account's page (Remove Picture beside it once one is
     chosen). Kept on this computer only, never sent to Proton (the button's tooltip says so). PNG, JPEG, WebP, a GIF's
     first frame and HEIC where the system reads it; never SVG. Cut square about its centre and scaled to 256 by 256;
     a picture over 40 MB, or one the system cannot read, is refused with "This Picture Could Not Be Used" and why.
  2. **The domain's picture:** Proton's verified logo for the domain of the account's first address (Proton's own for
     proton.me), else the website icon kept for it ("Sender pictures", 5; never for a shared provider's domain).
  3. **The person's own photo:** their own contact's, the contact at one of the account's sending addresses (the
     default first), as the store keeps it; else their own picture from Gravatar and Libravatar when that setting is
     on.
  4. **Initials.**

  One request at most, the logo's, kept for the process; a chosen picture asks nothing.
- **Duplicates,** within one account: Look for Duplicates… and Merge… for the contacts selected.
- **vCard import and export, a basic:** Import… (or a dropped `.vcf`; asks which account when several, and shows how
  many cards before adding), Export… for the selection or all, a card dragged out is a `.vcf`. The system's address
  books synced into Proton are set in Settings, Sync ("The desktop's integration", Contacts from the system); their
  contacts are listed here as any other.
- **On GNOME:** `AdwOverlaySplitView` around `AdwNavigationSplitView`, groups overlaying at most 860sp, one pane at
  most 560sp; with one account and no groups, no sidebar (GNOME Contacts' two panes). Duplicates also as a "Possible
  Duplicates" row atop All Contacts (GNOME Contacts' link suggestions). Share as QR Code in the card's menu.
- **On the Mac:** Contacts.app's three columns as macOS 27 draws them (docs/design/mac-revamp.md, "Cera Contacts");
  the system's picture picker; Share as a QR code, as GNOME's.
- **Built on the Mac (FM2, 2027-01-01), the revamp:** the window's title is the place shown (All Contacts, a group,
  Only in Work), its name and not drawn in the toolbar. The list column has its own top: the system's search field
  (Find Contacts, ⌘F, in View puts the focus there) and a round + menu with New Contact and New Group…. The card is
  Contacts.app's: the picture centred, the name and its work line, round buttons for its acts (New Message, New Event
  With…, Copy Address; each named by the core's title as its tooltip and for VoiceOver), then each section a rounded box
  under its heading, a field's kind small over its value, a line's buttons named by the core (`CardRow::helps`: "Copy
  Address" on an address). **Edit** sits at the card's top trailing corner; Edit, Edit Contact and New Contact turn the
  card into its form **in place**, Cancel and a prominent Done over it (Escape cancels, Return is Done): the photo, the
  name with its parts folded away, then one section for each of Email, Phone, Address, Work, Dates, Website, Other and
  Notes, each list with its own Add row. A group's name and colour stay a sheet. The list rows' and group rows'
  context menus are the core's (`contacts::window::row_menu`, `group_menu`, GNOME's window reads the same): the card's
  acts for one contact (those needing an address left out where it has none; Show Mail where the Mac serves it), Add
  to Group… and Merge… where they apply, Share as QR Code… and Export…, Delete… last, nothing dimmed and no key shown; a
  right click on a row not selected chooses it first. Every word of the window is the core's (`ContactsRequest::Words`,
  `contacts::window`). "No Contact Selected", the several selected ("3 Contacts Selected", the core's) and an empty list
  are the shared empty state; the duplicates banner and "Only in Work"'s notice are notice rows. The areas are the
  sidebar, the list and the card (Tab between them), and the window opens with the focus in the list. Cards dragged
  onto a group of their account join it, onto another account's heading or group they are copied there, the words
  while they hover and the outcome the core's (`drag::cards_onto`, `ContactsRequest::Onto`), Undo deleting the copies.
  Delete asks first, naming the contact; Undo is the Edit menu's, ⌘Z, and asks again where another device changed what
  it set. Saved, deleted and undone are said in a line at the window's foot for six seconds. An import's offer of the
  rest again, answered Not Now, ends the import the core kept for it.
- **Built on the Mac (10F2, 2026-12-30), the rest of the window:** the list's rows have an avatar (the contact's
  picture, else initials; pictures are asked for the first rows on screen, and Proton is asked nothing by drawing). A
  "Possible duplicates" row sits atop the list while the core finds some, opening the **Duplicates sheet** (one row a
  set with its own Merge, Merge All, Done); a merge asks the core's question over the sheet and takes the set off it.
  File holds New Contact, New Group…, New Contact from Clipboard, Import Contacts… (⌘O) and Export Contacts…; Card holds
  Edit Contact, Add to Group…, Merge Contacts…, Look for Duplicates…, New Message, Copy Address, Share as QR Code… and
  Delete Contacts…, each enabled by what is selected. Import and export are the core's words and questions (`contacts::words`),
  files read by the app and sent to the core, which makes the contacts ten at a time with Stop; the card has the
  **Encryption** section (per address: the lock and what it means, the key with Remove Key, Encrypt and Sign emails,
  the PGP scheme picker where it applies, Import Key…), all decided in the core. A new contact's form has the paste box
  (Cardhop's pasted text) and Add to Contacts… from a message comes as a route. **Go To** over the Contacts window lists
  the commands that apply to what is selected, naming the card ("Share “Name” as QR Code…", "Export 2 Contacts…"),
  and a row does what its words say. This meets the test of "What Go To is for, and its rules": from what is on the
  screen, the person can tell exactly what Enter will do, without remembering anything done earlier in the list; there is
  no checkbox, no Apply button, no modifier on Enter and no hidden key. New Event With… on the card, the Contact menu
  and Go To opens Cera Calendar's new event's card in the contact's account, and New Message Cera Mail's composer (10G);
  Show Mail Cera Mail's search for the contact's first address, the route the core puts on the card (FM2).
  Settings has a Sync page with Main Contacts Account (two accounts or more). Flatpak impact: none.
- **Built on GNOME (2026-12-27), seeing the contacts:** the window opens by Ctrl+Alt+3, "Contacts" in the main menu's
  first section of Mail and Calendar (and "Mail", "Calendar" in its own) and Go To's "Go to Contacts"; one window,
  raised when asked for again. Every open account's contacts merged, each row an avatar (the contact's own picture
  from its card, or the one it names on the web as the fill kept it, else initials; drawing the list never asks Proton, and every card is kept on this computer once the
  background fill after start-up has fetched it, so the pictures appear as it goes and a card opens at once,
  docs/design/caching.md), the name, the first address under it and the account's label, short and dim at the end of the
  name's line, with two accounts or more; letter headings (Danish letters after Z, a name with no letter under "#"); the search field above the list
  (Ctrl+F) finds every word typed in a name or an address, Danish letters typed plainly. The main menu chooses Sort by
  First Name or Surname and Write Names as First Last or Last, First (kept for the window's life). It sits at the end
  of the Groups sidebar's header, as in Mail and Calendar, which shows no title (maintainer, 2026-12-28); the list pane's
  header keeps Add as its first thing, after the search button and the sidebar's toggle when the groups are hidden. The list pane's header reads "Contacts (N)", or "Contacts (shown of total)"
  while a search or group narrows the list (maintainer, 2026-12-28). **With no sidebar** (one account and no groups) the
  list pane's header also holds the main menu at its end, as it does whenever the groups are hidden or overlay. The sidebar (F9) shows with two accounts or more, or when any
  has a group: All Contacts, then each account's groups with their
  colour and members, a group listing its contacts; an account on a free plan has the dimmed line "Contact groups
  need a paid Proton plan". The card, read-only: the picture, the name and under it the job title and organisation
  ("Associate Professor, University of Southern Denmark"), New Message, Show Mail and Copy Address (each also in the
  card's menu and the row's context menu), then Email (each with Copy and New Message), Phone, Address, Work (Job
  Title, Role, Organisation, Department), Birthday, Other (Nickname, Website with Open Website, Anniversary, Gender,
  Language, Time Zone, Logo, Member), the groups the addresses are in and Notes; a section with nothing in it is not
  shown. Narrow, the groups overlay at most
  860sp and the list and the card become pages at most 560sp. **Following Proton:** the window lists the store
  again whenever an account's contacts change (a poll that brings a contact, Cera's own change), a moment after the
  last ring, and reads the card shown again; looking asks Proton nothing. Go To in this window: every contact as a
  row with their address and "›" (Enter opens Show Contact first, then New Message, Show Mail and Copy Address, naming
  the address when there are several), the window's commands from `cera_core::contacts_commands` and the settings.
  From Mail's Go To a person's list gains **Show Contact**, which opens the Contacts window at the card.
- **A card that says what it lacks, built on GNOME (2026-12-27):** a card that could not be fetched (Proton out of reach, the
  request guard's stop, a refusal), that does not decrypt, or whose signature does not verify shows what there is with
  one line at the top in words ("This contact's details could not be fetched: Proton could not be reached." with **Try
  Again** when asking again may help; "Some of this contact's details could not be decrypted, so they are not shown."; "This
  contact's signature could not be verified. Its details may have been changed outside Proton."). Edit is off for such a
  card (the button, Ctrl+L, the menus and Go To), since Save writes the whole card back; Edit Contact asked for from
  another window says "This contact cannot be edited: its card is not whole". **Cards are fetched on a settled
  selection:** a card the store lacks is fetched once the selection has rested for 250 ms, so arrowing down the list asks
  Proton nothing for the contacts passed (the name and addresses show meanwhile); Show Contact, Edit Contact from
  another window and Try Again fetch at once. **Go To's New Message, Show Mail and Copy Address on a contact** act on
  the contact's addresses as the list holds them, with nothing selected, read or fetched, and the card shown stays.
- **Built on GNOME (2026-12-27), editing the contacts:** **Edit** (the card's header button, Ctrl+L, the card's and
  the row's menus, and Edit Contact in a contact's "›" list in the Contacts window and a person's in Mail's Go To) turns
  the card into a form in place: the name in its parts (below), the work fields, Email and Phone as rows each with
  Remove and an Add row, the postal addresses as five parts each, Birthday written 1815-12-10 (or 12-10 without the
  year; words are kept as words, a date that is no day is refused, the core's `Birthday::parse`), the rarer fields
  Add Field brought, and Notes. The list is out of reach while it
  is open, as in GNOME Contacts; **Save** (Ctrl+S or Ctrl+Return) is for fields that are right and changed, Cancel
  (Escape) leaves, and what is wrong is said above the form as it is typed in the core's words
  (`ContactFields::problem`). Save writes through `update_contact` against Proton's fresh copy, keeping what the form
  does not show (the picture, an address's keys and preferences, a type). **New Contact** (the list's "+", Ctrl+N, Go
  To) is the same form in an account chosen, asked when there are two, the first choice the account of the group
  shown, else of the card shown; **Add to Contacts…** in a person's list in Mail's Go To (for a person who is not a
  contact; Show Contact and Edit Contact are for one who is) opens it filled with their name and address (Mail's Go To lists the senders of the mail on this computer who are no contact as people too, built 2026-12-28, read from the store as Go To opens; the form's filling is built and Edit Contact from Mail was tried on the VM). **Delete…**
  (Delete in the list, the card's and the row's menus) asks first and deletes every contact selected (Ctrl and Shift
  clicks select several; the card says how many) in one request per account; a deleted contact is not taken back. **The
  card's Groups** section lists the groups the contact's addresses are in, each with Remove from Group, and Add to
  Group; on a free plan both are dimmed with "Contact groups need a paid Proton plan" beside them (not tried live: the
  lab accounts are free). An edit, a new contact and a group change are each taken back by Ctrl+Z or the toast's Undo
  (an edit by writing the card as it was, so a change made elsewhere meanwhile stays; a new contact by deleting it),
  and each shows in the list at once, since the core keeps the store current. Left for the next parts: the name's parts and each address's and number's type, Add
  Field…, Recent Mail and Upcoming Events, and groups as Go To rows. Photos, import and export, drags and New Contact
  from pasted text are built (the next point); groups, merging and the Encryption section after it.
- **The name in parts and every field Proton keeps (GNOME, maintainer 2026-12-29).** The people Cera is made for use
  prefixes and degrees, and every work field, all the time. **The form, in order:** **Name**: Prefix, First Name,
  Middle Name, Last Name, Suffix and Display Name, always shown, written to the card's N and FN, with the line "The
  display name is made from the parts until you type one of your own". The display name follows the parts while it
  reads as they make it ("Prof. Jane Doe, PhD": the prefix, the names, then the suffix after a comma; Proton's web app
  makes a new contact's name of the first and last names alone, as its form has no other parts), and once the person
  types one of their own it is kept (`NameParts::follow`). A card with only its display name shows it split into the
  parts by `cera_core::initials`' titles and degrees ("Prof. Dr.", "PhD, MD"; "Doe, Jane" the last name first,
  `NameParts::split`), and a save that leaves the parts as shown writes no N the card did not have. **Work**: Job
  Title, Role, Organisation and Department, always shown (the first of each; a second organisation has its own
  Organisation and Department rows with Remove Organisation, and Add Organisation is under them; a second job title
  or role another client wrote is kept as it is and shown on the card). The department is ORG's units, as Proton's web
  app keeps them and shows them after the name; several units are joined with "; ", and a semicolon typed parts them
  again. Then Email, Phone, Address and Birthday as before; **Other**, shown when it has a row: Nickname, Website,
  Anniversary (written as the birthday is), Gender (its words; the sex the card gave before them is kept), Language
  and Time Zone, each with Remove; Notes; and **Add Field** at the form's end, a menu of those six (Anniversary and
  Gender only while the form has none). A field with a value is always shown. **Logo and Member** are shown on the
  card and kept by a save, never edited (a logo on the web shows its address and is never loaded, as a picture on the
  web is not). Words follow GNOME Contacts and Proton's web app ("Job Title" for the web's "Title", "Website" for
  "URL"). **The name shown** is the display name as the card has it, prefix and suffix and all, in the Contacts list,
  the card and Go To's people; Mail's senders and Calendar's attendees show the name the message or invitation gives
  (the card's there is to decide, ROADMAP.md). Initials come from `cera_core::initials`, which leaves out every title
  before the name and the degrees after it, and the list sorts and turns the name by its parts ("Doe, Prof. Jane, PhD"
  in Last, First order, sorted under D). **Proton's cards:** the
  parts, the work fields and the rest go in the encrypted card, as the web app writes them (only FN, UID, the
  addresses and their keys are signed in the clear, `SIGNED_FIELDS`); each value left as it was keeps its property as
  written, with its type and group. **Flatpak impact:** none.
- **Photos, files and pasted text (GNOME, 2026-12-28).** **A photo** is set in the form: its top has the avatar as it
  will be, **Choose Photo…** and **Remove Photo**. Choose Photo… is the file chooser (the portal's in a Flatpak) for any
  picture GdkPixbuf reads, at most 40 MB (more is said, not read), then a crop: the picture with a square to move (drag,
  or the arrow keys) and zoom (the slider, the scroll wheel, plus and minus) and the avatar's circle drawn inside it;
  **Use Photo** cuts the square and shrinks it as Proton's web app does (`CONTACT_IMG_SIZE`): a JPEG of at most 180
  pixels a side, quality 95, never enlarged, at most 150 KB, kept in the card as a `data:` URI (`cera_core::contacts::
  photo` holds the numbers and the crop's geometry). A contact's picture on the web, another client's, is kept as it
  is (and shown as the fill kept it, "Pictures on the web" above) until a photo replaces it or Remove Photo takes it
  away. A picture file dropped on a card that is shown is cropped
  and saved as a change Undo takes back ("Photo changed"); dropped while the form is open, it is the form's photo.
  **Import Contacts…** (Ctrl+O, the main menu, Go To; or `.vcf` files dropped on the list) reads the files (each at most
  10 MB, vCard 3.0 or 4.0, version 3 upgraded; a card with no name takes one from its name parts, its address or its
  organisation; a card nothing names, or of another version, is skipped and named), then asks, naming the first three:
  "Import 23 Contacts?", in which account (asked with two or more, the group shown's or the card shown's first), and
  which cards cannot be imported and why. **Import** makes them ten to a request, two seconds between two requests
  (the web app's batch of ten; at most five contacts a second, and a time said before it begins when it is long), with
  a progress and a Stop that ends it after the request under way; each contact is kept in the store from Proton's own
  answer, so the import asks Proton for the creating and nothing else. Each gets a UID of its own, so importing a file
  twice makes the contacts twice (finding them is Merge's). A card Proton refuses is named afterwards and the rest go on;
  offline or Proton out of reach stops it, saying how many were made, with Try Again for the rest. The toast's Undo and
  Ctrl+Z delete the contacts made, found by Proton's IDs, in one request. **Export…** (the main menu, the card's
  menu, the row's menu, Go To's "Export “Anna Berg”…", "Export 4 Contacts…" and "Export All Contacts…") writes the
  contacts selected, or every contact when none is, as one `.vcf` through the file chooser: vCard 4.0, each contact's
  cards joined, its picture and groups kept, Proton's own `X-PM-` settings and `PRODID` left out, named as the web app
  names a file ("Anna Berg-2026-12-28.vcf", "Contacts-2026-12-28.vcf"). Cards this computer lacks are fetched first, a few
  at a time (Proton's pages of fifty when many); a contact whose card does not decrypt or verify is left out and named.
  **A drag out** of the list carries the contacts selected (this one when it is not among them) as a `.vcf` file and as
  plain text, "Anna Berg <anna@example.com>" a line each; the file is written only when the receiving app asks, from the
  cards on this computer, so a drag asks Proton nothing (a contact whose card is not on this computer is not in the
  file). **Share as QR Code…** (the card's menu, the row's menu, Go To) shows the card as a code for a phone's camera,
  black on white in any theme: its vCard 3.0 without the picture, and when that is more than a code holds, without
  the notes, then without the addresses and the birthday, then with one address and one number; the dialog says what
  is not in the code. **New Contact** begins with **Paste Details**: a field that takes pasted text and fills the
  fields below it as it is typed, shown before anything is saved (`cera_core::contacts::parse_pasted`: the words before
  the first address, number or label are the name, "Berg, Anna" turned round, "Anna Berg <anna@example.com>" ending
  at the angle; addresses; numbers of six to fifteen digits, a postal code or a date is not one; a birthday after
  "born", "bday" or "birthday"; a line of a postal code and a town with the line before it the street and the line
  after it the country; a signature's line between the name and the organisation the job title; a line that is a web
  address the website; the first line of words that is nothing else the organisation; the rest notes; titles and
  degrees around the name stay in it, "Prof. Jane Doe, PhD", and fill the name's parts). Text dropped
  on the list and **New Contact from Clipboard** (the main menu, Go To) open the form with the field filled. **Flatpak
  impact:** the file chooser, the save dialog and dropped files go through the portals (`gtk::FileDialog`, the file
  transfer portal), with no `--filesystem`; a drag out is written in the app's own runtime folder, as an event's.
- **Groups, merging and encryption (GNOME, 2026-12-28).** **Groups:** the sidebar ends each paid account's groups
  with a **New Group…** row, also in the main menu, the sidebar's right click and Go To (Ctrl+Shift+N, the key of
  Mail's New Folder): a dialog asks the Group Name and a colour of the web app's palette, and with two paid accounts
  the account (the group's or the card's first); a name that is empty or another group's in the account is said
  under it and Save waits. A group's right click has **Rename…** (the same dialog) and, in a group of its own below
  it, **Delete Group…**, which asks
  first ("Its contacts stay, in no group") and is not taken back. **Add to Group…** (the row's menu with one or
  several selected, the page of several, Go To) lists the account's groups with their counts, and Enter or a click
  on one puts every address of the contacts selected in it; contacts of two accounts are refused in words, and a
  contact dragged from the list onto a group in its own account joins it. Both make one request, naming only the
  addresses not in the group yet; Ctrl+Z or the toast's Undo takes them out again, the same way. A free plan's
  groups heading keeps its line, and none of these is offered there; on a paid plan they are tested against the fake
  Proton and not tried live (the lab accounts are free). **Merging:** **Merge…** (Ctrl+Shift+L, the row's menu, the
  page of several, Go To's "Merge 3 Contacts…") for two or more contacts of one account asks first, naming the one
  kept ("“Anna Berg” keeps its name and gets every address, number, note and group of the others, which are then
  deleted. This cannot be undone."). **Look for Duplicates…** (the main menu, Go To) lists each account's sets: a
  row naming the one kept and "With" the others, a **Merge** button on each and **Merge All**; with none, "No
  Duplicates". A banner atop All Contacts, with nothing searched and no form open, says "Possible duplicates: …" with
  **Review…**, which opens that list (GNOME Contacts' link suggestions); it is counted from the list the window holds,
  asking Proton nothing. Duplicates are found and merged by Proton's web app's rules (`cera_core::contacts::
  duplicates`, `OpenAccount::merge_contacts`): the same name, or an address in common (any case), joined across a
  set; the first in the list is kept whole, the others add the properties and values it lacks; the merged card is
  made with the first's UID, so it replaces it, and the others are deleted. A merge shows the kept contact after,
  and says which sets Proton refused. Within one account only, never across. **Encryption:** after Notes, each
  address of a card the store holds whole is a row that opens, titled with the address and saying how its mail is
  sent ("Uses Proton's keys"; "Uses Proton's keys, verified with a key you trust"; "Encrypted with a key you trust";
  "Has a key you trust, but messages are not encrypted to it"; "Has a key you trust, but it cannot encrypt: …"; "No
  key: messages to this address are not end-to-end encrypted"), a closed or open lock before it; a row opened stays
  open while the card is drawn again after a change. Opened: each pinned key's fingerprint in groups of four
  (selectable; "Revoked", "Expired" or "Cannot encrypt" beside a key that cannot encrypt now) with Remove Key; for an address outside Proton, **Encrypt emails**
  (with a key), **Sign emails** (on and dimmed, "Emails are automatically signed", while encrypting) and **PGP
  scheme**, PGP/MIME or PGP/Inline, Proton's words and Proton's card fields (`KEY`, `X-PM-ENCRYPT`, `X-PM-SIGN`,
  `X-PM-SCHEME`, `X-PM-MIMETYPE` in the address's group, as the web app's address settings write them); and **Import
  Key…** (the file chooser for `.asc`, `.gpg`, `.pgp` and `.key`), or a key file dropped on the row. A pinned key
  turns Encrypt and Sign on. Each change is written against Proton's fresh copy of the card and signed again, its
  toast saying what it did; a key that is not one is "Invalid public key file". The SDK reads these fields when
  sending, so a pinned key encrypts mail to that address. **"Signed"** shows at the card's foot when its signed card
  verified with the person's key. **Flatpak impact:** Import Key… is the file chooser's portal and a dropped key the
  file transfer portal; nothing else.
- **Accounts and the card (GNOME, 2026-12-27).** Two accounts number their contacts alike, so a card is kept with the
  account and the contact it was read for, never the number alone: moving from one account's contact to another's
  clears the card at once, and Edit, Add to Group and Go To's Edit Contact act only on the card read for the contact
  selected. A form holds its account by key, not by place in the list: when that account is signed out while the form
  is open, the line above the form says so, Save is off, what was typed stays, and Save is never made into another
  account (a new contact's choice can be moved to an account still open). When the last account is signed out the
  window clears: the list, the card, the selection, Ctrl+Z's changes and the watchers go, and "No Accounts" shows once.
- **Offline, and Undo (GNOME, 2026-12-27).** The list and every card the store holds show as they are; offline there
  is one banner under the list's search field, "Offline: showing what this computer has. Contacts can be edited once
  Cera is back online.", which goes by itself when the account is back (the window looks every few seconds and asks
  Proton nothing). A card the store lacks says its details could not be fetched and, once the account is back, is
  asked for once by itself if it is still shown. Offline, Save, New Contact and a group change say so at once ("The
  contact could not be saved: Cera is offline.", in the line above the form and a toast), never after the SDK's ten
  seconds and never in its words; what was typed stays and the toast has **Try Again** wherever trying again can help
  (offline, Proton busy, Cera's stop), not for a refusal. A deletion is made offline: the contacts leave the list at
  once and the toast says "“Anna Berg” deleted here; Proton will have it when Cera is back online", the SDK's queue
  sending it when it can; online but unanswered after a minute it says "deleted here; Proton will have it as soon as
  it can be reached", never "Proton did not delete" (which is for Proton's refusal, the contacts then coming back). **Undo
  is good for ten minutes** (the toast's Undo and Ctrl+Z; after, Ctrl+Z is dimmed, or says "Nothing to undo: a change
  can be taken back for ten minutes"), and for as long as its account is open (signing it out takes its changes). Before
  an undo writes, the contact is compared with the store (no request): a contact deleted elsewhere says "That contact
  was deleted on another device, so there is nothing to undo"; one whose changed fields were set again elsewhere since
  asks "Changed on another device since. Undo anyway?" with Cancel and Undo Anyway (a field the change did not set
  being another device's, Undo keeps it, as always). An undo that cannot be sent keeps the change and offers Try Again.
  The request guard's stop is told in the window in front, Contacts included.
- **A change in the store changes only what changed (GNOME, 2026-12-27).** When the store rings (a poll that brings a
  contact, Cera's own change) the list keeps every row that is drawn the same: no picture goes back to initials and
  forward, the scroll stays, and the keyboard focus and the selection stay on the contact, wherever it moves in the
  list. Only a contact added, removed or changed is touched. The sidebar is built again only when an account or a group
  changes (a group's count of members changes where it stands), so hover and focus in it stay. The card shown is read
  from the store again and drawn again only where it differs, field by field: it stays scrolled, a button keeps the
  focus, an open Add to Group popover stays open and a selection in the notes stays, and nothing is asked of Proton
  (a card whose first fetch failed is not fetched again by a ring; it is fetched when the person opens the contact). A
  card the store holds opens in one paint, the name and addresses drawn first only if the store takes more than a
  blink or has no card to give; after Save the card shows the values saved as the form closes.
- **Changes made elsewhere (GNOME, 2026-12-27).** The window shows what another device or the web did, within a poll and
  without asking Proton. A **contact deleted** while its card is shown: the card page says "“Anna Berg” Was Deleted" and
  that it was deleted on another device or on the web, with **Back to Contacts**, and stays until the person selects
  something else or goes back (a list drawn again does not take it away); what Ctrl+Z would take back of it is gone. A
  **form open for it** says so above the fields (“Anna Berg” was deleted on another device; what you typed is kept) and
  offers **Save as New Contact** (what was typed is made as a new contact in the same account) or **Discard**; Save is off,
  and nothing is ever written into a contact that is gone. A **contact changed** while its form is open: the line above
  the fields says it changed on another device, what the person changes is kept and what they leave alone is taken from
  the new version when they save, and the toast after Save says the changes made on another device were kept; the card
  then drawn is the merged result. **Proton's refresh** numbers every contact anew: the window keeps the contact shown, its
  open form and the changes Ctrl+Z would take back of it by Proton's ID, so nothing is lost or written into another. A
  **group** made, renamed, recoloured or deleted elsewhere changes the sidebar within a poll; with its list open the list
  goes back to All Contacts and a toast says “Work” was deleted on another device; a group with no contacts says "No
  Contacts in This Group". Go To's row for a contact deleted since it opened says "That contact was deleted".

## Moving between the windows

1. **One person popover everywhere.** A click on a sender, recipient token, invitee, attendee or search row opens it:
   avatar, name, the address clicked with its lock and the Proton badge, the account it is filed under; **New
   Message**, **New Event With…**, **Show in Contacts** or **Add to Contacts…**, **Search Mail From…**, Copy Address,
   Block Sender…; and **Recent Mail** (three newest) and **Upcoming** (next three events with them), each line
   opening its window there. The Mac's inspector is the same at full height. The actions are the core's `person_actions`
   (`cera_core::one_list`), so Go To's person list and the popover agree in rows and order (Go To rule 3): the titles
   are Show Mail (not "Search Mail From…"), New Message, Show Contact and Edit Contact (or Add to Contacts… and
   Add to Existing Contact…), New Event With…, Events (Upcoming, as a list: it opens Go To at the events with them), Copy Address; the design's
   other rows are added to that list first, then here.
   **Built on GNOME (2026-12-27):** the sender's name and address in a message's head are one flat button, and each
   recipient of To, Cc and Bcc is one (the first three, then "and N more"), so the click on a name never folds the
   message. The popover has the name (the card's, with the name given under it when it differs: "A person's name"), the address, the account the message came to, and the core's rows; Enter or
   Space on the focused name opens it, Down and Up move, **Enter acts** (no modifier), Escape closes it with the
   focus back on the name. Whether the person is a contact is read from the open accounts' stores as it opens (with
   the card, so the card and the rows agree), and the recipients from the stored message: opening it asks Proton for
   nothing. Its picture too is read only from what is kept, by the rule that a window asks nothing: the contact's
   photo from the store, else what the list or the message head drew for the address, else initials, as Go To's
   person card reads it. Add to Contacts… opens the New Contact
   form with the name and address filled, in the account the message came to.
   **In the Calendar window (GNOME, 2026-12-28)** each attendee listed in an event's popover ("Anna: going",
   the answer also its accessible description; past six they are counted) and the organiser ("Organised by", in the
   popover) is a flat name opening the same popover with the same rows. Whether
   the person is a contact is read from the open accounts' stores as it opens, asking Proton nothing; a row that
   opens another window acts from the event's account and closes the event's popover too.
   **The person card (maintainer, 2026-12-29; built on GNOME the same day):** the popover's top is a card, the same
   on a message's head (sender and recipients), an attendee, the organiser, a composer's token,
   and Go To's person level (in place of its two lines of name and address; there Go To's dialog grows to hold the
   card and every one of the person's actions, its 440 points the least it takes, and keeps that height while typing
   filters them, so no action waits below the fold: a 48-point picture would have saved too little, 2026-12-29): a large picture (64 points; the list's
   picture by the list's rules, "Sender pictures", from the message the name sits on or else the newest from the
   address, so the same cache and no new question; in Go To's person level it asks nothing at all: the contact's own
   photo, else the picture the lists kept for the address, else initials),
   the name in full (the card's, "A person's name"; wrapped, never cut), the job title and the organisation (with its
   department) under it when a card has them, then the address with a lock and a quiet "Proton" badge where mail to it
   is end to end encrypted (a Proton address, by the contact's address record or by a message from it that passed its
   check and that Proton marks as between its users, or a key the person pinned on the card and encrypts to; nothing
   is said otherwise), the account it
   is filed under when several are open, and "Named “Anna B.” here" when the name given differs; then the rows. All of
   it is read from the open accounts' stores as the card opens, the account the person was met in first: a card asks
   Proton nothing (`cera_core::person_card`, `tests/core/guard.rs`). A token's click (one with no drag), or Enter or
   Space with the token focused, opens it, Add to Contacts… among its rows for an address that is no contact; the
   token's menu (a right click, Menu, Shift+F10) stays as it is, and a group's token opens none.
   **Add to Contacts… from a message fills from the signature:** on the sender of a message (its head's name, or Go
   To's sender row for the message in view), the New Contact form opens with the name and address and with what the
   sender's signature in that message says (job title, organisation, numbers, website, postal address), read by
   Paste Details (`cera_core::contacts::parse_pasted`) on the signature block alone: a mail program's marked block
   (Proton's, Gmail's, Thunderbird's, Outlook's), else the lines after a `-- ` line, else after the last closing ("Best
   regards,", "Med venlig hilsen"), else a short last paragraph that opens with the sender's name; never quoted text
   (a blockquote, a quote block, `>` lines, everything from "On … wrote:" or "Original Message" on), never Proton's
   "Sent with" line, and the signature's other addresses are left out. A line above the fields says "Filled in from the
   signature in Anna Berg’s message. Check each field before saving.": nothing is saved until the person saves. All on
   this computer, from a body the store holds already (none is fetched for it), and never from a message that failed
   its domain's check, Spam or phishing (the pictures' `authenticated`). With nothing to take, the form has the name
   and address alone, as before.
   Left: the key the mail was signed with offered for pinning (the core pins a key, `change_encryption`; reading the
   sender's key from the message is not built), Block Sender…, Recent Mail and Upcoming, and search rows. Flatpak
   impact: none (the stores and the pictures' cache only).
2. **An invitation in Mail is a calendar card.** Title, time in the person's zone (and the organiser's where it
   differs), place, Join, organiser and "4 attendees", the calendar it lands in (a choice of writable calendars), a
   strip of the person's own day around it from the core's layout with clashes outlined and said in words ("Overlaps
   Design review"), Accept, Maybe, Decline, Show in Calendar. An update or cancellation says what changed and offers
   Update Calendar or Remove from Calendar; an outside attendee's answer is applied as the mail opens and says
   "Anna accepted". Built on GNOME (2026-12-27): above the body, the title, the time in the person's zone (and how it repeats),
   the place, "Organised by" and how many attendees, the calendar it is in, the person's answer in words with Accept,
   Maybe and Decline as one toggle group, and Show in Calendar (the Calendar window at the event, its popover open),
   the answer in words on a line of its own and the buttons wrapping under it where there is no room in a row, so
   none is ever cut to "A…" (2026-12-30);
   a cancelled, outdated or reminder message says so instead of the answers. Where the event has a meeting link, a
   line names its service with **Join** ("Proton Meet", Join Proton Meet), never the link, prominent from ten minutes
   before as the event's card has it, and a place that is only the link is not shown (built on GNOME, 2026-12-30). An outside attendee's answer to an event
   the person organises is put in the event as the message opens, and a line says it ("Anna accepted “Lunch”"). Under a
   timed event's time, its time in its own zone where that is not the person's ("15:00 to 16:00 in New York"), and a
   strip of the person's own day from two hours before to two after, within the day: their events in their
   calendars' colours, the invitation outlined over them, those overlapping it outlined in red and named under it
   ("Overlaps “Design review”", else "Nothing else in your calendar then"), read from the store only, so a day the
   store has not filled shows no strip (built 2026-12-28, seen on the GNOME VM with an invitation and a cancellation
   between the lab accounts). A cancellation still in the calendar offers Remove from
   Calendar, which takes it out (with a series' changed occurrences) and mails no one, as the web mail app does; the
   button gives way to "Removed from your calendar" and Show in Calendar goes, as there is no event left to show. An
   answer from the card waits its turn behind the calendar's other changes, as one from the Calendar window does
   (2026-12-29). An answer Proton refuses once its wait is over puts the card back as it was and says so in a toast
   with **Try Again**, as the Calendar window's answers do ("“Lunch” is as it was: Proton did not take it (…)"),
   which chooses the answer once more on the card, with the same wait and Undo (built 2026-12-31). **What an update changed and Reply with a Note are on GNOME's card too** (built 2027-01-01): the changed line under the
   answers (`invitation_card::changed_line`, from the store's copy the person last had; nothing asked), and "Reply with
   a Note" opening its field with the count "12/128" and Send, the answers choosing the answer for Send while it is
   open, the answer and note sent together after the account's Undo Send delay as one write (`answer_invitation_noted`;
   none for an answer with no note, which is the write it was), and the note Proton holds shown as "Note: …". **On the Mac** (10G3)
   the same card sits above the body in Cera Mail's conversation, every word the core's (`cera_core::invitation_card`,
   which GNOME's card reads too): the title, the time in the person's zone with how it repeats, the organiser's time
   where it differs, the strip of the day drawn as a bar of the hours with the events in their calendars' colours, those
   overlapping outlined in red and named under it, the meeting by its service with Join (prominent from ten minutes
   before), the place, "Organised by Jane Doe · 3 attendees", "In Work" with the calendar's dot, why there are no answers,
   or the person's answer in words over **Accept, Maybe and Decline as one segmented control**. Choosing another shows
   it at once and holds it for the account's Undo Send delay, the card saying in its own line "Accepted “Lunch”. Jane Doe
   is told in 10 s" with **Undo** beside it (a line in the card, where GNOME has a toast: the Mac's Mail has no toast); an
   answer Proton refuses puts the card back as it was and says so on a line with **Try Again**. A cancellation still in
   the calendar offers **Remove from Calendar**, which gives way to "Removed from your calendar", and Show in Calendar
   opens Cera Calendar at the event. Left: the calendar chosen, and Update Calendar, which waits for
   a port of the web app's write of an update into the person's copy (the SDK's invitations answer only; Proton
   applies an update by itself where Add Invitations Automatically is on).
3. **An event leads back to its mail.** Show Invitation in Mail on an event that came by invitation (built on GNOME,
   2026-12-27: the newest of Proton's invitation and update mails from the organiser for the event, opened in Mail); Show Message on
   an event made from a message; Email Attendees… opens a composer to every invitee, subject the event's title.
   **Built on GNOME (2026-12-28):** Show Message and Email Attendees… are lines in the event's popover and rows in
   its Go To list, and Email Attendees… is in the card's menu. Show Message is offered where the
   notes name a message (the line below) and finds it in the store by its Message-ID, the newest held, in the
   event's own account; Email Attendees… where the event has someone besides the person, and writes to the organiser
   and every attendee, never the person's own addresses, from the event's account, in a new draft with the title as
   its subject. Both read the store only: neither asks Proton for anything until the draft is saved or sent.
4a. **An address joins a contact already in Contacts** (maintainer's report, 2026-12-29: a second or a new work
   address of someone saved): **Add to Existing Contact…** ("›") beside Add to Contacts…, in the person popover and in
   Go To's person list, from every window. It opens, in the same place, a list of the open accounts' contacts (with Save
   Contacts In chosen, that account's alone while it has any) on Go
   To's engine (the same list as Move to… and Label As…, with the person's name and the address being added at its
   top): each row the contact's name, with its addresses on the second line (and the account when several are open),
   so two Annas are told apart; typing filters. Enter on the lit row opens that contact's card in the Contacts window
   as its form with the address added as one more email, and the keyboard on that row; the person saves it as any
   edit (Save, or Cancel), so it is one change of a contact as the web app's edit is, and nothing happens before. A
   card that has the address already is not changed: a note says so. A card that is not whole cannot be edited, as
   with Edit Contact. The list is read from the store (no request); the card is the store's, fetched only where it
   lacks it, as Edit Contact does. No checkbox, no Apply, no modifier on Enter (Go To's rule 6).
4. **A sender becomes a contact in one step:** Add to Contacts… opens a new card filled with name and address in the
   account the message came to, offering the key the mail was signed with for pinning. Built on GNOME (2026-12-27) in a
   person's list in Mail's Go To, for a person who is not a contact, in the account chosen in the form (the first
   account unless a group or a card of another is shown); the account the message came to and the key wait for the
   person popover.
5. **A contact shows its context:** Recent Mail and Upcoming Events on the card; New Message and New Event.
   **New Event With… (built on GNOME, 2026-12-28)** is the card's New Event With… button, a row in the card's menu and
   the list's right click, a row in the contact's Go To list, and a row of the core's `person_actions`, so of every
   person popover and person list in Go To. It opens the new event's card, unsaved, at the next whole hour, with the
   person invited (a contact's first address) in the default calendar of the account the person was found in (the
   message's or the contact's), else where a new event goes; its Proton Meet line makes it a meeting.
6. **Calendar into a message:** Insert ▸ Free Times… in the composer opens a small week; the person marks free slots
   and the text is inserted ("Tuesday 14:00 to 15:00 (Copenhagen)"). No server needed. Insert ▸ Booking Link where
   the account has a booking page. On the Mac the week is a sheet over the composer (built 2027-01-01, seen on the test
   VM): the core's note under the title, the days as columns of half hours with the hours down the side, busy cells
   shaded and past ones blank, a drag or a click marking cells, the arrows and Space for the keyboard; the words the
   marks make show under the grid, Insert is on only when there are some, and the words go in at the caret after a space
   where a word comes before it. A time is busy where an event of a calendar whose "Show others when I'm busy" is on holds it, of
   every kind, a subscription switched on too and one switched off not (the maintainer, 2027-01-01, D-0086: "Agree.
   Approved").
7. **Drag and drop,** each with a menu item or key (`docs/design/drag-and-drop.md` has every drag): messages onto
   folders move, onto labels add, onto another account are refused until Proton's import exists, then copied, never
   moved; a message onto the grid makes an event at that time, titled by the subject (it mails no one; ⌘Z undoes);
   a contact onto the grid opens a new event with them invited, sent only on Add; a contact onto a composer's field
   or New Message addresses it; an event onto a composer inserts its details and attaches its `.ics`; a message onto
   a composer is attached as `.eml`; an attendee or sender onto Contacts adds them; cards and events onto another
   account are copied; files onto the Dock icon (or Plasma's task) start a message; a message out is an `.eml`, an
   attachment its file, an event an `.ics`, cards a `.vcf`; `.ics`, `.vcf`, `.asc` (and `.eml` once Proton's import
   is there) are imported in their own window. Copy is ⌥ or Ctrl, move ⌘ or Shift; what a drop cannot do is said in
   words while dragging. Internal drags carry only IDs, so nothing is decrypted to move it; a file for another app
   is written only when that app asks (a file promise on the Mac, the runtime folder in memory on GNOME). Expiring
   messages do not drag out, and Save as File… asks first. No drop mails anyone without asking.
8. **Go To (⌘K, Ctrl+K)** from any window, Vox Nubis's palette: places and labels, people, calendars, dates ("next
   tuesday" opens Calendar there), events by title, messages by subject, settings, and the commands that act on what
   is selected ("Go To and the keyboard"). Matching and ranking are the core's, so both find the same things.
9. **The windows themselves:** ⌥⌘1 to ⌥⌘3 or Ctrl+Alt+1 to Ctrl+Alt+3 for Mail, Calendar, Contacts; the Window menu
   or each main menu's first section; the tray or menu bar item; the dock. A window already open is raised, never
   duplicated (Calendar and Contacts one each, Mail's main window one, its viewers as many as are opened): asking
   again for one by any route, the keys, the tray, the launcher or its own launcher, a notification or a
   link, presents the window that is open. The window titles stay "Cera Mail" and so on. The window switcher (three
   toggles in the sidebar header, 2026-12-27) was removed on GNOME (maintainer, 2026-12-28): the three launchers and
   the dock's three icons make the windows visible. The Mac has three Dock icons too, one per app
   (`docs/design/mac-process-model.md`), and decides its switcher with the Mac windows. **The launcher's actions (built on GNOME, 2026-12-27):** the dash icon's right click and the app grid list
   New Message, New Event, New Contact, Mail, Calendar and Contacts (`cera --new-message`, `--new-event`, `--new-contact`,
   `--mail`, `--calendar`, `--contacts`; Mail's launcher runs `cera --mail %U` and so opens Mail whatever else shows, and a
   file or link handed to it opens where it belongs, an `.ics` in Calendar alone), and the categories (Network, Email, Calendar,
   ContactManagement) say it is more than a mail app. **The main entry is "Cera Mail"** (maintainer, 2026-12-28; generic
   name "Mail", comment "Proton Mail (unofficial)"), the name of the window it shows and in line with "Cera Calendar" and
   "Cera Contacts"; "Cera" stays findable by the keywords (`cera`, `proton`, on all three entries), and the AppStream
   name stays the product's, "Cera" (`dev.hviid.Cera.metainfo.xml`: it names the product in a software centre, not a
   launcher, and its launchable is the entry). **Calendar and Contacts have launchers
   of their own** (built 2026-12-28; `linux/packaging/dev.hviid.Cera.Calendar.desktop` and `.Contacts.desktop`): "Cera
   Calendar" and "Cera Contacts" in the app grid and the overview's search, each with its own icon (Ivory's page of
   days with today in red wax, or its card with the person's head in red wax; `icons/dev.hviid.Cera.Calendar.svg` and
   `.Contacts.svg`, drawn by `draw.py`), running `cera --calendar` and `cera --contacts`, with New Event and New Contact as their own
   actions. Their icons follow App Icon with the main entry's, each in its own drawing of the look chosen ("The icon"). **Each window is its own app in the dock**
   (maintainer, 2026-12-28; `linux/cera/src/dock.rs`, ARCHITECTURE.md, "The app ID of each window"): the Calendar window
   tells the desktop it is `dev.hviid.Cera.Calendar`, the Contacts window `dev.hviid.Cera.Contacts`, and Mail (with the
   messages opened in windows of their own, the composers and Preferences) `dev.hviid.Cera`, so GNOME's dock, overview
   and Alt+Tab show Cera Mail, Cera Calendar and Cera Contacts as three apps, each with its own icon, running dot and
   pin; the dialogs of a window follow it. KDE Plasma's task manager shows the same three. One process still: clicking
   a launcher while Cera runs raises that window. The entries have no `StartupWMClass`: one shared by all three would
   put every window under whichever launcher came first (measured on the GNOME VM, 2026-12-28), and the windows are
   found by their IDs instead. **Flatpak impact:** both entries and icons are exported by the manifest (names begin
   with the app's ID as Flatpak asks), and their `Exec` becomes `flatpak run … dev.hviid.Cera --calendar`; the
   per-window IDs need nothing more on Wayland, where the Shell accepts the launchers' IDs under the sandbox's own
   prefix; on X11 in a Flatpak the windows stay under Mail's icon. The Homebrew cask links the two entries and their
   icons beside the main one's. **Calendar's window opened first** (the launcher, `cera
   --calendar`, the restored set) no longer brings Mail's window with it: the core opens behind a Mail window kept
   hidden (as at a login start), so a person who had only Calendar open finds only Calendar; with Run in Background
   off the hidden window would keep Cera running after the last close, so Mail shows then, as it always has.
   **A contact dragged out of the Contacts list (GNOME, 2026-12-28)** is a `.vcf` and "Name <address>" text to other
   apps, and Cera's own windows know it as contacts of one account: onto a composer's To, Cc or Bcc, they become tokens as typing them would; onto
   the event pane's Add People they are invited as typing them would; onto Mail's New Message button a new message
   opens to them, from their account where Mail has it open (address text from another app the same; text with no
   address shows no drop); onto the Calendar's grid a ghost of the event in the calendar's colour shows where it
   goes ("With Anna Berg and 2 others" and the time), and the drop opens the new event's card, unsaved, with them
   invited: in the hours an hour from the half hour under the pointer, in the all-day row or Month that day all day,
   in their account's default calendar where it takes new events, else where New Event puts one; nothing is sent
   until its Add. Onto a group of their account in the Contacts sidebar they join it; back onto the list they are
   nothing (never a new contact). A refused drop shows no highlight; words while dragging are not built. None asks
   Proton anything. Flatpak impact: none.

**What an event made from a message keeps:** a plain line in its notes naming the message, visible on Proton's web
too (maintainer, 2026-12-26). Cera finds the message from it for Show Message.
**New Event from Message… (built on GNOME, 2026-12-28)** is in the conversation's menu and Go To's commands with
one message shown, and acts on that message. It opens the new event's card, unsaved, in the default calendar of
the account the message came to; nothing is made until its default button, which names who is invited ("Add and
Invite Anna"), and that costs what any new event costs. The card holds: the subject as the title, without its "Re:", "Fwd:" and their
other languages' and counted forms ("Re[2]:"), a gateway's tag such as "[External]" kept; the time, when the subject names a time to come that the one-line entry reads ("Lunch
Friday 12:30"), else the next whole hour, for an hour; as invitees, the sender and everyone in To and Cc,
never Bcc and never the person's own addresses; and the line in the notes: From the message “Lunch?” from Anna
Berg, 28 December 2026 (Message-ID: <…>). The line is plain text the person may edit; only a line that begins
"From the message" and holds a Message-ID is read back.

## The tray and the menu bar item

A menu, not a popover (the family's decision: it answers the keyboard and screen readers as menus do), on by default;
on the Mac a panel since FF (below, D-0064).
Neither the tray nor the menu bar item is a drop target: neither protocol has drops.
- **The Mac's menu bar item is a panel** (the maintainer, 2027-01-01, D-0064: "on the Mac specifically we need to
  redesign the menu bar interaction in general. The Mac is not constrained here. This means that the idea of showing
  next up and more functions here like modern calendar apps do is. Possible. Just as easy join buttons in a modern
  interface. This should be explored and designed"; designed in docs/design/mac-revamp.md, "The menu bar item
  redesigned", and built as package FF, 2027-01-01). Apple's Menu bar page allows a panel where the item's work is "too
  complex for a menu": two acts on one event (open it, join its meeting) and a message's two lines are. One click on
  the icon opens it under the icon (SwiftUI's `MenuBarExtra` in its window style, 340 points wide, the system's
  material); a click outside, Escape or a choice closes it. Every word, row, order, colour and destination is the
  core's (`cera_core::remote::menu_panel`, from the same `Summary` as the tray's menu). Top to bottom, a part only when
  it has something:
  1. **Alerts:** "Jane Doe must sign in again" with **Sign In…**, "Offline: Cera cannot reach Proton", and an update
     found ("Cera 0.2.0 is available" with **Update…**, opening Sparkle's window in front as the menu's row did).
  2. **Up Next,** a box: a bar of the calendar's colour along its leading edge, the heading ("Up Next", "Now" once
     begun, "Tomorrow" when today holds no more), the title in bold, "14:00 to 15:00 · in 8 min", the place, and **Join**
     named by its service ("Join Proton Meet"), on every event with a meeting link: the accent's filled button from ten
     minutes before until it ends for a service Cera names, a bordered one otherwise. A click on the box opens the event
     in Cera Calendar.
  3. **Today and Tomorrow:** the rest of today (five at most) and tomorrow's (three at most), each row the calendar's
     colour as a dot, the time ("14:00", "All Day") in a fixed column, the title and a small Join where the event has a
     link; then "Invitations (2)…" and, dimmed, "Not updated since 14:05". The box and these rows are one list,
     `cera_calendar::up_next` (which events are still to come, their order, the next, each Join), which the Calendar's
     sidebar's Up Next (D-0072) draws too, on both platforms.
  4. **Inbox** with "12 Unread" at the trailing end, then the three newest unread messages over every open account,
     each two lines: the sender in bold with the time at the trailing end ("14:05", "Yesterday", "28 Dec"), the subject
     under it cut by the layout. **A row names its account (D-0038)** while two or more are open by the account's tint
     as a dot before the sender and its label at the end of the second line, dim and cut in its middle, whole in the
     tooltip and in what VoiceOver reads; with one account, neither.
  5. **New Message, New Event, New Contact** as one row of three buttons, each its symbol over its words.
  6. **The foot:** the three apps' icons at the leading end (Mail, Calendar, Contacts, each named in its tooltip), and
     a menu button (`ellipsis.circle`) at the trailing end with Settings… and, in a group of its own, Quit Cera.
  Each row is one element for VoiceOver with the core's spoken words ("Up Next: Design review, 14:00 to 15:00, in 8
  min, Room 4"; "Anna Berg, Budget, 13:05, Work"), its Join a button of its own after it; Tab moves through the
  controls (the panel's content takes the first responder as it opens, so keyboard navigation reaches them). The icon,
  its states, Show in Menu Bar and Show Next Event in Menu Bar are as below. GNOME's and Plasma's tray stay the menu
  below. Seen on test VM 2 (2027-01-01): `review/cera/mac-ff-menu-bar-panel.png`, `mac-ff-menu-bar-focus.png`,
  `mac-ff-menu-bar-more.png`.
- **What it is for** (the maintainer, 2026-12-28; designed and built as package 6I, 2026-12-29): one click shows what
  matters, never a click, then a submenu, then a window; new mail is seen on the icon itself; the tray's jobs are
  unread mail, the next meeting to join, today's agenda and alerts. A StatusNotifierItem gives GNOME and Plasma a menu
  and nothing else, so the design is the menu's rows. **One click on the icon opens the menu** (GNOME with the
  AppIndicator extension, Plasma), flat: no row has a submenu, and every row does its one thing on one click. A double
  click (GNOME) or a middle click (Plasma) shows the Mail window.
- **Icon:** Cera's symbolic icon, the solid letter with its flap cut as one line ("The icon"; maintainer, 2026-12-29),
  in the bar's colour, in four states, the most pressing shown: an account to sign in again, an amber disc with an
  exclamation mark at the bottom right, the letter cut away round it (the item says it needs attention); **new mail,
  the desktop's red dot at the upper right, the letter cut away round it**; Proton out of reach, the whole icon faded;
  else the plain letter. **The dot and the disc keep their colour in the symbolic icon:** each is a path of its own
  with GNOME's `error` or `warning` class and Plasma's `ColorScheme-NegativeText` or `NeutralText`, so the bar draws
  the letter in its own colour and the badge in the desktop's own red or amber (seen in GNOME 50's top bar and in
  Plasma 6.8's panel, Breeze and Breeze Dark, 2026-12-29: `review/cera/tray-6i-icon-gnome-unread.png`,
  `tray-6i-icons-kde-breeze.png`, `tray-6i-icons-kde-breeze-dark.png`; the new letter in both, light and dark, with
  and without the dot, 2026-12-29: `review/cera/new-icon-*.png`). Colour Icon has its own red dot and amber disc.
  **No number on the icon:** at 16 pixels (GNOME's bar) to 22 (Plasma's) two digits are not readable; the menu's first
  mail row and the tooltip say the count. The dot means unread mail that notifies, by Unread Count (below).
- **Menu, top to bottom** (a group shows only when it has something, a separator between groups; mock
  `review/cera/tray-6i-proposal.png`, seen `review/cera/tray-6i-menu-gnome.png`):
  1. **Alerts:** "Jane Doe Must Sign In Again…" for each such account, with the warning icon (that account's sign-in
     page); while Proton cannot be reached, a grey "Offline: Cera cannot reach Proton", saying why the icon is faded.
     First: they are rare, and the icon's badge points at them before the dot.
  2. **Mail:** "Inbox: 12 Unread" (the Inbox in the Mail window; "Inbox" with none), then **the three newest unread
     messages of the Inbox**, newest first over every open account, "Anna Berg: Re: Budget for Q1" (the sender's name,
     else the address, and the subject, cut with an ellipsis at 48 characters), with " · " and the account's label
     after it while two or more accounts are open. One click opens that message in the Mail window, as its
     notification's click does (Notifications, "A click"): its place shown, its row selected and open, read by Mail's
     own rule.
  3. **The next meeting and today:** the next timed event of today, "Design review, 14:00 to 15:00, in 8 min" (its
     Open: the Calendar window at the event, its popover open), with "Join Meeting" under it and a camera icon from ten
     minutes before it starts until it ends (the link, in the browser); the rest of today, three at most, timed then
     all-day, each its Open; "Tomorrow: 2 events" (the Calendar window); "Invitations (2)…" (Calendar's Invitations);
     dimmed, "Not updated since 14:05" while the calendar's poll is held back.
  4. **New Message, New Event, New Contact.**
  5. **Mail, Calendar, Contacts.**
  6. **Settings… or Preferences….**
  7. **Quit Cera,** alone at the foot (the menus' rule, maintainer, 2026-12-29: what ends the app last, in a group of
     its own, so it is never reached for Preferences…).
- **On the Mac, an update found** (Sparkle's scheduled check, ARCHITECTURE.md, "Updates with Sparkle") leads the menu
  with "Update Cera…", in a group of its own, until it is installed or Sparkle's session ends; it opens Sparkle's
  window in front. The same update is the windows' notice, "Cera 0.2.0 is available." with an Update Cera… button,
  where no account's notice shows. Never Sparkle's window opened on its own, which from a process with no Dock icon
  could open behind (mac-process-model.md, 7). Seen on test VM 2 (2026-12-31): `review/cera/mac-11a-menu-bar-row.png`,
  `mac-11a-notice-in-mail.png`.
- **Several accounts:** one icon for all of them; the dot is any account's unread mail that notifies; the Inbox row
  sums them; the message rows and the events are merged by time, a message row naming its account while two or more
  are open; a sign-in row for each account that needs one.
- **Left out:** a number on the icon (above); a submenu of any kind, per account included; Mark All as Read and other
  changes to mail from a menu that shows three messages of many; the next event's title in the bar (GNOME's tray shows
  icons only; the status line has it).
- **On GNOME:** a StatusNotifierItem where the desktop has a tray (KDE, GNOME with the AppIndicator extension), as
  Vox Nubis; the sign-in badge is the family's exclamation mark. Without a tray (GNOME's default): the Background
  portal with a status line in quick settings ("3 unread · Next: Design review at 14:00", at most 96 characters,
  once a minute at most), **in a Flatpak only** (below); the desktop file's actions (New Message, New Event, New Contact, Mail, Calendar,
  Contacts); launching again raises the last window; the first close says once "Cera is still running" with Quit;
  Quit in the main menu, since otherwise there is none visible. Show in Top Bar in Preferences, General, beside Run in
  Background (the table below puts both there; Appearance holds Style and the app icon).
  - **On the Mac** (built as package 9B, 2026-12-30; a panel since FF, above): the same destinations from the same
    `Summary`, in the core process's `MenuBarExtra`, with "Settings…" for "Preferences…"; the icon is the template image of each state (the
    plain letter, the dot, a key for sign-in, faded for offline), drawn in the menu bar's own colour; each row opens
    the app it belongs to at its place (Inbox and a message in Cera Mail, an event, Tomorrow and Invitations in Cera
    Calendar, New Message, New Event and New Contact in the app that makes it), Settings… and an account's sign-in in
    the app last in front else Cera Mail; Join Meeting opens the link in the browser. **Show in Menu Bar** (on by
    default) and **Show Next Event in Menu Bar** (off) are settings in General: the second shows the next event's title
    beside the icon ("Design review, 14:00", the title cut at 24 characters, never the time; "…, until 15:00" once
    begun; tomorrow's when today holds no more). No About row: each app's app menu has it.
  - **Built on GNOME:** the StatusNotifierItem and its menu (`cera_linux::tray`, `cera_core::tray`), Run in Background
    (on by default: the application holds itself, so closing the last window leaves Cera running; off, closing it
    quits) and Show in Top Bar (on by default; off, the item says it is passive and the desktop hides it), both in
    General; Quit Cera in each window's main menu (Ctrl+Q); launching Cera again (Mail's launcher, or `cera` alone) raises
    the last used of Mail's windows (Mail's, a message's own, a composer), and opens Mail where only Calendar or Contacts
    shows (maintainer's report, 2026-12-29: Mail's launcher only raised Calendar); Calendar's and Contacts' launchers raise
    theirs; where no
    tray shows the icon, the first close that leaves Cera running posts "Cera is still running" once, ever, with
    Quit Cera, and the desktop's own way back is the app grid. The desktop file's actions are built (2026-12-28): New Message, New Event, New
    Contact, Mail, Calendar and Contacts, in that order.
  - **Open at Login** (built 2026-12-27): offered once, after the first sign-in, in a dialog that says why ("New mail
    and reminders reach this computer only while Cera is open", the one thing a person needs to decide it) with Open at
    Login and Not Now, either answer spending the offer for good; and a switch in Preferences, General, Background, the
    one place to change it after (found by Go To). It starts Cera at login as `cera --background`: no window, only the
    core, the top bar icon and the notifications (the Mail window is made and kept hidden, which is what opens the
    core; the icon's Mail shows it). With Run in Background off nothing could keep Cera running with no window, so a
    login start opens Mail as ever. Outside a sandbox it is an XDG autostart entry
    (`~/.config/autostart/<app id>.desktop`, `NoDisplay`, running the release's launcher `bin/cera`, which checks the
    system's libraries first), written at each start so a program that moved (an update, Homebrew's new folder) is
    followed; in a Flatpak it is the Background portal's autostart, since the portal refuses a program outside a sandbox
    and a Flatpak cannot write the host's folder. A refusal puts the switch back with a toast saying why. Seen in the
    Flatpak on GNOME 50 (2026-12-28): the offer's Open at Login made the portal write the autostart entry
    (`flatpak run --command=cera dev.hviid.Cera --background`), and that command started Cera with no window, listed in
    Background Apps with its status line. **Flatpak impact:** no `--talk-name` (the portal is reachable from the
    sandbox); the command it runs is `cera --background`.
  - **The top bar icon's choices** (built 2026-12-27), in Preferences, General, Top Bar with Show in Top Bar, which is
    where the Tray rows have always been, not on Appearance (maintainer's brief, 2026-12-27; Appearance keeps Style
    and App Icon): **Unread Count** (Inbox Only, the default; All Unread; None) chooses which unread mail the icon's dot and
    the count in its status line follow: the Inbox's, all mail's (Proton's All Mail, which leaves out Spam and Trash,
    never fewer than the Inbox's), or none, so the icon shows only the sign-in and offline states; the menu's own
    "Inbox: 12 Unread" line always says the Inbox's, since it names the Inbox. **Colour Icon** (off) shows Mail's Ivory
    letter with its red seal in colour, with the same three states (a red dot, an amber disc with an exclamation mark, faded;
    `dev.hviid.Cera-tray{,-unread,-sign-in,-offline}`, drawn by `draw.py`), rather than the symbolic icon in the bar's
    own colour. Both are read at once from what the tray last read: neither asks Proton for anything. They are dim
    while Show in Top Bar is off. The Mac's menu bar item takes the template icon alone, so Colour Icon is GNOME's.
  - **Seen in GNOME 50's top bar with the AppIndicator extension** (the lab VMs carry it; 2026-12-27): the icon in each
    of its states (the unread dot, the sign-in exclamation mark, the faded offline icon and the plain one; the last two
    only by a stand-in item with Cera's own icon files, since an account is not signed out for a check and unread mail
    shows before offline), the menu and each of its actions, a window a click opens taking the focus, the next event with
    Join from ten minutes before (the link opens in the browser), the tooltip as the status line, Show in Top Bar off
    (the item turns passive and the extension hides it), and Run in Background with the last window closed (Cera and its
    icon stay; the menu's Mail shows a window again).
  - **The status line in Background Apps is a Flatpak's** (checked on GNOME 50 with xdg-desktop-portal 1.22.2,
    2026-12-27): the portal answers `SetStatus` from a program outside a sandbox with "Only sandboxed applications can
    set background status", and `RequestBackground`'s autostart with "Autostart not supported (no AppId detected)". So
    the Flatpak alone asks the portal's leave to run with no window and sends the tray's status line, the same words
    (built and seen on GNOME 50, 2026-12-28: "Cera, 8 unread" under Background Apps with every window closed). A
    non-Flatpak Cera shows the same facts in the tray's tooltip (the status line, which the AppIndicator extension
    shows on hover) and keeps itself running with the application's hold, which needs no leave outside a sandbox.
    In a Flatpak the first close's notice says where Cera went: "GNOME lists it under Background Apps in the quick
    settings; open it again from the app grid, or quit it here." A leave refused turns Run in Background off, with a
    toast: "Closing the last window quits Cera: the desktop does not let it run in the background (Settings, Apps)".
  - **What the menu reads:** the store alone, never Proton (nor a fetch of its own: a change to the store reads
    again, a minute's tick makes the countdown anew). The Inbox's unread count over every open account, an item
    "Inbox: 12 Unread" (just "Inbox" with none), Proton's own place count, so a store holding fewer pages than the
    Inbox has still says the right number; the Inbox's three newest unread messages the store holds, one read of the
    SDK's store each (`OpenAccount::tray_reading`; the whole menu, two accounts, asks Proton nothing, and a message
    opened from its row costs what opening it in Mail costs: `tests/core/guard.rs`); the events and the invitations come from the weeks the Calendar window
    has read, and are shown whether that window is open or not, since each account's calendar timer keeps each shown
    calendar current every five minutes with no window open, and every 30 s with one (maintainer, 2026-12-28: "drop
    the limit"; 2026-12-29). One safeguard stays: while the poll is held back (Proton out of reach, a metered
    connection, the request guard having stopped anything) and no change log has answered for five minutes, the menu
    keeps the events and says so under them on a dimmed line, "Not updated since 14:05", the time of the last good
    poll ("since yesterday, 22:15", "since 26 December" when older; "Not updated" when none has answered since Cera
    started). The state is the core's (`Summary::not_updated`, from each account's `calendar_held` and
    `calendar_updated`), so the Mac's menu says the same; the next event is the first timed one of today not over,
    with its Join item from ten minutes before it starts until it ends; all-day events follow the timed ones and are
    never the next. "Offline" is the SDK's network monitor. A click on an event or on Tomorrow shows the Calendar
    window; Invitations shows its list; a message's row opens it in Mail; "Must Sign In Again…" shows that account's
    sign-in page.
  - **The icon's states** (`dev.hviid.Cera-{unread,sign-in,offline}-symbolic`, drawn by `draw.py` as the plain
    one): the most pressing shows, an account to sign in again (the exclamation mark, and the item says it needs
    attention) before unread mail (the red dot) before Proton out of reach (faded); the plain icon otherwise. The dot
    and the disc are paths of their own in the desktop's red and amber ("Icon", above). Their colour versions are
    Colour Icon's (below). Seen in GNOME 50's top bar (2026-12-27; the red dot 2026-12-29).
  - **Flatpak impact:** `--talk-name=org.kde.StatusNotifierWatcher` for the item; its own connection needs no name; the
    exported hicolor icons stand in for `IconThemePath`, which is empty there (seen in the top bar from the Flatpak,
    2026-12-28). A sandboxed Cera that keeps running with no window needs the Background portal's leave first (GNOME
    may stop an app with no window and no leave), asked at start, when Run in Background turns on and at each last
    close while it is on (above). Colour Icon's four icons are exported to hicolor with the others. The menu's message
    rows and the coloured badges (6I) change none of this: the same icon names, redrawn, and no new portal or bus name.
- **On KDE Plasma:** the same StatusNotifierItem in Plasma's system tray. Its icons carry KDE's
  `current-color-scheme` stylesheet, so Plasma draws them in the panel's text colour and follows a switch to Breeze
  Dark at once (Vox Nubis, verified in Plasma 6.8; checked for Cera's on 2026-12-28: dark on the light panel, light on
  the dark one); an icon with a fixed fill would stay dark on a dark panel. The new-mail dot and the sign-in disc take
  the scheme's `NegativeText` and `NeutralText`, red and amber on both panels (the red dot seen with Cera itself on
  Breeze and Breeze Dark, 2026-12-29; the amber disc through a stand-in item with Cera's installed icons, since a lab
  account is never signed out for a check). The menu opens on one click, the same flat rows as GNOME's, and a message
  row opens its message in Mail; a middle click shows Mail; Colour Icon keeps its colours there, the Ivory letter
  with its red seal and the red dot on both panels (all seen with Cera on Plasma 6.8, 2026-12-29:
  `review/cera/kde-tray-menu-breeze.png`, `kde-tray-menu-breeze-dark.png`, `kde-tray-icons.png`).
- **On the Mac:** `MenuBarExtra` with the menu style, in the core process, so it stays with every app quit; each
  row opens the app it belongs to (`docs/design/mac-process-model.md`, 6). The sign-in badge a key. Cera Mail's Dock
  icon carries the unread badge (Inbox Only, All Unread, None), as Mail's; each app's Dock menu has the tray menu's
  commands for that app. An
  option, off, shows the next event's title in the menu bar.

## Notifications

The core decides what notifies; the platform posts it, withdraws it when read or answered elsewhere, and handles its
buttons. A click opens the right window at the message, event or account.

| Kind | Says | Buttons |
|---|---|---|
| New mail | Sender; subject; the account label first with two or more. For an invitation's, an update's, a cancellation's or an answer's mail: "Anna invited you to “Design review”" and the time (below) | Mark as Read, Archive, Trash, in that order, each done with no window, and no setting for them (the maintainer, 2027-01-01, D-0046: "three buttons, mark as read, archive, trash. that is the simple solution (in that order). then no setting is needed"); Reply is not offered, a click opens the message to read first |
| Reminder | Event; "In 10 minutes · Room 4" | Join (with a link), Snooze (5 minutes) |
| Invitation | "Anna invited you to Design review"; the time | Accept, Maybe, Decline |
| An answer to one's event | "Anna accepted Design review" | none; quiet |
| Not sent, scheduled sent, undo-send with no window | "Message not sent"; the reason. While sending: "Sending “Subject”" | Open Draft, Retry (where sending again may help); Undo while sending |
| Sign in again | "Jane Doe must sign in again", once | Sign In… |

- New mail: Inbox only by default, per account; chosen folders as an option.
- **On GNOME:** `GNotification` (the portal in the Flatpak); each new message its own notification while three or
  fewer of an account's are shown, more than three become one summary, "4 New Messages", which later mail joins and
  shows again as new (on KDE Plasma too, whose server shows no popup for one changed in place), and which shrinks
  quietly as its mail is read elsewhere ("1 New Message"), each change sent once;
  reminders at high priority, not the alarm-clock category; content hidden on the lock screen by GNOME Shell itself,
  which shows a notification's words there only with the app's Show Details on in GNOME Settings (off by default),
  so Cera has no setting of its own for it (GNotification cannot pass the portal's display hint).
- **Built on GNOME (2026-12-27):** new mail (the sender; the subject, after the account's label with two or more;
  Mark as Read, Archive and Trash, each done with no window, the buttons from the core's notice; a click opens the
  message in Mail),
  each account's Inbox only by default, nothing for mail the person sent, read elsewhere, or is reading in the Mail
  window in front of them, nor for mail that came before Cera first watched; a reminder at its time, or as soon as
  Cera learns of it if that is later and its event has not begun (an event made elsewhere a moment before, 2026-12-29)
  ("In 10 minutes · Room 4", Join from ten minutes before the event as the tray offers it, Snooze for five minutes; a click opens the
  event's popover in Calendar); an invitation the person's calendar holds ("Anna invited you to Design review", its
  day and time; Accept, Maybe, Decline; a click opens it in Calendar, its home); an account that must sign in again,
  once, with Sign In…. Each is withdrawn when handled elsewhere: mail read, moved or deleted; a reminder's event over,
  moved or deleted; an invitation answered or cancelled; and all of them when Cera quits, as nothing keeps them current
  then. Preferences' Notifications page holds New Mail per account (Inbox Only, Inbox and Chosen Folders with a
  switch per folder and label, None), Calendar Reminders and New Invitations (for every account), and says that GNOME
  Settings can turn Cera's notifications off and chooses what the lock screen shows; Go To finds each. Not yet: a
  sender's picture as the icon, "Anna accepted Design review".
- **A notification for an invitation's mail names the event** (the events flow review, R12; built on GNOME 2026-12-31,
  the words the core's, so the Mac says the same): "Jane Doe invited you to “Design sync”" with "Thu 14:00" under it
  (also "…changed…", "…cancelled…", "…answered “…”"; "You are invited to “…”" when the sender is not known). The
  event is the one the person's calendar holds, matched as the list rows are ("The list"), so it asks Proton
  nothing. **One invitation is one notice** (`cera_core::notify::once`): the calendar's own invitation notice and the
  mail's are the same event, so the mail's is not shown if the calendar's is, and is withdrawn when the
  calendar's comes after it (that one has the answers). Mail not yet matched (the event had not reached the calendar store)
  waits up to 30 minutes for it, then is posted as Proton named it. Non-English subjects stay as Proton wrote them.
  Flatpak impact: none.
- **A click** on a notification (maintainer, 2026-12-29: "very prominent"): a new message's brings up the Mail window
  on the place the message is in now (the Inbox, or a chosen folder), of the message's own account, with its row
  selected and the message open in the reading pane, read by Mail's own rule (Preferences, Mark as Read), as a click
  on the row would. A list that shows that place of that account already (the merged Inbox) stays as it is. A message
  the list has not got (older than its first page) opens in the pane beside it, alone. "5 New Messages" opens the
  Inbox. A reminder's or an invitation's brings up the Calendar window at the event, its popover open; "Message not
  sent" opens the draft. A window the click opens acts once it has read its places (or calendars), so its first list
  never replaces what the click asked for; a message opened from outside a list is read in the place it is in
  (ARCHITECTURE.md, "Using the SDK"). The tray's message rows and the desktop's search open a message the same way.
  On GNOME 50 the banner and its entry in the notification list (whose first click on a stack of Cera's unfolds it);
  on KDE Plasma the popup, and View in its history, where a click on an entry's words does nothing (Plasma's own).
- **On KDE Plasma:** outside a sandbox GLib sends them to Plasma's own server (`org.freedesktop.Notifications`),
  buttons included, headed by the app's name; a sender's picture goes as a file in the cache folder, as that server
  takes no bytes. In the Flatpak they go through Plasma's notification portal. As Vox Nubis, verified in Plasma 6.8.
  Checked for Cera's on 2026-12-28: a new message arrives as one `Notify` with the default action and the buttons
  (Mark as Read, Archive and Trash since 2027-01-01), which Plasma shows with View first under the sender and keeps
  in its history; a button runs its action (Mark as Read marked the message). The server's own grouping is by
  application, so Cera's notifications sit under one heading, named "Cera" (the name GLib sends is set to it).
- **On the Mac:** `UNUserNotificationCenter`; grouped by conversation; reminders time-sensitive, and the next 24
  hours' handed to the system ahead so they fire after a quit; mail as communication notifications so a Focus can let
  chosen people through (**unverified** that Mail does so on macOS 27). Lock-screen previews are the system's setting.
  **Built (9C, 2026-12-30):** posted by the core process as "Cera", with the same words and buttons as GNOME's (the
  core's, `notify::notice`), the account's label as the subtitle with two or more accounts; each new message its own
  notification, never "5 New Messages", with the sender's contact photo where their card has one; a new message's
  Mark as Read, Archive and Trash (D-0046: no Reply), a reminder's Snooze and an invitation's Accept, Maybe and Decline
  done with no app open (the core started for them where it is not running), Join and Sign In… bringing Cera forward
  (corrected, D-0120); a click brings forward Cera Mail for a message, Cera Calendar for a
  reminder or an invitation, and tells it where (showing the message or the event there comes with those windows); the
  lock screen shows only "New Mail", "Reminder" or "Invitation" in a notification's place while previews are hidden. Unlike
  GNOME's, they stay when Cera quits, since a click or a button starts it again for the answer; they are withdrawn
  when handled elsewhere only while it runs.

## The desktop's integration

- **The desktop's search:** contacts (name, address), events (title, date), messages (subject, sender), never bodies,
  five rows at most, answered from the running app only; a click opens the item in its window; the app's icon beside
  the rows opens Go To with the words. **On GNOME:** GNOME Shell's search provider, switched in GNOME Settings,
  Search. **On KDE Plasma:** a KRunner runner (`org.kde.krunner1`) beside it on the same connection, with the same
  rows (`krunner.rs`; below). **On the Mac:** Spotlight through Core Spotlight, opt-in per kind, since its index lives outside Cera's
  encrypted store (maintainer, 2026-12-26).
  **Built on GNOME (2026-12-28):** typing in the overview lists Cera's rows under its icon: contacts first, then
  events, then messages, those whose title holds every word first in each; every word typed must begin a word of the
  row (its title, or a contact's address, a message's sender). An event is each event of a shown calendar once, its
  next occurrence still to come, else its last; a message is one of each account's newest on this computer, drafts
  left out. The second line is a contact's address, an event's day and time ("Tue 29 Dec, 14:00", the day alone for
  all day), a message's sender and day, and with two or more accounts the account's label after it; the icon says the
  kind. A click opens a message in the Mail window and an event in the Calendar window with its popover, as their
  notifications do, and a contact in Contacts; Cera's icon opens Go To over the Mail window with the words typed.
  Nothing typed there asks Proton anything: every row comes from the accounts' stores, read once and kept for 30
  seconds while one types. With Cera not running the overview shows none of its rows (there is no D-Bus activation
  of its own, so a search never starts Cera). Checked on the GNOME VM with both lab accounts (2026-12-28). The
  Homebrew install's search shows from the next login with no step of the person's (ARCHITECTURE.md, "Linux"). The
  Flatpak's comes to GNOME switched off (Flatpak exports a provider so), and a sandbox cannot switch it on, so
  Preferences, General ends with a word in a Flatpak only: "GNOME's search shows Cera's messages, events and contacts
  once Cera is turned on in Settings, Search." Seen in the Flatpak (2026-12-28) once switched on.
  **Built on the Mac (11C, seen on test VM 2, 2026-12-30):** Settings, Privacy and Security, "Show in Spotlight" has a
  switch each for Contacts, Events and Messages, all off until chosen (Mac only: `Platform::Mac` rows in the settings
  catalog). The core process, which owns the stores, writes a Core Spotlight index per kind from the stores alone,
  never a body and never a request to Proton (a budget test, `the_spotlight_index_is_made_from_the_store_alone`): a
  message by its subject and sender, an event by its title and time, a contact by name and addresses, the same
  gathering and second lines as GNOME's (`cera_core::desktop_search`). It reads the choice every ten seconds, makes
  the index again every five minutes and whenever a switch or an account changes, and removes a kind whole when its
  switch goes off, as at every start for a kind that is off. A result opens its message, event or contact in the
  app it belongs to, through the core. The index lives outside Cera's encrypted store, which each switch's meaning
  says. Flatpak: none, the Mac's alone.
  **Built on KDE Plasma (2026-12-28):** KRunner lists the same rows under the heading "Cera", five at most, each with
  Breeze's icon for its kind (a person, a calendar, an envelope) and, selected, its second line (the contact's address,
  the event's day and time in Plasma's clock format, the message's sender and day, the account's label with two or
  more accounts), from the same gathering and matching as the Shell's (`cera_core::desktop_search`): the stores alone,
  nothing asked of Proton however it is typed (a budget test, `krunners_search_asks_proton_nothing`). It starts from
  two letters. Enter opens the row as the Shell's click does, and KRunner's activation token goes to the window it
  shows, so a Mail window that was minimised or behind others comes forward with the message open. There are no
  actions beside a row's own, and no row for Cera's icon (KRunner has no such entry). With Cera not running KRunner
  shows nothing of it. Checked on the Plasma VM with both lab accounts (2026-12-28).
- **Default apps:** Cera can be the handler for `mailto:` (a composer), `webcal:` (Subscribe to Calendar…), `.ics`
  (import or the invitation) and `.vcf` (import). **On GNOME and KDE Plasma** through the desktop file, chosen in
  the desktop's Default Apps; **on the Mac** Settings, General, Default Email App, as Mail's. Cera does not offer to
  become the default, nor set itself: the desktop's choice is the only one. **Built on GNOME (2026-12-28):** the
  desktop file declares the types, and a link or file handed to Cera, or a file dropped on its icon in the dash or
  the overview, is read strictly and acts on nothing by itself. A `mailto:` link opens a new message in a window,
  from the account New Message uses, filled with its To, Cc and Bcc, subject and text (a `+` stays a plus, the text
  sits above the signature; the sender, attachments and other headers of a link are never taken), for the person to
  send or throw away; an address in it that is none is left out and said once. A `webcal:` or `webcals:` link opens
  Subscribe to Calendar… with its address filled in as `https:`; Proton fetches nothing until Subscribe is pressed, and
  a link with a user name or password is refused. An `.ics` opens Import… as a dropped one does, and `.vcf` files open
  Contacts' Import with its count and account; neither adds anything before Import. A link or file Cera does not open,
  or cannot read, is said in a notice and opens nothing; several of one kind open the first (the `.vcf` files together).
  With no account signed in, each says to sign in. A `mailto:` link clicked in a message is read the same way and opens
  Cera's own composer, whatever the desktop's default mail app is. **Built on the Mac (11C, seen on test VM 2,
  2026-12-30), and the same rule as GNOME's:** Cera Mail declares `mailto:` and Cera Contacts `.vcf` in their
  Info.plists (each opens in its own app, read by the core as above: a `mailto:` link's attachments and sender are
  never taken, and the composer opens with no account asked), and neither offers to be, nor sets itself as, the
  default. **Not yet on the Mac:** `.ics` and `webcal:`, which Cera Calendar declares once its Import… and Subscribe
  sheets are built (10E2), since a file handed to an app that cannot read it would only be refused; the words of a
  refused link or file (the core's reading refuses it and nothing opens).
- **Events in the system calendar** (opt-in, off by default): Settings, Sync, "Show Events in the System
  Calendar", per account and then per calendar, mirrors those events one way into the system's calendar store, so
  the desktop's own clock and widgets show them. Turning it on says plainly, before it starts: "This copies your
  decrypted events out of Cera's encrypted store into the system's calendar, where other apps on this computer can
  read them. Turn it off to remove the copies." The copies are read-only there and removed when it is turned off or
  the account signs out. **On GNOME:** Evolution Data Server, which the top bar's calendar reads. **On KDE Plasma:**
  Akonadi, which Plasma's clock reads through its events plugin (**unverified**). **On the Mac:** EventKit, a
  calendar of Cera's own in the system's store (Calendar.app, widgets, Siri). **Built on GNOME (2026-12-28):** the
  Sync page of Preferences has a "System Calendar" group: its description ("The events of the calendars
  you choose, for the top bar's clock, GNOME Calendar and other apps on this computer. They are read-only copies
  there: a change made to them in another app is not taken back, and the next change in Cera writes over it."), then
  one expanding row per account, "Show Events in the System Calendar" with the account's address, whose switch asks
  the words above (Cancel and Show Events; Cancel leaves it off) and then chooses every one of the account's
  calendars, each a switch in the row to leave out; the last one left out turns the account's switch off, and the
  account's switch off removes all its copies at once, without asking. Each calendar is a calendar of its own in
  GNOME Calendar and the top bar, in its Proton name and colour, and a change in Cera reaches it within seconds. A
  copy holds what the event shows, without its reminders (Cera's own notifications give those) and without an
  invitation the person declined. A copy changed or removed in another app is written again from Cera's store.
  Before taking out many events at once (more than 10 in one look, all of a calendar's when Cera's own copy shows
  none, or a calendar no longer the account's), Cera asks instead: a notification, "Remove Events from the System
  Calendar?", opens Preferences, where the group lists each question in words ("12 events left "Work" at once.
  Remove them from the system calendar too?") with Remove…, which saves those events in an `.ics` file in Cera's
  folder (`system-calendar/backups`) first; until then the copies stay. A computer without Evolution Data Server
  shows the rows off and says so. **Built on the Mac (MP2, 2027-01-01):** Settings, Sync, the same group, its rows and
  words the core's: its description ("The events of the calendars you choose, for Calendar, its widgets and other
  apps on this Mac, in calendars of Cera's own under On My Mac. They are copies there: a change made to them in
  another app is not taken back, and the next change in Cera writes over it."), then per account **Show Events…**,
  which asks the words above (Show Events and Cancel), asks macOS for the calendars the first time (in Cera Mail's
  name), and then chooses every calendar of the account, each a switch below to leave out, with **Stop Showing** to
  remove them all. Each copy is a calendar of its own under On My Mac in Calendar, in its Proton name and colour,
  never in iCloud or another account: a Mac with no On My Mac calendars shows the rows off and says why, and one that
  refused the calendars says where to allow them. EventKit cannot make a calendar read-only, so Calendar lets a copy
  be changed, and the next change in Cera writes over it (the description says so). The questions before many
  removals are rows of the group with Remove…, as on GNOME. Seen on test VM 2 (2027-01-01): lab account A's calendar
  under On My Mac in Calendar, its weekly series as one repeating event, gone again with Stop Showing. **Not yet:**
  Plasma.
- **Main Contacts Account, once Save Contacts In** (built on GNOME, 2026-12-30; shown only with two or more accounts;
  moved to Sync and renamed 2026-12-31, "Sync" below, Go To still finds it by its old name): Preferences, Sync, Between
  Your Accounts, one row with **The Account in Use** (the rule before: a new contact goes to the account the window is on)
  and each account by its label (one that is signed out is offered only while it is the choice, "Work (signed out)").
  With one chosen, **New Contact**, **Add to Contacts…**, **Save as New Contact**, an import and **Add to Existing
  Contact…** go to that account without asking, the form naming the account in its Account row, where it can still be
  changed; Add to Existing Contact… lists that account's contacts, and the other accounts' only when it has none (it
  held every open account's, until this). The person card, a sender's name and picture in Mail, the composer's
  suggestions and Go To's people read the chosen account's card first and the others' only where it has none; a person
  in both accounts is one row, never merged. A chosen account that is signed out falls back to The Account in Use. All
  from the store: no request (`tests/core/guard.rs`, `saving_contacts_in_one_account_asks_proton_nothing`). The rule
  and the lookup order are the core's (`cera_core::save_in`), for the Mac to follow; the main account of a bond is the
  account chosen here.
- **Contacts from the system** (opt-in, off by default; the maintainer would use it, 2026-12-26): Settings, Sync,
  "Contacts from the System", one row per address book of this computer's, each off or synced into one account (with
  one account a switch, with several a choice of Off or "Into Work"), one way, the system's address book the truth for
  what it holds: a contact added, changed or deleted there is added, changed or deleted in Proton, and a contact that is
  only in Proton is never touched. Choosing a book says first what it does: "Sync “Personal” into Proton?", "Its
  contacts are copied into your Proton account and kept in step: a contact changed or deleted in this address book is
  changed or deleted in Proton, and Cera asks first when more than a few would be deleted at once. Contacts that are only
  in Proton are never touched. Turn it off to stop; the copies then stay in Proton.", with Sync Contacts and Cancel. On the Mac the first button is
  red only where the core says its act destroys something (`Control::Button.destructive`): Sync Contacts is not, so it is drawn as an
  ordinary button (W23P2, 2027-01-02). Every other question says it the same way: the wire's `Question.destructive`
  (protocol 85, W24P1), set by the core only where the first button destroys something (Delete Forever, Delete a folder or
  label, Empty Trash, Delete a contact, a group, a calendar or a booking page, Remove an account or a backup, Restore,
  Switch to Plain Text, Undo Anyway), and drawn red by the Mac's alerts and in GNOME's destructive style; Import, Merge,
  Open in Browser, Send Anyway, Try Again and the like are ordinary buttons.
  The row's second line says where the book lives and its last sync ("On This Computer · 3 contacts added", "In step:
  120 contacts", "Syncing: 4 of 13 steps"); opened, it holds what waits for the person:
  - **More than five deletions at once** wait, the contacts still in Proton: "8 contacts were deleted from this address
    book", their names, and Delete…, which asks "Delete 8 Contacts from Proton?" ("They were deleted from “Personal”.
    Cera first saves them in a vCard file, in its own folder's system-contacts/backups, then deletes them from
    Proton.", Delete and Cancel, no default). Every deletion, a few or many, is saved first, and a line names the file.
  - **A conflict**, a contact changed in Proton since it was copied (or deleted in Proton while still in the book, or
    deleted from the book after a change in Proton): its name, what happened, and Use This Computer's or Keep Proton's.
    Until the person chooses it stays as Proton has it; Keep Proton's holds until the book's card changes again.
  - **Cards not copied**: "2 contacts not copied", each name with why (no name, no address and no organisation; Proton
    refused it, and why), tried again once the card changes.
  An address book that suddenly shows no contacts (an account signed out, a book switched off) changes nothing in
  Proton: "The address book shows no contacts, so nothing was changed in Proton". What a book's card has that is not
  the system's to say in Proton is left there: its groups (Proton's groups are Proton's), its keys, Evolution's own
  fields; a picture kept as a file on this computer (Evolution's local books keep them so) is copied as the contact's
  photo, shrunk to at most 180 pixels as the web app's is (GNOME, 2027-01-02; one the app cannot read is left out). A
  change keeps what Proton's copy has of its own (its groups, an address's pinned key and sending preferences). The
  sync runs in the background, a while after start and then as the book changes (on GNOME, Evolution Data Server says
  when: the change is synced once it has stopped for five seconds, and a book that changes all the time at most every
  half minute; where a platform cannot say, every quarter of an hour), and at once on a choice. A book that synced at an
  earlier start says "Waiting for the next sync" until its run after a start, and only a book never synced says
  "Waiting for the first sync". Quitting while it runs asks "Quit While Syncing Contacts?" ("Cera is
  still syncing contacts from this computer into Proton. The rest is synced at the next start.", Quit and Cancel).
  **On GNOME:** Evolution Data Server's address books (GNOME Contacts, Evolution, the online accounts' Google and
  CardDAV books), read only. **On KDE Plasma:** Akonadi, not built. **On the Mac:** the Contacts framework (iCloud's
  contacts among them), each container a book ("On My Mac" for the local one, which has no name of its own), in
  Settings, Sync as on GNOME, the rows and words the core's; the Mac's contacts are asked for only when the person
  presses **Show Address Books…**, the one row the group has until then, and macOS asks in Cera Mail's name; refused,
  the row says where to allow it. Built (MP, 2027-01-01), the page seen on the VM; a book synced into a lab account
  there not yet. **Built on GNOME (2026-12-28), checked on the GNOME VM the same day** (a test book
  synced into a lab account: made, changed, deleted with its backup, and emptied with nothing changed in Proton).
- **Calendars from the system** (opt-in, off by default; the rules for recurring events are
  `docs/design/system-calendars.md`, the orchestrator's choice of 2026-12-29, confirmed by the maintainer, 2027-01-01, D-0035): Settings,
  Sync, "Calendars from the System", the twin of Contacts from the System, one row per calendar of this computer's
  (Cera's own copies of the events mirror left out), each off or synced into one Proton calendar of one account, a
  choice of Off or "Into Personal" (with several accounts "Into Work · Personal") among the calendars the person may
  write to; one way, the system's calendar the truth for what it holds: an event added, changed or deleted there is
  added, changed or deleted in Proton, and an event that is only in Proton is never touched. Choosing a calendar says
  first what it does: "Sync “Birthdays” into Proton?", "Its events are copied into your Proton calendar “Personal”
  (with several accounts "“Personal” of Work") and kept in step: an event changed or deleted in this calendar is changed or deleted in Proton, and Cera asks first when
  more than a few would be deleted at once. A change made in Proton is kept until you choose. Events that are only in
  Proton are never touched. Turn it off to stop; the copies then stay in Proton.", with Sync Events and Cancel (Cancel
  puts the choice back). The choice shows on its button cut short with an ellipsis, so the calendar's name keeps its
  room, and whole in its list. The row's second line says where the calendar lives and its last sync ("On This
  Computer · 26 events added", "In step: 2,000 events", "6 deletions wait for you", "1 to choose", "Waiting for the
  next sync" after a start), and while a run goes its progress ("Syncing: 12 of 211 steps"), moving as each request is
  answered, so a first run over a large calendar is a few minutes of steady progress with the windows free; opened, it
  holds what waits for the person:
  - **More than five deletions at once** (an event, or an occurrence of a repeating one, each counts) wait, the events
    still in Proton: "8 events or occurrences were deleted from this calendar", their names, and Delete…, which asks
    "Delete 8 Events from Proton?" ("They were deleted from “Work”. Cera first saves them in an iCalendar file, in its
    own folder's system-calendars/backups, then deletes them from Proton.", Delete and Cancel). Whatever is replaced
    or deleted in Proton, a few or many, is saved first, and a line names the file.
  - **A conflict**, for a whole repeating event: changed in Proton since it was copied (any of its occurrences), deleted
    in Proton while still in this calendar, or deleted from this calendar after a change in Proton; its name, what
    happened and, for a repeating event, which parts ("Changed in Proton since it was copied: the occurrence of 18
    January 2027"), and Use This Computer's or Keep Proton's. Until the person chooses it stays as Proton has it; Keep Proton's holds until the
    system's event changes again.
  - **Events not copied in full**: "2 events not copied in full", each name with why (a rule Proton cannot keep, extra
    dates, a reminder Proton cannot keep, an unreadable part; Proton refused it, and why), tried again once the event
    changes.
  A calendar that suddenly shows no events, or cannot be read, changes nothing in Proton. A repeating event's
  occurrence deleted on the system becomes one of Proton's exceptions; "this and following" changed on the system is
  shown as Proton splits a series. Reminders Proton can keep come along as its notifications; the organizer and the
  attendees are left out, so a copy is never an invitation. The sync runs in the background, a while after start and
  then as the calendar changes (on GNOME, Evolution Data Server says when: the change is synced once it has stopped for
  five seconds, and a calendar that changes all the time at most every half minute; where a platform cannot say, every
  quarter of an hour), and at once on a choice; quitting while it runs asks "Quit While Syncing Calendars?"
  ("Cera is still syncing calendars from this computer into Proton. The rest is synced at the next start.", Quit and
  Cancel; with contacts syncing too, the contacts' words). **On GNOME:** Evolution Data Server's calendars (GNOME
  Calendar, Evolution, the online accounts' Google and CalDAV calendars), read only. **On KDE Plasma:** Akonadi, not
  built. **On the Mac:** EventKit (Calendar's On My Mac, iCloud's and the accounts' calendars, Cera's own copies left
  out), read only, in Settings, Sync as on GNOME, the rows and words the core's: the Mac's calendars are asked for only
  when the person presses **Show Calendars…** (or turns on Events in the System Calendar), and macOS asks in Cera
  Mail's name; refused, the row says where to allow it. Each calendar is a row, "Off" with **Sync Into** listing each
  account's Proton calendars (each asking the words above), and once chosen "Into Personal" with its line and **Stop
  Syncing**. An occurrence deleted in Calendar leaves no trace in EventKit, so Cera finds it by the rule: an
  occurrence the rule gives that Calendar no longer lists is one of Proton's exceptions. Built (MP2, 2027-01-01), seen
  on test VM 2 the same day (a test calendar synced into lab account A: made, an event renamed and an occurrence
  deleted, then emptied with nothing changed in Proton and the row saying so).
  **Not yet on the Mac:** "Quit While Syncing Calendars?" (nor the contacts' on the Mac), since Quit Cera is the menu
  bar item's and asks nothing yet. **Built on GNOME (2026-12-29), checked on the GNOME VM the same day** (a
  test calendar synced into a lab account: made with its reminder and moved occurrence, changed, an occurrence and an
  event deleted with their backup, six deletions held until Delete…, a change in Proton held as a conflict and Use This
  Computer's).
- **Calendars and contacts for other apps** (opt-in per account, off by default; the maintainer, 2026-12-28): a
  local CalDAV and CardDAV server, so an app on this computer that cannot speak to Proton (Thunderbird, Evolution, a
  DAV client of the person's own) reads and changes the account's calendars and contacts through Cera, as Proton
  Bridge serves mail. Preferences, Sync, With Other Apps on This Computer has a group "Serve to Other Apps" for each
  account (with several accounts its switch names the account; moved there from the account's page, 2026-12-31): its description ("Thunderbird, Evolution and other apps on this computer can read
  and change this account's calendars and contacts through Cera. Only apps on this computer can reach it, with this
  username and password."), then "Serve to Other Apps", a switch, off. Turned on, the rows below it show: **Server**,
  the URL to give the app (`http://localhost:8232/dav/`: the first start takes the first free port from 8232 and keeps
it from then on; while another program holds it, the row says "Another program holds port 8232, which apps set up for
Cera use, and may be taking their username and password: make a new password. Once the program has let go of the
port, turn this off and on again." and Cera serves nowhere else; "Starting…" while it starts), **Username**
  and **Password** (hidden as dots in its groups of four until the eye button shows it), each with a copy button that
  says so in a toast, and **New Password…**, which asks "Make a New Password?" ("Apps signed in with the old password
  stop reaching this account until they are given the new one.", New Password and Cancel, no default). The username
  and password are made once, kept in the keyring, and are the same each time the page is opened; signing the account
  out forgets them. The app is given the URL, or the server's address alone (its `.well-known` names lead on), and
  finds every calendar of the account, in its Proton name and colour, and the account's contacts as one address book.
  What it changes reaches Proton as the same change made in Cera would, and what it reads costs Proton nothing.
  What Proton cannot keep is refused with the reason the app shows (an event with guests: "Guests are invited in Cera,
  which mails them"; a to-do; a card that changes its groups), never dropped in silence; a subscribed or holiday
  calendar is read-only there, and so is an event with guests or an invitation, whose change or deletion is refused
  ("An event with guests, or an invitation, is changed or deleted in Cera, which mails its guests") since Cera would
  mail its guests. An app that writes too much at once is asked to wait a moment ("Too many changes from other apps at
  once; Cera takes them again shortly"). Only apps on this computer reach it: it listens on the loopback interface alone and a
  web page cannot use it. **On GNOME:** built (2026-12-29; tested against the fake Proton with requests as Thunderbird,
  Evolution and DAVx5 send them). **On the Mac:** the same server, run by the core process, in Settings,
  Sync, the same rows: Server and Username with Copy and the text below, Password with Copy alone (never drawn: there
  is no eye button), New Password…. Calendar takes it as an Other CalDAV Account (Advanced: the username, the
  password, `localhost`, `/dav/`, the port, SSL off), which the server answers by Digest, the only way macOS's client
  sends a password over http. Built (MP, 2027-01-01), checked on the VM: Calendar listed a lab account's calendars and
  events. Apple's Contacts refuses a CardDAV server over plain http (W24P1, 2027-01-02).
  **Use SSL** (to be built, both platforms; the maintainer, 2027-01-02, D-0134: "it should be added so it’s working, but the user needs to explicitly understand that a certificate will be created locally, and added and trusted in the keychain, and tell the user that this is not recommended unless they know what this means. disabling the option should remove it again. it should auto add it, but the user will be prompted for their password to make it work. it should be an option to add SSL, and the user should know on the mac that calendar requires it. on gnome the same applies to creating and trusting the certificate. the user should only supply the password."): a switch
  under the server's rows, off by default. On the Mac its line says Apple's Contacts needs it. Turning it on first says
  plainly what happens: Cera creates a certificate on this computer, adds it to the system's keychain (the Mac's
  Keychain; GNOME's system trust store) and trusts it for this server, and this is not recommended unless the person
  knows what that means; on confirming, Cera does it all itself, the person only typing their password when the system
  asks, and the server then speaks https on the same port (the Server row's URL changing to `https://`). Turning it
  off removes the certificate and its trust again. Flatpak impact: the host's trust store is outside the sandbox and
  has no portal, so in the Flatpak the switch is dimmed and its line says Use SSL needs Cera outside the sandbox,
  pointing to that version for those who want it; no sandbox escape (the maintainer, 2027-01-02, D-0138: "the flatpack
  version should disable the function and point to the non sandboxed version if this features is something they wish
  to use").
- **Sync** (Preferences' page, built on GNOME 2026-12-31 as package S3; the maintainer chose the plain page over a
  guided one, 2026-12-31: "It's well enough explained"; the design pass's prototype of both is in the history, commit
  df9427c3; checked on the VM the same day with both lab accounts: the page, the preview, a bond made through it, the
  progress, a contact added outside Cera moved, turning off with the copies removed, the backups removed). One page for everything that moves data between places, **by direction**, each group shown
  only where it applies and a line or two above it saying what it does (never a long block; where more is needed, a
  small drawing). It comes last among the apps' pages, after Mail and Calendar; the Contacts page it replaces was
  left with nothing once Save Contacts In and Contacts from the System moved here, so there is none. A Contacts
  window asks Preferences at this page. Nothing else in Preferences grows to explain itself (maintainer, 2026-12-30).
  - **Privacy** (approved 2026-12-30): copying private contacts into a company account is the person's choice and
    responsibility; the preview says where they go, plainly, and nothing more.
  - **Between Your Accounts** (two accounts or more; "One of your accounts is the main one: new contacts are saved
    there and its cards are read first. The others can hold a copy of its contacts, for their own web interface."):
    **Main Contacts Account** (the row Save Contacts In was: The Account in Use, or an account by its label), and under
    it **a drawing** of the accounts as boxes: the main account ("main · 400 contacts"), a one-way arrow ("each change,
    one way"), and each follower with "copies" and "400 of Private's, kept for its web interface"; with no copy on, no
    arrow and "nothing moves between them", the follower's box saying "its own 12 contacts". **Copy Contacts To**
    ("A change to a contact in Private reaches Work. Never the other way: Work's copies are Cera's, not yours to
    edit."): a switch per account (it only shows the state; the row is what is activated, by a click, Enter or Space,
    and asks the question, since a switch that put itself back inside its own change signal looped GTK on the VM), its second line the progress as the core says it ("Copied 120 of 400", "In step: 400
    contacts") with a bar while the first copy goes, and under it, when they apply, "1 contact added in Work outside
    Cera" with **Move to Private** and **Delete** (Delete asks first, a backup written before), "2 copies were changed
    in Work outside Cera" and what Proton refused. After the switches, while any is on: **When a Contact Is Added
    Outside Cera** (Ask, Move to Private, Delete) and **Copy Encryption Keys Too** (a switch, off). **Backups**, when
    there are any: a row for each account's file ("Work: 12 contacts", its time) with **Restore…** (waiting, with
    why, while that account follows) and **Remove**, each asking first, and the folder they are in said.
  - **The preview is the confirm step, a real `AdwAlertDialog`** ("Copy Private's Contacts to Work?"), drawn from the
    stores with no request: the drawing, then "Private → Work" ("Cera's copies follow Private"), "Private's 400
    contacts are copied to Work" (and "30 of them there already by address"), "Private and Work are backed up first,
    every contact with its picture" (and how many pictures and details are fetched for it), **how long it takes** ("Takes
    about an hour and a half", "Five contacts a minute, nearest first. You will not see it: Cera shows Private's list";
    from the pace, `Preview::pace_title`), and, when the follower has contacts of its own, "Work has 12 contacts of its
    own" with **Bring Them Into Private** (the default) or **Delete Them from Work**, what each does under it. Taking the
    side with few contacts as the main one is called out above the drawing ("Private has 20 contacts and Work has
    400. Did you mean Work as the main account?"). Buttons: Cancel and **Back Up and Copy**, no default, so Return
    answers nothing; the switch goes on only after the backups are written and the bond made, the row saying "Backing
    up…" meanwhile. Turning a switch off asks too: "Turn Off Copy Contacts To for Work?", with **Keep Them as
    Ordinary Cards**, **Remove the Copies** and Cancel.
  - **What the page watches.** It reads the stores again every few seconds while a copy goes on, and slowly otherwise
    (no request). Where the bond records a main account other than Main Contacts Account now (Save Contacts In
    changed), the account's row says so ("Its copies follow Business, not Private. Turn this off to remove or keep
    them") and the switch is the way out; the copies do not follow the new main account in silence. An account that
    holds Cera's copies of another account's contacts is picked up by itself on any computer, with nothing for the
    person to do: the bond is made as the copies name it, the copies found again with nothing written (the maintainer,
    2027-01-02, D-0152: "it should just automatically pickup that it's a copy repo from another account, and be
    automatically configured for it"). Turning it off removes the copies or keeps them as the account's own cards,
    no longer Cera's copies, so the stop holds on every computer (D-0155).
  - **With Other Apps on This Computer** ("Calendars and contacts that other apps here can read, or that Cera reads from
    them. The arrow says which way each goes."): **Show Events in the System Calendar** (Cera → System), **Calendars
    from the System** and **Contacts from the System** (System → Proton), **Serve to Other Apps**, per account (both
    ways), each with its tag at the end of its heading, on the title's line (never inside the line of words under it),
    and each as it was described above. GNOME only for now. **A setting of each account is one section with a row for
    each account inside it, never a section for each account** (maintainer, 2027-01-01, built as FP): Serve to Other
    Apps is one heading with its line once, and under it a row for each account (its name under the switch where there
    are several) that opens, while on, to the server's URL, the username, the password (copy buttons, shown or hidden)
    and New Password…; Show Events in the System Calendar, Calendars from the System and Contacts from the System are
    one section each as they were, a row for each account or book. The Mac's Settings draws the core's rows, one switch
    row with a slot for each account and, for each account turned on, its own group of credentials.
  - **On the Mac** (MG3): Settings' Sync page is the same page from the same words (`cera_core::contacts::bond::page`,
    `say`): Main Contacts Account, Copy Contacts To with a row for each account (its line, and **Turn On…** or **Turn
    Off…**), what was added outside Cera with **Move to Private** and **Delete** (asking first), the options while a
    copy is on, **Backups** with **Restore…** (waiting, with why, while that account follows) and **Remove**, and what
    the last act said ("Just Now") for two minutes. The preview and the question turning off asks are **sheets** over
    the window, not alerts: the preview is the same confirm step (its lines, the one choice about the follower's own
    contacts, **Back Up and Copy**, and **Cancel** leaving it, none the default), Turn Off's has **Keep Them as
    Ordinary Cards** and **Remove the Copies**. The acts run in the core process, so the window is free meanwhile and the
    row says "Backing up Private and Work, with their pictures…" or "Turning off…"; the page reads the stores again every
    three seconds while they do. The drawing of the accounts as boxes is GNOME's; the Mac says the same in the rows'
    lines. The system's calendar, calendars and contacts and the server for other apps are MP's. Flatpak impact: none
    (the backups are files in the app's data folder).
- **Later: the rest of syncing with the system's own.** Contacts out from Proton into the system's address book, and
  calendars out from Proton into the system's, each in Settings beside the above, off by default, saying what leaves
  Cera's encrypted store as the events mirror does. Two-way follows only if a change made in the system's store can be
  sent to Proton as the person's own action.

## Settings and Preferences

One set of settings, laid out each platform's way. A Proton setting says so and is written to Proton.

**On the Mac, laid out like macOS's System Settings:** a sidebar of pages on the left and the page on the right, not a
toolbar of tabs, for a modern look and the same shape as on Linux (the maintainer, 2027-01-01, D-0050: "a layout for
the setings that look like the mac settings panel (for the OS, not apps), as that looks much more modern", and "on
the settings. A."). Built in the Mac revamp (D-0049).

**A search field at the top of the sidebar, on both platforms** (the maintainer, 2027-01-01, D-0059: "Yes. Go to also
stays. They are complimentary for different purposes and scope."): as System Settings has on the Mac, it filters the
pages and their rows by their words, the core's catalog of titles (`cera_core::settings_rows`), so both platforms find
the same. Go To keeps its settings rows as they are: Settings' field searches the settings alone, Go To the whole app.
Flatpak impact: none. **Built (FF, 2027-01-01), on both platforms from one filter** (`cera_core::settings_rows::find`;
the Mac's through the wire's `SettingsSearch` view; docs/design/mac-revamp.md, "Settings"):
- **The field** at the sidebar's top, "Search Settings" on the Mac (SwiftUI's sidebar search field, as System
  Settings') and "Search Preferences" on GNOME (under the sidebar's header bar); ⌘F and Ctrl+F put the focus in it.
- **What it finds:** a page whose title matches, first (its icon and title), then each setting by how well the words
  match its title, its keywords, its group or its page's title (Go To's tiers; "reading" finds Reading's rows,
  "privacy" the Privacy and Security page and its rows), the catalog's order among equals; each setting's row has its
  page's icon, its title and where it is under it in the dim text, Go To's second line ("Mail · Reading"; an account's
  own "Accounts · Work · Blocked Senders", one row per account, so two accounts' rows differ). **No Results** with "No
  setting matches “…”." where nothing does. Every setting the field finds is one of Go To's rows.
- **Choosing:** the first result is selected as the results come, so the list says what Return opens (Go To's test);
  Return or a click opens its page beside the results and brings the row into view, as Go To's result does (GNOME
  lights it for two seconds, as Go To's); the results stay, so another result is one more click. On GNOME Down moves
  from the field into the results. Clearing the field brings the pages back; Escape in it clears it (GNOME's Escape in
  an empty field closes the window, as the window's Escape always has).
- **VoiceOver:** each result is one element, its title and place; on the Mac every switch, choice and stepper in
  Settings is named by its setting, and by the setting and the account where a row has one per account ("Undo Send,
  Work"), since the account's row alone says only the account (checked on test VM 2, FF, 2027-01-01, with the focus
  rings Tab moves).

| Group | Settings |
|---|---|
| Accounts | Per account: display name, address, plan and storage, its label and optional tint, addresses with the default and each one's signature, Auto-Reply (Proton's; a notice in Mail while on), Filters (Proton's; made with the web app's builder or written in Sieve), Folders and Labels (Proton's), Blocked Senders (its own page behind Mail Rules), Security (opens Proton's page), Sign Out… |
| General | Open at Login · Run in Background (GNOME) / Keep Running in the Background (Mac: the core process with every app quit) · Show in Top Bar or Menu Bar · Unread count (Inbox Only, All Unread, None) · the window to open at launch · Get Beta Versions (the Mac's, with Sparkle) · Open Meet Links In (under Proton Meet: Default Browser, Cera (Beta), Proton Meet; "Proton Meet in Cera") · Echo Cancellation and Noise Suppression (under Proton Meet, both on; on GNOME AEC3, on the Mac macOS's voice processing, with RNNoise for noise on both) |
| Appearance | Style (Follow System, Light, Dark; maintainer, 2026-12-29) · Colours (Soft, Vivid; Cera's own, Soft; maintainer, 2026-12-29: "both") · App Icon: a look for the light style and one for the dark, each any of the eighteen, and the seal's wax, for the three launchers at once ("The icon"); not in a Flatpak |
| Notifications | New mail per account (Inbox Only, Inbox and Chosen Folders, None) · Reminders · Invitations |
| Reading | Conversation mode (Proton's) · Show Newest Message at the Top · Show Sender Images (Proton's) · Categories (Proton's) · Mark Messages as Read (When Opened, After 3 Seconds, the default since 2026-12-29 so a message passed over with the arrow keys stays unread, or Manually; an earlier After 2 Seconds reads as After 3, a kept When Opened stays) · After Archiving or Deleting (Next Message, Previous Message, Back to the List) · Message Backgrounds (Automatic, Every Message Light, Every Message Dark: Standard on each message's switcher, "Message backgrounds") |
| List | List Density (Comfortable, Compact, Relaxed) · Hover Actions (the switch, and up to three of Mark as Read or Unread, Star, Snooze, Move to…, Archive, Trash, Spam; "The list") |
| Composing | Default reply (Reply, Reply All) · Reply in a New Window · Signature in Replies and Forwards (Cera's, on) · Undo-send delay (Proton's) · Sign Messages to Outside Recipients, Attach Public Key and Format for New Messages (Proton's) |
| Calendar | Default calendar per account · Week starts on (Proton's, else the system's) · Days per week · Day starts and ends · Show Week Numbers (Proton's) · Show and Hide Calendars on Every Device (Cera's, off; maintainer, 2026-12-27) · Secondary time zone (Proton's) · Time zones per event · Show Declined Events (Cera's, off: Proton keeps none) · Add invitations automatically and Add Proton Meet links automatically (Proton's) |
| Sync | Between Your Accounts: Main Contacts Account (Cera's, with two or more accounts: The Account in Use, or one account) · Copy Contacts To (a switch per other account, its progress, what happened outside Cera) · When a Contact Is Added Outside Cera (Ask) · Copy Encryption Keys Too (off) · Backups. With Other Apps on This Computer: Show Events in the System Calendar (per account and calendar, off; Cera → System) · Calendars from the System (per calendar: off, or synced into one Proton calendar of one account; System → Proton) · Contacts from the System (per address book: off, or synced into one account; System → Proton) · Serve to Other Apps (per account, off: the server's URL, the username and password, New Password…; both ways) |
| Privacy | Load Remote Content (Ask, or through Proton's proxy; Proton's) · Embedded images (Proton's) · Block Email Trackers (Proton's) · Ask Before Opening Links (Only When Suspicious, Always; Cera's own, as Proton's Confirm Links is not followed, "Links") · Collect Usage Diagnostics (Proton's) · Forget What Go To Has Learned · Search Message Content (per account, on by default; the local encrypted index: progress, Pause and Resume, size; off deletes it) · Pictures From Gravatar and Libravatar (Sender Pictures; off by default, the maintainer's decision, 2026-12-29; off removes what was fetched; "Sender pictures") · Website Icons (Sender Pictures; on by default, the maintainer's decision, 2026-12-29; off asks no website and removes what was kept; "Sender pictures") · Spotlight (Mac). No lock of Cera's own: the screen lock is enough, as Proton's own app has none (the maintainer, 2027-01-01, D-0025: "cera has no lock function and neither does protons own app. the screen lock is enough") |
| Shortcuts Outside Cera | GNOME: a row per action (Go To, New Message, New Event, New Contact, Mail, Calendar, Contacts), each the desktop's key or "Not Set" with Set… or Change…, Go To suggesting Super+K; each action's command with Copy, and the steps on GNOME and KDE Plasma ("Go To from anywhere") |
| AI Agents | The family's MCP page: Allow AI Agents, off until switched on; while on, the accounts an agent sees (a switch each, all off at first), the command that adds Cera to an agent with Copy, and how many agents are connected |

Settings the system already has are left out: sounds and banners (System Settings on the Mac; GNOME Settings' per-app
switch on GNOME, which a line points to); the default mail and calendar app on GNOME (GNOME Settings, Default Apps).
- **On GNOME:** a window with a sidebar of pages (Vox Nubis, Verso), **in the order a person looks for them
  (maintainer, 2026-12-29)**: who, then the app as a whole, then each app in the windows' order, then trust, then the
  advanced: Accounts, General, Appearance (Style, Colours and App Icon), Notifications, Mail, Calendar, Sync,
  Privacy and Security, Shortcuts Outside Cera ("Go To from anywhere"), AI Agents; Ctrl+,. The sidebar leaves a little
  space between the groups, as GNOME's Settings does (a separator above the first page of each): Accounts and General |
  Appearance and Notifications | Mail, Calendar and Sync | Privacy and Security | Shortcuts Outside Cera and AI
  Agents (`cera_core::settings_rows::Page`). Appearance and Notifications, which nearly everyone changes, come above the
  apps' pages. An account's
  signature and a filter edit in `AdwPreferencesDialog`s.
- **On the Mac:** the `Settings` scene, in each of the three apps over the same settings, each setting's title and
  group the core's catalog as on GNOME; ⌘,; Default Email App (Mail's), the attachments' Downloads folder and App Icon
  in General. Which pages its tabs are waits for the maintainer (`docs/design/mac-process-model.md`, decision 6): Mail's
  tabs as first drawn, in the order of GNOME's sidebar (Accounts, General, Appearance, Notifications, Reading,
  Composing, Filters, Calendar, Contacts, Privacy, AI Agents, Filters as Mail's Rules pane; Appearance and Contacts
  are the family's own pages, with Contacts from the System in Contacts), or, recommended, GNOME's pages by name and
  in GNOME's order, Accounts first. **Built (9A, 2026-12-30):** GNOME's pages by name and order as tabs (Accounts,
  General, Appearance, Notifications, Mail, Calendar, Privacy and Security, AI Agents; Notifications holds Calendar
  Reminders and New Invitations, and New Mail per account waits), drawn from the core's rows (`View::Settings`: `cera_core::settings_page`), one window of each app
  over the same settings, applied at once with no Apply; a Proton setting says "Your setting in Proton, the same on
  every device" under its row and, with two accounts or more, has one control for each; Sign Out… asks with no default
  button, Return never answers it. **Built (MG2, 2027-01-01):** Secondary Time Zone (a button that opens Go To's zone
  picker over the window, Enter chooses), Default Calendar (a choice among the account's calendars), Forget What Go To
  Has Learned (asks first, no default button), Go To's Settings… and its setting rows (the window opens at the page
  and scrolls to the row), and on an account's page Auto-Reply…, Filters…, Blocked Senders… and Signatures…, each a
  sheet over the window with Back and Done and the core's words for anything it refuses (no name, no action, a Sieve
  script's problems by line); a filter is a row with its switch and a More menu (Edit, Move Up, Move Down, Apply to
  Existing Mail… and Delete… asking first); Save closes the form where Proton took it. **Built (FM3, 2027-01-01),
  laid out like System Settings (D-0050):** one window 715 by 600 points, as System Settings is, not resized (HIG,
  Settings: the window fits its pane), its pages scrolling; the pages in a sidebar, each with a coloured tile, in GNOME's runs with a space between them (the core gives
  each page head its run), the page's title in the toolbar; each app opens at its own page (Mail's at Mail, Calendar's
  at Calendar, Contacts' at Sync), Go To at the setting's row. Accounts is a list of the accounts, each with its
  address or "must sign in again", and Add Account… under it; an account opens its own page, with Back in the toolbar
  and ⌘[, where its Mail Rules (Auto-Reply, Filters, Blocked Senders, Signatures, Folders and Labels) open in place as
  one more page, and an edit (a filter, a signature) is a sheet over it sized to its form. Each setting's line is
  under its title, its switch or menu on the right; with two accounts or more, one control per account, indented under
  the setting. Scrolling to a row does not move with Reduce Motion on. The menu bar item's switches and the test
  notification row went: Settings holds every setting.
- **Built on GNOME (2026-12-27):** Preferences… in the main menu, Go To and Ctrl+comma open one window, raised
  when asked for again; Escape closes it. **It comes up over the window it was asked from, at that window's page,
  never raising another (maintainer, 2026-12-29):** from Calendar over Calendar at Calendar's page, from Mail over
  Mail at Mail's, from Contacts over Contacts at Sync; a setting found by Go To at its own row. One already open comes to the
  front over the window asking, on the page it shows. Asked from outside the windows (the top bar's menu, Go To from
  anywhere, a notification) it is a window of its own at its first page. It is built on the accounts the core has
  open, not on the Mail window, so no Mail window shows for it; only Add Account… and Sign In Again…, which are done
  in the Mail window, bring Mail up. Its sidebar shows the pages that hold something built,
  so a page waiting for its feature is left out until then: **Accounts** (each account kept with its label and display name and its
  own picture (The Contacts window, "The account's picture"), one that must sign
  in again marked so, and Add Account… alone: each account's Blocked Senders is on that account's own page, in Mail
  Rules; an account opens its own page, "Accounts, built on GNOME (2026-12-28)" below), **Mail**
  (Reading and Composing), **Calendar**, **Sync** (built 2026-12-31, "Sync" above: Main Contacts Account, Copy Contacts To
  and its backups, and the system's calendars and contacts and the server for other apps; with no account open the page says to add one) and **Privacy and Security**. **Calendar** (built 2026-12-27; the system calendar's rows moved to Sync, 2026-12-31) holds, in View:
  Week Starts On (Proton's: System Default, Monday, Saturday or Sunday, the days Proton's SDK knows; `core/v4/settings/
  weekstart`), Days per Week (Cera's own: 7, or 5 for Monday to Friday whatever day weeks start on), Day Starts and Day
  Ends (Cera's own, whole hours: the grid opens scrolled to the start and tints the hours outside; one moved past the
  other takes it along), Show Week Numbers (Proton's) and Show Declined Events (Cera's own); in Time Zone, Show a
  Secondary Time Zone and Secondary Time Zone (Proton's, chosen in the time zone picker; the zone the computer is in is taken the first time the ruler
  is turned on, as the web calendar's toggle does); in Calendars, Default Calendar (Proton's: among the calendars the
  person may write to) and Show and Hide Calendars on Every Device (Cera's own, off); in Invitations, Add Invitations
  Automatically (Proton's `AutoImportInvite`: Proton adds an invitation to the calendar marked pending) and Add Proton
  Meet Links Automatically (Proton's `AutoAddConferenceLink`, which Cera follows as Proton's other apps do: a new
  event with invitees gets a Proton Meet link when saved). Each of Proton's is each account's own, as
  Show Week Numbers is. A change at Proton reaches the open Calendar window at once. Go To finds each by name. System Calendar and Calendars from the System are on Sync. General holds Run in Background and Show in
  Top Bar (Cera's own; the Tray rows), Open at Login, Unread Count and Colour Icon; Notifications holds what
  "Notifications" above says (built 2026-12-27). A plain start opens the windows open at quit, else Mail ("The three
  windows"); there is no Window at Launch (gone 2027-01-01, a kept value ignored); **Appearance** holds **Style** and App Icon ("The icon", built 2026-12-28; App
  Icon is left out of a Flatpak, which shows Style alone). **Style** (built 2026-12-29, maintainer, 2026-12-29) is
  Follow System, Light or Dark, three small pictures of a window side by side with their names under them, as GNOME's
  Settings and apps (Text Editor's style switcher) offer it: Follow System is a light window with its lower right half
  dark, the one chosen outlined in the accent colour. A choice applies to every window at once, with no Apply, and a
  start takes it before its first window shows (libadwaita's colour scheme). A message's Standard background follows
  the style shown, as it follows the desktop's. Cera's own, kept on this computer. **Colours** (built 2026-12-29) is
  **Soft** or **Vivid**, two small pictures of three events side by side with their names under them, each drawn as the grid's tile is
  (its title a heavier line over its time, shorter and lighter, dimmed in Soft only; 2026-12-30), the one chosen
  outlined as Style's is; Soft is the default. It applies to every open window at once ("The calendar's colours");
  Cera's own, kept on this computer, and found by Go To as "colours", "vivid" or "bright colours". **AI Agents** (built 2026-12-28)
  holds, in Access, Allow AI Agents (Cera's own, off until switched on), under a line saying what an agent may do
  there (read the chosen accounts' mail, calendars and contacts as Cera holds them, and look at Cera's windows;
  nothing sent, moved, deleted or changed; nothing listening on the network). Turned on, Cera serves agents at once
  (ARCHITECTURE.md, "Cera for AI agents"), and two groups show under it: **Accounts an Agent Sees**, a plain switch
  per signed-in account by its label, all off at first (the orchestrator's choice, 2026-12-28, pending the
  maintainer: an account's mail is not handed to an agent until the person says so for that account), with a line
  that a picture of Cera's windows is offered only while every account is on; and **Connecting an Agent**, the
  command an agent starts (`cera --mcp`, the Flatpak's `flatpak run dev.hviid.Cera --mcp`, a build of one's own its
  own path), selectable, with a Copy button, and Agents Connected, the count as agents come and go. Turned off, the
  groups hide and every agent's connection ends. An account signed out and in again starts unseen. Each row's second line says
  what it means. Cera's own settings: Run in Background; Show in
  Top Bar; Show Newest
  Message at the Top; After Archiving or Deleting; Mark Messages as Read; Message Backgrounds; Default
  Reply; Reply in a New Window; Ask Before Opening Links; Forget What Go To Has Learned (Forget…, asking first: Go
  To, Move to… and Label As… list their rows as on the first run, in Mail, Calendar and Contacts alike: the windows share one copy of what was learned). A change shows at once: the conversation shown
  opens again in its new order or colours, the Reply button takes its new default, and the rest applies the next
  time it is used. **Proton's settings** follow in the same groups, each read from the account's store as the window
  opens and written to Proton as it changes, Proton's answer kept: Group Messages into Conversations and Show Sender
  Images (Reading), Undo Send (Off, 5, 10 or 20 seconds), Sign Messages to Outside Recipients, Attach Public Key
  and Format for New Messages (Rich Text, Plain Text; Proton's draft type) (Composing), Load Remote Content, Load Embedded Images and Block Email Trackers (Privacy and Security, Messages),
  Collect Usage Diagnostics (Privacy and Security, Proton) and Show Week Numbers (Calendar, View; the Calendar window
  follows a change at once). With one account a row says "Saved in your Proton
  account, the same on every device"; with two or more it opens to one row per account, named by the account's
  label, its second line saying each account's value ("On for every account", "On for Work, off for Private"), so
  none speaks as if there were one account (decided by the coordinator's agent, 2026-12-27, for the maintainer to
  confirm; Vox Nubis instead keeps one value for all and writes it to every account). Proton refusing a change puts
  the row back and a toast says why. The Mail window follows at once: the lists in the other mode, the pictures drawn
  again, the conversation shown loading what it now may. Categories waits for the Inbox's switcher (a switch with
  nothing to show in Cera yet). **List** (built 2026-12-28) holds List Density and Hover Actions: the switch for the whole feature and, under it, a switch for each action in the order the buttons show in, at most three on. **Search Message Content** (Privacy and Security,
  Message Content; built 2026-12-28) is on for every account by default (maintainer, 2026-12-28), with what Cera does
  under it ("Cera keeps a copy of your messages on this computer so search can find their content. Turn this off to
  delete it."), one switch with one account and one per account with two or more, as Proton's settings are, the row
  over them then saying each account's under the words ("On for every account", "On for Work, off for Private"); it is
  Cera's own, kept in the account's store. Under a switch that is on, a row says how far the download is in the web
  app's words ("Downloading messages: 4,210 of 10,000", "About 13 minutes left"), then "Every message is searchable",
  "New mail is added as it comes" and the index's size; Pause stops the download until Resume or Cera's next start,
  and the row says why one waits (offline, a metered connection or Power Saver, no window open). Turning it off asks
  first ("Delete the Index?", Delete Index or Cancel, no default) and deletes the index. **Go To finds every setting the window shows** by
  its name and a few words people use for it ("trackers", "telemetry", "oldest"), as a row of kind Setting whose
  second line says where it is ("Mail · Reading", and "· Proton" for one of Proton's); Enter opens Preferences on its
  page, the row scrolled to, focused and lit in the accent colour for two seconds, a per-account row opened, and
  changes nothing. Checked on the GNOME VM with both lab accounts (2026-12-27). Get Beta Versions is the Mac's alone, with Sparkle: GNOME chooses its channel by what it installs
  (`cera@beta` or the stable cask, later a release's Flatpak), as Vox Nubis's does.
- **Sign Out…** asks with no default button: "Sign out of jane@proton.me? Its mail, drafts not yet saved to Proton,
  and its keys leave this computer."
- **Accounts, built on GNOME (2026-12-28):** an account's page is an `AdwPreferencesDialog` over Preferences, titled with
  the account's label: the account's own picture at the top, centred (The Contacts window, "The account's picture"; signed-in
  accounts only), with **Choose Picture…** and, once one is chosen, **Remove Picture** under it ("Picture chosen",
  "Picture removed" as toasts), then **Name** (an entry with an apply button; Return applies; a taken or too long name says so and is
  not kept) and **Tint** (None and six colours), **Display Name** and **Address** as Proton has them; **Signatures**,
  one row per address the account sends from with the first line of its signature, opening a page with the lines to
  write and Save (enabled once something changed; Proton answers, the SDK's store follows at once, and the next draft
  carries it); a signature with more in it than lines (a link, a picture, styling written on Proton's page) is not
  edited here: the page says so and offers Edit on Proton…; **Security** (Password and Two-Factor Authentication…,
  Recovery Methods…), each row ending in the external-link icon, opening Proton's page in the browser with a toast
  "Opened in your browser" (the password and every second factor stay with Proton); and **Sign Out…** last, asking
  first as above, no default button, Escape and Cancel leaving the account signed in. Signing out closes Preferences,
  tells the windows (the account's rows leave the merged lists, its open messages are closed as for an account Proton
  signs out, with a toast naming it), ends the account's session at Proton and takes its mail and keys off the
  computer; with no account left the window shows the sign-in page. If a window will not let go of the account in ten
  seconds, nothing is signed out and a toast says so. An account Proton has signed out has the same page with **Sign
  In Again…** and **Remove from This Computer…** (asking first) in place of Signatures, Mail Rules, Security and Sign
  Out…. **Plan and Storage** (built 2026-12-28), after Name, Tint, Display Name and Address: Plan, **Free** or **Paid**, and Storage, "1.2
  GB of 5 GB used" with a bar, read-only, "Kept in your Proton account.", from the SDK's store, which the event loop
  keeps current, so the page asks Proton nothing; the plan's own name is a request of Proton's payments service that
  Cera does not make for a line of words. **Flatpak impact:** none: the
  names sit in the app's data folder, the signature and the rules are requests to Proton, and Proton's pages open
  through the same OpenURI portal as the sign-in page (`gtk::UriLauncher`); no permission is added."
- **Mail Rules, built on GNOME (2026-12-28):** a group on the account's page, after Signatures, "Kept in your Proton
  account, the same on every device.", with four rows, each opening a page over the account's:
  - **Auto-Reply** (its second line On or Off once read): the web app's form. Auto-Reply, a switch; on a free plan a
    line says "Included with Mail Plus, Proton Unlimited, and Proton for Business." and turning the switch on is
    refused with the web app's toast ("Automatic replies is a paid feature. Please upgrade to a paid account to use
    this feature."). On a paid plan the switch shows the form: **Duration** (Fixed duration, Repeat daily, Repeat
    weekly, Repeat monthly, Permanent, with the web app's line for each under it), then what the kind has: Start Date
    and End Date (a calendar drops from each), Days of the Week (seven toggles, Monday first), Start and End Weekday,
    Start and End Day of Month, Start Time and End Time (hours and minutes), **Time Zone** (Proton's zones, in the time zone
    picker, "Time zones" in the Calendar window); and **Message**, plain lines (a message written with formatting on Proton's page is kept as it is
    unless its text is changed here). A new one starts as the web app's does: fixed, from now to a week and two hours
    on, "I'm out of the office with limited access to my email." Save (in the header) sends it, "Auto-reply updated";
    an end before its start, or Daily with no day, is refused unsent. Turning the switch off saves at once ("Auto-reply
    disabled") and works on any plan, so one left on from a paid plan can be stopped (the web app refuses that too).
  - **Filters:** "Proton sorts mail as it arrives, in this order, before it reaches any mailbox." Each filter a row:
    its name, the web app's preview of it in a line ("If the subject contains “news”, then move emails to Archive
    and mark emails as read") or "Written in Sieve", a switch, and a menu: Edit… (Edit Sieve… for one written in
    Sieve), Move Up, Move Down, Apply to Existing Mail… (asking first in the web app's words: "All filter actions will
    be applied to all messages in your Proton Mail account. No auto-reply emails will be sent.") and Delete… ("Delete
    filter?", "Are you sure you want to delete this filter?"). **Add Filter…** opens the builder: Name, Apply When
    (All conditions must be fulfilled (AND), One condition must be fulfilled (OR)), conditions headed If, And or Or,
    each a field (The subject, The sender, The recipient, The attachment), a match (contains, is exactly, begins
    with, ends with, matches, and each "does not") and its values, one row each with Add Value (With attachment or
    Without attachment for the attachment), Add Condition; then Move To (Do Not Move, Archive, Inbox, Spam, Trash,
    the account's folders), Label As (a switch per label), Mark as Read, Star and Send Auto-Reply (paid plans: "This
    feature is only available for paid users" on a free one), with its message. Save is refused unsent in the web
    app's words for a missing name, a name another filter has, a condition with no value or no action. **Add Sieve
    Filter…** opens a page with Name and the script (the web app's template to start), monospace; Proton checks it
    on Save and where it finds a problem the page lists each with its line ("Line 3: …") and keeps nothing. A free
    plan has one filter on at a time: with one on, Add Filter… and Add Sieve Filter… are dimmed and a row says "A free
    plan has one filter on at a time. Get more filters with Mail Plus, Proton Unlimited or Proton for Business.", and
    turning another on is refused in those words. An edited filter keeps whether it is on (the web app's turns it on).
  - **Folders and Labels:** Folders ("Folders are where your messages are stored. A message can only be in one
    folder.") with **Use Folder Colours** and **Inherit Colour from Parent Folder** ("When enabled, sub-folders
    inherit the color of the parent folder."; shown only while folder colours are on, under Use Folder Colours, as
    Proton's web app shows it: the maintainer, 2027-01-02, D-0118: "Approved"), Proton's, the sidebar following
    at once; each folder under the one it is in, in its colour; Labels ("Labels are tags that make your messages
    easier to search and filter. A message can have several labels."). A row opens the web app's editor: Folder Name
    or Label Name, Colour (Proton's twenty), and for a folder **Folder Location** (the picker of Move to Folder…);
    Save sends it as one change, and Delete Folder… or Delete Label… asks as the sidebar's Delete… does. New Folder…
    and New Label… open the same editor empty. Reordering folders and labels, and their notifications, are not built.
    **On the Mac** (MG3) it is the account page's fifth Mail Rules row, **Folders and Labels…**, a sheet over Settings
    with the same rows and words (`cera_core::rules::places`): the list, each place's **Edit…** opening its editor, a
    new place's colour **Automatic** (the sidebar's choice by name) beside Proton's twenty, and Inherit Color from
    Parent Folder shown only while folder colours are on, as on GNOME.
    **A new place's colour offers Automatic on both platforms** (the maintainer, 2027-01-01, D-0060: "A."): beside
    Proton's twenty, the colour Cera picks from the name (the sidebar's choice by name), saved to Proton as the place's
    colour. **On GNOME** (built 2027-01-01, W21P4) the editor's Colour row has **Automatic** first, chosen to begin with for a
    new folder or label (an existing one is changed among Proton's twenty), and New Folder… and New Label… in the sidebar
    carry a Colour choice under the name, Automatic first; Save makes the colour from the name as the sidebar does.
    **One colour picker everywhere a colour is chosen** (the maintainer, 2027-01-02, D-0104: "Approved."; New Folder,
    New Label, the editor and the folder menu's Colour; built on GNOME 2027-01-02, W31P2, `cera_core::colour_picker`,
    `linux/cera/src/colour_picker.rs`): round swatches of 24 px on 32 px buttons in Proton's twenty, in Proton's order,
    **Automatic first as a multicoloured dot** where the place is new (a wheel of twelve hues, as macOS System Settings'
    accent colours have), the chosen one ringed (a 2 px ring in the window's text colour), each named in its tooltip
    ("Purple", Automatic's saying what it does) and to a screen reader ("Purple, chosen" on the chosen one), five to
    ten to a line. Not a dropdown of names and not three different controls. The dots are drawn in the colour's glyph
    class, lifted to 3:1 on the window in the dark style. The core lists the swatches and their words; on the Mac the
    same picker is the designer's (round swatches as System Settings' accent colours).
    **GNOME's Preferences draws the core's rows for the list, the editor and Copy Contacts To's two questions** (W22P4; no change
    to what the person sees).
    Flatpak impact: none.
  - **Blocked Senders:** the account's list as on the Accounts page.

## Sign-in and accounts

- **First run:** Cera's icon, "Sign In to Proton", one line saying Proton's page opens in the browser, **Sign In…**,
  and the non-affiliation notice. Never a password field. **On GNOME the page's header has the main menu** (the ☰ at
  its end, as GNOME's HIG has the primary menu), with only what works with no account: Keyboard Shortcuts and About Cera
  (whose notice says we are unofficial), then Quit Cera; a page that adds an account has it too. Without it there was
  no way to open About while signed out (GF, 2027-01-01).
- **Waiting:** the eight-character code large and monospaced, "Check that Proton's page shows this code", "Waiting
  for Proton…", Open the Page Again, Copy Link, Cancel. After nine minutes: "The sign-in request ended." with Start
  Again.
- **Done:** Mail opens on the merged inbox; then Open at Login is offered once, saying why ("New mail and reminders
  reach this computer only while Cera is open"); then the system's request for notifications.
- **Add Account…** in the main menu (GNOME) or the Cera menu (Mac) and in Settings opens the same page. An account
  already in Cera says so and shows it. **Built on GNOME (2026-12-28):** the waiting page (the code at three times the text size, bold
  monospace, "Check that Proton's page shows this code", "Waiting for Proton…" with a spinner, Open the Page Again,
  Copy Link, which copies the page's address and says so in a toast, and Cancel), which asks Proton every three
  seconds, as Proton's own desktop apps do, and ends after nine minutes with "The sign-in request ended." and Start
  Again. Cancel, the Back button, and closing the window stop the asking at once, so nothing waits on for an account
  nobody adds. An account added that Cera has already, whichever way (open, or signed out by Proton), is not added
  twice and keeps the session it had: a dialog "Already in Cera" names it ("Work is signed in to Cera already, so
  nothing was added.") with OK and Show Account, which opens Preferences on its page.
- **Signed out by Proton:** at once; the account's rows leave the merged lists; the window says "Jane Doe must sign
  in again" with Sign In…; the tray or menu bar item gains the item; one notification. With no account left, every
  window shows the sign-in page. On GNOME the notice is the window's banner (built); on the Mac a row atop the list and
  the key at the account's sidebar header.
- **Password-scoped actions** (deleting a calendar; password, two-factor, recovery) open Proton's page; Cera never
  asks for the password. On GNOME the item ends with an ellipsis and an external-link icon and a toast says "Opened in
  your browser"; on the Mac an alert says why first (menus carry no icons). Built on GNOME for Security in an account's
  page and for Delete Calendar… (2026-12-28), which keeps its question first; GTK's menus draw no icon beside a label,
  so Delete Calendar… is the menu's own item, its label and the icon at its end.

## Proton Meet in Cera

**Decided (maintainer, 2026-12-31):**
- **Meet inside Cera is an explicit opt-in, marked Beta wherever it shows, even in a stable release.** It is off until
  the person chooses it, and until then a Meet link goes where it went before: the browser.
- **A native Meet first.** A spike on joining Meet natively, on Vox Nubis's call engine (ROADMAP.md, "MT-native"),
  runs before any web window is built; the maintainer then decides per platform between a native call and Proton's
  own web client in a window of Cera's (the web route's findings: `docs/design/meet-spike.md`).
- **GNOME's window is seamless:** no File, Edit or other menu bar and nothing of a helper's own chrome or menus, as
  close to Cera's own windows as it allows (a header like Cera's, the meeting's name as its title, closing it ends the
  meeting's session); it opens and closes as part of Cera, never as a second app in the dock or the app list.

**Open Meet Links In** (maintainer, 2026-12-31: "Let's have it on both platforms."). Settings, General, under Proton
Meet on the Mac, and Preferences, General, under Proton Meet on GNOME: **Open Meet Links In**, a choice, its line "Where
a Proton Meet link opens" (short, so the value chosen beside it is never cut and Cera's keeps its Beta). Its choices, in this order: **Default Browser**, the default while Cera's Meet
window is in beta; **Cera (Beta)**, which becomes the default for anyone who has not chosen once Meet in Cera is stable
(its Beta gone, on the maintainer's word; the maintainer, 2027-01-02, D-0105: "Approved. And when proton meet in cera is stable it becomes the default."), offered only where Cera's
Meet window is built (GNOME's; the Mac's with its window), Beta in its title since a choice in a list has no capsule of
its own; and **Proton Meet**, as the system names the app, offered only where the system has an app other than Cera
that opens `proton-meet:` links (GNOME asks GIO which apps open the scheme, the Mac asks NSWorkspace), launched by
name and never as the scheme's default, so a link never comes back to Cera. A choice no longer offered (the app
removed) stays chosen, and its row says where links go now, "Proton Meet is not installed; links open in your
browser" (D-0105), as they open in the browser. Go To finds the row under "General · Proton Meet". Every word is the
core's (`settings_rows`, `cera_core::meet::words`). Someone who had turned on the earlier switch, Open Proton Meet in
Cera, finds Cera (Beta) chosen.

**Every Meet link goes by one route.** Join on an event (the card, its menu, the pane, Go To, Ctrl+J or ⌘J), the
menu bar item's or the tray's next event, a reminder's notification, the invitation card in Mail, a Meet link in a
message's body, and `proton-meet:` from outside (Meet's own "Join from Proton Meet app"; registered by the Mac's core
process and by GNOME's launcher) all go where the core's route says (`cera_core::meet::route`): the browser, with a
`proton-meet:` link opened as Meet's own `https` address; Cera's window; or Meet's app, given the `proton-meet:`
address. Nothing else changes where a link is clicked. A link in a message that asks first ("Open This Link?") still
asks.

**GNOME's Meet window** (`linux/cera/src/meet_window.rs`), drawn from the core's rows (`cera_core::meeting::rows`) as
Cera's other windows are: every word, what shows and in which order is the core's. It belongs to Cera's application,
so it is never a second app in the dock, and its icon is Meet's (the tiles, in the look chosen under App Icon, "The
icon"). Its header is Cera's: the meeting's name as the title, with how many are in it under it ("2 people") and the **Beta**
capsule beside it, and at the end, once in the meeting, **Chat** (a toggle for the side pane) and **Leave** in the
destructive style. Its pages, one at a time:
- **Opening:** "Opening the meeting…" with a spinner, while the core reads the meeting.
- **The lobby:** the meeting's name, "Your meeting is end-to-end encrypted.", **Your Name** (the account's display
  name, changeable), the Microphone and Camera switches each with its device's row under it (**Microphone**,
  **Camera**, and **Speakers** last; D-0113), and **Join Meeting** ("Ask to Join" where the meeting has a waiting
  room, saying so; "This meeting is locked." where it is locked). What is wrong with a device is said in words under
  the rows ("No camera was found.").
- **Waiting:** "Waiting for the host to let you in…", with Cancel.
- **The meeting:** Vox Nubis's call layout, adapted from its code (the maintainer, 2027-01-02, D-0113: "Approved. And the column thing, make that fix too. We already have working layouts etc already developed and understood."):
  a grid of 16:9 tiles, one per person, you first, two to four across by how many there are and one to a line below
  600 points, never stretched out of 16:9: each person's picture while their camera sends (your
  own mirrored, as call apps show it, D-0105),
  otherwise their initials' avatar, their name under it ("You" for you, "Host" marked), a muted microphone's mark
  where they are muted, and an accent outline while they speak; asking to join shows as a line with **Admit** and
  **Deny** for the host. A screen shared takes the stage while it is shared ("Your Screen",
  "Anna Berg’s Screen"), the whole screen shown with nothing cut off, with the people in a strip of small tiles beside
  it on a wide window or under it on a narrow one, whichever leaves the stage the larger (Vox Nubis's, and Proton's web
  app's layout, D-0113); the person's own carries a **Stop Sharing** button on it. Under the grid the microphone and camera buttons, their tooltips saying what they do
  ("Mute Microphone", "Turn Camera Off"), each with a small menu button beside it (the microphone's and the
  camera's devices), then the **Share Screen** button ("Stop Sharing" while it is on) and the speakers' menu button.
  What is wrong with a device or the share shows as a line above the grid. **Chat** opens a side pane: the meeting's messages, each with its sender,
  and "Message everyone" below; one being sent says "Sending…", one that failed "Not sent".
- **Ended:** why it ended, in the core's words ("Meeting ended", or that the host ended it), with Close.
Closing the window leaves the meeting. The microphone goes through Vox Nubis's echo canceller and noise suppression
(AEC3, then RNNoise), each with its switch in Preferences, General, under Proton Meet: **Echo Cancellation** ("Removes
your speakers' sound from the microphone") and **Noise Suppression** ("Cleans the microphone before it is sent"), both
on by default, the group saying "Echo cancellation and noise suppression change from the next meeting" (W27P1,
2027-01-02; D-0136: "Also the vp8 and 9 and opus"). The camera runs at 640 by 360 and 15 frames a second, only while
it is on. **The video codec is chosen hardware first** (D-0136, maintainer, 2027-01-02: "we want hardware support and
fail downwards if needed", since "battery is a real thing"): the camera and the screen are sent in VP9 or H.264 where
this computer's GPU encodes them, else VP8 in software, with VP8 beside them for anyone who cannot read the first
(LiveKit's backup codec), so no one in the meeting is a black tile; what others send (VP8, VP9, H.264) is decoded on
the GPU where it can be, else in software, H.264 only through the system's decoders. AV1 is never sent, since
Proton's clients cannot read it encrypted. Nothing of this shows in the window. Keys for mute, camera, chat and leave are planned,
written in docs/shortcuts.md first, before the Mac's window has them (D-0105); none are bound yet.

**Devices** (MN6; the core's rows and words, `cera_core::meeting::device_rows`): the microphone, the camera and the
speakers each have a choice of the devices the computer has, in the lobby as a row under the switch (a combo row, its
list opening on the row) and in the meeting as a menu beside the button. It is a list like the others: each row says
its device's name and the one in use carries a check mark, so the person can tell from the screen what Enter on a row
does (it uses that device), with no box to tick, no Apply and no key of its own. The list is **System Default** first,
then the devices by name (two of one name told apart by "(2)"). The choice is kept for the computer, whichever account joins (D-0113),
and a device chosen that is no longer there falls back to System Default, the choice kept for when it returns. A
headset plugged in or taken out shows in the lists within a moment, in the lobby and in the meeting (the devices looked
at every 5 seconds while a Meet window is open, and never without one, D-0113), and the media
move to it (the microphone and speakers at once, the camera if it is on); nothing is asked of Proton. **Problems** are
said in the core's words: "No microphone was found.", "Cera is not allowed to use the camera. Allow it in the system's
privacy settings.", "The microphone did not start."; a kind the app could not list shows no picker and no problem.

**Sharing the screen** (MN6): **Share Screen** opens the system's own chooser (the ScreenCast portal: a screen or a
window, and GNOME says what is shared in its top bar); the button waits until the chooser is answered. Closing the chooser
shares nothing and says nothing; a refusal says "Cera is not allowed to share the screen. Allow it in the system's
privacy settings."; another failure says "Cera could not share the screen.". The screen goes out as a second video track,
as Meet's own web client sends a share (no simulcast), at 1280 by 720 and 10 frames a second with borders where the
screen is another shape, and the person's own tile shows a small picture of it. Stop Sharing (the button, or the one on
the tile) or GNOME's own Stop ends it; a meeting that ends ends it.

**The Mac's Meet window** (`mac/Mail/Meet/`, MN5) is Cera Mail's, one per meeting, the same pages from the same rows
in the Mac's way: the meeting's name as the window's title and where it stands as its subtitle ("2 people"), the
**Beta** capsule at the toolbar's start, and once in the meeting **Chat** (a toggle for the inspector beside the grid)
and **Leave** (red, prominent) at the toolbar's end. The lobby is centred: Meet's icon in the look chosen under App
Icon, the meeting's name, who is in it, the waiting room's and the lock's notes, a grouped form with **Your Name** and
the Microphone and Camera switches (starting as the core has them, both on), **Join Meeting** (or Ask to Join) as the
default button, and the encryption's line with a lock. The grid's tiles are 16 by 9, at least 220 points wide, growing to fill the
window as GNOME's and FaceTime's do (the maintainer, 2027-01-02, D-0107: "Approved."), one's
own picture mirrored as call apps show it, otherwise the initials in an accent circle; the name and "You" or "Host"
under it, a muted microphone's mark, an accent outline of three points while they speak; VoiceOver reads each tile as
the core's words say ("Anna Berg, Host, microphone off"). Under the grid the microphone and camera as two bordered
buttons with their symbols, their help and VoiceOver saying what they do. Those asking to come in are a bar above the
grid with Deny and Admit (prominent). Chat's messages show the sender in bold and the time, "Sending…" or "Not sent"
under one of one's own, and the field below sends on Return. The ended page shows Meet's icon, why, and Close as the
default button. The call, the microphone, speakers and camera run in Cera's core process (ARCHITECTURE.md, "Proton
Meet natively", the Mac's media path); macOS asks for the microphone and camera in Cera Mail's name, and at the first join for the local network in Cera's, the core's, since the call looks for the nearest way. Closing the
window leaves the meeting; quitting Cera Mail during one asks first, "Leave the Meeting and Quit?", as quitting while
syncing does (D-0107). No keyboard shortcuts of its own yet, as on GNOME. The video codec is chosen as on GNOME,
hardware first (W27P2, 2027-01-02): the camera and the screen go in H.264 where this Mac's media engine encodes it, VP8
beside it for anyone who cannot read it, else VP8 alone; what others send is decoded on the media engine where it can
be (H.264, and VP9 where the Mac has VideoToolbox's VP9 decoder, D-0141), else in software. Nothing of this shows in
the window. The microphone's two switches are Settings, General, under Proton Meet, as GNOME's Preferences have them,
the same titles and lines, both on: **Echo Cancellation** turns macOS's voice processing on or off, **Noise
Suppression** RNNoise; each takes effect from the next meeting.

**Devices and the screen on the Mac** (MN8; the rows and words are the core's, the same as on GNOME): in the lobby the
form has a picker under each switch (**Microphone**, **Camera**) and a **Speakers** row, each a menu
whose first row is System Default and whose chosen one carries a check mark, with no Apply and no key of its own. In
the meeting each of the microphone and camera buttons has a small chevron menu beside it with the same list, the
speakers are a button with a menu of theirs, and **Share Screen** is a button between them (filled while sharing,
disabled while the system's chooser is open). A share opens the system's own chooser (`SCContentSharingPicker`: a
window, an application or a screen; macOS says in the menu bar that Cera's core is sharing, and its own Stop ends the
share as quietly as Stop Sharing does); closing the chooser shares nothing and says nothing. The share is a tile at
the grid's start, black around the picture, never cropped, with the name; on the person's own tile **Stop Sharing** (red, in its corner),
and others' screens the same tile without it. A problem is one line above the grid in the core's words, in the lobby
under the form; the prompts macOS shows for the camera and microphone name Cera Mail and carry the core's sentences,
and Screen Recording is not asked for separately, the chooser being the consent. The private device macOS's voice
processing makes while the call runs is left out of the lists.

## Proton's features and where they live

| Feature | Where (both) | On GNOME | On the Mac |
|---|---|---|---|
| End-to-end encryption state | Message head lock and popover; recipient tokens; contact addresses | | |
| Password-protected mail | Composer's Password toggle and dialog | Footer | Toolbar, sheet; Message menu |
| Expiring messages | Composer's Expiration; hourglass in rows; notice in the message | Footer | Toolbar; Message ▸ Expire After |
| Undo send | Undo for the delay | Toast | Sidebar foot, ⌘Z |
| Schedule Send | Send's menu; the Scheduled place | Split button | Send's menu; Message menu |
| Snooze | Header action, hover, context menu; Snoozed place | Header button | Toolbar; Message ▸ Snooze |
| Labels, nested folders | Sidebar sections; Move to…, Label As… as searchable pickers; chips | Dialogs on Go To's engine, header buttons, the menu | Mailbox and Message menus |
| Categories | Switcher above the Inbox; Reading setting | `AdwToggleGroup` | Mail's category buttons; View ▸ Show Mail Categories |
| All Mail or Almost All Mail | One place, Proton's setting | | |
| Conversation mode | Proton's setting | | |
| Addresses, aliases | Composer's From; account settings | | |
| Filters, auto-reply, blocked senders | Account settings; auto-reply notice | Account page | Filters tab; Accounts tab |
| Remote content, trackers | Message notices and shield; Privacy | | |
| Link confirmation | "Open Link?" alert | | |
| PGP, sender verification, Proton badge | Message head; contact Encryption | | |
| Spam, phishing, unsubscribe, block | Message actions; verdict notice | Message menu | Message menu |
| Encrypted local search | Privacy setting; Mail search uses it | | |
| Several calendars, encrypted events | Calendar sidebar by account | | |
| Shared calendars and links | Sidebar marks; Share… | Dialog | Sheet |
| Subscribed and holiday calendars | Sidebar sections; Subscribe…, Add Holidays… | Main menu ▸ Add Calendar | File menu |
| Invitations and answers | Card in Mail; Invitations list; notification | Sidebar row | Toolbar button; Event menu |
| Time zones | Secondary ruler; per-event zones | | |
| Reminders | Event form; notifications | | |
| Proton Meet | Add Proton Meet Link; Join in popover, notification, tray | | ⌘J |
| Booking pages (first after the basics) | Pages listed with Copy Booking Link; composer Insert; booked events marked; made, edited and deleted | Sidebar's Booking Pages | Event menu |
| Signed and encrypted contact fields | "Signed" on the card | | |
| Contact groups (paid) | Groups sidebar | | |
| Per-contact keys and preferences | Card's Encryption section | Expander rows | Sheet from Card menu |
| vCard, merging, photos | Contacts import, export, merge, avatar | | |

## Go To and the keyboard

Triage by keyboard is a first aim (maintainer, 2026-12-26). **No single-letter keys:** every command has a key with a
modifier, and Go To finds each by name.

### Moving between the areas (maintainer, 2026-12-29)

**Tab and Shift+Tab move between a window's areas, the arrows pick inside one, and Return acts.** No F-keys: on
laptops and Macs they are media keys. **Tab stops only at the areas,** never at the header's buttons (New Message, the
search button, the toolbar's actions): those are reached by their keys and Go To, so Tab from the sidebar goes
straight to the list and from the list straight to the message. **A window opens with the focus in its list** (Mail's
messages, Contacts' contacts, Calendar's grid), so Tab goes on to the content and Shift+Tab back to the sidebar
(maintainer, 2026-12-29). The same on GNOME and the Mac (the Mac's focus sections), in all three windows.

- **Mail:** sidebar, list, the message, round again (Shift+Tab the other way); an area hidden or folded away is
  skipped, and each keeps its place (the list its selected row). In the **sidebar** Up and Down move between the
  places and show each one's list at once; Return or Tab goes to the list. In the **list** Up and Down pick a
  message; Return (or Tab) goes into it. In the **message** Up and Down scroll a few lines, Space and Shift+Space a
  screen, Home and End the top and the end of the conversation; Shift+Tab or Escape goes back to the list, on the same
  row. The **current message** is the one being read, its head carrying the focus ring, and follows the scrolling:
  scrolled past a head, the next message is current. A folded message scrolled onto is current, and Return unfolds it
  (Return on an open head folds it). The message's keys (Reply, Reply All, Forward, Archive, Trash, Move to, Label
  As) act on the current message, and **Go To** (Ctrl+K) in the message lists its actions first, the ⋮ menu's
  included, and **its attachments (Open, Save), its links ("Open Link example.com"), what its body offers (Load Remote
  Content, Show Pictures in the Message, Show or Hide Quoted Text, Open the Message Again after it failed to open or crashed), an
  invitation's answers but the one given (Accept Invitation, Answer Maybe to Invitation, Decline Invitation) and its
  people (the sender, then whom it went to, "To · address", each opening their actions)**, so nothing in a message
  needs the pointer. Each row says what Enter does to the message in view, and is there only while it can be done: a
  folded message offers none of its body's. A control the pointer put the focus on (a notice's button, an attachment's
  card, an answer) takes Space and Return itself; the pane scrolls on Space only from a head or the body. **A
  screen reader hears a head as a button**, "From Anna Berg, Lunch, 12:00", expanded or not as the message is open.
- **Calendar:** sidebar and grid; in the grid the arrows move between days and events, Return opens an event's
  popover. Each event is a button the arrows reach, no longer a stop for Tab.
- **Contacts:** sidebar, list, card; Up and Down pick a contact, Return or Tab goes into the card.
- Tab keeps its own meaning inside the composer, forms, popovers and dialogs (and in any text field, Go To included).

**Built on GNOME (2026-12-29).** One object, `Areas` (`linux/cera/src/areas.rs`), holds a window's areas and takes Tab
and Shift+Tab in the capture phase; each area says whether it is in sight, whether the focus is in it and how it takes
the focus. An area not in sight (the sidebar folded or hidden with F9, no message open) is skipped; with no other area
in sight Tab stays where it is and never goes on to a header's button. From a header's button (reached by its key or
the pointer) Tab goes to the area after the one last in. The focus ring is an accent outline of two pixels, shown on
the list's selected row, the current message's head and the contact's card, and on an event or the grid's chosen time
in Calendar; it shows whenever the keyboard moved the focus.

- **In the message** the arrows scroll by a few lines and, at the end of the scroll, go on to the next or previous
  message's head. Space and Shift+Space scroll a screen (Space no longer folds or unfolds a head: Return does).
  The current message is the one whose head has the focus, or whose body does; reading moves it only when the view
  really scrolled. Escape, or Shift+Tab, goes back to the list on the same row.
- **Go To in the message** adds, after its actions and before the sender, a row per attachment ("Open invite.ics",
  "Save invite.ics…") and per distinct web link of the message ("Open Link example.com", its address as the second line;
  the path too when several links share a site; at most ten). A row whose Return asks first says so with "…"
  (2026-12-29): "Open Link… example.com" where the link has a warning, the message is suspect or Ask Before Opening
  Links is Always (the same judgement the click makes), "Open Setup.exe…" for a file that asks before it opens. Each row says what Return does, and none needs a key,
  a check or a modifier (the test below).
- **In a time grid** (Day and Week) an arrow that brings the chosen time over an event stops on the event, which
  Return opens; from an event Down goes to the time at its end, Up to half an hour before it, Left and Right to the same
  time a day away (an event there, else the empty time). In an all-day row the arrows go to the day's other events,
  past the last to the day's grid, and Up from the day's first time goes to its first all-day event. **In Month** Down
  from a day goes through its events and then to the same day the next week, Up goes back through them to the day, and
  Left and Right to the day before or after. This is Cera's reading of "the arrows move between days and events".

### What Go To is for, and its rules

Settled with the maintainer on 2026-12-26, after Label As… was first built as a checklist with an Apply button and
Shift+Return to turn a check: a form inside a palette, the opposite of what a palette is for. These rules hold for Go
To, for every picker on its engine (Move to…, Label As…, and later Snooze Until…, Move to Calendar…, Add to Group…)
and for the search field's suggestions, on both platforms. AGENTS.md makes them a hard rule. The test and rules 1 to
10 are the family's, and their source is Vox Nubis's `docs/palette.md`, section 2, "The rules every list on the engine
follows" (the same author's app on the same engine), so Cera's text and Vox's stay one; a person's and an event's
actions (rule 3's lists) and the search field (rule 11) are Cera's own applications of them.

**One list, everywhere** (the maintainer, 2026-12-28, after the first beta: muscle memory breaks when the actions
differ between windows: "it should be one list across all of them, and one can lead to the other if the task
requires it"). Built on GNOME (2026-12-28; `cera_core::one_list`, `linux/cera/src/one_list.rs`): Go To is one list,
the same in the Mail window, a viewer, the Calendar and the Contacts window. Every window offers the same things in
the same order: the places ("Go to Inbox", the Mail window's), everyone known (every contact of every open account,
one row per address, then the senders of the mail on this computer who are none), the events found, the calendars,
the window's own commands, the app's commands (New Message, New Event, New Contact, Go to Mail, Go to Calendar, Go to
Contacts, Preferences…, the same titles and order everywhere) and the settings; the search row last. **A person's
row tells two of one name apart** (maintainer, 2026-12-29): a small picture (32 points: their card's photo, else
their initials; a sender's logo or picture only as the lists and heads kept it for the address, found by the address in
memory and never asked of Proton, so one not drawn anywhere yet shows initials, and takes the picture the moment a list or a head draws it), the name, and under it their work from their card (job title · organisation) before the address the
row is for and the account; read from the store as the row shows, never asked of Proton, the second line there from
the start so nothing moves as it fills (rule 7). The keyboard is the same: the same rows, the same Enter, no new
stop. The other kinds say what tells two alike apart: an event its time and calendar, a message found its sender, its
day and its account (two receipts from one sender), a place its account when several are open (Proton's names are
unique within an account), a link its site and, where two go to one site, its path. A thing's
actions are one list wherever it is met: a person's (rule 3) the same from Mail, Calendar, Contacts, a message's
sender, an event's attendee and the person popover; an event's the same from every window and the tray; a message's
in one order, ordered for a menu (maintainer, 2026-12-29: the frequent first, the destructive last in a group of its
own): Open in New Window; Reply, Reply All, Forward, Forward as Attachment; Mark as Read or Unread, Star; Move to…,
Label As…, Snooze…; New Event from Message…; the message tools; Move to Spam, Block Sender…, Report Phishing…,
Unsubscribe; Archive, Move to Trash; Delete Forever… (`cera_core::one_list::MESSAGE_ACTIONS`, and the commands'
table in the same order, which Go To's ties follow). Go To, the conversation's menu and a row's context menu follow
it. The reading header and the hover buttons are toolbars, read left to right with the most used first, and keep
their own order (Reply | Archive, Trash | Move to, Label As, Snooze; the hover buttons Read, Star, Snooze, Move to,
Archive, Trash, Spam). **What is in view comes first**: the open or selected message's actions
and its sender, the selected event's actions and the people on it, the selected contact's actions (all but Show
Contact, which is shown); before anything is typed its five used most lately (else its first five) head the list,
then what is used most lately of everything. Typed, a row learned for the text comes first; then the rows by how
well they match, in coarse tiers (the whole title or an alias; the title's start or initials, or an alias's; a
word's start; inside a word; scattered letters), the thing in view's rows counting one tier better but never rising
into the exact tier, and first within the tier they land in; the rest keep their order (maintainer, 2026-12-29). So
"unread" in a message gives Mark as Unread above the Unread Count setting, while "unread count" typed whole, or
Unread Count picked twice for "unread", gives the setting. Why: a boost that is bounded can be read off the screen,
where weights cannot: context may lift a row one tier, never above an exact match of another row, never above what
was learned. An alias is never the first words of another row's title in the same list, since its exact match would
outrank that title's start ("new" is not Mark as Unread's); it may go ahead only of a setting or of a destructive
row ("delete" is Move to Trash before Delete Forever…). A row about the thing in view keeps the title it has in the
thing's own list, its second line naming the thing ("Duplicate", "Lunch"), and a window's command that does the same
(`Duplicate “Lunch”`, `Edit “Anna”`) gives way to it, its key going with it. **Things lead to each other through Go
To's levels**: a message's sender, an event's organiser and attendees (five at most; Email Attendees… writes to all)
are person rows ("›") whose Enter opens the person's actions in place; a person's Events ("›", where events with them
were found) lists those events, each opening its own actions; an event's Show Message opens the message it came from;
a contact's Show Mail their mail. Escape goes back. A surface that cannot hold a level shows the same actions in the
same order and titles: the person popover's Events opens Go To at that list, the person's actions behind it; the
contact card's buttons and menus and the list's right click have the person's order (Show Mail, New Message, Edit
Contact, New Event With…, Copy Address); the tray's event row is the event's Open. **A key shows only where it does
exactly the row**: the windows' keys differ (Ctrl+N is New Message in Mail and New Event in Calendar, Ctrl+D stars
mail and duplicates an event), so an action's key shows in the window whose key it is, on the thing in view there
(Ctrl+D on the selected event's Duplicate, Ctrl+L on the selected contact's Edit Contact).

**What it is for.** Getting to a place, or doing something done often, in a few keystrokes, faster than the mouse
(Vox Nubis's `docs/palette.md`): fast because what it returns is predictable, not because it holds everything. It is
also how a person learns the keys: every row shows its key, so the next time Go To is not needed.

**The test** every list and every change to one must pass: **from what is on the screen, can the person tell exactly
what Enter will do, without remembering anything done earlier in the list?**

1. **Enter is the only key that acts on a row.** A click is the same as Enter. ↑ and ↓ (and Page Up, Page Down, Home,
   End) move the highlight; Escape goes back a level, and at the top closes, the focus going back where it was;
   Backspace in an empty field goes back a level too. No modifier changes what Enter does, and no other key acts on a
   row: no Shift+Return, no ⌘Return or Ctrl+Return, no Tab or → for actions, no key that forgets a row, nothing that
   is not on the screen. The keys that open Go To, switch it to another of its lists or close it (⌘K or Ctrl+K, ⇧⌘K or
   Ctrl+Shift+K, and Tab and Shift+Tab between the apps' lists, "The family's apps in Go To") do not act on a row and
   stay.
2. **A row shows what Enter does.** No mark: Enter does it now ("Archive", "Go to Inbox", "Move to Receipts"). A title
   ending in "…": Enter opens a window that asks for more ("Snooze Until Custom…", "New Folder…"). A "›" at the row's
   end: Enter opens a list in the same place ("Move to…  ›" opens the folders; a person's row opens their actions).
   Its kind (Mailbox, Folder, Label, Person, Event, Calendar, Message, Command, Setting; Search on the last row, New on a
   creation row, Filter on a search token in the search field's suggestions) is dim at the end, with its key. On GNOME a row that pushes a page in place counts as the "›" case and shows GNOME's go-next arrow, even where that page asks for more (Move to…, whose title keeps the app's ellipsis); on the Mac such input is asked in a sheet, marked "…" (maintainer, 2026-12-27, as Vox Nubis's palette.md reads it).
3. **An object with one act people want most acts on Enter:** a place goes there, a command does itself, a message
   found opens. **An object with no such act opens its actions:** a person and an event, from every window. Its list
   shows at the top which one it is (name and address, or title and time, so the right one of three Peters is
   picked), then its actions, each with its key, the most used first; typing filters them, so "pet", Enter, "wr",
   Enter writes to Peter. A person's actions, the same list in every window ("One list, everywhere"): Show Mail, New
   Message, Show Contact and Edit Contact (or Add to Contacts… for one who is not a contact), New Event With…, Events
   ("›", the events found with them), Copy Address; a card without an address has Show Contact and Edit Contact. Vox Nubis puts at most two call rows under its best-matching person or conversation, because its
   matches are few; a mail account's contacts run to thousands, so Cera keeps no verb rows on people and opens their
   actions instead (maintainer, 2026-12-27). An event's: Open, Join Meeting (when it has a link), Accept, Maybe, Decline (when invited), Show Invitation in
   Mail, Show Message (when made from one), Email Attendees… (when someone else is on it), Duplicate (built on GNOME,
   2026-12-28, Duplicate where the calendar can take a copy); one row per event, its next occurrence (or its last, all past) with its time and
   calendar, and Open shows it in the Calendar window with its popover; then the people on it, its organiser and
   attendees, each a person row opening their actions. At most about seven each; a new one is added here first.
4. **Verbs on the selection are rows.** With mail selected, typing a folder's name gives "Move to Receipts" above
   "Go to Receipts", and a label's "Label As Travel"; with an event selected in Calendar, "Accept", "Move to Work";
   with a message selected, "New Event from Message". Commands that need a selection do not show without one.
5. **A verb with an opposite** (Label As and Remove Label, Star and Unstar, Mark as Read and Mark as Unread) shows
   the row that applies and says which way it goes, never "Toggle": on a selection where every row has the label,
   "Remove Label Travel"; where none has it, "Label As Travel". Where some have it, both rows, each saying how many
   it changes ("adds to 3", "removes from 2"), adding first. Enter makes every selected row match the row picked. A
   key that turns the verb both ways (⌘D or Ctrl+D for Star) shows only on the row it does as the selection stands.
6. **No modes:** no checkboxes, no selecting several rows, no Apply or OK button, no key that changes what Enter does.
   Two things are two picks; learning makes the second a keystroke or two. A task that truly needs several items at
   once (a message's recipients, the people a message is forwarded to, a group's members) is not a palette list but a
   form with a token field, completed by the same engine.
7. **Rows hold still.** What is searched is gathered as the list opens and ordered only by what is typed and what is
   learned; nothing that arrives later moves a row under the highlight. The first row is highlighted from the start,
   also before anything is typed, where the most used show. Enter and the keys that move the highlight act on the
   rows of the text in the field: typed faster than the list follows (GNOME's field says it changed only once typing
   rests), the rows are brought up to the text first, so a quick Return never acts on the rows of what was typed
   before.
8. **A typed value shows what it was read as before Enter:** "friday 9" gives "Snooze Until Friday 1 January, 09:00";
   text that cannot be read gives no row. Nothing acts on a guess the person cannot see.
9. **A creation row** ("New Folder “Recipts”", "New Label “…”") shows only when nothing matches the text exactly,
   always last, saying what it makes.
10. **Commands that do not apply are left out,** not dimmed; a row is dimmed only while it waits (offline, or an
   account that must sign in again), saying why. Destructive commands are in, with the app's usual confirmation; everything that can be undone is undone with
   ⌘Z or Ctrl+Z and the toast, as from its button.
11. **Searching mail is the search field's** (⇧⌘K, Ctrl+Shift+K): Return lists the results in the list, to be worked
   through as any list; Go To's last row, "Search Mail for “…”" with the field's key, hands its text to the field, as
   ⇧⌘K or Ctrl+Shift+K pressed in Go To does. In the Calendar window the last row is the window's own search,
   "Search Events for “…”" with ⌘F or Ctrl+F, Search Mail just before it (the calendar review's question 4,
   maintainer, 2026-12-30). The field's suggestions
   while typing (people, and messages already on this computer, Proton's below them later) follow these rules; Enter
   on a message opens it. There the search row comes first, highlighted from the start, so Return in the field lists
   every result as it always has; a token's row (kind Filter) puts the token in the field ("Search", above).

**Go To is Vox Nubis's palette** (Vox Nubis's `docs/palette.md`, settled with the maintainer 2026-12-23), so the
family's apps work alike; the rules above hold for both (Vox's → and Tab for a row's actions, its ⌘Return on a row and
its Ctrl+Delete to forget one are gone from the family: a row's actions are a "›" list or commands, and Forget is in
Privacy):
- ⌘K or Ctrl+K from every window; ⌘K again or Escape closes it and the focus goes back where it was.
- One flat list, ranked by how well a row matches and how much it is picked; it learns per typed text, on this
  device only, with Forget in Privacy. A leading `>` shows commands alone; no other prefix.
- Every row shows its kind (Mailbox, Label, Person, Event, Message, Command, Setting) and its key, dimly, at the end.
- Danish letters typed plainly (ø as o or oe, å as a or aa). Typing a letter while the list has the focus opens Go
  To with it, as Vox Nubis's list does.
- Destructive commands are in, with the usual confirmation. Settings are found by name and open their page with the
  row highlighted.
- **Searching mail** (⇧⌘K, Ctrl+Shift+K) is the search field's (rule 11); from Calendar and Contacts the same key
  opens Go To's message mode, the same suggestions in Go To's window.
- The engine is a copy of Vox Nubis's palette engine (`quickpick`, a Rust crate with no Vox dependencies), kept in
  Cera's tree (ARCHITECTURE.md, "Commands, Go To and typed times").

**Commands act on what is selected** (a message, a conversation, several): Move to "Receipts", Label As "Travel",
Remove Label, Archive, Move to Trash, Delete Forever…, Move to Spam, Not Spam, Mark as Read or Unread, Star, Snooze
Until (Proton's times, or typed: "friday 9", where the plan has Custom…), Reply, Reply All, Forward, Block Sender, Add Sender to Contacts,
Open in New Window. Typing a folder's name offers both "Move to Receipts" and "Go to Receipts", the move first while
messages are selected. In Calendar the same for the selected event (Accept, Maybe, Decline, Move to Calendar,
Duplicate, Join); in Contacts for the selected cards (Add to Group, New Message, New Event With).

**Move to… and Label As… are searchable pickers** on the same engine, over the rows selected (one or several
conversations or messages, as each account's Proton setting lists them), through the action queue, undone with ⌘Z or
Ctrl+Z and the toast's Undo as any triage:
- **Move to…** (⇧⌘M, Ctrl+Shift+M, the maintainer's habit; on GNOME also in the conversation's header bar and menu)
  is Go To narrowed to one verb, its rows Go To's "Move to Receipts" (Move to Archive, Trash and Spam with the keys of
  Archive, Move to Trash and Move to Spam); from Go To's "Move to…  ›" it opens in Go To's place, and Escape goes back.
  It opens a field over the account's folders and the system places a move makes sense to from where the rows are
  (Inbox, Archive, Spam, Trash, never the rows' own place, and no Inbox or Spam for messages moved out of Sent, as
  Proton's apps), the most used first, ranked as Go To ranks. Type, Enter moves, Escape leaves with the focus back
  where it was; a move selects the next row. Before anything is used the person's folders come first, then Inbox,
  Archive, Spam and Trash, so a first Enter never moves to Spam or Trash. The first row before anything is typed, once
  a place has been picked, is marked "Suggested": ⇧⌘M or Ctrl+Shift+M then Return is Move to Suggested Folder. The
  last row is "New Folder “…”" for the text typed, which makes the folder and moves into it. The pinned rows come
  first, in their order, among the places not used yet (`cera_core::pickers::favorites_first`); the places used
  lately stay above them, the most lately first, as Go To ranks.
  **From a row's hover button (maintainer, 2026-12-28)** it opens over that one row, not the selection, and since
  that row is not selected the bar names what Enter will move, in its title and placeholder ("Move “Lunch on
  Friday” to…"); Escape leaves with nothing moved and the focus on the list.
- **Label As…** (⌃⌘L, Ctrl+B; on GNOME also in the header bar and menu) the same over the labels, each row saying
  what Enter does to the rows selected (rule 5): "Label As Travel" where none has it, "Remove Label Travel" where all
  have it, both where some have it, each with how many it changes. Enter (or a click) does it, as one change with one
  Undo, and closes; two labels are Ctrl+B twice. From Go To's "Label As…  ›" it opens in Go To's place. What each
  row says is read from the store as it opens, so it holds after a change made a moment before. A label taken off
  the rows of its own list takes them out of it,
  and the next row is selected. The last row is "New Label “…”", made and added.
- **A selection spanning accounts** (decided by the coordinator, 2026-12-26; the missing folder made, the maintainer,
  2026-12-28; built on GNOME, 2026-12-28): folders and labels are offered merged by name, as the sidebar merges places, a name compared without case; each account's
  rows go to its own folder or label of that name, never across accounts. A name any selected row's account has is
  offered, and where an account lacks it, the move makes it there first (the maintainer, 2026-12-28: accounts mostly
  share one structure, so a missing folder is an outlier, made plain and not warned of): the row stays "Move to
  Receipts" and its end, dim, says "new in Work" (the accounts named in their tints; a nested one with its path, "new
  in Work: Shopping/Receipts", made level by level). Label As… is the same. Where an account is at its plan's limit
  the row is dimmed with Proton's words ("Work is at its folder limit") and Enter does nothing, so Enter never does
  half a move. A folder of that name elsewhere in an account's tree (Proton's names are one per account) holds the row
  the same way, "Work has a folder of that name elsewhere". The limit is the plan's as Proton's web app counts it:
  three folders (nested ones counted) and three labels on a free plan, none on a paid one, read from the account as
  the store holds it, no request. The note is cut in its middle where it is long, so its end ("folder limit") stays,
  and is whole in the row's tooltip. Every folder is made before any row moves; one that fails leaves every row where
  it was. Undo takes the move back and leaves a folder made, as Proton's web app does. New Folder and New Label
  make it in each account the selection touches, using an account's own of that name where it has one, in the same
  colour in each. A selection from one account sees only that account's folders and labels; mail never moves between
  accounts (Proton has no such move). A drag makes no folder: a drop names one place, and a selection spanning
  accounts dropped on one account's folder is refused (the sidebar's Drops).
- **In Go To,** with rows selected, typing a folder's name offers "Move to Receipts" before "Go to Receipts", and a
  label's name "Label As Travel" or "Remove Label Travel" (rule 5).

**The triage flow:**
- After Archive, Move, Trash or Spam the next message is selected (Reading's "After Archiving or Deleting": Next
  Message, Previous Message, or Back to the List, which selects nothing and on a narrow window shows the list; Next by
  default, the one before when none is after), so a run of messages is handled without leaving the keys. **The place
  is kept, and the keyboard with it** (beta feedback, 2026-12-28): from the keys, Go To, a picker (Move to…, Label
  As…), a hover button, a drag onto a folder, a viewer or composer window and Undo alike, for one row or several,
  at the top, middle or end of the list, the row selected after is the one with the keyboard's focus, so ↓ goes on
  from it and never from the top. A dialog, menu or toast that had the focus a moment gives it back to that row, not
  to the row it took it from; another window acting gives it to that row once the Mail window is active again. Back
  to the List gives the row after the focus without selecting it. The focus stays where it is when the person had put
  it elsewhere in the window (the conversation, the search field).
  **Every way a selected row leaves the list follows this rule** (maintainer, 2026-12-29), none its own: the commands
  from the keys, Go To, the menus, the toolbar and the hover buttons, a picker, a drag, Snooze and a sender's actions;
  a mark that takes the row out of the list (Unstar in Starred or under the Starred filter, Mark as Read under the
  Unread filter); and a viewer or another Mail window acting on the row selected in this one, which leaves this one on
  the row after, not on an empty pane (on a narrow window, its list). Search results are not filtered, so a mark leaves
  their rows where they are. A notification's Archive and Mark as Read button acts with no window and does not follow:
  it knows the message, not the row the list holds.
- ↑ and ↓ move in the list, Shift extends the selection, ⌘A or Ctrl+A selects all; Return opens, Escape goes back.
- Every triage action is undone with ⌘Z or Ctrl+Z (on GNOME also by the toast's Undo).
- **Undo is bounded and honest** (review-mail-robustness.md, R12). A change is taken back by Ctrl+Z for ten minutes
  (`cera_core::actions::UNDO_FOR`; the toast's Undo is gone long before), thirty changes at most; after that Ctrl+Z
  goes to the next change that can still be undone, or says "Nothing to undo". Before a move or a change of labels is
  undone the store is asked, with no request to Proton, whether its rows are still where the change left them
  (`OpenAccount::undoable`): if one was moved elsewhere since, had its labels changed, or was deleted, nothing is
  undone, never half, and a toast says why ("Not undone: the conversation was moved elsewhere since"), since Proton's
  own undo would pull the row back from wherever it is now. A mark (read, star) is set back on the rows the store
  still has, and a toast says so when some are gone ("Undone for 2 of 3 rows: the rest were deleted since"). Each
  undo of a move or label change says what it did ("Archive undone: the conversation is back where it was"), since the
  row may be in a place not shown. An account closed takes its entries with it, as above. A send's Undo is its own
  (while its toast shows).
- The keyboard areas (sidebar, list, message, composer) as Vox Nubis's: one key each, the focus always visible.

### Go To on the Mac

**A glass card over the top centre of the app's window on ⌘K,** as Spotlight's and Vox Nubis's: the field at its top,
the rows under it in the same glass, the highlighted row on a quiet rounded fill, a person's or an event's name and
details above its level's rows. Go To… is in Mail's Mailbox menu and first in Calendar's and Contacts' View menus;
⌘K again, or a click outside the card, closes it. The arrows, Page Up and Page Down move the highlight, Return or a
click does the row's one thing, Escape goes back a level and then closes, and Delete in the empty field goes back a
level; Tab stays in the field. The rules above hold word for word, and the rows are GNOME's, from the same core: what
the Mac cannot do yet, because its window is not built, is left out, never dimmed (rule 10), and joins with that
window (New Message and a message's actions with Mail's, a contact's with Contacts', an event's answers and New Event
with Calendar's). Over Mail's window the verbs are on the list's selection, as GNOME's are; Move to…, Label As…
and Snooze… from a row's hover button or menu, the Message menu or a viewer's toolbar open the card at that picker
alone, its title naming the row where it is not the selection ("Move “Lunch on Friday” to…"), as GNOME's bar does.
A row of another app's brings that app forward, the app in front yielding to it; what one app learns the other two
have at once. Help ▸ Keyboard Shortcuts lists the app's menus' keys, read from the menus.

### The family's apps in Go To (maintainer, 2026-12-29)

Not built. docs/design/goto-apps.md has the reasons, the channel and what was not chosen; Vox Nubis's
`docs/palette.md` has the same.

With Vox Nubis installed, Go To has a tab for it, and Vox Nubis's Go To one for Cera, so a task that crosses the two
is done from either. Each list stays its own: nothing of one app is ranked among the other's rows.

- **A strip at Go To's edge** shows each app by its symbolic icon and name (Cera's top bar icon,
  `dev.hviid.Cera-symbolic`, as "The icon" has it; Vox Nubis's cloud, `dev.hviid.VoxNubis-symbolic`), the current
  one marked. The plain icon, never a state of it (unread's dot). No drawing is made for the strip, and an app's
  coloured icon is never used there.
- **Tab and Shift+Tab go round the apps,** the text typed carried over; a click on the strip is the same. Go To
  always opens on its own app's tab. The order is fixed: the app's own first, then the others by name.
- **The app that owns a list delivers it,** ranked as in its own Go To, and acts on Enter; the app showing it only
  draws the rows. Where Enter opens something, the owning app comes to the front.
- **Another app's tab shows what makes sense from outside:** places, people and their actions, events, the app's
  commands and settings. No commands on its selection, which is not on the screen, and no shortcut keys, which do
  nothing here.
- **An app that is not running keeps its tab,** with one row, "Open Vox Nubis". One that does not answer says so in
  its tab. Enter pressed before the answer for the text typed waits for it, and never acts on an older list.
- **The strip shows at Go To's top level only:** not in a level, a picker or the search field's suggestions.
- **Preferences has a switch per app,** "Show Vox Nubis in Go To", on by default while it is installed. With no other
  app of the family installed, or the switch off, Go To is as it is without this.
- **Later, on the same channel:** Add Talk Meeting in New Event (Vox Nubis as a provider of the event's Add Video Call
  menu, D-0139, after a spike), and Join Meeting opening a Talk link in Vox Nubis.

### Go To from anywhere

Decided with the maintainer on 2026-12-29: Go To can be opened from anywhere, with Cera's windows closed or behind
others, by a key of the desktop's own. **Opt-in:** the key space is crowded, so nothing is bound until the person asks
for it. Built on GNOME; tried on GNOME 50 and KDE Plasma 6.8 (2026-12-29, below).

- **Go To's own window:** a small window, Go To's one list in it ("One list, everywhere": `cera_core::one_list`, the
  same engine, rows and learning, `Here::Outside`). With no window in front there is no thing in view, so its rows are
  left out; the places (Mail's), the people, the events, the app's commands (all seven, none being the window it is in),
  and the settings remain, and no key shows on a row, since no window's key works there. The search row hands its
  text to Mail's search field, as Ctrl+Shift+K does there. Escape, the key again, or the window losing the focus
  closes it. Pressed while one of Cera's windows is in front, the key opens that window's own Go To, the thing in view
  first: it is the same Go To. Cera runs in the background (Run in Background), so it opens at once; a cold start
  (`cera --go-to` with Cera not running) starts it as at a login, with no window, and shows Go To once the core is
  open. What it searches is read from the store alone: opening it never asks Proton anything (`GO_TO_FROM_ANYWHERE`,
  first 0, again 0). It opens in the middle of the screen, often under a resting pointer, so in every list on Go To's
  engine a row takes the highlight from the pointer only once the pointer moves: a list that opens or fills under it
  keeps its first row highlighted, what Enter does (rule 7; seen on GNOME 50, 2026-12-29, where the row under the
  pointer took Enter).
- **A row opens only what it needs** (`cera_core::one_list::needs`), never the other windows: New Message a composer
  alone, the Mail window left as it was (hidden behind it if it was not open); a message (an event's Show Message,
  Show Invitation in Mail) in a viewer window of its own; an event's Open the Calendar at the event; a contact's Show
  Contact their card in Contacts; a place, a search or a person's Show Mail the Mail window; a setting Preferences alone;
  Go to Calendar the Calendar window. The same holds from every window: New Message (Go To's, a person's, the top
  bar's menu, `cera --new-message`), Email Attendees… and Preferences… open alone everywhere (maintainer, 2026-12-29).
  The row acts while Go To's window still has the focus, so the window it opens takes it (Wayland gives the focus only
  from a window that has it); Go To's window goes from sight at once and closes as that window takes the focus.
  **On the Mac** (W22P7, wire protocol 77) each app is a process of its own, so the core says what a row needs with
  the route (`cera_wire::messages::Needs`, from `one_list::needs`; `Route::needs` for a route a window sends itself):
  a composer alone (New Message, a person's New Message, a reply, a draft) is opened by Cera Mail with no Mail window
  brought up for it (a Mail that is not running is started with no main window for it, so none shows even for a moment, the
  maintainer, 2027-01-02, D-0120: "Approved."; a window already open is left as it was), and takes the focus. Seen on test VM 2 from Calendar's Go To
  with Mail running and windowless, from a cold start and with Mail's window open.
- **The keys, in Preferences, Shortcuts Outside Cera** (a page of its own, not a group on General: it holds seven
  rows, seven commands and two sets of steps, and is where a person looks for keys outside the windows): **a row per
  action**, Go To, New Message, New Event, New Contact, Mail, Calendar and Contacts, each saying the key the desktop
  gave it, read back from the desktop ("Super+K"), or "Not Set", with **its own button**: **Set…** while it has none,
  which asks the desktop to bind it in the desktop's own dialog, and **Change…** once it has one, which opens the
  desktop's own settings of Cera's shortcuts where it has them (KDE Plasma: System Settings, Shortcuts, at Cera), and
  elsewhere binds again, which GNOME 50 does without a word for a key it knows: Cera then says where GNOME keeps it
  (Settings, Apps, Cera Mail, Global Shortcuts). Not one
  button for all, not a dropdown, and **no key recorder in Cera**: a global key is the desktop's, and its dialog is
  where a key is pressed and set (maintainer, 2026-12-29). A change made in the desktop's own settings shows in the
  rows (read again when the page opens, and as the desktop says). The ids are stable (`go-to`, `new-message`,
  `new-event`, `new-contact`, `mail`, `calendar`, `contacts`), so the desktop's settings keep the same entries.
- **The suggested key: Super+K, for Go To only** (Meta+K on KDE Plasma): it mirrors Go To's Ctrl+K inside the windows,
  and is free in GNOME 50's and Plasma 6.8's own keys (docs/shortcuts.md, "Against the systems' global shortcuts").
  The other actions suggest none, so the person picks any key in the desktop's dialog. Never Ctrl+Space (code
  completion, input methods). An earlier plan suggested Super+Space with one input source and Ctrl+Alt+Space otherwise;
  dropped the same day for Super+K (maintainer, 2026-12-29).
- **A shortcut of one's own:** under the rows, each action's command with a Copy button, written for how Cera is
  installed: `flatpak run dev.hviid.Cera --new-event` in the Flatpak, the launcher's full path for the tarball
  (Homebrew's `bin/cera`: a desktop's shortcut may not see Homebrew's PATH), else `cera --new-event`; and where to add
  it, on GNOME (Settings, Keyboard, View and Customize Shortcuts, Custom Shortcuts, +) and on KDE Plasma (System
  Settings, Keyboard, Shortcuts, Add New, Command or Script). Where the desktop has no Global Shortcuts portal the rows
  are hidden and these remain. The launch option `--go-to` sits beside `--mail`, `--calendar`, `--contacts`,
  `--new-message`, `--new-event` and `--new-contact`.
- **What the desktops do** (seen on the lab VMs, 2026-12-29). GNOME 50: Set… opens "Add Keyboard Shortcuts", centred
  on the screen, listing every action asked for, the ones set with their keys and the new one Disabled with a pencil
  (Go To's with Super+K filled in); recording a key first asks "Allow inhibiting shortcuts", each time; the key comes
  back as "Press <Super>k", which the row shows as "Super+K". The key opens Go To with the focus in its field.
  KDE Plasma 6.8: Set… opens "Global Shortcuts Requested", listing only the new action (Meta+K filled in for Go To)
  with See Other Shortcuts…; the key comes back as "Meta+K". On both, a key already set is bound again silently, and
  a bind that leaves an action out removes its key, hence every bind carries the whole set.
- **On the Mac** (MR2, 2027-01-01): a key the person records in Settings, General, Outside Cera, "Go To from Anywhere",
  **off until they do, and never a key of Cera's own** (the Mac has no desktop dialog to press it in, so this row has
  a recorder: Record, then the key, Clear; the core's words refuse a key without ⌘, ⌃ or ⌥, one the system keeps and one
  of Cera's apps', `cera_core::hotkey`). A key is named as its keycap reads on the person's own keyboard layout with no
  modifier (⌥⌘Æ and ⌃⌥< on a Danish keyboard, ⇧⌘7 rather than the / it types; FF, 2027-01-01). The core process registers it with the system (Carbon's hot key, which asks for
  no permission and sees no other key) and only says that it was pressed and which of Cera's apps was in front. **Go To
  opened from anywhere is the same Go To, under the same rules** (its test, "What Go To is for, and its rules"): one of
  Cera's apps in front shows that app's own Go To, the thing in view first; none in front shows the card alone in a
  panel in the upper part of the screen under the pointer (`Here::Outside`, no key on a row), closing with Escape at the
  top, the key again or the panel losing the key; with no app of Cera's running the core opens the first app whose window was open at quit (Mail if none)
  with no window and shows the card (`-goToOnly`), and the windows come only when a row leads into one. Opening it asks
  Proton nothing.

## Keyboard shortcuts

The full table, with each key's source, status and the clashes it was checked against, is `docs/shortcuts.md`
(adopted 2026-12-26). The scheme in short:

- **No single-letter keys** (maintainer, 2026-12-26); Go To (⌘K, Ctrl+K) names every command and shows its key. None
  is bound: the core's tests hold every key of every window to it, and `tools/shortcuts-check.py --check` (the docs'
  checks) every literal binding in the app.
- **One letter, one idea, both platforms:** ⌘X is Ctrl+X, ⇧⌘X is Ctrl+Shift+X, ⌥⌘X is Ctrl+Alt+X, unless a
  platform's own key or a clash says otherwise, and the table says which.
- **⌘ is the act, ⇧⌘ its variant, picker or container** (Reply and Reply All, Go To and message mode, New Event and
  New Calendar). **⌃⌘ is Mail's "put this message somewhere"** on the Mac (Archive ⌃⌘A, Label As ⌃⌘L, Snooze ⌃⌘H,
  Move to Pinned ⌃⌘1 to 9); GNOME takes Geary's key or a free Ctrl letter (Ctrl+E, Ctrl+B, Ctrl+H). **⌥⌘
  (Ctrl+Alt) is windows, panes and the rarer sibling.**
- **Triage:** Move to… ⇧⌘M, Ctrl+Shift+M (the maintainer's); Archive, Label As, Snooze, Mark as Read, Star, Spam,
  Trash each on one key; next and previous message from anywhere on Alt+Down, Alt+Up and ⌃⌘↓, ⌃⌘↑; next unread
  with Shift on GNOME, ⌥⌘↓, ⌥⌘↑ on the Mac; ⌘Z undoes.
- **Areas** as Vox Nubis's: Alt+1 to Alt+4 on GNOME, ⌃1 to ⌃4 on the Mac (sidebar, list or grid, item, reply).
- **Keys follow the window:** ⌘N is New Message, New Event or New Contact; ⌘1 is a pinned row in Mail and Day in
  Calendar, as Apple's apps split them. **Text first:** in the composer its editing keys win (⌘K adds a link), and
  Escape gives the window's keys back.
- **Keys native to the keyboard** (maintainer, 2026-12-27): on GNOME the keys follow the keyboard's layout, read from
  the keymap GNOME and KDE Plasma both send (GDK's keyboard device), and a Danish keyboard has a map of its own: Quote
  More and Quote Less on Ctrl+> and Ctrl+< in the brackets' place (AltGr+8 and AltGr+9 there), Zoom In on Ctrl+plus
  alone (`docs/shortcuts.md`, section 7). A switch of layout binds the keys again at once; Go To, the menus, the
  tooltips and the shortcuts dialog say the keys of the layout in use. The Mac's menus are matched by AppKit by the
  character a key types, and every key a Mac menu holds is one a Danish Apple keyboard reaches without ⌥, which a test
  holds to (`keymap::danish_mac_reaches`), so the core keeps no map for them (D-0075, 2027-01-01; seen on test VM 2
  with the input source switched between U.S. and Danish while the apps ran: the menus, Go To's rows and the Help
  list say the same keys, ⇧⌘7 makes the numbered list, and ⌃⇧7 recorded as Go To's key opens it). The one key an app binds
  itself that was out of reach is Settings' Back, ⌘[ (⌥8 there): on a Danish input source it is ⌘Æ, the key System Settings and Safari show for Back there (not ⌘<: on an
  ISO keyboard that is the system's Cycle Through Windows; `cera_wire::keys::settings_back`), read by the apps from the system's active input source and switching with it, no
  setting.
- Listed in the shortcuts dialog (GNOME, Ctrl+?) and Help ▸ Keyboard Shortcuts (Mac, read from the menus). GNOME's
  dialog is made from the command tables for the layout in use: each window's keyed commands once, then General (the
  windows, Go To (Ctrl+K, in the composer too, where Add Link… is Ctrl+L), Preferences…, the dialog itself, Close and Quit);
  the composer's list keys, which its text handles itself, are listed too.

## States

Show what is there, say what is awaited, never block.
- **Empty:** a status page with the place's icon and a plain title: "No Messages" (or "No Mail" on the Mac, Mail's
  word), "No Message Selected" with the place's counts, "3 Messages Selected", "No Events", "No Contacts" with New
  Contact…, "No Card Selected", "No Results" with "Search All Mailboxes" when the scope was narrow.
- **Loading:** what the store has draws at once. A list waiting for its first page shows a spinner in its place, and a
  conversation waiting for its messages the same (GNOME: the page is the empty list or column at once and the spinner
  comes only after 300 ms, as the Calendar's does, so an answer from the store never flashes one); more rows load with
  a spinner row at the foot; a message body waiting shows its head at once and a spinner where the body goes. Never a
  full-window spinner, never skeleton rows. **A body is placed once** (GNOME, 2026-12-27): its place in the card has
  the height it had when last measured (kept for the run), or a guess from the length of its text that is never taller
  than the window, so what follows it does not move when it has loaded; the measure after loading corrects it, and a
  body measures again later only if it has pictures still to come.
- **Offline:** said once per window: "Offline. Changes are sent when Cera is back online." with when the mail shown
  was fetched. Actions still apply at once and queue, each queued item with a clock and "Waiting to send". What
  Proton must decide (sending, invitations, events with invitees, other occurrences) is refused offline with the
  reason, never queued to surprise later.
- **Offline in Mail, and Cera stopping (GNOME, 2026-12-27):** a list that cannot ask Proton for more (offline, or the
  request guard stopping the kind) keeps the rows this computer has and says so in one banner over it, not a toast for
  each page: "Offline: showing what this computer has. More loads once Cera is back online." or "Cera stopped asking
  Proton for a while: showing what this computer has." It asks nothing meanwhile, and asks once more when the account
  is back (or the stop's cool-down has passed), by itself. A conversation not on this computer says "Offline" with
  Try Again, and opens by itself once the account is back, if still shown; a body that could not open says why in
  words with Try Again. Try Again is offered only where trying again can help (offline, Proton busy, Cera's stop), never
  with the SDK's own wording ("No connection").
- **Proton slow or refusing:** "Proton asked Cera to wait. Trying again at 14:05", no repeated attempts in the
  person's face; in maintenance, the same with no button; Proton refusing this version: "Proton no longer accepts this
  version of Cera" with Update.
- **One banner, said once (GNOME, 2026-12-28):** a window has one banner, for the most pressing of what is true of it:
  Proton refusing this version ("Proton no longer accepts this version of Cera", with Update, which opens Cera's
  releases), offline, Cera's own stop, Proton asking Cera to wait ("Proton asked Cera to wait. Trying again at 14:05",
  no button), Proton not answering ("Proton is not answering as it should. Cera tries again by itself."), and the
  account's auto-reply being on. The core decides which (`cera_core::states`), from the SDK's network monitor and what
  Proton last answered an account's request; it asks Proton nothing, so a window may look as often as it likes (the
  banners look every two seconds). The words differ by window only where what the window can do does (Mail: more
  loads once back online; Calendar: changes are sent; Contacts: edited once back online). A list that cannot ask for
  more says so through its window's banner, never a banner of its own, and one with nothing on this computer yet is
  the status page "Offline" (or "Cera Stopped Asking Proton"), never "No Messages", which would say what is not known.
  An error that a notice says is not also a toast. The auto-reply notice ("Auto-reply is on: Proton answers the mail sent to this account.") shows while Proton is
  answering the account's mail with one: read once in the run a few seconds after start (the web app's mail
  settings read) and again whenever Preferences reads or saves it; a fixed one only between its start and end.
- **An account's problem in the sidebar (GNOME, 2026-12-28):** a mark at the account's heading, in the warning colour
  (the offline symbol when offline), with the words as its tooltip and its accessible description; the same word the
  banner says, shorter.
- **"Updating…" (GNOME, 2026-12-28):** a small spinner in a pane's header, "Updating…" as its tooltip, only while
  what the pane shows from the store is being asked of Proton afresh by the person's own look (a list's first page,
  a calendar period the store already holds) and the answer takes more than a second; gone when the store rings.
  The person's Refresh shows it in every window at once, while it asks ("Refresh"); Contacts' is in its list's header.
  Never for a background fill, never a full-pane spinner. An empty list of contacts offers New Contact….
  **On the Mac (MR)** the same rules, the core's (`states::ListUpdating`, `remote::frame`), drawn as a small spinner in the
  title bar of each window of the app, at its trailing edge, with "Updating…" as its tooltip and description: the
  window has no pane header to hold it. Cera Mail's Dock icon carries the unread count (Inbox Only, All Unread, None)
  and Cera Calendar's the invitations waiting; Calendar's icon shows today's date while the app runs.
- **One item failed:** undone in place, with its reason and Retry (a message: Retry, Edit, Delete; an event: Try
  Again, Undo Change).
- **Signed out:** as "Sign-in and accounts". **No keyring:** Cera keeps nothing and signs in each time, and says so.
  On KDE Plasma the keyring is KWallet's, which may ask to make a wallet the first time.
- **Keyring trouble at the start** (2026-12-29): the keyring's own prompt asks to unlock it as Cera starts (KWallet's
  password dialog, the login keyring's); while it is open the start's page says "Waiting for the Keyring", "Unlock the
  keyring in its window to open your mail." in place of "Opening…". The start never stays on "Opening…": a keyring that
  does not answer is said so within 25 s (five minutes while its prompt is open). The Mail window then shows an
  `AdwStatusPage` with the keyring's icon, saying in plain words what is wrong; each begins "Cera keeps the key to your
  accounts in the keyring (the login keyring on GNOME, KWallet on KDE Plasma)." where the keyring is the trouble:
  - **"The Keyring Is Locked"** (locked, or its prompt dismissed): "… Unlock it to open your mail."
  - **"The Keyring Did Not Answer"**: "… It did not answer in time. Unlock it, or try again in a moment."
  - **"The Keyring Could Not Be Used"** (any other error): "… It said: " and the keyring's words.
  - **"The Key to Your Accounts Is Missing"** / **"The Key to Your Accounts Cannot Be Read"** (the keyring answered,
    with no key or with something that is not one): "The keyring answered, but the key Cera keeps there for your
    accounts is gone (what it holds for Cera is not the key to your accounts), so they cannot be opened on this
    computer. Remove them from Cera, then sign in again to add each back."

  The buttons, stacked and centred as pills: **Unlock** (suggested; asks the keyring to unlock, which shows its
  prompt, then opens), **Try Again** (opens again; suggested when there is no Unlock), and **Remove Account…**
  (destructive; "Remove Accounts…" with several), offered at once for a key missing or unreadable and from the second
  failed try in a row for the others, then with " If it keeps failing, remove the account from Cera and sign in
  again." after the description; never with no account kept. Unlock is not offered where the keyring answered. Remove
  asks first, an `AdwAlertDialog`: "Remove the Account From This Computer?", "Cera forgets the account and its mail,
  calendars and contacts kept on this computer. Nothing at Proton is deleted: sign in again to add it back.", Cancel
  (the default) and Remove Account (destructive); with several, "Remove the Accounts From This Computer?", "Cera
  forgets every account kept on this computer and their mail, calendars and contacts kept here: one key in the
  keyring opens them all. Nothing at Proton is deleted: sign in again to add each back." Removing needs no keyring and
  opens on the sign-in. Nothing kept is lost or made anew without the person's Remove (`review/cera/kde-keyring-locked.png`,
  `review/cera/gnome-keyring-*.png`). Flatpak: the same page; the Secret portal's prompt is the host keyring's.
- **On GNOME:** window-level state in one `AdwBanner` (the most pressing); one item's result in a toast with Undo or
  Retry; empty panes as `AdwStatusPage`.
- **On the Mac:** notices as rows in the list's first section and lines at the sidebar's foot, no banners or toasts
  (the family's macOS 27 look); empty panes as `ContentUnavailableView`; failures in the item's row or popover.

## The website

Cera's page, at `jakob.hviid.phd/cera` and in `jakob.hviid.phd/software` below Vox Nubis, is built from `site/` on
Vox Nubis's and Verso's pattern (their DESIGN.md, "The website"), with an identity of its own from Cera's icon:
- **The app icon's tones** (maintainer, 2026-12-29). The page is Ivory (`#f8f1e4`); every card is white paper
  turning to `#fbf4e7`, with the icon's lower edge (`#c7b592`) below it as GNOME's launchers have, and every picture
  sits on the same paper; the one band across the page, the keyboard, and the footer are Ink (`#322d3a`). The text is
  Ink's (`#1b1920`), and the dot's red wax (`#c62a26`) is the accent: the buttons, the ticks, the rules over privacy's
  points, and the dot (`site/seal.svg`, drawn as on the icon) marking each section and as the tab's icon; red words
  (links, the eyebrows) are its deeper `#a8241f`. Flat as the icon is: no grain, no wood. Headings in the system's
  serif, as a letter's; the text in the system's sans. By night the page is Ink (`#17151b`), the cards Ink's lighter
  tone (`#322d3a`), the band and the footer darker still, the text Ivory (`#fbf3e6`), the red words the dot's lighter
  `#ff9a82`. Never Proton's purple or shapes. The shared link's card (`site/social-preview.html`, rendered as
  `social-preview.png`) wears the same.
- **The app icon is the brand:** Ivory, in the light and in the dark alike, in the bar and the hero, with Calendar's
  and Contacts' own launchers' icons beside it and on their windows' cards.
- **What it says:** the three windows and what each does, keyboard first with Go To (typeset from the window's own
  rows, not drawn up), search on this computer, the desktop (the top bar's menu, notifications, the system calendar
  and address books, the default mail app, KDE Plasma), privacy (Proton's own sign-in page, never the password;
  decrypted only here; sandboxed messages; gentle with Proton), and getting it. The non-affiliation notice under the
  hero and in the footer, with the AI disclosure, the credits and the AGPL with the grant to Proton.
- **Honest about each platform:** only what docs/parity.md has Built on GNOME, and the Mac shown as coming. No link to
  Proton's website stands in for a feature.
- **Light or dark** as the system says, until the switch in the bar chooses; the choice is kept for the next visit,
  and the pictures with a dark version follow it.
- **Measured:** text keeps 5:1 on every ground it stands on, in both appearances (the least are the buttons' white on
  the red when hovered, 5.0:1, and Go To's dimmed text on its lit row in the dark, 5.1:1).
- **Responsive** from 390 pixels wide: one column below 920 pixels, the launchers first; below 520 pixels the cards
  closer to the edge and each command its full width under its Copy button.
- **Accessible:** a skip link, landmarks, every section labelled by its heading, alt text on every picture that says
  what it shows, focus rings in the dot's red, and smooth scrolling only without reduced motion.
- **Fast and private:** one HTML file and one stylesheet, the system's fonts, no framework, nothing loaded from
  elsewhere, no cookies and no counting; the pictures WebP, loaded as they come near.
- **Built for the releases there are** by `site/build.py`: Linux's card has the stable channel (a green dot) and
  beneath it, past a dashed rule, the beta (an amber dot), each with the Homebrew cask, the Flatpak and the tarball;
  before the first stable release the beta comes first and stable says it is yet to come. Published by
  `ci/release.sh page` and at the end of every publish, to the `gh-pages` branch.
- **The pictures** (`site/screenshots/`, `{{shot NAME|ALT}}` in the page) are of the app on the lab accounts, with
  no address showing; one not taken yet leaves its place out, and `--placeholders` marks it for looking at the
  layout. ROADMAP.md, "Releases", lists those to take.

## Facts this design rests on

Checked on 2026-12-26:
- **`AdwSidebar`** is new in libadwaita 1.9, prefix and suffix in 1.10; it has sections, context menus and drop
  targets; its documentation shows no nesting, collapsible sections or check buttons (libadwaita's API docs). So
  Mail and Calendar keep custom sidebars, and the 1.8 floor holds.
- **Proton Mail's Categories** (Primary, Social, Promotions, Newsletters, Transactions, Updates; Primary always on,
  Transactions and Updates off by default) launched in August 2026, on the web and mobile apps (Proton's support page
  and blog; It's FOSS, AlternativeTo). The SDK exposes them, for the Inbox only (checked 2026-12-26).
- **Proton Calendar's booking pages** exist on paid plans (one page on Mail Essentials, Plus, Unlimited, Duo, Family;
  25 on Workspace and Meet Professional), made in the web calendar's sidebar, links under
  `calendar.proton.me/bookings#` (Proton's support page). Proton's API lists, makes, changes and deletes them
  (`calendar/v1/booking`, WebClients' `calendarBookings.ts`), each page's words sealed with a password derived from a
  secret only its link holds; a free plan's list is empty (lab account A, 2026-12-28).
- **Apple Mail on the Mac has categories** since macOS 15.4, shown with View ▸ Show Mail Categories (Apple's Mail
  guide).
- **Mac keys** marked ✓ in the table were read on Apple's Mail, Calendar and Contacts keyboard-shortcut pages, which
  offer macOS 27 first without stating it. They brought in Calendar.app's ⌘R, ⌘I, ⌥⌘I and ⌃⌥-arrows, Mail's ⌘L and
  ⌘0, and Contacts' ⇧⌘L and ⌘[ ⌘]; they showed Mail's ⌥⌘I (append messages) and ⌃⌘L (apply rules), which Cera
  reuses as it has neither command. Not on those pages, so **unverified:** Mail's ⌘1 to ⌘9, ⌃⌘1 to ⌃⌘9, ⌥⌘F, ⇧⌘L,
  ⇧⌘H, ⌥⌘U, ⌥⌘C, and Calendar.app's ⌥⌘N.
- **The Notification portal** has `display-hint` with `hide-content-on-lock-screen` since its version 2, and no
  calendar category (only `alarm.ringing` and others), so reminders take high priority instead. GLib's
  `GNotification` has no way to set the hint; GNOME Shell keeps a notification's words off the lock screen unless the
  app's `details-in-lock-screen` (GNOME Settings, Notifications, the app's Show Details) is on, off by default.
  **The Background portal's** `SetStatus` (version 2) takes at most 96 characters.
