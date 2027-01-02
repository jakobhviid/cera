#!/usr/bin/env bash
# Cera's Rust on the Mac: the core process's bridge (shared/cera-bridge, over the core), the apps' client
# (shared/cera-client, over the wire alone) and cera-dev for Apple silicon, alone (the apps are arm64 only,
# docs/design/mac-process-model.md), with the release line's version built in; each library's Swift bindings, made
# from the library itself, and the xcframework that wraps it, which project.yml's CeraCoreBridge and CeraCore, and
# CeraClientBridge and the three apps, link; or the workspace's tests, the GTK app's crates (linux/) left out. Runs on an Apple
# silicon Mac with rustup's aarch64-apple-darwin target, over SSH through ci/mac.sh sh. Adapted from Vox Nubis's.
#
#   mac/build-rust.sh [debug|release]      the bridge, its bindings and cera-dev (release when not given)
#   mac/build-rust.sh test [ARGS...]       the tests of what the Mac builds differently from Linux, ARGS passed on to
#                                          cargo test: the core's own (its stores on CommonCrypto's SQLCipher, the
#                                          Keychain's identity), the wire's (the Unix socket), the bridge's, the
#                                          client's and cera-dev's. The rest is platform-neutral and the Linux gate
#                                          ran it on the same commit (D-0045: measured 2027-01-01, the core's
#                                          integration tests were 207 s of a 333 s run, and repeated the gate's)
#   mac/build-rust.sh test --all [ARGS...] cargo test on the whole workspace but linux/, as before
#   mac/build-rust.sh clippy               the gate's two clippy runs on the same packages, for the code only the Mac
#                                          builds (`cfg(target_os = "macos")`), which the Linux gate never sees
set -euo pipefail
cd "$(dirname "$0")/.."
# Builds go into build.noindex, which Spotlight skips (build-folder.sh).
. mac/build-folder.sh

usage="usage: mac/build-rust.sh [debug|release] | test [--all] [cargo test arguments] | clippy"
mode=release
case "${1:-}" in
  "") ;;
  release | debug) mode=$1; shift; [ $# -eq 0 ] || { echo "$usage" >&2; exit 2; } ;;
  test) mode=test; shift ;;
  clippy) mode=clippy; shift; [ $# -eq 0 ] || { echo "$usage" >&2; exit 2; } ;;
  *) echo "$usage" >&2; exit 2 ;;
esac
out=mac/build
target=aarch64-apple-darwin

# The release line's version (ci/version.sh, or CERA_VERSION where ci/release.sh build gives it), built into the core
# as Linux's builds have it (`cera_core::product::VERSION`). The build number is CERA_BUILD where given (a release
# build's, the same as its Linux files'), else this build's UTC time to the minute for Xcode; only a given one goes into
# the core, so a debug build's core is not built again each minute.
version=${CERA_VERSION:-$(ci/version.sh)}
export CERA_VERSION=$version
build=${CERA_BUILD:-$(date -u +%Y%m%d%H%M)}
# The oldest macOS the apps run on (docs/design/mac-process-model.md, decision 4): rustc and the C compiler behind
# SQLCipher, ring and aws-lc all read it. Without it the C parts are built for the SDK's own version, newer than the
# apps'.
export MACOSX_DEPLOYMENT_TARGET=26.0

# Where Homebrew's `rust` formula is installed beside Homebrew's rustup, its cargo comes first on the PATH and has only
# the host's standard library; rustup's own cargo has the target. Put it first, for this script only.
if command -v brew >/dev/null && [ -x "$(brew --prefix rustup 2>/dev/null)/bin/cargo" ]; then
  rustup_bin="$(brew --prefix rustup)/bin"
  PATH="$rustup_bin:$PATH"
  # Clippy only checks, for the host alone, and its lints change between versions: it is the newest on the Mac, as
  # the gate's is the toolbox's. On 2026-12-30 rustup's stable was 1.99.1, whose clippy flags async_trait's expansion
  # (double_must_use), and Homebrew's 1.100, as Linux's toolbox, does not. Updating rustup is the maintainer's.
  homebrew_bin="$(brew --prefix)/bin"
  if [ "$mode" = clippy ] && [ -x "$homebrew_bin/cargo-clippy" ]; then
    older=$("$rustup_bin/rustc" -V | cut -d' ' -f2)
    newer=$("$homebrew_bin/rustc" -V | cut -d' ' -f2)
    if [ "$older" != "$newer" ] && [ "$(printf '%s\n%s\n' "$older" "$newer" | sort -V | tail -n 1)" = "$newer" ]; then
      PATH="$homebrew_bin:$PATH"
    fi
  fi
fi
# Proton Meet's call in the core process (ARCHITECTURE.md, "Proton Meet natively", the Mac's media path) builds libopus
# with cmake (the opus crate's own copy). Where the Mac lacks cmake it is kept in mac/build/tools, a Python environment
# of this checkout's own, never installed on the Mac (Vox Nubis's way). One that no longer runs (its scripts name the
# folder it was made in) is made again.
tools=$PWD/$out/tools
tools_path=
if ! command -v cmake >/dev/null; then
  tools_path=$tools/bin
  if ! "$tools/bin/cmake" --version >/dev/null 2>&1; then
    echo "cmake missing: kept in $out/tools"
    /usr/bin/python3 -m venv --clear "$tools"
    "$tools/bin/python3" -m pip install -q cmake==3.31.6
  fi
