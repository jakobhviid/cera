#!/usr/bin/env bash
# Cera's releases (AGENTS.md, "Versioning"; the `release` skill): a build is made once, here, from a clean worktree of
# a commit, and the same files are published to beta and later to stable. Nothing on GitHub builds a release.
#
#   ci/release.sh                              the next version (ci/version.sh)
#   ci/release.sh build [REF] [--version X.Y.Z] [--no-gate] [--mac] [--vm]
#                                              a candidate in target/builds/VERSION-BUILD/ (REF: develop)
#   ci/release.sh builds                       the builds made here
#   ci/release.sh vm [BUILD]                   a build's tarball unpacked as tester would, in the GNOME lab VM
#   ci/release.sh publish BUILD beta|stable [--notes FILE] [--mac] [--dry-run]
#                                              a build's files on a channel: the tag, the GitHub release, the cask
#   ci/release.sh page [--dry-run]           the page (site/, jakob.hviid.phd/cera) built from the releases on GitHub
#                                              and pushed to the gh-pages branch, which GitHub Pages serves
#
# BUILD is a build number (202612261800), a build's folder name (0.1.0-202612261800) or `latest`.
#
# A build: a clean worktree of REF in ~/.cache/cera-release/cera; the version from ci/version.sh there (or --version);
# the build number the UTC time to the minute; the gate (clippy twice and the tests) in the toolbox `cera`; the
# AppStream <releases> written into the worktree; the tarball (linux/packaging/cera-tarball.sh), which holds
# `bin/cera --version` to "Cera VERSION (build BUILD)"; its window's libraries looked up in a current Fedora and in
# Bazzite (ci/libraries-check.sh, podman), a library either lacks failing the build with its name; the Flatpak bundle from the same tree, version and build
# number (linux/flatpak/source-archive.sh in the toolbox, then linux/flatpak/build.sh --from in a podman container,
# whose manifest holds `cera --version` to the same line); SHA256SUMS; and manifest.json (the commit, the version, the
# build number, whether the gate ran, the toolchain, each file's sha256 and size). The Rust caches are kept in
# target/release-cache and the Flatpak's runtime, SDK and state in ~/.cache/cera-flatpak (CERA_FLATPAK_HOME), so a
# build after another takes minutes.
#
# With --mac, and only then (the Mac app is not released yet, so a build is the Linux files alone and takes no
# time on the maintainer's laptop), the Mac's disk image is made beside the others, on the build Mac: the worktree is
# copied to a checkout of its own there (CERA_MAC_CHECKOUT, default Developer/Private/cera-release, never the everyday
# one), mac/release.sh runs in a Terminal window of the maintainer's session (`ci/mac.sh release`: Developer ID,
# notarised, stapled), and cera-VERSION-BUILD-arm64.dmg is copied back with its sha256 held to the Mac's, into the build
# and its manifest. The Mac may be away: with no MAC_HOST (ci/.env.local) or no answer the build is the Linux files
# alone and says the Mac's part was skipped, and a Mac build that fails says so and keeps its log (logs/mac.log);
# neither fails the Linux build. The manifest's "mac" says which, and is there only for a build made with --mac.
# --no-mac is the default, kept as a no-op. `publish` refuses a build that holds a disk image unless it is given --mac
# too, and with --mac writes the casks' Mac part at the build's version (`ci/cask.py --mac-sha256`); without it a cask
# the tap holds with a Mac part keeps that part as it stands (`--keep-mac-of`), so a Linux-only release never takes the
# Mac's away. With --mac, `publish` also signs the disk image for Sparkle here (ci/sign-mac-update.sh, with Cera's
# own key: CERA_SPARKLE_KEY, default ~/.config/cera-release/sparkle-ed25519.pem, never in the repository) and attaches
# the update file, DMG.update, beside it; the page's appcast.xml is made from the two (site/build.py), so the feed
# offers the build on its channel once the page is published. A dry run signs it too and prints the feed's item.
#
# Publishing a beta holds each file to the manifest; tags the commit `vVERSION-build.BUILD` (signed by the SSH agent's
# key; the commit must be on origin/develop) and pushes the tag; makes the release as a draft titled
# "Cera VERSION (build BUILD)" with the files and the notes (--notes FILE, else the commit subjects since the last
# published tag); holds the uploaded files' sha256 to the build's; publishes it as a pre-release (never Latest); and
# writes `cera@beta` in a clone of the tap (ci/cask.py), committed to its main as "cera@beta VERSION (build BUILD)" and
# pushed. Stable does the same with the tag `vVERSION`, the title "Cera VERSION", Latest, the notes in
# docs/releases/VERSION.md (or --notes), both casks, and moves main forward to the commit. Both end with the page
# (`page`), built from the releases as GitHub now has them, so it offers the release just published. --dry-run says
# what would change and changes nothing outside the checkout. Adapted from Vox Nubis's (THIRD-PARTY-NOTICES.md).
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
repository=jakobhviid/cera
tap_url=${CERA_TAP_URL:-git@github.com:jakobhviid/homebrew-tap.git}
worktree=${CERA_RELEASE_WORKTREE:-$HOME/.cache/cera-release/cera}
builds=$root/target/builds
cache=$root/target/release-cache
# The toolbox's environment for a build: the cargo linker this machine's config names is not in the toolbox.
toolbox_env='export NO_COLOR=1 CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc CC_x86_64_unknown_linux_gnu=cc'
toolbox_env+=' CXX_x86_64_unknown_linux_gnu=c++ AR_x86_64_unknown_linux_gnu=ar'
export TMPDIR=$root/target/release-tmp
mkdir -p "$TMPDIR"

