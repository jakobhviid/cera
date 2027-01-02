#!/bin/sh
# Cera's launcher, `bin/cera` in the release tarball (ARCHITECTURE.md, "Packaging"). The window, libexec/cera beside
# it, needs glibc 2.43, GNOME 49's libraries (libadwaita 1.8, GTK 4.18) and WebKitGTK 6.0 (for message bodies), and
# binds every symbol as it loads, so on a system without them the loader stops it before it can say anything, and
# someone who opened it from the app grid sees nothing. This looks first: an older C library, a libadwaita older or
# missing, or no WebKitGTK 6.0, and it says why on stderr and, to someone without a terminal, in a dialog or a
# notification, and exits with 1. Otherwise it becomes the window, with the arguments as given. Adapted from Vox
# Nubis's (THIRD-PARTY-NOTICES.md).
#
# Message bodies are drawn on the CPU always. To try the GPU, use CERA_WEBKIT_GPU=on cera; a web process crash
# falls back to the CPU for the rest of the run. ARCHITECTURE.md, "Linux".

# Where the requirements are, for someone on an older system.
address=https://github.com/jakobhviid/cera#install

# The install's folder, through links: Homebrew links its bin/cera to this file in the Caskroom.
here=$(dirname "$(readlink -f "$0" 2>/dev/null || printf '%s\n' "$0")")
window=$(dirname "$here")/libexec/cera

# This machine's name for its libraries, in the loader's cache (`libc6,x86-64`) and in Debian's folders.
case $(uname -m) in
    aarch64) abi=AArch64 triplet=aarch64-linux-gnu ;;
    *) abi=x86-64 triplet=x86_64-linux-gnu ;;
esac

# The library NAME the loader takes: the first in LD_LIBRARY_PATH, else the one in the loader's cache (ldconfig, which
# may not be on a user's PATH), else one in the usual folders.
find_library() {
    name=$1
    found=""
    for folder in $(printf '%s\n' "${LD_LIBRARY_PATH-}" | tr ':' ' '); do
        if [ -f "$folder/$name" ]; then
            found=$folder/$name
            break
        fi
    done
    if [ -z "$found" ]; then
        for ldconfig in ldconfig /sbin/ldconfig /usr/sbin/ldconfig; do
            if cache=$("$ldconfig" -p 2>/dev/null); then
                escaped=$(printf '%s' "$name" | sed 's/\./\\./g')
                found=$(printf '%s\n' "$cache" | sed -n "s/^[[:space:]]*$escaped (.*$abi.*) => //p" | head -n 1)
                break
            fi
        done
    fi
    if [ -z "$found" ]; then
        for folder in /usr/lib64 "/usr/lib/$triplet" /lib64 "/lib/$triplet" /usr/lib /lib; do
            if [ -f "$folder/$name" ]; then
                found=$folder/$name
                break
            fi
        done
    fi
    printf '%s\n' "$found"
}

adwaita=$(find_library libadwaita-1.so.0)
webkit=$(find_library libwebkitgtk-6.0.so.4)
# Poppler's glib library, which draws a PDF in the attachment preview (linked in, so without it the program does not start).
poppler=$(find_library libpoppler-glib.so.8)

# The C library's version, as `glibc 2.43`.
glibc=$(getconf GNU_LIBC_VERSION 2>/dev/null | sed -n 's/^glibc //p')
glibc_new_enough() {
    [ -n "$glibc" ] || return 0
    major=${glibc%%.*}
    minor=${glibc#*.}
    minor=${minor%%.*}
    [ "$major" -gt 2 ] || { [ "$major" -eq 2 ] && [ "$minor" -ge 43 ]; }
}

# libadwaita new enough: it has a function 1.8 added, whose name is a string in the library's table of symbols.
adwaita_new_enough() {
    [ -n "$adwaita" ] && LC_ALL=C grep -q adw_shortcuts_dialog_new "$adwaita" 2>/dev/null
}

if glibc_new_enough && adwaita_new_enough && [ -n "$webkit" ] && [ -n "$poppler" ]; then
    # This launcher's path as it was started, links kept (Homebrew's bin/cera): what a restart for an update starts,
    # which by then is the new version's (ARCHITECTURE.md, "Restarting for an update").
    case $0 in /*) CERA_PROGRAM=$0 && export CERA_PROGRAM ;; esac
    exec "$window" "$@"
fi

needs="Cera needs glibc 2.43, GNOME 49's libraries (libadwaita 1.8 and GTK 4.18), and WebKitGTK 6.0, or newer"
if ! glibc_new_enough; then
    reason="$needs, and this system's C library is glibc $glibc."
elif [ -z "$adwaita" ]; then
    reason="$needs, and this system has no libadwaita."
elif ! adwaita_new_enough; then
    reason="$needs, and this system's libadwaita is older."
elif [ -z "$webkit" ]; then
    reason="$needs, and this system has no WebKitGTK 6.0 (Fedora: webkitgtk6.0; Ubuntu and Debian: libwebkitgtk-6.0-4)."
else
    reason="Cera needs Poppler's glib library, which draws a PDF in the attachment preview, and this system has none (Fedora: poppler-glib; Ubuntu and Debian: libpoppler-glib8t64; Arch: poppler-glib)."
fi
systems="New enough: Fedora 44 and newer, Ubuntu 26.04 LTS and newer, Arch and other rolling distributions."
printf 'error: %s\n%s\nSee %s\n' "$reason" "$systems" "$address" >&2

# Opened without a terminal (the app grid, a launcher), stderr goes unseen: a dialog where zenity is, which returns 0
# or 1 once closed, else a notification that stays until dismissed.
if [ ! -t 2 ] && [ -n "${WAYLAND_DISPLAY-}${DISPLAY-}" ]; then
    title="Cera cannot start"
    body=$(printf '%s\n\n%s\n\n%s' "$reason" "$systems" "$address")
    shown=127
    if command -v zenity >/dev/null 2>&1; then
        zenity --error --title="$title" --width=480 --text="$body" 2>/dev/null
        shown=$?
    fi
    if [ "$shown" -gt 1 ]; then
        notify-send --app-name="Cera" --icon=dev.hviid.Cera --urgency=critical "$title" "$body" 2>/dev/null ||
            gdbus call --session --dest=org.freedesktop.Notifications --object-path=/org/freedesktop/Notifications \
                --method=org.freedesktop.Notifications.Notify '"Cera"' 0 '"dev.hviid.Cera"' "\"$title\"" \
                "\"$body\"" '[]' "{'urgency': <byte 2>}" 0 >/dev/null 2>&1
    fi
fi
exit 1
