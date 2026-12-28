#!/usr/bin/env bash
# Put a Cera build in the VM at /opt/cera/cera, its debug information stripped (a debug build is mostly that).
# Does not start it: run-in-session.sh -d /opt/cera/cera does.
#
#   lab/gnome-vm/deploy.sh [binary]      default target/debug/cera
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
repo=$(cd "$here/../.." && pwd)
binary=${1:-$repo/target/debug/cera}
[ -x "$binary" ] || die "no program at $binary (build it first: cargo build -p cera)"
stripped=$(mktemp)
trap 'rm -f "$stripped"' EXIT
objcopy --strip-debug "$binary" "$stripped"
# A running copy holds the file ("text file busy"): stop it first.
vm pkill -x cera 2>/dev/null || true
vm mkdir -p /opt/cera
inc file push --project "$P" "$stripped" "$VM/opt/cera/cera" --mode 0755 </dev/null
step "program -> /opt/cera/cera ($(du -h "$stripped" | cut -f1))"
# A debug build is dev.hviid.Cera.Dev, and GNOME Shell drops the notifications of an app with no desktop file: the
# packaged one, renamed for it and pointed at /opt/cera/cera.
desktop=$(mktemp)
trap 'rm -f "$stripped" "$desktop"' EXIT
sed -e 's/^Name=Cera$/Name=Cera (Dev)/' -e 's|^Exec=cera|Exec=/opt/cera/cera|' \
  "$repo/linux/packaging/dev.hviid.Cera.desktop" >"$desktop"
vm mkdir -p /usr/local/share/applications
inc file push --project "$P" "$desktop" "$VM/usr/local/share/applications/dev.hviid.Cera.Dev.desktop" --mode 0644 </dev/null
# GNOME Shell's search provider for the Dev build (its own bus name and desktop file), in a system data folder, the
# only ones the Shell reads; the Shell reads it as it starts, so session.sh after the first deploy.
provider=$(mktemp)
trap 'rm -f "$stripped" "$desktop" "$provider"' EXIT
sed -e 's/^DesktopId=dev.hviid.Cera.desktop$/DesktopId=dev.hviid.Cera.Dev.desktop/' -e 's/^BusName=dev.hviid.Cera$/BusName=dev.hviid.Cera.Dev/' \
  "$repo/linux/packaging/dev.hviid.Cera.search-provider.ini" >"$provider"
vm mkdir -p /usr/local/share/gnome-shell/search-providers
inc file push --project "$P" "$provider" "$VM/usr/local/share/gnome-shell/search-providers/dev.hviid.Cera.Dev.search-provider.ini" --mode 0644 </dev/null
missing=$(vm sh -c 'ldd /opt/cera/cera | grep "not found" || true')
[ -z "$missing" ] || die "libraries missing in the VM: $missing"
