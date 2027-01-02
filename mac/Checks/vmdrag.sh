#!/usr/bin/env bash
# vmdrag (mac/Checks/vmdrag.swift) on a macOS test VM, from the workstation: the source is copied, compiled there with
# swiftc on first use (and after a change to it), and run. Take the VM's lock first (the mac-test-vm skill); the tool
# is kept in the VM's /tmp (a reboot clears it, the next run compiles again) and never installed.
#
#   mac/Checks/vmdrag.sh VM drag FROM_X,FROM_Y TO_X,TO_Y [--steps N] [--hold MS] [--settle MS] [--mods cmd,shift,alt,ctrl]
#   mac/Checks/vmdrag.sh VM click X,Y [--count 2] [--mods ...] [--right]
#   mac/Checks/vmdrag.sh VM key CODE [--mods ...]     mac/Checks/vmdrag.sh VM pos     (down, to, move, up, scroll likewise)
#
# VM is 1 or 2 (ssh verso-mac-vm1 or verso-mac-vm2). The terminal the run comes from needs the Accessibility grant
# that `cliclick` has on the VMs; if no event arrives, `vmdrag pos` after a `move` shows whether the pointer went.
set -euo pipefail
vm=${1:?usage: mac/Checks/vmdrag.sh 1|2 COMMAND ...}
shift
here=$(cd "$(dirname "$0")" && pwd)
host=verso-mac-vm$vm
remote=/tmp/cera-vmdrag
sum=$(sha256sum "$here/vmdrag.swift" | cut -c1-12)
if ! ssh "$host" "test -x $remote/vmdrag && test \"\$(cat $remote/sum 2>/dev/null)\" = $sum"; then
  ssh "$host" "mkdir -p $remote"
  scp -q "$here/vmdrag.swift" "$host:$remote/vmdrag.swift"
  ssh "$host" "cd $remote && xcrun swiftc -O vmdrag.swift -o vmdrag; echo $sum > sum"
fi
ssh "$host" "$remote/vmdrag $(printf '%q ' "$@")"
