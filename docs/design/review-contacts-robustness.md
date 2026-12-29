# Review: the GNOME Contacts window's flicker, first look and robustness

Reviewed 2026-12-27 on develop's tip (c1c708a). Review only: nothing in the repository was changed or committed. The
code read is `linux/cera/src/contacts/` (`mod.rs`, `card.rs`, `edit.rs`, `form.rs`, `goto.rs`), the parts of
`application.rs` and `model.rs` that open and feed the window, the core's `contacts.rs`, `contacts/` (`book.rs`,
`edit.rs`, `groups.rs`, `picture.rs`), `actions.rs`, `tests/core/guard.rs` and `tests/core/contacts.rs`; and the SDK's
contacts under `third_party/proton-sdk/project/mail/rust/contacts/contacts-common/` (`contact.rs`,
`contact_details.rs`, `events/`), its store's `orm.rs`, and `proton-crypto-account` 0.19.2's `contacts/cards.rs`.

The evidence is outside the repository, in `~/developer/Private/Default/review/cera/evidence/contacts-evidence/`:
- `bench/` and `bench-output.txt`: the list's core work (`book.rs`'s `merge` and `sections`, copied verbatim into a
  scratch crate with `quickpick`) and the window's item building, timed for 1,000, 5,000 and 20,000 contacts, debug
  and release builds.
- `local-ids.txt`: `cera-dev contacts` on both lab accounts (addresses masked): each account's one contact has the
  local ID 1.

**The VM was not used:** its lock was held by another agent (`mail-fixes`) for the whole review, so nothing below was
seen on screen. Each finding says what it rests on; the plan's steps each name what to check on the VM when they are
built. No lab contact was changed; `cera-dev accounts` and `cera-dev contacts` (one event poll per account) were the
only requests made.

## Summary

The Contacts window is simple and mostly follows its rules: it reads the store only, Proton's events keep the store
current, a card is fetched when opened and kept, and the core's tests hold every change to a budget. Its problems are
in how it reacts to a change: **every ring of the store rebuilds everything** (every row object of the list, every
avatar's picture, the whole sidebar and the whole card), and in a handful of places where the window holds a number
that stops meaning what it meant (a local ID shared by two accounts, an index into the list of accounts, IDs that a
refresh from Proton renumbers).

Two findings can write a change into the wrong place, and come first in the plan:
- **R1** Two accounts' contacts routinely share a local ID (each account's store numbers from 1; both lab accounts'
  contacts are ID 1). The card is compared by ID alone, so going from account A's contact 1 to account B's contact 1
  keeps A's card on screen, with Edit enabled on it, until B's card is read; Edit in that moment fills the form with
  A's card and Save writes the fields the person changed into B's contact.
- **R2** New Contact's account is an index into the accounts of the moment the form opened. If an account is signed
  out or in while the form is open, Save makes the contact in another account, or silently does nothing.

The SDK hides failures: `get_from_contact` falls back, on **any** error (no network, the request guard, a refusal, a
card that does not decrypt, a signature that does not verify), to a card holding only the name and the addresses, and
returns success. The window then shows a partial card as if it were the whole one, offers Edit on it, and never says
why. DESIGN.md asks for the opposite ("a failed signature is a line at the top in Proton's words, nothing hidden").

On requests the window keeps the cache rule by design, with three leaks: a store ring re-reads the card shown and
fetches it when the store lacks it (a store change causing a fetch), every contact passed while arrowing down the list
is fetched, and Go To's New Message, Show Mail and Copy Address on a contact fetch its card though no card is shown.

### Top five findings

1. **R1** A contact of account B with the same local ID as the card shown from account A keeps A's card on screen,
   and Edit then writes into B. `mod.rs:1034`, `edit.rs:109-112`; precondition seen in `local-ids.txt`.
2. **R2** New Contact's account chosen by index; after a sign-out or sign-in the contact is made in another account,
   or Save does nothing (also Save of an edit for a signed-out account). `edit.rs:219-223`, `form.rs:269-279`.
3. **F1/F2** Every ring replaces every row object (pictures blink to initials and back, the view and focus are kept
   only by position), rebuilds the sidebar, and redraws the card from scratch (it jumps to its top, focus and an open
   popover are lost). `mod.rs:711`, `mod.rs:737-744`, `mod.rs:887`, `mod.rs:457`, `card.rs:95-98`, `card.rs:149-150`.
4. **R5** A card that is not fetched, not decrypted or not verified shows as name and addresses only, with no word;
   Edit is offered on it and fails at Save in the SDK's words. `contact_details.rs:76-97` (SDK), `contacts.rs:264-267`.
