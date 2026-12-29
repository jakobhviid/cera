# Review: the GNOME Calendar window's flicker, first look and robustness

Reviewed 2026-12-27 on `review/calendar-robustness` (develop's tip, c67e341). Review only: nothing was committed, and
nothing under `linux/cera/src/calendar/`, `shared/cera-calendar/` or `shared/cera-core/src/calendar*` was changed
(the timing probes used for the measurements were in a worktree only and were reverted).

The evidence is kept outside the repository, in the maintainer's `~/developer/Private/Default/review/cera/evidence/calendar-robustness/`:
frames cut from screen recordings of the GNOME VM (named below), the probe log (`probe-log.txt`), montages, the
probes as a patch (`probes.patch`) and the recording script (`rec.py`, `record.sh`). How it was recorded is in the
appendix. The fixes are made in the order of Part 4, except that its steps 6 to 8 (the first look) come first.

## Summary

The flicker is real and has one main cause, seen frame by frame on the VM: **every read rebuilds the whole grid, and
a rebuilt Day/Week grid paints one frame scrolled to midnight before it jumps back to the working day.** A read
happens on every navigation and on every store ring, and one change rings two or three times, so making, renaming,
undoing or a poll that brings a change each shows one to three jumps. Around it are smaller ones: on a step the
title changes before the grid (the old week stays under the new title until the read returns), a dragged event
disappears for about 0.8 s after the drop, a new event's popover first appears at the window's top left corner, the
header's view switcher slides 150 px sideways when the title's length changes, and the sidebar is empty for the
first half second.

The slow first look has three causes: everything is serial (the four kinds of Proton's event listing, each calendar,
each account), the window's own read waits for the per-calendar lock behind two background reads it starts at the
same moment (Invitations' half year and Go To's sixteen weeks), and nothing is fetched before the window opens.
Warm, the window shows events 0.78 s after it opens (0.52 s of it listing the calendars at Proton again); cold, a
week costs about 0.7 s per calendar in requests alone, so a first look with three calendars is estimated at 4 to 8
s. A start-up prefetch of the month around today, after Mail's first load, costs 2 requests per account and 6 per
shown calendar the first time (22 for the two lab accounts), 1 per shown calendar on later starts, and is what the
web calendar asks for when it is opened once.

### Top five findings

1. **F1** Every read rebuilds the grid and the new Day/Week grid paints one frame at 00:00, then jumps to 08:00 (or
   the kept scroll): a visible jump on every step, every ring, every change. `views.rs:565-574`, `mod.rs:1072-1076`.
2. **F2** One change or poll rings the store two or three times, each ring a full read, decrypt and rebuild (undoing
   a rename: three rebuilds in 0.6 s, three jumps). `mod.rs:721-747`, `edit.rs:148`, `calendar.rs` `kept_events`.
3. **P1** The window's first read waits behind Invitations' and Go To's fetches for the same calendar locks, and
   every request is serial (four kinds per range part, then each calendar, then each account): a cold first look of
   4 to 8 s. `mod.rs:707-714`, `calendar.rs:312-336`, `calendar.rs:532`.
4. **F3** On a step, the title and mini month change at once but the grid keeps the old week until the read returns
   (100 ms warm, seconds cold), then the new week paints at midnight first. `mod.rs:933-938`, `mod.rs:1009-1021`.
5. **R1** When the last account is signed out while the window is open, its followers keep polling the closed
   account, and the grid can never come back: the status page replaces the grid's holder and a sign-in never tells
   the Calendar window. `mod.rs:650-657`, `application.rs:131`, `model.rs:167`.

### The order to fix them in

1. Paint once, in place (F1, F3, F5, F6, F7, F8): keep the view's page and update its children; seed the scroll
   before the first paint; header centred strictly; sidebar filled at once. Window code only, no requests.
2. One read per change (F2, F4): coalesce rings, keep the drag's ghost until the change shows, invitations read
   less often.
3. The window's read first and in parallel (P1, P2): sequence the background reads after the visible one, fetch the
   four kinds and the calendars at once, keep unlocked calendar keys, keep the last list of calendars.
4. The start-up prefetch (P3), with its request-budget test.
5. The robustness fixes (R1 to R10), the sign-out ones first.

Details, evidence, risks and tests for each follow.

---

## Part 1: The flicker

All timings from the probes on the VM (2 vCPU, debug build, two lab accounts, three calendars, few events), and all
frames from GNOME Shell's screencast at 60 fps (a frame is recorded on each repaint, so each distinct frame below is
one the person saw).

### F1. A rebuilt time grid paints one frame at midnight (the main flicker)

