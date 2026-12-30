# Making and managing events, the whole flow: a modern design review

**Status: a review for the maintainer (2026-12-30) of making and managing events as they are on develop (fb07150e),
with E1, E2, E3 and E5 of the events overhaul built. Nothing here is built, and DESIGN.md does not change until the
maintainer has answered the questions below and said yes to the package plan.** It is the new ground truth for the
packages still waiting (E5b, E4a, E4b, E6) and for the calendar review's C1 to C5: the plan at the end says, for each,
whether it stands, changes, merges or goes.

The maintainer's concern (2026-12-30): "we need to run a modern design agent over edit and add event (the entire flow
of adding, editing, inviting, accepting, declining, adding meetings, etc.)", and then: "and its a MODERN design agent?
i dont want design from 1999." So the yardstick here is the calendars of 2025 and 2026: Notion Calendar, Amie,
Fantastical, Apple's Calendar on macOS 26 and iOS 26, Google Calendar as it is now, the keyboard-first command
patterns of Linear and Raycast, and GNOME 50's libadwaita (adaptive layouts, bottom sheets, toasts with Undo, no
dialog where an inline change does). Treated as a fault: a modal dialog with OK and Cancel, a separate editing window,
fields as a grid of labels and boxes, a Save button where a change could be kept as made, a confirmation where Undo
would do, a menu where a direct manipulation is natural. Favoured: editing in place, natural language, an inspector
beside the grid, changes kept at once with Undo, direct manipulation with live feedback, progressive disclosure,
motion that explains, and keyboard paths visible on the screen.

**The test every recommendation passes** (DESIGN.md, "What Go To is for, and its rules"): *"from what is on the
screen, can the person tell exactly what Enter will do, without remembering anything done earlier in the list?"* No
recommendation adds a checkbox, an Apply button, a modifier on Enter, a hidden key, a single-letter key or an F-key for
a common action, and none asks Proton for more than the person's own use.

