#!/usr/bin/env python3
"""Build Cera's page (jakob.hviid.phd/cera; DESIGN.md, "The website") for the releases there are: site/index.html
with the version and how to install it, its pictures, style and icons, llms.txt and the shared link's card, and
appcast.xml, Sparkle's feed for the Mac's updates, written into an output folder to be served as it is (the gh-pages
branch, `ci/release.sh page`). Standard library only. Adapted from Vox Nubis's site/build.py.

    gh api 'repos/jakobhviid/cera/releases?per_page=30' > releases.json
    site/build.py [--placeholders] releases.json OUTPUT

site/build-latest.sh gathers releases.json and runs this. Linux's card shows the stable channel, from the newest
published release that carries the tarball, and beneath it the beta: the newest beta with a tarball where it came out
after the stable release. Before the first stable release the card says so and offers the beta alone, and the hero's
version line is the beta's.

Each {{shot NAME|ALT}} in index.html is the picture site/screenshots/NAME.webp (or .png), with NAME-dark beside it for
the dark appearance where there is one; a picture not taken yet leaves its place out (with --placeholders, a marked
frame with its name and description, for looking at the layout; never published), and the build lists those. Every
local file the page links is checked, so a renamed picture fails the build rather than leaving a broken image.

The feed (ARCHITECTURE.md, "Updates with Sparkle") has an item for the newest stable release that carries the Mac's
disk image and its update file (ci/sign-mac-update.sh: the build number and the signature), on no channel, and one
for the newest such beta where it came out after that release, on Sparkle's channel `beta`, which only a Cera with Get
Beta Versions on reads. The version Sparkle compares is the build number. A release with no disk image is left out, so
the feed is empty until the Mac's first release, and a Mac that finds nothing in it changes nothing.
"""

import email.utils
import functools
import html
import json
import re
import shutil
import struct
import sys
import urllib.request
from datetime import datetime
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SITE = ROOT / "site"
PAGE = "https://jakob.hviid.phd/cera/"
REPOSITORY = "https://github.com/jakobhviid/cera"
# A build's files carry its version and build number (cera-0.1.0-202612281919-x86_64.tar.gz; AGENTS.md, "Versioning").
TARBALL = r"cera-[0-9.]+-[0-9]{12}-x86_64\.tar\.gz"
FLATPAK = r"cera-[0-9.]+-[0-9]{12}-x86_64\.flatpak"
# The Mac's disk image (mac/release.sh names it so): its version and build number.
DISK_IMAGE = re.compile(r"cera-([0-9]+\.[0-9]+\.[0-9]+)-([0-9]{12})-arm64\.dmg")
# The oldest macOS the Mac app runs on (mac/project.yml's deployment target).
MINIMUM_MACOS = "26.0"
# A beta's tag: the version as a pre-release with the build number (v0.1.0-build.202612281919).
BUILD_TAG = re.compile(r"v([0-9]+\.[0-9]+\.[0-9]+)-build\.([0-9]+)")
# The app icons (DESIGN.md, "The icon"): Ivory, the brand, in the light and in the dark alike (maintainer,
# 2026-12-29), the app's and Mail's launcher, and Calendar's and Contacts' own launchers' icons for their windows.
# The page shows them as pictures (`picture/`), the same drawings as the icons, which fill their square.
ICONS = {
    "icon.svg": "linux/packaging/icons/picture/dev.hviid.Cera.svg",
    "icon-night.svg": "linux/packaging/icons/picture/dev.hviid.Cera.svg",
    "icon-calendar.svg": "linux/packaging/icons/picture/dev.hviid.Cera.Calendar.svg",
    "icon-contacts.svg": "linux/packaging/icons/picture/dev.hviid.Cera.Contacts.svg",
}
# Copied as they are: the style, the seal (the page's mark and the tab's icon), the page for language models, and the
# shared link's card (rendered from social-preview.html).
FILES = ("style.css", "seal.svg", "llms.txt", "social-preview.png")


def by_date(releases):
    return sorted(releases, key=lambda release: release.get("published_at") or "", reverse=True)


def newest_with(releases, pattern):
    """The newest release in `releases` (newest first) with an asset whose name matches `pattern`, and that asset's
    address; or (None, None)."""
    for release in releases:
        for asset in release.get("assets", []):
            if re.fullmatch(pattern, asset["name"]):
                return release, asset["browser_download_url"]
    return None, None


