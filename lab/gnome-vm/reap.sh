#!/usr/bin/env bash
# The lab VMs (GNOME, and the KDE VM) timeout, run every 10 minutes by a user systemd timer on the workstation (install-timer.sh).
# Needs no lock and no root: it only reads the locks and asks Erebus to stop a VM.
#
#   A RUNNING Cera VM (ind-cera-gnome-*, ind-cera-kde-*) with no lock holder, free for 2 hours (counted from its last release, or from
#   when this script first saw it free), is stopped. A stopped VM keeps its disk and its sign-ins; starting it again is
#   `incus start` and session.sh.
#   A lock held for more than 4 hours is noted as stale in the log, and left alone: only its holder releases it.
#
#   lab/gnome-vm/reap.sh [--dry-run] [VM …]      default: every ind-cera-gnome-* VM
#
# Environment (for tests): CERA_VM_IDLE_SECS (7200), CERA_VM_STALE_SECS (14400), CERA_VM_LOCK, CERA_VM_STATE.
# Writes one line per event to stdout (the unit appends it to ~/.local/state/cera-gnome-vm/reap.log); a quiet run
# writes nothing.
set -u
here=$(cd "$(dirname "$0")" && pwd)
. "$here/locklib.sh"
EREBUS_DIR=${EREBUS_DIR:-$HOME/developer/Private/erebus}
# A user service has a short PATH: the incus client comes from Homebrew here.
PATH=$PATH:/home/linuxbrew/.linuxbrew/bin
IDLE=${CERA_VM_IDLE_SECS:-7200}
STALE=${CERA_VM_STALE_SECS:-14400}
STATE=${CERA_VM_STATE:-$HOME/.local/state/cera-gnome-vm}
dry=false; [ "${1:-}" = --dry-run ] && { dry=true; shift; }
mkdir -p "$STATE"

log() { echo "$(date '+%F %H:%M:%S') $*"; }
inc() { timeout 120 "$EREBUS_DIR/bin/incus" "$@" </dev/null; }

list=$(inc list --project lab -f csv -c ns 2>&1) || { log "cannot list Erebus's VMs: $list"; exit 1; }
now=$(date +%s)

while IFS=, read -r vm status; do
  case "$vm" in ind-cera-gnome-*|ind-cera-kde-*) ;; *) continue ;; esac
  if [ $# -gt 0 ]; then case " $* " in *" $vm "*) ;; *) continue ;; esac; fi
  holder=$(lock_holder "$vm")
  rel="$CERA_VM_LOCK-released/$vm"
  if [ -n "$holder" ]; then
    age=$((now - $(lock_taken "$vm")))
    # A held lock needs no free-time count; the next release starts one.
    if [ "$age" -gt "$STALE" ]; then
      mark="$STATE/stale-$vm"
      if [ ! -e "$mark" ] || [ $((now - $(stat -c %Y "$mark"))) -gt 3600 ]; then
        log "STALE: $vm is held by $holder for $(lock_age "$age"); left alone (only $holder releases it)"
        touch "$mark"
      fi
    fi
    continue
  fi
  rm -f "$STATE/stale-$vm"
  [ "$status" = RUNNING ] || continue
  if [ ! -e "$rel" ]; then
    mkdir -p "$(dirname "$rel")" && touch "$rel"
    log "$vm is running and free, with no release time: counting from now"
    continue
  fi
  free=$((now - $(stat -c %Y "$rel")))
  [ "$free" -ge "$IDLE" ] || continue
  # The lock may have been taken in the last moments.
  [ -z "$(lock_holder "$vm")" ] || continue
  if $dry; then log "would stop $vm (free for $(lock_age "$free"))"; continue; fi
  # Incus' stop presses the power button, which Kinoite's login screen keeps for itself: the KDE VM is powered off
  # from inside, and stopped by force only if that has not ended in two minutes.
  case "$vm" in
    ind-cera-kde-*)
      inc exec --project lab "$vm" -- systemctl poweroff >/dev/null 2>&1 || true
      for _ in $(seq 24); do
        [ "$(inc list --project lab "$vm" -f csv -c s 2>/dev/null)" = STOPPED ] && break
        sleep 5
      done
      [ "$(inc list --project lab "$vm" -f csv -c s 2>/dev/null)" = STOPPED ] || inc stop --project lab -f "$vm" >/dev/null 2>&1 || true
      out=$(inc list --project lab "$vm" -f csv -c s 2>&1) ;;
    *) out=$(inc stop --project lab "$vm" 2>&1) && out=STOPPED ;;
  esac
  if [ "${out##*$'\n'}" = STOPPED ]; then log "stopped $vm (free for $(lock_age "$free"))"
  else log "could not stop $vm: $out"; fi
done <<< "$list"
