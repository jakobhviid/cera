#!/bin/bash
# Build Cera's release tarball for this machine's Linux (x86_64) into OUT_DIR, as OUT_DIR/cera-x86_64.tar.gz, which
# Homebrew's cask installs (ARCHITECTURE.md, "Packaging"). It is laid out as a prefix, `cera/`:
#
#   bin/cera                 the launcher (cera-launcher.sh), which says why on a system too old for the window
#   libexec/cera             the window
#   share/applications/      the desktop entry, `Exec=cera --mail %U` (Mail's window, or the links and files the desktop opens with it) and its actions' `Exec=cera --calendar`, which the cask writes its own path into; and Calendar's and Contacts' own entries (`Exec=cera --calendar`, `--contacts`)
#   share/metainfo/          the AppStream metadata, its <releases> as OUT_DIR's caller wrote them
#   share/gnome-shell/       the search provider's file, for GNOME Shell's overview
#   share/krunner/           KDE Plasma's KRunner runner (the same answers), for its search
#   share/icons/hicolor/     the app icon and the symbolic one, for the icon theme
#   share/doc/cera/          the license, and every crate the window links with its license
#
# The window links the system's GTK 4, libadwaita and WebKitGTK 6.0, as the desktop's own, so none is carried; the
# SDK's SQLCipher has its OpenSSL built in, since systems ship OpenSSL 3 or 4, not both (ARCHITECTURE.md, "Linux").
# Google's audio processing module (Meet's echo cancellation, ARCHITECTURE.md, "Proton Meet natively") is built in
# too, from the source the webrtc-audio-processing-sys crate ships (`apm-bundled`), as Vox Nubis's tarball builds it:
# Ubuntu 24.04 and Fedora's Atomic desktops, for two, do not have webrtc-audio-processing 2. Its build takes abseil
# from meson's wrap, verified by its checksum and built static, because the system's abseil (Fedora's has a new soname
# each release) would make the window need that one's .so; its symbols stay its own (the crate renames them).
# Run in the Fedora 44 toolbox `cera`, from the repository's root: linux/packaging/cera-tarball.sh OUT_DIR. The audio
# processing module's build needs meson, ninja, clang (bindgen) and the network (abseil's wrap).
#
# Its version is CERA_VERSION where given (ci/release.sh build), else the tree's (ci/version.sh), and its build number
# CERA_BUILD where given (none for a tarball of one's own), both built into the window (`cera_core::product`, which
# About and `--version` show). Adapted from Vox Nubis's (THIRD-PARTY-NOTICES.md).
set -euo pipefail
# A step that fails says which, where set -e alone would end the script without a word.
trap 'echo "cera-tarball.sh: line $LINENO failed: $BASH_COMMAND" >&2' ERR
out=${1:?usage: linux/packaging/cera-tarball.sh OUT_DIR}
mkdir -p "$out"
out=$(cd "$out" && pwd)
arch=$(uname -m)
[ "$arch" = x86_64 ] || { echo "cera-tarball.sh: no tarball for $arch, only x86_64 (ROADMAP.md, Releases)" >&2; exit 1; }
CERA_VERSION=${CERA_VERSION:-$(ci/version.sh)}
CERA_BUILD=${CERA_BUILD:-}
export CERA_VERSION CERA_BUILD
# A fixed place for the build where one is given (CERA_TARGET_ROOT, the release's cache), else the tree's.
target=${CERA_TARGET_ROOT:-$PWD/target}
export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc CC_x86_64_unknown_linux_gnu=cc CXX_x86_64_unknown_linux_gnu=c++ \
    AR_x86_64_unknown_linux_gnu=ar
# The audio processing module's build (webrtc-audio-processing-sys, `bundled`) needs two things a plain Fedora toolchain
# lacks (Vox Nubis's linux/packaging/vox-nubis-tarball.sh). A pkg-config that does not see the system's abseil, so
# meson builds abseil from its wrap.
tools=$target/apm-tools
mkdir -p "$tools"
printf '#!/bin/sh\nfor argument; do case $argument in absl_*) exit 1 ;; esac; done\nexec %s "$@"\n' \
    "$(command -v pkg-config)" >"$tools/pkg-config"