die() { echo "ci/release.sh: $*" >&2; exit 1; }
step() { printf '\n== %s\n' "$*"; }
in_toolbox() { toolbox run -c cera bash -c "$toolbox_env; $1" </dev/null; }

# A build's folder from BUILD: its number, its folder's name, or `latest`.
build_dir() {
  local wanted=${1:?a build: its number, its folder name, or latest} found
  if [ "$wanted" = latest ]; then
    found=$(find "$builds" -mindepth 1 -maxdepth 1 -type d -printf '%f\n' 2>/dev/null | sort -t- -k2 | tail -n 1)
  elif [ -d "$builds/$wanted" ]; then
    found=$wanted
  else
    found=$(find "$builds" -mindepth 1 -maxdepth 1 -type d -name "*-$wanted" -printf '%f\n' 2>/dev/null | head -n 1)
  fi
  [ -n "${found:-}" ] && [ -f "$builds/$found/manifest.json" ] || die "no build $wanted in $builds (ci/release.sh builds)"
  echo "$builds/$found"
}

manifest() { python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))[sys.argv[2]])' "$1/manifest.json" "$2"; }

# The Mac's settings, from ci/.env.local: MAC_HOST and MAC_SSH_OPTIONS, and the build's own checkout there.
mac_environment() {
  if [ -z "${MAC_HOST:-}" ] && [ -f "$root/ci/.env.local" ]; then
    set -a
    # shellcheck source=/dev/null
    . "$root/ci/.env.local"
    set +a
  fi
  [ -n "${MAC_HOST:-}" ] || return 1
  export MAC_HOST MAC_SSH_OPTIONS="${MAC_SSH_OPTIONS:-}" MAC_CHECKOUT=${CERA_MAC_CHECKOUT:-Developer/Private/cera-release}
}

# The Mac's disk image of the worktree WORK as VERSION and BUILD, into OUT (run in the background by `build`; its output
# is logs/mac.log, and OUT/logs/mac.status says built, "skipped: why" or "failed: why"; it exits 0 unless it failed).
# The worktree is copied to the build's own checkout on the Mac, the signing team and the API key's IDs are copied
# there on the Mac from a checkout that has them (Verso's: the mac-dev skill; never through here), mac/release.sh runs in
# a Terminal window (ci/mac.sh release), and the disk image is copied back with its sha256 held to the Mac's.
mac_disk_image() {
  local work=$1 version=$2 build=$3 out=$4 image there here
  image=cera-$version-$build-arm64.dmg
  mac_environment || { echo "skipped: MAC_HOST is not set (ci/.env.local)" > "$out/logs/mac.status"; return 0; }
  "$root/ci/mac.sh" reach || { echo "skipped: the Mac does not answer (asleep or away)" > "$out/logs/mac.status"; return 0; }
  # Each step checks itself: `set -e` does not hold inside a list that is tested.
  if (
    echo "The Mac's checkout: $MAC_CHECKOUT"
    MAC_SYNC_SOURCE=$work "$root/ci/mac.sh" sync || exit 1
    "$root/ci/mac.sh" sh 'mkdir -p mac/Config
      for there in cera verso; do
        [ -f mac/.env.local ] || { [ ! -f ~/Developer/Private/$there/mac/.env.local ] || cp ~/Developer/Private/$there/mac/.env.local mac/.env.local; }
        [ -f mac/Config/Local.xcconfig ] || { [ ! -f ~/Developer/Private/$there/mac/Config/Local.xcconfig ] ||
          cp ~/Developer/Private/$there/mac/Config/Local.xcconfig mac/Config/Local.xcconfig; }
      done
      [ -f mac/.env.local ] && [ -f mac/Config/Local.xcconfig ]' || { echo "the build Mac has no signing settings to copy (the mac-dev skill)"; exit 1; }
    "$root/ci/mac.sh" sh 'echo "macOS $(sw_vers -productVersion)"; DEVELOPER_DIR=/Applications/Xcode.app/Contents/Developer xcodebuild -version | head -n 1
      PATH="$(brew --prefix rustup 2>/dev/null)/bin:$PATH" rustc --version' > "$out/logs/mac-toolchain.txt" || exit 1
    status=0
    MAC_RUN_MINUTES=${MAC_RUN_MINUTES:-90} "$root/ci/mac.sh" release "$version" "$build" || status=$?
    if "$root/ci/mac.sh" get mac/build/release.log "$TMPDIR" >/dev/null; then mv "$TMPDIR/release.log" "$out/logs/mac-release.log"; fi
    [ "$status" = 0 ] || { echo "mac/release.sh ended with $status"; exit 1; }
    "$root/ci/mac.sh" get "mac/build/release/$image" "$out" >/dev/null || exit 1
    there=$("$root/ci/mac.sh" sh "shasum -a 256 mac/build/release/$image" | cut -d' ' -f1) || exit 1
    here=$(sha256sum "$out/$image" | cut -d' ' -f1)
    [ "$there" = "$here" ] || { echo "the disk image copied back is not the Mac's ($here, there $there)"; exit 1; }
    grep -q 'built .* (signed and notarised)$' "$out/logs/mac-release.log" || { echo "the Mac's log does not say signed and notarised"; exit 1; }
    echo "$here  $image" > "$out/$image.sha256"
    echo "$image, signed and notarised: $here"
  ); then
    echo built > "$out/logs/mac.status"
  else
    echo "failed: see logs/mac.log" > "$out/logs/mac.status"
    rm -f "$out/$image"
  fi
  # The release's checkout keeps only the disk image: its app trees are unregistered and deleted (logs are copied).
  "$root/ci/mac.sh" trim >> "$out/logs/mac.log" 2>&1 || echo "the Mac's checkout was not trimmed (ci/mac.sh trim)" >> "$out/logs/mac.log"
  return 0
}

