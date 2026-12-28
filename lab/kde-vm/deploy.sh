#!/usr/bin/env bash
# Put a Cera build in the KDE VM at /opt/cera/cera (debug information stripped), with the Dev desktop file for the
# launcher and for Plasma's notifications, the Dev KRunner runner's desktop file, and the Dev search provider's.
# Does not start it: run-in-session.sh -d /opt/cera/cera does.
#
#   CERA_VM_HOLDER=NAME lab/kde-vm/deploy.sh [binary]      default target/debug/cera
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
repo=$(cd "$here/../.." && pwd)
binary=${1:-$repo/target/debug/cera}
[ -x "$binary" ] || die "no program at $binary (build it first: cargo build -p cera)"
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
objcopy --strip-debug "$binary" "$tmp/cera"
# A running copy holds the file ("text file busy"): stop it first.
vm pkill -x cera 2>/dev/null || true
vm mkdir -p /opt/cera
inc file push --project "$P" "$tmp/cera" "$VM/opt/cera/cera" --mode 0755 </dev/null
step "program -> /opt/cera/cera ($(du -h "$tmp/cera" | cut -f1))"
# A debug build is dev.hviid.Cera.Dev: the packaged desktop file, renamed for it and pointed at /opt/cera/cera.
sed -e 's/^Name=Cera Mail$/Name=Cera Mail (Dev)/' -e 's|^Exec=cera|Exec=/opt/cera/cera|' \
  "$repo/linux/packaging/dev.hviid.Cera.desktop" >"$tmp/dev.desktop"
# The icons as the tarball lays them out (cera-tarball.sh): the app icon and the tray's colour icons in scalable/apps, the
# symbolic ones in symbolic/apps. Plasma looks a tray icon's name up in the theme first and, failing, with its last
# dash-part cut ("dev.hviid.Cera-unread-symbolic", "dev.hviid.Cera-unread", "dev.hviid.Cera"), before it reads the
# item's own icon folder: with only the app icon installed the tray would show the app icon.
vm mkdir -p /usr/local/share/applications /usr/local/share/icons/hicolor/scalable/apps /usr/local/share/icons/hicolor/symbolic/apps
for icon in "$repo"/linux/packaging/icons/dev.hviid.Cera.svg "$repo"/linux/packaging/icons/dev.hviid.Cera-tray*.svg; do
  inc file push --project "$P" "$icon" "$VM/usr/local/share/icons/hicolor/scalable/apps/$(basename "$icon")" --mode 0644 </dev/null
done
for icon in "$repo"/linux/packaging/icons/dev.hviid.Cera*-symbolic.svg; do
  inc file push --project "$P" "$icon" "$VM/usr/local/share/icons/hicolor/symbolic/apps/$(basename "$icon")" --mode 0644 </dev/null
done
inc file push --project "$P" "$tmp/dev.desktop" "$VM/usr/local/share/applications/dev.hviid.Cera.Dev.desktop" --mode 0644 </dev/null
# Calendar's and Contacts' launchers for the Dev build: each of those windows is its own app (`linux/cera/src/dock.rs`),
# `dev.hviid.Cera.Dev.Calendar` and `.Contacts`, which the task manager matches to these files' names.
for window in Calendar Contacts; do
  sed -e "s/^Name=Cera $window\$/Name=Cera $window (Dev)/" -e "s|^Exec=cera|Exec=/opt/cera/cera|" \
    "$repo/linux/packaging/dev.hviid.Cera.$window.desktop" >"$tmp/dev.$window.desktop"
  inc file push --project "$P" "$tmp/dev.$window.desktop" "$VM/usr/local/share/applications/dev.hviid.Cera.Dev.$window.desktop" --mode 0644 </dev/null
  inc file push --project "$P" "$repo/linux/packaging/icons/dev.hviid.Cera.$window.svg" \
    "$VM/usr/local/share/icons/hicolor/scalable/apps/dev.hviid.Cera.$window.svg" --mode 0644 </dev/null
done
# KRunner finds a runner by its desktop file (X-KDE-ServiceTypes=Plasma/Runner, in a data folder's kf6/krunner/dbusplugins),
# which names the bus name and path the app serves.
if [ -f "$repo/linux/packaging/dev.hviid.Cera.krunner.desktop" ]; then
  sed -e 's/^X-Plasma-DBusRunner-Service=dev.hviid.Cera$/X-Plasma-DBusRunner-Service=dev.hviid.Cera.Dev/' \
    -e 's/^X-KDE-PluginInfo-Name=dev.hviid.Cera$/X-KDE-PluginInfo-Name=dev.hviid.Cera.Dev/' -e 's/^Name=Cera$/Name=Cera (Dev)/' \
    "$repo/linux/packaging/dev.hviid.Cera.krunner.desktop" >"$tmp/krunner.desktop"
  vm mkdir -p /usr/local/share/krunner/dbusplugins
  inc file push --project "$P" "$tmp/krunner.desktop" "$VM/usr/local/share/krunner/dbusplugins/dev.hviid.Cera.Dev.desktop" --mode 0644 </dev/null
fi
# Plasma reads desktop files from its cache (ksycoca): without a rebuild the task manager and the notifications know
# the app by neither its name nor its icon.
vm /usr/local/bin/in-session kbuildsycoca6 >/dev/null 2>&1 || true
missing=$(vm sh -c 'ldd /opt/cera/cera | grep "not found" || true')
[ -z "$missing" ] || die "libraries missing in the VM: $missing"
