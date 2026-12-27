# Shared settings for the gnome-vm scripts (from Vox Nubis's lab). Sourced, not run.
#
#   GNOME_VM    instance name (default: the VM the lock's holder, CERA_VM_HOLDER, has taken)
#   EREBUS_DIR  path to the erebus repo (default: an erebus checkout next to this repository)

EREBUS_DIR=${EREBUS_DIR:-$(cd "$(dirname "$0")/../../.." && pwd)/erebus}
[ -f "$EREBUS_DIR/lib/erebus.sh" ] || { echo "no lib/erebus.sh in EREBUS_DIR=$EREBUS_DIR" >&2; exit 1; }
# lib/erebus.sh gives inc (the bin/incus wrapper), step, die, state, wait_for, wait_cloud_init.
. "$EREBUS_DIR/lib/erebus.sh"

# The VMs' locks (lock.sh): every script that sources this one runs only on a VM its holder has locked, the holder
# named in CERA_VM_HOLDER. GNOME_VM, when set, names the VM and must be one the holder has; when unset, the holder's
# VM is found from the locks.
. "$(dirname "${BASH_SOURCE[0]}")/locklib.sh"
if [ -n "${GNOME_VM:-}" ]; then
  VM=$GNOME_VM
  [ -n "${CERA_VM_HOLDER:-}" ] && [ "$(lock_holder "$VM")" = "$CERA_VM_HOLDER" ] || {
    echo "the lock of $VM is $(lock_holder "$VM" | grep . || echo free), not CERA_VM_HOLDER=${CERA_VM_HOLDER:-}: take a VM with lab/gnome-vm/lock.sh take NAME and run with CERA_VM_HOLDER=NAME" >&2
    exit 1; }
else
  VM=$(lock_vms_of "${CERA_VM_HOLDER:-}" | head -1)
  [ -n "${CERA_VM_HOLDER:-}" ] && [ -n "$VM" ] || {
    echo "CERA_VM_HOLDER=${CERA_VM_HOLDER:-} holds no GNOME VM: take one with lab/gnome-vm/lock.sh take NAME and run with CERA_VM_HOLDER=NAME" >&2
    exit 1; }
fi

P=lab
TESTER=tester

# vm <cmd …>: a command as root in the VM, never reading our stdin.
vm() { inc exec --project "$P" "$VM" -- "$@" </dev/null; }
