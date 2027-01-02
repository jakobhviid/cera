#!/usr/bin/env bash
# The build Mac, from the workstation: copies this checkout there and runs commands in the copy. The Mac is the
# maintainer's everyday laptop, shared with Verso and Vox Nubis: builds, tests and logs only, inside Cera's checkout
# (Vox Nubis's `mac-dev` skill has the rules, which hold for Cera unchanged). Adapted from Vox Nubis's ci/mac.sh.
#
#   ci/mac.sh sync                    this checkout to the Mac, work not yet committed included, without --delete;
#                                     then the files the Mac's copy has that this checkout has not (git deleted them
#                                     here), neither tracked nor ignored there, removed, each named; then the
#                                     git-ignored signing files (mac/Config/Local.xcconfig, mac/.env.local) copied on
#                                     the Mac from the everyday checkout (else Verso's) where the copy lacks them
#   ci/mac.sh release VERSION BUILD [--not-notarized | --unsigned]
#                                     mac/release.sh in a Terminal window of the maintainer's session
#                                     (mac/release.command), as VERSION and build BUILD: the disk image signed with
#                                     Developer ID and notarised, in mac/build/release/ there; waits for its end and
#                                     prints its log's last lines. `ci/release.sh build` calls it in a checkout of its
#                                     own, never the everyday one
#   ci/mac.sh reach                   exit 0 when the Mac answers (a bare ssh, which needs no checkout there yet)
#   ci/mac.sh get PATH DIRECTORY      a file of the Mac's checkout, copied into DIRECTORY here
#   ci/mac.sh put FILE DIRECTORY      a file from here into DIRECTORY of the Mac's checkout
#   ci/mac.sh sh COMMAND              a command in the Mac's checkout, in a login shell
#   ci/mac.sh drop WORKTREE           a worktree's checkout gone from the Mac: every app under it unregistered from
#                                     Launch Services (lsregister -u), then the folder deleted. WORKTREE is its path,
#                                     its folder's name (claude-four) or the Mac folder's (cera-claude-four); never the
#                                     everyday checkout. For a worktree that is gone for good: a released one keeps
#                                     its checkout and build (D-0045)
#   ci/mac.sh caches [--clean]        the size of Cera's build caches on the Mac (each checkout's target/ and
#                                     mac/build.noindex, Cera's folders in Xcode's DerivedData) and their total. With
#                                     --clean, once the total reaches CERA_MAC_CACHE_GB (default 1000, the maintainer's
#                                     1 TB, D-0045), the builds go oldest first (by the checkout's last sync), apps
#                                     unregistered, until the total is under three quarters of it; the sources stay,
#                                     the release's checkout and a running app's build are never touched.
#                                     `tools/agents/worktree.sh release` runs it
#   ci/mac.sh trim                    this checkout's builds cut down to the release's disk image: the apps under
#                                     mac/build.noindex unregistered, everything there but release/*.dmg deleted
#                                     (`ci/release.sh build` runs it in the release checkout)
#   ci/mac.sh audit [--clean]         what of Cera's the Mac shows beyond checkouts' sources: apps Spotlight finds (by
#                                     bundle id dev.hviid.Cera* and by name), Cera bundles and anything under a build
#                                     folder in Launch Services, apps left on disk in a build folder (the system
#                                     registers those again, mac/tidy-apps.sh), a running Cera app, a cera-* checkout
#                                     with no worktree here. Prints each, exits 1 on any, saying NOT CLEAN; read-only.
#                                     The maintainer's own install (the released apps in /Applications, Developer ID
#                                     signed, no .Dev) is listed and never a finding. With --clean it deletes the apps
#                                     left in the checkouts' build folders and then unregisters them (never the
#                                     sources, a running app's, a checkout's in use, one built in the last 10 minutes,
#                                     or the release checkout's), deletes Cera*'s folders in Xcode's DerivedData,
#                                     unregisters stale records (anywhere, /Applications too) and those under the
#                                     build folders, never the maintainer's install; re-audits and prints the counts
#                                     before and after. Run it before a Mac package's report
#
# Reads from the environment, else from the git-ignored ci/.env.local (KEY=value lines): MAC_HOST, user@address of the
# Mac; MAC_SSH_OPTIONS, the ssh options that reach it (-i KEY -o IdentitiesOnly=yes); MAC_CHECKOUT, the checkout there
# (default Developer/Private/cera, or cera-NAME from a worktree named NAME, under the home folder); MAC_SYNC_SOURCE, the tree `sync` copies (default this
# checkout); MAC_RUN_MINUTES, how long `release` may take (default 60); CORE_PROFILE, the core's Developer ID
# profile's UUID, which `release` hands mac/release.sh where it is set.
# --dry-run, anywhere on the line, prints what would change on the Mac instead.
set -euo pipefail
cd "$(dirname "$0")/.."