5. **R3** Signing out the last account leaves the last card (that account's contact) on screen, its watchers running
   and the closed accounts held. `mod.rs:644-656`.

### The order to fix them in

1. The card keyed by account and ID (R1).
2. Accounts changing under the window and under a form (R2, R3).
3. The list and the sidebar changed in place; pictures kept (F1, F3).
4. The card follows the store without fetching or redrawing (F2, F4, P2's first leak).
5. A card read that says what it lacks (R5, R8, the SDK trap).
6. Cards fetched on a settled selection only; Go To acts without selecting (P2, P3).
7. Changes made elsewhere: a deleted contact, a form whose contact changed or went, groups, Proton's refresh (R4, R6,
   R7, R12).
8. Offline and undo in honest words (R9, R10).
9. The guard's stop told in Contacts too (R11).
10. Thousands of contacts (P1, R8).
11. The budget tests of Part 5 (can go first).

---

## Part 1: Flicker

### F1. Every ring replaces every row of the list, and every picture blinks

**Evidence (code).** `loaded` (`mod.rs:709`) runs on every ring of the store (`watch`, `mod.rs:1308-1334`, 400 ms after
the first ring of a burst), after every change the window makes (`edit.rs:248`, `337`, `373`, `426`) and on every
`show`. It clears the picture cache (`PHOTOS ... clear()`, `mod.rs:711`) and calls `refresh` (`mod.rs:739`), which
builds a new `BoxedAnyObject` for every contact and replaces the whole store at once (`store.splice(0, n_items,
&items)`, `mod.rs:887`). `refresh` also runs on every keystroke in the search field (`mod.rs:339`), a sort or name
style change, a group chosen, and Go To's quiet New Message (`mod.rs:1230`).

Each visible row is then bound afresh: its avatar is set to initials (`set_custom_image(None)`, `mod.rs:457`) and the
picture is read again from the store on the tokio runtime (`show_photo`, `mod.rs:1289-1304`), which for a contact
whose card is stored decrypts the whole card (`stored_contact_picture` calls `contact()`, `contacts.rs:290`). So a
contact with a picture shows initials for a frame or more, then the picture, on every ring.

Since no row object survives, GTK's list keeps its scroll anchor and keyboard focus only by position at best: a
contact added or deleted above the view (a poll bringing one) shifts what is under the pointer, and the focused row
can move to another contact. The selection is put back by position from the selected keys (`mod.rs:883-892`), so it
survives; a focused but unselected row does not. Not seen on the VM (two contacts in all on the lab accounts).

**Fix.** Apply changes by key, as Mail's list does (`cera_core::views::diff` or the same idea): keep a
`HashMap<key, BoxedAnyObject>`; an entry whose name, addresses, label and section are unchanged keeps its object; only
inserted, removed and changed rows are spliced. Keep `PHOTOS` across reads, dropping only the keys whose row changed
(or that a ring names); in `bind`, set the kept picture before anything else and never clear an avatar that will get
the same picture. The search's filter is a `gtk::FilterListModel` over the same objects (or the same diff), so typing
no longer remakes rows. **Risk:** low; the section sorter and `index` need care (keep `index` in the object, updated in
place). **Test:** a GTK test that reads, rings with one contact changed, and checks the other rows' objects are the
same and no avatar was cleared. On the VM: a picture on a lab contact is a change to it, so use a contact made and
then deleted on the fake or in a test account, never a lab one.

### F2. Every ring redraws the card from scratch

**Evidence (code).** `loaded` re-reads the selected contact's card on every ring, whatever changed (`mod.rs:740-744`).
When the read returns, `Card::show` removes every child of the card and makes them again (`card.rs:95-98`), sets the
scroll to the top (`card.rs:149-150`) and decodes the picture again (`card.rs:101`). A ring brought by any contact in
any account therefore: scrolls a long card (notes, many addresses) back to its top; drops the keyboard focus from a
Copy or New Message button (the widget is destroyed); closes an open Add to Group popover; loses a text selection in
Notes or a subtitle. The same redraw comes after every change the window makes, since each calls `read()`.

**Fix.** Re-read the card only when the ring may concern it (cheap: compare the card read with the one shown and do
nothing when equal), and when it changed, update rows in place or at least keep the scroll value and the focused
row's position. With F1's diff the window knows which keys changed; a ring that did not change the shown contact's
row can still change its card (an event replaces cards), so compare cards, not rows. **Risk:** low. **Test:** GTK: a
card shown, scrolled, a ring with an unchanged card: same widgets, same scroll value.

### F3. The sidebar is rebuilt on every ring

**Evidence (code).** `fill_groups` (`mod.rs:750-828`) removes every row and makes them again, each coloured dot with a
new CSS provider (`mod.rs:762-766`), on every `loaded` (`mod.rs:737`) and on Show Contact (`mod.rs:1203`). Hover and
keyboard focus in the sidebar are lost on each ring; the selected row is put back quietly.

**Fix.** Rebuild only when the accounts, their plans or the groups (name, colour, count) changed; update a count in
place. One CSS class per Proton colour (the palette is fixed) instead of a provider per row. **Risk:** low.

### F4. After Save, the card shows the old values first

**Evidence (code).** On success, `save_contact` leaves the form (`edit.rs:242`), and `leave_editing` draws the card
from `read_card` (`edit.rs:195-196`), which is the card read before the edit (or one read by a ring during the save,
which can be the copy `update_contact` fetched before writing, `contacts/edit.rs:87`). The new card comes only with the
`read()` after it (`edit.rs:248`). So the person sees their change undone for a moment, then redone. Undo is the same
the other way.

**Fix.** Read the saved card before leaving the form (the store has it once `update_contact` returns, through
`kept`), and draw that; or draw the saved fields at once. **Risk:** low.

### F5. Opening a card paints twice

**Evidence (code).** `read_card_of` first draws the name, the action buttons and the list's addresses
(`mod.rs:1037-1039`, `card.rs:128-131`), then the full card when the read returns: the picture replaces the initials,
the organisation appears under the name, and Phone, Address, Birthday, Groups and Notes appear below. For a stored
card the read is a decrypt (milliseconds), so the first paint is usually seen for a frame; for a card fetched the
first time it is a round trip.

**Fix.** For a card the store holds, wait for the read before drawing (up to about 100 ms); draw the placeholder only
when it must be fetched. The core can say which (`contact_cards` count, as `stored_contact_picture` asks). **Risk:**
low.

**What does not flicker:** the edit form keeps what is typed when a change arrives: a ring while editing re-reads the
card into `read_card` but never touches the form (`mod.rs:1067`, `mod.rs:921`). The selection survives a ring
(`mod.rs:883-892`).

---

## Part 2: First look and requests

### What a cold start shows, and what waits on what

- **The window opened first** (Ctrl+Alt+3 from the tray, the launcher's Contacts action): it shows "Opening…"
  (`mod.rs:331-332`) and, having no model of its own, opens the Mail window, which opens the core and every account
  (`application.rs:415-438`, `application.rs:341-372`); the Contacts window is shown its accounts from Mail's
  `Model::open`. That is the design ("as Contacts does"), and the core opening is Mail's first look's cost (about 1.4 s
  warm, Mail's review).
- **The first read** (`read`, `mod.rs:680-707`) reads every account one after the other, and for each: the SDK's
  contact list, the groups with a count per group, the plan (the user), and a group's members. Nothing shows until
  every account is read.
- **A new account** does not flash "No Contacts": its first sync (every contact and address in pages of 1000, the
  pages after the first all at once, `SYNC_CONTACT_PAGE_SIZE`) is awaited inside the account's opening (the SDK's
  `initialize_context`), so the window's first read has them.
- **Pictures** in the list come after the rows, one card decrypt per visible row with a stored card (F1).

### P1. Each read costs one store query per contact and address, for every account, on every ring

**Evidence (code).** `OpenAccount::contacts` calls the SDK's `Contact::contact_list` (`contacts.rs:235`), which loads
every contact with `Contact::find` (SDK `contact.rs:411-419`). The store's `load_sync` runs each row's `after_load`
(`orm.rs:423`): for a contact, one query for its groups and one for its addresses (`contact.rs:650-668`), and each
address's own `after_load` one more (`contact_email.rs:175-189`). For 5,000 contacts with 6,000 addresses that is
about 16,000 queries per read, all to build `GroupedContacts` of which Cera keeps the ID, the name and the addresses.
Every ring re-reads every account, not only the one that rang (`mod.rs:692`). Estimated, not measured: at the 10 to 30
µs a small SQLite query costs, 0.2 to 0.5 s a read in a release build, more in a debug build.

**Fix.** Cera's own list query (as `contact_group_members` already is, `book.rs:220-231`): one join of `contacts` and
`contact_emails` where not deleted, ordered, giving `ContactRow` directly. Read the accounts concurrently, and on a
ring only the account that rang (the watcher knows its account). **Risk:** low; keep the SDK's order of a contact's
addresses (`display_order`). **Test:** the list from the new query equals the SDK's on the fake's two contacts and on
a contact with three addresses.

### P2. A card is fetched where the person did not open it

The cache rule holds for the list and for cards opened by a click; it leaks in three places.

1. **A ring fetches.** `loaded` re-reads the selected card (`mod.rs:740-744`), and `contact()` goes through the SDK's
   `sync_with_card` (`contact_details.rs:155`, `contact.rs:326-344`), which fetches the contact when the store has no
   card for it. When does the store lack the card of the contact shown? When its earlier fetch failed (offline, the
   guard, a refusal), since the SDK's fallback (R5) keeps nothing. Then every ring of that account, while it is
   selected, asks Proton again: a store change causing a fetch, which AGENTS.md forbids.
2. **Arrowing down the list fetches each contact passed.** Each selection change reads its card at once
   (`mod.rs:1007`); the generation drops the older answers (`mod.rs:1059`) but their requests are sent. Holding Down
   across fifty contacts never opened asks fifty times.
3. **Go To's New Message, Show Mail and Copy Address** on a contact call `show_key_quietly` (`goto.rs:117-128`,
   `mod.rs:1223-1232`), which selects the contact behind the person's back, redraws the list and reads its card,
   fetching it if not stored, though the person asked to write to them.

**Fix.** In the core, `stored_contact(id)`: the card from the store, never a fetch (`None` when not stored). A ring
uses only that. The person's selection fetches after a settle of about 250 ms (the name and addresses shown
meanwhile, F5), so arrowing fetches only where the person stops. Go To's actions act on the entry's addresses without
selecting it. **Risk:** low. **Tests:** Part 5's `CARD_OPENED` and `a_ring_never_fetches_a_card`.

