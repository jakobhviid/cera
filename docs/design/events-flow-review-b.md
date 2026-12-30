# Review B: making and managing events, the whole flow (GNOME first, the Mac after)

An independent design review of everything a person does with an event in Cera's calendar: making one, reading it,
changing it, repeats, reminders, time zones, moving it, inviting people and what they receive, answering an
invitation from the calendar and from the mail, a changed or cancelled one, adding and joining a Proton Meet,
deleting, undoing and conflicts, by mouse and by keyboard, wide and narrow, light and dark. Written for the
maintainer's question of 2026-12-30: "we need to run a modern design agent over edit and add event (the entire flow
of adding, editing, inviting, accepting, declining, adding meetings, etc.)" and "i dont want design from 1999."

**How it was done.** The app was built from `develop` at e4e7ba87 and run on the GNOME 50 lab VM `ind-cera-gnome-2`
(1280 x 800, light and dark, and narrowed to 600 and 360), with both lab accounts signed in through their kept
sessions: A ("Jane Doe", blue) organised, B ("John Smith", orange) was invited, and the reverse, so both sides were
seen. Everything made was named "Cera test B: ..." and has been deleted, the invitees' copies and the invitation mails
too (section 10). Requests stayed at 8 to 13 a minute per account at rest and 20 to 33 while acting; nothing ran away.
DESIGN.md was read only for the hard rules and for how a feature is meant to work; the other reviews of this
question were read only after sections 1 to 8 were written (section 9).

**What the marks mean.** *Seen in Cera*: on the VM, with a screenshot named. *Seen in Proton web*: read in
`../proton-ref/WebClients/applications/calendar` (or its packages). *Cited*: a public page, listed in section 11.
*Known*: from general knowledge of the app, not checked this session; treat it as likely, not proven.

**Screenshots and wireframes** are in `Default/review/cera/` as `events-flow-b-*.png` (lab addresses and Meet links
masked with grey bars): `events-flow-b-01` to `27` are screenshots, `events-flow-b-w1` to `w5` wireframes.

## 1. Verdict

Cera's calendar is not "design from 1999" where a person *reads* an event: the event's card, the sentence on the new
event's card, Go To's "New Event ..." row and the Mail invitation card are modern and in places better than Proton's
own web calendar. It is 1999 where a person *changes* one, and above all where other people are involved:

1. **The app does not show what it is doing.** A moved meeting snaps back to its old place for 3 to 5 seconds and
   then jumps (`events-flow-b-08`); an answer closes the card with nothing to show for 4 seconds; toasts say "Saved"
   without saying who was told. A person who cannot see the result does it again.
2. **Every change to a meeting is a modal question**, in copy written from the protocol's side ("mails those it
   concerns: 1 still invited is sent the update, by mail", `events-flow-b-18`), and the one held change in the card is
   committed by Escape, the key that everywhere else means "leave this alone".
3. **The full form is a modal dialog of boxed rows and dropdowns** that hides the grid it is placing the event on
   (`events-flow-b-05`): the 2010s settings-page pattern the best calendar apps have left for a live inspector.
4. **The invitee is a second-class person.** They cannot set their own reminders or calendar (Proton's web calendar
   lets them), are not told what the invitation overlaps, see themselves by name, and find "Remove from Calendar" for a
   cancelled event only in a menu.
5. **Two defects make it feel broken rather than old**: the app grew to about 3 GB and hung ("Not Responding",
   `events-flow-b-24`), and the time zone picker finds no city ("new york" finds nothing; UTC shows as
   "Africa/Abidjan").

The remedy is not a new look; the look is fine. It is four principles applied across the flow: **show the result
before and after** (the new card shows the event it will make; a change shows at once, dashed while Proton is asked);
**say who is told, once, at the point of commitment** (the default button names it: "Add and Invite John", "Send
Update"); **edit beside the calendar, not over it** (an inspector, live with the grid); and **the invitee owns their
copy** (their reminders, their calendar, their conflicts). None of it needs a request to Proton the person's own use
would not make, and none touches the Flatpak.

## 2. The apps compared, and why these

- **Proton's web calendar**: the same service and the same rules (what an invitee may change, how a series with
  people changes); the floor Cera must not fall below. Seen in its code.
- **Google Calendar**: the reference most people know: quick create in the grid, "More options" for the rest,
  instant drag, specific answers ("Yes, Maybe, No"), propose a new time, Find a time. Cited and known.
- **Notion Calendar** (formerly Cron): the keyboard-first, modern design; a side panel beside the grid, a command
  menu, availability sharing. Cited and known.
- **Fantastical**: the reference for typing an event as a sentence and seeing it parsed live. Cited and known.
- **Apple Calendar** (macOS): the Mac counterpart's own platform; its event popover shows a "Send" button when a
  change to a meeting is held. Known.
- **Outlook (new)**: the reference for meetings at work: tentative, propose a new time, "Do not send a response".
  Known; one claim found only in a low-quality source is marked unverified.

## 3. The flow, step by step

