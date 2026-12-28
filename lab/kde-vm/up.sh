#!/usr/bin/env bash
# Boot Cera's KDE VM on Erebus from a copy of Fedora Kinoite's base disk (common.sh: KDE_BASE): a stock Kinoite with
# KDE Plasma 6, plus what a Cera build links that Kinoite lacks (WebKitGTK 6, libspelling), layered with rpm-ostree.
# The user `tester` (uid 1000, home /var/home/tester as Kinoite makes it) has linger.
#
#   CERA_VM_HOLDER=NAME lab/kde-vm/up.sh [--fresh]      on the KDE VM the holder has taken
#
# A warm VM gets its disk back from the snapshot taken once it was set up (about 30 s; it signs the VM out, as the
# GNOME VMs' up.sh does); --fresh, or none, copies the base again and sets it up (a few minutes). Next: session.sh
# starts the headless Plasma session. A VM already running with its sign-ins needs neither: session.sh is enough.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
build=false; [ "${1:-}" = --fresh ] && build=true
. "$here/../warm.sh"
sweep_expired
sweep_expired_volumes

booted() {
  wait_for "$P" "$VM" "the Incus agent" true
  wait_for "$P" "$VM" "the boot to finish" sh -c \
    'case $(systemctl is-system-running) in running|degraded) exit 0 ;; *) exit 1 ;; esac'
}

# Incus' stop presses the power button, which Kinoite's login screen (SDDM, Plasma's power management) keeps for
# itself, and the stop waits forever: the system is told to power off instead.
power_off() {
  local deadline
  vm systemctl poweroff || true
  deadline=$(( $(date +%s) + 120 ))
  until [ "$(state "$P" "$VM")" = STOPPED ]; do
    [ "$(date +%s)" -lt "$deadline" ] || { inc stop --project "$P" -f "$VM" </dev/null; break; }
    sleep 2
  done
}

if ! $build && [ -n "$(state "$P" "$VM")" ] && has_fresh_volume "$VM"; then
  step "restoring $VM's disk to its fresh snapshot"
  power_off
  restore_fresh_volume "$VM"
  renew "$VM"
  inc start --project "$P" "$VM" </dev/null
  booted