### P3. What a card costs, the rest of the time

For the record, where the rule holds: the list is fetched in bulk at sign-in and kept complete; Proton's events bring
each contact changed elsewhere with its cards (the SDK fetches the full contact per changed ID, `event_source.rs:117-142`),
one request per change, whether or not it was opened: the store as a cache kept fresh by the event loop. A card
opened is one request, then kept until the contact changes. A list row's picture never fetches (`stored_contact_picture`
asks the store first, `contacts.rs:281-294`). A save is 3 requests (Proton's fresh copy, the put, the fetch back), an
undo of it 3 more, documented in ARCHITECTURE.md, "Contacts".

---

## Part 3: Robustness

### R1. Two accounts' contacts with the same local ID: the wrong card, and Edit into the wrong contact

**Evidence.** Each account's store numbers its contacts from 1 (`AUTOINCREMENT`, SDK migration `v004_proton_core_contacts.sql:2`),
so with two accounts the same local ID is common: both lab accounts' one contact is ID 1 (`local-ids.txt`).
`read_card_of` keeps the card read when `card.id == entry.id` (`mod.rs:1034`), comparing the ID alone: going from A's
contact 1 to B's contact 1 neither clears `read_card` nor draws B's placeholder, so A's card (A's name, addresses,
notes) stays on screen under B's selection until B's read returns: milliseconds for a stored card, a round trip for
one never opened, the SDK's network timeout offline. Meanwhile Edit is enabled (`edit.rs:96`: a card is read), and
`begin_edit` fills the form from A's card for B's ID and account (`edit.rs:109-112`); Save then writes into B every
field the person changed (`update_contact` merges the person's changes over B's fresh copy, `contacts/edit.rs:88`).
Add to Group in that moment uses A's addresses on B's contact (filtered out by the core, so nothing happens).