Each step: what it is now, what is wrong, how others do it, and the recommendation (R1 to R12, listed in section 6
with their Mac counterpart, requests and Flatpak impact).

### 3.1 Making an event

**Now** (seen in Cera, `events-flow-b-01`, `02`). Clicking an empty slot or "+" opens the new event's card: a
sentence field, chips for what was read from it ("Invites John Smith ×", "Thu 31 Dec, 14:00 to 15:00 ×", "Every Week
on Thursday ×", "Reminder 10 minutes before ×"), then lines for When (with an overlap line), calendar, place and
notes, and a footer of text: "Return: asks to send John Smith the invitation, then adds it / Escape: nothing is
added", with a "Details..." button. Enter then asks "Send Invitation to John Smith?" (`events-flow-b-03`) and only
then adds the event. Typing in English or Danish works well: "design sync with John tomorrow 14:00 every week remind
me 10 min before" was read whole. Go To's "New Event “…”" row does the same and previews the clean title (seen).

**What is wrong.**
- The card never shows the **title it will save**. The sentence is the only text; a person has to trust that
  "with John tomorrow 14:00 every week ..." is stripped. Go To shows it; the card does not.
- What was read appears **twice**: as chips and again in the When line ("every week on Thursday"), while people,
  repeat and reminder have **no line of their own**, only a chip. The chips are a parser's output, not the event.
- The footer **explains keys in prose** where a default button would show the action. It also tells the person that
  Enter will lead to a second question.
- Enter with an invitee is **two steps**: the card, then a modal "Send Invitation?". The person already typed "with
  John"; the question repeats what the card could have said on its button.
- Clicking outside the card (for example on a notification's close button) **discards the typed event**; Reopen in
  the toast helps, but a typed sentence should not be lost to a stray click.
- Tab into the title **selects the whole sentence**, so the next key replaces it.
- At 600 and 360 the card is a **popover outside the window** (`events-flow-b-27`, `11`), not the bottom sheet the
  event's card uses at 360 (`events-flow-b-12`).
- The placeholder tile's words **draw over** the events it overlaps (`events-flow-b-15`).

**Others.** Fantastical shows the event being built under the sentence as it is typed, one line per field, and adds
it with Return (cited: App Store listing; the live preview is known). Google's quick create shows title, time and
"Add guests" in one small card and saves with Enter; guests get mail after one "Send" question (known). Notion
Calendar makes the event in the grid at once and edits it in the side panel (cited: help; the panel is known). The
common thread: **the person sees the event, not the parser**, and the button says what happens.

**Recommendation** (W1, `events-flow-b-w1`).
- **R2. The card shows the result.** Under the sentence, a title line in the card's title style: "Cera test B: design
  sync with John", read live. Below it the event's own lines, always the same set in the same order: When (with the
  overlap line), Repeat, People, Reminder, Calendar, Proton Meet, Place, Notes. A line filled from the words carries a
  small "from your words ×" that removes that reading (the words stay in the sentence; the reading is ignored). The
  chips go.
- **R3. A default button that names what Enter does**: "Add" with no one invited, "Add and Invite John" with one,
  "Add and Invite 3 People" with more, and "More..." for the inspector. The footer text goes. The invitation question
  goes too: the button already says who is told, which passes the Go To test (the screen says what Enter does).
- Clicking outside keeps the typed card as a draft on the grid (dashed) until Escape, rather than discarding it.
- Tab into a field puts the caret at the end, not a selection.
- At narrow widths the new card is the same bottom sheet as the event's card (R10).

### 3.2 The full form (Details...)

**Now** (seen in Cera, `events-flow-b-05`, `06`). An `AdwDialog` over the grid: Title and Place in a box, a wide
"Add Proton Meet Link" button above the times, All Day, Starts, Ends with dropdown dates, "Set Time Zone...", Repeat
and Calendar dropdowns, then Notifications with a dropdown pair per reminder and "Use the Calendar's", and only after
them **Attendees**, whose header crams "Organised by Jane ..." and truncates it. Cancel and Save in the header.

**What is wrong.**
- It **covers the grid**. A person choosing a time cannot see what else is that day; the event's tile does not move
  while the times are edited.
- **People come after notifications**, though who is coming is, after when, the first thing about a meeting.
- **The Meet button sits above the times**, the widest control on the page for an optional thing.
- Every value is a **dropdown in a boxed row**: a settings page, not an event.
- Modal Cancel and Save: a change in the form and the same change in the card behave differently (the card edits in
  place).

**Others.** Notion Calendar edits in a side panel beside the live grid (known). Apple Calendar's detail popover edits
in place beside the event, and the event moves in the grid as its time changes (known). Google opens a full page for
"More options", the old pattern, but keeps guests and their availability on the same page (known, and "Find a time",
cited). Proton web uses a modal form (seen: `EventForm.tsx`), so Proton is no model here.

**Recommendation** (W2, `events-flow-b-w2`).
- **R1. An inspector beside the grid replaces the dialog.** In a wide window the event's details open as a pane at
  the window's trailing edge, the grid still live beside it: dragging the tile changes the times in the pane and the
  reverse. Order: title; When (date, times, duration, the zone as a quiet line under it); Repeat; **People** (with each
  one's answer, and "Add people..."); Proton Meet with Join; Place; Calendar; Reminders; Notes. Each line edits in
  place, as the card does now. Below 1000 sp, where the window already folds its sidebar, it slides over the grid's
  trailing part; under 600 sp, where the event's card already becomes a bottom sheet (`popover.rs:40`), it is that sheet
  (R10).
- A change to a meeting is held in the pane with a **pending bar** at its foot: "Moved to 10:00 (was 09:30). John
  Smith is told when you send", and a default button "Send Update". Escape or "Discard" puts it back (R4).
- The card stays the quick look; "Edit..." and "More..." open the inspector instead of the dialog.

### 3.3 Reading an event

**Now** (seen in Cera, `events-flow-b-04`, `07`, `17`). The event's card reads first: title, When, Meet, place,
calendar, people with "1 not answered", reminders, notes; each line opens in place; Edit... and a menu. This is good
and stays. The invitee's card (`events-flow-b-07`) shows Accept, Maybe, Decline, When, calendar, the people and "Only
the organiser can change this event".

**What is wrong.**
- The invitee's card has **no Reminders line** (seen in code: `popover.rs:487` shows it only when the person may
  change the event), though Proton web lets an invitee set their own reminders and move their copy to another
  calendar (seen: `EventForm.tsx`, Notifications and Calendar stay editable when `canEditSharedEventData` is false).
- It shows **no overlap**: the new-event card has the overlap line, the invitee's card, where it matters most, does
  not.
- The invitee is shown **by name** ("John Smith") where "you" would say which row is theirs.
- "Accept, Maybe, Decline" sit **above** what is being answered.
- The overlap line counts the person's **own copy in their other account** as "1 more" (seen: two accounts in one
  window; the invitee's copy in B overlaps the organiser's event in A).

