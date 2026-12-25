# ROADMAP

Only what is left: to build, to check, and waiting for the maintainer. Finished work leaves this file.

## M0: the spike (first)

- **Sign-in through the default browser** (ARCHITECTURE.md, "Signing in"): whether Proton's session fork from
  account.proton.me can be received by a native app, through which redirect, and with the key passphrase.

- **Does Proton's Rust SDK build from public sources?** Clone
  [ProtonMail/clients](https://github.com/ProtonMail/clients), build `project/mail/rust` (`mail-uniffi`,
  `account-uniffi`, the calendar crates) with only public code. Known blockers: dependencies from a private `proton`
  Cargo registry, and `muon` from Proton's internal GitLab (there is a `forks/muon` in the tree). If path patches
  make it build, the core is built on it; if not, the core ports WebClients' API layer onto proton-crypto-rs.
- **Sign in to a real account from Rust** with whatever builds: SRP, TOTP, unlock the keys, list the inbox, decrypt
  one message, list one week of events.
- **Which client identity to send** (the `x-pm-appversion` header Proton's API expects), and what Proton does with an
  unknown one. *Unverified.*
- **Does the SDK keep its cache on disk by design?** It is built for the mobile apps, offline first. Decide whether
  to use its SQLite layer as Cera's cache or keep a lighter one (PRINCIPLES.md, 4).

## To check

- Security keys (FIDO2) on Linux: no portal; libfido2 directly, and what that means for a Flatpak.
- Human verification (CAPTCHA) in a web view sheet: how the page hands its token back (Proton's iOS app is the
  reference), and whether Proton's page works in WebKitGTK.
- Whether security keys work through Proton's own sign-in page in WebKitGTK (its WebAuthn support), which would
  answer FIDO2 on Linux without libfido2.
- Session forking (`/auth/v4/sessions/forks`): not needed with one app, but worth knowing for a later iPhone or
  helper process.
- Proton's rate limits for the event loop with several accounts.
- How remote images are proxied by Proton's web app, so Cera's blocked-content story matches it.

## To decide with the maintainer

- The first window to build: Mail or Calendar.
- Whether Cera locks itself (drops keys) when the screen locks.
- The app ID: `dev.hviid.Cera`, with the windows as actions.
- When the repository goes public on GitHub, and the remaining docs Vox Nubis has (SPEC.md, DESIGN.md, WORKFLOWS.md,
  SECURITY.md, CREDITS.md, docs/parity.md), added as each is first needed.
- Whether to tell Proton about Cera before the first release.
