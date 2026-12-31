#!/usr/bin/env bash
# mac/release.sh in a Terminal window of the maintainer's session, where signing reaches the login keychain: the version,
# the build number and an option come from build/release.env where it is there (CERA_VERSION, CERA_BUILD,
# CERA_RELEASE_OPTION), as a command file opened by Terminal takes no arguments. Its output also goes to
# build/release.log, ending in `exit N`, for a reader over SSH. The script ends clean whatever the release's own status
# (it is in the log), so the Terminal profile's "close if the shell exited cleanly" closes the window.
cd "$(dirname "$0")" && . ./build-folder.sh
# shellcheck source=/dev/null
[ -f build/release.env ] && . build/release.env
export CERA_VERSION CERA_BUILD
zsh -lc "./release.sh ${CERA_RELEASE_OPTION:-}" 2>&1 | tee build/release.log
echo "exit ${PIPESTATUS[0]}" | tee -a build/release.log