cmd_build() {
  local ref=develop version="" gate=1 vm=0 mac=0
  while [ $# -gt 0 ]; do
    case $1 in
      --version) version=${2:?}; shift 2 ;;
      --no-gate) gate=0; shift ;;
      --mac) mac=1; shift ;;
      --no-mac) mac=0; shift ;;
      --vm) vm=1; shift ;;
      -*) die "build: unknown option $1" ;;
      *) ref=$1; shift ;;
    esac
  done
  local commit started
  commit=$(git rev-parse --verify "$ref^{commit}") || die "no commit $ref"
  started=$(date +%s)
  step "worktree of $ref ($commit)"
  if [ -d "$worktree/.git" ] || [ -f "$worktree/.git" ]; then
    git -C "$worktree" checkout --quiet --detach --force "$commit"
    git -C "$worktree" clean --quiet -fdx
  else
    mkdir -p "$(dirname "$worktree")"
    git worktree prune
    git worktree add --quiet --detach --force "$worktree" "$commit"
  fi
  [ -n "$version" ] || version=$(cd "$worktree" && ci/version.sh)
  echo "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$' || die "the version $version is not X.Y.Z"
  local tagged
  if tagged=$(git rev-parse --verify --quiet "refs/tags/v$version^{commit}") && [ "$tagged" != "$commit" ]; then
    die "v$version is tagged on another commit ($tagged); choose another with --version"
  fi
  local build out
  build=$(date -u +%Y%m%d%H%M)
  out=$builds/$version-$build
  mkdir -p "$out/logs"
  echo "Cera $version (build $build) from $commit into $out"

  # With --mac, the Mac's part runs beside the Linux steps, from the start; it never fails the build (see the header).
  mac_pid=""
  if [ "$mac" = 1 ]; then
    trap '[ -z "${mac_pid:-}" ] || kill "$mac_pid" 2>/dev/null || true' EXIT
    mac_disk_image "$worktree" "$version" "$build" "$out" > "$out/logs/mac.log" 2>&1 &
    mac_pid=$!
    echo "the Mac's disk image, beside the others: logs/mac.log"
  fi

  if [ "$gate" = 1 ]; then
    step "gate"
    # Under the machine's one gate lock (tools/agents/gate.sh), with six test threads at most: the toolbox allows 2048
    # tasks a process, and the core tests at fourteen threads beside other builds run out of them (EAGAIN).
    local lock=${CERA_GATE_LOCK:-${CERA_AGENTS_STATE:-$HOME/.local/state/cera-agents}/gate.lock}
    mkdir -p "$(dirname "$lock")"
    exec 8>"$lock"
    flock 8
    in_toolbox "cd '$worktree' && export CARGO_TARGET_DIR='$cache/gate' RUST_TEST_THREADS=6 &&
      cargo clippy --workspace --all-targets -- -D warnings && cargo clippy --workspace -- -D warnings &&
      cargo test --workspace" > "$out/logs/gate.log" 2>&1 || { flock -u 8; die "the gate failed: $out/logs/gate.log"; }
    flock -u 8
    grep -E '^test result' "$out/logs/gate.log" | awk '{p+=$4; f+=$6} END {print p " tests passed, " f " failed"}'
  fi

  step "tarball"
  # The AppStream <releases>: this build's version, today.
  python3 -I - "$worktree/linux/packaging/dev.hviid.Cera.metainfo.xml" "$version" "$(date -u +%Y-%m-%d)" <<'PY'