else
  if [ -n "$(state "$P" "$VM")" ]; then
    step "deleting $VM to build it again"
    inc delete --project "$P" -f "$VM" </dev/null
  fi
  if [ -n "$(inc storage volume list "$POOL" --project "$P" -f csv -c n "^$VM\$" </dev/null)" ]; then
    inc storage volume delete "$POOL" "$VM" --project "$P" </dev/null
  fi
  built=$(inc storage volume get "$POOL" "$BASE" --project "$P" user.kinoite.version </dev/null 2>/dev/null) \
    || die "no $BASE volume: run lab/kde-vm/build-image.sh of Vox Nubis's repository (../vox-nubis)"

  # The VM's disk is a copy of the base (a btrfs snapshot, instant), named like the VM; down.sh deletes it. The
  # instance's own root disk stays empty; the firmware boots Kinoite's disk first. user.keep, as the GNOME VMs 2 and
  # up have: no sweep loses the sign-ins; the reap timer (reap.sh) stops it when free, and down.sh deletes it.
  step "launching $VM: Fedora Kinoite $built, 4 vCPU, 6 GiB"
  inc storage volume copy "$POOL/$BASE" "$POOL/$VM" --project "$P" </dev/null >/dev/null
  inc storage volume set "$POOL" "$VM" user.keep=true --project "$P" </dev/null
  inc init --empty --vm "$VM" --project "$P" -c limits.cpu=4 -c limits.memory=6GiB -c user.keep=true \
    -c user.expires="$(expires_at)" -c security.secureboot=false -d root,size=1GiB </dev/null >/dev/null
  inc config device add --project "$P" "$VM" kinoite disk pool="$POOL" source="$VM" boot.priority=10 </dev/null >/dev/null
  inc start --project "$P" "$VM" </dev/null
  booted
  step "booted: $(vm sh -c '. /etc/os-release; echo $PRETTY_NAME') $(vm uname -r)"

  # As Fedora's installer makes the first user: uid 1000, in wheel, its home under /var/home (Kinoite's useradd).
  vm sh -c "id $TESTER >/dev/null 2>&1 || useradd -m -G wheel $TESTER; loginctl enable-linger $TESTER"
  uid=$(vm id -u "$TESTER")
  wait_for "$P" "$VM" "user@$uid.service" systemctl is-active -q "user@$uid.service"

  # What a Cera build links (ldd), and Kinoite lacks: layered with rpm-ostree, which takes a reboot to apply. Cera's
  # window is GTK 4 and libadwaita (Kinoite has both), WebKitGTK 6 for message bodies, libspelling for the composer,
  # and OpenSSL 3 only so a 0.1.0 beta, built before Cera carried its own OpenSSL, can still be tried (openssl3-libs keeps
  # the old libcrypto.so.3 that Fedora 45 replaced with OpenSSL 4).
  step "rpm-ostree install webkitgtk6.0 libspelling openssl3-libs, then a reboot"
  vm sh -c 'rpm-ostree install --idempotent --allow-inactive -y webkitgtk6.0 libspelling openssl3-libs >/var/log/rpm-ostree-cera.log 2>&1' \
    || die "rpm-ostree install failed (/var/log/rpm-ostree-cera.log in $VM)"
  power_off
  inc start --project "$P" "$VM" </dev/null
  booted

  # There is no browser: an address the app opens (Proton's sign-in page) is written to ~/opened-uris instead, to be
  # opened in a browser that has the lab accounts' web sessions (the lab-kde-vm skill says how).
  inc exec --project "$P" "$VM" -- sh -c 'cat > /usr/local/bin/lab-uri-catcher && chmod 0755 /usr/local/bin/lab-uri-catcher' <<'SH'
#!/bin/sh
# Writes an address the session opens to ~/opened-uris (lab/kde-vm/up.sh).
printf '%s\n' "$1" >> "$HOME/opened-uris"
SH
  vm runuser -u "$TESTER" -- sh -c 'mkdir -p ~/.local/share/applications ~/.config &&
    printf "%s\n" "[Desktop Entry]" "Type=Application" "Name=Lab URI Catcher" "NoDisplay=true" \
      "Exec=/usr/local/bin/lab-uri-catcher %u" "MimeType=x-scheme-handler/http;x-scheme-handler/https;" \
      > ~/.local/share/applications/lab-uri-catcher.desktop &&
    printf "%s\n" "[Default Applications]" "x-scheme-handler/http=lab-uri-catcher.desktop" \
      "x-scheme-handler/https=lab-uri-catcher.desktop" > ~/.config/mimeapps.list'

  step "taking its disk's fresh snapshot"
  power_off
  snapshot_fresh_volume "$VM"
  inc start --project "$P" "$VM" </dev/null
  booted
fi
# Nothing updates the system or the Flatpaks during a check.
vm sh -c 'for timer in rpm-ostreed-automatic.timer flatpak-system-update.timer; do systemctl stop "$timer" 2>/dev/null || true; done'

uid=$(vm id -u "$TESTER")
wait_for "$P" "$VM" "user@$uid.service" systemctl is-active -q "user@$uid.service"
wait_for "$P" "$VM" "tester's session bus" test -S "/run/user/$uid/bus"
# The in-VM helpers, pushed on every start so a warm VM never runs old copies. /usr/local is a link into /var on
# Kinoite, so it is writable.
inc file push --project "$P" "$here/in-session" "$VM/usr/local/bin/in-session" --mode 0755 </dev/null
for helper in act.py input.py; do
  inc file push --project "$P" "$here/$helper" "$VM/usr/local/bin/$helper" --mode 0755 </dev/null
done
step "ready: $VM ($(vm sh -c '. /etc/os-release; echo $PRETTY_NAME'), Plasma $(vm rpm -q --qf '%{VERSION}' plasma-workspace))"
