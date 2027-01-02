#!/usr/bin/env bash
# Build Cera for the Mac as it is released (docs/design/mac-process-model.md, section 7): the bundle tree (Cera Mail.app
# holding Cera Calendar, Cera Contacts and the core, Cera) archived for Apple silicon and signed with Developer ID under
# the hardened runtime, inside out, each bundle with its own entitlements; the core with a Developer ID provisioning
# profile, which its Keychain group and notification entitlements need; notarised with an App Store Connect API key and
# stapled, in a disk image signed, notarised and stapled in turn, and judged as Gatekeeper will judge a downloaded
# copy. Run on the build Mac in a Terminal window of the maintainer's session (mac/release.command), where signing
# reaches the login keychain (Vox Nubis's mac-dev skill). Adapted from Vox Nubis's. `ci/release.sh build` runs it on
# the build Mac through `ci/mac.sh release`. Sparkle is built in (the core's, ARCHITECTURE.md, "Updates with Sparkle"),
# and this checks the tree carries what it needs; its signature of the disk image is made at publish, on the
# maintainer's machine where Cera's key is (ci/sign-mac-update.sh), never here.
#
#   mac/release.sh [--unsigned | --not-notarized]
#
# The version is CERA_VERSION where given, else the release line's (ci/version.sh); the build number CERA_BUILD where
# given, else the build's UTC time to the minute. Neither has a channel in it (AGENTS.md, "Versioning"). --unsigned
# builds the same disk image without signing it; --not-notarized signs it but skips the notary service.
#
# Signed, it reads from the environment, each with a default on the build Mac:
#   TEAM_ID         the Apple Developer Program team; default Config/Local.xcconfig's DEVELOPMENT_TEAM
#   CORE_PROFILE    the UUID of the core's Developer ID provisioning profile, installed; default the one
#                   mac/release-profile.py saved in build/release-profile/ (`make`; `fetch` is run here where there is
#                   none saved, or the one saved has expired, and only reads what the team has). Xcode
#                   cannot make a Developer ID profile itself with the team's API key ("cloud-managed distribution
#                   certificates"), so a release needs one. The three apps carry no profile: their one group is
#                   team-prefixed, which needs none.
#   ASC_KEY_ID, ASC_ISSUER_ID   the App Store Connect API key, for provisioning and the notary service; default the
#                   git-ignored mac/.env.local's, the key in ~/.appstoreconnect/private_keys/AuthKey_<ASC_KEY_ID>.p8
#
# The result: mac/build/release/cera-VERSION-BUILD-arm64.dmg, as the Linux files are cera-VERSION-BUILD-x86_64.*, and no
# app beside it: the built apps are deleted at the end, whatever the end (mac/tidy-apps.sh).
set -euo pipefail
cd "$(dirname "$0")"
# Builds go into build.noindex, which Spotlight skips (build-folder.sh).
. ./build-folder.sh
export DEVELOPER_DIR=${DEVELOPER_DIR:-/Applications/Xcode.app/Contents/Developer}

usage() { echo "usage: mac/release.sh [--unsigned | --not-notarized]" >&2; exit 2; }
[ $# -le 1 ] || usage
signed=yes
notarized=yes
case "${1:-}" in
  "") ;;
  --unsigned) signed=no; notarized=no ;;
  --not-notarized) notarized=no ;;
  *) usage ;;
esac
CERA_VERSION=${CERA_VERSION:-$(../ci/version.sh)}
CERA_BUILD=${CERA_BUILD:-$(date -u +%Y%m%d%H%M)}
export CERA_VERSION CERA_BUILD
version=$CERA_VERSION
build=$CERA_BUILD

out=build/release
archive="$out/CeraMail.xcarchive"
app_name="Cera Mail.app"
# Each bundle of the tree: its path inside Cera Mail.app and its identifier.
pieces=(
  ".|dev.hviid.Cera"
  "Contents/Applications/Cera Calendar.app|dev.hviid.Cera.Calendar"
  "Contents/Applications/Cera Contacts.app|dev.hviid.Cera.Contacts"
  "Contents/Helpers/Cera.app|dev.hviid.Cera.Core"
)
dmg="$out/cera-$version-$build-arm64.dmg"
saved_profile=build/release-profile/CeraCore.provisionprofile
rm -rf "$out"
mkdir -p "$out"
# Whatever the end, no app of the build is left on the build Mac: the archive's, the export's and the disk image's
# copies are deleted and unregistered (tidy-apps.sh says why both), the disk image itself kept. Xcode registers the
# archive's apps, and the system registers them again after an unregistering for as long as they are on disk.
trap './tidy-apps.sh "$out" build/ReleaseData >/dev/null' EXIT