dry_run=no
arguments=()
for argument in "$@"; do
  case $argument in
    --dry-run) dry_run=yes ;;
    *) arguments+=("$argument") ;;
  esac
done
set -- ${arguments[@]+"${arguments[@]}"}

# This checkout's ci/.env.local, else the main checkout's (a worktree that never had it copied).
env_file=ci/.env.local
if [ ! -f "$env_file" ] && common=$(git rev-parse --git-common-dir 2>/dev/null) && [ -f "$common/../ci/.env.local" ]; then
  env_file=$common/../ci/.env.local
fi
if [ -f "$env_file" ]; then
  set -a
  # shellcheck source=/dev/null
  . "$env_file"
  set +a
fi
: "${MAC_HOST:?MAC_HOST (user@address of the Mac) is not set: put it in ci/.env.local}"
# One checkout on the Mac per worktree: `sync` deletes on the Mac what its own tree lacks, so two worktrees sharing
# one deleted each other's files (7A and 7B, 2026-12-30). The main checkout's is Developer/Private/cera; a worktree's
# Developer/Private/cera-NAME, NAME its folder's.
here=$(basename "$(git rev-parse --show-toplevel 2>/dev/null || pwd)")
if [ "$here" = cera ]; then checkout=${MAC_CHECKOUT:-Developer/Private/cera}; else checkout=${MAC_CHECKOUT:-Developer/Private/cera-$here}; fi
# One connection, kept for ten minutes, so each call costs a round trip and not a handshake.
# shellcheck disable=SC2206 # the options are words
ssh_options=(${MAC_SSH_OPTIONS:-} -o BatchMode=yes -o ConnectTimeout=10 -o ServerAliveInterval=30
  -o ControlMaster=auto -o "ControlPath=$HOME/.ssh/cm-cera-mac-%C" -o ControlPersist=10m)

die() {
  echo "ci/mac.sh: $*" >&2
  exit 1
}

# remote COMMAND: run it in a login zsh in the Mac's checkout (Homebrew's tools and rustup are found only there).
remote() {
  # shellcheck disable=SC2029 # expanded here, on purpose
  ssh "${ssh_options[@]}" "$MAC_HOST" "zsh -lc $(printf '%q' "cd $checkout && $1")" </dev/null
}