chmod +x "$tools/pkg-config"
# And rust-objcopy, which the crate renames the module's symbols with, looked for in rustc's sysroot: rustup's
# llvm-tools has it, Fedora's Rust does not. Where it is missing, rustc is asked through a wrapper that names a sysroot
# whose rust-objcopy is binutils' objcopy (the same options); rustc is otherwise the same.
host=$(rustc -vV | sed -n 's/^host: //p')
if [ ! -x "$(rustc --print sysroot)/lib/rustlib/$host/bin/rust-objcopy" ]; then
    mkdir -p "$tools/sysroot/lib/rustlib/$host/bin"
    ln -sf "$(command -v objcopy)" "$tools/sysroot/lib/rustlib/$host/bin/rust-objcopy"
    printf '#!/bin/sh\n[ "$#" = 2 ] && [ "$1" = --print ] && [ "$2" = sysroot ] && { echo %s; exit 0; }\nexec %s "$@"\n' \
        "$tools/sysroot" "$(command -v rustc)" >"$tools/rustc"
    chmod +x "$tools/rustc"
    export RUSTC=$tools/rustc
fi
CARGO_TARGET_DIR=$target PKG_CONFIG=$tools/pkg-config cargo build --release --locked -p cera --features apm-bundled
programs=$target/release
# abseil's license, from the source meson fetched into the module's build (the newest build's, should there be more).
abseil_license=$(find "$target/release/build" -path '*/webrtc-audio-processing/subprojects/abseil-cpp-*/LICENSE' \
    -printf '%T@ %p\n' | sort -n | tail -1 | cut -d' ' -f2-)
[ -f "$abseil_license" ] || { echo "abseil's license is not in the audio processing module's build" >&2; exit 1; }

stage=$out/cera
rm -rf "$stage"
mkdir -p "$stage/bin" "$stage/libexec"
install -m 0755 linux/packaging/cera-launcher.sh "$stage/bin/cera"
install -m 0755 "$programs/cera" "$stage/libexec/cera"
strip "$stage/libexec/cera"
install -D -m 0644 linux/packaging/dev.hviid.Cera.desktop "$stage/share/applications/dev.hviid.Cera.desktop"
grep -qx 'Exec=cera --mail %U' "$stage/share/applications/dev.hviid.Cera.desktop"
# The entry's line is `Exec=cera --mail %U` and every action's begins `Exec=cera --`, which the cask rewrites; one that does not would stay a bare name.
! grep '^Exec=' "$stage/share/applications/dev.hviid.Cera.desktop" | grep -qvE '^Exec=cera --[a-z-]+( %U)?$'
# Calendar's and Contacts' own launchers (DESIGN.md, "The three windows"): an entry each, with its own name and icon, so
# a search for "calendar" in the overview finds one. Their icons are fixed: App Icon changes the main entry's alone.
for window in Calendar Contacts; do
    install -D -m 0644 "linux/packaging/dev.hviid.Cera.$window.desktop" "$stage/share/applications/dev.hviid.Cera.$window.desktop"
    install -D -m 0644 "linux/packaging/icons/dev.hviid.Cera.$window.svg" "$stage/share/icons/hicolor/scalable/apps/dev.hviid.Cera.$window.svg"
    ! grep '^Exec=' "$stage/share/applications/dev.hviid.Cera.$window.desktop" | grep -qvE '^Exec=cera --[a-z-]+$'
done
install -D -m 0644 linux/packaging/dev.hviid.Cera.metainfo.xml "$stage/share/metainfo/dev.hviid.Cera.metainfo.xml"
# GNOME Shell's search provider (DESIGN.md, "The desktop's integration"): the Shell reads it from the system's data
# folders only, so it answers where the prefix's share/ is among them (XDG_DATA_DIRS).
install -D -m 0644 linux/packaging/dev.hviid.Cera.search-provider.ini \
    "$stage/share/gnome-shell/search-providers/dev.hviid.Cera.search-provider.ini"
