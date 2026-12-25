# ARCHITECTURE

How Cera is built and why. [PRINCIPLES.md](PRINCIPLES.md) holds the invariants. Every choice here is stated with its
reason; where a question tends to come back, the alternative that lost is named. Claims not yet checked on a real
system are marked *unverified*, and the check is in ROADMAP.md.

## What Cera is

Cera ("Cera for Proton") is one native app for Proton Mail, Proton Calendar and Proton's contacts, on GNOME (GTK 4
and libadwaita) and the Mac (SwiftUI and AppKit), on one core in Rust. It works as Proton's web app does, on the same
API, online first. It is not an IMAP client and does not use Proton Mail Bridge.

**Why:** Proton's desktop app is its web app in Electron, and there is no native client for GNOME or the Mac. Bridge
gives IMAP to other mail apps, but only on paid plans, and with none of Calendar.

Order of platforms: GNOME first, the Mac next, the way Vox Nubis went. No iPhone or iPad: Proton's own apps there are
native already.

## One app, several windows

Cera is one app with an icon in the menu bar (the top bar's tray on Linux) and a window each for Mail, Calendar and
Contacts. "Cera Mail" and "Cera Calendar" are how the windows are named, not separate apps.

**Why one app:**
- **One sign-in, with no fighting over it.** Proton rotates the refresh token on each refresh, so two processes
  sharing one session sign each other out. Two apps would need Proton's session forking or a daemon to share a
  sign-in; one process owns each account's session outright.
- **Calendar needs Mail.** Invitations and their answers travel as encrypted mail, and both need the contacts.
- **A Flatpak stays possible.** Two Flatpaks cannot share keyring items, since each gets its own; one app has no
  such problem.

**What it costs, and how each platform takes it:**
- **One icon in the dock.** GNOME Shell groups windows by the app's ID and the Mac's Dock by its bundle, so Mail and
  Calendar share one icon. Extra launchers that start the same app would never show as running, so there are none.
  Instead, on GNOME, the `.desktop` file's actions (right-click on the icon) open Mail, Calendar or Contacts, and so
  do the search provider and the tray's menu. On the Mac, the menu bar extra, the Dock menu and the Window menu do.
- **GNOME has no tray of its own.** The tray icon is a StatusNotifierItem, shown where the desktop has a tray (KDE,
  or GNOME with the AppIndicator extension), as Vox Nubis does it. Without one, Cera still runs in the background
  through the Background portal, and notifications bring a window back.
- **On the Mac,** a `MenuBarExtra` and one `Window` scene per kind (Mail, Calendar, Contacts) in SwiftUI. The Dock
  icon shows while a window is open; with all of them closed Cera keeps running in the menu bar (the activation
  policy switches to accessory), as Vox Nubis does.

## More than one account

From the first release, Cera holds several Proton accounts at once: Vox Nubis's 3.0.0 design, built in from the
start rather than retrofitted.

- **Everything in the core is keyed by account:** the session, the unlocked keys, the event loop, the cache, the
  outbox. A merged view (one inbox across accounts, every account's calendars on one week) is a view over the
  per-account state, never a copy of it.
- **One state per account, in the core** (Vox Nubis 3.0.0's lesson). The apps draw what the core says through a feed
  of its changes. They do not derive state of their own, which is where Vox Nubis's stale-state bugs came from.
- **Each account has its own event loop.** Proton's web app polls its event endpoint. With several accounts, the
  polls are coalesced onto one timer and slow down when no window is open (PRINCIPLES.md, "Kind to the battery").
- **Sending picks the account and address,** from the address book of every account, never by guessing.

## Signing in, and the keyring

**Sign-in goes through the default browser, as in Verso and Vox Nubis,** so passkeys, password managers, security keys
and Proton's own CAPTCHA all work as they do on Proton's site, and Cera never sees the password. *Unverified* how:
Proton's web apps hand a session from one app to another by forking it (account.proton.me to Mail, with the key
passphrase passed encrypted), and whether a native app can receive such a fork through the browser is the first thing
the design settles (ROADMAP.md, M0). A native form (SRP and TOTP) is the fallback only if the browser cannot be made to
work.

Behind either route, the keys are unlocked on the device with a passphrase derived from the password; Cera stores
that passphrase, never the password.

- **Stored, in the platform's keyring, per account:** the session (its UID and refresh token) and the derived key
  passphrase, so Cera opens unlocked, as the web app's "keep me signed in" does. Never the password. In Rust through
  the `keyring` crate (libsecret's Secret Service on Linux, the Keychain on the Mac), behind a trait so the Mac app
  can supply its own if needed.
- **Two-factor:** TOTP in the app's own UI. Security keys (FIDO2) need WebAuthn: on the Mac through
  AuthenticationServices; on Linux there is no portal for it, so *unverified* (ROADMAP.md).
- **Human verification:** Proton sometimes asks for a CAPTCHA at sign-in. Its challenge is Proton's own web page,
  shown in a small sheet with the platform's web view (WebKitGTK, WKWebView), as Proton's native iOS and Android apps
  do; the token it hands back goes with the retried request. Cera already needs that web view for message bodies,
  so this adds nothing. It is the one place the interface is a web page, and it is Proton's page, not ours.
- **Unlocked keys live in memory,** zeroed when an account is removed. Whether Cera locks itself (keys dropped) with
  the screen is a setting to decide later.

## The shared core

What more than one platform uses lives in `shared/`; what one platform alone uses lives in `linux/` or `mac/`. This
is Verso's layout, for Verso's reason: the Mac's Swift calls the same Rust the GTK window does, so the two behave
alike and a fix lands once.

**In Rust, because it is the same everywhere:**
- the Proton API, sign-in and the event loop, per account
- the crypto: OpenPGP, keys, session keys for calendar events, signing and verifying contacts
- the cache and the outbox (drafts, sends, saves), so nothing written is lost
- the cleaning of HTML mail: remote content, tracking pixels and scripts removed before any web view sees it
- MIME, iCal and vCard
- recurrence, time zones and invitation replies
- the calendar's layout: overlapping events into columns, the month grid
- search over what Proton can search, and later a local index of message bodies
- deciding what deserves a notification and when a reminder is due
- translations' lookup and plural rules, as in Vox Nubis

**In each platform, because it is the platform's:**
- the windows and widgets, and drawing what the core laid out
- the composer's rich-text editing
- the web view that shows a cleaned message
- drag and drop, sharing, and opening files
- delivering notifications, the tray or menu bar icon, opening at login, the search provider or Spotlight
- accessibility

**The bridge to Swift is UniFFI.** Proton's own SDK already uses it for its SwiftUI iOS app.

## Proton's code, and what Cera builds on

Cera is AGPL-3.0, so Proton's open-source clients can be used and ported, not only read:

| Source | License | Use |
|---|---|---|
| Rust Mail SDK ([ProtonMail/clients](https://github.com/ProtonMail/clients/tree/main/project/mail/rust), `project/mail/rust`) | AGPL-3.0-only | The first choice for the core: account, mail, calendar, crypto, iCal and vCard, with UniFFI. *Unverified* whether it builds from public sources (ROADMAP.md) |
| [proton-crypto-rs](https://github.com/ProtonMail/proton-crypto-rs) | MIT | OpenPGP (pure-Rust rPGP backend, so no Go), SRP, account keys |
| [WebClients](https://github.com/ProtonMail/WebClients) | GPL-3.0 | The behaviour Cera matches: which endpoints, how the web app uses them. Ported where the SDK lacks something |
| [go-proton-api](https://github.com/ProtonMail/go-proton-api) | MIT | A reference for the REST API, and a fake Proton server for tests |

## Prior art

- Proton's desktop app: the web app in Electron.
- Proton Mail Bridge (GPL-3.0) and [hydroxide](https://github.com/emersion/hydroxide) (MIT): local IMAP and SMTP
  servers over Proton's API, for other mail apps. Neither does Calendar.
- [protonmail-rs](https://github.com/filippofinke/protonmail-rs): an unofficial pure-Rust mail library and CLI.