def asset_url(release, pattern):
    for asset in (release or {}).get("assets", []):
        if re.fullmatch(pattern, asset["name"]):
            return asset["browser_download_url"]
    return None


def mac_update(release):
    """A release's disk image (its asset) and its update file's fields (the build number and the signature), or
    (None, None) when it carries no disk image with an update file."""
    image = next((asset for asset in release.get("assets", []) if DISK_IMAGE.fullmatch(asset["name"])), None)
    update_url = asset_url(release, re.escape(image["name"] + ".update")) if image else None
    if update_url is None:
        return None, None
    return image, update_fields(update_url)


@functools.cache
def update_fields(url):
    with urllib.request.urlopen(url, timeout=60) as response:
        text = response.read().decode()
    return dict(line.split("=", 1) for line in text.split() if "=" in line)


def newest_mac(releases):
    """The newest release in `releases` (newest first) with a disk image and its update file."""
    return next((release for release in releases if mac_update(release)[1] is not None), None)


def appcast_item(release, channel=None):
    """One update in Sparkle's feed: the build number Sparkle compares, the version it shows, and the disk image
    with its size and signature, which the core checks before installing it."""
    image, update = mac_update(release)
    version = DISK_IMAGE.fullmatch(image["name"]).group(1)
    if update.get("build") != DISK_IMAGE.fullmatch(image["name"]).group(2):
        sys.exit(f"{image['name']}.update is for build {update.get('build')}, not the disk image's")
    when = datetime.fromisoformat(release["published_at"].replace("Z", "+00:00"))
    beta = f"      <sparkle:channel>{html.escape(channel)}</sparkle:channel>\n" if channel else ""
    return f"""    <item>
      <title>Cera {html.escape(shown(release))}</title>
      <pubDate>{email.utils.format_datetime(when)}</pubDate>
      <link>{html.escape(release["html_url"])}</link>
      <sparkle:version>{html.escape(update["build"])}</sparkle:version>
      <sparkle:shortVersionString>{html.escape(version)}</sparkle:shortVersionString>
      <sparkle:minimumSystemVersion>{MINIMUM_MACOS}</sparkle:minimumSystemVersion>
{beta}      <enclosure url="{html.escape(image["browser_download_url"])}" length="{image["size"]}" type="application/octet-stream"
                 sparkle:edSignature="{html.escape(update["signature"])}"/>
    </item>
"""


def appcast(items):
    return f"""<?xml version="1.0" encoding="utf-8"?>
<rss version="2.0" xmlns:sparkle="http://www.andymatuschak.org/xml-namespaces/sparkle">
  <channel>
    <title>Cera</title>
    <link>{PAGE}</link>
{"".join(items)}  </channel>
</rss>
"""


def shown(release):
    """A release's version as a person reads it: 0.1.0 (build 202612281919) for a beta, 0.1.0 for a release."""
    tag = release["tag_name"]
    beta = BUILD_TAG.fullmatch(tag)
    return f"{beta.group(1)} (build {beta.group(2)})" if beta else tag.lstrip("v")


def day(timestamp):
    return datetime.fromisoformat(timestamp.replace("Z", "+00:00")).strftime("%-d %B %Y")


def link(url, text):
    return f'<a href="{html.escape(url)}">{html.escape(text)}</a>' if url else html.escape(text)


def picture_size(path):
    """A PNG's or a WebP's width and height, from its header."""
    data = path.read_bytes()[:40]
    if data[:8] == b"\x89PNG\r\n\x1a\n":
        return struct.unpack(">II", data[16:24])
    if data[:4] == b"RIFF" and data[8:12] == b"WEBP":
        kind = data[12:16]
        if kind == b"VP8X":
            return int.from_bytes(data[24:27], "little") + 1, int.from_bytes(data[27:30], "little") + 1
        if kind == b"VP8L":
            bits = int.from_bytes(data[21:25], "little")
            return (bits & 0x3FFF) + 1, ((bits >> 14) & 0x3FFF) + 1
        if kind == b"VP8 ":
            return (int.from_bytes(data[26:28], "little") & 0x3FFF,
                    int.from_bytes(data[28:30], "little") & 0x3FFF)
    sys.exit(f"{path} is neither a PNG nor a WebP")