**Evidence.** `step-3-new-week-at-midnight.png` (a step to the next week: the grid at 01:00 to 13:00 for one
frame), `undo-2-rebuilt-at-midnight.png` and `undo-4-midnight-again.png` (undoing a rename and a make: the grid
jumps to midnight and back three times and then twice; `undo-montage.png` shows the sequence). The probe log shows
it on every rebuild without exception, also when the scroll was kept (`keep=Some(384.0)`):

```
render view=Week items=2 buttons=2 keep=Some(384.0) build_us=777
frame 1 after render: scroll value=0 page=0
frame 2 after render: scroll value=0 page=655      <- painted at 00:00
frame 3 after render: scroll value=384 page=655    <- 08:00, where it should be
```

**Cause.** `render` (`mod.rs:1045`) builds a new widget tree for every read (`views::build`) and swaps it in
(`host.set_child`, `mod.rs:1076`). The new `ScrolledWindow` starts at 0; its place is set by a tick callback
(`views.rs:565-574`), and a tick callback runs before the frame's layout: on the first frame the adjustment has no
page size yet, so it waits, the frame is laid out and painted at 0, and the value is set on the next frame. The same
pattern places Agenda's scroll (`views.rs:816-829`), Year's (`year.rs:49`) and the popover of an event just made
(`mod.rs:1100`, finding F6).

**Fix.** Stop rebuilding what has not changed, and never paint before the scroll is set:
- **Keep the view's page while the view and its kind stay the same.** `Built` becomes long-lived: for Day and Week
  the head, all-day row, separator and scrolled grid are made once per view kind; a new period or new items call
  `Canvas::set_children` (it already replaces children in place) with new buttons and placements, and update the
  heads' labels and the draw closure's `today_index` and `first_minute`. The `ScrolledWindow`, its adjustment and
  the focus stay. Month the same with its canvas; Agenda keeps its `ScrolledWindow` and replaces the list inside.
  A change of view kind (Week to Month) still builds anew.
- **Reuse event buttons by key** (`Item::key`) where the item is unchanged (same title, time, colour, flags):
  keep a `HashMap<String, (Item fingerprint, gtk::Button)>`, re-place it, make only the new ones. This keeps hover
  and focus on the button the person is on, and cuts the work of a ring to almost nothing.
- **Where a new scrolled grid is made** (first show, view switch), set its value when the adjustment gets its
  size, not on a tick: connect once to the adjustment's `changed` signal (emitted during allocation, before the
  paint) and set the value there, then disconnect. That removes the midnight frame for the cases that still build.
- GNOME Calendar keeps the hour scroll across weeks; with the page kept, a step to the next week keeps it too
  (today it resets to 08:00 or an hour before now, `views.rs:556-563`; keep that only for the first show and Today).

**Risk.** Medium: `views.rs` is the largest change of the plan. The `Built` API used by `drag.rs` (`hit`, `rect`,
`event_at`, `is_ground`, `reveal`) stays the same; the areas' `period` must be updated with the period. Focus code
in `render` (`mod.rs:1074-1086`) gets simpler (the widget it focused is still there). Accessibility: buttons kept
keep their accessible names; update the label when the item changed. Test: a GTK test that renders a week, calls
`render` again with the same items and checks the same `gtk::ScrolledWindow` and button objects are kept and the
adjustment's value is unchanged; on the VM, a recording of a step and an undo shows no frame at midnight.

### F2. One change rings the store two or three times, each ring a whole read and rebuild

**Evidence.** Probe log, making an event by a drag (gen 8 to 14): seven reads and four Invitations reads in 3.5 s;
undoing a rename (gen 15 to 17): three reads and three rebuilds in 0.6 s; a poll that brought an event made
elsewhere (gen 20, 21): two reads and two rebuilds 0.4 s apart. Each rebuild is a midnight jump (F1).

**Causes.**
- The watch rings on every write to `cera_calendar_events` (`poll.rs:86-115`), table-wide, whatever changed. A change
  writes it two or three times: `edit::ahead` (Cera's change before Proton answers), Proton's answer replacing it,
  and for a poll, `keep_times` from the change log then `keep_event` when the next read fetches the event by itself
  (`calendar.rs`, `kept_events`: a row kept only by its times is fetched and written during the read).
- The window's debounce (`mod.rs:737-744`) is a leading timer: the first ring schedules a read 400 ms later and
  later rings in between are dropped, so a ring that comes after the read started schedules another.
- `edit::run` reads again explicitly after each change (`edit.rs:148`, `153`, `200`, `513`; `answers.rs:72`), on top
  of the rings that change caused.
- `keep_range` upserts every event of a range fetched again, so re-fetching an unchanged range rings too.
- Every ring also runs `invitations::read` (`mod.rs:743`), which reads and decrypts half a year of the person's own
  calendars.

**Fix.**
- With F1 in place a ring costs little to paint; still, read once per burst: make the debounce trailing (restart the
  400 ms timer on each ring, cap at 1.5 s from the first so a stream of rings cannot starve it), and drop the
  explicit `window.read()` after a change where the change's own rings bring it (keep it after a refusal, which
  may write nothing).
