# The contact card, with a person's history (W22P5)

A modern interface designer's pass over the contact card on GNOME and the Mac, written 2027-01-02 before the build, as
the maintainer asked (D-0062: "there really needs to be a modern interface designer over this with all this
information"; D-0072: "contacts does not really use the space it has available anyway"). DESIGN.md, "The Contacts
window", holds what was built; this note is why it is laid out so.

## What the decisions settle

Followed exactly, from D-0041, D-0062 and D-0072 (DESIGN.md, the contact card, "A person's history"):

- Everything the card shows is derived from Proton's data in the store, nothing kept on one computer, no setting of
  its own, no request to Proton.
- **Recent Mail** and **Upcoming Events** as built; **Recent Events**: the last three ended events with the person
  over the past year, in calendars shown, never cancelled or declined by either, a series once at its last
  occurrence, opening Calendar at the event, "No recent events on this computer" when none.
- **Often Interacting With**: one line of up to three people sharing two or more mail threads or events with the
  person in the past year, only threads and events of ten people or fewer, a series once, known declines left out; a
  contact by name opening their card, anyone else by address.
- **Files From Them**: the last three files of Proton's listable kinds the person sent, each opening its message.
- **Also at Their Organisation**: one line with the count of contacts on the same company domain, free-mail domains
  never, opening Contacts' list filtered to them.
- **My Card**, found automatically: a contact holding any address of an open account, at the top of the list as
  Contacts.app shows it; every address on it left out of Often Interacting With. No marking, no "this is me".
- **Two columns when wide** (the fields left, the history right), one when narrow.
- Left out: "last contacted", reminders, anything kept on one machine, screen-share hiding, Unanswered, a time zone, a
  setting to exclude colleagues.

## What was read

- **Apple's Layout** (Human Interface Guidelines, last changed 2026-09-09, read from the guidelines' data at
  `developer.apple.com/tutorials/data/design/human-interface-guidelines/layout.json`): "place the most important items
  near the top and leading side of the window"; "Group related items to clearly express related information or
  functions"; "Design a layout that adapts gracefully and consistently" across window sizes; "prefer to keep content
  horizontally centered at very large sizes"; "Use progressive disclosure to make layouts cleaner".
- **Apple's Designing for macOS** (last changed 2026-10-28): "Leverage large displays to present more content in fewer
  nested levels and with less need for modality, while maintaining a comfortable information density".
- **Apple's Lists and tables** (2023-06-21): "Keep item text succinct so row content is comfortable to read"; a row
  that leads somewhere says so.
