#!/usr/bin/env bash
# Put a Cera build in the VM at /opt/cera/cera, its debug information stripped (a debug build is mostly that).
# Does not start it: run-in-session.sh -d /opt/cera/cera does.
#
#   lab/gnome-vm/deploy.sh [binary]      default target/debug/cera
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
repo=$(cd "$here/../.." && pwd)
binary=${1:-$repo/target/debug/cera}
[ -x "$binary" ] || die "no program at $binary (build it first: cargo build -p cera)"
stripped=$(mktemp)
trap 'rm -f "$stripped"' EXIT
objcopy --strip-debug "$binary" "$stripped"
# A running copy holds the file ("text file busy"): stop it first.
vm pkill -x cera 2>/dev/null || true
vm mkdir -p /opt/cera
inc file push --project "$P" "$stripped" "$VM/opt/cera/cera" --mode 0755 </dev/null
step "program -> /opt/cera/cera ($(du -h "$stripped" | cut -f1))"
missing=$(vm sh -c 'ldd /opt/cera/cera | grep "not found" || true')
[ -z "$missing" ] || die "libraries missing in the VM: $missing"
