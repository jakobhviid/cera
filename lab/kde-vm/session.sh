#!/usr/bin/env bash
# Start a headless Plasma session for tester: KWin's virtual backend with one output, and plasmashell in it (the
# panel, the system tray and the notification server), on tester's lingering systemd --user manager, then the
# portals with KDE's backend. Every app has accessibility on (act.py drives them through it), and KWin takes
# screenshots without asking (shot.sh). Idempotent: restarts the session; a stopped VM is started first.
#
#   lab/kde-vm/session.sh [WIDTHxHEIGHT]      (default 1440x900)
#   logs:  lab/kde-vm/run-in-session.sh journalctl --user -u plasma-headless
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
size=${1:-1440x900}
# Starts the VM first if it is stopped (by reap.sh's timeout, or its last holder), keeping its disk and its sign-ins.
if [ "$(state "$P" "$VM")" = STOPPED ]; then
  step "starting $VM (it was stopped; its disk and sign-ins are kept)"
  inc start --project "$P" "$VM" </dev/null
  wait_for "$P" "$VM" "the Incus agent" true
  wait_for "$P" "$VM" "the boot to finish" sh -c 'case $(systemctl is-system-running) in running|degraded) exit 0 ;; *) exit 1 ;; esac'
fi
# The helpers as this checkout has them, each start.
inc file push --project "$P" "$here/in-session" "$VM/usr/local/bin/in-session" --mode 0755 </dev/null
for helper in act.py input.py; do inc file push --project "$P" "$here/$helper" "$VM/usr/local/bin/$helper" --mode 0755 </dev/null; done
uid=$(vm id -u "$TESTER")
wait_for "$P" "$VM" "user@$uid.service" systemctl is-active -q "user@$uid.service"
wait_for "$P" "$VM" "tester's session bus" test -S "/run/user/$uid/bus"
is() { vm /usr/local/bin/in-session "$@"; }
# What a Plasma login provides, for the session and for every app D-Bus or systemd starts later (the portals, kded,
# Dolphin, an app started with run-in-session.sh -d), which take their environment from the user manager.
environment=(XDG_CURRENT_DESKTOP=KDE KDE_FULL_SESSION=true KDE_SESSION_VERSION=6 XDG_SESSION_TYPE=wayland
             XDG_SESSION_DESKTOP=KDE XDG_SESSION_CLASS=user WAYLAND_DISPLAY=wayland-0
             QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1 KWIN_SCREENSHOT_NO_PERMISSION_CHECKS=1)
step "session settings (no screen locking)"
is kwriteconfig6 --file kscreenlockerrc --group Daemon --key Autolock false
# Plasma Welcome opens over everything in a first session unless it has seen this Plasma.
plasma_version=$(vm rpm -q --qf '%{VERSION}' plasma-workspace)
is kwriteconfig6 --file plasma-welcomerc --group General --key LastSeenVersion "$plasma_version"
is systemctl --user set-environment "${environment[@]}"
is systemctl --user stop plasma-headless.service 2>/dev/null || true
is systemctl --user reset-failed plasma-headless.service 2>/dev/null || true
unit_environment=()
for variable in "${environment[@]}"; do unit_environment+=(-E "$variable"); done
step "starting kwin_wayland --virtual $size, with plasmashell"
is systemd-run --user --unit=plasma-headless --collect "${unit_environment[@]}" \
  kwin_wayland --virtual --width "${size%x*}" --height "${size#*x}" --no-lockscreen --xwayland \
  --exit-with-session plasmashell
wait_for "$P" "$VM" "the Wayland socket" test -S "/run/user/$uid/wayland-0"
# One fake input device held for the session: the VM has no mouse, so without it the seat loses its pointer whenever an
# input.py call ends, and GTK 4 crashes on a scroll event it still holds from the device gone (input.py, "hold").
is systemctl --user stop lab-input-hold.service 2>/dev/null || true
is systemctl --user reset-failed lab-input-hold.service 2>/dev/null || true
is systemd-run --user --unit=lab-input-hold --collect -E WAYLAND_DISPLAY=wayland-0 /usr/local/bin/input.py hold
wait_for "$P" "$VM" "plasmashell on the session bus" /usr/local/bin/in-session busctl --user status org.kde.plasmashell
wait_for "$P" "$VM" "the notification server" /usr/local/bin/in-session busctl --user status org.freedesktop.Notifications

# The portals are bound to graphical-session.target, which only a real login brings up (it refuses a manual start):
# a target of the lab's own binds it, as lab/gnome-vm/session.sh does. Restarting the session restarts the portals
# already running, so they reach the new display.
step "the graphical session's target, for the portals"
inc exec --project "$P" "$VM" -- sh -c 'mkdir -p /etc/systemd/user && cat > /etc/systemd/user/lab-session.target' <<'UNIT'
[Unit]
Description=The lab's headless Plasma session (lab/kde-vm/session.sh)
BindsTo=graphical-session.target
Before=graphical-session.target
UNIT
is systemctl --user daemon-reload
is systemctl --user start lab-session.target
is systemctl --user try-restart xdg-desktop-portal.service plasma-xdg-desktop-portal-kde.service \
  xdg-document-portal.service xdg-permission-store.service
wait_for "$P" "$VM" "xdg-desktop-portal on the session bus" /usr/local/bin/in-session \
  gdbus call --session --dest org.freedesktop.portal.Desktop --object-path /org/freedesktop/portal/desktop \
  --method org.freedesktop.DBus.Properties.Get org.freedesktop.portal.Settings version
step "session up: $(is plasmashell --version 2>/dev/null)"