**Others.** Google puts "Going? Yes / No / Maybe" at the foot after the details, the person's own row says "you", and
the invitee sets their own notifications (known). Proton web asks "Attending?" with the answers at the foot (seen:
`RsvpSection.tsx`).

**Recommendation** (W3, `events-flow-b-w3`).
- **R6. The invitee's card.** "Jane Doe invited you" under the title; the answer control ("Going, Maybe, Not Going")
  with the current answer shown on it; the When line with its overlap line; Join always (R7); the people, with
  "(organiser)" and "you"; **Calendar and Reminders editable**, marked "yours to move", "yours to set"; the agenda read
  only. The overlap line ignores the same event's copy in another of the person's accounts.

### 3.4 Changing and moving

**Now** (seen in Cera, `events-flow-b-08`, `17`, `18`). Dragging a tile with no one invited moves it at once with
Undo. Dragging a meeting asks "Send Update?"; after "Change All and Send" or a save with invitees, **the tile snaps
back to the old place for 3 to 5 seconds, then jumps** to the new one. Changing the time in the card holds the change
(the card says 11:00, the grid still 10:00, `events-flow-b-17`) with **nothing on screen saying it is held**, and it
is **committed by Escape**, which raises "Send Update to 1 Invitee?" (`events-flow-b-18`). Toasts read "Saved
“...”" or "Moved ..., Friday 1 January, 11:00".

**What is wrong.** The snap-back is the single most damaging thing in the flow: the person sees their action undone,
drags again, and makes a second change. A held change no one can see, committed by the key that means "cancel", is a
trap. The question's copy speaks of "those it concerns" and "1 still invited" instead of John.

**Others.** Every modern calendar moves the tile at once and reconciles quietly (known: Google, Notion, Apple); Apple
shows a held change to a meeting as a "Send" button on the popover rather than a question (known); Google asks once
"Send update emails to guests?" with "Send" and "Don't send" (known). Proton web's messages are specific:
"Participants notified and all events updated" (seen: `i18n.tsx`).

**Recommendation** (W4, `events-flow-b-w4`).
- **R5. Optimistic changes with a pending look.** The tile goes to its new place at once, dashed and with "sending..."
  while Proton is asked; solid when Proton has it; back with a toast saying why only if Proton refuses. The old place
  shows nothing. The same for an answer.
