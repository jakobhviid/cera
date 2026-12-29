# Caching: what Cera keeps of Proton's data, and when it asks

Decided 2026-12-27 from the maintainer's direction ("cache as much as possible for a good experience, within reason;
don't rebuild what is there; search must reach content"), within AGENTS.md's rule "Never more requests than the
person's own use", as amended the same day: the store is a cache, not an archive, and may fetch a little ahead.
ARCHITECTURE.md holds what is built; this note holds the plan and its reasons. ROADMAP.md, "Caching", holds the steps
left, in order.

## Where the direction and the rule meet

- **A little ahead** is what the person very likely opens next, a few at a time: the newest mail's bodies, the weeks
  around today, and the cards of their own address book. **A paced, one-time fill of what the person has is a little
  ahead** when it is small and bounded by what they keep (contacts: one request per fifty; a year of calendar: a few
  requests per calendar). After it, the event loop keeps it fresh, and nothing is fetched again.
- **An archive is not.** Downloading every message is a request per message (or per twenty) the person's own use would
  never make. Cera does it only for **content search, a feature the person turns on**, as in Proton's web app
  ("Enable message content search": "we need to download a copy of your messages"), and it is off until they do.
- **Disk is cheap, Proton's requests are not.** A few gigabytes kept is fine; what is kept is never fetched twice, and
  a store change never causes a fetch (ARCHITECTURE.md, "Using the SDK").

## What exists (2026-12-27)

