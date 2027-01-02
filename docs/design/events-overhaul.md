# Making and managing events, a modern overhaul (proposal)

**Status: a proposal for the maintainer's approval (2026-12-29). Nothing here is built, and nothing in DESIGN.md
changes until the maintainer has decided the questions marked "Decision".** Once approved, each part moves into
DESIGN.md's "Making and changing events" with its date, and this note stays as the reasoning behind it.

The request (the maintainer, 2026-12-29): "i feel this entire experience, editing and managing events, should have an
overhaul in regards to MODERN UX design and interaction." The scope is ROADMAP.md's "Making and managing events, a
modern overhaul": the popover, the quick form, the full form, invitees, Meet links, recurrence, reminders, moving and
resizing.

**How this was made.** Cera's own flows were run on the GNOME lab VM (`ind-cera-gnome-1`, lab account A, one test
event "Cera test: design review" made, edited and deleted; 2 to 5 requests a minute per account throughout) and are in
the screenshots below. Proton's web calendar was read in `../proton-ref/WebClients` (paths below, `APP` for
`applications/calendar/src/app`). GNOME Calendar was read in its source (main, past 50) and its release notes. The
others were read in their help pages and reviews; where a claim rests on a reviewer, or could not be confirmed, it
says so. Sources are at the end.

**The rules this keeps.** Go To and every list on its engine follow DESIGN.md, "What Go To is for, and its rules": no
checkbox, no Apply button, no modifier on Enter, no hidden key, and the test, *"from what is on the screen, can the
person tell exactly what Enter will do, without remembering anything done earlier in the list?"* The same test is
applied here to every field where Return makes or saves something. Never more requests than the person's own use
(AGENTS.md; every new path to Proton gets a request-budget test in `tests/core/guard.rs`). Proton's features only:
nothing Proton's API lacks. No single-letter keys (`tools/shortcuts-check.py`).

## Screenshots of today

In `~/developer/Private/Default/review/cera/`, the addresses masked:

| File | What it shows |
|---|---|
| `review/cera/events-today-1-new-event-popover.png` | A drag across Wednesday 10:00 to 12:00: the placeholder's popover, "New Event" to type over |
| `review/cera/events-today-2-made-with-undo.png` | The title typed and Return: made at Proton, the toast with Undo |
| `review/cera/events-today-3-event-popover.png` | A click on the event: the same form, its title selected for typing over |
| `review/cera/events-today-4-event-menu.png` | The popover's menu: Edit…, Duplicate, Delete |
| `review/cera/events-today-5-full-form.png` | Edit…: the full form, a modal dialog over the grid |
| `review/cera/events-today-6-full-form-lower.png` | The form's lower half: Notifications, Attendees, Notes, Delete Event |
| `review/cera/events-today-7-custom-repeat.png` | Repeat's Custom…: a second modal dialog over the first |
| `review/cera/events-today-8-new-event-line.png` | The header's "+": the one line, read as it is typed |

## What Cera does today, seen on the VM

Cera is already ahead of every app looked at in three things, and those stay: **every change has Undo** (a toast and
Ctrl+Z, a series split joined back included; Proton's web calendar has no undo at all, `grep -i undo` over `APP`
finds nothing, and GNOME Calendar undoes a delete only, `gcal-window.c`); **direct manipulation is complete** (drag to
make, move, resize either edge, Ctrl to copy, spring to the next period, drop on a calendar, keys that move an event;
Proton's web calendar cannot resize a timed event and asks for Save after every move, `timeGridMouseHandler.ts`,
`InteractiveCalendarView.tsx`); and **the one line reads English and Danish with the result shown before Return**
(`events-today-8`), which only Fantastical matches.

What feels dated is the shape of the surfaces, not what they can do:

1. **Looking at an event is editing it.** A click opens the same form the new event has (`events-today-3`), the
   title selected and focused, so a key typed to do something else replaces the title, and an event reads as a stack
   of grey fields rather than as what it is. Calendar.app's popover, Google's and Proton's all open on a card that
   reads as text; the fields appear where one clicks.
2. **Three ways in, each its own.** A drag or a double click gives the placeholder popover; the header's "+" and
   Ctrl+N give the one line; Add Details… gives the dialog. The parser, Cera's best part, is only behind "+": typing
   "Lunch with Anna at Café Noir" into the placeholder's title makes an event titled exactly that, with no place and
   no one invited.