- **R4. One commitment, said once.** A held change is visible (the pending bar of R1, or in the card a line "Not sent
  yet: 11:00 (was 10:00)" with "Send Update" as the default button). Escape discards it. Whether the question
  disappears for a timed Undo is Question 2.
- **R9. Copy in the person's terms**: "Send John Smith the new time?", "Move every Thursday from 14:00 to 15:00? John
  Smith is told." Not "those it concerns".
- **R11. Toasts that say what happened to whom**: "Moved “Design sync” to Fri 11:00. John Smith told. Undo", "Going to
  “Design sync”. Jane Doe told", "Removed John Smith's copy. Nothing sent".

### 3.5 Repeating events

**Now** (seen in Cera). Repeats are typed ("every week") or chosen from a dropdown in the form ("Every Week on
Thursday"). Changing one occurrence of a series with people raises honest alerts about how Proton changes a series
(the whole series changes, as in Proton web, seen in `i18n.tsx`: "Participation status updated for all events").
Deleting a series with people asks "Delete All and Notify".

**What is wrong.** Little in the rules; the honesty is right, since Proton has no per-occurrence change for a series
with people. The repeat is said twice on the new card (chip and When line) and has no line of its own; the form's
dropdown offers presets only (seen), with custom rules reachable only by typing.

**Recommendation.** A Repeat line of its own (R2, R1) that opens a short list ("Every day", "Every weekday", "Every
week on Thursday", "Every month on the 31st", "Custom...") and states the end ("until 31 March", "10 times"). Keep the
alerts and their honesty; shorten their copy (R9).

### 3.6 Reminders

**Now** (seen in Cera). A reminders line on the card ("15 minutes before, 15 minutes before by email. From the
calendar"); in the form, a dropdown pair per reminder with fixed choices; the invitee has none (3.3).

**What is wrong.** Fixed choices only (no "2 hours", no "the day before at 09:00" for an all-day event beyond the
presets); the invitee cannot set their own.

**Others.** Google and Apple offer presets plus "Custom" (known); Proton web lets the invitee set them (seen).

**Recommendation.** Presets plus "Custom..." (a number and a unit, in place); the invitee's Reminders line (R6). The
reminder typed in the sentence ("remind me 10 min before") stays.

### 3.7 Time zones

**Now** (seen in Cera, `events-flow-b-13`, `14`). "Set Time Zone..." opens an `adw::ComboRow` with search
(`form.rs:638`) that matches only the **start of the IANA name**: "new york", "york" and "copenh" find nothing;
"europe/cop" works. When the computer's zone is not one Cera offers (the VM is in UTC), the row shows the first entry,
**"Africa/Abidjan"**, as if chosen.

**Others.** Google's picker lists "(GMT-05:00) Eastern Time - New York" and finds it by any word (known); Apple's
finds a city by name (known). Both show the offset.

**Recommendation** (W5, `events-flow-b-w5`). **R8.** A picker on Cera's own list engine: words matched anywhere in
city, country, zone name and abbreviation, ignoring "_" and accents; each row with the offset and the time there now;
the empty field lists this computer's zone, then those used lately, then all by offset. A zone Proton does not keep
shows as itself (UTC), never as the first row. Later, the sentence takes a zone ("call with Ann 15:00 New York").

### 3.8 Inviting people, and what they receive

**Now** (seen in Cera and in B's mail). People are added by typing "with John" in the sentence, or in the form's
Attendees section; the invitation question names them (`events-flow-b-03`). The invitee receives Proton's mail with
the invite (Proton's generic subjects, "Invitation: ..."), which Cera shows with the Mail invitation card (3.10). The
system notification says "N New Messages" or "Update for an event starting on ..." rather than the event's name.

**What is wrong.**
- No sight of **whether the person is free**. Proton has busy times (seen: `getBusySlots`, the
  `/calendar/v1/{email}/busy-schedule` request), but only on paid plans (`useBusySlotsAvailable`, `hasBusySlots`), and
  not in Month view or narrow windows.
- People live last in the form and only as a chip on the card.
- The organiser's header in the form's Attendees is cramped and truncated.

**Others.** Google's "Find a time" shows guests' busy times beside the event (cited). Outlook's Scheduling Assistant
does the same (known). Notion Calendar shares open slots (cited: "S" opens availability sharing; a single-letter key
Cera may not copy).

**Recommendation.** People second in the inspector (R1) and as their own line on the new card (R2). Busy times in the
inspector's People line and on the grid when the account's plan has them (Question 5): one request per kind of busy
slot per person for the week shown (`busySlotsListener.helpers.ts` asks once per `BUSY_TIME_SLOT_TYPE`), as Proton web
makes at the same moment. **R12**: notifications name the event ("Jane Doe invited you to “Design sync”, Thu 14:00").

### 3.9 Answering an invitation, from the calendar

**Now** (seen in Cera, `events-flow-b-07`, `19`). The card's Accept, Maybe, Decline; the Invitations popover in the
sidebar, which lists what is waiting (good); Go To's "Decline ..." rows (good). On Accept the card **closes with no
pending state and no toast for about 4 seconds**; the tile stays hatched until Proton answers. **Maybe looks the
same as Yes** in the grid (Proton web does the same, seen: only `isUnanswered` and `isCancelled` style a tile).

**What is wrong.** The person cannot tell their answer was taken. There is no note with an answer (Proton web has
"Reply with a note", seen: `RsvpSection.tsx`; the SDK does not, so this waits for Proton), no "propose a new time"
(Proton has none), and the Invitations popover shows no overlap.

**Others.** Google shows the answer at once, offers a note and a new time (cited: help 37135). Outlook offers
"Do not send a response" (known).

**Recommendation.** R5 for answers (the card stays, the chosen answer shows pressed and "sending...", then the toast
"Going to “Design sync”. Jane Doe told"); R6's overlap line in the Invitations popover's rows too; a Maybe tile
lighter than a Yes tile (a design choice beyond Proton web, small). The note waits for Proton's SDK.

### 3.10 Answering from the mail

**Now** (seen in Cera, `events-flow-b-09`, `10`, `23`). The Mail invitation card is the best part of the flow: a day
strip of that day's calendar, "Nothing else in your calendar then", the answer buttons with a pending state, and "A
later message changed this event" with the buttons taken away on a stale mail. But after answering, **the reply
message joins the thread above the card, takes the focus, and pushes the card down 106 px** (`events-flow-b-10`). A
Meet update's card shows **no Meet line**, while the body shows Proton's marker block with the link and password in
plain text (`events-flow-b-23`). In the Mail list invitation rows read only as Proton's generic subjects.

**Recommendation.** The reply joins the thread below or collapsed, never taking focus or moving the card; the card
gains a Proton Meet line with Join (R7) and the marker block is folded into it; list rows for calendar mail show the
event's title and time (R12, low priority).

### 3.11 A changed or cancelled invitation

**Now** (seen in Cera, `events-flow-b-20`, `25`, `21`). A cancelled event shows struck through, with "Remove from
Calendar" **only in the menu** (`events-flow-b-20`); the narrow **agenda says "Invitation, not answered"** for an
invitation the organiser cancelled (`events-flow-b-25`). A changed invitation's mail is marked stale correctly.

**Recommendation.** A cancelled event's card says "Cancelled by Jane Doe" with "Remove from Calendar" as its button,
in the card (R6, W3); the agenda says "Cancelled" (R10). A cancellation with a message waits for Proton (none in the
SDK; Google allows one, known).

### 3.12 Online meetings (Proton Meet)

**Now** (seen in Cera, `events-flow-b-22`, `05`). "Add Proton Meet Link" on the card and as a wide button in the form.
On the event the line shows "Join Proton Meet" with "starts in 5 min" (good), but **only from 10 minutes before**;
before that there is no way to join or copy the link in the card. Removing the link sends an update (one mail, seen).

**Others.** Proton web shows a solid Join button always, with Copy beside it, and recognises Zoom, Google Meet, Slack
and Teams links (seen: `VideoConferencingWidget.tsx`). Google shows "Join with Google Meet" always (known).

**Recommendation.** **R7.** The Meet line shows Join always (the button stronger from 10 minutes before, as now) and
a visible Copy; a link to Zoom, Meet or Teams in the place or notes gets the same line; the Mail card shows it
(3.10). The form's wide Meet button becomes an ordinary line after People (R1).

### 3.13 Deleting and undoing

**Now** (seen in Cera). A one-off event without people: Delete, with Undo and Ctrl+Z (good). With people: "Delete and
Notify" or for a series "Delete All and Notify"; an invitee's copy: "Remove from Calendar". The event context menu
shows **no keys** (`events-flow-b-26`).

**Recommendation.** Keep. The menu shows the keys it has (Delete, Ctrl+Z), as GNOME menus do. Undo after a change to
a meeting is Question 2.

### 3.14 Conflicts

**Now** (seen in Cera). The overlap line on the new card ("Overlaps “flow review” 13:00 to 14:30 and 1 more"); the
Mail card's "Nothing else in your calendar then". None on the invitee's card or the Invitations popover; the count
includes the person's own copy in another account (3.3).

**Recommendation.** The same overlap line everywhere an event is being decided: the new card, the inspector, the
invitee's card, the Invitations rows (R6). No requests: it reads the store.

### 3.15 Narrow windows (600, 360)

**Now** (seen in Cera, `events-flow-b-11`, `12`, `27`, `21`). The event's card becomes a bottom sheet at 360 (good),
but the sheet is **cut at the foot** ("Add Notes" half hidden). The new event's card stays a popover outside the
window. "+" used a **stale chosen time from another week** ("Monday 4 January, not in this week",
`events-flow-b-21`).

**Recommendation.** **R10.** The new card, the event's card and the inspector are one bottom sheet under 600 sp
(sized to its content, scrolling inside); "+" uses the visible day and the next whole hour unless a time is chosen in
view; the agenda's cancelled label.

### 3.16 Light and dark, and the keyboard

**Now** (seen in Cera, `events-flow-b-16`, `17`). Dark mode is coherent, but the calendar's dot and the tiles have
low contrast (the blue tile at about the background's lightness). The keyboard path is good where Go To is used
(new event, decline, go to a date); in the card, arrows and Enter open lines. The chosen-time rectangle stays drawn
over events after actions.

**Recommendation.** Tile and dot colours mixed for contrast in dark (as the light theme already does); the chosen-time
rectangle clears after an action.

## 4. What is good and must stay

- The event's card that **reads first and edits each line in place**, with Undo for a one-off (notes, delete,
  Ctrl+Z).
- The new card's **sentence**, in English and Danish, and its **overlap line**.
- Go To's **"New Event “…”"** row with its clean-title preview, and answering ("Decline ...") from Go To.
- The **Invitations** popover.
- The **Mail invitation card**: the day strip, "Nothing else in your calendar then", "A later message changed this
  event" with its buttons taken away, the pending state on its buttons.
- **Honest alerts** about how Proton changes a series, and the wording "No one is told".
- **Join Proton Meet** with "starts in 5 min".
- The **bottom sheet** for the event's card at 360.
- **Modest requests**: 8 to 13 a minute per account at rest.

## 5. Defects found

Separate from the design; each seen on the VM unless marked. Severity: S1 blocks use, S2 misleads, S3 rough.

| # | Defect | Sev | Seen |
|---|---|---|---|
| D1 | Memory grew to about 3 GB (private anonymous memory), the 4 GiB VM ran out, the process sat in state D and GNOME said "Cera Mail (Dev) Is Not Responding"; the log had "mail_stash Operation took a long time". After a restart, 516 MB idle, 611 MB after 5 minutes of calendar use. Cause unknown. | S1 | `events-flow-b-24` |
| D2 | After "Change All and Send" or a save with invitees, the tile snaps back to its old place for 3 to 5 s, then jumps. | S1 | `events-flow-b-08` |
| D3 | Escape on the event's card commits a held change (raises "Send Update?"); nothing on screen says a change is held (card 11:00, grid 10:00). | S2 | `events-flow-b-17`, `18` |
| D4 | Accept in the card closes it with no pending state and no toast for about 4 s; the tile stays hatched. | S2 | |
| D5 | The zone search matches only the start of the IANA name ("new york", "york", "copenh" find nothing) (`form.rs:638`). | S2 | `events-flow-b-14` |
| D6 | The zone row shows "Africa/Abidjan" when the computer's zone (UTC) is not offered. | S2 | `events-flow-b-13` |
| D7 | "+" in a narrow window used a stale chosen time from another week. | S2 | `events-flow-b-21` |
| D8 | The agenda says "Invitation, not answered" for a cancelled invitation. | S2 | `events-flow-b-25` |
| D9 | The overlap line counts the person's own copy of the event in their other account as "1 more". | S2 | |
| D10 | In Mail, the reply after answering joins the thread above the card, takes the focus and moves the card 106 px down. | S2 | `events-flow-b-10` |
| D11 | A Meet update's Mail card shows no Meet line; the body shows Proton's marker block with link and password. | S3 | `events-flow-b-23` |
| D12 | At 600 and 360 the new-event card is a popover outside the window, not the bottom sheet DESIGN.md describes. | S3 | `events-flow-b-11`, `27` |
| D13 | At 360 the event's bottom sheet is cut at the foot ("Add Notes"). | S3 | `events-flow-b-12` |
| D14 | The form's Attendees header crams "Organised by ..." and truncates it. | S3 | `events-flow-b-06` |
| D15 | The placeholder tile's words draw over the events it overlaps. | S3 | `events-flow-b-15` |
| D16 | The chosen-time rectangle stays drawn over events after actions. | S3 | |
| D17 | The event context menu shows no keys. | S3 | `events-flow-b-26` |
| D18 | Dark mode: the calendar's dot and the tiles have low contrast. | S3 | `events-flow-b-16` |
| D19 | The invitee's card has no Reminders line (`popover.rs:487`), though Proton lets an invitee set them. | S3 | `events-flow-b-07` |

## 6. Recommendations, with their Mac counterpart, requests and Flatpak impact

Every recommendation keeps the hard rules: from what is on the screen a person can tell what Enter does (a default
button that names its action); no checkbox, Apply button, modifier on Enter, hidden key, single-letter key or F-key
for a common action.

| R | What | Mac counterpart | Requests | Flatpak |
|---|---|---|---|---|
| R1 | Inspector beside the grid replaces the form dialog; People second; pending bar | SwiftUI `.inspector` (macOS 14) at the trailing edge, as Calendar's detail popover grown into a pane | None new: the same save as now | None |
| R2 | New card shows the title and the event's own lines; chips go | The same card in the Mac's popover | None: parsing is local | None |
| R3 | Default button names what Enter does ("Add and Invite John"); the invitation question and the footer text go | `.keyboardShortcut(.defaultAction)` on the named button | None | None |
| R4 | A held change is shown; Escape discards; one commitment (with Q2) | The same in the Mac's card and inspector | None; with Q2's grace period, fewer (an undone change sends nothing) | None |
| R5 | Optimistic tile and answer, dashed while Proton is asked | The same in the Mac's grid | None: the same write, shown earlier | None |
| R6 | Invitee's card: "you", their reminders and calendar, overlap, inline Remove | Same card | One write per change the person makes, as Proton web | None |
| R7 | Join always with Copy; other services' links; Meet line in the Mail card | Same | None | None (opens the browser through the portal, as now) |
| R8 | Zone picker on Cera's list engine: any word, offset, time there, recent zones | The Mac's picker on the same `cera_core` engine | None: local zone data | None |
| R9 | Alert copy in the person's terms | Same strings | None | None |
| R10 | One bottom sheet under 600 sp; "+" uses the visible day; agenda's cancelled label | The Mac has no 360 window; a sheet in a narrow window | None | None |
| R11 | Toasts that name the event and who was told, with Undo | The Mac's banner in the window | None | None |
| R12 | Notifications and Mail rows name the event | `UNUserNotification` with the event's title | None: from the stored invite | None (portal notifications already) |

## 7. Questions for the maintainer

One at a time, each with a recommendation. Each is reversible, so a wrong answer costs a package, not the design.

**Question 1. Should the full form become an inspector beside the grid (R1), replacing the dialog?**
Recommendation: yes. It is the largest single change in how editing feels, it lets the grid stay live while the time
is chosen, and it puts people second. The dialog would remain only on the narrowest windows as the bottom sheet.

**Question 2. After a change to a meeting, should Cera send after a short grace period with Undo, instead of asking
"Send Update?" first?**
Recommendation: yes, about 10 seconds, the way Proton Mail's own Undo Send works (known), with the toast "Moved
“Design sync” to Fri 11:00. John Smith is told in 10 s. Undo". The change shows at once (R5); nothing goes to Proton
until the grace ends, so an undone change makes no request; quitting sends what is pending first. If no: keep the
question but make it the pending bar's "Send Update" button (R4) rather than a modal.

**Question 3. Should the new card's footer text be replaced by a default button that names what Enter does ("Add
and Invite John"), and the separate "Send Invitation?" question dropped (R3)?**
Recommendation: yes. The button passes the Go To test better than the footer does: the action is on the screen, not
described.

**Question 4. Should Join show on every event with a meeting link, as in Proton's web calendar, not only from 10
minutes before (R7)?**
Recommendation: yes, with the button made stronger from 10 minutes before, as now.

**Question 5. Busy times for invitees need a paid plan. Should they go on the live-check list for when a paid lab
account exists?**
Recommendation: yes; build them behind the plan's flag, with a budget test on the fake Proton (one request per kind of
busy slot per person for the week shown, as Proton web), and check them live then.

## 8. Package plan

In order. Each package ships its doc changes (DESIGN.md, docs/parity.md, docs/shortcuts.md where keys change) and
its request-budget test where it reads from Proton.

| # | Package | Scope | Model | Depends on |
|---|---|---|---|---|
| F0 | The memory hang | Reproduce D1 on the VM with the same accounts; measure where the 3 GB goes (`mail_stash`, caches, images); fix and add a ceiling test where one can be shown | Opus | none; first or beside F1 |
| F1 | Feedback and truth | D2 (optimistic tile, R5), D3 (Escape discards, held change visible), D4 (answer pending), D7, D8, D9, D16, R11 toasts | Opus for the core's ordering of the save and the store's update; Sonnet for the rest | none |
| F2 | Zones | D5, D6, R8 on Cera's list engine, with the Mac's picker on the same core | Sonnet | none |
| F3 | The new card | R2, R3 (with Q3), the draft kept on a stray click, the caret on Tab, D15 | Opus | F1 |
| F4 | The invitee's side | R6 (their reminders and calendar: an SDK check first that the invitee's own copy can be written as Proton web does), D19, overlap in the Invitations popover, the Maybe tile | Sonnet | F1 |
| F5 | Meetings | R7 (with Q4), D11, Mail's Meet line, other services' links | Sonnet | none |
| F6 | The inspector | R1 (with Q1), D14, the pending bar, R10's one sheet under 600 sp with D12, D13 | Opus | F1, F3 |
| F7 | Asking less | R4 with Q2's answer (grace period and Undo, or the pending bar's button), R9 copy | Opus | F1, F6 |
| F8 | Calendar in Mail | D10, R12 (notifications and list rows naming the event), D17, D18 | Sonnet | none; low priority |

## 9. Where this review agrees and differs with the others

Written after sections 1 to 8, from `docs/design/events-overhaul.md`, `events-overhaul-review.md` and
`calendar-review.md`. The overhaul's direction was approved on 2026-12-29, and three of its review's questions were
decided on 2026-12-30 (the scope at the inspector's top, "on Meet" in the sentence, one change per visit); the read-first
card and the new card with chips and an overlap line, judged above, are what those packages built so far.

**Where this agrees** (reached separately, so it counts as a second opinion, not an echo):
- **The inspector beside the grid** (the overhaul's Decision 2, my R1 and Question 1). The overhaul review's width
  rule (the sidebar folds from 1000 to 1360 sp while the inspector is open; an overlay under 1000; a bottom sheet
  under 500) is worked out more carefully than my line in 3.2 and should be the one built.
- **The new card must show the title it will save** (calendar-review, finding 11, folded into E5b; my R2), and the
  ghost must not mix its words with the events under it (the same finding; my D15).
- **Busy times behind the plan's flag, with a budget test, on the live-check list** (Decision 5; my Question 5). My
  request count in 3.8 follows the overhaul's reading of `busySlotsListener.helpers.ts`.
- **Zones: recent ones first, in a searchable list** (the overhaul, part 4; my R8). Neither earlier note saw that
  today's search finds no city (my D5) or that UTC shows as Abidjan (D6); those are defects to fix first, whichever
  design is built.
- **One change per visit** (decided 2026-12-30) is the same idea as my R5 and Question 2 for changes that send no
  mail: the change shows at once and goes to Proton once.
- **The hang.** Calendar-review's C0 ("Day pressed from Agenda hangs the window", 2.4 GB, narrow widths) is very
  likely my D1: mine came after the 600 and 360 tests, at 3 GB, with "Not Responding". F0 and C0 are one package.
- **A cancelled invitation should not say "not answered"** (the overhaul review's defect list; my D8 in the agenda).

**Where this differs, and why:**
- **Chips and the foot's words on the new card.** The overhaul review added both (Decision 3, changes 1 and 4), and
  calendar-review praises them. I would replace them (R2, R3): the chips show the parser's output beside the event's
  own lines, so the repeat is said twice and people, repeat and reminder have no line; the foot meets the Go To test in
  prose the person has to read, where a default button that names its action ("Add and Invite John") meets it in
  the control itself, in each platform's own idiom (GNOME's suggested action, the Mac's default button). The need
  the chips served, taking back a reading, is kept as "from your words ×" on each line.
- **"Send Invitation to 1 Invitee?" after Return.** Both earlier notes keep this question. When the button already
  names who is invited, the question asks for the same consent twice (Question 3).
- **Mail always behind a named button.** The overhaul and its review keep every update mail behind a button, since
  mail cannot be taken back. I put a grace period with Undo to the maintainer instead (Question 2), as Proton Mail's
  own Undo Send does: during the grace nothing has gone, so it can be taken back, and the person is asked nothing. If
  the maintainer says no, their bar is the right fallback, and my R4 is then the same as their E4b, with one addition:
  Escape discards a held change rather than committing it (D3).
- **Where the Meet line sits.** Both put Join right under the time; my W2 put it after People. Theirs is better for
  the person joining; I would take it, and keep People second after it.
- **Copy beside Join.** The overhaul review puts Copy Link in the line's menu, "never beside Join". Proton's web
  calendar shows Copy beside Join (seen: `VideoConferencingWidget.tsx`), and pasting a meeting link into a chat is
  common enough to deserve a visible control; a flat icon button beside the one prominent Join keeps Join the only
  strong button. A small point either way.
- **What none of the earlier notes covers**, and this review adds: the invitee's side (their own reminders and
  calendar, which Proton allows; the overlap on their card and in the Invitations popover; "you"), the change shown at
  once instead of the snap-back (D2), toasts that say who was told, answering from Mail (D10, D11) and calendar
  notifications that name the event. These are not disagreements; the earlier notes were about the organiser's
  surfaces and the grid.

**What this does to section 7.** Question 1 was answered before it was asked: the inspector's direction was approved
on 2026-12-29. Question 5 is the overhaul's Decision 5. Both stay above as written, as agreement; the questions still
open for the maintainer are 2, 3 and 4.

**How the package plans fit.** F0 is C0. F1 is new and should go first after it, since the snap-back and the silent
answer make every later surface feel broken. F2 (zones) can join E4a's zone sub-page or run before it. F3 is E5b plus
R2 and R3 if Question 3 is yes. F6 is E4a, F7 is E4b with Question 2's answer. F4, F5 and F8 are new.

## 10. Clean-up done on the lab accounts

Everything made for this review was named "Cera test B: ..." and has been deleted. In the app: the Meet link removed
from the design-sync series (one update mail), the series deleted with "Delete All and Notify", B's cancelled copies
removed with "Remove from Calendar", the dentist event deleted. The invitation, update and reply mails on both
accounts (checked by title, and update mails by the SUMMARY in their `invite.ics`) were moved to Trash and deleted for
good with `cera-dev act`; A's Spam was left empty. Nothing made by the other reviewer was touched. The VM's lock was
released with the VM left running, the app stopped, and the colour scheme put back to light.

## 11. Sources

- Proton web calendar, `../proton-ref/WebClients`: `applications/calendar/src/app/components/eventModal/EventForm.tsx`,
  `components/events/RsvpSection.tsx`, `components/events/getEventInformation.ts`, `PartDayEventView.tsx`, the busy
  slots (`getBusySlots`, `useBusySlotsAvailable`), `packages/calendar-video-conferencing/videoConferencing/VideoConferencingWidget.tsx`,
  and the success messages in `i18n.tsx`.
- Google Calendar Help, "Respond to event invitations" (answer 37135): answers, notes, propose a new time.
- Google Calendar Help, "Find a time for an event" (answer 6294878).
- Notion Calendar Help: keyboard shortcuts; getting started (create by double-click, share availability).
- Daring Fireball, 2025-06-03, "Event Creation Still Largely Feels Like an Unsolved UI Problem".
- Fantastical, App Store and Microsoft Store listings: natural-language entry, Openings and Proposals.
