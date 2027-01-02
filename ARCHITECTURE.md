# ARCHITECTURE

How Cera is built and why. [PRINCIPLES.md](PRINCIPLES.md) holds the invariants. Every choice here is stated with its
reason; where a question tends to come back, the alternative that lost is named. Claims not yet checked against
Proton or a real desktop are marked *unverified*, and the check is in ROADMAP.md.

It goes by layer: what Cera is; the process and its windows; accounts and sign-in; the core (Proton's SDK and what
Cera adds); mail, calendar and contacts; how state reaches the windows; Linux; the Mac; testing and releases.

## What Cera is

Cera ("Cera for Proton") is one native app for Proton Mail, Proton Calendar and Proton's contacts, on GNOME (GTK 4
and libadwaita) and the Mac (SwiftUI and AppKit), on one core in Rust. It works as Proton's web app does, on the same
API, online first. It is not an IMAP client and does not use Proton Mail Bridge.

**Why:** Proton's desktop app is its web app in Electron, and there is no native client for GNOME or the Mac. Bridge
gives IMAP to other mail apps, but only on paid plans, and with none of Calendar.

Order of platforms: GNOME first, the Mac next, the way Vox Nubis went. No iPhone or iPad: Proton's own apps there are
native already.

## The process and its windows

Cera is one owner of the accounts: one process holds every session, the store and all fetching, with an icon in the
menu bar (the top bar's tray on Linux) and a window each for Mail, Calendar and Contacts. On Linux that process is the
app, and "Cera Mail", "Cera Calendar" and "Cera Contacts" name its windows and the three launchers they show under. On
the Mac the three are apps of their own, each with its own Dock icon, over one background process that owns what the
Linux app's process owns (maintainer, 2026-12-29; [docs/design/mac-process-model.md](docs/design/mac-process-model.md)).

**Why one owner of the session, not two:**
- **One sign-in, with no fighting over it.** Proton rotates the refresh token on each refresh, so two processes
  sharing one session sign each other out. One process owns each account's session outright.
- **Calendar needs Mail.** Invitations and their answers travel as encrypted mail, and both need the contacts.
- **Proton's own desktop app does the same:** one session, with Mail and Calendar in it.
- **A Flatpak stays possible.** Two Flatpaks cannot share keyring items; one app has no such problem.

**What it costs, and how each platform takes it:**
- **Three icons in the dock on both.** The Mac gives one Dock icon to a process, so Cera Mail, Cera Calendar and Cera
  Contacts are three app bundles there, clients of one core process (an app with no Dock icon, started through Launch
  Services) over a socket in their App Group's container, holding no session (docs/design/mac-process-model.md). On
  GNOME each of the three is an app of its own to
  the desktop: `Cera Mail`
  (`dev.hviid.Cera.desktop`, `Exec` `cera --mail %U`), `Cera Calendar` and `Cera Contacts` (`dev.hviid.Cera.Calendar.desktop` and
  `.Contacts.desktop`, `Exec` `cera --calendar` and `--contacts`, no `StartupWMClass`), each with its own dock icon,
  running dot and pin, and its own entry in Alt+Tab. Still one process: a second is never started, the first one's
  `HANDLES_COMMAND_LINE` takes the argument, and each Calendar or Contacts window tells the desktop it is its launcher's
  app (`linux/cera/src/dock.rs`, "The app ID of each window" below). On GNOME, the `.desktop` file's actions (right-click on the icon) open Mail, Calendar or Contacts, as do the tray's
  menu and the search provider. On the Mac, the menu bar extra, the Dock menus and the Window menu do.
- **GNOME has no tray of its own.** The tray icon is a StatusNotifierItem, shown where the desktop has a tray (KDE,
  or GNOME with the AppIndicator extension), as in Vox Nubis. Without one, Cera runs on in the background through the
  Background portal, and a notification or launching it again brings a window back.
- **Closing the last window does not quit.** Mail must still notify and reminders must still fire. Quit is in the
  tray's and the app's menus.

**Where the windows are kept (GNOME).** `cera_core::windows` holds `windows.json` in the app's folder: per window kind
(Mail, Calendar, Contacts, Viewer) its last size and whether it was maximized, and the set of kinds open at the last
quit, the place inside each of the three (Mail's sidebar row and the message shown, the Calendar's view and day,
with when it was left so the day is kept only for an hour and the window opens on today after that,
`CalendarPlace::opening`; Contacts' group and contact), and each window's layout (`Layout`: whether the sidebar shows, as Contacts' groups
hide with F9, and the list's width, which Mail's and Contacts' dividers keep within the limits of the kind's `Column`;
a width outside them in a file is brought inside). It is the person's, not an account's: an account comes into it only as the user ID that
a kept place is keyed by (`kept_key` and `key_from_kept` turn a sidebar row's account position into the key and back,
so a place of an account no longer open falls back to the first place, never to another account's), it holds no mail,
event or contact content (a message is its store ID, a contact its name and first address, which survive Proton's
refresh numbering contacts anew), and reading it asks Proton nothing (`tests/core/guard.rs`,
`a_viewers_reads_and_the_kept_places_ask_nothing`). A place changed is written a moment later and at close and quit
(`window_state::flush`). A plain start opens the set that was open; with none (first run, or a quit with
every window closed) Mail opens (`Windows::at_start`); a start at login opens none. `linux/cera/src/window_state.rs`
reads and writes it (a window's default size is restored at its construction, its notify on size and maximized is
debounced to one write, and its close keeps it at once); GTK 4 cannot place a window on Wayland, so size and
maximized are what is kept. Viewer windows (a message in a window of its own) are made from the Mail window's store
reading, are never reopened at the next start, and close when their account is signed out. A viewer is a `MailWindow`
with one conversation and no list: its commands act through the same triage code on the one row it holds
(`mail_window/viewer.rs`, its marks and folders read from the store on each ring of `watch_threads`, store-only; the
core's `OpenAccount::kept_in` and `moved_words` say where a message went), so a triage act from a viewer is the request
the same act is in the Mail window, and Go To there is scoped by `Context::viewer` and `VIEWER_COMMANDS`. New Viewer
Window is another whole `MailWindow` (`MailWindow::another`) over the same model, shown again on each change of
accounts as the first is. Asking again for a window
that is open raises it: Mail, Calendar and Contacts are one each, and the core is opened behind a hidden Mail window
when Calendar or Contacts is asked first. Mail's sidebar carries a Next event row, read from the tray's store-only
summary (`Summary::next_row`, in the person's time zone, today's or tomorrow's first timed event not over), so it asks
Proton nothing (`tests/core/guard.rs`, the tray reading's budget). Flatpak impact: none (the file is in the app's own folder).

**Each window is a view over the shared core,** never an owner of state: closing the Calendar window loses nothing,
and two windows on the same mailbox show the same thing because they read the same store ("How state reaches the
windows").

## Accounts

Cera holds several Proton accounts at once from the first release: Vox Nubis's 3.0.0 design, built in from the start
rather than retrofitted. Proton's SDK already keeps several signed-in accounts in one session (`MailSession`, one
user context per account), so this costs Cera little.

- **Everything is keyed by account:** the session, the unlocked keys, the event loop, the cache, the outbox. A merged
  view (one inbox across accounts, every account's calendars on one week) is a view over the per-account state,
  never a copy of it, and is Cera's own code above the SDK.
- **Which account a thing belongs to is a label,** Vox Nubis's design: nothing while there is one account; with two or
  more, a short text label ("Work") beside the row, optionally tinted, in the row, the header, the composer and
  notifications. The person's names and tints are Cera's own, kept on this computer in `account-names.json`, one entry
  per Proton user ID (`cera_core::account_names`), never at Proton: a view of an account Proton keeps, so nothing is lost
  if the file is. The label is the name, else the primary address.
- **Sending picks the account and address** from the person's choice or the thread being answered, never by guessing.

## Signing in

**Sign-in goes through the default browser,** as in Verso and Vox Nubis, so passkeys, password managers, security
keys, SSO and Proton's CAPTCHA work as they do on Proton's own site, and Cera never sees the password. Proton built a
flow for exactly this, which Proton Pass's desktop app uses (the "desktop fork"):

1. The core starts the SDK's "sign in from another device" flow (`new_login_flow`, then
   `generate_sign_in_qr_code`): it asks Proton for a fork (`GET auth/v4/sessions/forks`), gets a selector and an
   eight-character user code, and makes a random 32-byte key that never leaves the device. The flow's string is
   `0:<code>:<key>:<client id>`.
2. The platform opens `https://account.proton.me/desktop/login?app=mail&pv=3#payload=<that string, percent-encoded>`
   in the default browser (the OpenURI portal on Linux, `NSWorkspace` on the Mac). The key is standard base64, so it
   is percent-encoded (the page's parser reads `+` as a space). It sits in the fragment, which the browser never
   sends to a server. The window shows the code so the person can match it.
3. The person signs in on Proton's page and picks an account. Proton encrypts the key passphrase with Cera's key and
   completes the fork.
4. The core calls `check_host_device_confirmation` every 3 s (a fork lives 9 minutes, renewed up to 27). When the fork
   is complete it pulls it, decrypts the key passphrase, checks that it unlocks the keys, and keeps the account;
   `to_user_session` then gives the account's session. A fork can be pulled only once, so this is the one path:
   the SDK's separate `user_session_from_fork`, which pulls again, is not used.

**The payload's version** (`pv`): Proton's page encrypts version 3 (and 2) with AES-GCM and the associated data
`"fork"`; the SDK decrypts only without associated data (`api/mail-api-session/src/fork_payload.rs`), which fits
version 1 alone. Cera carries a small SDK patch that also tries `"fork"`, and asks for `pv=3`, the version Proton's
own desktop apps use; `pv=1` without the patch is the fallback, should Proton still serve it. *Unverified* until M0.

**A sign-in that fails after the fork was pulled leaves nothing behind.** `muon` keeps the forked session the moment
it pulls the fork, before the key passphrase is decrypted and checked, so a payload under another key or a passphrase
that does not unlock the keys would leave an account behind. `SignIn::wait` removes the accounts the failed sign-in
made, which also ends the forked session at Proton (`DELETE /auth/v4`); an account kept before it is left alone.

The flow is checked end to end against a mock of Proton (`cera-core/tests/core/sign_in.rs`, with `common`): the real core and SDK on one
side, the test playing Proton's page on the other, reading the address as the page does and encrypting the passphrase
as it does (version 3). Every request carries Cera's identity, `linux-mail-cera@<version>` on Linux.

**Checked against Proton** (2026-12-25, `cera-dev sign-in` with a lab account): the page accepted the payload and
the client ID, the fork completed with `pv=3` and the SDK patch, the account opened, and the next run reopened it
from the kept session without the browser.

No URL scheme and no localhost listener: the app polls, so nothing needs to reach it, and a Flatpak needs only the
OpenURI portal. Proton's page accepts redirects only to its own `proton…://` schemes, which Cera must not register, so
Cera does not ask for one. That is about signing in: Cera does handle the standard links and files a mail and
calendar app is the default for (`mailto:`, `webcal:`, `.ics`, `.vcf`), chosen in the desktop's default apps or Mail's
setting on the Mac (DESIGN.md, "The desktop's integration"); none of them carries a sign-in.

**Not chosen: the SDK's native sign-in form** (SRP, TOTP, FIDO2 by the app). It would mean Cera handling the password,
and passkeys and SSO would never work. It stays in the SDK; Cera does not use it.

**The client identity** (`x-pm-appversion`, `<platform>-<product>@<version>`, and the fork's client ID) must be one
Proton accepts. The API refuses the `external` platform for Mail (`external-mail`, `external-mail-cera`: 5002,
"Invalid app version"; it takes `external-drive-…`, which rclone sends for Drive), and refuses an unknown product
(`external-cera`: 2064). It accepts the real platform with Mail and a section, so Cera sends `linux-mail-cera` or
`macos-mail-cera` with its own version, the build's (`cera_core::product::VERSION`, 0.0.0 only for a build of one's
own; checked 2026-12-25). The section keeps Cera apart from Proton's `linux-mail`
in every request, so Proton can tell the two apart and refuse Cera alone. Proton's confirm page, though, names only
the platform and product: "Proton Mail for GNU/Linux requested to sign in", which the maintainer accepts (2026-12-25).
`muon` parses a product with a section only with its `other-product` feature, which Cera turns on. The session reaches
Mail, Calendar and Contacts (checked 2026-12-25). Presenting as Proton's own desktop app would be posing as Proton (PRINCIPLES.md, 9), so it is not a fallback Cera
takes on its own: if Proton refuses every honest identity, that is the maintainer's decision (ROADMAP.md). Which
identity Cera sends is decided once, in the core. Proton is not told of Cera by an agent: Cera breaks none of Proton's rules, so there is no need,
and the maintainer may tell Proton in their own time (maintainer, 2027-01-01, D-0034: "no need to tell them, we are
not breaking any rules, but, i will do this myself in my own time at some point").

**Human verification during use:** Proton may ask for a CAPTCHA after sign-in too, when sending for example (the
SDK's `ChallengeNotifier`). The browser cannot hand the token back without a URL scheme, so this one challenge shows
Proton's own verification page in a sheet with the platform's web view, which returns the token to the core. It is
the one exception to "no web view for the interface" (PRINCIPLES.md, 7): Proton's page, for one step. At sign-in itself
the CAPTCHA is on Proton's page in the browser and needs nothing.

**Signing out**, as the person asks, removes the account: its sessions end at Proton, its database and caches leave
the disk, and it leaves the list (`OpenAccount::sign_out`, the SDK's `delete_account`). Only an account Proton signs
out stays listed (decided 2026-12-25: what the person ends should leave nothing behind). The windows hold the account
through an `Arc`, and its stores must close before its files go, so the model takes the account out of its list and
tells the windows first, and `OpenAccount::sign_out_alone` first stops the account's background fills and waits for
them (each fill runs an account's turn through its `OpenAccount::work`, `cera_core::work::Work`: a stop that ends a turn
at its next await and a count of turns running, and the fills hold the accounts loosely, a `Weak` upgraded for each turn,
so a fill between turns holds nothing), then waits (ten seconds at most) for the last window to let go before signing
out, so a Sign Out no longer answers "still in use" while a fill is mid-run; it is shown against the fake Proton in
`a_sign_out_stops_the_fills_holding_the_account_and_answers_at_once`. When a window holds on, nothing is signed out, the
error says so, and the account opens again from its session. An account Proton had signed out, which has no session to end, is taken off the computer by
`Core::forget_account` (its record, files and caches; the SDK makes a session of its own to do it, four requests, in
`guard.rs`). Preferences, Accounts asks first, with no default button.

**A session Proton ends** (a password or key change elsewhere, a revoked session) leaves the account in Cera, marked
signed out, with Sign In Again, which runs the browser flow for that account. The SDK stops the account's work and
takes its mail off the disk as soon as it learns of it (its next request refused, the refresh too), as Proton's own
apps do, so the mail is fetched again after Sign In Again; Cera keeps that, since a session ended from elsewhere may
be a lost device. `Core::signed_out` tells the windows as it happens, so a running window shows Sign In Again at once
(a banner over the other accounts' mail, or the sign-in page when no account is left), and `OpenAccount::catch_up`
answers `Problem::SignedOut` rather than waiting out its time. A sign-in that fails leaves each account as it was: a new one removed, a signed-out one still signed out,
a signed-in one with its own session. Signing in on Proton's page to an account that is signed in already changes
nothing; the window says so, naming the account, and shows it (`SignInError::AlreadySignedIn`). The wait for the
person is cancellable (`SignIn::wait_unless_cancelled`: Cancel, Back, the page closing), so the asking stops within the
moment and nothing waits on for an account nobody adds; a window's wait ends after nine minutes (`SIGN_IN_ENDS`, the
length of Proton's request), asking every `POLL_INTERVAL` (three seconds, as Proton's own desktop apps do).

**What is kept, and where:** the SDK encrypts each account's tokens and key passphrase with one app-wide session key
and stores them in its own `account.db`. Only that one key goes in the platform's keyring (Secret Service on Linux,
the Keychain on the Mac), through the SDK's `OSKeyChain` trait. One keyring item serves every account, and the
password is never kept anywhere. Where Linux has no Secret Service, Cera says so and keeps nothing: there is no
fallback to a file (PRINCIPLES.md, 5). `cera-core` hands the SDK a `Keyring` of its own (`load`, `store`, `delete` by
name), so each platform crate supplies the keyring and the core never names one. `cera-dev` alone, on a headless lab
machine with no Secret Service, keeps the key in a file readable by its owner only (`tools/cera-dev/src/keyring.rs`);
the app never does.

**A locked keyring stops the start, and loses nothing** (2026-12-29). Cera unlocks the keyring before each use, through
the Secret Service's own prompt (KWallet's password dialog on KDE Plasma, the login keyring's on GNOME), as every app
that keeps a secret there asks. KWallet answers an item in a locked wallet with an empty secret and no error, so the
core takes an empty secret for a locked keyring (`cera_core::keyring::kept`, which every `load` goes through), never
for a key nor for "nothing kept": handed to the SDK, the empty key failed every start with the SDK's "The length of
the key is invalid"; taken for no key, it would make a new key over the kept one, and every store, unreadable under
it, would be removed, signing every account out (and new DAV credentials over the kept ones would lock other apps
out). The Mail window then says "The Keyring Is Locked" with Unlock and Try Again, which open the core again and so ask
again (`tests/core/sign_in.rs`, `a_locked_keyring_stops_the_start_and_loses_nothing`; seen on KDE Plasma 6.8,
2026-12-29).

**No keyring call waits for ever** (2026-12-29). The core wraps the platform's keyring in `keyring::Timed` (`Core::open`
does it for any keyring not wrapped already; Linux hands it one, `cera_linux::keyring::keyring`): each call runs on a
thread of its own and the caller waits for it no longer than `keyring::LIMITS`, 25 s for an answer (the reply timeout
every D-Bus client takes by default, libdbus's and GDBus's; a keyring answers in milliseconds, in a second or two when
the bus starts it) and five minutes while the keyring's own prompt is open (`Keyring::prompt_open_since`), so a person
typing the password is never cut off and a prompt left open (or one that never showed) still ends. Past it the call is
an error of its own kind, `Trouble::NoAnswer` ("the keyring did not answer"), and the keyring lets go of what it waited
on (`Keyring::let_go`: Linux drops its bus connection and ends every call under way). Every keyring error has its kind
(`keyring::Trouble`: locked, no answer, the key missing, the key unreadable, failed), and its words begin the same way
for each, so a window tells them apart from a message that came through the SDK as text (`Trouble::in_text`). The
SDK's key chain holds what it loaded in memory (`ForSdk`), so after the start no request of the SDK's waits on the
keyring ("Using the SDK"). Tested with keyrings that never answer and prompts that stay open (`keyring.rs`, and
`a_keyring_that_never_answers_stops_the_start_in_time_and_loses_nothing` in `tests/core/sign_in.rs`).

**A key missing or unreadable is never replaced over kept stores, and the way out is the person's** (2026-12-29). With
a store kept (`sessions/` or `accounts/` holds a `.db`), a keyring that answers with no session key, or with one that
is not a key, stops the start as `Trouble::Missing` or `Trouble::Unreadable`, and nothing is removed: a keyring that
answers wrongly once loses nothing. With nothing kept, the start makes a key and keeps it, over an unreadable one too.
When the keyring keeps failing (from the second try in a row, or at once for a key missing or unreadable), the Mail
window also offers Remove Account: `core::remove_kept_accounts` removes the sessions' store, every account's store and
their caches with the core closed, asking no keyring and nothing of Proton, and the start opens on the sign-in. One key
encrypts every account's store, so without it no account opens and every one is removed (the button and its
confirmation say "Accounts" when there are several, counted by their stores, `core::accounts_kept`). The key itself
stays in the keyring, which may not answer: the next start uses it if it reads, and makes a new one in its place if not.
At Proton nothing changes; the sessions there end on their own or from Proton's security settings
(`removing_the_accounts_needs_no_keyring_and_asks_proton_nothing`). A keyring that does not work at all still stops the
start with nothing kept, since an account cannot be kept without it.

**Mail on disk is encrypted** (decided 2026-12-25): every store the SDK keeps (`sessions/account.db`, and each
account's `accounts/<user>.db` with its mail, drafts and queued actions) is SQLCipher, with a raw 256-bit key derived
from the session key, so the keyring still holds one item, and the stores are unreadable wherever the keyring is
locked: a machine off or logged out, a backup, a disk read elsewhere. On the Mac the Keychain also keeps the key from
other apps; on Linux any unsandboxed program of the person's can ask the Secret Service for it, as for every secret
there. Losing the key loses only what Proton has again: the stores it opened no longer open, so the start says the key
is missing and offers Remove Account, after which the accounts sign in again (above; `cera_core::stores` removes a
store that does not open with the key it is given, and also encrypts a plain store from an older build in place). Linux builds SQLCipher on an OpenSSL built from source into the binary ("Linux", "SQLCipher's OpenSSL"); the
Mac on CommonCrypto.
Attachments are kept as Proton sent them, still encrypted to the account's key, in each account's own folder of the
SDK's cache (`kept-attachments`, patch 0017; checked by a SHA-256 when read back), and decrypted on each read: an
inline picture into memory only, never to a file; a file opened or saved (the platform opens a file) into the
account's `attachments` folder, the person's alone (`0700`), which is cleared when the core opens and when it closes,
so no decrypted file stays beyond a run. App-only settings stay plain. What the notifications keep between runs (where they take up,
the muted threads) is in two tables of Cera's own (`cera_notify_since`, `cera_muted_threads`) in the account's store,
so it is encrypted with the mail, goes with the account, and goes with the SDK's local IDs it names when the SDK
starts the store over (it drops every table).

**Signing out** revokes the session at Proton and deletes everything the account had: its SDK cache, its entry in
`account.db`, `cera-calendar`'s store, its notifications.

## The core: Proton's SDK, and what Cera adds

### Proton's SDK

The core is built on Proton's Rust Mail SDK, the one under Proton's own iOS and Android mail apps
(`ProtonMail/clients`, `project/mail/rust`, AGPL-3.0-only).

**What it gives Cera:** sign-in (including the fork), several accounts in one session, the event loop
(`core/v6/events`), a SQLite cache per account with live queries that tell what changed, scrolling that pages from
the server, drafts and sending through an action queue (an outbox), contacts (reading), HTML cleaning
(`mail-html-transformer`), server search and optional local search over message bodies, human-verification
callbacks, and the calendar's crypto, API requests and iCal parsing for answering invitations.

**Why build on it rather than write a core:** about 120,000 lines of mail logic Proton maintains for its own apps,
already shaped like Vox Nubis's 3.0.0 store (a database per account as the truth the interface reads, and writes as
queued actions applied at once). Writing it again would take months and would drift from Proton's behaviour.

**How Cera holds it:** vendored in this repository, under `third_party/proton-sdk/`, at a pinned revision of Proton's
public mirror, with Cera's patches committed on top (below) and listed in `third_party/README.md`.

Vendoring, rather than a fork in another repository, keeps the patches in Cera's history and a build in one clone.
The SDK keeps its own workspace inside Cera's, and Cera's root carries what that workspace would otherwise give it,
since a dependency's `.cargo/config.toml` and `[patch]` entries are not read from outside (checked in review):
- Cera's workspace `exclude`s `third_party/proton-sdk`, and depends on its crates by path.
- Cera's `.cargo/config.toml` declares the `proton` registry (`rust-registry.proton.me`).
- Cera's root `Cargo.toml` repeats the SDK's patch of `mail-muon` to `forks/muon`.
- Cera's `Cargo.lock` starts as a copy of the SDK's and moves only on purpose: a fresh resolve moves hundreds of
  versions, Proton's own crypto among them.

The SDK is 18 MB of source. Its SQLite is SQLCipher, built from the source `libsqlite3-sys` ships into the binary,
so no SQLite of the system's is linked ("What is kept, and where"; its OpenSSL on Linux in "Linux"). The eleven crates it takes from Proton's own Cargo registry
(`rust-registry.proton.me`, public: `proton-crypto`, `proton-srp`, `muon` and others) are fetched as dependencies, not
vendored: `muon-proc` and two others carry no license field, so Cera does not redistribute their source, and
`muon-proc` is a build-time macro that never ships in a binary. A local `cargo vendor` cache, not committed, guards
against the registry going away.

**Updating it** is a deliberate step: import a newer mirror revision, reapply the patches, run the contract checks.
What Cera takes from Proton (the SDK and the web apps' code it ports) is recorded with its revision in
`third_party/upstream.toml`, and `cera-upstream` reports what changed between two revisions by the part of Cera that
uses it (`third_party/README.md`, "Following Proton's changes").
Proton's mirror was last pushed on 2026-06-24 and calls itself sanitized; Cera does not count on it moving.

**Risks taken knowingly:**
- **The mirror may not move, or may change shape.** Cera owns its copy and can patch it; the rest of Cera talks to it
  only through `cera-core`, so replacing parts of it touches one crate.
- **Built for mobile.** It brings things Cera does not use (app lock with a PIN, the iOS share extension) and a large
  debug build. Unused parts are left alone, not deleted, so updates stay simple.
- **Its database migrations cannot be undone** (58 of them). A release that moves the SDK's schema cannot be rolled
  back on a person's machine, so an SDK update ships in a beta first and is never withdrawn by a downgrade; a broken
  update is fixed forward.
- **It reports to Proton** (`/data/v1/metrics`, `/data/v1/stats/multiple`), as Proton's apps do, for an account only
  while its own Proton setting (`UserSettings.Telemetry`, "Collect usage diagnostics") allows. Cera keeps that and
  shows the setting in Preferences: it is the person's choice (decided 2026-12-25). Cera adds no telemetry of its own.
- **Its stores are SQLCipher** (patch 0008), which the SDK does not test: each SDK update runs Cera's tests on the
  encrypted stores, and `what_is_read_stays_encrypted_on_disk` checks that nothing read is on disk in the clear.

**Cera's patches to the SDK,** each small and listed in `third_party/README.md`:
1. the workspace manifest trimmed of the crates the mirror leaves out
2. the internal crates.io proxy removed
3. the fork payload also decrypted with the associated data `"fork"` ("Signing in")
4. the event loop's interval changeable while it runs ("Notifications and running in the background")
5. every EXDATE line of an event kept: the iCal parser kept only the last, and Proton's web calendar writes one per
   excluded occurrence ("Calendar")
6. a failed fork request passes Proton's answer on, rather than an invalid state ("Using the SDK")
7. a session replaced by a new one for the same account is not taken for a sign-out ("Using the SDK")
8. every store on disk encrypted with SQLCipher, its key derived from the keychain's session key ("Signing in", "What
   is kept, and where")
9. a dropped store waits until its connections are closed ("Using the SDK")

**`cera-core` builds on `mail-common`,** not on the SDK's top, `mail-uniffi`. `mail-uniffi` would bring UniFFI 0.29 and
the whole iOS surface into Cera's Mac library, call `block_on` while making the session, and install a global tracing
subscriber that writes the SDK's debug logs to a file. Under it, the session is one `MailContext::new` call
(`cera_core::core`), the sign-in is `mail-account-api`'s login flow, and Cera's own logging and UniFFI version stay in
charge.

### Using the SDK

Proton's requests are fixed; how and when Cera makes them is Cera's (AGENTS.md). Each trap met in the SDK is guarded
in `cera-core` and listed here, with where the guard is and whether a test shows it. *Open* means found, not guarded
yet.

**The rule for reading (the lesson of 2026-12-27):** a window reads the store only, and a store change never causes a
fetch. Fetching is its own step per account, which asks only for what is missing or stale and makes equal asks one
(a lock per calendar's ranges, the kept list of calendars, one fetch of a body at a time). A window that reads again
when the store rings then asks Proton nothing more, however often it rings: `tests/core/guard.rs` holds a window-like
reader to that while the store is written to again and again, and `tests/core/requests.rs` counts what each flow
asks the first time and again (below, "Counting requests"). Should a loop slip through all the same, the request guard
stops it.

| Trap | Guard |
| --- | --- |
| The SDK reads its session key from the keyring and rejects a key of the wrong length with "The length of the key is invalid", which hides the cause when the keyring gave an empty secret (KWallet's answer for a locked wallet); an absent key it would have replaced | `ForSdk::load_entry` passes every load through `keyring::kept`: an empty secret is a locked keyring, said so, never a key and never "none kept" (tested: `a_locked_keyring_stops_the_start_and_loses_nothing`, `an_empty_secret_is_a_locked_keyring_never_a_key`) |
| The SDK reads its session key from the key chain on every use: each token it reads (`AuthStore::encryption_key`), each store it opens, a draft's password. Through the platform's keyring that was a bus connection per request, and a keyring locked or hung while Cera runs stopped the request with it | `ForSdk` holds the key in memory once loaded or stored (the process holds it for SQLCipher either way), so only the start reads it from the keyring (tested: `the_sdks_key_is_read_from_the_keyring_once`) |
| Catching up on events, the SDK asks again after each page what only the last page's answer keeps: both label counters (`messages/count`, `conversations/count`) after every page that names a message or a conversation, and `core/v4/settings` after every page that names the settings. A start after a day away asked each counter fifteen times in nine seconds (Mac test VM, 2026-12-31) | Patch 0033: a page marks them due, and the end of the poll asks each once (`EventLoopService::on_poll_end`, `LabelCountersDue`, `UserSettingsDue`), still due for the next poll if Proton could not be asked. Proton's web app takes the counts from each event; v6 events carry none. Tested: `requests::a_start_after_a_day_away_asks_what_the_pages_supersede_once` (90 requests, 122 without it) |
| The SDK gives no sign that its background work is over: a poll, a prefetch, a list's next page and an account's feature flags are asked after the call that caused them returns, so a count of requests taken after a quiet moment is wrong under load | Patch 0031 (each request heard ending) and patch 0032 (the background work counted, and the event loops' clock held in a test): `cera_core::settle` ("Counting requests"). Tested by every count in `tests/core/requests.rs`, the same at one thread or fourteen beside other builds |
| Opening a body spawns the SDK's tracker pass, which checks its links through the image proxy, once for each opening: a body opened twice at once (the reading pane and a window, a prefetch beside a click) checked them twice | Patch 0035 gives the body transformed without its pass; `OpenAccount::check_trackers` (`cera_core::privacy`) runs one pass for each message at a time, and an opening while one runs asks nothing. Tested: `requests::a_body_opened_twice_at_once_asks_about_its_pictures_once` (2, then 0; 4 without it) |
| Proton answers a page of conversations after an anchor with the anchor first, and the SDK's next page asked that conversation's messages again, which the page before had fetched | Patch 0036: the next page leaves the conversation it starts at out of its messages' request. Tested: `requests::pictures_and_conversations_again_ask_nothing`, "the threads listed" (3, then 2) |
| The content index's fill asked Proton's batch for every body in its page, those the store held too (the prefetch of new mail, a message opened), so a start after a day away fetched each new body twice | Patch 0037: the fill queues a stored body for the search worker, which reads it from the store. Tested: `requests::a_start_after_a_day_away_asks_what_the_pages_supersede_once` (the fill: All Mail's page, no batch) |
| A list shorter than a page asks for more until its place has no more to give, and a list woken while its first page was on its way (no rows yet) asked the next page at once, a second request before the first had answered, on a loaded machine only | `mail_window::fills_its_page`: the next page is asked only once the page asked has come (the end of an ask wakes the list, which looks again); the same for GNOME's list and the Mac's. Tested: `guard::a_mailbox_in_three_apps_asks_what_one_list_does_and_more_the_next_page`, steady at 60 of 60 runs under load (21 of 30 before) |
| An account Proton signed out, forgotten after the SDK had closed it, told of a change to the accounts open, which woke the global feature flags for a round that asked Proton | Patch 0034: removing an account already gone changes nothing. Tested: `requests::an_account_proton_signed_out_is_forgotten_asking_nothing` (0, then 0) |
| After Proton ends a session (a 401), the SDK took the refused refresh for the network gone, when the error of the call that found it reached the network monitor before the logout ended the call's task (a race: under light load about 1 run in 15 missed it), and the monitor tested the network with a session of its own and a ping, 2 requests the person's use does not make, so a sign-out asked 4 requests or 6; the SDK's logout of the account also wakes the feature flags for the flags of no account, with their own session, 2 more, which came after the core said its work was done | Patch 0098: an error that comes from Proton's answer (the auth layer's: a refused session, a refused refresh) carries `Error::answered`, and the network monitor takes none of those for the network gone: Proton answered, so the network works. Patch 0040 counts the flags' round as the SDK's background work, so the sign-out settles exactly: 4 requests, each named (`requests::an_account_proton_signed_out_is_forgotten_asking_nothing`, `SIGNED_OUT_REQUESTS`), on every run. The monitor's check for a network really gone is the SDK's, not changed here |
| A test whose core context cannot be made panicked with "failed to create core context" and no cause | Patch 0038 prints each cause in the error's chain (tests only) |
| `muon` encodes each path segment, so a query written into the path reaches Proton as part of the last segment (2061) | `api::get` takes the parameters apart and refuses `?`, `#`, `&` in a path (tested) |
| A message sender's `is_proton` (the API's `Sender.IsProton`, undocumented in the SDK) reads like "a Proton address" but marks Proton's own official mail; a recipient's `is_proton` and a contact address's are the Proton-address ones | The person card takes a Proton address from `ContactEmail::is_proton` or the `INTERNAL` flag of an authenticated message (`OpenAccount::person_card`; tested in `a_person_card_and_a_signature_ask_nothing`); the sender's flag is used only for the pictures' verified mark |
| `Mailbox::with_remote_id` panics when the label is not in the cache yet | `mail::inbox` finds the label with `Label::find_by_remote_id` and answers an error instead (no test yet) |
| `ContextualConversation::open_conversation_and_messages` syncs the conversation from Proton when the SDK has not all its messages, and says "not found" as `None`, which Cera once turned into "no thread 123"; a pane that read it again on every ring would also fetch on every store change | `OpenAccount::thread` is the person's own opening and says `MailError::Gone` (in words, never an ID) for a conversation Proton does not have or one with no message; `OpenAccount::stored_thread` is the follower's read: the conversation row and its messages from the store, no request, `Stored::Gone` when the store marks it deleted or has none (tested: `tests/core/threads.rs`, and `a_ring_with_a_conversation_open_asks_nothing`, `a_ring_never_fetches_a_conversation_the_store_lacks` in `tests/core/guard.rs`) |
| A refused client identity surfaced as `LoginError::InvalidState` ("Operation is not valid in the current state"): the fork's reason was only logged | Patch 0006 passes Proton's answer on; `SignInError::ClientRefused { code }` (5002, 5003, 2064) or `Offline` (tested) |
| The SDK writes its log only where a `tracing` subscriber is installed, which `mail-uniffi` does and Cera, under it, did not: the log folder stayed empty | `Core::open` installs the SDK's log file under the cache's `logs` (owner-only; `CERA_LOG` sets the filter), unless the process has a subscriber already |
| Lists come from the SDK's cache; a short run ends before the event loop's first poll | `OpenAccount::catch_up` polls once first (tested: an event's new message is listed after it). Only short runs (`cera-dev`) call it; the person's Refresh asks the loop's own poll instead (two rows below) |
| `force_event_loop_poll_and_wait` drops the poll's outcome, so a poll Proton refused returns `Ok`, and it waits 1.5 s at least | `catch_up` queues the forced poll itself and waits for that action's end, answering its error (tested) |
| `force_event_loop_poll` also publishes `OnForceEventPollEvent`, on which every open list's `MailScroller` asks Proton for its newest page: a Refresh made of it would ask once more for each list open | Refresh (`OpenAccount::refresh`) queues the SDK's normal poll (`poll_event_loop`), which replaces one waiting and returns one running, so it is never asked twice, and waits for that action's end by the ID the event loop service keeps (tested: `refresh_asks_once_for_each_loop_and_a_second_press_nothing_more`) |
| A poll asked outside the event loop's timer leaves the timer as it was: the loop's own next poll came seconds after it | Patch 0004's `restart_automatic_interval`: Refresh restarts every loop's timer before its poll, so the next comes one interval after it |
| `Draft::send` returns once the send is queued; Proton's outcome comes later, as a `DraftSendResult` | `mail::send` watches the results from before it sends, so the outcome cannot be missed, under a deadline (tested: sent, refused, no answer in time) |
| A send waiting for the network gives no word at all: the SDK records no `DraftSendResult` for a failed connection (`DraftSendFailure::NoConnection` is "skippable") and the queue keeps the send, so a window waiting for the outcome would say "Sending…" for ever | `sending::Sending::outcome` gives none while the send waits, and `Sending::online` lets the window say it goes once Cera is back online (tested: no outcome while the line is cut, sent once it is back) |
| The SDK's undo refuses a send still in the queue (the message is in the outbox, not yet sent: `MessageCanNotBeUndoSent`), and the queued send then goes all the same | `OpenAccount::take_back_send` cancels the send in the queue (the queue puts the store back: the message a draft again, as it was), with no request; one being sent is waited for, then taken back as one Proton holds (tested: no send and no undo reach Proton) |
| An undo once Proton's undo-send delay is over is asked of Proton, which refuses it | `take_back_send` says it is too late from the delay's end (given by the send's outcome, else read from the SDK's record of the send), with no request (tested) |
| `Draft::cancel_schedule_send` is rightly never queued, but offline it fails with a bare network error ("Offline"), and its other refusals (sent already, timed out) as `CancelScheduleSendError` inside `MailContextError::Draft` | `OpenAccount::cancel_scheduled` answers `Problem::Offline`, `TooLateToUndo` or a timeout (tested: refused offline, cancelled once back, one request) |
| A scheduled send's time is checked only when the send reaches Proton (`ScheduleSendExpired`, at least a minute ahead then), so a time too soon was queued and failed later | `OpenDraft::schedule` refuses a time less than two minutes ahead at once, with no request (tested) |
| `ScheduleSendOptions` gives the next Monday at 08:00 even on a Sunday, when it is tomorrow's time | `OpenAccount::schedule_times` leaves Monday out then, as Proton's web app does (tested for the plan's Custom…, free and paid) |
| The SDK quotes a plain-text message in a reply or forward with no marks, under its line "-------- Original Message --------", so read as lines the quoted original became the person's own paragraphs, to be edited and written back | `drafts::plain_document` keeps everything from that line as a kept quote, written back exactly (unit-tested); an HTML reply's quote is a kept block written back as read (tested: a reply saved keeps its quote) |
| The SDK's send results stay in its store unseen until marked, so every later watcher of them starts from them | `Sending::outcome` marks a result seen once it has told it |
| A watcher's channel (`WatcherHandle::receiver`) answers every wait at once when the store has closed it, so a loop that waits on it and takes each answer for a change spins | `ContactsChanged::next` says `false` once the channel is closed and the three windows' loops (Contacts, the names, the pictures) end there (`contacts::book` tests: a burst rings once, a closed channel ends the wait) |
| Listing a page also fetches the next page and every listed message's body in the background, so a read right after the listing fetched the same body twice, and up to eight times when Proton said to slow down | Patch 0010: one fetch of a body at a time; the read waits for the prefetch and finds the body kept, or fails as it did (tested: one fetch; four at most when Proton says to slow down, `muon`'s retry policy, in the time of one). A body once read is kept (tested) |
| Proton answers each contact deleted with its code alone, which the SDK's answer type could not read (it required an error and details), so a delete Proton had done came back as failed and the contact returned to the list | Patch 0011 reads the answer as Proton writes it (tested against an answer of Proton's shape, and deleted for lab account A) |
| A scroller pages by being asked (`fetch_more`): a page Proton sent waits in the store for the next ask. When a page brings nothing though the label's count says there is more (a stale count, a page that lands short of it; seen with a fake whose pages disagree with its count), the scroller asks Proton for the same page again by itself, at once (`mail_scroller.rs`, `fetch_more`'s fetch when online), and again on every store write while the list is short of a page (`try_fetch_first_page` on each refresh), with no limit but the request guard's; and a list that asks while it is not full would ask without end | Patch 0018: after `MAX_EMPTY_PAGES` (three, as Proton's web client stops loading a list after three tries) pages in a row that came back with nothing, the scroller asks for no more until its counts (seen, synced, total) change or the list is reset, and logs it once; a fetch offline or refused by the guard sends nothing and does not count. `views::live::PlaceView::load_more` asks once at a time and, after an ask that brought no row, not again until rows come in another way (tested: `guard::a_page_that_brings_nothing_asks_a_fixed_number_of_pages`, at most `EMPTY_PAGES_ASKED` pages however long it waits and however often the store is written; `views::a_page_that_brings_nothing_stops_the_asking`, one ask) |
| The action queue broadcasts `Success` for an action it put back to wait for the network (`QueueExecutor::execute_one` sends it whatever the action's state), so the SDK's `ActionAwaiter` took an action waiting to be online for one Proton had: a draft saved offline, a move or an undo of a send offline, all said done | `actions::Finished` takes a success only once the action has left the queue, for every `Pending`, `catch_up` and `undo_send` (tested: a save offline is never done until the line is back, then reaches Proton once) |
| The SDK queues a draft's save each time it is asked, the same draft or not: a composer saving as one types sends Proton copies it has | `OpenDraft::save` keeps what was saved last (or read on opening) and queues nothing when the fields say the same; `forget_saved` after a refusal, and a change of sender, so the next save goes (tested: one `POST`, then one `PUT` per change) |
| A draft is written to the store as soon as it is begun (`Draft::empty`), and stays there if dropped unsaved | A composer closing on a blank draft discards it (`OpenDraft::discard`): one never saved leaves the store with no request (tested); the From list of every account is read from the store (`OpenAccount::sending_addresses`), with no draft begun to ask it |
| The SDK saves a draft with no subject as "(No Subject)", in the draft itself, so it opens again with those words in the subject as if typed | `OpenDraft::fields` reads that subject as none (tested) |
| `Draft::open` on a draft Proton already has fetches it from Proton again before it opens, and Proton's copy replaces the local one | A composer window holds its draft open (`drafts::OpenDraft`): one fetch when it opens, nothing after for saving, attaching or listing (tested). `discard_draft` goes by ID (`Draft::action_discard`), with no fetch; the one-off calls by ID (`draft`, `update_draft`, `send_draft`) open it, one `GET` each (tested) |
| Under Proton's "Keep messages in Drafts/Sent" (`ShowMoved`, on for new accounts) the SDK's sidebar lists All Drafts and All Sent, and a message moved to Trash keeps those labels (at Proton, in the SDK's store, and in Proton's web app's list, which shows it with a Trash icon): Move to Trash on a draft said "Moved to Trash", and the draft stayed in Drafts (2.2.0). Nothing was refused or swallowed | `places::own_folders` lists Proton's Drafts and Sent folders in their place, from the store. This is Cera's one difference from Proton's lists here, on purpose: a person expects a draft moved to Trash to leave Drafts, where Proton keeps it. A draft or sent message moved to Trash or Spam leaves the place and Undo puts it back; one filed in Archive or a folder leaves too, as with Proton's setting off. The move stays the web app's one request. Delete Forever… is offered in Drafts and Sent as the web app offers its Delete (`commands::DELETES_FOREVER`). Tests: `tests/core/drafts.rs`, `a_draft_moved_to_trash_leaves_drafts_and_undo_puts_it_back`, `a_sent_message_moved_to_trash_leaves_sent_and_undo_puts_it_back`; budgets: `guard.rs`, one request for the move, two for Undo, one for Delete Forever |
| The SDK refuses a file over 25 MB only as it copies it, and a message over 25 MB in all or 100 files only from its queue, when the upload's turn comes, so a file too many fails after it is shown attached | `OpenDraft::room_for` (and `attach`, `attach_picture`) refuse at once, before anything is copied, saying the limit in Proton's words and units (tested: nothing copied, nothing asked) |
| A send whose file failed to upload fails only when its turn comes in the queue (`MissingAttachmentUploads`), after the composer has closed; a send queued behind an upload waits for it, saying nothing, however long the upload takes | `OpenDraft::files_ready`, which `send_now` and `schedule` call first, refuses a send at once while a file failed (naming it and why) or is still on its way; the composer offers Send only once every file is up, and `retry` tries a failed one again (tested: a refused upload, the send refused, the retry uploaded; a slow upload, the send refused) |
| The SDK keeps a picture deleted from the text among the draft's files, and sends it as a file | `OpenDraft::detach_pictures_not_in` takes it off by its content ID; the composer calls it on closing and a send does it itself (tested) |
| A draft's format (Proton's MIME type) is not among a composer's fields, so a save that compares the fields alone (`OpenDraft::save`) would skip a switch to plain or rich text with nothing else changed, and Proton would keep the old format | `OpenDraft::set_plain` forgets the last save, so the next one goes; the SDK saves the format with the draft and the send writes it (tested: saved as `text/plain` and back as `text/html`, the fields unchanged) |
| `Draft::set_mime_type` changes the format alone: the body stays as written, and a picture in the text stays among the draft's files, so a plain message would carry it as a file no one sees in its text | `set_plain` writes the body in the new format in the same step (an HTML quote by its lines under the SDK's "Original Message" line, so it reads back as a kept quote) and takes the pictures off at once, as Proton's web app does (`getSwitchToPlainTextChange`); the composer asks first, saying so (tested: the picture removed at Proton; the quote unit-tested) |
| A draft moved to another account's address begins in that account's format (`Draft::empty`), and the SDK writes the body in it: a rich draft moved to an account that writes plain text would lose its formatting unasked | `OpenAccount::new_draft_with` takes the format of the draft it comes from |
| The SDK has no forward as an attachment and no `.eml` of a message, and its way to attach a file (`Attachment::create_local`) copies it from the disk and names its type by its contents: a message attached that way would be written to the disk in the clear first, and sent as whatever its contents were taken for | `cera_core::forwarding` writes the `.eml` from what the SDK keeps (the message's header block without its body's headers, its body as sent, its files), with the SDK's own MIME writer (`InboxMimeBuilder`), and keeps it straight in the SDK's encrypted attachment cache as `message/rfc822`, waiting for the draft's first save as the public key does (tested: read back with the SDK's MIME parser; nothing asked of Proton before the save, then one upload as `message/rfc822`) |
| A file waiting for the draft's first save (the SDK's `Pending`) read as one on its way, which holds Send and shows a spinner, unless it was the sender's key: a forwarded message's file would have held Send until the first save, which a new message with nothing written never makes | `DraftFile::until_saved` marks any file waiting for the first save of a draft Proton has not got yet (the key as before), holding no send, since the send saves the draft and waits for its uploads (tested) |
| A message too large to send attached would be fetched whole (its body and every file) before the SDK refused the upload | `forward_as_attachment` refuses it first from its sizes, with base64's third more, in the attachments' words, and again from the file written; a draft is refused as no message (tested) |
| The SDK's list of a draft's files leaves out a picture's content ID, and gives a failed upload's reason only as an enum | `OpenDraft::files` reads the content ID from the file's own record, and words the reason (`drafts::upload_failure`) |
| The SDK keeps a draft's password only beside the draft in its store, and opening a draft Proton has wipes it as Proton's copy comes in (`Draft::open`): closed and opened again, a draft would be sent without its password, and say nothing | `OpenAccount::open_draft` reads the password and hint as the store keeps them (encrypted) before the SDK opens the draft, and writes them back after, nothing decrypted (tested: kept across the opening; the test fails without the guard) |
| The SDK works a recipient's lock out once, when the address is put on the draft, and not again when a password is set or taken off, so a token would keep the state it had before | `recipients::with_password` makes the tokens of every recipient the password reaches password protected while the draft has a password, and back (unit-tested; tested against the fake). The SDK's send takes the password copy first for any recipient that is not an internal contact with end-to-end encryption on (`crypto-inbox/src/keys/encryption.rs` 212 to 253, built in `mail-package-builder/src/packages.rs` 82 to 84 and 358), so a signed-only or PGP-keyed outside address and a Proton address that turned end-to-end encryption off get it; its composer lock for the last ignores the password (`lock_icon.rs` 405) and says zero-access, and Cera says password protected as the package is. Proton's web composer sends the last `SEND_PM` instead (WebClients `packages/shared/lib/mail/send/sendPreferences.ts` 17, `packages/mail-composer/src/helpers/send/sendSubPackages.ts` 136 to 152, `getSendPreferences.ts` 27 to 34): a difference to watch |
| Reading a draft's password back (`Draft::get_password`) decrypts it with the session's key, which the SDK loads from the key chain on every call: on the VM, an opening that read it this way never finished | The composer needs only whether there is a password and its hint: `OpenDraft::password` answers from what was read as the draft opened and set since (seen on the VM, 2026-12-27). The SDK still loads the key to set a password and to send one, as Proton's apps do, now from `ForSdk`'s memory (above) |
| An expiry reaches only Proton's own addresses, and outside recipients only while the message has a password; to the rest Proton sends the message all the same and it stays, with no word | `OpenDraft::expiry_reach` names them from the SDK's report; `send_now` and `schedule` refuse a send that would miss someone the person has not accepted (`SendFailure::ExpiryUnreached`, `accept_unexpiring`), and the composer asks first (tested: refused, then sent with its expiry once accepted) |
| With a password set, the SDK's report of who an expiry reaches leaves outside recipients out altogether (`fill_expiration_support_report_as_supported` adds only Proton's), neither reached nor not | `expiry_reach` takes them as reached, by Proton's page (tested) |
| The SDK checks a custom expiry against 28 days from the time chosen, not from now (`calculate_next(expiration_time, 28)`), so it refuses nothing, and its check for a time in the past compares the time with itself | `OpenDraft::set_expiry` refuses a time less than 15 minutes or more than 28 days away, in words (`ExtraRefusal`, tested) |
| The SDK counts Proton's "1 day" from when the send reaches Proton (`DraftExpirationTime::to_timestamp`), so a message scheduled for Monday with "1 day" would expire on Sunday, before it is delivered | A scheduled send makes the expiry a time counted from its scheduled time first (`expiry_for_send`; tested: Proton's fake takes the send only with the expiry a day after the time); a time too soon after the send is refused before it is queued |
| Opening a draft Proton has wipes its expiry as it does its password | Kept across the opening with the password (tested) |
| Opening a contact's card (`InspectableContactDetails::get_from_contact`) fetches its cards from Proton when the store has none, one request each, so drawing a picture on each row of a list would ask once per contact | The list never opens a card: `OpenAccount::stored_contact_picture` reads a card only when the store holds it already (`stored_contact`), and a picture on the web only as the contacts' fill kept it, never fetched for a row (tested: `the_contacts_window_keeps_to_its_budget`, `pictures_on_the_web_keep_to_their_budget`). The cards are filled once in the background, fifty to a request ("Contacts"), so a card opens with no request and each row has its picture (tested: `filling_the_contacts_cards_keeps_to_its_budget`) A ring reads the card shown with `OpenAccount::stored_contact`, which never fetches and says `None` when the store has none, so a store change never causes a fetch (tested: `a_ring_with_a_card_open_asks_nothing`, `a_ring_never_fetches_a_card_the_store_lacks`) |
| The SDK fetches no contact's cards until it is opened, has no request for many at once, and a Refresh from Proton empties every card kept (`SyncedContacts::store`) | `OpenAccount::fill_contact_cards` asks Proton's export (`contacts/v4/contacts/export`, fifty to a page, as the web app exports) for the cards the store lacks, or each missing contact by itself when that asks less, and the next start fills again after a Refresh (tested; the answer's shape recorded from a lab account, `tests/contract/contacts-export.json`) |
| The SDK's contact reader (`InspectableContactDetails::from_vcard`) drops NICKNAME, joins ORG's units into one name with commas ("University, Computer Science": the department cannot be told from the name, and an edit through it would write it back as the name), and reads a GENDER whose words have no sex before them (`;Woman`, as the web app writes a new one) as the sex "none", which is what Proton's own apps then show | Cera reads the name's parts, the work fields and the rarer ones itself from the decrypted text (`contacts::fields::read_into`), each as written, the preferred first; an edit keeps a value left as it was byte for byte; a gender typed as one of the sexes' words is written with its letter ("F;Female") so the SDK reads it (tested: `every_field_is_read_as_written`, `a_gender_shows_its_words_else_its_sex`, `a_name_in_parts_and_the_work_fields_are_written_where_the_web_writes_them_and_kept`) |
| The SDK's vCard reader (`mail_vcard::Photo`) takes a PHOTO only as a URI: vCard 3's inline picture (`PHOTO;ENCODING=b;TYPE=JPEG:<base64>`, as iCloud and older phones write it, kept so by Proton's import) and a PHOTO with `VALUE=URL` are dropped without a word, so the card and every row showed initials | Cera reads a card's picture itself from the decrypted text (`ContactPicture::of_card`): every form a card holds, the preferred (`PREF`) first; an edit keeps such a PHOTO as written while the picture is left alone (tested: `every_form_of_photo_is_read`, `a_photo_is_read_in_every_form_and_nothing_else_passes_for_one`, `a_vcard_3_picture_left_alone_stays_as_written`) |
| Proton's web app writes a photo it was given as vCard text, its `data:` URI's comma escaped (`PHOTO;PREF=1:data:image/jpeg;base64\,/9j/...`, by ical.js; read 2026-12-29 from a contact made in the web app on lab account B), so a reader that takes the value as a URI as it stands finds no `;base64,` and shows initials for every photo uploaded there (the maintainer's, 2026-12-29) | `ContactPicture::of_property` reads a PHOTO's value with vCard's escapes undone (`vcard::Property::unescaped`) before reading it as a URI or as base64 (tested: `a_photo_the_web_app_wrote_with_its_comma_escaped_is_read`, which failed before) |
| A card's PHOTO may be a web address (Google's export writes one), which the SDK leaves to the app to load; the web app loads it through its proxy each time the card is shown, and only once the person lets remote content load | The contacts' fill fetches each such picture once through Proton's image proxy, after the cards, and keeps it in Cera's table `cera_contact_pictures` (by address); windows read it from the store (`stored_contact_picture`, `CardRead::picture`) and never fetch it ("Contacts", "Pictures on the web"; tested: `a_picture_on_the_web_is_fetched_once_by_the_fill_and_kept`, `pictures_on_the_web_keep_to_their_budget`) |
| Proton's image proxy fetches the address it is given as it is, `http` too, as the web app asks it (`getContactImageSource`), and passes the site's content type through, whatever it is (`application/octet-stream` from a bucket); an `http` address asked over `https` instead (as the SDK's loader asks a body's pictures) fails at a site with no `https`, and a type check refuses a picture the web app shows | The contacts' fill asks for a picture on the web as the card writes it, and judges the answer by its bytes (`senders::picture_like`: PNG, JPEG, GIF, ICO, WebP, BMP) and its size (`WEB_PICTURE_MAX`), never by its type; a picture not got under earlier rules is asked once again (`PICTURE_RULES`) (tested: `a_picture_not_got_under_earlier_rules_is_asked_once_again`) |
| Proton's image proxy (`/core/v4/images?Url=`) answers an HTML page, and any failure, with an empty 200 or an error, never the page, so a site's declared icon cannot be found through it | Website icons read the page's head from the person's computer, from a fixed list of hosts under the domain, and use the proxy only for a picture (DuckDuckGo's icon) ("Mail", "Website icons"; tested: `a_known_domains_declared_icon_is_read_from_its_page_and_kept`, `a_refusing_site_falls_back_to_the_service_through_proton`) |
| Proton's logo service (`/core/v4/images/logo`) answers BIMI's SVG, and nothing for a person's own address; asked by `Domain` it gives the domain's (Proton's own for proton.me) | The account's picture asks by `Domain`, once per account, kept for the process, and takes any non-empty answer as the window draws an SVG logo (`OpenAccount::domain_logo`; tested: `an_accounts_picture_keeps_to_its_budget`) |
| The core's copy of the contacts and their photos lives five minutes, and a row drawn before a card or its photo reached the store kept its initials until then, the window's "no picture" ten minutes more | The window follows each account's contacts (`watch_contacts`) and clears the core's copy (`OpenAccount::contacts_changed`) before drawing again (tested: `a_contacts_photo_kept_after_its_row_was_drawn_shows_once_the_contacts_change`) |
| The SDK has no way to make many contacts: its create is one contact, and keeping what was made is one fetch for each (`Contact::sync_contacts_by_ids`, ten at once), so a file of 500 contacts would be 500 creates and 500 fetches in bursts | `OpenAccount::import_contacts` makes them as the web app imports (`POST contacts/v4/contacts` with ten `Contacts`, `Overwrite` 0), two seconds between two requests (`IMPORT_GAP`), and keeps each from Proton's own answer with the cards Cera sent: Proton answers a contact made with its metadata and addresses but no `Cards` (WebClients `packages/shared/lib/interfaces/contacts/Contact.ts`, `ContactMetadata`), which the SDK's `ContactFull` cannot read, so each would be fetched again; `with_cards_sent` puts the cards in and fills what the SDK requires of an address, and the whole is saved with the SDK's own `Contact::save`, so nothing is fetched (a contact whose answer still does not read as one is fetched, one request; found on the GNOME VM on 2026-12-28, where four contacts made cost four fetches more; the fake answers as Proton does). The same keeping serves the merge and the contacts from the system. A card Proton refuses is named in the report and the rest go on; a request that cannot be made stops it where it is (`Imported::next`), keeping what was made. Undo finds the contacts by Proton's IDs, since a Refresh numbers them anew (tested, with the budget: 25 contacts, 3 requests, `guard.rs`, `importing_and_exporting_contacts_keeps_to_its_budget`). Cards dragged onto another account are copied through the same import (`OpenAccount::copy_contacts_to`: the source's export, which asks Proton only for the cards the store lacks, then `import_contacts` in the other account; tested, `contacts_copied_to_another_account_keep_to_their_budget`: no request at the source, one at the target), and an event the way a new one is made (`an_event_copied_to_another_account_asks_only_what_making_one_asks`) |
| An export of cards the store lacks would fetch each by itself, and a drag out must never ask Proton | `OpenAccount::export_contacts` reads the cards from the store and fetches only those it lacks, each by itself a pause apart when a few are missing and by the fill's pages of fifty when many are (the person asked for these cards); `export_stored_contacts`, which a drag out uses, asks nothing and leaves out a contact whose cards are not on this computer (tested: 3 missing contacts 3 requests, 120 in 3, a second export none, the stored one none) |
| The SDK's list watch rings on `contacts` and `contact_emails` only, so a group changed on another device shows when a contact next changes; Proton's refresh stores every contact again under a new local ID, so a window holding the old one finds nothing; a save into a contact deleted elsewhere fails in the SDK's words (`ContactDoesNotHaveRemoteId`), or after a request | `watch_contacts` also watches the groups' tables; a window follows its contact by Proton's ID (`contact_standing`: same, moved or gone, from the store); `update_contact` says "the contact no longer exists" (`is_gone`) before any request for a contact the store lacks and for one Proton says is not there (tested: events for a group, a deletion and a refresh; the budget in `guard.rs` is 0) |
| A contact made or changed, by an import, a merge, a copy to another account, a sync from the system's address book or on any device, comes back in Proton's next poll of the contacts' events, which names only its ID and the action (v6), and the SDK's event source (`ContactEventCache::fetch_contacts`) asked for each with `GET contacts/v4/contacts/{id}`, one request each and all at once, though the store holds it already, kept whole from the `POST`'s answer with the cards Cera sent (seen on a GNOME VM after a copy to the other account and after four contacts synced from the system, 2026-12-28): 120 contacts imported, merged or synced cost 120 requests where the web app's loop asks two | As the web app (`packages/shared/lib/eventManager/updateCollectionAsyncV6.ts`, `n = 6`, with `packages/mail/store/contacts/index.ts` and `packages/account/contactEmails/index.ts`), by patch 0023, never above the web app's count: the web app counts every entry of the event against its six, deletes included, fetches each for six or fewer (`getContact` for each contact, and `getContactEmail` for each address too, which the SDK does not), and reloads its list past six. The event source loads the list and its addresses once, paged as the SDK's own list load (`Contact::fetch_listed`, a thousand to a page, as the web app's `CONTACTS_LIMIT` and `CONTACT_EMAILS_LIMIT`, so two requests at least), when the event has more than six entries and more than two contacts to fetch, and takes the named contacts from it; otherwise it fetches each, once however often the event names it, so seven deletions cost nothing and one contact made among six deleted one request. The list has no cards: a contact whose `ModifyTime` is the one the store holds keeps its stored cards (`keep_unchanged_cards`), so a contact Cera has just made or changed is saved as it is with nothing more asked, and one changed since is saved without its old cards and fetched whole when next read, as `sync_with_card` does. The request is the event loop's cost, never the making's: the budgets of an import, a copy or a sync count Cera's own requests. The fake Proton models it (`announce_made`: the poll's event naming each contact made, served whole as Proton's `GET` serves it, and in Proton's list and its addresses), and `guard.rs` holds it to the web app's count: `contacts_copied_to_another_account_keep_to_their_budget` one request for one contact copied and none on a poll with nothing new (`COPIES_ANNOUNCED`), `contacts_from_the_system_announced_keep_to_the_web_apps_count` three for three synced (`SYSTEM_CONTACTS_ANNOUNCED`), `many_contacts_announced_load_the_list_once_as_the_web_app_does` six for six imported and two for 20 or 120 (`FEW_CONTACTS_ANNOUNCED`, `MANY_CONTACTS_ANNOUNCED`), `contacts_made_and_deleted_announced_cost_no_more_than_the_web_apps` two for three made and four deleted, one for one made and six deleted, none for seven deleted; `a_contact_changed_at_proton_among_many_named_is_kept_without_its_old_card` shows the cards kept and dropped |
| The SDK's contact create makes a new contact at each call, and keeps no record of which contact was made from which, so a copy to another account repeated after a quit, a lost answer or a reinstall makes a second card for the same person | The bond (`contacts/bond`, "Contacts") writes each copy with `POST contacts/v4/contacts`, `Overwrite` 1 and a UID made from the two accounts' and the original's IDs (`copy_uid`), so Proton replaces the copy in place, keeping its ID (seen for the lab accounts, 2026-12-30), and a copy found again by its UID is linked with no request when its card is unchanged (tested: `tests/core/bond.rs`, `a_follower_turned_off_keeps_or_removes_its_copies_and_kept_ones_are_found_again`, `the_first_copy_is_paced_resumes_after_a_restart_and_then_each_change_is_one_write`; budgets in `guard.rs`) |
| The SDK's contact list (`Contact::contact_list`) loads every contact with three store queries each (its groups, its addresses, and one per address), about a second for 20,000 contacts in a debug build, and the Contacts window read it on every ring for every account | `OpenAccount::contacts` is one query, the contacts not deleted joined with their addresses in the SDK's order (`display_order`), held to give the SDK's list exactly (`tests/core/contacts.rs`, `the_list_query_gives_what_the_sdks_list_gives`) and held at 20,000 (`tests/core/scale.rs`) to the SDK's list on one clock (several times faster) and the merged book to its counted work (each text folded once, each order sorted once, a keystroke only filtering: `Book::done`), never to a time; the window reads only the accounts that rang |
| A password under eight characters is refused by the SDK as a `PasswordError` deep in `MailContextError` | `OpenDraft::set_password` refuses it first, in words (`ExtraRefusal::PasswordTooShort`, tested) |
| The SDK attaches the sender's public key only as the account's setting says (`MailSettings::attach_public_key`), as a draft begins: it offers no choice for one draft | `OpenDraft::set_public_key` takes the SDK's own steps for one draft (`Attachment::gen_public_key`, the file kept waiting for the draft's save as the SDK keeps it, uploaded at once when Proton has the draft), and `attaches_public_key` reads the draft's own key by its name, never a key forwarded with a message (tested: the account's setting as the default, off and on again with nothing asked of Proton before a save, uploaded with the save, taken off at Proton) |
| The sender's key waits, unuploaded (`Pending`), for the draft's first save, and a check for files on their way took it for one: a new message with the account's setting on could not be sent until it had been saved | `DraftFile::on_its_way` leaves out the sender's key waiting for a save: the send saves the draft first, which uploads it, and the send waits for that upload (tested) |
| On a From change the SDK swaps the old address's key for the new one's only when the account's setting attaches keys, and then whether this draft carried one or not: with the setting off the old address's key stayed, with it on a key taken off came back | `OpenDraft::change_sender` keeps the draft's choice for the new address, either way (tested with the setting off and on); the composer carries it across a move to another account too |
| The SDK's list of a draft's keys (`public_key_attachments`) keeps a key while its removal is under way, so a From change just after the key was taken off removed it a second time, and failed ("Attachment Metadata for Attachment 2 does not exist") | `set_public_key` and a From change wait until the keys taken off have left the list, for 3 s at most (offline it ends once back online): not for Cera's own removal alone, since a From change makes the SDK queue one for the old key too, which runs beside Cera's, so Cera's can end while the SDK's is still under way (tested: met in the From-change test before the guard, and again under load, two keys listed) |
| The SDK reads a draft's files in two steps, the files and then their records (`DraftAttachment::build_list`): a file whose removal ends between the two reads as there, uploaded, with its record gone | `OpenDraft::files` reads the SDK's list until two reads in a row agree (local reads, nothing asked of Proton), so a file that ends its removal between the two steps shows for no read of Cera's; a removal of the key that fails because the file is gone is taken as done, the files read again to be sure (met in the From-change test, which saw the key again for one read) |
| On a free plan the SDK writes Proton's line into a new draft as text under the signature (`get_full_signature`, "Sent from Proton Mail." with a link), where Proton's web app keeps it as a block of its own (`protonmail_signature_block-proton`, "Sent with Proton Mail secure email."); the composer showed it as the person's own words, to edit or delete | `Document::from_html` reads the SDK's line under the signature block (the web's, the Android and iOS forms) as a kept block, `KeptKind::Footer`, written back as the web app's block, so the composer shows it as Proton's footer, the way the web composer does, and a new message with nothing but it is still blank; a plain-text draft's SDK line, "Sent from Proton Mail.", is read as the same block and written as "Sent with Proton Mail secure email." with its link after it (`footer_of_plain`, D-0092). Unit-tested in `cera_core::composer` |
| The SDK saves every draft with no flags (`DraftFlags: 0` in `actions/draft/save.rs`) and keeps none on a draft, so a draft cannot ask for a read receipt; and it signs mail to outside recipients only as the account's setting says (`MailSettings::crypto_mail_settings`, read at each send), with no choice for one message | Patch 0041: the draft keeps a receipt flag, carried by each save in the message's `Flags` (65536, as the web composer sends it; Proton does not keep it from the SDK's `DraftFlags`, found on the lab) and set on the stored message, read back from the message's flags when a draft opens; Request Read Receipt is a check item in GNOME's composer (`OpenDraft::request_read_receipt`, which makes the next save due and asks nothing itself). Tested: `requests::a_read_receipt_asked_for_goes_with_the_drafts_next_save_and_is_read_back`. Sign is not offered: Sign for one message is offered by none of Proton's apps |
| The SDK has no call to send a read receipt, and keeps no sign of one sent, so a received message asking for one (`Disposition-Notification-To`) could not be answered | `read_receipt`: the notice offers Send Read Receipt where the message's parsed headers ask and its flags do not say one went (`RECEIPT_SENT`, 1 << 11), read from the store only; pressing it asks Proton's own request once (`POST mail/v4/messages/{id}/receipt`, as the web app does), refused where the message does not ask or is the account's own, and keeps what it sent in the core for the run (`read_receipt::Sent`), so a second press asks nothing. Never sent by itself. Tested: `requests::send_read_receipt_asks_one_request_and_its_notice_nothing` |
| The SDK checks no recipient of a draft held with its default options; Proton's apps turn the checks on (`address_validation_enabled`) and with them its own saving, which would save to Proton at each change | `drafts::OpenDraft` holds its draft with the checks on and the SDK's saving off: Cera saves as one types (`OpenDraft::save`), and the SDK checks each address put on the draft (`OpenDraft::set_recipients`) in the background |
| The SDK looked each new recipient up twice (`keys/all`, once for whether it exists and once for its lock, in two tasks at once, so neither found the other's answer in the cache, and a failed answer, which the cache does not keep, was asked again), and again each time an address is taken off and put back, as an edited token is | Patch 0039: one task validates and then calculates the locks of the addresses that validated from the cache the validation filled, one that failed taking the default lock with no request; counted as background work, so a draft's lookups settle exactly. `recipients::set` keeps what was found of each address for the draft's life and puts it back with the address, so an edit asks nothing. A token is made only of a finished address, never per keystroke. Tested: `requests::a_composer_opened_from_a_mailto_link_asks_for_nothing_but_its_addresses_keys` (three addresses, three lookups) and `requests::email_attendees_asks_what_a_new_message_to_them_asks` (two, two) |
| A lock the SDK could not work out (a key problem, a failed request) goes back to `PrivacyLockState::Default`, the state of one never worked out, and the reason is only logged: the token would say "checking" for ever | `RecipientWatch` asks once, for that address alone and only while online, what went wrong (`recipient_send_preferences`) and shows it as a warning in words (`recipients::key_problem`; tested with a key that cannot encrypt) |
| Offline, an address is left `Unchecked` and its lock unworked, and nothing checks it again | `RecipientWatch` asks the SDK again once the account is online, at most every half minute after that (tested: not checked offline, end to end once the line is back) |
| A draft opened from the store (Proton out of reach) keeps no lock (`privacy_lock` is not saved), and a check under way when it was saved stays `Validating`; the SDK checks such a draft's recipients only when it was fetched from Proton | `OpenAccount::open_draft` asks the SDK to check them again when the draft came from the store (`DraftSyncStatus::Cached`); not shown on the fake, which cannot hold a draft's copy back |
| A draft's updates are broadcast with room for eight: a watcher that falls behind loses them, and Proton's apps go on past the loss, so a state can be missed for good | `RecipientWatch` reads every field afresh when it fell behind |
| `remove_single_recipient` takes off only an address of its own, not a contact group's member, so a group's address taken off stayed | `drafts::set_addresses` keeps a group as a group with the members still wanted (tested) |
| Saving leaves out every recipient whose check failed (`to_message_recipients`: not an address, no such Proton address, or `Unknown`, which a passing error gives), so Proton's copy of the draft lacks an address its token shows | The token shows it as an error ("Proton could not check this address"), Send is not offered for it alone, and an `Unknown` is checked once more by the watch. *Open:* the draft at Proton still lacks it meanwhile |
| Signing out (`delete_account`) removes the account's database as if it were a folder, so its `-wal` and `-shm` stay, and it removes the mail cache but not the core's (`cache/core/<user>`, `<user>_images`) | `OpenAccount::sign_out` drops the account's stores, then removes what in `data/accounts`, `cache/core` and `cache/mail` is named for the account (tested: one `DELETE /auth/v4`, nothing named for the account left) |
| The SDK's action queue reports an action's failure as `ActionError::Action(error)`, which shows the error but is not its `source()`; the event loop's `EventLoopError::Provider` and several `#[error(transparent)]` wrappers do the same, and the mail product's provider error is private | `mail::action_error::<T>` takes the action's error out of the queue's; `problem::inside` knows the hiding wrappers; a provider error the SDK keeps private says only whether the network failed (`Offline`). Tested: a refused poll and a late undo |
| The SDK's errors reach Cera as many types whose kind (offline, signed out, slow down) is only in the text, and `MailContextError`'s transparent `Api` hides the API error from `source()` | `cera_core::problem::Problem::of` walks the error's causes for `ApiServiceError`, looking inside `MailContextError::Api` too; `mail::sdk` turns each SDK error into `MailError::Proton(problem)` when one is found, its text otherwise (tested: refused with Proton's code, unavailable, slow down) |
| Opening an account just signed in (`NewMailUserContextOptions::login`) fetches the user and their settings again, which the sign-in fetched moments before (seen against the fake) | Accepted (2026-12-25): the sign-in fetches them only to check the key passphrase and keeps them nowhere; a new account's mail store starts empty, so the default options fetch them too, and `login`'s fresh copy is right when signing in again. Two requests once per sign-in; saving them would take an SDK patch |
| A store's connections close on its worker threads after the store is dropped, and SQLCipher frees what a close uses at exit: a process ending just after dropping a store crashed | Patch 0009: a dropped pool waits for its workers to close (2 s at most). The tests' binaries end cleanly every run, which they did not |
| The SDK's search index worker is a thread of its own that nobody joins, with its own store: a process that ended while it closed that store crashed in SQLCipher's clean-up at exit (`sqlcipher_free` against the connection close; `SIGSEGV` after the last test of the core's test binaries, about one run in a few hundred, found by a core dump of the test binary) | Patch 0027 lists the workers running with their contexts' tokens and gives `wait_for_closed_search_workers`; `stores::ready` registers an `atexit` handler with it just after SQLite starts, so it runs before SQLCipher's own (last registered, first run), and the process waits (five seconds at most) for the workers of closed accounts. A running account's worker is not waited for, so quitting is not delayed |
| The SDK keeps an account in several SQLite stores, each with its journal and connections: one core with one account holds 74 files open (measured on the Mac, 2026-12-30), and macOS starts an app allowed 256, so a Mac core with a few accounts would fail at its next store with "unable to open database file" (the core's tests did, at sixteen threads, before the limit was raised for them) | `cera_core::stores::allow_open_files` raises the soft limit to the hard one, at most macOS's `OPEN_MAX` (10240), once in `Core::open` before the first store, on the Mac alone (Linux's sessions allow 1024, and some libraries still `select()`); tested: a Mac-only unit test, and the core's tests on the build Mac |
| SQLite marks itself started before its extra start-up step has run, and SQLCipher's is that step (it registers `sqlcipher_export` and sets up the crypto provider): a second thread that opens a connection just then finds it started and uses it half made, so a test binary failed with "no such function: sqlcipher_export" and, about once in a few hundred runs, crashed | `cera_core::stores::ready` starts SQLite once, behind a `Once`, in `Core::open` and before every store check, so no thread of Cera's meets it half started (tested: the lib tests, which started SQLite from three threads at once, failed 4 runs in 200 before, and none in 400 after) |
| A draft saved to Proton leaves out each recipient the SDK has checked and found not to exist (`ValidationState::DoesNotExist`, `InvalidEmail`, `Unknown`: `RecipientList::to_message_recipients` skips them), and keeps one whose check has not ended: whether an address is saved depends on whether its check came back before the save | Not guarded in code yet (the composer shows each token as the SDK checked it, `recipients::tokens`). The tests answer every address's keys, so the check always ends valid and the save never depends on its timing (`mail::a_draft_keeps_its_copies_apart`) |
| A `sqlite_watcher` thread never ends: `Watcher::new` gives the thread an `Arc` of the watcher that owns the command channel's sender, so the channel never closes and each store leaks the thread for the life of the process (about 830 of 1990 threads at the end of the core's integration tests, which run in one process) | Not guarded: a patch holding the watcher weakly in the thread (a vendored `sqlite-watcher`, `[patch.crates-io]`) made guard tests fail and hang, and was not kept. The core's integration tests reach about 1950 threads, near the 2048-task limit podman gives a toolbox by default, so a second build or test in the same toolbox can fail with "Resource temporarily unavailable"; one gate at a time keeps them clear |
| An account keeps one session (a unique index), and the SDK replaces it as it pulls a fork, before the key passphrase is checked. Its session observer took the replaced session for a sign-out: it cleared the account's mail cache and ended every session it had, the new one too | Patch 0007 makes the observer act only when the account is left without a session. `SignIn` reads each account's session just before each poll; when the fork lands on a signed-in account, whether the sign-in then fails or not, it puts the account's session back first and then ends the forked one at Proton, once (tested). A sign-in to a signed-out account that fails ends its new session |
| A scroller's worker runs until the scroller is dropped | Hold a scroller exactly as long as its view; nothing else ends it |
| A scroller's handle holds the store's observer (`source_db_handle`) beside its updates: dropping it stops the list following the store without a word, and an `async move` block that reads only `handle.updates` takes that field alone (Rust's precise capture) and drops the observer | `views::live::forward` takes the handle apart and moves the observer into the task by name (tested: a place's rows change when a message is read) |
| A script evaluated in a WebKit script world keeps its top-level `const` and `let` names for the page's life, so the body's measure, a script with a `const`, failed with "Can't create duplicate variable" every time after the first: the body kept its first height whatever the zoom | Every script evaluated in the world is a function called at once (`body_view::MEASURE`), and a failed measure is logged (tested: `the_measure_keeps_its_names_to_itself`) |
| A GTK list moves the keyboard's focus to a row (`scroll_to` with `FOCUS`) only while it holds the focus itself, and a dialog closing gives the focus back to the row widget it saved, which the list has by then given to another row or let go of: after a triage from Go To, a picker or a toast, ↓ went on from the top | `message_list::Keyboard` follows where the window's focus goes: the row selected after rows leave takes the focus at once, or as soon as the focus comes back from a dialog, menu or toast, or the window is active again, the list given the focus when it does not hold it (tested: `message_list::place_tests`) |
| A GTK list whose focused row's item is replaced (`ListStore::splice`) loses its scroll anchor and jumps to the top, under the pointer, as a row is marked read | The Mail list's rows are `RowObject`s that change in place and say so with a `changed` signal; the row widgets redraw from it (`linux/cera/src/message_list.rs`) |
| A `TreeListModel` asks for a row's children more than once (to know whether it can open, and again when it opens), and a row whose children model was `None` stays a leaf for good; replacing the root's items on every count change lost the sidebar's hover, focus, scroll and closed sections | The sidebar's rows are `EntryObject`s keyed by `Entry.key`, each holding its children's store, made once; a new reading changes an object's line in place and says so with `changed`, adds and removes only the keys that came and went, and makes a row anew only when it gains or loses all its children (`linux/cera/src/sidebar.rs`, tested under `gtk_test`); the places' rings are read once per burst, 150 ms after the first |
| A page for a list or a conversation started on its spinner, so a store that answered in a few frames flashed it | The page starts on the empty list or column; `mail_window::spinner_unless_answered` turns it to the spinner after 300 ms unless something has answered (tested). A list made anew for the same mailbox keeps the conversation shown through `MessageList::keep_reading` |
| `InspectableContactDetails::get_from_contact` answers **any** failure of reading a card (no network, the request guard's stop, Proton's refusal, a card that does not decrypt, a signature that does not verify, two cards that both carry a kind of property) with a card of the name and the addresses, and reports success. A window showed that as the whole card, offered Edit on it, and Save then failed in the SDK's words (`decrypt_and_verify_sync(...)?`). One bad card also hides the others: `vcard_details` fails if any card does | Cera has its own card read, `OpenAccount::read_contact` (and `stored_contact`, which never fetches), in `cera_core::contacts::read`: the fetch is `Contact::sync_with_card` with its error kept (a `ContactError::Api` hides the network error from `source()`, so `Problem::of` looks inside it), each card is decrypted on its own, and the answer is a `CardRead { card, problems }` with `NotFetched(Problem)`, `NotDecrypted`, `SignatureFailed` (the details still shown, the signature not trusted) and `Unreadable`. A window draws what there is with `CardRead::line()` at the top of the card, offers Try Again where `worth_retrying`, and offers Edit and Save only on a card with no problem (`is_complete`); `OpenAccount::contact` is the whole, verified card or an error, never the fallback (tested: `a_card_read_whole_has_nothing_to_say`, `a_card_proton_refuses_says_it_was_not_fetched`, `a_card_read_offline_says_so_and_reads_whole_when_back`, `a_card_whose_signature_fails_is_shown_with_a_line`, `a_card_that_does_not_decrypt_is_shown_without_it_and_says_so`) |
| Selecting a contact fetches its card when the store has none, so holding Down across a list asked once for each contact passed, though only the last was wanted | A selection begins a read (`contacts::Reads::begin`) and a fetch waits `Reads::SETTLE` (250 ms) and goes only if its read is still the latest (`is_latest`): arrowing past contacts asks the store, never Proton. A contact the person asks for by name (Show Contact, Edit Contact from another window, Try Again) is fetched at once. Go To's New Message, Show Mail and Copy Address on a contact act on the list's addresses (`Entry::address`) and select, read and fetch nothing (tested: `arrowing_through_the_list_fetches_only_the_card_it_rests_on`, `go_tos_actions_on_a_contact_fetch_no_card`) |
| A `GtkViewport` places its child before the adjustment's `changed` reaches a handler (it holds the adjustment's notifications while it lays out), so a scroll set on `changed`, or on a tick, comes a frame late: a new time grid painted one frame at midnight, then jumped (seen on the GNOME VM, 2026-12-27) | The hours' value and range are set before the grid's first layout, which only narrows them to the page (`views::scroll_from_the_first_frame`); a view drawn again keeps its page, so it is not scrolled at all (checked on the VM with a frame-by-frame recording: opening, a step, a view switch, a calendar hidden and shown) |
| WebKitGTK gives its contents' size as its natural height, and a page is at least as tall as its view, so a body view once too tall never shrinks; a view shorter than its document paints nothing; a measure taken right after a resize reads the old width | Bodies sit in a `BodyHolder` that is exactly as tall as measured, starting at the height the body had last time (by account and message, kept for the run) or a guess from its HTML's length, and measured again whenever the page's size changes (a `ResizeObserver` on the page and each picture's load post a message to the view, by name, in Cera's own script world: a zoom, a picture, a width, a quote unfolded); the measure counts the content and the root's spacing, grows to WebKit's natural height only when that exceeds the view, waits until the page has the view's width, and puts the page back at its top (`linux/cera/src/body_view.rs`) |
| A scroller answers from the cache at once and fetches the next page from Proton in the background, which arrives later as a refresh; a run that stops at the first answer lists only what the cache had (threads synced as messages were missing), and dropping the scroller cancels the fetch | `scroll::first_rows` waits until it holds as many rows as the label has, up to the count, asking for more pages only while the scroller says Proton has more (the list changes' application tested) |
| `action_label_as` (the SDK's Label As) takes off every label it is not told to keep: a label left out of its lists is removed from every row, so a picker that did not show a label (one only some accounts of a merged selection have) would strip it | `OpenAccount::label_as` names the labels to add and to take off, and passes every other label of the account as one to keep, so nothing else changes (tested: a label on one row of two stays) |
| `available_label_as_actions` refuses an empty list of rows rather than answering that no row has a label, and says only all, some or none, not how many | `OpenAccount::label_counts` reads the rows' labels from the store itself (one query, no request) and counts them, and answers an empty list with no call (tested) |
| A conversation scroller does not give a row again when only its labels change: a list's rows still showed a label taken off or put on moments before (seen on the VM, 2026-12-27), so a count made from them would make Label As… say "Label As Travel" on rows that have it | Go To and Label As… read the labels of the rows selected from the store as they open (`label_counts`), never from the list's rows; the store has the change at once (tested on the fake) |
| A folder or label just made has no counts in the SDK's store until Proton's event telling of it arrives (the SDK makes them from that event), and moving or labelling mail into it before then fails in the store ("Failed to apply destination label"); catching up for that event was the SDK's whole poll (core, mail and contacts, mail again), the place fetched again and every place's counts, seven requests where Proton's web app keeps the place from the create's own answer and asks nothing more (WebClients `packages/mail/store/labels/actions.ts:51`) | `OpenAccount::made` waits until Proton has the place (the SDK keeps it from the create's answer), then writes its counters at nought, which a place just made holds, with the SDK's own `ConversationCounter::new` and `MessageCounter::new`; Proton's event, when the loop next hears it, puts its own counts over them (on that turn the SDK fetches the place and the counts, three requests, as it does for a place made on any device: the event loop's cost, not the move's; seen on the VM, 2026-12-28). New Folder, New Label and Move to…'s folder made in an account that lacks it go through it (tested: the move fails before, works after, nothing polled; a folder made in Move to… across two accounts and moved into is the web app's two requests, `guard.rs`, `MOVED_MAKING_A_FOLDER`) |
| *Open:* a draft deleted moments after its first save showed again in Drafts until the next poll (seen once on the VM, 2026-12-26): the discard leaves the store, then Proton's event of the draft made brings it back, and its deletion's event takes it away | Not guarded: the poll a moment later puts it right, and catching up at once would be a request the event loop makes anyway. Worth a test on the fake before guarding |
| *Open:* a message sent from a reply's draft can stay in one computer's store as a draft (seen 2026-12-27: lab account B's "Re: Cera lab test 1" listed in All Drafts and All Sent there, a sent message at Proton, and in no other store), so that computer lists a draft Proton does not have; opening it as a draft fetched Proton's copy and put the store right | Not guarded yet: how the store came to keep the label is not known (the reply was sent from `cera-dev` on 2026-12-25). Worth a test on the fake of a reply's draft sent, and its labels after |
| *Open:* the SDK labels, unlabels and moves conversations one per request (`split_request(ids, 1, …)`; messages go 150 at a time), so twenty conversations moved or labelled are twenty requests, though the endpoint takes a list | Not changed: how the SDK asks is Proton's, and a patch should know why it asks one at a time. Seen on the fake (`tests/core/pickers.rs`). Proton is not asked: why it asks one at a time is read from their public repositories (maintainer, 2027-01-01, D-0033) |
| The SDK has no "mark a place read", and marking read by conversation is one request per conversation (the same `split_request(ids, 1, …)`), so a place with fifty unread conversations is fifty requests | `OpenAccount::mark_place_read` marks the place's unread messages read through the message call (`Act::Read`, up to 150 ids in one `PUT /mail/v4/messages/read`), from the store's own list: one request however many, undone by `Act::Unread` the same way (`tests/core/actions.rs`, `a_whole_place_is_read_in_one_request_and_unread_again`) |
| Emptying Spam or Trash: the SDK's `action_delete_all_in_label` is one `DELETE /mail/v4/messages/empty?LabelID=`, and it is the only call that asks for it | `OpenAccount::empty_place` uses it, after `messages_in` counted what the question names; busy accounts answer an empty `Pending` (`a_place_is_emptied_with_one_request`) |
| The SDK's label update takes every field, and Proton accepts only its palette's colours (`WellKnownLabelColor`), so a rename or recolour that passed a label's other fields as they were would refuse a colour made elsewhere | `rename_place` and `recolour_place` read the label from the store and pass the rest unchanged, a colour off the palette becoming the nearest palette colour (`places::nearest_colour`); `places::name_problem` checks a name before a request (`a_place_is_renamed_and_recoloured_keeping_the_rest`) |
| A message deleted at Proton leaves its entry in the content index: the SDK queues its removal by the store's ID and deletes the row in the same write, so the index worker finds no Proton ID to remove (`mail-search/src/worker.rs`, `remove_message`). When none of a search's index matches resolves to a stored message, the SDK's search fetches each one by its ID, `GET mail/v4/messages/{id}`, four at a time, up to a hundred (`mail-common/src/mail_scroller/source/local_search.rs`, `try_fetch_unresolved_hits`), every one of them gone | Cera never lets the SDK search the index: Return's list asks the SDK's search scroller for Proton's search alone (patch 0021, `SearchOptions::proton_only`) and searches the index itself (`OpenAccount::found_here`), resolving each match from the store alone, never fetched, as Proton's web app drops a match its message cache lacks (`applications/mail/src/app/contentSearch/search/Search.ts`, `runQuery`). A match whose message the store no longer has is removed from the index (`OpenAccount::content_matches_where`): the fill keeps every indexed message's metadata, so only a deleted message is missing. Tested: `guard.rs`, `matches_of_deleted_messages_are_never_fetched_one_by_one` (the SDK's own search fetches each deleted match; Return's list asks Proton's page alone, `SEARCH_LISTED_WITH_GONE_MATCHES`; afterwards the SDK's search asks for none either) |
| The SDK keeps one search per account: its results live in one table (`SearchScrollData`), which every new search scroller clears, so two searches open at once in one account show each other's results | The search field's suggestions ask Proton directly, one page and nothing kept (`OpenAccount::ask_proton`), and a window holds one search list at a time (tested: a question asked while results are listed leaves the list as it is) |
| `MailScroller::search` finds the account's All Mail label with `expect` and panics while the store lacks it | `OpenAccount::search_label` finds it and answers an error instead; every search goes through it (no test: the fake always has the label) |
| The SDK's search asks only for keywords and only over All Mail; `change_label` would make a second request for the first page in another place | Patch 0014 (and 0019 for `To` and `Subject`): `SearchOptions` carries Proton's `From`, `Attachments`, `Begin` and `End`, and `MailScroller::search_in` searches one place from its first page (tested: the tokens and the place reach Proton) |
| A search fetched its next page ahead even when the first page held fewer results than a page, so most searches asked Proton twice | Patch 0014: a server's short page is its last, and nothing is fetched after it (tested: a search in one place, one request; the SDK's own search tests count without it) |
| Typing in a search field would ask Proton at each keystroke, an older search's late answer could replace a newer one's, and a search Proton never answers would say "Searching" for ever | `finding::Pacer`: two letters at least, one question per 250 ms pause, numbered, older answers dropped, answers had given again; `ask_proton` gives up after 10 s with `MailError::Timeout` (unit-tested; tested on the fake: one request with its tokens, a question never answered given up; on the VM, one request per account for a typed word) |
| Proton gives a conversation's recipients in its canonical form (a Proton address without its dashes and dots), while a message and the person's own `Address` keep it as written, so the two never compared equal and To Me kept nothing (seen with the lab accounts, 2026-12-27) | `mail::canonical` compares both as Proton compares mailboxes (lower case, the local part without `.`, `-`, `_` and `+…`); rows keep their recipients so (unit-tested; To Me tested on the fake and checked on the VM) |
| The SDK changes only two mail settings itself (Categories and Next Message on Move, through its queue) and offers nothing for the rest Preferences show | `OpenAccount::set_proton` makes the web app's own request for each (`PUT mail/v4/settings/...`, WebClients' `mailSettings.ts`) and keeps Proton's answer in the SDK's store at once, so the SDK's own readers (conversation mode, sending's delay, a new draft's key, the body's remote content) follow before the next poll (tested on the fake, each change read back) |
| Each answer to a mail setting's change holds every mail setting as it stands then, so two changes in flight could put an earlier value back when the older answer is kept last | One change at a time per account (`settings_lock`), each answer kept before the next is asked (each step read back on the fake; the race itself is not shown there) |
| A change to the value an account has already is still a request | `set_proton` compares with the store first and asks Proton nothing (tested: no request for four settings already so) |
| Block Email Trackers is two flags of `ImageProxy` taken off by two requests, each answer holding the whole new value | Off, the flags set go one after the other, the one that stores content as attachments first, as the web app's `PreventTrackingToggle`; on, the proxy's flag alone (tested: two requests in order, only with both set) |
| Proton's logo for a sender is kept for the process (`Senders::logos`), so a logo fetched before Show Sender Images was turned off still showed | `sender_picture` reads the setting before the logo, contacts' photos still first; GNOME's own kept pictures are forgotten as the setting changes (tested on the fake: off shows initials with nothing asked, on again shows the kept logo) |
| Proton refuses a range of events longer than about two months ("Time window is too big", code 2000: 62 days answered, 120 refused) | `kept_events` asks a longer range in parts no longer than `calendar::LONGEST_FETCH` (62 days), each kept as it comes (tested: four months asked in two parts, each within the limit) |
| Two reads of the same weeks at once (a window and Go To, two windows) each found them missing from the store and asked Proton for them | One lock per calendar while its ranges are read (`RangeLocks`): the second waits for the first's fetch and finds the weeks kept, as the web calendar reuses a fetch on its way (tested: two reads at once, one fetch) |
| A range of events asked of Proton before a change to one of them (the person's, or another device's from the change log) and kept after the change put the event back as it was, a deleted one too, and the change log, already past that change, never set it right: Cera's calendar store keeps every event Proton lists for a range as it comes | Everything kept from Proton is written under the calendar's lock (`RangeLocks`), which a fetch holds from before its request to after its save: a range, a part of the wider fill, an event fetched by itself (the change log's, the whole fill's by ID, a reminder's, an invitation's read again), each page of the change log (`poll_calendar`), and a change the person makes (`OpenAccount::sync`: shown ahead, then Proton's answer kept, or undone). A change waits for a fetch on its way, at most one request, and is kept after it. No request is added. Tested: `calendar::a_range_on_its_way_while_an_event_is_changed_keeps_the_change` (a week's events held 600 ms on the fake while an event is changed; without the lock the old copy came back) |
| Proton lists one kind of event per request (four kinds: `Type` 0 to 3), and Cera asked them, and the calendars shown, one after another: a cold week took 0.7 to 0.8 s a calendar (measured on the GNOME VM, 2026-12-27) | `events_between` asks a range's four kinds at once, as the web calendar's `getPaginatedEvents.ts` does, and `period` reads the calendars shown at once, four at a time; the same requests, never more (tested: the window's first read, `tests/core/guard.rs`) |
| `muon` keeps one connection to a server: over HTTP/1.1 it sends one request at a time on it (a lock on the sender), over HTTP/2 they go at once. Proton's API offers HTTP/2, the fake Proton of the tests only HTTP/1.1 | Nothing to guard at Proton; a test on the fake cannot show requests going at once, so the window's first read is tested for its count, not its time |
| A request out of Proton's reach fails only after about ten seconds, the SDK trying again (the calendar's list and a period on a line cut, measured on the fake, 2026-12-27) | When the SDK's network monitor already knows the account offline, the calendar asks nothing and reads the store at once (`known_offline`); a period or list out of reach reads what the store holds instead (`period_read`, `calendars`; tested, `tests/core/calendar.rs`) |
| The SDK unlocks an address's keys and a calendar's key anew at each call (19 to 86 ms a calendar a read, measured on the GNOME VM, 2026-12-27), and each read decrypted every event of its range again | `calendar::Unlocked`, per account: a calendar's keys kept while its bootstrap is the same, forgotten when an event fails to open with them; each event decrypted kept while Proton's form of it is the same, 5000 at most (unit-tested: an event kept as Proton gave it; the bootstrap fetched again after `CalendarKeys` tested on the fake) |
| Proton refuses a zone it does not keep ("The time zone is not supported", code 2011), among them `Etc/UTC`, which a Linux system with no zone chosen has, and an alias the IANA database keeps for an old name, `US/Pacific`, a system's zone on the Mac VM: every calendar read failed on such a system (seen on the GNOME VM, 2026-12-27, and the Mac VM, 2026-12-30) | What is asked of Proton names the zone it keeps (`cera_calendar::zones::proton_zone`), as the web calendar's `getSupportedTimezone` does: a zone Proton keeps as it is (the web calendar's list), an alias as the zone it links to (`timezone-support`'s links, from tzdata), and a zone Proton refuses as the one it keeps for it (`unsupportedTimezoneLinks`), for a range, an event's times and a first calendar's zone; the times shown stay in the system's zone (unit-tested; on the fake Proton, which refuses the alias: `calendar.rs`, `a_range_in_an_alias_zone_is_asked_in_the_zone_it_links_to` and `a_zone_proton_refuses_is_written_as_the_one_it_keeps`) |
| The SDK's iCal parser drops the properties it does not know, among them `X-PM-CONFERENCE-ID` and `X-PM-CONFERENCE-URL`, where Proton's apps keep an event's Proton Meet or Zoom link: read through the SDK alone, the link was missed, and an event Cera wrote back from what the SDK read lost it | The conference is read from each decrypted part's text (`cera_calendar::conference::read`, `links::conference_url`), then from the place and the notes as the web calendar finds a link; it is kept with the event's fields and written back as the web calendar writes it on every change, move and single edit (`edit::Sealer`, `edit::with_lines`; unit-tested, and against the fake in `tests/core/meet.rs`) |
| Proton deletes a Proton Meet meeting itself once no event holds its link, and with its event (seen on the lab accounts, 2026-12-27); the web calendar never deletes one | Cera asks nothing to delete a meeting (Remove Meet Link only takes the link out of the event), and makes Proton's automatic link only when the event is saved, so a question cancelled leaves no meeting behind (`cera-dev meet-check` notes what Proton did) |
| A meeting's name follows the event's title only through `VideoConferencingData.MeetEncryptedTitle` with the event's change, sealed with the meeting's key, which only the link's password opens | The key of a meeting made in this run is kept in memory (`calendar::Meetings`), else asked once by its link (`GET meet/v1/meetings/by-link/{name}`) and only when the title changed; a name that cannot be sealed lets the change go without it (tested: `guard.rs`, `MEETING_RENAMED`) |
| The list of calendars was asked of Proton at each look (every window opening, each Go To) | Kept five minutes per account (`OpenAccount::calendars`), forgotten when the person makes one (tested: a second look asks nothing) |
| The same refused zones in an event written: an event made or changed on such a system (`Etc/UTC`) was written with `TZID=Etc/UTC`, and a zone with no name (a fixed offset) failed to write at all | Each end's zone is written as the one Proton keeps for it, at the same moment (`edit::kept_zone`: `Etc/UTC` as UTC, `Etc/GMT-1` as Paris), a nameless one in UTC; the card and the pane compare zones by Proton's names, so `Etc/UTC` and UTC are not "another zone" (tested against the fake) |
| A zone chosen in the form had to be the start of an IANA name; with this computer's zone (`Etc/UTC`) not offered, the row showed the list's first, Africa/Abidjan, as if chosen | The picker's rows are the core's (`cera_core::zone_picker`): UTC is offered, every zone is shown as the name Proton keeps for it (`proton_zone`), a name the system gives that is not in the list is added under that name, and words find city, country (the tz database's `zone.tab` and `iso3166.tab`, kept in the build), offset and abbreviation; local data, no request (tested) |
| The SDK keeps no calendar settings (`calendar/v1/user-settings`), so Show Week Numbers and the default calendar would be asked at each look | Asked as the web calendar asks and kept with the list of calendars (`calendar_settings`); a change writes the web calendar's request, keeps Proton's answer, and a value the account has already asks nothing; the same for a calendar's `Display` (tested: one read for two looks, no request for a value so already) |
| The SDK's `CalendarBootstrap` drops a calendar's `CalendarSettings` (default event length and notifications), and the SDK has no request that writes a calendar's name, colour, description or settings | Read from the bootstrap's answer as the web calendar reads it (`calendar_details`, one request, kept as the list is and re-kept from Proton's answer to a write); written with the web calendar's own requests (`PUT calendar/v1/{id}/members/{member}` for name, colour and description, `PUT calendar/v1/{id}/settings` for length and notifications), only for what differs, so a Save that changes nothing asks nothing (`change_calendar`; tested in `tests/core/guard.rs`). The bootstrap itself is fetched as Proton answers it (`GET calendar/v1/{id}/bootstrap`, the request the SDK makes) and kept whole, so the `CalendarSettings` and the passphrase's ID the SDK's type drops are kept with it in that one request, and followed from the calendar's change log (`CalendarSettings`) as the web calendar follows them; an event's card and pane say the calendar's reminders in words from the store with no request of their own (`kept_calendar_details`; `tests/core/guard.rs`, "the calendar's reminders come with its bootstrap and ask nothing"). A store saved before the settings were kept has a bootstrap without them: the warm-up (`warm_calendar`) reads them once for each such calendar, in the one request the bootstrap is, once a run, and nothing for a calendar whose store has them or has no bootstrap yet (`read_missing_settings`; "a bootstrap kept without the calendar's settings has them read once by the warm-up") |
| The SDK has no request to make a calendar with the web calendar's defaults, to subscribe to one or to add a holiday calendar; Proton names a subscription by what the web calendar sends (its address cut to 100 characters) and renames it from the feed's own `X-WR-CALNAME` once fetched, ignoring a name given (seen for lab account A, 2026-12-28); and removing a subscription, like deleting one's own calendar, needs the password's scope (9101), while a holiday calendar is removed without it (`DELETE calendar/v1/{id}/managed`); and Proton refuses a calendar past the plan's limit only after the request ("Number of calendars exceeded limit", seen 2026-12-28) | `calendar::adding` makes each as the web calendar does: a new calendar's settings and the account's first default calendar written after it, a subscription checked first (`POST calendar/v1/subscription/validate`, its refusals in the web calendar's words, nothing made), so a refused address costs one request; a holiday calendar joined with its passphrase's session key encrypted to the address and the passphrase signed, refused at once if already added; the plan's limit checked first from the kept list, as the web calendar's `calendarLimits.ts` does, so a calendar past it asks nothing; the directory kept as the list of calendars is (tested: `tests/core/managing.rs`, three budgets in `guard.rs`). Subscribe asks no name, and a subscription's removal goes to Proton's page with Delete Calendar… (Flatpak: nothing new; Proton fetches the address, Cera does not) |
| The SDK has nothing for booking pages, and a free plan cannot make one: the web calendar's list (`GET calendar/v1/booking`) answers a free plan with an empty list, not a refusal (lab account A, 2026-12-28) | `cera_core::booking` ports the requests and their sealing from WebClients with the SDK's crypto only; the list is kept five minutes per account, a refusal kept the same way, so the Calendar window's opening and each composer ask at most once; on a plan without booking pages the composer asks nothing, and whether one may be made is the web calendar's rule from the user, with no request (tested: `tests/core/booking.rs`, four budgets in `guard.rs`) |
| A guest's booking writes the page's `X-PM-BOOKINGUID` in base64url (`bookingSubmissionUtils.ts`), the page itself has it in standard base64, so the two never compare alike | `booking::same_uid` compares them in one alphabet, padding left out; the property is read from each part's text (`booking::booked_uid`, folded lines and parameters allowed), since the SDK's parser drops it |
| The web calendar reads a page again to change it; reading it each time before a `PUT` would be a third request where its edit makes two | Cera keeps the page's answer with its details (`BookingDetails`), so an edit is its read and its change; the secret is sent back as read where its signature holds, and the words and slots sealed again from what the dialog holds, as the web calendar sends them |
| The SDK has no request to share a calendar, with people or by link, and its `CalendarBootstrap` drops the passphrase's `ID`, which a full link names; Proton's permissions are bits (`WRITE` 16, `READ` 32, `AVAILABILITY` 64), easy to misread as the web calendar's names suggest another order | `calendar::sharing` does it as the web calendar's settings do: people read (`members/all`, `invitations`) and invited with the passphrase's session key encrypted to each invitee's key and signed by the owner's address in the critical context `calendar.sharing.invite`, an address Proton would refuse (one's own, one already invited, not a Proton account, past 49) refused with nothing sent; links made with a cache key encrypted to the calendar's key and only its salted hash sent, a full link's passphrase sealed with a key only the link holds, and read back from Proton's answer. The passphrase's ID is read with the calendar's settings (`calendar_details`, kept), whose answer is kept as the bootstrap too when none is, so a full link asks for the calendar once. A free plan's Share… is the web calendar's upgrade notice and asks nothing (tested: `tests/core/sharing.rs`, three budgets in `guard.rs`; Flatpak: the clipboard only) |
| The SDK has no export of a calendar, and the web calendar's asks for every event of it at once (one request each, after listing their IDs a hundred at a time), a burst the request guard would stop for a large calendar | `calendar::exporting` makes the web calendar's file (`METHOD:PUBLISH`, `X-WR-TIMEZONE`, `X-WR-CALNAME`, `X-WR-CALDESC`, Proton's VTIMEZONEs first, each event with its alarms, the calendar's default ones where it keeps none) but reads each event from the store where it is kept and asks Proton only for the others, five a second at most, so an export is steady reading far under the guard's limits; an event that does not decrypt is left out and named, not its whole page as in the web calendar; Cancel stops the asking between two groups (tested: `tests/core/exporting.rs`, a budget in `guard.rs`; Flatpak: the file chooser portal) |
| The SDK has no import of an `.ics` file, and the web calendar's sends a batch every 300 ms without waiting for the last answer and asks for every changed occurrence's series at once | `cera_calendar::import` reads the file as the web calendar's import does (its checks and words, each event cut down to what Proton keeps, the zone each TZID names, Windows and Outlook names among them, through Proton's own reader `mail_ical` with the repairs it needs; each `EXDATE` written one value to a line as the web calendar writes it, since Proton refuses a line of several date-times with "Date-time must be localized", seen 2026-12-29); `calendar::importing` seals each event and sends ten to a request as the web calendar does, but waits for each answer before its 300 ms pause, slows by half after a 429 as Proton asks, fails a request after five 429s in a row, and asks for a missing series one at a time with the same pause; each event Proton takes is kept in the store from its answer, so the window shows it with no fetch (tested: `cera-calendar` `import.rs`, `tests/core/importing.rs`, a budget in `guard.rs`; Flatpak: the file chooser portal, and a dropped file the FileTransfer portal) |
| Proton's iCalendar reader (`mail_ical`) takes a parameter on a reminder's `TRIGGER` to mean a date, so `TRIGGER;VALUE=DURATION:-PT15M` (the default, written out: Thunderbird writes every reminder so) is dropped with the reminder | `cera_calendar::import`'s repairs take `VALUE=DURATION` off a trigger before Proton's reader sees it, for an imported file and an event a DAV client writes alike (tested: `import.rs`, `a_trigger_marked_as_a_duration_keeps_its_reminder`; `tests/core/dav.rs`) |
| The SDK keeps an address's `Signature` (its drafts read it from the store) but has no request to change it, and a change written beside it would leave the store, and the next draft, on the old signature until the event loop told of it | `OpenAccount::set_address_signature` writes the web app's `PUT core/v4/addresses/{id}` with the address's display name and the signature, as `updateAddress` does, keeps the signature and name in the stored address at once, and asks nothing for a signature the address has already; `address_signatures` reads the store with no request (`signatures.rs`, `guard.rs`: `SIGNATURE`). Proton keeps a signature as HTML: Cera edits plain lines only and shows anything richer as it is, to be edited on Proton's page |
| The SDK keeps the account's `WeekStart` (`UserSettings`) but has no request to change it, and a change written beside it would leave its store stale until the next poll | `set_week_start` writes the web app's `PUT core/v4/settings/weekstart`, keeps Proton's answer in the SDK's store as `set_usage_diagnostics` does, and asks nothing for the day the account has already (tested: one request, then none) |
| An event made while a change waits (offline, or while the SDK's network monitor says the server cannot be reached) goes by an ID of Cera's own, which Proton's replaces once it is sent: a window holding the first ID lost the event | `event_id_now` gives the ID an event goes by now; the window looks its popover's event up by it (seen on the GNOME VM, 2026-12-27) |
| The SDK's RSVP answer (`RsvpEvent::answer`) answers again whatever the event holds, mailing the organizer each time, so a second press of the same answer mailed them twice | `answer_event` and `answer_invitation` give `Answered::Already` (or do nothing) for the answer the event holds, asking nothing of Proton, and the event is read again into the store after an answer, so the window shows it at once (tested) |
| The SDK answers an invitation only from its message (its `RsvpKeys`, contacts and mail are the crate's own, and its reply needs the message to answer) | `answer_event` (`calendar/edit/answer.rs`) builds the SDK's `RsvpEventId` from the event in the store, with Cera's keys, bootstrap and a reply sent through `send_ics` from the calendar's address, so the SDK's answering (single edits, reminders, the key packet's upgrade) is Proton's own (tested) |
| Proton refusing an answer surfaced inside the SDK's `RsvpAnswerError`, and a cancelled or uninvited event was refused only after the SDK's requests | Each part of the error is classified (`MailError::Proton(Problem::Refused { code, … })` with Proton's words, tested); a cancelled event, one the person organizes or is not invited to, and offline say why first (`MailError::Invitation`) |
| Saving an event with invitees asked "Send Update to 3 Invitees?" for a change only to its reminders, which mails no one, and named neither the added (invited) nor the removed (cancelled) | `changes::mailing` works out what the change mails as `edit::invite` sends it (an address compared as Proton reads it), and `told` names only those mailed, no one when it mails no one; an attendee taken off is always named and sent a cancellation (tested) |
| Nothing in the core stopped a loop of requests: a read that asked Proton again on each write to the store ran for three minutes against lab account A (2026-12-27, the row below) | The request guard ("The request guard", below; patch 0015): every request of an account is counted, and a kind of request asked far more often than a person's use asks is refused for a while, said once in the log and the window (tested: the loop's shape stopped after the same request's limit; the fake fails any test that trips it) |
| The SDK's own layers cannot refuse a request cleanly: `muon`'s auth layer turns an inner layer's error into a network failure (`ErrorKind::Send`), which the network monitor takes for being offline and the action queue keeps to send again | The guard asks before the session hands the request to `muon` (patch 0015) and refuses with `muon`'s `Other` error, which neither takes for a network failure; the SDK keeps it as text alone (`ApiServiceError::UnknownError`), which `Problem::of` reads back as `Problem::Stopped` (unit-tested) |
| The SDK writes every account's decrypted attachments into one folder (`{mail cache}/attachments/{local ID}/{name}`), and each account's local IDs count from 1 in its own store: two accounts with an attachment of the same ID and file name (both lab accounts got the same newsletter) shared one file, so one could show the other's picture or have it deleted by its own clean-up, which works from its own records. Separately, the same inline pictures were fetched again at every run, which looked like the shared folder's doing but is Cera's own rule: decrypted files are cleared when the core opens and closes ("Signing in"), so the SDK finds each file gone and fetches it again (seen 2026-12-27: 15 requests per opening of a newsletter, in each of eight runs) | Patch 0016 gives each account its own folder, `{mail cache}/{user ID}/attachments`, which also goes with the account when it is signed out (`MailContext::delete_account`); `Core::open` and `Core` closing clear every account's folder and the old shared one (`clear_attachments`). Patch 0017 keeps what Proton sent, still encrypted, beside it (`{mail cache}/{user ID}/kept-attachments/{local ID}`, which `clear_attachments` leaves), and decrypts on each read, so a body's pictures are asked once and never again, in the run or after a restart (`guard.rs`, `PICTURES_SHOWN`, `PICTURES_SHOWN_AFTER_A_RESTART`: 0; docs/design/caching.md, step 2) |
| Kept across runs, an attachment's file on disk could be cut short or changed (a crash while writing, a disk fault), and the SDK read a file it found as it was | Patch 0017 writes each kept file with a magic line and the SHA-256 of Proton's packet; read back, a file that fails the check or does not decrypt is removed with its record and fetched again, once, and never shown broken (`guard.rs`, `a_broken_kept_picture_is_fetched_again_once`; the SDK's `a_kept_file_opens_only_whole`) |
| Decrypting each attachment to a file, the SDK wrote an inline picture's bytes and an invitation's `.ics` to disk in the clear to read them back | Patch 0017 decrypts an inline picture and an invitation into memory (`content_data`); only a file opened or saved is decrypted to a file (`content_path`), in the account's private folder cleared at each start and stop. Cera's Forward as Attachment and its reading of an attendee's answer read into memory too (`guard.rs`, `no_decrypted_picture_is_on_disk_after_a_run`) |
| The SDK's way to give a file for saving (`get_attachment`) decrypts it to a file in the account's folder, so Save and a drag out would have left a decrypted copy beside the one the person asked for; a drag out would have written one before any app asked for it, and for a message that expires | `cera_core::files`: Save and the preview read the bytes into memory (`content_data`, from the kept encrypted copy or one fetch) and write them only to the place the file chooser gave; a drag out is a waiting content provider, so the file (or the message's `.eml`) is written, into the runtime folder's own `drag` folder (`0700`, files `0600`, names made safe, cleared at each start and stop), only when the receiving app asks, and not at all for a message with an expiry; only Open uses the SDK's private folder. Save All writes each card once under a free name and a file that fails never stops the rest. Showing, previewing, saving, saving all and staging each ask Proton for a file once, at most, and for nothing a second time or after a restart (`guard.rs`, `a_file_is_fetched_once_when_the_person_asks`, `saving_all_a_messages_files_keeps_to_its_budget`, `a_messages_headers_and_original_ask_nothing`; `tests/core/files.rs`) |
| In the Mac core's sandbox the SDK's way to decrypt a file for opening (`Attachment::get_attachment`, to its `attachments` folder) failed with "Operation not permitted (os error 1)" (seen on test VM 2, 2026-12-30; the cause not yet found), and a path in the core's container is no use to an app in its own | The conversation over the wire asks for a file's bytes in memory (`OpenAccount::message_file_data`, under `files::FileLocks`) and the core reads its risk from the name and first bytes (`files::risk`); the app writes its own copy for Quick Look and Open |
| The SDK sees two fetches of one attachment at once only after both have downloaded it (`fetch_and_keep`: "someone else won the race"): a preview still loading and then Open, a double click, a drag whose receiving app asks twice, each fetched it again | `files::FileLocks`: one lock per attachment, held by Open, the preview, Save, Save All and a drag while the file is fetched or read from its kept copy, so the second waits and finds it kept (`guard.rs`, `a_file_asked_for_at_once_is_fetched_once`: three asks at once, one request) |
| The SDK's image loader keeps no remote picture (`ImageLoader::load` asks the proxy every time) and the web views' session is ephemeral, so every reload of a body (Load, Show Quoted Text, the light or dark switch, the conversation opened again) asked Proton's proxy for each picture again | `bodies::KeptPictures`: each picture from the web kept in memory for the run by its address, at most 64 MB an account, the oldest let go first; asked for twice at once, fetched once; one that failed not asked again for five minutes. Never on the disk (`guard.rs`, `a_bodys_remote_pictures_are_fetched_once_a_run`: two pictures, three asks at once, two requests; shown again twice, none) |
| Reading a message as an invitation (`identify_rsvp`, then `RsvpEventId::fetch`) or as an attendee's answer (`apply_reply`) asks Proton each time, so a card read again on every reload of its body asked again, and an answer was looked up (and might be put in) again | `invitations::in_message` reads afresh when the conversation opens and keeps what it read for the run; a body shown again gives what was kept, an answer from the card updates it, Remove from Calendar forgets it; reads of one message wait for each other (`guard.rs`, `a_messages_calendar_card_is_read_once_per_opening`: three requests, then none for two reloads, then one look-up on the next opening) |
| The calendar settings Proton refused were not kept, so Preferences, which read them at each change, asked again each time (nineteen times in one test, seen by the guard's counts) | `calendar_settings` keeps Proton's refusal as long as an answer (a few minutes), forgotten when the person makes a calendar (tested: five reads, one request) |
| A range read reaching a few seconds past a kept one (a window's "now") was not "covered", so the whole range was asked of Proton again, and the store's write rang the window, which read again: a loop of requests (seen on the GNOME VM, 2026-12-27, while the Invitations row was built) | `kept_events` asks only the parts the store does not hold (`store::missing`), and `waiting_invitations` reads whole days, so a second look asks nothing (tested) |
| A list's page ask that could not be made (offline: the SDK's scroller then answers with an update of nothing, not an error; or stopped by the request guard) marked the account complete and stalled, so nothing asked again once the line was back, and each failure toasted; a conversation not on this computer failed with no way to try again | A failed page that is offline or the guard's stop is a hold on that list (`views::live::Held`), not a failure: nothing is asked of it while the SDK's network monitor has the account offline or the guard's cool-down runs (`PlaceView::load_more`, `release`), the feed looks every 2 s, asking nothing (an ask that brought nothing while the account is known offline is a hold too), and asks once for each held list when it is over, once more at once if the SDK gave the page it fetched to the next ask (`MergedView::release`; the SDK also resumes a page by itself, so the page's requests after a spell are counted, three at most in the test); a conversation read while known offline is read from the store with no request, or says `Problem::Offline` (`OpenAccount::thread`; tested, `tests/core/guard.rs`). The Mail window says the hold in one banner (`Taken::held`) |
| A contact change or card read made while the account is offline took about ten seconds to fail with the SDK's own words (the card fetch, and the fresh copy `update_contact` reads first); a deletion made offline is queued by the SDK and sent when the line is back, but `Pending::done` timed out after the window's minute as "Proton did not delete", though the queue still held it; Undo had no end and wrote `before` over what another device set since | While the SDK's network monitor knows the account offline (`known_offline`), `create_contact`, `update_contact`, `set_contact_group` and `create_contact_group` return `Problem::Offline` at once and `read_contact` reads the store (`CardProblem::NotFetched(Offline)` for a card it lacks), asking nothing; `Pending::done_or_waiting` gives `Waited::Waiting` for no answer in time, not a failure (the queue holds the change); `OpenAccount::standing` compares the contact in the store with what a change set, field by field, so Undo asks before writing over a change made elsewhere and says a contact deleted elsewhere is gone (tested: `guard::contacts_offline_ask_nothing_and_ask_once_when_back`, `contacts::a_change_is_taken_back_only_while_the_contact_is_as_it_was_left`) |
| *Open:* the SDK's network monitor said the server could not be reached while Mail and Calendar reads went on working (seen on the GNOME VM, 2026-12-27), so calendar changes waited for the next poll (`known_offline`) and showed "Waiting to be sent" for up to half a minute | Not found yet: which request failed and why the monitor did not come back at once |
| `Unsubscribe` from a message is a GET to the sender's own List-Unsubscribe link from the SDK's HTTP client, then one `PUT mail/v4/messages/mark/unsubscribed`; a list with only a `mailto:` is unsupported | `OpenAccount::can_unsubscribe` asks first and the window offers the button only where it is true, so no click ends in a refusal; the GET goes to the sender and not to Proton, so it is no Proton request (Flatpak: ordinary network, nothing new) |
| `ReportPhishing` fetches the message's body and sends it to Proton (`core/v4/reports/phishing`), and the SDK does not move the message | `OpenAccount::report_phishing` moves it to Spam first (one request) and then reports (one), two requests in all, and the window asks first and says the message goes to Proton and cannot be taken back (tested in `guard.rs`, `PHISHING_REPORTED`) |
| The SDK has no request that lists a calendar's events or tells its span: its calendar crate lists a range, 62 days at most ("Time window is too big", 2000, seen for lab account A, 2026-12-27), and Proton's web calendar learns every event only by counting (`GET calendar/v1/{id}/events/count`), listing the IDs (`events/ids?Limit=1000&AfterID=`) and fetching each (`events/{id}`), which costs a request an event | `calendar::whole` lists the IDs once, reads ranges outwards from the year while four requests bring in four events the store lacked, and fetches the rest by ID; never more than the web calendar's count, a whole calendar asks nothing again, a stop goes on from the store (`tests/core/guard.rs`, `CALENDAR_WHOLE`; recorded in `third_party/upstream.toml`) |
| `Ham` (Not Spam) marks each message with its own `PUT .../mark/ham`, which also allows the sender, and does not move it | `OpenAccount::not_spam` moves the messages to the Inbox (one request) and marks each (one each), and the window's toast says "Proton allows this sender from now on" (`NOT_SPAM`) |
| `SnoozeOptions` takes the plan and week start from the user model, and the snooze action refuses a thread outside the Inbox and Snoozed, a past time (`SnoozeTimeInThePast`) and messages in single-message mode | `cera_core::snoozing` builds the times from the plan and `Plan::week_start` (Monday for the default), refuses a past time and any other place before a request, and the window offers Snooze in conversation mode only (tested: one request to snooze, one to unsnooze, none refused) |
| `OpenAccount::system_place` knows only Inbox, Archive, Spam and Trash, so the Snoozed place was never found and an undo of a snooze failed ("no Snoozed place yet") | `OpenAccount::snoozed_place` finds the label by its remote ID `LabelId::snoozed()` (tested) |
| `IncomingDefault::action_block` and `action_unblock` are one request each, and the blocked list is in the store (kept by events), so it is read, never fetched | `OpenAccount::blocked_senders` reads the store: Preferences, an account's page, Mail Rules, Blocked Senders asks Proton nothing; Block Sender and Unblock are one request each (`BLOCKED`, `BLOCKED_LISTED`); a blocked domain (made at Proton's web app) is listed and left to the web app |
| The SDK's content index has one switch per account (`content_search_indexing_state.enabled`), but its fill's provider (`ContentSearchHistoricIndexingProvider`) is given once to `MailContext::new`, for every account, and with it every account's store queued each body it stored for the index, switch or not | Patch 0020 clears a stored body's `index` intent while the account's switch is off, so an account turned off indexes nothing; turned off, the switch goes first and then the index is deleted (`OpenAccount::set_content_search`; the SDK's `a_stored_body_is_queued_for_the_index_only_with_content_search_on`, and `guard.rs`, `content_search_fills_at_about_one_request_per_ten_messages_once`: off asks nothing and indexes nothing). The switch starts off in a new store; Cera turns it on once per account when the account opens, keeping a record of that in the store (`cera_content_search`), so the person's switch decides after (`OpenAccount::content_search_by_default`; `content_search.rs`, `the_batch_of_bodies_is_read_into_the_index`: on with no switch touched, and off kept off at the next start) |
| The SDK's historic fill fetched each body with its own `GET mail/v4/messages/{id}`, eight at a time, as fast as Proton answered: 10,000 messages were 10,000 body requests in a burst | Patch 0020 makes the SDK's fill do what Proton's web app does. The web app (WebClients at `321ec530`, 2026-12-25) has two engines, chosen by the Unleash flag `ContentSearch` (`applications/mail/src/app/containers/EncryptedSearchProvider.tsx:94-99`): the older Encrypted Search fetches one `GET mail/v4/messages/{id}` per body, twenty at once (`packages/encrypted-search/lib/constants.ts:28`, `applications/mail/src/app/helpers/encryptedSearch/esBuild.ts:419`), and the newer content search, on Proton's foundation search, the engine the SDK's `mail-search` mirrors (`applications/mail/src/app/contentSearch/engine/config.ts:3`), asks a page of sixty messages' metadata newest first from an anchor, then their bodies twenty to a `POST mail/v4/messages/batch`, one request at a time with no pause (`contentSearch/indexation/worker/IndexApi.ts:12-13, 54-84`), every request at the lowest priority, `Priority: u=7` (`contentSearch/indexation/MailApiBridge.ts:143-153`), a 429 waiting `Retry-After` in the shared API layer (`packages/shared/lib/api/helpers/withApiHandlers.ts:121-125`). Cera follows the newer: twenty bodies to a request, `u=7`, one request at a time; Cera's pace (`content_search::ContentPace`) is one for every account, two seconds between requests, waiting while no window is open and stopping, its checkpoint kept, on a metered connection, with Power Saver on or once the request guard has stopped anything. The metadata page is the web app's sixty, three batches of bodies. The SDK kept its page equal to its unit of indexing, twenty (an assertion in `mail-historic-ephemeral-load/src/lib.rs`), because it advanced the fill's checkpoint once per page: with a page of three sub-chunks, a body batch failing after an earlier one was indexed would have the walker's retry, which fetches the page again from the same anchor, fetch the earlier bodies again. Patch 0020 makes each sub-chunk of twenty its own unit (its index blobs, its messages' metadata, the checkpoint and its progress in one transaction) and keeps the messages a run has done, so the walker's retry skips them and a later run resumes after the last sub-chunk written: nothing is fetched twice, and the page can be sixty. A 429 waits as the SDK's HTTP layer reads `Retry-After` (`forks/muon/src/client/middleware/retry.rs:58-88`), and a failed batch is tried again three times, twenty seconds apart, before the fill stops (`mail-historic-ephemeral-load/src/orchestrator.rs:56-60`). Four requests per sixty messages, once, and none again: the web app's count (`guard.rs`, `CONTENT_SEARCH_FILLED`: 7 for 95, held to the web app's 8; 10,000 messages are 167 pages and 500 batches, 667, held to the web app's 668, `scale.rs`, `the_content_index_at_ten_thousand_messages`). The two seconds between requests stay: the web app does not pause, but it fills one tab's account while that tab is open, and Cera fills every account in the background under its rule for every background fill (docs/design/caching.md, "Pacing every background fill"); some 22 minutes for 10,000 messages |
| The batch answer carries each body as binary OpenPGP, base64, without the message's address, where the SDK decrypts an armoured body with its address | Patch 0020 armours each body and decrypts it with the metadata page's address; a message missing from the answer, or a body that cannot be read, is a skipped body, tried again at the next start (tested: `content_search.rs`, `the_batch_of_bodies_is_read_into_the_index`, bodies encrypted as Proton's are; the SDK's `a_batch_body_is_armored_as_the_sdk_reads_a_body`) |
| GNOME Shell asks a search provider at each keystroke, and reading every account's contacts, events and messages each time would read the stores over and over | `search_provider` reads the stores once per search and keeps the rows 30 seconds; nothing in the desktop's search asks Proton (`guard.rs`, `DESKTOP_SEARCHED`: 0) |
| The SDK keeps no filters and has no request for them | `cera_core::filters` asks as the web app's settings page does (`mail/v4/filters`, its create, update, check, enable, disable, order, delete and apply-filters), and keeps the list a few minutes as the calendar settings are kept, so Preferences opened again asks nothing; each change keeps Proton's answer in the list. A new order is kept from the order sent (one request; the web app asks for the list again after it, two), a filter edited keeps whether it is on, Sieve is checked first (`PUT mail/v4/filters/check`) so a script Proton refuses is not saved and the page says on which line, and what the web app refuses unsent is refused unsent: a name missing or taken, a builder filter with no condition, value or action, an auto-reply on a free plan, a second filter on with a free plan's one on (from the kept list; `FREE_USER_ACTIVE_FILTERS_LIMIT`). The builder's Sieve is the web app's own, ported with its tests' fixtures (`filters::sieve`; tested: `tests/core/filters.rs`, budgets in `guard.rs`; Flatpak: nothing new) |
| The SDK's `MailSettings` drops `AutoResponder` as it reads Proton's answer, and has no request to set it, so the store never knows whether the account's auto-reply is on | `OpenAccount::auto_reply` asks for the mail settings itself (`GET mail/v4/settings`, the web app's read at each load) once in the run for the account's notice, a few seconds after start, and again when Preferences looks after the few minutes it is kept; `set_auto_reply` sends the web app's `PUT mail/v4/settings/autoresponder`, refusing unsent on a free plan what the web app refuses (turning it off goes on any plan), and keeps Proton's answer, the SDK's mail settings saved from it too. An auto-reply changed on another device shows at the next start or Preferences' next look (a patch keeping `AutoResponder` in the SDK's store would follow it by events; ROADMAP.md). Each read tells the notice when it answers (`states`: a fixed one only within its window; tested: `tests/core/filters.rs`, budgets in `guard.rs`) |
| The SDK keeps `EnableFolderColor` and `InheritParentFolderColor` but has no request to change them, and its places watch does not ring when they change | `set_folder_colour` sends the web app's request (`mail/v4/settings/enablefoldercolor`, `inheritparentfoldercolor`), none for the value the account has, and saves Proton's answer in the store; `Places` carries both (`folder_colours`, read with the places, no request) and `watch_places` also watches the mail settings, so the sidebar follows a change at once, here or by Proton's events (tested: `folder_colours_change_at_proton_once`, a budget in `guard.rs`). The SDK's `CustomFolder` carries the colour a folder is shown in, not its own (none while folder colours are off, the top folder's with Inherit), so an editor started from it would save that over the folder's own: the Folders and Labels page reads `own_places`, each folder's own colour from the store (no request) |
| The SDK's label update takes every field (name, colour, parent, notifications) and refuses a colour off Proton's palette; nothing stops a folder put inside itself or one inside it, or nested deeper than Proton's three levels, before the request | `move_folder` and `change_place` (the editor's Save) read the store's current values, so what is not changed goes as it is, and send one update, none when nothing changed; a parent the web app's picker would not offer (`parent_choices`, `MAX_FOLDER_NESTING_LEVEL`) is refused unsent (tested: `a_folder_goes_inside_another_as_the_web_app_offers`, a budget in `guard.rs`) |
| The SDK has no request for the order of folders and labels (the web app's `PUT core/v4/labels/order`), and a place's `display_order` changes only when Proton's event for it arrives | `OpenAccount::order_places` sends the web app's request itself (its label IDs, the kind, and for folders the parent, 0 at the top) and writes the order into the store at once, so the sidebar shows it before the event; nesting is the SDK's `edit_folder` with the new parent (`guard.rs`, `PLACES_ORDERED` and `FOLDER_NESTED`: 1 each) |
| Data asked of Proton before an action was sent and saved after the action left the queue puts back what the action changed: the SDK rebases a saved page onto the actions still queued (`Queue::rebase_in`), so a message marked read while a page of its list was on its way was saved unread again, and a list of unread mail kept showing it until the next event said otherwise (on the fake Proton, which sends no event, never: `scale::a_row_that_changed_is_read_alone_and_put_in_its_place` failed about one run in five, the inbox's next page fetched before the read and saved within milliseconds after its action committed) | Patch 0022: the queue keeps the actions it saw Proton take for five minutes (512 at most), and the list's pages (messages and conversations), the backward sync's pages, a conversation's fetch and a message's fetch take a mark before their request and rebase onto the actions taken since it as well as the queued ones (`Queue::rebase_in_since`); no request is added. Tested: the action queue's `an_action_taken_while_data_was_on_its_way_is_rebased_onto_it` (a page saved after its action left the queue keeps the action's change; a mark taken after the action replays nothing), and the scale test, 0 failures in 300 runs where it was 9 in 40 |
| A conversation's read or unread names the place it is shown in, and the SDK queues one in no place (local label 0: a search's row, a message opened from a notification, Go To or Show Invitation in Mail), changes the store, then refuses it at sending ("Label with local id 0 does not have remote id") and puts it back unread, so the message opened and stayed unread with no word (seen on GNOME, 2026-12-29) | Every caller names a real place: `OpenAccount::locate` and `place_of` (`cera_core::locating`) read from the store the folder a message is in (a conversation's, All Mail), and the Mail window opens a message from outside a list in it; `act_on_threads` reads a thread in no place in All Mail, for any caller missed (tested: `tests/core/locating.rs`, the guard failing without it) |
| The transformer's plain-text pass (`insert_links`) writes each word of a line holding an `http` address back into HTML unread and parses it again, so `<img src=…>` written in a plain-text mail beside an address became a picture; it links `http:` and keeps a sentence's full stop in the link; and its page (`keep_spaces_and_escape_gt_and_lt`) leaves `&` unescaped, so `&copy` showed as © | `bodies::open` makes a plain-text body's page itself (`linkify::plain_text_page`: the SDK's page with every letter kept as text, its addresses linked by Proton's web app's rules) and gives it to the transformer as HTML, so the SDK's pass never runs (tested: `linkify.rs`, the SDK's pass shown reading text as HTML; `tests/core/bodies.rs`, a plain-text body) |
| The SDK names each attachment it decrypts for opening by `sanitize_filename`, which replaced only the platform's separator: a name past 255 bytes (86 Chinese characters) could not be written, so Open failed, and a name of `..` named the folder above | Patch 0024 makes it Cera's rule, which `files::safe_name` keeps for Save and a drag too: no separator, NUL or control character, no leading dot, at most 250 bytes cut on a character's boundary with a short extension kept (tested on both sides) |
| `DecryptedMessageBody::transformed` takes `utm_stripped` out of its output for its tracker service before it returns it, so the output never says which links it cleaned | `cera_core::privacy` reads what the tracker service wrote to the store instead (`TrackerService::get_info`, and `watch` for what it writes after the body opens): the links cleaned, and, with Block Email Trackers on, the trackers among the pictures, which the service asks Proton's proxy about at most once in three days a message, as it did already. The shield asks nothing (`tests/core/bodies.rs`, `the_links_cleaned_are_read_for_the_shield`) |
| The SDK cleans every draft's body on each save and each opening (`maybe_sanitize`) with the paste's whole clean-up, `strip_utm` with it, so the UTM tracking parameters of the person's own links were taken out before the draft reached Proton or the recipient (found with `cera-dev save-draft`, 2026-12-29); Proton's web app cleans links only when a message is read, never in its composer | Patch 0025 leaves the links of a draft as written and does the rest of the clean-up (Proton's schemes, `noreferrer`, the allowed tags, the dark mode's inline colours); a paste is still cleaned by the SDK's `sanitize_pasted_content`, and reading still cleans and counts the links for the shield (tested: `tests/core/drafts.rs`, `a_draft_keeps_its_links_as_written`) |
| The SDK's feature flag task asks for the flags of no account as soon as the context starts, before a kept account has opened, then the account's own when it opens: Unleash's flags (`/feature/v2/frontend`) twice at every start; and each account opened made it ask every open account's flags again (`OnUserContextMapChanged`), so a second account asked the first one's twice (found 2026-12-30: the fake's `/feature/v2/frontend`, the lab accounts' `/core/v4/features`) | Patch 0026: the task waits five seconds for an account before it asks the flags of no account, and asks each open account once a round (every ten minutes, or back in the foreground after a minute), an account added asking its own alone. A start with a kept account asks Unleash's flags and the legacy ones once each, as Proton's web app does once a load (`guard.rs`, `FLAGS_AT_A_START`: 2, and `CORE_PROCESS_STARTED` 6 where it was 7). The fake holds one account to a core, so the second account's part is read, not run |
| The SDK's answering sends no note with an answer, though Proton keeps one per attendee and its web calendar sends it (Reply with a Note), and the event's session key it needs is private to the SDK's decryptor | Patch 0028: `RsvpEvent::answer_with_note` seals the note with the event's session key (`CalendarEventDecryptor::session_key`, made public), signs it as the web calendar does and sends it as the attendee's `Comment` in the answer's own request; the reply mailed carries it too. A note that cannot be sealed is `RsvpError::NoteNotSealed`, never an answer sent without it (tested: `an_update_says_what_changed_and_an_answer_carries_a_note`) |
| The SDK's answering leaves the reminders out of the personal part it sends when it plans to keep them (`CalendarNotificationsUpdate::Skip`), and Proton takes a personal part without them as asking for the calendar's: a first Accept or Maybe, or Yes after Maybe, put the calendar's reminders in place of the ones the person set on their copy (found on the VM, 2026-12-31) | Patch 0029: a skipped update sends back the reminders the event has, as the web calendar's answer does; and Cera hands the SDK the store's copy's own reminders where the event it fetched by UID has none (`answer::keep_own_reminders`). Same one request (tested: `an_invitations_reminders_are_the_persons_own`, and the SDK's `rsvp::answer::basic`) |
| On the Mac every file the SDK writes in the core's sandbox is quarantined by the system as it is written, and the SDK then sets `com.apple.quarantine` itself (`set_quarantine_xattr`), which the sandbox refuses (EPERM): every attachment it wrote failed, an invitation's, a reply's, an update's and a cancellation's `invite.ics` among them, so none of those mails went, an answer reached Proton's event without its reply to the organiser, and a change that tells people was lost with its mail; the error came after the Undo wait, so the foot line said it only once, after the card had moved on (found on test VM 2, 10E3, 2026-12-31) | Patch 0030: a file already quarantined keeps the system's mark. Nothing changes on Linux, where the setter does nothing. Seen working on test VM 2 (2026-12-31: an answer's reply, a held change and its update, an invitation and a cancellation, each at the other lab account) |
| The SDK's `CalendarEvent` has a string for each attendee's `ID` and `Token` (and each card's `Data` and `Author`), so a copy of an event kept with a null in one of them cannot be read ("a kept calendar event could not be read: invalid type null, expected a string"): the copy Cera keeps of a new event until Proton answers (`edit::ahead::provisional`) wrote a null for each new attendee's `ID`, so a new event with people was left out of every window for the second or two before Proton's answer replaced it | The copy gives each attendee an ID of Cera's own (`cera-pending-` and their token) until Proton's comes, and keeps one Proton gave through a change; a copy that read as a null before is mended by the next change (`provisional`; tested: the copy of a new event with people reads as the SDK's `CalendarEvent`, in `edit/ahead.rs`). Whatever Cera writes into the store ahead of Proton must read as the SDK's type does |
| Proton Meet's core: its `App::logout` ends the core's session with `muon`'s `Session::logout`, which sends `DELETE auth/v4` with no `Child=1`; on a session forked from the account's, Proton then ends the account's own session too (as the first Meet spike's fork ending did to lab A, 2026-12-31) | The glue ends a fork itself, `cera_meet::Meet::end_fork`: `DELETE core/v4/auth?Child=1` from the fork's own session, which ends it alone; nothing in Cera calls `App::logout`. The fork is made from the account's SDK session (`POST auth/v4/sessions/forks`, for `linux-mail-cera`, no payload) and taken by the core (`Meet::take_fork`, one `GET auth/v4/sessions/forks/{selector}`, refused unless it is the same account). Seen on lab A in seven live runs (2026-12-31): each fork ended, the account's own session kept |
| Proton Meet's core: its store (each user's record and encrypted keys) is plain SQLite, made with the core's own bundled SQLite, which cannot link beside Cera's SQLCipher | Patch `meet/0002` (third_party/README.md): Cera's SQLCipher, each store under a raw key (`App::new_with_store_key`). `cera_meet::Meet::open` takes the key and is made only after Cera's core is open, which starts SQLite once (`stores::ready`) |
| Proton Meet's core: it sends the client identity `App::new` is given, and Proton's own tool joins as a Meet app (`meet-cli`: `macos-meet@0.0.1`) | The glue gives Cera's own (`cera_meet::Identity::cera`: `linux-mail-cera@<version>`, "Signing in", the client identity, and the user agent `Cera/<version> (linux)`). Meet's API and its MLS service accepted it in the live try (2026-12-31): the Personal room read, its link proved, the MLS group joined, LiveKit's token given |
| Proton Meet's core: with it in the build, rustls has two crypto providers (Cera's aws-lc-rs through reqwest 0.13, the core's ring through reqwest 0.12), and the first TLS client made without naming one panics ("Could not automatically determine the process-level CryptoProvider"), after the fork was made and before it was taken (the live try's first run, 2026-12-31; that fork lapsed unused) | `cera_meet::Meet::open` installs aws-lc-rs as the process's provider before the core makes a client; one already installed is kept. Whatever links the core must open Meet through it |
| LiveKit's media server, with Vox Nubis's engine on webrtc-rs: LiveKit's offers are ICE-lite (`a=ice-lite`) and leave the DTLS role open (`a=setup:actpass`), and the server completes DTLS only as the server; webrtc-rs answers an open role as the DTLS client (`active`) except when the offer is ICE-lite, which it answers as the server (`passive`, `rtc` 0.21's `create_answer`), so the subscriber link never connected and LiveKit sent `Leave` (reason 14, ConnectionTimeout) a third of a second after the publisher connected (MN1's live try, 2026-12-31) | The engine's answering DTLS role is a setting (`cera_call::engine::DtlsRole`, webrtc-rs's `with_answering_dtls_role`), and a LiveKit room sets it to the client (`RoomOptions::answering_dtls_role`), which an ICE-lite offer does not override; the offer is never edited (MN1's try put `a=setup:passive` in it). Tested: `an_ice_lite_offer_is_answered_by_the_dtls_role_set` (`passive` by webrtc-rs's own choice, `active` set), and the room against a fake LiveKit whose offers are ICE-lite (`shared/cera-call/tests/room.rs`); live, both links connected at once against Meet's LiveKit (MN3's check, 2026-12-31) |
| Proton Meet's requests counted and stopped past a limit (`cera_meet::Requests`): the end of a fork asked through the same count would be refused once the count stopped, leaving the fork open on Proton, which is the case where it most needs ending (MN2, 2026-12-31) | `Requests::always`: a fork's end is counted and never refused (`Meet::end_fork`), and a meeting stopped past its limits still leaves and ends its fork. Tested: `a_forks_end_is_counted_and_never_refused`, `past_its_limits_a_meeting_stops_and_still_ends_its_fork` |
| Proton Meet's core asks the meeting's list (`GET meet/v1/meetings/links/{link}/participants`) whenever it is asked, and LiveKit tells of one newcomer more than once (as it connects and again with its tracks): a fetch on each telling asked twice for one arrival (MN2's first live run, 2026-12-31) | `cera_meet::meeting::run` asks only when someone unnamed comes, one request on its way at most, and one more after it only where the list just read did not name someone who came meanwhile; the person's own name is the one they joined with, never asked. Tested: `a_newcomer_heard_twice_is_named_by_one_request`, `a_minute_in_a_meeting_asks_only_for_the_names_of_who_comes_in`; live, one request for the web's guest (MN2's second run) |
| Proton Meet's core sends the name a person joins with in the clear (`DisplayName`) beside its sealed form (`EncryptedDisplayName`) when it asks for the call's token (`POST meet/v1/meetings/links/{link}/access-tokens`, `infra/http_client.rs`, `fetch_access_token`), in the public mirror's 1.3.11; Proton's web client sends only the sealed name (`packages/meet/api/meetSrpRequests.ts`, `requestAccessToken`), so a name sealed in the meeting's key is one only the meeting's members can read, and the clear copy tells Proton's servers who joined (MN6) | Patch `meet/0007` (third_party/README.md) takes `display_name` out of `AccessTokenRequest`: the request carries `EncryptedDisplayName` (and the web client's optional fields, as the core already sends them) alone, as the web client's does. Tested: `the_calls_token_is_asked_for_with_the_sealed_name_alone` (`shared/cera-meet/src/live.rs`: the request's JSON is `{"EncryptedDisplayName":"sealed"}`); joining checked live on lab B's Personal room (MN6's run, `docs/design/meet-native-spike.md`). Worth reporting to Proton: the mobile apps' core leaks the joining name to their servers in the clear where the web client does not |
| LiveKit's Rust signalling crate, `livekit-signaling`, asks LiveKit Cloud for its regions and the server for `rtc/validate` by itself, requests the person's use never makes | `cera_call::Room` speaks LiveKit's protobuf (`livekit-protocol`) over one WebSocket of its own to the URL and token Meet's API gives: one request a room (`RoomStats::websockets`, tested against the fake LiveKit). A dropped socket ends the room (`RoomEvent::Left`); nothing reconnects by itself, so no loop can ask again |
| LiveKit's frame encryption on webrtc-rs: MN1's try joined a remote video frame's packets by timestamp as they came, so a frame with a packet lost or late was opened broken and counted as one that failed to open (14 in two minutes with Proton's web client, none of them under a key the try lacked) | Frames are rebuilt by webrtc-rs's sample builder in sequence order before they are opened (`cera_call::assemble`): one missing a packet is never opened, and the next is told it follows a loss, so the sender is asked for a keyframe. What does not open is counted by why (`RoomStats`: `frames_lost`, `no_key` for a sender ahead in a key change, `failed`, `malformed`); each epoch's key stays for opening after the next comes (`frames::KeyRing`). Tested: `a_frame_missing_a_packet_is_lost_not_failed`, `a_frame_before_its_key_is_told_apart`, and a key change in the room against the fake LiveKit with no frame failing; live, 6186 of the web client's frames opened across its key change, none lost or failed (MN3's check, 2026-12-31) |
| Busy slots are asked with the invitee's address in the path (`calendar/v1/{email}/busy-schedule`, as the web calendar asks them), and an address is what the person typed: muon splits a path at each `/`, and `api::get` refuses a path with `?`, `#` or `&` in it, so such an address would ask another path or fail | `calendar::busy::askable`: only an address with an `@` and none of whitespace, `/ ? # & % \` is asked about; any other is shown as Availability unknown with nothing asked. The guard folds the address to `{id}`, so no address is in a kind or a log (tested: `busy_times_ask_each_person_and_week_once_where_the_plan_has_them`, an address that cannot be asked about asks 0) |
| A message's lock is built by the SDK from its body and the sender's keys (`DecryptedMessageBody::privacy_lock`), and the lookup of those keys (`address_keys_for_email`) asks Proton (`keys/all`) for a sender it has not cached; the SDK has no "trust this key" step (the web client's `ExtraPinKey` pins the key a lookup finds, with external senders' keys from WKD or KOO included, in the sender's contact) | `cera_core::lock`: `OpenAccount::message_lock` reads the lock once a body shows (never for a folded message) with the lookup on `AllowCachedFallback`, so a sender asks at most once per cache lifetime. `trust_sender_key` asks `InternalOnly=0` once, as the web client's Trust key does, and pins the key in the sender's contact (`change_encryption`), or for a sender with none makes the contact in one POST with the key in its first card (`contacts::keys::pinned_lines`: 3 requests where create-then-change took 6); `untrust_sender_key` deletes the contact Trust This Key made, or removes the key (1). The SDK's key types are not `Send`, so each is held in a block before the next await. Tested: `tests/core/lock.rs` against the fake Proton (an outside key published under WKD, pinned, taken back), budgets `LOCK_READ`, `KEY_TRUSTED`, `KEY_TRUSTED_TAKEN_BACK` |
| The SDK's mail settings keep the person's referral link (`PMSignatureReferralLink`) but not the footer's own text (`PMSignatureContent`, which Proton's web client uses when given), so a draft's footer cannot carry a text the person set at Proton | `drafts::footer` reads the referral link from the SDK's store (`MailSettings`, and the user settings' `Referral.Link`) and asks Proton nothing; `composer::proton_footer` takes the text when one is given, so it is used the day the SDK keeps it (tested: `the_footer_links_as_the_persons_proton_setting_says`). *Open*: the text itself waits for the SDK |
| `mail_ical`'s `VEvent` reads an absent `TRANSP` as opaque, so an all-day event that never said busy (free, by the standard) is taken for busy | Free Times reads `TRANSP` from the event's own texts (`free_times::own_free`): timed events busy unless they say free, all-day events free unless they say busy (tested: `an_events_own_busy_or_free_is_honoured`, `an_events_transp_is_read_from_its_text`) |

### The request guard

PRINCIPLES.md, 13: Cera's traffic looks like the person using Proton's own web app. Each flow asks only what it must
(the rule above), and the request guard in `cera-core` (`guard`) is the net under it: should a bug make a loop of
requests all the same, the core stops it before it runs on a person's account.

**No limit on the person's own use** (decided 2026-12-25: a human is slow, and Proton limits accounts itself).
`muon` already honours Proton's "slow down": a `429` waits for its `Retry-After` and tries again, as do server
errors and dropped connections, each within the request's retry policy. Cera adds only the agents' budget (below),
and fixes waste where it is seen (AGENTS.md: guard every trap). When the retries run out, the window says Proton
asked to slow down ("Using the SDK", the SDK's errors).

**Where it sits:** every request an account's session sends passes `Session::send_impl` in the SDK's
`mail-api-session`, the SDK's own and Cera's (`send_with(context.session())`) alike. Patch 0015 lets Cera ask a guard
there: `Core::open` gives one to the SDK's context (`set_request_guard`), and each session made for an account carries
it with the account's user ID, so every account is counted alone. A request it refuses is never sent. A session with
no account yet (signing in) asks none, and the sign-in and sign-out flows send on `muon`'s client directly; the guard
also counts nothing under `/auth/`, so a session's refresh, signing in and signing out are never stopped. Not a
`muon` layer: its auth layer turns an inner layer's error into a network failure, which the SDK would wait to send
again ("Using the SDK"). The guard also hears each request it let through end, answered or failed (patch 0031), and
keeps how many are on their way, for counting requests ("Counting requests").

**What it counts,** per account, over the last minute and the last ten minutes (`guard::WINDOWS`):
- *the same request*: its method, path, query and body, a time in the query (Unix seconds) read to the ten minutes,
  so a range ending "now" asked again moments later counts as the same (the loop of 2026-12-27 moved its end each
  time);
- *one kind of request*: its method and path with each ID folded (`GET /calendar/v1/{id}/events`);
- *the account's total*.

**The limits** (`guard::LIMITS`), each far above what normal use makes:

| Count | Minute | Ten minutes | Why there |
|---|---|---|---|
| The same request | 30 | 100 | The event loop asks the same poll twice a minute (20 in ten) while nothing changes, and the stores keep what was asked, so nothing else of normal use repeats a request; the highest in the whole test suite is 7 (an event read back after each edit of a series), 19 before the calendar settings' refusal was kept |
| One kind | 1200 | 5000 | Listing prefetches each listed message's body (thirty listed, thirty bodies), and the SDK moves and labels conversations one per request, so a thousand selected and moved are a thousand of one kind; at Proton's pace (100 to 200 ms a request, one at a time from the queue) that is 300 to 600 a minute |
| The total | 1800 | 8000 | Such a move with the prefetch and the event loop beside it; an account's opening is 28 requests, a first look at two calendars 36 and a year's first look at one calendar 26 |

The same-request limit is the one that catches a loop: the loop of 2026-12-27 asked about 130 a minute of one kind,
under any kind limit normal use allows, but each of its requests again and again. The kind and total limits catch only
a flood. Normal use was measured on the fake Proton (`tests/core/guard.rs` and every other test, `CERA_GUARD_PEAKS`: at most
7 of the same request, 32 of one kind and 57 in all in a minute) and with the lab accounts on the GNOME VM
(2026-12-27: both accounts started, a message opened, a search, the Calendar window and Preferences' pages): at most
24 requests a minute for an account, in the minute it starts, no kind more than 4 a minute (the event loop's polls),
nothing logged near a limit and no stop; a `cera-dev` command sends 1 to 15.

**When a count passes its limit,** the guard stops the request's kind for that account (for the total, its busiest
kind): it fails at once with `Problem::Stopped` ("Cera stopped asking Proton for GET /calendar/v1/{id}/events: it was
asked 31 times in 12 seconds"), unsent, for five minutes, twice as long for a kind stopped again within the hour, an
hour at most. Its counts start afresh after. The guard never retries or queues what it refuses (that would only
delay the flood), and it is not worth retrying (`Problem::worth_retrying`). The account's other kinds go on. The stop
is logged once as a warning, with the kind and the counts, and told once (`Guard::stops`): GNOME shows it as a toast
in the window in front (Mail's, the Calendar's or the Contacts'), naming the account and saying it is a bug in Cera. A count passing half its limit is logged
once, so a limit normal use comes near shows before it stops anything.

**What can be watched:** while an account asks Proton anything, the log says once a minute at most how many requests
it sent by kind ("requests sent to Proton in the last minute or more"; no timer, nothing while it asks nothing), and
`cera-dev --requests <command>` prints what a command sent, per account and by kind. Kinds hold no address, words or
ID.

**In the tests:** the fake Proton fails any test whose requests trip the guard (`common::FakeProton`'s `Drop`), so a
loop shows in the gate before it reaches Proton, and `tests/core/guard.rs` reproduces the loop's shape and shows it
stopped after the same request's limit, said once, refused after with nothing asked, the account's other requests
going on. What each read asks is counted exactly as properties ("Counting requests"). `tests/core/guard.rs` holds the
rest, each with a named count: what a write asks, each matched to Proton's web app when it was written (a new write is
counted in `requests.rs` instead, with what each request is, not researched against the web app: maintainer,
2027-01-01; these move there when their code next changes). Those counts: (a Proton Meet link made: the modulus
and the meeting, and the calendar's bootstrap the first time, 3, then 2 a link; a booking page made, 2 the first time
with the calendar's bootstrap, then 1, edited, 2, and deleted, 1; a meeting renamed with its event where its key is
not kept, 1; a filter made, changed, turned on or off, ordered or deleted, 1 each, where the web app's order is 2; a
Sieve filter saved, 2: Proton's check, then the filter; the auto-reply set, 1 each time; a folder moved, its editor
saved or a folder colour setting changed, 1; each step of the contacts bond, "Contacts across accounts: the bond"; a
key trusted, 3, and taken back, 1); the surfaces that read the store only and ask nothing (the tray, the menu bar
item, notices, Spotlight's index, the desktop's and KRunner's search, a DAV client polling, an agent's reads, Go To,
the person pane and the list's header); the Mac's apps asking what GNOME's windows ask for the same act; reads with
their own shape (a long list's pages, a long conversation's bodies, a search typed, one question a pause, two
address books or two accounts opened at once, a restart keeping what was fetched); pacing over time (each calendar's
change log at most every five minutes with no window, twice a minute with one; a DAV client's looping writes; the
content-search fill at about one request per ten messages; a paragraph typed saving the draft a few times); and an
account offline asking nothing and asking once when back. Those counts settle as the properties do, exactly
("Counting requests").

Flatpak impact: none (in-process counts, no permission).

### Counting requests

A test that counts what Cera asks Proton needs to know when the asking is over, and much of it is asked after the
call that caused it has returned: the event loops' polls, the prefetch of what a list or an event names, a list's next
page, an account's feature flags. A count taken after a quiet moment is wrong on a loaded machine, where that work can
come later than any wait, so the core says when its work is done instead (`cera_core::settle`):
- no request is on its way (the guard hears each one end, patch 0031);
- none of the SDK's background work is running (patch 0032's `BackgroundWork`: each piece counted from the moment it is
  due until it has asked or handed on what will ask: an event loop's poll, the prefetch jobs on their way to the
  prefetch task, a mail list's command on its way to the list's worker, until handled or the list closed, and the page
  task it starts, a search's page, an opened account's feature flags until a round that saw it has asked them; a
  draft's recipient lookups until their answers are handed back, patch 0039; and what a sign-out leaves running,
  patch 0040: the network monitor's check a request that finds the network gone makes due (a session Proton refused is not one, patch 0098), until its first ping has asked, the logout the
  session observer starts, and the feature flags' round an account closing wakes, until it has read the accounts);
- no account's action queue holds an action.

All three read at one moment with nothing starting meanwhile mean every request already caused has been made, at any
load; `settled` waits on the core's own signals for that, never for a period of quiet. It reads a core through its
`Settling` (`Core::settling`): the guard, the SDK's context and the accounts opened on the core, each held weakly, so
a core closed has nothing left to wait for and an account offline does not hold it with the actions it keeps for when
it is back. A store change is no cause (a store change never causes a fetch, "Using the SDK"), so work the store's
watchers start is not counted. The event loops' timer is the one thing that causes requests by itself: the fake
Proton holds it in every core a test opens on it (`Core::hold_clock`, patch 0032), so each loop polls when its account
opens and then only at `Core::tick`. Cera's own work that asks is counted in the same `BackgroundWork` (its `busy`
count, `cera_core::settle::{Due, Dues}`): the core process's calendar reads for the Mac's apps, from a range asked or
the kept list ringing until the read has asked, and each relist from the ring that causes it; a message's tracker
pass (`cera_core::privacy`) until it has asked; a save or discard the Mac's composer starts (`remote::composer`),
until the SDK's queue holds it. A ring nobody listens for holds nothing. Cera's fills are awaited by
the test that starts them. The
measurement hides nothing: a loop of the SDK's background work shows as a count, or as a core that never settles,
which `settled` says with what was still going on. One thing it cannot see: a request cancelled on its way (a list
closed while its next page is asked) has ended for the core but may still reach Proton, so a test settles before it
closes what it opened.

On it, `tests/core/requests.rs` holds properties, each count exact (`FakeProton::settled_exactly`):
- **Each flow, first and again:** each window and flow made twice asks exactly what it names the first time (what the
  store lacks, each once) and nothing the second time, or exactly its named exception, each the person's own use as
  Proton's apps make it: a list reopened asks the pages on either side of its top and its count (3, the SDK's mail
  scroller), a list of conversations the pages on either side of its top (2), and a search reopened asks its page and
  the page after a full one (2, as the web app). Mail (the account, the inbox, a message in each background, its files, headers and
  original), a body's pictures, conversations, a search, the Calendar window (its first look, a year, Preferences'
  settings, the booking pages, a popover, the plan's entitlements and the invitees' Busy Times, week by week) and the Contacts window (its look, the address book, the cards filled and
  each opened) are counted so.
- **Idle is quiet:** a running core with nothing happening asks only the event loops' polls, three a tick.
- **Whole scenarios, exact:** the first start (26), a start after a day away (90 for fifteen pages of mail and five of
  settings, where asking each page's counters and settings again made 122, and then the content index's fill, 1: All
  Mail's page, no body, each stored by the prefetch), the calendar's fill at two calendars (78,
  and nothing again or on a later start but the list, the settings and each change log), a move of 240 messages (2),
  and an account Proton signs out (4, each named: the poll Proton answers 401, the refused refresh, and the feature
  flags of no account with their own session and their ask).
- **The guard is never tripped:** the fake Proton fails any test that trips it.

A flow a window gains joins its window's test there: made in a `flow` with its two counts, each explained where it is
not nothing, signed in with `sign_in_counted`; a flow with no window's test yet gets one, and a whole start or fill a
scenario of its own. A write joins the same file with its count and what each request is (a draft discarded, moved
to Trash and back, a read receipt's save); the writes still in `tests/core/guard.rs` move there when their code next
changes (maintainer, 2027-01-01).

The fake answers a calendar write as Proton does, so a count of a write is never the re-read a poorer answer would
cause: the event as Proton now keeps it, under the ID it names it (`ev1`, `ev2`, in the order Proton makes them in that
calendar), or a code alone for a delete. The store then keeps the event at once, as it does against Proton; an answer
that named the event alone would make the calendar's ranges be fetched again at the next read. The calendar fixtures
(`calendar::calendar_with`) mount this answer (`remote::answers_sync_as_proton_at`); a test that needs an event under
a name of its own mounts `calendar::next_made_in` over it. A test that made an event there reads the store as Proton
left it: after a change, the event is what Proton kept, so a test that changes the same series twice starts each
change on its own account.

The other counts on the fake Proton (`FakeProton::settled_count`, `tests/core/guard.rs` and the rest) settle the same
way, exactly, with no quiet moment, the drafts' too. With `CERA_SETTLE_LATE` set, `settled_count` waits a quiet moment
as well and prints any request that came after the core said its work was done (`cera-settle-late`, with the test's
name), the same count returned; on 2027-01-01 none did in the whole core suite. A test never measures by time
(maintainer, 2026-12-31).

Flatpak impact: none (test support and in-process counts).

### Refresh

The person's Refresh (DESIGN.md, "Refresh"; `cera_core::refresh`, `linux/cera/src/refresh.rs`) asks, for each open
account, once, what its loops would ask next: the event loop's next poll (two rows of "Using the SDK" say how) and the
change log of each calendar the person shows (the same choice the background poll makes, `Shown::shows`), leaving out
one the account's record (`OpenAccount::polled`, which every `PollPlan` learns from) says was asked in the last five
seconds (`JUST_ASKED`); a log that names changes brings its events in as the calendar's timer does. The timer learns
the asks from the same record, so each calendar's next ask is an interval after the Refresh. A
lock per account (`OpenAccount::refreshing`) makes a second press while one runs ask nothing; known offline it asks
nothing and fails. Its budget is `REFRESHED` in `tests/core/guard.rs`. Flatpak: none (no file, port or permission).

### What Cera adds in Rust

Anything that is not specific to one platform lives in the core, once (PRINCIPLES.md, 6).

| Crate | Runs on | Kind | Holds |
|---|---|---|---|
| `cera-core` | every platform | lib | The app's model over the SDK: accounts and the browser sign-in, the client identity, the merged views across accounts, mail's lists and threads as rows, the composer's document model, what deserves a notification, settings, the product's names and notice. The only crate that calls the SDK, so the rest of Cera never depends on its shape |
| `cera-calendar` | every platform | lib | Calendar, which the public SDK lacks: listing calendars, events by range, creating and editing, recurrence and time zones, reminders, invitations sent and answered, its own store and event loop, the week's and month's layout ("Calendar") |
| `cera-contacts` | every platform | lib | Creating and editing contact cards, which the SDK lacks: vCard's signed and encrypted parts ("Contacts") |
| `cera-bridge` | the Mac | lib | Not built (M3). The bridge the Mac's core process calls through UniFFI: the core opened with the Mac's parts (the Keychain, the folders, notifications) as foreign traits ("The Mac") |
| `cera-wire` | every platform | lib | What crosses between the Mac's core process and its three apps, defined once ("The wire"): frames, hello, the views' rows and changes, the one command message, routes; serde's types, which `cera-client` gives Swift as UniFFI's remote types, with no dependency on the SDK; and the two facts both processes read, the socket's long path (`socket`) and where Cera may run from (`tree`). Served by `cera_core::remote` and tested in the gate on Linux |
| `cera-client` | the Mac | lib | The three apps' end of the wire ("The wire"): hello, views kept from their snapshot and changes, commands, routes; and, through UniFFI, the apps' model of their connection (`app::AppClient`, "The apps' model") and the words said while no core can say them (`words`). It links no SDK and holds no state of its own |
| `cera-linux` | Linux | lib | What Linux needs without a toolkit: the keyring, XDG folders, the tray on D-Bus, the search provider, the Background, FileTransfer and Global Shortcuts portals |
| `cera` | Linux (GNOME) | bin | The GTK 4 and libadwaita app over `cera-core` |
| `cera-dev` | the developer's machine | bin | A command line over `cera-core` that signs in, lists, reads, sends and makes events: for checking the core end to end with no window, and for agents to drive it. It keeps its own folder and sessions (`$CERA_DEV_HOME`, or `~/.local/share/cera-dev` and `~/.cache/cera-dev`), never the app's, so the two never rotate one refresh token |

**Not chosen: handing the SDK's own UniFFI bindings to Swift.** They are shaped for Proton's iOS app, run one
platform's logic in Swift, and would leave Calendar, the merged views and the notification rules to be written twice.
Cera's bridge exposes `cera-core`, so the Mac draws what Linux draws.

**What keeps the boundary honest:**
- No GTK, D-Bus, AppKit or other OS code in `shared/`. What only a platform can do comes in through traits, and the
  core's tests run with in-memory ones:

| Trait | For | Linux | Mac |
|---|---|---|---|
| `OSKeyChain` (the SDK's) | The one app-wide session key | Secret Service (`oo7`), or the portal in a Flatpak | Keychain |
| `Paths` | Where each account's database, cache and settings live | XDG folders | The app's container |
| `Opener` | Opening the sign-in page and links in the default browser | OpenURI portal | `NSWorkspace` |
| `Clock` and the time zone | Today, the local zone, a change of zone | GLib | Foundation |

- The network's reachability, whether a window is open and focused, and the screen locking are inputs the platform
  calls, not traits: the core decides what follows.
- The core builds for the Mac on the Mac, with the Mac's build. A check for `aarch64-apple-darwin` from Linux, as Vox
  Nubis has, needs a C cross toolchain here (the SDK's bundled SQLite and `aws-lc-sys` compile C even for `cargo
  check`); whether that is worth setting up is for M0.
- **The names of things are the core's, once.** A command's title, a setting's title and meaning, Go To's rows, a
  notice's words and the tray's lines are in the core's tables in English, a second form only where the platforms'
  spelling or title case differ (`commands::Platform`), so GNOME and the Mac cannot name a thing differently
  (docs/design/mac.md, "What is the Mac's, what is Proton's, and what is the same on both"). Errors are typed, and
  each platform words those and its own widgets. Nothing is translated yet; a translation keys on the core's words
  with each platform's own tools (gettext on Linux, String Catalogs on the Mac). Names (Cera, Proton) and the
  non-affiliation notice are the core's, untranslated.

**Threading:** the SDK runs one multi-threaded tokio runtime for the process, and `cera-core` runs on it. Every
callback to a platform arrives on a runtime thread, and the platform takes it to its own main thread (GLib's main
context, Swift's main actor). One lock per account's model, never held across a request or while an event is told,
so a platform may call back from an event (Vox Nubis's rule).

**Errors** are typed (`thiserror`): offline, signed out, refused by Proton with its words, human verification needed,
Proton's client identity refused. Each platform words them in the person's language.

**Logs never hold what a person wrote or read:** no bodies, subjects, addresses, keys or tokens, at any level. The
SDK's own logging goes through Cera's subscriber, filtered the same way.

**Offline,** Cera shows what its caches hold (the mail lists and messages already opened, the weeks of calendar
already fetched, the contacts), says that it is offline, and keeps what the person does (drafts, sends, moves,
events) in the action queues to send when the connection is back. Nothing that needs Proton (search, a folder never
opened, a week never fetched) pretends to work.

### Commands, Go To and typed times

- **One list of commands in the core:** each command's ID, the key its words have (each platform words it), its keys
  on GNOME and on the Mac (`docs/shortcuts.md`), and when it applies (what is selected, which window). Go To, the
  menus and the shortcuts window all read it, so none drifts from another, as in Vox Nubis; the AI agents' acting
  tools are to read it too, once built (ROADMAP.md, "Cera for AI agents (MCP)"). The table
  records each command's places outside Go To, and the `every_command_has_a_place_outside_go_to` test enforces it. **Every
  command has a place outside Go To** (maintainer, 2026-12-27): Go To is a shortcut to commands, never their only home.
- **Go To's engine is a copy of Vox Nubis's `quickpick`** (folding, matching, ranking, the registry, the store of
  recent picks), kept as its own crate in `shared/quickpick` with its tests, its MIT notice, and the Vox Nubis
  revision it came from (`shared/quickpick/NOTICE.md`; it keeps Vox Nubis's Rust edition so the copy stays verbatim).
  The table of commands is `cera_core::commands` (Mail's) and `cera_core::calendar_commands` (the Calendar window's,
  each title said as the window stands: "Next Week", "Next Month"); GNOME's accelerators are read from them. A copy, not a dependency: Cera builds from its own tree alone. A fix on either side is
  carried over by hand.
  The composer has its own table, `cera_core::composer_commands`, for its actions and tooltips.
- **The keys follow the keyboard's layout** (`cera_core::keymap`, docs/shortcuts.md, 7): the tables hold each key as
  a US keyboard reaches it, and a layout with keys elsewhere or behind AltGr has a map naming only the commands it
  changes (Danish's: the quote levels and Zoom In). Every table's `linux_keys()` reads the layout the app last set, so
  Go To, the menus, the tooltips and the shortcuts dialog say the keys bound. The platform reads the layout and sets
  it: on GNOME `keys::follow_layout` reads GDK's keyboard device (`layout-names`, `active-layout-index`), which is the
  compositor's keymap on mutter and KWin alike, and binds every window's keys again when it changes. A Preferences
  setting was not needed, since the layout can be read. Flatpak impact: none (the keymap comes over Wayland).
- **Move to… and Label As…** take what they offer from the core (`cera_core::pickers`): for the rows selected, the
  folders and the system places a move makes sense to (not the rows' own place; no Inbox or Spam for messages moved
  out of Sent, as the SDK's `MoveTo`), and the labels with how many of the rows selected have each, from the SDK's store with no request
  (`OpenAccount::label_counts`). A selection spanning accounts is merged by name, compared without case, as the sidebar
  merges the system places: a name is offered only when every account the selection touches has it, and each
  account's rows go to its own place of that name. New Folder and New Label
  use an account's place of that name where it has one and make it where it has not, in one colour per name
  (`colour_for`). The windows rank the rows with `quickpick` and learn what is picked in a store of their own
  (`pickers.json` on GNOME), as Go To does. Flatpak impact: none (no new permission; the store sits in the app's data
  folder).
- **Every list on Go To's engine shows the core's rows** (`cera_core::goto`, DESIGN.md, "What Go To is for, and its
  rules"): one `Row` type with one act and no state of its own (no check, no toggle), its kind, its key and whether
  Enter opens a list in place ("›"). The core decides what a row says Enter does: the ways of a verb with an
  opposite over a selection (`ways`: adding where none has it, removing where all have it, both where some have it,
  each with how many it changes), the label rows and the change one makes in each account (`label_rows`,
  `label_change`: one label added or taken off, one change and one Undo), the move rows with the keys of Archive,
  Move to Trash and Move to Spam, "Go to <place>", the creation row's condition (`creation`: only without an exact
  match) and the last row (`search_row`); the command rows come from the table
  (`commands::rows`), only those that would do something, the toggle key (Ctrl+D, Ctrl+U) only on the row it does
  (`toggled`, which the key's own action follows too). The windows rank and draw them, so GNOME and the Mac cannot
  disagree on a row. GNOME draws every list with one component (`RowList` in `linux/cera/src/goto.rs`): Go To and
  the pickers in one dialog, where a picker is Go To narrowed to one verb and a "›" row puts its list in the same
  place, and the search field's suggestions in a popover under the field. Flatpak impact: none (Copy Address uses the
  toolkit's clipboard, which a sandbox allows).
- **Go To is one list in every window** (`cera_core::one_list`; DESIGN.md, "One list, everywhere", the maintainer,
  2026-12-28): the core holds each thing's one list of actions (`person_actions`, `event_actions`, `MESSAGE_ACTIONS`
  with `message_actions`), the app's commands (`APP_COMMANDS`), and `list`, which puts a window's parts together in
  one order (the thing in view, places, the selection's verbs, people, events, calendars, the window's commands, the
  app's, the settings), a window's command giving way to the thing in view's action that does the same, its key going
  with it (`keyed`: a key only in the window whose key it is). `context_first` re-sorts the ranker's order, stably: what
  was learned for the text first, then the coarse tier (two steps of `quickpick::Tier::rank`), the thing in view's
  rows one coarse tier better but never into the exact tier, and first within their tier, so `quickpick` stays as
  copied from Vox Nubis. A test holds the aliases to it: none is the first words of another row's title in the same
  list, but for a setting's or a destructive row's. A person's row adds, as it shows, what their contact card in the
  store says (`one_list::people::row_facts`: `stored_contact`, decrypted here, never fetched; GNOME keeps it until
  the people are read again): their work (`one_list::person_work`) and the card's photo; a sender's picture is not
  asked for there, since its look-up may ask Proton: the row and the person card show what the lists kept for the
  address (`pictures::held`, process memory), else initials. A person row is one per address
  (`person:` and the address, so what is learned carries between windows), a card without one `contact:` and its key.
  What is learned is one copy for the app (`goto::Learned::open` hands every window the same one per file), so
  forgetting it in Preferences reaches Mail, Calendar and Contacts at once.
  Everyone known is the core's (`one_list::people`: `gather` reads the contacts, one per address, and the senders who
  are none from the stores as Go To opens, never from Proton, in `sort_people`'s order; `People` finds a row's person,
  a name for an address and a person's facts), and so are the levels' words (`person_words`, `existing_contact_words`,
  `events_with_words`, `top_words`), what shows before anything is typed (`BEFORE_KINDS`, `BEFORE_MOST`) and what a
  row every window shares does (`people::shared`); a window keeps the list as last read and acts (GNOME:
  `linux/cera/src/one_list.rs`, with the events the Calendar read), and the popovers, menus and buttons take their rows
  and order from the same functions. Why: one list for the hand to learn; a list per window broke muscle memory. Flatpak
  impact: none.
- **Settings are Go To's rows too** (`cera_core::settings_rows::goto_rows`): each setting the platform's window shows,
  kind Setting, `set:<id>`, its page and group on the second line, its keywords as aliases; Enter opens the window at
  the row (`preferences::show_row` on GNOME), which never changes the setting. Flatpak impact: none.
- **The search field's suggestions are the core's rows too** (`cera_core::finding`, DESIGN.md, "Search"): the search
  itself first ("Search Mail for “…”", with where it searches), then the tokens the words find (a person as "From:
  Anna Berg", With Attachments, a date read aloud, an account with several open), then the messages on this computer
  that match, gathered from the store as the suggestions open (`OpenAccount::gather`: the newest 2,000 of the scope
  per account, and the people, contacts first, each once by address with the first name given); Proton's matches are
  appended below them, never between (`Suggested::append`, the ones already shown left out by store ID or Proton ID).
  A query is words and tokens (`Query`, `Token`, `Period`), asked of the SDK and of Proton as Proton's own fields
  (`Keyword`, `From`, `To`, `Subject`, `Attachments`, `Begin`, `End`; patches 0014 and 0019), over every mailbox or in one
  place (`Scope`, or the place a Folder or Label token names, found by name in each account and the account left out
  where it has none: `finding::searched`; the SDK searches one place at a time, so the two tokens replace each other). When
  to ask Proton is the core's (`Pacer`): two letters at least or a token, once typing rests for 250 ms, one question
  per pause and per account searched, each numbered and an older one's answer dropped, an answer had kept and given
  again, a question not answered in 10 s given up and said so (`Said`). A pause asks one page of each account
  directly (`OpenAccount::ask_proton`, ten messages, nothing kept), so it never touches the SDK's one search per
  account that the results list holds; Enter on a match the store lacks fetches that one message
  (`OpenAccount::found_message`). Return lists the results through the SDK's search (`OpenAccount::open_search`).
  Flatpak impact: none (no new permission; nothing new is kept).
- **The Calendar's sentence is read in the core** (`cera_calendar::quick`, DESIGN.md, "The new event's card"):
  "Lunch with Anna Friday 12:30 at Café Noir every Friday remind me 10 min before on Meet" becomes a title, a time, a
  place, the people invited, a repeat, reminders and a Proton Meet link, in English and Danish, each part with the
  bytes of the text it came from, so a window shows what was read before Return. It takes the text, now in the
  person's zone, the week's first day, whether the clock is 12-hour, whether numeric dates are day first, what the
  grid has chosen (an empty time, or a Month day), the account's contacts (`Directory`, from the SDK's store with no
  request) and the readings the person took back (`Dismissed`: the words of a chip removed, or a person not to
  invite), which are then read as title; a window knows the locale, the core does not ask. What it reads: days ("friday", "next friday", "i morgen", "på fredag"), dates ("3 March", "3. marts", "3/3" in the
  locale's order, "3.3.", ISO), times ("12:30", "12.30", "5pm", "noon", "kl. 12", "at 3", "friday 9"), ranges
  ("12-13", "from 12 to 13", "fra 12 til 13", "9-5"), lengths ("for 2 hours", "i 2 timer", "for 90 min", "for 3
  days"), "all day", a place after "at" or "på", people after "with" or "med", ranges of days ("3-5 March", "fra 3. til
  5. marts"), "tonight" and "i aften", "in 2 hours" and "om 3 dage", repeats ("every other Tuesday", "on weekdays",
  "hver mandag", with "until 3 March" or "10 times" only after one, the rule built as `cera_calendar::custom` builds
  Repeat's and named as Repeat names it), reminders ("remind me 10 min and 1 hour before", "påmind mig 15 min
  før", ten at most) and a Proton Meet link from its own words ("on Meet", "via Proton Meet", "med Meet"). **Never a guess the person cannot
  see:** text it cannot read stays in the title; a date that does not exist, a weekday that is not the date beside
  it, a name that is no contact and a first name two contacts share are noted and read as nothing; a name read stays
  in the title too ("Lunch with Anna") and is also invited. The rules where it could go either way are in the
  module's header and each is a test: a bare weekday is the next from today (a week on where its time has passed
  today), "next friday" is in the week after this one by the person's first day of the week, a time with no day is
  today while ahead else tomorrow, a date with no year the next one not passed, a day with no time all day, a bare
  hour read as written on a 24-hour clock and on a 12-hour clock 1 to 6 as the afternoon, a bare number a time only
  after "at", "kl.", "from", "fra" or a day or date, a range whose end is not after its start the afternoon's or the
  next day's. The parser is the one place these rules live, so GNOME and the Mac cannot read a line differently.
  A time typed alone is read by `typed`, below, on the same words (`quick::lexicon`).
  The same module says the card's words, so the Mac's say the same: each reading as a chip (`Reading::chips`, which
  the card's "from your words ×" takes back by), and what a new event overlaps among the person's own (`overlaps`,
  from what the window holds). **The card as the event it makes is `cera_calendar::new_card`:** what the card adds to
  the reading (`Added`: people picked from contacts, those made optional, the Meet line's choice), everyone invited in
  their order (`Added::people`, the sentence's then the card's, each once), the Meet line (`meet`: the sentence's words
  first, the line's choice next, Proton's Add Proton Meet Links Automatically last, by the web calendar's rule), the
  lines in their order (`lines`), a person's row and menu (`Person::words`, `Person::menu`), and the default button's
  words and tooltip (`add_words`, `add_said`). A window holds an `Added` beside the sentence and shows what these
  say; it decides no word or rule of its own, so 10D and 10E take it as it is. GNOME's card
  (`linux/cera/src/calendar/placeholder.rs`) and Go To's "New Event “…”" row (`quick.rs`) read a sentence the same
  way and make it through the one making (`edit::make_event`: the meeting first where asked for, then the core's
  `make` with its Undo; Go To's row and the event's pane ask before mailing invitees, the card does not, its button having
  named them; `cera_core::calendar::add_reading` puts a reading's repeat, reminders and invitees on the event's fields,
  `set_people` the card's people with their roles); the contacts come from the SDK's store
  (`recipient_suggestions`) when the window shows and when the card opens, never per keystroke, and Add People
  completes from the same read. Flatpak impact: none (no new permission; nothing new is kept).
- **A time typed in a field is read in the core** (`cera_calendar::typed`, docs/design/typed-times.md): a whole text,
  in English and Danish, as a moment for a time field (Snooze, and later Schedule Send and Expiration) or as a day or
  week for an open one (the Calendar's Go To to a date, where `quick::dates::date_alone` is a thin call on it). It
  gives every reading the text has, in a fixed order, four at most (`MOST`): the hour as written, then the other half,
  then the day of the month; `5 days` at the field's hour, then at the hour it is now; day first, then month first.
  It reads ISO 8601 in all its forms, numbers, spoken clock times ("half past 2", "halv 3", "kvart over 8"), the parts
  of the day with their Danish words, spans and a span with a time ("3 days at 10"), weeks by number, half-typed names
  of three letters or more and one slip in a word of five letters or more, each only where it has one meaning; and it
  says why a text is read as nothing where it can ("31 February is not a date.", a weekday not the date's). The
  sentence reader and it share one vocabulary (`quick::lexicon`: the names, `Clock`, `Day`, the units,
  `date_of_day`) with two grammars: the sentence finds parts inside a title and stays careful, `typed` reads a whole
  text and is generous; a test holds the first reading to the sentence's start for every text both read.
  **What a field offers is `cera_core::times`:** the field's purpose (`Purpose`: its verb, its hour, its soonest and
  latest), how the person writes (`Writing`: the clock, the date order, the week's first day, from the window) and
  `rows`, which turns the readings into Go To's rows: Proton's own row where a reading is one of Proton's times, a
  typed row (`snooze:at:` and the moment, never learned) where the plan has custom times, and where no reading can be
  done one dimmed row saying why (passed, too soon, past the limit, the plan's). **Snooze's level is
  `snoozing::Level`:** Proton's times with their dates and Custom… on a paid plan when nothing is typed, the typed
  rows first and the rows whose names the text starts below them (`goto::order::Of::reads_first`, so `tomorrow` shows
  once), and the dim line when nothing shows. On a free plan only Proton's times can be sent, reached by any words
  that mean them. The Mac takes the level over the wire (`GoTo::OpenSnooze`, protocol 16; `remote::goto`): the rows
  are kept per text so Return snoozes until the moment shown, one `snooze` request per account and place, its toast's
  words back, and ⌘Z its Unsnooze (`Undo::Again`). Typing asks Proton nothing (`tests/core/guard.rs`,
  `typing_in_snoozes_level_asks_nothing_and_return_one_snooze`: one request for Return, one for its undo). **GNOME
  draws the same level** (`linux/cera/src/snooze.rs`: the core's `List` as a `goto::Level`, its `reads` the typed rows,
  `reads_first` and `line` the core's, so GNOME and the Mac cannot say different things; `snoozing::read_time` is
  gone), and **Return acts through `Level::picked`**, never reading the text again; a typed row is excluded from what Go
  To learns (`snooze:at:`). **`snooze fri 14` at Go To's top level** (`snoozing::command_rest`: `snooze` or `udsæt`
  and a rest) shows the level's typed rows for the rest, first, where Snooze applies to the selection and the plans
  are read (`snooze::top_reads`); Enter on one is the level's own act (`snooze::top_act`); a bare `fri 14` is read as
  nothing there. **The Custom… dialogs** (`linux/cera/src/time_dialog.rs`) are one for Snooze, Schedule Send and
  Expiration: a field above the calendar and the clock, read by `Purpose::read`, the first reading set in the
  calendar and the clock, every reading a row under the field with a mark on the one shown, Enter accepting what the
  dialog says below; a refusal ("Choose a time at least two minutes from now", Schedule Send's 90 days, Expiration's
  15 minutes to 28 days) is `Purpose::check`, the core's, so the Mac's sheet is refused in the same words
  (`ComposerRequest::Pick`). **`Picking` is folded into `Purpose`** (heading, accept, `earliest`, `latest`, `said`,
  `check`, `suggested`, the wire's word); **Schedule Send is held to 90 days** as Proton's web client is
  (`times::SCHEDULE_MOST`), asking nothing (`tests/core/guard.rs`). **The Calendar's date mode** is a time field with
  a day wanted (`typed::read_days`, `calendar_commands::date_mode_rows`), the same on the Mac's wire (`Reads::Dates`,
  with the dim line in `Listed`); typing in it asks nothing (`tests/core/remote.rs`). Flatpak impact: none (no
  permission, no file: the reader keeps nothing and a typed row is not learned).

**Save Contacts In** (DESIGN.md, "Contacts from the system" beside it; Preferences' Sync page calls it Main Contacts Account) is `Preferences::save_contacts_in`, an account's
id or none (The Account in Use), and the rules are `cera_core::save_in`: which accounts the choice offers (none with fewer
than two; a signed-out one only while chosen), the account a new contact goes to (`default_index`), and the order the
lookups read the accounts' cards in (`lookup_order`: the chosen account, then the account the mail came to, then the
rest), used by `CardNames`, the sender's picture (`senders::sender_picture_in`), the composer's suggestions
(`recipients::merge_suggestions`), Go To's people (`one_list::people`, which drops another account's copy of a person
the chosen account holds) and the person card. Cards are never merged across accounts. Every read is the store's, so no
request is added (`guard.rs`, `saving_contacts_in_one_account_asks_proton_nothing`). The bond's main account is this
setting's account, and while a bond holds the reads leave a follower's copies out ("The one contacts area"); without
one, this order is all there is.

**Signature in Replies and Forwards** is `Preferences::signature_in_replies` (on). The SDK's reply and forward drafts
begin with the From address's signature between the place to write and the quote, as Proton's web app's composer does
(`insertSignature` before the quote), so the setting only takes the signature block out when it is off
(`OpenAccount::reply_draft_with`); a reply holding only its signature is blank (`Document::is_blank`) and changing From
swaps the signature (`change_sender`), both shown in `tests/core/sending.rs`.

### Settings

Two kinds, never mixed (DESIGN.md, "Settings and Preferences"; "What Cera may keep itself"):
- **Cera's own** (`cera_core::preferences`): how this computer's windows behave, each a view of mail Proton keeps
  (the conversation's order, what is selected after a move, when a message opened is marked read, the bodies'
  colours, the windows' style (Follow System, Light or Dark: libadwaita's colour scheme, set before the first window
  and at each change), the Reply button's default, replying in a window, asking before links; the list's density, and
  which hover actions show, at most three: `Density`, `cera_core::hover`, which also decides which
  buttons apply to a row, so the window only draws them), and whether the Calendar window's
  checks follow Proton (Show and Hide Calendars on Every Device, off). One file, `settings.json` in the
  app's data folder, read once per process and written whole beside itself, then renamed into place; a value that
  cannot be read (a newer Cera's, a file edited by hand) costs that setting alone. None speaks of an account, so one
  file serves them all. The rules that are not drawing are the core's and unit-tested (`AfterMove::pick`,
  `MarkRead::delay`, `links::asks`). **Flatpak impact:** none (the style is the app's own, no portal or permission;
  so Appearance shows Style in a Flatpak too, App Icon alone left out): the file sits in the app's own data folder with the
  others (`list-views.json`, `goto.json`, `pickers.json`, `composer.json`), no permission asked. Each of these files
  is the core's, its name, its form and when it is written (`list_views`: each mailbox's filter and order by its
  sidebar key, a view back at the default leaving the file; `composer::remembered`: the format bar as "Aa" was last
  left and the spelling language chosen, none while the system's is used); a window gives the data folder, so GNOME's
  and the Mac's keep them alike.
- **The catalog** (`cera_core::settings_rows`, Vox Nubis's of the same name): each setting a person would look for,
  with its page, group, title, meaning, keywords, whose it is and its platforms. GNOME's window names its rows by
  the catalog's ids and titles them from it, so the window and Go To cannot drift apart; which pages GNOME shows is
  the catalog's too (`Page::shown_on_linux`: a page waits until it holds something built).
- **Proton's** (`cera_core::settings`): each account's own, the same on every device: Group Messages into
  Conversations, Show Sender Images, Undo Send, Sign Messages to Outside Recipients, Attach Public Key, Load Remote
  Content, Load Embedded Images, Block Email Trackers, Collect Usage Diagnostics. Read from the SDK's store, which
  the event loop keeps current (`OpenAccount::proton_settings`, no request), and changed as the web app changes them
  (`set_proton`, guarded as "Using the SDK" lists), Proton's answer kept in the store; Cera keeps no copy. Show Week
  Numbers is the calendar settings', which the SDK does not keep: read with them and kept a few minutes
  (`calendar_settings`, none while they cannot be read), changed with the web calendar's request. Every
  account is a key: Preferences read and write each open account's own, and with two or more show each account's
  value. Mail rules are Proton's too, each account's own: the auto-reply (read for the notice once
  in the run and kept a few minutes for Preferences, as the SDK keeps none of it), the filters (kept a few minutes),
  Use Folder Colours and Inherit Colour from Parent Folder (in the store), each written with the web app's request
  ("Using the SDK"). Categories (`MailSettings::action_update_category_view`, the SDK's) waits for the Inbox's Categories
  switcher, which Cera does not show yet, and Proton's Confirm Links is not followed (DESIGN.md, "Links"). **Flatpak
  impact:** none: the requests go through the session the SDK already holds.

## Mail

- **Lists come from the SDK's scrollers and live queries,** per account and folder or label. Neither says what
  changed (a live query only says that something did; a scroller appends or replaces from an index), so `cera-core`
  keeps each view's last rows and computes the changes by stable key itself. The platform renders rows and asks for
  more when it scrolls.
- **The merged inbox** interleaves the accounts' rows by date. Each account's scroller pages on its own, so the merged
  list shows rows only down to the oldest date every account has loaded, and asks for more from the account that has
  loaded the least; a row never appears above one it should follow. The accounts open at once at start-up, and a
  list's views open at once (the GNOME `Model::open` and `MessageList::new`): the same requests, sooner, over one
  HTTP/2 connection to Proton (review-mail-robustness.md, P1; `tests/core/guard.rs`,
  `accounts_and_their_lists_opened_at_once_keep_to_their_budget`). The SDK itself makes one account's user context at
  a time (its `active_user_contexts` lock is held while the account's store opens), so the openings still follow each
  other there; what goes at once is the rest of each opening and the lists. On the GNOME VM with the two lab accounts
  the first paint is 0.75 to 0.88 s from the process's start cold and 0.44 to 0.53 s warm, the same before and after
  (the log's "a list's first rows are on screen"). **The first paint waits 1.5 s at most**
  (`views::live::FIRST_PAINT`, P2): then an account that has brought nothing yet holds the others back no more
  (`MergedView::first_paint_due`, `merged::merge_late`) and the feed names it late (`Taken::late`); the rows shown from
  then on stay shown (a floor at the oldest of them), the late account's rows come in where they belong, and it pages,
  one page at a time as each comes, until it reaches the floor, since rows of its may be missing between rows shown
  (`below_floor`). That is what the list would ask of it to show those rows anyway: with one account four seconds slow
  Proton is asked exactly what it is asked with both quick (`tests/core/views.rs`,
  `a_slow_account_holds_the_first_paint_back_no_longer_than_its_deadline`; and a budget in `guard.rs`).
- **What M1 exposes from the SDK,** which has all of it: folders and labels, attachments (sending, opening, saving),
  choosing the sending address, undo send, scheduled send, snooze, messages to non-Proton addresses with a password
  and an expiry, blocking a sender, unsubscribe. Each reaches both apps in the same piece of work.
- **A conversation shown follows its thread in place** (DESIGN.md, "The conversation"). `OpenAccount::watch_threads`
  rings when the store's conversations or messages change (a burst makes one ring); the pane then reads
  `OpenAccount::stored_thread` (the store only: a store change never causes a fetch) and `threads::update` says what
  differs from what the pane shows, by message: removed, added (oldest first, never a draft the pane did not show, nor
  one being written inline) and changed (its row differs). The platform changes exactly those cards, so an open body,
  the focus, the scroll and an inline reply being typed stay; it never reads the whole conversation again. A
  conversation the store says is deleted is `Stored::Gone`: the pane keeps what it shows under a banner, or with
  nothing shown says so on a page, and its row leaving the list does not clear it (the window asks the store whether
  the selection emptied because of the person's own move, which clears as before, or because of a deletion elsewhere).
  A conversation moved elsewhere still exists in All Mail, so its pane stays as it is. The thread is read from All
  Mail (every message), and `threads::in_place` keeps those of the place it is read in, by each row's `trashed` (the
  message's Trash label in the store): outside Trash those not in Trash, in Trash those in it, as Proton's web app's
  conversation view does; so one message moved to Trash leaves the pane as a removed row, and an older one come back
  is put in its place by time. A message's own actions (its "…" menu) are the window's triage commands on that one
  message (`triage::on_message`: the core's `act` and `label_as` on message IDs), the list's selection untouched.
  Flatpak impact: none.
- **Read as it is read, per message** (DESIGN.md, "The conversation"): a card whose body shows asks to be marked read
  after Mark Messages as Read's delay, if it still shows then (the pane not left, the card open and mapped; the Linux
  pane's `Reads`), as Proton's web app marks each message read as its body loads (`MessageView.tsx`,
  `useInitializeMessage.tsx`), never the whole conversation at once, so folded unread messages keep their mark.
  `OpenAccount::read_as_opened` reads which of them the store has unread at that moment and marks those in one request,
  none when none is, so a reopen, a viewer of a conversation read in the pane, or a message read elsewhere asks Proton
  nothing (`guard.rs`, `READ_AS_OPENED`: three shown, two unread, one request; again, none). A pane opened again on the
  same reading (Preferences changed, the row put back at a start) leaves what its opening shows as it is. Flatpak
  impact: none.
- **A long thread opens a few bodies, and reads them a few at a time** (DESIGN.md, "The conversation"; the review
  `docs/design/review-mail-robustness.md`, R7, P4). `threads::first_open` says which messages open: the newest and
  the four newest unread (`UNREAD_OPENED`); the other unread ones are folded behind a row that opens them, and a
  read message opens when clicked. Every open message is one `OpenAccount::open`, a request where the SDK has not kept
  the body (patch 0010 keeps it to one), so the bound is the request budget: a thread of 30 unread messages asks
  for the thread and five bodies, the other twenty-five one each only when unfolded, none twice (`guard.rs`,
  `LONG_CONVERSATION_OPENED`, `LONG_CONVERSATION_UNFOLDED`). The Linux pane reads bodies four at a time per
  conversation (a semaphore; a pane closed before a body's turn asks nothing) and makes a card's web view when the card
  is within one screen of the visible part of the pane, the card holding the body's height until then; the wait for it
  ends when the pane closes or the card goes. **A conversation left takes its memory with it:** a closure kept on one
  of the pane's widgets holds the pane, its viewport, a body's holder or its area weakly (each holds the widget that
  keeps the closure, a cycle GTK never frees), and the view's drop lets go what the pane shares (each message's tools,
  its bodies, out of their holders, and the cards); a viewer's conversation goes with its window. Tested under
  broadway: every web view of a pane left is finalized (`conversation.rs`, `a_conversation_left_lets_its_web_views_go`).
  Each card numbers its loads, and only the latest shows: a reload while another is under way, or its files and
  invitation read late, add nothing. Print makes a page of its own from the stored body opened light, held only until
  the print ends. An undecryptable
  body opens (`OpenAccount::open` no longer fails on it; the cause goes to the log) with `Notice::UnableToDecrypt`, the
  SDK's text escaped as plain text under it (tested). Flatpak impact: none.
- **Conversations or single messages,** as the person sets it in Proton (the SDK reads the setting;
  `OpenAccount::reading`). Proton's default is conversations, and both lab accounts have it. Drafts, Sent, Scheduled
  and Outbox list single messages whatever the setting, as the SDK's `MailLabel::view_mode` and the web app's
  `isAlwaysMessageLabels` say (`OpenAccount::lists_conversations`, read where a place opens and where a message is
  located); before, Move to Trash on a reply's draft in Drafts moved its whole conversation, received mail too
  (`tests/core/drafts.rs`, `drafts_and_sent_list_single_messages_in_conversation_mode`). A place's view takes
  either as the same row (`mail::MessageRow`, with `conversation` and `messages`), per account, so a merged list may
  hold an account of each.
- **Checked in the SDK and against Proton on 2026-12-26:**
  - **Snooze** is the SDK's, on conversations only: in message mode it offers none, so neither does Cera. Its times
    are Proton's, by the day (Tomorrow, Later This Week, This Weekend, Next Week, each at 9:00), and Custom… only on a
    paid plan (`SnoozeOptions`).
  - **Categories** are the SDK's: the Inbox's scroller filters by one (`change_category_view`), only in the Inbox,
    when Proton's `CategoryView` flag and the person's setting are both on. Both lab accounts, free ones, have both.
  - **No preview text:** Proton's list answers (`/mail/v4/conversations`, `/mail/v4/messages`) carry none, since
    bodies are end-to-end encrypted. A preview would mean fetching and decrypting every body (PRINCIPLES.md, 13), so
    rows have none, as in Proton's apps.
- **A message's body** comes cleaned by the SDK's HTML transformer: scripts, trackers and remote content removed. The
  platform shows it in its web view with JavaScript off and no network at all; inline pictures are served from the
  core through a custom URL scheme. Remote pictures load only when the person allows it, fetched by the core through
  Proton's image proxy (the SDK's `image_loader`, which the web app's proxy matches) and served the same way, each
  kept in memory for the run (`bodies::KeptPictures`, at most 64 MB an account), so a body shown again asks the
  proxy nothing. **Whether a body has a background of its own** is the core's (`cera_core::backgrounds::paints_background`, read
  in `bodies::open`): the transformer paints every page in Proton's colours (its `colors.css`, light or dark), so a
  reply with no colour of its own came in a box of another shade than the window. A body that paints its page (a
  rule for `html`, `body`, `:root` or `*`, or `bgcolor` on them), or puts at least half its text on a colour, keeps
  the transformer's page; any other (plain text, most replies) is given a transparent
  page (`on_window_background`), so the window's background and colours show through in either style. That is
  Standard's Automatic: the message's own switcher (`bodies::Background`: Standard, Light, Dark, with Preferences'
  `MessageBackgrounds` for Standard, resolved by `Showing::light`) can show any body light, on the transformer's white
  page with only its light colours put in (`ThemeOpts`' light override) and its own white backgrounds kept, or dark.
  A sender's choice is kept by the window (`bodies::BySender`, a file in the data folder, Cera's own view). The quoted
  part is left out first (the SDK's `message_detector::strip_blockquote`), so a quote's newsletter does not count.
  Such a body also loses the white and near-white backgrounds on its elements (inline, `bgcolor`, a style sheet's
  rules) before the transformer reads it (`without_page_backgrounds`): the transformer's dark colours turn a white
  background into its own page colour (`colors.rs`, `#191927`), which on the window's background is a band of
  another shade. Cleaning the body Cera hands the transformer is the seam, not a patch to the SDK: the transformer
  does right by a page of Proton's own colour, and only Cera draws on the window's. The window then puts its own link
  colour, light and dark, on the body's links (`window_links`), as only it knows its accent.
- **Sender pictures** are the core's (`cera_core::senders`, DESIGN.md, "Sender pictures"): it reads the message's
  flags from the store, so a picture shows only for mail that passed its domain's DMARC check (or came between
  Proton addresses, or is the account's own sent mail) and that Proton has not flagged. It tries the contact's photo
  (from the store only: the card's own or the one it names on the web as the contacts' fill kept it, "Contacts"), then
  Proton's logo
  (`image_for_sender`, which keeps the logo itself and honours "hide sender images"), then the sender's own picture
  from Gravatar and Libravatar when the person turned them on (below), then Cera's registry (empty for
  now), then the domain's website icon as the background fill kept it (below; a row never fetches one) for a domain
  the person knows. Whether they know one comes from the contacts, then the store (earlier mail from the domain that
  passed its check outside Spam, or mail sent to it: `known_by_store`, no request), then two searches per domain
  (sent mail to it, and the newest page of earlier mail from it, `Desc=1`: the oldest page, read before, holds a
  long-time sender's mail from before its DMARC record, which passed no check, so EWII was never known; maintainer's
  report, 2026-12-29), asked again at most daily while the answer is no; `known.json` under
  `senders/<hash of the account>/` in the cache folder, with the `KNOWN_RULES` its answers were found by: a "no" found
  by earlier rules is dropped as the file is read, so it is asked once more (`SENDER_NOT_KNOWN_EARLIER`), and a
  domain known from the store costs no search (`SENDER_KNOWN_FROM_STORE`). Every picture comes with its reason
  (`senders::Why`: not checked and how, no organisation, Show Sender Images off, a shared provider, not known and
  why, a lookalike, the website icon kept, none found until when, not searched yet), which `cera-dev why-picture`
  prints and a row's look logs at debug level with the organisation's domain and the message's local ID, never the
  address. A look-up asks Proton at most twice at once, and one domain only
  once at a time. The window keeps what it drew for the process; "no picture" is asked again after ten minutes, in case
  Cera was offline. The core keeps the contacts and their photos five minutes; the window follows each account's
  contacts (`OpenAccount::watch_contacts`, which rings for `cera_contact_pictures` too) and on a change clears the
  core's copy (`OpenAccount::contacts_changed`) and draws its rows again, without blanking a picture first, so a photo
  that reached the store after its row was drawn shows (tested:
  `a_contacts_photo_kept_after_its_row_was_drawn_shows_once_the_contacts_change`). Proton's own domains and aliases
  (proton.me, proton.ch, pm.me, passmail.net and the rest) are shared providers, so no domain picture is searched for
  them. **Read by address** (`senders::kept_picture`, the maintainer, 2027-01-02, D-0115): a place that has no list
  row, a recipient's or an @mention's row in the composer, reads a person's picture from what is kept, asking nothing:
  the contact's photo from the card that names the address in any open account (Save Contacts In first), else the rules
  above run over the newest mail the stores hold from the address with no step that asks (`picture_by` with `asks`
  off: Proton's logo only as far as the list's look-ups kept it for the process, a domain known only by the contacts and
  `known.json`, the Gravatar picture, registry and website icon as kept), so a person looks the same there as in the
  list whether or not the list drew them this run. No request: counted with the composer's flows in
  `tests/core/requests.rs`.
- **Website icons** (`cera_core::site_icons`, DESIGN.md, "Sender pictures", 5; the maintainer's decision, 2026-12-29)
  are their own step (`OpenAccount::fill_website_icons`), run by the platform a while after start and every 20 minutes
  after, not on a metered network: the account's own sending domains, then the organisations of the authenticated,
  known senders among the newest 400 messages, then every other domain `known.json` holds known, however old its mail
  (a monthly bill's sender), eight domains a fill at most, two seconds between requests. **They are
  asked from the person's computer**, not through Proton's image proxy, because the proxy answers an HTML page with
  an empty body (seen 2026-12-29), and every site in the report declares its icon only in its page's head, often on
  another host (Shopify's `/cdn/shop/files/…`, imagedelivery.net); the old search of fixed places through the proxy
  found none of them. **What is asked is fixed by the domain, never by the message:** the organisation's domain and
  `www.`, `shop.` and `store.` under it (`SITE_HOSTS`), never the sender's exact host, since a host made per recipient
  (`x7f3.mailer.shop.dk`) would turn the fetch into a read receipt; and it is asked in the background, never as a
  message opens or arrives, so its time says nothing about reading. One GET of the page (`Accept: text/html`, user
  agent "Cera", no cookie, no referrer, five redirects, ten seconds), read up to `</head>` or 256 KB; no script runs.
  The declared `icon`, `apple-touch-icon` and `shortcut icon` links are taken the largest square first (no SVG),
  three at most, then `/favicon.ico`, each checked to be a picture (its first bytes) under 512 KB. Where the site
  refuses (401, 403, 429, 503; proshop.dk's bot protection), answers with no icon or no host answers at all,
  DuckDuckGo's icon service
  (`icons.duckduckgo.com/ip3/DOMAIN.ico`) is asked once **through Proton's image proxy**, so DuckDuckGo sees Proton
  and never the computer; the proxy passes only a 2xx, so DuckDuckGo's placeholder never shows. The answer is kept
  under the cache folder's `website-icons/` by domain, an icon a month and "none" a week (a file saying `none` and
  the `SITE_RULES` it was found by), one answer for every sender of the domain; a failure to reach Proton (offline,
  or failing after the SDK's own retries of a 429 or 5xx) keeps nothing and stops the fill, the other domains waiting
  for the next. A "none" kept by earlier rules (2.3.0's empty file, kept whenever no host answered, offline included) is
  searched once more (`WEBSITE_ICON_EARLIER_NONE`). Proton's "hide sender images" stops the
  fill. One switch, `websiteIcons` in `settings.json`, on by default (`SiteIcons::set_on`): off asks nothing, removes
  `website-icons/`, and rows show no website icon. Budgets (`tests/core/guard.rs`): one domain's search
  (`WEBSITE_ICON_SEARCH`, one request to Proton for the knowing), "none" kept (`WEBSITE_ICON_NONE`), six senders of
  one domain asking its site once (`WEBSITE_ICON_ONE_DOMAIN`), none when the switch is off, none on opening a message.
  On GNOME an account's fill is marked running by a guard (`site_icons::Filling`) that unmarks it however the fill
  ends, a panic included (its task's continuation is dropped with it), so a fill that panicked never stops that
  account's fills until a restart; the core's own locks are read through a panic too. The same holds for the fill of
  pictures from Gravatar and Libravatar (`avatars::Filling`).
  **Flatpak impact:** none to ask for: the network is held already (`--share=network`), and the files sit in the
  app's own cache folder.
- **The account's picture** (`cera_core::account_picture`, DESIGN.md, The Contacts window, "The account's picture"):
  a picture chosen in Cera, else the domain's (Proton's logo by `Domain`, else the kept website icon), else the
  person's own contact's photo, else their own picture from Gravatar and Libravatar when on, else initials
  (`OpenAccount::account_picture`). The chosen picture is the window's to decode (GDK on GNOME, which reads HEIC
  where the system has the loader; SVG and anything not a raster is refused first, `account_picture::refused`), cut
  square about its centre, scaled to 256 by 256 and handed to the core as PNG (at most 1 MB), which keeps it in Cera's
  own data folder, `account-pictures/<SHA-1 of the user id>.png`, written beside and renamed into place; it is never
  sent to Proton. Asking: one logo request per account, kept for the process (`ACCOUNT_PICTURE`). **Flatpak
  impact:** Choose Picture… is `gtk::FileDialog`, which goes through the file chooser portal in the sandbox, so no
  file system permission is asked; the file is in the app's own data folder.
- **Pictures from Gravatar and Libravatar** (`cera_core::avatars`, DESIGN.md, "Sender pictures", 3) are off until the
  person turns them on (Cera's own setting, `senderAvatars` in `settings.json`; the platform tells the core with
  `Avatars::set_on`). What is sent: the SHA-256 of the sender's address, trimmed and lowercased, to
  `https://seccdn.libravatar.org/avatar/HASH?s=192&d=404`, from the person's computer, with no cookie, no referrer and
  the user agent "Cera". Libravatar takes SHA-256 (and MD5) and, for an address it has no picture of, asks Gravatar
  itself through its own `/gravatarproxy/` on the same host before honouring `d=404` (seen 2026-12-29: a 302 to
  `/gravatarproxy/HASH`, then a 404), so one request asks both services and Gravatar sees only Libravatar; a
  redirect is followed on that host alone. Its federation (a domain's `_avatars-sec._tcp` SRV record naming the
  domain's own server, wiki.libravatar.org/api) is not followed: the sender's server would learn who received its
  mail and from where. Gravatar's profiles (job title, company) are not used: its REST API wants a key, and its
  unauthenticated legacy access is discouraged (docs.gravatar.com/rest/authentication). **The fetch is its own step**
  (`OpenAccount::fill_sender_avatars`), run by the platform a while after start, every 20 minutes after, and when
  the switch is turned on, never on a metered connection: it reads the store's newest 400 messages, takes each sender
  the rules give a picture (checked, not spam or phishing, not at one of Proton's domains, known by what this
  computer keeps alone, so it never asks Proton anything) and asks for at most 30 addresses not kept, one at a time,
  two seconds apart, one fill at a time across the accounts. The answer, a picture (at most 512 KB, PNG, JPEG, GIF or
  WebP) or "none" for a 404, is kept in `sender-avatars/HASH.img` under the cache folder for a month, shared by the
  accounts; anything else (offline, a 5xx, a 429) stops the fill and keeps nothing. A row reads only what is kept;
  once a fill kept a picture, the window draws the avatars it shows again in place (`pictures::refresh`). Turning the
  switch off stops the fill before its next request and removes the folder, an answer arriving meanwhile not kept.
  These requests are not Proton's, so the request guard does not count them; `tests/core/avatars.rs` holds them to
  one per address, none with the switch off, none for an unchecked, spam, Proton or new sender, and none for a row.
  Flatpak: network only, which the app has already; the folder is in the app's own cache.
- **A lookalike is judged from the store alone** (`cera_core::senders::lookalike`, DESIGN.md, "Sender pictures",
  rule 3; the reasons in `docs/design/review-lookalikes.md`): a pure function of the domain and the person's known
  domains (contacts' organisations, domains found known, those with Proton's logo), never a list of popular sites, so
  a common word is a target only where the person knows a domain by it, and its rules are kept to prior work's
  (Chromium's lengths and keywords, UTS #39's letters). It never fetches. A sender with no domain check is judged
  from what is kept; a suspect message (for its links) asks Proton whether the person knows the domain only after
  the store found a lookalike, so an ordinary sender costs no request. Letters are read with accents dropped by
  `unicode-normalization` (already in the lock, through `quickpick`), not a table of our own.
- **Addresses written out in a body are made links before the transformer reads it** (`cera_core::linkify`, ported
  from Proton's web app, `third_party/upstream.toml`): `https:` addresses and email addresses in the text, never in
  `a`, `script`, `style`, `code`, `pre`, `textarea` or `noscript`; a bare site name, `http:` and `ftp:` stay text, as
  Proton leaves them. It works on the parsed document's text, never on the HTML as a string, so no address can make
  an attribute or an element. Coming before the transformer, as in the web app, a new link is cleaned of trackers and
  given `noreferrer` with the others, and is judged below as any link is. The matching is the `linkify` crate's, held
  to linkify-it's rules as Proton sets it up; where the two still differ (the crate ends an address at a quote,
  linkify-it takes a pair in) is listed in the module. A plain-text body is made its page here and handed to the
  transformer as HTML ("Using the SDK").
- **Links are judged by the core** (`cera_core::links`): opening a body reads its links and their visible text from
  the cleaned HTML and gives the window a warning for each one not to open without asking, and whether the
  message itself is suspect. The window opens every other link in the person's browser on the click, and refuses
  one whose address the core cannot read (`links::opening`), as nothing can be said of where it goes.
- **Sorting other than by date reads the store:** Proton pages a list by date (or size); the SDK's backward sync
  keeps every message's metadata (All Mail, 200 at a time, `backward_sync_complete` when done), so Cera sorts by
  sender, subject or unread over the account's whole store, with a query of its own, and says how much has come
  while the sync runs.
- **The composer's document is Rust's:** a small model (paragraphs, bold, italic, underline, strikethrough, links,
  lists, inline pictures, the person's own quotes) for what the person writes, which converts to and from HTML in
  the core, written as Proton's web composer (RoosterJS) writes it (`<s>`, a `<blockquote>` with a bar's style).
  The platforms edit it as lines (`composer::lines`): each a paragraph, an item at a depth or a kept block's text,
  quoted to a level, with marked runs; the core groups the lines into blocks again. The platform edits it natively:
  `GtkTextView` with tags on GNOME, `NSTextView` on the Mac. One converter means a message written on either looks
  the same. What the model cannot hold is kept as opaque HTML, verbatim and uneditable as a block: the quoted
  original, a forwarded message, the signature's HTML, and anything in a draft from Proton's web app that the model
  does not know. A draft is never rewritten into something poorer than it was.
  **Not chosen:** an editable web view, as Geary and Proton's web app have. It would make the composer a web page,
  against PRINCIPLES.md, 7.
- **Drafts are saved as one types** through the SDK's drafts, so a crash or a lost connection loses nothing
  (PRINCIPLES.md, 1). **Sending goes through the action queue** (`cera_core::sending`): `OpenDraft::send_now` and
  `schedule` write the composer's fields and queue the save and the send, returning at once with a `Sending`, whose
  outcome the window waits for in the background: Proton holding the message for the undo-send delay (Proton's
  `DelaySendSeconds`, echoed in the send's answer), scheduled, or refused with its reason (the message is a draft
  again). Undo is `OpenAccount::take_back_send` (cancelled in the queue before it leaves, asked of Proton while
  Proton holds it), and a scheduled message's `cancel_scheduled` (to Drafts, only online). Replies, Reply All and
  forwards begin as the SDK's reply drafts (`OpenAccount::reply_draft`), quote and all. **A message sent shows in its
  conversation at once,** open with its text, as in Proton's web app: the SDK lists it in the thread from the moment
  the send is queued (Sending, then Sent) and keeps its body, so the conversation reads both from the store. The
  messages sent from this run are remembered (`sending::flights::Flights::sent_here`, the last 64) and their cards open
  when they arrive; nothing is asked of Proton but the send
  (`a_message_sent_shows_in_its_conversation_with_nothing_more_asked`, `tests/core/guard.rs`). **A message's flight is
  the core's** (`sending::flights`): each message on its way after its composer closed (its ID once queued, a
  scheduled time, Proton's undo-send delay, an Undo asked before it was queued, whether it waits for the network),
  what each word from the queue means for what a window shows (`Flights::heard` gives `Show`: Sending, offline,
  Scheduled, Sent after Proton's delay, Not Sent with Retry where it may help and the draft to open), `follow` (the
  outcome waited for three seconds at a time, the account's standing asked between), Undo's request (`take_back`),
  whether a restart for an update waits (`in_flight`: not for a message waiting for the network, nor one stuck past
  five minutes) and every word said. GNOME draws it as a toast, or a notification with no Mail window open
  (`linux/cera/src/sending.rs`).
- **Files are the SDK's draft attachments** (`OpenDraft::attach`, `attach_picture`, `files`, `detach`, `retry`): the
  SDK copies each into its store and uploads it from the queue, saving the draft first when Proton has none. Cera
  checks Proton's limits itself before anything is copied (`OpenDraft::room_for`, `drafts::room_for`: 25 MB in all,
  pictures counted, 100 files), says why an upload failed in words, refuses a send while a file is on its way or
  failed (`OpenDraft::files_ready`), and takes off a picture the text no longer shows on closing and before a send
  (`detach_pictures_not_in`), so an undo can bring one back until then. A message's own files are read from its body
  (`OpenAccount::message_files`) and decrypted into the SDK's cache on asking (`message_file`). The sender's public
  key is one of the draft's files too, as the SDK attaches it when the account's setting says so: `set_public_key`
  attaches it to one draft or takes it off, `attaches_public_key` says whether the draft carries it, and a From
  change keeps the choice for the new address. Being a file, it is kept with the draft at Proton and goes with the
  send, and it shows as a chip like any file.
- **Proton's extras are the SDK's** (`cera_core::extras`): a password for outside recipients (`OpenDraft::
  set_password`, `remove_password`, `password`) and an expiry (`set_expiry`, `expiry`: Proton's 1 hour, 1 day and 3
  days counted from the send, or a time), kept beside the draft in the store and never at Proton, which keeps neither
  for a draft. Cera keeps them across the draft's opening again, and the composer reads only whether there is a
  password and its hint. Who an expiry reaches is the SDK's report (`expiry_reach`); a send that would miss someone is
  refused until the person has seen them named (`accept_unexpiring`).
- **Recipients are the SDK's checked lists** (`cera_core::recipients`): a composer puts each finished address (or a
  contact group) on the draft at once, the SDK looks it up in the background, once, and Cera reads its states
  (whether mail can go to it, and the privacy lock: how it goes) as one `Protection` per token, the same on GNOME and
  the Mac: a lock for end to end, none for plain, a warning with its reason for a key problem, dimmed while checked,
  an error where mail cannot go. The composer offers the SDK's suggestions for a composer (contacts by Proton address
  and last use, and contact groups), read from the store. What the SDK leaves unsettled is settled here ("Using the
  SDK").
- **An @mention is the core's rule, drawn by each platform** (`cera_core::mentions`, DESIGN.md's composer): which
  text is a mention being typed (`typing`), the people offered and their order (the same completion as the
  recipient fields, read from the store, asking Proton nothing), what a chosen one writes (the name as a link to the
  person's `mailto:`, which the document keeps as any link and the sent HTML carries as `<a href="mailto:...">`),
  what Backspace takes back (`shortened`, a word at a time) and whom the mentions put in To and take out again
  (`Added::follow`: a person the text added leaves To with the last mention of them; one the person put in To
  stays). Adding to To is the one request, the recipient's lookup, as any address typed there. In a plain-text draft
  (D-0093) a chosen person is written as the clean name (`written_plain`, no "@" and no link: a plain message has
  neither), and GNOME's text view marks the name's run with a tag of no look while the composer is open, so To follows
  it and Backspace shortens it by words (`shortened_name`) as in a rich draft; reopened, it is plain words. The card on
  hovering a mention is the person popover (`person_popover::hover_person`), which takes no focus.
- **Escape on an empty composer throws its draft away** (`composer::window::escape`): a window closes, an inline
  reply closes only when it began there with nothing written, and a draft with nothing added is deleted (at Proton
  too when it was saved), so none is left in Drafts.
- **A draft's footer is the person's own** (`composer::proton_footer`, `drafts::footer`): the referral link when the
  person has one, else Proton Mail's home, read from the SDK's store ("Using the SDK"). In a plain-text draft it is
  Proton's desktop words too (the maintainer, 2027-01-01, D-0092): the SDK's plain "Sent from Proton Mail." line is read
  as the same kept footer block (`composer::footer_of_plain`, in `drafts::plain_document`), and a plain message writes
  the block as "Sent with Proton Mail secure email. <link>" (`Document::to_text`), the link in angle brackets as a plain
  mail writes an address; a footer saved so reads back as the block, and one with nothing else written is a message with
  nothing written.
- **The recipients' list matches an address as well as a name** (`recipients::typing::Completion`): the engine folds
  "@" and "." to spaces, so an address typed ("jakob@hviid.phd") folds to the whole name of a contact ("Jakob Hviid,
  PhD") and every address of the contact tied, the first in the list's order highlighted. What is typed as an address
  (an "@" in it) therefore puts the contact address that is it, then those it begins, ahead of the engine's order
  (`Completion::ranked`, tested), for the fields and the @mention list alike; each person's row carries their initials
  and picture (`RecipientRow`, wire protocol 94), read by address (`senders::kept_picture`), for GNOME's and the Mac's
  lists.
- **Search** is Proton's on the server (subjects, senders and recipients, with the tokens as Proton's own fields:
  sender, attachments, dates), over every mailbox or in the place the list showed. The search field's suggestions and
  when Proton is asked are under "Commands, Go To and typed times".
- **Search Message Content** is the SDK's own index (`mail-search`, Proton's foundation search, in the account's
  encrypted store): Cera keeps no index of its own (`cera_core::content_search`; docs/design/caching.md, step 5). It is
  on for every account by default (maintainer, 2026-12-28), given once when the account opens, and the person may
  turn it off per account in Preferences; on, the account's fill downloads every message's body once, newest first,
  at the pace above, as Proton's web app does ("Using the SDK"), and new mail needs nothing more, since the SDK's prefetch of
  each new message stores its body, which queues it for the index. That prefetch runs one job at a time (one worker,
  a queue of ten), so a start after a day away asks for the new mail one after another, newest first: its
  conversation and its body, two requests a mail, the bodies the index needs anyway (maintainer, 2027-01-01:
  kept as Proton's apps do, with no cap: it adds no request and already keeps a pace of one). The fill asks Proton
  for no body the store already holds: it queues the message for the search worker, which reads the body from the
  store, and counts it as indexed (patch 0037; where the SDK asked again for every body the prefetch had stored). The fill starts 30 seconds after the core opens,
  and again when what held it back lifts (`linux/cera/src/content_search.rs`: the network back or not metered, Power
  Saver off); a Pause lasts until Resume or the next start. Off, the index is deleted. The search field asks its sources through
  **one search over them** (`cera_core::searching`, maintainer, 2026-12-28: "searching both is just an abstract above
  them and a pointer to what index the result came from"): per account, a `Part` asks this computer (the content
  index's matches in the place searched, kept to the tokens, `OpenAccount::content_matches`, the store alone) and
  Proton (one page, `OpenAccount::ask_proton`); a `Merged` holds each message once, with its account and where it was
  found (this computer, Proton, or both), newest first or as a list's `Shape` sorts; and a search over several
  accounts is the same layer above them (`searching::search`). It asks Proton no more than the SDK's own search does
  for the same words (`guard.rs`, `SEARCHED_OVER_ACCOUNTS`). Return's list is the same layer kept open
  (`OpenAccount::open_search`, `MergedView::found`): each account's view holds this computer's matches
  (`OpenAccount::found_here`, 250 at most, read again from the store as it changes) and Proton's, paged as the SDK pages
  its search (its search scroller asked for Proton's search alone, patch 0021), each message once, every account's
  rows sorted together newest first, each row with where it was found (`FeedRow::found`), said in its tooltip and to a
  screen reader. It asks Proton's pages alone, no more than the SDK's own search for the same words (`guard.rs`,
  `a_search_listed_asks_no_more_than_the_sdks_own`). The fill at 10,000 messages on the fake Proton: 667 requests (167
  pages of metadata, 500 batches of bodies, by count), an index of 2.1 MB, a rare word found in about 0.5 s and a word
  in every message in about 2 s for fifty, in a debug build (measured when the pages were twenty). **Flatpak impact:**
  none: the requests are Proton's through the sandbox's network, the index sits in the account's store in the app's own
  data folder, and the metered state and Power Saver come from GIO's monitors, which read the network and power
  profile portals inside a sandbox.
- **To Me** (the list's filter) keeps mail where one of the account's own addresses is in To or Cc, a conversation
  where one is among its messages' recipients, each account by its own addresses in a merged list; read from the store
  as every filter Proton's pages lack (`views::shape`). Addresses are compared as Proton compares mailboxes
  (`mail::canonical`).
- **Triage is the core's** (`cera_core::triage`): what a command means for the rows and the place (`meaning`: Archive
  in Archive does nothing, Spam in Spam is Not Spam, Mark as Read and Star turn around as the rows stand, Delete Forever
  only where `commands::DELETES_FOREVER` says), the menu's words for the commands that turn around, which marks take
  rows out of the list shown (`takes_rows_out`), the rows a mark changes and its opposite, the rows grouped by account
  and kind, the requests in order (`mark`, `move_to` and `label` have every account's place or label, made where it
  lacks one, before any row moves, so nothing is half done; `delete`; `hear` Proton's answers for two minutes), the
  row selected once rows leave (`follows`, by Preferences' After Archiving or Deleting; `MAY_LEAVE`, a minute, for a
  message acted on in the pane) and every toast's words. GNOME's window draws the toasts, the dialog and the
  selection (`linux/cera/src/triage.rs`, `message_list.rs`); the Mac's draws the same from the same calls over the
  wire (`remote::commands`). Delete Forever's question is the core's too (`triage::delete_question`): the Mac's menu
  items carry it (`MenuItem::confirm`) and the app asks it before it sends the command; Go To hands Delete Forever to
  the window to ask, never doing it on Enter alone. A row deleted already (a second click, a menu not yet redrawn) is
  left out before the delete, read from the store (`OpenAccount::existing`), so it asks Proton nothing; a message's
  own row, which no list shows, takes its place's kind from the store (`OpenAccount::kind_of`). Counted in
  `tests/core/requests.rs`, `delete_forever_on_the_mac_asks_one_delete_and_again_nothing`.
- **Each row's pending mark** (decided 2026-12-25): a window marks the rows it acted on while it holds their
  `Pending`; the SDK keeps no per-message flag, only its queue's private keys, so the core adds none (reversible: a
  queued action that outlives a restart then shows no mark).
- **Undo is bounded and checked against the store** (review-mail-robustness.md, R12). A window's one Undo is the
  core's `triage::Undos`: the last thirty changes Ctrl+Z can take back (`triage::KEPT`), each with the time it was
  made, dropped after `actions::UNDO_FOR`, ten minutes (`undo_expired`; a send's own entry is not timed), and with an
  account Proton signed out (`Undos::keep_open`). A move or a change of labels carries where it left its rows
  (`actions::TakeBack`: the rows, and the place or the labels), and `OpenAccount::undoable` reads the store (one query
  of plain columns, `labels_held`; no request) and says `NotUndone::Moved`, `Relabelled` or `Deleted`, which the window
  turns into a toast. The SDK takes a move Proton has back as the labels from the time of the move, whatever happened
  since, so without the check a conversation moved to Trash elsewhere would return to the Inbox. Every account's rows
  are checked before any is undone. A mark is set back on the rows `OpenAccount::existing` still finds. The undo of a Snooze (Unsnooze) and of a Block Sender (Unblock) are the same entry kind (`Undo::Again`), timed and
  dropped with the rest, and checked the same way before any request: `OpenAccount::still_in` (the conversations still in
  Snoozed, else Moved or Deleted) and the store's blocked list (still blocked); one request each, as the change was. Tested:
  `a_move_moved_on_since_is_not_undone`, `the_rows_the_store_still_has_are_told`, the verdict's unit tests
  (`actions.rs`), the list's thirty and ten minutes and the toast words (`triage.rs`, `triage/again.rs`); the checks ask Proton nothing (the first test counts the requests).
  Flatpak impact: none.
- **A list Cera sorts or filters is kept, not read again** (the review `docs/design/review-mail-robustness.md`, P5,
  R8). Any shape that is not Proton's pages (`Shape::paged`) is read from the store, and the store's watcher says only
  that the account's messages or conversations changed (it carries no row IDs, and a write to any place wakes it).
  `views::shape::Kept` holds the place's rows shaped and sorted, and a signature for each row of the place: one query
  of plain columns (`place_signatures`, no model built; the row's columns and its labels, hashed). The first read
  builds every row; a later wake reads the signatures (a tenth of the models' cost), finds the rows whose signature
  moved or that left, builds only those from the store, and puts them in their place in the order. The watch is taken
  before the first read, and a wake that comes while a read runs waits in its channel, so a read always follows the
  last write. The list shows what the store holds: a page of Proton's fetched before an action and saved after it
  keeps the action's change (patch 0022, "Using the SDK"). A wake that moved nothing the list shows (a write to
  another place, the common case) gives the window no change at all, so nothing is diffed twice; more than 500 rows
  moved at once reads the place whole, as patching so many is no cheaper. A request to Proton is never made. Measured
  with 20 000 fake messages in the inbox (`a_large_mailbox_is_measured`, run with
  `CERA_SCALE=20000 cargo test --test core measured -- --ignored --nocapture`): the first read 1.05 s (it was 1.04 s);
  each wake after it 0.11 to 0.14 s at most where it was 1.0 s of models, and a write to another place now gives no
  change (before: a re-read and a 20 000-row diff, 1.25 s). Tested: `a_write_in_another_place_leaves_a_stored_list_alone`
  and `a_row_that_changed_is_read_alone_and_put_in_its_place` (`tests/core/scale.rs`, counting rows built through
  `PlaceView::stored_cost`). Not done: the window's list store still holds every row (paging it, the review's second
  half, is a window change), and a change gives the rows whole, which the window diffs (15 ms at 20 000). Flatpak
  impact: none.

## Calendar

The public SDK can only answer invitations. Cera's `cera-calendar` builds the rest on the SDK's session and its
calendar pieces (`mail-calendar-api-v1`, `mail-crypto-calendar`, `mail-ical`), porting behaviour from Proton's web
calendar (WebClients, GPL-3.0, compatible with Cera's AGPL).

- **A store per account, in the account's own store:** Cera's tables beside the SDK's (so encrypted with the mail,
  gone with the account) hold the events of the ranges the views asked for, in Proton's form with their parts still
  sealed, opened when a view reads them, as the web calendar keeps them; the ranges fetched; each calendar's place in
  its change log; each calendar's bootstrap (its keys still locked), fetched again only when the change log brings
  `CalendarKeys`, Proton refuses a change, or its keys no longer open, as the web calendar keeps it. A change in the log carries an event's times without its parts, so the event is fetched again by
  itself when a view reads it. Cera's own changes are kept from Proton's answer, which holds the event as Proton
  keeps it. A watch on the kept events tells a window to read its range again (once a burst of rings is quiet, DESIGN.md, "One read per change"), and a window reads nothing more after a change of its own, whose writes ring it. A change goes into the store
  before Proton answers (`edit::ahead`): a new event under an ID of Cera's own (`cera-pending-…`) until Proton
  gives it one, Proton's answer taking its place and a refusal putting back what was there. Every change goes so,
  one with invitees too: the store has it first, then the invitees' mails go, then the change, and mails refused put
  back what was there with no change sent; an answer is written into the store's copy of the invitation before
  Proton is asked, and put back if refused (DESIGN.md, "Changes show at once"). The same writes as before, shown
  earlier, which `tests/core/guard.rs` holds ("at once"). While Proton is asked the event is marked in the store's
  `cera_calendar_sending` (`EventOccurrence::sending`, the window's watch following it), counted per event so two
  changes at once keep it until both are answered; each row carries this run of Cera's token, so a mark left by a
  run that stopped mid-change is never read and goes at the next one's first mark. Offline, an event made,
  changed or deleted by itself waits in the calendar's outbox, sealed, and goes first at the next change or poll,
  in order (the last change wins, as at Proton); a change to an event still waiting is folded into the one that
  makes it, and an ID of Cera's own is read as Proton's once Proton made the event. One Proton refuses once back
  is undone and kept for a window to tell once (`refused_calendar_changes`); an event changed or deleted that way is
  also marked with Proton's reason (`EventOccurrence::refused`, the store's `cera_calendar_refused`, which the
  window's watch follows) until the person dismisses it (`dismiss_refusal`, no request) or Proton takes a later
  change to it. A change that needs Proton
  (attendees, other occurrences) is refused offline. An event to change is read from the store when it is kept
  whole, as the web calendar reads its cache.
- **A change that tells people waits, in Cera** (`calendar::telling`; DESIGN.md, "Telling people, with Undo"): an
  invitation, an update, a cancellation, an answer, Remove from Calendar and a series deleted whole are held in memory
  for the account's Undo Send delay (`DelaySendSeconds` in the store's mail settings, at least 5 s), before anything of
  them goes to Proton, and then go exactly as they went before the wait existed (`OpenAccount::hold`, `after_hold`).
  Proton's own Undo Send was not used: it holds a message, but a change to an event is a write and its mails together,
  and holding only the mails would write the event first, which an Undo would then have to write back, a second change
  Proton and the invitees' devices would see. The wait is kept in memory only (maintainer, 2027-01-01): a crash
  inside it, 5 to 20 seconds, loses the change before anything reached Proton, so nothing is half done and the
  event shows as it was when Cera starts again; keeping it on disk would add a recovery at every start for a rare
  case. The toast lasts the account's delay, whatever it is. Meanwhile `occurrences_as` lays each waiting change over what the store
  holds (`Shown`: the event's words and times, gone, the answer, a new event under `cera-held-…`), and the event is
  marked in `cera_calendar_sending` so the windows' watch rings, as for a change on its way. Undo inside the wait
  (`undo_hold`) ends it with no request, and takes the mark off; a second hold of the same event (an answer given
  again) ends the first unsent. A second change to the same event sends the waiting one first (`asking`, through
  `settle_held`), so it is made on what Proton has; a read only to show the event (`read_target`, a card or pane open
  on it, which reads again as the change waits) has the waiting change laid over it and sends nothing, so it never
  takes Undo away (found on the VM, 2026-12-30). The change being sent is never waited for by its own reads (a
  task-local). Quitting sends what waits (`send_held_before_quit`, up to 15 s on GNOME's shutdown); a crash loses a
  change still waiting, which never reached Proton, so nothing is ever half done. Each platform's window keeps the
  toast and Undo; the words (`told_in`, `put_back`, `answer_taken_back`, `not_sent`) and which occurrences a series
  asks about (`occurrences_for`, `series_question`) are the core's. **Requests:** a change undone asks nothing, one
  sent asks what it asked before; both in `tests/core/guard.rs` ("held"). Flatpak impact: none (memory only).
- **Its own event loop:** the SDK's loop polls core, mail and contacts only. Proton's web calendar polls each
  calendar's own events (`calendar/v1/{id}/modelevents/{event id}`), so `cera-calendar` does the same: the calendars
  shown at the base interval (never sooner than Proton's `EventLoopInterval` flag, which the web app's calendar
  loops follow too; `PollPlan::follow`), the others less often, all slower in the background (PRINCIPLES.md, 12 and
  13). With a
  handful of calendars per account that is a handful of requests per tick.
- **Behind an interface of its own:** Proton has a full calendar core in Rust that its mirror leaves out (about 30
  crates). If it is ever published, `cera-calendar` can be replaced by it without the apps noticing.
- **Search reads the store and asks nothing** (`OpenAccount::loaded_occurrences`, `cera_calendar::search`): the
  occurrences starting inside the ranges already fetched (the store's `covered` ranges joined; for a calendar filled
  whole, the span of every event it holds, so an event the change log brought past the range filled is searched too),
  read as a period is but with no fetch (an event kept only by its times is left out until a view reads it), filtered
  in the window by title, place and notes. It also says how much of the shown calendars the store holds
  (`OpenAccount::calendars_filled`, `Filled::says`): every event once all are whole, how many of how many events
  while a fill runs. Proton cannot search events on its server: they are sealed, the listing takes only a range
  (`calendar/v1/{id}/events` with `Start`, `End`, `Timezone`, `Type`), and Proton's web calendar searches by indexing
  every event on the computer (WebClients' encrypted search), which Cera does too, once, in "Filled whole" below. A
  search of the loaded weeks is tested to send nothing (`tests/core/guard.rs`). Flatpak impact: none.
- **Fetched by range, not mirrored:** the weeks around what is shown, kept as a cache, and the next weeks of every
  calendar for reminders.
- **Recurrence and time zones from the SDK:** its iCal crate expands the rule (RRULE) and its `ical-tz` has Proton's
  zones. A second implementation would drift from Proton's. A weekly meeting moved once, or across a change to summer
  time, is then the same on both platforms and in Proton's own apps. Around the rule, `cera_calendar::recurrence`
  ports the web calendar's rules: EXDATE, COUNT=0, each occurrence's length and the zone it ends in, which
  occurrences touch a range, an override's RECURRENCE-ID leaving out the occurrence it replaces. It differs from the
  web calendar only where that one is wrong by RFC 5545: EXDATE and RECURRENCE-ID match by moment rather than by wall
  time with the zone dropped (the same for every event Proton writes), floating times are read in the person's zone
  rather than as UTC, and DTSTART always counts as the first occurrence, as in ICAL.js, where the SDK drops it if the
  rule never matches. A range is found by fast-forwarding the rule, except with COUNT, which is walked from the start.
- **The layout is computed in the core:** overlapping events placed for a day or week (side by side when they start
  together, a later one over an earlier one, indented, each counted as tall as it is drawn at the zoom shown:
  `cera_calendar::layout::stack`, Cera's own where Proton's web calendar splits a group's columns, since that leaves
  the longest events a sliver), the month's weeks (`cera_calendar::view::lay_out_month`: all-day and several-day events as bars, timed events as dot rows below them,
  what does not fit counted in the day's last row, the sizes the platform's own), all-day rows, the agenda's fold at today. Each block comes as fractions of
  the day's width, its depth and where the first event over it starts; the rules for a tile's lines, an ended
  event's fill, Soft's colour (lifted in the dark so Proton's darkest blues keep 3:1: `cera_core::colours::Soft`) and the hour the grid opens on are the core's too (`cera_core::calendar_zoom`, `cera_core::colours`),
  each platform measuring only its own font. The platform draws the rectangles it is given and handles the pointer. The week
  and month views are custom drawing on both platforms; no toolkit has them. Being custom, they are made accessible
  on purpose: each event is an accessible element with its title, time and calendar, in reading order, and the views
  work from the keyboard alone (GTK's accessible API, AppKit's accessibility elements).
- **Writing an event** is the web calendar's one request (`calendar/v1/{id}/events/sync`): the event split into the
  parts Proton keeps (the times and rule signed in the clear for Proton's server, the title, place and description
  encrypted with the event's session key, the calendar's status signed), each a calendar of its own, signed with the
  member's address key; the session key goes to Proton once, encrypted to the calendar's key, and a change reuses
  it. Zones are named by TZID alone, as the web calendar writes them (`cera_core::calendar::edit`).
- **Proton Meet links** (`cera_core::calendar::meet`, `cera_calendar::conference`), ported from the web calendar
  and Meet (WebClients' `packages/meet`, `packages/calendar-video-conferencing`), which Proton's SDK has none of. A
  link is two requests, as the web calendar's: Proton's signed SRP modulus (`GET core/v4/auth/modulus`) and the meeting
  (`POST meet/v1/meetings`). Cera makes a password of twelve letters and digits, which only the link holds (after
  `#pwd-`); a new AES-256 session key sealed with the password's bcrypt hash and a new salt, so whoever holds the link
  opens the meeting; the meeting's name sealed with a key derived from the session key; the password sealed to the
  person's primary user key and signed in Meet's context, so their own apps can show the link again; and an SRP
  verifier of the password, by which a guest proves they hold the link. The person's first address that sends makes
  the meeting, the calendar's address hosts it. The event keeps the link as the web calendar writes it: its ID
  (`X-PM-CONFERENCE-ID;X-PM-PROVIDER=2`) in the signed part, the link (`X-PM-CONFERENCE-URL;X-PM-HOST`) in the
  encrypted part, and a block in the notes ("Join Proton Meet: …") for apps that read only those, taken out of the
  notes as they are read. A change to the event carries the link along, a copy leaves it out (a meeting is one
  event's), and a link added or removed mails invitees an update; the invitation's `invite.ics` carries it. The
  meeting's name follows the event's title, sent with the event's change (`VideoConferencingData.MeetEncryptedTitle`).
  Proton's Add Proton Meet Links Automatically (`AutoAddConferenceLink`, Provider 2) asks for a link when an event is
  given its first invitees and has no video link (`shouldAutoAddMeetingLink`); Cera makes it as such a change is
  sent, after the question that asks before anyone is invited and says the link, never as a person is typed in, so a
  question cancelled leaves no meeting at Proton (maintainer, 2026-12-27).
- **Where a Meet link goes** (`cera_core::meet`; DESIGN.md, "Proton Meet in Cera"): one route in the core decides for
  every Meet link Cera opens (`meet::route`). Its inputs are the link, Cera's own setting (`Preferences::meet_links`,
  Open Meet Links In: the browser by default, Cera marked Beta, or Proton's Meet app; an earlier `meetInCera` that
  was on is read as Cera) and what the platform offers (`meet::Offered`: Cera's window where it is built, the Meet
  app the system says opens `proton-meet:`, Cera left out), so routing asks Proton nothing (`tests/core/requests.rs`,
  `open_meet_links_in_and_its_route_ask_nothing`). A choice not offered goes to the browser. A `proton-meet:` link
  (`proton-meet://meet.proton.me/join/…#pwd-…`) is read as the same meeting: opened in the browser as Meet's own
  `https` address, given to Meet's app as its `proton-meet:` address (`Link::app_address`). The Mac's apps ask the
  route over the wire for a link outside a message's body (`ToCore::Link`, an event's Join, Go To's Join Meeting) and
  get `LinkOpening::Open`, or `LinkOpening::OpenWith` with the app to open it with (wire protocol 66); a link in a
  body that opens at once goes by it inside the core (`remote::conversation`); the core process's own links (the menu
  bar item's Join, a reminder's Join, `proton-meet:` from outside, which the core process's Info.plist registers) go
  by it in the bridge (`CoreProcess::link_route`, the Meet app found by the platform's `meet_app`, NSWorkspace's
  apps for the scheme). GNOME's windows call it before `gtk::UriLauncher` (`linux/cera/src/meeting.rs`, `body_view`):
  Cera opens the meeting in its window, the Meet app is found among GIO's apps for `x-scheme-handler/proton-meet`
  and launched with the link, and `proton-meet:` from outside (the launcher's MimeType) comes in as a launch and
  goes the same way (`outside::Launch::meeting`). A meeting's password is in the link's fragment, so a `meet::Link`
  or a route is never logged with it. Flatpak impact: the Meet app is not offered in the sandbox, where GIO sees none;
  the Flatpak's exported launcher carries the scheme.
  Removing a link takes it out of the event and asks Proton nothing more, as the web calendar; Proton deletes the
  meeting itself (seen on the lab accounts, 2026-12-27). The password is never written to a log: a conference's
  `Debug` hides it, and the link shown leaves it out. Checked on a lab account with `cera-dev meet-check` (made, read
  by its link, opened with the password, a guest's SRP proof taken, an event made with it a month ahead and read back,
  the link removed, all deleted after). Flatpak impact: none (two more HTTPS paths on Proton's API, nothing kept on
  disk, no permission).
- **Booking pages** (`cera_core::booking`), ported from the web calendar (WebClients' `packages/calendar/bookings`,
  `api/calendarBookings.ts`, and the containers of `applications/calendar`), which Proton's SDK has none of. Proton
  lists an account's pages (`GET calendar/v1/booking`), gives one with its slots (`GET calendar/v1/booking/{ID}`), and
  makes, changes and deletes them (`POST`, `PUT`, `DELETE`). A page is a secret of 32 random bytes that only its link
  holds (`https://calendar.proton.me/bookings#` and the secret in base64url): its `BookingUID` is the secret's
  HKDF-SHA256 (`bookings.booking_id`), and the password its words are sealed with the secret's HKDF with the page's
  salt and its calendar's ID, so a guest with the link opens them and Proton cannot. The words (title, description,
  place, whether each booking gets a Proton Meet link) are sealed with that password and signed by the person's
  primary address key in `bookings.content.{uid}`; the secret is sealed to the same key and signed in
  `bookings.secret.{calendarID}`, so the person's own apps rebuild the link; the calendar's primary key's
  fingerprints are signed in `bookings.calendarKey.{uid}`, and each slot (a start, an end, a zone, weekly or once) in
  `bookings.slot.{uid}`, so a guest's app can tell a page Proton did not change. Everything is the SDK's crypto (its
  OpenPGP, its keys, `proton_crypto_subtle::hkdf`); Cera writes none of its own. A page whose signatures do not hold
  is still listed, marked, and its secret sent back as it was read unless saving signs it again. A page's times are
  cut into slots of its length, at most 200 (`MAX_BOOKING_SLOTS`), as the web calendar cuts them. The list is kept
  five minutes per account, Proton's refusal too, and updated by what Cera makes, changes and deletes; the composer
  asks nothing on a plan without booking pages (`composer_booking_pages`). Whether a plan may make one at all is
  the web calendar's first rule (a paid Mail or Meet plan), read from the user Cera holds, so Proton is asked nothing.
  The Calendar app's pages (`cera_core::booking_form`, `remote::booking_sheet`, protocol 32) are the core's too: the
  words, the checks, the weekly times and their quarters of an hour, the sidebar's rows (the sidebar reads the list kept
  with the calendars, one `GET calendar/v1/booking` per account, then what each change updates) and the dialog as a
  form the core holds (`Form`, sent as a generic `CalendarSheet` whose fields may be `switch` and `times`); GNOME's
  dialog reads the same helpers. Each act asks Proton what GNOME's dialog asks (`tests/core/guard.rs`, "a booking
  page ... from the Calendar app"); Copy Booking Link and opening the dialog ask nothing.
  The sidebar's read runs on a task of its own, so a view closed while it is on its way leaves the list kept and the
  next view asks nothing (a view that came and went asked again each time, which the budgets caught).
  How many (one on Mail Plus, Unlimited, Duo and Family; 25 on business and Meet plans) the web calendar tells by the
  organisation's plan, which Cera does not fetch: it offers up to 25, and a page past a plan's one is Proton's to
  refuse, its words shown with the dialog kept open so nothing typed is lost. An event booked through a page carries `X-PM-BOOKINGUID` in its parts (`booking::booked_uid`), which
  `EventOccurrence::booked` holds for the views' mark. The shapes of the list are recorded from lab account A
  (`tests/contract/calendar-booking.json`, an empty list on a free plan); a page's are written from WebClients' types
  until a paid account records them. Flatpak impact: none (more HTTPS paths on Proton's API and the clipboard, nothing
  kept on disk, no permission).
- **Invitations:** an invitation or an event reminder in a message is read through the SDK's RSVP support
  (`cera_core::invitations`): found from the message's headers (Proton's reminder mails) or its `invite.ics`, its
  event looked up in the person's calendars, and answered as the SDK answers it, written into the event and mailed
  to the organizer. A window reads a message for the calendar through `OpenAccount::in_message`, afresh when the
  conversation opens and from what it read then when the body is shown again (the invitation, an attendee's answer,
  or nothing, kept for the run with the answer the card gave). The SDK answers only an event already in a calendar, which Proton puts there for an invitation
  between Proton addresses when the person's setting lets it. An event with attendees is its organizer's, kept as
  the web calendar keeps one (`cera_core::calendar::edit`, `invite`): made first alone, so Proton gives it its shared
  ID, then the invitation mailed (`METHOD:REQUEST`, with the shared ID and session key Proton's apps take it in by),
  then the attendees added, each with a token (the SHA-1 of the UID and their canonical address), encrypted apart
  with the event's session key, which is also sealed to each Proton attendee's key so Proton puts the event in their
  calendars. A change mails an update to those still invited when what the invitation says changed, the invitation
  to those added and a cancellation to those taken off; a new time asks everyone again; deleting mails a
  cancellation first. The mails go through the SDK's direct send (`send_ics`, patch 0012), one lookup of each
  attendee's keys serving the mail and the session key. Proton applies a Proton attendee's answer to the
  organizer's event itself; an outside attendee's (`METHOD:REPLY`) the organizer's client applies when the mail is
  opened, as the web mail app does (`apply_reply`, `reply`): the answer put on their attendee at Proton with the
  reply's DTSTAMP, unless the event holds a later one, the reply is to another version (SEQUENCE) or to one
  occurrence, or it came from a Proton account.
- **Answering from the calendar** (`calendar/edit/answer.rs`, `OpenAccount::answer_event`): the popover, an event's
  "›" list and the Invitations row answer the event in the person's calendar as the SDK answers one from its message:
  the SDK's invitation is built from the event in the store (its UID, the event standing in for the `invite.ics`),
  fetched as from a message, and answered by the SDK (the attendee's answer and its time at Proton, the event's
  reminders turned on or off as the answer asks, single edits brought along, the key packet upgraded), the answer
  mailed to the organizer from the calendar's address, a new message "Re: Invitation for an event …" as the web
  calendar sends one from the calendar. An answer the event holds asks nothing; the event is read again into the store
  afterwards. A note with the answer (`answer_event_noted`, Reply with a Note) waits with the answer it goes
  with (the window's `answers::answer_telling_noted`, the same hold and Undo) and goes in the answer's own request, as
  the web calendar sends one: the attendee's `Comment`, sealed with the event's session key and signed by the address
  under the critical context `calendar.rsvp.comment.{UID}` (Type 1), and in the reply mailed to the organizer, in its
  body and as the ics's `COMMENT` (SDK patch 0028); an answer given already is sent again when a note goes with it.
- **The invitee's own copy** (`calendar/edit/own_copy.rs`, DESIGN.md, "An invitation is yours"): what the organiser
  wrote is theirs, the copy in the person's calendar the person's. `OwnCopy` is read from the store alone
  (`OpenAccount::own_copy`): what an update changed, from the copy the store held before it, and each attendee's note
  (a sealed one opened with the event's session key, a Type 0 one in clear), keyed by their address. Proton gives the
  notes where the web calendar reads them, `AttendeesInfo.Attendees[].Comment`, not in the event's top-level
  `Attendees` the SDK reads (found on the VM, 2026-12-31); the organiser's pane reads them the same way. The store keeps
  that earlier copy (`cera_calendar_was`) when an invitation's organiser parts (its times, its shared parts) change
  under it, from a range read, a single event read or the change log's times, and lets it go once the person answers
  (in the calendar or on Mail's card) or Proton's copy says again what it said; someone else's answer changes neither
  part, so it keeps nothing. The notes are shown unverified: verifying each would ask Proton for every attendee's
  keys each time a card opens, and a note is the attendee's word beside their answer, which Proton keeps unsigned too.
  The person's reminders (`set_own_reminders`, `set_copy_reminders` with Undo) go to the copy's personal part
  (`PUT …/personal`), with a `PUT …/upgrade` first where the copy is still sealed to the address (an invitation Proton
  added by itself), as the web calendar's `getUpdatePersonalPartActions` does: shown at once, marked while Proton is
  asked, put back if it refuses, the copy read again after (two requests, `guard.rs`,
  `an_invitations_own_copy_keeps_to_its_budget`). Moved to another calendar (`move_event`, which sees the copy is not
  the organiser's), it is made there from the same event, its session key sealed to the new calendar's key, its own
  calendar part signed by the person, without the organiser's or the attendees' parts (an attendee may not send them),
  Proton told where it came from (`SourceCalendarID`, `SharedEventID`, `IsOrganizer: 0`); then deleted from the first
  as moved (`DeletionReason: 1`), two requests as the organiser's move; dragged onto another calendar's row on the Mac
  (`remote::calendar_edit::onto_calendar`, `drag::event_onto`'s `own_copy`) it is those two requests and nothing read,
  hovering asks none (`tests/core/requests.rs`, "an invitation's own copy dragged onto another calendar"). A cancelled
  copy goes with no question and no mail (`remove_cancelled_copy`). The Mac's Invitations row carries the organiser's
  own contact picture (`InvitationRow::picture`, wire protocol 73), read from the store of the invitation's account and
  then the others' in their order (`contact_photo`: the first account with a contact for the address decides), never
  fetched.
- **Mail's invitation card, from the store** (`OpenAccount::invitation_own_copy`, `invitation_card::card`): the card is
  drawn first from what the message holds and then again with the person's own copy of the event (`listed_calendars`
  and `own_copy`: what an update changed since the copy they last had, and the note Proton holds for them), read from
  the store with no request, for GNOME and the Mac through the same `In`. **Reply with a Note** is one write, as the
  Calendar window's is (`answer_invitation_noted`, through `answer_event_noted`; with no note the answer is the write
  it always was); the card holds it for the Undo Send delay first. A row of the Invitations list says what it overlaps
  (`OpenAccount::clashes_of`, the store of the row's own account: the same meeting in two accounts is not counted
  once), and an invitation's notice and its list row in Mail name the answer from the attendee's answer in the store
  (`invite_names`), renamed by the window a second after the calendar store changes; none of it asks Proton.
- **Meeting links** (`cera_calendar::links`): a link is a meeting where it is the event's conference, a known service's
  in the place or the notes (strict path forms for free text, looser host-based ones for a conference), or a place that
  is only an explicit link. The service is named, the host for one Cera does not know ("Meeting on example.org"), never
  the whole link; its mark is a symbolic icon Cera draws (`linux/packaging/icons/draw_meetings.py`), named by the core
  (`links::MARKS`, tested against GNOME's table) and drawn by each platform. Only a known service's Join is prominent.
  Proton's automatic Meet link is added by the same rule as before (`links::known_link`: a known service's link).
- **Invitations waiting** (`OpenAccount::waiting_invitations`): the occurrences of the person's own calendars (shown
  or not) they are invited to and have not answered, not cancelled and not over, each event once, read from the store
  over whole days half a year ahead (`INVITATIONS_AHEAD_DAYS`; three of Proton's ranges per calendar the first time,
  followed from the change log after).
- **What a change mails** (`changes::mailing`): the window works out, from the event before and after, how many are
  sent the invitation, the update and a cancellation, as `edit::invite` sends them, and the question asks exactly that.
- **The invitation's message** (`OpenAccount::invitation_message`, Show Invitation in Mail): the mail on this computer
  with one of Proton's invitation or update subjects from the organizer, newest first, each read as an invitation until
  one is for the event's UID.
- **Between mail and events** (`calendar/messages.rs`): New Event from Message… reads the message from the store
  (`OpenAccount::event_from_message`: the subject without its reply and forward prefixes, the sender, To and Cc less
  the account's own addresses, never Bcc) and fills the new event's card; the event is made only by its Add, through the same
  create as any other, so it costs what a create costs (tested: 8 requests either way, the read 0). The link back is
  a plain line in the notes with the message's Message-ID (`message_line`), not a hidden property, so Proton's web
  calendar shows it and the person can read or remove it; Show Message finds the newest message held with that ID
  (`message_named_in`) and asks Proton nothing. Email Attendees… gives the organiser and attendees less the person's
  own addresses (`attendees_to_email`), from the store, and the composer saves its draft as any new message does.
  Each path has a budget in `tests/core/guard.rs`.
- **Calendars made** as the web calendar makes them (`cera_core::calendar`, `setup`): the calendar for one of the
  person's addresses, then its key given to Proton apart (a new key locked with a random passphrase, the passphrase
  signed with the address's key and encrypted to it). A person with none gets their first as the web calendar makes
  it on its first visit. Deleting one is a password-scoped action at Proton, which Cera cannot take yet.
- **Reminders** come from Proton's server, which works out when each fires (`calendar/v1/{id}/alarms` and the alarm
  changes in a calendar's events), as the web calendar uses them. The core keeps them for every account, works out
  the start of the occurrence each is for (`cera_calendar::alarms`), drops one missed by more than a minute (asleep,
  not running; one the store got only after its time while Cera looked is posted when it comes, its event not begun),
  and the running app posts them. Keeping them (`keep_reminders`, which fetches) and reading them (`kept_reminders`, which
  never does) are apart; a fetch keeps the alarms of the day before, so a reminder shown is not taken away by it.
  Turning reminders on offers Open at Login, since a closed app posts nothing. On the Mac, reminders for the next 24
  hours are also handed to `UNUserNotificationCenter` ahead of time, so they fire if Cera has quit; the short horizon
  limits how long a reminder for an event cancelled while Cera was closed can linger (PRINCIPLES.md, 2), and Cera
  withdraws such ones as soon as it runs. On Linux nothing fires while Cera is not running.
- **Subscribed calendars** (iCal URLs that Proton fetches) are shown read-only, as Proton has them. New calendars,
  subscriptions and holiday calendars are added as the web calendar adds them (`calendar::adding`, "Using the SDK").
- **Sharing** (`calendar::sharing`): one's own calendar shared with Proton users and by link as the web calendar
  shares it, read afresh each time Share… opens, never kept, so it is never stale; a paid Mail plan only.
- **A window's changes** (`calendar::changes`): the window names an event as a view shows it (`Target`: its calendar,
  its ID, and an occurrence's moment for one that repeats), reads what it says, changes the fields and gives them
  back; the core makes the change (`make`, `change`, `move_to`, `remove`) and answers with the `Undo` that puts it
  back: an event made is deleted, a change written back, a deleted event made again (one with no invitees), an
  occurrence deleted alone put back without its EXDATE and with its single edit made again (`restore_occurrence`);
  a change to following occurrences, or a series deleted from one on, joined back (`rejoin`, `Undo::Rejoin`: the
  series' rule and the single edits from the cut on are kept by the split, so Undo deletes the new series, gives the
  series its rule again and makes those edits again, in one request, nothing read from Proton first); a series
  deleted whole, or one with attendees, has none. A repeating event with attendees changes and goes as a whole (the core refuses one occurrence of it): its
  series moved as far as the occurrence was, as the web calendar's `updateAllRecurrence`. What a change asks first is
  the core's (`question`: which occurrences, offered as the web calendar offers them, and the invitees told, both
  in one alert), and so is what the window's gestures mean in time (`cera_calendar::editing`: a drag across empty
  time, a double click, a move or resize snapped to quarters of an hour, a nudge by the keys, each end of an event
  keeping its own zone; a typed time; Repeat's choices named for the start as the web calendar's menu names them (`Preset`), and Custom… as its
  custom frequency form reads, writes and moves a rule, `cera_calendar::custom`, within Proton's limits; a week's
  number). A
  copy (a copy-drag, Duplicate, Paste) is a single event with no one invited (`copied`), so making it mails no one.
  New events go to Proton's default calendar where the person may write to it, else the first of their own
  (`default_calendar`). The GNOME window makes its changes one at a time, each read after the last is written, so two
  quick ones (a title, then a place) never cross on their way to Proton, and a burst of key moves goes as one.
  **Flatpak impact:** none: the requests go through the session the SDK holds (answering, inviting and the mails
  they send too), and Show and Hide Calendars on Every Device and Show Declined Events sit in `settings.json` with
  Cera's other settings.
- **Calendar Settings:** a calendar's own settings (`calendar/own_settings.rs`), the web calendar's "Edit calendar" and
  "Default event settings": every member's own, written through their member (`PUT calendar/v1/{id}/members/{member
  id}`) and their settings of the calendar (`PUT calendar/v1/{id}/settings`) whatever the calendar's kind and their
  access to its events, as `updateCalendar` writes them. Which a kind offers is the web calendar's
  (`CalendarInfo::changeable`: all for one's own; all but the length of new events for a shared calendar or a
  subscription; the colour and the all-day notifications for a holiday calendar), and a change to one it does not
  offer is refused unsent (tested with the budget, `guard.rs`). One lock per account
  serialises them with the other settings; the list of calendars kept by the core is updated from the write, so a
  window reading it again asks nothing. **Flatpak impact:** none (the requests go through the SDK's session).
  "Show others when I'm busy" (`MakesUserBusy` in the calendar's settings) is offered, for every kind as the web
  offers it, only where the plan has busy slots; on a plan without them a change to it is refused unsent.
- **The plan's entitlements** (`entitlements.rs`): whether the account's plan offers busy slots, read as the web
  calendar's `useBusySlotsAvailable` does (the features `multi-user` and `flags-inbox`, a quantity above 0). A free
  user (the SDK's `has_paid_mail_plan()` false) asks nothing; otherwise one `GET core/v5/entitlements` when a window
  first needs the answer, kept in the store (`cera_entitlements`) with the user's `Subscribed` and `Role`, so it is
  asked again only when the plan changes. The Mac's Calendar Settings sheet is such a need: it reads the plan once as
  it opens where none is kept (`busy_slots_offered`), so "Show others when I'm busy" shows on the first open (D-0083,
  which took the sheet's guard from 2 to 3; the flow moved from `guard.rs` to an exact count in `requests.rs`,
  `the_macs_calendar_settings_read_the_plan_once_as_they_open`: the bootstrap and the entitlements the first time,
  nothing again or for a Save that changes nothing, and one `PUT calendar/v1/{id}/members/{id}` for a new name). The organisation's list is read where there is one, else the user's own:
  the web decides from the subscription and the plan catalogue, which would be two requests more for the same
  answer. A failed read waits ten minutes before the next need asks again. **Flatpak impact:** none.
- **Busy Times** (`calendar/busy.rs`, the drawing's rules in `cera_calendar::busy`): the busy slots of the people
  invited to an event being made or edited, as the web's `busySlotsSlice` asks them: `GET
  calendar/v1/{email}/busy-schedule` in its four kinds (part-day and all-day, inside the range and before it), for
  the days the calendar shows. They are asked only when the person goes to the event's people in Day or Week and the
  plan has busy slots, never on a store change or in the background; one person at a time, stopping at ten whose
  times are shown (the web draws ten); each answer is kept for fifteen minutes for its person and range, so going
  back to a week asks nothing. An address that cannot go in a path is not asked about (the table above). The Mac asks
  through `CalendarRequest::Busy` (an event's invitees) and `BusyNew` (the new event card's people, once
  `NewCard::people_settled`), answered by `calendar_busy::people`: each person's lines, their row's words and their colour
  (`cera_calendar::busy::colours` over the account's calendars' colours, the first ten whose times Proton can give), the
  same requests as GNOME's and only when the person opens the Busy Times line or a person's page.
  **Find a Time** (W25P2, wire protocol 84) is a pure function of what is held: `cera_calendar::busy::find_a_time` over
  each invitee's slots and whether Proton could give them, the event's length, the days shown and the working hours
  (`Preferences::day_starts` and `day_ends`); `cera_core::calendar_busy::find` makes the line from the read times and
  the GNOME window and the Mac's popover show it (`CalendarAnswer::Busy { find }`, `FindTime`, for an event with people,
  the length from the times held for it, `Edits::times_held`). It asks nothing: the same read that gives the list
  gives the line (`tests/core/requests.rs`). **Flatpak impact:** none.
- **Calendar settings in Preferences:** the calendar's `user-settings` (`CalendarSetting`: Show Week Numbers, Default
  Calendar, the secondary zone (which an account that never chose one has as `null`) and its toggle, Add Invitations Automatically, Add Proton Meet Links Automatically) are
  read once and kept as the list is, each change one request and none for a value the account has already
  (`set_calendar_setting`), Week Starts On the account's `UserSettings` (`set_week_start`); `ProtonSettings` carries
  them all so Preferences read the account once. Days per Week, Day Starts and Day Ends are Cera's own
  (`cera_core::preferences`, `settings.json`), checked on reading (a week of 5 or 7 days, a day that starts before it
  ends), never Proton's: its `WeekLength` is the web calendar's. Preferences also asks for the account's list of
  calendars (kept for the window), to offer Default Calendar's choices. **Flatpak impact:** none (`settings.json` sits
  in the data folder with Cera's other settings).
- **What a window reads:** `OpenAccount::calendars` (each calendar's kind, Mine, Shared, Subscribed or Holidays, as
  the web calendar's `calendarTaxonomy.ts` tells them apart, whether the web calendar shows it, and whether the person
  may write to it, as `getIsCalendarWritable` says), kept five minutes for every window; the person's calendar
  settings at Proton (`calendar_settings`: Show Week Numbers and the default calendar, `calendar/v1/user-settings`),
  kept as the list is; `OpenAccount::period`, the occurrences of the calendars shown from the store, each with its
  organizer, its attendees and their answers, the person's own answer when invited (found by the calendar's address
  among the attendees of an event Proton says they do not organize), its meeting link (`cera_calendar::links`) and
  whether a change to it waits offline. `cera_calendar::view` turns them into what a view draws in the person's zone:
  the period and its title, the time grid's blocks, the all-day row's and the month's bars with their "3 more", the
  agenda's days, the mini month's dots, each week's number, and Year's twelve months with each day's count of events and
  its shade (`year_months`, `day_counts`, `heat`). Year is `period` over the year's days, read from the store like any
  other period: its first look asks Proton for the parts of 62 days the store lacks (a request-budget test,
  `tests/core/guard.rs`), and no later look of the year, a month or a week in it asks more. Which calendars show is kept on this computer per account
  and calendar (`calendar::shown`), a calendar not yet chosen starting as Proton's `Display`, unless the person keeps
  the checks in step with Proton (Cera's own setting, Show and Hide Calendars on Every Device, off; the maintainer's
  decision, 2026-12-27): then they are Proton's `Display`, each show and hide written as the web calendar's check
  writes it (`set_calendar_shown`, `PUT calendar/v1/{id}/members/{member}`), only a calendar Proton shows otherwise
  asked (`shown::proton_changes`).
  **The hours' zoom** (DESIGN.md, "Zoom of the hours") is the core's: `cera_core::calendar_zoom` holds the steps (24 to
  4 hours in view, 12 first), the grid's height for a viewport and a number of hours, the scroll that keeps the hour
  under the pointer where it is, and an event's least height (`Preferences::calendar_hours`, kept in `settings.json`
  like the message text size). The app draws each hour as a 24th of the grid's allocated height, so the day always
  ends at the grid's foot; a zoom or a resized window only sets the grid's height (`views::fit`) and asks Proton
  nothing. Flatpak: no impact (a field in the settings file, no portal).
  *On the Mac* (MH; wire protocol 28) the math is `cera_wire::zoom` (`cera_core::calendar_zoom` re-exports it, so the
  Mac's apps, which link the wire alone, share it through `cera-client`: `calendar_grid_height`,
  `calendar_scroll_after_zoom`, `calendar_opening_scroll`, `calendar_pinch`), and the three commands are served as
  `zoom-in`, `zoom-out` and `zoom-reset` over the wire (`remote::calendar::zoom`, writing the same preference under the
  commands lock); the period view follows the settings too, so a zoom redraws every Calendar window. The head carries
  the menu items' titles for the hours shown (`PeriodRow.lines`, empty where an item does nothing). A tile's height
  comes from the core (`PeriodRow.height`, `event_height`, `tile_lines`) from the heights of one title line and one
  time line the app measures and sends (`View::CalendarPeriod.font`, `TileFont`, tenths of a point). Refresh is the
  `refresh` command (`remote::refresh::all`: every open account's `OpenAccount::refresh`, as GNOME's does, with the
  same guard and a budget test). Flatpak: no impact (the Mac's only).
- **The date names** (MH): the Calendar's titles, day names, spoken dates and search's day groups are written in
  `cera_calendar::view::DateNames` (months, short months, weekdays and short weekdays), given to the core at start
  (`Opening.names`, `Serving.names`): GNOME's from the locale's `nl_langinfo` names, the Mac's from `Platform::date_words`
  (`DateWords`), a `DateFormatter` on the first preferred language, not `Locale.current`, which is the bundle's
  English. A list of the wrong length keeps the English names. Flatpak: no impact.
- **Kept current** (`calendar::Background`, one task per account, `calendar/background.rs`; maintainer, 2026-12-29):
  Proton's core event loop carries no calendar events (`calendar/v6/events` carries only calendars, members and
  calendar settings), so an event made elsewhere shows in no signal but the calendar's own change log
  (`GET calendar/v1/{id}/modelevents/{event id}`). Proton's web calendar asks the log of every calendar of the account
  (its own, shared with it, subscribed and holiday calendars, shown or hidden: `MainContainerSetup`'s `allCalendarIDs`,
  one event manager each, `createCalendarModelEventManager`) on the timer all its event loops share: 30 s
  (`INTERVAL_EVENT_TIMER`), its foreground interval with the tab in view and its background one with the tab hidden,
  both 30 s unless Proton's `EventLoopInterval` flag sets more (up to 300 s). Its Mail tab asks none, and a closed tab
  nothing. Cera does the same while one of its windows is open (Mail, Calendar, Contacts, a message, Preferences):
  every calendar of the account with a log, at the flag's foreground interval while a window is on screen and its
  background one while each is minimized or covered (`Windows::InUse`, `Windows::Behind`), never sooner than 30 s
  while one is on screen and than the event loop's own 60 s (`BACKGROUND_INTERVAL`) while each is behind, so the logs
  slow with the loop (2026-12-30: they had stayed at 30 s behind); the flag is read from what the SDK keeps (`OpenAccount::proton_pace`, no request), as for the mail loop
  (`cera_core::pace`). With no window open (the tray, Run in Background) each shown calendar's log is asked every five
  minutes (`KEPT_INTERVAL`, the longest the flag can set), so the reminders and invitation notifications, which only
  read the store, are within five minutes of a change made elsewhere. One timer per account whatever the windows: the
  platform says which are open (`Background::windows`; GNOME follows each window's `visible` and `suspended`,
  `calendar::follow_windows`), a change wakes it, and it asks only what is due on the new pace, so two windows ask no
  more than one, and a window opened after a while asks each log at once. The account keeps when each log was last
  asked (a poll, Refresh, or its starting point as a range was first fetched, `OpenAccount::polled`) and the timer goes
  by it (`PollPlan::learn`), so a log a window's first read or the warm-up asked a moment ago is not asked again, and
  a calendar no view has read, which has no log to follow, is never asked. Each poll that brings a change rings the
  store's watch, and a window reads its period again from the store. A poll that brings a change also brings in the
  events it names that the store has only by their times, when they start inside what the store holds of the
  calendar, up to the invitations' half year ahead, and are not over (`bring_in_changed`): one
  `GET calendar/v1/{id}/events/{event}` each, the request the window's read would make when it opened, at most 20 a
  poll and 2 seconds apart; without it an invitation (which has no alarm to fetch it by) would wait for the window, and
  a reminder's event is kept already when `keep_reminders` looks. No other kind of request is made. Known offline it
  asks nothing and looks again half a minute later (a look is no request); with no window open it is held back the
  same way on a metered connection (GIO's) and while the request guard has stopped anything, and with one open it goes
  on, as the mail loop does, since it is the person's use. A try that fails marks the log asked, so a failing Proton is
  asked once an interval; the list of calendars is the one last fetched (`kept_calendars`, no request), so the poll
  starts once the start-up warm-up or a window has listed them. Cost: with a window open at most two polls a minute
  for each calendar read at least once, as the mail loop's poll and the web calendar's; with none at most 12 an hour
  for each shown one; plus what changes bring (request-budget tests, `tests/core/guard.rs`:
  `with_a_window_open_each_log_is_asked_twice_a_minute_and_no_more`, 20 a calendar in ten minutes, a hidden one too,
  and none of the hidden one with no window; `two_windows_open_ask_no_more_than_one`;
  `the_calendar_with_no_window_asks_each_log_at_most_every_five_minutes`, 24 requests an hour for two calendars; none
  offline, none held back; a new event's reminder and an invitation post within one poll,
  `a_background_round_brings_a_new_events_reminder_and_an_invitation_within_one_poll`). The notifications' keeping of
  alarms (`keep_reminders`) runs at the store's ring unless the last try failed or left something to fetch, so a
  reminder for an event the poll brought in is kept at once, not a poll later. **Flatpak impact:** none (the windows'
  state is GTK's; the metered state is GIO's, read through the network portal in a sandbox; the timer runs while the
  app does, which in a sandbox is while the Background portal lets it).
- **The window's read first, and at once:** the GNOME window's first read of its period goes before its other reads
  (the Invitations row and Go To's list follow once it is shown). `OpenAccount::period` reads the calendars shown at
  once, four at a time, each account apart, and a range's four kinds of event are asked of Proton at once, as the web
  calendar asks them: the same requests as before, sooner (a request-budget test, `tests/core/guard.rs`: 12 for two
  calendars' six weeks, none again). Proton answers over HTTP/2, so they share one connection.
- **Out of reach** (offline, Proton busy, the request guard stopping a kind): `period_read` reads each calendar Proton
  cannot answer for from what the store holds of the range, as a search does, and says why (`held_only`); the list of
  calendars last given is kept in the store (`cera_calendar_list`), so a window opened offline lists them. The GNOME
  window says so in one banner, and offline reads again once the SDK's network monitor has the account back, asking
  nothing until then. Flatpak impact: none.
- **A read past wanting fetches no more** (`calendar::while_wanted`): the window runs each period's read with a check
  of whether it is still the one it wants, which the store's read asks before each range part it would fetch; a read
  stepped past gives what is kept and is dropped, so ten quick steps through cold months ask only for the weeks the
  person stops on (tested, `tests/core/guard.rs`). A step within 300 ms of the one before waits that long before its
  read starts (`calendar::Steps::settle`; in the core's readings for the apps every step counts, onto days still read
  too), so a held key or quick clicks start no read for the periods passed, which
  the check alone could not stop once a read had begun: thirteen months stepped 30 ms apart ask for the first and the
  last (`quick_steps_through_periods_ask_only_for_the_one_stopped_on`, 8 events requests where the check alone made 36;
  one account's events had been asked 64 times in a minute on the VM). A read superseded for the same days (a ring during a read) is
  drawn while no newer answer has been, so rings faster than a read never leave the window waiting. Flatpak impact:
  none.
- **A calendar gone, or new:** a change log Proton answers "not found" (2501, 2061, or a 404) forgets the
  calendar's store and the kept list and rings `watch_calendar_list`, so the windows list the calendars again and the
  log is never asked again; each list fetched forgets what the store holds of a calendar it no longer names. The
  GNOME window lists them again on that ring and when it comes back into use five minutes or more after its last
  listing, as reopening it would, so a calendar made elsewhere shows: no timer asks Proton. Flatpak impact: none.
- **Filled at start-up** (`OpenAccount::warm_calendar`, then `fill_calendar_range`): a cache, not an offline mirror.
  Ten seconds after the accounts open, with nothing stopped by the request guard, GNOME fills the store's weeks
  around today (each shown calendar's mini month) and the invitations' half year, asking only for the days the store
  lacks. Then, still in the background, it widens each shown calendar to three months back and twelve ahead
  (docs/design/caching.md, step 3), so Calendar search and Go To's events reach it: one account, one calendar and one
  62-day part at a time (four requests, one a kind), the days ahead of today first, the parts the store lacks only
  (re-read under the calendar's lock for each part, so a part a window read meanwhile is not asked again), 8 seconds
  after each part, which is 30 requests a minute. It stops, keeping what was written, when the account is known
  offline, when the request guard has stopped anything, on a metered connection (`GNetworkMonitor`), and at the first
  failure; the next start goes on from there. The change log keeps all of it fresh, the account noting each log's last
  ask so the timer does not ask it again and no range is read twice. A calendar's fill is at most 32 requests, then none
  again. It asks no more than the person's own first look and its wider reading would, only earlier, and the window
  then asks nothing (`tests/core/guard.rs`); Flatpak impact: none (the metered state is GIO's, read through the
  network portal in a sandbox).
- **Filled whole** (`calendar/whole.rs`, `OpenAccount::fill_calendar_whole`; the maintainer, 2026-12-28): after the
  year, each shown calendar is brought in whole, so Calendar's search covers every event. Proton gives no span: the web
  calendar's encrypted search counts the events (`events/count`), lists their IDs (`events/ids`, `Limit` and `AfterID`;
  1000 at once when it lists them all, 20 to 100 in its incremental indexing) and fetches each (`events/{id}`), so it
  asks once an event and learns where they are only by fetching them. Cera lists the IDs the same way (one request a
  thousand events, stopping at a short page where the web calendar asks once more), keeps how many were listed, then
  - reads the calendar's own ranges outwards from the year, nearest edge first, in both directions, one 62-day part at
    a time (four requests, then 8 s, as the year's fill), while a part brings in at least four events the store lacked,
    its four requests' worth (a direction whose part brings fewer ends), and only for a calendar with 64 or more events
    left and 32 or more in its year, which a dense calendar clears and a sparse one does not;
  - fetches what is left by ID, four at a time with the same 8 s after each four (30 a minute), as the web calendar's
    search does, an event gone since the listing left out.
  So it asks less than the web calendar for the same events (about a request per 4.5 events of a dense calendar, never
  more than one per event, beyond the listing and the one part a direction ends on). When every listed event is in the
  store the calendar's range is made one span from its first event to its last, the state is kept (`cera_calendar_whole`:
  how many were listed, whole or not) and **the change log keeps it whole: nothing more is asked**, no listing and no
  range, on any later start. It goes on from the store after a stop (offline, a metered connection, the request guard,
  the first failure): the listing is asked again, a thousand events a request, and only what is missing fetched.
  Repeating events and their exceptions are kept as the year keeps them: a series is one event, fetched with its
  exceptions, which the range listing and the ID listing both give. A calendar shown later runs its own fill when the
  window says so (`calendar::fill`), the whole ones asking nothing. Held back as the year is. An event the change log
  names is kept by its times, and for a whole calendar fetched whole at once, whenever it falls (one request an
  event, as the web calendar's search fetches each changed event; at most 20 a round, 2 s apart), by the account's
  calendar timer (`bring_in_changed`), so a search finds it. Tested, with the web calendar's count for the same events (`tests/core/guard.rs`, `CALENDAR_WHOLE`,
  `WEB_SEARCH_900`). Flatpak impact: none.
- **Unlocked and opened once** (`calendar::Unlocked`, per account): a calendar's keys once unlocked are kept while its
  bootstrap is the same (a change of keys in its change log fetches the bootstrap again, which unlocks them anew), and
  forgotten when an event does not open with them; an event once decrypted is kept while Proton's form of it is the
  same, 5000 at most, then all forgotten at once. Both are in memory only, gone with the account or the process, as
  the web calendar keeps them for its tab; nothing more is written to disk. Flatpak impact: none.

## Contacts

Reading comes from the SDK (lists, groups, details, suggestions for the composer), and so do deleting contacts and
managing groups. `cera-contacts` adds creating and editing cards: Proton keeps each card in parts, some signed and some signed and encrypted, and the core writes them as
the web app does, ported from WebClients. The Contacts window shows and edits them; the composer and Calendar use the
same contacts for suggestions and for attendees.

**A person's name from their card** (DESIGN.md, "A person's name", the maintainer's decision of 2026-12-29) is one
rule in the core, `cera_core::card_names`: `CardNames` holds each open account's cards' names by address (in lower
case, every address of a card), read with `OpenAccount::contacts` (one query of the store an account, no request), and
names a person by the card of the account the mail came to, then by the other open accounts' in their order, else by
the name given (with Preferences' Save Contacts In chosen, the chosen account's card comes first, whatever account the
mail came to). The rows keep what Proton gave: `MessageRow` carries its `senders` and `addressees` with the names the
message gives (and `from_name` and `to` as before), so a window names them from memory as it draws, the person
popover can say the name given beside the card's, and nothing shaped in the core (a list's fingerprint, Sort by
Sender, the MCP server's rows) changes with a card. A window holds one `CardNames` for the app (GNOME:
`linux/cera/src/card_names.rs`), reads it again a moment after an account's contacts ring (`watch_contacts`), and
tells what shows a name to draw again: a list's rows only as they are bound, a head's labels, the tokens, the tray.
Never a lookup against the store per row. The request-budget test is `naming_people_by_their_cards_asks_nothing`.
Measured on GNOME (2026-12-29, 2,000 cards, 3,000 rows): holding the cards 0.3 ms (6 ms in a debug build), filling
3,000 rows 75 ms with the names and 106 ms without in a release build (the widgets cost it, the lookup is lost in the
noise), and telling 3,000 rows to draw again 0.7 ms (only the twenty or so bound to widgets then draw). Flatpak:
none, it reads the store as before.

**The person card** at the top of the person popover and Go To's person level (DESIGN.md, "Moving between the
windows", 1) is read from the store as it opens, never from Proton: `OpenAccount::person_card(address)` gives the
contact holding the address with its first job title and organisation (`stored_contact`, the card the store keeps;
none when it keeps none yet, never a fetch), whether mail to it is end to end encrypted and whether it is a Proton
address (the contact's address record, `ContactEmail::is_proton`, and its pinned keys, `contact_encryption`; else the
newest stored message from the address that passed its check and carries the `INTERNAL` flag, mail between Proton's
users), and that newest message for the picture. A message sender's own `is_proton` is not that: it marks Proton's
official mail (the pictures' verified mark), and a card that read it would call every Proton newsletter a Proton
address and no person one. A window
reads each open account in turn, the account chosen in Save Contacts In first, then the one the person was met in, a
later account's card filling in what the first lacked (`person_card::read_across`); what the card then says, line by
line, is `person_card::said` (the card's name, the title and organisation, the address with the lock's and Proton's
badge's words, the account, the name given aside), which GNOME's card and the Mac's draw alike. The picture is `sender_picture` on the
message the name sits on (else that newest one): the list's rules, and the same per-message cache on GNOME, so a
sender whose row or head showed asks nothing more; a sender the list never drew asks what the list would for them
(Proton's logo once per organisation, as the list does). The budget test is
`a_person_card_and_a_signature_ask_nothing`.

**Recent Mail and Upcoming Events** under a contact's card and in the person pane are one rule in the core
(`cera_core::person_lists`), so GNOME's card, GNOME's pane and the Mac's card cannot differ. *Whose:* the address or
addresses given, and every other address of a contact in any open account that holds one of them (`addresses_of`), so
the lists are the person's, not an address's. *Mail:* `OpenAccount::recent_mail_with` asks the store's `messages` for
those addresses on the sender, To or Cc (an `instr` on the stored JSON, narrowed to the exact address in Rust), newest
first, drops a draft, a message in Trash or Spam and a deleted one, and keeps the newest message of each of the newest
three conversations, so a long thread is one line and mail the person wrote to them counts as much as theirs. *Events:*
`OpenAccount::upcoming_with` reads `held_events` (the store as the calendars were last filled, **no request**; a
calendar nothing was fetched of says none) from the start of today for 84 days (`calendar::found::AHEAD_DAYS`, the
weeks Go To's events read), keeps an event they organise or are invited to, in a calendar the person shows at Proton
and that is not disabled, not cancelled and not declined by the person, not over, once each at its next occurrence,
soonest first, three of them. *Every account is a key:* each open account's store is read on its own and the lines
merged by time (ties by the accounts' order); a line carries its account's user ID in its `Route` (`Route::Message`,
`Route::Event`), which is where it opens, as a notification's click opens them. The words (the headings, the empty
lists' lines, "Show All Mail", a line's who-and-when) are the core's too (`Lists::sections`). The Mac's card gets them
as rows (`CardRow::route`, wire protocol 41; `remote::contacts::person_list_rows`), read again with the card, when a store
the lists read changes (`person_lists::watch`: each account's conversations and messages, and its calendar store; a
change reads the store and never fetches, as the contacts store's ring does) and once a minute, since an event's time
passes with no change; a message line there opens as a search's found message does (`Route::Found`, in Cera
Mail's pane at it), since the Mac's Mail window takes a plain message route for the Inbox's messages only. GNOME's
card and pane follow the same watch (`person_lists::follow`, the pane only while it is shown) and read the open accounts from the model, never the Mail window's, so a Contacts window fills with Mail closed. **Show All Mail** is the person's Show Mail, one server search on the click alone; a
card's lists ask Proton nothing (`a_cards_recent_mail_and_upcoming_events_ask_nothing`, budget 0 and 0). Flatpak: none,
it reads the store.

**A person's history** on the contact card (DESIGN.md, the contact card; docs/design/contact-card.md) is the same
module's `read_card`, which the cards call (GNOME's and the Mac's `remote::contacts`) and the person pane does not
(`read`, the two lists alone). It reads each open account's contacts and own addresses once, and everything else from
the store: *Recent Events* and what *Often Interacting With* counts of events from one `held_events` read over the past
365 days (`OpenAccount::past_with`, `past_of`); the shared threads from the account's `messages` since then
(`threads_with`, at most 2000 of the newest, grouped by conversation in Rust); *Files From Them* from the newest hundred
messages from the person with attachments (`files_from`: the attachments' metadata the store keeps with the message's,
kept only for an attachment of a listable kind); *Also at Their Organisation* and the people's names from the contacts
merged as Contacts' list merges them (`contacts::merge`, a follower's own left out as under All Contacts). **My Card**
is `contacts::is_mine`: a contact holding an address of an open account, compared as Proton compares them
(`mail::canonical`, `OpenAccount::own_addresses`); `Book::with_own` lists it first under "My Card" in both windows' lists,
and `read_card` gives such a card no history (`Lists::mine`) and leaves its addresses and the accounts' out of Often
Interacting With. The Mac gets the history as card rows (`remote::contacts::history_rows`, kinds `recent-event`, `file`,
`often-with`, `organisation`), with no wire change; Also at Their Organisation's row carries its search in `link`, which
the window puts in its own search field. Nothing here asks Proton ("the contact card's lists and history" in
`tests/core/requests.rs`, 0 and 0). Flatpak: none.

**Add to Contacts… from a message** reads the sender's signature in it: `OpenAccount::signature_details(row,
address)` loads the message from the store (a conversation's row: its newest message from the address), refuses one
that is not from the address, one the person sent, and one `authenticated` turns down (a failed DMARC, SPF or DKIM
check, Spam, phishing), and reads the body only when the store holds it (the held check the MCP server's read uses;
the SDK's read then finds it in its cache). `cera_core::contacts::signature_of` takes the signature block from the
body (the quotes cut first, then a program's marked block, a `-- ` line, the last closing, or a short last paragraph
opening with the name) and `signature_details` gives what Paste Details (`parse_pasted`) reads in it: titles,
organisations, phones, websites, postal addresses, with the name and address the message gave. The window fills a
New Contact form with them; nothing is saved until the person saves. Flatpak: none for either, they read the store.

A change is saved against the contact as Proton has it, not as the store has it: the store learns of a change made
elsewhere only at the event loop's next poll, so `update_contact` takes the fields the window read with those the
person wrote, reads the contact fresh (one request, on saving), and keeps Proton's value for each field the person
left alone. Writing the store's older card back would undo the other device's change; the web app writes its card
whole.

**Which part holds what** follows the web app (`packages/shared/lib/contacts/constants.ts`, `encrypt.ts`): FN, UID,
the addresses and their keys' preferences are signed in the clear, as Proton's server reads them (the contact's name
is FN, which is why a name made from the parts is written to FN too); the groups (CATEGORIES) are a clear card; every
other property, the name's parts (N), the work fields (TITLE, ROLE, ORG) and the rest, is in the encrypted and signed
card. `ContactFields` holds every field the card shows but the logos and members, and a save writes each anew only
where its value changed: a value left as it was keeps its property as written, type, group and parameters with it, and
a property Cera does not know stays as it is. A card with only FN gets no N from a save that left the parts as the
form showed them split (`NameParts`, `cera_core::contacts::name`).

**Every card is kept on this computer** (docs/design/caching.md, step 1). The SDK keeps the list and the addresses
from the account's first opening, but a contact's cards (the card itself: telephone numbers, postal addresses,
notes, the picture) only once the contact is opened. `OpenAccount::fill_contact_cards` fetches the cards the store
lacks in the background, whichever way asks Proton less: Proton's export, fifty contacts to a request
(`contacts/v4/contacts/export`, as the web app exports; a page short of fifty is the last, and never more pages than
the store's count needs and one), or each missing contact by itself (the SDK's `Contact::sync_with_card`, as opening
it does) when fewer are missing than the pages would ask. A card is written only for a contact the store lists and
holds no card for, in one write per page, so a card an event or an opening brought meanwhile is never written over.
After it, the event loop keeps every card fresh at no extra request: a contact's Create or Update event already
fetches the contact whole, its cards included. A Refresh from Proton empties the cards (the SDK's
`SyncedContacts::store`), and the next start fills them again. The GNOME app fills 30 seconds after the accounts open
(`contacts::fill`), one account after another, one request every 2 seconds at most (`contacts::FILL_GAP`), not while
the request guard has stopped anything nor on a metered connection, and stops at the first failure, leaving the rest
for the next start; `cera-dev fill-cards <account>` does the same by hand. The fill's budget is in
`tests/core/guard.rs` (120 contacts: 3 requests, none again, and no card or picture asks after it). The watch the
Contacts window follows rings on the cards too (`watch_contacts`), so each row's picture shows as its page arrives:
after each read of the store it asks the store again for the picture of every row shown, a row whose contact did not
change included (GTK binds such a row only once), so a picture kept after its row was drawn shows in place.

**Pictures on the web** (maintainer, 2026-12-29; DESIGN.md, "The Contacts window"). After the cards, the same fill
reads each contact's shown picture from its decrypted cards (`ContactPicture::of_card`, every form a card holds) and
fetches each web address the store does not keep, one request each at the fill's pace, through Proton's image proxy
(`core/v4/images`, at the address as the card writes it, `http` or `https`, as the web app asks) whatever the person's
proxy setting: never from the site, so it never learns who looks. An answer is a picture when its bytes are one a
window draws (PNG, JPEG, GIF, ICO, WebP, BMP) and it is at most 2 MB (`WEB_PICTURE_MAX`), whatever type the site
named. The answer is kept in Cera's table `cera_contact_pictures` (address, picture or none, when asked, and the rules
it was judged by) in the account's encrypted store: kept by address, so it is fetched again only when a card names
another; an answer with no picture is asked again after a week (`PICTURE_RETRY`), or once at the next fill when the
rules for taking one changed since (`PICTURE_RULES`: 2.0 to 2.3 asked an `http` address over `https` and refused a
type that did not say `image/`); a failure that says nothing of the picture
(offline, Proton busy, the request guard) stops the fill with nothing noted; an address no card names any more is let
go at the next fill. Every window reads the store only: `stored_contact_picture` and `CardRead::picture` for the
Contacts list, card and form, `sender_picture` for Mail's rows and message head (its contact photo from the store, read
again after five minutes so a picture kept meanwhile shows), and `own_picture` for the account itself (its own contact,
the one at one of its addresses). The watch rings on the table, so a row's picture shows as it is kept. The log's line for the fill says the
pictures asked, kept and left (`pictures_asked`, `pictures_kept`, `pictures_left`), and why one was not kept (the
proxy could not get it, not a picture, too large), never its address. It is a cache
that can be built again ("What Cera may keep itself"). Budget: `pictures_on_the_web_keep_to_their_budget` (ten
contacts, five pictures on the web: one page and five, none again, and the list and Mail's rows nothing). Flatpak
impact: none (the same session's requests, in the store already in the sandbox's data folder).
Flatpak impact: none (Proton's requests through the sandbox's network; the metered state is GIO's network monitor,
which reads the network portal in a sandbox).

**Contacts as files, photos and pasted text** (GNOME, 2026-12-28). `contacts/transfer.rs` reads a `.vcf` (`read_vcards`:
vCard 3.0 and 4.0, version 3 upgraded, at most 10 MB as the web app takes, each card named or skipped with its reason)
and writes one (`export_contacts`: each contact's cards joined into one vCard 4.0, Proton's `X-PM-` settings and `PRODID`
left out, file named as the web app names one); both are the core's, so the Mac's import and export are the same code.
`contacts/photo.rs` holds the photo's numbers (a JPEG of at most 180 pixels a side, never enlarged, at most 150 KB: the
web app's `CONTACT_IMG_SIZE`) and the crop's geometry (`Crop`: the largest square, zoomed about its middle, moved and kept
inside the picture); decoding, drawing the crop and encoding are the platform's (GdkPixbuf on GNOME). `contacts/pasted.rs`
reads pasted text into `ContactFields` (`parse_pasted`), and `contacts/share.rs` says what a QR code of a card holds, from
the fullest vCard 3.0 to the barest (`share_vcards`; the code itself is drawn by the window). None of them asks Proton
except import (the creating) and an export's missing cards, as the rows of "Using the SDK" say. Flatpak impact: none in the
core; the window's choosers and drops go through the portals.

The Contacts window's list (`cera_core::contacts`, `Entry`, `merge`, `Book`) is made from `OpenAccount::contacts`
of every open account, which is the store's, and read again when `OpenAccount::watch_contacts` rings: a contact made
or changed at Proton arrives with the contacts' events the event loop polls anyway, the store's table rings, and the
window lists the store again. It asks Proton nothing (`guard.rs`, `the_contacts_window_keeps_to_its_budget`; a poll
that brings a contact is `a_contact_made_elsewhere_rings_the_watch_within_a_poll`). A group's contacts are the
store's join of addresses and groups (`contact_group_members`). The list sorts by first name or surname, groups under
a letter (Danish letters after Z, no letter last as "#") and finds by every word typed in a name or an address, folded
as Go To folds (`book.rs`). **At scale** (review-contacts-robustness.md, step 10): `contacts` is one query of the store
(the contacts not deleted joined with their addresses in the SDK's order), not the SDK's list ("Using the SDK"); the
window reads the accounts at once, each its own store, and on a ring only the accounts that rang, the others kept as
last read; and the list is a `Book`, made off the window's thread, each contact's name and addresses folded once and
the list sorted once in each order the first time it is asked, so a keystroke only filters. Measured on 20,000
contacts in a debug build (`tests/core/scale.rs`): the read 1.07 s before, 60 to 75 ms now; a keystroke 162 ms
before, 2 ms now; the book made and sorted once per read, about 250 ms off the window's thread. The bound test holds a
read under 600 ms and a keystroke under 60 ms. No request is made by any of it.

The window follows a ring in place (GNOME; DESIGN.md, "Accounts and the card"). The list keeps one object per contact
by key (`Entry::key`, the account and the ID): a row that is drawn the same keeps its object, its picture and the
view's place, and only what was added, removed or changed is spliced into the list's store; a picture kept is checked
against the store once after each read and replaced only if it changed. The sidebar is built again only when its lines
change, and a group's count changes in place. The card shown is read on a ring with `stored_contact` and drawn again,
block by block, only if the card or its groups differ from what is shown: a ring never fetches, and never moves what
the person is doing in the card. The person's own opening of a contact reads the store first and draws once; it asks
Proton only for a card the store lacks, and for a selection that is moving through the list only once it has rested
(`Reads::SETTLE`, 250 ms). A card that is not whole says what it lacks (`CardRead`, "Using the SDK"): the window shows the
reason in a line at the top, and a card that is not whole is never offered for Edit.

**Changes made elsewhere** (DESIGN.md, "Changes made elsewhere"). The watch rings on the groups' tables as well as the
contacts' (`contact_group`, `contact_email_groups`, `contact_contact_groups`: the SDK's own list watch leaves them
out), so a group made, renamed, recoloured or deleted on another device shows within a poll. The contact the window
shows is followed by Proton's ID beside the local one (`OpenAccount::contact_remote_id`, `contact_local_id`,
`contact_standing`: store reads, no request), because the local ID is the store's own: Proton's refresh deletes every
contact and stores them again under new IDs (`SyncedContacts::store`), and SQLite never reuses an AUTOINCREMENT ID, so
an old ID that vanished is either the same contact under a new one (`Standing::Moved`, and the window moves its
selection, the card read, an open form's contact and that contact's undo entries to it) or a contact deleted elsewhere
(`Standing::Gone`). `update_contact` refuses a contact the store lacks, and one Proton says does not exist (2501, on
its fresh read), in words (`is_gone`) before any write, so nothing is ever written into a contact that is gone. What a
ring asks Proton for these is nothing (`guard.rs`, `following_changes_made_elsewhere_keeps_to_its_budget`: a group
made, a contact deleted and a refresh, read after each ring and again). A form open for a contact that changed
elsewhere is told by comparing the store's card on each ring with the fields it was filled from; its base is left as
it was, since `update_contact`'s three-way merge (`merged`: the person's change where they changed a field, Proton's
current value for every field they left alone) needs what the person was shown.

The Contacts window changes contacts only through the core (`create_contact`, `update_contact`, `delete_contacts`,
`set_contact_group`), each of which leaves the store current, so the window reads the store again and shows the change
at once, with no fetch of its own. What each costs Proton (`guard.rs`, `changing_contacts_keeps_to_its_budget`): a
contact made is 2 requests (the card posted, the contact fetched into the store), a change 3 (Proton's fresh copy, the
cards put, the contact fetched), a deletion 1 however many contacts and accounts' ids it holds (one request per
account). Undo takes a change back by the same calls: an edit by `update_contact(id, after, before)`, which keeps what
changed elsewhere meanwhile (a field the edit did not touch is Proton's as it is now), a new contact by
`delete_contacts`, a group change by `set_contact_group` the other way. A deletion is not undone (the window asks
first), since Proton keeps no copy to bring back. Offline, a change says so at once and asks nothing, a card is read from
the store, and a deletion waits in the SDK's queue ("Using the SDK"); the window looks every three seconds, asking
nothing, to say so in one banner and to ask once for a card shown without its details when the account is back. Undo
is kept for ten minutes and for as long as the account is open, and `standing` is read from the store before it writes. The form's checks are the core's (`ContactFields::problem`,
`Birthday::parse`), so the Mac says the same, and a form is held to what Proton refuses before any request is made. Flatpak impact:
none (no portal, no new permission; the requests are Proton's, through the sandbox's network).

**Groups, merging and pinned keys** (GNOME, 2026-12-28; DESIGN.md, "Groups, merging and encryption"). A contact group
is a Proton label of type 2, made, renamed and deleted through the labels' calls as the web app's group editor does
(`create_contact_group`, `edit_contact_group`, `delete_contact_group`). Putting several contacts in a group
(`add_contacts_to_group`) or taking addresses out (`remove_addresses_from_group`, its Undo) is one request each way,
naming only the addresses that change (the web app's `useApplyGroups`), and keeps the addresses' groups in the store
from what was sent, with no fetch; the window reads the store again. Duplicates are the core's (`contacts/merge.rs`,
ported from the web app's `merge.ts`): `duplicates` joins the contacts of one account's list that share a name or an
address, read from the store; `merge_contacts` reads each set's cards (fetching only those the store lacks, paced as
the fill is), merges them by the web app's rules (the first contact whole; the others' properties it lacks, and new
values of those that may repeat, each `PREF` after the first's; an address's own settings kept with it in its
group), seals the merged card with the person's keys as a new card is sealed, posts it with `Overwrite` and the
first's UID so it replaces the first in place (Proton's answer kept in the store, as an import keeps it), and
deletes the others through the SDK's queue. Two of the web app's rules are kept better: an address is the same in
any case, and an address's settings are compared within its own group. A merge never spans accounts: the sets are
each one account's, and the window asks one account at a time. An address's encryption (`contacts/keys.rs`) is read
from the signed card in the store (`contact_encryption`: the `KEY` properties of the address's group, imported with
the SDK's crypto for their fingerprints, and `X-PM-ENCRYPT`, `X-PM-SIGN`, `X-PM-SCHEME`, `X-PM-MIMETYPE`), and
"Uses Proton's keys" from the store's `ContactEmail::is_proton`, with no request. `change_encryption` writes them as
the web app's address settings write them (a key as a `data:application/pgp-keys` URI with `PREF`, Encrypt and Sign
turned on when one is pinned) against Proton's fresh copy, then seals and puts the cards; the SDK's own
`pinned_keys_for_email_address` reads the same fields when sending, so Cera writes nothing the SDK does not already
take. Every key is read and written by the SDK's crypto (`proton_crypto`), never Cera's. What each costs Proton
(`guard.rs`): several contacts put in a group 1 request (none when they are in it already); a merge of three
duplicates 5 the first time, as the web app's (the three cards fetched, the merged card posted, the two deleted), 2
when the store holds the cards, and 0 again; an address's encryption read 0; a change 3 (the fresh copy, the put,
the contact fetched), as an edit. Flatpak impact: none in the core; Import Key… is the window's file chooser, through
the portal.

**Contacts across accounts: the bond** (ROADMAP.md, "Contacts across accounts", approved 2026-12-30; the core,
`contacts/bond.rs` and its parts; the Sync page that drives it is the windows'). One direction only: the **main**
account is the one Preferences' Save Contacts In chose (`cera_core::save_in`), and each other account may **follow**
it (Copy Contacts To, a switch per account), holding Cera's copy of each of main's contacts. Two accounts or more, as
every account is a key: the bond is recorded in each follower's own store (`cera_bond`, `cera_bond_links`,
`cera_bond_own`), never in main's and never as one global, so a follower names its main by Proton's user ID and a
main never follows. A caller checks the recorded main against Save Contacts In: a follower whose copies follow another
account is refused (`Refusal::FollowsAnother`) until turned off, so changing Save Contacts In never rewrites a
follower's cards in silence. What each step does, and why:

- **A copy names its original in its UID**, `cera-copy-<main>-<original>` (`copy_uid`; each part the short hash
  `contacts/sync.rs` uses, so the UID says nothing of either account or contact), and the store's link row keeps the
  original's Proton ID, the copy's UID, the original's `ModifyTime` and a key of what was written. The UID is in the
  signed card, so the link survives a reinstall: a copy found again by its UID is linked with no request when its
  card is what Cera would write. Writes are `POST contacts/v4/contacts` with `Overwrite` 1 and the copy's UID, so a
  write repeated after a quit or a lost answer replaces the same contact in place (seen live, 2026-12-30: the contact
  keeps its ID) and never makes a second.
- **The preview reads the store only** (`preview`, no request): how many contacts are copied, how many of them the
  follower has already by address, the follower's own, the direction in words ("Private → Work. Cera's copies follow
  Private"), and a call-out when main has few and the follower many (`FEW_AND_MANY`: the follower's own more than
  twice main's and at least 20 more), since the likeliest mistake is choosing the wrong main.
- **Nothing is written before each account is backed up whole** (`back_up`; `join` refuses without a whole backup
  of each made in the last hour). A backup is a vCard file of every contact with every property Proton keeps (the
  signed and encrypted parts, `X-PM-*` and `KEY` included, the groups as `CATEGORIES` from the store), in the data
  folder's `contacts-bond/backups` (`0700`, files `0600`), listed in an index with the account and the count. A
  picture on the web is embedded as a `data:` URI from what the contacts' fill kept, never left as a link, since a
  link may be gone when the backup is needed; one the fill has not kept is fetched first, once, paced as the fill
  is (`fill_contact_cards`), so a backup asks only for the cards and pictures the store lacks, and a picture the
  proxy could not get is kept as its link and counted. **Restore** (`restore`) puts an account back as its file has
  it: each card that differs written with `Overwrite`, ten to a request, and the bond's own copies and brought-in
  contacts the file lacks deleted; nothing else is deleted, and it is refused while the account follows, which would
  undo it at the next run.
- **The first copy is paced** (`run`): ten cards to a request (`FIRST_COPY_BATCH`), two minutes between two
  (`FIRST_COPY_GAP`, five a minute), main's contacts nearest first (the last used, then by name), main asked nothing.
  Its state is the store's (`Phase`: Bringing, Copying, Finishing, Following), so a quit or a restart goes on where it
  was and `progress` says how far in words ("Copied 120 of 400"); a follower with nothing of its own to delete is
  in step as the last batch lands. After it, each change is one write (`CHANGE_GAP`, two seconds, between the
  requests of one run; more than ten cards changed at once go at the first copy's pace): a contact new or edited in
  main is one `POST` to each follower, one deleted one deletion, a picture travels in the card, and groups go by name (`bond/groups.rs`: a group main has is made in the
  follower with its colour and the copies put in it through the labels' calls, only on a plan that may edit groups,
  and only when a membership differs). A copy carries no `CATEGORIES`, since the follower's groups are its own
  labels.
- **Encryption keys stay behind unless asked** (Copy Encryption Keys Too, Preferences' `copyEncryptionKeys`, off by
  default): a key pinned in main is the person's decision for main, and the follower's own pinned keys for an address
  are kept in the copy, with that address.
- **The follower's own contacts** from before the bond are the person's choice, after the backup: brought into main
  (one batch at a time before the copy; one matched by address is merged into main's with the merge's rules and
  written only if that adds something, the others made in main under a `cera-brought-` UID, so a repeat finds them)
  or deleted. Either way the follower's own are deleted only once the copy is through (one request), so the follower
  is never without a card for a person.
- **What happens outside Cera.** A contact added to a follower elsewhere is listed (`added_outside`) with Move to Main
  and Delete (`move_to_main`, `delete_outside`, which backs it up first); Preferences' `contactsAddedOutside` may do
  either on its own, off (Ask) by default. A copy edited elsewhere is noted ("changed outside") and replaced by main's
  at the next change to it, and one deleted elsewhere is made again then; nothing is overwritten the moment it is
  seen, so the Sync page can say it first. A card Proton refuses is noted and not tried again until main's changes.
- **The copies' mark is the bond's state, on every computer** (the maintainer, 2027-01-02, D-0152 and D-0155, to be
  built): nothing of Cera's is kept at Proton but the cards, so whether a follower's marked copies exist is what every
  computer reads. A computer that finds an account holding marked copies picks the bond up by itself: Save Contacts
  In set to the account the copies name, the copies linked by their UIDs with no request, a backup written first,
  the follower's own contacts asked about only if it has any. **Turning a follower off** (`leave`) removes its copies
  (one request) or keeps them as the follower's own cards, each written again with a plain UID at the first copy's
  pace (or made anew and the old deleted, if Proton will not change a UID in place), so nothing picks them up again;
  a computer that followed and finds the marked copies gone stops by itself and makes none again. (As built today,
  kept copies keep their UIDs, and a copy deleted elsewhere is made again at main's next change.)
- **The Sync page is read here, and drawn by the window** (`bond/page.rs`, `page::read`; DESIGN.md, "Sync"): from the
  open accounts, Save Contacts In's choice (the page calls it Main Contacts Account) and the data folder it gives the
  page's whole content in the core's words, so the Mac's Settings can draw the same: the main account and its count,
  each other account as `Off` (with how many of Cera's copies of the main account's contacts it already holds, known
  by their UIDs: another computer's bond, or one turned off keeping them, which turning it on finds again with no
  request), `On` (the progress line and bar, what was added or changed outside Cera, what Proton refused) or
  `FollowsAnother` (its record names another main account than Save Contacts In's now, or it is the main account itself
  and still follows: the page offers to turn it off, the one way out, since `run` refuses it,
  `Refusal::FollowsAnother`), the drawing (boxes, "copies", the arrow only while a copy is on), the backups with why
  Restore waits, and the lines above each group. A copy found by its UID is not hidden from the area without a bond
  made on this computer: it cannot be told from a copy kept as an ordinary card, so the page says it and offers the
  switch. The preview also says how long the first copy takes (`Preview::pace_title`, from `FIRST_COPY_BATCH` and
  `FIRST_COPY_GAP`). GNOME settles the area (`area::settle`) and restarts the runner after a bond is made or left and
  when Copy Encryption Keys Too changes (`contacts_area::bond_changed`); the Mac's core process does the same when its
  page calls the bond through the bridge. Reading the page, again and again while a copy goes on, asks Proton nothing.

Requests (`guard.rs`): the preview 0 and the Sync page's read 0 in every state it can be in; a backup 1 when the store lacks the cards (the fill's own, 0 when it holds them
and their pictures); the first copy of 25 contacts 3, one a run; a change 1 and a deletion 1; the follower's own
brought in 2 (the batch into main and the deletion after) or deleted 1; a restore 2; main is asked nothing by the copy.
The copies come back in the follower's next event poll, which the event source asks for as the web app's count allows
("Using the SDK"); that is the loop's cost, never the bond's. Flatpak impact: none (the backups are files in the app's
own data folder; the requests are the ones the window makes).

**The one contacts area** (`contacts/area.rs`; DESIGN.md, "Accounts"). While a follower and its main account are
both open, they are one area: the follower's reads leave Cera's copies out, so a person is the main account's card
alone, and editing them edits it. The rule is in the store's reads themselves, not in each window, so GNOME's windows
and the Mac's core process follow it with no rule of their own, and a read a window adds later follows it too:
`OpenAccount::contacts` (with it the person card, the cards' names, a sender's picture, Go To's people, the Contacts
window's list, Merge's duplicates, the desktop's search and the AI agents' contacts), `recipient_suggestions`,
`contact_group_members`, `contact_groups` (a group holding copies alone is the bond's copy of the main account's group
of that name and is not listed; the others count only what shows) and the cards' fill, which fetches no hidden copy's
card or picture (nothing shows them; the bond and the backup read what they need themselves, and the bond reads its
groups unfiltered, `contact_groups_all`). Why each part:

- **`area::settle(accounts)` is the one call** a window makes, as its accounts open and close (GNOME's
  `contacts_area::watch`, from the model's account list and from an account Proton signs out; the Mac's core process
  in `remote/background.rs`, as the served accounts change) and after a bond is made or left. It reads each account's
  record (the store; no request) and sets, on each follower whose main is among `accounts`, the main whose copies it
  hides, by the copies' UID mark (`bond::main_mark`), so a copy the event loop brings in later is hidden at once. A
  change rings the account's `watch_contacts`, so every window reads again by the watch it already has. The Sync page
  calls it again after it makes or leaves a bond (`contacts_area::bond_changed` on GNOME).
- **Hidden by the follower's record, not by the UID alone.** A follower turned off keeping its copies shows them again
  as ordinary cards, as Leave says; a UID alone could not tell those from a bond's. The other side of it: Cera on a
  second computer, where the bond was not made, shows the copies until it is made there too: the Sync page says so ("Work holds 390 of Cera's copies of Private's
  contacts already") by the copies' UIDs, and turning the switch on finds them with no request.
- **Only beside the main account.** A copy whose original cannot be shown (the main account signed out, or its
  session ended) is shown as the follower's card, so no one vanishes from Cera.
- **The follower's own contacts** (not yet brought in, or added outside Cera) are its own, shown as ever.
- **The runner** (`area::Runner`) is a task per follower whose main is Save Contacts In's account (one whose copies
  follow another waits for the person: changing Save Contacts In never rewrites a follower in silence): `bond::run`
  at the start, where the record left it (`standing`), again at `Ran::next` (the first copy's gap, never sooner, a ring
  meanwhile kept for after it), and in step on each ring of the main account's contacts, `area::SETTLE` (two seconds)
  after it so a burst is one run. In step it has no timer, so time alone asks Proton nothing, and a ring with nothing
  to copy asks nothing (`guard.rs`, `an_idle_bond_and_its_runner_ask_proton_nothing`). GNOME starts it with the area
  (`contacts_area`), the Mac's core process the same (`Background`), each from the preferences on disk at every run.
- **`cera-dev`'s live limit is in the record.** A bond joined with `only <prefix>` (the lab accounts' check) keeps
  the prefix in `cera_bond.only_prefix`, so the app's runner, started with no limit, touches only those contacts too.
  The Sync page makes a bond with the same limit when the app runs with `CERA_DEV_BOND_ONLY=<prefix>` in its environment
  (the lab check through the window; unset for a person).
  `CERA_DEV_APP=1` has `cera-dev` work on the GNOME app's own folders and keyring while it is closed, on a lab VM, so a
  bond made there is the app's.

Requests: settling the area and every read through it, none; the runner in step, none, at a ring with nothing to copy
none; what it runs is the bond's own budget above. Flatpak impact: none (no new permission, nothing new kept but a
column in the follower's store).

## What Cera may keep itself

Mail clients that keep features of their own have lost people's mail; Cera does not take that responsibility. The
test (maintainer, 2026-12-26), two questions:

1. **Does the content always live somewhere other than Cera?** In Proton, or in the person's other store (iCloud,
   the desktop's contacts and calendars). If Cera stopped or was deleted, nothing written or received may be lost.
2. **Is it harmless if it happens late?** A sync that finishes an hour late is fine; a snooze that brings mail back at
   9:00 or a send at 8:00 is broken when late, never happens while Cera is closed, and is unknown to the person's
   other devices.

Yes to both, and Cera may do it; otherwise the feature is Proton's or is not offered.

- **Cera's to keep:** views (Favorites, the window's place, column widths, sorting and filters, the composer's
  format bar shown or hidden, Go To's learned ranking, and saved searches should they ever come), what can be built again (the search index, caches, the dock badge), help that acts at once with its
  result in Proton (Go To's commands, moving many messages, quick entry, inserting text into a draft), and carrying
  content between stores that each keep it (import, export, the mirror, sync). Cera keeps no copy of anything Proton
  keeps beyond the SDK's own stores (PRINCIPLES.md, 4).
- **Proton's or not offered:** promises kept at a time (a snooze, a send later, mail rules, a reminder to follow up,
  that Proton does not hold), and content kept only by Cera (notes on a message, local folders, contact fields
  neither Proton nor the other store has a place for).
- **Waiting work is never lost and never silent:** a change waiting to reach a store (mail sent offline, held by
  the SDK's queue as in Proton's own apps; a sync's changes) is written to the core's encrypted store as it is
  queued, shown as waiting, and taken up again at the next start. Quitting while work waits says so ("Cera is still
  syncing 12 contacts. Quit anyway?"); quitting anyway leaves it for the next start, lost only with the computer.
- **Reminders** fire only while Cera runs: the alarms are Proton's and no content is lost, so Cera says plainly that
  reminders need it running and offers Open at Login.

## The system's calendars and contacts

Cera's data stays in Cera's encrypted stores. Three ways out, each the person's choice (maintainer, 2026-12-26):

- **Import and export, with the basics.** Contacts as vCard, events as iCalendar (ICS), from and to files the
  person picks. In the core (`cera-contacts` writes and reads the cards; the calendar's iCal through the SDK's
  `mail-ical`), so both apps do the same: an export writes the decrypted card or event, an import creates them as the
  window would, one at a time and paced (PRINCIPLES.md, 13), naming those it skipped and why.
- **The system's calendar, opt-in.** A setting, off by default, that mirrors chosen calendars into
  the system's calendar store so the desktop shows them: Evolution Data Server on Linux (GNOME's top bar clock reads
  it; built, below), the clock's calendar on KDE Plasma (its events come through Akonadi, the PIM events plugin; not
  built), and EventKit on the Mac (built, below), only into calendars Cera makes in the Mac's local source, never one
  that may be iCloud's, which would send the copies to Apple (docs/design/mac-process-model.md, 6). The setting says
  plainly that it copies decrypted events out of Cera's encrypted store.
- **Syncing contacts and calendars with the system's own.** Contacts and calendars in from an address book or a
  calendar that is the person's source of truth are built on GNOME and the Mac ("Contacts in from the system" and
  "Calendars in from the system", below); the rest is later: the same for Akonadi, contacts and calendars out from Proton, and two-way once that is designed. Cera only carries content between stores that each keep it ("What Cera may keep itself").

The guards every sync has, against the ways a sync loses content on its own:

- **An empty source never empties the other side.** A store that suddenly shows nothing (signed out, switched off)
  stops the sync; deleting more than a few items asks first, and a vCard or ICS backup of what would go is written
  before.
- **One source of truth per address book or calendar** for a one-way sync, chosen by the person; an edit made on the
  copied side is shown as such and kept as a conflict, never overwritten in silence.
- **Two-way sync keeps a record of what was last in step,** in the core's encrypted store; should it be lost, the
  next sync only adds, never deletes, so a rebuild removes nothing.
- **Paced** into Proton as all of Cera's requests are (PRINCIPLES.md, 13), with the waiting changes kept and shown as
  above.

Prepared now so that later work needs no change of design:

- **One mirror in the core, a store adapter per platform**, as the keyring is: the core walks a calendar's or address
  book's changes (the same store and event loop the windows read) and calls a trait; `cera-linux` implements it over
  EDS (and Akonadi on Plasma, later), `cera-bridge` over EventKit and Contacts (later). The core keeps which system
  item is which in its own encrypted store, and each item carries Cera's mark (its source, and an `X-CERA-ID`), so
  turning the mirror off, or signing the account out, takes away exactly what Cera wrote and nothing else.
- **Per account, per calendar or address book, off by default.** An account signed out by Proton loses its copies
  with its mail, as the SDK wipes it (Signing in).
- **Stable IDs and standard formats:** the mirror and the export write the same vCard and ICS, keyed by Proton's IDs
  (an event's UID and occurrence, a contact's UID), so an export, a mirror and a later two-way sync agree.
- **Flatpak impact:** the mirror needs a D-Bus name the sandbox does not give by default (EDS's source registry,
  `org.gnome.evolution.dataserver.Sources5`; Akonadi's later), which the manifest asks for; import and export go
  through the file chooser portal and need nothing more.

### The events mirror (built for GNOME and the Mac)

`cera_core::calendar::mirror` is the mirror; `cera_linux::eds` its store on Linux; `linux/cera/src/system_calendar.rs`
runs it; `preferences/system.rs` is the setting (DESIGN.md, "Events in the system calendar").

- **The trait,** `SystemCalendar`: `held(key)` (the IDs a copy holds, by Cera's mark), `put(place, events, remove)`
  (one step that puts and takes away, making, naming and colouring the copy as needed), `back_up(place, ids)`,
  `clear(key)` and `copies()` (every copy with Cera's mark, of every account). Each call is asynchronous and may be
  slow; the mirror makes them from its own task on the runtime, never a window's.
- **Reading the store only.** A pass reads each chosen calendar's kept events (`store::kept_rows`), the ranges fetched
  and whether the calendar is whole, and decrypts with the bootstrap the store keeps (`unlocked_kept`, no fetch, no
  second try with a fresh bootstrap as a window's read makes). An event the store holds only by its times stays in the
  copy as it was until a window or the fill brings it whole; a calendar whose keys the store lacks waits. Budget:
  `guard::the_system_calendar_asks_proton_nothing`, 0.
- **Changes since a point** are a diff against a record in the account's store (`cera_system_calendar_copied`: each
  event's print, a SHA-256 of Proton's event as kept and of the writer's version, its span, and whether it was shown),
  begun from what the copy holds: new or changed events are put, those in the copy that the store lacks go. The
  choices are `cera_system_calendar_chosen`, per account. The mirror follows the store's watch on the events, the
  calendars' list (names, colours) and the choices, and waits for two quiet seconds (at most thirty) after a ring, so
  a fill or a poll makes one pass; and looks every ten minutes with no ring (a copy removed in another app is made again).
- **The guards, each met:** an empty source never empties the other side (a calendar whose store holds nothing while
  its copy holds events asks, whatever the count); an event goes only when the store is known to lack it (the
  calendar whole, or a fetched range touching its span: a calendar forgotten by Proton's Refresh, or read in part,
  never loses its copy's other events); more than ten going at once ask (`ASK_ABOVE`), as does a chosen calendar gone
  from the account's list; once the person agrees (Preferences' Remove…, or the notification that opens it), an
  iCalendar backup of what goes is written first; every account is a key (a copy's key is
  `<account tag>-<calendar tag>`, SHA-256 tags that name neither, and a pass touches only its own account's copies);
  turning a calendar off takes its copy away without asking (the setting said so), and signing out takes the
  account's (`remove_copies`), with any copy of an account Cera no longer knows taken away at the next start
  (`remove_strays`). Tested: `mirror` unit tests (the plan and the guards) and `tests/core/system_calendar.rs`.
- **A crash or a quit mid-write:** `put` is whole or not at all, and the record is written after it; since a pass
  begins from what the copy holds, a record behind the copy puts the same again, and a copy behind the record is
  written again.
- **What a copy holds:** each event's VEVENT as the export writes it (`edit::ics`), without its reminders (Cera's own
  notifications ring them; the copy's would ring twice) and without invitations the person declined; with its
  `X-CERA-ID`, Proton's event ID. A recurring event and its changed occurrences are each their own VEVENT, by UID.
- **On EDS:** each copy is a file of Cera's own, `$XDG_DATA_HOME/cera/system-calendar/<key>.ics` (0600), written to a new
  file renamed over the old, and an EDS source of the `local` backend under "On This Computer" that reads it,
  `[Local Backend] CustomFile=` and `Writable=false`, so EDS holds it read-only (GNOME Calendar and Evolution refuse a
  change) and reloads it when it changes, telling its readers only what changed (EDS's `e-cal-backend-file.c`,
  `reload_cal` and `notify_changes`). The source is made with the registry's `CreateSources`, renamed or recoloured
  with its `Write`, and taken away with its `Remove`, over the session bus (zbus); its UID is `cera-<key>`
  (`cera-dev-<key>` for a build of one's own). Cera never opens a calendar through EDS's calendar factory. Time zones
  are named as Proton names them (IANA), which EDS resolves from its own list; no VTIMEZONE is fetched for a copy.
- **Flatpak:** `--talk-name=org.gnome.evolution.dataserver.Sources5` (in `linux/flatpak/dev.hviid.Cera.yml`), the same
  name GNOME Calendar's own Flatpak talks to. It lets the app list, make and remove the person's EDS sources, more than
  the mirror needs; accepted because the mirror is opt-in and the alternative (writing EDS's sources folder) needs the
  host's files. The calendar file sits in the sandbox's data folder, `~/.var/app/dev.hviid.Cera/data/cera`, at the same
  path for the host's EDS.

**The mirror on the Mac** (MP2, 2027-01-01; DESIGN.md, "Events in the system calendar"). The same mirror, run in the core
process (`cera_core::system_mirror::Mirrors`, one follow task per open account, started by `remote::system`), over
`cera_core::calendar::event_store::RecordCalendar`, a `SystemCalendar` over a store of records: `EventStore`, which
cera-bridge's `SystemCalendars` carries to Swift's EventKit adapter (`mac/Core/SystemCalendars/`). Swift does EventKit's
plain operations only; the iCalendar text is read into records and written out of them in the core
(`calendar::records`), which decides everything else.

- **Only On My Mac** (PRINCIPLES.md, 5). A copy is a calendar Cera makes in EventKit's source of kind `local`, taken by
  its kind alone, never by its title (which is "Default") nor the default calendar's source; Swift refuses to make one
  anywhere else, and to write into a calendar no longer in that source. A Mac with no local source shows the rows off
  and says why (`system_calendars::NO_LOCAL`: "This Mac has no calendars kept on it alone (On My Mac), so Cera copies no
  events into it…"), and nothing is written. Full access
  is asked for when the person turns a row on, never by reading the page. **Not proved:** that the local source stays
  once iCloud's calendars are on (the test VMs have no iCloud); a Mac where it goes only loses the mirror.
- **Cera's mark is a mapping file,** since EventKit's records carry no property of Cera's: `system-calendar/<key>.json`
  in the core's data folder (the folder 0700, the file 0600) holds the copy's calendar ID and, per Proton event, the
  record's ID (and a changed occurrence's time). IDs only, nothing of an event. `copies()` is the files; `clear` takes
  the calendar away with its events, then the file.
- **Whole or not at all.** A `put` stages its removals and new records uncommitted, writes the new records' IDs into
  the mapping (`staged`) before EventKit's commit, and notes them after it; a write cut short is settled at the next
  `put` by asking EventKit which of those IDs it holds, so no record is written twice
  (`a_write_cut_short_is_never_written_twice`).
- **A series is one record with its rule,** its exceptions taken out of it and its changed occurrences changed on it
  once written (`amend`). So the store says `series_whole`, and the mirror gives it every part of a series any of whose
  parts changed (`mirror::with_whole_series`). A rule EventKit cannot hold (by hour, minute or second) is written as its
  first occurrence alone and said in the log.
- **Times:** an all-day event from the Mac's midnight of its first day to the last second of its last, as EventKit
  keeps it; a timed event in its zone; a floating time with no zone, read in the Mac's.
- **Not read-only:** an app cannot make an EventKit calendar read-only, so Calendar lets the person change a copy, and
  the next change in Cera writes over it, as the setting's words say.
- **The guards are the mirror's:** going events read back from the copy into an iCalendar backup in
  `system-calendar/backups` first, more than ten asking, a signed-out account's copies gone, and, at the first list of
  accounts, the copies of an account Cera no longer knows taken away. Budget:
  `guard::the_macs_system_calendar_asks_proton_nothing`, 0. Tested in `tests/core/mac_calendars.rs` over a fake store
  that keeps records as EventKit does, and through the core process in `tests/core/mac_system.rs`.
- **The Sync page's rows** are the core's (`settings_page::mirror_rows`): Show Events… asking first with the words that
  copies leave Cera's encryption, then each calendar's switch, Stop Showing, and the removals held with Remove….
- **Checked on test VM 2** with lab account A (2027-01-01): its calendar written under On My Mac, a weekly series one
  repeating record, events synced into Proton from another calendar mirrored back within seconds and taken out again
  when deleted there, and Stop Showing taking the calendar and the mapping away, with no request to Proton.

**Contacts in from the system** (GNOME, 2026-12-28; DESIGN.md, "Contacts from the system"). One way, into one account
per address book, the system's book the truth for what it holds. The platform reads; the core decides and asks:
`cera_linux::eds_contacts` lists Evolution Data Server's address books (the source registry's sources with an
`[Address Book]` section, switched on) and reads one whole over D-Bus (the address book factory's `OpenAddressBook`,
then the backend's `Open`, `GetContactList` for every contact, `Close`), never writing to it; each card becomes a
`SystemCard` by its EDS UID. `OpenAccount::sync_from_system` (`contacts/sync.rs`) compares the cards with the account's
record and the store, asking Proton nothing for that, and asks only for what changed. The guards, each with its test in
`tests/core/system_contacts.rs`:

- **Cera's mark, so nothing is made twice and nothing else is touched.** A copy's UID is `cera-system-<book>-<contact>`,
  two tags of SHA-256 of the book's and the contact's EDS IDs that say nothing of either (`proton_uid`). Copies are made
  and changed by 2C's request, `POST contacts/v4/contacts` ten to a request, with `Overwrite`, so Proton puts the card in
  place of the one with its UID: a run stopped between Proton's answer and the record (a quit, a crash) is put in place
  of on the next run, never made twice; each answer is kept in the store as an import's is. Only contacts with the
  book's mark are read, changed or deleted (`a_contact_the_system_never_had_is_never_touched`,
  `a_contact_made_by_cera_is_known_again_and_never_made_twice`).
- **What was last in step** is the record, Cera's tables in the account's own store (`cera_contacts_from_system_books`,
  the books chosen; `cera_contacts_from_system`, per system contact its name, Proton ID, a key of the system's card as
  last written, a key of what was written and Proton's `ModifyTime` of it), so it is encrypted with the mail and goes
  with the account. A key is SHA-256 of the card's properties as written, sorted, less the UID, `REV`, `PRODID` and
  Proton's own (`CATEGORIES`, `KEY`, `X-PM-*`), so a card read back from Proton's signed and encrypted parts has the
  key of what was sent. Should the record be lost (the book turned off and on), the next run only adds: a copy found by
  its mark that matches is noted with no request, one that differs is a conflict, and nothing is deleted.
- **An empty source never empties Proton.** A book that shows no contacts, or cannot be read (EDS not there, the book
  removed), stops the run before anything is planned (`an_empty_or_unreadable_book_never_empties_proton`); a card that
  cannot be read is skipped, never taken for a deletion.
- **A large deletion is asked first, and every deletion backed up first.** More than `LARGE_DELETION` (5) at once wait
  until the person says yes to those contacts (Preferences' Delete…); the rest of the run goes on. Before any deletion
  the contacts that go are written from the store as one `.vcf` (the export's own writer) into the data folder's
  `system-contacts/backups`, named for the book and the time, the folder 0700 and the file 0600; a contact whose card
  the store cannot give whole is not deleted, and a backup that cannot be written stops the deletion
  (`a_large_deletion_is_asked_first_and_backed_up_first`). The deletion is the SDK's queue, as the window's.
- **An edit on the copied side is a conflict, never overwritten in silence.** A copy whose `ModifyTime` moved on has its
  card read from the store and its key compared; a change is written against Proton's fresh copy (one `GET`, as
  `update_contact` and the web app's edit read it), so a change made in Proton that the event loop has not brought yet
  is found too. Changed in Proton, deleted in Proton, or deleted from the book after a change in Proton: held as a
  `Conflict` until the person takes the system's or Proton's (`resolve_system_conflict`, which only writes the record;
  the next run acts). Proton's own are kept on a change: the copy's groups, and an address's pinned key and sending
  preferences with that address, by 4B's merge rules (`merge_cards`)
  (`a_change_made_in_proton_is_a_conflict_and_never_written_over_in_silence`, `taking_the_systems_side_writes_it`,
  `deletions_on_either_side_with_a_change_on_the_other_are_conflicts`).
- **Not the system's to say in Proton:** a book's `CATEGORIES` (Proton's groups are its own), `KEY`, `X-PM-*`,
  Evolution's `X-EVOLUTION-*`, `REV`, and a `PHOTO` that is a `file:` URI is not sent as it is (EDS keeps a local book's pictures as files): the
  GNOME app reads the file, shrinks it to the web app's 180 px and the card goes with the picture inline (`with_photo_files`),
  and a file that cannot be read or is not a picture leaves the card without one. A card Proton refuses is noted with why and asked again only once the book's card changes
  (`a_refused_card_is_named_and_not_asked_again`).
- **Every account is a key:** a book is chosen in one account's store, the record is that account's, and Preferences
  lets go of a book in one account before choosing it in another
  (`a_book_syncs_into_the_account_it_was_chosen_for_alone`).
- **Paced and in the background.** `crate::system_contacts` runs each account's chosen books one after another on the
  core's runtime, 40 seconds after the accounts open, then as a book changes (below, "Following the system's changes"),
  every 15 minutes for a book whose changes are not heard, and at once on a choice in Preferences; two runs never
  overlap, nor run while the request guard has stopped anything or on a metered connection unless the person asked. Requests are `SYNC_GAP` (2 s, the import's) apart. A quit part way leaves Proton and the record consistent
  (each batch noted from Proton's answer), and quitting while a run is under way asks first.

**On the Mac** (MP, 2027-01-01): the core process runs the same sync, its runs and their state the core's
(`cera_core::system_contacts::Runner`, with the words Settings says them in, which GNOME's Preferences reads too), over
the Contacts framework (`mac/Core/SystemContacts/`, cera-bridge's `SystemContacts`): each container is a book ("On My
Mac", iCloud's, an account's), each contact its card as `CNContactVCardSerialization` writes it, read without unifying
linked cards, and named by the contact's `identifier`, since the card carries no UID; a card that cannot be written out
stops the book's read, so it is never taken for a deletion. `remote::system` follows the accounts served: the first run
40 seconds after they open, then every 15 minutes, not while the guard has stopped anything or the platform holds the
background back (Low Power Mode, a constrained network). The person is asked for the contacts only by Settings, Sync,
Show Address Books…, never by reading the page; macOS asks in Cera Mail's name (docs/design/system-calendars.md, "On
the Mac"), and a refusal is said with where to allow it. The Sync page's rows are the core's (`settings_page`,
`book_rows`): each book offered to each account with "Sync “On My Mac” into Proton?" asked first, its line, Stop
Syncing, the deletions held with Delete…, each conflict's choice, the contacts not copied and the backup. Tested through
the core process in `tests/core/mac_system.rs`.

What it costs Proton (`guard.rs`, `contacts_from_the_system_keep_to_their_budget`): a first sync of 120 contacts 12
requests, as the web app's import of them; a contact changed in the book 2 (the fresh copy, the card put in place), as
the web app's edit; contacts deleted from the book 1 however many; each again with nothing changed, nothing. A card the
store lacks for a comparison is fetched once, as opening it would. On top of these, the SDK's event loop fetches each
contact made or changed when Proton's event for it comes ("Using the SDK"), as the web app's loop does for up to six
(`SYSTEM_CONTACTS_ANNOUNCED`) and more than it for more. Checked on the GNOME VM with lab account A (2026-12-28): four contacts made, 1 request; a run with nothing
changed, none; one added, one changed and one deleted in one run, 3 (the fresh copy, one batch, one deletion, the
deleted contact saved first); the book emptied, the run stopped and nothing deleted. **Flatpak impact:**
`--talk-name=org.gnome.evolution.dataserver.Sources5` and `--talk-name=org.gnome.evolution.dataserver.AddressBook10`
(the backend answers on a name the factory gives, as the answer to the app's call); the backups sit in the sandbox's
data folder.

**Calendars in from the system** (GNOME, 2026-12-29; DESIGN.md, "Calendars from the system"; the rules for repeating
events in `docs/design/system-calendars.md`, the orchestrator's choice of 2026-12-29, confirmed by the maintainer, 2027-01-01, D-0035). The twin
of the contacts' sync: one way, from a calendar of this computer's into one chosen Proton calendar of one account, the
system's calendar the truth for what it holds, with every guard above. `cera_linux::eds_calendars` lists EDS's
calendars (the registry's sources with a `[Calendar]` section, switched on, less the events mirror's own `cera-`
sources) and reads one whole (the calendar factory `org.gnome.evolution.dataserver.Calendar8`'s `OpenCalendar`, then
the backend's `Open`, `GetObjectList("#t")`, `Close`), never writing to it. `OpenAccount::sync_calendar_from_system`
(`calendar/from_system.rs`) does the rest from the iCalendar texts, asking Proton nothing to plan:

- **A series is the unit.** The texts are unfolded and grouped by UID (rule 1): the series and its changed occurrences,
  a cancelled occurrence made an `EXDATE` (rule 5), a `RANGE=THISANDFUTURE` occurrence made Proton's split (rule 7:
  the old series ended with an `UNTIL` at the end of the day before in its zone, a new one under `<uid>_R<RECURRENCE-ID>`),
  an occurrence with no series an event of its own (rule 10). Each series is read by the import's own `prepare`, so a
  series reaches Proton exactly as an imported file's would (zones, rules within Proton's limits, reminders by
  `getSupportedAlarms`); what it leaves out (a rule, `RDATE`s, a reminder) is named, never dropped in silence.
- **Cera's mark.** A copy's UID is `cera-system-<calendar>-<event>` (two SHA-256 tags, `proton_uid`); a split's keeps
  its series' mark with the same `_R` suffix. Only events with the calendar's mark are read, changed or deleted.
  Finding them needs the event's UID, which the calendar's store did not keep apart: `cera_calendar_uids` (calendar, event,
  UID) is written beside each event the store keeps (`store::keep_uid`), with the event's raw JSON read for one kept
  before it.
- **What was last in step** is the record in the account's store (`cera_calendars_from_system_chosen`, the calendars
  chosen and into which; `cera_calendars_from_system`, per system series its name, a key of the system's texts as
  written less `DTSTAMP`, `SEQUENCE`, `LAST-MODIFIED`, `CREATED` and EDS's and libical's `X-` fields, and per part its
  Proton ID, a key of what was written and Proton's `ModifyTime`). A part's key is SHA-256 of its fields as Proton's
  signed and encrypted parts give them back, with its notifications, so a part read back has the key of what was sent.
  Lost (the calendar chosen again, or into another), the next run only adds (rule 11).
- **Sent as the import sends.** New and changed parts go through the import's own sender (`importing::Sender`, `PUT
  calendar/v1/{id}/events/sync`, ten to a request with `Overwrite` and `IsImport`, the series before their changed
  occurrences, linked as `link_edit` links them); a run stopped between Proton's answer and the record is put in place
  of on the next run, never made twice. Each answer is noted in the record as it comes. An answer under a new ID has the
  old one forgotten in the store, so the store never shows the event twice. Deletions go ten to a request
  (`{ID, DeletionReason: 0}`, the edit path's `sync_answer`). A refusal says Proton's reason (the import's sender now
  gives each part's error, where it gave a bare failure).
- **Conflicts for the series.** A part whose `ModifyTime` moved is read (the store, else one `GET` of the event, as
  opening it would) and its key compared; a changed part, a part of the mark that the record lacks, or one Proton no
  longer has, holds the whole series as a `Conflict` naming its parts until the person takes the system's or
  Proton's (`resolve_calendar_from_system`, which writes the record only; the next run acts). A run plans once, then
  sends for minutes, so each batch is checked again just before it goes: under the account's edit lock
  (`OpenAccount::editing`, which the window's edits and the local DAV server's take), held through that batch's
  request and never for the run, each of its series is read again from the store (`store::uid_rows_of`, by UID, no
  request), and one changed since the run planned, in the window or by another app, is the same conflict, with
  nothing sent for it.
- **Backed up first, asked first.** Whatever part Proton has that is about to be put in place of or deleted is written
  first as one `.ics` (the export's writer, with its reminders) into `system-calendars/backups`, 0700 and 0600; a series
  that cannot be read whole is left as it is, and a backup that cannot be written stops every replacement and deletion.
  More than `LARGE_DELETION` (5) deletions at once, each `EXDATE` counting as one, wait for the person's Delete….
- **Every account is a key:** the choice and the record are one account's; Preferences lets go of a calendar in one
  account before choosing it in another, and choosing another Proton calendar forgets the record.
- **Paced, in the background, with its progress.** `crate::system_calendars` runs each account's chosen calendars one
  after another on the core's runtime, 55 seconds after the accounts open (after the contacts' first run), then as a
  calendar changes ("Following the system's changes", below), every 15 minutes for a calendar whose changes are not
  heard, and at once on a choice in Preferences; two runs never overlap, nor run while the request guard has stopped
  anything or on a metered connection unless the person asked. Requests are the import's pause (`SYNC_GAP`, 300 ms)
  apart, and each answered request moves Preferences' "Syncing: N of M steps".

The tests are `tests/core/calendars_from_system.rs`, against a fake calendar that keeps its events: series before
occurrences, an empty or unreadable calendar, one occurrence sent alone and a series whole, `EXDATE`s asking past
five, changes in Proton to the series or one occurrence, deletions on either side, the split, what Proton cannot hold,
the record lost, an edit made in the window during a run, and the progress. What it costs Proton (`guard.rs`, `calendars_from_the_system_keep_to_their_budget`):
a first sync of 2,000 events (1,800 events, 200 weekly series, 100 of them with a changed occurrence) 211 requests, the
calendar's keys and 210 batches, as the web app's import of them; an occurrence changed 1; a series' rule changed 2 (the
series, then its changed occurrence); three events deleted 1; each again with nothing changed, nothing. Checked on the
GNOME VM with lab account A (2026-12-29), a local EDS calendar of three events, an all-day event and a weekly series
with a reminder and a moved occurrence: the first run 2 requests (the series, then the moved occurrence), the reminder
kept; a run with nothing changed none; an event renamed, an occurrence deleted and an event deleted 3, backed up first;
six deletions held until Delete…; an event changed in Proton held as a conflict with no request, and Use This
Computer's 1. What Proton showed there, and the fake now answers the same: an `Overwrite` puts a new event, with a new
ID, in place of the old one; a deletion's answer names none it took (`{"Code": 1001, "Responses": []}`), only those it
refused; and an `EXDATE` line of several date-times is refused ("Date-time must be localized"), so the import writes one
value to a line as the web calendar does (`vcalParse.ts`), which mends 2C's file import too. How EDS's backends write
"this and following" is seen below. **Flatpak impact:**
`--talk-name=org.gnome.evolution.dataserver.Calendar8` beside the contacts' two names; the backups sit in the sandbox's
data folder.

**How EDS writes "this and following"** (W25P1, checked on the GNOME VM, 2027-01-02, with libecal's
`E_CAL_OBJ_MOD_THIS_AND_FUTURE` on the local backend and on the CalDAV backend over a Radicale server on the VM, no
account of anyone's; Google's backend is the same libedata-cal code, and needs an account, so it is not seen): never
`RANGE=THISANDFUTURE`. The old series is cut by its `COUNT` (8 to 2), with Evolution's `X-EVOLUTION-ENDDATE` parameter
on the `RRULE` (`RRULE;X-EVOLUTION-ENDDATE=20270111T090000Z:FREQ=WEEKLY;COUNT=2`), and the occurrences from the chosen
one on are a new series under a new UID (a SHA-1 of libecal's) with the rest of the count, linked to the old by
nothing. That is rule 7's first case, "as Proton makes it": the old series is a series changed, the new one a series
made under its own mark, in one request; `tests/core/calendars_from_system.rs`,
`this_and_following_as_eds_really_writes_it_is_one_series_changed_and_one_made`, has EDS's texts as it wrote them (the
`X-EVOLUTION-` parameter never reaches Proton). The `RANGE=THISANDFUTURE` form stays handled for a backend that writes
it, though none of EDS's does. On the VM with a running app: a new series seen 5 seconds after it was made (1
request), and the split (`made=1 changed=1`) in 1 request.

**Following the system's changes** (W25P1, 2027-01-02; `cera_core::system_changes`). In place of a run every 15 minutes,
a platform that can say when a source changed gives the runner a channel that rings once for each change
(`Calendars::changes`, `Books::changes`), and the source's own sync runs once the rings have stopped for 5 seconds
(`QUIET`; at most 60 seconds from the first, `MOST`), never twice within 30 seconds (`MIN_GAP`), and while it may not
start (the request guard has stopped something, a metered connection) it waits and is asked again every minute
(`RETRY`), losing nothing. The run reads the one source from the system (no request) and asks Proton only for what
differs, so **a change costs Proton what the change itself costs**: an event added, changed or removed is one
`PUT calendar/v1/{id}/events/sync` (a removal is the deletion in that batch endpoint, its backup a file); a contact
changed is two (`GET contacts/{id}`, the card as Proton has it now, so that a change made at Proton meanwhile is kept as
a conflict and never written over, then `POST contacts` with the changed card); a contact removed is one
(`PUT contacts/delete`); a ring with nothing different costs nothing. Each is counted, first and again, in
`tests/core/requests.rs` (`a_change_the_system_reports_asks_what_the_change_asks_...` for the calendar and
`a_change_the_system_reports_in_a_book_asks_...` for the book). What the follower does is tested without a wall clock:
the quiet period, the most and the gap in `system_changes`' own tests on tokio's paused clock (`follow_rings`: a burst
is one run a quiet after its last ring, a source that rings all the time runs about once a most and never sooner than
the gap apart), and `tests/core/system_follow.rs` (no gap, each test waiting for a read or the end of a run, never for
a time): one source alone, held back and made later, let go of and chosen again, caught up after the service went away.
Every account is a key: a source is followed for each account it is chosen in (`Runner::follow`, called whenever the
accounts open or close, and after a choice), and no longer once it is not. The timed run stays for what cannot be heard: the first after start covers every chosen source
(what changed while Cera was not running), the later ones only the sources not followed now (`Runner::run_unfollowed`),
which is every one on a platform that cannot say (the Mac's, for now).

**GNOME's part is EDS's views** (`cera_linux::eds_contacts::follow_view`, shared with the calendars): a source is
opened through its factory as a read is, and `GetView` gives a view of every object, whose `ObjectsAdded`,
`ObjectsModified` and `ObjectsRemoved` signals ring the channel. A view sends what the source holds first (seen on the
VM: `ObjectsAdded` with everything, then `Complete`), so the signals are read as one stream, in the order they were sent,
and none counts before `Complete` (or twenty seconds), or a start would run every source. The view ends (and the runner
follows again a minute later, with one run for what was missed) when the service's name changes owner, as when EDS is
restarted (seen on the VM: the run came with the service, 60 seconds after it was killed, carrying a change made while
it was down). Cera only listens: it writes nothing to the system's stores and opens no more of them than it reads.
**Flatpak impact:** none (the same names as the reads; a view is on the backend's own name, reached as the answer to the
call).

**The runs of contacts and calendars from the system are the core's on both platforms** (FP, 2027-01-01). GNOME's
window process holds a `system_contacts::Runner` over `EdsContacts` and a `system_calendars::Runner` over `EdsCalendars`
(the two implement the core's `Books` and `Calendars`, so Evolution Data Server is one platform's store as EventKit is
the other's), where it once had a runner of its own for each in `linux/cera/src/system_contacts.rs` and
`system_calendars.rs`. What stays GNOME's is when a run starts (a glib timer: the first after the accounts open, then
every quarter of an hour, never while the request guard has stopped anything nor on a metered connection, unless the
person asked), and carrying the runner's `told` channel to Preferences' window thread. The state, the words, the one
run at a time, the deletions waiting for a yes and the conflicts are the runner's, so the two platforms cannot differ,
and the budgets of `guard.rs` (5E, 6H) hold for both. Flatpak impact: none (the same two bus names as before).

**Calendars in from the system on the Mac** (MP2, 2027-01-01; DESIGN.md, "Calendars from the system"). The core process
runs the same sync (`sync_calendar_from_system`), its runs and their state the core's (`cera_core::system_calendars::Runner`,
with the words Settings says them in, which GNOME's Preferences reads too), over EventKit through
`calendar::event_store::RecordCalendars`: Swift gives each calendar's occurrences and its series' records, and the core
writes the iCalendar texts the sync reads (`records::texts_of`). A series is its record with its rules, UID
`calendarItemExternalIdentifier`; a changed occurrence (`isDetached`) its own VEVENT with a `RECURRENCE-ID`; and since
EventKit keeps no trace of a deleted occurrence, the core expands the rule (`cera_calendar::recurrence`) over the span
it read, 2000-01-01 to ten years ahead, in spans of three years (EventKit lists four at most), and each occurrence the
rule gives that is neither listed nor changed is an `EXDATE`; none within two days of the span's ends is counted, so a
zone's shift never makes one. A series whose record cannot be read stops the calendar's read, so none of its
occurrences is taken for deleted. The mirror's own calendars are never offered. The first run 55 seconds after the
accounts open, then every 15 minutes and at once on a choice, not while the guard has stopped anything, the platform
holds the background back, or before the person has allowed the calendars (Show Calendars…; write-only access counts
as refused). The rows are the core's (`settings_page::calendar_rows`): each calendar offered with Sync Into (each
account's Proton calendars, each asking first), its line, Stop Syncing, the deletions held with Delete…, each
conflict's choice, the events not copied in full and the backup. What it costs Proton (`requests.rs`,
`the_macs_calendar_synced_into_proton_asks_its_writes_and_again_nothing`): a weekly series with a moved occurrence and a
single event 3 (the calendar's keys, the series with the event, then the moved occurrence); an occurrence deleted in
Calendar 2 (the series with its exception, then its moved occurrence), backed up first; each again nothing. Tested in `tests/core/mac_calendars.rs`. Checked on test
VM 2 with lab account A (2027-01-01): a calendar under On My Mac with an event and a weekly series made in Proton with
one request (`PUT calendar/v1/{id}/events/sync`), the event renamed and an occurrence deleted in Calendar one more
(the series with its new `EXDATE`, the backup written first), and the calendar emptied stopped with none; the
requests a minute were those of the accounts' own loops meanwhile (8 or 9, 19 to 21 in a start's first). **Flatpak
impact:** none; GNOME's Preferences now takes its words and its calendars' state from the core.

### This computer's reminders (D-0082, on the Mac only: D-0130)

The Calendar window shows the reminders this computer keeps (DESIGN.md, "Reminders"): Apple's Reminders, on the Mac only. GNOME's own
Calendar shows no tasks, so Cera on GNOME shows none (PRINCIPLES.md, 14; D-0130). They never reach Proton, which has no tasks, and no Proton request is
made for them: `tests/core/reminders.rs` turns them on through the core process, rings, undoes, opens a popover,
edits, drags, makes and deletes one, and counts no request on the fake Proton.

- **The rules are the core's.** `cera_calendar::reminders` says which show (those with a date, completed ones a year
  back), where (at their time or in the all-day row), their words (the pill's title and marks, the ring's words, what
  a screen reader says, each change's toast), what a drop means (quarter hours in the hours, days in the all-day row or
  Month, a time gained or lost between them) and how a repeat moves on (a plain daily, weekly, monthly or yearly rule
  moves its date on when rung, as Reminders does; a rule of the store's own is kept as it is and the reminder
  completed). Nothing reads or writes a VTODO any more (`reminder_text` was deleted with its last caller, D-0137), and no
  flag is read or written: an `X-CERA-FLAGGED` an earlier Cera wrote into a person's task list is left in the text as it
  was (D-0110).
- **One service, one store trait.** `cera_core::reminders::Reminders` holds the setting (Show Reminders, off by
  default, in the core process's settings file), reads the store for the days
  laid out, keeps the one Undo of the last change, and rings when anything changed; the window's one Undo takes the
  newer of it and the events' (`last_change`). The platform gives a `Store` (access and asking, lists, reminders in a
  range, write, make, remove, show in the system's app, the app's name, the sidebar's heading). A reminder has no flag: EventKit keeps none, and Cera adds no field of its own
  (D-0110). `MemoryStore` is the tests'.
- **The Mac: EventKit in the core process** (`mac/Core/SystemReminders`, behind cera-bridge's foreign trait
  `SystemReminders` and its adapter `Reminding`). Asked only when the person turns Scheduled Reminders on, with
  `EKEventStore.requestFullAccessToReminders` (macOS 14 and later; the core's Info.plist has
  `NSRemindersFullAccessUsageDescription`, and the sandbox's calendars entitlement covers reminders); read with
  `predicateForIncompleteReminders(withDueDateStarting:ending:calendars:)` and
  `predicateForCompletedReminders(withCompletionDateStarting:ending:calendars:)` through `fetchReminders(matching:)`,
  their dates as `dueDateComponents` (a day's reminder has no hour), a repeat as an `EKRecurrenceRule`; written with
  `save(_:commit:)` and `remove(_:commit:)`; followed through `EKEventStoreChanged`. Show in Reminders opens the
  reminder's `x-apple-reminderkit://REMCDReminder/<id>` link, else the app.
  **EventKit keeps no flag** (`EKReminder` has priority and no flag; Reminders' own flag is set through Show in
  Reminders), so none is shown (D-0110). **A trap:** after the person allows access, `EKEventStore.authorizationStatus(for: .reminder)` keeps
  saying "not determined" in the same process until it starts again (macOS 27, found on the VM 2027-01-02); the
  adapter keeps the request's answer and makes its store again. The system calendars' adapter
  (`mac/Core/SystemCalendars`) has the same trap for `.event` and the same answer: it keeps the grant the request gave
  and reports it as allowed while the status says "not determined".
- **Flatpak impact: none.** GNOME reads no task list, so the Flatpak asks for nothing of Evolution Data Server's for
  reminders (its `--talk-name` lines are those Calendars from the System, Contacts from the System and the events
  mirror already need); what the app built on 2027-01-02 for task lists needed no permission of its own. A Flatpak
  has no Show in Evolution either way. On the Mac, nothing beyond the usage string.

## The local CalDAV and CardDAV server

Programs on this computer that cannot speak to Proton (Thunderbird, GNOME Evolution, a DAV client of the person's
own) read and change an account's calendars and contacts through Cera, as Proton Bridge serves mail (Bridge has no
CalDAV or CardDAV). Off until the person turns it on, per account (DESIGN.md, "Calendars and contacts for other
apps"). `cera_core::dav` is Cera's own small DAV layer, written from the RFCs (4918 WebDAV, 4791 CalDAV, 6352
CardDAV, 6578 sync-collection, 6764 `.well-known`) rather than a framework, with RustiCal's handling of real clients
as the reference; it has no GTK and nothing of one platform, so the Mac takes the same server through the bridge.

- `dav::xml` reads a request's XML; `dav::write` writes a multistatus and a refusal's body; `dav::handler` answers
  each method over a `Backend` (one account's collections); `dav::server` is the HTTP (`hyper`, HTTP/1.1 only);
  `dav::credentials` makes and keeps each account's username and password; `dav::account` is the `Backend` over an
  open account, with `calendar::dav` and `contacts::dav` its two halves; `dav::state` keeps, in the account's own
  store, each item's name, UID and last ETag and a count per collection that the sync tokens are made from.
- **The places.** `/.well-known/caldav` and `/.well-known/carddav` lead to `/dav/`, whose `current-user-principal`
  is the account signed in as, `/dav/<account>/`; its `calendar-home-set` is `/dav/<account>/calendars/`, each
  calendar `/dav/<account>/calendars/<calendar>/` with its events as `<uid>.ics`, and its `addressbook-home-set`
  `/dav/<account>/contacts/`, the one address book `default/` with its cards as `<uid>.vcf`. `<account>` and
  `<calendar>` are tags of Proton's IDs that name nothing; another account's path is not found. An item a client
  made keeps the name it gave. `/dav/` gives the signed-in account's `calendar-home-set`, `addressbook-home-set` and
  `calendar-user-address-set` too, since macOS's client takes the path it is given as the principal and never follows
  `current-user-principal` (measured, docs/design/system-calendars.md, "On the Mac").
- **Supported:** `OPTIONS` (`DAV: 1, 3, calendar-access, addressbook`); `PROPFIND` at Depth 0 or 1 (a missing
  Depth and Infinity are taken as 1, as SabreDAV takes them), naming at most 200 properties (`xml::MAX_PROPS`, each
  once however often it is named), with `current-user-principal`, `calendar-home-set`, `addressbook-home-set`,
  `calendar-user-address-set`, `displayname`, `resourcetype`, `calendar-color`, `calendar-description`, `getctag`,
  `sync-token`, `getetag`, `getcontenttype`, `supported-calendar-component-set` (VEVENT), `supported-report-set`,
  `current-user-privilege-set` (read-only for a subscribed or holiday calendar, and for an event with guests or an
  invitation), `max-resource-size` and the items'
  data; `REPORT` `calendar-query` (by component, UID and time range), `calendar-multiget`, `addressbook-query` (text
  matches on a property), `addressbook-multiget` and `sync-collection`; `GET` and `HEAD`; `PUT` and `DELETE` with
  `If-Match` and `If-None-Match: *`. `PROPPATCH` answers each property refused (a calendar's name and colour are
  changed in Cera, where every device sees them); `MKCALENDAR` and `MKCOL` are refused. A `PUT` answers with no ETag:
  what Cera keeps is not the client's text byte for byte, so the client reads it back (RFC 4791, 5.3.4).
- **A series is one item:** a recurring event and its changed occurrences are one object, by UID, and a series
  matches a time range from its start on (a superset, which RFC 4791 allows). An event is given as Proton keeps it:
  its reminders as `VALARM`s (none for one with the calendar's defaults), its zones by their IANA names with no
  `VTIMEZONE`, as the system calendar's copies.
- **What the store cannot express is refused by name**, never dropped in silence: a to-do or journal entry
  (`supported-calendar-component`), guests (`ATTENDEE`, `ORGANIZER`: invitations are sent from Cera, which mails
  them), extra dates (`RDATE`), `CATEGORIES`, `ATTACH`, `URL`, a status other than confirmed, a class other than
  public, a change of "this and following" (`RANGE`), a reminder Proton would drop (after the start, from the end,
  repeating, or past ten), a `METHOD`, and words longer than Proton keeps (`valid-calendar-object-resource`). An
  event with guests, or an invitation, is read-only here: listed so, and a change or a deletion refused
  (`need-privileges`, 403) before anything is sent, since Cera's own change or deletion of it mails its guests (an
  update, a cancellation, a reply) and a client does not know that it would. It is known by Proton's list of its
  attendees, and by the event itself (an organizer) for a deletion. A client's own properties and its stamps (`X-`, `DTSTAMP`,
  `CREATED`, `LAST-MODIFIED`, `SEQUENCE`, `TRANSP`) are not the person's and are left out. A card's groups
  (`CATEGORIES`) and pinned keys (`KEY`) are set in Cera, and a card that changes them is refused
  (`valid-address-data`), as is a group card (`KIND:group`) and a picture kept as a file elsewhere; Proton's own
  settings on a card (`X-PM-*`) are kept as Proton has them and not shown. A UID that is another item's is refused
  (`no-uid-conflict`, with the other's href), and an item keeps its UID.
- **Reads cost Proton nothing.** Every listing, query, sync and read answers from the store (`calendar::store`'s
  events, filled whole in the background; the SDK's contacts with every card kept) and the keys already unlocked; an
  event the store knows by its times alone, or a contact whose card has not come yet, keeps its last ETag until it is
  whole. Each collection's record is written only when something changed, so a client polling makes no write either.
  Budget: `tests/core/guard.rs`, `a_dav_client_polling_and_syncing_asks_proton_nothing`, at 0.
- **Writes are the window's own.** An event is made, changed or deleted through `create_event`, `update_event`,
  `delete_event` and the occurrence edits, a contact through Contacts' own requests (Proton's copy read fresh, the card
  put in place, then kept), each through the request guard and the pace as the window's; one write at a time per
  account. A new series with dates taken out of it is made in one ask with its `EXDATE`s, as the web's import makes
  it; a write needing more than ten occurrence edits, each its own ask, is refused (`MOST_EDITS_MADE`). Budget:
  `a_dav_write_costs_what_the_windows_own_edit_costs`, a client's change asking no more than the window's (an event
  made, changed or deleted 1 each; a contact made 2, changed 3, deleted 1).
- **A client's `If-Match` is checked against the store**, so a stale condition is refused with no ask (a client
  retrying one costs nothing). For an event the check and the write are made under the account's edit lock
  (`OpenAccount::editing`), which the window's own edits take too (`update_event`, `delete_event`, `move_event`, the
  occurrence edits, an answer, a reply applied), so the window's edit and a client's cannot come between each other's
  read and write. The sync of calendars from the system takes it for each of its requests, never for a run, and
  reads each batch's series again first ("Calendars in from the system"). A change made on another device and not yet in the store can be overwritten, as it can from the
  window, which edits what the store shows; the event loop keeps the store fresh, so the time in which it can happen is short. Reading the
  event fresh first would cost a request more than the window's edit, which a DAV client's edit, the person's own made
  in another app, may not. A card is checked against the store first too, then again after Contacts' own fresh read,
  which the window's contact edit makes as well.
- **Writes are paced per account:** at most `dav::account::WRITES` (20) a minute, made or refused; past it a write is
  answered 503 with `Retry-After` and asks nothing, so a client looping its writes (re-sending what it read back, a
  retry of a refused change) cannot spend the request guard's budget. Budget: `a_dav_client_looping_writes_is_paced`.

**The security model.** Any process on this computer could otherwise read the decrypted calendars and contacts, so:

- **Loopback only.** The server binds `127.0.0.1` and `[::1]` and no other address (IPv4 alone where the computer has
  no IPv6), and closes a connection from any other peer at once. Nothing listens while no account is served.
- **The port, once used, is kept.** The first start takes `DEFAULT_PORT` (8232), else the first free of the nine after
  it, and remembers it (the `dav-port` setting); from then on only that port is tried, so a client's URL keeps
  working. If another program holds it, Cera does not serve elsewhere: Preferences says that another program holds
  port N, that apps set up for Cera use it and may be giving it their username and password, and offers New
  Password…; turned off and on again once the port is free, Cera serves there again. **This assumes one person per
  computer.** Loopback is open to every user of the computer and to every program of the person's own: the
  credentials keep them from the data, but a program that takes the port while Cera is not listening can read what a
  client sends it, its username and password among them. Cera cannot prevent that with TCP on loopback (as Proton
  Bridge cannot); it never moves silently, so a client is never left talking to whatever holds the port, and says so
  when it happens.
- **Each account's own credentials.** A username (`cera-` and ten letters) and a password (32 letters, 160 bits, in
  groups of four) made from a CSPRNG (`rand`'s thread generator through Proton's crypto, as Cera's other random
  tokens), kept in the keyring through the same `Keyring` the session's key uses (`dav-<user ID>`), found again in
  Preferences whenever the person looks, made anew there (New Password…), and forgotten at sign-out. HTTP Basic or
  Digest, over loopback only: the 401 offers Digest first (RFC 7616, MD5, `qop=auth`, `dav::digest`) and Basic after
  it, since macOS's own client (CoreDAV, behind Calendar, Contacts and Internet Accounts) sends no password by Basic
  over plain http and answers Digest there (measured, docs/design/system-calendars.md, "On the Mac"); every other
  client keeps Basic. Digest adds no protection on loopback, where whoever reads the traffic can read the keyring: it
  is there for the client that asks for it. The server keeps only a SHA-256 of each and, for Digest, the HA1
  (MD5 of username, realm and password, a password to Digest alone), compares a request's with every account's in
  constant time (`subtle`), whichever matches, and serves only the account they belong to. A nonce is the time it was
  made and an HMAC of it under a key made when the server starts, so none is kept; one older than an hour is answered
  `stale=true`, which a client answers again unasked.
- **Wrong credentials are slowed, right ones never.** A request's credentials are checked first and the right ones
  are served at once, always; a wrong one waits `WRONG_WAIT` (1 second) before its 401, at most `WRONG_AT_ONCE` (4)
  waiting at a time and the rest in turn behind them, and a request with none is answered 401 at once. There is no
  lockout: a 160-bit password cannot be guessed, and a lockout would let any local program, or a client still on the
  old password after New Password…, keep every client out.
- **No browser.** DNS rebinding is refused by the `Host`, which must be a loopback name or address on the server's
  port (421 otherwise), and a page's script by its `Origin` (any) or a `Sec-Fetch-Site` other than `none` (403); no
  DAV client sends them.
- **Limits.** A request's head 16 KiB and 10 seconds; its body 4 MiB for an item and 1 MiB of XML, 30 seconds; 32
  connections at once. The XML is read with no DTD (a `DOCTYPE` is refused), no entity but XML's five and character
  references, at most 32 deep and 20,000 elements.
- **Nothing of a request is logged:** not its credentials, path, names, contents or tokens; the log says a method
  and the status answered, and that a wrong password was refused. An error inside Cera is logged by its kind, never
  its text, which may name an event or a contact.

**Kept running** by `dav::local::LocalServer`, the same on both platforms: which accounts are served (each account's
switch in its own store, `dav_on`), listening only while one is, the port file, a port held by another program said in
the Server row's words, and each account's credentials made, made anew and forgotten. GNOME's Preferences runs it from
the window's process (`local_dav.rs`); **on the Mac** the core process runs it (`remote::system`, MP, 2027-01-01), the
credentials in the core's Keychain group, with `com.apple.security.network.server` (measured: the sandboxed core binds
and listens on `127.0.0.1` and `[::1]`, docs/design/system-calendars.md, "On the Mac"). Its rows on Settings, Sync are
the core's (`settings_page`, `serve_rows`): the switch per account, the URL and the username with Copy, the password
with Copy and never drawn (the `copy-secret` act), and New Password…, which asks first.

**Flatpak impact:** none to ask for. The sandbox shares the network (`--share=network`, which Proton needs), and with
it the host's loopback, so a client outside the sandbox or in one of its own reaches the server; the credentials go
through the Secret portal as the session's key does.

## How state reaches the windows

Vox Nubis's 3.0.0 lesson, from the start: **one state per account, in the core, and the windows draw what it says.**

- **The truth is the store:** the SDK's database for mail and contacts, `cera-calendar`'s for calendar. Nothing in a
  window keeps a derived copy of its own (no unread counts in Swift, no list in a GTK model that the core does not
  feed).
- **Views are subscriptions:** a window opens a view (a folder's rows, a thread, a week, a contact list) and gets a
  snapshot, then changes as removals, insertions and changes in place, by stable key, ready for a list that applies
  diffs. Closing the window drops the view.
- **Every change is an action:** archive, read, move, send, save an event, answer an invitation. It is applied to the
  store at once, sent to Proton, replaced by Proton's answer, or undone with a reason if it fails. Writes come only
  from the person's actions, never from watching state (Vox Nubis's review, B1).
- **The bridge is a feed of these views** for Swift, not a function per question.
- **What a window says about itself is the core's too** (`cera_core::states`): `Notice` (offline, Cera stopped, Proton
  waiting, Proton not answering, version refused, auto-reply on) with its words for each window, its rank among
  notices and whether it offers Update; `Standing`, kept in each `OpenAccount` (an account is a key: its notices are
  its own), which holds what Proton last answered of the account (`OpenAccount::note` is told each error a window
  meets, and says whether a notice says it, so the window does not toast it too), and the SDK's network monitor for
  offline; `most_pressing` for a window over several accounts; and `ListState` (loading, rows, empty, held) so that a
  list held out of reach is never "empty". Nothing in it asks Proton: `OpenAccount::notice` reads the monitor and the
  record, and a feed's `Taken::asking` is the view's own flag that a page is on its way, for the "Updating…" indicator
  (caching.md, step 4). Tested: `states` unit tests, and `guard::a_windows_notices_ask_nothing` (a window looking
  300 times and being told of errors asks Proton nothing). The GNOME drawing is `linux/cera/src/states.rs`: one banner
  (`NoticeBanner`), one status page (`page`, `held_page`, `waiting`), and one indicator (`Updating`) that Mail,
  Calendar and Contacts all use. Flatpak: none (no new file, port or permission; Update opens a link through the
  OpenURI portal).

## Notifications and running in the background

- **The core decides** what is worth a notification, for every account (`cera_core::notify`): new mail in the inbox
  or a chosen folder (each account's own choice, Inbox Only, Inbox and Chosen Folders or None, kept in a Cera table of
  the account's store), not already read elsewhere, not sent by the person (Proton's sent flag), not from a muted
  thread, not while that thread is open in front of them, and not a backlog (a first run takes up from now, a later
  one after the newest it decided on); more than three at once from one account make one summary. A reminder at its
  time from Proton's alarms as the store keeps them, once, again after Snooze (five minutes), never more than a minute
  late but for one the store got only after its time while the notifier looked (no gap of more than five minutes
  between its looks, so not asleep): that one is posted when it comes, as long as its event has not begun
  (`one_kept_after_its_time_while_looking_is_posted_when_it_comes`), withdrawn when its event ends or its alarm leaves the store (moved, deleted or cancelled elsewhere). An
  invitation when the person's own calendar holds an event they are invited to and have not answered, which Proton
  put there (its `CreateTime`) after watching began; withdrawn once answered here or elsewhere, cancelled or over.
  Reminders and invitations are one setting each for every account (Cera's own, `cera_core::preferences`). Each
  notification's ID is its account and Proton's ID (`mail/{account}/{message}`, `reminder/{account}/{calendar}/
  {alarm}`, `invitation/{account}/{calendar}/{event}`), so the one posted is the one withdrawn. The platform posts,
  withdraws and answers the buttons through the core's own paths (`act` for Archive and Mark as Read, `answer_event`
  for Accept, Maybe and Decline), with their own budgets.
- **Decided (2026-12-26):** a message read and marked unread again is not news; the next run starts from the newest
  notified (`Notifications::newest`).
- **Deciding asks Proton nothing.** The notifiers (`Notifier` for mail, `CalendarNotifier`) read the store whenever it
  rings, which the event loop and the calendar's own steps keep current; `deciding_notifications_asks_nothing`
  (`tests/core/guard.rs`) holds their every reading to no request. The one fetch for notifications is apart from the
  reading, as AGENTS.md asks: `keep_reminders`, a calendar's next two days of alarms asked when the kept span runs out
  (one page per calendar per two days, as Proton's web calendar asks them, `REMINDERS_KEPT`), and an alarm's event
  when the store lacks it whole: an event made elsewhere comes from the change log with its alarms but only its times,
  so `reminders_kept_until` says the step is due at once rather than when the span runs out (tested:
  `reminders_come_from_protons_alarms`). Only calendars already listed are asked. What the calendar store holds is
  kept current by each account's calendar timer (every 30 s with a window on screen, 60 s with every one behind, every five minutes with none,
  "Calendar", "Kept current"), so a reminder for an event made elsewhere and an invitation sent to the
  person notify within a poll of their being made (seen missing on the lab VM, 2026-12-28, before the poll). A
  reminder due sooner than that poll (an event made elsewhere a few minutes before it starts) comes late, and is
  posted when it comes rather than dropped (seen missing on the lab VM, 2026-12-29; tested:
  `a_reminder_brought_after_its_time_while_cera_looks_is_posted_when_it_comes`); one whose event has begun by then is
  not, as asking the log sooner would be more requests than the person's own use.
- **A Relaxed row's preview line is read from the store, never fetched** (`cera_core::previews`, D-0021, W21P5). The
  list's `Feed` hands each row a `preview`: one line of its message's text, read from `raw_message_body` as the content
  search's index is (the SDK's `StashMessageDataProvider::get_body`, which asks for nothing), a conversation's from its
  newest message in one store read for all the rows lacking a line. A message whose body the store does not hold has no
  line, and its row holds the place for one (the row's height is the same, `Density::preview`). The lines come when
  the SDK's own prefetch (a list's first page, each new message) or the content search's fill stores a body: a watch on
  the `raw_message_body` table (`previews::watch_bodies`, a `TableObserver` as the calendar's) rings once for a burst
  (600 ms), and the rows that had no line are read again; the watch rings once as it begins too, since a body stored
  between the first read and the subscription rang nothing. `tests/core/views.rs`,
  `a_feed_gives_each_row_the_line_of_its_stored_body`, and `tests/core/requests.rs`,
  `a_relaxed_list_shows_its_preview_lines_from_the_store_and_asks_no_more_than_any_list` (the fake expects the one
  request for the body, the SDK's prefetch's, and the list is counted to the same total at Relaxed as at any density).
  On the Mac the line is `MessageLine.preview`, carried only at Relaxed.
- **An invitation's mail is named from the store, never from Proton** (`cera_core::invite_names`, the events flow
  review's R12). Proton's invitation mails carry one generic English subject per kind ("Invitation for an event
  starting on {day}, {date} at {time} (GMT+hh:mm)", "Update for…", "Cancellation of…", "Re: Invitation for…"), and the
  event's `invite.ics` is an encrypted attachment the store does not hold until the message is opened. `read_subject`
  reads the kind and the start from the subject; `OpenAccount::invite_names` finds the event in the person's own
  calendars (`held_events` a few hours around the start: the calendar store only) whose start and organiser (for an
  answer, an attendee) fit the mail, and names nothing if none or two do. The words (`InviteName::row_subject`,
  `notice_title`, `when`) are the core's, so a Mac list or notification says the same; GNOME draws them in a list row
  (`invite_rows.rs`, kept per row and subject, asked again after a minute where the event was not there yet) and in
  `notify::notice::message`. `notify::once::Once` makes one invitation one notice: the calendar notifier and the mail
  notifier see the same event, and the mail's notice is dropped, or withdrawn, once the calendar's is shown; a mail
  not yet matched waits up to 30 minutes for its event, then is posted as Proton named it. Naming asks no request
  (`naming_an_invitations_mail_asks_nothing`; the notifier's budget holds with an invitation mail in the inbox,
  `the_core_process_notifies_asking_nothing_of_its_own`). Left: other languages' subjects stay Proton's; a list row is
  named when read, so a calendar store change does not rename a row until the list is read again.
- **On GNOME** (`linux/cera/src/notifications.rs`): `gio::Notification` through the application, which reaches GNOME
  Shell's `org.gtk.Notifications` outside a sandbox and the Notification portal inside one; one task per open account
  on the runtime follows its two notifiers. A click opens the message in Mail or the event's popover in Calendar
  (the invitation's too, as its home is the calendar). That popover, as one Go To or the tray opens, asks the
  compositor for no grab (`popover::show_unasked`) and closes itself at Escape or a click elsewhere in the window: a
  popover that closes at a click outside needs a grab, which on Wayland needs the app's own last input, and after a
  click on the Shell's banner Cera has none, so the Shell closed it at once (seen on the lab VM, 2026-12-29). Reply opens a reply in a window of its own; Archive, Mark as
  Read, Snooze and the answers work with no window. Reminders go at high priority, not the portal's alarm-clock
  category; Join is offered as the tray offers it, from ten minutes before the event until its end. An account that
  must sign in again says so once, with Sign In…. The lock screen: GNOME Shell shows a notification's words there only
  with the app's "Show Details" on (`details-in-lock-screen`, off by default), and GNotification cannot pass the
  portal's `display-hint`, so Cera adds no setting of its own. What a run posted goes when Cera quits (by its menu,
  the session's end or a signal: SIGTERM and SIGINT quit as the menu does, so shutdown runs) and an account's when it
  closes, since nothing keeps them current after that and a later run cannot know them. GNOME Shell drops the
  notifications of an app with no desktop file: a debug build is `dev.hviid.Cera.Dev`, so a run from the checkout
  posts nothing until one is installed (`lab/gnome-vm/deploy.sh` installs it on the lab VM). **Flatpak impact:** none
  to add; GApplication posts through the Notification portal in a sandbox, which needs no permission, and the
  Flatpak's desktop file is the app's (seen in the Flatpak on the lab VM, 2026-12-28).
- **What a notification says and does is the core's** (`cera_core::notify::notice`), on both platforms: its title
  (the sender by their card's name, "(No Subject)", "Anna invited you to Design review", "Jane Doe must sign in
  again"), the account's label with two or more accounts open (GNOME before the body, the Mac in the subtitle), its
  body ("In 10 minutes · Room 4", the invitation's day and time in the person's clock), its kind's buttons in order and
  their titles, whether it is urgent (GNOME's high priority, the Mac's time-sensitive), its group (a message's
  conversation) and a `Target` for its click and each button: a window to show (a message, the Inbox, an event, a
  reply, a sign-in) or work done with no window (Archive and Mark as Read as `act`'s, Snooze, an answer as
  `answer_event`'s, `OpenAccount::notification_work`), and what is said when that work fails. GNOME maps each target
  to its application's actions; the Mac keeps a notice's targets in its `userInfo` and hands them back with the
  button's key, so one answered after the core quit, or in a later run, is answered as it was posted
  (`notice::answered`).
- **On the Mac** (`remote::notices`, `mac/Core/Notifications/`): the core process follows each open account as GNOME
  does (`running::notifications::follow`), with `Posting::mac`: each message its own notification, grouped by
  conversation (`threadIdentifier`), never a summary; a communication notification (`INSendMessageIntent`, the
  sender's contact photo as the store keeps it, `OpenAccount::notification_photo`, never a logo or a picture from the
  web); reminders time-sensitive. **The next 24 hours of reminders are handed to the system ahead**
  (`running::notifications::AHEAD`, `Told::Ahead`: each alarm still to fire at its time and each snooze at its end,
  `Reminders::ahead`), read from the kept alarms with no request, so they fire though the core has quit; the core
  does not post one again at its time, nor one the system shows or holds from an earlier run (`Handed::not_handed`,
  from `Notices::shown` at the start), and takes back the ones that leave the set. Unlike GNOME's, what a run posted
  stays when the core ends (Quit Cera, or the last app gone with Keep Running in the Background off), since a click or
  a button starts the core again for its answer (mac-process-model.md, 5); a later run does not keep those current,
  and an account's go when it is signed out. The platform's leave to post is asked once an account is there
  (`Notices::allow`: after the first sign-in, or at a start with one), not at each start of the core. A click or a button that shows a window brings forward the app
  whose window it is (Launch Services starts the core for a click when it is not running) and the core carries it
  the place (`Route::Message`, `Route::Event`, `Route::Reply`, `Route::SignIn`, waiting for the app's hello); work
  with no window is the core's, queued until it is open, and a core started for an answer with Keep Running in the
  Background off quits again once it is done. The lock screen is the system's previews setting; in a notification's
  place it says only its kind (`Kind::hidden_words`). Nothing of this asks Proton but a button's own work
  (`the_core_process_notifies_asking_nothing_of_its_own`, `tests/core/guard.rs`).
- **The background's pace is the core's** (`cera_core::running`), so GNOME and the Mac's core process run the same
  steps at the same times: after the accounts open, each account's calendars kept current, the calendar's first look
  at ten seconds and its fill after it (one at a time, `OneAtATime`), the auto-replies at ten seconds, then at thirty
  the content index, the sender pictures (again every twenty minutes) and the contacts' cards (`running::START_UP`,
  each step's call in `running::fills`); the follow loop of each account's notifications (`running::notifications`,
  reminders kept every five minutes, thirty seconds after a failure); one refresh at a time and its sixty seconds'
  wait, the tray's summary every minute, a picture that is not there forgotten after ten minutes, and "must sign in
  again" said once per account (`SaidOnce`). On GNOME the application runs them (`application.rs`); on the Mac the core
  process (`remote::Background`), the notifications among them (`remote::notices`), and the menu bar's summary by
  `remote::menu_bar` (9B).
- **The tray's dot** is unread mail that notifies: unread in an account whose new mail notifies of nothing counts in
  the menu's "Inbox: 12 Unread" but not in the icon (`Summary::quiet_unread`).
- **The event loop slows when no window is open:** 30 s while a window is in use, 60 s behind (PRINCIPLES.md, 12),
  and never sooner than Proton asks its web app to (the `EventLoopInterval` flag's foreground and background, read
  from the flags the SDK keeps as the web app reads them; `cera_core::pace`, `Core::poll_interval_for`,
  `Core::follow_windows`). Proton set none for Cera's client when first looked at (2026-12-26). The Mac's core
  process follows the apps' windows (`ToCore::Windows`, the most in use of its apps': on screen, behind, or none; an
  app that has not said counts as in use), which also pace the calendars' checks and the content fill
  (`the_core_processs_event_loop_follows_the_apps_windows`). GNOME's app paces the event loop by the same windows it
  paces the calendars' checks by (every window of the app, Mail's and the viewers' too: `calendar::windows_changed`
  calls `Core::follow_windows` on each change, the last said winning; `gnome_paces_the_event_loop_by_its_windows`, no
  request made by a switch).
  The SDK fixes its interval when the session is made and runs one timer per account, so Cera carries a patch that
  lets the interval change while it runs (keeping the automatic loop, which also rolls back failed actions and cleans
  up deleted items). The accounts' timers start together, so they wake together.
- **Open at login** is offered once after the first sign-in, off by default (`cera_core::login`, the words and the rule;
  `cera_linux::autostart`, the platform's part): an XDG autostart entry running `cera --background` outside a sandbox,
  the Background portal's autostart in a Flatpak (GNOME 50's portal refuses a program outside a sandbox: "Autostart not
  supported (no AppId detected)", and `SetStatus`: "Only sandboxed applications can set background status", checked
  2026-12-27), a login item on the Mac, as Vox Nubis. `--background` makes the Mail window and keeps it hidden, which
  opens the core and the tray with no window showing. In a Flatpak the switch asks the portal for the leave with
  `autostart` set or not (`cera_linux::portal::request_background`, commandline `cera --background`); the portal
  writes `~/.config/autostart/dev.hviid.Cera.desktop` running `flatpak run --command=cera dev.hviid.Cera --background`
  itself, and an answer without the autostart asked for puts the switch back with a word (seen on the lab VM,
  2026-12-28).
- **The Mac's menu bar item is the tray's `Summary` kept by the core process** (9B; `cera_core::remote::menu_bar`,
  `cera-bridge`'s `menu_bar`, `mac/Core/MenuBar/`). `Summary::compose` makes the summary from each open account's
  `tray_reading` (GNOME's `tray.rs` calls it as well, so the sums, the sign-in rows and an account's label on a
  message are one rule), and the service reads again on a minute's tick (`SUMMARY_EVERY`), half a second after an
  account's places change (`watch_places`), when an account signs in or is signed out, on `refresh()`, and when the
  preferences' file's time changes (looked at every two seconds, so any writer shows at once). A `View` is what it
  says: the rows (`Summary::lines_on(Platform::Mac)`, the same as GNOME's but Settings… for Preferences…), each with
  its key and its `Act` (open an app and carry a place to it, the same in the app last in front, an address, Quit
  Cera), the icon's `Badge`, the status line as tooltip, and, with Show Next Event in Menu Bar on, `Summary::bar_words`
  ("Design review, 14:00": the title cut at 24 characters, never the time). Swift draws the `View` as the bridge tells it
  (`MenuBarListener`) and hands a chosen row's key back (`choose_menu_item`): the core sends the route to the app
  (waiting for its hello when it is not running) and answers which app Swift opens, from the click, which is what lets
  the core bring it forward; the app last in front is told by Swift (`set_app_in_front`) and decided here; Join's
  address is opened only if it is http or https. Show in Menu Bar is `Preferences::show_in_top_bar` (the Mac's row
  `ShowInMenuBar`, "Show Next Event in Menu Bar" `next_event_in_menu_bar`, both in the catalog, `settings_rows`); off,
  the item is not inserted and the core runs on (a Command-drag out of the bar is the system's own and is not this setting). While the core is not
  open (held, the Keychain's trouble) the item says what a first run's does: the three apps, Settings… and Quit Cera.
  The menu has no About row (each app's app menu has it), and no setting's switch: Keep Running, Allow AI Agents and
  Open at Login are Settings' alone (the check-only rows of 8A and 8C went in FM3, and the test notification with
  them; a check sends one with the core's launch argument `-postTestNotification YES`). `the_menu_bar_item_with_two_accounts_asks_nothing` (`tests/core/guard.rs`) holds the
  whole of it, over two accounts and several ticks, a refresh and a setting changed, to no request.
  **Since FF (D-0064) the item is a panel** (`MenuBarExtra`'s window style): the same `View` carries a `Panel`
  (`cera_core::remote::menu_panel::panel`, made from the same `Summary` and clock), its parts in order (alerts with an
  optional button, the Up Next box, Today and Tomorrow, invitations, not updated, the Inbox and three message lines, the
  New buttons, the apps, the foot's menu), each with its words, its colour and its spoken words, and every control a
  key whose `Act` the same `choose_menu_item` finds (`View::act`, the menu's rows then the panel's own keys), so the
  panel is one more drawing of what the menu says, deciding nothing in Swift. Which events are still to come today and
  tomorrow, their order, the next and each Join are one list, `cera_calendar::up_next` (D-0072), which the tray's Join
  row also follows (`join_time`) and the Calendar's sidebar's Up Next draws too (`cera_core::calendar_up_next`, W21P3:
  GNOME's sidebar from the tray's store reading, the Mac's Calendar from its period's `up-next` rows, today's whatever
  period is shown, read from the store alone, `Preferences::show_up_next`, off by default). A message line names its account
  (D-0038) by the account's tint (`Summary::tints`, from the served accounts) and label only while two or more are
  open. The bridge carries it as plain records (`MenuPanel`), in process, so the wire is unchanged by it.
  **Flatpak impact:** none (the Mac's).
- **The tray reads the store and asks Proton nothing** (`cera_core::tray`; `OpenAccount::tray_reading`). Its menu's
  lines, its icon's state and its status line are the core's, made from a `Summary`, so the Mac's menu bar item has
  the same words; the summary is read from what the core already holds: the Inbox's unread count in the SDK's store
  (`places`), and the events and invitations of the person's own calendars that the store has for the weeks a window
  read (`loaded_occurrences`, over `kept_calendars`, the list as last fetched, however old, since `calendars` fetches
  again after five minutes). A change to the places' counts (`watch_places`) reads it again a moment later, and a
  minute's tick makes the countdown anew; neither fetches, and `the_trays_reading_asks_nothing` (`tests/core/guard.rs`)
  holds a reading, before and after a window read a week, to no request at all. The calendar's events are kept current
  with the window closed by the account's calendar timer ("Calendar", "Kept current"), so the menu shows them whether the window is open or not
  (maintainer, 2026-12-28). While that poll is held back the reading says so: `OpenAccount::calendar_held` (the SDK's
  network monitor, and the platform's `HeldBack`, which `Rounds::new` leaves with the account) and
  `calendar_updated` (the wall clock's time a change log last answered, a poll by the window or the background, kept
  in memory), neither a request; `Summary::take_calendar` joins the accounts' and `Summary::not_updated` says "Not
  updated since 14:05" once no log has answered for five minutes (`NOT_UPDATED_AFTER`), a grey line under the events. "Offline" is the SDK's network monitor, which has been seen
  to say so while reads worked ("Using the SDK", the open row on the network monitor). On Linux `cera_linux::tray` serves a
  StatusNotifierItem and `com.canonical.dbusmenu` from the app's process (zbus on the runtime, as Vox Nubis's:
  stable item ids, every property said each time, registered again whenever a tray starts, the activation token
  kept 5 seconds for the window a click shows). Run in Background holds the `adw::Application`, so closing the last
  window leaves it running; the first such close with no tray showing says so once. **Flatpak impact:**
  `--talk-name=org.kde.StatusNotifierWatcher` (the item registers and its menu opens from the sandbox, seen on the lab
  VM, 2026-12-28); and the Background portal's leave (`linux/cera/src/background.rs`), since GNOME may stop a
  sandboxed app that has no window and no leave. It is asked as Cera starts with Run in Background on, when the
  setting turns on and when the last window closes (the portal keeps its answer in the permission store, where GNOME
  Settings, Apps, changes it); refused, Run in Background turns off and a toast says closing the last window quits
  Cera. The tray's status line goes to the
  portal's `SetStatus` too (96 characters at most, at most once a minute, only when it changed), which GNOME shows
  under Background Apps in the quick settings, and the first close's notice names Background Apps in a sandbox.
  Outside a sandbox none of this is asked: the portal refuses an unsandboxed app. The icon's Unread
  Count (the Inbox's, all mail's, none) and Colour Icon are choices between values the one reading holds
  (`Reading::unread` and `unread_all`), so neither asks Proton for more.

## Cera for AI agents

An AI agent the person runs (Claude Code, or any client of the Model Context Protocol) can read the mail, calendars
and contacts of the accounts the person chose, as Cera holds them, and look at Cera itself: what its windows show and
a picture of one (DESIGN.md, "Settings and Preferences", AI Agents). It is Verso's design (Verso's ARCHITECTURE.md,
"Verso for AI agents"), widened as Vox Nubis's (its ARCHITECTURE.md, "Vox Nubis for AI agents"): our own code. It is
also how our own agents check the windows where synthetic input and screenshots are unreliable (Wayland, the Mac's
rules over SSH). Built 2026-12-28 on GNOME: the Read and Interface groups; acting for the person is ROADMAP.md's.
- **All of it in the core, but the windows** (`cera_core::mcp`): the protocol (JSON-RPC 2.0, one request a line,
  the revisions 2024-11-05 to 2025-11-25, `initialize`, `ping`, `tools/list`, `tools/call`), the tools' table
  (`TOOLS`: names, descriptions, arguments, group, cost), the Read group's answers (`mcp::read`), the Interface
  group's state shape (`mcp::state`), the socket server on the core's runtime (`mcp::server`) and the stdio pump
  (`mcp::pump`). So both platforms offer the same tools under the same names and answer in one shape; a platform
  gives only what it knows through `mcp::server::Host`: the open accounts an agent sees, and its windows (GNOME's
  `linux/cera/src/mcp.rs`; the Mac's through the bridge, M3). Unlike Verso, whose server is each platform's, the
  server is the core's, so the whole conversation is tested end to end on the fake Proton (`tests/core/mcp.rs`).
- **The app serves, and `cera --mcp` passes lines:** while Allow AI Agents is on (`aiAgents`), the running app (on
  Linux the application's primary instance) listens on a Unix socket of its own, and `cera --mcp` is the stdio
  server an agent starts: before the toolkit starts, it passes the agent's lines to the socket and the app's back.
  Where nothing serves and the switch is on, it starts Cera with no window (`--background`, as at a login) and waits
  for the socket; with the switch off it says where to turn it on; in a Flatpak it asks for Cera to be opened, since
  a Cera it started would run in the command's own sandbox and end with it. The agent's process holds no account and
  no state. The switch's change starts or stops the server at once (`settings::change`), and stopping ends every
  agent's connection.
  - **Where the socket is:** on Linux `$XDG_RUNTIME_DIR/cera/mcp.sock` (`cera-dev-build` for a build of one's own,
    so a Dev build never answers for an installed Cera), the folder 0700 and the socket 0600; in the Flatpak
    `$XDG_RUNTIME_DIR/app/dev.hviid.Cera/mcp.sock`, which every instance of the app's sandbox shares
    (`cera_linux::paths::mcp_socket`). A connection whose peer is another user (`SO_PEERCRED`, `getpeereid` on the
    Mac) is closed unanswered. A socket left by a Cera that ended is taken over; one another Cera serves is not.
  - **On the Mac** (built 2026-12-30, 8C) the core process serves it (`remote::agents`, started by `Process` while
  Allow AI Agents is on and the core is open, stopped and every agent's connection ended when it is switched off or
  the service is replaced by a held start's page), the same `mcp::server` on `mcp.sock` in the App Group's container
  beside `core.sock` (the folder is macOS's, the socket 0600; a path past 103 bytes bound with the longer address,
  `mcp::server::long`). Beyond the user (`getpeereid`), the platform checks each connection's code before it is
  answered (`Server::start_checked`, `remote::PeerCheck`, Swift's `MacPlatform.checkAgent` through the bridge): only
  the core's own signed binary, which is the stdio tool, passes, so another program that took the socket's name or
  an unsigned one is closed unanswered. **The tool** is that binary run with `--mcp` (`mac/Core/MCPTool.swift`,
  `Cera.app/Contents/MacOS/Cera --mcp`): it takes no lock and opens nothing of the core's, checks that the core at
  the socket is Cera's (the peer check the other way), and carries stdin and stdout across it. Where nothing serves
  and Allow AI Agents is on (`aiAgents` in the core's `settings.json`, which the tool reads from its own container,
  the same bundle's), it asks Launch Services to open the core, not brought forward, and waits up to 20 seconds for the
  socket (the core opens every account first); with the switch off it says where to turn it on. Allow AI Agents is
  the core's setting (`Preferences::ai_agents`, off by default), switched on Settings' AI Agents page, which also holds
  the switch for each account an agent sees (`ai-agents.json`, all off at first, an account signed out forgotten), how
  many agents are connected (`Process::agents_connected`) and Copy of the command above. The Interface tools cross the wire to the
  apps (ARCHITECTURE.md, "The wire", "An AI agent looking"); each app draws its own window with AppKit
  (`cacheDisplay` of the window's frame view, a `WKWebView` by WebKit's own snapshot composited over, since AppKit
  leaves it blank), which needs no screen recording and has nothing else of the screen in it
  (`mac/Shared/Looking/`). **Checked on test VM 2** (2026-12-30, the lab account's kept session): the tool run from SSH
  and from Terminal.app, which holds no Full Disk Access, reached `mcp.sock` with no prompt; `tools/list`, the
  account, `list_places` with the real inbox's counts, `get_state` (Cera Mail's window, 900 by 452 points, in front,
  and Cera Calendar's once it ran) and `screenshot` (a PNG of Cera Mail's window with its web view) answered; Cera
  Calendar's window was refused with "not running" while it was not; with the switch off the tool said so and
  exited; with the switch on and no core running, it opened the core and was answered; Quit Cera took `mcp.sock`
  away. The core's log showed four requests in its first minute (the start-up's own, `THE_BACKGROUND`) and none while
  the agent asked.
- **Not chosen: a port on the loopback,** which every local process and user reach, so it would need a token, and
    on the Mac the sandbox's network server entitlement. Nothing listens on the network.
- **An agent never makes Cera noisier** (PRINCIPLES.md, 13; AGENTS.md: never more requests than the person's own
  use). Every tool answers from what Cera already holds: the store (the places, a place's messages, the senders and
  subjects the search field gathers and the content index, the contacts, the calendars as last listed and the events
  the store holds, `OpenAccount::held_period`) and the windows. Two may need Proton, as a person's click would:
  `read_message` for a message whose text the store lacks (asked as the SDK's prefetch asks, the body alone, never its
  files or pictures, `Message::prefetch_message_body`) and `read_contact` for a card not fetched. Each spends its
  tool's cost in clicks (`Tool::clicks`, one: opening a message, opening a contact) from the agents' budget for that
  account first (`cera_core::agents::Gate`, `Budget::default()`: a very active person, the maintainer's numbers of 2026-12-25,
  bursts of 30 clicks, 20 a minute after, about three hours of that a day); spent, the call is refused with when to try again, asking nothing, never queued. Offline, it is refused at
  once. The budget is one for the run, so turning the switch off and on does not refill it. The person's own use
  never draws on it. Request budgets (`tests/core/guard.rs`): every tool on what is held asks nothing, however often;
  a message's text not held is one request, once; an agent held back asks nothing.
- **Which accounts an agent sees:** a switch per account under Allow AI Agents, all off at first, kept by account
  in `ai-agents.json` in the data folder (`mcp::accounts::AgentAccounts`), apart from `settings.json`, whose
  settings speak of no account (the orchestrator's choice, 2026-12-28, pending the maintainer). An account signed
  out is forgotten there, so one signed in again starts unseen. The core reads the choice at each call, so a switch
  turned off refuses the next call of an agent already connected. A tool that names an account the agent does not see
  is answered as for one Cera does not have, so an agent cannot tell them apart; `get_state` counts the others and
  names none. A picture of a window (`screenshot`) is offered whenever agents are allowed, also while an account is
  hidden from them, though a merged list or a window may show it: what a screenshot shows is the person's
  responsibility once they allow agents (the maintainer, 2027-01-01, D-0036: "It's the users responsibility if it is
  enabled. We should not restrict functionality"). Planned: `Needs::EveryAccount` is to be dropped from it.
- **Untrusted content:** mail, events and contacts are other people's words, a path for prompt injection once an
  agent reads them. Every Read answer says so first, in a text item, and carries `_meta`
  `dev.hviid.cera/untrusted: true`; the server's instructions say the same. No tool in this group changes anything:
  every one is marked read-only to the client (`readOnlyHint`), reading a message leaves it unread, and nothing is
  sent, moved, deleted or marked. Nothing an agent reads is logged: a call is logged by its tool's name alone.
- **The Interface group:** `get_state` answers Cera's version, build and platform, the accounts seen (each online or
  not) and how many others are open, and every window shown with its size, which is in front, and what it shows
  (Mail's place and its message where its account is seen, whether it searches; the Calendar's view, days and day).
  `screenshot` is GTK's own drawing of one window into a PNG at its size in points (on the Mac the app whose window
  it is draws it when the core process asks, since the server is the core's and the windows are the apps'; whether by
  AppKit's own drawing or by ScreenCaptureKit in that app, as Verso's, is to check); nothing else on the screen is in
  it. Moving about in the
  windows (going to a place, opening a message) waits on ROADMAP.md: it would start the window's own fetches.
- **Flatpak impact:** none beyond the socket's place, the app's own runtime folder, which `flatpak run
  dev.hviid.Cera --mcp` reaches from its own sandbox; no permission is added, as nothing listens on the network.

## Proton Meet natively

Native Meet (ROADMAP.md, "Proton Meet inside Cera"; docs/design/meet-native-spike.md) is the meeting in Cera's
core, GNOME's Meet window and the Mac's (in Cera Mail) that show it, and two crates whose Proton and WebRTC parts are behind
features. GNOME's app turns them on by default (its feature `meet`), so every workspace build and the gate build them
(AGENTS.md, "The green gate"); a build of `cera` with `--no-default-features` has no Meet window, and offers no Cera
under Open Meet Links In:
- **The meeting, the core's** (`cera_core::meeting`, built always): one meeting at a time, opened from a Meet link
  for an account (`Meetings::open`; the same link again is the same meeting, another while one is open is refused
  with its words), its state (`State`: the phase, Opening, Lobby, Joining, Waiting, In or Ended with how, the
  meeting's title, the person's name and devices, who is there with their names, the host, who speaks, the waiting
  room's requests, the chat) published to whoever watches it, and the person's acts (`Act`: Join with a name and the
  devices, Admit, Deny, Say, Mute, Leave) passed to what runs it (`Control`). The devices and the screen share are the
  core's own state, changed by acts `Meetings::act` takes itself and never hands to the runner (`Act::Devices`: what
  the app found of a kind, `Choose`, `Trouble`, `Share`, `Shared`; `State::apply`): `State::devices` holds, for the
  microphone, the camera and the speakers, what the app found (an ID and a name each, the ID the app's own and opaque
  to the core), the ID the person chose and what went wrong; the picker of each kind is made from it (System Default
  first, the rest by name, duplicates told apart by a number; the device in use is the choice made while it is still
  found, else the default), an empty list is "none found" and a failed start is said, each in the core's words. The
  person's choices are kept per account (`Remember`, read as a meeting opens, written as one is made; GNOME keeps them
  in `Preferences::meet_devices`, the file's `meetDevices`), so no state assumes one account. The share is `Share::Off`,
  `Choosing` (the system's chooser open or its stream starting) or `On`, asked by `Act::Share`, answered by the app
  with `Act::Shared(ShareReport)` (started, ended from outside, cancelled, refused, failed), and shows as a tile row
  (`MeetingRow::Screen`) for the person's own screen and for each person whose LiveKit participant publishes a
  `ScreenShare` track. None of it asks Proton anything (`tests/core/requests.rs`,
  `a_meetings_devices_and_screen_share_ask_nothing`: 0 requests each, 0 again). The rows a window draws and every word
  in them are the core's (`meeting::rows`, `meeting::words`): the lobby's ("Join Meeting", "Ask to Join", the waiting
  room and lock notes), the people's ("You", "Host", "Admit", "Deny"), the chat's and each ending's ("You left the
  meeting", "The host ended the meeting", "Cera stopped asking Proton"). What opens a meeting is a `Host` the build gives: none where Meet is not built, which says "Proton Meet is
  not in this build of Cera". Every account is a key: a meeting is opened for one, and its state names it.
- **`shared/cera-meet`**: the glue between Cera's core and Proton's Meet core (third_party/README.md,
  "proton-meet"), and the meeting run on them:
  - *`meeting::run`* (built always, on two traits, `MeetCore` and `Calls`, so the budget tests run it on fakes): the
    link's password proved and the lobby shown (another name than the lobby's first asks for the call's token again,
    since the name is sealed into it); Join, or a waiting room's request and the wait for the host's answer; the MLS
    group joined and the call connected with the group's key in before any media; then, until the end, each epoch's
    key to the call, the waiting room's requests told by their kind (`JoinRequestChange`, public in the core), chat
    out in the web client's envelope (sealed by the core, published reliable with no topic) and in only where the
    call's sender and the encryption group's are the same person, LiveKit's participants as people, named by
    Meet's list (`GET …/participants`, decrypted with the meeting's key) only when someone unnamed comes, one request
    on its way at most and one more after it only where the list just read did not name the newcomer, never polled
    (the person's own name is the one they joined with). The end always leaves the call, then the MLS group, then
    ends the fork, whatever ended the meeting, past the request limits too (`Requests::always`).
  - *`live`* (feature `meet`): `MeetCore` on Proton's core (`Live`), `Calls` on `cera_call::Room` (`RoomCalls`,
    whose media sink is the window's camera and microphone, and whose events the window also hears), and
    `MeetHost`, the core's `Host`: for each meeting a fork of the account's session (`OpenAccount::meet_fork`,
    `POST auth/v4/sessions/forks` for `linux-mail-cera`, which Cera's guard counts though it is an auth path), Meet's
    core on it in a store of its own under a random key, removed when the meeting ends (and a store an app killed
    mid-meeting left is removed before the next is made: its key is gone, and opening it under a new one failed with
    "out of memory", every second open after a kill on the lab's VM, MN6), and its requests counted
    under `Limits::MEETING` (40 a minute, 200 in all).
  - The core made for one account with Cera's identity, on a fork of the account's session always ended with
    `Child=1`, every request counted and stopped past a limit (`Requests`).
- **`shared/cera-call`** (feature `engine`): the call. Vox Nubis's engine, codecs and audio, copied
  (`shared/cera-call/NOTICE.md`), joined to a LiveKit room as Meet's clients join it (`cera_call::Room`). The
  meeting's state (joining, the lobby, the participants, chat) is Meet's layer's, which drives the room:
  - *in:* each MLS epoch's group key as Meet's core gives it (`Room::set_group_key`; the frame key derived by
    PBKDF2 on a blocking thread), this client's encoded Opus and video (`send_audio`, `send_video` with what the
    encoder said of the frame), data packets (`send_data`: LiveKit's user packets on `_reliable` or `_lossy`),
    muting (`set_muted`, told to LiveKit), leaving;
  - *out:* `RoomEvent`s: joined, participants and their tracks as LiveKit says (names as given, for Meet's layer to
    open), this client's tracks published, each remote track by its participant's and its own ID, its Opus packets
    and video frames opened (`assemble::ReceivedFrame`, for a decoder: keyframe, after a loss), data, speakers, the
    two connections' states, and the end, always last.
  - *Frame encryption* (`cera_call::frames`, built without the feature too): LiveKit's as Meet uses it, AES-GCM-128
    under a PBKDF2-SHA-256 key per epoch, the key index the epoch modulo 256, a few bytes of each frame clear (an
    Opus packet's first, a VP8 keyframe's ten and a delta frame's three, none of VP9's, an H.264 frame's up to its first
    slice's NAL unit and two bytes of it), the IV and index in a trailer. H.264 is sealed as livekit-client 2.25's
    `FrameCryptor` seals it (`frames::h264`, its vectors in the tests): access unit delimiters and filler dropped and
    the start codes made four bytes before sealing, the IV drawn again (16 tries at most) until a keyframe's slice
    still reads its PPS ID, and the sealed part escaped (`00 00 0x` made `00 00 03 0x`) so no start code appears in it;
    opening finds the clear part in the frame received and unescapes. A sequence parameter set with no VUI is first
    given the one libwebrtc writes (`h264::with_vui`: bitstream restriction, no reordering), as browsers' own encoders'
    output is before it is sealed: Chrome's depacketizer rewrites an incoming SPS that lacks it, and the SPS is in a
    keyframe's clear, authenticated bytes, so every keyframe from VideoToolbox (whose SPS has none) failed to open in the
    web client ("InvalidKey: Decryption failed") and the tile stayed black (seen on a Mac test VM, W27P2). AV1 is never sealed or opened:
    livekit-client refuses it under end-to-end encryption ("av1 is not yet supported"), so Proton's clients can
    neither send nor read it. A frame is sealed after its encoder and before the payloader, never sent unsealed (none goes before the
    first key), and opened after it is rebuilt and before its decoder; a frame the server injected (the join's
    `sif_trailer`) is dropped. The VP9 payloader takes keyframe and size from the encoder, since a sealed VP9 frame
    shows neither.
  - *Signalling and connections:* LiveKit's protobuf over one WebSocket (protocol 16, `/rtc`), its TLS on aws-lc-rs
    named (two rustls providers are linked once Meet's core is in); a publisher this client offers (its tracks
    announced first, its data channels) and one subscriber LiveKit offers and renegotiates, carrying every remote
    track, answered as the DTLS client; a keyframe asked of one remote track at most once a second.
  - *Video* (feature `video`, Vox Nubis's `video` module on libvpx: the system's in a build of one's own and the
    Flatpak's runtime's, built in for the tarball and the Mac, "Linux", "Only the desktop's base is linked"): VP8 and VP9 encoders and decoders
    in software, the traits a platform's encoders and decoders come in by (`video::EncoderFactory`,
    `DecoderFactory`, and `video::probe`'s checks that one really encodes, with keyframes on request, and decodes),
    and `video::FrameDecoder`, which decodes the room's opened frames (`ReceivedFrame`) for one remote track through
    the platform's decoder for its codec where one is given, falling back to libvpx or the platform's software decoder
    after three failures in a row: it waits for a keyframe at the start and after a loss (the assembler marks a frame
    after a gap), says when it wants one (`wants_keyframe`, for the room's keyframe request), and counts what it
    skipped.
  - *Codecs* (W27P1, D-0136: "we want hardware support and fail downwards if needed"; battery in a call is why):
    `codecs::MeetCodecs::choose` takes what the platform's probe found (each codec's encoders and decoders, hardware
    or software) and gives the codec sent, its backup and the codecs received. **Sent: the first of VP9 and H.264 with
    a hardware encoder, else VP8 in software, with VP8 as the backup whenever the codec sent is not VP8.** AV1 is left
    out, since Proton's clients cannot read it (above); VP9 and AV1 are never encoded in software, and H.264 only ever
    through the system (GStreamer on GNOME, VideoToolbox on the Mac), never a codec of Cera's own. **Received:
    everything Proton's clients send (VP8, VP9, H.264)**, the hardware's first. `CERA_VIDEO_CODECS` (a list such as
    `h264,vp8`) forces the codec sent, for a check; `CERA_VIDEO=software` on GNOME leaves the hardware out. Choosing
    changes no request to Proton: it is between this client and LiveKit's media server.
  - *What Proton's web client sends and takes* (read at WebClients 321ec530 and livekit-client 2.25.0, which Meet pins
    in `pnpm-workspace.yaml`): `WrappedProtonMeetContainer.tsx` publishes VP8, or H.264 behind Proton's `MeetH264`
    flag, or VP9 behind `MeetVp9`, with `backupCodec: true` and end-to-end encryption on. livekit-client publishes a
    backup codec only for a track that is not encrypted (`room/video/publisher.ts`, "TODO remove this once e2ee is
    supported for backup codecs"; `publishAdditionalCodecForTrack` returns early under E2EE), so **Proton's web client
    never sends a backup: it sends one codec, VP8 unless a flag says otherwise**, and a browser decodes whichever of
    VP8, VP9 and H.264 another client sends. LiveKit's server keeps a track's backup independent of encryption
    (`pkg/rtc/participant.go`, `addPendingTrack`, at 924be2d) and moves a subscriber who cannot take the codec sent to
    the backup (`HandleReceiverCodecChange`).
  - *The backup, as LiveKit asks for it:* the camera's `AddTrackRequest` names the codec sent and its backup
    (`simulcast_codecs`), as LiveKit's clients announce a backup; the publisher offers both codecs from the first
    negotiation (webrtc-rs keeps only the codecs of the first, so a sender added later could use none other). The
    backup is sent only when LiveKit says someone wants it (`SubscribedQualityUpdate` naming the backup's codec): then
    a second sender ("lane") joins the publisher under the same track's SID (`AddTrackRequest` with the `sid` and the
    backup's client ID, `cera-camera-backup`). Each codec is encoded only while LiveKit says someone watches it (a
    quality enabled); where it enables none, the codec sent goes on, so a newcomer's first picture never waits for
    the next update. Every video track is announced with one layer at its size (`VideoLayer`, high quality), as
    LiveKit's web client announces a track without simulcast: LiveKit maps its subscribers onto a track's layers, and
    against Meet's LiveKit a track announced with none was told every codec's qualities as off, so a backup asked for
    read as unwatched. The join reads LiveKit's `enabled_publish_codecs`: a codec
    sent that the server does not take falls back to VP8. The screen share chooses as the camera does, with its own
    backup lane (`cera-screen-backup`). `RoomEvent::Codecs` says which codecs a source is asked for; the media encode
    for each (`Room::codecs_wanted`). Tested on the fake LiveKit (`a_room_publishes_the_backup_codec_when_livekit_asks`:
    VP9 sent, VP8 asked, a second offer, both opened). **Seen against Proton's web client** (W27P1, 2027-01-02, a
    GNOME VM with lab A in Cera and the web client as a guest in a headless Chromium in lab B's Personal room, LiveKit
    1.14.0): the web client sent VP8 alone, three simulcast layers, no backup, and took Cera's VP8, H.264 (sealed by
    `frames::h264`, decoded by the browser's FFmpeg) and VP9, each with its picture and nothing dropped once running;
    a browser made to lack H.264 was given Cera's VP8 backup, asked for by LiveKit and published on its lane within a
    second. The web client's livekit-client joins with protocol 20 on one peer connection for both ways; Cera's two
    (protocol 16) are as valid to LiveKit.
  - *Screen share* (MN6): a second video track beside the camera's on the publisher, as LiveKit's web client sends a
    share (`setScreenShareEnabled`: source `ScreenShare`, no simulcast; Meet's web client, `useCurrentScreenShare.ts`).
    `Room::start_screen` asks LiveKit to take the track (`AddTrackRequest`, client ID `cera-screen`), and on its
    `TrackPublished` the publisher gets a second video sender and is offered again; `Room::send_screen` seals and sends
    a frame of it by the same key ring as the camera's, and `screen_keyframe_wanted` is its keyframe feedback
    (`FeedbackInterceptor` follows the second SSRC); `stop_screen` takes the track down and offers again without it.
    One offer is on its way at a time (a change made meanwhile makes the next), so a share started or stopped while
    the camera's own renegotiation runs is never lost. Tested on the fake LiveKit (`a_room_shares_a_screen_as_a_second_track_and_stops`:
    the track announced and published, frames opened as the screen's, a stop, a share again).
  - *Not yet:* simulcast (one layer is valid LiveKit), the audio level header LiveKit reads speakers from, and a resume
    after a dropped socket.
- **GNOME's window** (`linux/cera/src/meeting.rs`, `meet_window.rs`, `meet_media.rs`, `meet_devices.rs`,
  `meet_screen.rs`; DESIGN.md, "Proton Meet in Cera"): `meeting.rs` keeps the one `Meetings` of the process, made with
  `MeetHost` on Meet's stores in the cache folder (`meet/`), `RoomCalls` with the media sink and the person's kept
  device choices (`Remember`, in the settings), and opens a link for the event's account (else the first open one);
  `meet_window.rs` draws the core's rows (`meeting::rows`) whenever the meeting's state changes, one window per
  meeting, and passes the person's acts back (`Act`): the lobby's device rows and the meeting's device menus are the
  pickers of the core's `DevicePicker` rows, a pick is `Act::Choose`. **The media are `cera_meet::media`'s, the same
  loop the Mac's core process runs** (W23P3): `meeting.rs` gives it GNOME's devices (`meet_media::devices`, an
  implementation of `cera_meet::media::Devices`), and `media::sink` and `media::following` do the rest: what the
  microphone's 10 ms frames go through (the echo canceller, RNNoise, Opus; below), the voices decoded and mixed, the camera and the screen through
  the call's codecs (a keyframe first and whenever LiveKit asks), each remote track through its `FrameDecoder`, the screen put into
  1280 by 720 with borders at 10 frames a second and 1500 kbit/s, the meeting told `Started` with the first frame that
  went and `Failed` if none did in 20 s, which device each kind uses followed from the state (a device is started
  when the state first wants it and again when what it wants changes: the chosen ID, or the computer gaining a first
  device of the kind, never at an unrelated change), and every picture put in `Meetings::pictures` (NV12, at most 640
  by 360). GNOME's side lists what it has, runs what it is told and tells what goes wrong, all on GTK's main loop
  (each call of `Devices` is passed there in its order): `meet_devices.rs` tells the core what GStreamer's device
  monitor lists of each kind (`Watch::found`, told from the lobby on and again as a device comes or goes, the bus
  messages coalesced over 300 ms) and gives the GStreamer element of the device chosen; `meet_screen.rs` is the
  ScreenCast portal (`ashpd`: the chooser, the PipeWire stream, the session held while the share lasts; the portal's
  Closed signal is `ShareReport::Ended`); and `meet_media.rs` runs the devices. The microphone (`pulsesrc` of the chosen
  device's node, else `autoaudiosrc`; 48 kHz mono) gives its samples to `Feed::microphone`; the speakers (`pulsesink` of
  the chosen node, else `autoaudiosink`) take `Feed::speakers`' next 10 ms every 10 ms, mixed into whichever speakers run
  now; the camera (`pipewiresrc` or `autovideosrc`, I420 at 640 by 360 and 15 frames a second), started and stopped with
  the person's Camera, gives `Feed::camera` its frames; the screen, on `Devices::share(true)` the portal's chooser, then
  the PipeWire stream scaled into 1280 by 720 at 10 frames a second with borders, gives `Feed::screen` its frames. The
  person's own camera and screen and each remote track's picture reach the window through the core's `Pictures`
  (`meet_media::show_pictures`: NV12 made into an RGB texture on a runtime thread, handed to the main loop, drawn on that
  person's tile, a track of source `ScreenShare` on the screen's tile `screen/<identity>`). A device that fails while
  running (an unplugged camera, a refused sound server) is told to the core as its `Trouble`, once, and the media do not
  try again until the choice or the list changes. The devices are followed by GStreamer's device monitor and, as
  PipeWire's provider gave no event for a node made while the monitor ran, by a rescan every five seconds while the
  meeting lasts (local, no request to Proton). A store left by a killed app is removed before the next is made
  (`MeetHost::open`), since reopening it under a new key failed with "out of memory". In a build of one's own,
  `CERA_MEET_TEST_SOURCES` makes GStreamer's test tones and patterns the devices (two microphones and two cameras to
  choose between, and a test pattern for the screen), for a check on the lab's VMs, which have none; they are GNOME's
  own devices, so `media::sink` is given `test: false` here (the Mac's test sources are the shared loop's, a tone and
  colour bars in place of what its devices capture). The person's own tile shows the devices as they chose them
  (`State::microphone`, `State::camera`), not LiveKit's word for their own participant, which comes once as they join,
  before Cera has published anything. The ways of the devices are Vox Nubis's (`vox_linux::media`, MIT, the maintainer's
  own; `shared/cera-call/NOTICE.md`): a PipeWire microphone or speakers are opened through the sound server by their
  node's name, since two `pipewiresrc` in one process share one PipeWire connection and one starting while the other
  negotiates deadlocks GStreamer's plugin; a speaker's monitor is no microphone; a screen's pixels are square, which
  GNOME's screencast does not say, so a converter and a caps setter stand in front of the scaler. **Flatpak impact
  of the move:** none (the same GStreamer elements, PulseAudio socket, Camera and ScreenCast portals as before, so no
  new finish argument). Seen on a GNOME VM before and after (W23P3, 2027-01-02): a meeting with lab B's `meet-try` joined,
  the camera and the test screen shown, the device menu (the list 240 wide now) and a second meeting in the same
  process; lab B opened 2569 of lab A's audio and 859 video frames before and 4910 and 1550 after (A joined earlier), none
  lost or failed, and the request rate stayed at the event loop's two or three a minute.
- **GNOME's encoders and decoders** (`linux/cera/src/meet_video.rs`, W27P1; Vox Nubis's probe, MIT, cut to Meet's
  codecs): as a meeting window opens, a thread tries GStreamer's elements for AV1, VP9, H.264 and VP8, each direction,
  in Vox Nubis's order (VA-API's low-power encoders, then VA-API's, NVIDIA's `nvcodec`, then software), each with a
  real picture through `video::probe`'s checks (an encoder must give a keyframe when asked; an H.264 encoder must
  make constrained baseline, which every browser decodes). The first that works of each is kept for the process, the
  result logged (`meet-video`: the codecs, each backend and why one was left out). The meeting's codecs are chosen
  from it (`MeetCodecs`) and its encoders and decoders given to the media as factories (`Devices::video`). The
  hardware decodes AV1, H.264 and VP9 to memory (VP9 on the GPU where the probe found its decoder working there,
  D-0141, the maintainer, 2027-01-02, else on libvpx, never GStreamer's software `vp9dec`); VP8 stays on libvpx, since
  few GPUs decode it and libvpx is fast enough on any CPU. H.264 received with no hardware decoder is decoded by the system's software decoder
  (`avdec_h264`, `openh264dec`), none built in. **Flatpak impact:** GStreamer's `va` plugin, its parsers and FFmpeg's
  decoders (`codecs-extra`) are the GNOME runtime's and its extensions', as in Vox Nubis's Flatpak; `--device=dri`
  was granted already for GTK. What only other hardware shows (NVIDIA, an AV1 or H.264 encoder) is unseen on the lab.
- **Echo cancellation and noise suppression on GNOME** (W27P1): the microphone goes through WebRTC's audio processing
  module (AEC3, `webrtc-audio-processing` 2, `cera-call`'s `apm` feature, Vox Nubis's `audio::processor_for`), which
  hears the mix the speakers play (`Feed::far_end`), then RNNoise, then Opus. Two switches in Preferences, both on by
  default, as Vox Nubis has them (`Preferences::meet_echo_cancellation`, `meet_noise_suppression`; the file's
  `meetEchoCancellation` and `meetNoiseSuppression`), read as a meeting starts (`Devices::processing`). The Mac's
  are the same two settings in Settings, General (W27P2; below). The window links the system's
  webrtc-audio-processing; the tarball builds it in (`apm-bundled`, abseil from meson's wrap), since Ubuntu 24.04 and
  Fedora's Atomic desktops lack it. **Flatpak impact:** the library is the GNOME runtime's; the build adds the llvm22
  SDK extension (libclang, for its bindings) and C++20 flags, as Vox Nubis's manifest does.
- **The Mac's encoders and decoders** (W27P2; `shared/cera-bridge/src/video.rs` and `mac/Core/Meet/VideoToolboxCoders.swift`,
  Vox Nubis's, MIT): VideoToolbox's sessions come into the bridge as UniFFI foreign traits (`PlatformVideo`,
  `PlatformEncoder`, `PlatformDecoder`; Swift's `MeetVideo`), handed over as the core process starts
  (`set_platform_video`). The Mac offers H.264 both ways, on the media engine where it has one, else in software, and
  VP9 decoding on the media engine alone (VideoToolbox's supplemental VP9 decoder, D-0141: "VP9 is decoded on the GPU
  where the probe finds it works"); VP8 and VP9 in software are libvpx's in the bridge, and Apple encodes neither. As
  the first meeting reads its lobby, a thread tries each in hardware, then in software, through `video::probe`'s
  checks, as GNOME's probe does, the table logged (`video: probe: ...`); a call waits for it (`Devices::video`) and
  chooses with `MeetCodecs`: H.264 sent where the media engine encodes it (every Apple silicon Mac has one), VP8
  behind it as LiveKit's backup, else VP8 alone. What crosses to Swift is framed in Rust: H.264 between RTP's Annex B
  and VideoToolbox's AVCC (`codecs::h264`), a VP9 keyframe's size and `vpcC` record read from its header
  (`codecs::vp9_format`, `SampleFormat`), from which Swift makes the stream's format description; pictures cross as
  I420 both ways. A decoder that fails three times in a row gives its track to libvpx (or VideoToolbox's software H.264
  decoder) from the next keyframe (`FrameDecoder`). **The microphone's two switches** (Settings, General, Proton Meet,
  the same rows as GNOME's): Echo Cancellation turns macOS's voice processing on the audio engine's input on or off
  (`CallDevices::start`'s `voice_processing`, read from the settings as the call starts; the echo then
  `EchoCancellation::Platform`), Noise Suppression RNNoise. The Mac builds no AEC3: where voice processing will not
  start (the test VMs' virtual microphone) the echo is not cancelled, as before. Checked by `mac/check.py`'s `video`
  (`Tests/VideoChecks.swift`: H.264 through each rung, VP9 on the media engine where there is one) and the bridge's
  tests on a fake platform. The media loop logs each codec's first frame sent, a codec whose frames stop going, and
  the room's counts as the call ends (`cera_meet::media`). **Seen** (W27P2, 2027-01-02): on the build Mac (Apple
  silicon) and on test VM 2 (macOS 27 on an M4 Max, virtualised) VideoToolbox encodes H.264 on the media engine
  (none in software with these settings) and decodes H.264 and VP9 there, the VM's probe taking 184 to 205 ms; a
  meeting on VM 2 (lab A in Cera, Proton's web client as a guest in a headless Chromium, lab B's Personal room) sent
  H.264 from the media engine with VP8 as the backup, which the web client decoded (FFmpeg, 640 by 360, none lost
  once the SPS carried its VUI, above), and Cera decoded the web client's VP8 with libvpx; VP9 from another client was
  not seen, since Proton's web client sends VP8 unless its flag says otherwise.
- **The Mac's media path** (MN5): **the call and all its media run in the core process; the window is Cera Mail's,
  and only the tiles' pictures cross the wire.** The core process runs the meeting (`MeetHost`, as on GNOME), the
  room, the microphone and speakers (one `AVAudioEngine` that records and plays, Vox Nubis's `CallAudio`, so macOS's
  echo canceller hears what the call plays) and the camera (`AVCaptureSession`), through the bridge's `CallDevices`, a
  foreign trait whose Swift lives in the core's bundle; what the media do between the devices and the room (10 ms
  frames through RNNoise and Opus, the voices mixed, the camera through the call's codecs, each remote track decoded) is
  `cera_meet::media`, platform-neutral Rust. Cera Mail draws the meeting's rows (`View::Meeting`, as any view) and its
  pictures: `ToCore::Pictures` asks for a meeting's, and `FromCore::Picture` carries each tile's latest, decoded, as
  NV12 of at most 640 by 360 in the frame's tail (an empty tail: the tile has none now). A tile's picture waiting while
  the app is slow is replaced by the next, never queued (the wire's rule 3). Why:
  - *The call must be the core's.* Meet's session, its MLS group and the frames' key are the core's, and no code of
    Cera's in an app opens a connection (docs/design/mac-process-model.md, 6): the room's WebSocket and UDP go under
    the core's `network.client`, and the key never leaves the process that holds the keys.
  - *Audio beside the room.* Capture and playback belong in one engine for the echo canceller, and in the process that
    sends and receives them, so no 10 ms frame crosses a socket twice with its jitter. The camera's encoder answers
    the room's keyframe requests where they are heard.
  - *What crosses is small and one way.* A tile's picture is 346 KB, 5 MB a second at 15 frames: nothing to a local
    socket, against the wire's JSON head and raw tail already built. The other way crosses only the person's acts.
  - *The permission:* TCC asks in the name of the app that holds the helper (measured for the calendars, section 6 of
    docs/design/mac-process-model.md), so the person is asked for "Cera Mail" in every outcome; the core and Cera Mail
    both carry the camera and microphone entitlements and usage strings, as both carry the calendars'. Seen on a test
    VM (2027-01-02): the microphone's prompt asks for "Cera Mail" with the core's usage string. The local network's
    asks for "Cera", the core, at the first join, since the call's WebRTC tries the local addresses first; the core's
    `NSLocalNetworkUsageDescription` says why. The camera's prompt is unseen, since the VMs have no camera.
  - *Not chosen:* the window in the core process (no Dock icon or ⌘Tab for a call window unless the core turned
    itself into a regular app while in a meeting, and a window's fault would end every account's core); the media in
    Cera Mail with encoded frames crossing (libvpx and libopus in each app's library, every 10 ms of audio across the
    socket both ways, the echo canceller split from what plays, the keyframe requests crossing back); pictures shared
    as IOSurfaces (a Mach port, which the socket cannot carry; XPC would be a second transport).
  - Closing the meeting's window leaves the meeting; an app that goes away (quit, crash) leaves the meetings it
    opened, since a meeting no one sees must not go on sending the camera and microphone.
  - *Built:* the bridge's `CallDevices` (Swift's `MeetDevices` in `mac/Core/Meet/`, Vox Nubis's audio engine and
    camera capture on the devices the core says, and the screen share, below) and `CallFeed`; the meetings made in `cera-bridge`'s `meet` with
    Meet's stores in the core's cache folder (`meet/`); Cera Mail's window in `mac/Mail/Meet/` (the rows as any view,
    the pictures into an `AVSampleBufferDisplayLayer` per tile). In a Dev build, `CERA_MEET_TEST_SOURCES` in the
    core's environment takes a tone and colour bars for the microphone and camera, as GNOME's does: on a test VM over
    SSH, `sudo launchctl asuser $(id -u) launchctl setenv CERA_MEET_TEST_SOURCES 1` before the core starts (a bare
    `launchctl setenv` there sets SSH's own domain, which the apps never see). Where the Mac has no audio device with
    voice processing (the VMs), the engine starts again without it. Flatpak impact: none (the Mac's alone).
- **The Mac's devices and screen share** (MN8): **the choice, the words and the order are the core's; Swift lists what
  the Mac has, runs what it is told and tells what goes wrong.** `cera_meet::media` follows the meeting's state as
  GNOME's `meet_media.rs` does (`Want`, `Follower`) and tells the bridge's `CallDevices`: the microphone, the speakers
  (each the device the person chose while it is still there, else none, the system's default, the choice kept for when
  it returns), the camera (on or off, and which), the share (on opens the system's picker, off ends it). What the Mac
  has is Swift's to list (`MeetListing`: `AVCaptureDevice`'s microphones and cameras by their unique IDs, Core Audio's
  outputs by theirs, told again when one comes or goes) and goes to the core through `CallWatch` as `Act::Devices`, as
  what goes wrong does (`Act::Trouble`: refused, missing, failed) and how a share ended (`Act::Shared`: cancelled,
  refused, failed, ended), so every word ("No microphone was found.", "Cera is not allowed to use the camera. Allow it
  in the system's privacy settings.") is `cera_core::meeting`'s, the same as GNOME's. Devices are listed from the moment
  the meeting's lobby is read (`media::following` wraps the host), so the lobby's pickers are the core's rows before any
  media run; the choice is kept per account in the settings' file (`meetDevices`, `KeptChoices` in the bridge), as
  GNOME keeps it. Cera Mail only reads the rows and sends `Choose` and `Share`, so nothing new crosses the wire and
  nothing asks Proton (`the_macs_device_pickers_and_share_over_the_wire_ask_nothing`).
  - *The engine follows the devices:* the core process's one `AVAudioEngine` has its input and output set to the chosen
    devices before it starts (`AUAudioUnit.setDeviceID`, before voice processing), and is opened again when the person
    chooses another, when the system's configuration changes (a device comes or goes, the default changes) or when it
    fails to start with voice processing (the engine then starts again without it). The camera's `AVCaptureSession`
    opens the chosen camera, or `systemPreferredCamera` (an iPhone docked as Continuity Camera, as Apple advises).
  - *The share:* `SCContentSharingPicker` in the core process (which captures, so the picker's consent and the stream
    are the same process's; the picker is the system's own window, drawn whatever the core's activation policy), then
    an `SCStream` of what was chosen, at most 1280 by 720 in its own shape and 10 frames a second, NV12 to I420 through
    `CallFeed.screen`. `cera_meet::media` puts each frame into 1280 by 720 with black borders (`letterbox`), makes it VP8
    at about 1500 kbit/s, sends it as the share's own track (`Room::start_screen`, `send_screen`), sends the last frame
    again every half second while the screen does not change (ScreenCaptureKit sends a picture only when something
    did, and a newcomer needs a keyframe), tells the meeting it started with the first frame that went and that it
    failed if none did in 20 seconds of the first frame, and shows a small picture of it on the person's own screen
    tile (`screen/<id>`, the wire's `Picture` like any tile); another's screen is decoded into the tile `screen/<identity>`
    (`RoomEvent::Video` of a `Source::ScreenShare` track), shown by Cera Mail with the whole screen inside the tile.
  - *Permissions:* macOS asks for the microphone and the camera in the name of the app that holds the core (Cera
    Mail), with the core's usage strings; Swift asks (`MeetAccess`) before the engine or the camera starts, so a
    refusal is known and told (`Trouble::Refused`) and the speakers keep working with no microphone. The screen needs
    no Screen Recording question of its own: what the person chooses in the system's picker is the consent (macOS 14
    and later), and a start the system refuses (`SCStreamError.userDeclined`) is `ShareReport::Refused`. The camera and
    microphone entitlements and usage strings are the core's and Cera Mail's (above); a screen share needs neither an
    entitlement nor a string.
  - *Test sources:* `CERA_MEET_TEST_SOURCES` still stands in for the microphone's and the camera's frames (and now a
    screen's: colour bars at 1280 by 720, while a share is on, in place of the picker, as GNOME's test pattern stands in
    for its portal); the devices are still the Mac's own, so the pickers and the trouble words can be checked on a VM.
    Flatpak impact: none (the Mac's alone).
- **What a meeting asks** (`shared/cera-meet/tests/budget.rs`, on a fake Meet core whose requests are the live
  runs' shapes; `tests/core/requests.rs`, `a_meeting_forks_the_session_once_and_its_view_asks_nothing`): the fork, 1,
  from Cera's core; joining alone and leaving, 13 of Meet's core (taking the fork, the user and its addresses, the
  link's info, its password proved, the meeting, the call's token, the MLS session, the key service, the MLS socket,
  the group's info read and joined; and at the end `DELETE core/v4/auth?Child=1`), MN1's 14 less the upcoming
  meetings a link need not read; and one LiveKit WebSocket. A minute in a meeting asks nothing but the names of who
  comes in; leaving from the lobby asks 8; another name at join 4 more; a meeting past its limits stops, refuses the
  next request and still ends its fork. The meeting's view on the wire asks nothing; nor does choosing a device, a device
  coming or going, or sharing the screen (the share is LiveKit's signalling on the socket already open, one
  `AddTrackRequest`, and WebRTC's media: no request to Proton; `tests/core/requests.rs`). Seen live (MN2's check,
  docs/design/meet-native-spike.md).
- **Flatpak impact:** the window and the engine are in the Flatpak's build (the app's default feature), with no new
  permission for the call itself (UDP and TCP to LiveKit's servers, the network Cera has); libopus is built in, and
  libvpx and GStreamer come from the GNOME runtime. MN6 adds one finish argument, `--socket=pulseaudio` (the
  microphone and the speakers, through PipeWire's pulse server; Vox Nubis's has it too), and nothing for the camera
  and the screen: the Camera portal and the ScreenCast portal (`ashpd`, the feature `meet`) hand the app a PipeWire
  remote once the person has said yes, and GNOME asks then. In the sandbox the cameras are only those the Camera portal
  gives: the list of cameras is empty until the person turns the camera on (no "No camera was found" before), and the
  pickers of the microphone and speakers list what the sound server shows through the socket. A camera or a screen the
  person refuses is said in the core's words. Open Meet Links In offers Proton's Meet app only where GIO sees one,
  which in the sandbox it does not. Checked on the GNOME VM (W22P4, 2027-01-02): the bundle installed, lab account A
  signed in inside it, a meeting in lab B's Personal room joined through Open Meet Links In, Cera (two people, the other
  one `meet-try`), and GNOME's own Share Screen chooser answered, the screen shown as "Your Screen" and GNOME's
  screencast mark in the top bar; the VM has no camera, and the camera said so ("No camera was found") through the
  Camera portal, so the camera's own prompt is not yet seen.

## Linux

The GNOME app is two crates, as Vox Nubis's: `linux/cera-linux`, what the app needs from Linux without GTK (the
keyring, the XDG folders), and `linux/cera`, the app (the binary `cera`). Its UI is built in Rust code, as Vox
Nubis's frame is; the core works on a tokio runtime and GTK awaits the results on its main loop (`tasks::run`). A
build of one's own (debug) runs as `dev.hviid.Cera.Dev`, with folders (`cera-dev-build`) and keyring items of its
own, so it never opens an installed Cera's stores or `cera-dev`'s.

**A popover goes once closed, its widget held until then** (`popovers.rs`). A popover is a child of the widget it is
set on and is taken off it in an idle after it closes. An event's tile or a list's row can be dropped by a drawing of
the grid while its card or menu is open; finalised with the popover still its child, it left the popover's parent
pointer dangling, and the idle's unparent crashed (a SEGV in `gtk_accessible_update_children`, closing an event's card
in a hurry, 2026-12-30). `unparent_when_closed` holds the parent from the popover's opening until it is taken off,
so a dropped tile lives on, out of sight, that long; the Calendar window's popovers use it, the cards, the event's
menu, the sidebar's, the invitations' and booking pages', and Mail's: the sidebar's menus, the list's row menu, the
person popover and the drop menu of a drag onto the list (LB4, 2026-12-31). Flatpak impact: none.

**The app ID of each window (GNOME, KDE Plasma).** The process is one `GApplication`, `dev.hviid.Cera` (the app ID, kept by the maintainer, 2027-01-01, D-0027), and GTK tells
the desktop every window is that app, so GNOME Shell would draw one Cera however many windows there are. `dock.rs`
gives the Calendar and Contacts windows the ID of their launchers' desktop files (`dev.hviid.Cera.Calendar`,
`dev.hviid.Cera.Contacts`; the Dev build's begin `dev.hviid.Cera.Dev.`), once their surface exists and again as they map.
Mail, the messages opened in windows of their own, the composers and Preferences keep `dev.hviid.Cera`. On Wayland it
is the `xdg_toplevel`'s app ID (`gdk_wayland_toplevel_set_application_id`, which `gdk4-wayland` does not wrap, so it is
declared in `dock.rs` as `quit_on_signals` declares GLib's); on X11 the `_GTK_APPLICATION_ID` property
(`gdk_x11_surface_set_utf8_property`), since GDK writes `WM_CLASS` once for the program and the window cannot have its
own. What GNOME Shell matches on (`shell-window-tracker.c`, `get_app_for_window`): a window with a parent
(`transient-for`) follows its parent; then `WM_CLASS` (on Wayland, the app ID) against the desktop files' names and
`StartupWMClass`; then the sandbox's ID; then the window's GApplication ID (X11's `_GTK_APPLICATION_ID`); then the
process; then the launch's startup notification. So Calendar's and Contacts' windows are found by name on Wayland and by
the property on X11, which is why the entries need no `StartupWMClass` (one shared by the three would pull them into
one app again, as it was measured to on 2026-12-28). The dialogs of a window are `adw::Dialog`s inside it and a file chooser is
transient for it, so they follow it. KDE Plasma's task manager matches the app ID to the desktop file's name, so it
shows three icons the same way (checked on `ind-cera-kde-1`). A window the launcher's `Exec` starts, asked for again by
`cera --calendar`, is raised by the first process through the activation token as before; the startup notification the
Shell made for the launcher ends when a window of that launcher's app appears, which is now the Calendar window itself.
**Flatpak impact:** none to the manifest. In a sandbox the Shell looks the `WM_CLASS` up first and only accepts a
desktop file whose ID begins with the sandbox's own (`dev.hviid.Cera.`), which both launchers do, and the manifest
exports both (names begin with the app's ID); so on Wayland the grouping holds there as well. On X11 in a Flatpak the
sandbox's ID is tried before the GApplication ID, so every window stays under `dev.hviid.Cera` (Mail's icon): the
fallback, harmless. Both read from the Shell's source and not yet seen in a built Flatpak. A debug build's launchers are installed by `lab/gnome-vm/deploy.sh` and
`lab/kde-vm/deploy.sh`. The Mac has one icon per app and none of this.

- GTK 4 and libadwaita, GNOME's HIG. `adw::Application`, single instance; the windows are `adw::ApplicationWindow`s
  the application opens by action (`app.mail`, `app.calendar`, `app.contacts`), which the `.desktop` file's actions,
  the tray and the search provider call. The `.desktop` file's actions
  are command-line options of the one program (`cera --mail`, `--calendar`, `--contacts`, `--new-message`, `--new-event`,
  `--new-contact`, each the action of that name, and `--go-to`, Go To from anywhere, for a shortcut of one's own): the application has `HANDLES_COMMAND_LINE`, so a second
  `cera --calendar` is forwarded to the running one, with the launch's activation token, and ends; a cold start does
  it itself. **Each launcher names its window,** Mail's too (`cera --mail %U`): a command line that names none comes to
  the running Cera as a bare activation, which raises the window GTK last saw focused, and with Calendar's window in
  front Mail's launcher only raised Calendar again (the maintainer's report on 2.3.0, 2026-12-29; reproduced on the
  GNOME VM by the Shell's own launch: Mail's app was not running in the Shell's eyes, since Calendar's window is its
  own app, so the Shell ran Mail's `Exec`, and Cera raised Calendar). What a command line asks is one pure function,
  `application::steps`, tested: each option its action; `--mail` beside links or files left out, so an `.ics` opened
  through Mail's entry shows Calendar's Import… alone; nothing asked, the activation. A bare activation
  (`application::bare`, tested; `cera` alone, or an entry from before) belongs to Mail's app as the desktop draws it:
  it raises the last used of Mail's windows that shows (Mail's, a message's own, a composer, Preferences), opens
  Mail where only Calendar's or Contacts' shows, and with no window at all starts as a first start does.
  `DBusActivatable` stays false (no D-Bus service file to install in a tarball); the `Exec` lines do it all. An action that opens a window and then acts in it, the
  tray's items and these options alike, goes through one function, `application::when_open`: at once when the window
  has shown what the core has, else when it says so (`application::ready`, called as its accounts are open and its
  calendars or contacts listed, so no timer polls), and dropped when it shows no account and the action needs one
  or when the window closes first. Asked for
  first, Calendar opens Mail's window too, which opens the core, as Contacts does. The Homebrew cask rewrites every
  `Exec=` line to the prefix's path, an action's keeping its option and the entry's its `%U` (`ci/cask.py`; the
  tarball's script checks the shape, `cera --OPTION` with Mail's `%U`). **Flatpak impact:** none: Flatpak rewrites each `Exec` of the file, actions
  included, to `flatpak run` with the option and the `%U` (`--mail %U` becomes `flatpak run … dev.hviid.Cera --mail
  @@u %U @@`, the option kept before the files), and the one instance is the app's own bus name; the file's
  `MimeType=` is exported with it, so the sandbox needs no permission for being the default app, and the links and files
  it is handed come as paths in the portal's document folder or `file:` URIs it can read, which Import… and Contacts'
  import already read through GIO. `DBusActivatable=true` would need the exported D-Bus service file and gives
  nothing here.
- **Opening from outside** (built on GNOME, 2026-12-28; the shape is shared, `cera_core::outside`). The desktop file
  says `Exec=cera --mail %U` and `MimeType=` `x-scheme-handler/mailto`, `webcal`, `webcals`, `text/calendar`, `text/vcard`
  and `text/x-vcard`, and the AppStream file `provides` the same: so Cera is among the choices of the desktop's
  Default Apps, which is the whole of "offering to be the default" (Cera never sets itself, nor asks). Whatever
  arrives (a link or a path or `file:` URI as an argument of the command line, from a click in a browser, Files, a drop
  on the dash icon, `gio open`) is **untrusted** and is read once, strictly, in the core's `outside::launch`, with no
  GTK: a `mailto:` link as RFC 6068 has it (the addresses in the path and the `to`, `cc` and `bcc` fields, the first
  `subject` and `body`; `+` stays a plus; a `%` that is no escape, or bytes that are not UTF-8, refuse the whole
  link; a line end in the subject is a space; control characters in the body go; the sender, `attach`, `in-reply-to`
  and every other header are never read, so a link cannot choose a sender, attach a file or make a reply; what is no
  address is left out and counted), a `webcal:` or `webcals:` link as the `https:` address (a port stays, a fragment
  goes; a user name or password, no host, a space or a backslash, or over 2048 characters is refused), a file by its
  name's end (`.ics`, `.vcf`). At most one composer, one Subscribe and one Import… per launch (a page that hands Cera fifty
  links opens one), every `.vcf` together; anything else is said in a notice and opens nothing. **Nothing acts by itself:**
  `mailto:` opens a composer filled in, in a window, for the person to send or throw away
  (`OpenAccount::new_draft_from_link`: a draft in the store, from the account's default address, the text above the
  signature, not saved; one with only a link's address is nothing written, so it goes when closed, as any); `webcal:`
  opens Subscribe to Calendar… with the address filled in, and Proton is asked nothing until Subscribe is pressed (the
  link never asks it to fetch anything); an `.ics` opens Import… as if dropped on the grid, the file read and its count
  said, nothing added before Import; `.vcf` files open Contacts' import with its count and account. They go through
  `when_open`, so with no account signed in each says "Sign in…" (or the import's own notice) and does nothing. **The
  request budget** (`tests/core/guard.rs`): a composer from a link with no address asks Proton nothing, however much
  text; each address in it costs the two key lookups the SDK makes for a recipient added (the same typing it would
  cost, "Using the SDK"), and nothing is saved or sent. The other three read nothing from Proton. Files dropped on
  the app's icon are launched by the desktop with the same `%U`, so they are the same path. A `mailto:` clicked in a
  message is read by the same function and opens Cera's composer in the window it was clicked in, from the account
  whose message it is, never the desktop's default mail app.
- Mail bodies in WebKitGTK 6 (`webkit6`), sandboxed, JavaScript off, network refused, Cera's own scheme for inline
  pictures. Remote pictures, once allowed, are fetched by the core through Proton's proxy (the SDK's image loader)
  and served through the same scheme, so the web view itself never reaches the network.
- **Bodies and the GPU** (`cera_linux::webkit_gpu`): bodies are drawn on the CPU always unless `CERA_WEBKIT_GPU=on`;
  any other value is the same as unset. Geary and Evolution do the same; Evolution has done so since 2022 because
  hardware acceleration can crash. A body view is as tall as its content, so scrolling moves a page already drawn: a
  long scroll on the lab VM cost the web process 0.01 s of CPU. `CERA_WEBKIT_GPU=on` opts into WebKit's GPU path; if
  a body's web process crashes, the rest of the run falls back to the CPU and that body is shown again. A crash on
  the CPU is not retried by itself: the card says "This message could not be shown." with Try Again, which loads the
  body once more in a new web process, and a second crash of the same body says so with no more tries (the log names
  the message's local ID only).
  **Not chosen: a per-run GPU probe.** It would load GBM and EGL libraries unsafely, and a GPU that passes a probe can
  still paint a body blank. `WEBKIT_DISABLE_DMABUF_RENDERER`, when set, is left to WebKit and reported in the log.
  **Flatpak impact:** none for the CPU default; the opt-in GPU path needs WebKit's `--device=dri` access.
- **The composer** (`linux/cera/src/composer/`): an `AdwWindow` per draft, holding the core's `OpenDraft` and saving
  it a second and a half after the last change and on closing. The body is a `GtkTextView` over
  `cera_core::composer::lines`: the marks as tags over ranges, each line's kind and quote level in a table beside the
  text (GTK keeps a paragraph's look in its characters' tags, and an empty last line has none), the list markers and
  quote bars drawn on a layer over the text's margin, kept blocks as their text under a tag that cannot be edited and
  given back whole. Spelling is libspelling's, which needs GtkSourceView's buffer: both are found with `dlopen` when
  the first composer opens, as Vox Nubis does, so the tarball runs where the system lacks them, with GTK's own text
  view. GTK's undo puts text back without its tags, so the body keeps the marks of the text deleted lately and gives
  them back to text put back where it was; GTK's text views take Ctrl+Shift+Delete (delete to the line's end), so
  Discard Draft's key is caught before them. Discard (the footer's trash, or that key) never asks and closes the composer at once
  and holds the discard until the Mail window's "Draft discarded" toast has gone (eight seconds, or two more if the
  toast is never seen to go), so Undo opens the draft again as it was with no request: Proton deletes a draft for
  good, and the SDK's queue runs an action at once, so a queued discard could not be taken back. What was written
  since the last save goes into the SDK's copy first (`OpenDraft::write_fields_unsaved`), so Undo loses none of it.
  Cera quitting while the toast shows leaves the draft in Drafts, never gone unasked. With the Mail window hidden the
  toast would never be seen, so "Draft saved" (Open) and "Draft discarded" (Undo) are GNotifications instead
  (`composer/said.rs`, `app.open-draft` and `app.undo-discard`), as Undo Send's are. Ctrl+K is Go To in a composer
  too (a shortcut on the window, `go_to_anywhere`); Add Link… is Ctrl+L. The same view is the inline
  reply's card in a conversation and the reading pane's for a draft selected in Drafts (`Composer::in_pane`): opening
  a draft fetches it and looks its recipients up again (`Draft::open`, below), so the pane opens one only once the
  selection has rested on it for 350 ms, and leaving it saves only a change (`OpenDraft::save` asks nothing for a
  draft that says what it said); Return moves that same composer to a window, so one draft never has two (tested:
  `DRAFT_SHOWN_IN_THE_PANE`). The recipient fields are token fields (`composer/recipients.rs`): an
  `AdwWrapBox` of tokens and an entry, the suggestions in a popover that never takes the focus, ranked by
  `quickpick`. The draft's work goes through one queue per window, in order: tokens put on the draft
  (`OpenDraft::set_recipients`), then each save of them, so a save never races the tokens it follows; the SDK's
  checks come back through `OpenDraft::watch_recipients`, each token taking up its state. Files (`composer/
  attachments.rs`): a strip of chips over the bottom bar, the draft's files read again every 0.7 s while one uploads;
  Attach is `GtkFileDialog`; drops are one `GtkDropTarget` for a file list on the whole view, in the capture phase so
  it comes before the text view's own drop of text, which would put a file's address in the text, a drop over the
  text putting pictures in at a mark there; the target preloads the list as it enters, so files over Proton's limits
  are refused while they hover (`drafts::room_for_paths`, the sizes alone read), the reason shown and the drop
  declined; a paste of files or of a picture is taken before the text view's paste,
  a pasted picture written as PNG into Cera's cache (`pasted/`) for the SDK to copy, and removed after. **Flatpak
  impact:** none for the window: the file chooser is the portal's (`GtkFileDialog` uses it in a sandbox, seen
  attaching a file in the Flatpak on the lab VM, 2026-12-28) and hands over paths through the document portal, drops and pasted files come as a file list through the FileTransfer portal
  (GTK reads them so; a drag's list is read as it enters, and the files' sizes from the document portal's paths), and
  the pasted picture goes to the app's own cache, so no filesystem permission is needed; the
  Flatpak carries libspelling beside the GNOME runtime's GtkSourceView, as Vox Nubis's does.
- The keyring through `oo7` (Secret Service, or the portal inside a Flatpak), one item per secret with the app's ID
  and the secret's name, unlocked with the Secret Service's prompt before each use ("Signing in"). Where there is no
  Secret Service, Cera keeps nothing and says so; the lab's file keyring stays in `cera-dev`, out of every app's reach.
  Every call runs on the keyring's own runtime (one thread, `cera-keyring`) over one bus connection that the calls
  share: made on the first call, and again after a call that failed or gave no answer, since a connection gone bad
  fails every call after it. One connection rather than one per call: fewer connections made (each a socket, `Hello`
  and an encrypted session, which were where the hang below sat), and the connection's tasks live on a runtime that
  outlives every caller. The caller waits on a channel under the core's deadline ("Signing in", "No keyring call
  waits for ever"); past it the connection is dropped and every call under way is aborted, so none is left waiting.
  One unlock is asked at a time, so several calls show one prompt, and a prompt open is marked for the deadline and
  for the start's page, which says "Waiting for the Keyring" while it is. Inside the Flatpak connecting asks the
  Secret portal for the file keyring's key, which may show the host keyring's prompt, so connecting there is marked
  as a prompt too; the portal needs no `talk-name`, and the deadline and the page are the same. Before, the core's
  call waited on a worker of the app's runtime (`block_in_place`, then the runtime's `block_on`), and `oo7`'s bus
  connection connects its socket with a `spawn_blocking`. tokio 1.52.0's blocking pool could leave that task queued with no thread to run it: a thread just
  woken to take `block_in_place`'s replacement worker (which never ends) still counted as idle, so the pool notified
  it rather than starting a thread. Nothing else asked the pool after, and the start stopped at "Opening…" with every
  thread idle, about one cold start in ten on the lab's GNOME 50 and Plasma 6.8 (2026-12-29: the backtrace parked in
  `SecretService::load`, no bus connection from `oo7`). Hence tokio 1.55.1 at least, whose pool is again one locked queue by default
  (the sharded one only with `TOKIO_UNSTABLE_SHARDED_BLOCKING_QUEUE`, which Cera never sets), the spawner taking an
  idle thread off the count under the lock as it notifies it; and
  `the_keyrings_wait_finishes_beside_an_idle_blocking_thread` in `cera-linux`, which failed on 1.52.0 with the old
  wait and now runs the keyring's own.
- The window follows the core's accounts: an account Proton signs out while Cera runs closes at once
  (`Model::listen` over `Core::signed_out`), and the Mail window shows it again with a banner naming it, or the
  sign-in page when it was the last. Accounts are named by Proton's display name, the address when there is none.
- The lists are fed by the core's feeds (`cera_core::views::feed`): the window is woken once when something changed,
  takes the changes by place, and applies them to a `gio::ListStore`, so a list changes only what changed.
- The unread count on the dock icon through the Unity launcher API (`com.canonical.Unity.LauncherEntry`) for the docks
  that read it (Dash to Dock, Plasma's task manager); GNOME's own dash shows none. Reminders are posted at high
  priority, since the notification portal has no calendar category.
- The tray as a StatusNotifierItem on D-Bus, as Vox Nubis's; the GNOME search provider for mail, contacts and events
  (subjects and names, never bodies; `search_provider.rs`, over `cera_core::desktop_search`). It is
  `org.gnome.Shell.SearchProvider2` on the application's own bus connection, at `/dev/hviid/Cera/SearchProvider` under
  the application's name, registered as the application starts; `linux/packaging/dev.hviid.Cera.search-provider.ini`
  names it to the Shell. It answers from the running app only: a search must not start Cera and its network, so its
  D-Bus service is not activatable on its own, and with Cera not running the Shell's call finds no one and shows
  nothing of it. A row's ID says what it opens (`desktop_search::Opens`), so a click needs nothing kept: it runs the
  notifications' own actions (`app.notification-open`, `app.notification-event`) or Show Contact, and Cera's icon
  runs `app.go-to` with the words. The Shell reads search providers from the system's data folders only
  (`XDG_DATA_DIRS`): the tarball carries the file in `share/gnome-shell/search-providers`, which the Shell finds where
  the prefix's `share` is among them. The Homebrew cask puts the file in a folder of Cera's own,
  `$(brew --prefix)/share/cera/gnome-shell/search-providers`, and writes `~/.config/environment.d/60-cera.conf`, which
  adds that folder to `XDG_DATA_DIRS` from the next login (`XDG_DATA_DIRS=${XDG_DATA_DIRS:-/usr/local/share:/usr/share}:`
  and the folder: systemd's environment.d syntax, which the user manager reads as it starts, before GNOME Shell);
  uninstalling removes both (`ci/cask.py`; seen on the lab VM, 2026-12-28, after a fresh login). Not Homebrew's whole
  `share`: that would put every formula's desktop entries in the app grid and their D-Bus and GSettings files in the
  session. No D-Bus service file is needed, since the provider is not activatable. **Flatpak impact:** the provider is
  exported with the app (Flatpak exports `share/gnome-shell/search-providers` files named for the app's ID), and the
  Shell calls the app's own bus name, which the sandbox owns already; no new permission. Flatpak adds
  `DefaultDisabled=true` to an exported provider, so GNOME shows Cera's results only once the person turns Cera on in
  Settings, Search, and nothing in the sandbox may turn it on: Preferences, General, says so in a Flatpak (seen on the
  lab VM, 2026-12-28). The Shell keeps one provider per `ObjectPath`, the first it reads, so a Dev build's and the
  Flatpak's on one desktop answer as whichever comes first.
- **KRunner's runner** (`krunner.rs`) is `org.kde.krunner1` on the same connection at `/dev/hviid/Cera/KRunner`, beside
  the provider, over the same gathering (`search_provider::with_items`) and the same core matching
  (`desktop_search::matches_query`, the query split at whitespace): `Match` answers `a(sssida{sv})` (the row's ID, title,
  a Breeze icon name, type 70, relevance falling with the position, `subtext`), `Run` does what the provider's
  `ActivateResult` does (`search_provider::activate`), `Actions` is empty, and `SetActivationToken`, which KRunner calls
  just before `Run`, hands its token to GDK as the tray's click does (`tray::focus_next_with`), so Plasma lets the
  window come forward. `linux/packaging/dev.hviid.Cera.krunner.desktop` names the service and path to KRunner
  (`X-Plasma-DBusRunner-*`, two letters at least); KRunner finds it in a data folder's `krunner/dbusplugins`, user's or
  system's, where the tarball carries it (`share/krunner`). A non-wildcard service name is called without activation
  here, so with Cera not running KRunner's call fails and the runner shows nothing, and a search never starts Cera.
  **Flatpak impact:** the file is exported with the app (`share/krunner/dbusplugins`), KRunner calls the app's own bus
  name, which the sandbox owns already; no new permission.
- **On KDE Plasma** the same GTK app runs, as Vox Nubis's does (its ARCHITECTURE.md, "On KDE Plasma"): no Plasma
  interface of its own, and what differs is handled and checked on a Plasma VM. The tray's symbolic icons carry KDE's
  `current-color-scheme` stylesheet, so Plasma draws them in its panel's colours; the Adwaita icons Breeze lacks are
  carried by the app under names of its own; notifications go to Plasma's server (the portal in the Flatpak), checked
  for their buttons there; the search provider has a KRunner runner beside it (`org.kde.krunner1`) answering from the
  same code; the clock format follows Plasma's setting (the 12 or 24-hour choice of the panel's digital clock in
  `plasma-org.kde.plasma.desktop-appletsrc`, watched, else the region's). The libraries are the system's: Kinoite and
  Fedora 45 have OpenSSL 4, and the tarball's SQLCipher carries its own (below). The system calendar's mirror reaches Plasma's clock through
  Akonadi ("The system's calendars and contacts").
- **SQLCipher's OpenSSL is built in** (decided 2026-12-28): on Linux `cera-core` turns on `libsqlite3-sys`'s
  `bundled-sqlcipher-vendored-openssl`, so `openssl-sys` builds OpenSSL from the source `openssl-src` ships (OpenSSL
  4.1, Apache-2.0, recorded in `THIRD-PARTY-NOTICES.md` and the tarball's licenses) and links its `libcrypto`
  statically. The window needs no OpenSSL of the system's: Fedora 45 and Kinoite 45 ship OpenSSL 4 and no
  `libcrypto.so.3`, Fedora 44 and Ubuntu 26.04 OpenSSL 3 and no `libcrypto.so.4`, and one tarball runs on both. It is
  the one OpenSSL Cera links: its TLS is rustls, and `openssl-sys` through `native-tls` is in the SDK's WebAssembly
  build only. The system's own libraries still load the system's OpenSSL (WebKitGTK, libsoup and what they load), so
  `ldd` lists `libssl` and `libcrypto` through them. The GNU linker exports a symbol the program defines whenever a
  library in the link uses one of that name, which would have the system's `libssl` call the window's OpenSSL in place
  of its own: the window links with `--exclude-libs,ALL` (`linux/cera/build.rs`) and exports none of its archives'
  symbols (OpenSSL's nor SQLCipher's), so each side keeps its own. The tarball's script checks both: no OpenSSL among
  the window's `NEEDED`, no OpenSSL symbol in its dynamic table. Debug builds and the tests build the same way, so the
  gate tests the crypto that ships; `openssl-devel` is not needed. OpenSSL's build runs once in each target folder:
  about four minutes of a release build from nothing (15 min 47 s in all, 14 cores) and one of a debug build's,
  beside the rest, and SQLCipher's build waits for it; the window grows by about 5 MB. The cost: a fix to OpenSSL reaches Cera with a new build
  (`cargo update -p openssl-src`, the `release` skill's traps), not from the distribution. Not chosen: the system's
  `libcrypto` (a binary for OpenSSL 3 or for 4, never both), a `libcrypto.so.3` carried in the tarball (the same
  update cost, with a second shared copy and an rpath). **Flatpak impact:** none; the Flatpak builds the same, and
  the runtime's OpenSSL stays its libraries' own.
- **Only the desktop's base is linked** (D-0163, the maintainer, 2027-01-02: "if a file is missing, we cannot accept
  that everything dies, this would make cera very fragile"). The tarball's window (`libexec/cera`) links the system's
  GLib, GTK 4 with its Pango, Cairo, GdkPixbuf and Graphene, libadwaita, WebKitGTK 6.0 with its JavaScriptCore and
  libsoup, GStreamer with its base plugins' libraries (`app`, `audio`, `video`, `pbutils`), the C++ runtime and
  glibc, and nothing else: each comes with the GNOME or Plasma desktop that runs Cera, and WebKitGTK alone needs
  GStreamer's. The launcher (`cera-launcher.sh`, its `libraries`) looks for every one of them before it starts the
  window, in the loader's cache read once and by shell alone (about a tenth of a second), and a system without one
  is told which library and the package that has it on Fedora, Ubuntu and Debian, and Arch, in a dialog from the app
  grid (zenity, else a notification) and on stderr, never nothing. `cera-tarball.sh` holds the window's `NEEDED` to
  that list, both ways, so a new link stops the build until it is built in, loaded when used, or named in the
  launcher. What is not base:
  - *libvpx* (Meet's VP8 and VP9) is built from source at a pinned commit (1.17.0, as `mac/build-rust.sh` and Vox
    Nubis's tarball) into a static library the window links (`VPX_LIB_DIR`, `VPX_STATIC` for `libvpx-native-sys`),
    exporting none of its symbols. 3.0's tarball linked the toolbox's `libvpx.so.9`, which Bazzite 45 (libvpx 1.17,
    `libvpx.so.12`) lacks, and started nowhere else; each distribution has its own soname. Not chosen: a
    `libvpx.so` in the tarball's `lib/` with an `$ORIGIN` rpath, which would sit in the process's global scope where
    GStreamer's vpx plugin, linked to the system's libvpx, binds to it (Vox Nubis's "abi mismatch"). The build needs
    nasm; about a minute, once per target folder.
  - *Poppler* (the attachment preview's PDF) is loaded the first time a PDF is shown (`poppler.rs`, `dlopen` of
    `libpoppler-glib.so.8` and the six functions `preview_pdf` calls), so without it Cera starts as any other and
    the preview says "This system lacks Poppler's PDF library", naming the packages. D-0158's helper process later
    takes Poppler out of the window's process altogether.
  - *OpenSSL* and Google's *audio processing module* with its abseil are built in (above, and `cera-tarball.sh`).
  **The release refuses a window a current system cannot load** (`ci/libraries-check.sh`, a step of
  `ci/release.sh build`): in podman containers of a current Fedora (`fedora:latest`) and of Bazzite
  (`ghcr.io/ublue-os/bazzite:stable`), with the launcher's base installed as it names it, the loader lists the
  window's libraries, and one not found fails the build with its name and the system. 3.0's tarball fails it
  (`libvpx.so.9` on Bazzite). **Flatpak impact:** none. The Flatpak links libvpx from the GNOME runtime, as before
  (`libvpx-native-sys` through pkg-config, no `VPX_*` set there), and builds Poppler as a module in `/app/lib`, which
  the sandbox's loader finds for `poppler.rs` as it found it for the link.
- Packaging as Vox Nubis's: a release tarball with a launcher that checks the system's floor, the Homebrew casks in
  the maintainer's tap installing it, and a Flatpak; no rpm or deb (Vox Nubis's ARCHITECTURE.md, "Not chosen: rpm and
  deb packages": systems below the tarball's floor get the Flatpak). A Flatpak kept possible (every design change states its
  Flatpak impact).
- **The Flatpak** (`linux/flatpak/`, as Vox Nubis's): `dev.hviid.Cera.yml` on the GNOME 51 runtime with the Rust
  SDK extension, built offline from a source archive whose crates are vendored (`source-archive.sh`, which keeps
  the `proton` registry's patch in `.cargo/config.toml`), by `flatpak-builder` in a privileged Fedora container
  (`build.sh`, podman, its state in `~/.cache/cera-flatpak`); it carries libspelling beside the runtime's
  GtkSourceView, and checks that `cera --version` says the build's version. The app behaves the same inside the
  sandbox; where it cannot, it knows it is in one by `/.flatpak-info` (`cera_linux::portal::sandboxed`) and says so:
  the Background portal's leave and status line ("Notifications and running in the background"), Open at Login
  through the portal, a drag out of a staged file through the FileTransfer portal (`attachments::Staged` offers
  `application/vnd.portal.filetransfer` and hands over the key; GTK does it itself for a file list), and Preferences'
  word on GNOME's search. Its `finish-args`, each for one thing:
  - `--share=network`: Proton's API, and remote pictures through Proton's proxy.
  - `--socket=wayland` and `--socket=fallback-x11`, with `--share=ipc` for X11's shared memory: the window.
  - `--device=dri`: GTK's drawing on the GPU, and WebKit's opt-in GPU path.
  - `--talk-name=org.kde.StatusNotifierWatcher`: the tray.

  Nothing more: no home folder (files come and go through the file chooser, document and FileTransfer portals),
  no `talk-name` for notifications, Background, OpenURI or the keyring (portals: the Secret portal hands the app a
  key for `oo7`'s file keyring in its own data folder, so a Flatpak's sessions are not the tarball's), and the search
  provider is the app's own bus name. Checked on the lab VM (2026-12-28): signing in, Mail, Calendar, Contacts, the
  tray, notifications, the search provider (once on in Settings), Open at Login, `--background`, Background Apps'
  status line and the file chooser; the drag out to another app is built and not yet tried there.
- **Shortcuts Outside Cera and Go To from anywhere** (DESIGN.md, "Go To from anywhere"): the desktop's Global
  Shortcuts portal (`org.freedesktop.portal.GlobalShortcuts`: version 1 on GNOME 50, version 2 on KDE Plasma 6.8;
  `cera_linux::portal::GlobalShortcuts`, `linux/cera/src/global_keys.rs`). Nothing is bound until the person
  presses an action's Set… in Preferences; Cera never records a key, the desktop's own dialog does. The pure parts (the
  seven actions and their stable ids, Go To's suggested `LOGO+k`, the whole set kept in each bind, the row's words,
  the command per install) are `cera_core::outside_shortcuts`. The portal's rules shape the code:
  - **Each Set… binds the whole set again**, every action bound already and the new one (never fewer: both desktops
    remove the key of an action a bind leaves out, GNOME 50 from its settings, Plasma 6.8 through
    `removeAllShortcuts`), first in the session open now. Plasma 6.8 takes it there; GNOME 50 refuses a second bind
    ("Session already has bound shortcuts", the portal's rule that a session binds once), and then a new session binds
    and becomes the current one, whose ShortcutsChanged the rows follow. No session is closed while Cera runs
    (`Session.Close` is never called), and every open one is still heard: GNOME 50 sends a key to the session that
    first bound it, not to the newest, and on Plasma 6.8 a closed session's actions stopped firing (below). One press
    is acted on once, by the action and the desktop's timestamp, should a desktop send it to two sessions. At the start Cera opens
    a session and binds again, with no suggested key, the actions an earlier run set, which the desktop knows and binds
    without asking; with none set, it binds nothing. Which those are Cera keeps itself, one id a line in
    `outside-shortcuts` in its data folder (`outside_shortcuts::remembered`), since GNOME 50's ListShortcuts answers a
    new session with nothing though it keeps the keys (`org.gnome.settings-daemon.global-shortcuts`); Plasma's lists
    them, and Cera binds both.
  - **Change…** is the portal's ConfigureShortcuts (version 2), which on Plasma opens System Settings, Shortcuts, at
    Cera. With version 1 (GNOME 50) it binds again, and GNOME binds a key it knows without a dialog, so when the keys
    come back unchanged Cera says where GNOME keeps them (Settings, Apps, Cera Mail, Global Shortcuts;
    `outside_shortcuts::change_where`). ShortcutsChanged and a listing as the page opens bring a change made in the
    desktop's settings into the rows; GNOME sends ShortcutsChanged twice for one change, empty first.
  - **The desktop's words for a key** are shown as Cera's: GNOME 50 says "Press <Super>k" (a GTK accelerator after a
    verb, which also broke the row as markup), Plasma "Meta+K"; `outside_shortcuts::plain_key` makes the first
    "Super+K", and the rows take no markup.
  - **The focus:** an `Activated` key brings `activation_token` in its options (GNOME 50 sends one; Plasma 6.8 sent
    none when the shortcut was invoked through kglobalaccel, and Go To took the focus all the same); it is handed to GDK
    (`gdk_wayland_display_set_startup_notification_id`, the call `GtkApplication` makes with a launch's token) before
    the window the action opens is presented, so it takes the focus on Wayland. Go To's own window then acts on a row
    while it still has the focus and closes once the window the row opened has taken it, since Wayland grants the
    focus only from a focused window.
  - **The dialog's parent** is given as an empty string: a Wayland handle needs `xdg-foreign` through `gdk4-wayland`,
    which Cera does not link, so the desktop's dialog opens on its own.
  - **Outside a sandbox** a host program has no app ID the portal can read, so the connection first calls
    `org.freedesktop.host.portal.Registry.Register` with Cera's ID (xdg-desktop-portal 1.19 and newer); the desktop
    keeps the shortcuts under it. A Dev build registers as `dev.hviid.Cera.Dev`, so its shortcuts are its own.
  - **Where the portal is missing** (an older desktop, a window manager without one) the rows are hidden and the
    page's commands remain: `cera --go-to` and the six launch options, for a shortcut of the person's own.
  - **No request to Proton:** Go To from anywhere reads the store alone (`OpenAccount::held_events`, the contacts and
    the senders on this computer; the budget `GO_TO_FROM_ANYWHERE` in `tests/core/guard.rs`, first 0, again 0).
  - **Plasma 6.8 and a closed session** (seen 2026-12-29 on the lab's Plasma 6.8.4): when each Set… bound in a new
    session and closed the one before, the keys of the actions the closed one held stopped firing, though kglobalaccel
    listed them as Cera's and active, System Settings showed them, and invoking them through kglobalaccel still
    reached Cera. The portal's backend makes each session's actions in kglobalaccel under the app's one component, and
    the close marks them inactive (`setInactive`) after the new session has registered the same names; setting the key
    again through kglobalaccel or System Settings did not bring it back. Bound again in the one session, Meta+K (Go To)
    and Meta+J (New Contact) fired after a later Set… and after three restarts of Cera (the process's end closes its
    session before the next start binds again); on GNOME 50 Super+K, Super+J and Super+Y did after a Set… that needed
    a new session, and after a restart (2026-12-29, both VMs, synthetic input).
  **Flatpak impact:** none to the manifest. The portal is `org.freedesktop.portal.Desktop`, which the sandbox reaches
  with no `talk-name`, and it knows the app's ID there; the page's commands read `flatpak run dev.hviid.Cera --go-to`
  in the sandbox (`/.flatpak-info`). Not yet tried in a built Flatpak.
- **The app icon and its choice** (DESIGN.md, "The icon"): `dev.hviid.Cera.svg` (Ivory, its dot red, in GNOME's
  frame) is the app icon in the icon theme, scalable only, as Vox Nubis's (GNOME Shell draws it from the SVG, seen in GNOME 50), and
  `dev.hviid.Cera-symbolic.svg` the symbolic one. What the choice is, and each look's name and default, is the core's
  (`cera_core::app_icon`: `Ground`, `Wax`, `Frame`, `AppIcon`; a ground for each style kept as `appIconLight` and
  `appIconDark`, none until chosen, which is Ivory, and `sealWax` and `appIconFrame` in `settings.json`; a value of
  the earlier icon, a tablet or an envelope, reads as none). Every drawing is carried in the program
  (`cera_linux::app_icon::RELEASE_DRAWINGS`, `DEV_DRAWINGS`: the release's ten looks and the Dev build's six, each
  for Mail, Calendar and Contacts (`cera_core::app_icon::Launcher`), by their icon names)
  and the window writes this build's into the cache folder the icon theme searches (`crate::icons::install`), so the
  window, About, the sign-in page and Preferences' choice find any look by name, in a tarball, a checkout or a
  Flatpak alike, and removes from it the drawings of its own name the build no longer has (an earlier version's looks);
  a test holds the table to the drawings `draw.py` makes. App Icon is applied as Vox Nubis's is (its
  ARCHITECTURE.md, "The app icon's choice", where the alternatives were weighed): GNOME Shell shows an app's icon from
  its launcher entry and knows the window by its app ID, and a desktop entry has one `Icon` and none per style, so the
  choice writes the `Icon` line of the three launcher entries, Mail's (`<app id>.desktop`), Calendar's and Contacts'
  (`<app id>.Calendar.desktop`, `.Contacts.desktop`), each with its own drawing of the look of the desktop's current
  style, and writes them again when the style turns (`cera_linux::app_icon::apply`, off the window's thread, from libadwaita's style as it starts and when
  the choice or the style changes, also while the window is hidden; Calendar's and Contacts' windows show their
  launcher's drawing, `crate::icons::show_in_window` from `crate::dock::group`). The release's own look (Ivory,
  red, in GNOME's frame) is named by each launcher's icon name, which every install puts in the icon theme; any other by the path of a copy of its
  drawing in the data folder, since the Shell reads the entry outside Cera and Cera's cache folder is not in its theme;
  the copies of both styles' looks stay and any other goes. Over a system package's entry (the lab VM's, in
  `/usr/local/share/applications`) Cera writes one of its own in `~/.local/share/applications`, marked in its first
  line and removed again while the release's own look is named, and the folder's `mimeinfo.cache` is made again with it (`app_icon::refresh_mime_cache`, as `update-desktop-database` makes it): an entry of the user's folder shadows the installed one, and GIO lists the apps for `mailto:`, `webcal:` and `proton-meet:` from the cache of each folder, so without one there it listed none; the user's own entry (Homebrew's cask, a link left
  alone) is changed in its `Icon` line only. KDE Plasma's launcher and task manager show a change at once; GNOME Shell
  when Cera starts again (seen on the lab VM: the dash drew the new look only after a restart), its app grid from the
  next login. **The Dev build** (a debug build, `dev.hviid.Cera.Dev`) draws every look with a blue dot whichever wax is
  chosen, under icon names of its own (`dev.hviid.Cera.Dev-<look>`), and always writes its entry's `Icon` as a path,
  since its icon is in no theme. **Flatpak impact:** no choice. A sandboxed app cannot change the entry its Flatpak
  exports, so the Flatpak exports Ivory for the three launchers (`dev.hviid.Cera.svg`, `.Calendar.svg`,
  `.Contacts.svg`, the manifest's install lines) and hides App Icon, with the Appearance page, and Go To's rows for it
  (`settings_rows::set_sandboxed`, from `cera_linux::portal::sandboxed`).
- **GNOME's Mail and Contacts windows' shared marks (W31P2, D-0104, D-0106, D-0135, D-0150, D-0151)**: there is no
  person pane on GNOME (the popover and the Contacts card serve; the core's `person_pane` rows and the two commands stay
  for the Mac's inspector until the designer's pass removes it, and GNOME's context never applies them). **Icon names**
  are checked: a name the theme lacks draws as a grey blob (GNOME 50's Adwaita has no `emblem-ok-symbolic`,
  `emblem-shared-symbolic` or `emblem-synchronizing-symbolic`), so `icons.rs`'s test reads every `-symbolic` name in
  `linux/cera/src` and looks each up in the display's icon theme with Cera's own icons written where it searches
  (run in the gate's broadway display, skipped with none). **Delete actions** are named once by the core
  (`cera_core::deleting`: Move to Trash, Delete, Delete Forever, Remove and Discard, read by `goto::Row::deletes` from a
  row's command name and by `hover::Button::deletes`, a test holding the list to the command tables) and drawn by the
  platform: GNOME's `cera-discard` class is grey at rest and libadwaita's destructive red on hover and keyboard focus
  (`crate::deleting`), on the hover buttons, the header bars, the selection bar, and Calendar's and Contacts' buttons;
  not "asks first" (`destructive`), which a question's red confirm button says for what cannot be undone. A menu item
  cannot be coloured in a GTK menu, so GNOME's menus keep the order (the destructive last, in a group of its own) and
  no colour. **A Relaxed row's screen-reader label** ends with its preview line, after sender, subject, time and where
  a search found it (`mail_window::row_words`'s `preview`, given only where the density shows one; the Mac's rows carry
  the same `spoken`). **The colour picker** is one control for a folder's or label's colour (New Folder, New Label, the
  editor, the folder menu): the core lists its swatches and their words (`cera_core::colour_picker`: Automatic first
  where the place is new, Proton's twenty in Proton's order, names capitalised, `is_chosen`), GNOME draws them round at
  24 px with the chosen one ringed (`linux/cera/src/colour_picker.rs`), and the Mac's editor and menu read the same
  swatches. **Flatpak impact:** none.
- **Allow AI Agents, Plan and Storage** (Preferences, built 2026-12-28): Allow AI Agents (`aiAgents`, off) is Cera's
  own, in `settings.json`, and asks Proton nothing; it starts and stops the server for AI agents ("Cera for AI agents").
  (Window at Launch, built the same day, went 2027-01-01: every launcher names its window, and a bare start opens the
  windows open at quit, else Mail; a kept `launchWindow` is ignored.) An account's plan and storage (`cera_core::plan`) are read from the SDK's store
  (`context().user()`: paid Mail plan, used and maximum space), so showing them asks Proton nothing, checked by
  `tests/core/guard.rs`; the plan's name is a request of Proton's payments service and is not made. **Flatpak impact:**
  none for either (the file sits in the app's data folder; no request, no permission).
- **Attachments previewed (W27P3, D-0136)**: the GNOME window previews what Proton's web app previews, in a dialog
  (`linux/cera/src/preview.rs`). The core decides which files preview and says the words (`cera_core::files`:
  `PreviewKind::of`, told by the declared type and by the extension only where the sender declared none, and the
  words of each case); the window reads the bytes through `OpenAccount::message_file_data`, which Open, Save and a drag
  out read too, so Proton is asked for a file once and a second look, or Open after a look, asks nothing (counted in
  `tests/core/requests.rs`, `an_attachment_previewed_asks_once_and_again_nothing`). A file is fetched for a preview
  only when it is a kind that shows and at most `PREVIEW_BYTES` (40 MB, more than Proton's 25 MB message holds). What
  reads the bytes, each in the window's own process and none handed more than it was meant for:
  - *pictures*: the system's image loading, GdkPixbuf (glycin's loaders and libheif underneath), on a worker thread,
    scaled as it decodes to 2048 pixels and held to 50 megapixels by the header (`picture_size`, which tells PNG, JPEG,
    GIF, WebP and HEIF by their bytes, and reads a HEIF's size from its `ispe` boxes) and again by the decoder's own
    size. HEIC needs HEVC, which Fedora's own packages lack (`libheif-freeworld`), and which the Flatpak's runtime has
    through its codecs extension; a system without it says "No Preview" with the reason, never a crash.
  - *PDF, to be changed* (the maintainer, 2027-01-02, D-0158: "approved - c"): Poppler runs in a small helper
    process of Cera's, with no network, no file but the one PDF handed to it and none of the accounts' sessions or
    keys (in the Flatpak inside the same sandbox, narrowed further), and sends the pages back as pictures, so a fault
    in Poppler reaches nothing of an account's, as GNOME's glycin isolates image decoding. As built, below, it runs in
    Cera's own process.
  - *PDF, as built*: Poppler (`poppler-glib`, loaded when a PDF is first shown by `poppler.rs`, `preview_pdf.rs`), its pages in a column, each drawn
    into an image of its own only while it is in view, so a long report holds a screen of pages. Poppler is C reading a file from the mail, in the process: the limit
    is the size above, Poppler runs no script and follows no link, and a PDF that is locked or damaged says so.
    Chosen over a renderer in Rust because it is what the desktop's own viewers use and draws what mail carries
    (embedded and standard fonts, JPEG 2000 and the rest); the price is the C library's attack surface, taken only for
    a file the person asks to preview.
  - *video and sound*: GStreamer's `playbin` (`preview_player.rs`, ported from Vox Nubis's player with its
    seekable `appsrc` over the file's bytes in memory, a feeding thread of its own, and every state change on a thread
    of its own), its pictures converted to RGB for a texture (`preview_media.rs`: play and pause, the timeline, the
    volume, Space, Left, Right, Up and Down, and a codec the system lacks said by name, "H.264 decoder"). GStreamer
    typefinds the bytes, so the declared type only chooses the view. It is stopped and dropped when the dialog closes.
    Left out of Vox Nubis's player: the YUV upload (GTK 4.20), the codec installer and the teardown's bookkeeping.
  - *text*: the first 200 KB.
  Decrypted bytes live in the preview's memory only (the player's `appsrc` too), so no decrypted copy is written for a
  preview; Open alone writes the private folder it always did.
  **Flatpak impact:** Poppler is built as a module of the manifest (its glib wrapper alone, version 26.12.0; the runtime
  has cairo, FreeType, fontconfig, lcms2, libjpeg, libpng and OpenJPEG; poppler-data, the CJK maps for fonts a PDF does
  not embed, is left out). GStreamer, its decoders and the codecs extension (H.264, AAC, HEVC) are the runtime's, as
  Meet already uses them, and VA-API's drivers come from its extensions; no new permission. The tarball loads
  `libpoppler-glib.so.8` from the system when a PDF is first shown, and where it is missing the preview names it, with
  the packages ("Linux", "Only the desktop's base is linked"). Not in this
  package: a picture drawn without a copy to memory, and GStreamer's hardware decoders for a preview (`playbin`
  chooses what the system ranks highest, which on a GPU with VA-API is its decoder already).

## The wire

What crosses between the Mac's core process and its three apps (docs/design/mac-process-model.md, 3, its rules
numbered there), built in `shared/cera-wire` (the messages), `cera_core::remote` (the service) and
`shared/cera-client` (the apps' end), Rust at both ends, so Swift never touches a message. Linux's app does not use
it; the gate tests it on Linux over a real socket, the real core and the fake Proton (`tests/core/remote.rs`, and the
budgets in `tests/core/guard.rs`), and `cera-dev serve` and `cera-dev wire` drive it with no Mac. It grows one window
at a time: a message comes with the view that draws it (ROADMAP.md, M3). Built so far: the frame and one slice, the
accounts and their standing, the sidebar's places with their counts, and Mark as Read; the core process's page while
it is not open and its own commands; signing an account in; an AI agent's look at the apps' windows; each app's
window-level pages and menus; Go To; the Settings window with its changes, Undo and the request guard's word;
and drag and drop between the apps and out to others.

- **A frame** (`cera_wire::frame`): eight bytes, the head's length and the tail's (each a big-endian `u32`), then the
  head, serde's JSON, then the tail, raw bytes (a picture, a body, a file; so far a window's picture for an AI agent). A head past 16 MB or a tail past
  64 MB ends the connection unread. Why JSON: readable in a log, already a dependency, and a local socket's round
  trip is not where the time goes; a binary head only if measured to matter (rule 1).
- **Hello** (`cera_wire::hello`), the first frame each way, **its shape fixed for good**, since it is the one
  message two builds read: the app sends its kind (`mail`, `calendar`, `contacts`, or `tool` for `cera-dev`), the
  wire's `PROTOCOL`, the version and build number (`CERA_VERSION`, `CERA_BUILD`, as `cera_core::product`) and the
  bundle tree it runs from. The core answers `welcome`, or `refused` with why and its words: another tree is named by
  its place ("Another copy of Cera is running from Downloads. Quit Cera there first.", nothing restarts), another
  build or protocol "Cera was updated; this app restarts." (rule 2). `PROTOCOL` rises with every change to a message
  after hello, so two builds of one's own, which carry no build number, refuse each other too. A first frame that is
  not a hello is closed unanswered.
- **A view is a subscription** (`ToCore::Open`, `Close`; rule 3): a `snapshot` of its rows, then `changes` by
  stable key (`removed` keys, rows `set` whole, the `order` of keys where a row came, went or moved; `views::changes`
  and `views::apply`, the one diff both ends use). Every app that opens a view shares one reading of it in the core
  (`remote::views`, rule 5): the accounts' standing is read from what the core knows, looked at every two seconds
  since a notice has no ring of its own; the places are read from the store when an account comes or goes and when
  its store rings (`OpenAccount::watch_places`), a burst read once after 50 ms. Nothing in a view asks Proton
  (rule 4).
- **Falling behind costs one snapshot:** each connection's frames go out through one queue of 16 (`remote::QUEUE`).
  A view whose change finds the queue full lets its changes go and, once there is room, sends its rows as they are
  then, whole: an app that stops reading costs the core one snapshot of memory, never a backlog
  (`an_app_that_falls_behind_gets_the_snapshot_again_never_a_backlog`).
- **The slice's views** (`cera_wire::views`): `accounts`, each row the account's key (Proton's user ID), its label
  (`account_names`), address, tint and standing, `open` with the account's notice worded for the app's window
  (`states::Notice`, with its kind, problem, offer, rank and whether it holds; a time in it in the platform's clock,
  given to the service) or `signed-out` with "Jane Doe Must Sign In Again…" (it stays listed, `Service::signed_out`);
  `places`, the sidebar's rows in their order (DESIGN.md, "The sidebar"): the places merged across accounts in Cera's
  words by kind (`places::Kind::title`), with one row per account under each where there are two or more, then each
  account's section (its label, its folders' unread for when it is closed), its folders nested by `parent`, each in
  its colour where Proton's folder colours show (`Places::folder_colour`), and its labels with their dots. Each row
  carries its account and the place's ID for the commands and views that name it.
- **Mail's list** (`View::Mailbox`, a sidebar row's key; `remote::mailbox`, 10A, protocol 11): the list of that row,
  read as GNOME's list reads it (`OpenAccount::open_shaped` at the row's kept filter and order, `MergedView::shaped`,
  the core's `Feed`, `mail_window::PAGE` rows asked first), one reading for every app with the same row open (rule
  5). Its rows are keyed `account/place/c|m id`: the head (the list's title and whose, the window's title), a note (a
  failed list, an account late or partial, `mail_window::list_note`), the empty page, held or loading
  (`states::ListState`), and the messages or conversations, each with the words GNOME's row shows
  (`mail_window::row_words`, `row_time`, `chips`), its account's label and tint where several are listed, its hover
  buttons (`hover::buttons`) and its swipes (`mail_window::swipes`). `more` asks the next page; an account's section
  or a place gone is a note, asking nothing. **A selection** is said by its keys (`ToCore::Select`) and answered
  `selected`: the commands on (a verb that turns by the way that applies), those off, the other way of each such verb
  left out of the menus, and the rows' context menu (`mail_window::commands_on`, `triage_menu`), so the Mac's Message
  menu shows Mark as Read or Unread, Star or Unstar, Move to Spam or Not Spam on one key as GNOME's does. A move of
  rows selected answers `follow` first, the row to select next as Settings' After Archiving or Deleting says
  (`triage::follows`). Opening it again, selecting and the rows' changes ask Proton nothing; `more` the next page
  only (`a_mailbox_in_three_apps_asks_what_one_list_does_and_more_the_next_page`).
  **A viewer's selection** (MV, protocol 44): a conversation in a window of its own has no list, so `ToCore::Select` on
  its conversation's view is answered with what its one message can have done to it
  (`remote::conversation::viewer_selection`, over `mailbox::selection_over`): the same commands on, off and left out as
  the list's rows give, read from the conversation as the store last gave it (a conversation unread where any message
  is, starred where any is, none once it is deleted: every command off), less what a viewer has no use for
  (`mail_window::allowed`: no steps, filter or order, no Favorites, no other window, no context menu). The app asks
  again when a mark of its messages changes; it asks Proton nothing (`remote::tests`,
  `a_viewer_says_what_its_one_message_can_have_done_to_it_and_again_as_its_marks_change`). A second whole Mail window
  (New Viewer Window) opens the same views again, each its own to the app: a mailbox and a conversation open in two
  windows are one read in the core, so it asks nothing more than the first window did
  (`requests::a_second_mail_window_and_a_viewer_ask_nothing_more`).
  **The list completed** (MB, protocol 36; the numbers are reserved a package each, so no two agents take one): the head
  note carries the filter and sort menu (`menu`, the core's `list_views::menu` over the kept shape and the open
  accounts: Show, Account where there are several, Sort By, Show All Messages, each with its check, GNOME's popover
  built from the same function), `shaped` (a filter or an order is on) and `metrics` (`ListMetrics` from
  `Density::metrics`: the row's, the row with chips', the picture, padding and gap in points; settings joined to the
  subscription, so a change of List Density words the list again). A shape or step command with a view and no rows
  (`list_views::SHAPE_COMMANDS`, `mailbox::ON_THE_LIST`) is answered before `commands::run`: a shape is kept
  (`list_views::apply`, `Shapes::set`) and reopens the list, asking the place's count once as GNOME's `reshape` does
  (`a_macs_list_asks_only_the_places_count_when_its_order_changes_and_nothing_for_a_step_or_a_picture`); a step
  (`list_views::step`, from the last row selected, down or up, to the next or the next unread) answers
  `FromCore::Follow` and asks nothing. Rows carry their `initials` and name their sender by the card
  (`card_names::CardNames`, kept by the mailbox with a settle of 400 ms after a contact changes). The pictures are
  asked in a batch, `ContactsRequest::SenderPictures { keys, dark }` (the core's `sender_picture_in`, the store only),
  and the Mac puts a logo on the core's plate with `picture_on_plate` (`cera_wire::picture_contrast`, shared with the
  core) and asks again for a sender with none after `no_picture_life_seconds`.
- **A conversation** (`View::Conversation`, a list row's key and whether to show the messages its place leaves out;
  `remote::conversation`, 10B, protocol 14): one reading for every app with the same key open, as GNOME's pane reads
  it (the thread watched before its first read, `OpenAccount::thread`, the recipients and expiry from the store). Its
  rows are the head (`reading::head_time`), a note (gone, loading after a moment, failed with Try Again, the messages
  left out with Show or Hide Messages), "N more unread messages" with the cards it unfolds, and the message cards in
  the order Settings gives, each with its initials, sender, recipients as people, time, unread and star, whether it is
  open, its answers (Reply All off with "No one else to reply to") and its "…" menu in one order, the core's commands
  served on that message and the tools the window does (`mail_window::MESSAGE_TOOLS`, as `mac_menus::SERVED` says).
  **What a card shows** is asked by `ToCore::Reading` and answered `FromCore::Reading` with its bytes in the frame's
  tail: a body (`BodyShowing`: remote content and pictures as asked, the link colours) with its notices and their
  offers, the quote's offer, its files' cards and its links, four bodies at once per conversation
  (`reading::BODIES_AT_ONCE`); a picture through the core (an inline one by its `cid`, a remote one through Proton's
  proxy, `bodies::KeptPictures`); a file's bytes from memory with what the core asks first; Show Headers' and Show
  Original's text, cut at 1 MiB; a link's opening (`links::opening`: open, ask with the reason, refuse); Edit… on a
  scheduled message and Unsubscribe, done by the core. **What showed** is said by `ToCore::Showing`: the core marks
  read what stayed shown for the delay Settings gives, gathering 100 ms of them into one request per account
  (`reading::READS_TOGETHER`), and never what was hidden first. **Which conversation is in front** is said by
  `ToCore::Front` (a conversation's key or none, kept per connection, cleared when it leaves): new mail in it is not
  notified (`notices`). Opening one asks Proton what GNOME's pane asks and three apps with it open no more
  (`a_conversation_over_the_wire_asks_what_gnomes_pane_does_in_one_app_or_three`); reading on asks the bodies it
  shows and one mark for what showed together
  (`a_long_conversation_over_the_wire_reads_on_and_marks_what_showed_in_one_request`).
- **The window's pages and menus** (`View::Pages`, `View::Menus`, read from the accounts' view, so they ask nothing
  either): `pages`, by key, the sign-in window's first page (`sign-in`, naming the accounts Proton signed out), the
  notice naming them with Sign In… while there are some (`signed-out`), and the most pressing of the accounts' notices
  worded for the app (`notice`), each a page of the wire (a kind, a title, words and offers); `menus`, each app's menu
  bar and Dock menu (`cera_core::mac_menus`, DESIGN.md's menus), every title and key from the command tables, an item
  either a command of the core's, marked served or not (`mac_menus::SERVED`: each window's package serves its own;
  Mail's list serves the triage of the rows selected, 10A), or
  an act of the app's own by name (About, Add Account…, Quit Cera, another app's window, Sign In Again for an account),
  and a command the tables title only for what is selected left out until its window comes. A page's offer is likewise
  a command, an act or a question asked first (`Offer::asks`). Every word of the sign-in is `cera_core::sign_in_page`'s,
  which GNOME's page reads too.
- **The Settings window's rows** (`View::Settings`, `View::Preferences`; `cera_core::settings_page`, 9A; wire
  protocol 8): the pages of the catalog (`settings_rows`) in GNOME's order and by GNOME's names (Accounts, General,
  Appearance, Notifications, Mail, Calendar, Privacy and Security, AI Agents; Notifications holds Calendar Reminders
  and New Invitations, which tell the notifications running at once (`Asked::Notifications`, `Notes::want`), and, since
  MG1 (wire protocol 33), New Mail for each account: a choice (Inbox Only, Inbox and Chosen Folders, None) and, while
  it is Inbox and Chosen Folders, a switch for each folder and label (`notify::choosable`, which GNOME's window reads
  too), kept in the account's own store and followed by its notifications at once (`Asked::NewMail`, `Notes::choose`),
  the store's alone, so a change or a look asks Proton nothing (`new_mail_chosen_in_settings_asks_proton_nothing`);
  Calendar's and Contacts' own rows as GNOME has them), as one list: a head for each page, then its settings, each with its group, title, the line
  saying what it changes, the **setting's name** a change is made by, "Your setting in Proton, the same on every
  device" where Proton keeps it, and its **slots**, one for a setting of Cera's and one for each open account where
  Proton keeps it and there are two or more (labelled by the account). A slot is a control the window draws
  (`Control`: a switch, a choice, a stepper, a text, a button with the question it asks first, or a note), so no
  setting is drawn by name in Swift; MG1 added `Control::Pictures` (a choice among pictures the app has as assets, App
  Icon's grounds: the core names each picture, the app draws it and sets the Dock's icon from the one chosen for the
  system's style), the Accounts page's Address, Plan and Storage rows and Sync's Copy Contacts To read-out (each
  account's state from `contacts::bond::page::read`, the stores alone), and a page with nothing on it is no tab. The
  About panel's text is `cera_wire::about::NOTICE`, which the app asks of `cera-client` (`about_notice`), the same
  words as GNOME's About window. The Settings view is read when the window opens, as GNOME's Preferences is:
  Cera's own settings and the accounts' names from files, Proton's from the store (`OpenAccount::proton_settings`) and
  the one calendar call, asked once and kept a few minutes, so showing it, again and again, asks Proton nothing more
  than that one request (`the_settings_window_asks_proton_only_for_a_setting_of_protons_it_writes`). `Preferences` is
  Cera's own settings alone, which every app keeps open: it is what follows them outside the window (Style, an offer),
  and while Open at Login's offer is due (`login::offer_due`, with a login item to offer) it holds the offer as a row
  of its own (`open-at-login-offer`, the words `login`'s), which the app that has just signed an account in asks and
  answers.
- **Settings' search field** (FF, D-0059; wire protocol 56, `View::SettingsSearch { find }` with `SettingsFound`
  rows): one filter in the core, `settings_rows::find`, over the catalog's words, the same Go To finds a setting by
  (`goto_rows_for_in`, its tiers, the group and the page's title added as keywords), pages matching by title first, then
  settings by tier and score, each with its page, its place ("Mail · Reading") and a target the window opens
  ("page|setting|account", Go To's). GNOME's Preferences calls it in process; the Mac's Settings opens the view, which
  the core serves again when the accounts change (an account's own rows carry its label). It reads the catalog and the
  open accounts' labels only, so a search asks Proton nothing. The words ("Search Settings", "Search Preferences", "No
  Results") are the wire's (`views::settings_search`), so both platforms and the Mac's client share them.
  **Flatpak impact:** none.
- **Settings, the rest of it** (MG2, wire protocol 40). The Mac's Settings window carries what GNOME's Preferences does,
  every decision in the core. Secondary Time Zone is `Control::Zone` (the zone as Proton keeps it and its words
  `zone_picker::label` says; the button opens Go To's zone picker, `GoTo::OpenZones`, whose act `zone` comes back with
  the purpose `setting:<row's setting>|<account>` and is written as a choice), Default Calendar a choice among the
  account's writable calendars (`AccountInput::calendars`, the calendar list one request kept a few minutes, as the
  window's one calendar call already is), both written to Proton as any setting of its (`ProtonSetting`). Forget What
  Go To Has Learned is a destructive button with its question (`goto::learned::FORGET_*`, which GNOME reads too), Go To's
  Settings… and its setting rows open the window at the page and the row (`settings_page::go_to_target`, act
  `settings`, `mac_menus::SERVED` holding `preferences`). An account's Mail Rules are buttons on its page
  (`settings_page::MAIL_RULES`), each opening a form over the window (MG3 added Folders and Labels, a fifth): **`View::Rules`** (`cera_core::rules`,
  `remote::rules`), answered as `Rows::Settings` so the Mac draws the same rows it draws everywhere. The app picks the
  form's `session` number; the core keeps its state (`rules::Form`: blocked senders, signatures, the auto-reply, the
  filters' list, a filter's builder, the Sieve editor) until the view closes, and every control's change is a
  `Change` named `rules/<session>/<key>` (a row with several slots, the auto-reply's hours and minutes or a value's
  Remove, names its part in the slot's account). A button with the act `save` does the form's one thing and the
  window closes the form where the core said done; an act `open:<what>[:<id>]` opens another form over this one; a
  `Control::Menu` is a filter's Edit, Move Up, Move Down, Apply to Existing Mail… and Delete…, each item a press with
  the question it asks first. What each form refuses (no name, no action, a Sieve script with problems by line, the
  free plan's limits) is the core's words, the same as GNOME's, which now calls the same code for the auto-reply's
  form (`rules::reply`: the weekday and repeat words, the HTML-to-text, the checks). Requests are GNOME's and no more: a
  form reads the store, the auto-reply and the filters each ask Proton once and keep it (`the_mac_settings_window_and_the_mail_rules_forms_keep_to_gnomes_budgets`),
  and a change is the one request GNOME's makes. **Typing in a form's text area** is sent to the core after half a second
  without a key (and on leaving the field), so the form's Save appears as it does on GNOME; the sheet's Done and
  Cancel take the focus off the field, wait for the core to have answered every change sent (`ClientModel.settled`)
  and only then ask the core to close the form (`RulesModel.stop`), so no change reaches a form that is already shut
  ("That form is not open."). A saved signature refreshes the open Signatures list of the account from the store
  (`remote::rules::refresh_signatures`, no request), since the list and the editor are two forms of one session.
  Search Message Content (MG2, after MD) is each account's own row on Privacy and Security: a switch while off and, while on, the
  status lines the core words (`content_search::status_words`, read from the store, no request, again at the window's
  next look), Pause or Resume (`search-content-pause`) and Turn Off… with the question GNOME's dialog asks
  (`content_search::OFF_*`), since off deletes the index.
- **Sync and Folders and Labels** (MG3; no new wire message, so the protocol number reserved for it, 45, is unused).
  Both ride `View::Rules`, the way MG2's forms do. **Copy Contacts To** is, per follower, a row with the core's words
  for where it stands (`contacts::bond::page`) and a button that opens a form for that account: `copy` (turning it on:
  the preview as rows, `rules::copy::TurnOn`, read from the two stores with no request, its one choice being what
  becomes of the follower's own contacts, and **Back Up and Copy** as its answer) or `copy-off` (`rules::copy::TurnOff`,
  **Keep Them as Ordinary Cards** and **Remove the Copies**). A form that is a question says so in its head row's
  `meaning` (Cancel), which the window uses for its leave button. The answer returns at once: the acts run in the core
  process, away from the window (`remote::sync`: both accounts backed up and the bond made by `contacts::bond::say::turn_on`,
  the copies removed or kept by `bond::leave` while `contacts::area::BondControl::hold` keeps the runner from copying to
  the account being taken from, and the runner started again when the hold is let go or a bond was made), each account
  shown busy with the core's words meanwhile, and the result said on the page ("Just Now") for two minutes. What was
  added outside Cera (Move to the main account, Delete asking first), a backup (Restore… asking, Remove) and the options
  are rows of the Sync page with the core's questions (`settings_page::copy_contacts_rows`); the acts are changes named
  `bond-move:`, `bond-delete:`, `bond-restore:` and `bond-remove:` with the follower and the contacts' IDs as the page
  showed them, or the backup file's name, so what is acted on is what was shown. While a copy goes on or an act runs,
  the Settings view reads the stores again every three seconds (no request), as GNOME's page does. The page's drawing
  of the accounts with the arrow between them (`contacts::bond::page::Drawing`, which GNOME draws with its own widgets)
  is `Control::Drawing` (wire protocol 75): the main account's box, the followers' boxes each with a name, a tag
  ("copies") and a detail line, and the arrow's words, with a flag for whether the arrow is drawn, so the Mac draws
  boxes and an arrow and says nothing of its own (`settings_page`, the `set:bond-drawing` row). The "Just Now" result
  goes when two minutes have passed with nothing else going on: the settings loop ticks quickly while the page has a
  result to expire (`Read::saying`), not only while an act runs. What GNOME's page
  decided (the questions, the steps of turning on, the words of each result, the line of names) is `contacts::bond::say`
  now, which GNOME calls too. **Folders and Labels** is an account's fifth Mail Rules row (`folders`): the list
  (`rules::places::List`: Use Folder Colours and Inherit Colour from Parent Folder, one request each and none for the
  value it has; each folder under the one it is in, each label; New Folder… and New Label…) and the editor
  (`rules::places::Editor`: Name, Colour, for a folder Folder Location, Save in one request, Delete… asking first in
  `place_menus::delete_question`'s words), opened by `open:place:<id>`, `open:new-folder` and `open:new-label`; Save
  refuses a name the account has, as the sidebar's does; the list reads again after an editor saved or deleted. A new
  place's colour is Automatic (`pickers::colour_for`, the sidebar's), a choice the core adds. **GNOME's Preferences
  draws the same rows** (W22P4, `preferences/forms.rs`): a renderer of `SettingsRow`s (a switch, a choice as a combo
  row or, where its options are colours, as dots, a text as an entry row, a button as a chevron row, a button row or a
  question; the group's first words as its description; Save in the header bar, a destructive answer in a group of its
  own) and a session that holds the form and runs its acts, which are the core's too (`rules::acts`: `read_folders`,
  `read_editor`, `folders_change`, `place_change`, returning what waits for Proton's answer, which `remote::rules`
  wraps as `Ran` and GNOME hands to `Host::hear`), so GNOME's page and the Mac's core make the same requests, one
  each, counted in `tests/core/mac_places.rs` and `tests/core/requests.rs`. Copy Contacts To's preview and Turn Off
  are drawn from `rules::copy::TurnOn`'s and `TurnOff`'s rows in an `AdwAlertDialog` (`preferences/sync.rs`); the
  acts stay GNOME's own (`bond::say::turn_on`, `bond::leave`), as the process is the window's. Flatpak impact: none.
- **A change** (`ToCore::Change`: a setting's name, an account where it is an account's, and a value: switch, choice,
  number, text or press) is answered `done` or `refused` in the core's words, with the setting as it was. Cera's own
  settings are saved at once and followed (`settings_page::follow`: Sender Avatars, Website Icons, Allow AI Agents,
  which the process is asked to serve or stop, and the rest read when needed); one of Proton's is **one PUT** with none
  if the value is what it already is, and Proton's refusal is "Proton did not take the change: …" with nothing changed.
  An account's name and tint are kept on this computer (`account_names`: no two accounts share a name, at most 24
  characters), and Sign Out… ends the account's session at Proton once (`OpenAccount::sign_out_alone`; the account is
  taken off what the apps are served first and put back if it fails), then forgets its name and what an AI agent was
  allowed of it (`AgentAccounts::forget`). An account Proton had signed out is removed from this computer alone,
  asking Proton nothing. Open at Login is the platform's (`SMAppService` on the Mac, behind the bridge's `Platform`),
  as is Keep Running in the Background, the core's own setting.
- **The Contacts app** (10F; wire protocols 9 and 10; `remote::contacts`, `remote::contacts_write`). Three views, each
  from the stores of the open accounts and nothing else: `View::ContactsSidebar` (the lines of `contacts::sidebar`:
  All Contacts, an account's heading with two accounts, each group with its count, New Group…, the free plan's one
  line), `View::Contacts { place, find, order, style }` (the rows under their letters, one note row in the words of an
  empty list, a group's members by the group's key) and `View::Card { key }` (the sections of `contacts::page`, the
  groups, the notes, "Signed", a notice with Try Again where the card is not whole). The stores are read once for
  every window and again, a moment after a change (50 ms), for the account whose store rang; a card the store lacks is
  fetched once when the selection has rested (`Reads::SETTLE`, as GNOME's window), never by a store ring, and follows
  its contact by Proton's ID where a refresh numbers the contacts anew. A change is `ToCore::Contacts { ask, request }`
  answered by `FromCore::Contacts` (`ContactsRequest`: `Form`, `Save`, `Delete`, `SetGroup`, `GroupForm`,
  `SaveGroup`, `DeleteGroup`, `Undo`), the contacts and groups named by the keys the views carry. The form is the
  core's (`contacts::form`: `of` fills a `ContactForm` from the card, `read_back` reads what was typed against the
  fields it was filled from, so a name's parts, a birthday's year and several notes left alone survive); a save is
  `update_contact` (the three-way merge against Proton's fresh copy) or `create_contact`, and says "Contact saved"
  or "Contact added". A delete is asked first, in the words of `contacts::undo::delete_words`, and answered once
  Proton has it or is said to be waiting. The core keeps what Undo takes back (`contacts::undo`: ten changes for ten
  minutes, an account no longer open taking its changes with it, "Undo anyway?" where another device changed what the
  change set), one list for every window, since the Mac's windows come and go. GNOME's Contacts window uses the same
  module and the same `read_back`. Nothing asks Proton more than the same change through the core's calls does
  (`the_contacts_apps_changes_ask_proton_what_the_changes_need`); the views ask nothing
  (`the_contacts_apps_views_read_the_stores_and_a_card_is_fetched_once`). Menu items the Contacts app serves itself
  (`mac_menus::CONTACTS_IN_THE_MENUS`: New Contact, New Group, Edit Contact, Delete Contacts, the sidebar, the sort
  and the name order) are enabled in its menus but not offered by Go To, which waits for the same commands on a
  selection (`SERVED`); 10F2 gives Go To those commands (`go_to_commands`, below). Flatpak: no change.
  **10F2 (wire protocol 12):** the words of import, export, merge, share, encryption and Add to Group are the core's
  (`contacts::words`), which GNOME reads unchanged. The rest of the requests are in `remote::contacts_files`
  (`ContactsRequest`: the paste box, `NewFrom`, `Paste`, `Pictures`, `Groups`, `AddToGroup`, `Duplicates`, `Merge`, `Share`
  as a QR code in modules the core draws, `Encryption`, `Export`, and the import session: `ImportRead` asks
  ("Import 3 contacts?"), `ImportRun` makes ten and the core waits 2 s before the next step, `ImportStop` ends a session
  and `ImportCancel` forgets it). File bytes ride a frame's raw tail, not its JSON head, and only for files up to
  `LONGEST_IMPORT_FILE` (10 MB; a key `LONGEST_KEY_FILE`, 1 MB), which the apps read from the core, never their own
  number. The card's Encryption rows (`remote::contacts::encryption_rows`: `encryption`, `key`, `remove-key`, `switch`,
  `scheme` and its `choice` rows, `import-key`) say what each address does and what may be changed, the app drawing them.
  Go To over the Contacts window is `GoTo::OpenContacts { text, facts }`: the app sends what is selected (`ContactsFacts`)
  and the core lists the commands that apply (`contacts_commands::rows`, filtered by `mac_menus::contacts_go_to_serves`),
  each a `command` act the window performs as its menu does. Save Contacts In is `Preferences::save_contacts_in`, a Settings
  row on the Mac too. Budgets: an import of N contacts costs the contacts' creations and one read of the store, a merge
  one update and the deletes (`tests/core/guard.rs`); the views and pictures ask nothing.
  **FM2 (wire protocol 54; `remote::contacts_window`):** the window's own words are one answer (`ContactsRequest::Words`,
  a `ContactsWords` of named fields from `contacts::window`), asked once as it opens; each list row carries its context
  menu as command names (`ContactRow::menu`, `contacts::window::row_menu` with the row alone chosen) and a group row its
  own (`SidebarRow::menu`), their titles in the words, so a right click needs no question; several selected ask
  `Menu { keys }`, which also says "3 Contacts Selected". GNOME's window draws the same two menus from the same
  functions. A card line's buttons are named in `CardRow::helps`. While copies are on the core process reads each
  account's `in_area_of` and the bond's standing as GNOME's window does, so the sidebar has "Only in Work" and the foot
  line (`SidebarRow::settings`, the Settings target), All Contacts leaves a follower's own out, `only:<account>` lists
  them with the notice first, and `OnlyIn` is Bring In or Delete… (`remote::sync::only_in`, the Sync page's bond acts,
  awaited so the window says how it went); a new contact's accounts leave the followers out. Cards dropped on the
  sidebar are `DropOnto::Contacts` while they hover (`drag::cards_onto`'s words) and `ContactsRequest::Onto` dropped:
  Add to Group's request for a group of their account, else `copy_contacts_to` and the group joined, Undo deleting the
  copies. Counted in `tests/core/requests.rs` (Bring In, Delete…, a copy across, the one-account reads). Flatpak: no
  change.
- **The composer** (10C; wire protocol 13; `remote::composer`, `cera_wire::composer`). A composer window has a session
  in the core process, kept by its connection: `ComposerRequest::Open` (a new message, a reply, Reply All or Forward
  through `reply_draft_with` and Signature in Replies and Forwards, or a draft) answers `Opened` with the session's
  number, its `ComposerState` and the text as the core's lines (`TextLine`: a paragraph, a list item with the marker the
  core counted, or a kept block named by its number, its text shown and never edited; the blocks stay in the core).
  The app's `NSTextView` holds the live text. Each keystroke is `ToCore::ComposerTyped`, which asks Proton nothing: the
  core runs GNOME's save pace (`save_pace`) and says `FromCore::ComposerWants` when a save is due, and the app answers
  `Save` with what is written, so a draft saves at GNOME's pace whatever the app does. The state is said whole on each
  change (`FromCore::ComposerState`): the tokens in the core's words (`recipients::typing::token_words`), From's
  addresses of every account under their labels, the save's state, whether Send is allowed and why not
  (`composer::window::send_state`), Schedule Send's and Expiration's choices, the password's and expiry's lines, the
  files and the menu. Typing in a field is `Type`, answered with the text it keeps and the list under it
  (`recipients::typing::Completion`, Go To's rules); `Take`, `Finish`, `Remove`, `Move`. Send, Schedule Send's choice
  and Custom… (`Picking`, then `Pick` and `Picked`), Format and From answer `Asked` where GNOME asks first (a send
  without expiration to someone it cannot reach, Plain Text losing formatting), sent again with `anyway`. Files ride
  the frame's tail (`Attach`). The messages on their way, the drafts just discarded and those just closed and kept are
  `FromCore::Flights`, said whole to every Mail app, which shows them at its sidebar's foot with their offers
  (`Flight { key, act }`: Undo, Open Draft, Retry, Dismiss); Undo of a send or a discard opens the draft again through
  `Route::OpenDraft`, and the command `undo` takes the newest flight's Undo before anything else. Discard never asks
  (maintainer, 2026-12-30, `window::discard_shows_undo`): a draft Proton has is held eight seconds with Undo, one with
  nothing written or never saved goes at once; Close keeps the draft and says "Draft saved" with Open. A connection's
  end closes its sessions as their windows would. Budget: a minute of typing, a send, its undo and a schedule
  (`a_composer_of_the_wire_typed_for_a_minute_sent_undone_and_scheduled_keeps_to_its_budget`). Flatpak: no change.
  **The composer completed (MF, protocol 34)**: each token carries its menu (`RecipientToken.menu`, the core's
  `recipients::typing::token_menu`, which GNOME's menu reads too: Edit, Copy Address, Show Contact for a person with a
  card, Move to, Remove) and what Copy Address copies; Show Contact is `ShowContact`, the core reading the cards
  (`person_card::read_across`, the stores alone) and routing Contacts' window to the card. An inline picture is
  `Picture { composer, cid }`, answered with its type and the longest side it shows at (`window::PICTURE_MOST`) and its
  bytes the frame's tail, read from the draft's own copy (`OpenDraft::picture`), which asks Proton nothing. `Links` gives
  the links of a word or a pasted text (`linkify`, in UTF-16 units as the text view counts), and `BookingLink` the
  line Insert puts in (the booking pages read once at the opening and when From changes account, a plan without them
  asked nothing: the budget of `composer_booking_pages`). `FreeTimes` answers Insert ▸ Free Times…'s week (`Week`: every word, hour and cell state, from the store with no request, kept in the session) and `FreeTimesWords` the words the marks make (`Said`, `allowed` false with none marked) or, with `insert`, the runs to put at the caret. Quote More and Less and Indent and Outdent are
  `cera_wire::composer::{quoted, indented}`, plain Rust both apps call (the Mac through UniFFI), so the deepest level
  and "one past the item above" are written once. Flatpak: no change.
  **The inline reply and a draft in the pane (10B2, protocol 17)** ask Proton what a composer in a window asks, no more:
  the same session, hosted by a card of the Mail window instead of a window (`ComposerModel.host`: a window, the
  inline reply of a conversation, the pane under Drafts), so a composer the core says is gone removes the card, not
  the window. `ComposerState.draft` is the draft's local ID, told once Proton has it (a reply has none before its first
  save), which the conversation uses not to show the reply's own draft a second time as a message (GNOME's
  `reply_drafts`). `Close { quiet }` is a draft of the pane left for another row: kept as it was, with no "Draft saved"
  at the sidebar's foot, since it is still in Drafts (GNOME's `closed_quietly`). Pop Out hands the open session to a
  window: the same model, which the window does not open again. The pane's pages for a draft another composer is
  writing (`draft-in-window` with its Show Window, `draft-in-reply`) are the core's words (`reading::DRAFT_IN_WINDOW`),
  GNOME's too. Whether a reply is inline is the core's `reply_in_window` setting, read from the app's preferences
  rows, and the newest end the `newest-first` setting's; one reply per conversation and the pane's rest of 350 ms
  before a draft opens are the app's, as GNOME's window has them.
  **@mentions, Escape and the key chip on the Mac (W21P2, protocol 65)** reach the core's rules (`cera_core::mentions`,
  `composer::window::escape` and `file_title`) and add no rule to Swift. What needs no contact and no store is plain
  Rust both apps call, in `cera_wire::mention` (`typing`, `mentioned_by`, `shortened`, `space_follows`), which
  `cera_core::mentions` re-exports so GNOME reads the same code: the Mac reads it through UniFFI
  (`mentionTyping`, `mentionSpaceFollows`, in UTF-16 units as a text view counts). Whether a run is a mention is
  Proton's address check, which lives in `cera-core`, so Backspace at a mention's end asks the core process
  (`Backspace { text, link }`, answered `Kept { units }` from `mentions::kept_units`: no loose address check of
  Swift's; W22P2, protocol 72); the text view queues key repeats while the answer comes and drops them if the text moved. The people offered are `Mention { query }`,
  answered `Mentioning { rows }` (each row the core's words, its initials, its picture and what Enter writes, the
  link included), read from the store with nothing asked of Proton: a row's `picture` is read by address from what the sender pictures keep, by the list's own rules (the
  contact's photo, else the kept logo, website icon or Gravatar picture), asking nothing, so a person looks the same in
  the list and in a mention whether or not the list drew them since the start, else none and the app draws the initials
  (the maintainer, 2027-01-02, D-0115: "Approved."); To follows the mentions through `Mentions { written }`, sent when
  the text's links change, which runs `mentions::Added::follow` on the session and puts the person in To as typing their
  address there does (the one lookup of a recipient, counted in `tests/core/requests.rs`). Escape is `Escape {
  in_window, written }`, answered `Escaped { how }` (`close`, `close-reply`, `leave`) from `window::escape`; the app
  then closes the window, closes the reply through `Close` (the core throws an empty draft away, at Proton too when it
  was saved), or leaves the card. A file's chip carries `title` and `spoken` (`file_title`, `file_spoken`), so the
  sender's own key reads "Your public key" without the app knowing which file is the key. Tested over the wire:
  `a_mention_and_escape_over_the_wire_are_the_cores` and, counted in `tests/core/requests.rs`, `the_frames_rest_asks_nothing` (the list and Backspace ask Proton nothing). Flatpak: no change.
- **The Calendar app** (10D; wire protocol 15; `remote::calendar`, `cera_core::calendar_window`, `cera_wire::calendar`).
  Three views. `View::CalendarSidebar`: the calendars under their headings (`calendar_window::sidebar_rows`), each with
  its colour, whether it is shown, its mark (`calendar_mark`, the words GNOME's sidebar says), its spoken line and its
  menu (`calendar_menu`, each item marked served or not, `MAC_CALENDAR_ACTS`). `View::CalendarPeriod { view, date,
  mini, hour, rows }`: the period holding `date` laid out as GNOME lays it out (`cera_calendar::view`: `lay_out_days`,
  `lay_out_weeks`, `layout::stack`, `year_months`, `mini_month`), as rows the app draws and never orders: the head (the
  title, the steps' days, today shown or not, the day's hours, the hours the grid shows from `calendar_zoom::snap`),
  the window's own words (`control_words`), a note, the days, the events by area (grid with their column and depth,
  all-day, Month's bars on their line and its timed events as dot rows at their top, `view::lay_out_month`, each with
  its words, spoken line, states and Soft's light and dark tints from `colours::Soft::of`, so the Mac draws the dark
  style's lifted colour as GNOME does), "N more", the hours' labels with a secondary zone's, the mini month (`mini`,
  its days' marks) and Year's months. `hour` is the grid's hour in points, for the shortest tile
  (`calendar_zoom::least_minutes`); `month` is the room under a Month day's number and the app's bar and dot row
  heights, in points (`MonthRoom`). The
  period's days are one reading for every view of them (rule 5), the same reading GNOME's window makes
  (`OpenAccount::period_read` over the calendars shown, a step settled by `Steps::settle`), read again when the store
  rings (`ring_wait`, GNOME's 400 ms quiet, 1500 ms at most) and each minute for the now line. A reading stays three
  seconds after its last view closes (`LINGER`), so the app opening the next period before closing the one before, or
  a quick step back, finds the days read; while no view wants it, or once none does part way through a read (the next
  step closed the view the read began for), it reads the store only (`while_wanted`) and says it is loading, so a view
  that comes back within the linger waits for the days to be read again, Proton included, never showing the period
  empty as if read (`keep_reading`). Every step is settled, onto days still read too, and a view come back to such a
  reading by a quick step waits out the settle before the reading reads again, and only if a view still wants it then
  (`Viewers::settle`): a held key stepping back over periods kept a moment asks only for the one it stops on. Stepping
  through twelve weeks and six months and back costs the two periods stopped on each way, 8 requests each, the way
  back's being the first week and month, passed the first time (the quick steps in `guard.rs`, `assert_eq!`); with steps
  30 ms apart, as a held key makes them, the first step after a pause asks at once, so the way there asks for those two as well (32) and
  the way back nothing. Proton's web calendar asks every period it shows and the ones beside it, so it asks the
  way back nothing, having asked it all the way there. `View::CalendarSearch { find }` searches what the store holds (`loaded_occurrences`,
  `cera_calendar::search`), never Proton, in GNOME's words (`SEARCH_*`, `search_scope`), at most 200 finds. Go To over
  the window is `GoTo::OpenCalendar { text, facts, dates }`: the app sends what it shows (`CalendarFacts`: view, date,
  sidebar, whether a date is written day first) and the core lists the calendars' Show, Hide and Show Only rows, the
  commands its menus serve (`mac_menus::CALENDAR_IN_THE_MENUS`, filtered by `calendar_go_to_serves`), a date typed
  (`calendar_commands::date_row`, Go to Date… opening the date mode, `dates`, whose rows are every reading of the text as
  a day, `calendar_commands::date_mode_rows`) and Search Events for the words typed;
  Enter on a calendar row is done by the core, a date or a search is an act the window does (`show-date`,
  `search-events`). The calendars' checks are the commands `calendar-show`, `calendar-hide`, `calendar-only`,
  `show-all-calendars` and `show-account-only`, through `calendar::shown` as GNOME's checks. Opening the window asks
  what GNOME's opening asks, its steps only for days not read, its checks and search nothing
  (`the_calendar_apps_window_asks_what_gnomes_asks_and_its_steps_checks_and_search_ask_only_for_days_unread`
  in `tests/core/requests.rs`, exact: 14 the first look, each request named, 16 for the weeks and months stopped on, 16
  stepped back, none for the checks and the search).
  **Apple's Calendar as the measure** (W21P7, D-0081; wire protocol 63): the head says the title in parts for the Mac's
  period line (`parts`, `title_parts`: the month strong, the year regular; a week's month is its anchor's), the week's
  number for the corner (`detail`, "W53"), and for Week scrolled sideways the first shown among the days laid out
  (`row`) and how many are shown (`day`). `View::CalendarPeriod`'s `first` (a day) and `lead` (days) ask for a 7-day
  Week whose seven start on `first`, with `lead` days (at most `MOST_LEAD`, 7) laid out on each side so the grid has
  them drawn as the person scrolls (`calendar_window::shown_and_laid`); the store is read for the weeks around the days
  laid out, whole (`read_days`), since a scroll moves them a day at a time and each day would otherwise be a part of
  its own at Proton (a part a calendar, four requests each): a week scrolled through asks once, as a step to it does
  (`the_macs_week_scrolled_sideways_reads_whole_weeks_once`, exact: 8 the first time, nothing for a day, two days or a
  week either way inside the mini month's six weeks, 16 for two weeks past them either way). `Tint::ink` is a tile's
  text colour, its edge moved toward black (light) or white (dark) until it reads at 4.5:1 on its fill
  (`Soft::ink`); an event row carries its place (`place`), `repeats` and `invitees`, and its `detail` is the tile's
  time line ("09.30–11.25"); a day row `weekend`; the hours are padded on a 24-hour clock (`padded`). Busy Times' blocks
  are the core's for both platforms (`cera_calendar::busy::blocks`, each drawn person's spans in their lane), sent in
  `BusyPerson::blocks`, and `CalendarRequest::Busy` and `BusyNew` take the sideways week's `first`, so the busy times
  asked are those of the seven shown. An invitation's row carries the organiser's initials (`initials`). The head's
  `lines` word the View menu's items titled by the window's state (`MENU_COMMANDS`): the three zoom items, then Show or
  Hide Up Next by whether the period carries Up Next's rows, which the Mac's sidebar draws above the mini month.
  Flatpak: no change.
- **Making and changing events** (10E; wire protocol 18; `remote::calendar_edit`, `cera_core::calendar_edits`,
  `cera_core::calendar_pane`). One message, `ToCore::Calendar { ask, request }`, answered by `FromCore::Calendar`:
  `Pane` (the event's popover, `calendar_pane::pane`, the groups, sub-pages, held bar and header Delete of
  `cera_calendar::pane`, the menu's items marked served by `calendar_pane::MAC_DOES`), `Edit` (title, place, notes,
  times, calendar), `Leave` and `Discard` (a change kept for an event that repeats or has people goes when the card
  closes, as GNOME's popover keeps it), `Drag { days, minutes, end_only, copy }` (how far the pointer went, snapped by
  the core with `cera_calendar::editing` to a quarter, the length kept unless only the end moved; nothing asked when
  it lands where it was), `Delete`, `Remove`, `Answer` (with a note), `Duplicate`, `NewCard` (the new event's card,
  `cera_calendar::new_card`, read as it is typed, over the empty time chosen or the quick reader's default), `Make`
  and `Undo`; (10E2, protocol 21) `Nudge { by }` (a move key: the core keeps a burst of presses on one event and makes
  it one change once the keys rest, `calendar_edits::NUDGE_REST`, GNOME's own wait; a press another comes after is
  answered with `Nothing`, the last with the change's answer, and after the series' question the move kept is made at
  once), `Copy` (the event read once and kept in the core) and `Paste { view, date, slot }` (placed by
  `calendar_edits::paste_when`, GNOME's rule, in its own calendar while that shows, else the default). Go To's facts
  (`CalendarFacts::selected`) carry the event open, so its commands name it as GNOME's selected event's do. A row's key from the period (`e:grid:…`) is the occurrence's (`calendar_window::item_key`). A series
  asks first: the answer `Ask` carries the core's question (`series_question`) and the app sends the request again
  with the scope chosen. A change that tells people waits the account's Undo Send delay (`Held`), and Undo inside it
  sends nothing. What happened is said once in the core's words (`calendar_edits`, the words GNOME's toasts say),
  in the answer's `Done { said, undo }` or later, for a change Proton refused or one let go, in `FromCore::CalendarSaid`
  to every Calendar app. Undo is the core's stack (`calendar_edits::UndoStack`, the last 30 changes, each for ten
  minutes), GNOME's window reading the same words and rules. Changes go one at a time. They ask Proton what GNOME's
  window asks (`the_calendar_apps_changes_ask_what_gnomes_window_asks`,
  `an_answer_from_the_calendar_app_asks_nothing_undone_and_what_gnome_asks_sent`): a card read nothing, a move one
  request, its Undo one, a new card typed nothing, a new event one, an answer undone nothing, a burst of move keys
  one move, a Copy nothing (the store's), a Paste one (`the_calendar_apps_move_keys_copy_and_paste_ask_what_gnomes_window_asks`). On the Mac the event's
  popover (FM2, D-0040) is one `NSPopover` beside the event wherever the period draws it (a tile, an all-day bar, a
  Month bar or dot row, each registering the view it is drawn in), `.semitransient` so it stays while another app is in
  front; it holds every group, the time's four (`when`, `zone`, `repeat`, `reminders`) as one box whose closed lines are
  the core's (`EventPane.time_lines`, `calendar_pane::time_lines`), and the control words Starts and Ends are the
  core's (`calendar_window::control_words`). A click selects (`EventModel.paneKey`, the pane read so the Event menu acts
  on it), a double click, Return, ⌘E or ⌘I shows the popover; its close sends `Leave`, the event staying selected. The
  event's right-click menu is the pane's `menu`, only the items served. The question is an alert, what is said a line at
  the window's foot with Undo; Swift draws them and decides nothing. Flatpak: no change.
- **The calendars' sheets** (10E2; wire protocol 21; `remote::calendar_sheet`, `cera_core::calendar_sheets`). The same
  `ToCore::Calendar` message: `Sheet { sheet, calendar, text, languages }` opens New Calendar, Subscribe to Calendar,
  Add Holidays, a calendar's Settings or Import as a form the core holds by session (`calendar_sheets::Form`), filled
  from the sidebar's lists (`Calendars::listed`) and what the core keeps, and answered with `Sheet` (a
  `CalendarSheet`: its fields in order, each `section`, `text`, `choice`, `colours`, `info`, `reminders` or `file`,
  the banner for the plan's limit or Proton's refusal, and whether the action may be pressed); `SheetEdit` changes a
  field and gets the sheet again (another account reads the plan's limit again, and an import's file again in that
  account's zone); `SheetFile` gives the import's file as the frame's tail; `SheetDo { asked }` does the action, asking
  the web calendar's import questions first (`Confirm`, again with one more answered); `SheetClose` forgets it.
  `DeleteCalendar` answers the question before Proton's page opens (`Confirm` with the link and the words to say),
  `Export` starts a job, and `Job`, `JobFile` (the file as the answer's tail) and `JobStop` ask after, take and stop an
  export or an import. GNOME's dialogs read every word from `calendar_sheets`. A sheet done rings the account's list
  (`OpenAccount::calendars_changed`), so every window lists the calendars again as GNOME's `relist` does. Each asks
  Proton what GNOME's dialog asks (`the_calendar_apps_new_calendar_subscription_and_holidays_ask_what_gnomes_dialogs_ask`,
  `the_calendar_apps_settings_export_and_import_ask_what_gnomes_dialogs_ask`). On the Mac a sheet over the window,
  drawn from the fields (`mac/Calendar/Sheets/`), the open and save panels moving the files; Cera Calendar declares
  `.ics` and `webcal:`, handed to Import… and Subscribe to Calendar…. Flatpak: no change.
- **The rest of making events** (10E3; wire protocol 23; `remote::calendar_more`, `remote::calendar_share`,
  `cera_core::calendar_invitations`, `calendar_repeat`, `calendar_share`). The same `ToCore::Calendar` message:
  `Invitations` (the toolbar's inbox, read from the store with no request, since the calendars are filled whole by
  their own step), `Note` (Reply with a Note's count and whether Send may go), `Mail { act }` (Show Invitation, Show
  Message, Email Attendees…, answered with `Show { app, route }`: Mail's message, or a composer by
  `Route::NewMessageTo`), `Repeat` (Custom…'s page, answered with `RepeatPage`; the Mac's `UpNext` and `Words` went with
  its inspector, FM2, protocol 54), `Slot` (the empty time chosen by a click or the keys,
  stepped by the core as GNOME's grid steps it), `NewEventWith` (Go To's person level, the person popover, a
  contact's card: the new event's card in the account the person was met in, since protocol 24), `FromMessage` (New
  Event from Message…, protocol 24: the message read from the store by `event_from_message`, its subject's time by
  `time_in_subject`); the card both answer with carries a `NewSeed` (the account, a title where the sentence gives
  none, those invited first, the notes' line, a time), which the app sends back with each `NewCard` and `Make` of that
  card, so the card is read again as the person types without the app holding any rule (`calendar::seeded`,
  `calendar::invitees`, GNOME's `with_mail.rs` reading the same),
  `Share`, `ShareEdit` and `ShareClose` (Share Calendar…'s sheet by session, `calendar_share`, the upgrade notice on a
  free plan asking nothing). `EventEdit` gains the zone (`calendar_edits::zone_moved`, the clock kept), Repeat's
  choice and Custom…, people added and removed and the reminders one by one; `Drag` gains `start_only` (the top
  edge) and `to` (onto the all-day row, or an all-day event to a time); `FromCore::CalendarGhost` draws where the move
  keys put an event until they rest; Go To opens the zone picker for the event open (`Route::OpenZones`). A change
  held on the card (an event that repeats or has people) comes back as the card again with the held edits drawn on
  it as they will be made and the held bar under it (`held_shown`), as GNOME's card keeps them in its rows; the held
  bar is made from the event as stored, so it names who is told. Each reads the store only or asks what GNOME asks
  (`the_calendar_apps_inspector_invitations_and_empty_time_ask_what_gnomes_window_asks`,
  `a_held_change_comes_back_drawn_on_the_card_asking_nothing`). On the Mac the Invitations button and popover, the
  Share sheet, Custom… as a page in the event's popover, the zone picker in Go To, the slot and the ghost drawn on the grid; Swift decides
  nothing. Flatpak: no change.
- **Undo** is the command `undo`: a message on its way or a draft just discarded taken back first (the composer's
  flights, above), else the last mark the core did put back (`triage::Undo::Marks`), or the last move taken back to
  where the rows were (`triage::Undo::TakeBack`), kept in the core; refused with "Nothing to undo" otherwise; ten
  minutes at most, as GNOME's. The Mac has no toasts: ⌘Z (the sidebar foot's Undo while one shows, Edit ▸ Undo with
  the list in front) is its way; labels come with their window.
- **What the core says once** (`FromCore::Said`): a kind of request the request guard stopped
  (`guard::Stop::words`, the words GNOME's toast says) goes to every connected app, which shows it over its window
  until dismissed.
- **A command** (`ToCore::Command`; rule 6) is one message for every command: its name in the core's tables, its
  account, the rows' IDs as the views give them (the store's), whether they are conversations, and the place they are
  shown in, or, from Mail's list, the rows' keys and the list's view (`rows`, `view`): Archive, Move to Trash, Move to
  Spam, Not Spam, Mark as Read and Unread, Star and Unstar act on those rows through the triage GNOME's window uses
  (`triage::mark`, `move_to`), a mark only on the rows it changes. The answer is `done` with the rows it changed, or `refused` in the core's words; a later `failed` says
  Proton did not take a change (the store put back). Commands reach the store one at a time (`Inner::commands`), so
  three apps marking the same messages find them read after the first. A command the core has but the wire does not
  serve yet is refused ("Reply is not served to the apps yet."), one it lacks too. **Mark as Read** (`mark-read`)
  marks only what the store has unread at that moment, all in one request (`read_as_opened`), or a conversation's
  messages in its place (`triage::act`, as GNOME's windows), its words `triage`'s. A command is never sent twice: `cera-client` answers one whose connection
  ended `Lost`, and the app reads its views again (rule 7).
- **How an app's windows stand** (`ToCore::Windows`: `in-use`, one on screen; `behind`, each minimized or covered;
  `closed`, none), said when it changes and again on each connection: the core process paces Proton's event loop,
  the calendars' checks and the content fill by the most in use of its apps' ("The event loop slows when no window is
  open"). Asks nothing.
- **Routes** (`ToCore::Route`, `FromCore::Routed`): a link to an app's window, carried to every connection of that
  app or kept, sixteen at most, until its hello. `present` (bring the window forward) and `quit` (Quit Cera: the app
  quits before the core does, since an app whose core went away starts it again); and the places the menu bar item's
  rows carry (protocol 5): `inbox`, `message` (an account and a message), `event` (where it is kept, when it starts,
  all day or not), `tomorrow`, `invitations`, `new-message`, `new-event`, `new-contact`, `sign-in` (an account) and
  `settings`; and `show-place` (protocol 6), a place Go To chose in another app, by its sidebar key, which Mail's
  window shows (10A), as it shows `inbox` and `message` (the Inbox, the message selected once it is listed). An app that receives a place comes forward and keeps it (`ClientModel.place`) for the window that draws
  it, which comes with that window's package (10A to 10F, 9A); the rest of mac-process-model.md's list comes with the
  windows that take them.
  *What a route needs on the screen* (W22P7, wire protocol 77): a route carries `needs` (`cera_wire::messages::Needs`:
  `window`, the default and not written, or `composer`), from `cera_core::one_list::needs` for a Go To row
  (`GoToThen::Show`) and from `Route::needs` for a route a window sends itself (`new-message`, `new-message-to`,
  `reply`, `open-draft`: a composer alone, as on GNOME, DESIGN.md, "Go To from anywhere"); the core queues it with the
  route, so a route that waits for an app's hello arrives with it (`Event::Needing`, `Host::routed(route, needs)`).
  Swift decides nothing: `cera_client::route_needs` gives a route's word to a caller that has none. A route needs no
  request to Proton, and `go_to_on_the_mac_asks_proton_nothing` holds as before.
- **Go To** (`ToCore::GoTo`, `FromCore::GoTo`; `remote::goto`; DESIGN.md, "What Go To is for, and its rules"): one
  session per connection, whose asks are answered in the order they came: `open` over a window (`mail`, `calendar`,
  `contacts`) with the text in the field, `type`, `enter` (the row at a place of the rows shown for a text, and the
  text in the field now: where they differ, the core acts on the field's text's first row, rule 7), `back` and
  `close`. The answer is `listed` (the level's title, placeholder, header and depth, the text, and its rows, each
  with what it says, its kind, the key that does the same as the Mac's menus draw it, "opens", a note, the initials
  of a person and what a screen reader says), `done` with what the app does then (`show` an app with a route, the
  app in front yielding its activation to it, or an act of its own by name: `copy`, `open-link`, `settings`),
  `closed`, or `refused`. The rows, their order, their words, the ranking and the learning are GNOME's own: the same
  `cera_core::one_list` (`top`, `person_level`, `event_level`, `events_with_level`), `goto::order::Order` (GNOME's
  `Open::rows`, moved) and `goto::learned::Learned` (GNOME's files and their rule, one copy per file per process, so
  what Mail learns Calendar and Contacts have at once). What waits for a window not built yet is left out, never
  dimmed (rule 10, `mac_menus::go_to_serves`). Everyone known and the events found are read from the stores the
  first time a session opens and in the background for the next opening, the events at most once a minute over 28
  days back and 84 ahead (`calendar::found`, as GNOME's); opening and typing ask Proton nothing
  (`GO_TO_ON_THE_MAC`). `cera-client`'s `GoToCard` sends only the newest text where keystrokes came while the core
  answered, and `forget-go-to`, a core command, forgets both files for every app. A person's level carries their card
  (`GoToLevel::card`, `PersonCardShown`: `person_card::said` with the contact's photo), read from the stores as it
  opens. **The person popover** (10G, protocol 24) is the same session opened at a person's level, `open-person` with
  the name, the address and the account met in (or the event whose account it is): its rows in the core's one order
  and nothing picked in it learned, as GNOME's popover lists `person_actions` (the level's `fixed`), Back at it
  closing; Events "›" answers with a level, which the app hands to Go To's card with the person's actions behind it. Add
  to Existing Contact… (10G2, protocol 25) answers the same way: a level of the contacts the address may join
  (`one_list::existing_contact_rows`, from the store, Save Contacts In's account alone where one is chosen), Return on
  one routing to Contacts (`Route::AddAddressTo`), whose window asks `ContactsRequest::AddAddress` for the contact's
  form with the address one more email (`ContactFields::with_email_added`, from the store; refused in GNOME's words
  where it is there).
  **Go To over the Mail window** (MC, protocol 31) is `GoTo::OpenMail { text, view, day_first }`, `view` the list's
  number on the wire. The connection keeps its lists in one `Lists` (each open mailbox, the place it lists and the
  rows selected in it), shared with its Go To session, so the core reads the selection itself rather than taking it
  from the app: the commands on it (`commands::rows` over `mailbox::context`), the open message's actions and sender,
  and `goto::selection_verbs` ("Move to Receipts", "Label As Travel", "Remove Label Travel", the labels counted from
  the store as it opens), the places ranked below the verbs of their name (`goto::below_verbs`), exactly as GNOME's
  window builds them, which reads the same two functions. What Mail's window does over the wire is kept by
  `mac_menus::mail_go_to_serves` (`go_to_serves`, the selection's served commands, and Reply, Reply All and Forward,
  which the window does). Enter on a verb is done in the core: a move or a change of labels as GNOME's pickers do it
  (`cera_core::pickers::move_to`, `labelled`, `new_label`, moved there from GNOME's `pickers.rs`), the next row
  selected first (`FromCore::Follow`, After Archiving or Deleting), one Undo (`Undo::TakeBack`), its toast's words
  back as the act `said`; a command on the rows runs as `Command` would; the window's own (reply, open in a window)
  comes back as a `command` act. **The pickers alone** are `GoTo::OpenPicker { picker, rows, view }` (Move to…, Label
  As…) and `OpenSnooze`'s `view`: a hover button's, a row's or a card's menu's, the viewer's toolbar's, on the rows
  given; where one list row is given that is not `view`'s selection the title names it ("Move “Lunch” to…",
  `pickers::move_one`, `snooze_one`), as GNOME's bar does, and a card's message is acted on alone, as GNOME's message
  menu does. What is picked is learned in `pickers.json`, as on GNOME. Opening, typing and
  the pickers ask Proton nothing; a label or a move is the one request GNOME's makes (`tests/core/guard.rs`,
  `go_to_over_the_mail_window_asks_nothing_to_open_and_one_request_a_move_or_label`). Flatpak: no change. Over a
  conversation's own window `OpenMail`'s `rows` carry its message's key (MD, protocol 37), read in a list of the
  connection's that shows it, so its actions, sender, verbs and pickers are the selection's. Where Snooze applies to
  the selection (`commands::snoozable`), the top level reads `snooze fri 14` typed whole (`snoozing::command_rest`,
  the rows of Snooze's level for `fri 14`, read first), as GNOME's `snooze::top_reads`; Enter snoozes as Snooze's
  level does. The search row and Search Messages answer from every window: `Show(App::Mail, Route::Search)` with the
  text, and the act `command` with `search-messages` or `search-field`, which each app does (Mail's field, message
  mode elsewhere).
- **Mail's search on the Mac** (MD, protocol 37; `remote::search`, `View::MailSearch`, `ToCore::Find`). One search
  field per connection, a session as Go To's is: `Find::Open { query, place, narrow, here }`, `Type`, `Untoken`,
  `Enter { words, shown_for, at }`, `List`, `Close`, answered in order (`FindAnswer::Suggested`, `Listing`, `Open`,
  `Show`, `Refused`, `Closed`), and what comes later pushed as `FromCore::Suggested`. The session builds the rows as
  GNOME's field does, on the same core: `finding::suggestions` (the search row first, the tokens, the messages on this
  computer gathered once as the suggestions open, rule 7), the content index after `finding::CONTENT_REST`, Proton
  paced by `finding::Pacer`, both merged once each through `searching::Merged` and only ever appended
  (`Suggested::append`), each message row carrying where it was found (`GoToRow::found`), the line under them in
  `finding::Said`'s words. The words GNOME's window decided (the placeholder, a chip's ×, a row's time, the line after
  Proton, the results' title, subtitle and scope switch) moved into `finding` first, GNOME reading them unchanged;
  those an app shows before the core answers are `cera_wire::search`'s. Return lists every result as a Mail list
  (`View::MailSearch { query, scope }`), a `mailbox::State` whose rows are `open_search` merged by `MergedView::found`,
  so the window draws, selects, triages and pages it as a place's, and Go To over it reads its selection; the
  listing's words (`SearchListing`: title, subtitle, chips, the scope bar, the sidebar's highlight, and whether a
  place clicked narrows or ends the search) come with the answer. A found message opens by the key `<user>/0/m<id>`,
  which the conversation's view resolves to its place and conversation, opened at it (`threads::first_open_at`). From
  Calendar and Contacts (`here`), Return and a message answer `Show` with `Route::Search` or `Route::Found` for Cera
  Mail. Typing asks Proton once per pause, each token once, the content index nothing, and the list what GNOME's
  asks (`tests/core/guard.rs`, `the_macs_search_field_asks_what_gnomes_asks`). Flatpak: no change.
- **A message's calendar card** (10G3; wire protocol 26; `cera_core::invitation_card`, `cera_wire::invitation`,
  `remote::conversation`). The words of GNOME's invitation card (when, the organiser's zone, the state's reason, "Organised
  by Jane Doe · 3 attendees", the strip of the day and what overlaps, Remove from Calendar, an attendee's answer's line)
  are `cera_core::invitation_card`'s, which `linux/cera/src/invitation_card.rs` reads unchanged; the Mac's
  `ReadingRequest::Invitation` answers with the whole card (`InvitationCard`) or the line an outside attendee's answer
  says, read once as the conversation first shows the message (`OpenAccount::in_message`, `afresh`), after that as it was
  read, asking Proton nothing; the strip is read from the store alone (`kept_day`), the places on it in thousandths. An
  answer is GNOME's own path: `InvitationAnswer` shows it at once and holds it for the account's Undo Send delay
  (`OpenAccount::hold`), answering with the words and who is told (`InvitationHeld`) and the card as it shows meanwhile;
  `after_hold` then sends it through `answer_invitation` in a task of its own, which asks nothing for an answer the event
  holds already; `InvitationSettle` waits for its end and gives the card as it then stands, with how it ended
  (`Settled`: sent, undone, replaced by a later answer, or refused, in the words of `calendar::not_sent`); `InvitationUndo`
  takes it back inside the wait; `InvitationRemove` takes a cancelled copy out of the calendar, mailing no one. Reading a
  card asks what GNOME's card asks and showing it again nothing (`guard.rs`,
  `a_messages_calendar_card_over_the_wire_asks_what_gnomes_card_does`). Reply with a Note on Mail's card on the Mac is
  `ReadingRequest::InvitationNote { view, message, note, answer }`, answered `InvitationNote { count, ready }` from
  the store with no request (`invitation_card::note_state`: the count `invitee::note_count` says and whether
  `can_send_note` lets Send go, for the answer typed or the one on the card); Send is the answer itself
  (`ReadingAsk::InvitationAnswerNoted`), one write. The card's date names are the words the Mac serves
  (`serving.names`), never English defaults. The note in the Calendar is still `CalendarRequest::Note`.
- **A Proton Meet meeting** (MN2; wire protocol 29; `cera_wire::meeting`, `remote::meeting`, `cera_core::meeting`):
  `ToCore::Meeting { ask, request }` opens a meeting from a link for an account (`Open`, answered `Opened` with the
  meeting's key, or `Refused` with the core's words) and carries the person's acts on it (`Join` with a name and the
  devices, `Admit`, `Deny`, `Say`, `Mute`, `Leave`, answered `Done`, or `Refused` where the meeting is gone).
  `View::Meeting { meeting }` is its rows, every word in them the core's: the head (title, status, Leave, the chat's
  placeholder, the devices' buttons), the lobby (who is there, the waiting room's and lock's notes, the name field,
  Join or Ask to Join, the encryption's line), the waiting note with Cancel, the ending's note with Close, each
  request to come in with Admit and Deny, each person (name, "You", "Host", devices, speaking, what VoiceOver says)
  and each chat line (who, the time in the person's zone, the text, "Sending…" or "Not sent"). A meeting no longer
  open is its ending's note; an unknown key no rows. The view reads the meeting's state only, so it asks Proton
  nothing (`a_meeting_forks_the_session_once_and_its_view_asks_nothing`). The Mac's core process opens meetings with
  Meet's host (MN5, `cera-bridge`'s `meet`), as GNOME's app does since MN4. Tested over the socket with a fake host
  (`a_meeting_is_opened_joined_and_left_over_the_wire_its_rows_the_cores`).
- **A meeting's pictures and where a Meet link opens** (MN5; wire protocol 69): `ToCore::Pictures { meeting, on }`
  asks for the call's pictures of a meeting, or no longer; each comes as `FromCore::Picture { meeting, tile, width,
  height }`, `tile` the person's ID in the meeting ("me" for this person's own camera), NV12 of at most 640 by 360 in
  the frame's tail, an empty tail where the tile has none now. The core keeps each tile's latest
  (`cera_core::meeting::Pictures`, put by the media) and hands an app what changed since it last took, with at most
  two pictures waiting in its queue: a slow app skips pictures, never queues them. Where Open Meet Links In is Cera
  and this build opens meetings, an app's link is answered `LinkOpening::Meeting { account, href }`, and
  `Route::Meeting { account, href }` carries it to Mail, whose Meet window opens it (from Calendar's Join, the core
  process's menu bar item, a reminder, `proton-meet:` from outside). A meeting an app opened is left when the app's
  connection ends. None of it asks Proton (`the_macs_meeting_window_over_the_wire_asks_nothing`).
- **Drag and drop** (`ToCore::Drag`, `FromCore::Drag`; `cera_wire::drag`, `remote::drag`; protocol 25): what a drag
  carries between Cera's apps is the private pasteboard type `dev.hviid.cera.items` (exported in each app's
  `Info.plist`), one `Carried` per item (its kind, account and key), made by the core and handed back as it is, never
  content the store can give. `DragRequest::Out` answers a drag's start with the carried items, the files' names as
  GNOME names them (`drag::event_file_name`, `forwarding::eml_name`, `export_file_name`), the text, a title and a count,
  or why nothing leaves (a draft; an expiring message, `drag::EXPIRES_NOT_OUT`); `File` writes one file's bytes when
  the other app asks (an `.eml` from the store's body, an event's `.ics`, the contacts' `.vcf`); `Over` and `Drop` give
  what Cera's items mean over a target and dropped on it (a composer's field: tokens; its text: the messages as `.eml`
  files, an event's details and `.ics`; the grid: `CalendarRequest::Dropped`, the new event's card with the contacts
  invited at the core's `drag::dropped_when`), each in the words GNOME's windows read, moved into `cera_core::drag`.
  AppKit asks for a drag's items as the drag begins, so the client's `drag_now` waits up to 1.5 s for the core
  (`DRAG_WAIT`), on the store alone. Every drag and drop asks Proton nothing but a message's body the store lacks
  (`guard.rs`, `drags_out_and_drops_between_the_apps_ask_proton_nothing_but_a_messages_body`).
  *The rest of the drags* (protocol 48, MM): `Over` and `Drop` carry the key held at the drop as one word
  (`DragModifier`: ⌥ copy, ⌘ move; the core alone says what it means, as `drag::Modifier`). A Mail row dropped on a
  sidebar row (`DropOnto::Place { key }`, the sidebar's own key, a favorite's too) is the drop `move_to_favorite` already
  did, now one function (`goto::drop_on_row`): `drag::answer` over the rows' groups, the folder or label moves or
  labels them each account's rows to its own place, its one request what Move to… and Label As… ask, its Undo on ⌘Z,
  answered `DropThen::Done { said }` with Proton's later refusal as `FromCore::Failed`; hovering asks nothing
  (`requests::a_row_dropped_on_a_folder_asks_a_moves_one_request_and_hovering_asks_nothing`). An event on a calendar's row
  (`DropOnto::Calendar`, asked `CalendarRequest::Onto`) is `drag::event_onto`'s move, copy or copy across accounts, made
  as the card's Calendar line and Duplicate make them (a copy is 1 request, the write, whose answer the store keeps; Add People
  held for the Undo Send delay, then 5: the address, the time zone, the keys, the invitation and the write;
  `requests::an_event_dropped_on_a_calendar_and_people_added_by_a_drop_ask_what_the_card_asks`). Contacts on Add People (`DropOnto::AddPeople`) answer
  `DropThen::People { text }`, which the app sends as typed addresses (`EventEdit::AddPeople`), refused for an event only
  the organiser changes or a contact already invited. Over the grid, contacts answer `DragAnswer::Ghost` with the
  time the event would take (`grid_times`, the seed's own) for the ghost drawn there. A recipient token
  (`DragKind::Recipients`, key `<composer>/<field>/<place>/<text>`) dropped on a field (`DropOnto::TokenField`) moves
  within its composer (`DropThen::Move`, `ComposerRequest::Move`), ⌥ or another composer's field copies
  (`DropThen::Tokens`), its own field is refused. Files hovering over Calendar or Contacts' list are judged by their
  names (`DragRequest::Files`, `drag::files_on_calendar`, `files_on_contacts`) and answered in words while they hover.
  An attachment card's file is the conversation's own file read (`ReadingRequest::File`, as Save asks it), a message
  head's `.eml` a drag of its row key (`DragKind::Messages`, a message alone).
- **The sidebar's rows** (`ToCore::Place`, `FromCore::Place`; `cera_wire::places`, `remote::places`,
  `cera_core::place_menus`, `cera_core::favorites`; protocol 27, MA): a row is named by its key (`all:inbox`,
  `place:<account>:<id>`, `account:<account>`, a favorite's `favorite:<key>`, the place's own). `PlaceRequest::Menu`
  answers its context menu as sections of entries, each saying what choosing it leads to (`PlaceThen`: do the act, ask
  first, ask a name, ask a parent, or the Colour submenu with its note and swatches); `Prompt`, `Name`, `Parents`
  and `Ask` give the dialogs, the live check of a name (`cera_core::place_menus`, which GNOME's sidebar now reads
  too: its entries, its Colour offer, its words and its name rules were moved there unchanged) and the question a
  Delete or an Empty asks first; `Do` does the act, answering at once with the words for the sidebar's foot and the
  act that takes it back (`Done { said, undo }`), Proton's later refusal arriving as `FromCore::Failed` with the ask's
  number. Mark All as Read is also pushed on the core's ⌘Z undos. A colour chosen on an account with folder colours
  off turns them on and answers an Undo that turns them off (`PlaceAct::FolderColoursOff`), as GNOME's toast does.
  Menu titles are spelled for the Mac (`place_menus::spelled`: "Color", "Favorites") where the core words them.
  *Pinned and More* (D-0071, replacing Favorites on top) are a file of the person's on this computer (`favorites.json` in
  Cera's data folder, `cera_core::favorites`: the folders, labels and an account's own places pinned, in order, and the
  merged places hidden under More; whether More is open is the apps' view while they run, `PlaceAct::More`; no state of
  an account's, no Proton). `View::Places` is in the sidebar's order: the merged places, a `more` row (`PlaceRow::open`,
  its words More or Less) and the hidden places after it while open, a "favorites" heading row (drawn by an app only while
  something is pinned, or while a place is dragged, its `tip` being the hint), one `favorite:<key>` row per pinned place that still exists, each carrying its own
  number (`PlaceRow::favorite`, 1 to 9) and the place it opens (`opens`); the first nine are on ⌘1 to ⌘9, the
  commands `go-to-favorite-1` to `-9` (applying while that many are listed). GNOME (GF) is in the core's process and reads the same rule through `cera_core::favorites` (one shared `Favorites` per app, saved on each change, its watchers told), keying pins as the core does (`merged_key`, `account_key`, `place_key`); a Favorite row selects its place, so the list, shapes and search follow the place. A Favorite's row menu has Move Up and Move Down (`place_menus::Target::among`, `Favorites::step`): the core's menu maps them to `PlaceAct::FavoriteAt`, so the Mac has them with no wire or Swift change. Hide from Sidebar and Show in Sidebar are `PlaceAct::Hide` and `Show` (`Favorites::hide`), asking Proton nothing either; the command ids keep "favorite" (`go-to-favorite-1`, `move-to-favorite-1`), which keymaps hold, and are worded Go to Pinned and Move to Pinned. Move to… lists the Favorites first (`pickers::favorites_first`). Pinning, reordering and moving read the store and ask Proton nothing (`requests.rs`, `gnomes_sidebar_favorites_again_ask_nothing`). The *Next event row* rides the same
  view as its last row (`PlaceRow::route`, `detail`, `spoken`, `tip`), made from the menu bar item's store-only
  summary, so it changes when that does. An account's problem mark needs no message: the Mac reads `AccountRow`'s
  notice. Every read here is the store's and asks Proton nothing; each act asks what GNOME's choice asks, once
  (`guard.rs`, `the_mac_sidebars_rows_and_menus_ask_nothing_and_each_act_asks_once`). Flatpak impact: the favorites
  file (pinned and hidden) is in Cera's own data folder; none otherwise.
- **The core's page** (`FromCore::Holding`): while the core is not open, every app is sent one page as it connects,
  in its window's place: a title where it has one, the words and the offers. A held start's ("Cera stopped three times
  in ten minutes and is holding back.", Try Again and Copy Troubleshooting Information) and the Keychain's trouble
  (`keyring_page`'s words for the Mac's Keychain, `Keeper::Keychain`: "The Keychain Is Locked", "It opens once this Mac
  is unlocked: try again then.", with no Unlock, since the data-protection Keychain asks the person nothing; Remove
  Account… from the second try, asked in the app first). An offer with a command sends it as one of **the core
  process's own commands**, which go to the process and not to the core's tables (`remote::Asked`): `try-again` and
  `remove-kept-accounts` only while the page offers them, `quit-cera` always. Every other command is refused in the
  page's words ("Cera is holding back: nothing is changed until it starts again.", "Cera cannot open your accounts
  yet: nothing is changed until it can."), and every view is empty.
- **Signing in** (`ToCore::SignIn`, `CancelSignIn`; `FromCore::SignInPage`, `SignInEnded`; `remote::sign_in`): an app
  asks, and the core begins the fork as a GNOME window does (`Core::begin_sign_in`) and sends Proton's page, the code
  to show, the code as a screen reader says it and the waiting page; the app opens the page in the browser from the front, so the core never opens a URL. The core waits
  for the person as GNOME's does (`wait_unless_cancelled`, every three seconds for nine minutes) and, signed in,
  opens the account and serves it to every app in place of its signed-out row. The end is `signed-in`, `cancelled`,
  `already` with its page (OK and Show Account) or `ended` with its page: after nine minutes "The sign-in request
  ended." with Start Again, else the first page again with what went wrong (`SignInError::words`). One at
  a time, as one window has one: a new ask cancels the one waiting, and a connection that ends cancels its own.
- **An AI agent looking** (`FromCore::Look`, `ToCore::Shown`, `ToCore::Drawn`; `remote::looks`, `remote::agents`):
  the MCP server is the core's and the windows are the apps', so `get_state` asks each connected app
  `Look::Windows` (with the accounts the agent sees, so a window names no other) and the app answers `Shown`, each
  window's kind (`mail`, `viewer`, `calendar`, `contacts`, `preferences`, `composer`, else `other`), size in points,
  whether it is the one in front and what it shows; `screenshot` asks the app that has the window (`mail` the Mail
  app, `calendar` Calendar's, `contacts` Contacts', and `front` or `preferences` every running app in turn) with
  `Look::Picture`, and the app answers `Drawn` with the window's kind and size and the PNG as the frame's tail, never
  base64 on the wire; `front` asks again for `first` where no app is in front, as GNOME's falls back to its first
  window. An app not running is said so ("Cera Calendar is not running, so there is no calendar window."), never
  started for a look. An answer is accepted only from the connection asked, within five seconds (`looks::PATIENCE`);
  a connection that ends takes its waiting looks with it. A look reads what the app shows and asks the core and
  Proton nothing (`an_agent_looking_at_the_apps_windows_asks_nothing`, `tests/core/guard.rs`).
- **The service** (`remote::Service`) binds as the AI agents' server does (`mcp::server::bind`): the folder 0700
  where it is the caller's own, the socket 0600, another user's process closed unanswered, a stale socket taken over
  and a live one refused. A path past `sockaddr_un`'s 104 bytes (a group container's under a long account name, Apple's
  own `sun_path` limit) is bound and connected to through an address built with its real length, up to the 252 bytes
  `sun_len` allows (`cera_wire::socket`, which the apps' end connects through too; mac-process-model.md, 6). Beyond the user, each peer is checked by the
  platform before its hello is read (`remote::PeerCheck`, on a thread that may wait), and one that fails is closed
  unanswered; Linux and the tests check the user alone. **The core process** (`remote::Process::start`) logs to its
  file first (`core::start_log`, so a held or locked start is in the log too), notes the start, opens the core and
  every kept account (an account Proton signed out stays listed, signed out), and only then binds, so an app says
  "Starting Cera…" until it can connect; `Process::quit` notes a clean end. **A start held** (`remote::starts`,
  `starts.json` in the data folder): three starts within ten minutes that did not end cleanly hold the next, which
  opens no core and no session, asks Proton nothing and serves its page; Try Again forgives the ends
  (`Start::forgive`) and opens. A keyring that will not give the key is not an error either: the process serves its
  page and keeps running, and Try Again asks the keyring again (`Standing::Trouble`). Opening serves anew: the apps
  connected see their connection end, say "Reconnecting…" and connect to what is served now. **One core:**
  `remote::lock` takes `core.lock` in the data folder (`flock`, never waiting) before anything else, and a second core
  ends having opened nothing. **The end:** `Process::alone_and_not_kept` waits for every app to have quit with Keep
  Running in the Background off (`Preferences::run_in_background`, read as the last app goes; a core started with no
  app waits for one to come and go); Quit Cera routes `quit` to every app and waits for them (`Service::quit_apps`)
  before the process quits. **The background work** (`remote::Background`) runs GNOME's start-up steps at GNOME's
  times (`cera_core::running`, "Notifications and running in the background"), held back as the platform says
  (`remote::Conditions`: a constrained network, Low Power Mode). The socket's path is the caller's (the App Group's
  container on the Mac); no platform code is in `shared/`.
- **Request budgets** (`tests/core/guard.rs`): the core process's start with a kept account asks what any start
  asks (6: the SDK's session, the account's feature flags once of each kind, each event loop's first poll); three apps opening the slice's views
  and marking the same messages read at once ask what one window does (1, the mark), and every view opened again
  nothing; an app that crashes and connects again, twenty times, nothing; three apps' feeds while the store changes,
  only the changes' own requests, and their views opened and closed thirty times, nothing; a held start, nothing; Try
  Again on it, what a start asks (7), and the apps connected again to it nothing; an app's sign-in through the core
  what a GNOME window's asks (27, the fork's polls while the person is on the page left out, as `ACCOUNT_OPENED` less
  its one), and the other apps shown the account nothing; the core process's background work beyond the start's own,
  on an account with five messages, what GNOME's start asks in the background (4: the calendar's first look, the
  auto-reply, a page of All Mail and a batch of bodies for the content index), running on with apps coming and going
  nothing, started again the first look and the auto-reply alone (2, as each GNOME start), and held back the same two
  and nothing of the fills; Go To in two apps, opened, typed in, a person's level, back and Enter, three times
  over, nothing (`GO_TO_ON_THE_MAC`).

- **The apps' model** (`cera_client::app::AppClient`, through UniFFI; the Swift is `mac/Shared/Client/`): every rule of
  an app's connection, so Swift only does what only the Mac can (open the core through Launch Services, check its
  code, restart the app, draw). A tree outside `/Applications` connects to nothing and says Move to Applications,
  translocated or elsewhere (`cera_wire::tree`, rule of section 3 of mac-process-model.md). Else it says "Starting
  Cera…", connects to `core.sock`, asks the platform once to open the core where nothing answers, and tries again every
  200 ms for ten seconds before it says the core did not start, with Try Again. The core's code is held to the
  platform's check before hello; a core of another build makes the app restart once as the bundle on disk now is (a
  second time it says so and waits); a core of another tree is named and nothing restarts; a core that closes before
  it answers is not asked again until Try Again. A connection that ends says "Reconnecting…" over what was drawn and is
  made again with each open view opened again on it, never a command (rule 7; one in flight answers `Lost` in its
  words); five welcomes within 25 seconds stop the making until Try Again, so a core that drops each app is never met
  by a loop. Its words are `cera_client::words`, and `cera-bridge` reads Open at Login's "requires approval" as off
  (`open_at_login`), as System Settings shows it. Tested over a real socket on the fake Proton
  (`the_apps_model_starts_the_core_and_reconnects_with_its_views`).

Flatpak impact: none (Linux's app does not serve the wire; nothing in the Flatpak changes).

## The Mac

- **The frame, the rest** (MR2, wire protocol 47). *Go To from anywhere:* the person's key is a preference
  (`Preferences.go_to_key`, Mac only, empty by default), checked by one rule (`cera_core::hotkey`: needs ⌘, ⌃ or ⌥, not
  the system's, not Cera's own) for the Settings row (`Control::Hotkey`) and for the core process that registers it
  (`Asked::GoToKey`, `Platform::set_go_to_key`). A press is `CoreProcess::go_to_pressed(front)`: the front Cera app gets
  `Route::GoTo { outside: false }` (its own Go To), else the first app running `Route::GoTo { outside: true }`
  (`GoTo::Open { here: "outside" }`, `Here::Outside`), else the Window at Launch app is opened with no window
  (`Platform::open_for_go_to`, `-goToOnly`) and the route waits for it. *The windows that were open:* the core keeps the
  apps shown, and those expected within thirty seconds, in `windows.json` (`remote::open_again`); a plain start (not a
  login item, not a restart, not the system powering off) asks for the others (`Asked::OpenApps`). *The restored row:*
  `Route::ShowRow { key }` shows the conversation of the list's row and selects the row where the list shows it.
  *Share and Services:* `ComposerOpening::Share { title, text, link }`; the words (subject, body, the address only if
  http or https, a length limit) are `cera_core::outside::share`, the same for the extension and the Services item, which
  hand over a `cera-mail://share` address (no file, no App Group, no request: a composer opens, nothing is sent or
  saved). Flatpak impact: none (Mac only).
- **Three apps and one core process** (maintainer, 2026-12-29; docs/design/mac-process-model.md, with the options
  not chosen and what is still to prove on the VM): Cera Mail (`dev.hviid.Cera`), Cera Calendar and Cera Contacts,
  each its own Dock icon, menus and Settings, and the core process "Cera" (`dev.hviid.Cera.Core`), an app with no
  Dock icon that whatever needs it starts through Launch Services, one instance by Launch Services and a lock of its
  own. It owns every session, the Keychain item, the stores, the event loop and all fetching, the notifications, the
  menu bar item and Sparkle. The apps hold no session, no key and no store. Calendar and Contacts
  (`Contents/Applications`) and the core (`Contents/Helpers`) are nested in Cera Mail.app, so one Sparkle update
  replaces all four as one build. Go To is served by the core and an act of another app is routed to it. Not a launchd
  agent: a bundle that is both a launchd job and an app that posts notifications meets Launch Services from two sides,
  and a job the system restarts could loop against Proton unseen.
- **A Mail window has a model of its own** (MV): `MailModel` is one per window (the main window, and each New Viewer
  Window, a `WindowGroup` of the same view tabbed by AppKit where the system says "Prefer tabs": every Mail window
  names one tabbing group), with its own places, list, selection, conversation, person pane, reading pane's draft and
  inline replies (kept by window and conversation). What is one for the app stays one: the search field (one session
  with the core: its hooks and suggestions follow the Mail window in front), Go To's card and the sheets of the
  sidebar's menus (shown over the window in front), and the place kept for the next start, which is the main
  window's alone. The Message menu, a route the core carries and the search act on the window in front
  (`MailWindows.front`). Flatpak impact: none.
- **The conversation's tools are the core's over the wire** (ME, protocol 42): the lock, the shield, a message's
  background, Print, Save as File, Report Phishing and Block Sender are `ReadingRequest`s (`remote::conversation_more`),
  worded by the modules GNOME's window reads (`cera_core::lock`, `privacy`, `sender_actions`, `reading::print_head`), so
  the Mac draws and sends and decides nothing. The shield is followed by a long ask that answers when the SDK's tracker
  store changes (bounded at twenty seconds, `more` false after), so it asks Proton nothing. Sums a Swift view needs
  (the column's width, a wide body's fit at the person's text size, the person pane's 1400-point rule) live in
  `cera_wire::reading`, as the time grid's do in `cera_wire::zoom`, and `cera_core::body_fit` re-exports them for
  GNOME. A text size changed in Mail (`zoom-in`, `zoom-out`, `zoom-reset` from a Mail app) is the preferences', told
  to every open conversation's head; from Calendar the same commands are the grid's.
- **What crosses between them is Rust at both ends:** `cera-wire`'s messages over a Unix socket in the App Group's
  container, served by `cera_core::remote` and spoken by `cera-client`, tested end to end on the fake Proton in the
  gate. Swift carries no message. The same build at both ends, checked at hello; a view is a subscription whose feed
  reads the store only; a command is one message naming the core's own command; nothing unanswered is sent again. The
  wire grows with each window, never ahead of it.
- **Nothing in Swift decides,** and nothing Cera keeps lives outside the core's folders: a command's name, a
  setting's title, the order of the main actions, what reopens and where, are the core's, the same as GNOME's
  (docs/design/mac.md, "What is the Mac's, what is Proton's, and what is the same on both"). GNOME's windows hold
  none either for Mail's triage and Undo, a message's flight, the list's kept views, the composer's remembered file and
  Go To's people (`cera_core::triage`, `sending::flights`, `list_views`, `composer::remembered`, `one_list::people`);
  what they still decide themselves is listed in ROADMAP.md, M3, beside the window's package that moves it.
- SwiftUI and AppKit where SwiftUI falls short (the composer's `NSTextView`, the week view's drawing, the mail list,
  an `NSTableView`, since SwiftUI's `List` missed frames taking changes over 5,000 rows: mac-process-model.md, 3). A `WindowGroup` for Mail (more than one Mail window, and
  composers in windows of their own) in Cera Mail, and a single `Window` each for Calendar and Contacts in their apps;
  the `MenuBarExtra` in the core process. With every app quit the core runs on (Keep Running in the Background, on by
  default), and each app stays in the Dock with its last window closed, as Apple's do; Cera Mail's tile carries the
  unread badge.
- `cera-bridge` through UniFFI for the core process and `cera-client` through UniFFI for the apps, built by
  `mac/build-rust.sh`, XcodeGen for the project, the generated Swift in modules of their own, as Verso and Vox Nubis.
  Rust's work runs on Rust's runtimes and every callback is taken to Swift's main actor, where one observable model
  per view applies the core's changes.
- Mail bodies in `WKWebView` with JavaScript off, an ephemeral data store and a content rule list that blocks every
  load but Cera's schemes (`cera-body` for the body, `cid` for an inline picture, `proton-http` and `proton-https` for
  remote content), each served by the core through the wire (`ToCore::Reading`), so the web view itself reaches no
  network; a user script in its own world measures the body's height for the card. A file is read from the core's
  memory into the app's own temporary folder for Quick Look and Open (the core's attachments folder is not the
  app's), and Save writes it only where the person chose. A drag out to another app is a file promise (`NSFilePromiseProvider`) where
  AppKit draws the drag (Mail's list, Calendar's grid), written only when the other app asks, to the place the sandbox
  grants it; SwiftUI's lists (Contacts') hand an item provider whose file is written, when asked, into the app's own
  temporary folder (`CeraDrag.staging`, 0700), emptied at the next drag and at quit (no Flatpak impact: the Mac only).
  Three traps met on test VM 2 (10G2): NSTableView begins its drag without `beginDraggingSession` on itself, so Mail's
  list writes the core's writers onto the drag's pasteboard in `draggingSession(_:willBeginAt:forRowIndexes:)`; a text
  view registers its drag types again itself and turns down what it cannot read, so the composer's body adds Cera's
  items in `acceptableDragTypes` and takes them in `prepareForDragOperation`; and AppKit resolves every promise left on
  the drag pasteboard as an app terminates, where a file promise no app asked for waits for ever, so each app clears
  the drag pasteboard in `applicationShouldTerminate`.
  Cera Mail carries the network client entitlement for the web view alone, since without it WebKit's content process
  ends and nothing is drawn (measured, 2026-12-30); the rule list, not the sandbox, is what keeps a body from the
  network, as on Linux, and on the VM it did (docs/design/mac-process-model.md, 11, row 8).
- The Keychain for the one session key, the core process's alone, in an access group named after the core and never
  after the App Group, which every process holds (an app asking for it is refused, measured in a Dev and a Developer ID
  build); the core is a release's one bundle with a provisioning profile; **Cera runs from `/Applications` alone**,
  the one place the processes can check each other's code (Security reads a peer's bundle from disk, which the sandbox
  allows nowhere else; the kernel's own record of a peer is not vouched for: mac-process-model.md, 3); notifications through `UNUserNotificationCenter`, posted by the core
  process; Spotlight (11C), opt-in
  per kind and off by default, since its index lives outside Cera's encrypted store, with subjects and names only.
- **The Mac's frame** (MR, protocol 43; `remote::frame`, `remote::kept`, `View::Frame`, `ToCore::Kept`, `ToCore::Restore`).
  *What is said outside the windows' content:* `View::Frame` has three rows per app, `updating`, `badge` and `date`
  (`FrameRow { key, on, text, words }`), and the app draws them where only the Mac can (`mac/Shared/Frame/AppFrame.swift`:
  a title bar accessory, the Dock tile's badge and its drawn date). `updating` follows GNOME's rules, moved into the core
  so both read one: a Refresh shows it at once in every app while `remote::refresh::all` runs (`Updating::refreshing`),
  and a read shows it after `states::UPDATING_AFTER` (one second) when the store held rows and Proton is asked afresh
  (`states::ListUpdating`, which GNOME's list also uses; Mail's `keep` loop and the Calendar's period reads hold a
  `Reading`). `badge` is the menu bar reading's count, as the `UnreadCount` setting counts it (`Summary::counted`): Mail's
  unread messages, Calendar's invitations, none in Contacts; read from the store alone. `date` is Calendar's, the day of
  the month and the weekday, ticking at midnight. None of it asks Proton anything. Flatpak: no change.
  *Where a window was:* the app says where its window is (`KeptRequest::Mail { list, shown }`, `Calendar { view, date }`,
  `Contacts { group, contact }`) a moment after each change, and the core keeps it in `windows.json`, the file GNOME
  keeps, in the form GNOME keeps (`windows::kept_wire_key`). `ToCore::Restore` at an app's first connection of a run is
  answered with the routes that put the window back, `FromCore::Restored { routes }`: Mail's `ShowPlace` and `Found`
  (a folder or a message that is gone is left out, never another account's), the Calendar's new `Route::ShowDay` (the
  view, and the day kept, or today once an hour has passed: `CalendarPlace::opening`), Contacts' `ShowPlace` and
  `ShowContact` (waiting up to five seconds for the contacts on this computer). A route already carried to the window
  (a notification's click) wins. The keep is synchronous in the core so keeps stay in order; a window closing stops the
  app saying, since its model empties as it goes. Requests: none (`tests/core/guard.rs`, the Mail and Contacts Refresh
  asks what Calendar's and GNOME's asks). Limits: the conversation restored is opened beside the list without its row
  selected.
- **The Mac's own integration** (11C; the wire is at `PROTOCOL` 20). *Outside opens:* an app's `application(_:open:)`
  hands the URLs to `Outside.shared`, which holds them until the connection is up and gives them to the window that
  handles them: Cera Mail declares `mailto:` (`CFBundleURLTypes`) and sends `ComposerOpening::Link { link }`, the raw
  URI, which the core reads with the strict `outside::mailto` GNOME uses (a bad one opens nothing and says why; an
  attachment, a sender or another header of a link is never taken); Cera Contacts declares `public.vcard` (document
  type, rank Alternate) and passes the files to its import, whose question is the core's. Cera Calendar declares no
  `.ics` or `webcal:` until the Import and Subscribe sheets exist (10E2). Cera never sets itself as the default nor
  offers to: the same rule as GNOME's. *Intents:* each app has its App Intents (`mac/<App>/Intents/`), each acting
  through the core as the menu does (the composer, the new event, the new contact, the contact search); their titles
  and descriptions are Swift literals the core's table (`cera_wire::intents::INTENTS`) holds them to in a test, and the
  dialogs' words come from the core (`cera_client::intent_words`). A Focus filter (`SetFocusFilterIntent`) in Calendar
  sends the `focus-accounts` command with the account keys; the core holds them as an overlay on the calendars shown,
  in memory for the run, and an empty list clears it. *Spotlight:* `remote::spotlight` gathers entries per kind from
  the store alone (`desktop_search`'s gathering, the contact list; no request to Proton), every 5 minutes and when the
  choice (three `Preferences` switches, Mac-only rows in the settings catalog, off) or an account changes, and hands
  them to the foreign trait `Spotlight` (`replace`, `remove`); `SpotlightIndex` writes a Core Spotlight domain per kind
  (`<core id>.spotlight.<kind>`), the first write of a kind clearing its domain, and a kind that is off is removed
  at the start and when it goes off. A result continues in the core process (`application(_:continue:)`), whose
  `spotlight_opened(id)` routes the id to the app it belongs to. *Flatpak:* none; the Mac's alone. *Budget:* tests on
  the fake Proton show the index (`the_spotlight_index_is_made_from_the_store_alone`) and a focus filter
  (`a_focus_filter_asks_proton_nothing`) ask nothing.
- Signed and notarized, updated with Sparkle, as Vox Nubis. The identifiers a person's Mac keeps (the four bundle
  identifiers, the App Group, the Keychain's group, Sparkle's feed and key) are fixed before the first beta
  (docs/design/mac-process-model.md, 7).
- **The Mac's build** (`mac/build-rust.sh`, run on the build Mac through `ci/mac.sh sh`): the core and `cera-dev` for
  Apple silicon alone (`aarch64-apple-darwin`), macOS 26 the oldest (`MACOSX_DEPLOYMENT_TARGET`), with the release
  line's version from `ci/version.sh`; Homebrew kept off the build's path, so nothing of it is linked. It builds with no
  `cfg` of its own and no patch to the SDK (2026-12-30, macOS 27.2.1, rustup's Rust 1.99): SQLCipher runs on
  CommonCrypto (libsqlite3-sys's `bundled-sqlcipher` sets `SQLCIPHER_CRYPTO_CC` on Apple's targets and links the
  Security framework; the vendored OpenSSL is Linux's line alone, so no OpenSSL is built), rustls's aws-lc is built with
  the C compiler alone (no cmake, which the Mac lacks), and a binary links the system's Security, CoreFoundation,
  libiconv and libSystem and nothing else. The only change the Mac needed is the limit of open files ("Using the SDK").
  A clean debug build of the core and `cera-dev` takes about 3 minutes there. Dev builds are optimised at level 1, every
  dependency and Cera's own crates (`[profile.dev]` and `[profile.dev.package."*"]` in Cargo.toml, on both platforms),
  since unoptimised the unwind tables of the debug bridge (28 MB with Proton Meet's core and the call engine) passed
  what the Mac's linker can index (16 MB) and every Dev link warned that `__eh_frame` is too large. Measured on the
  bridge's dynamic library: the dependencies alone at level 1 still warned, left 19.0 MB at level 2 and 17.7 MB at
  `"s"`; with Cera's own crates at level 1 as well it is 10.7 MB and the link is quiet. The core's tests on Linux
  run in about 178 s warm, from 273 s, at the cost of one rebuild per worktree (about 6 minutes) (the maintainer,
  2027-01-02, D-0108: "Approved.", warnings being fixed, D-0073). For a local debugging session there is a named
  profile beside it, `debugging` (`cargo build --profile debugging`, binaries in `target/debugging/`): it inherits `dev`
  with opt-level 0 and full debug information for Cera's own crates (the dependencies unoptimised too, with line
  tables as in `dev`; `mail-ical` and `jiff` stay at level 3, as recurrence is 20 times slower without), so a debugger
  steps exactly and nobody edits the shared profile to debug; it is not for the Mac's debug bridge, whose link needs
  level 1 (the maintainer, 2027-01-02, D-0137). `mac/build-rust.sh test` runs what only the Mac
  can show and the Linux gate already ran elsewhere: the library and binary tests of the crates the Mac links
  (`cera-core`, `cera-wire`, `cera-bridge`, `cera-client`, `cera-dev`), which hold the code under
  `cfg(target_os = "macos")`, in one cargo run (two would unify features differently and build twice), about 10 s on a
  warm build. The whole of it, `test --all` (`cargo test --workspace` with every package under `linux/` left out,
  found by `cargo metadata`), repeats the Linux gate: measured for D-0045 (2027-01-01), 5 min 33 s on a first build,
  of which the core's integration tests against the fake Proton took 3 min 27 s and the build 1 min 47 s, with nothing
  in them the Mac runs differently; it stays for a change to the platform code's tests. Both run at six test threads as
  the gate, with the shell's limit of open files raised.
  `mac/build-rust.sh clippy` is the gate's two clippy runs on the same packages, for the code only the Mac builds
  (`cfg(target_os = "macos")`), which the Linux gate never compiles; it takes the newest clippy on the Mac, since lints
  change between versions (rustup's 1.99 flagged `async_trait`'s expansion, which Homebrew's 1.100, as Linux's toolbox,
  does not). For the apps the script builds `cera-bridge` (its static library, and its dynamic one, from which
  UniFFI's generator writes the Swift bindings into `mac/build/Generated`), wraps the library and the bindings' headers
  in `mac/build/CeraBridge.xcframework`, and writes the system libraries `rustc --print native-static-libs` names for
  it into `build/Version.xcconfig` (`CERA_RUST_LIBS`), with the core's own build number (`CERA_CORE_BUILD`, the given
  one alone, which hello carries); `mac/dev-app.sh` and `mac/release.sh` run it first. A lab account's kept session is not
  carried over from Linux: Proton rotates the refresh token on each refresh, so two machines holding one session sign
  each other out, and a Mac build names itself `macos-mail-cera` where the session was forked for `linux-mail-cera`. The
  Mac's core signs in once on its own (the test VMs, 7B and 8A).
- The app icon (DESIGN.md, "The icon"): Ivory in the rounded square, its dot red, in the light and dark appearances
  alike, an Icon Composer document for macOS 26 and later (the dot a layer of its own) and an asset catalogue
  for macOS 15, made from `linux/packaging/icons/draw.py`'s drawings by a `mac/make-icons.py`, as Verso's and Vox
  Nubis's are. Every other look is an image in the app, set as the Dock's and the app switcher's icon while Cera runs
  (`NSApplication.applicationIconImage`), at launch and when the choice or the appearance changes, as Vox Nubis's
  `AppIconChoice` does. The menu bar item's template images are the symbolic icon (the solid letter, its flap cut) and its states.
- **The core process** (8A): `shared/cera-bridge` is `cera_core::remote::Process` through UniFFI 0.32 (Vox Nubis's
  version; the SDK's own pin is behind features Cera does not build), what only the Mac knows given as foreign traits:
  `Keychain` (load, store and delete, the Locked and Failed it may answer, an empty item taken for Locked as every
  keyring's, behind the keyring's deadline) and `Platform` (the clock's words, the peer's check, whether the
  background holds back, and the end). `CoreProcess::new` takes `core.lock` (a second core is `AnotherCore` and ends at
  once), `start` runs the process on the bridge's own runtime with Proton, `Pacing::START_UP` and the socket in the
  App Group's container; Try Again, Remove Account… and Quit Cera from an app, Quit Cera from the menu bar
  (`quit_cera`) and the last app's going with Keep Running in the Background off all end in `Platform::ended`, after
  which the app terminates (`applicationShouldTerminate` waits for it). No URL is opened by the core: the app that
  asked opens Proton's page from the front. `mac/CoreBridge/` holds the Swift that conforms to the bindings, compiled
  with them into `CeraCoreBridge` under Swift 5's checking, which UniFFI writes for; the core's target links it whole
  (`-force_load`). `mac/Core/` is the rest, in Swift 6: the Keychain (`CoreKeychain`: generic passwords in the
  data-protection Keychain, the core's group, `AfterFirstUnlockThisDeviceOnly`, errSecInteractionNotAllowed read as
  Locked, never as no key), the platform (`MacPlatform`: the person's clock, `PeerCheck`, `NWPathMonitor`'s constrained
  or expensive path and Low Power Mode), the stores and the log in its own container (Application Support, and
  Caches' `logs`), Open at Login (`SMAppService.mainApp`, the core's own bundle) and the menu bar item, `MenuBarIcon`
  from `mac/Icons/Core/`. Each target takes its icon from `mac/Icons/<App>/` (`AppIconDev` in a Dev build).
- **The frame** (`mac/`, 7B, 2026-12-30): `mac/project.yml` (XcodeGen, `CeraMail.xcodeproj`, not committed) builds
  the four bundles from `mac/Config/` (an Info.plist and entitlements each, `Base.xcconfig`; the team in the git-ignored
  `Config/Local.xcconfig`), Cera Mail embedding the other three. The nested three keep one file name in every build
  (`Cera Calendar.app`, `Cera Contacts.app`, `Cera.app`), since the embedding names them before a configuration
  applies; a Debug build's identities are `dev.hviid.Cera.Dev.*`, its display names end in " Dev", and its outer bundle
  is `Cera Mail Dev.app`. `mac/dev-app.sh` makes the signed Dev build (through `mac/dev-app.command` in the build Mac's
  session, where signing reaches the login keychain; Xcode provisions through the App Store Connect API key),
  `mac/release.sh` the Developer ID one, notarised, in `cera-VERSION-BUILD-arm64.dmg` (8E). Xcode cannot make a Developer ID
  profile with the team's API key ("cloud-managed distribution certificates"), so the core's is made through the API by
  `mac/release-profile.py` (its App ID with App Groups and the two notification capabilities) and the release is signed
  by hand with it; the apps' one group is team-prefixed and needs no profile. `mac/release.sh` holds a release to what it
  must be before anything goes to Apple: four bundles by identifier, the version and the build number, arm64 alone, the
  hardened runtime on each, section 6's entitlements read from the signatures (`check.py --entitlements`), the core's
  own executable linking `cera-bridge` (a release has no debug dylib beside a stub, and, its symbols stripped, is read by
  the crate's and the generated Swift's source paths that it still holds), and the core's embedded profile granting what the core claims
  (`release-profile.py verify`: its Keychain group, the App Group, the communication and time-sensitive notification
  entitlements, the expiry); then the tree is notarised and stapled, the disk image made from it, signed, notarised and
  stapled, and Gatekeeper asked about both. `mac/check.py` holds the entitlements and Info.plists to the design (only the core with a Keychain group,
  no network entitlement in Calendar and Contacts, the notice in each) and runs
  the frame's Swift checks (the tree's places, the socket's long addresses, the peer requirement). The core process's
  socket is `cera_core::remote`'s and the apps speak it through `cera-client` (`CeraClientBridge`, the generated Swift
  with `mac/ClientBridge/`), each app linking it whole; each xcframework's module map sits in a folder named for its
  module, so the two meet in no build folder. An AI agent's look at the windows comes through it too: the core's
  `look` reaches `AppHost::look`, and `mac/Shared/Looking/` (`Looking.answer`, the one entry point) draws and says,
  answering with `AppClient::shown` and `drawn`.
- **The build Mac keeps no built app** (W28P1, D-0140): it is the maintainer's work computer, where Spotlight must list
  their own Cera and nothing of the agents'. A folder named `*.noindex` (`mac/build.noindex`, `mac/build-folder.sh`)
  keeps Spotlight's index out, but Spotlight's app results also show what Launch Services knows, and Xcode registers
  every app it builds (its RegisterWithLaunchServices step, which no build setting turns off). Unregistering does not
  last: siriknowledged keeps a bookmark of each app for the list of installed apps, and at any change to Launch
  Services resolves them and registers again, within a second, every bundle still on disk (lsd logs it "on behalf of"
  siriknowledged's pid; measured on the build Mac, 2027-01-02). So no built app stays on disk: `mac/tidy-apps.sh`
  deletes the apps under a folder and then unregisters every path that was there; `mac/dev-app.sh` keeps the Dev tree
  as a zip for the VMs and tidies its products, `mac/release.sh` tidies its apps at its end and keeps the disk image,
  and `ci/mac.sh audit` finds an app left in a build folder, a record under one, or any Cera bundle but the
  maintainer's, which `audit --clean`, `trim`, `drop` and `caches --clean` delete before they unregister. The next Dev
  build makes its products again from what is compiled. **Flatpak impact:** none (the Mac's build alone). each `App` has its window, for now its accounts as the core says them (`mac/Shared/Accounts/`)
  in the connection's states (`mac/Shared/States/`: Starting Cera…, Reconnecting… over what was drawn, a page of the
  core's or the client's in a `ContentUnavailableView`), the sign-in window (`mac/Shared/SignIn/`: the core's first
  page, the code large and monospaced, the end, an account already in Cera; closing it cancels), its menu bar from the
  core's menus (`CoreMenus`, placed in the system's groups: About, Settings and Add Account… in the app menu, Quit Cera
  after the app's Quit, File for New, View above the toolbar's, the apps in the Window menu, and its own menus between
  View and Window), and its Dock menu (`AppDelegate`, which also keeps the app running with its last window closed).
  One `ClientModel` per app on the main actor keeps what the views last said and maps an act's name to the Mac's way
  of doing it; nothing in it decides.
  `cera-dev serve` does not stand in for the core process: it is not sandboxed, holds no lock, Keychain item,
  notification or login item, and is not in the tree. `mcp.sock` is the core's own MCP server (8C; ARCHITECTURE.md, "Cera for AI
  agents", "On the Mac"), not Swift's.

## Testing

- **Unit tests in Rust** for every rule the core holds: rows and their diffs, the merged inbox, recurrence, the
  calendar's layout, the composer's HTML both ways, notification decisions, the sign-in flow against a fake.
- **Contract checks against the lab's Proton accounts:** two throwaway accounts the maintainer made, run locally with
  `cera-dev` and the contract tests, never against a person's own account. A kept session is reused, so a run does not
  sign in again (AGENTS.md). Sending between the two accounts covers invitations and shared calendars.
  `cera-dev contract <account>` makes each read Cera builds itself once, reads each answer with Cera's type, and
  compares its shape (keys and JSON types, never a value, so the recording can be committed) with the one in
  `shared/cera-core/tests/contract/`; `record` writes them anew after a change has been looked at. The tests check
  their mocks against the same shapes (`contract::fits`): a mock may leave keys out, never invent one.
- **Mocks in Rust for tests that must not touch Proton,** with what the SDK already has for its own tests: wiremock
  mocks and fixtures (the `test-utils` and `mocks` features; conversations, the scroller, v6 events, drafts and
  sending, contacts, calendar requests) and `muon`'s small SRP server. The SDK is pointed at them with
  `EnvId::new_custom_url`; a custom address has no certificate pins, so nothing is turned off for it. The fork sign-in
  is mocked the same way, the test playing Proton's page with payloads from `tools/fork-vectors/`. Shapes the SDK's
  fixtures lack are recorded from the lab accounts' contract runs and replayed. The core's end-to-end tests
  (`cera-core/tests/core/`) sign an account in to that fake and open it as the app does; the SDK's test context
  (`MailTestContext`) holds the mock server, and its helpers expect each request a set number of times, so a test
  also fails when Cera asks Proton more often than it should. They are one test binary with a module per part
  (`main.rs`), never a file per binary: each binary links the whole SDK, about 400 MB in a debug build.
  **Not chosen: Proton's fake server** (`go-proton-api`, Go). Checked: muon signs in to it over SRP only after two
  fixes to it, and past sign-in it has no forks, no v6 events, no conversations and no calendar, and its responses do
  not parse as the SDK's types. Making it fit would be a second Proton backend to keep in step.
- **The windows** on Erebus's GNOME VM and the Mac, as Vox Nubis does: a screenshot after each action, again after
  the event loop's interval, then the reverse action. Cera has one VM of its own (`ind-cera-gnome-1`, 2 vCPU and 4
  GiB, `lab/gnome-vm/` adapted from Vox Nubis's, its expiry sweep limited to Cera's instances); the lab accounts sign
  in there through Proton's page opened in a browser that has their web sessions, so no password reaches the VM.
- **No CI service.** Builds and checks run on the maintainer's machines, which are faster; releases are built there
  and uploaded to GitHub releases (below).

## Updates with Sparkle

The Mac's release updates itself with Sparkle (2.10, MIT), as Vox Nubis's and Verso's do; Linux's comes from Homebrew,
the Flatpak or a tarball, and never asks a feed. Sparkle runs in the core process, which runs longest, with the outer
Cera Mail.app as the bundle it replaces whole and the core, nested in it, as the application it ends and opens again
(`mac/Core/Updates/Updates.swift`; docs/design/mac-process-model.md, 7, "Sparkle", has the sandbox's part).

- **The feed** is `appcast.xml` on Cera's page (`site/build.py`, published with the page): one item for the newest
  stable release that carries the Mac's disk image, and one on Sparkle's `beta` channel for a newer beta. Sparkle
  compares the build number (`sparkle:version`), shows the version, and holds an update to `minimumSystemVersion` 26.
  Each item carries the disk image's Ed25519 signature, which the core checks against `SUPublicEDKey` before installing.
  The feed is Cera's page, never Proton's: an update asks Proton for nothing (`tests/core/guard.rs`).
- **The key** is Cera's own, kept as Vox Nubis keeps its own: the private half on the maintainer's machine, outside
  every repository (`~/.config/cera-release/sparkle-ed25519.pem`, `CERA_SPARKLE_KEY`; the release skill), the public
  half in `mac/Config/Base.xcconfig`. A lost key strands every installed copy, so it is backed up as the signing
  certificates are.
- **Signing at publish:** `ci/release.sh publish BUILD CHANNEL --mac` signs the build's disk image
  (`ci/sign-mac-update.sh`, an OpenSSL 3 Ed25519 signature over the whole file) and attaches the result,
  `DMG.update` (the build number and the signature), beside it; the same build signs the same each time, so stable
  carries beta's file as it was. `mac/release.sh` makes no signature of Sparkle's, as the key never leaves the
  maintainer's machine; it checks that the tree carries the feed, the key, the installer service and the entitlement.
- **Get Beta Versions** (Settings, General, the Mac's alone) is the channel. Its default is decided once, the first
  time the feed is read (`cera_core::updates::beta_by_default`): on where the running build is newer than the newest
  release or there is no release yet, off otherwise, so a beta installed by hand follows betas and a release follows
  releases. A Linux installation chooses its channel by what it installs, and has no such setting.
- **What is said, and when, is the core's** (`cera_core::updates`): an update found by Sparkle's scheduled check is a
  notice in every app's window (the Pages view's `notice` row, kind `update`, where no account's own notice shows, which comes first) with
  Update Cera… as its button, and the first row of the menu bar item's menu, until Sparkle's session ends. Check for
  Updates… is the app menu's, after About Cera (`cera_core::mac_menus`). Both run the core's `check-for-updates`,
  which opens Sparkle's window from the core.
- **Not chosen:** Sparkle in Cera Mail, which would update only while Mail runs (mac-process-model.md, 11, row 9's
  fallback, not needed); a signature made on the build Mac, which would put the key on a second machine.

Flatpak impact: none; Sparkle is the Mac's alone.

## Restarting for an update

An update replaces the files while the old version runs on, for days where the computer is seldom restarted, so the
running Cera restarts as the new version on its own (maintainer, 2026-12-28: "like Vox, it kills it, and starts it
again after upgrade if it was open before"). Ported from Vox Nubis's design of the same name (THIRD-PARTY-NOTICES.md).
The rule is the core's, `cera_core::update_restart`, a pure state machine the apps feed: asked to restart, at once
where nothing is in flight, else when what holds it is done; back with the windows that were open, or with none
where none was shown. The app owns the restart, not the installer, so a message is never cut and the mode is the
app's to keep.

- **What waits for what.**
  - *A message on its way* waits (`sending::in_flight`): from Send until the flight lands, which is Proton's
    undo-send delay (30 seconds at most) and the outcome, "Sent" or "Not Sent". Waiting is chosen over leaving the
    message "scheduled with Proton" because the restart would take its Undo away from a person who has just pressed
    Send (Undo is offered by the running app only), and the wait is short. A message waiting for the network does not
    hold it: it is in the SDK's queue on disk, which a restart keeps as Quit does, and an offline person's update
    would otherwise wait for their network. A flight older than five minutes is stuck and does not hold it.
  - *An event or contact editor open* waits, until the person closes it (`CalendarWindow::is_editing`, any popover or
    form editing an event; `ContactsWindow::is_editing`). What is typed there is the person's to save or to throw
    away: a restart that saved it would write to Proton what they did not choose, one that threw it away would lose
    it, and neither can be reopened as it was, since an editor's state is not kept anywhere. Waiting is the least
    surprising; the cost, an old version running until the editor is closed, is small, and nothing is shown or
    asked meanwhile.
  - *A composer with typing* does not wait: its draft is saved as one types and when it closes ("Drafts save as
    one types", DESIGN.md), so the restart closes each composer, window or inline reply, as closing does, waits for
    each to say which draft it left (queued in the SDK's queue, on disk, at most eight seconds), keeps their
    accounts and draft IDs in `restart.json` in the data folder (`update_restart::Reopen`, believed for two
    minutes, taken once by the new version and removed), and the new version opens each again in a composer once
    the Mail window shows its accounts. A new message with nothing written is thrown away, as closing does.
  - *A fill, an index batch, a sync of the computer's contacts* do not wait: they are resumable (the store is a
    cache, `docs/design/caching.md`: what is missing or stale is fetched again at the next start, paced), and the
    quit is the one Quit takes without its question about contacts being synced ("the rest is synced at the next
    start"). Nothing is lost that Quit would not lose.
  - *Viewer windows* (a message opened in a window of its own) are not opened again, as at any start: `windows.json`
    keeps no place for them (`Kind::reopens`).
- **Linux** (`linux/cera/src/restart.rs`): a stateful GApplication action, `app.restart-for-update`, which GLib
  exports on the bus at `/dev/hviid/Cera` (`org.gtk.Actions`), takes the program to start. The cask's postflight
  runs `{{HOMEBREW_PREFIX}}/bin/cera --restart-for-update`, which ends before the toolkit starts (`main`, so it needs
  no display): no owner of `dev.hviid.Cera` on the session bus, nothing started and nothing said, exit 0; else it
  activates the action with its own launcher's path (`CERA_PROGRAM`, which `cera-launcher.sh` exports: the prefix's
  link, now the new version's, never `/proc/self/exe` of the old Caskroom folder, which an upgrade removes) and reads
  the action's state for what to say in Homebrew's output ("Cera is restarting as the new version.", or "Cera
  restarts as the new version once the message being sent has gone.", or "...once the event or contact being edited
  is closed."). The app starts that program with `--replacing PID` (and `--background` where no window was shown),
  in a session of its own and, under systemd, in a scope of its own (`systemd-run --user --scope`, waited for until
  the child has left the app's control group: started by login or by the desktop the app is a systemd service, whose
  processes all end with it), and quits; the new process waits for that PID to end before it registers on the bus
  (`handle-local-options`), as it would otherwise only hand its start to the old one. The windows come back from
  `windows.json` as at any plain start (the old version writes what its windows kept before it goes); `--background`
  starts as a login does, with none. "Window shown" is any window of the app visible: with Run in Background on and
  every window closed, Cera restarts hidden, and the person who had it open is not surprised by a window.
  **Homebrew's sandbox:** cask steps run under Landlock, with an empty home and the environment's names prefixed
  `HOMEBREW_`; the step asks for `network_access` so the bus's socket is reachable, and finds the bus from
  `HOMEBREW_DBUS_SESSION_BUS_ADDRESS` or `/run/user/UID/bus`. Nothing started from the step would leave the sandbox,
  which is why the running app starts the new version. A debug build runs under `dev.hviid.Cera.Dev`, so the flag
  reaches only a build of the same kind.
- **A running version without the action** (1.1.0 and older, the version an upgrade replaces the first time): it
  cannot be asked, and Cera has no D-Bus service file the bus could start the new version from (the desktop's search
  must not start Cera, so the provider has none), so the step says so in Homebrew's output ("Cera is running as the
  version before this one, which cannot restart itself. Quit it and open it again to use the new version.") and does
  nothing else. This costs one upgrade; from the version with the action, every upgrade restarts it. Not chosen:
  quitting it and starting the new one through a transient unit of the user's systemd (`StartTransientUnit` on the
  session bus, outside the sandbox), which would also work for the old versions, left for later as it needs a
  session whose environment (`WAYLAND_DISPLAY`) the user manager has.
- **The tarball:** nothing runs after unpacking it, so a running Cera goes on until it is quit; `bin/cera
  --restart-for-update` from the new folder, by its absolute path, does what the cask's step does, for someone who
  wants it in a script.
- **In a Flatpak:** no step runs after a Flatpak update (it goes through `flatpak update` or the software centre),
  and the sandbox sees neither its installation nor the host's processes, so a running Flatpak Cera goes on until it
  is quit. Vox Nubis asks the Flatpak portal for an update monitor (`CreateUpdateMonitor`, `UpdateAvailable`) and
  starts the new version through `Spawn` with `latest-version`; that is the way here too, when the Flatpak is
  built, by the same core rules (ROADMAP.md). Flatpak impact of this change: none, since nothing of it runs there,
  and nothing in it leaves a Flatpak impossible: the action is on the bus in a sandbox too, and `restart.json` is in
  the app's own data folder.
- **The Mac** is Sparkle's update, in the core process ("Updates with Sparkle"), restarting by the same core rules
  (`remote::restart`, docs/design/mac-process-model.md, 7). Sparkle is held where it would install, and the core asks
  `update_restart`: what holds it is a message on its way (`Flying::in_flight`, Send's flight in the core) and an event
  or contact editor open in any app (`ToCore::Editing`, which each editor says while it shows; a connection that ends
  says it no longer edits). When nothing holds it the core notes the apps with a window shown (an app's windows said
  `Closed` is not shown; one that has not said is), routes Quit to each, and each composer closes as its window would,
  saving its draft and noting it (`Sessions`' drop with a restart under way: a new message with nothing written is
  thrown away, the queue waited for eight seconds at most); then it keeps `restart.json` (`Reopen`, with the apps) and
  lets Sparkle go on, which ends the core, installs and opens the core again. The new core takes the file, routes each
  draft to Mail and opens the apps it names without bringing them forward. Homebrew's upgrade is the cask's `uninstall
  quit:` (`ci/cask.py`: the four bundle IDs, the apps first and the core last), as Vox Nubis's, though with
  `auto_updates true` Homebrew leaves the upgrade to Sparkle.
- **Tested:** the state machine's cases and the file of drafts (`cera_core::update_restart`), the postflight's call
  that finds nothing running, with no bus and with a private bus and no Cera on it (`linux/cera/tests/restart.rs`),
  the bus address under Homebrew's names, the types the action's activation carries, and on the lab VM (2026-12-28,
  a debug build, both lab accounts) the whole restart: the flag run from a second binary at another path came back as
  that binary with the windows as they were and a composer reopened with the words typed a moment before; a message
  being sent was waited for (16 seconds, the undo delay) and then restarted; an open contact editor was waited for
  and the restart came when it was cancelled; with every window closed it came back with none (`--background`); with
  Cera not running the flag started nothing and said nothing. The log's request counts did not climb. On the Mac,
  against the fake server: an update said in every app's window and Check for Updates… reaching the core
  (`tests/core/process.rs`), a restart waiting for an editor and coming back with the apps that were shown and not
  the one with none, and the restart asking Proton for nothing (`tests/core/guard.rs`); on test VM 2 (2026-12-31, a Dev
  build and its next from a feed on the VM) the whole of it, asked from Sparkle's window with a contact editor open and
  downloaded on its own with all three apps open (docs/design/mac-process-model.md, 11, row 9).


## Releases

Vox Nubis's three stages (internal, beta from `develop`, stable from `main`) and its versioning from tags, but built
locally: `ci/release.sh` builds the Linux tarball in the toolbox and the Flatpak bundle with `flatpak-builder` in a
container (both in the build's manifest of hashes), with `build --mac` (only then, while the Mac app is not
released: a build is the Linux files alone) `ci/mac.sh release` builds, signs and notarizes the Mac's disk
image on the build Mac, beside them, in a checkout of its own there (`cera-release`, never the everyday one), and
`ci/release.sh build` copies it back, holds its sha256 to the Mac's and puts it in the manifest; `publish` refuses a
build holding the image unless given `--mac`, which also writes the casks' Mac part at the build's version (`ci/cask.py
--mac-sha256`; a publish without it carries the tap's Mac part over unchanged, `--keep-mac-of`); and both upload to the
tag's GitHub release with `gh`, then move the Homebrew casks. The build Mac is a laptop that may be
away: a `--mac` build with no answer from it is Linux's files alone and says so, in its output and in its
manifest's `mac`, and a Mac build that fails keeps its log; neither fails the Linux build, which is the release that was
asked for. Nothing runs on GitHub's runners.

- **Provisioning profiles** are copied into `~/Library/Developer/Xcode/UserData/Provisioning Profiles` on the Mac and
  named by UUID, never installed by opening them.
- No Linux aarch64 builds unless a need shows.

## Proton's code, and what Cera builds on

Cera is AGPL-3.0, so Proton's open-source clients can be used and ported, not only read:

| Source | License | Use |
|---|---|---|
| Rust Mail SDK ([ProtonMail/clients](https://github.com/ProtonMail/clients/tree/main/project/mail/rust), `project/mail/rust`) | AGPL-3.0-only | The core, vendored in `third_party/proton-sdk/` |
| Proton's Cargo registry crates (`proton-crypto`, `proton-srp`, `muon`, ...) | MIT, some unlabelled | Dependencies of the SDK, fetched at build time |
| [WebClients](https://github.com/ProtonMail/WebClients) | GPL-3.0 | Calendar and contact editing ported from it; the behaviour Cera matches |
| [go-proton-api](https://github.com/ProtonMail/go-proton-api) | MIT | A reference for the REST API, and a fake Proton server for tests |
| Proton Meet's core ([ProtonMeet/mobile-app](https://github.com/ProtonMeet/mobile-app), `rust/crates/meet-core`) and its git dependencies | GPL-3.0 (Proton's); Apache-2.0 or MIT (mls-rs, mimi-rs, esdicawt, mls-spec, ciborium, coset) | Native Meet, vendored and patched in `third_party/proton-meet/`, built into `shared/cera-meet` behind its feature `meet` (third_party/README.md, "proton-meet") |

## Prior art

- Proton's desktop app: the web app in Electron, Mail and Calendar in one session.
- Proton Mail Bridge (GPL-3.0) and [hydroxide](https://github.com/emersion/hydroxide) (MIT): local IMAP and SMTP
  servers over Proton's API, for other mail apps. Neither does Calendar.
- [protonmail-rs](https://github.com/filippofinke/protonmail-rs): an unofficial pure-Rust mail library and CLI.