**What was looked at, and how sure each claim is.** Marked in the text: **[Seen]** on the GNOME lab VM this session
(`ind-cera-gnome-1`, GNOME 50, 1280x800, then 600 and 360 wide, light and dark, lab accounts A "Jane Doe" and B "John
Smith" both signed in, the build of fb07150e); **[Read]** in Cera's code or Proton's web clients
(`../proton-ref/WebClients/applications/calendar/src/app`, `APP` below); **[Known]** the reviewer's own knowledge of
the other apps, **not checked this session** (no web page was read). On the VM the whole flow was run by mouse and by
keyboard: "+" and Ctrl+N, a drag, the sentence, Send Invitation, the organiser's card, the "›" into the full form,
Repeat and Custom…, B's invitation card, Maybe from the card, a drag of the meeting with Send Update, B's copy
following, the Invitations popover, the invitation in Mail and Accept there, a repeating event typed, one occurrence
dragged (the series question), Delete and Ctrl+Z, the window at 600 and 360 (Agenda, the new card, an event's sheet,
the form), dark (a drag, the card, a time edited in place, the event menu, Delete and Notify), B's cancelled copy and
Remove from Calendar…, a range of days and a party past midnight typed and left by Escape. Everything made was named
"Cera test: flow …" and deleted after: three events and an occurrence on A, B's copy, and the ten invitation, update,
reply and cancellation mails on both accounts (to Trash, then deleted for good); the one Proton Meet link went with its
event (Cera leaves the meeting to Proton, which deletes a meeting no event holds, as the web calendar does:
`cera_core::calendar::meet`, not checked at Proton). Requests stayed at the event loop's level, about 10 to 16 a minute
per account, with the writes the actions asked for (2 to 3 `PUT …/events/sync` in a minute of edits); nothing climbed.
Another agent was making its own "Cera test B: …" events on the same accounts during the session; they were left
alone.

Read first, and not taken as given: DESIGN.md's Calendar sections, `events-overhaul.md`, `events-overhaul-review.md`
with its decisions, and the calendar review (`calendar-review.md` on branch `docs/calendar-review`).

## The verdict

**Cera's way in is modern and its way through is not.** Typing "Design review with John tomorrow 10 to 11:30 on Meet"
into the new event's card, watching chips appear and the foot say exactly what Return will do, is as good as
Fantastical and ahead of Google, Apple and Proton's own web calendar; the read-first card, the drag with its ghost
and length, and Undo on nearly everything are of 2026 too. But the moment the person goes one step past the simple
lines, the flow drops into 1999. Every "›" (invitees, reminders), Edit… and Details… opens a **modal form with Cancel
and Save over a dimmed week**, a grid of labels and grey boxes with sentences that read as developer notes, and
Custom… stacks **a second modal with Cancel and Done** on the first (`events-flow-05`, `-06`, `-07`). Consequences
are asked about in **four centred modal alerts** (Send Invitation, Send Update, Change or Delete a Repeating Event,
Remove from Calendar) even where the card's foot already said it, or nothing is lost. And **the window waits for
Proton**: after Send the moved meeting jumps back to its old time for seconds before it lands (`-09`), a time
changed in the card does not move the tile until the card closes (`-23`), an answer takes five to eight seconds to
show, and the toasts arrive with Proton's answer instead of with the person's act. The invitee's side is the thinnest
part: no note with an answer (Proton's web has one), no word of what changed in an updated invitation, no "what else
is on then" in the Calendar (Mail's invitation card has it, `-13`), and notifications that read as mail subjects. At
600 and 360 wide the new event's card floats outside the window (`-17`, `-18`) and the form is cut off with no Save in
sight (`-20`). None of this needs a feature Proton lacks. The fix is one idea carried through: **one card, edited in
place, that grows into a pane beside the grid instead of a dialog; every change shown at once, with Undo, and mail held
for Undo instead of asked about; the invitee given the same care as the organiser.**

## Screenshots and wireframes

All in `~/developer/Private/Default/review/cera/`, the lab addresses masked; `-NN` below is
`review/cera/events-flow-NN-*.png`.

| Shot | What it shows |
|---|---|
| `-01-new-card-empty` | "+": the new event's card, its hint and the foot |
| `-02-new-card-sentence` | The sentence read: chips, When, the foot naming the invitation and the Meet link |
| `-03-send-invitation-alert` | Return: the modal "Send Invitation to John Smith?" |
| `-26-invitation-arrives` | B's copy, hatched, and the notification (a mail's) |
| `-04-organiser-card` | The organiser's card: Proton Meet, "Reminders from the calendar ›" |
| `-05-full-form-top`, `-06-full-form-attendees` | "›" and Edit…: the modal form, Cancel and Save, the Meet link with its password cut, "Organised by" over the words |
| `-07-custom-repeat-stacked` | Custom…: a modal on the modal |
| `-08-invitation-card` | B's card: Accept, Maybe, Decline; "John Smith" for the reader |
| `-11-update-alert` | A drag of the meeting: "Send Update to 1 Invitee?" |
| `-09-moved-snaps-back`, `-10-moved-toast-late` | After Send: the meeting back at 10:00, then at 13:00 with the toast, about 4 s later |
| `-12-invitations-popover` | The Invitations popover after the update: no word of the change |
| `-13-mail-invitation-card`, `-14-mail-answered` | The invitation in Mail: the day strip, "Nothing else in your calendar then", A… M… D…; then answered |
| `-28-sentence-repeat`, `-16-title-keeps-from` | A repeat typed; the title made, "Cera test: flow standup from" |
| `-15-series-question` | One occurrence dragged: the modal series question |
| `-27-deleted-toast` | Delete, then Ctrl+Z: the event back, the "Deleted … Undo" toast still there |
| `-17-narrow-600-card-outside`, `-18-narrow-360-card-outside` | "+" in Agenda at 600 and 360: the card outside the window, a past Monday's time |
| `-19-narrow-360-event-sheet`, `-20-narrow-360-form-cut` | An event's card as a bottom sheet (good); Edit… cut off, no Save |
| `-21-dark-new-card`, `-29-dark-past-midnight` | Dark: a drag's card with a place read; a party to 02:00 |
| `-22-dark-when-editing`, `-23-dark-card-and-tile-disagree` | When edited in place; after Return the card says 16:00, the tile 15:00 |
| `-24-dark-event-menu` | The event's menu: no keys shown |
| `-25-dark-cancelled-card` | B's cancelled copy: Meet line, "1 going", Remove only in the menu |
| `-30-dark-remove-cancelled-alert`, `-31-dark-delete-and-notify`, `-34-delete-repeating-alert` | The other modal alerts: Remove from Calendar?, Delete and Notify?, Delete a Repeating Event? |
| `-32-focus-on-day-header`, `-33-dark-stale-slot-after-escape` | The focus on "Sun 27" after the form's Cancel; the selection on a stale slot after a card's Escape |

| Wireframe | Recommendation |
|---|---|
| `review/cera/events-flow-w1-pane-is-the-card.png` | The pane beside the grid is the card, grown: scope first, lines in place, people as rows, the held-mail bar (steps 3, 4, 6) |
| `review/cera/events-flow-w2-new-card-and-invitation.png` | The new event's card with its title shown and people added in place; an invitation that says what changed, what is on then, and takes a note; a cancelled one (steps 2, 6, 7) |
| `review/cera/events-flow-w4-at-once-and-undo.png` | Today's wait against at once with Undo; the series question asked on the tile (steps 5, 9, "Across the flow") |
| `review/cera/events-flow-w5-narrow-and-keys.png` | 360 wide: the new card as a sheet, the pane as a full sheet with a sub-page; menus that show their keys (steps 1, 4, "Across the flow") |

Each has an `.svg` beside it.

## Across the flow: four things that make it feel old

These run under every step below, so they come first.

**A. The window waits for Proton.** [Seen] After "Send Update" the dragged meeting vanished from where it was dropped
and sat at its old time for 3 to 5 seconds, then jumped (`-09`, `-10`); after "Send Invitation" the new event was gone
from the grid for a moment (no ghost, no tile); a time typed into the card's When line saved, but the tile stayed at
the old time until the card closed (`-23`; DESIGN.md: "The view behind waits while a card or the form is open"); Maybe
took 5 to 8 seconds to reach the tile; every toast came with Proton's answer, after the person had looked away (none
seen at 0.6 and 3 s after Maybe). Without invitees a move shows at once [Seen], so the wait is in the paths that
ask first. *Modern apps* show the change the instant it is made and sync quietly: Google, Notion Calendar, Linear
[Known]. PRINCIPLES.md 3 already asks it: "the interface never waits on the network at all: it shows what it has and
says what it is waiting for"; 2 asks that it be honest. **Recommendation (package F1):** every change (a drag, a key,
a line left, an answer, a deletion) shows at once in the grid and the card, with a quiet mark while Proton has not
confirmed it (the tile's edge dashed, its screen reader name ending "not yet at Proton"); the toast comes with the act
("Moved “Design review” to 13:00", Undo); a refusal slides the tile back in 150 ms with a toast that says why and
offers Try Again. The grid stays live while a card or the pane is open (the card moves with its event). The store keeps
the change as pending, so a crash or a quit sends it on the next start (PRINCIPLES.md 1). Wireframe 4.
*Mac:* the same, from the core's pending state. *Requests:* none more. *Flatpak:* none.

**B. Modals ask where the screen or Undo could answer.** [Seen] Four modal alerts sit in the common flow, each
dimming the week: "Send Invitation to John Smith?" right after a card whose foot said "Return: asks to send John
Smith the invitation" (`-03`), "Send Update to 1 Invitee?" on every drag of a meeting (`-11`, still in the old words
"mails those it concerns: 1 still invited is sent the update, by mail"), "Change a Repeating Event?" with four stacked
buttons (`-15`), and "Remove from Calendar?" for a copy already cancelled, where no one is told and nothing is lost
(`-30`). Behind "›" and Edit… is a modal form with Cancel and Save, and behind Custom… a second (`-05`, `-07`). *Modern
apps:* Google still asks "Send update emails to guests?" [Known], so asking about mail is not old in itself; what is
old is asking in a centred modal after the screen already said it, and asking for what Undo can take back. Gmail and
Proton Mail hold a sent message for Undo [Known; Cera's composer already uses Proton's undo-send delay, DESIGN.md,
"Sending"]; Linear and Notion act and offer Undo [Known]. **Recommendation (F2, question 1):** mail that a change sends
(an invitation, an update, a cancellation, an answer) is **held for Undo** instead of asked about: the card's foot or
the pane's bar says beforehand who is told ("Return adds it and sends John Smith the invitation"), Return does it, and
the toast says "John Smith is told in 10 s" with Undo. Undo inside the hold sends nothing and puts the event back. The
hold is Proton's own where the SDK allows it (the account's Undo Send delay, as the composer's), else Cera's store
until the delay passes, never shorter than 5 seconds. Where something truly cannot be undone (a series deleted whole
once its hold has passed) the toast says so, as now. The series question becomes a small popover on the dropped or
chosen tile, not a modal (step 5). Remove from Calendar of a cancelled copy asks nothing (step 7). The modal form goes
(step 4). *Go To test:* the foot and the bar name what Return or Send Now will do, in words that change with the
event, before it happens. *Mac:* the same holds, Calendar.app's sheet-less flow. *Requests:* fewer (an Undo inside
the hold makes none). *Flatpak:* none.