import sys
path, version, date = sys.argv[1:4]
text = open(path, encoding="utf-8").read()
releases = f'<releases>\n    <release version="{version}" date="{date}"/>\n  </releases>'
if "<releases/>" not in text:
    sys.exit("the metainfo has no <releases/> to fill")
open(path, "w", encoding="utf-8").write(text.replace("<releases/>", releases))
PY
  in_toolbox "cd '$worktree' && CERA_VERSION='$version' CERA_BUILD='$build' CERA_TARGET_ROOT='$cache/release' \
    linux/packaging/cera-tarball.sh '$out/stage'" > "$out/logs/tarball.log" 2>&1 ||
    die "the tarball failed: $out/logs/tarball.log"
  local tarball=cera-$version-$build-x86_64.tar.gz
  mv "$out/stage/cera-x86_64.tar.gz" "$out/$tarball"
  rm -rf "$out/stage"

  step "libraries"
  # The window's libraries looked up in a current Fedora and in Bazzite, with the desktop's base the launcher names
  # installed (ci/libraries-check.sh): a library either lacks stops the build with its name (D-0163).
  "$root/ci/libraries-check.sh" "$out/$tarball" > "$out/logs/libraries.log" 2>&1 ||
    { grep -E '^NOT FOUND|^libraries-check' "$out/logs/libraries.log" >&2; die "the window needs a library a current Fedora or Bazzite lacks: $out/logs/libraries.log"; }
  grep -E '^every library found' "$out/logs/libraries.log"

  step "flatpak"
  # The source from the same worktree, with its <releases>, vendored in the toolbox (cargo); then built in a container,
  # as the host has no flatpak-builder.
  in_toolbox "cd '$worktree' && CERA_VERSION='$version' CERA_BUILD='$build' \
    CERA_METAINFO='$worktree/linux/packaging/dev.hviid.Cera.metainfo.xml' linux/flatpak/source-archive.sh '$out/flatpak-source'" \
    > "$out/logs/flatpak.log" 2>&1 || die "the Flatpak's source failed: $out/logs/flatpak.log"
  (cd "$worktree" && linux/flatpak/build.sh --from "$out/flatpak-source" "$out/stage") >> "$out/logs/flatpak.log" 2>&1 ||
    die "the Flatpak failed: $out/logs/flatpak.log"
  local bundle=cera-$version-$build-x86_64.flatpak
  mv "$out/stage/cera-x86_64.flatpak" "$out/$bundle"
  rm -rf "$out/stage" "$out/flatpak-source"
  local dmg=cera-$version-$build-arm64.dmg mac_state=""
  if [ "$mac" = 1 ]; then
    step "the Mac's part"
    if [ -n "$mac_pid" ]; then
      wait "$mac_pid" || true
      mac_pid=""
    fi
    mac_state=$(cat "$out/logs/mac.status" 2>/dev/null || echo "failed: no result")
    case $mac_state in
      built) echo "$dmg: $(cut -d' ' -f1 "$out/$dmg.sha256" 2>/dev/null)" ;;
      skipped*) echo "THE MAC'S PART WAS SKIPPED (${mac_state#skipped: }): the build has Linux's files alone" >&2 ;;
      *) echo "THE MAC'S PART FAILED (${mac_state#failed: }): the build has Linux's files alone; logs/mac.log, logs/mac-release.log" >&2 ;;
    esac
    rm -f "$out/$dmg.sha256"
  fi
  if [ "$mac_state" = built ]; then
    (cd "$out" && sha256sum "$tarball" "$bundle" "$dmg" > SHA256SUMS)
  else
    (cd "$out" && sha256sum "$tarball" "$bundle" > SHA256SUMS)
  fi

  step "manifest"
  local rustc
  rustc=$(in_toolbox 'rustc --version' 2>/dev/null | tail -n 1)
  python3 -I - "$out" "$commit" "$version" "$build" "$gate" "$rustc" <<'PY'
import hashlib, json, os, sys
out, commit, version, build, gate, rustc = sys.argv[1:7]
files = {}
for name in sorted(os.listdir(out)):
    path = os.path.join(out, name)
    if os.path.isfile(path) and name != "manifest.json":
        files[name] = {"sha256": hashlib.sha256(open(path, "rb").read()).hexdigest(), "size": os.path.getsize(path)}
# The Mac's part: whether it was made, why not, and what the build Mac's signing and notarisation said (the log's lines).
# Only a build made with --mac has one.
mac = {}
status = os.path.join(out, "logs", "mac.status")
if os.path.isfile(status):
    mac["state"] = open(status).read().strip()
