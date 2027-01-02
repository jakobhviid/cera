# The Mac app's design audit, beside Apple's Mail, Calendar and Contacts

The designer's pass on the Mac app (D-0148, the maintainer, 2027-01-02), part one: every Mac window of Cera Mail, Cera
Calendar and Cera Contacts, and Settings, the menu bar item, the composer, the popovers and the sheets, looked at on a
Mac test VM beside Apple's own apps holding the same kind of data. Each finding says what is wrong, the native way to
fix it, and whether it is built in this pass, kept, or left to the maintainer. D-0149's question is asked of every
control: where macOS has a control that does, or nearly does, what is needed, Cera uses it, fed by the core; where
none fits, Cera's own stays and says why.

**How it was looked at.** macOS 27.2.1 on test VM 2, dark appearance, a Dev build of develop at 18830e91 with both lab
accounts signed in on their kept sessions. Apple Mail read a local IMAP account holding eight test messages, Apple's
Calendar and Cera Calendar the same eight test events (the week of 4 January 2027, one all-day, two overlapping), and
Apple's Contacts three test cards. Every window was zoomed to the same screen, and each pair was taken the same size
and in the same place. The request count stayed at the event loops' steady rate (about eight a minute for each
account) through the whole audit.

**The pictures** are in the maintainer's review folder, not in the repository: `review/cera/w30p1-NAME-cera.png` and
`w30p1-NAME-apple.png`, NAME as each finding gives it. Lab addresses are not masked there (D-0128); they are here.

**Status** in the tables: *build* is fixed in this pass, in the order at the end; *fixed* is built, with its picture
after the fix (`w30p1-NAME.png` too); *parked* waits for another package, named; *kept* stays as it is, with its
reason. What was *to decide* the maintainer settled (D-0156, 2027-01-02): measured by Apple's current guidelines and
modern apps (Photos, the macOS 26 look), not by Mail where it is dated.

## Cera Calendar

The maintainer's three items of D-0144 come first (C1 to C3); what D-0144 names as already so on develop was checked
and is so: the pair of calendar list and Invitations, + alone, search a round button at rest, back, Today and forward
as separate buttons, the title's month bold and year regular, W53 in the corner, the time with its clock, the shared
and subscribed glyphs at a row's end. None of that is changed.

| # | Pictures | What is wrong | The native way, and the fix | Status |
|---|---|---|---|---|
| C1 | `cal-tiles`, `cal-week` | Events in Week and Day are fainter and smaller than Apple's. Measured side by side in dark: Apple fills a tile with the calendar's colour at about 31 per cent over black (a deep blue for a blue calendar) and writes the title and the lines in the calendar's own colour, bright; Cera fills with about 30 per cent of the colour over the grey ground, which reads as grey-violet, and writes in a pale ink. Apple's title is about 12 points semibold and its lines 12 points regular; Cera's are 11 bold and 10 regular. | Tiles as Apple's: the fill mixed from the colour toward the window's ground as Apple's is (dark and light measured), the title and lines in the colour itself, lifted only as far as contrast needs; the title 12 semibold and the lines 12 regular (`CalendarModel.tileFont`, which the core measures lines with). The mix is the core's (`cera_core::colours`, `calendar_window::soft_tints`), with a Mac-only tint so GNOME's soft tiles stay as they are. | fixed (D-0144, 3), after: `g1-tiles-cera` |
| C2 | `cal-year` | Year is packed into the top third of the window with caption-sized numbers; each month is as tall as its weeks, so the rows of months do not line up; days outside the month are blank; no week numbers though the preference is on (the mini month shows them); the month names are in the ordinary colour, only the current one red; weekdays are two letters; today is a red square. Apple's fills the window: twelve months of six rows each, large numbers, month names in red, outside days dimmed, weekend days dimmed, one-letter weekdays, today a red circle. | Year as Apple's, keeping the activity shading the maintainer likes: six rows for every month (the core's `year_rows` gives outside days their numbers, dimmed, and no shading), a week-number column when the preference is on, the grid filling the window, months in red, today ringed. There is no native year view in AppKit or SwiftUI; this stays Cera's own drawing. | fixed (D-0144, 2), after: `g1-year-cera` |
| C3 | `cal-sidebar` | With one account the sidebar heads its calendars by kind (My Calendars, Shared with Me, Subscribed, Holidays) where Apple's has one level, the account, with each calendar's kind told by the glyph at its row's end. With two accounts Cera already heads by account. | The account is always the one header; the calendars in the core's kind order under it with their glyphs, no kind headings on the Mac (`calendar_window::sidebar_rows`; `calendar_sidebar::kind_headings` stays for GNOME). | fixed (D-0144, 1) |
| C4 | `cal-search` | Search, once opened, is a plain rounded text field: no magnifier, no clear button, its placeholder cut off at 240 points. | The toolbar's native search field (NSSearchField, as Apple's Calendar and Mail have), fed the core's placeholder and finds; the finds list under it stays the core's, with Go To's rules. | build |
| C5 | `cal-popover` | A selected event is drawn with a 2-point accent ring around its soft fill; Apple's selection fills the tile solid in the calendar's colour with white text. | Selection as Apple's, the core giving the selected tint. | fixed, to confirm (D-0157), after: `g1-selected-cera` |
| C6 | `cal-month` | Month's weekday heads are small and centred (Apple's are larger and at each column's trailing edge); events are a dot, a bold time and a title, where Apple's are a coloured bar, the title, and the time at the trailing edge in grey; the days of the months around are on a lighter ground where Apple's dim only their numbers; Cera shows five weeks for January 2027, Apple six; Apple writes a month's first day as "1 Feb". | Month as Apple's: the heads, the bar and trailing time, outside days by their numbers only. The weeks shown and "1 Feb" are the core's (`month_rows`). | build |
| C7 | `cal-week` | The sidebar pair (calendars, Invitations) shows no selected state: nothing tells which list is open. | A segmented control of two (NSSegmentedControl, or SwiftUI's segmented Picker) in the sidebar's toolbar, as Apple's Calendar draws its own pair, selected state included. | build |
| C8 | `import-sheet-cera` | Import… opens a sheet of Cera's own before the file chooser. | The open panel itself, with the calendar to import into as its accessory view (NSOpenPanel.accessoryView), as Apple's apps ask for a destination. | build |
| C9 | `cal-popover` | In an event's popover the calendar is a line of text with the account's address after it; Apple's is a pop-up button with the calendar's colour dot. The invitees have a heading and a dark text field in a box; Apple's is one quiet row, "Add Invitees". The title opens selected, as for typing. | The calendar as a native pop-up (a Picker with the menu style), the account only where two have a calendar of that name (the core's label); invitees as one row; the title not selected until clicked. | build |
| C10 | `cal-week` | Overlapping events: Apple cascades them, each a little to the right of the one it overlaps. | Cera's overlap layout is shared with GNOME and designed (DESIGN.md, the week grid); it reads as well. | kept |
| C11 | `cal-newevent` | The new event card. | Kept as D-0130 settled it. | kept |
| C12 | `cal-day` | Day with its detail pane. | Kept as D-0040 settled it; its tiles follow C1. | kept |

