#!/usr/bin/env python3
"""Write Cera's Homebrew cask for a build, as `ci/release.sh publish` puts it in the tap (jakobhviid/homebrew-tap):
`cera@beta` for the beta channel, `cera` for stable. Adapted from Vox Nubis's (THIRD-PARTY-NOTICES.md), which edits
its casks in place; Cera's is written whole. Standard library only.

    ci/cask.py --channel beta|stable --version 0.1.0 --build 202612261800 --sha256 HEX
               [--mac-sha256 HEX | --keep-mac-of CASK]

`--sha256` is x86_64's tarball, the `on_linux` part. The `on_macos` part, the disk image for Apple silicon, is written
first (as Vox Nubis's casks have it) in one of two cases: `--mac-sha256` gives the build's own disk image's, and the
part is at this version; `--keep-mac-of` names the cask the tap holds now, and its `on_macos` part is carried over as
it stands (a release made without the Mac's part must not take the Mac's away from a cask that has it). With neither
the cask is Linux's alone, exactly as it was before the Mac app was released. Each part has a version of its own, as
in Vox Nubis's, since a release carries the Mac only when it was built for it (`ci/release.sh publish --mac`).
"""

import argparse
import re
import sys
from pathlib import Path

# Whether the Mac part has `auto_updates true`: Sparkle updates the app by itself, so `brew upgrade` leaves it be. A
# cask without the line is upgraded by `brew upgrade` as any other, which is right until Sparkle is there. 11A (Sparkle
# and the restart, ROADMAP.md) sets this True in the commit that builds Sparkle in, and nothing else here changes.
SPARKLE = False

# The cask's first lines: why it is Linux's alone (until a release has a Mac part), or one for both.
LINUX_ONLY_NOTE = """\
  # Why on_linux alone: there is no Mac app yet (ROADMAP.md, M3); its part comes with it, as Vox Nubis's casks have.
"""
BOTH_NOTE = """\
  # Why one cask for both systems: `brew install --cask jakobhviid/tap/{token}` is the one command on
  # either. Each part has a version of its own, as a release carries the Mac only when it was built for it.
"""

# The Mac's part (docs/design/mac-process-model.md, 7, "The Homebrew cask"). The disk image holds Cera Mail.app and
# nothing else, the other two apps and the core inside it (Contents/Applications, Contents/Helpers), so there is one
# `app` stanza.
MAC_PART = """\
  on_macos do
    version "{version},{build}"
    sha256 "{sha256}"

    # The notarized app, for Apple silicon alone.
    url "https://github.com/jakobhviid/cera/releases/download/{tag}/cera-#{{version.csv.first}}-#{{version.csv.second}}-arm64.dmg"

{auto_updates}    depends_on arch: :arm64
    depends_on macos: :tahoe

    app "Cera Mail.app"

    # Why: an upgrade or an uninstall quits a running Cera first, the three apps and then the core last (a core quit
    # alone makes the apps open it again), so the old version does not run on, and the files are free to be replaced.
    uninstall quit: [
      "dev.hviid.Cera",
      "dev.hviid.Cera.Calendar",
      "dev.hviid.Cera.Contacts",
      "dev.hviid.Cera.Core",
    ]

    # Why these: the apps and the core are sandboxed, so what Cera keeps (the stores, the settings, the logs, the
    # notification permission) is in their containers, and the socket and the attachments in the App Group's; macOS
    # makes an (empty) Application Scripts folder for each at the first start. Open at Login's registration goes with
    # the bundle. A Dev build's (`dev.hviid.Cera.Dev*`) are not named: each name is exact, never `dev.hviid.Cera*`.
    # The session's Keychain item is not a file, and stays; Keychain Access removes it.
    zap trash: [
      "~/Library/Application Scripts/*.dev.hviid.Cera",
      "~/Library/Application Scripts/dev.hviid.Cera",
      "~/Library/Application Scripts/dev.hviid.Cera.Calendar",
      "~/Library/Application Scripts/dev.hviid.Cera.Contacts",
      "~/Library/Application Scripts/dev.hviid.Cera.Core",
      "~/Library/Containers/dev.hviid.Cera",
      "~/Library/Containers/dev.hviid.Cera.Calendar",
      "~/Library/Containers/dev.hviid.Cera.Contacts",
      "~/Library/Containers/dev.hviid.Cera.Core",
      "~/Library/Group Containers/*.dev.hviid.Cera",
    ]

    caveats <<~EOS
      Open Cera Mail, Cera Calendar or Cera Contacts and sign in to your Proton
      account in the browser. Your session is kept in the Mac's keychain, never
      your password.

      Cera keeps running in the background when its windows are closed, for
      notifications; Quit Cera in its menu bar item ends it. An upgrade quits a
      running Cera first.

      Cera is an independent, unofficial project, not affiliated with,
      endorsed by, or sponsored by Proton AG.
    EOS
  end
"""

