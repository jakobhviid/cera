# Go To reviewed: what it was, what happened to it, and two clear paths

A review of Go To on both platforms for the maintainer (D-0175, 2027-01-02: "the two paths and their purpose should be
god damn clear, so one of the MAIN selling points of cera USING IT WITH A DAMN KEYBOARD is never compromised!!!", and
"it can have shared code, but only shared code for the same purpose"). It changes no code. Its plan goes to the
maintainer through the register before anything is built.

**The test** every list on Go To's engine must pass (DESIGN.md, "What Go To is for, and its rules"): **from what is on
the screen, can the person tell exactly what Enter will do, without remembering anything done earlier in the list?**
And principle 9: "Everything can be done from the keyboard, triage above all ... Go To reaches every command by name."

What it rests on: the history of DESIGN.md's Go To sections and of `cera_core::goto`, `one_list`, `pickers`,
`commands`, `mentions`, `remote::goto`, `mac_menus`, `linux/cera/src/goto.rs`, `one_list.rs`, `pickers.rs`,
`calendar/goto.rs`, `contacts/goto.rs`, `message_mode.rs`, `composer/mod.rs` and `mac/Shared/GoTo/`, from 7656e220
(2026-12-26) to 4fba88bf (2027-01-02); the register's D-0173, D-0175 and D-0166; and Go To tried by keyboard on GNOME
(`ind-cera-gnome-1`, the build deployed there at 2027-01-02 18:13 UTC) and on the Mac (test VM 2, the Dev build
202701021554), both lab accounts signed in. The screenshots are in the review folder, `review/cera/w35p1-*.png`. A
test contact with two addresses ("Cera test: W35P1 Peter") was made on lab account A for the check and deleted after;
the request counts stayed at the event loops' 2 to 3 per kind a minute throughout.

## 1. What Go To was

**As first written** (7d068e50, 2026-12-26 12:09, "Go To as Vox Nubis's palette, taken whole"): principle 9, "Keyboard
first"; and in "How the windows link", item 8, still in DESIGN.md today: "Go To (⌘K, Ctrl+K) from any window: places and
labels, people, calendars, dates ("next tuesday" opens Calendar there), events by title, messages by subject, settings,
and the commands that act on what is selected." Its message mode (⇧⌘K, Ctrl+Shift+K) searched mail inside Go To, "local
results first, Proton's below". Move to… and Label As… were pickers on the same engine.

**As first built** (7656e220, 2026-12-26 17:55, GNOME): one list ranked by `quickpick` (copied from Vox Nubis) and
learned per typed text, holding the mailboxes, the people and the command table's commands, with a letter typed in the
list opening it. The Mail window's people were one row per address (the senders of the mail on this computer, then
the contacts as name and address pairs): `goto::person_row(name, address)`, Enter opening the person's actions
(`person_actions(Window::Mail, …)`: Show Mail, New Message, Show or Edit Contact or Add to Contacts…, New Event With…,
Copy Address).

**Its rules** (32bfc8b4, 2026-12-26 23:52), settled with the maintainer after Label As… was first built as a checklist
with an Apply button (7c2e3177, e7563433) and fixed the same night (012351c9, 2026-12-27 00:39): the test and rules 1 to
10 from Vox Nubis's `docs/palette.md`, and Cera's rule 11, "Searching mail is the search field's": Go To's last row,
"Search Mail for “…”", hands its text to the field, as Ctrl+Shift+K pressed in Go To does. So from its first evening
Go To found no messages itself; it handed off. The message mode of item 8 became the search field's suggestions
(4f3b10a5, 42ace963, 2026-12-27), and, from Calendar and Contacts, a dialog of its own (955f892d, 2026-12-28 00:44).

**The Contacts window's Go To** (eee196e8, 276c73fe, 2026-12-27) was one row per contact: "every contact as a row with
their address and "›" (Enter opens Show Contact first, then New Message, Show Mail and Copy Address, naming the address
when there are several)" (DESIGN.md before 9fbb4950; `goto::contact_row`, `goto::contact_actions`: with several
addresses "New Message to a@…", "Show Mail with a@…", "Copy a@…" for the first two). The Calendar window's listed its
events and calendars (dfca8cf6, 2026-12-27).