if [ -z "${TEAM_ID:-}" ] && [ -f Config/Local.xcconfig ]; then
  TEAM_ID=$(sed -n 's/^DEVELOPMENT_TEAM *= *//p' Config/Local.xcconfig | tr -d ' ')
fi
if [ -f .env.local ]; then
  # shellcheck source=/dev/null
  . ./.env.local
fi
authentication=()
if [ -n "${ASC_KEY_ID:-}" ] && [ -n "${ASC_ISSUER_ID:-}" ]; then
  key=$HOME/.appstoreconnect/private_keys/AuthKey_$ASC_KEY_ID.p8
  [ -f "$key" ] || { echo "no App Store Connect API key at $key" >&2; exit 1; }
  authentication=(-authenticationKeyPath "$key" -authenticationKeyID "$ASC_KEY_ID"
    -authenticationKeyIssuerID "$ASC_ISSUER_ID")
fi
if [ "$signed" = yes ]; then
  : "${TEAM_ID:?TEAM_ID is the Apple Developer Program team}"
  # The certificate by its fingerprint, so a Mac that also holds development certificates signs the image right.
  identity=$(security find-identity -v -p codesigning | awk -v team="($TEAM_ID)" \
    '/"Developer ID Application: / && index($0, team) { print $2; exit }')
  [ -n "$identity" ] || { echo "no Developer ID Application certificate of team $TEAM_ID in the keychain" >&2; exit 1; }
fi
if [ "$signed" = yes ] && [ -z "${CORE_PROFILE:-}" ]; then
  # The saved profile, if it is there and still valid; else the team's active one, fetched (reads, makes nothing).
  profile_valid() {
    [ -f "$saved_profile" ] || return 1
    local expires
    expires=$(security cms -D -i "$saved_profile" 2>/dev/null | plutil -extract ExpirationDate raw -o - - 2>/dev/null) || return 1
    [[ $expires > $(date -u +%Y-%m-%dT%H:%M:%SZ) ]]
  }
  profile_valid || python3 release-profile.py fetch >/dev/null || true
  profile_valid || { echo "no valid Developer ID profile for the core: mac/release-profile.py make" >&2; exit 1; }
  CORE_PROFILE=$(security cms -D -i "$saved_profile" | plutil -extract UUID raw -o - -)
  # The profile has to be where Xcode reads it, which `fetch` does and a copy of a saved file does not.
  [ -f "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles/$CORE_PROFILE.provisionprofile" ] ||
    cp "$saved_profile" "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles/$CORE_PROFILE.provisionprofile"