CASK = """\
cask "{token}" do
{note}{mac_part}  on_linux do
    version "{version},{build}"
    sha256 "{sha256}"

    url "https://github.com/jakobhviid/cera/releases/download/{tag}/cera-#{{version.csv.first}}-#{{version.csv.second}}-x86_64.tar.gz"

    depends_on arch: :x86_64

    # Why no formula dependencies: it is built in Fedora 44 (x86_64) and links the desktop's own GTK 4 (4.18 at
    # least), libadwaita (1.8 at least), WebKitGTK 6.0 and glibc (2.43 at least); Homebrew's own would be a second
    # GTK beside the desktop's, which the program was not built against. bin/cera is a script that checks the
    # system's glibc, libadwaita and WebKitGTK first and says why on an older one, then runs the window,
    # libexec/cera.
    binary "cera/bin/cera"
    artifact "cera/share/applications/dev.hviid.Cera.desktop",
             target: "#{{Dir.home}}/.local/share/applications/dev.hviid.Cera.desktop"
    artifact "cera/share/icons/hicolor/scalable/apps/dev.hviid.Cera.svg",
             target: "#{{Dir.home}}/.local/share/icons/hicolor/scalable/apps/dev.hviid.Cera.svg"
    # Calendar's and Contacts' own launchers (the overview finds a search for "calendar"), each with its icon.
    artifact "cera/share/applications/dev.hviid.Cera.Calendar.desktop",
             target: "#{{Dir.home}}/.local/share/applications/dev.hviid.Cera.Calendar.desktop"
    artifact "cera/share/applications/dev.hviid.Cera.Contacts.desktop",
             target: "#{{Dir.home}}/.local/share/applications/dev.hviid.Cera.Contacts.desktop"
    artifact "cera/share/icons/hicolor/scalable/apps/dev.hviid.Cera.Calendar.svg",
             target: "#{{Dir.home}}/.local/share/icons/hicolor/scalable/apps/dev.hviid.Cera.Calendar.svg"
    artifact "cera/share/icons/hicolor/scalable/apps/dev.hviid.Cera.Contacts.svg",
             target: "#{{Dir.home}}/.local/share/icons/hicolor/scalable/apps/dev.hviid.Cera.Contacts.svg"
    artifact "cera/share/icons/hicolor/symbolic/apps/dev.hviid.Cera-symbolic.svg",
             target: "#{{Dir.home}}/.local/share/icons/hicolor/symbolic/apps/dev.hviid.Cera-symbolic.svg"
    # Why the desktop's search needs two files (ARCHITECTURE.md, "Linux"): GNOME Shell reads search providers
    # only from the data folders of `XDG_DATA_DIRS`, never from ~/.local/share, and Homebrew's prefix is not among
    # them. So the provider goes in a data folder of Cera's own in the prefix, `share/cera`, and an environment.d
    # file adds that one folder to `XDG_DATA_DIRS` from the next login, after the system's (so nothing of the
    # system's is shadowed).
    # Not the prefix's whole `share`: every formula's desktop entries (htop's, btop's) would join the app grid, and
    # its D-Bus and GSettings files the session. Uninstalling moves both files out again. The provider's D-Bus name is
    # the running app's own: there is no service file, as a search must not start Cera.
    artifact "cera/share/gnome-shell/search-providers/dev.hviid.Cera.search-provider.ini",
             target: "#{{HOMEBREW_PREFIX}}/share/cera/gnome-shell/search-providers/dev.hviid.Cera.search-provider.ini"
    artifact "cera/60-cera.conf",
             target: "#{{Dir.home}}/.config/environment.d/60-cera.conf"

    # Why the prefix's path: the Caskroom's folder is one version's, and goes at the next upgrade. Every `Exec`
    # begins `cera --` and keeps its option: the entry's own (`cera --mail %U`, with the links and files the desktop
    # opens with Cera) and the launcher's actions (`cera --calendar`).
    preflight_steps do
      inreplace "cera/share/applications/dev.hviid.Cera.desktop",
                /^Exec=cera --/,
                "Exec={{{{HOMEBREW_PREFIX}}}}/bin/cera --"
      inreplace "cera/share/applications/dev.hviid.Cera.Calendar.desktop",
                /^Exec=cera --/,
                "Exec={{{{HOMEBREW_PREFIX}}}}/bin/cera --"
      inreplace "cera/share/applications/dev.hviid.Cera.Contacts.desktop",
                /^Exec=cera --/,
                "Exec={{{{HOMEBREW_PREFIX}}}}/bin/cera --"
      # systemd's environment.d syntax: the value so far, or the system's default where none is set, then
      # Cera's folder.
      write_file "cera/60-cera.conf",
                 "XDG_DATA_DIRS=${{XDG_DATA_DIRS:-/usr/local/share:/usr/share}}:{{{{HOMEBREW_PREFIX}}}}/share/cera\\n"
    end

    postflight_steps do
      run "update-desktop-database",
          args:           ["."],
          chdir:          "/home/{{{{user}}}}/.local/share/applications",
          writable_paths: [".local/share/applications"],
          writable_base:  :home,
          must_succeed:   false
      run "gtk-update-icon-cache",
          args:           ["-f", "-t", "."],
          chdir:          "/home/{{{{user}}}}/.local/share/icons/hicolor",
          writable_paths: [".local/share/icons/hicolor"],
          writable_base:  :home,
          must_succeed:   false
      # Why: Homebrew swaps the files while a running Cera goes on as the old version, for days where the computer
      # is seldom restarted. The new version asks it to restart, once no message is going out and no event or contact
      # is being edited, with its windows as they were; one not running is not started. The bus is reached from the
      # sandbox (`network_access`), and the running app, not this step, starts the new version.
      run "/bin/sh",
          args:           ["-c", "{{{{HOMEBREW_PREFIX}}}}/bin/cera --restart-for-update"],
          network_access: true,
          print_stdout:   true,
          must_succeed:   false
    end

    uninstall_postflight_steps do
      run "update-desktop-database",
          args:           ["."],
          chdir:          "/home/{{{{user}}}}/.local/share/applications",
          writable_paths: [".local/share/applications"],
          writable_base:  :home,
          must_succeed:   false
      run "gtk-update-icon-cache",
          args:           ["-f", "-t", "."],
          chdir:          "/home/{{{{user}}}}/.local/share/icons/hicolor",
          writable_paths: [".local/share/icons/hicolor"],
          writable_base:  :home,
          must_succeed:   false
    end

    zap trash: [
      "~/.cache/cera",
      "~/.local/share/cera",
    ]

    caveats <<~EOS
      Open Cera from the app grid and sign in to your Proton account in the
      browser. Your session is kept in the desktop's keyring (GNOME Keyring or
      KWallet), never your password.

      Cera needs glibc 2.43, GNOME 49's libraries (libadwaita 1.8, GTK 4.18)
      and WebKitGTK 6.0 or newer: Fedora 44 and newer, Ubuntu 26.04 LTS and
      newer, Arch and other rolling distributions. Install WebKitGTK 6.0 from
      your distribution if it is missing (webkitgtk6.0 on Fedora,
      libwebkitgtk-6.0-4 on Ubuntu and Debian); Cera says so when it starts.

      Cera's results in GNOME's overview search show from your next login.

      After an upgrade, a running Cera restarts as the new version, with its
      windows as they were, once no message is going out and no event or
      contact is being edited.

      Cera is an independent, unofficial project, not affiliated with,
      endorsed by, or sponsored by Proton AG.
    EOS
  end

  name "{name}"
  desc "{desc}"
  homepage "https://github.com/jakobhviid/cera"

  livecheck do
    url "https://github.com/jakobhviid/cera"
    strategy :github_releases
  end
end
"""