- A read that fetches a row "known only by its times" should not make the window read again: in the core, fetch
  those events after a poll, not during the next read (`poll_calendar` knows which IDs it kept by times; fetching
  them there, for the calendars shown, is the same request a moment earlier, and the window's read then writes
  nothing). Then a poll rings once.
- `keep_range`: write a row only when its `ModifyTime` or raw differs (`ON CONFLICT ... DO UPDATE ... WHERE
  modified <> excluded.modified OR raw <> excluded.raw`), so a fetch that brings nothing new does not ring.
- Invitations: read them on a ring at most every 10 s (trailing), and at once only after an answer (the answer
  path already reads). See also P2 (cached decryption), which makes every read cheap.

**Risk.** Low for the window's debounce and the explicit reads (keep a test that an undo still shows at once: the
undo's write rings). Medium for moving the by-itself fetch into the poll: a change for a calendar not shown would
fetch an event no view reads; fetch only for calendars a window shows (the follower knows them), and keep the
read's fetch as the fallback. Requests: none more (the same fetch, earlier); the guard tests
(`a_reader_that_reads_on_every_store_write_asks_nothing_more`) stay green; add one that a poll bringing one changed
event rings the watch once.

### F3. On a step the title changes before the grid

**Evidence.** `step-2-new-title-old-week.png`: the header says "Week 2, January 2027" and the mini month marks the
10th, while the grid still shows Sun 3 to Sat 9 with Friday 8's event; the next frame is the new week at midnight
(F1), the one after it the settled week (`step-montage.png`). Warm this lasts one read, 93 to 115 ms; cold it lasts
the fetch, seconds, with no sign that anything is loading.

**Cause.** `read` (`mod.rs:933-938`) sets the mini month and the header at once, then reads in the background and
renders only when the read returns (`mod.rs:1009-1021`).

**Fix.** Paint the new period at once from what the window already has, then let the read correct it:
- The read covers the period and the mini month's six weeks (`mod.rs:939-940`), so for any step inside the mini
  month the new week's items are already in `items`: render immediately from `items` filtered by `touches_period`
  (`mod.rs:1063`) and read in the background as today.
- For a period outside what `items` covers, render the new period's frame (day heads, the empty grid, the now-line)
  at once, and if the read has not returned after 300 ms show a small spinner in the header (not a page-sized
  "Opening…"); the old week's events are never shown under the new title.
- Keep `items`' covered range (`first..last` of the read) beside `items` so the window knows what it covers.

