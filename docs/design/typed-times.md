# Typed times in Go To and the pickers

A design, built: its core in TT1 and GNOME's drawing in TT2 (both below). Asked for by the maintainer on 2026-12-30: "in the ctrl + k, can we make the snooze function not
just open the picker, but actually let us write when? like if i write 2027-01-01 14:00, or 9am, etc, that i can guess
below what i want to do, and i can move down and pick it? can we ACTUALLY make something that works in danish and
english well enough to do this? it would make the snooze function work with just a keyboard. i coud also say 5 days,
or 2 hours, or 1 week etc." And the shape, the same day: "my idea was that we press the current snooze, but then we
can write based on this, and if i do not write anything, i have the standard options below as always."

This note works through the whole engine: what it reads, what it offers and in what order, how a text with two
meanings is shown, what happens with text it cannot read, how the rows are worded, where it lives, and what else
would use it. DESIGN.md and ROADMAP.md are not changed by it; they change when it is built.

## The shape

Snooze is chosen as today: Ctrl+H, the alarm button, the menu, a row's hover button, or Go To's "Snooze…  ›". Its
level opens with Proton's times listed, as today. **Typing in that field is read as a time,** and what was read is
offered as rows under the field, the likeliest first and highlighted. Return snoozes until the row's time; ↓ goes to
another reading. Nothing typed, nothing changes: Proton's times, and Custom… on a paid plan.

So the whole of Snooze from the keys is: Ctrl+H, `fri 14`, Return. Or Ctrl+H, `2 timer`, Return.

The examples below are all read at one moment: **Wednesday 30 December 2026, 15:00, in Copenhagen, on a 24-hour
clock, with dates written day first and weeks from Monday.** Proton's times that day are Tomorrow (Thu 31 December,
09:00), Later This Week (Fri 1 January, 09:00), This Weekend (Sat 2 January, 09:00) and Next Week (Mon 4 January,
09:00).

## What exists, checked in the code

- **The level is there, and it reads a typed time already,** but narrowly. `linux/cera/src/snooze.rs` builds the
  level; `cera_core::snoozing::read_time` runs the new event's sentence reader (`cera_calendar::quick::read`) and
  keeps the result only where the text is a day and a time and nothing else. That reader finds times inside a
  sentence with a title, so it is careful on purpose: a bare number is no time ("Room 3"), a length needs "for", a
  start from now needs "in" or "om". Read through `read_time` today: `2027-01-01 14:00`, `9am`, `friday 9`,
  `in 2 hours`, `om 2 timer` are read; `5 days`, `2 hours`, `1 week`, `9`, `halv 3`, `uge 2` and any misspelt word
  are not.
- **It gives one reading, never two.** `3/4` is 3 April or 4 March by the locale, and the person is not shown the
  other.
- **It reads only on a paid plan** (`reads` is set only where `choices.custom`), so on a free plan typing does
  nothing but filter Proton's four names.
- **A time typed that is one of Proton's times shows twice:** `tomorrow` on a paid plan gives "Snooze Until Tomorrow"
  by its name and a second row for the same moment from the reader.
- **Return reads the text again** (`"typed" => read(typed, week_start)`), so the time acted on is worked out a second
  time and can differ from the one shown (`in 2 hours` shown at 14:59:58 and entered at 15:00:01).
- **The level's rows and words are GNOME's,** not the core's: the rows are made in `linux/cera/src/snooze.rs`, the
  dates worded by GLib in the desktop's language ("Fri 1 January, 09:00"; DESIGN.md says "Friday 1 January"), and the
  Mac has no Snooze picker yet (docs/parity.md, "Snooze": Designed). PRINCIPLES.md, 6, puts all of this in Rust.
- **Go To's top level** has "Snooze…  ›" (`cmd:snooze`, `opens`), which puts the level in Go To's place. Nothing at
  the top level reads a time for Snooze, though DESIGN.md's list of commands says "Snooze Until (Proton's times, or
  typed)".
- **Two more readers of dates exist:** `cera_calendar::quick::dates::date_alone` (Go To's date row in the Calendar
  window: a day or a week alone, read by the sentence reader plus a week reader of its own) and
  `cera_core::finding::Period` (the search field's Date token: named periods in the past, matched by name, no
  parsing).
- **Schedule Send and Expiration** ask for a time of one's own in a dialog with a calendar and two spin buttons
  (`cera_core::composer::window::Picking`, GNOME's `pick_time`), which says under it what the time means. Neither
  reads text. Schedule Send has no level and no key of its own in the composer: it is the Send button's menu.

## What Proton allows

Read from the SDK copy in `third_party/proton-sdk` and from Proton's web client (`../proton-ref/WebClients`, at
321ec530).