for name, key in (("mac-toolchain.txt", "toolchain"), ("mac-release.log", "signing")):
    path = os.path.join(out, "logs", name)
    if os.path.isfile(path):
        lines = [line.strip() for line in open(path, errors="replace").read().splitlines() if line.strip()]
        if key == "signing":
            lines = [line for line in lines if line.startswith(("notarization of", "built ", "Cera Mail.app ", "the core's profile"))
                     or "source=Notarized" in line or ": accepted" in line]
        mac[key] = lines
manifest = {"commit": commit, "version": version, "build": build, "gate": gate == "1", "rustc": rustc}
if mac:
    manifest["mac"] = mac
manifest["files"] = files
json.dump(manifest, open(os.path.join(out, "manifest.json"), "w"), indent=2)
PY
  echo "Cera $version (build $build): $out ($(( $(date +%s) - started ))s)"
  ls -la "$out" | sed -n '2,$p'
  if [ "$vm" = 1 ]; then
    cmd_vm "$version-$build"
  fi
}

cmd_builds() {
  find "$builds" -mindepth 1 -maxdepth 1 -type d -printf '%f\n' 2>/dev/null | sort -t- -k2 | while read -r name; do
    printf '%s  gate=%s  %s\n' "$name" "$(manifest "$builds/$name" gate 2>/dev/null)" \
      "$(manifest "$builds/$name" commit 2>/dev/null | cut -c1-12)"
  done
}

# The tarball unpacked as tester would, into ~/.local/opt/cera in the GNOME lab VM, its bin/cera asked its version.
cmd_vm() {
  local out tarball
  out=$(build_dir "${1:-latest}")
  tarball=$(find "$out" -maxdepth 1 -name 'cera-*-x86_64.tar.gz' -printf '%p\n' | head -n 1)
  # The lab's helpers find Erebus beside the repository from the script that sources them, here ci/.
  EREBUS_DIR=${EREBUS_DIR:-$(cd "$root/.." && pwd)/erebus}
  # shellcheck source=/dev/null
  . lab/gnome-vm/common.sh
  inc file push --project "$P" "$tarball" "$VM/tmp/cera.tar.gz" </dev/null
  vm runuser -u "$TESTER" -- sh -c 'rm -rf ~/.local/opt/cera && mkdir -p ~/.local/opt && tar -xzf /tmp/cera.tar.gz -C ~/.local/opt && ~/.local/opt/cera/bin/cera --version'
  echo "Run it: lab/gnome-vm/run-in-session.sh -d /home/$TESTER/.local/opt/cera/bin/cera"
}

# The disk image signed for Sparkle: an Ed25519 signature over the whole file and the build number, beside it as
# DMG.update (ci/sign-mac-update.sh). The signature is the same each time, so a stable release made from a beta's build
# carries the beta's update file as it was. From Vox Nubis's.
sparkle_update() {
  local out=$1 dmg=$2 key fresh
  key=${CERA_SPARKLE_KEY:-$HOME/.config/cera-release/sparkle-ed25519.pem}
  [ -f "$key" ] || die "no Sparkle key at $key (CERA_SPARKLE_KEY; the release skill, \"Sparkle's key\")"
  fresh=$TMPDIR/sparkle/$dmg
  rm -rf "$TMPDIR/sparkle"
  mkdir -p "$TMPDIR/sparkle"
  ln -s "$out/$dmg" "$fresh"
  ci/sign-mac-update.sh "$fresh" "$key" >/dev/null
  rm -f "$fresh"
  if [ -f "$out/$dmg.update" ] && ! cmp -s "$out/$dmg.update" "$fresh.update"; then
    die "the build's $dmg.update differs from the signature made now"
  fi
  mv "$fresh.update" "$out/$dmg.update"
  echo "signed for Sparkle: $dmg.update"
}

# Sparkle's feed as the page would have it with this release added (its files read from the build, as they are not on
# GitHub yet), and the release's item in it printed: what a dry run shows in place of publishing the page.
feed_preview() {
  local out=$1 tag=$2 title=$3 channel=$4 dmg=$5 releases=$TMPDIR/releases.json
  gh api "repos/$repository/releases?per_page=30" > "$releases"
  python3 -I - "$releases" "$tag" "$title" "$channel" "$out" "$repository" "$dmg" <<'PY'
import json, sys
from datetime import datetime, timezone
from pathlib import Path
releases_file, tag, title, channel, out, repository, dmg = sys.argv[1:]
releases = [release for release in json.loads(Path(releases_file).read_text()) if release["tag_name"] != tag]
download = f"https://github.com/{repository}/releases/download/{tag}/"
assets = []
for name in [path.name for path in Path(out).iterdir() if path.is_file()]:
    path = Path(out) / name
    url = path.as_uri() if name.endswith(".update") else download + name
    assets.append({"name": name, "size": path.stat().st_size, "browser_download_url": url})
releases.insert(0, {"tag_name": tag, "name": title, "draft": False, "prerelease": channel == "beta",
                    "published_at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
                    "html_url": f"https://github.com/{repository}/releases/tag/{tag}", "assets": assets})
Path(releases_file).write_text(json.dumps(releases))
PY
  python3 -I site/build.py "$releases" "$TMPDIR/site" >/dev/null
  python3 -I - "$TMPDIR/site/appcast.xml" "$tag" "$dmg" <<'PY'
import re, sys
from pathlib import Path
items = re.findall(r"    <item>.*?</item>\n", Path(sys.argv[1]).read_text(), re.S)
mine = [item for item in items if f"/{sys.argv[2]}/{sys.argv[3]}" in item]
if not mine:
    sys.exit("the feed would have no item for the release")
print("Sparkle's feed would offer it as:")
print("".join(mine), end="")
print(f"({len(items)} item(s) in the feed)")
PY
}

