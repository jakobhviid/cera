# Shared settings for the kde-vm scripts (adapted from Vox Nubis's lab/kde-vm). Sourced, not run.
#
#   KDE_VM      the VM (default: the VM the lock's holder, CERA_VM_HOLDER, has taken)
#   KDE_BASE    the kept Fedora Kinoite disk the VM is copied from (default ind-vox-kde-base, built by Vox Nubis's
#               lab/kde-vm/build-image.sh: the lab project's one Kinoite, so Cera makes none of its own)
#   EREBUS_DIR  path to the erebus repo (default: an erebus checkout next to this repository)
#
# The lab's projects share the default project's image store, where the lab key may add an image but not remove it,
# so Kinoite is kept as a custom block volume and the VM boots a copy of it, as Vox Nubis's and Verso's do.
EREBUS_DIR=${EREBUS_DIR:-$(cd "$(dirname "$0")/../../.." && pwd)/erebus}
[ -f "$EREBUS_DIR/lib/erebus.sh" ] || { echo "no lib/erebus.sh in EREBUS_DIR=$EREBUS_DIR" >&2; exit 1; }
export EREBUS_DIR
# lib/erebus.sh gives us inc (the bin/incus wrapper), step, die, state, wait_for, wait_cloud_init.
. "$EREBUS_DIR/lib/erebus.sh"

# The one lock of the GNOME VMs (lab/gnome-vm/lock.sh, locklib.sh) covers this VM too: every script here runs only on
# a VM its holder, CERA_VM_HOLDER, has locked.
. "$(dirname "${BASH_SOURCE[0]}")/../gnome-vm/locklib.sh"
if [ -n "${KDE_VM:-}" ]; then
  VM=$KDE_VM
  [ -n "${CERA_VM_HOLDER:-}" ] && [ "$(lock_holder "$VM")" = "$CERA_VM_HOLDER" ] || {
    echo "the lock of $VM is $(lock_holder "$VM" | grep . || echo free), not CERA_VM_HOLDER=${CERA_VM_HOLDER:-}: take it with lab/gnome-vm/lock.sh take NAME $VM and run with CERA_VM_HOLDER=NAME" >&2
    exit 1; }
else
  VM=$(lock_vms_of "${CERA_VM_HOLDER:-}" "$CERA_KDE_VMS" | head -1)
  [ -n "${CERA_VM_HOLDER:-}" ] && [ -n "$VM" ] || {
    echo "CERA_VM_HOLDER=${CERA_VM_HOLDER:-} holds no KDE VM: take one with lab/gnome-vm/lock.sh take NAME ind-cera-kde-1 and run with CERA_VM_HOLDER=NAME" >&2
    exit 1; }
fi
case "$VM" in ind-cera-kde-*) ;; *) echo "'$VM' is not an ind-cera-kde-* VM" >&2; exit 1 ;; esac

P=lab
POOL=local
BASE=${KDE_BASE:-ind-vox-kde-base}
TESTER=tester
# vm <cmd …>: a command as root in the VM, never reading our stdin.
vm() { inc exec --project "$P" "$VM" -- "$@" </dev/null; }
