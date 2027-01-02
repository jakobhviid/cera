#!/usr/bin/env bash
# Whether a release tarball's window starts on the systems people run it on: libexec/cera's libraries looked up by the
# loader in a container of each image below, with the desktop's base installed as the launcher names it (the Fedora
# packages of cera-launcher.sh's `libraries`, which someone missing one is told to install), and nothing else. A library
# the loader does not find there fails the check, with its name and the image: the window would need a file the
# launcher neither checks nor the tarball carries, as 3.0's needed Fedora 44's libvpx.so.9, which Bazzite 45 has not
# (D-0163). `ci/release.sh build` runs it on every tarball; by hand:
#
#   ci/libraries-check.sh TARBALL     a cera-*-x86_64.tar.gz, or an unpacked cera/ folder
#
# The images are a current Fedora and Bazzite (CERA_LIBRARY_IMAGES, space-separated, to change them), pulled when
# newer; each, with the base installed, is kept as the podman image localhost/cera-libraries-NAME, made again when its
# image or the base changes (podman's layer cache), so a check after another takes seconds. Needs podman and the
# network the first time.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
given=${1:?usage: ci/libraries-check.sh TARBALL|FOLDER}
images=${CERA_LIBRARY_IMAGES:-registry.fedoraproject.org/fedora:latest ghcr.io/ublue-os/bazzite:stable}

# The window, unpacked where the containers can read it: in target/, not /tmp, which is memory on the workstation.
mkdir -p "$root/target"
scratch=$(mktemp -d "$root/target/libraries-check.XXXXXX")
mkdir "$scratch/context"
trap 'rm -rf "$scratch"' EXIT
if [ -d "$given" ]; then
  prefix=$(cd "$given" && pwd)
else
  tar -xzf "$given" -C "$scratch"
  prefix=$scratch/cera
fi
[ -f "$prefix/libexec/cera" ] || { echo "libraries-check: no libexec/cera in $given" >&2; exit 1; }
# The launcher's list from the tarball itself (bin/cera), so an old tarball is checked against its own launcher.
packages=$(sed -n "/^libraries='/,/'\$/p" "$prefix/bin/cera" | sed "s/^libraries='//; s/'\$//" | cut -d'|' -f3 | sort -u | tr '\n' ' ')
if [ -z "$packages" ]; then
  # A launcher from before the list (3.0's and older): the base it checked, as Fedora names it.
  packages="glib2 gtk4 libadwaita webkitgtk6.0 gstreamer1 gstreamer1-plugins-base libstdc++"
fi
echo "the desktop's base, as the launcher names it (Fedora): $packages"

failed=0
for image in $images; do
  name=$(basename "${image%%:*}")
  checked=localhost/cera-libraries-$name
  echo "== $image"
  podman pull --quiet "$image" >/dev/null
  # The base and what it needs, no weak dependencies, so nothing the launcher does not name comes with it.
  if ! podman build --tag "$checked" -f - "$scratch/context" >"$scratch/build.log" 2>&1 <<EOF
FROM $image
RUN dnf install -y --setopt=install_weak_deps=False $packages && dnf clean all
EOF
  then
    cat "$scratch/build.log" >&2
    echo "libraries-check: the base could not be installed in $image" >&2
    exit 1
  fi
  # The loader itself lists what it would load, as ldd has it do (ldd is a script around it, not in every image):
  # every library, a missing one as `NAME => not found`.
  listing=$(podman run --rm --network=none -v "$prefix:/cera:ro,z" --env LD_TRACE_LOADED_OBJECTS=1 "$checked" \
    /lib64/ld-linux-x86-64.so.2 /cera/libexec/cera 2>&1) || true
  release=$(podman run --rm --network=none "$checked" sh -c '. /etc/os-release; echo "$PRETTY_NAME"')
  missing=$(printf '%s\n' "$listing" | sed -n 's/^[[:space:]]*\([^[:space:]]*\) => not found.*/\1/p')
  if [ -n "$missing" ]; then
    for library in $missing; do
      echo "NOT FOUND on $release ($image): $library" >&2
    done
    failed=1
  elif ! printf '%s\n' "$listing" | grep -q 'libc\.so\.6 =>'; then
    printf 'the loader listed nothing on %s (%s):\n%s\n' "$release" "$image" "$listing" >&2
    failed=1
  else
    echo "every library found on $release ($(printf '%s\n' "$listing" | grep -c ' => ') loaded)"
  fi
done
if [ "$failed" = 1 ]; then
  echo "libraries-check: the window needs a library these systems lack: build it in, load it when used, or name it in the launcher's list (ARCHITECTURE.md, \"Linux\", \"Only the desktop's base is linked\")" >&2
  exit 1
fi