fi
if [ "$notarized" = yes ]; then
  [ ${#authentication[@]} -gt 0 ] || { echo "notarising needs ASC_KEY_ID and ASC_ISSUER_ID (mac/.env.local)" >&2; exit 1; }
  notary=(--key "$key" --key-id "$ASC_KEY_ID" --issuer "$ASC_ISSUER_ID")
fi

# Send a file to Apple's notary service and wait; on a refusal, print the service's log, which names each problem.
notarize() {
  local result status submission
  result=$(xcrun notarytool submit "$1" "${notary[@]}" --wait --output-format json)
  status=$(plutil -extract status raw -o - - <<<"$result")
  submission=$(plutil -extract id raw -o - - <<<"$result")
  echo "notarization of $(basename "$1"): $status ($submission)"
  if [ "$status" != Accepted ]; then
    xcrun notarytool log "$submission" "${notary[@]}" >&2 || true
    exit 1
  fi
}

# The core's bridge and its bindings, and the version (build/Version.xcconfig), before the project that links them.
./build-rust.sh release
xcodegen --quiet
python3 check.py

settings=()
provisioning=()
if [ "$signed" = no ]; then
  settings+=(CODE_SIGNING_ALLOWED=NO)
else
  # Signed by hand with Developer ID: the core with its profile (project.yml's CORE_PROFILE), the apps without one.
  settings+=(DEVELOPMENT_TEAM="$TEAM_ID" CODE_SIGN_STYLE=Manual CODE_SIGN_IDENTITY="Developer ID Application"
    CORE_PROFILE="$CORE_PROFILE" OTHER_CODE_SIGN_FLAGS=--timestamp)
fi
# Derived data inside build/ (build.noindex), never Xcode's own folder, where its archives stayed registered and findable.
# ${array[@]+...}: macOS's bash 3.2 calls an empty array unbound under `set -u`.
xcodebuild archive -quiet -project CeraMail.xcodeproj -scheme CeraMail -configuration Release \
  -destination 'generic/platform=macOS' -archivePath "$archive" -derivedDataPath build/ReleaseData ${provisioning[@]+"${provisioning[@]}"} \
  ${settings[@]+"${settings[@]}"}

if [ "$signed" = yes ]; then
  # Export signs the tree again for distribution, inside out, with a secure timestamp and the hardened runtime: the core
  # with its Developer ID profile, the apps with the certificate alone.
  style=manual
  profiles="<key>provisioningProfiles</key><dict><key>dev.hviid.Cera.Core</key><string>$CORE_PROFILE</string></dict>"
  cat >"$out/export.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>method</key><string>developer-id</string>
  <key>signingStyle</key><string>$style</string>
  <key>teamID</key><string>$TEAM_ID</string>
  <key>signingCertificate</key><string>Developer ID Application</string>
  $profiles
</dict>
</plist>
EOF
  xcodebuild -exportArchive -quiet -archivePath "$archive" -exportPath "$out/export" \
    -exportOptionsPlist "$out/export.plist" ${provisioning[@]+"${provisioning[@]}"}
  app="$out/export/$app_name"
else
  app="$archive/Products/Applications/$app_name"
fi

# What a release must carry, before anything is sent to Apple: the four bundles where the design puts them, each its
# identifier, the version and build asked for, arm64 alone, and the entitlements section 6 gives each.
info() { plutil -extract "$2" raw -o - "$1/Contents/Info.plist" 2>/dev/null || true; }
[ -d "$app" ] || { echo "no $app_name in the build" >&2; exit 1; }
for piece in "${pieces[@]}"; do
  path=${piece%%|*} identifier=${piece##*|}
  bundle="$app/$path"
  [ -d "$bundle" ] || { echo "$app_name lacks $path" >&2; exit 1; }
  [ "$(info "$bundle" CFBundleIdentifier)" = "$identifier" ] ||
    { echo "$path is $(info "$bundle" CFBundleIdentifier), not $identifier" >&2; exit 1; }
  [ "$(info "$bundle" CeraFullVersion)" = "$version" ] ||
    { echo "$path says it is $(info "$bundle" CeraFullVersion), not $version" >&2; exit 1; }
  [ "$(info "$bundle" CFBundleVersion)" = "$build" ] ||
    { echo "$path is build $(info "$bundle" CFBundleVersion), not $build" >&2; exit 1; }
  architectures=$(lipo -archs "$bundle/Contents/MacOS/$(info "$bundle" CFBundleExecutable)")
  [ "$architectures" = arm64 ] || { echo "$path is built for $architectures, not arm64 alone" >&2; exit 1; }
done
# The core links the bridge whole, in the release build itself (no debug dylib beside a stub). A release strips the
# symbols, so the link is read from what the binary says of itself: the Rust crate's source paths in its panic and log
# messages, and the generated Swift's (CeraCoreBridge/cera_bridge.swift, whose conformances the core needs). A link that
# left either out would start and fail at its first call.
core="$app/Contents/Helpers/Cera.app"
core_executable="$core/Contents/MacOS/$(info "$core" CFBundleExecutable)"
extras=$(find "$core/Contents/MacOS" -type f ! -name "$(basename "$core_executable")" | wc -l | tr -d ' ')
[ "$extras" = 0 ] || { echo "the core carries $extras other file(s) in MacOS (a debug dylib?): not a release build" >&2; exit 1; }
for marker in "shared/cera-bridge/src/lib.rs" "CeraCoreBridge/cera_bridge.swift"; do
  found=$(strings -a "$core_executable" | grep -c -F "$marker" || true)
  [ "${found:-0}" -gt 0 ] || { echo "the core does not link cera-bridge: nothing of $marker in $core_executable" >&2; exit 1; }
done
# Sparkle (section 7): the feed and the key in the host, Cera Mail, which it replaces whole; the installer service and
# the same key in the core, where it runs; its framework in the core alone.
[ -n "$(info "$app" SUFeedURL)" ] || { echo "$app_name has no SUFeedURL" >&2; exit 1; }
update_key=$(info "$app" SUPublicEDKey)
[ -n "$update_key" ] || { echo "$app_name has no SUPublicEDKey" >&2; exit 1; }
[ "$(info "$core" SUPublicEDKey)" = "$update_key" ] || { echo "the core's SUPublicEDKey is not Cera Mail's" >&2; exit 1; }
[ "$(info "$core" SUEnableInstallerLauncherService)" = true ] ||
  { echo "the core lacks SUEnableInstallerLauncherService: Sparkle could not install from the sandbox" >&2; exit 1; }
[ -d "$core/Contents/Frameworks/Sparkle.framework" ] || { echo "the core does not carry Sparkle.framework" >&2; exit 1; }
sparkles=$(find "$app" -name Sparkle.framework -type d -prune | wc -l | tr -d ' ')
[ "$sparkles" = 1 ] || { echo "the tree carries Sparkle.framework $sparkles times, not once (in the core)" >&2; exit 1; }
echo "$app_name $version (build $build), four bundles, arm64, the core linking the bridge and Sparkle"

if [ "$signed" = yes ]; then
  codesign --verify --deep --strict --verbose=2 "$app"
  for piece in "${pieces[@]}"; do
    path=${piece%%|*}
    # Read whole before matching: `grep -q` ending the pipe early fails it under pipefail, runtime or not.
    signature=$(codesign --display --verbose=2 "$app/$path" 2>&1)
    case $signature in
      *flags=*runtime*) ;;
      *) echo "$path is not signed with the hardened runtime" >&2; exit 1 ;;
    esac
  done
  python3 check.py --entitlements "$app"
  # What only the profile grants (the core's Keychain group, its communication and time-sensitive notifications) is still
  # granted by the profile the core carries: a release that lost one would be killed at launch, or refused its Keychain.
  python3 release-profile.py verify "$app"
  embedded=$(security cms -D -i "$app/Contents/Helpers/Cera.app/Contents/embedded.provisionprofile" 2>/dev/null |
    plutil -extract UUID raw -o - - 2>/dev/null || true)
  [ "$embedded" = "$CORE_PROFILE" ] || { echo "the core carries the profile ${embedded:-none}, not $CORE_PROFILE" >&2; exit 1; }
  if [ "$notarized" = yes ]; then
    # The tree is notarised and stapled first, so a copy taken out of the disk image passes Gatekeeper offline too.
    ditto -c -k --keepParent "$app" "$out/app.zip"
    notarize "$out/app.zip"
    xcrun stapler staple -q "$app"
    xcrun stapler validate -q "$app"
  fi
fi

# The disk image: Cera Mail beside a link to Applications, to drag it onto.
stage="$out/disk"
mkdir -p "$stage"
ditto "$app" "$stage/$app_name"
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -volname "Cera" -srcfolder "$stage" -fs HFS+ -format UDZO -ov "$dmg"
if [ "$signed" = yes ]; then
  codesign --sign "$identity" --timestamp "$dmg"
  codesign --verify --strict --verbose=2 "$dmg"
fi
if [ "$notarized" = yes ]; then
  notarize "$dmg"
  xcrun stapler staple -q "$dmg"
  xcrun stapler validate "$dmg"
  # What Gatekeeper decides on a downloaded copy: both must say "Notarized Developer ID".
  spctl --assess --type open --context context:primary-signature --verbose=2 "$dmg"
  spctl --assess --type execute --verbose=2 "$app"
fi
if [ "$notarized" = yes ]; then state="signed and notarised"; elif [ "$signed" = yes ]; then state="signed, not notarised"
else state=unsigned; fi
echo "built $dmg ($state)"