**Fix.** Keep the card with its key (`user_id` and ID); compare keys; clear and draw the placeholder on any change of
key; `begin_edit` only when the card read is the selected key's. **Risk:** none. **Test:** a unit test of the
comparison; on the VM with the two lab accounts (two accounts, the same ID): select A's contact, then B's, and look.

### R2. Accounts changing under a form

**Evidence (code).** `begin_new` gives the form the labels of the accounts open then, and the person's choice is read
back as an index (`form.rs:269-279`). `save_contact` turns it into an account with `held.get(index)` of the accounts
open at Save (`edit.rs:221`). If account A (index 0) is signed out while the form is open, index 0 is now B: the
contact the person made for A is made in B, one account's address book written into the other's. A sign-in that
puts a new account before the chosen one does the same. If the index is past the end, the form's own `user_id` is
used, and when that account is gone `open_of` finds nothing and **Save does nothing at all**, no word
(`edit.rs:223`). The same silent return stops Save of an edit of a contact whose account was signed out.

**Fix.** The form holds user IDs, not indices; an account signed out while its form is open closes the form's Save
with a line ("Jane's account was signed out") and offers Discard, or for New Contact, choosing another account.
**Risk:** low. **Test:** GTK: open New Contact with two accounts, remove the first from the model, Save: refused in
words, nothing made.

### R3. Signing out with the window open

