#!/usr/bin/env bash
# Synthetic input in the headless session (exp/input.sh in the VM, which runs as root and reaches the session itself).
#
#   lab/gnome-vm/input.sh click 640 571
#   lab/gnome-vm/input.sh type hello
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
vm /opt/exp/input.sh "$@"
