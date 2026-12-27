#!/usr/bin/env bash
# Start a headless GNOME Shell for tester with one virtual monitor, and unlock its keyring (Vox Nubis's
# lab/gnome-vm/session.sh). Idempotent: restarts the shell. Starts the VM first if it is stopped (by reap.sh's
# timeout, or its last holder), keeping its disk and its sign-ins.
#
#   lab/gnome-vm/session.sh [WIDTHxHEIGHT]      (default 1280x800)
#   logs:  lab/gnome-vm/run-in-session.sh journalctl --user -u gnome-headless
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
size=${1:-1280x800}
if [ "$(state "$P" "$VM")" = STOPPED ]; then
  step "starting $VM (it was stopped; its disk and sign-ins are kept)"
  inc start --project "$P" "$VM" </dev/null
  wait_for "$P" "$VM" "the VM agent" true
fi
uid=$(vm id -u "$TESTER")
wait_for "$P" "$VM" "user@$uid.service" systemctl is-active -q "user@$uid.service"
wait_for "$P" "$VM" "tester's session bus" test -S "/run/user/$uid/bus"
is() { vm /usr/local/bin/in-session "$@"; }

step "session settings (no lock, no blanking, no animations, no hot corner, no welcome dialog)"
is gsettings set org.gnome.desktop.session idle-delay 0
is gsettings set org.gnome.desktop.screensaver lock-enabled false
is gsettings set org.gnome.desktop.interface enable-animations false
is gsettings set org.gnome.desktop.interface enable-hot-corners false
is gsettings set org.gnome.shell welcome-dialog-last-shown-version "'9999'"

is systemctl --user stop gnome-headless.service 2>/dev/null || true
is systemctl --user reset-failed gnome-headless.service 2>/dev/null || true
step "starting gnome-shell --headless --unsafe-mode --virtual-monitor $size"
is systemd-run --user --unit=gnome-headless --collect -E XDG_SESSION_TYPE=wayland -E XDG_CURRENT_DESKTOP=GNOME \
  gnome-shell --headless --unsafe-mode --virtual-monitor "$size"
wait_for "$P" "$VM" "the Wayland socket" test -S "/run/user/$uid/wayland-0"
wait_for "$P" "$VM" "org.gnome.Shell on the session bus" /usr/local/bin/in-session \
  gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
  --method org.freedesktop.DBus.Properties.Get org.gnome.Shell ShellVersion

# D-Bus-activated services take their environment from the user manager: hand them the display.
is systemctl --user set-environment WAYLAND_DISPLAY=wayland-0 XDG_SESSION_TYPE=wayland \
  XDG_SESSION_CLASS=user XDG_CURRENT_DESKTOP=GNOME

# The portals are bound to graphical-session.target, which only a real login brings up: a target of the lab's own
# binds it, so they start on demand as after a login.
step "the graphical session's target, for the portals"
inc exec --project "$P" "$VM" -- sh -c 'mkdir -p /etc/systemd/user && cat > /etc/systemd/user/lab-session.target' <<'UNIT'
[Unit]
Description=The lab's headless GNOME session (lab/gnome-vm/session.sh)
BindsTo=graphical-session.target
Before=graphical-session.target
UNIT
is systemctl --user daemon-reload
is systemctl --user start lab-session.target
is systemctl --user try-restart xdg-desktop-portal.service xdg-desktop-portal-gnome.service \
  xdg-desktop-portal-gtk.service xdg-document-portal.service

# No login unlocks the keyring here: unlock it by hand. Its password is the VM's own, a throwaway: the keyring holds
# only the lab accounts' key, and the VM is restored to its fresh snapshot (an empty keyring) on every up.sh.
step "unlocking the keyring"
is sh -c 'printf lab | gnome-keyring-daemon --replace --unlock --components=secrets >/dev/null'
wait_for "$P" "$VM" "the Secret Service on the session bus" /usr/local/bin/in-session \
  busctl --user status org.freedesktop.secrets

out=$(is gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
  --method org.gnome.Shell.Eval 'Main.overview.hide(); true')
[ "$out" = "(true, 'true')" ] || die "Eval failed (is --unsafe-mode on?): $out"
step "session up: $(is gdbus call --session --dest org.gnome.Shell --object-path /org/gnome/Shell \
  --method org.freedesktop.DBus.Properties.Get org.gnome.Shell ShellVersion)"
