# third_party

What Cera takes from Proton, the SDK copied here and the web apps' code ported into Cera, is recorded in
`upstream.toml`: each source, the revision taken, and which part of Cera uses which of its files. The gate holds the
record to the tree ("Following Proton's changes", below).

## How a copy is held

Proton's code is committed here, not fetched at build time (maintainer, 2026-12-31): a build is made from a clean
worktree of one commit, which is then its whole input; Proton's public mirrors are not archives (Meet's leaves a
submodule's pointer out, and a mirror can be rewritten or withdrawn); the licences ask that the source of what Cera
ships be at hand; a Flatpak builds offline; and every agent's worktree has the code with its checkout, to build and
to read, with no network. What keeps that from drowning a review:
- **A copy comes in as its own commit, unchanged from Proton's revision,** and Cera's changes come after it as
  numbered patches (`patches/`, one file each), so a review reads the patches alone.
- **Only what Cera builds is copied:** the paths its crates need (`taken` in `upstream.toml`), never a whole
  workspace with the mobile apps' bindings and tools beside it.
- **The copies are kept out of diffs** (`.gitattributes`: `-diff linguist-vendored`), so `git diff`, `git show` and
  the line counts of a change skip them; `git diff --text` shows them when wanted, as making a patch does.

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
| `0025-a-draft-keeps-its-links-as-written.patch` | Keeps a draft's links as the person wrote them: `maybe_sanitize`, which every save and every draft opened passes through, ran the paste's whole clean-up and so took the UTM tracking parameters out of the person's own links (`strip_utm`); it now does the rest of it (Proton's schemes, `noreferrer`, the allowed tags, the dark mode's inline colours) and leaves the links. Proton's web app cleans links only when a message is read (`useInitializeMessage`), never in the composer; a pasted body is still cleaned by `sanitize_pasted_content`. Its test is Cera's `a_draft_keeps_its_links_as_written` (ARCHITECTURE.md, "Using the SDK") |
| `0026-an-account-asks-its-feature-flags-once.patch` | Makes the feature flags' background task (`FeatureFlagsService`) ask no more than the person's use needs: it waits five seconds (`FIRST_ACCOUNT_WAIT_SECS`) for an account to open before it asks the flags of no account, so a start with a kept account asks the account's alone, and it asks each open account once a round, an account added asking its own and not every open account's again (the set of accounts asked is cleared at the ten minutes' round and on coming to the foreground after the minute's throttle). Unleash's flags were asked twice at every start, and a second account opened asked the first one's again (ARCHITECTURE.md, "Using the SDK"; `guard.rs`, `a_start_asks_the_feature_flags_once`) |
| `0027-a-process-waits-for-search-workers-closing.patch` | Keeps a list of the search index workers that have not ended (`user_context.rs`), each with its context's cancellation token, and gives `wait_for_closed_search_workers(timeout)`, which returns once every worker whose context was closed has ended with its store. A worker is a thread of its own that nobody joins: a process ending while one closed its store crashed in SQLCipher's clean-up at exit (`sqlcipher_free`, after the last test of the core's test binaries, about one run in a few hundred). Cera calls it from an `atexit` handler (`stores::ready`) |
| `0028-an-answer-carries-a-note.patch` | Lets an answer to an invitation carry a note to every participant, as Proton's web calendar's Reply with a Note does (`RsvpSection.tsx`): `RsvpEvent::answer_with_note` seals the note with the event's session key (`CalendarEventDecryptor::session_key`, made public), signs it with the address's primary key under the critical context `calendar.rsvp.comment.{UID}` and sends it as the attendee's `Comment` (`{Message, Type: 1}`, `CalendarAttendeeComment`) in the same `PUT …/attendees/{id}` as the answer (`update_calendar_event_attendee_answer`; `update_calendar_event_attendee_status` sends none, as before); the reply mailed to the organiser says it in its body and as the ics's `COMMENT`. A note that cannot be sealed is `RsvpError::NoteNotSealed`. The SDK had no way to send one (ARCHITECTURE.md, "Using the SDK") |
| `0029-an-answer-keeps-the-persons-reminders.patch` | Sends the reminders an invitation's copy has back with an answer where the SDK's plan skipped them (`plan_event`, `CalendarNotificationsUpdate::Skip`): Proton takes a personal part without `Notifications` as asking for the calendar's, so a first Accept or Maybe, or Yes after Maybe, set the calendar's reminders in place of the ones the person set (found on the VM, 2026-12-31). The web calendar's answer sends the ones the event has (`getChangePartstatActions.ts`). Its tests are the SDK's `rsvp::answer::basic` (a case with the person's own) and Cera's `an_invitations_reminders_are_the_persons_own` (ARCHITECTURE.md, "Using the SDK") |
| `0030-a-sandboxed-files-quarantine-kept.patch` | Keeps the quarantine mark the system gives a file a sandboxed process writes (`FileQuarantineXattr::set_quarantine_xattr`, macOS only): the sandbox refuses a change to `com.apple.quarantine` (EPERM), so the SDK's own mark failed every attachment it wrote in Cera's core process on the Mac, an invitation's, a reply's, an update's and a cancellation's `invite.ics` among them, and none of those mails went, nor the change that waited on its mail (found on test VM 2, 10E3). A file already marked is left as it is; one with no mark gets the SDK's. Nothing changes on Linux, where the setter does nothing (ARCHITECTURE.md, "Using the SDK") |
| `0031-a-request-on-its-way-is-counted.patch` | Tells the request guard when each request it let through ends, answered or failed (`RequestGuard::ended`, called from `Session::send_impl` as the send's future ends or is dropped), so Cera knows how many requests are on their way. Nothing changes for a guard that does not listen (ARCHITECTURE.md, "The request guard", "Counting requests") |
| `0032-background-work-counted-and-a-held-clock.patch` | Counts the SDK's background work (`Context::background_work`, `background_work::BackgroundWork`): each piece is counted from the moment it is due until it has asked, or handed on what will ask: an account's event loop's poll, the prefetch jobs until the prefetch task has queued them, a mail list's command until its worker has handled it (or the list has closed) and each page task it starts, a search's page, an opened account's feature flags until a round that saw the account has asked them. Lets a test hold the event loops' clock (`EventPollConfigService::hold`): each loop polls when its account opens and then only on `tick`, and the feature flags' first round waits for an account or a tick rather than five seconds. With patch 0031 and the action queue, Cera knows when every request already caused has been made, at any load (`cera_core::settle`; ARCHITECTURE.md, "Counting requests"). Nothing changes while no test holds the clock; the counts are atomics |
| `0033-what-a-polls-pages-supersede-asked-once.patch` | Asks once, at the end of an event poll, what the SDK asked after each page although only the last answer is kept: both label counters after each mail page that names a message or a conversation (or makes a label), and the user's settings after each core page that names them. A page marks them due (`LabelCountersDue`, `UserSettingsDue`), and `EventLoopService::on_poll_end` runs the asks after the poll, a failed one too, since the pages before a failure are kept; still due if Proton could not be asked. A start after a day away on the Mac test VM (2026-12-31) asked each counter fifteen times in nine seconds; on the fake Proton fifteen mail pages and five settings pages asked 122 requests, now 90 (ARCHITECTURE.md, "Using the SDK") |
| `0034-an-account-already-gone-changes-no-map.patch` | Makes `UserContextMap::remove` tell of a change only when it removed an account: an account Proton had signed out and the SDK had already closed, forgotten after, woke the global feature flags' task for a round that asked Proton again (ARCHITECTURE.md, "Using the SDK") |
| `0035-a-body-transformed-without-its-tracker-pass.patch` | Adds `DecryptedMessage::transformed_without_tracker_pass`, the body transformed as `transformed` does with no tracker pass spawned, which `transformed` now calls before spawning it. Cera runs the pass itself, one for each message however often it is opened at once (`cera_core::privacy`): a body opened twice at once checked its links through the image proxy twice (ARCHITECTURE.md, "Using the SDK") |
| `0036-a-next-page-asks-its-first-conversations-messages-once.patch` | Makes the conversation scroller's next page (`fetch_conversations_and_messages`) leave out the messages of the conversation it starts at: Proton answers a page after an anchor with the anchor first, whose messages the page before had fetched, so a list's second page asked them twice (ARCHITECTURE.md, "Using the SDK") |
| `0037-a-stored-body-indexed-from-the-store-by-the-fill.patch` | Makes the content index's historic fill (`ephemeral_index_batch_skipping`) index a body the store already holds (the prefetch of new mail, a message opened) from the store: it queues the message for the search worker in the sub-chunk's transaction, counts it as indexed, and asks Proton's batch only for the rest. The fill asked again for every body the prefetch had stored (ARCHITECTURE.md, "Search Message Content") |
| `0038-a-core-context-that-fails-says-why.patch` | Makes the test context's "failed to create core context" panic (`test_utils::test_context`) print each cause of the error in its chain and its debug form, where it printed the outermost message alone. Tests only |
| `0039-a-recipients-keys-asked-once-and-counted.patch` | Looks up a draft's recipient once where the SDK looked it up twice (`ValidatingRecipientList`): a recipient added, or the list checked again, was validated in one task and its privacy lock calculated in another, both asking `GET core/v4/keys/all`, and a failed answer (which the public key cache does not keep) was asked again. Now one task validates and then calculates the locks of the addresses that validated, from the cache the validation filled; one that failed gets the default lock with no request. Each task is counted as the SDK's background work (patch 0032) until its answers are handed back, so Cera knows when a draft's lookups are done (ARCHITECTURE.md, "Using the SDK", "Counting requests") |
| `0040-a-sign-outs-trailing-work-counted.patch` | Counts what a sign-out leaves running as the SDK's background work (patch 0032): the network monitor's check, which a request that finds the network gone (a refused refresh) makes due, counted from then until its first ping has asked (`NetworkMonitorService::set_work_counter`, `Dues`); the logout the session observer starts for a deleted session, counted from before the event is told until the logout ends; and the feature flags' round that an account closing wakes (`FeatureFlagsService::account_closing`, from `Context::remove_active_user_context`), until the round has read the map. The sign-out's six requests came after Cera's count said done, so a test could count them only by waiting (ARCHITECTURE.md, "Counting requests") |
| `0041-a-drafts-read-receipt.patch` | Lets a draft ask for a read receipt, as Proton's web composer does: `Draft::receipt_request` (false for a new draft or a reply, read from the message's `RECEIPT_REQUEST` flag for a draft opened), `receipt_request()` and `set_receipt_request()` on the draft's actor, carried by each save in the message's `Flags` (65536, as Proton's web composer sends it; `DraftFlags` too, the SDK's own field, which Proton does not keep it from, found on the lab 2027-01-01) and set on the stored message, so a draft opened again reads it back. The SDK sent `DraftFlags` 0 always and no `Flags`. The SDK's draft tests gain `flags: 0`. Cera's Request Read Receipt (DESIGN.md, "The composer") |
| `0098-a-sign-out-is-no-sign-the-network-is-gone.patch` | Stops the network monitor taking a session Proton refused for the network gone: `mail_muon::Error::answered` is true for what the auth layer itself found (a refused session, a refresh Proton answered with its refusal, its own store; not an inner transport error, nor Proton's 5xx), and the monitor's `on_recv_err` reports no `Offline` for such an error. The call that found a session refused returned `ErrorKind::Send`, which the monitor took for the network gone, and the check it made due (a session of its own and a ping) was asked only when the call's error reached the monitor before the logout ended its task: a sign-out asked 4 requests or 6, at random, and a banner said offline for a moment (ARCHITECTURE.md, "Using the SDK", "Counting requests") |

## proton-meet

Proton Meet's core, `proton-meet-core`, with the git dependencies it builds on, for native Meet (ROADMAP.md, "Proton
Meet inside Cera"; docs/design/meet-native-spike.md). It builds into `shared/cera-meet` behind that crate's feature
`meet`, which GNOME's app turns on for its Meet window (the app's feature `meet`, on by default), so every workspace
build and the gate build it.

- **From:** [ProtonMeet/mobile-app](https://github.com/ProtonMeet/mobile-app) `094c1b85` (2026-10-23), the public
  mirror of Proton Meet's mobile apps, whose Rust workspace (`rust/`) holds the core (1.3.11) beside the Flutter app.
- **License:** GPL-3.0 (`proton-meet/LICENSE`), compatible with Cera's AGPL-3.0. The dependencies keep their own
  notices beside them: Proton's `meet-client`, `meet-common` and `meet-type` GPL-3.0; `esdicawt`, `mimi-rs`,
  beltram's `ciborium` and `coset` forks Apache-2.0; nexun-foundation's `mls-rs` and OtaK's `mls-spec` Apache-2.0
  or MIT.
- **What was taken:** only the paths Cera builds, each source at the revision Proton's `rust/Cargo.lock` pins, with
  `git archive` (`taken` in `upstream.toml`): each crate's `Cargo.toml` and `src`, each workspace's root manifest, the
  licences and the READMEs a manifest names. Never the mobile apps' bindings (`frb`, uniffi, the FFI), the CLI, the
  fuzzers, benches, examples, tests or test vectors, or mls-rs's other crypto backends.

| Folder | Source, revision |
|---|---|
| `proton-meet/` (`LICENSE`, `rust/`) | `ProtonMeet/mobile-app` 094c1b85 |
| `proton-meet/vendor/client` | `ProtonMeet/meet-client` e613e48: the mobile app's submodule `vendor/client`, whose pointer the mirror leaves out (its URL is Proton's internal GitLab); e613e48 is the last commit before the mirror's, and its crates' dependencies are the ones the mirror's `Cargo.lock` lists |
| `proton-meet/deps/meet-common`, `meet-type`, `esdicawt` | `ProtonMeet/...` 37f4b951, 17ffbe38, 3437489 |
| `proton-meet/deps/mls-rs`, `mimi-rs` | `nexun-foundation/...` df9f89a, d33c7e0 |
| `proton-meet/deps/mls-spec` | `OtaK/mls-spec` a91b04a, branch `feat/draft-galore` |
| `proton-meet/deps/ciborium`, `coset` | `beltram/...` b5eb16c (`simple-value+cde`), 26e0d90 (`status-list`) |

Cargo loads every member a workspace root lists, so each trimmed workspace's members are trimmed to the ones copied
(patch `0001` of `meet`, `mls-rs`, `esdicawt` and `meet-common`); the targets a manifest declares from files not
copied (an mls-rs bench, say) are never loaded for a dependency, and stay. Cera's root `Cargo.toml` excludes
`third_party/proton-meet` from Cera's workspace, depends on `proton-meet-core` by path with its default feature
(muon's `unsealed`, as Proton's apps build it, which lets a test point it at a fake Proton), and sends each git URL
Proton's manifests name to its copy (`[patch."https://github.com/..."]`), so a build fetches no git repository;
`.cargo/config.toml` gives Proton's registry the name these manifests use, `proton_public`, beside `proton`.

The lock is Cera's. The crates the core adds are at the versions Proton's own lock has, but for `email_address`
0.2.9 (0.2.10 breaks `meet-identifiers`); Proton's crypto stays at the SDK's versions (patch `meet/0005`); and a few
of Cera's crates moved within their semver range because the core asks for it: anyhow 1.0.104, regex 1.13.1, rand
0.9.5, getrandom 0.4.3 and typenum 1.20.1, and the wasm crates Cera never builds.

What it costs the build (measured 2026-12-31 in the toolbox, 14 cores, a target folder of its own): the gate's
clippy of the workspace took 126 s clean with its tests and 65 s without; the feature's line after them added 67 s
clean (the core and the 150 or so crates it adds, checked, not linked). Incrementally it adds little: nothing changed, under a
second; `cera-meet` changed, under a second; `cera-core` changed, 4 s beside the workspace's 7. The workspace's own
builds are unchanged, since no member but `cera-meet` with its feature names the core. Cargo holds back lints
only for registry and git crates, never a path's, so the copy's own warnings (dead code, a deprecated alias in
Proton's crates) would show in every build; each is patched away below (W24P1).

### Cera's patches to Meet's core

Each source's are in `proton-meet/patches/<source>/`, applied in order from inside that source's copy with `git
apply` (for `meet`, from `proton-meet/` itself); the tree here has them applied. A source with none has a README
there saying so.

| Patch | What and why |
|---|---|
| `meet/0001`, `mls-rs/0001`, `esdicawt/0001`, `meet-common/0001` `-only-the-members-cera-builds.patch` | Lists only the workspace members copied: Cargo loads every member of a workspace whose crate it builds, and would fail on one left out |
| `meet/0002-the-store-is-ceras-sqlcipher-under-a-key.patch` | The core's store (each user's record and encrypted keys, `infra/storage`) on Cera's SQLite: `rusqlite` 0.38 without `bundled`, the version Proton's Mail SDK in Cera has, so its `libsqlite3-sys` is Cera's SQLCipher build and one `sqlite3` links into Cera's binary (the core pinned `=0.39.0` with its own bundled SQLite, which Cargo refuses beside Cera's: two packages link `sqlite3`). And the store encrypted: `App::new_with_store_key` takes an optional raw 256-bit key (`StoreKey`), given first on each connection with the page size, as Cera's SDK patch 0008 does; `App::new` keeps a plain store, as Proton's apps have it |
| `meet/0003-a-library-alone.patch` | Builds the core as a Rust library alone: the `cdylib` is the mobile apps' and the web's, and would be linked for nothing in each of Cera's builds |
| `meet/0004-ciboriums-fork-by-path.patch` | Names beltram's `ciborium` fork by path (with `esdicawt/0002`, `meet-common/0002`, `mimi-rs/0001`, `coset/0001`): Proton's workspaces patch crates.io's `ciborium` with the fork for everything, which in Cera's workspace would swap it under Proton's Mail SDK too (its search index). By path, only Meet's crates use the fork |
| `meet/0005-protons-crypto-at-ceras-versions-and-backend.patch` | Asks for `proton-crypto` 0.13.0, `proton-crypto-account` 0.19.0 and `proton-srp` 0.8.2 with Proton's Rust OpenPGP (`rustpgp`), as Cera's SDK has them, where the core asked for 0.13.2, 0.19.2 and 0.8.3 on the default gopenpgp (Go, and libclang to bind it): a newer requirement would move the SDK's crypto in Cera's lock, and one copy of Proton's crypto serves both. The core uses only the backend-agnostic providers |
| `meet/0006-a-request-observer-before-each-request.patch` | `App::set_request_observer`: a function asked before each request the core sends (its API through muon, the MLS service through reqwest, the MLS WebSocket), which may refuse it (`HttpClientError::Refused`), so Cera counts and guards Meet's requests as it does the SDK's. Requests muon makes on its own (a token's refresh, an unauthenticated session) pass it by |
| `meet/0007-no-clear-display-name-in-the-access-token-request.patch` | `fetch_access_token` no longer sends the joining name in the clear (`DisplayName`) beside the sealed one (`EncryptedDisplayName`): the access-tokens request has the sealed name alone, as Proton's web client sends it (`packages/meet/api/meetSrpRequests.ts`), so the name stays readable only to the meeting's members. The parameter stays in the core's signature, unused |
| `mls-rs/0002-async-without-a-rustflag.patch` | Gives each crate of mls-rs that reads `cfg(mls_build_async)` a `build.rs` that sets it, and its async-only dependencies as `cfg(all())`: Proton's workspaces pass `--cfg mls_build_async` in their `.cargo/config.toml`, which Cargo reads only from where it runs, never for a dependency, and a flag in Cera's own config would rebuild all of Cera (and leave a build with `RUSTFLAGS` set without it) |
| `esdicawt/0002`, `meet-common/0002`, `mimi-rs/0001`, `coset/0001` `-ciboriums-fork-by-path.patch` | As `meet/0004` |
| `meet-common/0004`, `mls-rs/0003`, `meet-client/0001` `-dead-code-cera-does-not-build-kept-and-said.patch` | The dead-code warnings of the copy's crates that Cera builds (`meet-identifiers`' `time.rs`, `mls-rs-crypto-hpke`'s `kem_combiner.rs`, `identity`'s `mock_issuer.rs`): the code is used by Proton's other builds, so each item keeps its place and takes `#[allow(dead_code)]` with the reason beside it, and a change at Proton applies without a conflict (D-0073: a warning left says its reason where it is left) |
| `mimi-rs/0002-ciboriums-require-exact.patch` | `mimi-content` names `ciborium::tag::RequireExact`, which the fork's deprecated alias `Required` stands for |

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

### Following Meet

Meet has two sources, each followed as the SDK and the web apps are, and the same commands work on both:

- **Meet's core and its git dependencies** (`meet`, `meet-client`, `meet-common`, `meet-type`, `esdicawt`, `mls-rs`,
  `mimi-rs`, `mls-spec`, `ciborium`, `coset`), vendored in `proton-meet/` with Cera's patches. `meet` is
  `ProtonMeet/mobile-app`, a mirror that moves rarely, so its newest is usually the revision Cera has. A dependency
  has `pinned_by = "meet:rust/Cargo.lock"` in `upstream.toml`: what Proton ships is the commit the mobile app's lock
  pins, so `report`, `todo` and `diff` on it go there when `--to` is left out, never to the dependency's own branch
  head. Follow the mobile app first, and a dependency only as its lock moves. `meet-client` is a submodule the mirror
  leaves out, with no pin to read: its newest is compared as it is, and a change that is only a lint or a mock is not
  a reason to move.
- **Meet's web client** (`applications/meet/`, `applications/meet-desktop/` and `packages/meet/` in WebClients) is
  part of the `webclients` source. The parts of Cera that follow it (`cera-call`'s frame keys and room,
  `cera_core::meeting`, `cera-meet`'s meeting, Calendar's Meet link) are uses of it, so `report webclients` lists a
  change to Meet's web client under the part of Cera that follows it. The web client runs Meet's core as a WebAssembly
  package (`@proton-meet/proton-meet-core` in `applications/meet/package.json`, 1.4.3 on 2026-12-31) newer than the
  mirror's (`rust/crates/meet-core`, 1.3.11 on 2026-10-23): the web client says what Proton's servers now expect.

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
