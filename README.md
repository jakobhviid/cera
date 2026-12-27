# Cera for Proton

**Your Proton Mail, Calendar and Contacts in one native app: made for GNOME with GTK 4 and libadwaita, and for the
Mac with SwiftUI, on one core in Rust.**

> Cera is an independent, unofficial project. It is not affiliated with, endorsed by, or sponsored by Proton AG.
> "Proton", "Proton Mail" and "Proton Calendar" are used only to describe the service this software works with, and
> remain the marks of their owner.

*Cera* is Latin for wax: the wax tablet the Romans wrote their letters and days on, and the wax that seals a letter.

## Status

In development: early betas for Linux (below), not yet for daily use. The core, on Proton's own Rust SDK, works against Proton for mail, calendars
and contacts with several accounts. The GNOME app has begun (its Mail window), and the Mac app follows.
[ARCHITECTURE.md](ARCHITECTURE.md) holds what is decided, and [ROADMAP.md](ROADMAP.md) what is left.

## Install

Betas for Linux (x86_64), early and for trying out: the Mail window reads, triages and searches mail; there is no
composer, Calendar or Contacts window yet. With [Homebrew](https://brew.sh):

```sh
brew trust --tap jakobhviid/tap
brew install --cask jakobhviid/tap/cera@beta
```

Or download `cera-VERSION-BUILD-x86_64.tar.gz` from the [releases](https://github.com/jakobhviid/cera/releases),
unpack it anywhere and run `cera/bin/cera`.

Cera needs glibc 2.43, GNOME 49's libraries (libadwaita 1.8, GTK 4.18) and WebKitGTK 6.0 or newer: Fedora 44 and
newer, Ubuntu 26.04 LTS and newer, Arch and other rolling distributions. Install WebKitGTK 6.0 from your distribution
if it is missing (`webkitgtk6.0` on Fedora, `libwebkitgtk-6.0-4` on Ubuntu and Debian); Cera says so when it starts.
Message bodies are drawn on the GPU where it works and on the CPU where WebKit's GPU path would paint them blank
(NVIDIA's driver, a virtual machine without 3D); if a body is ever blank, start Cera with `CERA_WEBKIT_GPU=off`
and tell us, or force the GPU with `CERA_WEBKIT_GPU=on`.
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
