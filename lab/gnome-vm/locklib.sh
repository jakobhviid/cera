# The GNOME lab VMs' locks, one per VM. Sourced by lock.sh, common.sh and reap.sh, never run.
#
#   CERA_VMS       the GNOME VMs, in the order `lock.sh take NAME` tries them
#   CERA_KDE_VMS   the KDE VM (lab/kde-vm/): taken by name only, `lock.sh take NAME ind-cera-kde-1`, so a plain take
#                  never gives a KDE VM to a check that wants GNOME
#   CERA_VM_LOCK   the base path of the locks (default /tmp/cera-gnome-vm-lock)
#
# A VM's lock is a directory keyed by its name, with the holder in `owner` ("NAME HH:MM"; the file's mtime is when it
# was taken). The first VM keeps the base path itself, as it always had, so a holder from before several VMs existed
# is still seen; the others are <base>-<vm>. A release leaves its time in <base>-released/<vm> (the file's mtime), so
# reap.sh can count how long a VM has been free.

CERA_VMS=${CERA_VMS:-"ind-cera-gnome-1 ind-cera-gnome-2 ind-cera-gnome-3"}
CERA_KDE_VMS=${CERA_KDE_VMS:-"ind-cera-kde-1"}
CERA_ALL_VMS="$CERA_VMS $CERA_KDE_VMS"
CERA_VM_LOCK=${CERA_VM_LOCK:-/tmp/cera-gnome-vm-lock}

# lock_dir VM: where its lock is.
lock_dir() {
  if [ "$1" = "${CERA_VMS%% *}" ]; then echo "$CERA_VM_LOCK"; else echo "$CERA_VM_LOCK-$1"; fi
}

# lock_holder VM: the holder's name, empty when free.
lock_holder() { cut -d' ' -f1 "$(lock_dir "$1")/owner" 2>/dev/null; }

# lock_taken VM: when it was taken, in epoch seconds.
lock_taken() { stat -c %Y "$(lock_dir "$1")/owner" 2>/dev/null; }

# lock_vms_of NAME [VMS]: every VM of the list NAME holds (default: the GNOME VMs), one per line.
lock_vms_of() {
  local v
  for v in ${2:-$CERA_VMS}; do [ "$(lock_holder "$v")" = "$1" ] && echo "$v"; done
  return 0
}

# lock_age SECONDS: "1h20m".
lock_age() { printf '%dh%02dm' $(($1 / 3600)) $(($1 % 3600 / 60)); }
