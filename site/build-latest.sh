#!/bin/sh
# Build Cera's page for the releases there are (site/build.py) into OUTPUT: Linux's files from the latest release and
# beta that carry them. Needs `gh` signed in; reads, changes nothing. Extra options go to site/build.py
# (--placeholders, to look at the layout with the pictures still to come marked).
#
#   site/build-latest.sh [--placeholders] OUTPUT
set -eu
cd "$(dirname "$0")/.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
gh api 'repos/jakobhviid/cera/releases?per_page=30' > "$work/releases.json"
if [ "${1:-}" = --placeholders ]; then
  python3 -I site/build.py --placeholders "$work/releases.json" "$2"
else
  python3 -I site/build.py "$work/releases.json" "$1"
fi