## Cera Mail

The maintainer's items of D-0147 come first (M1, M2, and the composer, K1 to K7).

| # | Pictures | What is wrong | The native way, and the fix | Status |
|---|---|---|---|---|
| M1 | `mail-toolbar`, `mail-window` | The toolbar is not Apple Mail's: New Message and the filter sit over the list, there is no Get Mail, Move to Spam is only offered in Customize Toolbar, and search shares the trailing end with the person inspector's button. Apple's, left to right: the sidebar button; the list's title with the filter and More; a capsule of Get Mail and New Message at the content's start; Reply, Reply All, Forward; Archive, Trash, Move to Junk; Move and Flag menus; search at the end. | As Apple's: Get Mail (the core's Refresh) and New Message in one capsule at the content's start, Move to Spam beside Archive and Trash by default, the filter alone over the list. The toolbar's items and their order are the core's (`mac_menus`, the toolbar rows). | fixed (D-0147, 2), after: `g2-toolbar` |
| M2 | `person-pane-cera` | The person inspector opens blank with a spinner, and closes on a click elsewhere. | Removed from the Mac with its toolbar button and ⌥⌘I; the person popover on pressing a person and Cera Contacts' card serve instead. | fixed (D-0147, 3): the inspector, its button, ⌥⌘I and View's Show and Hide Person Pane gone, with the core's rows for them (`person_pane`, the two commands) |
| M3 | `mail-head`, `mail-window` | The reading pane puts the message in a card with a frame and a margin round it, its header a small line over it; Apple Mail's message fills the pane, the header a large picture with the sender, the subject and To under it, the date at the trailing edge. | The message as Apple's: full width, its header as Apple's: no card, a rule under the head and under each message, the picture at 40, the sender bold over the subject over the recipients, the account's label and the time at the trailing end; the tint a bar at the head's leading edge. The body keeps the core's column (900 at 100%, the maintainer's of 2026-12-28), decided by me, to confirm. | fixed (D-0156), after: `g2-head` |
| M4 | `mail-window` | A list row shows the account's whole address at its trailing edge, before the date, and no preview line; Apple's rows are the sender, the subject and two lines of preview, with the date alone at the trailing edge. | Rows as GNOME's, as D-0156 settled: the preview in Relaxed alone, as D-0106 settled it (already so; the row's spoken label ends with it, the core's `row_words`); the account's label in the dim text, never in its tint; the hover buttons hiding the label and the time by opacity. The label's 14 characters and the tint bar at the row's leading edge are the account marking, parked with Mail unified (D-0166). | fixed in part, after: `g2-list`; the account marking parked (D-0166) |
| M5 | `mail-window` | The sidebar's unified mailboxes with a disclosure for each account's own. | D-0166 makes each merged place one unified list on both platforms: the disclosures go, the account becomes a section of the one filter menu, and Pinned no longer takes an account's own place. The core's rules come with W34P2. | parked (D-0166's package) |
| M6 | `mail-toolbar` | Search is Cera's own field in the toolbar, with its chips and the core's suggestions. | Designed (DESIGN.md, Mail's search field, and Go To's rules): NSSearchField's own token and suggestion menus cannot carry the core's list and its rules. It is kept, and looks as the native field does. | kept |
| M7 | `mail-window` | The list's filter button opens Cera's own menu of filters and the sort, with "…" items. | D-0156: one filter button whose menu holds the filters, the sort and any view choices, laid out as Photos' (sections with headings, check marks), no "…". Its contents are the core's and change with D-0166 (the Accounts section), so it is built with that package. | parked (D-0166's package) |

## The composer

| # | Pictures | What is wrong | The native way, and the fix | Status |
|---|---|---|---|---|
| K1 | `composer` | The window's title "New Message, " and the account's address, cut off, where Apple's composer has no title. | No title (the window keeps one for the Window menu and Mission Control, hidden from the title bar). | build (D-0147, 4) |
| K2 | `composer` | The toolbar holds Attach, a lock, an expiry menu and a More menu; Apple's holds Aa (the format strip), the header fields menu, Attach, and Send Later. | As Apple's: Aa; a header fields menu (Cc, Bcc); Attach; Cera's password and expiry (Proton's, which Apple has no place for) in one group; no More menu. What More held goes to the menu bar: Rich Text or Plain Text in Format, Attach Public Key and Request Read Receipt in Message, Insert Free Times and Booking Link in an Insert submenu of Edit. The Mac's menu bar has no composer items yet (they are only in More and the buttons), so the core's Mail menus gain them, served while a composer is the key window. | build (D-0147, 4) |
| K3 | `composer` | The formatting is a row of small borderless symbols at the window's bottom; Apple's is a strip at the top of the text, opened with Aa: paragraph style, font, size, colours, B I U S as a segmented control, alignment, lists. | A strip at the text's top opened from Aa, made of AppKit's own segmented controls and pop-ups for what Proton's HTML carries (bold, italic, underline, strike, lists, indent, link, remove formatting). Not NSTextView's inspector bar: it offers fonts, sizes and colours the core does not carry into the sent message. The words and the commands are the core's (`composer_commands`). | build (D-0147, 4) |
| K4 | `composer` | A trash button at the bottom left, beside the saved state. | No trash: Discard Draft moves to the File menu on ⌘⌫ (D-0147 took it to be there already; it was not). The saved state, which Apple does not show, as a small line only while it says something (saving, a problem). | build (D-0147, 4); the saved line decided by me, to confirm (D-0157) |
| K5 | `composer` | Cc is always shown and Bcc on ⌥⌘B; Apple shows Cc and folds Bcc, both chosen from the header fields menu. | Both folded away by default, as on GNOME, shown from the header fields menu or their keys, and shown when a draft has them (the core's show-cc and show-bcc). | build (D-0147, 7) |
| K6 | `composer` | The signature is drawn dim grey in the composer. | Undimmed, in the text's colour, as DESIGN.md and GNOME have it, and checked to go out in the text's own colour. | build (D-0147, 5) |
| K7 | `composer` | The labels ("From", "To", "Cc", "Subject") are right-aligned in a column; Apple's are "To:", "Cc:", "Subject:" at the leading edge, the field after them. The labels are written in Swift. | As Apple's, the words the core's. | build |
| K8 | `composer` | Send is a menu button with a paper plane; Apple's is a round button with an arrow, Send Later a menu of its own. | Send as Apple's, Schedule Send in its own menu beside Attach (the core's offers). | build (D-0147, 4) |
| K9 | `composer` | The recipients are tokens Cera draws itself (`RecipientsLine.swift`), where AppKit has NSTokenField. | D-0149 asks for the native field. NSTokenField's completions are a list of plain strings: they cannot carry the person's picture D-0147 (6) asks for, or Go To's rules. The way: NSTokenField for the tokens and the typing, its completion turned off through its delegate, the core's suggestion list drawn under it as now. | build (D-0156), group 3 |

## Cera Contacts

| # | Pictures | What is wrong | The native way, and the fix | Status |
|---|---|---|---|---|
| N1 | `contacts` | The list column is narrow (about 150 points), where Apple's is as wide as the card; names and the account's label are cut off. | The column's ideal width as Apple's, resizable, remembered (SwiftUI's `navigationSplitViewColumnWidth`). | build |
| N2 | `contacts` | Two cards of the same name show the account's address after the name, cut off after a few letters. | The core's short account label, and only where two accounts hold cards (as the Calendar's sidebar). | build |
| N3 | `contacts` | The card's actions are small symbols with captions under them in the accent colour; Apple's are round buttons with no captions, the name in the help tag. | Round bordered buttons, the captions as help tags and accessibility labels (the core's words). | build |
| N4 | `contacts` | "Contact groups need a paid Proton plan" under each account in the sidebar, and again on the card. | Said once, where a group would be made (the card's Groups row); not in the sidebar. | build |
| N5 | `contacts` | Apple's card has a poster (the picture large on a coloured ground). | Proton's cards carry no poster; the picture as now. | kept |

## Settings, and the menu bar item

| # | Pictures | What is wrong | The native way, and the fix | Status |
|---|---|---|---|---|
| S1 | `settings` | The sidebar is too narrow: "Privacy and…" and the search field's "Search Setting" are cut off. Apple's System Settings' sidebar is about 215 points. | The sidebar as wide as its longest row, as Apple's. | build |
| S2 | `settings` | Sync repeats "Show Events in the System Calendar" three times, once as a box with no control in it. | One row for each account under one heading, the account's label as the row's title. The words are the core's settings rows. | build |
| B1 | `menubar-panel-cera` | The menu bar item has no Check for Updates… and no notification when an update is found. | D-0147 (1): outside this pass, in its own package. | kept (not this pass) |

## Where Cera drew its own control (D-0149)

| Cera's own | Where | The native control | What happens |
|---|---|---|---|
| Recipient tokens | `Composer/RecipientsLine.swift` | NSTokenField | K9 (D-0156) |
| The format bar | `Composer/ComposerView.swift` | Segmented controls and pop-ups in a strip (Apple Mail's) | K3, built from native controls |
| Send menu button | `Composer/ComposerView.swift` | A round bordered button, a separate menu | K8 |
| Calendar's search field | `Calendar/CalendarWindow.swift` | NSSearchField | C4 |
| The sidebar pair | `Calendar/InvitationsSidebar.swift` | A segmented control | C7 |
| The import sheet | Cera Calendar, Import… | NSOpenPanel with an accessory view | C8 |
| The popover's calendar line | Cera Calendar, the event popover | A pop-up button | C9 |
| The card's action buttons | Cera Contacts | Round bordered buttons | N3 |
| Mail's search field | `Mail/Viewer/SearchField.swift` | NSSearchField | kept (M6) |
| Go To and the pickers | both | none: Go To's rules need the core's list | kept |
| Year, the mini month, the Week and Day grids | `Calendar/CalendarGrid.swift` | none in AppKit or SwiftUI | kept, drawn as Apple's |

## What is kept, and why

Everything D-0144 names as already so on develop; the Week and Day grids' layout and overlap (shared and designed);
the new event card (D-0130) and Day's detail pane (D-0040); Mail's search field and Go To; the contact card's picture.
Cera's words for what Proton has and Apple has not (a message's password and expiry, Schedule Send, encryption) stay,
in Apple's places for them.

## The order of the fixes

1. Cera Calendar, D-0144: the sidebar (C3), Year (C2), the tiles (C1). Done.
2. Cera Mail, D-0147 and D-0156: the toolbar (M1), the person inspector removed (M2), the message as Apple's (M3), the
   rows (M4, in part).
3. The composer, D-0147: no title (K1), the toolbar with Aa and the header fields menu, More's items in the menu bar
   (K2), the format strip (K3), no trash (K4), Cc and Bcc folded (K5), the signature (K6), the labels (K7), Send (K8),
   the native token field (K9).
4. The rest of Calendar: search (C4), the sidebar pair (C7), Month (C6), the popover (C9), Import (C8); reminders
   (D-0109: a click selects, a double click, a force click or Return opens the popover, a repeating reminder's future
   instances dimmed).
5. Contacts (N1 to N4) and Settings (S1, S2); the Proton Meet group's footer note (D-0161, its words the core's with
   W31P6); the Mac halves of W31P2: every delete action marked destructive (D-0135) and the one colour picker (D-0104)
   (the Relaxed row's VoiceOver label ending with its preview, D-0106, is already so: the Mac reads the core's label);
   the Meet window's tiles growing to fill it (D-0107, Vox Nubis's SwiftUI layout, D-0113) and quitting Cera Mail
   during a meeting asking "Leave the Meeting and Quit?".
6. After W34P2: Mail unified's Mac half (D-0166): the merged places' disclosures removed, the account a section of the
   one filter menu (M7), Pinned no longer taking an account's own place, and the account marking in the list (M4's
   rest).