sync_checkout() {
  [ $# -eq 0 ] || die "usage: ci/mac.sh sync"
  local stale git_dir common_dir branch head
  # What only the Mac has stays: its builds (target/, mac/build/), its signing team (mac/Config/Local.xcconfig). The
  # lab's credentials never go (.env.local, .lab-accounts/), nor agents' worktrees, nor the workstation's own builds
  # or the lab's screenshots.
  local rsync_command=(rsync -a --exclude /target/ --exclude /mac/build --exclude /mac/build.noindex/ --exclude '/mac/*.xcodeproj/'
    --exclude '.env*.local' --exclude /.lab-accounts/ --exclude /.claude/settings.local.json --exclude __pycache__
    --exclude /.claude/worktrees/ --exclude 'lab/**/screenshots/' --exclude 'lab/**/evidence/' --exclude /.git)
  if [ "$dry_run" = yes ]; then
    echo "dry run, would copy this checkout to $MAC_HOST:$checkout/ with rsync, then remove what git deleted here"
    return
  fi
  cd "${MAC_SYNC_SOURCE:-.}" || die "no tree $MAC_SYNC_SOURCE to copy"
  ssh "${ssh_options[@]}" "$MAC_HOST" "mkdir -p $checkout" </dev/null
  "${rsync_command[@]}" -e "ssh ${ssh_options[*]}" ./ "$MAC_HOST:$checkout/"
  # The history with its tags (ci/version.sh, which mac/build-rust.sh runs, reads them), as a repository of its own on
  # the Mac: a worktree's .git is a file naming the main checkout's, so its shared part goes, with this worktree's
  # index and branch.
  git_dir=$(git rev-parse --absolute-git-dir)
  common_dir=$(cd "$(git rev-parse --git-common-dir)" && pwd)
  rsync -a --delete --exclude /worktrees/ --exclude /index --exclude /HEAD -e "ssh ${ssh_options[*]}" \
    "$common_dir/" "$MAC_HOST:$checkout/.git/"
  rsync -a -e "ssh ${ssh_options[*]}" "$git_dir/index" "$MAC_HOST:$checkout/.git/index"
  if branch=$(git symbolic-ref -q HEAD); then head="ref: $branch"; else head=$(git rev-parse HEAD); fi
  printf '%s\n' "$head" | ssh "${ssh_options[@]}" "$MAC_HOST" "cat > $checkout/.git/HEAD"
  # A file deleted here stays on the Mac after a copy without --delete: there it is neither tracked nor ignored, and
  # here it is not at all. Untracked work copied from here is in both lists, and stays.
  stale=$(comm -13 <(git ls-files --others --exclude-standard | sort) \
    <(remote 'git ls-files --others --exclude-standard' | sort))
  stale=$(printf '%s\n%s\n' "$stale" "$(git ls-files --deleted)" | sed '/^$/d' | sort -u)
  if [ -n "$stale" ]; then
    echo "Removed on the Mac, as git deleted them here:"
    printf '%s\n' "$stale" | sed 's/^/  /'
    # shellcheck disable=SC2029
    printf '%s\n' "$stale" | tr '\n' '\0' | ssh "${ssh_options[@]}" "$MAC_HOST" "cd $checkout && xargs -0 rm -f --"
  fi
  signing_files
  echo "The Mac's checkout is this one: $(git log -1 --format='%h %s')"
}

# The git-ignored signing files an Xcode build needs (the team, the App Store Connect key's IDs), copied on the Mac
# from a checkout that has them, never through the workstation, and never over a copy's own (the mac-dev skill). A
# checkout without them builds the Rust and tests, and says so for the apps.
signing_files() {
  remote 'mkdir -p mac/Config
    for there in cera verso; do
      [ -f mac/.env.local ] || { [ ! -f ~/Developer/Private/$there/mac/.env.local ] || cp ~/Developer/Private/$there/mac/.env.local mac/.env.local; }
      [ -f mac/Config/Local.xcconfig ] || { [ ! -f ~/Developer/Private/$there/mac/Config/Local.xcconfig ] ||
        cp ~/Developer/Private/$there/mac/Config/Local.xcconfig mac/Config/Local.xcconfig; }
    done
    [ -f mac/Config/Local.xcconfig ] || echo "note: no checkout on the Mac has mac/Config/Local.xcconfig: the apps build unsigned only (the mac-dev skill)"
    [ -f mac/.env.local ] || echo "note: no checkout on the Mac has mac/.env.local: no App Store Connect key for Dev profiles (the mac-dev skill)"'
}

# mac/release.sh in the build Mac's session, where signing reaches the login keychain: VERSION and BUILD through
# build/release.env, which mac/release.command reads. A keychain dialog would wait for the maintainer, so one that opens
# is said at once.
release_app() {
  local usage="usage: ci/mac.sh release VERSION BUILD [--not-notarized | --unsigned]"
  local version=${1:?$usage} build=${2:?$usage} option=${3:-}
  local log=mac/build/release.log seen=0 lines status asked=no values deadline
  case $option in "" | --not-notarized | --unsigned) ;; *) die "$usage" ;; esac
  if [ "$dry_run" = yes ]; then
    echo "dry run, would run mac/release.sh $option on the Mac as $version, build $build"
    return
  fi
  values=$(printf 'CERA_VERSION=%q\nCERA_BUILD=%q\nCERA_RELEASE_OPTION=%q' "$version" "$build" "$option")
  # The profile, where named here: exported, as release.command passes on only what release.env exports.
  [ -z "${CORE_PROFILE:-}" ] || values+=$'\n'$(printf 'export CORE_PROFILE=%q' "$CORE_PROFILE")
  remote "mkdir -p mac/build && rm -f $log && printf '%s\n' $(printf '%q' "$values") > mac/build/release.env"
  # -g leaves the window behind whatever the maintainer has in front.
  remote "open -g -a Terminal mac/release.command"
  echo "Running mac/release.sh $option on the Mac as $version (build $build), in a Terminal window"
  echo "  its log there is $checkout/$log"
  deadline=$((SECONDS + ${MAC_RUN_MINUTES:-60} * 60))
  while :; do
    lines=$(remote "[ -f $log ] && sed -n '$((seen + 1)),\$p' $log || true")
    if [ -n "$lines" ]; then
      seen=$((seen + $(printf '%s\n' "$lines" | wc -l)))
      printf '%s\n' "$lines" | grep -E '^(notarization of|built |Cera Mail\.app )' | sed 's/^/  /' || true
      if status=$(printf '%s\n' "$lines" | sed -n 's/^exit \([0-9][0-9]*\)$/\1/p' | tail -n 1) && [ -n "$status" ]; then
        break
      fi
    fi
    if [ "$asked" = no ] && remote "pgrep -x SecurityAgent >/dev/null"; then
      echo "  a keychain dialog is open on the Mac and waits for the maintainer"
      asked=yes
    fi
    [ "$SECONDS" -lt "$deadline" ] ||
      die "the release build on the Mac has not ended after ${MAC_RUN_MINUTES:-60} minutes; its log: $checkout/$log"
    sleep 15
  done
  remote "tail -n 12 $log"
  return "$status"
}

