#!/usr/bin/env bash
# Install (or update) the timeout timer for the GNOME lab VMs on this workstation: a user systemd timer, no root.
# The script and its library are copied to ~/.local/share/cera-gnome-vm/, so the timer outlives any worktree; run
# this again after reap.sh or locklib.sh changes.
#
#   lab/gnome-vm/install-timer.sh
#   systemctl --user list-timers cera-gnome-vm-reap.timer
#   tail ~/.local/state/cera-gnome-vm/reap.log
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
app=$HOME/.local/share/cera-gnome-vm
units=$HOME/.config/systemd/user
mkdir -p "$app" "$units" "$HOME/.local/state/cera-gnome-vm"
install -m 0755 "$here/reap.sh" "$app/reap.sh"
install -m 0644 "$here/locklib.sh" "$app/locklib.sh"
install -m 0644 "$here/cera-gnome-vm-reap.service" "$here/cera-gnome-vm-reap.timer" "$units/"
systemctl --user daemon-reload
systemctl --user enable --now cera-gnome-vm-reap.timer
systemctl --user list-timers cera-gnome-vm-reap.timer --no-pager
