#!/usr/bin/env bash
# mac/dev-app.sh in a Terminal window of the developer's session, where signing reaches the login keychain; its output
# also goes to build/dev-app.log, ending in `exit N`, for a reader over SSH. The window stays open afterwards.
# Terminal passes no arguments: they are read from build/dev-app.args where it is there, and without it the run only
# builds (--build-only). Never installing by default: the args file is used up by a run, so a second run once installed
# and started the Dev app on the build Mac, the maintainer's work computer (MG1, 2026-12-31). To install it on a Mac of
# one's own, run mac/dev-app.sh itself.
cd "$(dirname "$0")" && . ./build-folder.sh
args=--build-only; if [ -f build/dev-app.args ]; then args=$(cat build/dev-app.args); rm -f build/dev-app.args; fi
zsh -lc "./dev-app.sh $args" 2>&1 | tee build/dev-app.log
echo "exit ${PIPESTATUS[0]}" | tee -a build/dev-app.log
