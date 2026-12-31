#!/bin/sh
# Sign the Mac's disk image for Sparkle's updates (ARCHITECTURE.md, "Updates with Sparkle"): an Ed25519 signature over
# the whole file, which the core checks against its SUPublicEDKey before installing, and the build number, which
# Sparkle compares with the one running. Both go beside the disk image as DMG.update, which is attached to the release
# with it; the page's appcast is made from them (site/build.py). Adapted from Vox Nubis's (THIRD-PARTY-NOTICES.md).
#
#   ci/sign-mac-update.sh cera-VERSION-BUILD-arm64.dmg KEY.pem
#
# KEY.pem is Cera's own Ed25519 key (PKCS#8 PEM, as `openssl genpkey -algorithm ed25519` writes it; the release skill
# says where it is kept); it needs an OpenSSL 3, as macOS's LibreSSL lacks -rawin. The build number is the disk
# image's own, from its name (mac/release.sh names it so, as AGENTS.md, "Versioning", says), so it cannot be another
# build's: a wrong one would make Sparkle offer the update wrongly, or never.
set -eu
[ $# -eq 2 ] || { echo "usage: ci/sign-mac-update.sh cera-VERSION-BUILD-arm64.dmg KEY.pem" >&2; exit 2; }
dmg=$1
key=$2
name=$(basename "$dmg")
build=$(printf '%s\n' "$name" | sed -n 's/^cera-[0-9][0-9.]*-\([0-9]\{12\}\)-arm64\.dmg$/\1/p')
[ -n "$build" ] || { echo "$name is not named cera-VERSION-BUILD-arm64.dmg" >&2; exit 1; }
[ -f "$dmg" ] || { echo "no $dmg" >&2; exit 1; }
[ -f "$key" ] || { echo "no Sparkle key at $key" >&2; exit 1; }
signature=$(openssl pkeyutl -sign -inkey "$key" -rawin -in "$dmg" | base64 | tr -d '\n')
[ -n "$signature" ] || { echo "openssl made no signature (an OpenSSL 3 signs Ed25519 with -rawin)" >&2; exit 1; }
printf 'build=%s\nsignature=%s\n' "$build" "$signature" > "$dmg.update"
echo "wrote $name.update (build $build)"
