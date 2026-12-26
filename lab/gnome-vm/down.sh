#!/usr/bin/env bash
# Delete the VM (GNOME_VM, default ind-cera-gnome-1). Touches nothing else.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
case "$VM" in ind-cera-gnome-*) ;; *) die "refusing to delete '$VM': not Cera's GNOME VM" ;; esac
if [ -n "$(state "$P" "$VM")" ]; then
  inc delete --project "$P" -f "$VM" </dev/null
  step "deleted $VM"
else
  step "$VM does not exist"
fi