**Evidence (code).** `show` is called on every change of accounts (`application.rs:341-356`).
- **One of two signed out:** the watchers are replaced and the list read again (`mod.rs:657-661`); the gone account's
  contacts leave the list and a selected one's card is cleared (`mod.rs:912-924`). Its undo entries stay and are
  dropped silently when used (R10); a form for it is R2.
- **The last signed out:** `show` adds a "No Accounts" page to the list's stack and returns (`mod.rs:646-655`) before
  `stop_following` (`mod.rs:657`). So the card pane keeps the last contact's card (a signed-out account's data on
  screen, with New Message, Show Mail and Edit enabled), an edit form stays open, `held` keeps each closed account's
  `OpenAccount` alive, and the watchers keep the closed stores. Should a closed store ring (its tables cleared), the
  window reads with no accounts and replaces "No Accounts" with "No Contacts, Contacts made in Proton appear here".
  Each later sign-out adds another page named "accounts" (GTK warns of the duplicate name).

**Fix.** A `clear()` for no accounts: stop the watchers, drop `held`, entries, selection, card, form and undos, show
"No Accounts" in the list and "No Contact Selected" in the card; add the page once. **Risk:** low. **Test:** GTK:
show with one account, select, show with none: the card pane is empty, the watch tasks aborted.

### R4. A contact deleted or changed elsewhere

**Evidence (code).**
- **Deleted while shown:** the event deletes the row (SDK `Contact::handle_event`), the ring reads, the key is gone,
  and the card becomes "No Contact Selected" (`mod.rs:912-931`) with no word.
- **Deleted while its form is open:** the form stays (good), but Save fails in the SDK's words
  (`force_sync_with_card` finds no remote ID: `ContactDoesNotHaveRemoteId`, `contacts/edit.rs:87`), and Cancel is the
  only way out, losing what was typed.
- **Changed elsewhere while its form is open:** the form keeps what was typed (good). Save keeps the other device's
  value in every field the person left alone and writes the person's over it in a field both changed (as documented),
  but nothing says it happened: after Save the card shows values the person never saw in the form.
- **Changed elsewhere while shown:** shown after the next poll, with F2's redraw.

**Fix.** When the shown contact goes, a toast "“Anna Berg” was deleted on another device". A form whose contact went
says so above the fields and offers Save as New Contact or Discard. A form whose contact changed says "Changed on
another device; your changes are kept, the rest is taken from it" (or offers to reload). **Risk:** low.

### R5. A card that cannot be fetched, decrypted or verified

**Evidence (code).** `contact()` uses the SDK's `InspectableContactDetails::get_from_contact`
(`contacts.rs:264-267`), which on **any** error of the full read (`contact_details.rs:83-96`) logs a warning and
returns the "basic" card: the name as the first name and the store's addresses, nothing else. The errors it swallows:
the fetch (no network, the guard's stop, Proton's refusal); a card that does not decrypt; a signed card whose
signature fails (an error in `decrypt_and_verify_sync`, `proton-crypto-account` `cards.rs:126-170`); and one bad card
spoils the others, since `vcard_details` fails if any card fails (`contact.rs:155-177`), so an encrypted card that
decrypts is hidden because the signed card's signature failed. Two cards that both carry a kind of property also fail
the merge (`DuplicatedVCardProperty`). Cera's "The contact could not be read" toast (`mod.rs:1072`) is therefore all
but unreachable. The window shows the partial card as the card, Edit is enabled, and Save then fails at
`decrypt_and_verify_sync(...)?` in the SDK's words (`contacts/edit.rs:98-100`), so the contact cannot be edited in
Cera at all. DESIGN.md: "a failed signature is a line at the top in Proton's words, nothing hidden."