def find_shot(name):
    for suffix in (".webp", ".png"):
        path = SITE / "screenshots" / f"{name}{suffix}"
        if path.is_file():
            return path
    return None


class Shots:
    """The page's pictures: each {{shot NAME|ALT}} made a <picture>; one not taken yet leaves its place out, or with
    `placeholders` shows a marked frame in its place."""

    def __init__(self, placeholders):
        self.placeholders = placeholders
        self.used = []
        self.missing = []

    def __call__(self, match):
        name, alt = match.group(1), match.group(2).strip()
        light = find_shot(name)
        if light is None:
            self.missing.append(name)
            if self.placeholders:
                return (f'<span class="placeholder" role="img" aria-label="{html.escape(alt)}">'
                        f'<b>To come: {html.escape(name)}</b>{html.escape(alt)}</span>')
            return "<!-- to come -->"
        dark = find_shot(f"{name}-dark")
        self.used += [path for path in (light, dark) if path]
        width, height = picture_size(light)
        source = (f'<source srcset="screenshots/{dark.name}" media="(prefers-color-scheme: dark)">' if dark else "")
        return (f'<picture>{source}<img src="screenshots/{light.name}" alt="{html.escape(alt)}" width="{width}" '
                f'height="{height}" loading="lazy" decoding="async"></picture>')


def command(text):
    """A command to copy, in the page's command block (the page's script adds a Copy button)."""
    return f'<pre class="command"><code>{html.escape(text)}</code></pre>'


def when(release, kind, dot):
    """A channel's heading: its dot, its kind, the version and day, and a link to the release's notes and files."""
    return (f'<p class="when"><span class="dot {dot}" aria-hidden="true"></span>{kind} '
            f'{html.escape(shown(release))}, {html.escape(day(release["published_at"]))} · '
            f'{link(release["html_url"], "notes and files")}</p>')


TARBALL_STEPS = """mkdir -p ~/.local/opt ~/.local/share/applications
tar -xzf cera-*-x86_64.tar.gz -C ~/.local/opt
cp -r ~/.local/opt/cera/share/icons ~/.local/share/
for entry in ~/.local/opt/cera/share/applications/*.desktop; do
  sed "s|^Exec=cera|Exec=$HOME/.local/opt/cera/bin/cera|" "$entry" \\
    > ~/.local/share/applications/"$(basename "$entry")"
done"""


def channel(release, tarball, cask, kind, dot):
    """One channel of Linux's card: Homebrew first, then the tarball and the Flatpak of the same build."""
    flatpak = asset_url(release, FLATPAK)
    flatpak_name = flatpak.rsplit("/", 1)[-1] if flatpak else None
    text = (when(release, kind, dot)
            + '<p>With <a href="https://brew.sh">Homebrew</a>, which keeps it up to date:</p>'
            + command(f"brew trust --tap jakobhviid/tap\nbrew install --cask jakobhviid/tap/{cask}"))
    if flatpak:
        text += (f'<p>Or {link(flatpak, "the Flatpak")}, with GNOME’s runtime from Flathub; GNOME’s search shows '
                 'Cera once it is turned on in Settings, Search:</p>'
                 + command(f"flatpak install --user ./{flatpak_name}"))
    text += (f'<details><summary>Or {"the tarball" if flatpak else "without Homebrew"}</summary><p>'
             f'{link(tarball, "The tarball")} unpacks anywhere, here into <code>~/.local/opt</code>, with the app '
             'grid’s entries for Mail, Calendar and Contacts and their icons, which its notifications need:</p>'
             + command(TARBALL_STEPS) + '</details>')
    return text