3. **The full form is a modal over the grid** (`events-today-5`): the week it is changing is dimmed behind it, so a
   time typed cannot be seen against the day's other events, and Custom… opens **a second modal on the first**
   (`events-today-7`), which both HIGs advise against (Apple: never a cascade of popovers or sheets; GNOME: inline
   controls before dialogs). The form is long (eleven groups) and one column, its order is a settings page's, and
   Delete Event at its foot draws as a thin squashed bar (`events-today-6`, a styling bug to fix whatever is
   decided).
4. **Repeat's choices do not say what they mean.** "Every Week" and "Every Month" (`events-today-5`'s Repeat menu)
   do not say on which day; Proton's own presets do ("Every week on Wednesday", "Every month on day 30" or "on the
   last Wednesday", and "Every weekday", `FrequencyInput.tsx`), and GNOME Calendar has "Monday to Friday". In
   Custom… the start's weekday is drawn dimmed (`events-today-7`), which reads as *off* while it is always on.
5. **Reminders are hidden behind a switch.** "The Calendar's Own" (`events-today-6`) does not say what they are
   ("15 minutes before, by notification"), so the person turns it off to find out.
6. **Invitees are a token field and nothing else.** No one's availability is shown, though Proton has it (busy
   times, below); a token cannot be made optional, though Proton keeps the role and Cera reads it.
7. **The popover has no reading order for an event with more.** Join, the answers, the attendees and the actions
   stack under the fields (`popover.rs`), so a meeting with six people is a tall form with links at its foot.

## What the best do, part by part

| Part | Proton web | GNOME Calendar (50, main) | Calendar.app (macOS 26) | Google Calendar | Fantastical | Notion Calendar |
|---|---|---|---|---|---|---|
| Create | Click or drag, a popover with the whole form in small; Save | Click or drag, Quick Add: a title and a calendar list, Edit Details / Save Event | Drag or double click, then the event's popover; Quick Event from the toolbar | Click or drag, a small form; More options | A sentence, parsed and shown as typed | Double click; Space to "Describe this event" (reviewer) |
| Natural language | None | None | Quick Event (grammar not documented) | Not documented | Title, time, place, `with`, `/calendar`, repeat, `alert` | Title, time, people (reviewer) |
| Look at an event | A card: title, time, repeat, Join, place, people, reminders, calendar, notes; Edit, Duplicate, Delete | A card: title, time, place, notes; menu | The popover, fields as text until clicked | A card; Edit opens a page | An inspector | A side panel |
| Full edit | Modal over the grid | `AdwDialog` (Cancel, Done) | The popover itself, larger | A full page with Save | Inspector | Side panel |
| Repeat | Contextual presets, Custom modal, ends never, on a date, after N | Presets, End Repeat inline | Presets, Custom | Presets, custom, at most 730 | Typed ("every Tuesday until 2/5") | |
| Reminders | Per event, notification or email, calendar's defaults | Add Reminder | Alert menu | | Typed (`alert 30 minutes`) | |
| Invitees | Autocomplete, optional toggle, busy times on the grid (paid) | Shows them (50), editing planned | Token field | Autocomplete, Find a time (up to 50) | `with`, Proposals | |
| Video link | "Add Proton Meet conferencing", auto-added with the first invitee | Recognised only | Video call menu | Add Meet | | Zoom or Meet |
| Move, resize | Move (30 min snap), Save asked after; no resize | Move; resize not found | Move, both edges | Move, resize, duplicate (modifier unofficial) | Option keeps the end | Drag |
| Undo | None | Delete only, a toast | Edit ▸ Undo | `z` | | |
| Keys | N, T, 1 to 3, ⌘K, ?, all single letters behind a setting | Ctrl+N, Ctrl+F, Alt+1 to 3 | ⌘N, ⌘E, ⌘I, Delete | c, e, z, single letters behind a setting | A global key | Single letters, ⌘K |

**The patterns that recur among the best**, and that Cera should take:

- **One card, read first, edited where it is touched.** The event opens as text; a line becomes a field when it is
  clicked or reached with Tab; nothing is selected for typing over (Calendar.app, Proton's card, Google's card).