lsregister=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister

# mac_script ARGS...: the script on stdin runs in bash 3.2 on the Mac, with ARGS as $1...; no checkout needed there.
# It may call `tidy PATH...`, this checkout's mac/tidy-apps.sh sent with it: the apps under each PATH deleted, then
# unregistered, the one way a record stays gone (the script says why).
mac_script() {
  local words="" word script
  for word in "$@"; do words+=" $(printf '%q' "$word")"; done
  script=$(cat)
  # shellcheck disable=SC2029
  {
    # shellcheck disable=SC2016 # expanded on the Mac
    printf '%s\n' 'cera_tidy=$(mktemp -t cera-tidy)' 'trap '"'"'rm -f "$cera_tidy"'"'"' EXIT' \
      'cat > "$cera_tidy" <<'"'"'CERA_TIDY_SCRIPT'"'"''
    cat mac/tidy-apps.sh
    # shellcheck disable=SC2016
    printf '%s\n' 'CERA_TIDY_SCRIPT' 'tidy() { bash "$cera_tidy" "$@"; }'
    printf '%s\n' "$script"
  } | ssh "${ssh_options[@]}" "$MAC_HOST" "bash -s --$words"
}

# The Mac folder of a worktree given as a path, its folder's name or the Mac folder's name.
mac_folder_of() {
  local name
  name=$(basename "$1")
  case $name in cera-*) ;; *) name=cera-$name ;; esac
  case $name in
    cera- | *[!A-Za-z0-9._-]* | -* | .*) die "not a worktree's name: $1" ;;
  esac
  printf '%s\n' "$name"
}