**C. Keyboard paths are invisible.** [Seen] The event's menu lists Open, Join Meeting, Edit…, Duplicate, Copy, Email
Attendees…, Delete with **no key beside any** (`-24`), though each has one (Return, Ctrl+J, Ctrl+E, Ctrl+D, Ctrl+C,
Delete). The card's Edit… says Ctrl+E only in a tooltip. The card's own keys (arrows from line to line, Alt+Shift
with the arrows, Delete inside the card) are nowhere on screen. *Modern apps:* Linear's and Raycast's menus and
command bars show every action's key at its end; Apple's menus do [Known]. **Recommendation (folded into C5):** every
menu shows its items' keys (GTK's menu model carries an accelerator per item; libadwaita draws it dimmed at the end);
the card's foot, while a line has the focus, says its keys in one dim line ("Return edits · Delete deletes · Ctrl+E
opens in the pane"), the way the new card's foot already says Return and Escape. Wireframe 5. *Mac:* menus show their
key equivalents by default. *Requests, Flatpak:* none.

**D. The narrow window breaks the flow.** [Seen] At 600 and 360 wide, "+" in Agenda opens the new event's card as a
popover **outside the window**, its arrow pointing at nothing, at a time left over from an empty slot chosen earlier in
Week ("Monday 28 December, not in this week", in the past) (`-17`, `-18`). An event's card is a proper bottom sheet
(`-19`, good). Edit… from it opens the form wider than the window: Save and the right half of every row are cut off
(`-20`). Agenda showed January while the meeting just made was on 31 December (the calendar review's finding 7).
**Recommendation (F0 for the defects, E4a for the shape):** under 600sp the new event's card is the same bottom sheet
as an event's, with a visible Add button beside More (a touch screen has no Return); the pane is a full-height sheet
whose sub-pages push with a back arrow. Begun from Agenda, a new event starts at the next whole hour today. Wireframe
5. *Mac:* no narrow window. *Requests, Flatpak:* none.

## The flow, step by step

### 1. Beginning an event

**Now** [Seen]: "+", Ctrl+N, a drag across empty time, a double click and Return on a chosen time all open one card
beside a placeholder (`-01`, `-21`); the card's hint says what may be typed; the foot says "Return: nothing to add
yet" and "Escape: nothing is added". At 600 and 360 it breaks (D above). The placeholder cannot yet be dragged or
resized (E5b). Begun by "+", the card is anchored at the header and covers three days; begun by a drag, it sits beside
the ghost.

**What is wrong:** little, at full width. The ghost is translucent and mixes its words with the tile under it (`-28`:
"Cera test" over the cancelled "Cera card-nam…"), as the calendar review's finding 11 said.

**Modern apps:** Fantastical and Notion Calendar begin from a sentence or a drag, the same panel either way; Google's
quick card offers "More options" into the full editor [Known].

**Recommendation:** keep. E5b's placeholder drag and resize stand, with the opaque ghost (calendar review 11). Under
600sp the card is a sheet (D). Begun from Agenda or another period than today's, the time is the next whole hour of
the day shown, never a stale chosen slot. *Mac:* ⌘N the same card, Calendar.app's Quick Event placement.
*Requests:* none. *Flatpak:* none.

### 2. The sentence and the new event's card

**Now** [Seen]: the sentence is read as it is typed: "with John" invites John Smith, "tomorrow 10 to 11:30" moves the
ghost, "on Meet" adds a Proton Meet link, each a chip with × (`-02`); "every weekday 9:00 to 9:15 from tomorrow 5
times" reads the repeat (`-28`); "1-2 January" reads two all-day days; "friday 21 to 2" reads a party into Saturday
(`-29`). The foot says what Return does ("asks to send John Smith the invitation, then adds it with a Proton Meet
link").

**What is wrong:**
- **Return saves a title the person never saw.** The field shows the sentence's tail; the title is shown only on the
  ghost, cut. Here it came out "Cera test: flow review with John" (the "with John" kept, by the parser's rule) and
  "Cera test: flow standup from", with a stray "from" (`-16`; a defect, below).
- **The repeat is said in other words than the form's**: "every week on Monday, Tuesday, Wednesday, Thursday and
  Friday, 5 times" where Repeat's own name is "Every Weekday".
- **Inviting and the Meet link exist only as typed words.** The card has lines for Place and Notes, but none for
  people or a Meet link: a person who would rather pick a name than type it must open Details…, the modal form.
- **Return is followed by a modal** (B).

**Modern apps:** Fantastical shows the parsed title above the parsed details as it is typed; Notion Calendar's
"Describe this event" fills the fields in place; both let a field be corrected in place afterwards [Known].

**Recommendation** (wireframe 2):
- Under the field, the title the event gets, in the heading's size ("the title it gets"), as the calendar review's
  finding 11 asked (E5b).
- Repeats said in Repeat's names ("Every Weekday, 5 times").
- **Add People** and **Add Proton Meet Link** become lines of the new card, as in the event's card: People is a token
  field in place, completed from the account's contacts as the composer's recipients are, its tokens joined by the
  sentence's ("with John" puts John Smith there); the Meet line makes the link on Return, with the event. So the
  common meeting is made without leaving the card, by typing or by picking (E4b).
- **Details…** becomes **More ▸**, which grows the card into the pane (step 4), carrying everything, the Meet chip
  included (the known Details… bug goes with the form).
- The foot keeps its words, with the hold instead of the alert: "Return adds it and sends John Smith the invitation",
  the toast "John Smith is told in 10 s · Undo" (F2).
- *Go To test:* the title line, the chips, the people line and the foot together say exactly what Return makes and
  who is mailed. *Mac:* Calendar.app's Quick Event field over the same lines. *Requests:* typing asks nothing;
  Return asks exactly what making the event by hand asks. *Flatpak:* none.

### 3. Opening and reading an event

**Now** [Seen]: a click or Return opens the read-first card (`-04`): the title, When in words, the meeting line,
place, calendar, people summarised with "›", reminders with "›", notes; Edit… and a menu at its top. At 360 it is a
bottom sheet (`-19`). The keys act on the event from inside it.

**What is wrong:**
- **It covers the week.** Opened by a click on a Thursday event, the card hides Sunday to Wednesday's afternoon
  (`-04`); the pane the plan already approves (E4a) would sit beside the grid.
- **The reminders line says nothing** where Cera does not yet hold the calendar's reminders ("Reminders from the
  calendar ›", `-04`, `-22`), while the same calendar's card says "15 minutes before, 15 minutes before by email"
  once the form has read them (`-28`).
- **The account is an address that wraps** ("My calendar · ceralab-…@proton.me" on two lines).
- **Join is offered only from ten minutes before**; earlier, the meeting is a line with a menu, and testing one's
  camera or sending the link means the menu (step 8).

**Modern apps:** Notion Calendar and Amie open an event in a panel beside the grid on a single click; Fantastical shows
it in its inspector; Calendar.app uses a popover and an inspector (⌥⌘I) [Known].

**Recommendation** (wireframe 1):
- **While the pane is open, it is the card**: a click on an event shows it in the pane, read first, with the same
  lines, and the grid stays whole. With the pane closed, a click opens the popover card as now; Ctrl+Alt+I (and a
  header button "Details ▸") shows and hides the pane, remembered per window. Under 600sp it is the sheet. One card,
  three placements, one set of lines (E4a, question 2).
- The calendar's own reminders are kept in the store with the calendar (read with the calendars, refreshed by Proton's
  calendar events), so the line always says them, "From the calendar" under them.
- The account is named by its name in Cera ("Private", "Work"), the address in the tooltip.
- *Mac:* the inspector beside the grid (⌥⌘I) as mac.md plans, the popover when it is hidden. *Requests:* none more
  (the calendar's reminders are read once with the calendars, as the form reads them now). *Flatpak:* none.

### 4. Editing: in place, then the pane, never a dialog

**Now** [Seen]: the card's simple lines edit in place. When opens into a date button, two time fields and All Day
(`-22`); Return keeps it; the tile does not move until the card closes (`-23`). Everything else (people, reminders,
repeat, zone, Delete Event) is in the form: an `AdwDialog` with Cancel and Save over the dimmed week, boxed rows of
labels and grey pills ("Starts", "Thu 31 Dec 2026", "10:00"), "Set Time Zone…" as a centred link, sentences such as
"Each is sent the invitation, update or cancellation by mail when the event is saved", the Meet link shown with its
password cut ("…#pwd-…", `-05`), "Organised by Jane …" drawn over those words (`-06`), Repeat's presets named for the
case (good, E1) and Custom… as a second modal with Cancel and Done whose locked start day is a slightly darker grey
(`-07`). An occurrence edited alone shows "Repeat: Does Not Repeat" (`-20`).

**What is wrong:** this is the part the maintainer calls 1999, and rightly: a separate editing surface that hides
the week it changes, Save and Cancel where every other change in Cera is kept as made with Undo, a grid of labels and
boxes, and a cascade of modals. In-place When loses the length the reading line had, and a typed time does not move
the ghost.

**Modern apps:** Fantastical's inspector and Notion Calendar's side panel keep the week in view and save as one types;
Calendar.app's popover saves on dismissal; GNOME 50's own pattern is `AdwOverlaySplitView` and `AdwNavigationView`
sub-pages, with `AdwBottomSheet` when narrow [Known; the libadwaita widgets are in GNOME 50].

**Recommendation** (wireframe 1, E4a, question 2):
- **The full form goes.** Edit…, Ctrl+E, More ▸ and every "›" open **the pane** at their group; the pane is the card's
  lines, each edited in place, plus the groups a popover leaves out: Repeat (a menu in place with the named presets;
  Custom… a sub-page), Time Zone (a sub-page with the recent and secondary zones first), People (rows, step 6),
  Reminders (each in words, Add Reminder, Use the Calendar's), Notes full height, and Delete at the foot. No Save, no
  Cancel, no Done: a line keeps its value as it is left, and the decided "one change per visit" sends it as one
  request with one Undo (decided 2026-12-30).
- **The scope first** for a repeating event, "This Event | All Events" (and All Future Events where Proton allows),
  at the pane's top, as decided; an occurrence edited alone says "One event of Every Weekday, 5 times", never "Does
  Not Repeat".
- **Live in the grid:** a time typed moves the tile once the word is settled, as the new card's ghost already does;
  the end shows the length and its menu offers lengths (30 min, 1 hour, 1.5 hours, 2 hours), as the overhaul planned.
- **Custom repeat as a sub-page** with a back arrow; the start's day drawn **on** in the accent and locked, not a
  darker grey (wireframe 5).
- **Colour per event:** still not now (Decision 6 of the overhaul stands: a paid-plan line, with the plan's features).
- *Go To test:* in the pane, Return in a line keeps that line, nothing more; the only thing that mails is the bar's
  Send Now, or leaving the event, which the bar says from the start ("2 invitees are told when you leave this event").
  *Mac:* the inspector, Calendar.app's own shape. *Requests:* one change per visit (fewer than today's per-field
  saves). *Flatpak:* none.

### 5. Moving and resizing, by drag and by keys, and Undo

**Now** [Seen]: a drag moves an event with a ghost saying its time and length; Alt+Shift with the arrows move it by
keys; an end can go past midnight; every change has a toast with Undo, Ctrl+Z too (`-27`). A meeting's drag asks
"Send Update?" in a modal (`-11`) and then waits (A). A repeating event's drag asks in a modal with four stacked
buttons (`-15`). After Ctrl+Z the "Deleted … Undo" toast stays, nothing saying it was put back (`-27`).

**Modern apps:** Notion Calendar and Fantastical keep the dropped tile where it was dropped and ask a series' scope in
a small popover at the event [Known]; Google asks in a modal with radio buttons and OK [Known], which is the old shape.

**Recommendation** (wireframe 4):
- The drop is final on screen at once (A); a meeting's mail is held for Undo (B).
- **The series question is asked on the tile**: a small popover anchored to the dropped tile, "Move “Standup”:"
  over Only This Event (chosen, "Return" at its end), All Future Events, All Events, only those Proton allows; the
  grid stays live; Escape puts the tile back; a click elsewhere keeps Only This Event, which is what the tile shows.
- After Undo, the toast becomes "Put back “Standup”" for two seconds.
- The ghost says what it would overlap ("Overlaps Standup"), read from the store (E5b).
- *Go To test:* the chosen row says Return. *Mac:* the same popover, Calendar.app's alert replaced. *Requests:* none
  more. *Flatpak:* none.

### 6. Inviting people (the organiser)

**Now** [Seen]: by the sentence ("with John"), or in the form's token field ("Add people by name or address", each
token with its answer, "Not answered yet"); the card summarises ("John Smith" over "1 not answered", "›" to the
form). Make Optional is in the token's menu (E1). Sending asks in a modal (B). The reply arrives as a mail
notification, "John Smith · Re: Invitation for an event starting…" (`-26` for the kind), and the card's summary
updates.

**What is wrong:** adding a person from the card means the modal form; the summary hides who said what and any note;
the reply notification reads as a mail subject; the "bar from the start" decided for E4b is not built.

**Modern apps:** Google and Notion Calendar keep the guest list in the event's panel with each answer and a note, an
add field at its top; availability beside each guest (Google's Find a time, Proton's busy times on paid plans)
[Known; Proton's busy times Read in `APP`, see the overhaul].

**Recommendation** (wireframes 1 and 2, E4b):
- **People** in the pane are rows: avatar, name, answer in words with the note they sent ("Maybe · Running 5 min
  late"), Optional where so, a menu (Make Optional or Required, Remove, Email); the add field at the top; the organiser
  first, "you" for the person themself. In the card, the people line lists up to three names with their answers before
  "and 2 others ›".
- **Adding from the card**: the card's people line, pressed, becomes the same token field in place, for an event
  without people ("Add People") and with them.
- **The held-mail bar** of the pane is there from the first change (decided), and is F2's hold: "Time changed: 2
  invitees told when you leave this event", Discard and Send Now.
- **The reply notification in calendar words**: "John Smith: Maybe for “Design review”" with "Running 5 min late"
  under it, Show; from the reply mail Cera already reads (E7).
- Busy times (E6) stand, drawn on these rows and behind the event, last.
- *Go To test:* the bar names what Send Now does and when the mail goes otherwise. *Mac:* Calendar.app's invitee
  rows. *Requests:* none more (busy times keep E6's budget). *Flatpak:* none.

### 7. Answering invitations (the invitee)

**Now** [Seen]: the invitation is hatched in its calendar's colour; a notification (Mail's) and the Invitations row
appear within a minute (`-26`). Its card: Accept, Maybe, Decline as one group at the top, the meeting, the calendar,
the people ("John Smith" over "Organised by Jane Doe · 1 not answered", the reader named as a stranger, `-08`), "Only
the organiser can change this event". Choosing Maybe closes the card; the tile changes 5 to 8 seconds later and looks
**exactly like an accepted one** (solid fill). An update from the organiser brings it back hatched (Proton asks
again), but neither the card nor the Invitations popover says what changed or what was answered before (`-12`). In
Mail, the invitation card is the best invitation surface Cera has: a day strip from 11:00 to 17:00 with the event,
"Nothing else in your calendar then", Accept, Maybe, Decline (cut to "A… M… D…" while "Not answered yet" shows,
`-13`), dimmed while sending, then "Going" (`-14`). A cancelled copy says "Cancelled by the organiser" but keeps the
Meet line with its menu and "1 going", with Remove from Calendar… only in the menu and then a modal (`-25`).

**What is wrong:** no note with an answer, though Proton keeps one and its web calendar sends it ([Read]
`APP/components/events/RsvpSection.tsx`: "Add a note" beside the answer, sent with it; DESIGN.md records that the SDK's
answering sends none); no "what changed"; the Calendar's own card lacks what Mail's has (what else is on then); Maybe
is invisible on the grid; the notification is a mail subject; a cancelled copy offers dead actions.

**Modern apps:** Google's invitation panel has "Going? Yes No Maybe", "Add note", and for a series "This event / All
events"; it shows "Updated" on a changed invitation; Fantastical shows conflicts on an invitation [Known]. Proton's web
calendar does not draw Maybe differently ([Read] `_eventcell.scss`: only `isCancelled` and `isUnanswered`).

**Recommendation** (wireframe 2, E7, question 3):
- **"Going?" Yes, Maybe, No** as the card's top (Proton's own words in its web calendar), with **Add a note** under it,
  a line that becomes a field in place; the note goes with the answer, held for Undo (F2). An answer given shows its
  note in the card.
- **What changed**, for an update: "Moved to 13:00 (was 10:00). You had said Maybe; Proton asks again", read from the
  copy the store held before, no request; the Invitations popover's row says "Changed" with the same words.
- **What else is on then**: Mail's day strip and its line ("Nothing else then", "Overlaps Standup 13:15") in the
  Calendar's card too, one part shared by both.
- **Maybe on the grid**: the tile's fill at half strength with a "?" before the time, never by colour alone (Cera's own
  mark; Proton draws none).
- **The invitation notification** in calendar words, "Jane Doe invites you: Design review, Thursday 13:00", with Yes,
  Maybe, No, as DESIGN.md already lists as left; it replaces Mail's notification for an invitation mail.
- **A cancelled copy**: struck title, "Cancelled by Jane Doe", no Meet line, no answers, and **Remove from Calendar**
  as its one button, with no alert (nothing is lost and no one is told); the toast says it is gone.
- Mail's card: the answer label above the buttons, never squeezing them (a defect, F0).
- *Go To test:* each answer button says what it sends; a note typed shows before Yes. *Mac:* the same in Calendar.app's
  invitation popover and the notification's actions. *Requests:* an answer with a note is one answer, as today
  (the SDK patch adds the note to the same request). *Flatpak:* none (the notification's actions are the portal's, as
  today's).

### 8. Meetings: Proton Meet

**Now** [Seen]: "on Meet" in the sentence adds a link as the event is made (`-02`); the card names the meeting "Proton
Meet", never its link, with a menu (Copy Link, Remove Meet Link); **Join** shows only from ten minutes before; the form
shows the link with its password fragment (`-05`). Join itself was not run this session (the meeting was more than ten
minutes away).

**Modern apps:** Google's and Notion Calendar's event panels show Join and the link's host at all times, the button
prominent near the start [Known].

**Recommendation:** Join is always on the card for an event with a link, as a plain button, and becomes the card's one
prominent button from ten minutes before (as now); Copy Link stays in the line's menu; the link never appears in any
surface (the form goes with E4a). A cancelled event shows no meeting line. *Mac:* the same. *Requests:* none.
*Flatpak:* none (Join opens the link through the portal, as now).

### 9. Deleting, and its Undo

**Now** [Seen]: Delete on a one-off deletes with Undo; a repeating event asks in a modal ("Only This Event", "All
Events", "Cancel", without All Future Events from the first occurrence, `-34`), then Undo works (`-27`); a meeting asks
"Delete and Notify 1 Invitee?" in a modal (`-31`).

**Recommendation:** the series question in the popover on the tile (step 5); a meeting deleted at once with its
cancellation held for Undo ("Deleted. John Smith is told in 10 s · Undo", F2); a series deleted whole is held the same
way, so it too can be undone inside the hold (today it cannot). *Mac:* the same. *Requests:* fewer (Undo in the hold
makes none). *Flatpak:* none.

### 10. Conflicts and busy times

**Now** [Seen]: the new card says "Overlaps …" for the person's own events (built in E3; not triggered this session,
the slot being free); Mail's invitation card shows the day strip; nothing on a drag, on a time edited in place, or on
the Calendar's invitation card. Busy times of invitees are E6, unbuilt.

**Recommendation:** one rule, from the store, everywhere a time is being chosen: the drag's ghost, When edited in place,
the pane's When, and the invitation's card say what the time overlaps ("Overlaps Standup 13:15") or "Nothing else
then"; E6's busy times join it for invitees where the plan has them. *Mac:* the same. *Requests:* none for the
person's own events; E6's budget for others'. *Flatpak:* none.

### 11. Light and dark

[Seen] The cards, the new card and the menus read well in both (`-21`, `-22`, `-24`); the toast in dark is fine.
Proton's default blue tiles nearly vanish on the dark grid (`-21`), the calendar review's finding 4 (C2 stands). The
form's grey pills look heavier in dark than in light; it goes with E4a.

## What is good and must stay

- **The sentence**, its chips with ×, its reading of ranges, repeats, reminders, "on Meet" and English and Danish, and
  the foot that says what Return does (`-02`, `-28`, `-29`): Fantastical's level, ahead of Google, Apple and Proton.
- **The read-first card** and its line (`-04`, `-08`, `-19`): text until pressed, one icon column, "›" where more
  opens, the bottom sheet at 360.
- **Undo on nearly every change**, by toast and Ctrl+Z, including a series split joined back.
- **Direct manipulation**: the drag's ghost with times and length, Ctrl to copy, past midnight, keys that move.
- **Repeat's named presets** (E1) and the cards in both styles.
- **Mail's invitation card** with its day strip: the model for the Calendar's own.
- **Requests**: the whole session stayed at the event loop's level.

## Found, to fix (defects, not design)

For ROADMAP.md's "Found, to fix" (the orchestrator's to record), packed as F0 below.
1. **A stray word in the title:** "…standup every weekday 9:00 to 9:15 from tomorrow 5 times" made "Cera test: flow
   standup from" (`-16`).
2. **The new event's card at 600 and 360 is a popover outside the window**, pointing at nothing (`-17`, `-18`); under
   600sp it should be the bottom sheet the event's card is.
3. **A stale chosen slot leaks**: "+" from Agenda began the event at a slot chosen earlier in Week (Monday 28
   December, in the past, "not in this week"); after Escape from a card, the selection went to that slot, not the
   event (`-33`); a chosen slot's outline stays drawn over events after the selection moves on (`-26`).
4. **The focus goes to a day header** ("Sun 27", "Sat 2") after the form's Cancel and after a new event is added
   (`-32`, `-16`), not to the event, though DESIGN.md says it goes back to the event.
5. **The form at 360 is wider than the window**: Save and the rows' right halves are cut (`-20`). (The form goes with
   E4a; until then it must fit.)
6. **An occurrence edited alone says "Repeat: Does Not Repeat"** in the form (`-20`).
7. **The form shows the Proton Meet link with its password fragment** (`-05`), against the card's rule.
8. **"Organised by Jane …" is drawn over the Attendees' explanation** in the form (`-06`).
9. **Mail's invitation card cuts Accept, Maybe and Decline to "A… M… D…"** while "Not answered yet" is shown, in a
   Mail window about 1145 wide (`-13`).
10. **After Ctrl+Z the "Deleted … Undo" toast stays**, with nothing saying the event was put back (`-27`).
11. **The card's reminders line says nothing** ("Reminders from the calendar") until the form has read the calendar's
   reminders (`-04` against `-28`).
12. **The invitee's card names the reader as a stranger** ("John Smith" over "Organised by Jane Doe") rather than
   "you"; **a cancelled copy keeps its Meet line and "1 going"** (`-08`, `-25`).
13. **The sentence's weekday repeat is said as five weekdays** where Repeat names it "Every Weekday" (`-28`).
14. **"Send Update?" keeps the old words** ("mails those it concerns: 1 still invited is sent the update, by mail",
   `-11`); the overhaul review's V7 changed only the invitation's.

## Questions for the maintainer

One at a time, each with a recommendation. Decided by this review, being reversible: the series question on the tile;
Join always on the card; the reminders and the account's name in the card; Maybe's mark; a cancelled copy's card;
keys shown in menus; conflicts everywhere a time is chosen; the narrow sheets.

1. **Should mail that a change sends (an invitation, an update, a cancellation, an answer) be held for Undo instead of
   asked about in an alert?** The card's foot or the pane's bar says beforehand who is told; Return does it; the toast
   says "John Smith is told in 10 s" with Undo; the hold is the account's Undo Send delay (Proton's own setting), never
   under 5 seconds. *Recommended: yes.* It removes three of the four modals in the common flow, it is how Proton's own
   mail already works in Cera, and Undo inside the hold costs Proton nothing. It changes DESIGN.md's "Invitees told
   first" from an alert to words on the screen before Return, which is the Go To test's own form.
2. **Should the pane beside the grid replace the full form entirely, and be the card while it is open?** Edit…, More ▸
   and every "›" open the pane at their group; no Save, no Cancel, no dialog anywhere in the flow; with the pane open a
   click shows an event there, with it closed the popover card as now; under 600sp a sheet. *Recommended: yes.* It is
   the one change that takes the flow out of 1999, it is what Notion Calendar, Amie and Fantastical do, and it is the
   Mac's planned inspector, so the two platforms share one shape.
3. **May Cera send a note with an answer, as Proton's web calendar does?** It needs a patch to the vendored SDK (its
   answering sends no note), recorded in `third_party/README.md` and `upstream.toml` as a port of `RsvpSection.tsx`.
   *Recommended: yes.* It is Proton's own feature, the invitee's commonest wish after the answer itself, and costs no
   request beyond the answer.