**The command tables** (c292296e, 2026-12-27): each command defined once (`cera_core::commands`, later
`calendar_commands`, `contacts_commands`, `composer_commands`), its keys, its words, when it applies, and "its places
outside Go To", with a test that every command has one. Go To was the place every command is; the test guards the
pointer's way to each command, not Go To's.

## 2. What happened to it, and when

Each change that bent Go To away from its purpose, in order. None was asked of the maintainer as a change to Go To;
each came with other work.

| When | Commit | What changed in Go To | Why it was made |
|---|---|---|---|
| 2026-12-26 23:52 | 32bfc8b4 | Messages left Go To: rule 11 made mail search the search field's, Go To keeping a last row that hands off. Item 8's "messages by subject" was never taken out of DESIGN.md | Settled with the maintainer with the rules; Go To fast because predictable |
| 2026-12-28 00:44 | 955f892d | Message mode from Calendar and Contacts became a separate dialog (`message_mode.rs`), not a level of Go To. Go To's own Ctrl+Shift+K handler (012351c9) calls `win.search`, which only the Mail window has, so inside Go To over Calendar and Contacts the key shown on the Search Mail row does nothing (seen below) | Built for Ctrl+Shift+K pressed in those windows; Go To's handler was not extended |
| 2026-12-28 23:10 | 70eb5a3d, 46fa5e5e, 9fbb4950 | **The one list.** The Contacts window's one row per contact, with its per-address verbs, went; Mail's one row per address became everyone's, in every window; DESIGN.md was rewritten to "one row per address". The Contacts window now splits each contact into one row per address itself (`contacts/goto.rs`, `flat_map` over `entry.emails`). A thing's actions (person, event, message) moved into `cera_core::one_list`, which the person popover, the menus, the person pane, the tray and the event menu read too | The maintainer's "it should be one list across all of them" (the same actions in every window, for muscle memory); the rows per address were a side effect, never asked |
| 2026-12-30 02:16 | 986612c7 | Go To's people decided in the core (`one_list::people::gather`, `Known`: one per address) | Moving GNOME's logic into the core (7D) |
| 2026-12-30 08:51 | 4db676bb | The Mac's Go To (9D) served by the core from the same `one_list`, so the per-address rows came to the Mac; and its rows kept only where `mac_menus::go_to_serves` says the Mac does them, which reads `SERVED`, the commands the Mac's menu bar has built | A Mac with windows still being built: a row left out, never dimmed (rule 10) |
| 2026-12-30 18:02 | 8bdbe477 | Ctrl+K in a GNOME composer opens Go To from anywhere (or the Mail window's), with the composer neither in view nor its commands offered: `composer_commands` has never been given to Go To | "Go To's key is the same here as everywhere" (maintainer, 2026-12-30); the composer's own rows were not made |
| 2027-01-01 20:35 | 3fe6eccf | The @mention list's rows are Go To's person row (`mentions::Choice::row` calls `one_list::person_row`, "›" turned off), so a change to Go To's person row changes the composer's list | To draw the picture and work line "as every list of people does" |
| 2027-01-02 | D-0166 | Mail unified: "Go to Inbox" goes to the Inbox and filters get rows of their own; planned as W34P2 on GNOME, not built | The maintainer's Mail discussion |

The pattern: Go To's rows are made by code written for another purpose (Mail's senders, a popover's actions, a
menu bar's coverage, a composer's list), so a change for that purpose moves Go To, and nothing fails when it does. The
one guard that exists (c292296e) looks the other way: every command must be reachable without Go To.

## 3. What is lost now, on GNOME and on the Mac

Tried by keyboard on both, every window. Things a person goes to: places, people, events, calendars, messages, dates,
settings, windows. Things a person does: the command tables, a thing's actions, the composer's, Preferences'.

