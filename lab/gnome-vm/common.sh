# Shared settings for the gnome-vm scripts (from Vox Nubis's lab). Sourced, not run.
#
#   GNOME_VM    instance name (default ind-cera-gnome-1)
#   EREBUS_DIR  path to the erebus repo (default: an erebus checkout next to this repository)

EREBUS_DIR=${EREBUS_DIR:-$(cd "$(dirname "$0")/../../.." && pwd)/erebus}
[ -f "$EREBUS_DIR/lib/erebus.sh" ] || { echo "no lib/erebus.sh in EREBUS_DIR=$EREBUS_DIR" >&2; exit 1; }
# lib/erebus.sh gives inc (the bin/incus wrapper), step, die, state, wait_for, wait_cloud_init.
. "$EREBUS_DIR/lib/erebus.sh"

# The VM's lock (lock.sh): every script that sources this one runs only for the lock's holder, named in CERA_VM_HOLDER.
CERA_VM_LOCK=${CERA_VM_LOCK:-/tmp/cera-gnome-vm-lock}
holder=$(cut -d' ' -f1 "$CERA_VM_LOCK/owner" 2>/dev/null)
if [ -z "$holder" ] || [ "$holder" != "${CERA_VM_HOLDER:-}" ]; then
  echo "the GNOME VM's lock is ${holder:-free}: take it with lab/gnome-vm/lock.sh take NAME and run with CERA_VM_HOLDER=NAME" >&2
  exit 1
fi

P=lab
VM=${GNOME_VM:-ind-cera-gnome-1}
TESTER=tester

# vm <cmd …>: a command as root in the VM, never reading our stdin.
vm() { inc exec --project "$P" "$VM" -- "$@" </dev/null; }