fi

# Homebrew stays out of the build from here on: the core links nothing outside the system (SQLCipher on CommonCrypto,
# the Security framework; ARCHITECTURE.md, "The Mac"), so no library of Homebrew's is found by a build script.
export PATH="$(dirname "$(command -v cargo)"):${tools_path:+$tools_path:}/usr/bin:/bin:/usr/sbin:/sbin"
export PKG_CONFIG_LIBDIR=/nonexistent PKG_CONFIG_PATH=
export CFLAGS="-arch arm64" CXXFLAGS="-arch arm64" LDFLAGS="-arch arm64"

# libvpx, VP8 and VP9 for Meet's video (cera-call's `video`), built from source at a pinned commit as Vox Nubis's Mac
# build has it: a static library for Apple silicon and the apps' oldest macOS, kept in mac/build, which
# libvpx-native-sys links through VPX_LIB_DIR.
libvpx_version=1.17.0
libvpx_commit=6df3ec34557879fff673706f4a1d9fbd0f3a6f0e
libvpx=$PWD/$out/libvpx-$libvpx_version
if [ ! -f "$libvpx/lib/libvpx.a" ]; then
  echo "libvpx $libvpx_version: built in $out (once)"
  rm -rf "$libvpx" "$libvpx-source"
  git -c advice.detachedHead=false clone -q --depth 1 --branch "v$libvpx_version" \
    https://chromium.googlesource.com/webm/libvpx "$libvpx-source"
  [ "$(git -C "$libvpx-source" rev-parse HEAD)" = "$libvpx_commit" ] ||
    { echo "libvpx's v$libvpx_version is not commit $libvpx_commit" >&2; exit 1; }
  (
    cd "$libvpx-source"
    CFLAGS= CXXFLAGS= LDFLAGS= ./configure --target=arm64-darwin23-gcc --prefix="$libvpx" --enable-pic --enable-static \
      --disable-shared --enable-vp8 --enable-vp9 --disable-examples --disable-tools --disable-docs --disable-unit-tests \
      --extra-cflags="-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET" >configure.log 2>&1 ||
      { cat configure.log >&2; exit 1; }
    make -s -j"$(sysctl -n hw.ncpu)" >/dev/null
    make -s install >/dev/null
  )
  rm -rf "$libvpx-source"
fi
export VPX_LIB_DIR="$libvpx/lib" VPX_INCLUDE_DIR="$libvpx/include" VPX_VERSION=$libvpx_version VPX_STATIC=1

