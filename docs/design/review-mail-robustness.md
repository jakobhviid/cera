# Review: the GNOME Mail window's flicker, first look and robustness

Reviewed 2026-12-27 on develop's tip (d6641cc). Review only: nothing in the repository was changed or committed. The
window code read is `linux/cera/src/mail_window.rs`, `message_list.rs`, `conversation.rs`, `body_view.rs`,
`sidebar.rs`, `triage.rs`, `model.rs`, `application.rs`; the core's `views/` (`live.rs`, `feed.rs`, `diff.rs`,
`shape.rs`, `merged.rs`), `threads.rs`, `bodies.rs`, `places.rs`, `actions.rs`, `senders.rs`; the SDK's conversation,
body, prefetch and attachment-cache code under `third_party/proton-sdk/`; and `tests/core/guard.rs`.

The evidence is outside the repository, in `~/developer/Private/Default/review/cera/evidence/mail-evidence/`: screenshots from Erebus's
GNOME VM (named below; they show the lab accounts' addresses, so they stay out of the repository). The VM run used a
debug build of d6641cc, both lab accounts, Preferences' Mark as Read "at once". The lab mail was put back as found
(23 unread, the Inbox's sort back to the default, nothing moved, no draft made) and the VM stopped.

## Summary

The Mail window is already in better shape than Calendar was: the list applies diffs by key and changes rows in
place (`RowObject`), the conversation pane is not reloaded when a row's flags change, nothing re-renders on a timer,
and a warm start shows the merged Inbox within about 1.4 s of launch. The problems are in what happens around the
edges of a change.

**The main one, seen on the VM: when the row being read moves in the list, its selection is lost and the reading
pane clears to "No Message Selected".** A row moves when a new message arrives in the conversation (in date order it
goes to the top), when it is read under Unread First, when a sent reply lifts it in Sent or All Mail. The diff treats
a moved row as removed and inserted, GTK's selection forgets it, and the list tells the window "nothing selected". On a
narrow window it also jumps back to the list, and an inline reply being typed there loses the view and the focus.

Around it: every change of accounts (one signed out, one signed in) rebuilds the whole window, list and conversation
included; the sidebar replaces all its rows on every count change; the list and each conversation show a "Loading…"
spinner page for a frame or more even when the store answers at once; a body appears only after WebKit has loaded and
measured it, then may jump again at 300 ms and 1.5 s.

On robustness, the conversation pane is a one-shot read: it never shows a message that arrives while it is open, and
says nothing when its conversation is deleted elsewhere (the pane just empties). Offline, a list that failed to load a
page stops asking until something else changes it, and errors from a conversation or body that is not on this computer
come in the SDK's words with no way to try again. A body that crashes WebKit's process on the CPU stays blank with no
word. Undo has no time limit and restores the labels from the time of the move whatever happened since.

On requests: Mail keeps to the rule by design (windows read the store; the scrollers and the SDK's queue fetch), but
three flows the lab accounts actually use have no budget test: conversation mode's listing (the SDK prefetches each
listed conversation and its focused body, with that body's inline pictures), a conversation opened, and a body with
inline pictures. **On the VM, opening the same Proton newsletter fetched its 15 inline pictures from Proton again in
each run** (eight runs in the VM's logs show "15 GET /mail/v4/attachments/{id}"), though the files are on disk; and
the SDK writes every account's decrypted attachments into one folder keyed by each account's own local IDs, so two
accounts can overwrite each other's files. That needs a look before anything else in the SDK area.

### Top five findings

1. **R1/F1** The row being read moves (a new message in its conversation, read under Unread First, a reply sent in
   Sent): its selection is lost and the pane clears, on a narrow window back to the list, an inline reply losing its
   view. Seen on the VM (`move-1-opened.png` to `move-4-settled.png`). `diff.rs:107-145` (a move is a remove and an
   insert), `message_list.rs:539-559`, `message_list.rs:220-222`, `mail_window.rs:1007-1016`.
2. **R13** Inline pictures fetched from Proton again each run (seen: 15 requests per opening of one newsletter, in each
   of eight runs), and the SDK's attachment cache is one folder for every account, keyed by per-account local IDs
   (`{cache}/mail/attachments/{local id}/{name}`). `mail-common/src/models/attachment_cache.rs:330-352`,
   `context.rs:910`.
3. **F2/R3** Any change of accounts rebuilds the whole window: sign-out of one of two accounts, a sign-in, Proton's
   conversation mode changing. The place shown falls back to the Inbox, the list reloads, the conversation goes; the
   closed account's undo entries, inline replies and composers stay. `mail_window.rs:1351-1369`, `application.rs:128-145`.
4. **R5** The conversation pane never follows its conversation: a message arriving while it is open is not shown, one
   deleted elsewhere stays, and a conversation deleted elsewhere just empties the pane (or, opened after, says "no
   thread 123"). `conversation.rs:96-144`, `threads.rs:83`.
5. **R4** Offline and back: a page ask that fails marks the account complete and stalled, so the list does not go on
   loading when the line returns; a conversation or body not on this computer fails in the SDK's words ("No
   connection") with no Try Again and no retry when online. `live.rs:259-266`, `live.rs:280-283`,
   `conversation.rs:134-142`, `conversation.rs:463-473`.

### The order to fix them in

1. Keep the selection through a move (R1): window code, no requests.
2. The attachment cache: find why pictures are fetched again each run, and give each account its own folder (R13).
3. Accounts changing without a rebuild; drop what belonged to a closed account (F2, R2, R3).
4. Paint once: no spinner flash, sidebar counts in place, bodies placed without jumps (F3 to F6).
5. The conversation follows its thread, and says when it is gone (R5, R6).
6. Offline and the guard: un-stall when online, errors in words with Try Again (R4, R11).
7. Long threads and broken bodies (R7, R9, R10, P4).
8. Undo bounded and honest (R12).
9. Stored lists that scale (P5).
10. The missing budget tests (Part 5).
11. The warm set, if the maintainer approves it (Part 3, a proposal).

Details, evidence, risks and tests for each follow.

---

## Part 1: The flicker

### F1. The row being read moves: its selection is lost and the pane clears (the main one)

This is a robustness finding as much as a flicker one; it is R1 too.

**Evidence.** On the VM, the Inbox sorted Unread First (a stored, Cera-sorted list), Mark as Read "at once":
`move-1-opened.png` is the first screenshot after a click on the top unread conversation: it opened (head shown, the
Inbox's count already 22), the row still bold. `move-2.png`, the next screenshot, under a second later: the row has moved down below the unread
ones, nothing is selected, the pane says "No Message Selected", and the keyboard's focus is on a different
conversation (the row now at the top). `move-4-settled.png`: the same, settled.

**Cause.** The feed's diff keeps the longest run of rows that stayed in order (`diff::splices`, `diff.rs:24-62`); a row
that moved is outside it, so `changes` reports it removed (old place) and inserted (new place) (`diff.rs:107-145`).
`replacements` pairs only rows that one list lacks, so a moved row is never paired. `apply` then removes the old
`RowObject` and inserts a new one (`message_list.rs:539-549`). `gtk::MultiSelection` follows items through
`items-changed`, so the removed item's selection goes with it and the new one is not selected. The list then sees the
selected keys differ from what it last told (`message_list.rs:220-222`) and tells the window `[]`; `chosen([])`
clears the pane and, on a collapsed split view, shows the list (`mail_window.rs:1007-1016`).

The same happens whenever the row being read moves:
- a new message arrives in it while it is shown (in date order a conversation goes to the top unless it is there);
- it is read under Unread First, or marked unread there;
- a reply is sent from it in Sent or All Mail (the conversation's time in that place changes);
- under any Cera sort (Sender, Subject, Size) a change that alters its key.

With an inline reply being typed, the reply's widget leaves the screen with the conversation (it is kept in
`replies`, `mail_window.rs:1522`, and comes back when the conversation is opened again), and the text field loses the
focus mid-word. With "Unread Only" (Proton's filter), whether a row read leaves the list depends on the SDK's unread
scroller; if it does, the same clearing follows at once on every opening.

**Fix (window code only).** Keep a moved row's identity:
- In `apply`, before removing, note the keys selected (`told`). After applying, for each told key that is still in the
  store, select it again (`select_item(at, false)` for each), with a flag set so `tell` does not report the
  transient change; then `tell_after` finds the keys equal to what it told and says nothing. The conversation stays,
  the pane is untouched, the focus moves with the row (`scroll_to(at, FOCUS)` only if the list had the focus, as
  `select_at` does).
- Better still, reuse the object: in `apply`, keep the removed `RowObject`s by key and, when an insertion's key is
  among them, insert that same object (`object.set(row)`), so GTK's focus and any open row menu follow it. Both are
  cheap; the first is enough to fix what the person sees.
- The core could report moves explicitly (`Changes::moved: Vec<(old, new)>`), which the Mac's list would use too
  (`NSTableView.moveRow`); not needed for this fix.

**Risk.** Low. The triage `Follow` (`message_list.rs:516-536`) still runs after; it selects the next row only once the
rows leaving are gone, so a moved (not leaving) row does not confuse it. Test: a GTK test in `message_list.rs` that
selects row 3, applies a `Taken` moving it to 0 (removed `[3]`, inserted `[0]`), and asserts the selection is that key
and `chosen` was not told `[]`. On the VM: repeat the Unread First check above.

### F2. A change of accounts rebuilds the whole window

**Evidence (code).** `Model::closed` and a sign-in call the model's change callback, which calls
`MailWindow::show(model)` (`application.rs:128-145`, `sign_in.rs:111-119`); `reload()` does too when Proton's
conversation mode changes (`mail_window.rs:1334-1339`). `show` stops the followers, drops the list, makes a new
`Sidebar` and calls `set_split`, which makes every pane and header bar anew (`mail_window.rs:1351-1369`,
`1648-1848`).

**What the person sees.** With two accounts, when Proton signs one out: the window blinks to its "Loading…" panes,
the place shown is lost (a new sidebar has no current row, so `first_place` picks the Inbox,
`sidebar.rs:220-233`), the list reloads from its top, the conversation goes even if it belongs to the account still
open, the search field and any search results go, an open filter popover or row menu closes. The same on every sign-in.

**Fix.** Split `show` in two: the first showing (and the move between no accounts and some) builds; a change of the
open accounts with some still open updates in place:
- keep the sidebar, call `sidebar.show` with the new accounts (it keeps `current` when found);
- keep the list when every place it shows is of an account still open; otherwise reopen it on the same sidebar key;
- keep the conversation when its account is still open (`showing.0` is an index into `opened`: remap it by user ID);
- add or remove the banner for accounts that must sign in again.

See R2 and R3 for what to drop of a closed account.

**Risk.** Medium: `opened` indices are used across the window (`Selected.places`, `showing`, `draft`, list
accounts); a remap by user ID must reach all of them. Rebuild when unsure (the current behaviour) rather than keep a
stale index. Test: on the VM, sign the second lab account in and out with a conversation of the first shown.

### F3. The sidebar replaces all its rows on every count change

**Evidence (code).** Each ring of an account's places (`watch_places`, a write to any label's counters: each message
read or unread, each new message, each move) makes the window read every account's places one after another and
call `sidebar.show`, which splices every row of the tree's root (`sidebar.rs:199`) and re-expands what was open
(`sidebar.rs:202-218`). A burst is drained only of what has already arrived (`mail_window.rs:1400-1402`), so marking
fifty rows read rings and re-splices several times.

**What the person sees.** A sidebar row under the pointer loses its hover, a focused sidebar row loses the keyboard's
focus, a context menu open on a sidebar row closes, a screen reader re-announces the list, and a scrolled sidebar
(many folders) can jump. Each count change in Mail is such a change.

**Fix.** The same pattern as the message list: entries keyed by `Entry.key`, a `glib::Object` per entry that changes
in place and emits `changed` (title, count, colour), and a diff of the tree's children by key (`cera_core::views::diff`
is generic) where places are added, removed or renamed. A trailing debounce of 150 ms on the rings, so a burst reads
once.

**Risk.** Low to medium (the tree model's children are made per row by `TreeListModel`'s function; changing an
entry's children needs their store kept per key). Test: a GTK test that shows places, shows them again with one count
changed, and checks the same row object is kept and its count changed.

### F4. A "Loading…" spinner page flashes on every list and every conversation opened

**Evidence (code).** `MessageList::new` starts on its "loading" page (`message_list.rs:155-158`) and switches to the
list only after the core's views open and the first wake is taken (`message_list.rs:170-236`).
`ConversationView::new` starts on its "loading" page (`conversation.rs:49-50`, `69`) until `thread` returns. From a warm
store both take tens of milliseconds, so each list opened (a place chosen, a filter changed, `relist`) and each
conversation opened shows a big spinner for one to a few frames, then the content. The filter change in particular
rebuilds the whole list (`reshape`, `mail_window.rs:521-526`) and empties the conversation pane (`put_list` calls
`clear_reading`, `mail_window.rs:908`), even when the conversation shown is still in the reshaped list.

**Fix.**
- Show the list's page at once, empty, and switch to the spinner only if nothing has come after 300 ms; the same for the
  conversation (the empty column at once, the spinner after 300 ms).
- On a reshape or relist of the same sidebar key, keep the conversation shown if its row is in the new list's first
  answer (re-select it when the first wake brings it, through the same path as F1).
- Keep the list's scroll on a relist (Show Sender Images changed) by re-selecting and scrolling to the row selected.

**Risk.** None for the delays; low for keeping the conversation.

### F5. A body appears after it is loaded and measured, then may jump twice more

**Evidence.** `move-1-opened.png`: the message's head shown, its body not yet there (the card ends under the head);
opened again later, its body was there in a screenshot 1.5 s after the click (that screenshot was not kept). In code: the body's
holder is exactly as tall as `height_request`, which is 0 until `measure` has run JavaScript in the page after
`LoadEvent::Finished` (`body_view.rs:255-269`, `358-365`); it measures again at 300 ms and 1500 ms for late pictures,
each able to change the height and push down what follows. The first body of a run also waits for the content
filter to compile (`body_view.rs:116-162`) and for a web process to start. `scroll_to` for oldest-first conversations
places the target card at 0 ms and again at 600 ms (`conversation.rs:186-202`).

**Fix.**
- Give the holder a starting height: the body's last measured height for this message (kept in memory by message ID
  for the process), or else a guess from the HTML's length, capped at the view's height; the measure then corrects it
  once. Most re-openings then paint at the right height at once.
- Re-measure at 300 and 1500 ms only when the page had pictures still loading (`cid:` or `proton-https:` in the HTML);
  a text body is measured once.
- Compile the content filter at start-up, not on the first body (`shared()` is lazy, `body_view.rs:62-82`): call it
  when the Mail window is built.

**Risk.** Low. Test: on the VM, open the same conversation twice and record (the calendar review's `rec.py`); the
second opening should paint the body in its final height.

### F6. Smaller ones

- **The list jumps to its top when rows arrive while it is at the top** (`message_list.rs:213-218`): wanted, but the
  check is "value ≤ 0", so a list scrolled by one pixel stays, and a list at the top with the keyboard's focus on row
  five keeps the focus off-screen. Fine as it is; noted for the Mac's parity.
- **Each Go To opening re-reads every account's contacts** (`mail_window.rs:562`, `751-770`): store only, no request,
  but on a big address book it is a full read on each Ctrl+K; read once and on the contacts' watch.
- **The header bars do not change width:** the conversation's title is the header's title widget and the buttons are
  packed at the start and end, so they stay put as the subject changes; checked on the VM.

---

## Part 2: The first look

### What a start shows, and what waits on what

1. `MailWindow::new` shows "Opening…" at once (`mail_window.rs:254`).
2. `Model::open`: the core opens (keyring, store), then **each kept account is opened one after another**
   (`model.rs:63`). Opening a kept session asks Proton nothing (`ACCOUNT_OPENED.again` is 0).
3. `show`: the sidebar and a "Loading…" list pane; `follow_places` reads every account's places from the store, the
   sidebar fills and its first place opens.
4. `MessageList::new` opens **each account's view one after another** (`message_list.rs:173-182`), then the merged
   feed; its first wake paints the rows.
5. The merged list shows a row only once no account could still bring one before it (ARCHITECTURE.md, "Mail"), so
   **the first look waits for the slowest account's first page**.
6. In the background at the same time: the event loop's first poll per account, the SDK's prefetch of every listed
   conversation that lacks its messages (two requests each, with the focused body's inline pictures), backward sync
   of All Mail's metadata (200 at a time), and the sender pictures of the rows drawn.

**Measured warm on the VM** (both accounts, debug build, the stores full): the core's log starts at t=0, account A's
context is ready at 0.19 s, account B's at 0.26 s (opened after A, 60 to 70 ms each), the two Inbox scrollers are made
at 0.30 s and 0.31 s, and the merged Inbox was on screen in the first screenshot, 1.4 s after the launch command
(`start-1.png`; the screenshot's own time is most of that). Warm, the first look is good.

**Cold (first sign-in) was not measured** (it needs a new sign-in on the VM, which brings Proton's rate limits; the
stores there are warm). From the code: sign-in, then `open_one(..., just_signed_in)` with the SDK's login set-up
(`ACCOUNT_OPENED.first`: 28 requests on the fake), then each Inbox's first page. The window shows the sidebar as soon
as the labels are in the store, the list after every account's first page.

### P1. Accounts and views opened one after another

`model.rs:63` and `message_list.rs:173` await each account in turn. Warm it costs 60 to 70 ms per account at start
and about 10 ms per account per list opened, so it is small; cold, or with a slow keyring, each account waits for the
one before. **Fix:** `join_all` over the accounts in both places (each `OpenAccount` is independent; the SDK's
connection is one per server, HTTP/2 to Proton, so requests from both go at once on one connection). Same requests.
**Risk:** low; keep the order of the results (the accounts' order is the merge's tie-break).

### P2. The merged list waits for the slowest account

Correct by design (a row never appears above one it should follow), but a slow or failing account holds the whole
first look back until it answers or fails. **Fix:** a deadline for the first paint: after 1.5 s, paint what the
accounts that answered have, with a small "Still loading Jane's mail" line under the list (as the partial note does,
`message_list.rs:134-150`), and merge the late account's rows in when they come (with F1 in place, rows inserted above
do not disturb the selection). **Risk:** low; rows may be inserted above the first ones painted, which the list already
handles (`message_list.rs:213-218`).

### P3. Bodies: decrypted once, transformed every time

The question "are bodies decrypted again" has a clear answer from the SDK: **no**. The first fetch decrypts and keeps
the decrypted body in the SDK's store (SQLCipher, encrypted at rest), and every later read loads it from there
(`Message::load_decrypted_message_from_cache`, `mail-common/src/models/message.rs:1746-1772`). Opening a conversation
whose messages are kept asks nothing either (`sync_conversation_messages` fetches only when the conversation has no
messages, or with a count that differs, `models/conversation.rs:1945-1962`).

What does run again on every opening, and on each Load, Show and Show Quoted Text: the SDK's HTML transformer
(`body.transformed`, `bodies.rs:171`), the link judging over the result, `sender_suspect` and `lookalike_targets`
(store and file reads), and a new WebKit view with a full load and measure. And `picture()` loads the body record
again for every picture request (`bodies.rs:142-147`), a store read per picture. None of these ask Proton. **Fix
(later, measured first):** keep the last `Opened` per (account, message, `Showing`) in memory, a few dozen entries, so
a re-opening skips the transform; keep the body record for a message's pictures while its view lives.

### P4. Every open message is its own web view, made at once

A conversation opens every unread message and the newest (`conversation.rs:117-124`), each a new `webkit6::WebView`
(`body_view.rs:183-292`) with its own load, JavaScript measure and two timers, and each head starts a sender-picture
look-up and a recipients read. A thread with 40 unread messages makes 40 web views and 40 body reads at once; any body
not kept is a request each, at the same moment. See R7 for the fix.

### P5. Cera-sorted and filtered lists read the whole place on every write

Any shape that is not Proton's (a sort other than date, Starred, Attachments, To Me) reads the place whole from the
store (`stored_rows`, `shape.rs:128-153`) and again on **every write to the account's messages or conversations
table**, whatever place it touched, 200 ms after the first of a burst (`live.rs:180-215`). Each read builds every row,
sorts, and the feed diffs the whole list twice (`MergedView::apply` and `Feed::take`). On the lab accounts this is
instant; on an All Mail of 50 000 messages it is a full table read and a 50 000-row diff on the core's runtime at
every poll that brings anything, and the GTK store holds 50 000 objects.

**Fix:** re-read only when a write touches the place (the SDK's watcher gives the changed IDs: read those rows, apply
them to the kept list, re-sort locally), or at least skip a re-read when the place's counters and the newest row's
time are unchanged. Page the GTK store (insert the first 500, more on scroll) since the order is Cera's own.
**Risk:** medium (the watcher's payload must be checked in the SDK). Test: a stored view over 5 000 fake rows, a write
to a row in another place, and the view does not re-read (count the reads).

### P6. The SDK's own prefetch, and pictures fetched again

- **Conversation mode's listing prefetches**: for every conversation of a page fetched from Proton that lacks its
  messages, the SDK queues a lowest-priority action that fetches the conversation, then its focused message's body
  with that body's inline pictures (`mail_scroller/source/remote_source/conversations.rs:72-79`,
  `actions/conversations/prefetch.rs:123-176`, `mailbox/decrypted_message.rs:213-247`). A first page of 50 is up to
  100 requests plus every inline picture of 50 bodies; newsletters carry 10 to 20 each. This is Proton's own apps'
  behaviour (the SDK is theirs), but it is the largest burst Cera makes, and it has no budget test in conversation mode
  (Part 5). Asking for the body without its pictures (`prefetch_message_body`, which exists) would be "how Cera makes
  them" (AGENTS.md) and cut the burst to two per conversation; that is the maintainer's to decide, as a patch.
- **Inline pictures fetched again each run (R13).**

---

## Part 3: The warm set (a proposal; Mail's preloading is not approved)

The maintainer's direction (2026-12-27): a small set kept fresh in the background, and the next likely-opened bodies
preloaded under a budget. For Mail, much of it exists already in the SDK; the proposal is to make it deliberate,
bounded and measured.

### What it should hold, per open account

1. **The Inbox's first page, kept current.** Already: the event loop keeps the store current, and the scroller asks the
   first page when a list opens. Nothing to add. Cost: 0.
2. **The conversations of the Inbox's newest unread, up to 10, with each one's focused body.** The SDK prefetches
   these when a page comes from Proton, but not for mail that arrives later through the event loop (the event
   handlers write metadata only, as far as read). Add: when the event loop brings a new message into the Inbox (or a
   place the person has chosen to be notified for), and the account is online and the guard has stopped nothing,
   fetch its conversation's messages and the focused body without its pictures (`prefetch_message_body`), lowest
   priority. Cost: 2 requests per new conversation, 1 per new message in a known conversation.
3. **The next row.** While a conversation is shown, the row After Archiving would select (the next by default) and the
   row below it: their conversation and focused body, if not kept. This makes j/k, Archive then next, and Next Unread
   instant. Cost: at most 2 requests per step, only for rows not kept, and nothing when the person steps through
   already-kept mail.
4. **Not in the set:** inline and remote pictures (fetched when a body is shown), attachments, other places' pages,
   search results, Spam.

### The budget

- At most 20 warm requests per account per 10 minutes, counted by the core (a `WarmBudget` beside the guard's
  counts), lowest priority (the SDK's queue `Priority::Lowest`), one at a time per account.
- None on a metered connection (GIO's `NetworkMonitor::network-metered`), none while the guard has a stop for the
  account, none for 60 s after a stop ends.
- The first start's listing is the SDK's own (point 2 above, Part 2 P6); the warm set adds nothing to it.

For the lab accounts (a few new messages a day), that is single-digit requests a day beyond today. A busy account
receiving 200 messages a day would add at most 400 a day, spread out, against a per-minute limit of 1800 in the
guard; the budget caps a burst at 20 per 10 minutes.

### How to measure its hit rate

The core can tell, at each opening, whether it asked Proton:
- in `OpenAccount::thread`: whether the conversation had its messages before (`Conversation::has_messages`, read
  before the SDK's call);
- in `OpenAccount::open`: whether the body was kept (`MessageBodyMetadata::for_message` and `RawMessageBody::load`
  find it), read before the SDK's call.

Count per account: openings, openings served from the store (hits), and for the warm set's own fetches, how many were
opened within 24 h (its precision). Log them once a minute beside the request counts ("openings 12, from the store 11
(92%); warmed 6, opened 4"), and expose them to `cera-dev` (`cera-dev warm-stats`). The decision rule for the
maintainer: keep point 3 if its precision is above 50% over a week of use; widen point 2 (more than 10) only if
misses remain and precision stays high. Test (when built): `MAIL_WARMED` in `guard.rs`, a new message brought by a
poll warms 2 requests, a second poll with nothing new warms 0, and opening the warmed conversation asks 0.

**Flatpak impact.** None (in-process; GIO's metered flag reaches a sandbox through the network portal).

---

## Part 4: Robustness

Each: what happens now (from the code; marked where seen on the VM), and what should.

### R1. The row being read moves

See F1. Seen on the VM.

### R2. The last account signed out with the window open

**Now.** `show` puts the sign-in page in (`mail_window.rs:1357-1360`) but returns before `opened` is replaced, so
`opened` still holds the closed account (`mail_window.rs:1361`). The window's actions stay registered: Ctrl+N
(`new_message_to_all` checks only that `opened` is not empty, `mail_window.rs:1256-1265`) opens a composer for the
signed-out account from the sign-in page, whose saves then fail. The undo list (`undos`), inline replies (`replies`)
and open composer windows of that account stay. The core's `OpenAccount` lives on through these `Arc`s, its event loop
and scrollers with it, until they are dropped.

**Should.** On no account open: clear `opened`, `undos`, `replies`, `places`, `people`, the draft row; disable every
window action that needs an account (the `enable` helper with an `accounts` condition); tell each composer of the
account to close with its draft kept at Proton ("Jane was signed out; the draft is in Drafts").

### R3. One of two accounts signed out

**Now.** The whole window is rebuilt (F2). The closed account's undo entries stay: Ctrl+Z on one asks the SDK of a
closed session and fails with a toast. Its inline replies and composers stay open; their saves fail.

**Should.** F2's update in place, then drop that account's undo entries (`Undo` holds the `Arc<OpenAccount>`: compare by
`Arc::ptr_eq`), its inline replies, and close its composers as in R2, with one toast naming the account.

### R4. Offline, and back

**Now.**
- Lists read the store, so what is kept shows offline. A page ask that fails comes back as the scroller's error:
  `take` marks the account complete (`live.rs:280-283`) and `answered` marks it stalled (`live.rs:259-266`). When the
  line returns, nothing asks again: a stalled view asks only after rows come in another way (a new message), so a list
  that was short stays short. Each failure toasts "Some mail could not load: ..." (`message_list.rs:210-212`).
- A conversation whose messages are not kept: `thread` fails with the SDK's network error, and the pane shows "The
  Message Could Not Open" with that text (`conversation.rs:134-142`). A body not kept: "The message could not open: ..."
  in the card (`conversation.rs:463-473`). Neither offers Try Again or retries when the line returns.
- Triage works offline (the SDK's queue keeps the actions). Mark as read on opening works the same.

**Should.**
- The core already has an online signal (`Sending::online`, used by the recipients' watch). `PlaceView` clears
  `stalled` and asks once when its account comes back online; the feed passes it on. One toast per offline spell, in
  words ("Offline: showing the mail on this computer"), not one per failure.
- Conversation and body failures that are offline say so in words and show Try Again; the conversation view retries
  by itself once when the account comes back online, if still shown.

**Test.** On the fake: a view whose page fails offline asks again once when online, and not before (count the
requests).

### R5. A message or conversation deleted elsewhere while shown; a message arriving while shown

**Now.** The pane is a one-shot read (`conversation.rs:96-144`): nothing follows the store after it.
- Deleted elsewhere: the event loop removes the row, the list's selection empties, and the pane clears silently, as
  in F1. An inline reply there leaves the screen.
- Opened after the deletion (from a notification, Show in Mail, a stale search result): the SDK answers "not found",
  Cera's `thread_messages` turns it into `MailError::Sdk("no thread 123")` (`threads.rs:83`), shown as "The Message
  Could Not Open: no thread 123".
- A conversation whose thread comes back empty shows the spinner for ever (`conversation.rs:133`).
- A message arriving in the conversation while it is open is not shown until it is opened again, and the row moves
  (F1), clearing the pane.

**Should.**
- The conversation view watches its conversation's messages (the store's message watch filtered to its conversation
  ID; a store read, no request) and appends a new message as a folded card at the newest end with a short
  highlight, updates read and starred marks in place, and folds a deleted message's card away.
- When the conversation is gone, the pane says so ("This conversation was deleted or moved elsewhere", with the toast
  naming where when the store knows) instead of an empty pane, and keeps an inline reply's draft reachable (a button
  "Open the Reply").
- `thread` maps the SDK's not-found to `MailError::Gone` with words; an empty thread shows the same "gone" page.

**Risk.** Low to medium (the watch must not re-read the whole conversation on every write: filter by the
conversation's ID first). Test: on the fake, a conversation shown, an event deleting a message, the view's messages
drop it with no request.

### R6. A folder or label deleted elsewhere

**Now.** The places watch rings; `sidebar.show` cannot find the current key and picks the first place
(`sidebar.rs:220-233`); the window opens the Inbox with no word (`mail_window.rs:1419-1421`). A search narrowed to that
place keeps a scope to a place that no longer exists. `places` (for Move to…, Label As…) is updated. An undo of a
move into that folder asks the SDK to label with a label that is gone and fails with the SDK's text.

**Should.** When the place shown disappears, a toast ("Receipts was deleted"), and the list opens the Inbox as now;
a narrowed search widens to All Mailboxes; an undo naming a place gone says so in words.

### R7. Very long threads

**Now.** Every unread message and the newest open at once, each a web view, a body read (a request each where not
kept), a sender-picture look-up and a recipients read (`conversation.rs:117-124`, `233-302`). Patch 0010 keeps one
fetch per body, but nothing bounds how many bodies are fetched at once. A mailing-list thread with 60 unread opens 60
web views, each with its process share, JavaScript measure and timers.

**Should.** Open the newest and at most four more unread (the newest unread ones); fold the rest with a row "12 more
unread messages" that opens them all. Make a card's web view only when the card comes within one screen of the view
(the scrolled window's `vadjustment`), so a long thread costs what is seen. Cap body fetches at four in flight per
conversation.

### R8. A large inbox

**Now.** Date-ordered lists page (50 at a time) and diff only loaded rows: fine. Cera-sorted and filtered lists read
the whole place on every write (P5). Backward sync of All Mail's metadata runs in the SDK (requests proportional to
the mailbox, 200 a page, once). The sidebar's counts are Proton's.

**Should.** P5's fix. Nothing else found.

### R9. A body that fails to decrypt

**Now.** `open` returns an error when the SDK says the body could not be decrypted (`bodies.rs:153-155`): the card
says "The message could not open: the body could not be decrypted: <SDK text>". The `Notice::UnableToDecrypt` notice
(`conversation.rs:614`) is never reached on this path. Proton's apps show what they have (the armoured body or the
raw text) under the "could not be decrypted" banner, so the person can still see who and when, and that it is a key
problem.

**Should.** Return the SDK's body as it is (escaped as plain text when it is armoured), with
`Notice::UnableToDecrypt` first among the notices; the head and the rest of the conversation as usual.

### R10. A WebKit web process crash

**Now.** On the GPU, a crash moves the run to the CPU and loads the body again (`body_view.rs:275-290`), which is
good. On the CPU, the body is left blank, with no word and no way to try again (`body_view.rs:283-285`), and any other
view sharing the process is blank too.

**Should.** On the CPU, put a line in the card ("This message could not be shown", with Try Again), and Try Again
loads it once more; a second crash of the same body says so and offers Open in Browser as a saved file, or nothing.
Log the crash with the message's local ID (no content).

### R11. The request guard trips

**Now.** The guard's own toast names the account once (`model.rs`, `listen_for_stops`). A list whose page ask is
stopped fails as an account failure: toast "Some mail could not load: ..." (once per failure, so per list opened), the
account marked complete and stalled (no loop: good). A conversation or body opened meanwhile fails with the stop's
text. Nothing reads in a loop.

**Should.** As R4: one toast, the stores shown, Try Again where a fetch was refused, and a retry after the cool-down
ends (the guard knows when).

### R12. Undo after the message was moved elsewhere

**Now.** Ctrl+Z keeps 30 changes with no time limit (`triage.rs:27`, `mail_window.rs:967-975`). A move Proton has
not yet got is cancelled in the queue (exact). A move Proton has: the SDK enqueues a Label As back to the labels from
the time of the move (`actions/conversations/move.rs:105-121`), whatever happened since. If the conversation was
moved to Trash in the web app after being archived here, Ctrl+Z here pulls it back to the Inbox; if it was deleted
for ever, the action fails with the SDK's text. On success nothing says what was undone (`triage.rs:479-505`), and the
row may be in a place not shown, so the person cannot see what Ctrl+Z did an hour later.

**Should.**
- Undo for a move or label change only while its toast shows or for ten minutes, whichever is longer; after, Ctrl+Z
  goes to the next undoable change or says "Nothing to undo".
- Before undoing a move Proton has, read the rows' labels from the store: if they are no longer where the move put
  them, do not undo; say "It was moved elsewhere since" (a store read, no request).
- A toast for each undo: "Archive undone: the conversation is back in the Inbox".

### R13. Inline pictures fetched again each run, and one attachment folder for every account

**Evidence (VM log).** The per-minute request counts show "15 GET /mail/v4/attachments/{id}" in the minute a
Proton newsletter was first opened, in each of eight runs in the VM's logs, and none at its second opening within a
run. The pictures are on disk (`~/.cache/cera-dev-build/mail/attachments/{id}/{name}`, 15 such files).

**Cause (partly found).** The SDK writes each decrypted attachment to `{mail cache}/attachments/{local attachment
id}/{file name}` (`mail-common/src/models/attachment_cache.rs:330-352`, `context.rs:910`), and the record of it in
the account's own store. The local ID is the account's own (each account's database counts from 1), and the folder is
the same for every account: two accounts with an attachment of the same local ID and file name (both lab accounts got
the same Proton newsletter, with the same file names) write the same file. Each account's cache clean-up
(`cleanup_cache`, by size and age) also deletes files by its own records, which may be the other account's files.
Why the pictures are fetched again in each run is not yet shown; the shared folder is the first suspect (a file found
but not the one recorded, or removed by the other account's clean-up, reads as "removed externally",
`attachment_cache.rs:233-241`).

**Should.** Check on the fake with two accounts, the same local attachment ID and file name, each opening its
message: whether one shows the other's picture, and whether a run's start refetches. Guard it with a patch giving
each account its own folder (`mail_cache_path_for(user_id).join("attachments")`, the per-user path the SDK has
already), with a move of existing files on first open; add the trap to ARCHITECTURE.md, "Using the SDK". The decrypted
files on disk in the clear are the SDK's design (as Proton's apps keep them); Flatpak impact none (the app's own
cache).

---

## Part 5: The request rule

AGENTS.md: "Never more requests than the person's own use." Mail's windows read the store and the SDK fetches, so no
window path asks Proton on a store change. The paths that reach Proton, and whether `tests/core/guard.rs` gives them a
budget:

| Path | What it asks | Budget test |
|---|---|---|
| An account opened | sign-in set-up; nothing for a kept session | `ACCOUNT_OPENED` (28, again 0) |
| A place listed, message mode | its pages and each listed message's body (the SDK's prefetch) | `INBOX_LISTED` (32, again 2) |
| A place listed, **conversation mode** (both lab accounts) | its pages, and per conversation lacking messages: the conversation and its focused body with that body's inline pictures | **none** |
| A list opened again (a filter change, `relist`, `show` after an account change, each place chosen) | the first page afresh, 2 per account | covered by `INBOX_LISTED.again`; the window's reopenings (F2, F4) multiply it |
| A message's body opened | the body once | `MESSAGE_OPENED` (1, again 0), with a body with no pictures |
| A body's **inline pictures** | one per picture, once per run today (R13) | **none** |
| A **conversation opened** | the conversation once (again when its count differs) | **none** |
| Remote pictures loaded | through Proton's proxy, on the person's Load | none (the person's own action) |
| A search typed | one question per pause | `SEARCH_TYPED` (5, again 1) |
| **Search results listed** | the search scroller's pages and the SDK's prefetch of each result's body | **none** |
| **Sender pictures for a page of rows** | per new domain: two small searches (a day while unknown) and its icon (a month) | none in `guard.rs`; `tests/core/senders.rs` counts icons only |
| Mark as read on opening, triage | one action each; Mark a Place Read one request | `tests/core/actions.rs` (not a budget) |
| Go To opened | contacts and labels from the store; the calendar's sixteen weeks throttled | none needed (no request), none written |
| A Mail reader reading on every store write | should ask nothing | **none** for Mail (Calendar has `a_reader_that_reads_on_every_store_write_asks_nothing_more`) |

**Paths that could ask more than needed:**
1. Inline pictures fetched again each run (R13, seen). The largest repeat found.
2. Every change of accounts (F2) and every reshape or relist (F4) reopens the lists: 2 requests per account each
   time. The person's own use (a filter change in the web app asks too), but F2 makes Cera ask on a sign-in of one
   account for the other's list as well.
3. The conversation-mode prefetch with inline pictures (P6): Proton's own behaviour, no budget.
4. Long threads (R7): many body fetches at once; each once, but not bounded.

**Tests to add** (each a named budget in `guard.rs`, on the fake, as the file's pattern does):
- `INBOX_LISTED_CONVERSATIONS`: thirty conversations in pages of ten in conversation mode, each with two messages,
  one with three inline pictures: the pages, two per conversation, and the pictures of focused bodies. Again: 2.
- `CONVERSATION_OPENED`: one conversation of three messages opened (`thread`, then `open` for each): first at most 1
  plus 3 bodies, again 0.
- `PICTURES_SHOWN`: a body with three inline pictures opened, each picture asked (`picture`): first 3, again 0, and
  again 0 after a new `Core` on the same store (this test would catch R13).
- `SEARCH_LISTED`: a search's list opened (`open_search`) with ten results: its page and the results' bodies; again 1.
- `SENDER_PICTURES`: a page of twenty rows from five domains, two known: at most 2 searches per unknown domain, one
  icon per known domain; drawn again, 0.
- `a_mail_reader_that_reads_on_every_store_write_asks_nothing_more`: a merged feed over two places, the store written
  fifty times (polls bringing flag changes), the window-like reader taking every wake and asking `more()` when not
  full: Proton asked nothing beyond the first listing.

---

## Part 6: The plan, in order

Each step is a commit of its own on develop, with its doc change (ARCHITECTURE.md, "Mail" and "Using the SDK";
DESIGN.md where behaviour changes; docs/parity.md where the Mac's row is affected) and the green gate.

| # | Change | Where | Findings | Requests | Risk |
|---|---|---|---|---|---|
| 1 | The selection kept through a move: told keys re-selected after `apply` (or the moved `RowObject` reused), the pane and an inline reply untouched; a GTK test | `message_list.rs` | F1, R1 | none | low |
| 2 | Inline pictures: the refetch per run found on the fake (`PICTURES_SHOWN`), and a patch giving each account its own attachment folder | `third_party/patches`, `tests/core/guard.rs`, ARCHITECTURE.md | R13 | fewer | medium |
| 3 | Accounts changing in place: `show` split, indices remapped by user ID, the closed account's undo entries, inline replies and composers dropped; `opened` cleared and account actions off with no account | `mail_window.rs`, `triage.rs`, `composer/` | F2, R2, R3 | fewer | medium |
| 4 | No spinner flash (300 ms), the conversation kept across a reshape or relist, the content filter compiled at start-up | `message_list.rs`, `conversation.rs`, `mail_window.rs`, `body_view.rs` | F4, F5 | none | low |
| 5 | The sidebar's rows changed in place, rings debounced | `sidebar.rs`, `mail_window.rs` | F3 | none | low to medium |
| 6 | Bodies placed at their known height, re-measured only when pictures load | `body_view.rs`, `conversation.rs` | F5 | none | low |
| 7 | The conversation follows its messages (a store watch), says when it is gone; `MailError::Gone` | `conversation.rs`, `threads.rs` | R5, R6 | none | medium |
| 8 | Offline and stops: un-stall when online, one toast per spell, Try Again, a retry when online or after a stop | `views/live.rs`, `views/feed.rs`, `message_list.rs`, `conversation.rs` | R4, R11 | none more (one ask when back) | medium |
| 9 | Long threads: at most five open, web views made near the view, four body fetches in flight | `conversation.rs`, `body_view.rs` | R7, P4 | fewer at once | low |
| 10 | Undecryptable bodies shown with their notice; a CPU crash says so with Try Again | `bodies.rs`, `conversation.rs`, `body_view.rs` | R9, R10 | none | low |
| 11 | Undo bounded to the toast or ten minutes, checked against the store, said in a toast | `triage.rs`, `mail_window.rs`, `actions.rs` | R12 | none | low |
| 12 | Accounts and views opened at once; the merged list's first paint after 1.5 s at the latest | `model.rs`, `message_list.rs`, `views/live.rs` | P1, P2 | none | low |
| 13 | Stored lists re-read only for writes touching the place; the GTK store paged | `views/live.rs`, `views/shape.rs`, `message_list.rs` | P5, R8 | none | medium |
| 14 | The budget tests of Part 5 | `tests/core/guard.rs` | Part 5 | none | none |
| 15 | The warm set, if approved: new Inbox mail and the next row warmed under `WarmBudget`, hit rate logged, `MAIL_WARMED` | `cera-core` (`warm.rs`), both platforms' start-up | Part 3 | 2 per new conversation, 20 per 10 min at most | low |

Steps 1, 3 to 6, 9 and 11 are window code and fix what the person sees; 2, 7, 8, 10 and 12 to 15 touch the core.
Step 1 is small and removes the most visible fault; it should be checked on the VM with the Unread First check above
(and, when a second lab message can be sent without changing the lab's state, a reply arriving in a conversation
shown). Step 14 can go first or alongside any step: its tests describe today's counts.

---

## Appendix: what was done on the VM

- Took the VM's lock (`vm-lock.sh take mail-review`), started the VM, `session.sh`, built `cargo build -p cera` in the
  toolbox under `gate.lock`, `deploy.sh`, `run-in-session.sh -d /opt/cera/cera`.
- Start: screenshots about 1.4, 3.7 and 8 s after the launch command (`start-1.png`, `start-2.png`, `start-4.png`); the log's
  timestamps for the core, the contexts and the scrollers.
- The move check: the Inbox's filter menu, Sort By Unread First (`sort-1-immediately.png`, `sort-2-settled.png`), a
  click on the top unread conversation, screenshots at once and about 1, 3 and 6.5 s after (`move-1-opened.png` to
  `move-4-settled.png`).
- Put back: Show All Messages (the Inbox's shape back to the default; `list-views.json` is `{}` again), the
  conversation opened again and marked unread with Ctrl+U: the Inbox at 23 unread, as found. Nothing moved, no draft.
- Requests per minute during the run: at most 15 attachment requests (the newsletter's pictures) and under 10 of
  everything else per account per minute; the event loop's polls otherwise. Nothing near a guard limit.
- Stopped the app, stopped the VM, released the lock.