**Risk.** Low. Events made, changed or deleted moments ago may show as they were for one read (they are corrected
when it returns, without a jump, thanks to F1's in-place update).

### F4. A dragged event vanishes for about 0.8 s after the drop

**Evidence.** `make-1-ghost.png` (the drag's ghost, "New Event 14:00 to 15:00"), `make-2-event-gone.png` (the frame
after the release: nothing there), `make-3-still-gone-toast.png` (still nothing, the toast already says "Made"),
`make-5-settled.png` (the event, 0.8 s after the release). A move or resize does the same in reverse: the event
jumps back to where it was, then to where it was dropped.

**Cause.** `drag::end` clears the ghost at once (`drag.rs:434`); the event shows only after the change has been
read (`asking`), written ahead to the store, rung, waited for (400 ms), read and rendered.

**Fix.** Keep the ghost until the render that follows the change: `drag::end` marks the window "a drop is showing"
(the key or the new times), `render` clears the ghost when the items read hold the change (or the next render after
the change's write), with a 3 s fallback and on a refusal. For keyboard nudges (`edit::nudge`) the same mark lets the
button move at once.

**Risk.** Low. A refused change: the ghost goes with the refusal's toast, and the event shows where it was.

### F5. The header's view switcher slides sideways when the title's length changes

**Evidence.** `open-2-settled.png` ("Week 53, December 2026 and January 2027": Day/Week/Month/Year starts at x 830)
against `step-1-before.png` ("Week 1, January 2027": it starts at x 678); while "Opening…" it sat in the centre
(`open-1-empty-sidebar.png`). Each step across a month boundary moves it about 150 px.

**Cause.** The period label is packed at the start of the `AdwHeaderBar` (`mod.rs:368`) and the toggle group is its
title widget; libadwaita's default centring policy lets the title move off centre to make room.

**Fix.** `inner.header.set_centering_policy(adw::CenteringPolicy::Strict)`, and give the period label
`ellipsize(End)` (it has it) with `max_width_chars` so a long title ellipsizes rather than overlap; or move the
period into a fixed-width box. One line, no risk; check the folded layout (`fold`, title widget swapped) keeps its
own centring.

### F6. A new event's popover appears first at the window's top left

**Evidence.** `make-4-popover-at-edge.png`: the popover drawn at the window's corner, pointing at nothing, for one
frame before it moves to the event.

**Cause.** `render` opens it from a tick callback "once the view has its size" (`mod.rs:1100`), but a tick callback
runs before the first layout, so the button has no allocation yet and the popover is placed at 0,0.

**Fix.** In the callback, `if !button.is_mapped() || button.width() <= 0 { return Continue }` before showing; with
F1's kept page most opens will find the button already allocated.

**Risk.** None.

### F7. The sidebar and title are empty until the calendars are listed

**Evidence.** `open-1-empty-sidebar.png`: no month name, no days, no period title for the first 0.52 s; then
everything appears at once (`open-2-settled.png`).

**Cause.** `set_month` and `render_header` are first called from `read`, which runs only after `listed`.

**Fix.** Call `sidebar.set_month(...)` and `render_header(...)` at the end of `CalendarWindow::new` (they need no
data), and render the empty period frame (F3) instead of "Opening…".

**Risk.** None.

### F8. Smaller rebuilds that look like flicker

- **Month draws twice the first time and on every resize step** (probe: two "render view=Month" 15 ms apart).
  `MONTH_ROWS` starts at 3 and the canvas's `on_resized` asks for a full redraw when the room differs
  (`views.rs:732-741`); while a window is resized it rebuilds the month at each step. With F1 the resize only
  re-lays the canvas's children (`lay_out_weeks` with the new room, then `set_children`), no rebuild.
- **Agenda jumps back to today on every ring** (narrow windows): `agenda_view` always scrolls to today's heading
  (`views.rs:816-829`), and its scroll is never kept. Keep it as F1 keeps the hours.
- **The mini month's dots blank on a month change** until the read returns (`sidebar.rs:211-213`); with F3's
  immediate paint from `items` they can be set at once where covered.
- **`relist`** (a Preferences change) restarts the followers and rebuilds every sidebar row (`mod.rs:700-711`,
  `sidebar.rs:254-301`), and the new followers poll every calendar at once (a fresh `PollPlan`, `follow.rs:28`).
  Keep the followers when the calendars are the same, and the plan in the core (P3).

---

## Part 2: The first look

### Measured

| What | Time | Where |
|---|---|---|
| Window opened, store warm: `show` to `listed` | 517 ms | `GET /calendar/v1` and `/calendar/v1/user-settings` per account, the two accounts one after the other (`mod.rs:665-677`); the list is kept only five minutes (`calendar.rs:171`) |
| Then the first read (42 days, 3 calendars) | 257 ms | of which keys unlocked: 50, 29, 86 ms per calendar (`calendar.rs:401`) |
| Opened to events shown, warm | 0.78 s | probe log, t=0 to t=778 |
| A step to the next week, warm | 93 to 115 ms | each calendar 28 to 48 ms, of it 19 to 34 ms unlocking its keys |
| A cold week for one calendar (cera-dev on this machine, 2029-05-06) | 655 to 799 ms | the four kinds asked one after the other, ~165 to 200 ms each (`calendar.rs:532`) |
| The same week again | 30 to 75 ms | nothing asked; unlocking the keys is 29 to 60 ms of it |
| Requests a minute while working in the window (VM log) | at most 11 per account | event loop polls, 2 `PUT .../events/sync` for a make and rename, 1 `GET .../events/{id}` for the event made elsewhere; nothing near a limit |

The cold first look could not be measured on the VM without a new sign-in (the stores there are warm); it is
estimated from the measured request time. Fresh, with two accounts and three calendars, the window's read needs per
calendar the change log's start, the bootstrap and four kinds: six requests, ~1.1 s, three calendars one after the
other ~3.3 s, after 0.5 s of listing. At the same moment `listed` starts Invitations' half year (three parts of four
kinds, ~2.2 s per calendar) and Go To's sixteen weeks (`mod.rs:707-714`), which take the same per-calendar locks
(`RangeLocks`): where one of them takes a calendar's lock first, the window waits for its whole fetch. **4 to 8 s**,
consistent with "waited a long time". Each part's write also rings, and each ring makes a new read whose older one
is dropped when it returns (`mod.rs:1009`), so the first paint waits for the last of them.

### P1. The window's read waits, and nothing runs in parallel

**Fix.**
- **The visible read first.** In `listed`, start `invitations::read` and `goto::refresh` only once the first `read`
  has returned (a callback, or a flag `first_read_done` that `render` checks). Same requests, the window's first.
- **The four kinds at once,** as the web calendar does (`getPaginatedEvents.ts`: `Promise.all` over the four
  `QUERY_TYPES`): `events_between` joins the four kinds' page loops (`futures::future::try_join_all`). A cold part
  becomes one round trip (~200 ms) instead of four. Same requests.
- **Calendars and accounts at once.** `OpenAccount::period` reads its calendars one after another
  (`calendar.rs:318-333`) and the window reads the accounts one after another (`mod.rs:975-995`); each calendar has
  its own lock, so `join_all` over both is safe. Four kinds times three calendars is twelve requests at once at the
  very first look; if that seems too bursty for PRINCIPLES.md, 13, cap at four in flight per account (a semaphore
  in `OpenAccount`), which is what one web calendar tab does.
- **Do not drop a finished read nobody has painted over.** `read`'s completion drops an answer whose generation is
  old (`mod.rs:1009`); keep that for a period change, but when the newer read is for the same period and nothing has
  been painted yet, paint the older answer (F1 makes the later update seamless).

**Risk.** Low for the sequencing. The parallel kinds touch the core (`calendar.rs`, the other agent's area: do it
after its merge); the per-request guard counts are unchanged and the "same request" limit is unaffected. Tests:
`the_calendars_first_look_keeps_to_its_budget` unchanged (40); add a test with the fake answering slowly that the
four kinds overlap (the fake records arrival times).

### P2. Every read unlocks the keys and decrypts every event again

**Evidence.** Unlocking a calendar's keys is 19 to 86 ms on every read, per calendar (`unlock_ms` in the probe
log), more than everything else in a warm read together. Each ring also decrypts every event of the 42 days, and
Invitations decrypts half a year.

