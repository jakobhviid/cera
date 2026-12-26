# Warm lab instances, as Vox Nubis keeps its own (its lab/warm.sh). Sourced after lib/erebus.sh, with P set.
#
# The VM stays up between checks for days and carries user.expires; once built it gets a stateless snapshot, "fresh",
# taken while stopped, and each start restores it, so a check never sees an earlier one's leftovers. Unlike Vox
# Nubis's, the sweep touches Cera's own instances alone (ind-cera-*): the lab project is shared with other projects.

WARM_HOURS=${WARM_HOURS:-72}
FRESH_SNAPSHOT=fresh

expires_at() { date -u -d "+$WARM_HOURS hours" +%FT%TZ; }

renew() { inc config set --project "$P" "$1" user.expires="$(expires_at)" </dev/null; }

# Delete Cera's expired instances (ind-cera-*), never one with user.keep=true or without an expiry.
sweep_expired() {
  local now name expires
  now=$(date -u +%s)
  for name in $(inc list --project "$P" -f csv -c n </dev/null 2>/dev/null); do
    case "$name" in ind-cera-*) ;; *) continue ;; esac
    [ "$(inc config get --project "$P" "$name" user.keep </dev/null 2>/dev/null)" = true ] && continue
    expires=$(inc config get --project "$P" "$name" user.expires </dev/null 2>/dev/null)
    [ -n "$expires" ] || continue
    if [ "$(date -u -d "$expires" +%s 2>/dev/null || echo "$now")" -lt "$now" ]; then
      inc delete --project "$P" -f "$name" </dev/null && step "deleted $name (expired $expires)"
    fi
  done
}

has_fresh() {
  inc snapshot list --project "$P" "$1" -f csv,noheader -c n </dev/null 2>/dev/null | grep -qx "$FRESH_SNAPSHOT"
}

# Back to the fresh snapshot and started; the snapshot restores the config too, so the expiry is renewed after it.
restore_fresh() {
  inc stop --project "$P" -f "$1" </dev/null 2>/dev/null || true
  inc snapshot restore --project "$P" "$1" "$FRESH_SNAPSHOT" </dev/null
  renew "$1"
  inc start --project "$P" "$1" </dev/null
}

# The fresh snapshot of an instance set up: stopped, so the disk is consistent; then started again.
snapshot_fresh() {
  inc stop --project "$P" "$1" </dev/null
  inc snapshot delete --project "$P" "$1" "$FRESH_SNAPSHOT" </dev/null 2>/dev/null || true
  inc snapshot create --project "$P" "$1" "$FRESH_SNAPSHOT" </dev/null
  inc start --project "$P" "$1" </dev/null
}
