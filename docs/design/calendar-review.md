# Review: the Calendar window as a whole (GNOME first, the Mac after)

**Status: a review for the maintainer (2026-12-30) of the Calendar window as it is in 2.3.0 (develop 60c76091). Nothing
here is built, and DESIGN.md does not change until the maintainer has answered the questions at the end and said yes
to the package plan.** The maintainer (2026-12-30): "we still need the modern ux designer to review the calendar
section"; much of their discomfort with the calendar is design, not defects. So this review judges how the window
reads and moves as a whole: the grid, Month, Year, the sidebar, finding and making events, the narrow window, light
and dark. Making and changing events was reviewed the day before (`events-overhaul-review.md`); what it decided is
not reopened here, and where a finding touches its held packages (E4a, E4b, E5b, E6) it is folded into them.

**What was looked at.** The app on the GNOME lab VM (`ind-cera-gnome-1`, GNOME 50, 1280x800, run in the lab's zone,
Europe/Copenhagen) with lab account A ("Private") and B ("Work") signed in, named on the VM for the screenshots and
the names taken off after. A realistic week was made on account A with `cera-dev` (fifteen "Cera test: ..." events:
a daily stand-up repeating on weekdays, events of 15 minutes to 3 hours, three overlapping on Wednesday, an all-day
day, a four-day conference, a party past midnight, a lunch with a place, one A organised with B invited and one B
organised with A invited), and deleted after, with the invitees' copies; the eight invitation and cancellation mails they caused were moved to Trash. A Proton
Meet link was not made: the new event's card was typed into with "on Meet" and left by Escape, so nothing reached
Proton from the card. The request log stayed at 3 to 15 requests a minute per account (15 only at the window's first
look). Read: DESIGN.md's Calendar window and Go To's rules, both events-overhaul notes, `review-calendar-robustness.md`,
`mac.md` 3.3, `docs/parity.md`'s Calendar rows, PRINCIPLES.md, and the code where a finding needed its cause
(`cera_calendar::layout`, `linux/cera/src/calendar/views.rs`, `style.rs`). Proton's web calendar was read in
`../proton-ref/WebClients` (`applications/calendar/src/app`, `APP` below). The other apps are described from the
reviewer's knowledge; what was checked this session is cited under Sources, and what was not is marked unverified.

**The test every recommendation here passes** (DESIGN.md, "What Go To is for, and its rules"): *"from what is on the
screen, can the person tell exactly what Enter will do, without remembering anything done earlier in the list?"* No
recommendation adds a checkbox, an Apply button, a modifier on Enter, a hidden key or a single-letter key, and none
asks Proton for anything more.

## The verdict

**The window is built well and reads poorly.** Everything a calendar needs is there and works: every view, the
read-first card, the sentence that makes an event, drag and keys, Undo, offline, two accounts merged, Go To. What the
person feels is the grid at a glance. In a week with three overlaps and long titles (`shot-01`), most tiles say
"Cera t…" or "C…"; a three-hour block of deep work is a sliver for all three hours because two half-hour meetings
touch it; nothing tells the past from the future; in dark Soft the tiles of Proton's own default blue almost vanish
(`shot-16`); Month cuts the week holding today at the window's foot (`shot-03`); and the narrow window opens its
Agenda on the 25th with today out of sight (`shot-22`). None of that is a missing feature. It is layout, colour and
where the window starts, and it is what Fantastical, Calendar.app and Google get right and the person compares Cera
with. The fixes are small in code and mostly in the core, so the Mac gets them for free.

## Screenshots and wireframes

All in `~/developer/Private/Default/review/cera/`, the lab addresses masked; `shot-NN` below is
`review/cera/calendar-review-shot-NN-*.png`.

