# third_party

What Cera takes from Proton, the SDK copied here and the web apps' code ported into Cera, is recorded in
`upstream.toml`: each source, the revision taken, and which part of Cera uses which of its files. The gate holds the
record to the tree ("Following Proton's changes", below).

## proton-sdk

Proton's Rust Mail SDK, the core Cera is built on (ARCHITECTURE.md, "Proton's SDK").

- **From:** [ProtonMail/clients](https://github.com/ProtonMail/clients), Proton's public mirror, revision `2ecb794`
  (2026-06-24).
- **License:** AGPL-3.0-only (`proton-sdk/project/mail/rust/LICENSE`), as Cera.
- **What was taken:** the paths the public crates need, and nothing else (`taken` in `upstream.toml`), with
  `git archive 2ecb794 <those paths>` from a clone of the mirror, unchanged before the patches.
- **Which revisions Cera follows:** Proton's release tags (`mail-uniffi-v…`), never `main` between them (decided
  2026-12-25): a tag is what Proton ships in its own apps. `2ecb794` is `main`, newer than the last tag when taken,
  so Cera stays on it until a newer tag appears. Each update ships in a beta first, since the SDK's migrations cannot
  be undone (ARCHITECTURE.md, "Risks taken knowingly").

### Cera's patches

Each is a file in `patches/`, applied in order from inside `proton-sdk/` with `git apply`. The tree here has them
applied. `proton-sdk/Cargo.lock` is the original as
Cargo prunes it after 0001 (no version moved), used only when the SDK is built on its own.

