#!/usr/bin/env bash
# Make, change, list and remove objects in Evolution Data Server's calendars and address books on the VM, through
# libecal and libebook (eds.py, run in the session), as GNOME Calendar, Contacts and Evolution do. For a check of the
# system sync (ARCHITECTURE.md, "Calendars in from the system"): the test's objects are named plainly ("Cera test ...")
# and removed after. \r\n and \n in an argument are line ends.
#
#   lab/gnome-vm/eds.sh calendar SOURCE list                        every object as EDS gives it
#   lab/gnome-vm/eds.sh calendar SOURCE create 'BEGIN:VEVENT\r\n...'   one object; prints its UID
#   lab/gnome-vm/eds.sh calendar SOURCE modify MOD 'BEGIN:VEVENT...'   MOD is this, this-and-future or all
#   lab/gnome-vm/eds.sh calendar SOURCE remove UID [RID [MOD]]      an object, or an occurrence by RECURRENCE-ID
#   lab/gnome-vm/eds.sh book SOURCE list | create 'BEGIN:VCARD...' | modify 'BEGIN:VCARD...' | remove UID
#
# `@file:PATH` on a line of its own value is the content of that file in the VM (a picture's base64, for PHOTO).
#
# SOURCE is the source's UID in the registry ("system-calendar" and "system-address-book" are the local ones).
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
. "$here/common.sh"
[ $# -ge 3 ] || die "usage: $0 calendar|book SOURCE list|create|modify|remove [...]"
"$here/run-in-session.sh" python3 -c "$(cat "$here/eds.py")" "$@"