| Shot | What it shows |
|---|---|
| `shot-01-week-light` | Week 53, Soft, light: the realistic week |
| `shot-02-day-light` | Day, Wednesday 30 December |
| `shot-03-month-light` | Month: today's week cut at the foot, "5 more" |
| `shot-04-year-light` | Year, scrolled to this month |
| `shot-05-event-card` | The read-first event card |
| `shot-06-card-organiser-invitees` | The card of an event with an invitee |
| `shot-07-invitation-card` | An invitation's card: Accept, Maybe, Decline |
| `shot-08-new-card-empty`, `shot-09-new-card-typed` | The new event's card, empty, and with a long sentence typed |
| `shot-10-full-form` | Details…: the full form |
| `shot-11-search` | Search Events (Ctrl+F) |
| `shot-12-goto-empty`, `shot-13-goto-lunch`, `shot-14-goto-create` | Go To in the Calendar window |
| `shot-15-invitations` | The Invitations popover |
| `shot-16-week-dark`, `shot-17-month-dark`, `shot-18-card-dark` | Soft in the dark (the last shows a chosen empty slot) |
| `shot-19-week-vivid-dark`, `shot-20-week-vivid-light`, `shot-21-month-vivid-light` | Vivid |
| `shot-22-narrow-600`, `shot-23-narrow-360` | The narrow window's Agenda |
| `shot-24-narrow-360-day` | 360 wide: Today and Day pressed from Agenda (see "Found, to fix") |
| `shot-26-narrow-600-day`, `shot-27-narrow-560-card`, `shot-28-narrow-360-card` | Day when narrow, and the card as a bottom sheet |
| `shot-29-empty-week`, `shot-30-chosen-slot`, `shot-31-return-on-slot` | An empty week; a time chosen by the keys; Return on it |
| `shot-32-main-menu`, `shot-34-week-more-hours` | The main menu; Week zoomed out to most of the day |
| `shot-35-open-focus` | The window just opened: the period's first event outlined |

| Wireframe | Change |
|---|---|
| `review/cera/calendar-review-1-overlaps.png` | Overlapping events, today and proposed (findings 1 and 2) |
| `review/cera/calendar-review-2-week.png` | The week, proposed (findings 1 to 3, 6, 9) |
| `review/cera/calendar-review-3-month.png` | Month, proposed (finding 5) |
| `review/cera/calendar-review-4-dark-soft.png` | Soft in the dark, with contrast numbers (finding 4) |
| `review/cera/calendar-review-5-agenda-narrow.png` | The narrow window's Agenda (finding 7) |
| `review/cera/calendar-review-6-day-goto-card.png` | Day's spare width, Go To's date row, the new card's title (findings 8, 10, 11) |

Each has an `.svg` beside it.

## Findings, by how much they matter to the person

### 1. Overlapping events become slivers for as long as the group lasts

**Seen** (`shot-01`, `shot-02`, `shot-34`, wireframe 1). On Wednesday, two half-hour meetings at 15:30 cut "Deep work"
(14:00 to 17:00) to a third of the day's column for all three hours: its tile reads "C…" over "14:…". A 30-minute
"Quick sync" at 10:15 halves "Design review" for its whole 90 minutes. Cause: `cera_calendar::layout::layout` gives
every event of a group of overlapping events the group's number of columns, and a column the whole height. The same
meeting in two accounts (an invitation to both) widens the group by one more column.

**Why it matters.** The grid exists to be read at a glance, and the longest events, which are most of a day, are the
ones that lose their title. The person has to click to learn what a block is.

