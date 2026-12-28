#!/usr/bin/env bash
# Run a command as tester inside the headless GNOME session (session bus, XDG_RUNTIME_DIR and WAYLAND_DISPLAY set).
# Single-quote ~ and $HOME so they expand inside the VM.
#
#   lab/gnome-vm/run-in-session.sh -d /opt/cera/cera     # a GUI app, detached
#   lab/gnome-vm/run-in-session.sh sh -c 'cat ~/opened-uris'
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
[ $# -gt 0 ] || die "usage: $0 [-d] <command …>"
# A keyring daemon started again (by D-Bus or its socket, after the first one exited) begins locked, and Cera then
# finds no key ("No user secret found"): before an app is started, unlock the login collection if it is locked, as
# session.sh does, or if its state cannot be read.
if [ "$1" = -d ]; then
  locked=$(vm /usr/local/bin/in-session busctl --user get-property org.freedesktop.secrets \
    /org/freedesktop/secrets/collection/login org.freedesktop.Secret.Collection Locked 2>/dev/null || true)
  if [ "$locked" != "b false" ]; then
    step "unlocking the keyring (it was ${locked:-unreadable})"
    vm /usr/local/bin/in-session sh -c 'printf lab | gnome-keyring-daemon --replace --unlock --components=secrets >/dev/null'
  fi
fi
vm /usr/local/bin/in-session "$@"
