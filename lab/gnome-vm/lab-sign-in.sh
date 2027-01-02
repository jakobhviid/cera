#!/usr/bin/env bash
# Signs a lab account in on Proton's sign-in page for the address Cera opened on the VM (its Sign In… or Add Account…),
# through lab-sign-in.mjs, which reads .env.local as it runs and prints nothing of it. For when the Paseo browser has
# no lab session. Use it sparingly: every sign-in counts against Proton's rate (AGENTS.md), once per account per run.
#
#   lab/gnome-vm/lab-sign-in.sh A|B [--look] [--shots <folder>]     (CERA_VM_HOLDER set, the VM locked)
#
# Click Sign In… (or Add Account… in the main menu) in Cera first; this takes the address from ~tester/opened-uris.
# With --look it only lists the page's controls and types nothing. The address (its fragment holds Cera's key for this
# sign-in) goes to the script in the environment, never in a command line or an output.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
which=${1:-}
case "$which" in A | B) shift ;; *) echo "usage: $0 A|B [--look] [--shots <folder>]" >&2; exit 2 ;; esac
address=$("$here/run-in-session.sh" sh -c 'tail -1 ~/opened-uris' | tr -d '\r')
case "$address" in
  https://account.proton.me/*) ;;
  *) echo "lab-sign-in: ~tester/opened-uris has no sign-in address: click Sign In… in Cera first" >&2; exit 1 ;;
esac
export CERA_LAB_TOOLBOX=${CERA_LAB_TOOLBOX-cera}
CERA_LAB_ADDRESS=$address exec node "$here/lab-sign-in.mjs" "$which" "$@"
