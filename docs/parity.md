# Feature parity: GNOME and the Mac

Every user-facing feature of the GNOME app (`linux/`, M2) and the Mac app (`mac/`, M3), side by side, and why they
differ where they do, as Vox Nubis's `docs/parity.md`. Both apps are to have every feature (maintainer, 2026-12-26):
a difference is the platform's own way of doing the same thing, never a feature one of them lacks for good.

**States:** Built; Partly (what is missing is in the notes); Not built; N/A (not applicable on that platform); In
work (on a branch now); Designed (in DESIGN.md, not built). "(unchecked)" after Built: built, but not checked on
that platform's lab VM.

**Why they differ:**
- **on purpose:** the platform's own way (Ctrl and ⌘, the menu bar, the top bar icon), with the reason.
- **not yet (M2, M3):** a milestone of ROADMAP.md brings it.
- **gap:** nothing plans it yet; each gap gets a recommendation below the tables.

A blank "why" means both apps are the same there.

**Kept current:** a change that adds or changes a user-facing feature on either app updates its row here in the same
commit, and before each release the list is read against both apps.

**Design:** how each platform does it is decided in DESIGN.md (from the design notes in `docs/design/`). On the Mac
Cera follows Apple's own apps (Mail, Calendar, Contacts) where they lead and the Mac's conventions always; on GNOME
it is native to GNOME, and where GNOME has no answer it takes the Mac's (maintainer, 2026-12-26).

## Accounts and the app

| Feature | GNOME | Mac | Why they differ |
|---|---|---|---|
| Sign in through Proton's page in the browser, the code shown | Built | Not built | not yet (M3) |
| Several accounts, merged in one inbox, each row labelled by account | Built | Not built | not yet (M3) |
| Add an account from the window | Built (main menu) | Not built | not yet (M3) |
| An account Proton signs out shown at once, with Sign In Again | Built (banner) | Not built | not yet (M3) |
| Accounts named by Proton's display name | Built | Not built | not yet (M3) |
| Sign an account out | Not built | Not built | not yet (M2, M3) |
| Tray or menu bar item, running with no window open | Not built | Not built | not yet (M2, M3) |

## Mail

| Feature | GNOME | Mac | Why they differ |
|---|---|---|---|
| The inbox, newest first, unread in bold, more as one scrolls | Built | Not built | not yet (M3) |
| Senders by name, the address on hover | Built | Not built | not yet (M3) |
| Each account's folders and labels | Not built | Not built | not yet (M2, M3) |
| A message read | Not built | Not built | not yet (M2, M3) |
| The composer | Not built | Not built | not yet (M2, M3) |

## Calendar

| Feature | GNOME | Mac | Why they differ |
|---|---|---|---|
| The Calendar window | Not built | Not built | not yet (M2, M3) |

## Contacts

| Feature | GNOME | Mac | Why they differ |
|---|---|---|---|
| The Contacts window | Not built | Not built | not yet (M2, M3) |