if [ "$mode" = test ] || [ "$mode" = clippy ]; then
  # Every package under linux/ is the GTK app's and builds on GTK, libadwaita and WebKitGTK, which the Mac has not:
  # left out by name from cargo metadata, so a crate added there is left out too. The Linux gate tests them all.
  excludes=()
  while IFS= read -r name; do excludes+=(--exclude "$name"); done < <(
    cargo metadata --no-deps --format-version 1 | /usr/bin/python3 -I -c '
import json, os, sys
metadata = json.load(sys.stdin)
linux = os.path.join(metadata["workspace_root"], "linux") + os.sep
for package in metadata["packages"]:
    if package["manifest_path"].startswith(linux):
        print(package["name"])')
  [ ${#excludes[@]} -gt 0 ] || { echo "no package under linux/ found to leave out" >&2; exit 1; }
  if [ "$mode" = clippy ]; then
    # As AGENTS.md's gate: with the tests, and without them, since the SDK's test features join only with them.
    cargo clippy -V
    cargo clippy --workspace "${excludes[@]}" --all-targets --target "$target" -- -D warnings
    exec cargo clippy --workspace "${excludes[@]}" --target "$target" -- -D warnings
  fi
  # A shell on macOS may open 256 files. The core raises its own limit (`stores::allow_open_files`), but the core's
  # tests are one binary whose tests each open the SDK's fake and its stores before any core, several at once, which
  # passes 256 first ("Too many open files", then SQLite's "unable to open database file"): this run alone may open as
  # many as macOS lets one process (kern.maxfilesperproc), as Linux's toolbox does (524288).
  ulimit -n "$(sysctl -n kern.maxfilesperproc)"
  # Six test threads, as the gate on Linux (tools/agents/gate.sh): at the Mac's sixteen, a test with a time bound
  # (scale.rs's twenty thousand contacts, 59 ms alone) took 900 ms beside the others.
  export RUST_TEST_THREADS=${RUST_TEST_THREADS:-6}
  if [ "${1:-}" = --all ]; then
    shift
    exec cargo test --workspace "${excludes[@]}" --target "$target" "$@"
  fi
  # What differs on the Mac (`cfg(target_os = "macos")` in cera-core's stores and identity, cera-wire's socket and
  # cera-dev; SQLCipher on CommonCrypto under every store the core's own tests open) and the Mac's two libraries. The
  # core's integration tests and the platform-neutral crates are the Linux gate's, on the same commit.
  exec cargo test --target "$target" --lib --bins -p cera-core -p cera-wire -p cera-bridge -p cera-client -p cera-dev "$@"
fi

# Never an empty array: macOS's bash 3.2 calls one unbound under `set -u`.
# Left, with its reason (D-0073): an unoptimized link of the bridge (a debug build, the tests, Xcode's Debug link of the
# static library, and the bindings generator's dev link below, even in a release run) warns "__eh_frame section too
# large (max 16MB) to encode dwarf unwind offsets in compact unwind table", since Proton Meet's core and the call
# engine came in (MN5): 28 MB of unwind tables unoptimized, 10.9 MB in the release build that ships, which does not
# warn. It says only that a panic unwinds more slowly in those builds; quieting it means optimizing every dependency in
# every dev build on both platforms, or turning compact unwind off in the Mac's links, each worse than the note.
case "$mode" in
  release) cargo_profile=(--release); profile=release ;;
  debug) cargo_profile=(--profile dev); profile=debug ;;
esac
cargo build -p cera-dev "${cargo_profile[@]}" --target "$target"
# The bridge, its three kinds (the static library Xcode links, the dynamic one the bindings are read from), with the
# system libraries the static one needs said by rustc, for the core's link (project.yml's CERA_RUST_LIBS). Asking
# rustc for them builds only the bridge's own crate again.
native=$(cargo rustc -p cera-bridge --lib "${cargo_profile[@]}" --target "$target" -- --print native-static-libs 2>&1 \
  | tee /dev/stderr | sed -n 's/.*native-static-libs: //p' | tail -n 1)
[ -n "$native" ] || { echo "rustc named no native libraries for the bridge" >&2; exit 1; }

# The apps' client, the same way: the wire and nothing of the SDK's (docs/design/mac-process-model.md, 3).
client_native=$(cargo rustc -p cera-client --lib "${cargo_profile[@]}" --target "$target" -- --print native-static-libs 2>&1 \
  | tee /dev/stderr | sed -n 's/.*native-static-libs: //p' | tail -n 1)
[ -n "$client_native" ] || { echo "rustc named no native libraries for the client" >&2; exit 1; }

# bindings CRATE BINDGEN LIBRARY XCFRAMEWORK GENERATED HEADERS: a library's Swift bindings, from its own metadata so
# they always match what was built, and the xcframework of its static library with their header.
bindings() {
  local crate=$1 bindgen=$2 library=$3 framework=$4 generated=$5 headers=$6
  rm -rf "$out/$framework" "$out/$generated" "$out/$headers"
  mkdir -p "$out/$generated" "$out/$headers"
  cargo run -q -p "$crate" --features bindgen --bin "$bindgen" -- generate \
    --library "target/$target/$profile/lib$library.dylib" --language swift --out-dir "$out/$generated"
  # In a folder named as the module, so the two xcframeworks' module maps do not meet in the build's include/, and
  # Clang finds each by its name.
  mkdir -p "$out/$headers/${library}FFI"
  mv "$out/$generated/${library}FFI.h" "$out/$headers/${library}FFI/"
  mv "$out/$generated/${library}FFI.modulemap" "$out/$headers/${library}FFI/module.modulemap"
  xcodebuild -create-xcframework -library "target/$target/$profile/lib$library.a" -headers "$out/$headers" \
    -output "$out/$framework" >/dev/null
}
bindings cera-bridge uniffi-bindgen cera_bridge CeraBridge.xcframework Generated headers
bindings cera-client uniffi-bindgen-client cera_client CeraClient.xcframework GeneratedClient client-headers
# Xcode copies the xcframework's library and headers into each build folder once and does not copy them again when
# the bridge changes, so the build then fails at the bindings' checksums (Vox Nubis's lesson): forgetting each build
# folder's build database makes the next build copy them again, and costs seconds. The headers it copied go too, so
# none of an earlier layout is left to be found beside the new.
for database in "$out"/*/Build/Intermediates.noindex/XCBuildData "$out"/*/Build/Products/*/include; do
  if [ -d "$database" ]; then rm -rf "$database"; fi
done

# The release line's version, the same as Linux's packages', and the build number (202612231435), which rises with
# every build as Sparkle needs; the Xcode project's Config/Base.xcconfig reads them. No channel in it (AGENTS.md,
# "Versioning"). The core's own build number (hello's) is the given one alone, empty in a build of one's own; and the
# libraries rustc named, for the core's link.
core_build=${CERA_BUILD:-}
printf 'MARKETING_VERSION = %s\nCURRENT_PROJECT_VERSION = %s\nCERA_FULL_VERSION = %s\nCERA_CORE_BUILD = %s\nCERA_RUST_LIBS = %s\nCERA_CLIENT_LIBS = %s\n' \
  "${version%%-*}" "$build" "$version" "$core_build" "$native" "$client_native" > "$out/Version.xcconfig"
echo "built $out/CeraBridge.xcframework, $out/CeraClient.xcframework, their bindings and target/$target/$profile/cera-dev ($version, build $build)"