| Patch | What and why |
|---|---|
| `0001-trim-workspace-to-public-crates.patch` | Removes the workspace members and dependencies whose folders the mirror leaves out (Calendar's, accounts' and payments' internal crates). No public crate depends on them |
| `0002-no-internal-crates-io-proxy.patch` | Stops sending crates.io through Proton's internal proxy (`nexus.protontech.ch`) |
| `0003-fork-payload-with-associated-data.patch` | Decrypts fork payloads of every version Proton's sign-in page makes: 2 and 3 bind the associated data `"fork"`, which the SDK did not pass ("Signing in"). Its tests decrypt payloads made by Proton's own AES-GCM code (`tools/fork-vectors/`). A payload too short for a 16-byte IV is an error rather than a panic |
| `0004-changeable-event-loop-interval.patch` | Lets the event loop's interval change while it runs (`EventPollConfigService::set_automatic_interval`): the service holds it in a watch channel and each account's loop restarts its timer on a change, polling next one new interval from then; `restart_automatic_interval` restarts every loop's timer at the interval it has. Cera polls less often with no window open (ARCHITECTURE.md, "Notifications and running in the background"), and Refresh, having asked each account's next poll itself, moves the loops' next poll one interval on ("Refresh") |
| `0005-keep-every-exdate.patch` | Keeps every EXDATE line of an event (`VEvent::exdates`, a list): the parser kept the last and reported the rest as duplicates, though RFC 5545 allows several and Proton's web calendar writes one per excluded occurrence. The iCal crate's acceptance snapshots change only in that field's name and shape |
| `0006-fork-failure-carries-protons-answer.patch` | Passes on why asking Proton for a fork failed (`LoginError::FlowLogin` with Proton's answer) instead of `LoginError::InvalidState`, which hid it: a refused client version (5002) and a network failure looked the same. Cera tells the person which (`SignInError::ClientRefused`, `Offline`; ARCHITECTURE.md, "Using the SDK") |
| `0007-a-replaced-session-is-no-sign-out.patch` | Stops the session observer from taking a replaced session for a sign-out. An account keeps one session (`v005_unique_session_per_user`), so a fork pulled for an account already kept replaces its session; the observer saw the old one deleted, cleared the account's mail cache and ended every session it had, the new one too. Now it does so only when the account is left without a session. Cera's put-back of a kept session relies on it (ARCHITECTURE.md, "Using the SDK") |
| `0008-encrypted-stores.patch` | Encrypts every database the SDK keeps on disk with SQLCipher: `StashConfiguration` takes an optional raw key, given first on each connection with the page size SQLCipher keeps; the account store, each account's mail store and the post-sign-in check open with `Context::stash_key`, derived from the keychain's session key (`SessionEncryptionKey::stash_key`, SHA-256 with a label), so the keychain still holds one item. Cera builds SQLite as SQLCipher (`libsqlite3-sys`'s `bundled-sqlcipher`) and encrypts plain stores in place (`cera_core::stores`). The SDK's benches gain `key: None` |
| `0009-a-dropped-pool-closes-its-connections.patch` | A dropped connection pool waits (2 s at most) until its workers have closed their connections, counted from before each worker starts; `Stash` keeps its pool last, so its senders are gone first. Workers closed their connections on their own threads after the pool was gone, and SQLCipher's clean-up at exit freed what a close uses: a process that dropped a store just before it ended crashed (the tests, every run) |
| `0010-one-fetch-of-a-body-at-a-time.patch` | Lets one fetch of a message's body run at a time, per account context and message: a read that comes while the SDK's prefetch of the same body is on its way waits for it and finds the body in the cache, or, when the prefetch failed for Proton's answer or its absence (after its retries), fails the same way at once rather than retrying from the start. Listing a page queues a prefetch of every listed body, so opening a message right after listing fetched its body twice, and up to eight times when Proton was failing (ARCHITECTURE.md, "Using the SDK") |
| `0011-a-deleted-contact-answers-its-code-alone.patch` | Reads Proton's answer to deleting contacts as Proton writes it: each contact's answer is its code alone (`{"Code": 1000}`), with an error and details only for one it could not delete, but the SDK's type required both, so every delete "failed" after Proton had done it, and the SDK put the contact back in the list (found with lab account A; ARCHITECTURE.md, "Using the SDK") |
| `0012-a-public-send-of-an-invite-ics.patch` | Makes public what the SDK uses to mail an answer to an invitation, for an organizer's own mails: `send_ics` sends an event's `invite.ics` (`text/calendar; method=request` or `cancel`) with a plain-text body from one of the person's addresses through Proton's direct send, as the web calendar sends invitations, updates and cancellations, and keeps the sent message; `ics_send_preferences` asks once how each attendee gets it, so the organizer also finds the Proton attendees' keys there, as the web calendar uses one lookup for both ("Calendar", invitations) |
| `0013-a-date-in-a-date-time-exdate-list-kept.patch` | Keeps a bare date in a date-time EXDATE list (read at the day's start, with a warning) instead of dropping it with an error: Exchange writes such lists for an all-day series, and its days alone count there, as the web calendar links each EXDATE to an all-day start's day, which `cera_calendar::recurrence` does too. A list of bare dates alone reads as dates. The iCal crate's 368 tests pass; only the `multiple-exdates` snapshot changes, now holding all eleven entries |
| `0014-searches-with-tokens-in-one-place.patch` | Lets a search ask for more than keywords and look in one place, as Proton's API does and the web app's search uses: `SearchOptions` gains `from`, `attachments`, `begin` and `end`, sent as Proton's `From`, `Attachments`, `Begin` and `End` on every page (a next page ends where the last did, or where the search does if earlier), and `MailScroller::search_in` searches one place (a local label ID) from its first page, where `search` covers All Mail and `change_label` would ask a second time. A search that asks for more than keywords skips the on-device index, which knows only keywords. A server's page shorter than a page was its last, so no next page is fetched ahead after it: every search of fewer results than a page asked Proton twice. The SDK's search tests that counted that second request count without it (Cera's search field, ARCHITECTURE.md, "Using the SDK") |
| `0015-a-request-guard-before-each-request.patch` | Lets Cera ask a guard before each request an account's session sends (`Session::send_impl`): `session::Config` carries an optional `AccountGuard` (a `RequestGuard` and the account's user ID), which `Context::new_api_session` sets for every session with an account once `Context::set_request_guard` has given one; a guard's error refuses the request unsent. A session with no account (signing in) and the sign-in and sign-out flows, which send on the client directly, ask none. Every request of an account passes there, the SDK's and Cera's own; no layer of `muon`'s could, since its auth layer turns an inner layer's error into a network failure (ARCHITECTURE.md, "The request guard") |
| `0016-an-attachment-cache-for-each-account.patch` | Writes each account's decrypted attachments in its own folder, `{mail cache}/{user ID}/attachments/{local ID}/{name}`, instead of one `attachments` folder for every account: the local ID counts from 1 in each account's own store, so two accounts' attachments of the same ID and file name were one file, and an account's clean-up (by its own records) could delete another's. The folder goes with the account on sign-out, as the rest of its mail cache does (`MailContext::delete_account`). Cera clears every account's attachments when the core opens and closes (ARCHITECTURE.md, "Using the SDK") |
| `0017-attachments-kept-encrypted-across-runs.patch` | Keeps each attachment fetched from Proton as Proton sent it, its data packet still encrypted to the account's key (the key packets are in the store), in `{mail cache}/{user ID}/kept-attachments/{local ID}`, and decrypts it on each read: `content_data` (an inline picture, an invitation, a forward's or upload's data) into memory, `content_path` (a file opened or saved) into the account's `attachments` folder, made `0700`, which Cera clears at each start and stop. Each kept file is a magic line, the SHA-256 of the packet and the packet; one that fails the check or does not decrypt is removed with its record and fetched again once. The cache's record and its eviction count the kept file; a kept file copied for an inherited draft attachment stays encrypted. The SDK's invitation check reads the `.ics` into memory. Adds `sha2` (already in the workspace) to `mail-common`, a line in `Cargo.lock`. Before it, Cera's rule of no decrypted file beyond a run made every picture be fetched again at each start (docs/design/caching.md, step 2; ARCHITECTURE.md, "Using the SDK") |
| `0018-a-page-that-brings-nothing-stops-the-asking.patch` | Stops the mail scroller asking Proton for the same page again and again when pages bring nothing though the label's count says more is left (a stale count, a page that lands short of it): it asked again at once by itself when online, and again on every store write while the list was short of a page (`try_fetch_first_page`), with no limit but Cera's request guard. After `MAX_EMPTY_PAGES` (three, as Proton's web client stops loading a list after three tries of the same request, `MAX_ELEMENT_LIST_LOAD_RETRIES`) pages in a row that came back from Proton with nothing, `fetch_more` asks for no more until the scroller's counts (seen, synced, total) change or the list is reset, and logs it once. A fetch offline or refused by the guard sends nothing and does not count, so a list held offline goes on when it is back. `sync_next` also says whether the page it waited for came back (ARCHITECTURE.md, "Using the SDK") |
| `0019-a-search-asks-for-to-and-subject.patch` | Adds `to` and `subject` to `SearchOptions`, sent as Proton's `To` and `Subject` on every page of a search as `From` is (patch 0014), and counted with it in `keywords_only`, so a search that asks for either skips the on-device index too. Cera's To and Subject tokens (DESIGN.md, "Search"; ARCHITECTURE.md, "Using the SDK") |
| `0020-the-content-index-fill-fetches-twenty-bodies-to-a-request-paced.patch` | Makes the historic fill of the SDK's content index (`mail-historic-ephemeral-load`) read as the web app's content search does: a page of sixty messages' metadata (`EPHEMERAL_HISTORIC_LOAD_BATCH_SIZE`, the SDK's twenty) and their bodies twenty to a request (`ProtonMail::get_messages_batch`, `POST mail/v4/messages/batch`, `MAX_MESSAGES_BATCH`, with `Priority: u=7`), each body, which Proton sends there as binary OpenPGP without its address, armoured and decrypted with the metadata page's address, where it fetched each body alone, eight at a time. Each batch of twenty is its own unit, its index blobs, metadata, the All Mail checkpoint and its progress in one transaction, and a run keeps the messages it has done (`Done`, `ephemeral_index_batch_skipping`), so the walker's retry of a page after a failure fetches none of their bodies again and a later run resumes after the last batch written: the SDK advanced the checkpoint once per page and so required the page to be one batch. A message missing from the answer, or whose body cannot be read, is counted as a skipped body, as a failed fetch was. The walker and the batch ask an optional `HistoricFetchPace` before each request (`HistoricMailboxWalkerConfig::pace`, `ContentSearchIndexingOrchestratorConfig::pace`, replacing `concurrent_body_fetches`); its `false` ends the run as cancelled, its checkpoint kept, so the next start goes on. And it makes a stored body be queued for the index only while the account's content search is on (`search_index_intents` cleared of `index` intents while `enabled` is 0): the provider is given to `MailContext::new` for every account, so with it every body any account stored was queued and indexed, switch or not. Adds `base64` (in the workspace) to `mail-historic-ephemeral-load`, a line in `Cargo.lock`. Cera's Search Message Content (docs/design/caching.md, step 5; ARCHITECTURE.md, "Using the SDK") |
| `0021-a-search-that-asks-proton-alone.patch` | Adds `proton_only` to `SearchOptions`: the hybrid search scroller then asks Proton's search alone, as it does for a search with tokens, and never the on-device index. Cera searches the index itself and shows where each result was found (`cera_core::searching`), and so never reaches the SDK's fetch of index matches the store cannot resolve, one request each, up to a hundred (ARCHITECTURE.md, "Using the SDK") |
| `0022-an-action-taken-while-data-was-on-its-way-is-rebased-onto-it.patch` | Keeps what an action changed when data asked of Proton before the action was sent is saved after the action left the queue: the queue keeps the actions its executors saw Proton take (five minutes, 512 at most, in the order they left), `Queue::executed_mark` says where they stand, and `Queue::rebase_in_since` replays the ones taken after a mark, then the queued ones as `rebase_in` does. The list's pages (messages and conversations, first, next and previous), the backward sync's pages, a conversation's fetch and a message's fetch (the body prefetch's too) take a mark before their request and rebase since it. `rebase_in` replays only the queued actions, so a message marked read while a page of its list was on its way was saved unread again, until an event said otherwise (or never, on the fake Proton, which sends no event). An action is recorded in the transaction that removes it, so a save sees it queued or taken. Its test is the action queue's `an_action_taken_while_data_was_on_its_way_is_rebased_onto_it` (ARCHITECTURE.md, "Using the SDK") |
| `0023-many-contacts-named-load-the-list-once.patch` | Makes the contacts' event source (`ContactEventCache::fetch_contacts`) ask no more than Proton's web app does (`updateCollectionAsyncV6`, `n = 6`, counting every entry of the event, deletes included): for an event of more than six entries naming more than two contacts to fetch, it loads the list and its addresses once, paged as the SDK's own list load (`Contact::fetch_listed`, a thousand to a page, so two requests at least), and takes the named contacts from it, one the list lacks left out as one Proton no longer has; otherwise it fetches each (`GET contacts/v4/contacts/{id}`), once however often the event names one, so seven deletions cost nothing and one made among six deleted one request. It fetched each, all at once, so 120 contacts imported or synced cost 120 requests at the next poll where the web app asks two. The list has no cards: a contact whose `ModifyTime` is the one the store holds keeps its stored cards (`Contact::keep_unchanged_cards`, in `handle_event`), and one changed since is saved without them, fetched whole when next read (`sync_with_card`) (ARCHITECTURE.md, "Using the SDK") |
| `0024-a-file-name-that-fits-the-disk.patch` | Makes `sanitize_filename`, which names each attachment the SDK decrypts for opening, write a name the disk takes and that names no folder: both separators, NUL and control characters made `_`, leading dots and surrounding spaces taken off (so `.` and `..` name nothing), cut to 250 bytes on a character's boundary with a short extension kept, and `attachment` for a name left empty. It replaced only the platform's separator, so a name past 255 bytes (86 Chinese characters) could not be written and Open failed, and `..` named the folder above. Cera's own `files::safe_name` keeps the same rule for Save and a drag (ARCHITECTURE.md, "Using the SDK") |

## Following Proton's changes

`cera-upstream` (`tools/upstream`) compares the revision recorded for a source with a newer one. Clones live in
`../proton-ref/` (`clone` in `upstream.toml`); a revision they lack is fetched alone.

```sh
cargo run -p cera-upstream -- report sdk --to <tag or commit>    # or webclients; the newest if --to is left out
cargo run -p cera-upstream -- todo sdk --to <tag or commit>      # the checklist the update takes
cargo run -p cera-upstream -- diff webclients shared/cera-calendar/src/recurrence.rs --to <revision>
cargo run -p cera-upstream -- diff webclients shared/cera-calendar/src/recurrence.rs --to <revision> --imports
cargo run -p cera-upstream -- diff sdk shared/cera-core --to <revision> --named
cargo run -p cera-upstream -- check --clones
cargo run -p cera-upstream -- bump webclients <revision>
```

A report gives the two revisions' dates and tags (`proton-calendar@5.0.149.0`), then, for each part of Cera that
uses the source, the files changed under what it uses, tests apart and the ones Cera's patches touch marked. For the
SDK it also applies Cera's patches to the new revision and lists the crates that moved in its `Cargo.lock`. `diff`
shows the change under one use: what to read before changing that part of Cera.

Proton moves files between packages often. A recorded file that went is paired with an added file of the same name
(or `x/index.ts` with `x.ts`) when git finds them at least 20% alike: the report lists it as `R old → new`, its diff
shows only what changed, and `bump` rewrites the path in the record. For a ported source the report also follows each
recorded file's imports one step (`--imports` shows those diffs), since a port's behaviour can change through a
helper. For a vendored crate, `--named` narrows the diff to the files defining what Cera's code names from it.

`todo` turns the same comparison into the update's checklist, numbered, one item per broken or affected patch, per
part of Cera whose upstream changed, for the dependencies and for each closing step. The `follow-proton` skill
(`.claude/skills/follow-proton/SKILL.md`) says how to work each item; an agent updating Cera follows it.

For the web apps, in short:

1. `report webclients`; for each use that changed, read its `diff` and bring Cera's port along, with its tests
   (a port's tests are Proton's, so their changes say what behaviour moved).
2. `bump webclients <revision>` in the same commit.

The mirror's `main` is a snapshot (2026-06-24 when taken); the SDK's releases are tags (`mail-uniffi-v0.167.4`,
2026-06-11), snapshots of their own, so compare with the dates in view: a report says when it compares backwards.

### Updating the SDK

1. `report sdk --to <revision>` and keep it for the commit.
2. Take the same paths from that revision into a clean `proton-sdk/`.
2. Apply the patches in order; refresh any that no longer apply, and say why in the commit.
3. Copy the new `proton-sdk/Cargo.lock` over Cera's root `Cargo.lock`, then build, so Cera resolves as Proton does.
4. Run the gate and the contract checks. Inside `proton-sdk/`, run the tests of the crates the patches touch
   (`cargo test -p <crate>`, with `CARGO_TARGET_DIR` set to `target/sdk` in Cera's root). Clippy there fails on
   Proton's own code with a newer toolchain than Proton's, so check the patched files with
   `cargo clippy -p <crate> --all-targets -- --cap-lints warn` and read only what concerns them. The SDK's database migrations cannot be undone, so an update ships in a beta
   first (ARCHITECTURE.md, "Risks taken knowingly").
5. `bump sdk <revision>`, and `check` (also part of the gate).

Cera's root `Cargo.toml` and `.cargo/config.toml` carry what the SDK's own root would give it from inside its
workspace: the `proton` registry and the `mail-muon` patch.