**Works on both** (and stays): places, events and calendars by name; a person's, an event's and a message's actions as
levels; the commands on a selection (move, label, mark, snooze) with the open message first; settings by name; the
pickers in Go To's place; Go To from anywhere. On GNOME from Mail, typing "invitation" and Ctrl+Shift+K or Enter on the
last row hands the text to Mail's field, whose suggestions list the messages (`w35p1-gnome-mail-handoff.png`); from
Calendar the Search Mail row opens Mail's results (`w35p1-gnome-calendar-search-rows.png`).

**What cannot be reached, does the wrong thing, or fails:**

| # | What | GNOME | Mac | Seen |
|---|---|---|---|---|
| 1 | **A person is one row per address.** A contact with two addresses is two rows, identical but for the second line; the Contacts window's own list shows one | Two rows | Two rows | `w35p1-gnome-one-contact-two-rows.png`, `w35p1-mac-one-contact-two-rows.png` |
| 2 | **A person's level acts on one address.** Their other address cannot be written to, searched or copied from it (no "New Message to work@…"), which the Contacts window's Go To did before 70eb5a3d | Lost | Lost | `w35p1-gnome-level-one-address.png` |
| 3 | **No message is found in Go To itself.** "invitation" over a mailbox full of invitations gives settings, one event and the hand-off row; messages are one more key and a second list away (item 8's "messages by subject") | Hand-off only | Hand-off only | `w35p1-gnome-no-messages-in-goto.png` |
| 4 | **Ctrl+Shift+K inside Go To over Calendar and Contacts does nothing**, though the Search Mail row shows that key (rule 2: a key shows only where it does the row). Enter on the row works | Fails | Works: ⇧⌘K opens message mode with the text | `w35p1-gnome-contacts-shift-k-inert.png`, `w35p1-mac-calendar-message-mode.png` |
| 5 | **Go To over a composer offers none of the composer's commands:** no Send, Schedule Send…, Attach…, Cc, Bcc, Password…, Expiration…, format, Discard or Insert; "send" finds only settings. On the Mac ⌘K in a composer opens nothing, and the text went into To | App's list only | No Go To | `w35p1-gnome-composer-no-send.png`, `w35p1-mac-composer-no-goto.png` |
| 6 | **Preferences has no Go To** (Ctrl+K does nothing there); the Mac's Settings window has Go To's card | None | Has it | `w35p1-gnome-preferences-no-goto.png` |
| 7 | **Typed dates and "New Event “…”" only over the Calendar window.** "next friday" from Mail or Contacts goes nowhere, though item 8 says dates work "from any window" and DESIGN.md lists the Mail window's New Event row as left | Calendar only | Dates over Calendar only; no New Event “…” row at all | code: `calendar_commands::typed_rows` is called only in `calendar/mod.rs`, and in `remote/calendar.rs` with `None` for the New Event row |
| 8 | **The Mac's Go To is as wide as its menu bar.** `go_to_serves` keeps a command only when `SERVED` (the menus built) has it, so what the Mac's menus lack, Go To lacks too, and a Go To row cannot come before its menu item | n/a | Tied to menus | `mac_menus::go_to_serves`, `remote/goto.rs` `top_with` |
| 9 | **Filters have no rows** (Unread, Starred, an account), only "Filter and Sort…" | Planned (W34P2) | Same | D-0166 |
| 10 | **Contacts' groups are not Go To rows** | Left (ROADMAP) | Left | ROADMAP.md, Contacts |

**The maintainer's two reports, as seen:**
- *"Go To's mail search does not work on the Mac"*: not reproduced with today's Dev build. Over Mail and over Calendar
  the last row "Search Mail for “…”" showed and Enter listed the results in Cera Mail ("cancellation" from Calendar:
  `w35p1-mac-calendar-search-mail-result.png`), and ⇧⌘K in the card handed the text on. What is true on both platforms
  is item 3: Go To never lists a message itself. If the maintainer's Mac runs an older build, the row may have been
  missing there.
- *"The Mac drops Search Mail over the Calendar window"*: not so in this build. `top_with` does clear the top level's
  search row over Calendar, but the Calendar's typed rows add "Search Mail for “…”" and "Search Events for “…”" in its
  place (`w35p1-mac-calendar-search-rows.png`), as rule 11 asks. The code reads as a drop and is not one: a sign of the
  same tangle.

## 4. A plan for the code: two clear paths

### The two purposes

**The window (the GUI).** Shows the things of one home (a mailbox, a calendar, the contacts, a draft, the settings) and
lets the pointer and the window's own keys act on what is shown: lists, panes, cards, toolbars, menus, popovers, the
search field. Its lists are of what a place holds and are shaped by it: the Contacts window's one row per contact; a
message's From and To, an event's attendees, a draft's recipients and @mentions, each one row per address, because
there the address is the thing.

**Go To.** The keyboard's way to everything, from every window: by name, in a few keystrokes, get to any thing (a place,
a person, an event, a calendar, a message, a date, a setting, a window) and do any command the app has, what is in view
first, every row saying what Enter does. It is complete by rule: whatever a window does by the pointer, Go To in that
window does by name. Its rows are its own, made for finding and going: a person is one row per person.

