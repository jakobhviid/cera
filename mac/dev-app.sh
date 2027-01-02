#!/usr/bin/env bash
# Cera Mail Dev: the Debug build of the bundle tree (Cera Mail Dev.app holding Cera Calendar.app, Cera Contacts.app and
# the core, Cera.app, shown as Cera Calendar Dev, Cera Contacts Dev and Cera Dev), signed with the developer's own team
# (Config/Local.xcconfig). Its identities are dev.hviid.Cera.Dev.*, with containers, an App Group and Keychain items of
# their own, so it lives beside a release. From Vox Nubis's.
#
#   mac/dev-app.sh [--mail-without-network]                build and sign only: the tree, zipped for the test VMs,
#                                    is build/DevData/Cera Mail Dev.zip (`ditto -x -k` it into a VM's Applications);
#                                    the built apps are deleted and unregistered (tidy-apps.sh), so the build Mac
#                                    never lists them; nothing installed or started
#   mac/dev-app.sh --install-here [--mail-without-network]  build, install as /Applications/Cera Mail Dev.app, start:
#                                    only on a Mac of one's own, and only when the maintainer gives the flag. Never on
#                                    the build Mac, the maintainer's work computer, which compiles and signs only
#   mac/dev-app.sh --remove          quit it, unregister it and delete it
#
# --build-only is accepted, and is what no flag means.
#
# --mail-without-network signs Cera Mail without network.client (Config/Mail-NoNetwork.entitlements), in
# build/DevDataNoNetwork: a measurement of mac-process-model.md, section 11, row 8, never a release's.
#
# Signing needs the login keychain, which an SSH session cannot reach: from SSH, run mac/dev-app.command in the
# developer's session (`open -g -a Terminal mac/dev-app.command`, its arguments in build/dev-app.args) and read
# build/dev-app.log. Where Xcode has no account on the Mac, the git-ignored mac/.env.local names the App Store Connect
# API key (ASC_KEY_ID, ASC_ISSUER_ID; the key in ~/.appstoreconnect/private_keys/), through which xcodebuild provisions
# the App IDs and profiles.
set -euo pipefail
cd "$(dirname "$0")"
# Builds go into build.noindex, which Spotlight skips (build-folder.sh).
. ./build-folder.sh
export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}
installed="/Applications/Cera Mail Dev.app"

mode=build
data=build/DevData
settings=()
for argument in "$@"; do
  case $argument in
    --build-only) mode=build ;;
    --install-here) mode=install ;;
    --remove) mode=remove ;;
    --mail-without-network) data=build/DevDataNoNetwork; settings+=(MAIL_ENTITLEMENTS=Config/Mail-NoNetwork.entitlements) ;;
    *) echo "usage: mac/dev-app.sh [--install-here] [--mail-without-network] | --remove" >&2; exit 2 ;;
  esac
done
built="$data/Build/Products/Debug/Cera Mail Dev.app"
zipped="$data/Cera Mail Dev.zip"

if [ "$mode" = remove ]; then
  # Only the Dev tree stops, matched by its path; a release keeps running.
  pkill -f "Cera Mail Dev.app/Contents/" || true
  # Deleted, then unregistered (tidy-apps.sh says why the order).
  ./tidy-apps.sh "$installed" build/DevData build/DevDataNoNetwork
  rm -rf build/DevData build/DevDataNoNetwork
  echo "removed Cera Mail Dev"
  exit 0
fi

authentication=()
if [ -f .env.local ]; then
  # shellcheck source=/dev/null
  . ./.env.local
  if [ -n "${ASC_KEY_ID:-}" ] && [ -n "${ASC_ISSUER_ID:-}" ]; then
    authentication=(-authenticationKeyPath "$HOME/.appstoreconnect/private_keys/AuthKey_$ASC_KEY_ID.p8"
      -authenticationKeyID "$ASC_KEY_ID" -authenticationKeyIssuerID "$ASC_ISSUER_ID")
  fi
fi
# The core's bridge and its bindings, and the version (build/Version.xcconfig), before the project that links them.
./build-rust.sh debug
xcodegen -q
# ${array[@]+...}: macOS's bash 3.2 calls an empty array unbound under `set -u`.
xcodebuild -project CeraMail.xcodeproj -scheme CeraMail -configuration Debug -destination platform=macOS \
  -derivedDataPath "$data" -allowProvisioningUpdates ${authentication[@]+"${authentication[@]}"} \
  ${settings[@]+"${settings[@]}"} build -quiet
# Xcode registers what it builds with Launch Services, and the system registers it again after an unregistering for as
# long as it is on disk (tidy-apps.sh says why): the tree is kept as a zip, and the built apps (Cera Mail Dev and each
# target's own product beside it) are deleted and unregistered, so the build Mac offers none of them (or the mailto
# handler) as its own and Spotlight lists none. The next build makes them again from what is compiled (about a minute
# in all with nothing changed, W28P1).
rm -f "$zipped"
ditto -c -k --keepParent "$built" "$zipped"
if [ "$mode" = install ]; then
  pkill -f "Cera Mail Dev.app/Contents/" || true
  ditto "$built" "$installed.new"
fi
./tidy-apps.sh "$data/Build/Products"/*/*.app
if [ "$mode" = build ]; then
  echo "built $PWD/$zipped"
  exit 0
fi
rm -rf "$installed"
mv "$installed.new" "$installed"
touch "$installed"  # macOS caches an app's icon by its path (Vox Nubis's mac-dev skill)
open "$installed"
echo "installed and started $installed"
