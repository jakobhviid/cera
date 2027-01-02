---
name: release
description: Use to build or publish a release of Cera, or when the maintainer asks to "make a build", "make a beta", "make a stable release" or "build the tarball" - build once with ci/release.sh build (the gate and Linux's tarball in the toolbox, the Flatpak bundle in a container, one manifest), then publish the same files with ci/release.sh publish BUILD beta|stable (the signed tag, the GitHub release, the Homebrew casks in jakobhviid/homebrew-tap). The naming (a version and a build number, no channel), what each step checks, and the traps. AGENTS.md, "Versioning", has the rules; this is the procedure. Vox Nubis's release skill is the fuller original (the Mac, Sparkle). Covers Sparkle's signature and Cera's Ed25519 key.
---

# Releasing Cera

AGENTS.md, "Versioning", has the rules; ROADMAP.md, "Releases", the approved pattern (Vox Nubis's). Run from the main
checkout on the workstation, with `gh` signed in and the SSH agent holding the signing key. Nothing on GitHub builds a
release.

| The maintainer asks | Command | What it does |
|---|---|---|
| "make a build", "try it in the VM" | `ci/release.sh build [REF] [--vm] [--mac]` | A candidate in `target/builds/VERSION-BUILD/`: Linux's files; with `--mac`, the Mac's disk image too |
| "make a beta" | `ci/release.sh publish BUILD beta` | That build's files as a pre-release, the `cera@beta` cask |
| "make a stable release" | `ci/release.sh publish BUILD stable` | The same files as the release (Latest), both casks, `main` |
| "what is the next version" | `ci/release.sh` | The version from the tags |
| "publish the page", a change to `site/` | `ci/release.sh page [--dry-run]` | The page from the releases, pushed to `gh-pages` |

`BUILD` is a build number, a build's folder name or `latest`; `ci/release.sh builds` lists them.

**An agent publishes only on a grant.** `publish` (not its `--dry-run`) run by an agent first looks under ROADMAP.md's
"## Grants" (in the main checkout) for the maintainer's unspent grant for that one act, `publish-beta` or
`publish-stable` (`tools/agents/grants.sh check publish-beta`), stops with the reason when there is none, and marks
the grant spent when the release is out (`grants.sh spend`). A grant is one line holding the maintainer's words for
this build and channel (docs/design/workflow.md, section 5); an earlier one for another build is not a grant, and
beta's is not stable's. A tag or a GitHub release made by hand asks the same of the orchestrator (the project's
hooks). The maintainer at their own shell needs none.

**`build [REF] [--version X.Y.Z] [--vm] [--mac] [--no-gate]`** (default `develop`): a clean worktree of the commit
(`~/.cache/cera-release/cera`), the version from `ci/version.sh` there (or `--version`; the first release has no tag
to count from and needs it), the build number `date -u +%Y%m%d%H%M`, then, each step's log in `logs/`: the gate in
the toolbox `cera`; the AppStream `<releases>` written into the worktree; `linux/packaging/cera-tarball.sh`, which
holds `bin/cera --version` to "Cera VERSION (build BUILD)", every library to the toolbox's and the window's links to the
launcher's list (libvpx built in at a pinned commit, which needs `nasm` in the toolbox); the libraries check
(`ci/libraries-check.sh`, `logs/libraries.log`): the window's libraries looked up by the loader in podman containers
of a current Fedora and of Bazzite with the launcher's base installed, a library not found failing the build with its
name; the Flatpak bundle
from the same worktree (`linux/flatpak/source-archive.sh` in the toolbox vendors the crates and writes the version
in, then `linux/flatpak/build.sh --from` runs `flatpak-builder` in the podman image `localhost/cera-flatpak-builder`,
the manifest holding `cera --version` to the same line; `logs/flatpak.log`); `SHA256SUMS` of every file; `manifest.json`,
which `publish` uploads every file of. The Rust caches stay in `target/release-cache` (the first build takes long: the SDK twice, the gate's
debug build and the release build), the Flatpak's runtime, SDK and downloads in `~/.cache/cera-flatpak`
(`CERA_FLATPAK_HOME`; the first build fetches GNOME 51's SDK from Flathub). `--vm` unpacks it into tester's `~/.local/opt/cera` in the GNOME lab VM (also
`ci/release.sh vm [BUILD]`); run it there with `lab/gnome-vm/run-in-session.sh -d /home/tester/.local/opt/cera/bin/cera`.

**The Mac's part is opt-in: only `build --mac` makes it** (`--no-mac` is the default, kept as a no-op for old habits). The Mac
app is not released yet (the maintainer's word; `--mac` goes away then, the Mac part the default again), so a build without
`--mac` is exactly the Linux files, as before 8E, and takes no time on the maintainer's laptop. With `--mac` it runs beside those from the start (`logs/mac.log`): the worktree is copied to a checkout of its own on
the build Mac (`Developer/Private/cera-release`, `CERA_MAC_CHECKOUT`; never the everyday one), the signing team
(`mac/Config/Local.xcconfig`) and the App Store Connect key's IDs (`mac/.env.local`) are copied there on the Mac from a
checkout that has them, never through the workstation, and `ci/mac.sh release VERSION BUILD` runs `mac/release.sh` in a
Terminal window of the maintainer's session (signing reaches the login keychain only there; Terminal's profile closes
the window when the script ends clean, and `release.command` always does). After the build the release checkout keeps only the disk image (`mac/release.sh` deletes and unregisters its apps at its end, whatever the end; `ci/mac.sh trim` deletes the rest of `mac/build.noindex`). It builds the core's Rust in release, the
four bundles, signs inside out with Developer ID and the hardened runtime, checks the tree (identifiers, version,
arm64, the core linking `cera-bridge`, section 6's entitlements, the core's profile granting its Keychain group and
notifications: `mac/release-profile.py verify`), notarises and staples the tree, then the disk image, and asks
Gatekeeper about both; `build` copies `cera-VERSION-BUILD-arm64.dmg` back, holds its sha256 to the Mac's, and puts it in
`SHA256SUMS` and the manifest, whose `mac` holds the state (`built`, `skipped: why`, `failed: why`), the toolchain and
the signing lines. **The Mac may be away:** with no `MAC_HOST` (`ci/.env.local`) or no answer, a `--mac` build is
Linux's alone and says in capitals that the Mac's part was skipped; a Mac build that fails says so, with `logs/mac.log`
and `logs/mac-release.log`. Neither fails the Linux build. A build made with `--mac` has `mac` in its manifest, and a disk image if the Mac part was
built. **`publish` refuses a build whose manifest holds the disk image unless it is given `--mac` too** (and refuses
`--mac` for a build with none), since the Mac app is not released yet: until the maintainer says so, publish a build made
without `--mac`. **With `--mac`, `publish` also writes the casks' Mac part** (11B; `ci/cask.py --mac-sha256`: `on_macos`
at the build's version, the disk image's URL and sha256, `app "Cera Mail.app"`, `uninstall quit:` the four bundle IDs,
`zap`) and the release's text offers the image. **Without `--mac`, the tap's cask keeps its Mac part as it stands**
(`--keep-mac-of`), each part with a version of its own, so a Linux-only publish never takes the Mac's away. The Mac part
has `auto_updates true` (`SPARKLE` in `ci/cask.py`): Sparkle updates the app, and `brew upgrade` leaves it. **With
`--mac`, `publish` also signs the disk image for Sparkle** ("Sparkle's key", below) and attaches
`cera-VERSION-BUILD-arm64.dmg.update` beside it, and the page it publishes carries `appcast.xml` with the release's
item (a beta's on Sparkle's `beta` channel); a dry run signs too and prints the item it would publish. The core's Developer ID profile: `mac/release-profile.py check` shows what the team has,
`make` registers the App ID (App Groups, communication and time-sensitive notifications) and makes the profile; a
release fetches the active one by itself when none is saved or the saved one has expired. A capability turned on after a
profile was made needs a new profile (delete the old in the developer portal, `make`).

**Before beta:** the build on the GNOME VM: it starts, About says its version, the icon shows, an account opens or
the sign-in page shows. The Flatpak too, when the package touched it: `flatpak install --user` the bundle as tester
(the `lab-desktop-vm` skill, "The Flatpak"), then uninstall it. The released app is `dev.hviid.Cera` with its own folder (`~/.local/share/cera`) and keyring
entries, apart from the debug build's (`dev.hviid.Cera.Dev`, `cera-dev-build`), so it starts with no account.

**`publish BUILD beta [--notes FILE] [--dry-run]`** holds each file to the manifest, checks the commit is on
`origin/develop`, tags it `vVERSION-build.BUILD` (signed) and pushes the tag, makes the release as a draft titled
"Cera VERSION (build BUILD)" with the files and the notes (`--notes FILE`, else the commit subjects since the last
tag), holds the uploaded files' digests to the build's, publishes it as a pre-release (never Latest), and writes
`Casks/cera@beta.rb` in a clone of the tap (`ci/cask.py`, the tap's README made again by its `scripts/gen-readme.py`),
committed to its `main` as "cera@beta VERSION (build BUILD)" and pushed over SSH.

**`publish BUILD stable`** does the same with the tag `vVERSION`, the title "Cera VERSION", Latest, the notes the
maintainer approved in `docs/releases/VERSION.md` (none, and it stops; the `release-notes` skill writes them), both casks, and moves `main` forward to the
commit. Before stable: time on beta without a blocking report, notes the maintainer approved, `docs/parity.md` read.

**`page [--dry-run]`**, and the last step of every publish: `site/build.py` builds the page (`jakob.hviid.phd/cera`,
DESIGN.md, "The website") from the releases as GitHub has them, with this checkout's `site/`, and the result replaces
the `gh-pages` branch's files, committed and pushed (GitHub Pages serves the branch). A failed page does not undo a
publish: it says so, and `page` runs it again. `--dry-run` shows what would change on `gh-pages`. To look at it
first: `site/build-latest.sh [--placeholders] OUT` and open `OUT/index.html`.

## The names

| What | Beta | Stable |
|---|---|---|
| The app (About, `--version`) | 0.1.0 (build 202612261800) | the same |
| The files | `cera-0.1.0-202612261800-x86_64.tar.gz`, `cera-0.1.0-202612261800-x86_64.flatpak`, `cera-0.1.0-202612261800-arm64.dmg`, `SHA256SUMS` | the same files |
| The tag | `v0.1.0-build.202612261800` | `v0.1.0`, the same commit |
| The release | "Cera 0.1.0 (build 202612261800)", a pre-release | "Cera 0.1.0", Latest |
| The casks | `cera@beta`: `version "0.1.0,202612261800"` | both |
| The appcast item | `sparkle:version` 202612261800, `shortVersionString` 0.1.0, channel `beta` | the same, no channel |

**The Mac, before beta:** the disk image installed on a test VM (the `mac-test-vm` skill, "A release from its disk
image"): signed in once, the core's request count watched, Quit Cera, Open at Login off.

## Sparkle's key

Cera's own Ed25519 key, apart from Vox Nubis's and Verso's, kept as Vox Nubis keeps its own: the private half at
`~/.config/cera-release/sparkle-ed25519.pem` on the maintainer's workstation (mode 600, its folder 700; another place
by `CERA_SPARKLE_KEY`), never in a repository, never printed, never copied to the build Mac; the public half beside it
(`sparkle-ed25519.pub.b64`) and in `mac/Config/Base.xcconfig` (`CERA_UPDATE_KEY`), which every build carries as
`SUPublicEDKey`. It was made with `openssl genpkey -algorithm ed25519` (2026-12-31, 11A), and the public half drawn from
it with `openssl pkey -pubout -outform DER | tail -c 32 | base64`. **Back it up as the signing certificates are** (the maintainer has, 2026-12-31): a
lost key leaves every installed copy unable to trust an update, and a new key reaches only copies installed after it.
`ci/sign-mac-update.sh DMG KEY` signs by hand (an OpenSSL 3: macOS's LibreSSL lacks `-rawin`).

## The tap

`jakobhviid/homebrew-tap`, pushed from here with the maintainer's SSH key. Cera's own deploy key is on the tap
(`cera-release`, read-write), its private half the repository's `TAP_DEPLOY_KEY` secret, as each project of the
maintainer's has, for a workflow that might one day push the tap; nothing uses it yet. The tap's own checks (its
workflows: the README's list, `brew audit` and style on a changed cask) run on its push: look at them after a
publish (`gh run list -R jakobhviid/homebrew-tap --limit 3`).

## Traps

- **A build lives in the checkout that ran `build`:** `target/builds/` of that checkout, not the main one's. An agent
  that builds in its own worktree leaves the build there; `publish` from the main checkout finds nothing until the
  build's folder is copied into its `target/builds/` unchanged (`cp -a --reflink=auto`; the manifest holds every
  file's digest, so a copy is checked like the original). 3.0.0's beta, 2027-01-02.
- **`build --vm` needs `EREBUS_DIR`:** it defaults to a folder beside the checkout, which a worktree lacks; set it to
  the main checkout's sibling (`EREBUS_DIR=$HOME/developer/Private/erebus`) or the VM step says
  `no lib/erebus.sh in EREBUS_DIR` and skips.
- **An agent's build is killed by a tool's limit:** a build takes about 40 minutes; an agent starts it detached
  (`setsid nohup ci/release.sh build ... > LOG 2>&1 < /dev/null &`) and waits on it in commands of a few minutes each,
  never as one foreground command or a background one whose turn ends (3.0.0's first build was killed at 30 minutes).
- **The signing key:** tags are signed with the SSH agent's key. An empty agent stops `publish`: ask the maintainer to
  load it (`just auth`), never tag unsigned.
- **The repository must be public** for Homebrew to fetch a release's files anonymously.
- **A version tagged on another commit** stops `build` (`--version` chooses another); a stable version already
  released stops `publish`.
- **OpenSSL is built in** on Linux (ARCHITECTURE.md, "Linux", "SQLCipher's OpenSSL"), so a fix to OpenSSL reaches
  Cera with a build, not from the distribution: before a build, `cargo update -p openssl-src --dry-run` shows whether
  a newer OpenSSL is out; take it on develop with its own commit (`fix(build): OpenSSL X.Y.Z`), and the gate, before
  building. The tarball's script stops a window that needs the system's `libssl` or `libcrypto`, or exports OpenSSL's
  symbols.
- **A library the window links that a system lacks** kills it before it can say anything (3.0: `libvpx.so.9`, which
  Bazzite 45 has not; D-0163). The window links the desktop's base alone (ARCHITECTURE.md, "Linux", "Only the
  desktop's base is linked"); the tarball's script stops a link the launcher does not name, and the libraries step
  stops one a current Fedora or Bazzite lacks. Never answer either by adding the library to the launcher's list
  unless every desktop that runs Cera has it: build it in, or load it when it is used. The first check pulls
  Bazzite's image (several GB) and installs the base into it once (`localhost/cera-libraries-*`); `ci/libraries-check.sh
  TARBALL` runs it alone.
- **One crate from two sources:** `cargo vendor` (the Flatpak's sources) refuses a crate at one version from two
  sources, which a build accepts, so 2.5.0's first build failed at the Flatpak after a green gate (Meet's core asked
  crates.io for `email_address`, the SDK Proton's fork). A `[patch]` in the workspace's Cargo.toml sends every
  reference to one source; `tools/lock-sources-check.py`, in the gate, catches it before a build.
- **`/tmp` on the workstation is RAM:** `ci/release.sh` keeps its temporary files in `target/release-tmp`.
- **Desktop search from the cask:** GNOME Shell reads search providers only from `XDG_DATA_DIRS`. The cask puts the
  provider's `.ini` in `$(brew --prefix)/share/cera/gnome-shell/search-providers` and writes
  `~/.config/environment.d/60-cera.conf` adding that folder (a `write_file` step before install, an `artifact` into
  the home folder, so uninstalling removes it); it works from the next login, which the caveats say. Never Homebrew's
  whole `share`: every formula's desktop entries would join the app grid. Testing a cask from a file needs a tap
  (`brew tap-new --no-git`, `brew trust --tap`); run `brew uninstall` with `HOMEBREW_NO_AUTOREMOVE=1`, or it removes
  the workstation's orphaned formulae.
- **The Flatpak's download** of libspelling from download.gnome.org can time out; `flatpak-builder` keeps what it
  fetched in `~/.cache/cera-flatpak/state/downloads`, so a retry or a copy of Vox Nubis's
  (`~/.cache/vox-nubis-flatpak/state/downloads`) gets past it.
- **The icons** are drawn by `linux/packaging/icons/draw.py`; the tarball installs `dev.hviid.Cera.svg` and
  `dev.hviid.Cera-symbolic.svg` alone (the other looks are for the App Icon setting, not built). `picture/` (the icon cut to its bounds) is for pictures
  of it, the website's and the card's, never installed.