### What they share, because the purpose is the same

| Shared | Its one purpose | Who reads it |
|---|---|---|
| The engine: `quickpick`, `goto::order`, `goto::learned`, the row type `goto::Row` and its drawing (`linux/cera/src/goto.rs` `RowList`, `mac/Shared/GoTo/GoToCard.swift`) | Rank and draw a list under Go To's rules | Go To, the pickers, the search field's suggestions, mentions, recipients, the zone picker |
| **A thing's actions** (today in `one_list`): a person's, an event's, a message's, with their titles, order and what each does | The same actions wherever the thing is met (the maintainer, 2026-12-28) | The popover, the menus, the card, the tray, and Go To's levels |
| The command tables (`commands`, `calendar_commands`, `contacts_commands`, `composer_commands`, `settings_rows`) | One definition per command: title, words, keys, when it applies | The windows' keys, menus and buttons, and Go To |
| The store's reads of people, events and places (`Known`, `calendar::found`, `places`) | Data, read once | Both, each making its own rows |
| What a row needs on screen (`one_list::needs`, `cera_wire::messages::Needs`) | A composer alone, a viewer, a window | Go To and every other way in (tray, notifications, `cera --new-message`) |

### What each owns

**Go To owns:** its top level (what is gathered in each window and in what order, the thing in view first, the
search row), its index of people (one row per person: a contact with all their addresses, a sender with no card one row
per address), its levels (a person's, with per-address actions where there are several; an event's; Events "›"; Add to
Existing Contact…), its message level, its typed rows (dates, New Event “…”, Snooze's times), its own keys (Ctrl+K,
Ctrl+Shift+K, Ctrl+Shift+T inside it) and its coverage rule.

**The window owns:** its lists and rows (the Contacts list; address rows for a message's people, an event's attendees,
recipients and mentions), its menus and toolbars, and the search field's results.

### The types and modules as they should be