## The package plan

Replaces the waiting E5b, E4a, E4b and E6 where this review changes them, and revises the calendar review's C1 to C5.
Each ships with its doc changes (DESIGN.md, `docs/parity.md`'s rows, `docs/shortcuts.md` for keys), a GTK test where a
widget changes, a request-budget test (`tests/core/guard.rs`) for every path to Proton it touches, and a look on the
GNOME VM at 1280, 600 and 360, light and dark, with lab test events deleted after. The Mac follows each in M3 on the same
core. Flatpak impact: none for every package.

| # | Package | What | Verdict on the old plan | Model | Needs |
|---|---|---|---|---|---|
| F0 | **The flow's defects** | The fourteen above, the form's only so far as it must work until E4a | new | Sonnet | nothing |
| F1 | **At once** | Every change shown at once in the grid and the card, a pending mark, a refusal sliding back with Try Again, toasts with the act, the grid live while a card or the pane is open (DESIGN.md's "the view waits" rule goes), a typed time moving the tile; the core's pending state in the store | new; the base of everything after | Opus | nothing |
| C0 | Day from Agenda hangs | as the calendar review | stands (being fixed) | | |
| C1 | **The grid reads** | as the calendar review | **stands**, on F1's track after it (both touch `views.rs`) | Opus | its questions |
| C2 | Colour in the dark | as the calendar review | stands | Sonnet | |
| C3 | Month and Agenda | as the calendar review, Agenda at today confirmed here | stands | Sonnet | |
| C4 | Where it starts | as the calendar review | stands; the stale chosen slot is F0's | Sonnet | |
| C5 | **Go to a date, and keys on the screen** | as the calendar review, **plus** every menu showing its items' keys, the card's foot naming a focused line's keys | **changes**: grows by "Across the flow" C | Opus | |
| E5b | **The new card and its ghost** | as planned (the placeholder dragged and resized, past midnight, Preferences' samples), **plus** the title it will get under the field, the opaque ghost, repeats in Repeat's names, the ghost saying what it overlaps | **changes**: grows; the calendar review's finding 11 folded in | Sonnet | |
| E4a | **The pane is the card** | the pane beside the grid with its widths (the sidebar folding from 1000 to 1360sp, an overlay under 1000, a full sheet under 600), the card while open, every "›", Edit…, More ▸ opening it at a group, sub-pages (Custom repeat, zone, a person), the scope first, one change per visit, Delete at its foot, Day showing it by default (calendar review 8); **the full form and Details… removed** (`form.rs` goes), the new card a sheet under 600sp | **changes**: the form goes rather than lives beside it | Opus | question 2, F1 |
| F2 | **Mail with Undo** | invitation, update, cancellation and answer mails held for the account's Undo Send delay (Proton's hold where the SDK allows, else the store's), the alerts replaced by the foot, the bar and the toast; the series question as a popover on the tile; Remove from Calendar of a cancelled copy with no alert; a whole series' deletion undoable in the hold | new; absorbs the overhaul review's V7 alerts | Opus | question 1, F1 |
| E4b | **Inviting** | People in the pane as rows (answer, note, Optional, a menu, "you"), the add field, the card's people line editable in place, Add People and Add Proton Meet Link lines in the new card, the bar from the start as F2's hold, Join always on the card, the reply notification in calendar words | **changes**: the scope moved to E4a, the bar merged with F2, the card's in-place people added | Opus | E4a, F2 |
| E7 | **Answering** | "Going?" Yes, Maybe, No with a note (the SDK patch), what changed in an update, Mail's day strip shared into the Calendar's card, Maybe's mark on the grid, the Invitations popover's "Changed", the invitation notification with its answers, a cancelled copy's card | new | Opus | question 3, F2 |
| E6 | Busy times | as planned, drawn on E4b's rows and behind the event, the conflict line's rule shared | stands, last | Opus | the plan's features, E4b |

**Order.** F0 first (small, many files, no decisions). Then F1 alone (it touches the edit path everywhere). Then C1 on
F1's track, with C4 and C5 beside it (different files) and E5b beside them (`placeholder.rs`, `drag.rs`); C2 and C3
after C1, as the calendar review ordered; a beta after these, so the maintainer sees the grid and the live flow. Then
E4a; then F2; then E4b and E7 (E4b first if run on one track, they share the card's people line); E6 last.

## Sources

Read this session: Cera's `linux/cera/src/calendar/` (`answers.rs`, `edit.rs`, `popover.rs`, `mod.rs` for the toasts
and the alerts), `shared/cera-core/src/calendar/meet.rs` (the meeting left to Proton), DESIGN.md's Calendar window and
Go To's rules, PRINCIPLES.md 1 to 3, the overhaul, its review and the calendar review. Proton's web calendar:
`APP/components/events/RsvpSection.tsx` (the note with an answer), `APP/components/events/PopoverEventContent.tsx`
(the RSVP note shown), `APP/styles/_eventcell.scss` (no Maybe style). Everything said of Notion Calendar, Amie,
Fantastical, Apple's Calendar, Google Calendar, Linear and Raycast is the reviewer's knowledge, marked [Known], and was
not checked this session.
