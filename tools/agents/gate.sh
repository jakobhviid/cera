#!/bin/bash
# The green gate (AGENTS.md, "The green gate") for one worktree, in the toolbox `cera`, under the machine's one gate
# lock, with the app's GTK tests under a broadway display (without a display they skip, and the gate would pass them
# unseen). Prints `GATING <dir> at <commit> on <branch>` first and `GATE-GREEN` last, only when every step passed.
#
#   tools/agents/gate.sh [worktree] [--held]   # default: the current directory's checkout; --held: the caller holds
#                                              # slot 1's lock already (an older script's way)
#
# One gate at a time on this machine: several at once exhaust the toolbox's task limit (EAGAIN) and wedge each other.
# Never hold the lock for a loop of your own; build once under it, then run the built test binary without it.
set -u
DIR=.; HELD=
for a in "$@"; do case $a in --held) HELD=1 ;; *) DIR=$a ;; esac; done
W=$(cd "$DIR" && git rev-parse --show-toplevel) || exit 1
# Two gate slots, each its own toolbox (the task limit is per container), so two gates run at once and never share a
# toolbox with an agent's own builds, which run in `cera`: slot 1 is the toolbox `cera-2` under gate-slot-2.lock, slot 2
# `cera-3` under gate-slot-3.lock, both clones of `cera` (`podman container commit cera <image>`, `toolbox create -i <image>
# cera-2`, the same for cera-3). Without the clones the gate runs in `cera` under gate.lock.
# Each toolbox's task limit is raised from podman's 2048 (`podman update --pids-limit 8192 cera-2`, the same for cera-3 and cera,
# 2026-12-30): the SDK's runtimes start blocking threads for SQLite, and the core tests reached 2048 on a 14-core
# machine (EAGAIN, "Resource temporarily unavailable", in views:: and public_key:: tests).
# The locks live where a wipe of ~/scratch cannot take them.
DIRL=${CERA_AGENTS_STATE:-$HOME/.local/state/cera-agents}
mkdir -p "$DIRL"
BOXES=()
for b in cera-2 cera-3; do toolbox list --containers 2>/dev/null | grep -qw "$b" && BOXES+=("$b"); done
[ ${#BOXES[@]} -gt 0 ] || BOXES=(cera)
SLOTS=${#BOXES[@]}
slot_box() { echo "${BOXES[$(($1 - 1))]}"; }
slot_lock() { local b; b=$(slot_box "$1"); [ "$b" = cera ] && echo "${CERA_GATE_LOCK:-$DIRL/gate.lock}" || echo "$DIRL/gate-slot-${b#cera-}.lock"; }
# What toolbox starts never inherits a lock: on 2026-12-30 toolbox's own p11-kit-server, started by a gate's toolbox
# run, kept fd 9 and so held gate-2.lock for good, and every gate queued on the other slot. The locks are renamed
# gate-slot-N.lock since, so the old holder no longer matters.
tb() { toolbox run "$@" 8>&- 9>&-; }
TB=cera
if [ -z "$HELD" ]; then
    got=
    while [ -z "$got" ]; do
        for i in $(seq 1 "$SLOTS"); do
            exec 9>"$(slot_lock "$i")"
            if flock -n 9; then got=$i; TB=$(slot_box "$i"); break; fi
            exec 9>&-
        done
        [ -n "$got" ] || sleep 15
    done
fi
cd "$W" || exit 1
echo "GATING $W at $(git rev-parse --short HEAD) on $(git branch --show-current) (toolbox $TB)"
# A clean checkout's tree, once green, is written down: tools/agents/merge.sh gates no tree twice.
START=$(git rev-parse HEAD); CLEAN=; [ -z "$(git status --porcelain)" ] && CLEAN=1
NAME=$(basename "$W")
# No new per-flow Budget in guard.rs: a flow's requests are counted in requests.rs, each named (AGENTS.md; ARCHITECTURE.md,
# "Counting requests"). Two packages added one on 2027-01-01 and were sent back; a script says it first.
if base=$(git merge-base HEAD develop 2>/dev/null); then
  added=$(git diff "$base" -- shared/cera-core/tests/core/guard.rs | grep -E '^\+const [A-Z0-9_]+: Budget = Budget' || true)
  if [ -n "$added" ]; then
    echo "$added"
    echo "GATE-RED: a Budget added or changed in tests/core/guard.rs: count the flow in tests/core/requests.rs instead, its exact count and what each request is (AGENTS.md, ARCHITECTURE.md \"Counting requests\"); a limit is never raised without the maintainer" >&2
    exit 1
  fi
fi
# No build that would fill the disk (tools/agents/disk.sh): spare worktrees' builds go below 80 GB free, and below 40 GB
# the gate waits, saying why.
. "$(dirname "$0")/disk.sh"
disk_guard
tb -c "$TB" bash -c 'export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc CC_x86_64_unknown_linux_gnu=cc CXX_x86_64_unknown_linux_gnu=c++ AR_x86_64_unknown_linux_gnu=ar
set -e
# The docs that are checked against the code (AGENTS.md, "The docs"): fast, so first.
python3 tools/parity-count.py --check >/dev/null
python3 tools/shortcuts-check.py --check
python3 tools/lock-sources-check.py
# The decision register, its checks and the hooks, against a scratch repository (a tree from before them has none).
[ ! -f tools/agents/test.sh ] || bash tools/agents/test.sh
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace -- -D warnings
# The core of Proton Meet (cera-meet, feature meet) and the call engine with video (cera-call, features engine and
# video, VP8 through the libvpx of the system) are built and tested in the runs of the workspace: the app cera turns
# them on by default (its feature meet, the Meet window of GNOME), and a workspace has one set of features, so they
# need no run of their own. (No apostrophes here: this script is in single quotes.)
# Six test threads at most: the toolbox allows 2048 tasks and 8 MiB of locked memory a process, and the core tests at
# fourteen threads with builds beside them run out of both (EAGAIN, SQLCipher mlock errno 12).
RUST_TEST_THREADS=6 cargo test --workspace 2>&1 | tee "/tmp/cera-gate-'"$NAME"'.log" | grep -E "^test result|FAILED|panicked|error" ; test ${PIPESTATUS[0]} -eq 0
D=$((100 + $$ % 400)); gtk4-broadwayd :$D >/dev/null 2>&1 & B=$!; sleep 1
# The GTK run selects the workspace (--workspace --bin cera), not the package (-p cera --bin cera): the same 293 tests on
# the units the run of cargo test --workspace above just built. -p cera resolved the features of shared dependencies on
# its own and built them again, about 6 GB and 3.5 minutes a gate (measured 2027-01-01; see the orchestrate skill, The machine).
# Each GTK run on a session bus of its own: the tests register fixed application ids, and two gates sharing one
# bus made the second registration fail and GTK crash adding a window to it (SIGSEGV in
# gtk_application_window_added, 2026-12-29).
GDK_BACKEND=broadway BROADWAY_DISPLAY=:$D dbus-run-session -- cargo test -q --workspace --bin cera -- --test-threads=1 2>&1 | tee "/tmp/cera-gate-'"$NAME"'-gtk.log" | grep -a -E "^test result|FAILED|panicked" ; G=${PIPESTATUS[0]}; kill $B 2>/dev/null || true
# A failure that names no test (a crash, a build error, a display that never came up) shows its last lines here.
if [ $G -ne 0 ]; then echo "GTK TESTS FAILED (exit $G), the end of /tmp/cera-gate-'"$NAME"'-gtk.log:"; tail -n 25 "/tmp/cera-gate-'"$NAME"'-gtk.log"; fi; test $G -eq 0
echo GATE-GREEN'
RC=$?
if [ $RC -eq 0 ] && [ -n "$CLEAN" ] && [ "$(git rev-parse HEAD)" = "$START" ] && [ -z "$(git status --porcelain)" ]; then
    git rev-parse 'HEAD^{tree}' >> "$DIRL/green-trees"
fi
exit $RC
