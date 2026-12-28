#!/bin/bash
# The source Cera's Flatpak is built from, into OUT_DIR: `cera-source.tar.gz`, what git holds at HEAD (so nothing the
# tree ignores, credentials, build output, pictures, goes in), with every crate vendored and a .cargo/config.toml that
# points cargo at them, so the build needs no network; the crates' licenses (THIRD-PARTY-LICENSES.md) and the version
# line the window must say (CERA-VERSION) in it too; and beside it the manifest, dev.hviid.Cera.yml, with the
# archive's sha256 under its path, so flatpak-builder's cache, kept between builds, takes a changed archive for a new
# one (it tells a local archive by its checksum, not its path). Needs git, cargo and python3. Run from the
# repository's root, or from a tree `git archive` unpacked, which is then taken as it is:
#
#   linux/flatpak/source-archive.sh OUT_DIR
#
# CERA_VERSION and CERA_BUILD are the version and build number it is built as (`cera_core::product`), as the tarball
# of the same build has them; without CERA_VERSION the tree's (ci/version.sh), else 0.0.0. CERA_METAINFO names an
# AppStream file to put in place of the tree's: a release's, with its `<releases>` (ci/release.sh build).
# Adapted from Vox Nubis's (THIRD-PARTY-NOTICES.md).
set -euo pipefail
umask 022
out=${1:?usage: linux/flatpak/source-archive.sh OUT_DIR}
mkdir -p "$out"
out=$(cd "$out" && pwd)
version=${CERA_VERSION:-$( [ -x ci/version.sh ] && ci/version.sh 2>/dev/null || true)}
build=${CERA_BUILD:-}
metainfo=${CERA_METAINFO:+$(realpath "$CERA_METAINFO")}
stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT
if git rev-parse --is-inside-work-tree >/dev/null 2>&1; then
    git archive --format=tar --prefix=cera/ HEAD | tar -x -C "$stage"
else
    mkdir "$stage/cera"
    tar -c --exclude=./target --exclude=./vendor -C . . | tar -x -C "$stage/cera"
fi
cd "$stage/cera"
[ -z "$metainfo" ] || cp "$metainfo" linux/packaging/dev.hviid.Cera.metainfo.xml
mkdir -p .cargo
# The configuration cargo prints goes after the tree's own (which names Proton's registry, that `[patch.proton]`
# needs); its progress goes to stderr.
{ printf '\n'; cargo vendor --locked vendor; } >> .cargo/config.toml
printf '\n[net]\noffline = true\n' >> .cargo/config.toml
if [ -n "$version" ]; then
    printf '\n[env]\nCERA_VERSION = "%s"\n' "$version" >> .cargo/config.toml
    [ -z "$build" ] || printf 'CERA_BUILD = "%s"\n' "$build" >> .cargo/config.toml
fi
# What `cera --version` says once built (`cera_core::product::version_line`), which the manifest holds it to.
echo "Cera ${version:-0.0.0}${version:+${build:+ (build $build)}}" > CERA-VERSION
# Every crate the window links, with its license, read from the vendored crates.
python3 -I linux/packaging/third-party-licenses.py THIRD-PARTY-LICENSES.md cera >/dev/null
tar -czf "$out/cera-source.tar.gz" -C "$stage" cera
sum=$(sha256sum "$out/cera-source.tar.gz" | cut -d' ' -f1)
sed "s|^\( *\)path: cera-source.tar.gz\$|&\n\1sha256: $sum|" linux/flatpak/dev.hviid.Cera.yml > "$out/dev.hviid.Cera.yml"
grep -q "sha256: $sum" "$out/dev.hviid.Cera.yml" ||
    { echo "source-archive.sh: the manifest names no cera-source.tar.gz" >&2; exit 1; }
echo "made $out/cera-source.tar.gz and $out/dev.hviid.Cera.yml"
