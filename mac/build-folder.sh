# shellcheck shell=bash
# Sourced by the Mac's scripts before they write into mac/build: the builds live in mac/build.noindex, reached as
# mac/build through a link, because Spotlight skips a folder named *.noindex (as it skips Xcode's own
# Intermediates.noindex). Without it every app a build makes (each worktree's Dev and check trees, a release's export
# and disk copies) was listed in Spotlight on the build Mac, the maintainer's work computer (2026-12-31). An older
# checkout's real mac/build is moved in on its first run.
cera_mac_folder=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)

cera_build_folder() {
  local build="$cera_mac_folder/build" kept="$cera_mac_folder/build.noindex"
  [ -L "$build" ] && return 0
  mkdir -p "$kept"
  if [ -d "$build" ]; then
    find "$build" -mindepth 1 -maxdepth 1 -exec mv -n {} "$kept/" \;
    rm -rf "$build"
  fi
  ln -s build.noindex "$build"
}
cera_build_folder