**Fix (core).** Keep each calendar's unlocked `Keys` in the `OpenAccount` (a map by calendar ID, beside
`RangeLocks`), dropped with `forget_bootstrap` (keys changed) and when the account closes. Keep each event's
decrypted parts in memory by (calendar, event ID, `ModifyTime`) with a size bound (an LRU of a few thousand events),
so a read after a ring decrypts only what changed. Proton's web calendar keeps both in memory the same way
(`calendarKeys` in its store; `eventsCache` with the decrypted components).

**Risk.** Medium: unlocked keys and decrypted text live in memory for the process's life rather than a read's. They
are in memory during every read already, and the web app holds the same; say so in ARCHITECTURE.md, "Calendar".
Flatpak impact: none. Warm reads would drop from ~100 to 250 ms to ~10 to 30 ms.

### P3. The start-up prefetch

**What.** Per open account, in the core (`OpenAccount::warm_calendar`, called by both platforms; PRINCIPLES.md, 6):

1. `calendars()` and `calendar_settings()`, kept as today.
2. For each calendar the window would show (`calendar::shown` from the platform's file, or Proton's `Display`), the
   mini month around today: `period(shown, mini_month(today).first, mini_month(today).last + 1 day)`, the exact
   range the window's first read asks (Week and Month of today, the mini month's dots). This brings in each
   calendar's bootstrap and change-log start as well, and leaves the decrypted events and unlocked keys in memory
   (P2), so the window's first read asks nothing and decrypts nothing.
3. On a later start, when the store already covers that range, a catch-up poll of each shown calendar's change log
   (one `modelevents/{since}` each), so the window opens on current data and its follower does not ring right
   after it opens.
4. Keep the poll times in the core: the `PollPlan` moves from the follower's task into `OpenAccount` (one per
   account), so the window's follower does not ask again what the prefetch asked seconds ago (today a new follower
   asks every calendar at once, `follow.rs:28`).

Not prefetched: Invitations' half year and Go To's sixteen weeks. The web calendar asks neither when it opens; the
window asks them after its own read (P1). If the maintainer wants the Invitations count without opening the window,
that is a separate decision (12 requests per calendar the first time).

**When.** After the accounts open and Mail's first page is listed (the Mail window says when its first list has
settled; with no Mail window, 10 s after the model opens), only when the account is online and the guard has
stopped nothing for it, one account and one calendar at a time, at low priority (one request in flight per account).
Skipped when the Calendar window is already open (its own read does it) and for an account signed in moments ago
until its first Mail load.

**How much** (request counts per account; n is the number of shown calendars):