cmd_publish() {
  local wanted=${1:?publish BUILD beta|stable} channel=${2:?publish BUILD beta|stable} notes="" dry=0 mac=0
  shift 2
  while [ $# -gt 0 ]; do
    case $1 in
      --notes) notes=${2:?}; shift 2 ;;
      --dry-run) dry=1; shift ;;
      --mac) mac=1; shift ;;
      *) die "publish: unknown option $1" ;;
    esac
  done
  case $channel in beta | stable) ;; *) die "the channel is beta or stable, not $channel" ;; esac
  # An agent publishes only on the maintainer's grant for this one act, found in the decision register before
  # anything is done and spent once the release is out (tools/agents/decisions.sh, docs/design/po-and-orchestrator.md).
  # A person at their own shell is the maintainer and needs none; a dry run publishes nothing.
  local grant=""
  if [ "$dry" = 0 ] && [ -n "${PASEO_AGENT_ID:-}${CLAUDECODE:-}" ]; then
    grant=$("$root/tools/agents/decisions.sh" granted "action:publish-$channel") || die "$grant"
    echo "$grant" | head -n 1
    grant=${grant#granted by }; grant=${grant%%:*}
  fi
  local out version build commit
  out=$(build_dir "$wanted")
  version=$(manifest "$out" version)
  build=$(manifest "$out" build)
  commit=$(manifest "$out" commit)
  # The Mac app is not released yet (the maintainer's word): a build that holds its disk image goes out only when asked for by name.
  if grep -q '"cera-[^"]*-arm64\.dmg"' "$out/manifest.json"; then
    [ "$mac" = 1 ] || die "this build holds the Mac's disk image: publish it with --mac to put the image on the release and the Mac's part in the casks, or make a build without --mac"
  elif [ "$mac" = 1 ]; then
    die "--mac: this build has no Mac disk image (ci/release.sh build --mac)"
  fi
  [ "$(manifest "$out" gate)" = True ] || die "the build skipped the gate (--no-gate): it is for the lab alone"
  gh auth status >/dev/null 2>&1 || die "gh is not signed in to GitHub (gh auth login)"

  step "the build's files"
  python3 -I - "$out" <<'PY'
import hashlib, json, os, sys
out = sys.argv[1]
for name, expected in json.load(open(os.path.join(out, "manifest.json")))["files"].items():
    got = hashlib.sha256(open(os.path.join(out, name), "rb").read()).hexdigest()
    if got != expected["sha256"]:
        sys.exit(f"{name} is not the file built ({got} != {expected['sha256']})")
    print(f"{name}  {got}")
PY
  local files=()
  while IFS= read -r name; do files+=("$out/$name"); done < <(python3 -I -c \
    'import json,sys; print("\n".join(json.load(open(sys.argv[1]))["files"]))' "$out/manifest.json")
  local tarball=cera-$version-$build-x86_64.tar.gz sha dmg=cera-$version-$build-arm64.dmg mac_sha="" mac_cask=()
  sha=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["files"][sys.argv[2]]["sha256"])' \
    "$out/manifest.json" "$tarball")
  if [ "$mac" = 1 ]; then
    mac_sha=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["files"][sys.argv[2]]["sha256"])' \
      "$out/manifest.json" "$dmg")
    mac_cask=(--mac-sha256 "$mac_sha")
    step "Sparkle's signature"
    sparkle_update "$out" "$dmg"
    files+=("$out/$dmg.update")
  fi

  git fetch --quiet origin develop --tags
  git merge-base --is-ancestor "$commit" origin/develop || die "the build's commit $commit is not on origin/develop: push it first"

  local tag title
  if [ "$channel" = beta ]; then
    tag=v$version-build.$build
    title="Cera $version (build $build)"
  else
    tag=v$version
    title="Cera $version"
    [ -n "$notes" ] || notes=docs/releases/$version.md
    [ -f "$notes" ] || die "a stable release needs its notes, approved by the maintainer, in $notes"
    ! gh release view "$tag" --repo "$repository" >/dev/null 2>&1 || die "$tag is released already"
  fi
  if [ -z "$notes" ]; then
    notes=$TMPDIR/notes-$build.md
    local since
    since=$(git describe --tags --abbrev=0 --match 'v[0-9]*' "$commit^" 2>/dev/null || true)
    { echo "## Changes"; echo
      git log --format='- %s' ${since:+"$since.."}"$commit" | grep -Ev '^- (chore|ci|docs|test)(\(|:)'; } > "$notes"
  fi
  local body=$TMPDIR/body-$build.md
  { cat "$notes"; printf '\n## Installing\n\n'
    # Stable's notes name the stable cask, a beta's the beta's.
    printf 'Linux (x86_64): `brew install --cask jakobhviid/tap/%s`, or unpack `%s` anywhere and run `cera/bin/cera`. ' "$([ "$channel" = beta ] && echo cera@beta || echo cera)" "$tarball"
    printf 'The Flatpak, `%s`, runs on any distribution with Flatpak: `flatpak install --user %s` (GNOME'"'"'s runtime comes from Flathub). ' "${tarball%.tar.gz}.flatpak" "${tarball%.tar.gz}.flatpak"
    printf 'Cera needs glibc 2.43, GNOME 49'"'"'s libraries (libadwaita 1.8, GTK 4.18) and WebKitGTK 6.0 or newer: Fedora 44 and newer, Ubuntu 26.04 LTS and newer, Arch. '
    printf '`SHA256SUMS` holds the checksum. '
    if [ "$mac" = 1 ]; then
      printf 'Mac (Apple silicon, macOS 26 or newer): `brew install --cask jakobhviid/tap/%s`, or open `%s` and drag Cera Mail onto Applications.\n\n' "$([ "$channel" = beta ] && echo cera@beta || echo cera)" "$dmg"
    else
      printf 'The Mac app is not built yet.\n\n'
    fi
    printf 'Cera is an independent, unofficial project. It is not affiliated with, endorsed by, or sponsored by Proton AG.\n'
  } > "$body"

  if [ "$dry" = 1 ]; then
    echo "dry run: would tag $commit as $tag, push it, release \"$title\" ($channel) with:"
    printf '  %s\n' "${files[@]##*/}"
    echo "--- notes ---"; cat "$body"; echo "---"
    python3 -I ci/cask.py --channel "$channel" --version "$version" --build "$build" --sha256 "$sha" ${mac_cask[@]+"${mac_cask[@]}"} > "$TMPDIR/cask.rb"
    echo "would write cera@beta$([ "$channel" = stable ] && echo ' and cera') in the tap: $TMPDIR/cask.rb$([ "$mac" = 1 ] || echo ' (a Mac part the tap holds is kept as it stands)')"
    echo "would build the page from the releases with this one added and push it to gh-pages (ci/release.sh page)"
    [ "$mac" = 0 ] || feed_preview "$out" "$tag" "$title" "$channel" "$dmg"
    return
  fi

  step "tag $tag"
  if ! git rev-parse --verify --quiet "refs/tags/$tag" >/dev/null; then
    git tag -s -m "$title" "$tag" "$commit" || die "the tag could not be signed: is the SSH agent holding the key?"
  fi
  [ "$(git rev-parse "$tag^{commit}")" = "$commit" ] || die "$tag is on another commit"
  git push --quiet origin "refs/tags/$tag"

  step "release $title"
  if ! gh release view "$tag" --repo "$repository" >/dev/null 2>&1; then
    gh release create "$tag" "${files[@]}" --repo "$repository" --draft --title "$title" --notes-file "$body" --verify-tag
  fi
  # The release's files as GitHub holds them, from the list of releases, which shows a draft (the tag's own address
  # does not); a digest can take a moment to appear after an upload.
  local uploaded="" tries
  for tries in 1 2 3 4 5 6; do
    uploaded=$(gh api "repos/$repository/releases" --jq ".[] | select(.tag_name == \"$tag\") | .assets[] |
      \"\(.name) \(.digest)\"" 2>/dev/null || true)
    ! grep -q ' null$' <<<"$uploaded" && [ -n "$uploaded" ] && break
    sleep 5
  done
  python3 -I - "$out/manifest.json" "$uploaded" <<'PY'
