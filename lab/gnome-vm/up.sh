#!/usr/bin/env bash
# Launch Cera's VM on Erebus (Vox Nubis's lab/gnome-vm/up.sh, scaled down): Fedora 44 with a minimal GNOME
# (the shell, the portals, the keyring), GTK 4, libadwaita and WebKitGTK 6 for a build to run, and an unprivileged
# user `tester` with linger. A warm VM (with its fresh snapshot) is restored to it in seconds; --fresh, or no
# snapshot, builds it (a few minutes).
#
#   lab/gnome-vm/up.sh [--fresh]      on the VM the lock's holder has (CERA_VM_HOLDER); GNOME_VM=ind-cera-gnome-2 names it
#
# Next: lab/gnome-vm/session.sh starts the headless GNOME Shell.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
. "$here/../warm.sh"
build=false; [ "${1:-}" = --fresh ] && build=true
sweep_expired
if ! $build && has_fresh "$VM"; then
  step "restoring $VM to its fresh snapshot"
  restore_fresh "$VM"
else
if [ -n "$(state "$P" "$VM")" ]; then
  step "deleting $VM to build it again"
  inc delete --project "$P" -f "$VM" </dev/null
fi

# Trap (erebus docs/traps.md): the fedora/44/cloud image's /etc/kernel/cmdline says root=/dev/loop0p2, which every
# new kernel's boot entry copies, so the first kernel update leaves the VM unbootable; the image has no grubby.
userdata=$(cat <<'YAML'
#cloud-config
bootcmd:
  - [sh, -c, 'u=$(findmnt -no UUID /) && sed -i -E "s#root=[^ ]+#root=UUID=$u#" /etc/kernel/cmdline /boot/loader/entries/*.conf']
YAML
)
# Smaller than Vox Nubis's (4 vCPU, 8 GiB): Cera's windows need no call's audio or video, and Erebus is shared.
step "launching $VM (fedora/44/cloud VM, 2 vCPU, 4 GiB, 20 GiB)"
inc launch images:fedora/44/cloud "$VM" --vm --project "$P" -c user.expires="$(expires_at)" \
  -c limits.cpu=2 -c limits.memory=4GiB -d root,size=20GiB -c cloud-init.user-data="$userdata" </dev/null
wait_cloud_init "$P" "$VM"
step "cloud-init done"
vm sh -c 'grep -q "root=UUID=" /etc/kernel/cmdline && ! grep -rq loop0p2 /etc/kernel/cmdline /boot/loader/entries' \
  || die "the root= trap fix did not apply (see /etc/kernel/cmdline)"

#   gnome-shell, mesa-dri-drivers   the session, with llvmpipe (no GPU in the VM)
#   gtk4, libadwaita, webkitgtk6.0  what Cera links (the VM runs a build, never builds)
#   libspelling (GtkSourceView 5)   the composer's spelling, which Cera finds when the system has it
#   adwaita-*-fonts                 so text renders in screenshots
#   gnome-keyring                   the Secret Service, where Cera keeps its key
#   xdg-desktop-portal(-gnome)      the portals: opening the browser, notifications, the file chooser
#   nautilus                        the file chooser itself: xdg-desktop-portal-gnome hands it to Nautilus, so without
#                                   it the portal's chooser fails and the composer's Attach opens nothing
PKGS=(gnome-shell mesa-dri-drivers gtk4 libadwaita webkitgtk6.0 libspelling adwaita-sans-fonts adwaita-mono-fonts gnome-keyring
      xdg-desktop-portal xdg-desktop-portal-gnome nautilus glib2 dbus-tools xdg-user-dirs strace)
step "dnf install (${#PKGS[@]} packages + deps)"
vm sh -c 'dnf -y install "$@" >/var/log/gnome-vm-dnf.log 2>&1 || { tail -20 /var/log/gnome-vm-dnf.log; exit 1; }' _ "${PKGS[@]}" \
  || die "dnf install failed (log: /var/log/gnome-vm-dnf.log in the VM)"
step "packages installed"
# GNOME shows a StatusNotifierItem (Cera's tray icon) only with the AppIndicator extension: install and enable it.
"$here/appindicator.sh"

# The test user: linger starts its systemd --user manager and session bus at boot, with no login.
vm sh -c "id $TESTER >/dev/null 2>&1 || useradd -m $TESTER; usermod -aG video,render $TESTER; loginctl enable-linger $TESTER"
# There is no browser: an address the app opens (Proton's sign-in page) is written to ~/opened-uris instead, to be
# opened in a browser that has the lab accounts' web sessions (lab/gnome-vm/session.sh says where).
inc exec --project "$P" "$VM" -- sh -c 'cat > /usr/local/bin/lab-uri-catcher && chmod 0755 /usr/local/bin/lab-uri-catcher' <<'SH'
#!/bin/sh
# Writes an address the session opens to ~/opened-uris (lab/gnome-vm/up.sh).
printf '%s\n' "$1" >> "$HOME/opened-uris"
SH
vm runuser -u "$TESTER" -- sh -c 'mkdir -p ~/.local/share/applications ~/.config &&
  printf "%s\n" "[Desktop Entry]" "Type=Application" "Name=Lab URI Catcher" "NoDisplay=true" \
    "Exec=/usr/local/bin/lab-uri-catcher %u" "MimeType=x-scheme-handler/http;x-scheme-handler/https;" \
    > ~/.local/share/applications/lab-uri-catcher.desktop &&
  printf "%s\n" "[Default Applications]" "x-scheme-handler/http=lab-uri-catcher.desktop" \
    "x-scheme-handler/https=lab-uri-catcher.desktop" > ~/.config/mimeapps.list'
step "taking its fresh snapshot"
snapshot_fresh "$VM"
fi
wait_for "$P" "$VM" "the VM agent" true
uid=$(vm id -u "$TESTER")
wait_for "$P" "$VM" "user@$uid.service" systemctl is-active -q "user@$uid.service"
wait_for "$P" "$VM" "tester's session bus" test -S "/run/user/$uid/bus"
# The in-VM helpers, pushed on every start so a warm VM never runs old copies.
inc file push --project "$P" "$here/in-session" "$VM/usr/local/bin/in-session" --mode 0755 </dev/null
tar -C "$here/exp" -cf - . | inc exec --project "$P" "$VM" -- sh -c 'mkdir -p /opt/exp && tar -xmf - -C /opt/exp && chmod +x /opt/exp/*'
step "ready: $VM ($(vm sh -c '. /etc/os-release; echo $PRETTY_NAME') $(vm uname -r))"
