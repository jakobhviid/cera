#!/usr/bin/env bash
# Delete the KDE VM and its copy of the base disk (the holder's VM). The base volume stays. This drops the lab
# accounts' sign-ins on it: only for a rebuild.
#
#   CERA_VM_HOLDER=NAME lab/kde-vm/down.sh
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
if [ -n "$(state "$P" "$VM")" ]; then
  inc delete --project "$P" -f "$VM" </dev/null
  step "deleted $VM"
else
  step "$VM does not exist"
fi
if [ -n "$(inc storage volume list "$POOL" --project "$P" -f csv -c n "^$VM\$" </dev/null)" ]; then
  inc storage volume delete "$POOL" "$VM" --project "$P" </dev/null
  step "deleted its disk, volume $VM"
fi