def kept_mac_part(text):
    """The `on_macos` part of a cask as the tap holds it, from its first line to its `  end`, or
    None where the cask has none."""
    lines = text.split("\n")
    start = next((index for index, line in enumerate(lines) if line == "  on_macos do"), None)
    if start is None:
        return None
    end = next((index for index in range(start + 1, len(lines)) if lines[index] == "  end"), None)
    if end is None:
        raise SystemExit("cask.py: the cask to keep the Mac's part of has an on_macos part with no end")
    return "\n".join(lines[start : end + 1]) + "\n"


def cask(channel, version, build, sha256, mac_sha256=None, keep_mac_of=None):
    if not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise SystemExit(f"cask.py: {version} is not a version (X.Y.Z)")
    if not re.fullmatch(r"\d{12}", build):
        raise SystemExit(f"cask.py: {build} is not a build number (YYYYMMDDHHMM)")
    for digest in (sha256, mac_sha256):
        if digest is not None and not re.fullmatch(r"[0-9a-f]{64}", digest):
            raise SystemExit("cask.py: the sha256 is not 64 hex digits")
    if mac_sha256 is not None and keep_mac_of is not None:
        raise SystemExit("cask.py: --mac-sha256 and --keep-mac-of are two ways to the same part: give one")
    beta = channel == "beta"
    token = "cera@beta" if beta else "cera"
    # A beta's files are under its own tag; a stable release's are the same files under vX.Y.Z.
    tag = "v#{version.csv.first}-build.#{version.csv.second}" if beta else "v#{version.csv.first}"
    mac_part = ""
    if mac_sha256 is not None:
        mac_part = MAC_PART.format(
            version=version,
            build=build,
            sha256=mac_sha256,
            tag=tag,
            auto_updates="    auto_updates true\n" if SPARKLE else "",
        )
    elif keep_mac_of is not None and Path(keep_mac_of).is_file():
        mac_part = kept_mac_part(Path(keep_mac_of).read_text()) or ""
    return CASK.format(
        token=token,
        note=BOTH_NOTE.format(token=token) if mac_part else LINUX_ONLY_NOTE,
        mac_part=mac_part,
        version=version,
        build=build,
        sha256=sha256,
        tag=tag,
        name="Cera for Proton (beta)" if beta else "Cera for Proton",
        desc="Proton Mail, Calendar and Contacts (unofficial, beta channel)"
        if beta
        else "Proton Mail, Calendar and Contacts (unofficial)",
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--channel", choices=["beta", "stable"], required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--build", required=True)
    parser.add_argument("--sha256", required=True)
    parser.add_argument("--mac-sha256")
    parser.add_argument("--keep-mac-of", metavar="CASK")
    arguments = parser.parse_args()
    sys.stdout.write(
        cask(
            arguments.channel,
            arguments.version,
            arguments.build,
            arguments.sha256,
            arguments.mac_sha256,
            arguments.keep_mac_of,
        )
    )


if __name__ == "__main__":
    main()