In the core (`shared/cera-core/src/`):
- `goto/` stays the home of Go To and the engine's row type: `goto.rs` (Row, RowKind, the verb rows), `goto/order.rs`,
  `goto/learned.rs`, and new: `goto/top.rs` (from `one_list.rs`: `Here`, `Parts`, `list`, `top`, `BEFORE`, `in_view`,
  `keyed`, `SAME_AS`, `context_first`, `app_rows`), `goto/people.rs` (from `one_list/people.rs`, with the row made per
  person: `Person { name, addresses, card, whose, work }` and `person_row(&Person)`, the level's per-address actions),
  `goto/levels.rs` (the person's, event's, Events "›" and existing contact levels), `goto/coverage.rs` (the rule and
  its tests, below). `person_row` takes Go To's `Person`, which nothing outside `goto` makes, so a mention or a
  recipient cannot reuse it by accident.
- `things/` (new, from `one_list.rs`): `things/person.rs` (`PersonFacts`, `person_actions`, with an address argument),
  `things/event.rs` (`EventFacts`, `event_actions`, `event_menu`, `event_people`), `things/message.rs`
  (`MESSAGE_ACTIONS`, `message_actions`, `thing_rows`, `body_rows`). A thing's actions, for every surface; no Go To
  ranking in them.
- `addresses.rs` (new): `address_row(name, address, note)`, the row of one address on a thing (From, To, an attendee, a
  recipient, a mention). `mentions::Choice::row` and `one_list::sender_row`, `recipient_rows`, `event_people` move to
  it.
- `one_list.rs` and `one_list/` go; "One list, everywhere" stays the principle in DESIGN.md.
- `mac_menus::go_to_serves` is replaced by one table of what the Mac's apps do (`mac_does`), which the menus and Go To
  both read: the same purpose (can the Mac do this act), so Go To no longer waits for a menu item.
- `composer_commands` gains `applies` over a composer context, as the other tables have, so Go To can list it.

On GNOME (`linux/cera/src/`): `goto.rs` becomes `goto/mod.rs` (the dialog, `Level`, the keys inside it, one handler for
Ctrl+Shift+K in every window), `goto/people.rs` (today's `one_list.rs`: gather, the person level, acting on a person),
and each window gives Go To its facts through one trait, `GoToHere` (what is in view, the window's commands with their
context, acting on a window row): `mail_window.rs`, `calendar/goto.rs`, `contacts/goto.rs`, and new for the composer
(`composer/goto.rs`) and Preferences (`preferences/goto.rs`). `message_mode.rs` becomes Go To's message level (if the
maintainer chooses it, "To decide" 2).

On the Mac: `remote/goto.rs` stays the core's Go To session, reading `goto/top.rs` and `goto/people.rs`; a composer
window and a viewer send their context (`GoTo::Open` with the draft in view) as Mail's window does; `GoToModel.swift`
and `GoToCard.swift` draw as now.

### The order to build it in (packages cut by files)

Each after W34P2 (Mail unified, which changes Go To's Inbox and filter rows in the same files) and with no other
package in `one_list*`, `goto*` or `remote/goto.rs` at the time.

| Package | What | Files | Guess |
|---|---|---|---|
| 1 of 4 | **The split, no behaviour change,** and the guards as tests with lists of today's known gaps (below), each later package emptying its part of the lists | core `one_list*` into `goto/`, `things/`, `addresses.rs`; `mentions.rs`; callers in `linux/cera/src/` and `remote/`; `tests/core/goto_coverage.rs` | 3 to 4 hours |
| 2 of 4 | **One row per person** in every window on both platforms, the level with per-address actions (New Message to, Show Mail with, Copy, New Event With… per address), a sender with no card per address | `goto/people.rs`, `goto/levels.rs`, `things/person.rs`; `linux/cera/src/goto/people.rs`, `contacts/goto.rs`; `remote/goto.rs` | 2 to 3 hours |
| 3 of 4 | **Go To complete on GNOME:** the composer's Go To (the draft in view, `composer_commands`), Preferences' Go To, typed dates and New Event “…” from every window, Ctrl+Shift+K inside Go To in every window (message level or hand-off, as decided) | `linux/cera/src/goto/`, `composer/`, `preferences*`, `message_mode.rs`, `calendar/goto.rs`, `contacts/goto.rs`; core `goto/top.rs`, `composer_commands.rs` | 4 to 5 hours with the VM |
| 4 of 4 | **The same on the Mac:** ⌘K in a composer and a viewer, the message level, typed dates from every app, `mac_does` in place of `go_to_serves` | `remote/goto.rs`, `mac_menus.rs`, `mac/Shared/GoTo/`, `mac/Mail/Composer/`; the wire's `GoTo` | 4 to 5 hours with the VM |

Packages 3 and 4 touch different files and can run side by side after 2. The guesses are agent hours at the pace of the
last waves' packages of this size (a core change with GNOME and a VM check in one sitting); about 13 to 17 in all, 9 to
12 along the chain.

## 5. The guards

**Tests** (in the gate, as `cargo test` runs them):
1. *A person is one row* (`goto/people.rs`): a contact with two addresses gives one Go To row, its second line naming
   both; its level has New Message to each; a sender with no card is one row per address; the same rows from GNOME's
   gather and the Mac's session (both from `goto::people`).
2. *Go To is complete* (`tests/core/goto_coverage.rs`), the reverse of c292296e: for every command of every table
   (`commands`, `calendar_commands`, `contacts_commands`, `composer_commands`, the settings) there is a window (`Here`:
   Mail, Viewer, Calendar, Contacts, Composer, Preferences, Outside) and a context where it applies in which Go To's top
   level offers its row; and every action of `things::*` is a row of its level. A command added to a table without a Go
   To row fails the gate. Today's gaps start as an explicit list in the test (the composer's commands, Preferences),
   which may only shrink.
3. *Go To's keys do their rows* (GNOME, `goto/mod.rs`): in every window, Ctrl+Shift+K inside Go To does what the Search
   Mail row does; every key a Go To row shows is checked against the window's table for that row.
4. *The Mac offers what GNOME offers* (`remote/goto.rs`): for the same context, GNOME's rows minus the Mac's equal a
   listed `MAC_NOT_YET`, which may only shrink; a row GNOME gains is added on the Mac or to the list, said in the
   commit.
5. *Purposes stay apart*: `goto::people::Person` and `person_row` are visible only inside `goto` (Rust's visibility,
   so a mention or a menu cannot call them; no script needed); `addresses::address_row` is what mentions, recipients
   and a thing's people use.

**Design text:**
- DESIGN.md, "What Go To is for, and its rules": the two purposes above as a paragraph before the test, and a rule of
  Cera's own, **12. Go To is complete:** whatever a window does by the pointer, Go To in that window does by name,
  the composer and Preferences included; a window's new command ships with its row.
- "One list, everywhere": "one row per person" in place of "one row per address", and a person's level with an action
  per address where there are several.
- "How the windows link", item 8: made true (dates from every window) or corrected (messages through the message level),
  as the maintainer decides.
- AGENTS.md, the Go To hard rule: one sentence, "Go To's rows are Go To's own: code made for a window's list is never
  Go To's row, nor the reverse; a thing's actions and the command tables are shared."

## To decide

1. **People in Go To: one row per person**, a contact with all their addresses in one row and their level acting per
   address where there are several (as the Contacts window's Go To did until 2026-12-28), a sender with no card one row
   per address; rows about one address (From, To, attendees, recipients, mentions) stay per address. *Recommendation:
   yes,* on both platforms, package 2.
2. **Mail search inside Go To.** (A) Message mode becomes a level of Go To in every window, Mail's included: Ctrl+Shift+K
   or ⇧⌘K in Go To, or Enter on the last row (then "Search Mail for “…”  ›"), shows the messages in Go To's place with
   the search field's rows, Return listing every result in Mail, Escape back to Go To with the text; the Mail window's
   field keeps its own suggestions. Rule 11 is rewritten to say so. (B) Keep rule 11's hand-off and only make the key
   work in every window. *Recommendation: A*, the maintainer's "before doing actions could spawn the goto, and then
   search there so it was unified".
3. **Messages on Go To's top level** (item 8's "messages by subject"). (A) No: messages stay behind the message level,
   so the top level stays short and predictable (rule 7), and item 8 is corrected. (B) Yes: the messages already on this
   computer that match, a few, after the people. *Recommendation: A.*
4. **Rule 12, "Go To is complete"**, with the coverage test that holds it (the composer's commands and Preferences
   first). *Recommendation: yes.*
5. **AGENTS.md's Go To rule gains the sentence above**, so a brief or a review that reuses Go To's rows for another
   purpose, or the reverse, is raised with the maintainer. *Recommendation: yes.*