import json, sys
files = json.load(open(sys.argv[1]))["files"]
uploaded = dict(line.split(" ", 1) for line in sys.argv[2].splitlines() if line.strip())
for name, built in files.items():
    if uploaded.get(name) != "sha256:" + built["sha256"]:
        sys.exit(f"the release's {name} is not the file built ({uploaded.get(name)})")
print("the uploaded files are the build's")
PY
  if [ "$channel" = beta ]; then
    gh release edit "$tag" --repo "$repository" --draft=false --prerelease --latest=false >/dev/null
  else
    gh release edit "$tag" --repo "$repository" --draft=false --prerelease=false --latest >/dev/null
  fi
  echo "https://github.com/$repository/releases/tag/$tag"

  step "the tap"
  local clone=$TMPDIR/tap-$build
  rm -rf "$clone"
  git clone --quiet --depth 1 "$tap_url" "$clone"
  # A cask is written whole, from the new version: the Mac's part is at this version with --mac, else the tap's own
  # (if it has one) is carried over, and a Linux-only release takes nothing away.
  local casks_folder=$clone/Casks
  cask_for() { # CHANNEL FILE: the cask made into a file beside the old, then put in its place
    local keep=()
    [ "$mac" = 1 ] || keep=(--keep-mac-of "$2")
    python3 -I ci/cask.py --channel "$1" --version "$version" --build "$build" --sha256 "$sha" \
      ${mac_cask[@]+"${mac_cask[@]}"} ${keep[@]+"${keep[@]}"} > "$2.new" && mv "$2.new" "$2"
  }
  cask_for beta "$casks_folder/cera@beta.rb"
  local moved="cera@beta"
  if [ "$channel" = stable ]; then
    cask_for stable "$casks_folder/cera.rb"
    moved="cera, cera@beta"
  fi
  # The tap's README lists every cask; its own script keeps the list (the tap's checks fail a change that leaves it).
  [ ! -f "$clone/scripts/gen-readme.py" ] || (cd "$clone" && python3 -I scripts/gen-readme.py >/dev/null)
  git -C "$clone" add -A
  if git -C "$clone" diff --cached --quiet; then
    echo "the tap has these casks already"
  else
    git -C "$clone" commit --quiet -m "$moved $version (build $build)"
    git -C "$clone" push --quiet origin HEAD:main
    echo "$moved $version (build $build) in the tap"
  fi
  rm -rf "$clone"

  if [ "$channel" = stable ]; then
    step "main"
    git push --quiet origin "$commit:main" || die "main could not move forward to $commit"
  fi
  step "the page"
  cmd_page || echo "the page was not published: run ci/release.sh page once the cause is fixed" >&2
  echo "Published $title on $channel."
  if [ -n "$grant" ]; then
    "$root/tools/agents/decisions.sh" applied "$grant" --by release --commit "$title on $channel" \
      || echo "the grant $grant is spent and could not be marked so: tools/agents/decisions.sh applied $grant --by orchestrator --commit \"$title on $channel\"" >&2
  fi
}