# KDE Plasma's KRunner runner (`krunner.rs`), the same answers; KRunner reads a data folder's krunner/dbusplugins.
install -D -m 0644 linux/packaging/dev.hviid.Cera.krunner.desktop "$stage/share/krunner/dbusplugins/dev.hviid.Cera.desktop"
install -D -m 0644 linux/packaging/icons/dev.hviid.Cera.svg "$stage/share/icons/hicolor/scalable/apps/dev.hviid.Cera.svg"
# The Meet window's icon (DESIGN.md, "The icon"): it has no launcher, so only the window names it.
install -D -m 0644 linux/packaging/icons/dev.hviid.Cera.Meet.svg "$stage/share/icons/hicolor/scalable/apps/dev.hviid.Cera.Meet.svg"
# The symbolic icon and the tray's three states (a dot, an exclamation mark, faded).
for state in "" -unread -sign-in -offline; do
    install -D -m 0644 "linux/packaging/icons/dev.hviid.Cera${state}-symbolic.svg" \
        "$stage/share/icons/hicolor/symbolic/apps/dev.hviid.Cera${state}-symbolic.svg"
done
# The same four in colour, for Preferences, General: Colour Icon.
for state in "" -unread -sign-in -offline; do
    install -D -m 0644 "linux/packaging/icons/dev.hviid.Cera-tray${state}.svg" \
        "$stage/share/icons/hicolor/scalable/apps/dev.hviid.Cera-tray${state}.svg"
done
install -D -m 0644 LICENSE "$stage/share/doc/cera/LICENSE"
# Our notices for code taken from others, then every crate the window links, with its license, then OpenSSL, which
# openssl-src (a build dependency, so not among the crates linked) builds into the window.
openssl_src=$(cargo metadata --format-version 1 --locked | python3 -c 'import json, os, sys
print(*{os.path.dirname(p["manifest_path"]) + " " + p["version"].partition("+")[2] for p in json.load(sys.stdin)["packages"] if p["name"] == "openssl-src"})')
[ -f "${openssl_src% *}/openssl/LICENSE.txt" ] || { echo "no single openssl-src with OpenSSL's license: $openssl_src" >&2; exit 1; }
python3 linux/packaging/third-party-licenses.py "$stage/share/doc/cera/THIRD-PARTY-LICENSES.md" cera \
    --library "OpenSSL ${openssl_src##* } (Apache-2.0), built from source and linked in=${openssl_src% *}/openssl/LICENSE.txt" \
    --library "abseil (Apache-2.0), built from source into the echo canceller=$abseil_license"

# The window finds every library on this system, and says the version it was built as.
if ldd "$stage/libexec/cera" | grep -E 'not found'; then
    exit 1
fi
# The audio processing module and abseil are in the window, not .so files a system may lack, and their symbols stay
# its own.
if readelf -d "$stage/libexec/cera" | grep -E 'NEEDED.*\[lib(webrtc-audio-processing|absl)'; then
    echo "the window links the audio processing module or abseil as a .so, where both are to be built in" >&2
    exit 1
fi
if nm -D --defined-only "$stage/libexec/cera" | grep -E 'webrtc|absl'; then
    echo "the window exports the audio processing module's symbols" >&2
    exit 1
fi
# It needs no OpenSSL of the system's (the system's own libraries load theirs), and exports none of its own, so the
# system's libssl, loaded by libsoup or glib-networking, never binds to the copy built in (ARCHITECTURE.md, "Linux").
if readelf -d "$stage/libexec/cera" | grep -E 'NEEDED.*\[lib(ssl|crypto)\.'; then
    echo "the window links the system's OpenSSL" >&2
    exit 1
fi
if nm -D --defined-only "$stage/libexec/cera" | grep -E ' (EVP_|OPENSSL_|CRYPTO_|SSL_)'; then
    echo "the window exports OpenSSL's symbols" >&2
    exit 1
fi
built=$("$stage/bin/cera" --version)
expected="Cera $CERA_VERSION${CERA_BUILD:+ (build $CERA_BUILD)}"
[ "$built" = "$expected" ] || { echo "the window says \"$built\", not $expected" >&2; exit 1; }
cd "$out"
tar --owner=0 --group=0 --numeric-owner -czf "cera-$arch.tar.gz" cera
echo "$built"
sha256sum "cera-$arch.tar.gz"
