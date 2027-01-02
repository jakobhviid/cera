# Cera for Proton

**Your Proton Mail, Calendar and Contacts in one native app: made for GNOME with GTK 4 and libadwaita, and for the
Mac with SwiftUI, on one core in Rust.**

> Cera is an independent, unofficial project. It is not affiliated with, endorsed by, or sponsored by Proton AG.
> "Proton", "Proton Mail" and "Proton Calendar" are used only to describe the service this software works with, and
> remain the marks of their owner.

*Cera* is Latin for wax: the wax tablet the Romans wrote their letters and days on, and the wax that seals a letter.

Its page: [jakob.hviid.phd/cera](https://jakob.hviid.phd/cera/).

## Status

Released for Linux: Cera 1.0 for GNOME (at home on KDE Plasma too), with Mail, Calendar and Contacts windows on one
core built on Proton's own Rust SDK, for several accounts. Betas between releases bring what is next. The Mac app follows.
[ARCHITECTURE.md](ARCHITECTURE.md) holds what is decided, and [ROADMAP.md](ROADMAP.md) what is left.

## What works

**Mail**
- Browse folders, labels and conversations, newest first.
- Search by sender, attachments, dates or mailbox.
- Filter and sort lists, and select several messages.
- Move, label, archive, trash and mark messages.
- Write, reply, forward and save drafts; schedule or undo sending.
- Attach files, protect recipients with a password, or set expiration.
- Zoom a message's text, and get warned about lookalike senders and misleading links.
- See who wrote at a glance: contacts' photos, Proton's verified logos, the website icons of senders you know, and,
  only if you turn it on, senders' own pictures from Gravatar and Libravatar.

**Calendar**
- See your calendars by Day, Week, Month or Year, with week numbers if you like.
- Make, change, move, copy and delete events.
- Edit event details, repeating events and attendees.
- Answer invitations and join meetings.
- Search events already stored on this computer.
- Drag events to make, move, resize or copy them.

**Contacts**
- Browse and search contacts from all your accounts.
- Sort by first name or surname, and see groups by account.
- Edit contact details, with save and undo.
- Add contacts, or join and leave groups.
- Delete several contacts at once.
- Start a message or copy an address from a contact.

**The app**
- Sign in in your browser, add accounts and use several accounts.
- Switch between Mail, Calendar and Contacts from the sidebar.
- Use Go To for places, people, events, contacts, commands and settings.
- Use the tray for events, invitations, unread mail and new items (on GNOME with an AppIndicator extension).
- Keep Cera running after the last window closes, and reopen it.
- Use Preferences for accounts, mail, calendar and privacy.

Not yet: the Mac app, and the parts docs/parity.md marks as designed.

## Install

For Linux (x86_64). With [Homebrew](https://brew.sh):

```sh
brew trust --tap jakobhviid/tap
brew install --cask jakobhviid/tap/cera
```

`cera@beta` instead follows the betas, which come between releases.

Or download `cera-VERSION-BUILD-x86_64.tar.gz` from the [releases](https://github.com/jakobhviid/cera/releases),
unpack it anywhere and run `cera/bin/cera`.

Or, on any distribution with Flatpak, download `cera-VERSION-BUILD-x86_64.flatpak` from a release that has one and
`flatpak install --user` it (GNOME's runtime comes from Flathub). In the Flatpak, GNOME's search shows Cera once it is
turned on in Settings, Search.

Cera needs glibc 2.43, GNOME 49's libraries (libadwaita 1.8, GTK 4.18) and WebKitGTK 6.0 or newer: Fedora 44 and
newer, Ubuntu 26.04 LTS and newer, Arch and other rolling distributions. Install WebKitGTK 6.0 from your distribution
if it is missing (`webkitgtk6.0` on Fedora, `libwebkitgtk-6.0-4` on Ubuntu and Debian); Cera says so when it starts,
naming any library it lacks and the package that has it. The attachment preview draws a PDF with Poppler's glib
library (`poppler-glib` on Fedora and Arch, `libpoppler-glib8t64` on Ubuntu and Debian), usually there already;
without it Cera starts, and the preview says what to install.
Message bodies are drawn on the CPU always, as Geary and Evolution do. To try the GPU, start Cera with
`CERA_WEBKIT_GPU=on`; if a body's web process crashes, Cera falls back to the CPU for the rest of the run.
You sign in in your browser, on Proton's own page; Cera keeps the session in the desktop's keyring and never your
password. The Mac app is not built yet.

## Why

Proton's desktop app is its web app in Electron. Cera works the way that web app does, on the same API and online
first, but each edition looks and behaves like its platform's own apps, the way
[Verso](https://github.com/jakobhviid/verso) does for Immich and [Vox Nubis](https://github.com/jakobhviid/vox-nubis)
for Nextcloud Talk.

## License

[AGPL-3.0](LICENSE), to match Proton's Rust SDK and web clients, which Cera builds on.

### For Proton

Proton AG is welcome to take anything from Cera into its own apps. To the extent I hold the copyright in Cera, I,
Jakob Hviid, grant Proton AG and its affiliates a perpetual, irrevocable, worldwide, royalty-free licence to use,
copy, modify, distribute and sublicense it, under any terms, closed-source ones included, with no need to ask, credit
me or share back. This is in addition to the AGPL, which applies to everyone else. Contributions to Cera are accepted
only under the same grant to Proton.

## AI disclosure

Cera is developed with the help of AI coding agents, directed and reviewed by the maintainer.