All in one SQLCipher store per account (`data/accounts/<user>.db`, Cera's patch 0008), so anything kept is encrypted
at rest and goes with the account.

| Kind | Kept | Fetched | Kept fresh | Pruned |
|---|---|---|---|---|
| Mail metadata (messages, conversations, labels, counts) | SDK's tables | each page as a list scrolls (`mail_scroller`) | the mail event loop: changed IDs fetched by ID, counts after each change | never by age or size; only a Delete event, a self-destructing message's expiry, tombstones after a day |
| Mail bodies | SDK's `raw_message_body`, decrypted inside the encrypted store | on opening; **prefetched** for every row of a list's first page from Proton and for each message a Create event brings (`prefetch_message`, one at a time, lowest priority; patch 0010: one fetch per body) | an Update event deletes the body, fetched again when next opened or prefetched | never |
| Attachments | SDK's `attachment_cache`, **step 2 (built):** as Proton sent them, still encrypted, under `cache/mail/{user ID}/kept-attachments` (patch 0017), decrypted on each read; a file opened or saved decrypted to `cache/mail/{user ID}/attachments` for that use | on opening; inline pictures with a conversation's prefetch; a file kept from an earlier run never again | by ID, never stale | SDK's score eviction above 512 MiB an account (`core.rs`, `CACHE_SIZE`), on the kept files, never a draft's or the outbox's; Cera clears the decrypted folder at each start and stop (ARCHITECTURE.md, "Signing in"); the kept folder goes with the account |
| Calendar events | Cera's tables beside the SDK's, sealed as Proton keeps them | by range as a view reads it; the mini month's six weeks and the invitations' half year filled 10 s after start (`warm_calendar`) | each calendar's change log, one timer per account (`calendar::Background`): while any of Cera's windows is open every calendar's log at Proton's own interval, 30 s, as the web calendar asks each while its tab is open (maintainer, 2026-12-29); with none open each shown calendar's every 5 minutes, held back offline, on a metered connection and when the guard has stopped anything; the events a change names brought in | never |
| Contacts list (names, addresses, groups) | SDK's `contacts`, `contact_emails` | all of it once, at the account's first opening (pages of 1000) | the contacts event loop: a changed contact fetched whole | a Refresh from Proton replaces it all |
| Contact cards | SDK's `contact_cards`, as Proton sends them (signed or encrypted), opened on each read | **step 1:** every card, at start-up, paced; before it, only on opening a card | the contacts event loop: a Create or Update event fetches the contact whole, cards included (`ContactEventSourceV6::fetch_event_data`) | a Refresh from Proton empties them all; the next start fills them again |
| Contacts' pictures on the web | Cera's table `cera_contact_pictures` in the account's store, by address (the picture, or none, and when asked) | once each, by the contacts' fill after the cards, through Proton's image proxy, at the fill's pace | asked again only when a card names another address; none asked again after a week | an address no card names any more, at the next fill |

**Search today:** mail search is Proton's server search (subjects, senders, recipients); the field's suggestions also
match the mail already on this computer by subject and sender. Calendar search reads the store only (Proton cannot
search sealed events): every event once the shown calendars are filled whole (step 3), and the note says how far the
fill has come while it runs. Contacts search is the store's list.

**Content search in the SDK, as Cera found it:** `mail-search` (Proton's own engine, `proton-foundation-search`, Rust,
already compiled into Cera) keeps an index in the account's store (`search_index_blobs`); storing a body queues it
to be indexed and deleting one removes it; `MailScroller::search` asks the local index first, then Proton
(`HybridSearchScrollerSource`). Its historic fill (`mail-historic-ephemeral-load`) walks All Mail newest first, twenty
to a batch, fetching each body by itself (`GET mail/v4/messages/{id}`) eight at a time with no pace, and indexes them
without keeping the bodies. Its provider is one for every account, and with it every stored body was queued whatever
the account's switch said. Step 5 (built) changes both by patch 0020 and passes the provider (`core.rs`). Its search,
finding no index match the store can resolve, fetches each one by itself, up to a hundred, and an index match of a
message deleted at Proton is never removed: Cera searches the index itself and asks the SDK's search for Proton's
alone (patch 0021).

**Proton's web app** downloads for content search only when the person enables it; its newer engine is the same
foundation search compiled to WASM, fetching a metadata page of 60 then bodies twenty to a request (`POST
mail/v4/messages/batch`), newest first, at the lowest priority (`Priority: u=7`), with no pause offline, hidden or
metered. It keeps the contact list and addresses across reloads, and fetches a card only when it is opened.

## The strategy, per kind

| Kind | Cached | Fetched | Fresh | Pruned |
|---|---|---|---|---|
| Mail metadata | as now | as now (a list's pages); content search walks the rest when on (**step 5, built**) | the event loop, as now | as now (small) |
| Mail bodies | as now | on opening, and the SDK's prefetch as now: the first page of a list and each new message, which is the newest mail "a little ahead"; the whole mailbox only with content search on (**step 5, built**), twenty to a request at the pace | an Update event drops the body, as now | step 6: kept bodies above a cap (2 GB an account) dropped oldest message first, never a draft's or an outbox's; they are fetched again on opening |
| Attachments | **step 2 (built):** kept on disk still encrypted, as Proton sent them, in the account's own folder, and decrypted on each read; no decrypted file stays beyond a run, as now | on opening, and inline pictures with a conversation's prefetch, as now; a file kept from an earlier run is never fetched again | by ID: a file's content never changes, so nothing to refresh | the SDK's score eviction, applied to the encrypted files, under a limit per account (512 MiB, as `CACHE_SIZE` now); gone with the account |
| Calendar | as now | **step 3 (built):** the warm fill widened to three months back and twelve ahead for the shown calendars, one calendar and one 62-day part at a time (four requests, then 8 s), the days the store lacks only, after the first look; **then to the whole calendar** (maintainer, 2026-12-28): its event IDs listed once (a thousand a request), its ranges read outwards from the year, nearest first, both ways, while they bring in four events or more, the rest fetched by ID four at a time at the same pace, so Calendar's search covers every event; stopped offline, when the guard has stopped anything and on a metered connection | the change log: every 30 s per calendar while any of Cera's windows is open (Proton's interval, maintainer, 2026-12-29); with none open every 5 minutes per shown calendar, one at a time, held back as the fill is; the events a change names brought in (20 at most a poll, 2 s apart) (ARCHITECTURE.md, "Calendar", "Kept current") | never (events are small) |
| Contacts list | as now | as now | as now | as now |
| Contact cards | every card | **step 1 (built):** the cards the store lacks, 30 s after start, by Proton's export pages of fifty (`contacts/v4/contacts/export`), or each by itself when fewer are missing than the pages would ask | the event loop, as now, at no extra request | only by Proton's Refresh, and filled again at the next start |
| Contacts' pictures on the web | each card's picture on the web | **step 1 (built, maintainer, 2026-12-29):** after the cards, each address the store lacks, one request each through Proton's image proxy | as cached | as cached |

**Reused as-is:** the SDK's stores, its prefetch, its event loops (mail, contacts), the calendar warm fill and change
log, the request guard, and, for step 5, `mail-search` and its search scroller for Proton's pages. **Cera adds:** the contacts' fill
(step 1), attachments kept encrypted across runs (step 2), a wider calendar fill (step 3, built), the refresh indicator (step 4, built), the content-search switch, a paced body
fetch for its fill and its progress (step 5, built), and the body cap (step 6).

## Pacing every background fill

- **One fill at a time per account,** accounts one after another, each started a while after start-up so the
  person's own first reads go first (Calendar at 10 s, contacts at 30 s).
- **One request every 2 s at most** (`contacts::FILL_GAP`; 30 a minute, a tenth of the web app's own export pace,
  far under the request guard's limits of 1200 of a kind and 1800 in all a minute). Content search's fill keeps to
  the same 30 a minute while a window is in use and pauses behind it (no window, Run in Background).
- **Not started** while the request guard has stopped anything, or on a metered connection (GNOME's
  `GNetworkMonitor::network-metered`; the Mac's `NWPath.isExpensive` or `isConstrained`). Content search also waits
  in Power Saver.
- **Stopped at the first failure** (offline, Proton refusing, the guard): nothing is retried in a loop; what was
  written is kept, and the next start (content search: the network coming back, then once after the guard's stop has
  passed) goes on from there, asking only for what is still missing.

## Attachments kept encrypted (step 2)

Built 2026-12-27 as patch 0017 (ARCHITECTURE.md, "Signing in" and "Using the SDK"). Proposed by the agent fixing
attachments (patch 0016, fix/mail-selection-and-pictures) and agreed by the coordinator, 2026-12-27. Today a picture in a newsletter is fetched again at every start, because Cera deletes the
decrypted files when it closes. Instead, the cache keeps each attachment as Proton sent it (its encrypted data
packet, with the key packet the message holds in the store) in the account's own folder, and decrypts it into memory
on each read: an inline picture is served to the body view from memory, a file the person opens or saves is
decrypted to a file in a private folder for that use only, and that folder is cleared as now. The rule holds (no
decrypted file stays beyond a run) and a restart asks Proton nothing for what was seen before. The limit and its
eviction are the SDK's (`attachment_cache`, by size, age, hits and starred, never a draft's or the outbox's), counted
on the encrypted files, 512 MiB an account.

As built (patch 0017, `attachment_cache.rs`): each kept file, `{mail cache}/{user ID}/kept-attachments/{local ID}`,
is a magic line, the SHA-256 of Proton's packet and the packet; read back, a file that fails the check or does not
decrypt is removed and fetched again once, never shown broken. `content_data` (an inline picture, an invitation, a
forward's files, a draft's upload) decrypts into memory; `content_path` (a file opened or saved) decrypts to the
account's `attachments` folder, `0700`, cleared as before. A draft's own files and a PGP/MIME message's files have
no packet of Proton's to keep, so they stay decrypted in that folder for the run, as before.

## The refresh indicator (step 4)

Built 2026-12-28 on GNOME (`states::Updating`, `cera_core::views::feed::Taken::asking`): in Mail's header while the list's first page is asked afresh over rows the store held, and in the Calendar's while a period the store holds is read. Not built: the Contacts card (no signal in the core for an event loop's fetch of one card).

Only when it is slow and only for what is on screen: when a view shows what the store had and Proton is asked
for something newer (a card opened whose contact the event loop is fetching, a list's first page asked afresh, a
week whose change log is due), and the answer takes more than one second, a small spinner shows in that pane's
header with "Updating…" as its tooltip, and goes when the store rings. Never for a background fill, never a full
pane spinner, and the content stays usable (DESIGN.md, "States": show what is there, never block).

## Content search (step 5)

- **On for every account by default** (maintainer, 2026-12-28): from its first start, and for an account signed in
  before, from its next. The core gives the default once, when the account opens (a store write, no request), and
  keeps a record of it in the account's store (`cera_content_search`), so from then on the person's switch decides.
  The switch is in Preferences, Privacy and Security, "Search Message Content", per account, saying what Cera does:
  "Cera keeps a copy of your messages on this computer so search can find their content. Turn this off to delete
  it." Turned off, the index is deleted, and it stays off.
- **The index is the SDK's `mail-search`** (Proton's foundation search, in Rust, in the account's encrypted store):
  no crate of Cera's own and no second index. The SDK takes its `historic_indexing_provider` once for every account
  (`MailContext::new`), so it cannot be handed to some accounts alone; instead an account with it off indexes
  nothing: the same SDK patch keeps a stored body out of the index while the account's switch is off (ARCHITECTURE.md,
  "Using the SDK").
- **Its fill follows Proton's web app** (its content search, the engine the SDK's `mail-search` mirrors;
  ARCHITECTURE.md, "Using the SDK", has the lines): a metadata page of sixty messages, then their bodies twenty to a
  request (`POST mail/v4/messages/batch`), one request at a time, at the lowest priority (`Priority: u=7`), newest
  first from a checkpoint kept with each batch of twenty, so a failure fetches nothing again; SDK patch 0020 makes the
  SDK's fill do that rather than fetch one body per message eight at a time from pages of twenty. Four requests per
  sixty messages, the web app's count and Cera's budget: 10,000 messages are 667 requests (the web app's 668), some 22
  minutes at 30 a minute, and an index of 2.1 MB.
  It starts after the first look (30 s after the core opens), at the pace above, which the web app has not (it asks
  the next as soon as one is answered): one pace for every account, so two accounts' fills take turns. It waits while
  no window is open and stops, its place kept, on a metered connection, with Power Saver on or once the request guard
  has stopped anything, going on when that lifts. A 429 waits as Proton's answer says (the SDK's HTTP layer reads
  `Retry-After`, as the web app's does). New mail needs nothing more: the SDK's prefetch of each new message stores
  its body, which queues it for the index.
- **Progress** in Preferences beside the switch, the web app's words: "Downloading messages: 4,210 of 10,000",
  "About 13 minutes left", Pause and Resume; with several accounts, the row over their switches says each one's
  ("On for every account").
- **The search field** asks its sources through one search over them (`cera_core::searching`): this computer (the
  messages the store holds and the content index, no request) and Proton (subjects, senders and recipients, one page
  per account). A message found by both is one row; each says where it was found ("Found on this computer", "Found
  at Proton", "Found on this computer and at Proton"). Return's list is the same search kept open: the index's matches
  and Proton's pages (the SDK's search scroller, asked for Proton's search alone), each message once, newest first,
  each row saying where it was found, with the note "Searching message content on this computer, and subjects,
  senders and recipients at Proton." An index match is read from the store alone, never fetched; one whose message is
  gone (deleted at Proton) is removed from the index.
- Built on GNOME (2026-12-28), checked on the VM with one lab account: 27 messages filled with four requests.

## Each step's request budget (`tests/core/guard.rs`)

| Step | First time | Again, nothing changed |
|---|---|---|
| 1. Contacts' cards | one request per fifty contacts and one more (120 contacts: 3), or one per missing contact when fewer are missing than that | 0 |
| 2. Attachments kept encrypted | as now (each file once, on opening or with a conversation's prefetch) | 0 after a restart for any file kept (today about 15 per newsletter per account) |
| 3. Calendar's year, then the whole calendar (built) | per shown calendar, four kinds per 62-day part the store lacks: 32 for fifteen months at most (`CALENDAR_FILLED`, 64 for two calendars); then the whole calendar: one request a thousand event IDs, four per 62-day part read outwards while it brings in four events or more, one per event left (900 events over eight years: 165 against the web calendar's search's 911, `CALENDAR_WHOLE`) | 0, also on a later start and with a second calendar shown; the change log as now, and with no Calendar window at most 12 polls an hour per shown calendar read once, plus the events a change brings (`the_calendar_with_no_window_asks_each_log_at_most_every_five_minutes`) |
| 4. Refresh indicator | 0 | 0 |
| 5. Content search (built, on by default) | four per sixty messages, newest first, once (`CONTENT_SEARCH_FILLED`: 7 for 95, held to the web app's 8); a second account's the same from its own Proton; a search over the sources one page per account (`SEARCHED_OVER_ACCOUNTS`), Return's list the same (`SEARCH_LISTED_FROM_BOTH`), an index match never fetched by itself (`SEARCH_LISTED_WITH_GONE_MATCHES`) | 0; new mail adds none |
| 6. Body cap | 0 | 0; a dropped body opened again is 1, as any opening |

## Flatpak impact

None for any step: every request is Proton's through the sandbox's network, everything kept is in the account's
store under the app's own data folder (step 2's attachments in the app's own cache folder, which a sandbox gives it
as its own), and the metered state comes from GIO's network monitor, which reads the network portal inside a
sandbox. A file opened from the decrypted folder reaches another app through the OpenURI portal, as now. Content search on by default and the one search over its sources change nothing for it: the record of the
default is a table in the account's store, and the search asks nothing a sandbox does not already allow.