- **The fast path is a sentence, and the sentence fills the same fields as the form** (Fantastical, Notion
  Calendar, Calendar.app's Quick Event).
- **The long edit happens beside the grid, not over it** (Fantastical's inspector, Notion Calendar's panel, the
  Mac's inspector that DESIGN.md already plans), so a time changed is seen in the week as it changes. Apple's HIG
  puts an inspector in a trailing column beside the content (WWDC 2023, "Inspectors").
- **Choices name the case**: "Every Wednesday", not "Every Week".
- **Availability next to the invitees** (Google's Find a time, Outlook's Scheduling Assistant, Proton's busy times).
- **Undo instead of asking**, except where mail goes out (GNOME HIG, "Dialogs" and "Toasts"; Apple's HIG, "Undo and
  redo": show what was undone).

## The proposal

The overhaul has one idea: **an event is one card at three depths**, the same on every way in. A glance (the
popover, read first), an edit in place (any line of the card, clicked or reached with Tab), and the whole event (the
same card grown into an inspector beside the grid). The new event is that card too, with a title that reads a
sentence. Each part below says what changes; what is not mentioned stays as DESIGN.md has it.

### 1. Creating an event

**Now:** a drag, a double click or Return on a chosen time makes the placeholder and its popover; "+" and Ctrl+N
make the one line; Add Details… the dialog.

**Proposed:**
- **The placeholder's title is the one line** (Decision 3). Typed into the title of a new event, "Lunch with Anna
  at Café Noir" reads as the one line reads it: the place goes to Place, Anna is invited, and what was read is
  underlined in the title as in today's line (`events-today-8`). Under the title, one quiet line says what Return
  will make ("Invites Anna Berg · Café Noir"), so the test holds: the screen says exactly what Return does. A time in
  the text **moves the placeholder's ghost in the grid as it is typed**, so the drag's time is visibly replaced; with
  no time in the text, the drag's time stands. Return makes it, as today; a line that invites people asks "Send
  Invitation to 1 Invitee?" first, as today.
- **"+" and Ctrl+N give the same placeholder card**, at the time the grid has chosen (else the next whole hour, as
  the one line does now), with its title focused. The separate one-line popover goes: there is one way to type an
  event, and it is the same wherever an event is begun. Go To's "New Event “…”" row stays as it is (it already reads
  the same text the same way).
- **The parser grows by what Proton keeps** (Decision 4): repeats ("every Tuesday", "every weekday", "every other
  week", "daily until 3 March", "hver tirsdag", "hver anden uge"), reminders ("remind me 10 min before", "påmind 1
  time før"), date ranges ("3-5 March"), "tonight", "in 2 hours" (DESIGN.md already lists the last three as left).
  The calendar is **not** typed: it is the card's calendar picker, visible, with its colour dot (a `/work` syntax
  would be a hidden key).
- **Placeholder drag and resize** (DESIGN.md lists it as not built): the ghost of a new event moves and resizes as an
  event's does, so a drag that was ten minutes off is mended in place, not begun again.
- **Mac:** Calendar.app's Quick Event field and the popover are the same card; ⌘N gives the placeholder card at the
  chosen time, as on GNOME.

*Why:* one way in means one thing to learn, and the parser stops being a feature behind a button. Showing the ghost
move as a time is typed keeps the Go To test: nothing Return does is a guess the person cannot see.

### 2. Looking at an event: the popover, read first

**Now:** a form, the title selected (`events-today-3`).

**Proposed** (Decision 1):
- The popover opens **as a card that reads**: the title as a heading, then one line each for when (with the zone
  where it differs, and the repeat in words: "Every Wednesday until 3 March"), the calendar with its dot, the place,
  Join (where a link is on offer), the person's answer when invited, the invitees summarised ("Anna, Bo and 3 more ·
  2 going"), the reminders in words ("15 minutes before"), and the notes (cut at a few lines, "Show All").
- **Each line is a control**: it looks as text, shows a hover and a focus ring, and becomes its field when clicked or
  when Return or Space is pressed on it; Tab moves from line to line. The focus starts on the title *heading*, not
  inside an entry, so nothing typed replaces anything. Leaving a field saves it, as today (one-offs at once with
  Undo; repeating or invited events once, as the popover closes, asking once).
- The buttons at the foot are **Edit…** (the inspector) and the menu (Duplicate, Copy, Delete, Email Attendees…,
  Show Invitation in Mail); the invitation's Accept, Maybe, Decline stay a toggle group at the card's top for an
  invitation, where it is the one thing to do.
- **A read-only event** looks exactly the same, with no hover on its lines and the reason at the foot, as now.
- **Mac:** this is Calendar.app's own popover; nothing changes there but parity.

*Why:* the person looks far more often than they edit. A card that reads is faster to scan; editing stays one click
away and is never an accident. Apple's HIG gives the calendar popover as its example of "a few related tasks", and
asks that a popover that closes by itself save, as Cera's already does.

### 3. The whole event: an inspector beside the grid

**Now:** an `AdwDialog` over the grid, Custom… a second dialog on it.

**Proposed** (Decision 2):
- **Edit… (Ctrl+E) opens the inspector**: a pane at the window's end, beside the grid, as wide as a sidebar (about
  360 pixels), the grid narrowing to make room (an `AdwOverlaySplitView` on the content's end side, pinned while the
  window is at least 1000sp; under that it overlays the grid, and under 500sp it is a bottom sheet, the dialog of
  today). The event stays visible and selected in the grid, and **a time changed in the inspector moves the event's
  ghost in the grid as it is typed**.
- **The same card, grown**: the popover's lines, each now its field, in the popover's order, under the same icons,
  with the groups the popover leaves out: Repeat, Reminders (each in words, Add Reminder), Time Zone, the invitees as
  rows with availability (part 6), the Meet group (part 7) and Notes, full height. Delete Event is a proper
  destructive button at the foot.
- **Sub-pages, not dialogs**: Custom Repeat, the time zone search and an attendee's details push a page inside the
  inspector (`AdwNavigationView`, as GNOME Calendar's editor pushes its attendee page), with a back arrow. Nothing
  stacks.
- **Saving follows the popover's rule**, so there is one rule: a one-off event with no invitees saves each field as
  it is left, with Undo in a toast (no Save, no Cancel; Ctrl+Z puts back). An event that repeats or invites people
  keeps its changes until they are sent: a bar at the inspector's foot says what will happen in Proton's terms ("Send
  Update to 3 Invitees", "Change All Events", or both) with that button and **Discard Changes**; closing the
  inspector or choosing another event with changes held asks the same question in an alert. Return in a field never
  sends mail: the bar's button does.
- **The inspector follows the selection** while open: choosing another event in the grid shows that one (after the
  held-changes question, where there are any). Escape or its close button hides it.
- **Mac:** the inspector DESIGN.md already plans (⌥⌘I, open question 1 of mac.md) becomes the one full form, so the
  two platforms have the same structure; on the Mac it is the trailing inspector column of macOS 26.

*Why:* an event is edited against the week it sits in. A dialog hides the week and stacks a second dialog for a
repeat; an inspector keeps both in view, removes the cascade, and lets the Mac and GNOME share one shape. Instant
saving with Undo matches the popover, so a person never has to remember which surface wants Save; mail, which
cannot be undone, is the only thing that waits for a button that names it.

### 4. Times and time zones

**Now:** start and end each a date button and a typed time; Set Time Zone… shows a combo of every zone with search;
Set End Time Zone… for a flight.

**Proposed:**
- The **end shows the length** as it is typed ("12:00 · 2 hours"), and the end time's menu offers lengths from the
  start (30 min, 1 hour, 1.5 hours, 2 hours), as Proton's web form and Calendar.app do; a time may still be typed.
- **The zone is a line under the times** ("Copenhagen time" in the popover only where it differs; in the inspector
  always, as a button) opening a sub-page with a search field and the **recent and the secondary zone first**
  (Proton's secondary zone, the event's zone, the zones used before on this computer), then every zone Proton keeps.
  Start and End zones stay apart only where the event has two (a flight).
- An event in another zone shows **both times** in the card: "15:00 to 16:00 New York (21:00 to 22:00 here)".
- **Mac:** the same, with the system's time zone menu look.

*Why:* the length is what people think in; the recent zones are nearly always the one wanted; both times answer the
only question a zone raises.

### 5. Repeat

**Now:** Never, Every Day, Week, Month, Year, Custom… (a second dialog).

**Proposed:**
- **Proton's presets, named for the event**: Does Not Repeat, Every Day, Every Weekday (Monday to Friday), Every
  Wednesday, Every Month on the 30th, Every Month on the Last Wednesday (or "the Second Tuesday"), Every Year on 30
  December, Custom… (`FrequencyInput.tsx`: Proton offers exactly these). The names follow the start as it moves.
- **Custom is a sub-page of the inspector** (part 3), not a dialog: Every so many days, weeks, months, years; the
  week's days as a toggle row where the start's day is **shown on and locked**, not dimmed; the month's choice; Ends
  Never, On a day, After so many times. The rule in words under it as today. Back returns with the rule kept; there
  is no Done, since nothing is sent until the event is.
- **Typed**: "every Tuesday until March" in a new event's title (part 1).
- The question on changing one of a series keeps Proton's rules exactly (`getRecurringSaveType.ts`) and Cera's words
  as now: Only This Event, All Future Events (never from the first, and not where there are invitees), All Events.
- **Mac:** Calendar.app's Repeat menu with the same names, Custom… its sheet as Calendar.app's.

### 6. Reminders

**Now:** a switch, "The Calendar's Own", and under it, when off, the event's own list.

**Proposed:**
- **Say them**: the reminders are a list in words, always shown: "15 minutes before" and "1 day before at 09:00 by
  email", with "From the calendar" in small words under them while they are the calendar's own. Changing any one of
  them makes them the event's own, and **Use the Calendar's** (a flat button, shown only then) puts the calendar's
  back. Add Reminder, at most ten (Proton's `MAX_NOTIFICATIONS`).
- Proton keeps a reminder as a number and a unit before the event (minutes, hours, days or weeks, or at its start;
  for an all-day event, days or weeks before at a time of day, `notificationOptions.ts`), so each reminder's choice
  offers the common ones (at the start, 10 and 30 minutes, 1 hour, 1 day before; for all-day events the day before
  and the day itself at 09:00) and Other… last, a sub-page with the number and the unit. Nothing beyond Proton's
  model.
- **Typed**: "remind me 10 min before" (part 1).
- **Mac:** Calendar.app's Alert menu, the same choices.

*Why:* a switch that hides what it switches is the one control in the form that has to be tried to be understood.

### 7. Invitees and availability

**Now:** a token field completed from contacts, each token with the answer; mail asked for on Save.

**Proposed:**
- **The invitees are rows** in the inspector (avatar, name, answer in words, Proton or outside, a menu with **Make
  Optional** or **Make Required**, Remove, and Email), with one field at the top to add by name or address,
  completed from the account's contacts as the composer's recipients are (as DESIGN.md's Attendees are today). Proton
  keeps the role (`ICAL_ATTENDEE_ROLE`); Cera already reads `optional`, so only the menu is new. The popover keeps
  its summary.
- **Busy times** (Decision 5): where the account's plan has Proton's busy slots (`hasBusySlots`, the web's
  `useBusySlotsAvailable`), each invitee row gets a coloured dot, and their busy times are drawn on the grid behind
  the event being edited, as Proton's web calendar does (`PartDayBusyEvent.tsx`; at most ten people shown); a
  person whose times Proton cannot give says "Availability unknown". **What it costs**: Proton's route is `GET
  calendar/v1/{email}/busy-schedule` with four kinds per person per range (`busySlotsListener.helpers.ts`), so four
  requests per invitee for the week shown. Cera asks only while the inspector or the popover of an event the person
  is inviting to is open, only for the shown week, once per invitee and week (kept for the life of the inspector,
  not refetched on a redraw or a keystroke), never for an event merely looked at, and never in the background; a
  request-budget test pins it ("one invitee added, one week: 4 requests; the same week drawn again: 0"). It is the
  person's own use: the web calendar asks the same at the same moment.
- **"Find a Time"** (Google's) is not proposed: Proton offers no such query, and Cera would have to page through
  weeks of busy times to make one, which is more than the person asked.
- Mail is asked for as now ("Send Invitation to 1 Invitee?"), but through the inspector's bar (part 3), so it is
  visible before it is asked.
- **Mac:** Calendar.app's invitee rows, with the same dots and busy blocks where the plan has them.

### 8. Proton Meet links

**Now:** Add Proton Meet Link in the form and the popover; automatic with the first invitee where Proton's setting
says, told before saving ("A Proton Meet link will be added").

**Proposed:** keep the behaviour; change only its place. In the card, the video line sits **right under the time**
(where Proton, Google and Outlook put it: the second thing one needs), as **Join** with the provider's name when
there is a link, and as a quiet **Add Proton Meet Link** line when there is none and the person organises it. Copy
Link and Remove Meet Link go into that line's menu. Zoom is not proposed: Proton offers it only on paid plans with
an organisation's setting and an OAuth sign-in in the browser (`useZoomIntegration`), which Cera does not have.

### 9. Moving and resizing

**Now:** complete (above), and better than Proton's web calendar, which cannot resize and asks for Save after a
move.

**Proposed** (small): the placeholder moves and resizes (part 1); an event's end can be dragged past midnight (listed
as left); **the length shows on the ghost while resizing** ("10:00 to 11:30 · 1.5 hours"). No finer snap is proposed:
Shift already means a move between accounts on a drop, and quarters are finer than Proton's own half hours. Selecting several events (Ctrl+click) to move or delete them together is
**not** proposed now: Proton has no batch change, it would be one request per event, and nobody has asked for it.

### 10. Keys

Nothing single-letter (Cera's rule). Proposed, each in `docs/shortcuts.md` first:
- **Ctrl+E** opens the inspector on the selected event (today the form); **Ctrl+Alt+I**, the inspector's key in `docs/shortcuts.md` (free in Mail since the person pane left GNOME, D-0150) (the Calendar row says "none: the form is a dialog"), shows and
  hides it, as the Mac's ⌥⌘I.
- In the popover and the inspector, **Return or Space on a line** edits it, **Tab** moves between lines, **Escape**
  leaves a field (keeping what was typed), then closes.
- Everything else stays (Ctrl+N, Ctrl+D, Ctrl+C, Ctrl+V, Delete, Alt+Shift with the arrows, Ctrl+Z, Ctrl+J).
- Go To gains nothing new beyond the rows of what is built: "Edit “Lunch”…" opens the inspector, and the inspector's
  held changes appear as "Send Update to 3 Invitees" only while held (rule 4: what is on the screen).

### 11. Asking, and undo

Unchanged in principle: Undo for everything that does not mail; a question that names what is mailed. The change
is **where** the question is asked: a held change's mail is a visible bar in the inspector (part 3) before it is an
alert, so the person sees what Return or Close will lead to.

## Decisions for the maintainer

Each with a recommendation. The rest of the proposal follows from them or is Proton parity.

- **Decision 1. The popover opens read first.** The card reads as text, each line becomes its field when clicked or
  reached by Tab, the focus starts on the title heading. *The alternative:* keep today's always-a-form popover, only
  restyled. **Recommended: read first.** It is what Calendar.app, Google and Proton do; it stops a stray key from
  replacing a title; editing stays one click away.
- **Decision 2. The full form becomes an inspector beside the grid** (a dialog only when the window is narrow), with
  sub-pages in place of the second dialog, and saving by field with Undo, except changes that mail invitees or change
  a series, which wait for a bar that names them. *The alternative:* keep GNOME Calendar's `AdwDialog` with Save and
  Cancel (DESIGN.md's current "On GNOME"), only shortened, with Custom… as a sub-page. **Recommended: the
  inspector**, for the reasons in part 3; it departs from GNOME Calendar (whose editor is a dialog) and joins the
  Mac's plan, so the two platforms share one shape. This is the largest change and the one that needs the most care
  on narrow widths.
- **Decision 3. The new event's title reads a sentence, and "+" opens the same card.** *The alternative:* keep the
  one-line popover behind "+" and a plain title in the placeholder. **Recommended: one card**, with the ghost moving
  as a typed time is read, so Return's result is always on the screen.
- **Decision 4. What the sentence may say.** Repeats and reminders typed, in English and Danish; the calendar chosen
  in the card, never typed. **Recommended: as said**, since repeats and reminders are things Proton keeps on the
  event and read unambiguously, while a typed calendar name is a syntax to remember.
- **Decision 5. Busy times of invitees.** Proton's own feature, on plans with busy slots, at four requests per
  invitee per week shown, only while the person is inviting. The lab accounts are free, so it can be tested on the
  fake Proton only and goes on the live-check list for the maintainer's account. **Recommended: build it, last**
  (package E6), after the plan's entitlements are read (which "Show others when I'm busy" also waits for).
- **Decision 6. A colour per event.** Proton keeps one on paid plans (`EventColorSelect.tsx`, an upsell on free
  ones). **Recommended: not in this overhaul**; add it with the entitlements work, as a line in the inspector, so a
  free plan never sees a control it cannot use.

## Packages, in order

Each package ships with its doc changes (DESIGN.md's "Making and changing events", `docs/parity.md`'s rows,
`docs/shortcuts.md` for keys) and is checked on a GNOME VM with a lab account's test events, deleted after. The
Mac's side of each is noted; it follows in the Mac's own wave (M3), on the same core.

| # | Package | Files touched | Model | Needs |
|---|---|---|---|---|
| E1 | **Proton parity and small fixes in today's form**: Repeat's named presets with Every Weekday; Custom's locked start day; reminders said in words with Use the Calendar's; Make Optional on an invitee; Delete Event's destructive button; the end's length shown | `linux/cera/src/calendar/form.rs`, `repeat.rs`, `shared/cera-calendar/src/custom.rs` (the preset names), `cera_core::calendar` (the optional role written), DESIGN.md, `docs/parity.md` | Sonnet | nothing: Proton's own, no decision |
| E2 | **The popover read first** (Decision 1): the card, lines as controls, focus on the heading, Join under the time, reminders and repeat in words | `popover.rs`, `fields.rs`, `meet.rs` (the line), `goto.rs` (rows unchanged, checked), GTK tests in `popover.rs`, DESIGN.md | Opus | Decision 1 |
| E3 | **One card to create** (Decision 3) and **the sentence grows** (Decision 4): the placeholder's title read by `cera_calendar::quick`, the ghost moving live, "+" and Ctrl+N giving the card, the one-line popover removed; repeats, reminders, ranges, "tonight", "in 2 hours" in the parser, English and Danish | `shared/cera-calendar/src/quick.rs` and its tests, `placeholder.rs`, `quick.rs` (to the card), `edit.rs` (`make_draft`), `goto.rs` (the New Event row), DESIGN.md, ARCHITECTURE.md ("Commands, Go To and typed times") | Opus | Decisions 3, 4 |
| E4 | **The inspector** (Decision 2): the pane, its breakpoints (pinned, overlay, bottom sheet), sub-pages for Custom Repeat, the zone search and an attendee, saving by field, the held-changes bar, following the selection, Ctrl+E and Ctrl+Alt+I | new `linux/cera/src/calendar/inspector.rs` (from `form.rs`, which goes), `mod.rs` (the layout), `repeat.rs` (a page), `edit.rs` (held changes, the question), `meet.rs`, `docs/shortcuts.md`, DESIGN.md, `docs/parity.md` | Opus | Decision 2, E2 |
| E5 | **Direct manipulation's gaps**: the placeholder dragged and resized, an end past midnight, the length on the ghost | `drag.rs`, `placeholder.rs`, `cera_calendar::editing`, DESIGN.md | Sonnet | E3 |
| E6 | **Busy times** (Decision 5): the route, a cache per inspector, the request guard's kind and its budget test, the dots and the grid's busy blocks, "Availability unknown" | `shared/cera-core/src/calendar.rs` (a `busy_schedule` call), `shared/cera-core/tests/core/guard.rs`, a contract file in `tests/contract/`, `views.rs` (the blocks), `inspector.rs` (the dots), `third_party/upstream.toml` (the port of `busySlots`), ARCHITECTURE.md ("Using the SDK"), ROADMAP.md (the live check) | Opus | Decision 5, the plan's entitlements, E4 |

E1 can start at once (it needs no decision and changes nothing the others replace in a way that is lost: its rows
move into the inspector in E4). E2 and E3 can run side by side after the decisions (they touch different files, but
both `fields.rs`: E2 first if run in one wave). E4 is the long one. E5 is small. E6 waits for the entitlements.

## Sources

Proton's web calendar (read 2026-12-29 in `../proton-ref/WebClients`):
- Creating, the popover form and Enter: `APP/components/eventModal/CreateEventPopover.tsx`,
  `APP/components/eventModal/EventForm.tsx`, `APP/components/eventModal/rows/MiniDateTimeRows.tsx`.
- Click and drag on the grid, 30 minute snap, no resize, Save after a move:
  `APP/components/calendar/interactions/timeGridMouseHandler.ts`, `APP/components/calendar/TimeGrid.tsx`,
  `APP/containers/calendar/InteractiveCalendarView.tsx`.
- The event card: `APP/components/events/EventPopover.tsx`, `APP/components/events/PopoverEventContent.tsx`,
  `APP/components/events/eventPopoverButtons/EventPopoverButtons.tsx`.
- Repeat presets and custom: `APP/components/eventModal/inputs/FrequencyInput.tsx`,
  `APP/components/eventModal/CustomFrequencyModal.tsx`, `APP/components/eventModal/rows/EndsRow.tsx`.
- Video: `APP/components/eventModal/rows/RowVideoConference.tsx`,
  `packages/calendar-video-conferencing/protonMeetIntegration/useProtonMeetIntegration.ts`, `shouldAutoAddMeetingLink.ts`.
- Invitees: `APP/components/eventModal/inputs/ParticipantsInput.tsx`, `ParticipantRow.tsx`.
- Reminders: `packages/calendar-settings/notifications/inputs/notificationOptions.ts`, `MAX_NOTIFICATIONS`.
- Series questions: `APP/containers/calendar/eventActions/getRecurringSaveType.ts`, `recurringHelper.ts`.
- Mail on save: `APP/containers/calendar/eventActions/getSaveSingleEventActions.ts`, `editSingleConfirmTexts.ts`.
- Busy times: `packages/shared/lib/api/calendars.ts` (`getBusySlots`), `APP/store/busySlots/busySlotsListener.helpers.ts`,
  `APP/hooks/useBusySlots.ts`, `packages/calendar-settings/hooks/useBusySlotsAvailable.ts`,
  `packages/shared/lib/calendar/constants.ts` (`BUSY_TIME_SLOTS_MAX_ATTENDEES_DISPLAYED`).
- Keys: `APP/hooks/useCalendarHotkeys.ts`. Event colour: `EventColorSelect.tsx`.

GNOME:
- GNOME Calendar's NEWS: https://gitlab.gnome.org/GNOME/gnome-calendar/-/blob/main/NEWS (47: the editor and the
  preview popover reworked; 48: a zone for the start and the end; 49: the window redesigned; 50: Quick Add redone,
  attendees shown, arrow keys in Month; later: the editor cleaned up). Read in source: `gcal-quick-add-popover.blp`,
  `gcal-event-popover.blp`, `event-editor/gcal-event-editor-dialog.blp`, `shortcuts-dialog.blp`, `gcal-window.c`.
- GNOME 50's release notes: https://release.gnome.org/50/
- This Week in GNOME on Quick Add's keyboard reach: https://thisweek.gnome.org/posts/2025/11/twig-226/ ; on the
  editor's attendees: https://thisweek.gnome.org/posts/2026/01/twig-233/
- GNOME HIG: popovers https://developer.gnome.org/hig/patterns/containers/popovers.html ; dialogs (undo before
  confirmation, inline before dialogs) https://developer.gnome.org/hig/patterns/feedback/dialogs.html ; toasts
  https://developer.gnome.org/hig/patterns/feedback/toasts.html ; boxed lists
  https://developer.gnome.org/hig/patterns/containers/boxed-lists.html ; text fields (suggestions, tags)
  https://developer.gnome.org/hig/patterns/controls/text-fields.html ; keyboard
  https://developer.gnome.org/hig/guidelines/keyboard.html
- Adaptive dialogs and bottom sheets: https://gnome.pages.gitlab.gnome.org/libadwaita/doc/main/migrating-to-adaptive-dialogs.html
- Evolution's free/busy: https://evolution-1832eb.pages.gitlab.gnome.org/help/calendar-free-busy.html

Apple:
- HIG: popovers (the calendar popover as the example, save on dismissal, no cascades)
  https://developer.apple.com/design/human-interface-guidelines/popovers ; sheets
  https://developer.apple.com/design/human-interface-guidelines/sheets ; panels
  https://developer.apple.com/design/human-interface-guidelines/panels ; undo and redo
  https://developer.apple.com/design/human-interface-guidelines/undo-and-redo ; token fields
  https://developer.apple.com/design/human-interface-guidelines/token-fields ; drag and drop (spring loading with
  Calendar's example) https://developer.apple.com/design/human-interface-guidelines/drag-and-drop
- Inspectors in SwiftUI (a trailing column on macOS): https://developer.apple.com/videos/play/wwdc2023/10161/ ;
  Liquid Glass and inspectors (from a summary, not watched): https://developer.apple.com/videos/play/wwdc2025/310/
- Calendar User Guide: events, Quick Event, time zones, travel time
  https://support.apple.com/guide/calendar/icalwr13-events ; alerts https://support.apple.com/guide/calendar/iclc0d84c7fa/mac
- macOS 26's Calendar largely unchanged apart from its look (a reviewer):
  https://tech.yahoo.com/computing/articles/macos-26-tahoe-feature-youre-143015178.html

Others:
- Google Calendar: creating https://support.google.com/calendar/answer/72143 ; repeating events and the series
  question https://support.google.com/calendar/answer/37115 ; keys https://support.google.com/calendar/answer/37034 ;
  Find a time https://support.google.com/calendar/answer/6294878 ; suggested times
  https://support.google.com/calendar/answer/16690875
- Fantastical: the sentence's syntax https://flexibits.com/fantastical-ios/help/adding-events-and-tasks ; keys
  https://flexibits.com/fantastical/help/shortcuts ; a review (inspector, Proposals, Openings)
  https://www.macstories.net/reviews/the-new-fantastical-review/ . Its live highlighting of what was read is widely
  described but was not confirmed in its help.
- Notion Calendar: https://www.notion.com/help/guides/getting-started-with-notion-calendar ; "Describe this event"
  (a third party's summary): https://matthiasfrank.de/en/notion-updates/notion-calendar-describe-an-event-in-plain-language-and-calendar-fills-it-in/
- Outlook: the Scheduling Assistant
  https://support.microsoft.com/en-us/outlook/use-the-scheduling-assistant-and-room-finder-for-meetings-in-outlook ;
  Teams meetings https://support.microsoft.com/topic/883cc15c-580f-441a-92ea-0992c00a9b0f . Its natural-language entry
  and series question were not found in its help.
