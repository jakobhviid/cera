#!/usr/bin/env bash
# The version and the build number the Xcode project reads (Config/Base.xcconfig includes build/Version.xcconfig):
# CERA_VERSION where given (mac/release.sh's, from ci/version.sh or ci/release.sh build), else 0.0.0, a build of
# one's own (AGENTS.md, "Versioning"); and CERA_BUILD where given, else this build's UTC time to the minute, which
# CFBundleVersion needs. The same three lines mac/build-rust.sh writes, for the frame that has no Rust in it yet.
set -euo pipefail
cd "$(dirname "$0")"
version=${CERA_VERSION:-0.0.0}
build=${CERA_BUILD:-$(date -u +%Y%m%d%H%M)}
mkdir -p build
printf 'MARKETING_VERSION = %s\nCURRENT_PROJECT_VERSION = %s\nCERA_FULL_VERSION = %s\n' \
  "${version%%-*}" "$build" "$version" > build/Version.xcconfig
echo "version $version, build $build"
