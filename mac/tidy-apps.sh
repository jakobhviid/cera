#!/usr/bin/env bash
# The app bundles a build left on the build Mac, deleted and unregistered from Launch Services, so none is found by
# Spotlight or offered as an app there (the build Mac is the maintainer's work computer; D-0140).
#
#   mac/tidy-apps.sh PATH...      every app under each PATH (a folder, or an app itself), the outermost with all it
#                                 holds, deleted, then every app path that was there (nested ones too) unregistered;
#                                 an app inside a framework left alone (Sparkle's Updater.app in a build's products,
#                                 which Xcode copies into the core, and which is no app of Cera's). Prints what went
#
# Why deleted and not only unregistered: Xcode registers every app it builds (its RegisterWithLaunchServices step,
# `lsregister -f -R -trusted`, which no build setting turns off), and from then on siriknowledged keeps a bookmark of
# each for the system's list of installed apps, which Spotlight's app results read. When a record is unregistered,
# siriknowledged resolves its bookmarks again within a second and registers every bundle it still finds on disk
# (`LSFindOrRegisterBundleNode`, "registered ... on behalf of" its pid in lsd's log), wherever it is, build.noindex
# included. So `lsregister -u` alone is undone at once; a bundle deleted first stays gone. Measured on the build Mac
# (W28P1, 2027-01-02). The order matters for the same reason: delete, then unregister, by the physical path.
#
# Runs on the Mac (bash 3.2), from a build script or through ci/mac.sh. Only what is under the folders named goes.
set -euo pipefail
lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

[ $# -gt 0 ] || { echo "usage: mac/tidy-apps.sh PATH..." >&2; exit 2; }
for path in "$@"; do
  [ -d "$path" ] || continue
  # The physical path, links resolved (mac/build is a link to build.noindex): Launch Services keeps that one, and once
  # the bundle is deleted `lsregister -u` finds its record by that path alone, silently doing nothing for another.
  path=$(cd -P "$path" && pwd -P)
  # The outermost apps, not looking into frameworks; -P keeps find from following links out of the folder.
  tops=$(find -P "$path" \( -name '*.framework' -prune \) -o \( -name '*.app' -type d -print -prune \))
  [ -n "$tops" ] || continue
  # Every app path in them, nested ones too (each is a record of its own), read before anything is deleted.
  apps=$(printf '%s\n' "$tops" | while IFS= read -r app; do find -P "$app" -name '*.app' -type d; done)
  printf '%s\n' "$tops" | while IFS= read -r app; do rm -rf "$app"; done
  printf '%s\n' "$apps" | while IFS= read -r app; do "$lsregister" -u "$app" </dev/null >/dev/null 2>&1 || true; done
  printf '%s\n' "$tops" | sed 's/^/  deleted and unregistered: /'
done
