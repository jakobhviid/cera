#!/bin/bash
# The green gate (AGENTS.md, "The green gate") for one worktree, in the toolbox `cera`, under the machine's one gate
# lock, with the app's GTK tests under a broadway display (without a display they skip, and the gate would pass them
# unseen). Prints `GATING <dir> at <commit> on <branch>` first and `GATE-GREEN` last, only when every step passed.
#
#   tools/agents/gate.sh [worktree] [--held]   # default: the current directory's checkout; --held: the caller holds
#                                              # the lock already (tools/agents/merge.sh)
#
# One gate at a time on this machine: several at once exhaust the toolbox's task limit (EAGAIN) and wedge each other.
# Never hold the lock for a loop of your own; build once under it, then run the built test binary without it.
set -u
DIR=.; HELD=
for a in "$@"; do case $a in --held) HELD=1 ;; *) DIR=$a ;; esac; done
W=$(cd "$DIR" && git rev-parse --show-toplevel) || exit 1
LOCK=${CERA_GATE_LOCK:-$HOME/scratch/cera-away/gate.lock}
if [ -n "$HELD" ]; then RUN=(); else mkdir -p "$(dirname "$LOCK")"; RUN=(flock "$LOCK"); fi
cd "$W" || exit 1
echo "GATING $W at $(git rev-parse --short HEAD) on $(git branch --show-current)"
NAME=$(basename "$W")
"${RUN[@]}" toolbox run -c cera bash -c 'export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=cc CC_x86_64_unknown_linux_gnu=cc CXX_x86_64_unknown_linux_gnu=c++ AR_x86_64_unknown_linux_gnu=ar
set -e
cargo clippy --workspace --all-targets -- -D warnings
cargo clippy --workspace -- -D warnings
# Six test threads at most: the toolbox allows 2048 tasks and 8 MiB of locked memory a process, and the core tests at
# fourteen threads with builds beside them run out of both (EAGAIN, SQLCipher mlock errno 12).
RUST_TEST_THREADS=6 cargo test --workspace 2>&1 | tee "/tmp/cera-gate-'"$NAME"'.log" | grep -E "^test result|FAILED|panicked|error" ; test ${PIPESTATUS[0]} -eq 0
D=$((100 + $$ % 400)); gtk4-broadwayd :$D >/dev/null 2>&1 & B=$!; sleep 1
GDK_BACKEND=broadway BROADWAY_DISPLAY=:$D cargo test -q -p cera --bin cera -- --test-threads=1 2>&1 | grep -a -E "^test result|FAILED|panicked" ; G=${PIPESTATUS[0]}; kill $B 2>/dev/null || true; test $G -eq 0
echo GATE-GREEN'
