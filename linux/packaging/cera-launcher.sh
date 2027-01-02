#!/bin/sh
# Cera's launcher, `bin/cera` in the release tarball (ARCHITECTURE.md, "Packaging"). The window, libexec/cera beside
# it, needs glibc 2.43, GNOME 49's libraries (libadwaita 1.8, GTK 4.18), WebKitGTK 6.0 (for message bodies) and
# GStreamer, and binds every symbol as it loads, so on a system without one of them the loader stops it before it can
# say anything, and someone who opened it from the app grid sees nothing. This looks first: an older C library, a
# libadwaita older or missing, or any library the window links that this system lacks (`libraries` below, every one
# of them), and it says which and what to install on stderr and, to someone without a terminal, in a dialog or a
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

# The names in the loader's cache for this machine, one a line, read once (ldconfig, which may not be on a user's PATH).
cached=""
for ldconfig in ldconfig /sbin/ldconfig /usr/sbin/ldconfig; do
    if cache=$("$ldconfig" -p 2>/dev/null); then
        cached=$(printf '%s\n' "$cache" | sed -n "s/^[[:space:]]*\([^[:space:]]*\) (.*$abi.*) => .*/\1/p")
        break
    fi
done

# The library NAME the loader takes, in `found`: the first in LD_LIBRARY_PATH, else one in the loader's cache (its
# name alone, as the loader finds it by its name), else one in the usual folders; empty where there is none. Shell
# alone, no program started, as it runs for each of the window's libraries before every start.
find_library() {
    name=$1
    found=""
    saved_ifs=$IFS
    IFS=:
    for folder in ${LD_LIBRARY_PATH-}; do
        if [ -n "$folder" ] && [ -f "$folder/$name" ]; then
            found=$folder/$name
            break
        fi
    done
    IFS=$saved_ifs
    if [ -z "$found" ]; then
        case "
$cached
" in
            *"
$name
"*) found=$name ;;
        esac
    fi
    if [ -z "$found" ]; then
        for folder in /usr/lib64 "/usr/lib/$triplet" /lib64 "/lib/$triplet" /usr/lib /lib; do
            if [ -f "$folder/$name" ]; then
                found=$folder/$name
                break
            fi
        done
    fi
}

# libadwaita's file, whose symbols say its version (below): where the cache has it, the path the cache names.
find_library libadwaita-1.so.0
adwaita=$found
if [ "$adwaita" = libadwaita-1.so.0 ]; then
    adwaita=$(printf '%s\n' "$cache" | sed -n "s/^[[:space:]]*libadwaita-1\.so\.0 (.*$abi.*) => //p" | head -n 1)
fi

# Every library the window links (its NEEDED, `readelf -d libexec/cera`) but glibc's own (libc, libm, the loader),
# whose version is checked below, each with what it is and the package that has it on Fedora, on Ubuntu and Debian,
# and on Arch. These are the desktop's base (GLib, GTK 4, libadwaita, WebKitGTK 6.0, GStreamer's and the C++ runtime's
# libraries), which a GNOME or Plasma desktop that runs Cera has; anything else the window needs is built in (libvpx,
# OpenSSL, the echo canceller) or loaded when it is used (Poppler, for a PDF's preview). cera-tarball.sh refuses a
# window that links a library not on this list, so a new one is looked for here or the build stops (ARCHITECTURE.md,
# "Linux", "Only the desktop's base is linked").
libraries='libglib-2.0.so.0|GLib|glib2|libglib2.0-0t64|glib2
libgobject-2.0.so.0|GLib|glib2|libglib2.0-0t64|glib2
libgio-2.0.so.0|GLib|glib2|libglib2.0-0t64|glib2
libgtk-4.so.1|GTK 4|gtk4|libgtk-4-1|gtk4
libgraphene-1.0.so.0|GTK 4|graphene|libgraphene-1.0-0|graphene
libpango-1.0.so.0|GTK 4|pango|libpango-1.0-0|pango
libcairo.so.2|GTK 4|cairo|libcairo2|cairo
libcairo-gobject.so.2|GTK 4|cairo-gobject|libcairo-gobject2|cairo
libgdk_pixbuf-2.0.so.0|GTK 4|gdk-pixbuf2|libgdk-pixbuf-2.0-0|gdk-pixbuf2
libadwaita-1.so.0|libadwaita|libadwaita|libadwaita-1-0|libadwaita
libwebkitgtk-6.0.so.4|WebKitGTK 6.0|webkitgtk6.0|libwebkitgtk-6.0-4|webkitgtk-6.0
libjavascriptcoregtk-6.0.so.1|WebKitGTK 6.0|javascriptcoregtk6.0|libjavascriptcoregtk-6.0-1|webkitgtk-6.0
libsoup-3.0.so.0|WebKitGTK 6.0|libsoup3|libsoup-3.0-0|libsoup3
libgstreamer-1.0.so.0|GStreamer|gstreamer1|libgstreamer1.0-0|gstreamer
libgstbase-1.0.so.0|GStreamer|gstreamer1|libgstreamer1.0-0|gstreamer
libgstapp-1.0.so.0|GStreamer|gstreamer1-plugins-base|libgstreamer-plugins-base1.0-0|gst-plugins-base-libs
libgstvideo-1.0.so.0|GStreamer|gstreamer1-plugins-base|libgstreamer-plugins-base1.0-0|gst-plugins-base-libs
libgstpbutils-1.0.so.0|GStreamer|gstreamer1-plugins-base|libgstreamer-plugins-base1.0-0|gst-plugins-base-libs
libstdc++.so.6|the C++ runtime|libstdc++|libstdc++6|gcc-libs
libgcc_s.so.1|the C++ runtime|libgcc|libgcc-s1|gcc-libs'

# Each library on the list this system lacks, as `NAME (WHAT; Fedora: P; Ubuntu and Debian: P; Arch: P)`, one a line.
missing=$(printf '%s\n' "$libraries" | while IFS='|' read -r library what fedora debian arch; do
    find_library "$library"
    if [ -z "$found" ]; then
        printf '%s (%s; Fedora: %s; Ubuntu and Debian: %s; Arch: %s)\n' "$library" "$what" "$fedora" "$debian" "$arch"
    fi
done)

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

if glibc_new_enough && adwaita_new_enough && [ -z "$missing" ]; then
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
elif [ "$(printf '%s\n' "$missing" | wc -l)" -eq 1 ]; then
    reason="Cera needs a library this system lacks: $missing."
else
    reason=$(printf 'Cera needs libraries this system lacks:\n%s' "$missing")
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
