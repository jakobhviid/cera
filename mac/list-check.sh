#!/usr/bin/env bash
# The Mail list's check (Checks/ListCheck.swift; docs/design/mac-process-model.md, 3): SwiftUI's List against an
# NSTableView, 5,000 rows taking changes, scrolled and walked with the arrow key, frames counted.
#
#   mac/list-check.sh build          on the build Mac (through ci/mac.sh sh): build/ListCheck.zip, ad hoc signed
#   mac/list-check.sh run VM [ROWS]  from the workstation, VM 1 or 2 under its lock: builds on the build Mac, copies the
#                                    app to the VM, runs both lists one after the other and prints their lines
set -euo pipefail
cd "$(dirname "$0")"
# Builds go into build.noindex, which Spotlight skips (build-folder.sh).
. ./build-folder.sh

case ${1:-} in
  build)
    export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}
    app=build/ListCheck.app
    rm -rf "$app" build/ListCheck.zip
    mkdir -p "$app/Contents/MacOS"
    xcrun swiftc -O -parse-as-library -swift-version 5 -target arm64-apple-macos26.0 Checks/ListCheck.swift \
      -o "$app/Contents/MacOS/ListCheck"
    cat > "$app/Contents/Info.plist" <<'PLIST'
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleExecutable</key><string>ListCheck</string>
<key>CFBundleIdentifier</key><string>dev.hviid.Cera.Dev.ListCheck</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>LSMinimumSystemVersion</key><string>26.0</string>
<key>NSPrincipalClass</key><string>NSApplication</string>
</dict></plist>
PLIST
    codesign -s - --force "$app"
    (cd build && ditto -c -k --keepParent ListCheck.app ListCheck.zip)
    echo "built build/ListCheck.zip"
    ;;
  run)
    vm=${2:?usage: mac/list-check.sh run 1|2 [ROWS]}
    rows=${3:-5000}
    host=verso-mac-vm$vm
    cd ..
    ci/mac.sh sync >/dev/null
    ci/mac.sh sh 'mac/list-check.sh build'
    here=$(mktemp -d "$HOME/scratch/list-check.XXXXXX")
    ci/mac.sh get mac/build/ListCheck.zip "$here"
    scp -q "$here/ListCheck.zip" "$host:/tmp/ListCheck.zip"
    # shellcheck disable=SC2029 # expanded here, on purpose
    ssh "$host" "rm -rf /tmp/ListCheck.app && ditto -x -k /tmp/ListCheck.zip /tmp && \
      for list in swiftui table; do rm -f /tmp/list-check-\$list.txt; \
        open -W -n /tmp/ListCheck.app --args --list \$list --rows $rows --out /tmp/list-check-\$list.txt; \
        cat /tmp/list-check-\$list.txt; done; rm -rf /tmp/ListCheck.app /tmp/ListCheck.zip"
    rm -rf "$here"
    ;;
  *)
    echo "usage: mac/list-check.sh build | run VM [ROWS]" >&2
    exit 2
    ;;
esac