drop_checkout() {
  local usage="usage: ci/mac.sh drop WORKTREE" name
  [ $# -eq 1 ] || die "$usage"
  name=$(mac_folder_of "$1")
  if [ "$dry_run" = yes ]; then
    echo "dry run, would unregister every app under ~/Developer/Private/$name on the Mac and delete the folder"
    return
  fi
  mac_script "$name" "$lsregister" <<'SCRIPT'
dir=$HOME/Developer/Private/$1
lsregister=$2
if [ ! -d "$dir" ]; then echo "no checkout $dir on the Mac: nothing to drop"; exit 0; fi
# Every app, nested ones too: each is a record of its own. -P keeps find from following links out of the folder. The
# folder goes first and the records after: an app unregistered while still on disk is registered again at once.
apps=$(find -P "$dir" -name '*.app' -type d)
rm -rf "$dir"
count=0
while IFS= read -r app; do
  [ -n "$app" ] || continue
  "$lsregister" -u "$app" </dev/null >/dev/null 2>&1 || true
  count=$((count + 1))
done <<< "$apps"
echo "dropped ~/Developer/Private/$1 on the Mac ($count apps unregistered)"
SCRIPT
}

trim_checkout() {
  [ $# -eq 0 ] || die "usage: ci/mac.sh trim"
  if [ "$dry_run" = yes ]; then
    echo "dry run, would delete and unregister the apps under mac/build.noindex and delete all but release/*.dmg"
    return
  fi
  mac_script "$checkout" <<'SCRIPT'
kept=$HOME/$1/mac/build.noindex
[ -d "$kept" ] || { echo "no builds to trim"; exit 0; }
tidy "$kept" >/dev/null
for entry in "$kept"/* "$kept"/.[!.]*; do
  [ -e "$entry" ] || continue
  [ "$entry" = "$kept/release" ] || rm -rf "$entry"
done
for entry in "$kept"/release/* "$kept"/release/.[!.]*; do
  [ -e "$entry" ] || continue
  case $entry in *.dmg) ;; *) rm -rf "$entry" ;; esac
done
echo "kept only: $(ls "$kept/release" 2>/dev/null | tr '\n' ' ')"
SCRIPT
}

# What the audit and the cleaning share on the Mac: the build folders of Cera's checkouts and Cera's folders in Xcode's
# DerivedData (`build_folders`), the outermost apps in one (`apps_in`, not looking into frameworks: Sparkle's
# Updater.app in a build's products is no app of Cera's and is copied into the core from there), and Launch Services'
# records of Cera's bundles or of anything under a build folder, "path<TAB>id" (`records`).
mac_shared='
build_folders() {
  local dir
  for dir in "$HOME"/Developer/Private/cera "$HOME"/Developer/Private/cera-*; do
    [ -d "$dir/mac/build.noindex" ] && echo "$dir/mac/build.noindex"
    # An older checkout'"'"'s real mac/build, before build-folder.sh moved it.
    [ -d "$dir/mac/build" ] && [ ! -L "$dir/mac/build" ] && echo "$dir/mac/build"
  done
  for dir in "$HOME"/Library/Developer/Xcode/DerivedData/Cera*; do [ -d "$dir" ] && echo "$dir"; done
  return 0
}
apps_in() { find -P "$1" \( -name "*.framework" -prune \) -o \( -name "*.app" -type d -print -prune \) 2>/dev/null; }
records() {
  "$lsregister" -dump </dev/null 2>/dev/null | awk -v home="$HOME" '"'"'
    /^path:/ { path = $0; sub(/^path: +/, "", path); sub(/ \(0x[0-9a-f]+\)$/, "", path) }
    /^identifier:/ && ($2 ~ /^dev\.hviid\.Cera/ || index(path, home "/Developer/Private/cera") == 1 && path ~ /\/mac\/build(\.noindex)?\// ||
      index(path, home "/Library/Developer/Xcode/DerivedData/Cera") == 1) { print path "\t" $2 }'"'"' | sort -u
}
'

# The audit's script on the Mac (read-only). The released apps in /Applications, Developer ID signed and without .Dev in
# their bundle ids, are the maintainer's own install (Homebrew cera@beta): listed, never a finding. Dev builds anywhere,
# anything registered or running from a checkout, an app left in a build folder, stale records and orphaned checkouts
# are findings: the build Mac is the maintainer's work computer, where Spotlight lists only their own Cera (D-0140).
audit_once() {
  local worktrees="" path
  # Worktrees here, as the Mac folders their checkouts would have.
  while IFS= read -r path; do
    case $path in worktree\ *) worktrees+=" $(basename "${path#worktree }")" ;; esac
  done < <(git worktree list --porcelain)
  { printf '%s\n' "$mac_shared"; cat <<'SCRIPT'; } | mac_script "$lsregister" $worktrees
lsregister=$1; shift
found=0
mine="/Applications/Cera Mail.app"
own=no
if [ -d "$mine" ] && codesign -dvv "$mine" 2>&1 | grep -q 'Authority=Developer ID Application'; then own=yes; fi
# is_own PATH ID: the maintainer's own released install.
is_own() {
  [ "$own" = yes ] || return 1
  case $1 in "$mine" | "$mine"/*) ;; *) return 1 ;; esac
  case $2 in *.Dev | *.Dev.*) return 1 ;; esac
  return 0
}
note() { echo "  $1"; }
finding() { found=$((found + 1)); echo "  $1"; }

echo "Spotlight, by bundle id and by name:"
n=0
while IFS= read -r line; do
  [ -n "$line" ] || continue
  n=$((n + 1))
  if is_own "$line" ""; then note "$line  [the maintainer's own install]"; else finding "$line"; fi
done < <( { mdfind "kMDItemCFBundleIdentifier == 'dev.hviid.Cera*'"; mdfind "kMDItemFSName == 'Cera*.app'"; } </dev/null | sort -u)
[ "$n" -gt 0 ] || note none

echo "Launch Services, Cera's bundles and anything under a build folder:"
n=0
while IFS=$'\t' read -r path id; do
  [ -n "$path" ] || continue
  n=$((n + 1))
  if is_own "$path" "$id"; then note "$path ($id)  [the maintainer's own install]"
  elif [ ! -e "$path" ]; then finding "$path ($id)  [stale: gone from disk]"
  else finding "$path ($id)"; fi
done < <(records)
[ "$n" -gt 0 ] || note none

# An app left on disk in a build folder is listed again by Spotlight whenever Launch Services changes, however often it
# is unregistered: siriknowledged registers every bundle it knows that is still there (mac/tidy-apps.sh).
echo "Apps left in build folders (registered again while they are on disk):"
n=0
while IFS= read -r folder; do
  while IFS= read -r app; do
    [ -n "$app" ] || continue
    n=$((n + 1))
    finding "$app"
  done < <(apps_in "$folder")
done < <(build_folders)
[ "$n" -gt 0 ] || note none

echo "Running Cera apps:"
n=0
while IFS= read -r line; do
  [ -n "$line" ] || continue
  n=$((n + 1))
  case $line in
    *" $mine/"*) if [ "$own" = yes ]; then note "$line  [the maintainer's own install]"; else finding "$line"; fi ;;
    *) finding "$line" ;;
  esac
done < <(pgrep -fl '/Cera[^/]*\.app/Contents/MacOS/' </dev/null || true)
[ "$n" -gt 0 ] || note none

echo "Checkouts with no worktree (kept: the release's, the everyday one):"
n=0
for dir in "$HOME"/Developer/Private/cera-*; do
  [ -d "$dir" ] || continue
  name=$(basename "$dir")
  [ "$name" = cera-release ] && continue
  known=no
  for tree in "$@"; do [ "cera-$tree" = "$name" ] && known=yes; done
  if [ "$known" = no ]; then finding "~/Developer/Private/$name"; n=1; fi
done
[ "$n" -gt 0 ] || note none

echo "findings: $found"
[ "$found" = 0 ] && exit 0
exit 1
SCRIPT
}

# Cera's build caches on the Mac (D-0045): a checkout and its build stay between tasks, so the next build of a worktree
# rebuilds only what changed; only when they reach the limit together do the oldest builds go. The script prints one
# line per cache, "KB<TAB>last use<TAB>path", then the total, and with --clean deletes oldest first down to three
# quarters of the limit.
caches_mac() {
  local clean=no
  case ${1:-} in --clean) clean=yes; shift ;; esac
  [ $# -eq 0 ] || die "usage: ci/mac.sh caches [--clean]"
  local limit=${CERA_MAC_CACHE_GB:-1000}
  case $limit in '' | *[!0-9]*) die "CERA_MAC_CACHE_GB is not a whole number of GB: $limit" ;; esac
  if [ "$dry_run" = yes ]; then clean=dry; fi
  mac_script "$lsregister" "$limit" "$clean" <<'SCRIPT'
lsregister=$1 limit=$2 clean=$3
running=$(pgrep -fl '/Cera[^/]*\.app/Contents/MacOS/' </dev/null || true)
list=$(mktemp)
# A checkout's builds, with its last sync (the time its .git/HEAD was written) as its last use.
for dir in "$HOME"/Developer/Private/cera "$HOME"/Developer/Private/cera-*; do
  [ -d "$dir" ] || continue
  [ "$(basename "$dir")" = cera-release ] && continue
  used=$(stat -f %m "$dir/.git/HEAD" 2>/dev/null || stat -f %m "$dir")
  for build in "$dir/target" "$dir/mac/build.noindex"; do
    [ -d "$build" ] || continue
    printf '%s\t%s\t%s\n' "$(du -sk "$build" 2>/dev/null | cut -f1)" "$used" "$build" >> "$list"
  done
done
for folder in "$HOME"/Library/Developer/Xcode/DerivedData/Cera*; do
  [ -d "$folder" ] || continue
  printf '%s\t%s\t%s\n' "$(du -sk "$folder" | cut -f1)" "$(stat -f %m "$folder")" "$folder" >> "$list"
done
total=$(awk -F'\t' '{ s += $1 } END { print s + 0 }' "$list")
gb() { echo $(( ($1 + 524288) / 1048576 )); }
sort -t$'\t' -k2,2n "$list" | while IFS=$'\t' read -r kb used path; do
  printf '  %5s GB  %s  %s\n' "$(gb "$kb")" "$(date -r "$used" '+%Y-%m-%d %H:%M')" "${path#$HOME/}"
done
echo "total: $(gb "$total") GB of Cera's build caches, the limit $limit GB"
limit_kb=$((limit * 1048576))
if [ "$clean" = no ] || [ "$total" -lt "$limit_kb" ]; then rm -f "$list"; exit 0; fi
floor=$((limit_kb * 3 / 4))
echo "at the limit: the oldest builds go until the total is under $((limit * 3 / 4)) GB"
while IFS=$'\t' read -r kb used path; do
  [ "$total" -ge "$floor" ] || break
  case $running in *"$path/"*) echo "  kept, running: ${path#$HOME/}"; continue ;; esac
  if [ "$clean" = dry ]; then echo "  would delete ${path#$HOME/}"; total=$((total - kb)); continue; fi
  tidy "$path" >/dev/null
  rm -rf "$path"
  total=$((total - kb))
  echo "  deleted ${path#$HOME/} ($(gb "$kb") GB)"
done < <(sort -t$'\t' -k2,2n "$list")
rm -f "$list"
echo "total now: $(gb "$total") GB"
SCRIPT
}

# Deletes the apps left in the build folders (mac/tidy-apps.sh: deleted, then unregistered, since the system registers
# again what it still finds on disk), then unregisters stale records and those under the build folders. Only builds:
# the sources stay, and so do a running app's tree, a build folder in use (a process running from or in that checkout:
# a build, a copy to a VM), one changed in the last 10 minutes (a build just made, about to be copied), and the
# release's checkout, whose apps mac/release.sh and `trim` delete themselves. Never /Applications unless the path is
# gone, never another project's. Cera's folders in Xcode's DerivedData are deleted whole, listed first.
clean_records() {
  { printf '%s\n' "$mac_shared"; cat <<'SCRIPT'; } | mac_script "$lsregister"
lsregister=$1
running=$(pgrep -fl '/Cera[^/]*\.app/Contents/MacOS/' </dev/null || true)
busy() {
  local checkout
  case $1 in "$HOME"/Developer/Private/*) ;; *) return 1 ;; esac
  checkout=${1#"$HOME"/Developer/Private/}
  checkout=$HOME/Developer/Private/${checkout%%/*}
  pgrep -f "$checkout/" </dev/null >/dev/null 2>&1
}
deleted=0
while IFS= read -r folder; do
  case $folder in "$HOME"/Developer/Private/cera-release/*) continue ;; esac
  if busy "$folder"; then echo "  kept, in use: $folder"; continue; fi
  case $folder in
    "$HOME"/Library/Developer/Xcode/DerivedData/*)
      case $running in *"$folder/"*) echo "  kept, running: $folder"; continue ;; esac
      echo "  deleting $folder"
      tidy "$folder" >/dev/null
      rm -rf "$folder"
      deleted=$((deleted + 1))
      continue ;;
  esac
  while IFS= read -r app; do
    [ -n "$app" ] || continue
    case $running in *"$app/"*) echo "  kept, running: $app"; continue ;; esac
    if [ -n "$(find -P "$app" -maxdepth 3 -mmin -10 2>/dev/null | head -n 1)" ]; then echo "  kept, built in the last 10 minutes: $app"; continue; fi
    tidy "$app"
    deleted=$((deleted + 1))
  done < <(apps_in "$folder")
done < <(build_folders)
echo "deleted $deleted apps and DerivedData folders"
done_count=0
while IFS=$'\t' read -r path id; do
  [ -n "$path" ] || continue
  take=no
  # A record whose path is gone goes anywhere, /Applications included; what is there is never touched (the maintainer's
  # own install is present, so never stale).
  [ -e "$path" ] || take=yes
  case $path in /Applications/*) [ "$take" = yes ] || continue ;; esac
  case $path in "$HOME"/Developer/Private/cera*/mac/build/* | "$HOME"/Developer/Private/cera*/mac/build.noindex/*) take=yes ;; esac
  [ "$take" = yes ] || continue
  case $running in *"$path/"*) echo "  kept, running: $path"; continue ;; esac
  "$lsregister" -u "$path" </dev/null >/dev/null 2>&1 || true
  done_count=$((done_count + 1))
done < <(records)
echo "unregistered $done_count records"
SCRIPT
}

audit_mac() {
  local clean=no status=0 before after
  case ${1:-} in --clean) clean=yes; shift ;; esac
  [ $# -eq 0 ] || die "usage: ci/mac.sh audit [--clean]"
  ssh "${ssh_options[@]}" "$MAC_HOST" true </dev/null || die "the Mac does not answer"
  if [ "$clean" = no ]; then
    audit_once || status=$?
    [ "$status" = 0 ] && echo "clean" ||
      echo "NOT CLEAN: the build Mac shows Cera beyond the maintainer's own install; clean what is listed (ci/mac.sh audit --clean for builds and records; ci/mac.sh drop WORKTREE for a checkout)"
    return "$status"
  fi
  echo "== before =="
  before=$(audit_once) || true
  printf '%s\n' "$before"
  echo "== cleaning =="
  clean_records
  echo "== after =="
  after=$(audit_once) || status=$?
  printf '%s\n' "$after"
  echo "findings before: $(printf '%s\n' "$before" | sed -n 's/^findings: //p'), after: $(printf '%s\n' "$after" | sed -n 's/^findings: //p')"
  return "$status"
}

get_file() {
  local path=${1:?usage: ci/mac.sh get PATH DIRECTORY} directory=${2:?usage: ci/mac.sh get PATH DIRECTORY}
  mkdir -p "$directory"
  scp -q "${ssh_options[@]}" "$MAC_HOST:$checkout/$path" "$directory/"
  echo "$directory/$(basename "$path")"
}

put_file() {
  local file=${1:?usage: ci/mac.sh put FILE DIRECTORY} directory=${2:?usage: ci/mac.sh put FILE DIRECTORY}
  if [ "$dry_run" = yes ]; then
    echo "dry run, would copy $file to the Mac's $directory/"
    return
  fi
  remote "mkdir -p $(printf '%q' "$directory")"
  scp -q "${ssh_options[@]}" "$file" "$MAC_HOST:$checkout/$directory/"
}

case ${1:-} in
  sync) shift; sync_checkout "$@" ;;
  get) shift; get_file "$@" ;;
  put) shift; put_file "$@" ;;
  reach) ssh "${ssh_options[@]}" "$MAC_HOST" true </dev/null ;;
  release) shift; release_app "$@" ;;
  sh) shift; remote "$*" ;;
  drop) shift; drop_checkout "$@" ;;
  trim) shift; trim_checkout "$@" ;;
  audit) shift; audit_mac "$@" ;;
  caches) shift; caches_mac "$@" ;;
  *) sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//'; exit 2 ;;
esac