**What modern apps do.** Google Calendar staggers overlaps: a later event is drawn over the earlier one, indented, so
the earlier keeps most of the width and its title (as the GNOME Calendar and Evolution requests that ask for the same
describe it). Fantastical and Calendar.app put events that start together side by side and let a later one sit over
an earlier one (reviewer's knowledge, unverified in detail). Proton's web calendar splits columns as Cera does (Cera's
layout is its port), which is the one place following it costs readability.

**Recommendation** (wireframe 1, in the core so the Mac's grid is the same):
- Events that start within 30 minutes of each other go side by side, as now, but each takes the width that is free
  for its own span, not the group's.
- An event that starts 30 minutes or more after one it overlaps is drawn over it, indented by a third of the column,
  with an edge of the ground's colour. The earlier event keeps the column's width and its title. The keyboard's and
  the screen reader's order stay by start.
- The layout counts an event as tall as it is drawn. Today it counts 15 minutes (`MIN_DURATION`) while the tile is at
  least 20 pixels, so with most of the day shown (`shot-34`) the 15-minute stand-up at 09:30 covers the title of the
  event at 10:00. The core gets the minutes a tile takes at the zoom shown.
- The "+3" of a busy hour and Day showing every column stay as they are.

**Mac:** the same layout (core). **Requests:** none. **Flatpak:** none. **E6:** its invitees' busy blocks are drawn
behind events and never take a column, so they fit this layout unchanged.

### 2. Titles are cut to one line in tiles with room for four

**Seen** (`shot-01`, `shot-20`). "Design review" is 90 minutes tall (about 80 pixels) and 60 wide; it shows "Cera t…"
over "10:00 t…". Every timed tile has one title line, ellipsized, whatever its height.

**Why it matters.** Week's columns are about 130 pixels at 1280 with the sidebar shown; most real titles are longer
than that. Height is the room the grid has, and it is unused.

**What modern apps do.** Calendar.app, Fantastical and Google wrap the title over as many lines as the tile's height
holds, then the time; a short tile keeps one line.

**Recommendation** (wireframe 2): the title wraps by word (by character only for a word longer than the column) over
the lines the tile holds less one, then the time; a tile too short for two lines stays as DESIGN.md has it
("Standup · 09:30"). What is cut first is still the time, then the title's last line. The screen reader's name is
unchanged (the whole title, time, calendar, state).

**Mac:** the same rule in SwiftUI's line limit. **Requests, Flatpak:** none.

### 3. The past looks the same as the future

**Seen** (`shot-01`). Monday's and Tuesday's events are drawn exactly as Thursday's. Only the now-line in today's
column says where now is.

**Why it matters.** "What is still ahead of me this week" is the commonest glance at a week, and it needs the eye to
skip what is done.

**What modern apps do.** Google dims past events by default; Fantastical has "Dim items on previous days"; Proton's
web calendar draws a past event on a neutral fill with its colour only on the edge and its words at half opacity
(`APP/styles/_eventcell.scss`, `.isPast`). GNOME Calendar once faded the past and was asked to stop where it hurt
reading (GNOME Calendar issue 63).

**Recommendation** (wireframe 2; question 1): an event that has ended is drawn quieter **without fading its words**,
since Cera's rule is that every text meets AA: in Soft its fill drops from 22% to 10% of its colour, in Vivid it is
drawn as Soft is, and its title and time keep full contrast. Week, Day and Month only (search, Agenda and the cards
are lists and stay as they are). The time it changes is the minute the now-line moves.

**Mac:** the same (the fill rule is the core's `Fill`). **Requests, Flatpak:** none.

### 4. In dark Soft, six of Proton's colours vanish, Proton's default blue the worst

**Seen** (`shot-16`, `shot-17`, wireframe 4). Soft is 22% of the colour over the window with a 3-point edge in the
colour itself. On libadwaita's dark window (#222226) Proton's default blue (#273EB2) has an edge of **1.8:1** and a
fill of 1.1:1: the tile is a dark shape on a dark ground. Six of Proton's twenty colours fall under the 3:1 that
WCAG asks of a graphic (#273EB2 1.8, #54473F 1.8, #BA1E55 2.6, #5252CC 2.6, #0F735A 2.7, #A839A4 2.9); the other
fourteen pass. Vivid in the dark (`shot-19`) reads well. Light is fine in both.

**Why it matters.** The default calendar of every new Proton account is that blue, so a person who prefers dark sees
the weakest grid Cera draws, and DESIGN.md already admits Soft "reads dim on the dark window".

**What modern apps do.** Calendar.app and Google in dark mode lift each colour's lightness for the dark ground
rather than tinting the same dark colour (reviewer's knowledge, unverified in detail). Cera already has the rule for
its account tints: each at least 3:1 against every background of both styles (`cera_core::account_names`).

**Recommendation** (wireframe 4): in the dark style only, Soft's edge is the calendar's colour mixed toward white by
the least step that makes it 3:1 against the window (at most 20% for Proton's twenty: #273EB2 becomes #5265C1), and
the fill is 32% of that lifted colour, the words the theme's (11.2:1 or better). Computed in `cera_core::colours`
beside `Fill`, tested over Proton's twenty as the AA rule is. Proton's colours stay data: Cera only chooses how to
draw them, as it chooses the text on Vivid. The sidebar's check and the mini month keep the colour itself.

**Mac:** the same rule (core). **Requests, Flatpak:** none. **E5b:** Preferences' Soft and Vivid samples are redrawn
there; they should show this, so E5b follows it (package plan).

### 5. Month cuts today's week, and a timed event looks like an all-day one

**Seen** (`shot-03`, `shot-17`, `shot-21`). Month's rows are a fixed height, so at 1280x800 five weeks do not fit
and the week holding today is the last, cut at the window's foot: today shows two events and "5 more". Every event is
a filled bar; a timed one differs from an all-day one only by "09:30" before its title.

**Why it matters.** Month is opened to see this week and the next few, and today's is the one cut. Filled bars for
everything make a busy month a wall of colour, and the eye cannot find the day's all-day and several-day events, which
are what a month is read for.

**What modern apps do.** Calendar.app and Google size Month's weeks to the window. Proton's web calendar, Google and
Calendar.app draw a timed event in Month as the calendar's dot, the start and the title with no fill, and keep the
filled bar for all-day and several-day events (`APP/components/events/FullDayEvent.tsx`: a 4-pixel dot for a
part-day event; `_eventcell.scss`, `.isNotAllDay`: no background).

**Recommendation** (wireframe 3): Month keeps scrolling continuously (DESIGN.md), but its weeks share the window's
height (the month's five or six), a scroll settles on a week's edge, and opening Month shows the week holding today
(the anchor's week on a step). A timed event is a dot row: the dot in the calendar's colour, the start dim, the title
semibold, no fill; an unanswered invitation keeps its hatching on the dot (a hatched ring), a declined one its strike.
All-day and several-day events stay bars, above the dot rows. About twice as many events fit a day.

**Mac:** Calendar.app's Month is the same. **Requests:** none (the same periods are read). **Flatpak:** none.

### 6. The window does not start where the person is

**Seen.** After a restart the window opened on February 2027, the period it showed last (`windows.json` keeps the
view and the day; `cera_core::windows::CalendarPlace`). Day and Week open scrolled "an hour before now", which is
not a whole hour: the 08:00 label is cut under the all-day row, and the 07:30 gym session's tile is cut with its
title out of sight (`shot-01`, `shot-02`). On open the focus lands on the period's first event, which is drawn
outlined as if chosen (`shot-35`: "Lab copy" on the 25th, in Month).

**Why it matters.** A calendar is opened to see today. Opening on a week chosen days ago, half an hour scrolled, with
an old event looking selected, makes the first second one of orientation.

**What modern apps do.** Calendar.app, Fantastical and GNOME Calendar keep the view (Week, Month) and open on today
(reviewer's knowledge, unverified for each); none restores a date from an earlier day.

**Recommendation** (question 3): keep the view across runs, and open on today unless the window was closed less than
an hour ago (so a quick restart lands where it was). Day and Week scroll to the whole hour before now (or Day Starts),
with its label in full. The focus goes to the grid's chosen time (the hour shown first, today), never to an event, so
nothing looks selected until the person chooses.

**Mac:** the same on open; Calendar.app's state restoration keeps the view only. **Requests, Flatpak:** none.

### 7. The narrow window opens its Agenda on the past, and Today does not take you there

**Seen** (`shot-22`, `shot-23`). At 600 and at 360 wide, Agenda starts at the month's first day with events (Friday 25
December) and today is below the fold. Today is dimmed, so it says "you are there", while today cannot be seen; it is
dimmed whenever the period holds today. Pressing Day from Agenda hangs the window (see "Found, to fix").

**Why it matters.** The narrow window is the phone-sized one and the tiled one: the list is the calendar there, and
it opens on what is over.

**What modern apps do.** Google's Schedule view and Calendar.app's list open at today; Proton's web calendar has no
narrow list. Today always does something visible.

**Recommendation** (wireframe 5): Agenda opens scrolled so today's heading is at the top, the month's earlier days a
row above it ("Earlier this month: 3 days"), reached by scrolling up or pressing it. Today is dimmed only while today
is in view (in every view, by what is shown, not by the period); pressed, it scrolls to today. Past days' words in
Agenda are the secondary dim (the headings and times only; the titles keep AA).

**Mac:** no narrow window; the same rule for Today's state. **Requests, Flatpak:** none.

### 8. Day uses its width for nothing

**Seen** (`shot-02`, `shot-05`). Day at 1280 is one 920-pixel column: a lunch is a 920-pixel bar, and the card opens
over the grid. Today's tint covers the whole Day view, where it says nothing.

**Why it matters.** Day is chosen to plan a day; the details of its events are what the person wants beside it.

**What modern apps do.** Calendar.app's Day view shows the selected event's details beside the day (reviewer's
knowledge); Fantastical's Day shows a list and details; Notion Calendar opens an event's panel beside the grid.

**Recommendation** (wireframe 6, **folded into E4a**): E4a's pane opens by default in Day, beside the grid, showing
the selected event read first (the card's lines), else what is next today ("Up next today"); in Week it opens on
Edit as E4a has it. Day loses today's tint. Nothing new to build beyond E4a's pane and its default.

**Mac:** the inspector (⌥⌘I) is shown in Day by default, Calendar.app's way. **Requests:** none (the store).
**Flatpak:** none.

### 9. The mini month and the sidebar say less than they could

**Seen** (`shot-01`, `shot-29`). The mini month marks today and one chosen day the same way (a tinted circle), and
never the week or month shown: in Week 2 of January it tints the 13th. Each account heading ("Private") is followed
by a second heading ("My Calendars") although the account has calendars of one kind only.

**Why it matters.** The mini month is the map of where the grid is; two headings over two rows is weight with no
information.

**What modern apps do.** Google's mini month bands the week or days shown; Calendar.app's sidebar lists an account's
calendars under the account alone (reviewer's knowledge).

**Recommendation** (wireframe 2): the mini month bands the week shown (Week), rings the day (Day), and shows no band
in Month and Year; today keeps the accent circle, so today and the chosen day never look alike. A kind heading (My
Calendars, Shared with Me, Subscribed, Holidays) shows only where the account has two kinds or more.

**Mac:** Calendar.app's mini month the same. **Requests, Flatpak:** none.

### 10. There is no way to go to a date by the keyboard on GNOME

**Seen.** `docs/shortcuts.md` lists Go to Date… (Ctrl+Shift+T) as the Mac's; GNOME has none. Typing "5 march" into Go
To gives "New Event “5 march”" only (`shot-14` for its look), and the mini month's arrows are a month at a time.

**Why it matters.** "What is on 5 March?" is a common question, and the keyboard-first person has no answer but
Alt+Right twelve times.

**What modern apps do.** Fantastical and Notion Calendar take a typed date in their command bar and go there;
Calendar.app has Go to Date (⇧⌘T).

**Recommendation** (wireframe 6): text in Go To that reads as a date (or a week, "week 12") gives a row "Show Friday 5
March 2027" over "Week, in this window", before the creation row; Enter shows that day in the view shown. Ctrl+Shift+T
opens Go To with "Type a date: 5 March, next Friday, week 12" as its placeholder (Go To's date mode, as Ctrl+Shift+K
is its message mode). This passes Go To's test: the row says exactly where Enter goes (rule 8: text that reads as no
date gives no row). The core's sentence parser already reads dates in English and Danish.

**Mac:** ⇧⌘T and ⌘K the same rows. **Requests:** none. **Flatpak:** none.

### 11. The new event's card hides the sentence and never shows the title it will save

**Seen** (`shot-09`). After a long sentence the field shows its tail ("veek remind me 10 min before on Meet"). The
chips say what was read, but the title the event will get ("Coffee with John Smith") is shown nowhere except the ghost,
cut to "Coffee with Jo…". In `shot-08` and `shot-31`, the placeholder's ghost is translucent and drawn over Design
review and Quick sync, so its words and theirs mix.

**Why it matters.** Return saves a title the person has not seen. Fantastical's preview shows the parsed title above
the parsed details.

**Recommendation** (wireframe 6, **folded into E5b**, which already works on the placeholder): the field wraps over
two or three lines; under it the title the event gets, in the heading's size; the ghost is opaque (its colour's Soft
fill on the window's ground) and above the events it covers.

**Mac:** the Quick Event field the same. **Requests, Flatpak:** none.

### 12. Smaller things

- **Search's rows name the calendar but not its account** (`shot-11`): two rows say "My calendar", one Private's and
  one Work's. The card says "My calendar · Work"; the rows should say the same where two accounts are open.
- **The Calendar window's search is for mail** in Go To's last row ("Search Mail for “lunch”", `shot-13`) and in its
  main menu (`shot-32`), while Search Events is Ctrl+F. Question 4.
- **The event card's heading line takes a focus box** when the card opens by a click (`shot-06`): the ring belongs to
  the keyboard (`:focus-visible`).
- **The form still writes this year** on its date buttons ("Wed 30 Dec 2026", `shot-10`), against the review's V10.
  E4a replaces the form; its date buttons should follow V10.
- **Year shows nine months of twelve** at 1280x800 (`shot-04`); it opens on this month as DESIGN.md says. Fine; with
  finding 6 it opens on this year's month.

## What is fine and should stay

- **The day heads** (weekday small, the number large, today in the accent's circle) and **the now-line** in today's
  column only, with its dot: as Google draws them, and clearer than most.
- **The read-first card** (`shot-05` to `shot-07`): lines with one icon column, "›" where it opens more, Accept,
  Maybe, Decline as one group, "Only the organiser can change this event". The best surface in the window, and the
  bottom sheet under 600sp works at 560 and 360 (`shot-27`, `shot-28`).
- **The new event's card and its sentence** (`shot-09`): the chips, the overlap line in words, and the foot saying
  what Return does are ahead of every app looked at but Fantastical.
- **Vivid** (`shot-19` to `shot-21`): the best-reading grid Cera draws, in both styles. Soft stays the default (it is
  calmer in light); with finding 4 it holds up in the dark.
- **The all-day row** with several-day bars running across days, and the party past midnight continued into Friday
  (`shot-34`).
- **Year** (`shot-04`): the heat is the accent's, today solid, the shade never the only word.
- **The header**: ‹ Today › as one control, the title in steps never cut, the views as one group, the bottom bar when
  narrow (`shot-22`, `shot-23`).
- **Go To in the calendar** (`shot-12` to `shot-14`): the selected event's commands first, events by title, a
  creation row only where the text reads as an event.
- **The Invitations popover** (`shot-15`) and the hatched, outlined unanswered invitation.
- **Requests:** the whole session, a first look, every view, search, Go To and the cards, stayed at 3 to 15 requests a
  minute per account.

## Found, to fix (defects, not design)

- **Day pressed from Agenda hangs the window.** At 600 and at 360 wide, with Agenda shown, pressing Day in the bottom
  bar leaves Agenda on screen while the process runs at 190% CPU and grows by about 50 MB a second (to 2.4 GB within
  a minute the first time), until GNOME says "Not Responding" (`shot-24`). Seen twice from a fresh start; the requests stayed at 3
  a minute. Day reached in a wide window and then narrowed works (`shot-26`). PRINCIPLES.md, 3 (never hang).
- **A short event covers the next one's title at wide zooms:** the layout counts 15 minutes, the tile is drawn at
  least 20 pixels (`shot-34`, finding 1).
- **On open, the focus outlines the period's first event** as if selected (finding 6).
- **Search rows do not name the account** where calendars of two accounts share a name (finding 12).

## Questions for the maintainer

One at a time, each with a recommendation. Decided by this review, being reversible: the overlap layout's details
(once question 2 is answered), wrapping, dark Soft's lift, Month's weeks fitting the window and its dot rows, the mini
month's band, the kind headings, Agenda opening at today and Today's state, Day's pane by default (in E4a), Go To's
date row, the new card's title line (in E5b).

1. **Should events that have ended be drawn quieter in Week, Day and Month?** Quieter means a paler fill (10% in Soft,
   Vivid drawn as Soft), never faded words. *Recommended: yes.* Google, Fantastical and Proton's web calendar all set
   the past apart; Cera can do it without breaking its AA rule, and the week's "what is left" becomes one glance.
2. **Overlaps: may a later event sit over an earlier one, indented, instead of splitting the column?** The rule: events
   starting within 30 minutes of each other side by side (as today, but each as wide as is free), one starting 30
   minutes or more later drawn over the earlier, indented by a third. *Recommended: yes.* It departs from Proton's web
   calendar's layout, which Cera ports, in the one place where following it costs the person their titles; Google
   does it this way.
3. **Should the Calendar window open on today, keeping the view, unless it was closed less than an hour ago?**
   *Recommended: yes.* Today the window restores the day it showed, even weeks later. Mail keeps its place because a
   message is where one left off; a calendar's "where one left off" is today.
4. **In the Calendar window, should Go To's last row and the main menu search events?** That is "Search Events for
   “lunch”" last (what Ctrl+F does there), with "Search Mail for “lunch”" just before it, and Search Events in the
   main menu where Search Mail is. *Recommended: yes.* It bends "One list, everywhere" only in the search row, which
   is already the window's own (Mail's searches mail); the rows stay the same in every window otherwise.

## The package plan

Waits for the maintainer's yes, and for the maintainer's test of the new card and events that holds E4a, E4b, E5b and
E6 (ROADMAP, 2026-12-30). Every package: GNOME first, the core shared, the Mac's line in `docs/parity.md` (M3);
no request to Proton, so no new budget test, but a test that each view still reads the store only where it touches
the read; Flatpak impact none.

| # | Package | Findings | Files | Model |
|---|---|---|---|---|
| C0 | **Day from Agenda hangs** (a defect, first) | Found, to fix | `linux/cera/src/calendar/mod.rs`, `views.rs`; a GTK test that switches Agenda to Day narrow | Sonnet |
| C1 | **The grid reads**: the overlap layout (question 2), the drawn height in the layout, titles wrapping, the first hour whole, the past quieter (question 1), no today tint in Day | 1, 2, 3, 6 (the scroll) | `shared/cera-calendar/src/layout.rs`, `view.rs` (and their tests), `linux/cera/src/calendar/views.rs`, `style.rs`; DESIGN.md ("The event on the grid", "Grid"); `docs/parity.md` | Opus |
| C2 | **Colour in the dark**: dark Soft's lifted edge and fill | 4 | `shared/cera-core/src/colours.rs` (and its tests over Proton's twenty), `linux/cera/src/calendar/style.rs` (made again when the style changes); DESIGN.md ("The calendar's colours") | Sonnet |
| C3 | **Month and Agenda**: weeks fit the window, today's week in view, dot rows; Agenda at today; Today's state | 5, 7 | `linux/cera/src/calendar/views.rs` (`month`, `agenda_view`), `mod.rs` (Today), `style.rs`; `shared/cera-calendar/src/view.rs` if the dot rows change the row layout; DESIGN.md; `docs/parity.md` | Sonnet |
| C4 | **Where it starts, and the sidebar**: open on today (question 3), the focus on the grid, the mini month's band, kind headings, search rows' account, the card's focus ring | 6, 9, 12 | `shared/cera-core/src/windows.rs`, `linux/cera/src/calendar/mod.rs` (open), `sidebar.rs`, `search.rs`, `line.rs`; DESIGN.md | Sonnet |
| C5 | **Go to a date**: Go To's date row, Ctrl+Shift+T as its date mode, and question 4's search rows | 10, 12 | `linux/cera/src/calendar/goto.rs`, `cera_core::one_list`, `cera_core::commands`, `shared/cera-calendar/src/quick` (dates alone), `docs/shortcuts.md` (Ctrl+Shift+T built on GNOME), DESIGN.md ("What Go To is for", quoted in the brief) | Opus |
| E5b | **As planned, plus**: the new card's sentence wrapping and its title line, the opaque ghost; Preferences' samples drawn after C1 and C2 | 11 | as planned, `placeholder.rs` | Sonnet |
| E4a | **As planned, plus**: its pane open by default in Day, reading first, "Up next today" with nothing chosen; the form's dates by V10 | 8, 12 | as planned | Opus |
| E4b, E6 | As planned. E6's busy blocks sit behind events in C1's layout | | | Opus |

**Order.** C0 first, alone. Then C1, C4 and C5 side by side (C1 the core's layout and `views.rs`; C4 `windows.rs`,
`mod.rs`'s opening and `sidebar.rs`; C5 Go To: no file shared but DESIGN.md, which each edits in its own section).
Then C2 and C3 on C1's track, one agent after another (they share `style.rs` and `views.rs` with it). Then E5b, E4a,
E4b and E6 as planned, E5b after C2 so its samples show the final tile. A beta after C1 to C5, before the E
packages, so the maintainer sees the grid first. Each package is looked at on the GNOME VM at 1280 and at 600 wide, in
light and dark, Soft and Vivid, with a realistic week made and deleted as this review did.

## Sources

Read this session: Proton's web calendar in `../proton-ref/WebClients/applications/calendar/src/app`
(`styles/_eventcell.scss`, `.isPast` and `.isNotAllDay`; `components/events/FullDayEvent.tsx`, the dot of a part-day
event in Month); Cera's `shared/cera-calendar/src/layout.rs` (`layout`, `MIN_DURATION`), `view.rs` (`agenda`),
`linux/cera/src/calendar/style.rs`, `shared/cera-core/src/calendar/setup.rs` (Proton's twenty colours),
`shared/cera-core/src/windows.rs` (`CalendarPlace`). On the web: Flexibits' Fantastical settings help ("Dim items on
previous days", https://flexibits.com/fantastical/help/settings); GNOME Calendar issue 63, "fading out past events
sometimes hurts readability" (https://gitlab.gnome.org/GNOME/gnome-calendar/issues/63); GNOME Calendar issue 104 and
Evolution issue 2091, both asking for Google Calendar's staggered overlaps
(https://gitlab.gnome.org/GNOME/gnome-calendar/issues/104, https://gitlab.gnome.org/GNOME/evolution/-/issues/2091);
Search Engine Watch on Google Calendar fading past events
(https://searchenginewatch.com/sew/news/2105709/google-calendar-fades-past-events). Everything else about Calendar.app, Google, Fantastical
and Notion Calendar is the reviewer's knowledge and marked so where it matters.