- **Apple's Contacts on macOS 27** (test VM 2, docs/design/mac-revamp.md, "Cera Contacts"): the picture and name
  centred at the top, round action buttons under them, then each kind of field in a rounded box with its kind small
  over its value, all in one column of fixed width however wide the window is; people's complaints about the card's
  unused space since Tahoe are common (Apple's forums, MacRumors), and the maintainer saw the same in Cera's
  (review/cera/mac-fm2-contacts.png).
- **GNOME's HIG**, "Adaptive" and "Boxed lists", and libadwaita 1.8: `AdwBreakpoint` in an `AdwBreakpointBin` for a
  layout that changes with the space a widget has (not the window's), `AdwClamp` to keep a column readable, boxed
  lists for rows with a heading over each, a row that opens something ends in a `go-next-symbolic` chevron, dimmed text
  for what is missing.

## The layout

The card is read top to bottom and leading to trailing (Apple's Layout): who the person is, what you can do, what you
know of them, then what you did together.

**The head, across the card's whole width, in both widths:** the picture (96), the name, the work line, the account's
label where several, and under it the round actions (Show Mail where served, New Message, New Event With…, Copy
Address), as built. Centred, as Contacts.app and GNOME Contacts draw it.

**Wide, the card's own width 720 or more** (points on the Mac, sp on GNOME: the width the card pane has, not the
window's, so the list's dragged edge and a shown sidebar count): two columns of equal width under the head, 24 apart,
the whole at most 1040 wide and centred (Apple: centred at very large sizes).

| Left: the person's fields | Right: their history |
|---|---|
| Email, Phone, Address, Work, Birthday, Other | Recent Mail (three lines, then Show All Mail) |
| Groups | Upcoming Events (three) |
| Notes | Recent Events (three) |
| Encryption | Files From Them (three) |
| | Often Interacting With (one line) |
| | Also at Their Organisation (one line) |

"Signed" stays at the foot, centred under both columns.

**Narrow, under 720:** one column at most 520 wide, as today: the head, the fields, Groups, Notes, Encryption, then the
history in the same order, then "Signed".

**Why this order on the right.** Mail first, since it is the commonest reason to open a person (and Show All Mail is its
way on); then time forward and back (what is next, what was); then what came from them (files); then the people around
them, which are facts drawn from the above, not lists, so they come last and are short.

**Each section:** its heading (GNOME's `heading` style, the Mac's `.headline`), then a boxed list (GNOME) or a rounded box
(the Mac) of rows, as the sections built so far are.

| Section | Rows | A row shows | A click opens | When there is nothing |
|---|---|---|---|---|
| Recent Mail | 3, then Show All Mail | the subject (bold when unread); who wrote it and when | Mail at the message | "No recent mail on this computer" |
| Upcoming Events | 3 | the title; when and which calendar | Calendar at the event, its card open | "No upcoming events" |
| Recent Events | 3 | the title; when and which calendar | Calendar at the event, its card open | "No recent events on this computer" |
| Files From Them | 3 | the file's name; the message's subject and when | Mail at the message | "No files from them on this computer" |
| Often Interacting With | 1 | up to three people, "Anna Berg, Bob Smith and carl@example.org", each a link | a contact's card; Mail's search for an address | the section is not shown |
| Also at Their Organisation | 1 | "3 other contacts at acme.example" | Contacts' list searched for "@acme.example" | the section is not shown |

Every word in the table is the core's (`cera_core::person_lists`); the platforms draw them.

**The list:** a "My Card" heading at its top, before the letters, with the person's own card (one for each open account
that holds one), not repeated under its letter; it follows the search and the groups as every row does.

## Decided by me, to confirm:

Details inside the decisions, each cheap to change:

1. **The head spans both columns** rather than heading the left column: the person's identity and acts belong to the
   whole card, and it keeps Contacts.app's and GNOME Contacts' look at both widths.
2. **720 as the width for two columns, 1040 at most, equal columns**: two columns of about 340 each are the narrowest
   in which a row's subject and its detail stay readable on one line each.
3. **Often Interacting With and Also at Their Organisation are left out when they have nothing**, while the four lists
   always show with a dimmed line: the lists answer "where would it be", the two lines are facts, and "Nobody" or "No
   one else at gmail.com" would be noise.
4. **Files From Them's row** is the file's name over the message's subject and when it came (who sent it is the card's
   person, so not repeated); inline pictures (a signature's logo) are not files, only attachments are.
5. **Someone who is not a contact in Often Interacting With** opens Mail's search for their address, as Show Mail does
   for a contact: what the card knows of them is mail.
6. **Also at Their Organisation** counts the other contacts with an address at exactly the domain of the person's
   first company address, and opens the list searched for "@" and that domain, so the count and the list agree (the
   list shows the person too, with the others). The free-mail list is the one sender pictures use
   (`cera_core::senders::SHARED_PROVIDERS`), so the two can never disagree.
7. **My Card shows no history**: the history of you with yourself says nothing. Its card is one column of fields at
   any width.
8. **The person pane** (Mail's, on GNOME, and the Mac's inspector) keeps Recent Mail and Upcoming Events only: it is a
   narrow pane beside a conversation, and the rest of the history is a click away on the card.
9. **Counting for Often Interacting With:** a thread's people are every address on its messages with the person (from,
   To and Cc), an event's its organiser and guests; a person is one contact (all their addresses together) or one
   address; the open accounts' own addresses and My Card's are never counted; the most shared first, then the most
   recently shared, then by name.

## Flatpak impact

None: everything is read from the stores the app already keeps.