| | First start on this computer | Later starts | The web calendar opened once, for comparison |
|---|---|---|---|
| List of calendars and settings | 2 | 2 (0 with the kept list below) | 2 |
| Per shown calendar | 6: change-log start 1, bootstrap 1, four kinds 4 | 1: the catch-up poll (+4 once a month when today's mini month reaches past what is kept) | 6: bootstrap, four kinds, its event loop's start |
| Lab account A (2 calendars) | 14 | 4 | 14 |
| Lab account B (1 calendar) | 8 | 3 | 8 |
| Both | **22 once** | **7 per start** | 22 per opening |

The window's first look after a prefetch then asks only what it asks beyond the month: Invitations' and Go To's
parts, as today. All within the guard's limits (the same request at most once; the total far under 1800 a minute)
and within PRINCIPLES.md, 13: the first prefetch is what one opening of the web calendar asks, and later ones fewer.

**Keep the list too.** The list and settings are kept five minutes in memory (`calendar.rs:171`), so every window
opening after that waits half a second for them. Keep the last list (and settings) in the account's store, show it
at once, and ask Proton again in the background when it is older than five minutes (the same requests as today,
off the window's path). Offline, the window then still shows the calendars and what the store holds (R3).

**Test (the request guard, `tests/core/guard.rs`).** `CALENDAR_WARMED: Budget { first: 2 + 6n, again: 2 + n }`
for two calendars (14, 4), and after a warm-up the window's first look at the month asks nothing
(`period` over the mini month: 0 requests), its Invitations and Go To reads ask only their parts.

**Flatpak impact.** None (in-process, the same session).

### What the first look becomes

| | Today | After P1 | After P1, P2, P3 and the kept list |
|---|---|---|---|
| Cold (first start, window opened at once) | 4 to 8 s (est.) | ~1 s (list 0.5 s, then change-log start, bootstrap and events each one round trip, the calendars together) | the same ~1 s if opened before the prefetch ran; 30 ms if after |
| Warm (later start) | 0.78 s | 0.6 s | ~30 ms (list from the store, keys and events from memory) |

---

## Part 3: Robustness

Each with what happens today (read from the code; the first measured on the VM where marked) and what should.

### R1. The last account is signed out while the window is open (important)

**Today.** `Model::closed` calls `calendar.show(model)` (`application.rs:131-140`). With no account left, `show` sets
the status page as the content (`mod.rs:650-657`) and returns: `stop_following` is not called, so each follower
keeps polling the closed account every 30 s (its `Arc<OpenAccount>` keeps it alive; whether those requests try to
refresh a revoked session at `/auth/`, which the guard does not count, should be checked); the watch tasks stay;
the sidebar still lists the closed account's calendars; the undo stack holds its changes. When an account is signed
in again, `Model::signed_in` tells only the Mail window (`sign_in.rs:111`, `model.rs:167-184`), and even when the
window is shown again, `render` puts the grid into `host`, which is no longer the content: the grid never returns
until the window is closed and opened.

**Should.** In the empty branch: `stop_following()`, clear `accounts`, `items`, `invitations`, the undo stack and the
sidebar's calendars. Hold the content in a `gtk::Stack` (pages "grid", "no accounts") and switch pages instead of
replacing `host`. `Model` calls its change callback on a sign-in too, so Calendar and Contacts re-list. Undo entries
of an account that closed are dropped (`edit::Undoable.account`).

### R2. One of two accounts signed out

**Today.** `show` re-lists the remaining account, followers restart (good), the closed account's items stay until
the read returns (fine). The undo stack still holds the closed account's changes: Ctrl+Z on one fails against Proton
with a toast; an open popover or form for its event fails on save.

**Should.** Drop that account's undo entries and close a popover or form showing its event, with a toast naming the
account.

### R3. Offline

**Today.** A read whose range the store holds whole works offline. A read that reaches past what is kept fails for
that calendar entirely (`kept_events` asks Proton for the gap and returns the error before reading the store), so
the calendar shows nothing for the whole period, though the store holds most of it, and every step and every ring
toasts "The calendars of ... could not be read". The window's list of calendars is asked of Proton when it opens
(kept only five minutes): offline, the whole account is left out of the window. When the line comes back, nothing
reads again until the next ring or step.

**Should.** On a fetch that fails as offline, read what the store holds for the range (`fetch: false`, as search
does) and return it with a "partial" mark; the window shows it with one quiet banner ("Offline: showing what this
computer has"), one toast at most per offline spell. Keep the last list of calendars (P3). Read again when the
account comes back online (the core already has an online signal for sending, `Sending::online`; give the calendar
window the same).

### R4. A calendar deleted at Proton, or one made elsewhere

**Today.** The window lists calendars only when it opens (or on `relist`), so a calendar deleted at Proton stays in
the sidebar and grid with its kept events until the window is reopened, and its follower asks its change log every
30 s, failing each time (logged). A calendar made in the web app never appears until the window is reopened. The
store keeps a deleted calendar's events for ever.

**Should.** When Proton refuses a calendar's change log or events as not existing (its "does not exist" codes),
forget the calendar's store (`store::forget_calendar`), forget the kept list, and ring a "calendars changed" watch
the window follows to re-list. Re-list when the kept list expires while the window is open (every five minutes, the
same request as today's opening). Proton's core event loop carries calendar changes, which the SDK does not pass on
(ARCHITECTURE.md, "Calendar"); worth a look later.

### R5. A very busy week

**Today.** Every event is a button with four or five widgets and two controllers, rebuilt on every ring (build time
0.6 to 1.6 ms for 1 to 6 events in a debug build; a week with 200 events would take tens of ms on the main thread
per ring). Week's all-day row has no limit (`view.rs:270`, `usize::MAX` rows): fifteen all-day events push the time
grid down by 360 px with no way to fold them. The time grid's columns have no limit: twelve overlapping events in a
day column make buttons a few pixels wide (`views.rs:476-480`), unreadable and untargetable.

**Should.** F1's reuse of buttons by key removes the rebuild cost. Cap the all-day row at three rows with "N more"
(as Month does, `lay_out_day_row` already supports `visible_rows`), opening the day. Cap the time grid's columns
(four, as GNOME Calendar does in practice) with a "+N" button in the last column that opens the day. A layout test
in `cera-calendar` for both caps.

### R6. Events with odd times

**Today.** Handled by the core: a zero-length event gets 15 minutes (`MIN_DURATION`), a timed event over days goes
to the all-day row (`over_days`), floating times read in the person's zone, DST gaps by jiff. Two edges:
the window's zone is read once when the window opens (`mod.rs:230`): a zone change while it is open shows events in
the old zone until it is reopened; and the minute timer redraws the whole view at midnight (`mod.rs:445-447`), a
rebuild (F1 makes it an update).

**Should.** Follow the system's zone (GNOME's `org.gnome.desktop.datetime` or the timedate1 property) and re-read on
a change. Otherwise no change needed; a unit test in `cera-calendar::view` for an event at 02:30 on the spring-forward
day and one ending exactly at midnight would pin today's behaviour.

### R7. A slow Proton

**Today.** A read waits as long as the request does, with the old week under the new title (F3) and no sign of
loading. Stepping quickly through cold weeks queues a read per step behind the calendar's lock; each fetches its
own range though only the last is wanted, and the last one paints only after all of them (ten quick steps into
cold months: ~40 requests per calendar, the last week shown after all of them).

**Should.** F3's immediate frame and spinner. Superseded reads give way: the window passes its generation to the
core as a "still wanted" check (an `Arc<AtomicU64>` and the read's number), and `kept_events` checks it before each
part it fetches (never in the middle of a store write), returning "superseded" without asking. A step's read then
asks only for the weeks the person stops on.

### R8. Two reads racing

**Today.** Answers come back in order of their reads' ends; older ones are dropped by generation (correct for a
period change). The "renamed" handling (an ID of Cera's own replaced by Proton's) is applied before the generation
check, so it is never lost (good). Starvation is possible while rings keep coming faster than a read takes (a cold
multi-part fetch rings at each part, each ring dropping the read before it).

**Should.** P1's "paint an older answer for the same period" and F2's trailing debounce.

### R9. The window closed while reads or changes are on their way

**Today.** `tasks::run` completions hold a strong `CalendarWindow`, so a closed window is kept until they finish and
then rendered into, harmlessly; followers and watches stop on close (`mod.rs:295-299`). A change queued (`edit`'s
queue) still goes to Proton, which is right.

**Should.** Nothing needed; optionally hold a weak reference in the completions.

### R10. The guard stopping a kind of request

**Today.** The toast names the account; the window's next reads fail for that kind with `Problem::Stopped`, toasting
on every step and ring.

**Should.** One toast per stop (the guard's own), and the window reads from the store (`fetch: false`, as R3) while
a stop lasts.

---

## Part 4: The plan, in order

Each step is a commit of its own on develop, with its doc change (ARCHITECTURE.md, "Calendar" and "Using the SDK";
DESIGN.md where behaviour changes; docs/parity.md for the Mac's row where the core changes what both see) and the
green gate.

| # | Change | Where | Findings | Requests | Risk |
|---|---|---|---|---|---|
| 1 | Header strictly centred; sidebar and title filled at once; popover waits for its button's allocation | `mod.rs`, `sidebar.rs` | F5, F6, F7 | none | none |
| 2 | Views kept and updated in place: one `Built` per view kind, buttons reused by key, scroll set on the adjustment's `changed`, Agenda's scroll kept, Month re-laid on resize without a rebuild | `views.rs`, `canvas.rs`, `year.rs`, `mod.rs` | F1, F8 | none | medium |
| 3 | A step paints at once from `items` (or the empty frame and a spinner after 300 ms) | `mod.rs` | F3 | none | low |
| 4 | Trailing debounce capped at 1.5 s; no explicit re-read after a change; Invitations on a ring at most every 10 s; the drag's ghost kept until the change shows | `mod.rs`, `edit.rs`, `drag.rs`, `invitations.rs` | F2, F4 | none | low |
| 5 | Sign-out and sign-in: a content stack, followers stopped, the model told of sign-ins, undo entries of closed accounts dropped | `mod.rs`, `model.rs`, `application.rs`, `sign_in.rs` | R1, R2 | fewer (no polls of a closed account) | low |
| 6 | The visible read first, Invitations and Go To after it; an older answer for the same period painted | `mod.rs` | P1, R8 | none | low |
| 7 | Core: the four kinds at once, calendars at once (at most four in flight per account) | `calendar.rs` | P1 | none | low |
| 8 | Core: unlocked keys and decrypted events kept in memory | `calendar.rs` | P2 | none | medium |
| 9 | Core: a poll fetches the events it keeps by times for shown calendars; `keep_range` writes only what changed | `calendar.rs`, `store.rs`, `poll.rs` | F2 | none (earlier, not more) | medium |
| 10 | Core: the kept list in the store, refreshed in the background; the poll plan per account | `calendar.rs`, `follow.rs`, `poll.rs` | P3, F8 | none | low |
| 11 | Core and app: the start-up prefetch, with `CALENDAR_WARMED` in `guard.rs` | `calendar.rs` (or `calendar/warm.rs`), `application.rs`, the Mac's start-up | P3 | 22 once for the lab, 7 a start | low |
| 12 | Offline and stops: what the store holds, one banner, re-read when online | `calendar.rs`, `mod.rs` | R3, R10 | fewer | medium |
| 13 | Deleted and new calendars: forget on "does not exist", re-list on expiry | `calendar.rs`, `poll.rs`, `mod.rs` | R4 | 1 list per 5 min while open | low |
| 14 | Busy weeks: all-day row capped at three, time-grid columns at four, "+N" | `cera-calendar::view`, `views.rs` | R5 | none | low |
| 15 | Superseded reads give way before each part; the zone followed | `calendar.rs`, `mod.rs` | R7, R6 | fewer | low |

Steps 1 to 6 are window code only and fix what the maintainer saw; 7 to 15 need the core (after the other agent's
calendar work is merged). Step 2 is the largest and the one that removes the flicker; it should be checked on the
VM with a recording (appendix) of a step, a view switch, a make and undo, and a poll landing, each showing no frame
at midnight and one paint per change.

---

## Appendix: how this was measured

- **Probes.** `probes.patch`: `eprintln!` lines tagged `CALPROBE` in `read` (start, done,
  dropped, with its time), `render` (items, buttons, build time, and the time grid's scroll on the first four frames
  after a rebuild), the watch's rings, `show`, `listed`, `invitations::read`, `goto::refresh`, and in the core's
  `occurrences_as` (time in `kept_events`, in unlocking, in all). Not for committing.
- **Screen recording on the VM.** GNOME Shell's `org.gnome.Shell.Screencast` works in the headless session, but it
  stops when the caller leaves the bus, so a plain `gdbus call` records nothing; a small Python script holding the
  connection (`rec.py`) records at 60 fps, one frame per repaint. `record.sh` starts it, runs an
  action, pulls the WebM and splits it with ffmpeg (`-fps_mode passthrough`). Quick screenshot bursts with
  `org.gnome.Shell.Screenshot` in a loop inside the VM run about 30 ms apart, too slow for one-frame flashes.
- **VM notes.** The debug build keeps its own store and log (`~/.cache/cera-dev-build/`), not the released
  build's. The VM's scripts need `EREBUS_DIR` when the worktree is not next to `erebus`. Synthetic clicks on the
  header's arrows were dropped twice; `input.sh combo Alt_L Right` (Next) and `combo Control_L 3` (Month) were
  reliable.
- **Lab accounts.** One event made in the window a month ahead (26 January 2027, renamed "Cera lab test") and undone;
  one "Cera lab test" made with `cera-dev` on 27 January 2027 for the poll check and deleted. The week of 24 January
  was checked empty of both afterwards. Request counts stayed at 11 a minute or fewer per account throughout; nothing
  near a guard limit. The VM was stopped afterwards (no one else was using it).
