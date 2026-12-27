#!/usr/bin/env bash
# The GNOME lab VM's lock: one agent on the VM at a time, as the macOS VMs' locks (the mac-test-vm skill). Every other
# script here refuses to run unless CERA_VM_HOLDER names the lock's holder, so a check that is busy cannot be broken by
# mistake.
#
#   lab/gnome-vm/lock.sh take NAME      takes it (mkdir is atomic); prints TAKEN, or BUSY and the holder, and fails
#   lab/gnome-vm/lock.sh release NAME   gives it back; only its holder can
#   lab/gnome-vm/lock.sh who            the holder, or FREE
#
# Then run the scripts with the name: CERA_VM_HOLDER=NAME lab/gnome-vm/deploy.sh (or export it in the shell).
set -u
LOCK=${CERA_VM_LOCK:-/tmp/cera-gnome-vm-lock}
case "${1:-}" in
  take)
    [ -n "${2:-}" ] || { echo "usage: lock.sh take NAME" >&2; exit 2; }
    if mkdir "$LOCK" 2>/dev/null; then echo "$2 $(date +%H:%M)" > "$LOCK/owner"; echo "TAKEN by $2"
    else echo "BUSY: $(cat "$LOCK/owner" 2>/dev/null)"; exit 1; fi ;;
  release)
    if [ "$(cut -d' ' -f1 "$LOCK/owner" 2>/dev/null)" = "${2:-}" ]; then rm -f "$LOCK/owner"; rmdir "$LOCK"; echo RELEASED
    else echo "NOT YOURS: $(cat "$LOCK/owner" 2>/dev/null || echo FREE)"; exit 1; fi ;;
  who) cat "$LOCK/owner" 2>/dev/null || echo FREE ;;
  *) echo "usage: lock.sh take NAME | release NAME | who" >&2; exit 2 ;;
esac
