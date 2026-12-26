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
vm /usr/local/bin/in-session "$@"
