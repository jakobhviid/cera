# ROADMAP

Only what is left: to build, to check, and waiting for the maintainer. Finished work leaves this file (git's history
keeps it).

## M0: the core's foundation, proved end to end

The first real step: Rust that talks to Proton from end to end, with no window. Each item settles a claim
ARCHITECTURE.md marks *unverified*.

1. **The workspace with the SDK vendored:** `third_party/proton-sdk/` at mirror revision `2ecb794` with patches 1 and
   2, Cera's root carrying the registry, the `mail-muon` patch and the SDK's `Cargo.lock` (ARCHITECTURE.md,
   "Proton's SDK").
2. **Which SDK crates `cera-core` builds on:** the crates under `mail-uniffi` with its session wiring copied, or
   `mail-uniffi` itself. Measure the copy before choosing.
3. **`cera-dev sign-in`:** the desktop fork through the default browser with a lab account, through
   `check_host_device_confirmation` and `to_user_session`; patch 3 (the payload with `"fork"`) and `pv=3`, or `pv=1`
   without it; the session key in the keyring; the session kept and reused.
4. **The client identity:** whether Proton accepts `external-mail-cera` or `external-mail` with Cera's version, and
   whether the session then reaches calendar and contacts endpoints.
5. **`cera-dev` reads and writes mail:** list the inbox of each of two accounts, open and decrypt a thread, send
   between the accounts, watch the event loop bring it in.
6. **Calendar's ground:** list calendars and one week of events through the SDK's session and calendar crates,
   decrypted, occurrences expanded by the SDK's iCal; poll one calendar's `modelevents`.
7. **Patch 4:** the event loop's interval changed while it runs.
8. **The fake server:** what go-proton-api's server covers for mail, contacts and calendar.
9. **The Mac check from Linux:** whether a C cross toolchain for `aarch64-apple-darwin` is worth having in the gate,
   or the Mac's own build is the check.

## M1: the core

- Accounts, sign-in and sign-out, the merged views, rows and their diffs, actions with their pending state.
- Mail: folders and labels, threads, bodies cleaned, the composer's document model and HTML, drafts, sending, search.
- Notifications' decisions and the background interval.
- `cera-calendar`: the store, ranges, recurrence, the layout, creating and editing, reminders, invitations.
- `cera-contacts`: creating and editing.
- `cera-dev` covering each, and contract tests against the lab accounts.

## M2: GNOME

The app, the tray, the Mail window, then the Calendar window, then Contacts; the search provider; packaging as Vox
Nubis's (Homebrew tap, rpm, deb), released with local scripts.

## M3: the Mac

`cera-bridge`, the menu bar app and its three windows, notifications and reminders, signed and notarized with Sparkle.
From here a feature reaches both apps in the same piece of work (PRINCIPLES.md, 11).

## To check

- Proton's rate limits for the event loop with several accounts.
- Whether WebKitGTK 6 can refuse every network load for a message body while serving Cera's own scheme.

## Waiting for the maintainer

- Two throwaway Proton accounts for the lab (free plans), with password and TOTP, the TOTP secret in `.env.local`, no
  passkey (one passkey kept for checking browser sign-in by hand).

## To decide with the maintainer

- If Proton refuses every honest client identity: whether Cera may present itself as Proton's own desktop app
  (ARCHITECTURE.md, "Signing in"; PRINCIPLES.md, 9).
- Whether Cera keeps the SDK's reports to Proton (`/data/v1/metrics`, `/data/v1/stats/multiple`), as Proton's apps
  send, or turns them off with a patch.
- Whether decrypted mail cached on disk unencrypted (as the SDK does, and Proton's mobile apps) is acceptable, or the
  cache must be encrypted (SQLCipher in the SDK: a patch Cera would carry).
- Whether Cera locks itself (drops keys) when the screen locks.
- The app ID: `dev.hviid.Cera`, with the windows as actions.
- When the repository goes public on GitHub, and the remaining docs Vox Nubis has (SPEC.md, DESIGN.md, WORKFLOWS.md,
  SECURITY.md, CREDITS.md, docs/parity.md), added as each is first needed.
- Whether to tell Proton about Cera before the first release.