**Fix.** Cera's own card read in the core: fetch through `sync_with_card` and keep its error; decrypt each card on
its own, keep what decrypts, and return `CardRead { card, problems }` with `NotFetched(cause)`, `NotDecrypted`,
`SignatureFailed`. The window draws what there is with a line at the top in words ("This contact's signature could
not be verified. Its details may have been changed outside Proton." as the web app says), Try Again for a fetch,
and no Edit on a card missing parts. Add to ARCHITECTURE.md, "Using the SDK" (the fallback trap). **Risk:** medium
(crypto paths); test against the fake with a card signed by another key and a card that does not decrypt.

### R6. A group deleted, renamed or made elsewhere

**Evidence (code).** The window's watch is the SDK's `ContactListWatcher`, which rings on the `contacts` and
`contact_emails` tables only (`contact.rs:744-749`); groups are `contact_group` and the link tables. A group deleted,
renamed, recoloured or made on another device therefore shows only when a contact or address next changes (unless
Proton's event also changes a member's address, which was not checked). Until then the sidebar keeps the old group;
chosen, it lists the members kept in the filter (`mod.rs:721-727` checks only at a read); Add to Group to a deleted
group is refused by Proton in its words. The empty state of a group with no members says "No Contacts, Contacts made
in Proton appear here" (`mod.rs:902-903`), wrong for a group.

**Fix.** Watch the groups too (a second observer on `contact_group`, `contact_email_groups`, `contact_contact_groups`,
in Cera's core, as `watch_contacts` is); "No Contacts in This Group" for an empty group. **Risk:** low. **Test:** on
the fake, a label event for a contact group rings the watch.

### R7. Proton's refresh renumbers every contact

**Evidence (code).** When Proton's events ask for a refresh, the SDK re-syncs the contacts (`refresh_contacts`,
`events/event_subscriber.rs:150-197`) through `SyncedContacts::store`, which deletes every contact, address and card
and inserts them anew (`contact.rs:788-800`) with new local IDs (`AUTOINCREMENT`). For the window: the selection goes,
an open form's Save fails ("no contact N"), undo entries and Go To's learned contacts point at nothing, and every card
is fetched again when next opened. Rare (Proton asks for a refresh after a long gap or a reset at its end).

**Fix.** Key the window's entries by Proton's contact ID (the list query of P1 can return it), mapping to the local
ID only to read; or after a ring, remap a selected key whose local ID vanished by remote ID. **Risk:** low to medium.

### R8. Thousands of contacts

**Evidence.**
- **Search and sort, measured** (`bench-output.txt`, `book.rs` verbatim): `sections` over 5,000 contacts takes 9 to 14
  ms in a release build and 46 to 76 ms in a debug build per call; over 20,000, 38 to 58 ms release and 196 to 318 ms
  debug. It runs on every keystroke (after GtkSearchEntry's own pause), every ring, every sort change, on the main
  thread. Most of it is folding: `collation` folds each character as its own string (`book.rs:148`) and `found`
  folds every name and address again for every query (`book.rs:161-165`), work that does not change between
  keystrokes. Building the window's items for 20,000 is 4.5 ms release; the sorter's clone of two items per
  comparison (`mod.rs:195-203`) 2.3 ms on a list in order.
- **The read** (P1): about 16,000 queries for 5,000 contacts, on every ring.
- **Memory:** the window holds each contact three times (`held.rows`, `entries`, the store's items, each with its
  strings), and `refresh` clones all entries again (`mod.rs:855`); Go To copies all into rows. Some megabytes at
  20,000: acceptable.
- **Lookups** by key scan the entries and format a key per entry (`mod.rs:983`, `mod.rs:1258-1260`): small per call,
  called per selected key.

**Fix.** With P1's query and F1's diff: fold each entry once per read (a prepared haystack and collation key kept
beside the entry), sort once per read and order, filter per keystroke over the prepared keys; a `HashMap` from key to
entry. **Risk:** low. **Test:** a core test that `sections` over 20,000 prepared entries stays under a bound in
release (as Go To's engine is held to "a few thousand").

### R9. Offline and back

**Evidence (code).**
- The list and every stored card show offline (store only).
- A card never opened shows partial and silent (R5), with Edit enabled; when the line returns it stays partial until
  re-selected or a ring (which then fetches, P2).
- Make, edit and group changes fail in the SDK's words ("could not be saved: …"), the form kept: no lost typing, but
  no "You are offline".
- **Delete offline:** the toast says "“Anna Berg” deleted" at once (`edit.rs:333`); after 60 s `done` times out
  (`actions.rs:142`) and the window says "Proton did not delete the contacts: …" (`edit.rs:349-353`), though the
  SDK's queue still holds the deletion and sends it when the line returns. The same for Undo of a contact made
  (`edit.rs:414-416`: "The change could not be undone").

**Fix.** A `MailError::Timeout` from `done` is "waiting for Proton" ("Deleted here; Proton will have it when Cera is
back online"), not a refusal; offline errors in words (the core's `Problem` has the kind). **Risk:** low.

### R10. Undo after a change elsewhere

**Evidence (code).** Undo entries never expire (`edit.rs:379-390`; Ctrl+Z an hour later takes back the last change).
- **Edit undone after the contact changed elsewhere:** `update_contact(id, after, before)` writes `before` into each
  field the edit changed and keeps the other device's value elsewhere (`edit.rs:413`): a later change on another
  device to the same field is overwritten, silently.
- **New contact undone after it was edited elsewhere:** deleted anyway, with the other device's edits
  (`edit.rs:414`).
- **Group change undone after the group was deleted elsewhere:** Proton refuses in its words.
- **An undo for an account signed out:** popped, then `open_of` finds nothing and it returns silently
  (`edit.rs:407-408`).
- **After Proton's refresh (R7):** "no contact N" in the SDK's words.

**Fix.** As Mail's plan: bounded to the toast's life or ten minutes; checked against the store before acting (the
contact still as `after`, else ask: "Changed on another device since. Undo anyway?"); an undo for a closed account
dropped with the account. **Risk:** low.

### R11. The request guard tripping

**Evidence (code).** The window's reads ask Proton nothing, so the guard can trip only on a card fetch, a save, a
delete or a group change. A stopped card fetch becomes the silent partial card (R5). A stopped save says the guard's
words in the save's toast: good. The guard's own once-only notice goes to the Calendar window when it is active, else
to Mail (`calendar/answers.rs:40-50`, `model.rs:102-129`), never to Contacts: with Contacts in front it lands in a
Mail window behind it, or nowhere when Mail is closed.

**Fix.** One `application::toast_in_front` for the window in use, Contacts included. **Risk:** none.

### R12. Keyboard and Go To on a changing list

A ring while the person arrows through the list (F1) can move focus by position; while Go To is open its rows are the
entries of when it opened (`goto.rs:42-44`), and a contact deleted since makes `contact_level` return nothing
(`goto.rs:91`), so Enter on it does nothing, no word. Small; say "That contact was deleted" there.

---

## Part 4: The cache rule, in short

| Path | Asks Proton | Holds the rule |
|---|---|---|
| The list (names, addresses, groups) | at sign-in, in pages of 1000; kept by events | yes, complete and current |
| A contact changed elsewhere | one fetch per changed contact, with its cards (the SDK's event loop) | yes, the event loop keeping the cache fresh |
| A card opened by click or Enter | once, then kept until it changes | yes |
| A card passed while arrowing | once each, sent even when the answer is dropped | **no** (P2.2) |
| Go To's New Message, Show Mail, Copy Address on a contact | the card, if not stored | **no** (P2.3) |
| A ring with the selected card not stored (its fetch failed) | the card, again on each ring | **no** (P2.1): a store change causing a fetch |
| A list row's picture | nothing; only a stored card | yes |
| Save, Undo of a save | 3 each | yes, documented |
| Proton's refresh | the list again; every card again when next opened | Proton's own; R7 |

---

## Part 5: Budget tests

`tests/core/guard.rs` holds four contact budgets: `CONTACTS_LOOK` (the list, groups, members, stored pictures and the
watch: 0, again 0, `the_contacts_window_keeps_to_its_budget`), `CONTACT_MADE` (2, again 0), `CONTACT_CHANGED` (3, again
3) and `CONTACTS_DELETED` (1), in `changing_contacts_keeps_to_its_budget`. `tests/core/contacts.rs` has
`a_contact_made_elsewhere_rings_the_watch_within_a_poll`, which is not a budget.

**Not covered:** the card opened (`contact`), the plan (`can_edit_contact_groups`), a contact's addresses with their
groups (`contact_addresses`), all of which the window reads on every ring; a group joined or left; a group made,
changed or deleted (cera-dev only today); the first sync of a large list; a contact changed elsewhere.

**Tests to add** (each on the fake, as the file's pattern does):
- `CARD_OPENED { first: 1, again: 0 }`, `a_card_opened_keeps_to_its_budget`: `contact(id)` for a contact whose card
  is not stored, then again, then `stored_contact_picture(id)`: 1, then 0, then 0.
- `a_contacts_reader_that_reads_on_every_store_write_asks_nothing_more`: the window's whole read (`contacts`,
  `contact_groups`, `can_edit_contact_groups`, a group's members, the selected card with `contact_addresses`, stored
  pictures) after each of fifty store writes, the card stored: 0. The Contacts twin of Calendar's
  `a_reader_that_reads_on_every_store_write_asks_nothing_more`.
- `a_ring_never_fetches_a_card`: the fake refuses the card once (or the test is offline for it); the window's reader
  re-reads the selected card after fifty store writes: at most 1 request in all. Fails today (P2.1: one per ring);
  passes with `stored_contact`.
- `GROUP_JOINED { first: 1, again: 1 }`, `joining_a_group_keeps_to_its_budget`: `set_contact_group` in, out (the
  undo), and in again for an address already in it: 1, 1, 0.
- `GROUP_CHANGED { first: 3, again: 0 }`: a group made, renamed and deleted, one request each.
- `CONTACTS_SYNCED { first: 6, again: 0 }`, `a_large_list_is_synced_in_pages`: an account opened with 2,500 contacts
  and 3,000 addresses on the fake: 3 pages of contacts, 3 of addresses (and the groups, counted in the account's
  opening); opened again, 0.
- `A_CONTACT_CHANGED_ELSEWHERE { first: 1, again: 0 }`: an event naming one contact updated: the SDK's one fetch of
  it, and the window's read after the ring 0 (beyond the poll itself).

---

## Part 6: The plan, in order

Each step is a commit of its own on develop, with its doc change (DESIGN.md, "The Contacts window"; ARCHITECTURE.md,
"Contacts" and "Using the SDK"; docs/parity.md where the Mac's row is touched) and the green gate.

| # | Change | Where | Findings | Requests | Risk |
|---|---|---|---|---|---|
| 1 | The card kept with its key (account and ID); cleared and the placeholder drawn on any change of key; Edit only on the selected key's card. VM: A's contact, then B's (both ID 1 on the lab) | `mod.rs`, `edit.rs` | R1 | none | none |
| 2 | Accounts changing: the form holds user IDs, a form for a gone account says so (Discard, or another account for New Contact); `show` with no accounts clears the window, stops the watchers, drops held accounts and undos | `edit.rs`, `form.rs`, `mod.rs` | R2, R3 | none | low |
| 3 | The list changed in place by key (objects kept, pictures kept unless their row changed, search as a filter over the same objects); the sidebar rebuilt only when its groups changed, one CSS class per colour | `mod.rs` | F1, F3 | none | low |
| 4 | The card follows the store: `stored_contact` in the core (never fetches), a ring re-reads with it and redraws only a changed card, keeping scroll and focus; after Save the saved card drawn before the form closes; a stored card drawn once | `contacts.rs`, `mod.rs`, `card.rs`, `edit.rs` | F2, F4, F5, P2.1 | fewer | low |
| 5 | Cera's card read: each card decrypted on its own, `CardRead` with its problems; the window's line at the top in words, Try Again, no Edit on a partial card; "Using the SDK" gets the fallback trap | `contacts.rs`, `mod.rs`, `card.rs`, ARCHITECTURE.md | R5, part of R9, R11 | none | medium |
| 6 | Cards fetched on a settled selection (250 ms); Go To's New Message, Show Mail and Copy Address act on the entry without selecting it | `mod.rs`, `goto.rs` | P2.2, P2.3 | fewer | low |
| 7 | Changes elsewhere: a toast when the shown contact is deleted; a form whose contact went or changed says so (Save as New Contact, Discard); groups watched; entries keyed by Proton's ID across a refresh; "No Contacts in This Group" | `book.rs`, `groups.rs`, `mod.rs`, `edit.rs` | R4, R6, R7, R12 | none | low to medium |
| 8 | Offline and undo in honest words: a timeout is "waiting for Proton"; undo bounded to the toast or ten minutes, checked against the store, dropped with its account | `edit.rs`, `actions.rs` | R9, R10 | none | low |
| 9 | The guard's stop told in the window in use, Contacts included | `model.rs`, `application.rs`, `calendar/answers.rs` | R11 | none | none |
| 10 | Scale: Cera's own list query (one join), accounts read concurrently and only the one that rang; entries folded and keyed once per read, filtered per keystroke; a bound test at 20,000 | `contacts.rs`, `book.rs`, `mod.rs` | P1, R8 | none | low |
| 11 | The budget tests of Part 5 (`a_ring_never_fetches_a_card` lands with step 4) | `tests/core/guard.rs` | Part 5 | none | none |

Steps 1 and 2 are small and remove the two ways a change can land in the wrong place; they go first. Steps 3 and 4
remove what the person sees flicker. Step 11 can go first or alongside any step: its tests describe today's counts
(except the one marked).

**To check on the VM when each is built** (the lab accounts' own contacts left as found): step 1, A's contact then
B's; step 3, a recording of a ring (a poll with nothing changed rings nothing, so make the ring with a throwaway
contact made for the check and deleted after, in the same run); step 4, a card scrolled and the same ring; step 5,
offline (the VM's network off) with a card not yet opened in that store; step 9, the guard's stop with the window in
front (from a test build that lowers a limit).

---

## Appendix: what was done

- `git switch --detach develop` (c1c708a). Read the files listed at the top.
- The VM's lock was held by `mail-fixes` (taken 18:05) at every check, 18:12 to 18:21, the last a `vm-lock.sh take`'s `BUSY`: the VM was not started, nothing was
  deployed.
- Built `cera` and `cera-dev` under `gate.lock` in the toolbox (the build only, no gate).
- `cera-dev accounts` (both kept sessions opened, no sign-in) and `cera-dev contacts` for each lab account (one event
  poll each): `local-ids.txt`. Nothing changed on either account.
- `bench/`: `book.rs` lines 14 to 196 copied into a scratch crate with a copy of `quickpick`, run in the toolbox,
  debug and release: `bench-output.txt`.