| | Every plan | A paid mail plan | Soonest | Latest |
|---|---|---|---|---|
| Snooze | Tomorrow, Later This Week, This Weekend, Next Week, each at 09:00, as the day allows | and a time of one's own (the web client's "Select date and time", Cera's Custom…) | the web client: two minutes ahead; the SDK refuses a time not ahead | none in either |
| Schedule Send | Tomorrow at 08:00, Monday at 08:00 | and Custom | two minutes ahead (both) | the web client: 90 days; Cera's dialog has no limit today |
| Expiration | 1 hour, 1 day, 3 days, 1 week, Custom… (Cera's core gates none of them) | the same | 15 minutes (the SDK) | 28 days (the SDK) |

- **Snooze is one request with one number:** `PUT mail/v4/conversations/snooze` with `{IDs, SnoozeTime}`, a Unix
  time. The SDK's action (`mail-common/src/actions/conversations/snooze.rs`) sends whatever time it is given and
  checks only that it is ahead. Proton's four times are worked out by the client and sent as plain numbers.
- **The plan's gate is in the clients:** the SDK's `SnoozeOptions::new` adds `SnoozeTime::Custom` where
  `user.has_paid_mail_plan()`; the web client opens an upgrade window instead of its date and time form where
  `hasPaidMail` is false. Schedule Send is gated the same way (`is_custom_datetime_available`, the web client's
  `canScheduleSendCustom`).
- **Whether Proton's servers also refuse a free account's own time is not known, and is not to be found out.** The
  request carries nothing that tells one of Proton's times from another, and the web client itself sends "Next week"
  as a custom time where the week starts at a weekend, on every plan. But trying it would be sending a free account's
  custom time to see whether the paywall holds, which is the thing Cera must not do (PRINCIPLES.md, 9 and 13). The
  design does not depend on the answer.

**What follows for the design.** On a paid plan every time read is offered. On a free plan Cera offers Proton's own
times and no other, whatever the server would take: a time typed is read all the same, and where it **is** one of
Proton's times that day (`9am`, `fredag`, `5 dage` in the examples) it picks that row, so typing works on a free plan
too, within what Proton gives it. A time that is not one of Proton's is shown as read and dimmed, saying why ("The
rows", below). The plan is read from the SDK's store, as today (`OpenAccount::snooze_plan`), with no request.

The lab's accounts are free, so the paid plan's rows can be shown in tests and on the fake server but not seen at
Proton: seeing one snooze to a typed time on a paid plan belongs on ROADMAP.md's list of the maintainer's live checks.

## The engine

One reader, in the core, for every field that takes a time: `cera_calendar::typed`. It takes the text, the moment it
is, and how the person writes (12-hour clock or not, day first or not, the week's first day), and gives back **every
reading** of the text, in order. It never asks Proton, the store or the clock by itself, so it is a pure function
that the tests can hold to a table.

### Two kinds of field

- **A time field** asks for a time and nothing else: Snooze's level, the Custom… dialogs, the Calendar's date mode.
  Here **the whole text must be a time**: every word is read, or the text is read as nothing. That one rule is what
  lets the reader be generous where the sentence reader cannot: there is no title for a stray "3" or "sat" to belong
  to, so `9`, `5 days`, `mar`, a half-typed word and a misspelt one are all read.
- **An open field** takes anything: Go To's top level. Here only text that is unmistakably a date is read (the rule
  `date_alone` follows today): a name of a day or month written whole, a date, a week. No bare numbers, no half-typed
  or misspelt words.

### What it reads

English and Danish together, always: the person writes both, often in one line (`fredag 2pm`). Danish letters are
read typed plainly too (ø as o or oe, å as a or aa, æ as ae), as Go To reads them. Upper and lower case are the same.

| Kind | English | Danish |
|---|---|---|
| A day by name | today, tomorrow, day after tomorrow | i dag, i morgen, i overmorgen, overmorgen |
| A weekday | friday, fri, on friday, this friday, next friday, friday next week | fredag, fre, på fredag, denne fredag, næste fredag, fredag i næste uge |
| A date | 3 March, March 3rd, the 3rd, 3/3, 3/3/27, 2027-03-03, 03-03-2027, each with or without a year | 3. marts, den 3., d. 3/3, 3.3., 3.3.2027, 3/3-27 |
| A week | week 12, wk 12, friday week 12, week 12 2027 | uge 12, i uge 12, fredag i uge 12, fredag uge 12 |
| Parts of the calendar | next week, weekend, next month, next year, March | næste uge, weekenden, i weekenden, næste måned, næste år, marts |
| A clock time | 14:00, 14.00, 1400, 2pm, 2 pm, 2:30pm, at 2, noon, midnight | kl. 14, kl 14.30, klokken 14, midnat |
| A spoken clock time | half past 2, quarter past 3, quarter to 4, ten past 3, twenty to 4 | halv 3, halv tre, kvart over 3, kvart i 4, ti over 3, tyve i 4 |
| ISO 8601 (maintainer, 2026-12-30) | 2027-01-01, 2027-01-01 14:00, 2027-01-01T14:00, 2027-01-01T14:00:00, 20270101, 2027-W02, 2027-W02-5, 2027-01-01 14 | the same: ISO is read whatever the language |
| A part of the day | morning, noon, lunch, afternoon, evening, tonight, night; 7 in the evening | morgen, formiddag, middag, frokost, eftermiddag, aften, i aften, nat, i nat; kl. 7 om aftenen |
| A span from now | 2 hours, in 2 hours, 5 days, 1 week, 3 months, 90 min, 2h, 5d, 1w, 1h30, an hour, half an hour, a couple of days, two hours | 2 timer, om 2 timer, 5 dage, 1 uge, 3 måneder, 3 mdr, 2t, en time, en halv time, halvanden time, et kvarter, et døgn, et par dage, to timer |

- **A day and a time go together in either order** (`fredag 14`, `14:00 friday`, `kl. 9 på mandag`, `tomorrow
  morning`), with the small words between them read and meaning nothing (at, on, the, until, by, kl., klokken, på,
  den, til, indtil, om, in, for, i).
- **Number words** count from one to twelve in both languages (en or et to tolv), and only right before a unit, so
  Danish "to timer" is two hours and English "to" stays what it is.
- **A span of hours or minutes** is from now, to the minute ("et døgn" is 24 hours). **A span of days, weeks, months
  or years** moves the date and keeps the calendar: a month on from the 31st is the next month's last day.
- **Where a text says no hour** (a day alone, a week, a span of days), the hour is the field's own: 09:00 for Snooze,
  as Proton's times are, and 08:00 for Schedule Send, as Proton's are there. Morning is the same hour, afternoon
  13:00, evening and tonight 19:00 (the sentence reader's hour for "tonight"). Decided by the orchestrator
  (2026-12-30, reversible; the maintainer asked for the Danish words): formiddag 10:00, middag, noon, lunch and
  frokost 12:00, nat, night and i nat 22:00. Danish "middag" is also the evening meal ("til middag"): it reads 12:00
  first and 18:00 second, as two rows.
- **A span of days and a time go together too, with leeway** (maintainer, 2026-12-30: "i can also say 3 days at 10,
  or 3 days, 10 etc. so some leeway must exist"): `3 days at 10`, `3 days, 10`, `3 days 10`, `10 in 3 days`,
  `in 3 days at 10am`, `om 3 dage kl. 10`, `3 dage, 10`, `3 dage kl 10`, `kl. 10 om 3 dage`. A span and a weekday together
  (`1 week friday`) name two days and give no row. A comma, "at", "kl." and "klokken" between them mean nothing. The
  time is read by the clock rules (`10` is 10:00 first and 22:00 second), and the rows show each reading below the
  field, as every typed text does.
- **An ISO date and time is read exactly** (maintainer, 2026-12-30: "iso formatting must also be supported"): the
  date, the date with a time after a space or a `T`, seconds dropped, the compact `20270101`, the week `2027-W02`
  (its Monday at the field's hour) and the week day `2027-W02-5`. An ISO text has one reading only, so it gives one
  row; a time zone or offset (`Z`, `+01:00`) is not read, as with every time zone.
- **The rules the sentence reader already has stay the rules,** since they are the one place they live
  (`cera_calendar::quick`, the module's header): a bare weekday is the next such day, today included while its time
  is ahead; a time with no day is today while ahead, else tomorrow; a date with no year is the next one not passed; a
  date with a year is read as written; "den 5." is this month's fifth, or next month's once passed; a week by number
  is this ISO year's while it lasts.
- **Times are whole minutes in the computer's time zone.** A clock time that does not exist on the night the clocks
  go forward is the next that does, and the row shows that one; of a time that comes twice, the first.

### Several readings, and their order

Where a text can honestly be read two ways, both are rows. The first row is always **what the new event's sentence
would make of the same words**, so one line means one thing first, everywhere in Cera. The others follow in a fixed
order, and the order does not depend on the hour it is, so `9` and Return does the same thing every day.

| The text | First | Then |
|---|---|---|
| A bare hour from 1 to 12 (`9`, `fredag 9`, `kl. 3`) | as written on a 24-hour clock; on a 12-hour clock 1 to 6 the afternoon, 7 to 11 the morning | the other half of the day |
| A spoken clock time (`halv 3`, `quarter past 8`) | on either clock 1 to 6 the afternoon, 7 to 12 the morning: nobody says "halv femten" | the other half of the day |
| A bare number alone, 1 to 31 (`9`, `14`) | the hour, where it is one | the next such day of the month, at the field's hour |
| Four digits alone (`1430`, `2027`) | the clock time, where it is one | the year's 1 January, where it is a year ahead |
| A numeric date both ways round (`3/4`) | the locale's order | the other order |
| `next friday`, `næste fredag` | the Friday of the week after this one | the nearer Friday, where it is another day |
| A span of days, weeks, months or years (`5 days`, `1 uge`) | that day at the field's hour | that day at the hour it is now |

- A reading that cannot be done (its time has passed, or is too soon) drops out where another remains: `today 8` at
  15:00 gives 20:00 alone.
- Two readings of one moment are one row. Two choices in one text multiply (`3/4 9` has four readings), the first
  choice's readings first. **Four rows at most** from one text.

### Half-typed and misspelt words

In a time field only.

- **Half-typed text reads as what it would be if the person stopped there,** so the rows hold still while a word is
  finished (rule 7) and do not blink away between "frid" and "friday": the start of one weekday's or month's name,
  three letters or more (`tor`, `frid`, `sept`); the start of a unit after a number (`2 h`, `2 ti`, `3 da`, `1 w`,
  `2 må`); a clock being written (`14:` is 14:00, `14:3` is 14:30); an ISO date being written (`2027-01` is 1
  January 2027).
- **A misspelt word is read where it is one slip from a word the reader knows and from no other:** one letter wrong,
  missing, added, or two swapped (`tomorow`, `firday`, `fredga`, `i mogren`), in words of five letters or more, among
  the days, the months, the units and the words for today and tomorrow. Numbers are never corrected. A corrected
  reading comes after every reading of the text as written. The row says the time in full, as every row does, so
  the person sees what the slip was taken for before Return.

### What it does not read

Each gives no row, and where the reason can be said, the line under the field says it ("The rows").

- A date that does not exist (`31/2`), a weekday that is not the date beside it (`thursday 1 january 2027`), a clock
  time that is none (`25:00`, `13pm`).
- A range or a length (`12-13`, `friday 9 for 2 hours`), a repeat, anything with a word left over (`call friday`):
  those are an event's, and the sentence's to read.
- Time zones (`9am EST`): times are the computer's, as everywhere in Mail.
- Holidays (`jul`, `påske`, `christmas`): a table per country and year, and Easter moves. Later, if asked for.
- British "half 2", which is 2:30 to a Briton and 1:30 to a Dane writing English. "Half past 2" and "halv 3" are
  read.
- Text over 60 characters or eight words.

## The rows

**Go To's test** (DESIGN.md, "What Go To is for, and its rules"): **"from what is on the screen, can the person tell
exactly what Enter will do, without remembering anything done earlier in the list?"** Every row below is held to it.

- **A row says the whole moment.** Title: the verb and the time, weekday, day, month and clock, as the desktop writes
  the clock: "Snooze Until Fri 1 January, 14:00". The year shows where the person typed one or the day is more than
  eleven months off ("Snooze Until Sat 1 January 2028, 09:00"). Second line: how far off it is, in whole days, never
  rounded: "Today, in 2 hours", "Tomorrow", "In 5 days"; a week typed by number is named first ("Week 2 · In 12
  days"). The two lines check each other: a person who typed a date reads the distance, one who typed a distance
  reads the date. The core words them (`cera_core::times`), in the app's language, so GNOME and the Mac say the same.
- **A reading that is one of Proton's times is Proton's row,** with Proton's words: `fredag` gives "Snooze Until Later
  This Week" with "Fri 1 January, 09:00" under it, the row the empty field shows. One row, not two; what Go To has
  learned about it holds; and it is what lets a free plan type.
- **The order in the level.** Nothing typed: Proton's times and Custom…, as today. Typed: the readings first, in the
  engine's order; then Proton's rows that match the text by name and are not there already (`tom`, `w`, `custom`).
  Beside a reading, a name counts only from a word's start, so `sun` does not drag in all four rows through the
  letters of "Snooze Until".
- **The first row is highlighted,** as everywhere. Return does the likeliest reading; ↓ reaches the others.
- **Return does the moment the row shows.** The row carries its time (`snooze:at:` and the Unix second), and the text
  is not read again. Rows are read again only when the text changes, never by a timer, so a row never changes under
  the highlight. A level left open until its row's time has passed does nothing on Return but say so in a toast.
- **A time read that cannot be done is shown once, dimmed, saying why,** and Return does nothing on it, as Move to…'s
  row for an account at its folder limit (`goto::Note`, `held`). Only where no reading can be done; then the first
  reading alone:
  - "Snooze Until Fri 1 January, 14:00", "Needs a paid Proton plan". With several accounts selected, the
    one without is named, in its tint: "Work has no custom times".
  - "Snooze Until Tue 1 December, 14:00", "has passed". "Snooze Until Wed 30 December, 15:01", "less than two minutes
    from now".
  - For Schedule Send and Expiration, Proton's limits in the dialogs' words ("Proton keeps an expiring message at
    most 28 days").
- **Text that is read as nothing gives no row** (rule 8). The list then shows one dim line, which is not a row and
  takes no Return: "Not read as a time. Try “fri 14”, “2 hours” or “3/1 9:00”."; for a date that does not exist, "31
  February is not a date."; for a weekday beside the wrong date, "1 January 2027 is a Friday.". A screen reader
  hears it as the list's state.
- **The field says what it takes:** "Snooze until: pick a time, or type one (fri 14, 2 hours, i morgen)". From a
  row's hover button it names the row, as today.
- **Custom… stays** on a paid plan, for the pointer and for a person who wants the calendar, and is Proton's word
  (DESIGN.md, "Words"). Its dialog gets the same reading in a field of its own ("What else uses it").
- **A typed row is not learned:** its moment is never the same twice. Proton's rows learn as today.

## Examples

At the moment given above, in Snooze's level, on a paid plan. Each cell under "Rows" is a title, then its second line.

| Typed, English | Typed, Danish | Rows, in order | Why |
|---|---|---|---|
| (nothing) | (nothing) | Proton's four times, each with its date; Snooze Until Custom… | as today |
| `2027-01-01 14:00` | `1/1-27 14.00`, `01-01-2027 kl. 14` | Snooze Until Fri 1 January 2027, 14:00 · In 2 days | a year typed is shown |
| `9am` | `kl. 9.00` | Snooze Until Tomorrow · Thu 31 December, 09:00 | 09:00 has passed today; tomorrow's is Proton's own |
| `9` | `9` | Snooze Until Tomorrow · Thu 31 December, 09:00; Snooze Until Wed 30 December, 21:00 · Today, in 6 hours; Snooze Until Sat 9 January, 09:00 · In 10 days | the hour as written, the other half, the 9th |
| `14` | `14` | Snooze Until Thu 31 December, 14:00 · Tomorrow; Snooze Until Thu 14 January, 09:00 · In 15 days | the hour, then the 14th |
| `5 days`, `in 5 days`, `5d` | `5 dage`, `om 5 dage` | Snooze Until Next Week · Mon 4 January, 09:00; Snooze Until Mon 4 January, 15:00 · In 5 days | the day at Proton's hour, which is Proton's own time here; then the hour it is now |
| `2 hours`, `2h`, `two hours` | `2 timer`, `om 2 timer`, `2t`, `to timer` | Snooze Until Wed 30 December, 17:00 · Today, in 2 hours | hours are from now |
| `1 week`, `1w` | `1 uge`, `en uge`, `om en uge` | Snooze Until Wed 6 January, 09:00 · In 7 days; Snooze Until Wed 6 January, 15:00 · In 7 days | as `5 days` |
| `90 min`, `1.5 hours` | `halvanden time`, `1,5 t` | Snooze Until Wed 30 December, 16:30 · Today, in 1 hour 30 minutes | |
| `3 months` | `3 måneder`, `om 3 mdr` | Snooze Until Tue 30 March, 09:00 · In 90 days; Snooze Until Tue 30 March, 15:00 · In 90 days | the calendar's months |
| `friday`, `fri` | `fredag`, `på fredag`, `fre` | Snooze Until Later This Week · Fri 1 January, 09:00 | a day alone is at 09:00, and this one is Proton's |
| `friday 9` | `fredag kl. 9` | Snooze Until Later This Week · Fri 1 January, 09:00; Snooze Until Fri 1 January, 21:00 · In 2 days | a bare hour, both halves |
| `fri 14:30` | `fredag 14.30` | Snooze Until Fri 1 January, 14:30 · In 2 days | |
| `next friday` | `næste fredag` | Snooze Until Fri 8 January, 09:00 · In 9 days; Snooze Until Later This Week · Fri 1 January, 09:00 | the week after first, as the sentence reads it; then the nearer Friday |
| `tuesday next week` | `tirsdag i næste uge` | Snooze Until Tue 5 January, 09:00 · In 6 days | |
| `3/4` | `3/4` | Snooze Until Sat 3 April, 09:00 · In 94 days; Snooze Until Thu 4 March, 09:00 · In 64 days | day first here; month first second |
| `half past 2` | `halv 3`, `halv tre` | Snooze Until Thu 31 December, 14:30 · Tomorrow; Snooze Until Thu 31 December, 02:30 · Tomorrow | the afternoon first; today's 14:30 has passed |
| `quarter past 8` | `kvart over 8` | Snooze Until Thu 31 December, 08:15 · Tomorrow; Snooze Until Wed 30 December, 20:15 · Today, in 5 hours 15 minutes | the morning first |
| `week 2` | `uge 2`, `i uge 2` | Snooze Until Mon 11 January, 09:00 · Week 2 · In 12 days | the ISO week's Monday |
| `friday week 2` | `fredag i uge 2` | Snooze Until Fri 15 January, 09:00 · Week 2 · In 16 days | |
| `tonight` | `i aften` | Snooze Until Wed 30 December, 19:00 · Today, in 4 hours | |
| `friday afternoon` | `fredag eftermiddag` | Snooze Until Fri 1 January, 13:00 · In 2 days | |
| `monday morning` | `mandag morgen` | Snooze Until Next Week · Mon 4 January, 09:00 | morning is the field's hour |
| `next month` | `næste måned` | Snooze Until Later This Week · Fri 1 January, 09:00 | the next month's first day, which is Proton's own here |
| `weekend` | `i weekenden` | Snooze Until This Weekend · Sat 2 January, 09:00 | |
| `1430` | `kl 1430` | Snooze Until Thu 31 December, 14:30 · Tomorrow | |
| `tomorow` | `i mogren` | Snooze Until Tomorrow · Thu 31 December, 09:00 | one slip |
| `firday 14` | `fredga 14` | Snooze Until Fri 1 January, 14:00 · In 2 days | one slip; the number is as typed |
| `frid` | `fred` | Snooze Until Later This Week · Fri 1 January, 09:00 | half-typed |
| `tom`, `w` | | Snooze Until Tomorrow, then Snooze Until Custom…; for `w` This Weekend, Next Week, Later This Week | by name, as today |
| `today 8` | `i dag 8` | Snooze Until Wed 30 December, 20:00 · Today, in 5 hours | 08:00 has passed, the other half has not |
| `today 08:00` | `i dag kl. 08.00` | dimmed: Snooze Until Wed 30 December, 08:00 · has passed | read, and cannot be done |
| `2026-12-01`, `yesterday` | `i går` | dimmed: Snooze Until Tue 1 December 2026, 09:00 · has passed (for yesterday, Tue 29 December) | a year typed is shown |
| `31/2` | `31. februar` | no row; "31 February is not a date." | |
| `friday 25:00`, `call friday` | `fredag med Anna` | no row; "Not read as a time. Try …" | never a guess |
| `custom` | | Snooze Until Custom… | opens the dialog |

On a free plan, the same texts:

| Typed | Rows | Why |
|---|---|---|
| `9am`, `friday`, `fredag`, `weekend`, `monday morning`, `tomorow` | the same row as above, and Return snoozes | each is one of Proton's times |
| `9`, `5 dage`, `friday 9`, `next friday` | the one reading that is Proton's (Tomorrow, Next Week, Later This Week, Later This Week) | the other readings are left out |
| `2 hours`, `fri 14:30`, `2027-01-01 14:00`, `uge 2` | dimmed: Snooze Until Wed 30 December, 17:00 · Needs a paid Proton plan (and so on) | read, shown, not sent |

## Against Go To's rules

1. **Enter is the only key that acts.** Readings are rows; ↑ and ↓ move between them. No key turns one reading into
   another, no Tab to complete, no modifier.
2. **A row shows what Enter does.** A typed row has no mark and snoozes at once, to the moment in its title. Custom…
   keeps its ellipsis. Go To's "Snooze…  ›" keeps its arrow.
3. Not touched: Snooze is a command on the selection, not an object.
4. **Verbs on the selection are rows:** each reading is "Snooze Until …" on the conversations selected, offered only
   where Snooze applies (conversations in the Inbox or Snoozed, `commands::snoozable`).
5. Not touched: Unsnooze is its own command, in Snoozed.
6. **No modes.** A text with two meanings is two rows, not a switch for am and pm or for the date's order. The two
   kinds of field are not a mode a person sets: a field is one or the other by what it is for.
7. **Rows hold still.** The reader is a pure function of the text, so the rows are there with the keystroke; a quick
   Return acts on the rows of the text in the field, by the engine's rule that brings them up first. Half-typed words
   keep their row. The order of readings does not change with the hour. Rows are not read again by a timer, and
   Return does the moment shown.
8. **A typed value shows what it was read as before Enter.** This design is that rule made whole: every reading in
   words, with the date and the distance; nothing acted on that is not on the screen; text not read gives no row.
9. Not touched: there is nothing to create.
10. **Left out, not dimmed, with one stretch.** Custom… is still left out on a free plan. But a time read that cannot
    be done is a dimmed row saying why, where rule 10 dims a row "only while it waits". The precedent is Move to…'s
    row for an account at its plan's limit. This is open question 1, for the maintainer.
11. Not touched: a level has no search row.

**One list, everywhere:** the level and its rows are the core's, the same from Ctrl+H, the hover button, a viewer and
Go To's "Snooze…  ›", on GNOME and the Mac.

## Where it lives

- **`cera_calendar::typed`** (new, `shared/cera-calendar/src/typed.rs`): the reader. `read(text, how)` gives the
  readings in order, each with its moment (or its day, week or month, where a day is asked for), which choices it
  took (so the tests and a later learning can name them), the week typed and whether a word was corrected; and, for
  text read as nothing, the reason where there is one. `how` holds now in the person's zone, the clock, the date
  order, the week's first day, the kind of field, the field's hour and whether a moment or a day is wanted.
- **`cera_calendar::quick::lexicon`** (new file, moved out of `quick.rs` with no change in behaviour): the words both
  readers share: `fold`, the weekdays' and months' names, `Clock`, `Day`, the ordinals, the units, and the rules that
  turn a day as said into a date (`date_of_day`). **One vocabulary, two grammars:** the sentence finds parts inside a
  line with a title and stays careful; `typed` reads a whole text and is generous. What the lexicon gains (number
  words, spoken clock times, `01-01-2027`, `1/1-27`) the sentence can take up rule by rule, each written in its
  header and tested, and none is taken up by this design.
- **The existing readers:**
  - `snoozing::read_time`: **replaced** by the level below. Its tests (the clock changes in Copenhagen, the new year,
    what is refused) move with it and stay.
  - `quick::dates::date_alone` and its `week`: **merged** into `typed` (an open field, a day wanted). The function
    stays as a thin call, so the Calendar's callers do not change, and its tests hold the merge to the same answers.
  - `quick::read`, the sentence: **left**, sharing the lexicon. A test holds the two together: for every text both
    read, `typed`'s first reading is the sentence's start.
  - `finding::Period`, the search field's dates: **left**. It names periods in the past and is matched by name; it is
    no reader.
- **`cera_core::times`** (new): what a field is for (`Purpose`: Snooze, Schedule Send, Expiration), with its verb, its
  hour, its soonest and latest and whether the plan has custom times; the words (the date line, the distance line,
  the notes); and `rows`, which turns the readings into Go To's rows: Proton's row where the moment is Proton's, the
  plan, what cannot be done, four at most, the reason line. `Picking` (the dialogs' limits and words) folds into
  `Purpose`.
- **`cera_core::snoozing::level`** (new, from `linux/cera/src/snooze.rs`): the level as the core makes Go To's others
  (`goto::order::List`), so GNOME draws it and the Mac gets it over the wire (`remote::goto`) with its Snooze picker.
  `goto::order` learns one thing: a level may put its read rows first and keep name matches beside them to a word's
  start.
- **The windows** give the reader how the person writes, from one place each (GNOME: `clock::twelve_hour`, the
  locale's date order, the account's first day of the week), and draw. GNOME's `RowList` gains the dim line for a
  list with no rows.

## What else uses it

- **Snooze's level:** first, and the reason for it.
- **Go To's top level, `snooze fri 14` typed whole** (also `udsæt fredag 14`): the rows the level would show for
  "fri 14", by rule 4, as "Move to Receipts" is Move to…'s row at the top level. A later step; open question 3. A
  bare time at the top level is **not** read for Snooze: `friday` and Return there searches mail today, and must not
  start snoozing the selected conversation.
- **Schedule Send's and Expiration's Custom… dialogs, and Snooze's:** a field at the dialog's top, read by the same
  engine, setting the calendar and the clock below it; the dialog already says what its time means under it
  (`Picking::said`). This gives Expiration typed times at once (`3 dage`, `fredag 12`; its spans are exact, and it
  has no plan gate) and Schedule Send's on a paid plan. Schedule Send has no level and no key in the composer to
  hang rows on; if it gets one, its rows are this engine's ("Schedule Send Fri 1 January, 08:00"), and a key is
  decided in docs/shortcuts.md first. Found on the way: Schedule Send's dialog takes any day ahead, where Proton's web
  client stops at 90 days; the limit belongs in `Purpose`.
- **Go To's date row in the Calendar window, and Ctrl+Shift+T's date mode:** the same reader with a day wanted. The
  top level stays as careful as today; the date mode is a time field, so it gains `14` (the 14th), `mar` (March),
  half-typed and misspelt words, and both orders of `3/4` as two rows.
- **The new event's sentence:** shares the words, keeps its grammar.
- **A reminder's custom time** (an amount before an event: "10 min", "et kvarter", "2 dage"): the engine's amounts,
  where a field for one is built. Not a moment, so not its rows.
- **`cera-dev typed`:** a subcommand that prints the rows for a text, a purpose, a plan and a moment, with no window,
  for trying the reader and for the agents' checks.
- **Not:** a reminder notification's Snooze (five minutes, fixed), the search field's Date token (periods in the
  past), the AI agents' tools (they give times as numbers).

## What was not chosen

- **Loosening the sentence reader until Snooze's texts pass.** Its care is right for a sentence: "Room 3", "for 5
  days" and "sat" must stay what they are in a title. A whole-text field needs the opposite, and one grammar cannot
  be both.
- **A library** (`chrono-english`, `dateparser`, `interim`, `two_timer`, a port of chrono-node): none reads Danish,
  and each gives one answer, where the request is to see the readings and pick. Proton's clients have no reader to
  port: they use date and time inputs.
- **One best guess, as today.** It is what makes `3/4` and `9` a gamble.
- **The soonest reading first.** The order would turn over twice a day; `9` and Return would mean the morning before
  nine and the evening after. A fixed order is one the hand can learn.
- **Common times filled in under a day** (`fredag` giving 09:00, 13:00, 18:00): rows nobody typed, invented hours,
  and a longer list to read. A day gives its one row; the hour is three more keys.
- **Learning which reading is picked** (a person who takes 21:00 for `9` twice gets it first). It fits Go To, which
  learns per text, and the readings carry the names for it. Not at first: an order by rule can be read off this page,
  and a wrong first row here snoozes a conversation to the wrong day. To look at again after some use.
- **Sending a free account's own time,** because the request would likely go through. It is Proton's paid feature.
- **Reading a bare time at Go To's top level.** Above.
- **A separate key or a prefix for typed times.** The field is already there; a mode to remember is what Go To's
  rules exist to keep out.
- **Correcting any word by two slips, or short words by one.** "man", "son", "mar" and "maj" are too near each other
  and near ordinary words.

## Tests

- **The table is the test.** Every row of "Examples", in both languages and on both plans, is a case in
  `typed`'s and `times`' tests, at the same moment, so this page and the code cannot drift apart silently. Likewise
  every row of "Several readings" on a 24-hour and a 12-hour clock, day first and month first, and weeks from Monday
  and Sunday.
- **The calendar:** the clocks going forward and back in Copenhagen (a span of hours is exact, a span of days keeps
  the clock), a time that does not exist, the new year, 29 February, the 31st plus a month, ISO week 53 and week 1,
  a week that has passed.
- **Properties,** over generated text and moments: the reader never panics and always ends; every reading offered
  is ahead by the field's soonest; no two rows are one moment; never more than four; an open field reads nothing a
  time field does not; **what a row says can be typed** (its date line, read back, is its moment); and `typed`'s first
  reading is the sentence reader's start wherever both read.
- **Typing letter by letter:** each example typed one letter at a time, the rows after each letter kept as a
  snapshot to be read in review, and the half-typed forms listed above held never to empty a list.
- **Words that are two things:** "to", "time", "i", "om", "man", "son", "ti", "fem", "may", "sat", "sun" in both
  languages.
- **The rows** (`cera_core::times`, `snoozing::level`): Proton's row for Proton's moment; a free plan never gets a
  row that sends another time; the dimmed rows and their words; several accounts with one free; the order beside
  name matches; Return sends the second the row carries.
- **The request guard** (`tests/core/guard.rs`): opening the level and typing in it asks Proton nothing; Return is
  one `PUT mail/v4/conversations/snooze` for any number selected, with the row's time; Undo one more.
- **GNOME, under the gate's display:** the level opens with Proton's times, typing shows the rows, Return snoozes
  and the toast says the same time as the row; the dim line shows for text not read. On the lab VM, on a lab
  account: the free plan's rows and one real snooze to Proton's own time by typing, undone after.
- **The Mac:** the wire's rows are the core's (`remote::goto`'s tests), seen when its Snooze picker is built.
- **Not testable in the lab:** a typed time sent on a paid plan (the maintainer's live checks).

## Requests and Flatpak

- **Requests:** none added. The reader and the rows are worked out from the text; the plan and the week's first day
  come from the SDK's store, as today. One request per snooze, as today.
- **Flatpak impact:** none. No permission, no portal, no file: the reader keeps nothing, and a typed row is not
  learned.

## Packages

The maintainer (2026-12-30): "this seems like very small tasks that dont deserve an entire LLM run each". So two
packages, one for the core and one for GNOME; the Mac's part rides on the Mac's pickers package already on
ROADMAP.md.

| | What | Touches | Model |
|---|---|---|---|
| TT1 | **The reader and Snooze's level, in the core:** `quick/lexicon.rs` moved out with no change; `cera_calendar::typed` with this doc's tables as tests (ISO, the Danish parts of the day, a span and a time with leeway included); `date_alone` as a thin call; `cera_core::times` and `snoozing::level` (the level's rows, typed rows first, Proton's below, the dimmed row, free plans to Proton's times); `tomorrow` on a paid plan shown once; the wire's level; the guard test; `cera-dev typed`; ARCHITECTURE.md, "Commands, Go To and typed times" | `shared/cera-calendar`, `shared/cera-core` (`snoozing.rs`, `goto/order.rs`, `remote/goto.rs`, `tests/core/guard.rs`), `tools/cera-dev` | Opus: two languages, many rules |
| TT2 | **Typed times on GNOME, everywhere a time is asked:** `snooze.rs` drawing the core's level and the field's words; the Custom… dialogs' typed field (Snooze, Schedule Send, Expiration) with Schedule Send's 90 days; the Calendar's date mode on the reader; `snooze fri 14` at Go To's top level (question 3); seen on the lab VM; DESIGN.md, docs/parity.md and docs/shortcuts.md | `linux/cera/src/snooze.rs`, `goto.rs`, `composer/window.rs`, `pick_time`, `calendar_commands.rs`, `one_list.rs` | Sonnet; after TT1 |

TT1 alone touches `quick.rs`, so no package that edits the sentence reader runs beside it.

### What TT1 built, and the details it settled

- **Built:** `quick/lexicon.rs` (moved, the sentence's 88 tests unchanged); `cera_calendar::typed` (`read`, `How`,
  `Field`, `Reading`, `Took`, `Unread`, `MOST`), with this doc's tables as its tests; `date_alone` a thin call on it;
  `cera_core::times` (`Purpose`, `Writing`, `Custom`, `rows` and the lines); `snoozing::Level`; `goto::order`'s
  `Of::reads_first`; the wire's `GoTo::OpenSnooze` (protocol 16); the guard test; `cera-dev typed TEXT [--field
  snooze|schedule|expiration] [--free] [--at TIME] [--twelve] [--month-first]`.
- **`next month`** is the next calendar month's first day at the field's hour: at the moment above, Fri 1 January,
  which is Proton's Later This Week (the table said Mon 1 February before; that was the month after).
- **A year typed is shown,** for a time that has passed too (`2026-12-01`).
- **`tom`** finds Custom… by its name as well, below Tomorrow, as Go To's ranker finds any row.
- **A slip is corrected only towards words of four letters or more,** and only where the text as written reads as
  nothing; a lone `-`, `:` or `.` between words is passed over (`den 3 -`), and `from` and `fra` are fill words as
  `at` and `kl.` are.
- **Over the wire,** the level's rows for a text are kept until the text changes, so Return snoozes until the moment
  the row showed even when the minute has turned since. Return answers with the toast's words ("Conversation snoozed
  until Fri 1 January, 14:00"), ⌘Z unsnoozes through the same `Undo::Again` as GNOME's, and a time passed since it was
  shown snoozes nothing and says so.
- **Left for later:** Custom… is not offered on the Mac until it has the dialog, and the Mac's client has no call for
  the level yet (the Mac's pickers package).

### What TT2 built, and the details it settled

- **Built (GNOME, 2026-12-31):** `snooze.rs` draws `snoozing::Level` through a `goto::Level` (its `reads`, `reads_first`
  and `line` are the core's; `snoozing::read_time` is retired, so `tomorrow` shows once); `goto.rs`'s `RowList` has the
  dim line, described to a screen reader as the list's state; one Custom… dialog for Snooze, Schedule Send and
  Expiration (`time_dialog.rs`) with the typed field; `Picking` folded into `Purpose`; Schedule Send held to 90 days
  (`times::SCHEDULE_MOST`); the Calendar's date mode on `typed::read_days`; `snooze fri 14` at Go To's top level.
- **The Custom… dialog's readings** are rows under its field (each with its date and its distance, a check on the one
  the calendar and the clock show); a click sets the calendar and the clock to that reading and accepts nothing; Enter
  in the field accepts the time said under the dialog. So no key chooses what the screen does not show (the test
  above): the first reading is shown at once, the others one click away, and the button and Enter do what the line
  under the calendar says. The dialog's week starts on Monday for the composer's two (the composer does not read the
  account's setting), the account's for Snooze's.
- **The date mode's reader** is `typed::read_days`: the time field's reading with nothing dropped for being past, one
  row per day, a bare number or a year alone read as a date (`14` the 14th, `2027` its 1 January) rather than as a clock;
  a clock time typed there ("9am") is the day it falls on. The wire's date mode lists every reading and the dim line
  (`Listed.line`), so the Mac's gets the same.
- **The top level's snooze rows** use `reads_first`, so with `snooze fri 14` typed the row list is the level's typed rows
  and the search row: "Snooze…" is no longer beside them (its words do not each start a word of the text), and the
  typed row is first and highlighted. A bare `fri 14` stays a search.
- **Seen on the lab VM** (free plan): the level, Proton's rows by typing, one snooze to Proton's own time and its undo;
  the Custom… dialogs of Schedule Send and Expiration with their typed field. Snooze's Custom… and a typed custom time are
  paid-plan features the lab cannot show: they are on ROADMAP.md's live checks.

## Decided (maintainer, 2026-12-30)

1. **A typed time that cannot be done** (the plan has no custom times, or the time has passed) is one dimmed row
   saying why, one at most.
2. **On a free plan, Proton's own times only,** also when typed, reached by any words that mean them.
3. **`snooze fri 14` typed whole at Go To's top level** gives the same rows ("sure, its an extra feature"); a bare
   `fri 14` there stays unread. In TT2.
4. **The hours words** as written: a day alone 09:00 for Snooze and 08:00 for Schedule Send, morning the same,
   afternoon 13:00, evening and tonight 19:00, with the Danish words for the parts of the day (aften, middag and the
   rest, "What it reads").
5. **`5 days` and `1 uge`** give the day at 09:00 first and the hour it is now second; and a span and a time go
   together with leeway (`3 days at 10`, `3 days, 10`), each reading a row below the field.
6. **ISO 8601 is read** (`YYYY-MM-DD`, with a time, the compact form and the week forms).
