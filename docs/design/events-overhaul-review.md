# Making and managing events: a design review of the overhaul

**Status: a review for the maintainer (2026-12-29) of `docs/design/events-overhaul.md`, whose direction the maintainer
approved the same day. Nothing here is built, and neither the proposal nor DESIGN.md changes until the maintainer has
answered the questions at the end.** The reviewer had no part in the proposal. The brief was a critique the way a
senior product designer would give one (the level of Fantastical, Notion Calendar, Linear and Apple's Calendar), fluent
in GNOME's HIG and libadwaita 1.8 and Apple's HIG. Later the maintainer widened it: "much of my issues are with design,
not just what you found". So this review judges the look and feel of making and editing events as a whole, not only
the proposal's seven findings.

**What was looked at.** The proposal; DESIGN.md's "Making and changing events" and "What Go To is for, and its rules";
today's app on the GNOME lab VM (`ind-cera-gnome-1`, 1280x800, GNOME 50, lab account A, 2026-12-29 22:29 to 22:31).
There the reviewer made a placeholder by keyboard, typed a sentence into its title, opened Add Details…, tabbed
through the form, cancelled it and opened an invitation's popover. **Nothing was made at Proton**, and the per-minute
request count stayed at its idle level. Also about twenty calendar screenshots in the review folder, named below.
Wherever this review compares Cera with other apps, it uses the proposal's sources and the reviewer's own knowledge of
those apps; no new pages were read.

**The wireframes** are in `~/developer/Private/Default/review/cera/`, as SVG and PNG. They are plain wireframes, not
mockups:

| File | Screen |
|---|---|
| `review/cera/events-review-1-popover-read.png` | The event popover, read first |
| `review/cera/events-review-2-popover-editing.png` | The popover with one line (When) open for editing |
| `review/cera/events-review-3-inspector.png` | The inspector beside the grid, at 1280 wide |
| `review/cera/events-review-4-create-card.png` | The new-event card, its title read as a sentence |
| `review/cera/events-review-5-invitee-bar.png` | The inspector's bar for an event with invitees, and its alert |

## The verdict

**The proposal points the right way, but it is about structure, not the look, and the maintainer's complaint is about
the look.** It moves the right things to the right places: a popover you read first, one way to begin an event,
editing beside the grid rather than over it, choices named for the case, reminders said in words. But it says almost
nothing about how these surfaces look. The trouble in today's screenshots is mostly visual. Every value sits in the
same grey pill. Actions are styled as web links. Four button styles share one popover. Labels and values sit on two
edges with a hole between them. An event's text and time carry the same weight. Build the proposal on today's widgets
and the new popover and inspector will look as dated as the form they replace. **Its biggest gap is a visual language
for event surfaces**, and this review gives one ("The look", below) to build first (in E2), so that the popover, the
new-event card and the inspector are made of one part.

Of the big decisions: **the read-first popover is right** and stays, with sharper rules for what a line does when
pressed. **The inspector is right**, but its width rules do not work on the window the VM has: at 1280 with the
sidebar shown, a pinned 360-pixel inspector leaves the week about 88 pixels a day. **The saving model needs one
rule, not two.** Today's proposal gives instant saves for some events and held changes for others, and the person must
work out from the event which one applies. **One card to create is right**, but it needs a way to undo a reading the
person did not mean, and a rule for a typed date outside the week shown.

## What the proposal gets right

These stay as written:
- **Read first** (part 2). The person looks at an event far more often than they edit it. Today's popover hands the
  keyboard to a selected title, so any key typed to do something else replaces it (`events-today-3`). GNOME Calendar
  47 and later, Calendar.app, Google and Proton's web calendar all open a card that reads as text. Cera's own
  read-only popover already does (`event-popover-after-invitation`, `calendar-recurring-popover`), and it is the best
  surface in the window today.
- **One way to begin an event** (part 1). Today there are three ways in, and the parser, the best thing in the window,
  is reached only through "+". On the VM, typing "Cera review test with Jane Doe at Cafe Noir" into a placeholder made
  that the title, word for word, with no place and no one invited.
- **No dialog on a dialog** (part 3). Custom… over the form (`events-today-7`) is the one thing in the window that
  both HIGs forbid outright.
- **Repeat's choices name the case, and Custom's start day is shown as on and locked** (part 5). This is Proton's own
  wording, a small change with a large effect.
- **Reminders said in words, with Use the Calendar's** (part 6). A switch that hides what it switches is the worst
  control in the form today (`events-today-6`).
- **The end shows the length, and its menu offers lengths** (part 4). People think in "an hour", not in an end time.
- **Join under the time** (part 8). It is the second thing a person looks for.
- **Busy times last, behind entitlements, with a request budget** (Decision 5); **no colour per event yet**
  (Decision 6); **no Find a Time, no multi-select** (parts 7 and 9). Each is right for the reason given.
- **The calendar is never typed** (Decision 4). A `/work` syntax would be a hidden key.
- **Undo instead of asking, except for mail** (part 11). This is Cera's strongest habit, and the proposal keeps it.

## The look: what the screenshots show, and a visual language for events

This section answers the maintainer's "much of my issues are with design". Each finding names the screenshots that show
it (`review/cera/NAME.png`).

**V1. The popover is a form dressed as a card** (`events-today-1`, `-3`, `launch-popover-meet-made`,
`event-popover-after-organiser`, `maintainer-2026-12-29-new-event-popover`). The title, both times, the date, the
calendar, place and notes are all filled grey boxes of the same tone. The eye sees eight equal boxes, and the event
itself (what, when) does not lead. The selection highlight on the title is the loudest thing on screen. In the dark
shot, the empty notes box is the largest shape.
*Change:* reading is plain text, and editing is a field. The heading is the title in one large weight. Under it come
lines of text. A field (an entry, a drop-down) exists only while its line is being edited (screens 1 and 2).

**V2. Labels and values sit on two edges, with holes** (`events-today-1`, `-3`). "Starts" and "Ends" are indented
under the clock icon while their values are right-aligned. "Ends" has no date, so its time floats under the start's
with a gap where the date would be. All Day takes the top line of the group for something rarely used.
*Change:* the time reads as one sentence, "Wednesday 30 December, 10:00 to 11:00 · 1 hour · every Wednesday". Opened,
it shows its fields on one baseline (date, start, "to", end with its length menu). All Day and the zone show only
while the line is open (screen 2). This is how Calendar.app and Fantastical show time.

**V3. Actions look like web links, and four button styles share one popover** (`launch-popover-meet-made`,
`event-popover-after-organiser`, `events-today-3`). "Add Proton Meet Link", "Invite Attendees…", "Edit Attendees…",
"Email Attendees…", "Show Invitation in Mail", "Remove Meet Link" and "Remove from Calendar…" are accent-blue text.
Beside them sit a suggested pill (Join Meeting), a linked group (Accept, Maybe, Decline) and a grey Edit…. "Remove Meet
Link" sits beside "Join Meeting" as an equal. GNOME's own apps do not use link-styled buttons in popovers, and neither
does Calendar.app.
*Change:* one style per role. **One prominent button at most**: Join, while it is on offer, or the answer to an
invitation. Every "add" is a dim placeholder line in the value column with its icon ("Add place", "Add notes", "Add
video call", "Add people"), which becomes its editor when pressed, as an empty field does in Calendar.app and Google.
Secondary actions go to the menu: Email Attendees…, Show Invitation in Mail, Remove from Calendar…. A link's own acts
(Copy Link, Remove Meet Link) go into the video line's menu.

**V4. The Meet line shows the raw link, password included** (`launch-popover-meet-made`, `meet-form`). The link is cut
mid-token ("…W8AT3M0K0#pwd-…"). It is noise, and it puts a meeting's secret into every screenshot and screen share.
*Change:* show "Proton Meet" and, while it is on offer, Join. Copy Link goes in the menu. The link itself never
appears in the card.

**V5. A meeting's popover is nearly the window's height** (`launch-popover-meet-made`: about 550 of 800 pixels,
covering four days of seven). The pills are about 40 pixels tall where a line of text needs about 28.
*Change:* text lines bring a typical meeting's card to about 420 pixels. Long parts are summarised ("Jane Doe, John
Smith and 3 more · 2 going ›").

**V6. The full form is a settings page** (`events-today-5`, `-6`, `launch-popover-invite-form`, `meet-form`). It uses
boxed lists with labels at the left and values at the right, centred button rows ("Set Time Zone…", a full-width "Add
Proton Meet Link" that competes with Save), and sentences that read as developer notes under the groups ("Each is sent
the invitation, update or cancellation by mail when the event is saved"; "The notifications the calendar gives its
events"). Title and Place are `AdwEntryRow`s whose edit buttons add a second Tab stop each: **on the VM it took 20
presses of Tab to get from the title to Attendees**. Delete Event is squashed into a thin bar. This is the layout of
GNOME Calendar's editor. The maintainer's sense that it is dated is fair: it is the shape of GNOME Settings, made for
values, while an event is content.
*Change:* the inspector uses the popover's lines (screen 3). Groups are separated by space and a hairline, not boxed
lists. The only real list is the invitees, one row each. Explanations go: the bar says what mail goes out, when it
matters (screen 5).

**V7. The alerts' order and words** (`calendar-edit-delete-repeating`, `calendar-invite-send-question`). "Delete a
Repeating Event?" puts All Events, red, first, and Only This Event third. Calendar.app and Google put the narrow choice
first. The invitation alert reads: "“New Event” changes for those invited: 1 newly invited is sent the invitation, by
mail." That is stilted, and in the shot (2026-12-27) it names the event "New Event" while the grid shows its title. In
both shots the focus ring is on Cancel, so a Return after Return may cancel rather than send (to be checked: the
default response may still be Send).
*Change:* order the choices Only This Event, All Future Events, All Events (destructive), Cancel, with Only This Event
the default. The invitation alert says "Send Invitation to Jane Doe?" over "“Design review”, Wednesday 30 December at
10:00. Jane Doe gets it by mail.", with Send the default and focused. See screen 5 for the update alert's words.

**V8. The event on the grid** (`vivid-week-soft-light`, `calendar-week`, `calendar-zoom-short-event`). An event's
title and its time are near the same weight and size, so a busy week reads as a wall of small text. The day header's
"Wed 30" gives the date number no more weight than the weekday, while every current calendar makes the number the
thing to scan. The selected event differs from the others by a slightly darker fill only.
*Change:* the title semibold and the time dim (`dim-label`). An event of 30 minutes or less on one line ("Standup ·
09:30"). The day's number larger than its name. The selected event outlined in the accent colour, as the wireframes
draw it.

**V9. Feedback and motion.** Today nothing moves. A drag shows its ghost, but a time typed in the popover does not move
the event until it is saved. The toast says "Made “…”" (`events-today-2`), a word no other GNOME app uses.
*Change:* the ghost follows a time once it is settled, animated over 150 ms (screen 2). A line opening into its fields
uses a revealer of the same length. Both honour GNOME's reduced-motion setting (`gtk-enable-animations`). A new event's
dashed ghost turning solid is the confirmation. The toast says "Added “Design review”, Wednesday 30 December, 10:00"
with Undo.

**V10. Dates are written four ways** across one flow: "Wed 30 Dec 2026" on the date button (the year shown even for
this year), "Wednesday 30 December" in the card, "Wednesday 30 December, 10:00" in the toast, "10:00 to 12:00" on the
tile.
*Change:* one long form for reading ("Wednesday 30 December"), one short form for buttons ("Wed 30 Dec"), and the year
only when it is not the current one.

**The visual language, in short** (to be written into DESIGN.md with E2, for GNOME, and its counterpart on the Mac):
- **One part, the event line**: a 16-pixel symbolic icon, dim, in a column of its own; the text starting at one edge
  (DESIGN.md's rule already); a primary line and, where needed, a dim secondary line; at the end either no mark (it
  edits in place) or "›" (it opens the inspector at that group). Hover and focus show libadwaita's activatable
  background with rounded corners, plus a pencil on hover only. The popover, the new-event card and the inspector are
  all built from it.
- **Two type sizes and one step of weight**: the title in `title-2`, everything else at body size, secondary text
  `dim-label`. No boxed lists in a popover. In the inspector, groups are split by space and a hairline.
- **Colour has two jobs**: the calendar's colour shows only as its dot and on the tile; the accent colour shows only
  as focus, the selected event's outline, and the one suggested button.
- **Fields only while editing**, in the standard entry look, so a field always means "you are typing here".

## The big decisions, challenged

### Decision 1, the read-first popover: keep, with five changes

1. **Say on each line what pressing it does.** The proposal makes "each line a control" but does not say which lines
   open in place and which go to the inspector. Repeat, reminders and invitees cannot be edited in a popover, so the
   person must try a line to find out. That fails the Go To test (from what is on the screen, can the person tell
   exactly what Enter will do?). Following Go To's rule 2: a line with no mark edits in place (title, when, place,
   calendar, notes), and a line ending in "›" opens the inspector at that group (invitees, reminders, repeat) (screen
   1).
2. **Make it a list for the keyboard and screen readers.** Arrows move between lines, Return or Space opens one, and
   Tab goes on to Edit and the menu. This is GTK's own idiom for activatable rows. It halves the Tab stops, and a
   screen reader says "list, 7 items", each row named by its text and described as "Edit" or "Opens the details".
   With the proposal's Tab from line to line, a seven-line card is seven stops before the buttons.
3. **Let the event's keys work in reading mode.** With the focus on the heading and no text field taking keys, Delete,
   Ctrl+D, Ctrl+C, Ctrl+J and Ctrl+E can act on the event from inside the popover, as they do on the grid. Today they
   cannot, because the title has the focus. This is the read-first design's best gain for the keyboard, and the
   proposal does not claim it.
4. **Settle Escape.** The proposal's "Escape leaves a field keeping what was typed, then closes" goes against
   `GtkEditableLabel`, whose Escape puts the text back. Keep the proposal's meaning, since saving on leaving and Undo
   is Cera's rule, but state it as a departure, and say it in the field's tooltip and accessible description. A
   second Escape closes the card, and the focus goes back to the event in the grid. On the VM today, cancelling the
   form left the focus on the "Sun 27" day header.
5. **Under 600sp the popover is a bottom sheet**, as the inspector is under 500sp. A 360-pixel popover does not fit a
   360-pixel window (`5a-calendar-phone-width`).

What read-first costs: renaming an event's title takes one more click than today, the one task where today's
pre-selected title is faster. That is worth paying.

### Decision 2, the inspector: keep, with its width rules and its saving rule changed

**The width.** On the VM's 1280x800 window, the sidebar takes 300 pixels and each of the week's seven days 131. A
pinned 360-pixel inspector leaves 620 pixels, about 88 a day, and at the proposal's 1000sp floor about 48 a day,
which cannot show a title. **Change: from 1000 to about 1360sp, the sidebar folds while the inspector is open and
comes back when it closes** (screen 3). While an event is being edited, the mini month and the calendar list matter
least. This keeps the week at the width it has today. Above 1360sp, both stay. Under 1000sp the inspector overlays the
grid, and under 500sp it is a bottom sheet, as the proposal says. Flatpak impact: none.

**What the inspector is for.** The proposal argues for it because "a time changed is seen in the week as it changes".
That is true but weak. Time is best changed by dragging or in the popover. The inspector holds what the popover
cannot: repeat, reminders, invitees, zones, long notes. Its real gains are no modal (the grid scrolls, the mail stays
reachable), no stacked dialogs, and one shape shared with the Mac. These are enough. GNOME's own apps already use an
end-side pane: Loupe's properties, Contacts' split view, Nautilus's sidebars.

**One saving rule, not two.** As proposed, a one-off without invitees saves field by field, and an event that repeats
or invites holds its changes for a bar. So the person must know which kind of event this is before knowing whether a
change is already at Proton, and adding the first invitee switches the mode halfway through an edit. Changes made
before then are saved, and those after are held, so Discard Changes would discard only half. Proposed instead:
- **Everything is saved as it is left, except mail.** Repeating events stop holding changes, because their scope is
  chosen before the first change. A control at the inspector's top, "This Event | All Events" (with "This and
  Following" where Proton allows it), shown only for a repeating event, defaulting to This Event, with only the
  choices `getRecurringSaveType.ts` allows (screen 3). Changing the rule itself is always the whole series, and the
  Repeat line says so. The popover and a drag keep their one question at the end, as Calendar.app does; the inspector
  is a session, so its scope is chosen up front (Question 1).
- **One change per visit, not one per field.** A field left changes the grid at once. Edits to one event go to Proton
  as one change once they rest for a few seconds or the person leaves the event, with one toast and one Undo, as
  bursts of the Alt+Shift keys already do. As proposed, editing five fields makes five requests and five toasts
  (Question 3).
- **Mail waits for a bar that is there from the start.** For an event with invitees, the bar is at the foot from the
  moment the inspector opens: "Mailed to 3 invitees when you send", with Send Update dimmed. After a change it names
  the change ("Time changed") and offers Discard and Send Update (screen 5). So the rule is on the screen before the
  first edit, as the Go To test asks, and not shown only after it.

### Decision 3, one card to create: keep, with four changes

1. **A reading can be taken back.** In a title, "Call with Anna about the budget" invites Anna. Today's one line
   leaves the person no choice but to retype. Each reading is a chip under the title ("Invites Jane Doe ×", "Proton
   Meet link ×"). Removing one keeps the words in the title and drops what was read from them. The chips are reached
   by Tab from the title, so there is no hidden key (screen 4).
2. **A typed date outside the period shown does not move the grid while typing.** The proposal moves the ghost "as it
   is typed". When "15 March" is typed in this week, the grid would have to navigate under an open popover, and the
   card would lose its anchor. Instead, the When line says "Friday 15 March, not in this week". Return makes the
   event, and the toast offers Show.
3. **The ghost moves on a settled word**, not letter by letter: "at 1" is 01:00 before "at 13" or "at 1pm" is
   complete. It moves after a word boundary or a short pause, animated, and a screen reader hears it once.
4. **The card says what is in the way and what Return does.** "Overlaps “Standup” 09:30 to 10:15" is read from the
   person's own events in the store, with no request (Fantastical shows conflicts the same way). The foot says
   "Return: add it, then asks to send Jane Doe the invitation" and "Escape: nothing is made", in words that change
   with what was read. That is the Go To test met in words, not in a hint written once for every case.

### Decision 4, what the sentence may say: keep, and add Meet

Repeats and reminders, in English and Danish, as proposed. **Add "on Meet", "via Proton Meet" and "med Meet" as Add
Proton Meet Link** (Question 2). It is Proton's own feature, it shows as a chip, and it makes the commonest meeting a
keyboard-only task: today, with Proton's automatic setting off, the one line cannot add a link at all. Only those
phrases, never a bare "meet" ("Meet Anna" is a title). Time zones typed ("15:00 New York") are worth adding later.
Proton keeps the zone, so this stays within Proton's features.

### Decisions 5 and 6: keep

Busy times: also fetch only after an invitee's chip is settled, never per keystroke in the completion, and pin a
budget for moving to the next week while the inspector is open ("one more week, 3 invitees: 12 requests; back to the
first week: 0"). Colour per event: not now, as proposed.

## Each part: keep, change, drop

| Part | Verdict | Why |
|---|---|---|
| 1. Creating | **Change** | Keep one card and the parser in the title. Add chips with ×, the out-of-view rule, the settled-word ghost, the conflict line and the foot's words. Drop nothing |
| 2. The popover | **Change** | Keep read-first. Add the marks (none or ›), list semantics, keys in reading mode, Escape stated, a bottom sheet under 600sp, the visual language |
| 3. The inspector | **Change** | Keep the pane and the sub-pages. The sidebar folds from 1000 to 1360sp. One saving rule (scope up front, one change per visit, the bar from the start) |
| 4. Times and zones | **Keep** | Add: All Day and the zone only while When is open (V2) |
| 5. Repeat | **Keep** | Change only the series alert's order and default (V7) |
| 6. Reminders | **Keep** | In the popover, the line is "15 minutes before ›" and opens the inspector there |
| 7. Invitees | **Keep** | The busy-time fetch waits for a settled chip. Remove an invitee from the row's menu, with Undo while unsent |
| 8. Meet | **Change** | Never show the raw link (V4). Copy Link and Remove Meet Link go into the line's menu, never beside Join. Add "on Meet" to the sentence |
| 9. Moving, resizing | **Keep** | Add the tile's look (V8) to E5 |
| 10. Keys | **Change** | Add the event's keys in reading mode (Decision 1, change 3). Tab reaches the inspector as an area, by the 2026-12-29 rule (no F6) |
| 11. Asking, undo | **Change** | The alerts' order, defaults and words (V7). One Undo per visit in the inspector |
| Decision 6, colour | **Keep (not now)** | |

## Keyboard, errors, accessibility, narrow windows

- **Keyboard-first.** Every common task in the table below can be done without the pointer, in three to six keys
  plus what is typed. The new-event card's Return is the only key that makes anything. A line's Return opens it; it
  never sends mail. The bar's button is the only way mail goes out, and Go To shows "Send Update to 3 Invitees" only
  while a change is held (rule 4, what is on the screen).
- **Errors.** A time that cannot be read ("25:00") keeps its field open, outlined in the error colour, with the
  reason under it, and is never silently put back. A change Proton refuses shows a toast naming what was kept and
  why, and the line goes back to its old value with the same animation. Adding a person who is not a contact makes an
  "outside" chip with their address; it is never guessed.
- **Undo.** Unchanged in principle. In the inspector, one Undo per visit. Discard in the bar is the undo for held
  mail changes. A delete has Undo except for a whole series, which says so, as today.
- **Screen readers and focus.** Lines are list rows (Decision 1, change 2). The ghost's moves and the bar's text are
  announced politely. When a popover, inspector or alert closes, the focus goes back to the event in the grid (on the
  VM today it went to the "Sun 27" header). In the inspector, the scope control is first in the focus order, before
  the fields.
- **Narrow windows.** At 1000 to 1360sp the sidebar folds for the inspector. Under 1000sp the inspector overlays the
  grid. Under 600sp the popover is a bottom sheet, and under 500sp so is the inspector. The new-event card at phone
  width is the same bottom sheet, its title focused.
- **Next to GNOME 50.** GNOME Calendar's own popover reads first, and its editor is still the dialog this replaces.
  The inspector departs from GNOME Calendar, but not from GNOME (Loupe, Contacts). The visual language uses only
  libadwaita's own parts (`AdwOverlaySplitView`, `AdwBottomSheet`, `AdwNavigationView`, `AdwToggleGroup`, activatable
  rows, `title-2`, `dim-label`), so the window still looks like GNOME, only less like a settings page.

## What a task costs, before and after

Pointer actions (clicks and drags) and keys, not counting typed text. "Today" was counted on the VM where it could be
(the 20 Tabs), and otherwise read from DESIGN.md and the screenshots. Proton's Add Proton Meet Links Automatically
setting is taken as off. With it on, the Meet step drops from every column.

| Task | Today | The proposal | With this review's changes |
|---|---|---|---|
| A 1-hour meeting tomorrow at 10, one invitee, a Meet link (pointer) | drag; Add Details…; scroll; the attendee field; pick the name; scroll; Add Proton Meet Link; Save; Send: **1 drag, 6 clicks, 2 scrolls, 3 surfaces** | drag; type "… with Jane Doe"; the Meet line; Return; Send: **1 drag, 2 clicks, 1 key, 2 surfaces** | the same, or type "on Meet": **1 drag, 1 click, 1 key** |
| The same by keyboard | Ctrl+N, type; to Add Details…; about 4 Tabs to Meet, Space; Ctrl+S; Send (Cancel focused): **about 10 keys, 3 surfaces** | Ctrl+N, type; Tab to the Meet line, Space; back to the title; Return; Return: **about 6 keys** | Ctrl+N, type "… tomorrow 10 with Jane Doe on Meet", Return, Return: **3 keys** |
| Move an event to another time | 1 drag (+ Send if invited) | the same | the same |
| Change one occurrence's time | drag, Only This Event: **1 drag, 1 click** | the same | drag, Return (Only This Event the default): **1 drag, 1 key** |
| Change one occurrence's title | click (title selected), type, click away, Only This Event: **2 clicks** | click, click the title line, type, away, choose: **3 clicks** | the same 3 in the popover. In the inspector, the scope first, then the title: 3 clicks, nothing asked after |
| Add a reminder to an event on the calendar's reminders | click, Edit…, scroll, switch off The Calendar's Own, Add Notification, choose (2), Save: **7 clicks, a scroll, a dialog** | click, Edit, Add Reminder, choose (2): **5 clicks** | click, the "15 minutes before ›" line, Add Reminder, choose (2): **5 clicks**, no Save |
| Decline an invitation | click, Decline: **2 clicks** | the same | the same; by keyboard, select, Go To "Decline" |
| Delete a one-off event | select, Delete; or click, menu, Delete: **1 click and 1 key, or 3 clicks** | the same | also Delete inside the open popover: **1 click and 1 key** |
| Reach Attendees in the full form by keyboard | **20 Tabs** (VM) | in the inspector, about 8 | the invitees line "›" from the popover: arrows to it, Return: **about 4 keys** |

## Found on the VM and in the archive, to record

These are defects, not design. They belong in ROADMAP.md's "Found, to fix" (the orchestrator's to record; this review
does not edit ROADMAP.md):
- **The form's Cancel drops a title typed in the placeholder.** Typed in the popover, then Add Details…, then Cancel,
  and the placeholder and its title are gone. Left by Escape in the popover, the same title would have made the event.
  Cancel should put the person back in the placeholder's popover with the title kept.
- **The focus goes to the first day header** ("Sun 27") when the form closes, not back to the event or the slot.
- **The form's Tab order has two stops per `AdwEntryRow`** (the entry and its edit button): 20 presses of Tab from the
  title to Attendees.
- **Delete Event draws as a thin squashed bar** (`events-today-6`, already noted by the proposal).
- **The invitation alert names the event "New Event"** in `calendar-invite-send-question` (2026-12-27), and its focus
  starts on Cancel. To check on the current build.
- **An invitation the organiser has cancelled says "Invitation: Not answered yet"** under "Cancelled by the
  organiser" (seen on the VM). The answer line should go once the event is cancelled. "Organised by  Jane Doe" has
  two spaces.

## Questions for the maintainer

**Decided (maintainer, 2026-12-30), all three as recommended:** the scope ("This Event | All Events") at the top of
the inspector, before editing; the sentence may add a Proton Meet link ("on Meet", "via Proton Meet", "med Meet"),
shown as a chip before Return; one change per visit to an event (one request, one toast, one Undo). The direction
of both documents was approved on 2026-12-29.


One at a time, each with a recommendation. What is reversible this review has decided above: the sidebar folding,
the bar shown from the start, chips with ×, the alerts' order, the bottom sheet under 600sp.

1. **In the inspector, should a repeating event's scope ("This Event | All Events") be chosen at the top, before
   editing, with every field then saved as it is left?** The alternative is the proposal's: changes held, the
   question asked once when the inspector closes or the person moves on. *Recommended: the scope at the top.* It
   leaves one saving rule (everything saves except mail) and asks nothing at the end, and the choice is on the screen
   before it matters. The popover and drags keep their one question at the end.
2. **May the sentence add a Proton Meet link ("on Meet", "via Proton Meet", "med Meet")?** *Recommended: yes.* It is
   Proton's own feature, it shows as a chip that can be removed, and it makes the commonest meeting a three-key task.
   Today the one line cannot add a link at all unless Proton's automatic setting is on.
3. **Should the inspector send one change per visit to an event** (when the edits rest for a few seconds or the
   person leaves the event, with one toast and one Undo) **rather than one request and one toast per field?**
   *Recommended: one per visit.* It means fewer requests (PRINCIPLES.md, 13), no stack of toasts, and an Undo that
   matches what the person did ("I changed this event"). It follows the Alt+Shift keys' bursts, which already work
   this way. The cost is a few seconds in which a change is on the screen but not yet at Proton. The store holds it
   as pending, so quitting the app does not lose it.

## Changes to the package plan

| # | Change |
|---|---|
| E1 | **Narrowed and grown.** Keep the parts that survive E4: Repeat's names and Every Weekday, Custom's locked day, reminders in words, Make Optional, the length shown. Add the alerts' order, default and words (V7), the focus going back to the event, the form's Tab stops, Cancel keeping the placeholder's title, the cancelled invitation's answer line. Do not restyle the form's layout, since E4 replaces it. Sonnet |
| E2 | **Carries the visual language.** First the event line as one part (icon column, primary and secondary text, no mark or "›", hover and focus, a slot for its editor, list semantics), written into DESIGN.md with its measures. Then the read-first popover from it: the marks, the keys in reading mode, Escape stated, Join as the one prominent button, the Meet line without its link, "add" lines in place of link buttons, a bottom sheet under 600sp. Opus |
| E3 | **After E2, not beside it** (it builds the new-event card from E2's line). Add the chips with ×, the out-of-view rule, the settled-word ghost, the conflict line, the foot's words, and "on Meet" if Question 2 is yes. A request-budget test that typing a sentence makes no request. Opus |
| E4 | **Split in two.** E4a: the pane and its widths (the sidebar folding from 1000 to 1360sp, an overlay, a bottom sheet), the sub-pages, the lines from E2, one change per visit if Question 3 is yes, the focus. E4b: the bar from the start, the scope control if Question 1 is yes, the held-change alert, following the selection. Each is checked on the VM at 1280 and at 1024 wide. Opus |
| E5 | **Grows by the tile** (V8: the title's weight, short events on one line, the day's number, the selected outline) and the length on the ghost. Can run before E4. Sonnet |
| E6 | Unchanged, plus a fetch only for a settled chip and a budget for moving between weeks. Opus |

Order: E1; E2; then E3 and E5 side by side; E4a; E4b; E6 last, after the entitlements.