# Cera's page (site/build.py; DESIGN.md, "The website") from the published releases, pushed to the gh-pages branch,
# which GitHub Pages serves at jakob.hviid.phd/cera/ (the repository's Settings, Pages, from the branch gh-pages).
# Built from this checkout's site/, so the page describes what this checkout has. --dry-run builds it and shows what
# would change on gh-pages, and pushes nothing. Adapted from Vox Nubis's (THIRD-PARTY-NOTICES.md).
cmd_page() {
  local dry=0
  case ${1:-} in --dry-run) dry=1 ;; "") ;; *) die "page: unknown option $1" ;; esac
  gh auth status >/dev/null 2>&1 || die "gh is not signed in to GitHub (gh auth login)"
  local site=$TMPDIR/site releases=$TMPDIR/releases.json pages=$TMPDIR/gh-pages remote
  gh api "repos/$repository/releases?per_page=30" > "$releases"
  python3 -I site/build.py "$releases" "$site"
  remote=$(git remote get-url origin)
  rm -rf "$pages"
  if git ls-remote --exit-code --heads origin gh-pages >/dev/null 2>&1; then
    git clone --quiet --depth 1 --branch gh-pages "$remote" "$pages"
  else
    echo "No gh-pages branch on origin yet: this makes it (then turn Pages on: Settings, Pages, the branch gh-pages)."
    git init --quiet --initial-branch gh-pages "$pages"
    git -C "$pages" remote add origin "$remote"
  fi
  find "$pages" -mindepth 1 -maxdepth 1 ! -name .git -exec rm -rf {} +
  cp -R "$site/." "$pages/"
  # Served as it is, with no Jekyll in between.
  touch "$pages/.nojekyll"
  git -C "$pages" add -A
  local message
  message="The page, built at $(git rev-parse --short HEAD)"
  if git -C "$pages" diff --cached --quiet; then
    echo "The page is as it was."
  elif [ "$dry" = 1 ]; then
    echo "dry run, would commit the page as \"$message\" to gh-pages:"
    git -C "$pages" diff --cached --stat | sed 's/^/  /'
    echo "dry run, would run: git push origin gh-pages"
  else
    git -C "$pages" commit --quiet --message "$message"
    git -C "$pages" push --quiet origin gh-pages
    echo "The page is on gh-pages: $message (https://jakob.hviid.phd/cera/)."
  fi
  rm -rf "$pages"
}

case ${1:-} in
  "") (ci/version.sh) ;;
  build) shift; cmd_build "$@" ;;
  builds) cmd_builds ;;
  vm) shift; cmd_vm "$@" ;;
  publish) shift; cmd_publish "$@" ;;
  page) shift; cmd_page "$@" ;;
  -h | --help) sed -n '2,40p' "$0" ;;
  *) die "unknown command $1 (--help)" ;;
esac
