#!/usr/bin/env bash
# The GNOME lab VMs' locks: one agent on a VM at a time, as the macOS VMs' locks (the mac-test-vm skill). Every other
# script here refuses to run unless CERA_VM_HOLDER names the holder of the VM it works on, so a check that is busy
# cannot be broken by mistake. There are several VMs (ind-cera-gnome-1, -2, -3, and the KDE VM ind-cera-kde-1, which
# only `take NAME ind-cera-kde-1` gives); an agent holds one at a time.
#
#   lab/gnome-vm/lock.sh take NAME        takes the first free VM; prints "TAKEN by NAME on <vm>", or BUSY and the holders
#   lab/gnome-vm/lock.sh take NAME VM     takes that VM (the KDE VM too: ind-cera-kde-1)
#   lab/gnome-vm/lock.sh release NAME     gives back whichever VM NAME holds (it stays running, for the next agent)
#   lab/gnome-vm/lock.sh who              every VM and its holder, or FREE
#
# Then run the scripts with the name: CERA_VM_HOLDER=NAME lab/gnome-vm/deploy.sh (or export it in the shell). They find
# the holder's VM by themselves; GNOME_VM names one only to be sure.
#
# Timeouts: reap.sh (a timer on the workstation) stops a VM free for 2 hours and notes a lock older than 4 hours as
# stale; it never breaks one (the lab-desktop-vm skill, "Several VMs, the lock and the timeout").
set -u
here=$(cd "$(dirname "$0")" && pwd)
. "$here/locklib.sh"
STALE_SECS=${CERA_VM_STALE_SECS:-14400}

# try_take NAME VM: mkdir is atomic.
try_take() {
  local d; d=$(lock_dir "$2")
  mkdir -p "$(dirname "$d")" && mkdir "$d" 2>/dev/null || return 1
  echo "$1 $(date +%H:%M)" > "$d/owner"
  echo "TAKEN by $1 on $2"
}

busy_line() { echo "$1 $(lock_holder "$1") since $(cut -d' ' -f2 "$(lock_dir "$1")/owner" 2>/dev/null)"; }

case "${1:-}" in
  take)
    name=${2:-}; want=${3:-}
    [ -n "$name" ] || { echo "usage: lock.sh take NAME [VM]" >&2; exit 2; }
    case "$name" in *[!A-Za-z0-9._-]*) echo "NAME is letters, digits, . _ - only" >&2; exit 2 ;; esac
    if [ -n "$want" ]; then
      case " $CERA_ALL_VMS " in *" $want "*) ;; *) echo "unknown VM '$want' (one of: $CERA_ALL_VMS)" >&2; exit 2 ;; esac
      [ "$(lock_holder "$want")" = "$name" ] && { echo "TAKEN by $name on $want"; exit 0; }
      try_take "$name" "$want" && exit 0
      echo "BUSY: $(busy_line "$want")"; exit 1
    fi
    held=$(lock_vms_of "$name" "$CERA_ALL_VMS" | head -1)
    [ -n "$held" ] && { echo "TAKEN by $name on $held"; exit 0; }
    for v in $CERA_VMS; do try_take "$name" "$v" && exit 0; done
    echo "BUSY: every VM is held:"; for v in $CERA_VMS; do echo "  $(busy_line "$v")"; done
    exit 1 ;;
  release)
    name=${2:-}
    [ -n "$name" ] || { echo "usage: lock.sh release NAME" >&2; exit 2; }
    mine=$(lock_vms_of "$name" "$CERA_ALL_VMS")
    if [ -z "$mine" ]; then echo "NOT YOURS: $name holds no VM"; exit 1; fi
    for v in $mine; do
      d=$(lock_dir "$v")
      mkdir -p "$CERA_VM_LOCK-released" && touch "$CERA_VM_LOCK-released/$v"
      rm -f "$d/owner"; rmdir "$d"
      echo "RELEASED $v (left running; stop it only if no one will need it for hours)"
    done ;;
  who)
    now=$(date +%s)
    for v in $CERA_ALL_VMS; do
      h=$(lock_holder "$v")
      if [ -z "$h" ]; then echo "$v FREE"; continue; fi
      age=$((now - $(lock_taken "$v")))
      echo "$v held by $h since $(cut -d' ' -f2 "$(lock_dir "$v")/owner") ($(lock_age "$age"))$([ "$age" -gt "$STALE_SECS" ] && echo ' STALE')"
    done ;;
  *) echo "usage: lock.sh take NAME [VM] | release NAME | who" >&2; exit 2 ;;
esac