def main(args):
    placeholders = "--placeholders" in args
    args = [arg for arg in args if arg != "--placeholders"]
    if len(args) != 2:
        sys.exit(__doc__)
    releases_file, output = args
    every = [release for release in json.loads(Path(releases_file).read_text()) if not release.get("draft")]
    stable_releases = by_date([release for release in every if not release.get("prerelease")])
    beta_releases = by_date([release for release in every if release.get("prerelease")])
    stable, stable_tarball = newest_with(stable_releases, TARBALL)
    beta, beta_tarball = newest_with(beta_releases, TARBALL)
    if beta and stable and (beta.get("published_at") or "") <= (stable.get("published_at") or ""):
        beta = beta_tarball = None
    if stable is None and beta is None:
        sys.exit(f"no published release in {releases_file} carries {TARBALL}")

    if stable:
        linux_card = '<div class="channel stable">' + channel(stable, stable_tarball, "cera", "Stable", "stable") + '</div>'
        if beta:
            linux_card += '<div class="channel beta">' + channel(beta, beta_tarball, "cera@beta", "Beta", "beta") + '</div>'
        else:
            linux_card += ('<div class="channel beta"><p class="when"><span class="dot beta" aria-hidden="true"></span>'
                           'Beta</p><p>No beta is ahead of the stable release: the beta channel follows stable until '
                           'the next beta.</p>' + command("brew install --cask jakobhviid/tap/cera@beta") + '</div>')
    else:
        # Before the first stable release the beta is what there is: offered first, the stable channel's state after.
        linux_card = ('<div class="channel beta">' + channel(beta, beta_tarball, "cera@beta", "Beta", "beta") + '</div>'
                      '<div class="channel stable"><p class="when"><span class="dot soon" aria-hidden="true"></span>'
                      'Stable</p><p>No stable release yet: Cera is in early betas, for trying out. The first stable '
                      'release comes when they are ready for daily use.</p></div>')

    current = stable or beta
    kind = "Stable" if stable else "Beta"
    version_line = (f'{kind} {html.escape(shown(current))}, released {html.escape(day(current["published_at"]))}: '
                    f'{link(current["html_url"], "what is new")}.')
    values = {"page": PAGE, "repository": REPOSITORY, "releases_url": f"{REPOSITORY}/releases", "linux": linux_card,
              "version_line": version_line}
    page = (SITE / "index.html").read_text()
    shots = Shots(placeholders)
    page = re.sub(r"\{\{shot ([a-z0-9-]+)\|([^}]*)\}\}", shots, page)
    # A published page shows no empty frame: a picture's place, and the frame around it, wait for the picture.
    page = re.sub(r'<figure class="[^"]*"><!-- to come -->\s*<figcaption>[^<]*</figcaption></figure>\n?\s*', "", page)
    page = re.sub(r'<div class="[^"]*shot[^"]*"><!-- to come --></div>\n?\s*', "", page)
    for name, value in values.items():
        page = page.replace("{{" + name + "}}", value)
    left = re.findall(r"\{\{[^}]*\}\}", page) + re.findall(r"<!-- to come -->", page)
    if left:
        sys.exit(f"index.html has places build.py does not fill: {', '.join(sorted(set(left)))}")

    output = Path(output)
    if output.exists():
        shutil.rmtree(output)
    (output / "screenshots").mkdir(parents=True)
    (output / "index.html").write_text(page)
    for name, source in ICONS.items():
        shutil.copy(ROOT / source, output / name)
    for name in FILES:
        shutil.copy(SITE / name, output / name)
    for path in shots.used:
        shutil.copy(path, output / "screenshots" / path.name)
    # A renamed picture or icon would leave a broken image rather than fail, so every local link is checked.
    local = re.findall(r'(?:src|href|srcset)="([^"#:]+)"', page)
    broken = [path for path in local if not (output / path).is_file() and not (output / path).is_dir()]
    if broken:
        sys.exit(f"index.html links files the page does not have: {', '.join(sorted(set(broken)))}")
    # Sparkle's feed: stable's newest Mac release, and a newer beta's on the beta channel.
    mac = newest_mac(stable_releases)
    mac_beta = newest_mac(beta_releases)
    if mac_beta and mac and (mac_beta.get("published_at") or "") <= (mac.get("published_at") or ""):
        mac_beta = None
    items = ([appcast_item(mac)] if mac else []) + ([appcast_item(mac_beta, channel="beta")] if mac_beta else [])
    (output / "appcast.xml").write_text(appcast(items))
    print(f"built the page for Linux {kind.lower()} {shown(current)}"
          + (f", beta {shown(beta)}" if stable and beta else "")
          + f", {len(items)} Mac update(s) in appcast.xml, in {output}")
    if shots.missing:
        print(f"pictures to come ({len(shots.missing)}): {', '.join(shots.missing)}")


if __name__ == "__main__":
    main(sys.argv[1:])
