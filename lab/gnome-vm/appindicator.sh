#!/usr/bin/env bash
# Put GNOME's AppIndicator extension on a lab VM and enable it for every user, so Cera's tray icon (a
# StatusNotifierItem) shows in the top bar as on a real desktop: stock GNOME shows none. Idempotent, and safe on a VM
# whose sign-ins must survive (it touches no user data); up.sh runs it before the fresh snapshot, so a rebuilt VM has
# it, and it is how a running VM gets it without a rebuild. Never run up.sh on an existing VM for this.
#
# The enabling is a dconf default of the system (a "local" database every user's profile reads), not tester's own
# setting, so it needs no session. A running shell reads enabled-extensions only at start: session.sh restarts it.
#
#   CERA_VM_HOLDER=NAME lab/gnome-vm/appindicator.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
vm sh -c 'dnf -y install gnome-shell-extension-appindicator >/var/log/gnome-vm-appindicator.log 2>&1 \
  || { tail -20 /var/log/gnome-vm-appindicator.log; exit 1; }'
inc exec --project "$P" "$VM" -- sh -c 'mkdir -p /etc/dconf/db/local.d && cat > /etc/dconf/db/local.d/10-cera-appindicator && dconf update' <<'CONF'
[org/gnome/shell]
enabled-extensions=['appindicatorsupport@rgcjonas.gmail.com']
CONF
step "AppIndicator on $VM (enabled for the next shell start: lab/gnome-vm/session.sh)"
