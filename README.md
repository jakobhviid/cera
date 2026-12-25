# Cera for Proton

**Your Proton Mail, Calendar and Contacts in one native app: made for GNOME with GTK 4 and libadwaita, and for the
Mac with SwiftUI, on one core in Rust.**

> Cera is an independent, unofficial project. It is not affiliated with, endorsed by, or sponsored by Proton AG.
> "Proton", "Proton Mail" and "Proton Calendar" are used only to describe the service this software works with, and
> remain the marks of their owner.

*Cera* is Latin for wax: the wax tablet the Romans wrote their letters and days on, and the wax that seals a letter.

## Status

Not started: this repository is the working area while the design settles. [ARCHITECTURE.md](ARCHITECTURE.md) holds
what is decided, and [ROADMAP.md](ROADMAP.md) what is open, starting with whether Proton's own Rust SDK builds from
public sources.

## Why

Proton's desktop app is its web app in Electron. Cera works the way that web app does, on the same API and online
first, but each edition looks and behaves like its platform's own apps, the way
[Verso](https://github.com/jakobhviid/verso) does for Immich and [Vox Nubis](https://github.com/jakobhviid/vox-nubis)
for Nextcloud Talk.

## License

[AGPL-3.0](LICENSE), to match Proton's Rust SDK and web clients, which Cera builds on.

## AI disclosure

Cera is developed with the help of AI coding agents, directed and reviewed by the maintainer.
