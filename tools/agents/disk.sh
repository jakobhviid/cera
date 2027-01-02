# The disk guard, sourced by gate.sh and merge.sh: no build starts that would fill /var. On 2027-01-02 at 20:07 UTC
# the disk reached 371 MB free and a write failed: a gate writes 25 GB or more.
#
# disk_guard: below CERA_DISK_LOW_GB (80) free, tools/agents/worktree.sh disk drops spare worktrees' builds (to that
# floor, oldest first); still below CERA_DISK_FLOOR_GB (40), it waits, checking every CERA_DISK_POLL seconds (60) and
# saying each time why, instead of starting a build that fills the disk. Settings for the tests: CERA_FREE_GB_CMD (a
# command printing the free GB), CERA_WORKTREE_SH (the script to run), CERA_DISK_PATH (the disk, default /var/home).

DISK_HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

disk_free_gb() {
    if [ -n "${CERA_FREE_GB_CMD:-}" ]; then
        $CERA_FREE_GB_CMD
    else
        df --output=avail -BG "${CERA_DISK_PATH:-/var/home}" | tail -n 1 | tr -dc '0-9'
    fi
}

disk_guard() {
    local low=${CERA_DISK_LOW_GB:-80} floor=${CERA_DISK_FLOOR_GB:-40} free
    free=$(disk_free_gb)
    [ "${free:-0}" -ge "$low" ] && return 0
    echo "disk: $free GB free on /var, under $low GB: dropping spare worktrees' builds (tools/agents/worktree.sh disk)"
    CERA_MIN_FREE_GB=$low "${CERA_WORKTREE_SH:-$DISK_HERE/worktree.sh}" disk
    while free=$(disk_free_gb); [ "${free:-0}" -lt "$floor" ]; do
        echo "disk: $(date -u +%H:%MZ) $free GB free on /var, under $floor GB: waiting before building (a gate writes 25 GB or more; free space or release a worktree), checking again in ${CERA_DISK_POLL:-60} s"
        sleep "${CERA_DISK_POLL:-60}"
    done
    echo "disk: $free GB free on /var: building"
}
