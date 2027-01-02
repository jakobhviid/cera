#!/usr/bin/python3
# Runs in the VM's session (lab/gnome-vm/eds.sh sends it there): makes, changes, lists and removes objects in Evolution
# Data Server's calendars and address books through libecal and libebook, as GNOME Calendar, Contacts and Evolution do.
import sys

import gi

gi.require_version("EDataServer", "1.2")
gi.require_version("ECal", "2.0")
gi.require_version("EBook", "1.2")
gi.require_version("EBookContacts", "1.2")
gi.require_version("ICalGLib", "3.0")
from gi.repository import EBook, EBookContacts, ECal, EDataServer, ICalGLib

MODS = {"this": ECal.ObjModType.THIS, "this-and-future": ECal.ObjModType.THIS_AND_FUTURE, "all": ECal.ObjModType.ALL}


def text(raw):
    # \r\n and \n are line ends; @file:PATH is the content of a file in the VM (a picture's base64, say).
    raw = raw.replace("\\r\\n", "\n").replace("\\n", "\n")
    while "@file:" in raw:
        head, rest = raw.split("@file:", 1)
        path, _, tail = rest.partition("\n")
        raw = head + open(path).read().strip() + "\n" + tail
    return raw


def main(kind, uid, what, *args):
    registry = EDataServer.SourceRegistry.new_sync(None)
    source = registry.ref_source(uid)
    if source is None:
        sys.exit("no source " + uid)
    if kind == "calendar":
        client = ECal.Client.connect_sync(source, ECal.ClientSourceType.EVENTS, 30, None)
        if what == "list":
            for each in client.get_object_list_sync("#t", None)[1]:
                print(each.as_ical_string().replace("\r\n", "\n").strip())
                print("----")
        elif what == "create":
            print(client.create_object_sync(ICalGLib.Component.new_from_string(text(args[0])), ECal.OperationFlags.NONE, None))
        elif what == "modify":
            client.modify_object_sync(ICalGLib.Component.new_from_string(text(args[1])), MODS[args[0]], ECal.OperationFlags.NONE, None)
        elif what == "remove":
            client.remove_object_sync(args[0], args[1] if len(args) > 1 and args[1] else None, MODS[args[2] if len(args) > 2 else "all"], ECal.OperationFlags.NONE, None)
        else:
            sys.exit("list, create, modify or remove")
    else:
        client = EBook.BookClient.connect_sync(source, 30, None)
        if what == "list":
            for each in client.get_contacts_sync("(contains \"x-evolution-any-field\" \"\")", None)[1]:
                print(each.to_string().replace("\r\n", "\n").strip())
                print("----")
        elif what == "create":
            print(client.add_contact_sync(EBookContacts.Contact.new_from_vcard(text(args[0])), EBookContacts.BookOperationFlags.NONE, None)[1])
        elif what == "modify":
            client.modify_contact_sync(EBookContacts.Contact.new_from_vcard(text(args[0])), EBookContacts.BookOperationFlags.NONE, None)
        elif what == "remove":
            client.remove_contact_by_uid_sync(args[0], EBookContacts.BookOperationFlags.NONE, None)
        else:
            sys.exit("list, create, modify or remove")


main(*sys.argv[1:])
