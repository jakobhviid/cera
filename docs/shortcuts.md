# Keyboard shortcuts

The full key set for Cera's three windows on GNOME (also run on KDE Plasma) and the Mac, proposed and checked
2026-12-26 and adopted by DESIGN.md ("Keyboard shortcuts"), which keeps the principles and points here. A key that
changes changes here, with its reason; "unverified" keys are checked on the lab VMs before the menus are built. It follows the maintainer's rules: triage by keyboard first, no
single-letter keys, ⌘K or Ctrl+K for Go To, ⇧⌘K or Ctrl+Shift+K for its message mode, ⇧⌘M or Ctrl+Shift+M for
Move to…, Apple's apps on the Mac, GNOME's keys and apps on GNOME, the Mac's side when unsure. **The pinned rows stay**
(maintainer, 2026-12-26; worded Pinned since D-0071, 2027-01-01): ⌘1 to ⌘9 and Ctrl+1 to Ctrl+9 go to the pinned rows only, a view kept on this computer.

Keys are written ⌘ ⇧ ⌥ ⌃ on the Mac and Ctrl, Shift, Alt on GNOME. Sources are at the end.

## 1. Principles

1. **One letter, one idea, both platforms.** ⌘X on the Mac is Ctrl+X on GNOME, ⇧⌘X is Ctrl+Shift+X, ⌥⌘X is
   Ctrl+Alt+X. A difference is forced only by a platform's own key or a clash, and the table says which.
2. **⌘ (Ctrl) is the act; ⇧⌘ (Ctrl+Shift) is its variant, picker or container.** Reply and Reply All; Go To and its
   message mode; Today and Go to Date; New Contact and New Group; New Event and New Calendar.
3. **⌃⌘ is Mail's "put this message somewhere" family on the Mac** (Apple's Archive ⌃⌘A, Move to Predicted ⌃⌘M,
   ⌃⌘1 to ⌃⌘9), so Label As… and Snooze… join it. GNOME has no counterpart (Super belongs to the Shell), so these take
   Geary's key or a free Ctrl letter.
4. **⌥⌘ (Ctrl+Alt) is for windows, panes and the rarer sibling:** the three windows, a new viewer window, the
   inspector, the search field, Empty Spam beside Move to Spam. Apple's HIG: "Use the Option modifier sparingly for
   less-common commands".
5. **Places in a window: Alt+1 to Alt+4 on GNOME, ⌃1 to ⌃4 on the Mac** (Vox Nubis): 1 the sidebar, 2 the list or
   grid, 3 the item (message, event, card), 4 the reply being written. **Stepping: Alt+arrows on GNOME** (GNOME's
   navigation keys), Vox Nubis's keys on the Mac.
6. **Keys follow the window.** ⌘N is New Message, New Event or New Contact; ⌘1 is a pinned row in Mail and Day in
   Calendar, as Apple's own apps split them.
7. **Text first.** While a text view or field has the focus its editing keys win (⌘K adds a link, Ctrl+B is bold);
   Escape gives the focus back and the window's key works again.
8. **Never Super, never a bare letter, never Ctrl alone with a letter on the Mac** (NSTextView's Emacs keys). Bare
   non-letters keep their usual jobs: arrows, Return, Escape, Space, Delete.
9. **Go To shows every key** on its row, and the shortcuts dialog (GNOME) and Help ▸ Keyboard Shortcuts (Mac) list
   them per window, so a key once found by name is learned.
10. **A key is reached where the keyboard has it** (section 7): on GNOME the keys follow the keyboard's layout, a
   Danish one with a map of its own, and every key Go To, the menus, the tooltips and the dialog name is one that
   layout reaches without AltGr.

**The same idea on the same key in every window:**

| Idea | GNOME | Mac |
|---|---|---|
| New item | Ctrl+N | ⌘N |
| New container (folder, calendar, group) | Ctrl+Shift+N | ⇧⌘N, except Mail, where Apple's ⇧⌘N gets mail |
| Delete the selection | Delete | ⌫ (⌘⌫ in menus) |
| Edit | Ctrl+E in Calendar, Ctrl+L in Contacts | ⌘E in Calendar, ⌘L in Contacts (Apple's own split) |
| Get Info; inspector or person pane | Alt+Return; Ctrl+Alt+I | ⌘I; ⌥⌘I |
| Find in what is shown | Ctrl+F | ⌘F |
| Search all mail | Ctrl+Shift+K | ⇧⌘K |
| Go To | Ctrl+K | ⌘K |
| Sidebar | F9 | ⌃⌘S |
| Undo, Redo | Ctrl+Z, Ctrl+Shift+Z | ⌘Z, ⇧⌘Z |
| Next, previous item | Alt+Down, Alt+Up | ⌃⌘↓, ⌃⌘↑ in Mail; ⌘], ⌘[ in Contacts |
| Import | Ctrl+O | ⌘O |

## 2. The full table

Status: **verified** means both keys were read with that meaning in an official source (Apple's support pages and
HIG; GNOME's HIG; Geary's, GNOME Calendar's and GNOME Contacts' own shortcuts dialogs in their source); **Mac
verified** or **GNOME verified** means one side; **unverified** means neither, which includes every new key. "none"
means no key on purpose.

### Everywhere

| Command | GNOME | Mac | Source or reason | Status |
|---|---|---|---|---|
| Go To | Ctrl+K | ⌘K | Vox Nubis; maintainer. On the Mac Go To… in Mail's Mailbox menu and at the top of Calendar's and Contacts' View menus (`cera_core::mac_menus`); ⌘K again closes the card | GNOME verified (VM, 2026-12-26); Mac bound in each app (9D), seen opening and closing the card on the test VM (2026-12-30) |
| Search mail (Go To's message mode) | Ctrl+Shift+K | ⇧⌘K | Vox Nubis; maintainer. In Mail it shows the window's search field (the window's top-left search button does the same) and focuses it, and the field shows the same mode; from Calendar and Contacts it opens Go To's | GNOME verified (Mail's field; Calendar's, VM 2026-12-28: the window opens, Return lists the results in Mail, Enter on a message opens it there); Mac verified (Mail's toolbar field, test VM 2, 2026-12-31; message mode's card from Calendar and Contacts not yet seen there) |
| Focus the window's search field | Ctrl+Alt+F | ⌥⌘F | Apple HIG "Jump to the search field"; GNOME the Mac's. On GNOME in Mail it shows the field if it is hidden | Mac verified |
| New item of the window | Ctrl+N | ⌘N | GNOME HIG; Mail, Calendar, Contacts | verified (New Message on the GNOME VM, 2026-12-26) |
| Mail, Calendar, Contacts window | Ctrl+Alt+1, 2, 3 | ⌥⌘1, 2, 3 | new; ⌥ for windows | GNOME verified for Mail, Calendar and Contacts (VM, 2026-12-27: the keys, the menus and Go To; a raised window can stay behind another when the menu item is used with the window already open); Mac bound in each app's Window menu (8B), ⌥⌘2 seen opening Cera Calendar on the test VM (2026-12-30) |
| Refresh | Ctrl+Alt+R | ⌥⌘R | maintainer, 2026-12-29: one key in Mail, Calendar and Contacts alike, never Ctrl+R (Reply) or Ctrl+Shift+R (Reply All), and no F-key (GNOME Calendar's F5); on the Mac ⌥ as the windows' ⌥⌘ keys, since Calendar.app's ⌘R is Reply in Mail. Asks each open account's next event poll and each shown calendar's change log now (DESIGN.md, "Refresh"); each main menu has it, and Go To finds it by "fetch", "sync", "reload" and "check for new mail" | GNOME built (2026-12-29); the Mac not built |
| Mail window | none | ⌘0 | Mail; GNOME's Ctrl+0 is the HIG's zoom reset | Mac verified |
| Settings, Preferences | Ctrl+, | ⌘, | both HIGs. On GNOME the application's key in every window (each main menu has Preferences…), and a line of the shortcuts dialog's General | verified (GNOME on the VM, 2026-12-27) |
| Search Settings, Preferences | Ctrl+F in Preferences | ⌘F in Settings | System Settings' and GNOME Settings'. The search field at the top of the window's sidebar (D-0059; DESIGN.md, "Settings and Preferences"); Return opens the result selected, Escape clears the field (in an empty one, GNOME's Escape closes the window as ever) | GNOME built (FF, 2027-01-01); Mac built (FF) |
| Back, in a Settings page | the page's Back button | ⌘[ (⌘Æ on a Danish input source) | System Settings' and Finder's ⌘[. `[` is ⌥8 on a Danish Apple keyboard, so the core's words give ⌘Æ there, the key System Settings and Safari show for Back under a Danish input source, read from the system's input source and switching with it (`cera_wire::keys::settings_back`, section 7) | Mac built (W21P3, D-0075; ⌘Æ, W24P1); seen on test VM 2 under both input sources (2027-01-02) |
| Keyboard shortcuts | Ctrl+? | Help ▸ Keyboard Shortcuts | GNOME HIG; Apple's ⌘? opens the Help menu. On GNOME the dialog is made from the command tables for the keyboard's layout (section 7), every keyed command once, with Go To, Preferences and the composer's list keys; on the Mac a window read from the app's menus as it opens (Vox Nubis's), the menus being the core's | GNOME built (not yet VM-checked); Mac built in each app's Help menu (9D), seen on the test VM (2026-12-30) |
| Main menu | F10 | the menu bar | GNOME HIG | GNOME verified |
| Close window; close all | Ctrl+W; none | ⌘W; ⌥⌘W | HIGs; Mail | verified |
| Quit | Ctrl+Q | ⌘Q | both HIGs | verified |
| Undo | Ctrl+Z | ⌘Z | both HIGs; Mail's Unsend is ⌘Z | verified |
| Redo | Ctrl+Shift+Z | ⇧⌘Z | both HIGs. On GNOME a text view's own (its text's redo); the windows' Undo has no Redo | Mac verified; GNOME not built outside text |
| Sidebar | F9 | ⌃⌘S (Contacts also ⌘1) | GNOME HIG utility pane, GNOME Calendar; Mail, Contacts (Calendar.app's not listed). On GNOME built in Mail, Calendar and Contacts (Go To's row says Hide Sidebar or Show Sidebar in each); Mail's and Contacts' choice is kept across runs, per window (`windows.json`); F9 is free in Mail (Plasma's global F9 is the Present Windows effect, row below) | verified |
| Inspector or person pane | Ctrl+Alt+I | ⌥⌘I | Apple HIG; GNOME the Mac's, as F9 is the sidebar. On GNOME Mail's person pane (Go To's Show Person Pane or Hide Person Pane), beside the conversation from 1400sp wide, remembered per window; no key in a narrower window or a viewer | Mac verified; GNOME built (2026-12-31) |
| Find in what is shown | Ctrl+F | ⌘F | both HIGs; Geary, Mail, Calendar, Contacts. On GNOME Calendar's Search Events and Contacts' Find Contacts, each showing the window's search field and focusing it; Mail's Find in Message is not built (Reading), so Mail's search keys are Ctrl+Shift+K and Ctrl+Alt+F | verified |
| Find next, previous | Ctrl+G, Ctrl+Shift+G | ⌘G, ⇧⌘G | both HIGs; they step through what Find in Message finds, which is not built | Mac verified; GNOME not built |
| Keyboard areas 1 to 4 | Alt+1 to Alt+4 | ⌃1 to ⌃4 | Vox Nubis (section 4) | unverified |
| Cycle areas | Tab, Shift+Tab | Tab, ⇧Tab (focus sections) | the Mac's focus sections; maintainer, 2026-12-29: no F-keys, which are media keys on laptops and Macs (DESIGN.md, "Moving between the areas"). Mail: sidebar, list, message; Calendar: sidebar, grid; Contacts: sidebar, list, card. Never a header's button; an area hidden or with nothing to show is skipped, and with none other Tab stays; each area keeps its place; Tab keeps its own meaning in text, the composer, forms, popovers and dialogs | GNOME verified (VM, 2026-12-29: Mail, Contacts and Calendar, light and dark); the Mac not built |
| Print | Ctrl+P | ⌘P | both HIGs | verified |
| Full screen | F11 | ⌃⌘F | GNOME's apps; Apple HIG | Mac verified |
| Text bigger, smaller, normal | Ctrl+plus, Ctrl+minus, Ctrl+0 | ⌘+, ⌘−, ⌥⌘0 | GNOME HIG; Calendar.app's ⌘+ ⌘−; ⌥⌘0 as Vox | GNOME verified |

### Mail list and triage

| Command | GNOME | Mac | Source or reason | Status |
|---|---|---|---|---|
| Next, previous row; extend | Down, Up; Shift+Down, Shift+Up | ↓, ↑; ⇧↓, ⇧↑ | both platforms' lists | GNOME verified (VM, 2026-12-26); Mac built (MF, 2026-12-31: the composer's Quote More and Less act on the lines of the text with focus, the levels the core's), the key not delivered by the VM's tools, so not seen |
| Select all; clear selection | Ctrl+A; Escape | ⌘A; Escape | both HIGs. On GNOME Escape with the list focused, after Go To, a popover and the reply have had it (section 3, "Within each window") | verified; GNOME's Escape built (2026-12-28) |
| Leave touch selection (a long press enters it) | Escape, or Cancel | N/A | the mode's own; the pointer's keys are unchanged | GNOME built (the VM has no touchscreen) |
| Move the divider between the list and the reading pane, with it focused | Left, Right (16); Shift+Left, Shift+Right (64); a double click resets | the system's split view | Proton's web divider (arrow keys; a double click resets) | GNOME built |
| A hover button's act | its command's own key (named in its tooltip: Ctrl+U, Ctrl+D, Ctrl+H, Ctrl+Shift+M, Ctrl+E, Delete, Ctrl+J) | the same commands' keys | no key of its own: the buttons are for the pointer and never take the keyboard's focus | GNOME built |
| The selection's context menu | Menu, Shift+F10, right click | Control-click, right click | GNOME HIG; secondary click | GNOME verified (VM, 2026-12-27) |
| Next, previous message, from any area | Alt+Down, Alt+Up | ⌃⌘↓, ⌃⌘↑ | Vox Nubis's on GNOME (Geary's Ctrl+period is GTK's emoji key in text); on the Mac not Vox Nubis's ⌃Tab, which is the system's Show Next Tab in Mail's tabbed viewers | GNOME verified (VM, 2026-12-26) |
| Next, previous unread | Alt+Shift+Down, Alt+Shift+Up | ⌥⌘↓, ⌥⌘↑ | Vox Nubis | unverified |
| Open into the conversation | Return, Tab | Return, Tab | narrow windows push the page; the focus goes to the current message's head | GNOME verified (VM, 2026-12-29); the Mac not built |
| Choose a place and see its list; go to the list | Up, Down; Return, Tab | ↑, ↓; Return, Tab | the sidebar is the first area; a place's list shows at once | GNOME verified (VM, 2026-12-29); the Mac not built |
| In the message: scroll a few lines; a screen; the top and the end | Up, Down; Space, Shift+Space; Home, End | ↑, ↓; Space, ⇧Space; Home, End | Mail's and Geary's reading pane. On GNOME Space no longer folds or unfolds a head (it scrolls); at the end of the scroll Up and Down go on to the next or previous message's head | GNOME verified (VM, 2026-12-29); the Mac not built |
| Back to the list, on the same row | Escape, Shift+Tab | Escape, ⇧Tab | DESIGN.md, "Moving between the areas" | GNOME verified (VM, 2026-12-29); the Mac not built |
| Unfold the current message; fold it | Return on its head | Return | the head carries the focus ring and follows the scrolling; a folded message scrolled onto is current | GNOME verified (VM, 2026-12-29); the Mac not built |
| Open in New Window | Ctrl+O | ⌘O (and Return on the one row selected in the list, or a double click) | GNOME HIG "Open"; Mail's Open Message | GNOME built and checked on the VM (2026-12-28: the list's key and the context menu; in a viewer it does nothing); Mac verified |
| New viewer window | Ctrl+Alt+N | ⌥⌘N | Mail; GNOME the Mac's (Geary's Ctrl+Shift+N goes to New Folder, the container rule) | GNOME built and checked on the VM (2026-12-28: opens a second whole Mail window); Mac verified |
| Reply | Ctrl+R | ⌘R | Geary; Mail | verified (GNOME on the VM, 2026-12-27); answers the message with focus in the conversation, else the newest (2026-12-29) |
| Reply All | Ctrl+Shift+R | ⇧⌘R | Geary; Mail | verified (GNOME: the menu, Go To; the key from the same table); the message with focus, else the newest |
| Forward | Ctrl+Shift+F | ⇧⌘F | Mail; GNOME takes the Mac's key, as Geary's Ctrl+L is the list filter here | verified (GNOME on the VM, 2026-12-27); the message with focus, else the newest |
| Forward as Attachment | none (the Reply button's arrow, the conversation's menu, Go To) | none | Mail has no key for it; Go To reaches it by name | GNOME verified (VM, 2026-12-27: the Reply button's arrow) |
| Archive | Ctrl+E | ⌃⌘A | Mail; Geary's Ctrl+K is Go To and Ctrl+A selects all; E is Gmail's and Superhuman's archive letter | verified (GNOME on the VM, 2026-12-26) |
| Move to… | Ctrl+Shift+M | ⇧⌘M | maintainer; Geary's Ctrl+M is the HIG's Send or Share; libadwaita's Adaptive Preview takes Ctrl+Shift+M only where GTK's inspector keys are turned on (a developer's setting, off by default) | GNOME verified (on the VM, 2026-12-26) |
| Move to Suggested Folder | none (Ctrl+Shift+M, Return) | ⌃⌘M | Mail's predicted mailbox; Cera's is Move to…'s first row, the place picked most lately, marked Suggested; no ⌃⌘ on GNOME | verified (GNOME on the VM, 2026-12-26) |
| Label As… | Ctrl+B | ⌃⌘L | Geary; on the Mac Mail's Apply Rules key, as Cera has no rules; each row says what Return does ("Label As Travel", "Remove Label Travel") | GNOME verified (on the VM, 2026-12-27) |
| Snooze… | Ctrl+H | ⌃⌘H | new; Proton's snooze; H is Superhuman's; the HIG's Ctrl+H (replace) has no use in a list | GNOME verified (on the VM, 2026-12-27) |
| Unsnooze | none (the menu in Snoozed, Go To) | none | Proton's word; its Undo is Ctrl+Z | GNOME verified (menu, VM, 2026-12-27) |
| Block Sender…, Report Phishing… | none (the menu, Go To) | none | each asks first, so a key would be one slip from a block or a report; Mail has no key for Block Sender | GNOME verified (VM, 2026-12-27; Report Phishing's dialog only) |
| Unsubscribe | none (the notice's button, the menu, Go To) | none | Proton's word; only where the message's list has a web link | built; unverified on live mail |
| Mark as Read or Unread | Ctrl+U | ⇧⌘U | Geary; Mail (⌘U is underline) | verified |
| Mark All as Read | Ctrl+Alt+Shift+C | ⌥⇧⌘C | Mail; GNOME the Mac's; undone with Ctrl+Z | GNOME built (the menu on the VM, 2026-12-27); key unverified |
| Star or Unstar | Ctrl+D | ⇧⌘L | Geary (the HIG's Ctrl+D bookmark); Mail's Flag | GNOME verified |
| Move to Spam, Not Spam | Ctrl+J | ⇧⌘J | Geary; Mail | verified |
| Empty Spam… | Ctrl+Alt+J | ⌥⌘J | Mail's Erase Junk; GNOME the Mac's; asks first (Empty Trash… has no key, its menu item only) | Mac verified; GNOME built (the menu on the VM, 2026-12-27) |
| Move to Trash | Delete, BackSpace | ⌫, ⌘⌫ | Geary; Finder's ⌘⌫ | GNOME verified |
| Delete Forever… | Shift+Delete | ⌥⌘⌫ | Geary; Finder's Delete Immediately; asks first | GNOME verified |
| Pinned 1 to 9 (Go to Pinned 1 to 9; command ids `go-to-favorite-N`) | Ctrl+1 to Ctrl+9 | ⌘1 to ⌘9 | Mail's Go to Favorite Mailbox | Mac verified (test VM 2, 2026-12-31: ⌘1 and ⌘2 opened the first and second pinned row); GNOME verified (VM, 2027-01-01: Ctrl+1, Ctrl+2 and Ctrl+3) |
| Move to Pinned 1 to 9 (command ids `move-to-favorite-N`) | none (Move to… lists them first) | ⌃⌘1 to ⌃⌘9 | Mail; on GNOME Ctrl+Shift+digit types a symbol on most layouts | the Mac (MB2): in the Message menu and Go To, built; the key pressed on a test VM: see the parity row; GNOME has no key: Go To's rows and Move to…, which lists the pinned rows first |
| List filter on or off | Ctrl+L | ⌘L | Mail; GNOME the Mac's | GNOME verified (on the VM, 2026-12-26); the Mac (MB): Filter and Sort… in the View menu with the key, popping the header button's menu, seen on test VM 2 (2026-12-31), the key itself not pressed |
| New Folder… (New Label… has no key) | Ctrl+Shift+N | none | the container rule; Mail's ⇧⌘N gets mail | GNOME built (Go To and the header's button on the VM, 2026-12-27); key unverified |
| Drop on a place as a copy (onto a folder refused: "Proton keeps a message in one folder; use a label") | Ctrl held at the drop | ⌥ | Files and Mutter; Apple's HIG (`docs/design/drag-and-drop.md`, rule 2) | GNOME built (2026-12-28; tested in the core, not tried on the VM) |
| Drop on a label as a move (the label shown taken off) | Shift held at the drop | ⌘ | Files and Mutter; Mimestream's rule | GNOME built (2026-12-28; tested in the core, not tried on the VM) |
| Drop an event as a copy (within Calendar, or onto a calendar of its own account) | Ctrl held at the drop | ⌥ | Files and Mutter (Alt is Mutter's Ask and moves windows on some desktops); `docs/design/drag-and-drop.md`, section 5 | GNOME built, checked on the VM (2026-12-28) |
| Drop an event or cards on another account: Shift is refused (a copy is never a move; a plain drop copies) | Shift held at the drop | ⌘ | Finder's rule across volumes; `docs/design/drag-and-drop.md`, sections 5 and 6 | GNOME built, checked on the VM (2026-12-28) |
| Ask what a drop on a place should do (a menu, with Cancel) | Alt held at the drop, or a drag begun with the middle button | none | Mutter's Ask | GNOME built (both on the VM, 2026-12-28) |

After Archive, Move, Snooze, Trash or Spam the next message is selected (Settings: next, previous, the list), and
⌘Z or Ctrl+Z undoes it, so a run of mail is handled without leaving the keys.

### Reading

| Command | GNOME | Mac | Source or reason | Status |
|---|---|---|---|---|
| Page down, up | Space, Shift+Space | Space, ⇧Space | Geary | GNOME verified (VM, 2026-12-29: a screen of the message; Space no longer folds a head) |
| Back to the list | Escape | Escape | DESIGN.md | GNOME verified (VM, 2026-12-29: on the same row) |
| Find in message | Ctrl+F | ⌘F | Geary; Mail (Everywhere) | Mac verified; GNOME not built |
| Show Headers | Ctrl+Shift+H | ⇧⌘H | Mail's All Headers; GNOME the Mac's | GNOME built (the menu on the VM, 2026-12-27); key unverified |
| Show Original | Ctrl+Alt+U | ⌥⌘U | Mail's Raw Source; GNOME the Mac's | GNOME built (the menu on the VM, 2026-12-27); key unverified |
| Preview attachment | Space on the card | Space on the card (W27P4; ⌘Y is not bound) | Quick Look | GNOME verified; Mac built, unverified |
| Play or pause, in a video or sound preview (the Play button has the focus when it opens; a click on the picture does the same) | Space | Space (Quick Look) | GNOME Videos; Quick Look | GNOME verified (VM, 2027-01-02) |
| Step back or forward five seconds, in a video or sound preview | Left, Right | ←, → (Quick Look) | GNOME Videos; Quick Look | GNOME verified (Right, VM, 2027-01-02; Left unverified) |
| Volume down or up, in a video or sound preview | Down, Up | none | GNOME Videos | GNOME built (`preview_media.rs`); unverified |
| Close the preview | Escape | Escape, Space (Quick Look) | libadwaita's dialog; Quick Look | GNOME verified (VM, 2027-01-02) |
| Load Remote Content | none (the notice's Load, the message's "…" menu, Go To) | none | Geary's Ctrl+I is the HIG's Italic | unverified |
| Save as File… | Ctrl+Shift+S | ⇧⌘S | both HIGs' Save As; `docs/design/drag-and-drop.md` | GNOME verified (VM, 2026-12-27) |
| Print | Ctrl+P | ⌘P | both HIGs | GNOME built (the menu on the VM, 2026-12-27); key unverified |
| Light or Dark Message (flips the newest message between Light and Dark, its switcher the sun or moon on a message) | Ctrl+Alt+L | ⌥⌘L | new; Outlook's reading-pane switch, Apple Mail's Show with Light Background; Ctrl+Shift+L is Merge in Contacts and ⇧⌘L is Star on the Mac, and Ctrl+Alt+L is no GNOME key | GNOME verified (VM, 2026-12-27) |
| Zoom In | Ctrl+plus, Ctrl+equal | ⌘+ | message bodies; maintainer. On a Danish keyboard Ctrl+plus alone (section 7) | GNOME verified (VM, 2026-12-27) |
| Zoom Out | Ctrl+minus | ⌘− | message bodies; maintainer | GNOME verified (VM, 2026-12-27) |
| Actual Size | Ctrl+0 | ⌘0 | message bodies; maintainer | GNOME verified (VM, 2026-12-27) |
| New Event from Message… | none (the conversation's menu, Go To with a message shown) | none | a rare act; no free key reads as it | GNOME built (VM, 2026-12-28) |

### Composer

| Command | GNOME | Mac | Source or reason | Status |
|---|---|---|---|---|
| Send | Ctrl+Return, Ctrl+KP_Enter (the keypad's Enter; both taken before the body's own new line) | ⌘Return, ⇧⌘D | Geary; Mail's ⇧⌘D, Mimestream's ⌘Return; Ctrl+Shift+D is GTK's Inspector | verified (GNOME on the VM, 2026-12-27; Mac on test VM 2, 2026-12-30) |
| Undo Send, a scheduled message out of Scheduled | Ctrl+Z (the Mail window's, while the toast shows) | ⌘Z | Mail's Unsend; both HIGs' Undo | verified (GNOME on the VM, 2026-12-27; Mac on test VM 2, 2026-12-30) |
| Attach Files… | Ctrl+O, Ctrl+T | ⇧⌘A | Vox Nubis and the HIG's Open; Geary's Ctrl+T; Mail | GNOME verified (VM, 2026-12-27: the paper clip; Ctrl+O) |
| Remove a focused file (a chip under the text) | Delete, BackSpace | ⌫, ⌦ | as a selected token; Escape keeps the composer's Escape order | GNOME verified (VM, 2026-12-27: Delete) |
| Paste files, or a picture into the text | Ctrl+V | ⌘V | both platforms' Paste | GNOME verified (VM, 2026-12-27) |
| Show Cc | Ctrl+Alt+C | none: Cc always shown, as Mail | Mail has no Cc key; ⌥⌘C is the HIG's Copy Style | GNOME verified (VM, 2026-12-26) |
| Show Bcc | Ctrl+Alt+B | ⌥⌘B | Mail; GNOME the Mac's | verified (GNOME on the VM, 2026-12-26) |
| Bold, Italic, Underline | Ctrl+B, Ctrl+I, Ctrl+U | ⌘B, ⌘I, ⌘U | both HIGs | verified (GNOME on the VM, 2026-12-26; Mac on test VM 2, 2026-12-30, ⌘B, ⌘I) |
| Line break within a paragraph | Shift+Return | ⇧Return | both platforms' text views | GNOME verified (VM, 2026-12-26) |
| List item deeper, out (Indent, Outdent) | Tab, Shift+Tab (in an item; elsewhere Tab moves on) | Tab, ⇧Tab | TextEdit, Pages, Proton's web composer; the format bar's Indent and Outdent show them | GNOME verified (VM, 2026-12-26) |
| Numbered List, Bulleted List | Ctrl+Shift+7, Ctrl+Shift+8 | ⇧⌘7, ⇧⌘8 | Gmail's; on GNOME known by the key that types the digit (below, "Against text editing") | verified (GNOME on the VM, 2026-12-26 and the button 2026-12-30; Mac on test VM 2, 2026-12-30) |
| Strikethrough | Ctrl+Shift+X | ⇧⌘X | Vox Nubis | verified (GNOME on the VM, 2026-12-26; Mac on test VM 2, 2026-12-30) |
| Add Link… | Ctrl+L | ⌘K | Mac: Apple's system key "Add a web link", taken in every text view. GNOME: Geary's Ctrl+L, since Ctrl+K is Go To in every window, the composer's body too (maintainer, 2026-12-30) | GNOME verified (VM, 2026-12-30: Ctrl+L opens Add Link…, Ctrl+K opens Go To in a composer's body); Mac verified |
| Quote level more, less | Ctrl+', Ctrl+Alt+' (Ctrl+[, Ctrl+] too) | ⌘', ⌥⌘' | Mail; Geary's brackets need AltGr on Danish layouts, so a Danish keyboard has Ctrl+> and Ctrl+< in their place (section 7) | GNOME verified (VM, 2026-12-26) |
| Remove Formatting | Ctrl+Shift+Y | ⇧⌘Y | Thunderbird's Remove All Text Styles (`accel, shift` and Y, on both); Gmail's Ctrl+\ needs AltGr on Danish and German layouts, Geary's Ctrl+Space switches input methods | GNOME verified (VM, 2026-12-26) |
| Paste as quotation; without formatting | none; none (Ctrl+V pastes text alone) | ⇧⌘V; ⌥⇧⌘V | Mail; on GNOME GTK's text view never pastes another app's formatting, so every paste is without it | Mac verified |
| Plain text or rich | Ctrl+Shift+T | ⇧⌘T | Mail; GNOME the Mac's; the "…" menu's Rich Text and Plain Text show it | verified (GNOME on the VM, 2026-12-27) |
| Save draft now | Ctrl+S | ⌘S | both HIGs (drafts also save as one types) | verified |
| Pop out an inline reply | Ctrl+D (taken before the Mail window's Star) | none (its button beside the fields; Return or a double click on a draft's row) | Geary's Detach; ⌘D is Don't Save in Mac sheets | GNOME verified (VM, 2026-12-27); Mac button verified (test VM 2, 2026-12-30) |
| Discard Draft (the footer's trash button too; it never asks) | Ctrl+Shift+Delete | ⌘⌫ | new; Mail's Delete; taken before the text, whose views delete to the line's end on it | verified (GNOME on the VM, 2026-12-26; Mac on test VM 2, 2026-12-30) |
| In a recipient field: take the highlighted suggestion; make a token of an address typed | Return (a click too); a comma or a semicolon after an address | Return | Go To's rules (DESIGN.md, "What Go To is for, and its rules"); Mail, Geary | GNOME verified (VM, 2026-12-27) |
| In a recipient field: move in the suggestions; close them | Up, Down, Page Up, Page Down; Escape (then the composer's Escape) | ↑, ↓; Escape | Go To's rules | GNOME verified (VM, 2026-12-27: Up, Down, Escape) |
| Select the last token; remove a selected token | Backspace at the field's start; Backspace or Delete | ⌫; ⌫, ⌦ | Mail, Geary, Gmail | GNOME verified (VM, 2026-12-27: Backspace) |
| Move between tokens | Left, Right | ←, → | Mail | GNOME unverified |
| A token's menu (Edit, Copy Address, Move to To, Cc or Bcc, Remove) | Menu, Shift+F10, a secondary click | a secondary click | GNOME HIG's context menu keys | GNOME verified (VM, 2026-12-27: a secondary click; Move to Bcc) |
| A person's token: open the person popover (the card and the person's actions; DESIGN.md, "Moving between the windows", 1) | Return, Space (a click too) | Return, Space | as a name's button in a message's head | GNOME verified (VM, 2026-12-29: Return and a click; a drag still moves the token) |
| Close (the draft is kept) | Ctrl+W, Escape (after an open popover, then the format bar) | ⌘W | Geary; HIG; the review's Escape order (DESIGN.md, "The composer") | verified (GNOME on the VM, 2026-12-26; Mac on test VM 2, 2026-12-30, ⌘W) |
| Leave an inline reply | Escape (after the format bar) | Escape | the focus goes to the conversation, draft kept | GNOME verified (VM, 2026-12-27); Mac verified (test VM 2, 2026-12-30) |
| Emoji | Ctrl+. | ⌃⌘Space | GTK; macOS | Mac verified |

### Calendar

| Command | GNOME | Mac | Source or reason | Status |
|---|---|---|---|---|
| New Event | Ctrl+N | ⌘N | GNOME Calendar; Calendar.app. On GNOME it opens the new event's card (also the header's "+"), whose event goes over the empty time chosen, else an hour from the next whole hour, where the sentence gives no time; Return makes it, Escape adds nothing | verified; GNOME's built (2026-12-27; the card 2026-12-30); Cera's Mac on test VM 2 (10E, 2026-12-31) |
| Undo the last change to an event | Ctrl+Z | ⌘Z | both HIGs' Undo. On GNOME the window's, after a text field's own (its text's undo) | GNOME verified (VM, 2026-12-27); Cera's Mac on test VM 2 (10E, 2026-12-31) |
| Day, Week, Month, Year | Ctrl+1 to Ctrl+4 | ⌘1 to ⌘4 | Calendar.app; GNOME Calendar's Alt+1, Alt+2 are the areas here. Narrow on GNOME, Ctrl+2 is Agenda and Ctrl+4 does nothing (Agenda takes Year's place) | Mac verified; GNOME's Ctrl+1 to Ctrl+4 on the VM (2026-12-27); Cera's Mac on test VM 2 (10D, 2026-12-30) |
| Next, previous view | Ctrl+Page Down, Ctrl+Page Up | none | GNOME Calendar. On GNOME in the table too, so Go To names the view it goes to ("Next View: Month") and the dialog lists both | GNOME verified (built 2026-12-27; Go To's rows and the dialog's lines on the VM, 2026-12-28) |
| Today | Ctrl+T, Home | ⌘T | GNOME Calendar; Calendar.app. Home is the grid's, after a field's or list's own | verified (GNOME on the VM, 2026-12-27); Cera's Mac built (10D) |
| Go to Date… | Ctrl+Shift+T | ⇧⌘T | Calendar.app; GNOME the Mac's. On GNOME Go To in its date mode, "Go to Date", one row for the date typed ("Show Friday 5 March 2027", or "Show Week 12"), Return showing it; Go To's Go to Date… (with "›") and the main menu's do the same. On the Mac View ▸ Go to Date… opens Go To in its date mode | Mac verified; GNOME built (2026-12-30); Cera's Mac on test VM 2 (10D, 2026-12-30) |
| Previous, next period | Alt+Left, Alt+Right; Page Up, Page Down | ⌘←, ⌘→ | GNOME Calendar and the HIG's navigation; Calendar.app. Page Up and Down are the grid's, after a field's or list's own | verified (GNOME on the VM, 2026-12-27); Cera's Mac built (10D) |
| Move between days and events | Arrows | Tab, ⇧Tab; arrows | Calendar.app on the Mac. On GNOME (maintainer, 2026-12-29) the arrows only, Tab going between the areas: in a time grid an arrow onto a time that comes over an event stops on the event (Down from an event goes to the time at its end, Up to half an hour before it, Left and Right to the same time a day away); in Month Down from a day goes through its events, then to the next week | Mac verified; GNOME verified (VM, 2026-12-29: Week and Month) |
| Open the event's popover | Return | Return | DESIGN.md: each event a button, reached by the arrows | GNOME verified (VM, 2026-12-29) |
| In the event's card and pane: the next or previous line; press a line (edit it in place, or open what "›" names); to the header's buttons (Delete, Edit…, the menu); close a line's field, then the card | Down, Up; Return, Space; Tab, Shift+Tab; Escape | the popover's own | DESIGN.md, "The event line": the lines are one list (GTK's list box), so the card is one Tab stop; Escape keeps what was typed, as Tab would, and the focus goes back to the event in the grid | GNOME built (2026-12-30) |
| In the event's card with no field open: Delete Event…, Duplicate, Copy, Join Meeting, Edit Event | Delete, Ctrl+D, Ctrl+C, Ctrl+J, Ctrl+E | ⌫, ⌘D, ⌘C, ⌘J, ⌘E | the grid's keys for the event, from the same table, acting on the event the card shows (Copy leaves the card open; the others close it first); in a field the field keeps its own | GNOME built (2026-12-30) |
| An event's menu (Open, Edit…, Duplicate, Copy, the answers, the mail about it, Delete last) | Menu, Shift+F10, right click | Control-click, right click | GNOME HIG's context menu keys, as the list's rows have them; on the event with the focus, which it selects. On GNOME the menu, and the card's, shows each entry's key at its end (`one_list::event_menu_key`) | GNOME built (2026-12-29; the keys shown 2026-12-30) |
| Edit Event | Ctrl+E | ⌘E | Calendar.app; GNOME the Mac's. Opens the event's pane at the event selected (DESIGN.md, "The event's pane"); on the Mac the event selected's popover, as a double click and Return do (FM2) | verified (GNOME on the VM, 2026-12-27); Cera's Mac built (10E) |
| Get Info (event or calendar) | Alt+Return | ⌘I | GNOME HIG "properties"; Calendar.app. On GNOME an event's popover opens on Return and a calendar's Calendar Settings… from its row's menu; no one command does both yet. On the Mac Event ▸ Get Info: the inspector with an event open, else the sidebar's calendar's settings | Mac verified; GNOME not built; Cera's Mac on test VM 2 (10E3, 2026-12-31) |
| Show or hide the event's pane (Details) | Ctrl+Alt+I | none | GNOME's. On GNOME also the header's Details toggle and Go To's Show Details or Hide Details, remembered per window apart for Day and the other views; the pane saves as each line is left, so it has no Save key. The Mac has no pane: the event's popover holds it (D-0040, FM2), opened by a double click, Return, ⌘E or ⌘I | GNOME built (2026-12-30); the Mac's went with the inspector (FM2, 2027-01-01) |
| Save Calendar Settings or a booking page; cancel | Ctrl+S or Ctrl+Return; Escape | ⌘S; Escape | GNOME Calendar's Save, GNOME Contacts' Ctrl+Return. The event's pane has none: it saves as each line is left | verified (GNOME's Ctrl+S on the VM, 2026-12-27) |
| Duplicate | Ctrl+D | ⌘D | Finder's ⌘D, Calendar.app's Edit menu. On GNOME the window's, after a text field's own | GNOME built (2026-12-27; the popover menu's Duplicate checked on the VM); Cera's Mac built (10E) |
| Copy, Paste an event (at the focused slot) | Ctrl+C, Ctrl+V | ⌘C, ⌘V | Calendar.app's; `docs/design/drag-and-drop.md`. On GNOME the window's, after a text field's own; Paste at the empty time chosen, else at the event's own time on the day shown. On the Mac the system's Copy and Paste keys on the Calendar window and the card, after a text field's own (`EventPasteboard`) | GNOME verified (VM, 2026-12-27); Cera's Mac on test VM 2 (10E3, 2026-12-31: Paste at the empty time chosen) |
| Choose an empty time in the grid; lengthen or shorten it; an event over it | arrows (Up and Down half an hour, Left and Right a day; in Month a day or a week); Shift+Up, Shift+Down; Return | arrows; ⇧↑, ⇧↓; Return | new; the keyboard's drag across empty time. A click on empty time chooses an hour there. In the new event's popover (a placeholder, made only once something is changed) the title takes Up and Down (half an hour), Shift+Up and Shift+Down (15 minutes shorter, longer), and Alt+Shift with the arrows moves it 15 minutes or a day. On the Mac the grid's, the core stepping the time chosen (`CalendarRequest::Slot`); Escape lets it go | GNOME verified (VM, 2026-12-27); Cera's Mac on test VM 2 (10E3, 2026-12-31) |
| Delete Event… | Delete | ⌫ | the Delete idea. On GNOME the grid's (never from the sidebar); asks which events first for a series with no one invited, else goes at once with Undo (an invitee's cancellation waiting for it); for an invitation the person did not organise it is Remove from Calendar, with Undo (as the card's header icon says) | GNOME verified (VM, 2026-12-27); Cera's Mac built (10E) |
| Move event 15 minutes earlier, later | Alt+Shift+Up, Alt+Shift+Down | ⌃⌥↑, ⌃⌥↓ | Calendar.app; GNOME's Ctrl+Alt+arrows switch workspaces. A burst of presses goes to Proton as one change once the keys rest (the core keeps it, on both), a dashed ghost showing where it goes meanwhile | Mac verified; GNOME built (2026-12-27); Cera's Mac on test VM 2 (10E3, 2026-12-31: the ghost, then one move) |
| Move event a day earlier, later | Alt+Shift+Left, Alt+Shift+Right | ⌃⌥←, ⌃⌥→ | as above | verified (GNOME on the VM, 2026-12-27); Cera's Mac built (10E2) |
| Accept, Maybe, Decline; Show Invitation in Mail | none: Go To's "Accept “Lunch”" (with an invitation selected) and the event's "›" list, the popover, the Invitations row and the card in Mail | none | open question 10 below | GNOME built (2026-12-27; each answered on the VM) |
| Show Message; Email Attendees… | none: the event's popover and "›" list in Go To, Email Attendees… also in the card's menu | none | rare acts on one event | GNOME built (VM, 2026-12-28) |
| Join Meeting | Ctrl+J | ⌘J | new; the HIG's ⌘J (scroll to selection) has no use in a grid. The event selected where it has a link, else the soonest shown whose Join is on offer now (from ten minutes before) | GNOME verified (VM, 2026-12-28); Cera's Mac built (10E) |
| New Calendar… | Ctrl+Shift+N | ⇧⌘N | the container rule; Calendar.app's New Calendar Group key. Add Holidays… has none (the main menu's Add Calendar, Go To) | GNOME built (2026-12-28) |
| Subscribe to Calendar… | Ctrl+Alt+S | ⌥⌘S | Calendar.app; GNOME the Mac's | Mac verified; GNOME built (2026-12-28) |
| Import… | Ctrl+O | ⌘O | GNOME HIG; the Import idea. On GNOME the main menu's Import… and Go To's, into the first calendar the person may write to, asked in its dialog | GNOME verified; GNOME's built (2026-12-28) |
| Show or hide the selected calendar; only it | Space; Ctrl+click | Space; ⌥⌘-click | Calendar.app | Mac verified; GNOME on the VM (2026-12-27) |
| Zoom In (fewer hours) | Ctrl+plus, Ctrl+equal | ⌃⌘+ | GNOME Calendar's Zoom. Day and Week only. Calendar.app's ⌘+ is Make Text Bigger, which stays free for it, so the Mac's zoom is ⌃⌘ with the same three keys (decision 12). On a Danish keyboard Ctrl+plus alone (section 7). On the Mac ⌃⌘= too where + needs Shift (a US keyboard's = key carries +; Cera Calendar's `ZoomKey`, FM2), as GNOME takes Ctrl+equal | GNOME verified (VM, 2026-12-28) |
| Zoom Out (more hours) | Ctrl+minus | ⌃⌘− | as above; a touchpad pinch does the same on both (Ctrl with the scroll wheel on GNOME only) | GNOME verified (VM, 2026-12-28) |
| Reset Zoom (12 hours) | Ctrl+0 | ⌃⌘0 | the HIG's zoom reset, as Mail's Actual Size | GNOME verified (VM, 2026-12-28) |
| Search events | Ctrl+F | ⌘F | GNOME Calendar; Calendar.app. On GNOME it shows the field under the header (the search button at the window's top left, always visible, does the same) and takes the focus to it; Return on the first find or a click on any shows it in the grid and hides the field, the arrow down reaches the list, Escape empties the field, hides it and gives the grid back | GNOME built (2026-12-27; button and field on demand 2026-12-29, VM 2026-12-29); Cera's Mac on test VM 2 (10D, 2026-12-30: View ▸ Search Events, the toolbar's field) |

### Contacts

| Command | GNOME | Mac | Source or reason | Status |
|---|---|---|---|---|
| New Contact | Ctrl+N | ⌘N | GNOME Contacts; Contacts.app. On GNOME also the list header's "+" | GNOME verified (VM, 2026-12-27) |
| New Group | Ctrl+Shift+N | ⇧⌘N | Contacts.app's New List; GNOME the Mac's | Mac verified |
| Edit Card | Ctrl+L | ⌘L | Contacts.app; GNOME Contacts has none, so the Mac's. On GNOME also the card's Edit button, the menus and Go To's Edit Contact | GNOME verified (VM, 2026-12-27); Mac verified |
| Finish editing; cancel | Ctrl+Return, Ctrl+KP_Enter or Ctrl+S; Escape | ⌘S; Escape | GNOME Contacts; Contacts.app. On GNOME the list is out of reach while the form is open | GNOME verified (VM, 2026-12-27: both saving keys and Escape); Mac verified |
| Next, previous card | Alt+Down, Alt+Up | ⌘], ⌘[ | the GNOME stepping keys (brackets need AltGr on Danish layouts); Contacts.app | Mac verified |
| Merge Selected Cards | Ctrl+Shift+L | ⇧⌘L | Contacts.app; GNOME the Mac's | Mac verified |
| Import… | Ctrl+O | ⌘O | GNOME HIG; Contacts.app. On GNOME Import Contacts…, from the main menu and Go To too | GNOME built and checked on the VM (2026-12-28); Mac verified |
| Pick a contact; go into its card | Up, Down; Return, Tab | ↑, ↓; Return, Tab | DESIGN.md, "Moving between the areas"; the card takes the focus ring, Shift+Tab goes back to the list | GNOME verified (VM, 2026-12-29); the Mac not built |
| Delete Card… | Delete | ⌫, ⌘⌫ | the Delete idea; GNOME Contacts binds no key. On GNOME the list's own key (never a field's), acting on every contact selected and asking first | GNOME verified (VM, 2026-12-27, two contacts selected with Shift+Down) |
| Undo the last change to a contact (an edit, a new contact, a group) | Ctrl+Z | ⌘Z | both HIGs' Undo. On GNOME the window's, off while a form is open or the search field has the focus (their text's undo); a deletion is not undone | GNOME verified (VM, 2026-12-27: an edit) |
| Search | Ctrl+F | ⌘F | GNOME Contacts; Contacts.app. On GNOME built as Find Contacts (the command table, `contacts_commands`): it shows the field under the list's header (the window's top-left search button does the same) and focuses it, Escape empties and hides it and gives the list the focus. On the Mac (FM2) Find Contacts in the View menu puts the focus in the list column's search field | verified (the key on the GNOME VM not yet read); field on demand 2026-12-29; the Mac built, unchecked on a VM |
| New Message, New Event with the card | none (the card's buttons, its menu, Go To) | none (Go To) | Ctrl+Shift+M would read as Move to… | GNOME built (New Event With… on the VM, 2026-12-28) |
| Export…, Share as QR Code…, New Contact from Clipboard | none (menus, Go To) | none (Export…, Share and the clipboard's paste are menu items) | no key in GNOME Contacts or Contacts.app that these would not take from another command | GNOME built (2026-12-28, unchecked on the VM) |

### Go To and pickers

Return is the only key that acts on a row, and a click is the same (DESIGN.md, "What Go To is for, and its rules",
rule 1): no modifier on Return, no Tab or arrow for a row's actions, no key that forgets a row (Forget is in Privacy).

| Command | GNOME | Mac | Source or reason | Status |
|---|---|---|---|---|
| Open; close | Ctrl+K; Ctrl+K or Escape | ⌘K; ⌘K or Escape | Vox Nubis | GNOME verified (VM, 2026-12-27) |
| Commands only | type `>` | type `>` | Vox Nubis | unverified |
| Move the highlight | Up, Down, Page Up, Page Down, Home, End | ↑, ↓, Page Up, Page Down, Home, End | rule 1 | GNOME verified (VM, 2026-12-27) |
| Do the row | Return or a click | Return or a click | rule 1 | GNOME verified (VM, 2026-12-27) |
| Open a "›" list (a person's actions, Move to…, Label As…); back | Return; Escape, BackSpace in the empty field, or the back button | Return; Escape or ⌫ in the empty field | rules 1 and 2 | GNOME verified (VM, 2026-12-27) |
| Hand the text to the search field | Ctrl+Shift+K, or the last row | ⇧⌘K, or the last row | rule 11; in Mail the field is message mode | GNOME verified (VM, 2026-12-27); Mac unverified |
| Move to…: pick a folder | type, Return; Escape | type, Return; Escape | maintainer | GNOME verified (VM, 2026-12-27) |
| Label As…: add or take off a label | type, Return on "Label As Travel" or "Remove Label Travel"; Escape | the same | rule 5 | GNOME verified (VM, 2026-12-27) |
| In a message: Open and Save an attachment, Open a link | type the file's or the site's name, Return ("Open invite.ics", "Save invite.ics…", "Open Link example.com", "Open Link… example.com" where Return asks first) | the same | rule 1: each row says what Return does; none by Tab | GNOME verified (VM, 2026-12-29) |
| Snooze…: pick or type a time ("friday 9") | type, Return | type, Return | new, on the same engine | GNOME picker verified (VM, 2026-12-27); a typed time tested in the core |
| The search field's suggestions: list every result; add a token; open a message | Return on the first row ("Search Mail for “…”"), on a token's row, on a message's row; the arrows above move the highlight | the same | rules 1, 7 and 11 | GNOME verified (VM, 2026-12-27); Mac verified (test VM 2, 2026-12-31) |
| The search field: take the last token off; empty it and give the place back | BackSpace at the field's start; Escape (the focus goes to the list) | ⌫ at the field's start; Escape | Vox Nubis (a filter chip is taken off with Backspace at the start); DESIGN.md, "Search" | GNOME verified (VM, 2026-12-27); Mac verified (Escape, test VM 2, 2026-12-31; ⌫ unverified) |

### Outside Cera's windows (the desktop's keys)

Opt-in (DESIGN.md, "Go To from anywhere"; maintainer, 2026-12-29): **Cera binds no global key by itself.** A key here
is bound only when the person presses an action's Set… in Preferences, Shortcuts Outside Cera, through the desktop's
Global Shortcuts portal, and the desktop's own dialog is where the key is pressed; Cera records none. Each action can
also be a shortcut of the person's own, with the page's command (`cera --go-to` and the rest).

| Command | GNOME | Mac | Source or reason | Status |
|---|---|---|---|---|
| Go To from anywhere (its own window; the front window's Go To when one of Cera's is in front) | Super+K, suggested in the desktop's dialog (Meta+K on KDE Plasma) | a key the person records in Settings, General, Outside Cera, off until they do; Cera binds none (needs ⌘, ⌃ or ⌥; never a key the system keeps or one of Cera's own, `cera_core::hotkey`) | maintainer, 2026-12-29: the global twin of Go To's Ctrl+K, free on GNOME 50 and Plasma 6.8 (section 3) | verified on GNOME 50 (2026-12-29) and Plasma 6.8, after a later Set… and three restarts (2026-12-29, synthetic input); on the Mac ⌃⌥J recorded and pressed on test VM 2 (2027-01-01, synthetic input), Mail's own Go To with Mail in front, Go To alone over the desktop |
| New Message, New Event, New Contact, Mail, Calendar, Contacts from anywhere | none suggested: the person picks one in the desktop's dialog | planned | maintainer, 2026-12-29 | verified on GNOME 50 (Calendar) and Plasma 6.8 (New Contact, also after three restarts) (2026-12-29) |

## 3. Clash check

### Against the systems' global shortcuts

Read from GNOME's schemas (mutter, gnome-shell, gsettings-desktop-schemas, gnome-settings-daemon), KWin's and
Plasma's sources, and Apple's pages; links at the end.

| Clash found | Resolution |
|---|---|
| GNOME: Ctrl+Alt+Left, Right, Up, Down switch workspaces; with Shift they move the window | Calendar's move-event keys are Alt+Shift+arrows, not a Ctrl+Alt mapping of Calendar.app's ⌃⌥ arrows |
| GNOME: Ctrl+Alt+Delete, Ctrl+Alt+Tab, Ctrl+Alt+Escape, Ctrl+Shift+Alt+R (screencast), Ctrl+Alt+F1 to F12 (sessions) | Not used. Cera's Ctrl+Alt keys are digits 1 to 3, the apostrophe and the letters B, C, F, I, J, N, R, S, U, Shift+C, none bound by GNOME or Plasma; Refresh's Ctrl+Alt+R is not the screencast's Ctrl+Shift+Alt+R |
| GNOME and Plasma: Super with anything (Super+1 to 9 launch apps, Super+Ctrl+1 to 9 new windows) | Cera's windows bind no Super key. Super+K is only suggested to the desktop for Go To from anywhere, bound when the person asks (section 2, "Outside Cera's windows"); checked free below |
| GNOME: Alt+Tab, Alt+`, Alt+Escape, Alt+Space, Alt+F2 to F10; Plasma: Alt+Space and Alt+F2 (KRunner), Alt+F3, Alt+F4 | Cera uses Alt only with digits, arrows, Return and in Ctrl+Alt combinations; GTK's mnemonics keep Alt+letter |
| Plasma: Ctrl+F1 to F4 (desktops), Ctrl+F7, F9, F10 (Present Windows), Ctrl+F12 (Peek at Desktop) | Cera's F-keys are bare (F5, F9, F10, F11) |
| **Plasma 6.8.4, read from a running session (2026-12-28):** every global shortcut in `kglobalshortcutsrc` (127 keys: Alt+F1, Alt+F3, Alt+F4, Alt+Tab, Alt+\`, Alt+~, Ctrl+Alt+Delete, Ctrl+F1 to F4, Ctrl+F7, F9, F10, F12, Meta with anything, the media and volume keys; KRunner's Alt+Space and Alt+F2 come from its desktop file) against the 70 accelerators Cera's windows register (Alt and Alt+Shift with the arrows, Ctrl+0 to 4, Ctrl+Alt+1 to 3, Ctrl+Alt+B, C, F, J, L, S, U, ', Ctrl+Alt+Shift+C, Ctrl+Shift+F, H, K, M, N, R, S, T, X, Y, Ctrl+Shift+Delete, Shift+Delete, and the Ctrl letters) | **No clash found.** Ctrl+Alt+L (Lock Session on some desktops) is free in 6.8.4, where it is Meta+L; Ctrl+Alt+2 and Ctrl+Alt+3 opened Calendar and Contacts on the Plasma VM. Distributions' extras and users' own bindings are not checked (open point 8) |
| **Super+K for Go To from anywhere (2026-12-29):** GNOME 50.7, its five keybinding schemas read on the lab VM (`org.gnome.desktop.wm.keybindings`, `org.gnome.shell.keybindings`, `org.gnome.mutter.keybindings`, `org.gnome.mutter.wayland.keybindings`, `org.gnome.settings-daemon.plugins.media-keys`; Super with a letter only on A, H, L, M, N, O, P, S, V); Plasma 6.8.4, `kglobalshortcutsrc` and the desktop files' `X-KDE-Shortcuts` (Meta with a letter on A, D, E, G, I, Q, R, T, V, W; Meta+Alt+K is the next keyboard layout) | **Free on both.** GNOME's dialog took Super+K as suggested and the key opened Go To; Plasma's took Meta+K and System Settings found no other holder |
| **Ctrl+Alt+R and ⌥⌘R for Refresh (2026-12-29):** GNOME 50.7, its five keybinding schemas read on the lab VM (an R only in the screen recording's Ctrl+Shift+Alt+R, and no custom keybinding); Plasma 6.8.4, `kglobalshortcutsrc` (267 lines) and the desktop files' `X-KDE-Shortcuts` (an R only in Meta+Alt+R); macOS, Apple's lists of the system's keys this section reads, and Cera's own ⌥⌘ keys | **Free on all three.** The Mac's is from Apple's pages and not yet pressed on a Mac (the Mac app is not built) |
| The Danish map's Ctrl+< and Ctrl+> (section 7) | Bound by neither GNOME 50 nor Plasma 6.8.4; both reached Cera's composer on both VMs with the Danish layout (2026-12-28) |
| macOS: ⌃1 to ⌃9 are Mission Control's "Switch to Desktop n" when switched on | Kept for the areas, as Vox Nubis ships them; to check on macOS 27 (open point 1) |
| macOS: ⌃ with arrows moves between Spaces and opens Mission Control | Not used alone; Calendar.app's ⌃⌥ arrows are Apple's own |
| macOS: ⇧⌘Space (Siri, macOS 27), ⌃⌘Space, ⌃⌘Q, ⌃⌘D (Dictionary), ⌥⌘D (Dock), ⌥⌘Esc, ⇧⌘Q, ⇧⌘3 to 5, ⌃F1 to ⌃F7 | None used. ⌃⌘H, ⌃⌘L and ⌃⌘M are not in Apple's lists |
| GTK: Ctrl+Shift+I and Ctrl+Shift+D open the Inspector when its key is enabled | Send does not take Ctrl+Shift+D (Mail's ⇧⌘D); Ctrl+Return sends |

### Against text editing in the composer and search fields

| Clash found | Resolution |
|---|---|
| ⌘K adds a link in any Mac text view (Apple's system list) | On the Mac ⌘K adds a link in a rich text body of a window and stays Go To in plain fields (search, To, Subject), in an inline reply's card (its Link… button adds one, 10B2) and from the menu. On GNOME Ctrl+K is Go To everywhere, the body too (maintainer, 2026-12-30: "ctrl+k is so integral to navigation now"), and Add Link… is Ctrl+L |
| GNOME Mail's Ctrl+B (Label As), Ctrl+U (Read), Ctrl+D (Star), Ctrl+O (Open in Window), Ctrl+Z (Undo), Delete and BackSpace (Move to Trash) against Bold, Underline, Pop Out, Attach, the text's undo and deleting text in an inline reply | The reply's meaning while it has the focus (Geary does the same): the Mail window's actions on those keys are off while the reply holds the focus, and back as the selection allows once it leaves; Escape gives the keys back (built on GNOME, 2026-12-27) |
| Geary's Ctrl+I (Show Images) is the HIG's Italic | Not bound; the notice's Load button and Go To |
| Ctrl+L is the HIG's address key and Cera's list filter in Mail | Link… on Ctrl+L as Geary's, in the composer only: a composer window has no list, and an inline reply holds the Mail window's list filter off while it has the focus (the filter is among the keys that are the text's) |
| Geary's Ctrl+period and Ctrl+comma (next, previous) are GTK's emoji keys (Ctrl+. and Ctrl+;) in text | Alt+Down and Alt+Up, Vox Nubis's |
| Ctrl+Shift+U is GTK's and IBus's Unicode entry | Not bound (Geary's second Mark Read key left out) |
| Geary's Ctrl+Space (Remove Formatting) switches input methods on many setups; ⌃Space switches input sources on the Mac | Remove Formatting on Ctrl+Shift+Y and ⇧⌘Y, Thunderbird's other key for it |
| Gmail's Ctrl+Shift+7 and Ctrl+Shift+8 (lists): with Shift held the key types another character ("&", "/"), which GTK's shortcut triggers do not match, so `<Control><Shift>7` never fires | The composer's body knows them by the key that types the digit at any level, on any layout (the keypad's too) |
| Gmail's Ctrl+\ (Remove Formatting) needs AltGr on Danish and German layouts | Not bound; Ctrl+Shift+Y |
| Ctrl+Delete and Ctrl+BackSpace delete a word in text | Card and event deletion is Delete with the list or grid focused; Go To has no key that forgets a row (Forget is in Privacy) |
| NSTextView's Emacs keys (⌃A, ⌃E, ⌃K, ⌃H and others) | No ⌃ with a letter on the Mac, only ⌃⌘ |
| ⌥⌘C is Apple's Copy Style in rich text | No Show Cc key on the Mac; Cc always shows, as in Mail |
| ⌘[ and ⌘] indent in Mail's composer; ⌘← and ⌘→ move the caret | Contacts' card keys only in Contacts; Calendar's period keys only with the grid focused |
| Delete and ⌫ edit text | They trash or delete only with a list or grid focused |
| A letter typed with the list focused: GNOME's type-to-search against Go To | Go To takes it (Vox Nubis's decision 7); GNOME's search bar opens from its button or Ctrl+Alt+F |

### Within each window

| Clash found | Resolution |
|---|---|
| GNOME Calendar's Alt+1 (Month) and Alt+2 (Week) against the family's areas | Areas keep Alt+digits; views take Ctrl+1 to Ctrl+4, Calendar.app's |
| GNOME Calendar's Alt+Down (Today) against Alt+Down as "next item" in Mail and Contacts | Not taken; Ctrl+T and Home stay |
| Geary's Ctrl+Shift+N (new window) against the container rule | New Folder… on Ctrl+Shift+N; new viewer window Ctrl+Alt+N, Mail's ⌥⌘N |
| Vox Nubis's unlisted Ctrl+Shift+F (message mode) against Forward | Forward wins in Cera, the Mac's ⇧⌘F; message mode is Ctrl+Shift+K |
| Vox Nubis's ⌘L (go to the composer) against Mail's verified ⌘L (filter) | Mail's; the reply is area 4 |
| Vox Nubis's F9 (details) against GNOME Calendar's F9 (sidebar) | F9 is the sidebar in all three windows; the person pane is Ctrl+Alt+I, and in Calendar the event's pane |
| Contacts.app's ⇧⌘M (My Card) against Move to… | Proton has no "my card"; ⇧⌘M is Move to… in Mail only |
| Mac ⇧⌘L is Star in Mail and Merge in Contacts; GNOME Ctrl+Shift+L is Merge | Different windows; Mail on GNOME leaves Ctrl+Shift+L free, so it never stars by habit |
| Vox Nubis's ⌃Tab (next conversation) against the Mac's Show Next Tab, as Mail's viewer windows tab | Next and previous message on ⌃⌘↓, ⌃⌘↑; next unread keeps Vox Nubis's ⌥⌘↓, ⌥⌘↑ |
| Escape: close Go To, leave a reply, clear a selection, go back a page | The innermost first: Go To or a popover, then the reply, then the selection, then the page |
| ⌘Return and Ctrl+Return: Send in the composer | Not bound in the list; Open in New Window is ⌘O, Ctrl+O |

## 4. Moving around

| Idea | GNOME | Mac | Vox Nubis's key |
|---|---|---|---|
| Sidebar, list, item, reply (Mail) | Alt+1, Alt+2, Alt+3, Alt+4 | ⌃1, ⌃2, ⌃3, ⌃4 | the same keys; Vox's 3 is its composer, 4 its details |
| Sidebar, grid, the event's popover or inspector (Calendar) | Alt+1, Alt+2, Alt+3 | ⌃1, ⌃2, ⌃3 | none |
| Groups, list, card (Contacts) | Alt+1, Alt+2, Alt+3 | ⌃1, ⌃2, ⌃3 | none |
| Cycle the areas | Tab, Shift+Tab (maintainer, 2026-12-29: no F-keys, media keys on laptops and Macs) | Tab, ⇧Tab, the system's ⌃F6 | F6; Tab on the Mac |
| Inside an area | arrows, Home, End, Page Up, Page Down, Space; Return acts (DESIGN.md, "Moving between the areas") | the same | the same |
| Next, previous message from any area | Alt+Down, Alt+Up | ⌃⌘↓, ⌃⌘↑ | Alt+Down, Alt+Up; ⌃Tab on the Mac, not taken (Show Next Tab) |
| Next, previous unread | Alt+Shift+Down, Alt+Shift+Up | ⌥⌘↓, ⌥⌘↑ | the same |
| Extend the selection; all; none | Shift+arrows, Ctrl+click; Ctrl+A; Escape | ⇧ arrows, ⌘-click; ⌘A; Escape | none |
| Open; back | Return; Escape | Return; Escape | Return opens a message's menu in Vox |
| Open in its own window; close it | Ctrl+O; Ctrl+W | ⌘O; ⌘W | Open in New Window, a command (Vox dropped ⌘Return on a palette row on 2026-12-27: a modifier on Return) |
| Person pane or inspector | Ctrl+Alt+I | ⌥⌘I | F9; ⌥⌘I |
| Mail, Calendar, Contacts window | Ctrl+Alt+1, 2, 3 | ⌥⌘1, 2, 3; ⌘0 Mail | ⌘0 main window (Mac) |
| The app's windows in turn | the Shell's Super+` and Alt+` | the system's ⌘` | the same |
| Anywhere else, by name | Ctrl+K | ⌘K | the same |

- Each area takes the focus on its place: the open row, the message focused last, the reply's caret. A narrow window
  brings that area's page forward, as Vox Nubis does.
- Alt+4 and ⌃4 do nothing when no reply is open; ⌘R or Ctrl+R opens one with the focus in it.
- Area numbering differs from Vox Nubis's at 3 and 4 because Cera's middle column is a list, not a timeline; the
  rule "1 sidebar, then left to right" is the same.

## 5. Changes from DESIGN.md's current table

1. **Pinned rows:** ⌘1 to ⌘9 and Ctrl+1 to Ctrl+9 are the pinned rows only (maintainer, 2026-12-26; Favorites then, renamed Pinned with D-0071); no other variant.
2. **Mac areas ⌃1 to ⌃4** instead of the system's Tab alone: Vox Nubis's keys, so the family agrees.
3. **GNOME Forward Ctrl+L → Ctrl+Shift+F:** the Mac's ⇧⌘F; frees Ctrl+L for the list filter, as Mail's ⌘L.
4. **GNOME search:** Find in Message Ctrl+Shift+F → Ctrl+F (Geary's, the Mac's ⌘F); Search Mail Ctrl+F →
   Ctrl+Shift+K, with Ctrl+Alt+F for the search bar (the Mac's ⌥⌘F).
5. **GNOME list filter** menu → Ctrl+L, the Mac's ⌘L.
6. **Snooze… added:** ⌃⌘H, Ctrl+H. Proton's own snooze, so no state of Cera's.
7. **GNOME Load Remote Content Ctrl+I removed:** the HIG's Italic; the notice's button and Go To serve.
8. **GNOME new viewer window Ctrl+Shift+N → Ctrl+Alt+N;** Ctrl+Shift+N is New Folder…, the container rule.
9. **Composer Link… on GNOME Ctrl+L → Ctrl+K → Ctrl+L:** Ctrl+K was Apple's system key on both, until Go To took Ctrl+K in the composer's body too (maintainer, 2026-12-30); the Mac keeps ⌘K.
10. **Quote level:** DESIGN.md had Geary's brackets reversed (Geary's Ctrl+[ quotes, Ctrl+] unquotes) and the Mac
    on ⌘[ ⌘] (Mail's indentation). Now Mail's ⌘' ⌥⌘' and GNOME's Ctrl+' Ctrl+Alt+', the brackets kept as well.
11. **Cc and Bcc:** the Mac's ⌥⌘C removed (Copy Style; Mail shows Cc always); GNOME Ctrl+Shift+C, Ctrl+Shift+B →
    Ctrl+Alt+C, Ctrl+Alt+B, the Mac's ⌥⌘B with Ctrl.
12. **Calendar zoom:** DESIGN.md's "⌘+, ⌘− ✓ zoom hours" is Calendar.app's Make Text Bigger; the rows say so. On GNOME
    Ctrl+plus, Ctrl+minus and Ctrl+0 zoom the hours of Day and Week (GNOME Calendar's Zoom; built 2026-12-28, the
    Danish map takes Ctrl+plus alone); the Mac's are ⌃⌘+, ⌃⌘− and ⌃⌘0 (2026-12-31, MH), leaving ⌘+ and ⌘− for the text size.
13. **Calendar:** Get Info on GNOME Alt+Return (HIG); Duplicate on GNOME Ctrl+D; Delete keys; New Calendar…
    ⇧⌘N, Ctrl+Shift+N; Subscribe Ctrl+Alt+S on GNOME; Import ⌘O, Ctrl+O; GNOME Calendar's Alt+Down for Today left out.
14. **Calendar's sidebar ⌃⌘S** loses its ✓: Apple's Calendar page does not list it (Mail's and Contacts' do).
15. **Contacts:** Edit on GNOME Ctrl+L (was the button only); next and previous card Alt+Down, Alt+Up; Merge
    Ctrl+Shift+L; Import Ctrl+O; Delete Ctrl+Delete → Delete (GNOME Contacts binds no Ctrl+Delete, and in text it
    deletes a word); New Message Ctrl+Shift+M removed, as it reads as Move to….
16. **Mail:** Delete Forever on the Mac ⌥⌘⌫ (was the menu); Empty Spam on GNOME Ctrl+Alt+J; Mark All as Read
    ⌥⇧⌘C, Ctrl+Alt+Shift+C (these two and New Folder… on Ctrl+Shift+N approved by the maintainer, 2026-12-28); Open in New Window ⌘O, Ctrl+O (was Return, which now opens in place).
17. **Next and previous message on the Mac** ↓ ↑ → ⌃⌘↓, ⌃⌘↑ from any area (↓ ↑ still move in the list), and
    next unread on both, as Vox Nubis. Proposed as Vox Nubis's ⌃Tab, changed in the check: ⌃Tab is the system's Show
    Next Tab, and Cera's Mail viewers tab as Mail's do.
18. **Main menu F10, full screen, print, Find Next** added to Everywhere, from both HIGs.
19. **Composer:** Numbered and Bulleted List on Ctrl+Shift+7, Ctrl+Shift+8 (Gmail's) and Remove Formatting on
    Ctrl+Shift+Y (Thunderbird's), from the composer's review (`docs/design/review-composer.md`); Remove Formatting
    had no key.
20. **Go To and the pickers** (DESIGN.md, "What Go To is for, and its rules", 2026-12-26; `docs/design/review-goto.md`):
    Label As's Shift+Return (turn a check) and Space removed with its checks and Apply; Tab and Right for a row's
    actions, Ctrl+Delete to forget a row and Vox's ⌘Return on a row removed (rule 1); Home and End move the highlight;
    Ctrl+K closes Go To, Ctrl+Shift+K hands its text to the search field.

## 6. Open points

1. **⌃1 to ⌃4 against Mission Control on macOS 27.** Apple's pages did not say whether "Switch to Desktop n" is on
   by default. Recommend: keep them, as Vox Nubis does, and check both apps on the test VM together; if the system
   takes them, move both apps to ⌃⌥1 to ⌃⌥4.
2. **Mac keys not on Apple's pages:** Mail's ⌘1 to ⌘9, ⌃⌘1 to ⌃⌘9, ⇧⌘L (Flag), ⇧⌘H, ⌥⌘U, ⌥⇧⌘C, ⌘O, ⌘' and
   ⌥⌘', ⌫ for Delete; Calendar.app's ⌘D, ⌫ and ⌃⌘S; Finder's ⌥⌘⌫. Recommend: read the apps' menus on the macOS
   27 VM before building the Mac's menus, and update the Status column.
3. **Snooze on ⌃⌘H and Ctrl+H** is new. Recommend: take it; H is Superhuman's snooze letter, and neither key is
   bound by the systems or used in a mail list. Check that ⌃⌘H is free on macOS 27.
4. **Typing in the list:** settled; Go To takes it, as Vox Nubis's; the search bar opens from its button and
   Ctrl+Alt+F (DESIGN.md corrected).
5. **Proton's single-key shortcuts setting:** dropped from DESIGN.md (no single-letter keys, maintainer,
   2026-12-26); `docs/design/gnome.md` keeps it as that designer wrote it.
6. **Keyboard layouts:** settled (2026-12-28) in section 7: the layout is read on GNOME and KDE Plasma alike, and a
   Danish keyboard has a map; a Preferences setting is not needed while the layout can be read.
7. **Ctrl+Shift+F leaves Vox Nubis's quiet alias behind** in Cera. Recommend: accept; Vox lists it nowhere.
8. **The Ctrl+Alt letters** were checked against GNOME's and Plasma's defaults, not against distributions' extras
   (Ubuntu adds Ctrl+Alt+T). Plasma's are checked on the Plasma lab VM (6.8.4, 2026-12-28: no clash); the Fedora
   GNOME VM's check stays.
9. **GNOME Calendar's Ctrl+S** for Save in its editor: Cera's event form is gone (the event's pane saves each line
   as it is left, 2026-12-30), so an event has no Save key; Calendar Settings, a booking page's dialog and Contacts' form keep Ctrl+S and
   Ctrl+Return.
10. **Accept, Maybe, Decline** have no keys; invitations are answered through Go To (the event's "›" list, and the
    commands with an invitation selected), the popover, the Invitations row and the card in Mail. Recommend:
    leave them so until use shows they are frequent.

## 7. Keyboard layouts

The tables hold each command's keys as a US keyboard reaches them. A layout that puts some of them on other keys or
behind AltGr has a map in the core (`cera_core::keymap`), which gives those commands keys its person reaches where they
expect them; every other key stays the table's. Go To's rows, the menus (GTK draws the accelerators bound), the
tooltips and the shortcuts dialog all read the keys through it, so what they say is what works.

**Reading the layout.** GNOME's input sources and KDE Plasma's layouts are both the keymap the compositor sends, which
GTK reads: GDK's keyboard device has the keymap's layout names and the one active (`layout-names`,
`active-layout-index`). Checked on 2026-12-28 on GNOME 50 (`org.gnome.desktop.input-sources` set to Danish: the
keymap's layouts read "Danish", "English (US)", Danish active) and on Plasma 6.8.4 (`kxkbrc`'s layouts us and dk:
"English (US)", "Danish", the active one following Plasma's switch, `org.kde.keyboard`'s `setLayout`). The layout
names are XKB's own, unlocalised ("Danish", "Danish (Macintosh)", "Danish (no dead keys)"). A switch of layout binds
the keys again at once; GDK holds a US keymap for a moment after the start, so the real layout comes as such a switch.
This reads the same in a Flatpak (the keymap comes over Wayland), so no Preferences setting chooses the map.

**On the Mac** (the maintainer, 2027-01-01, D-0075: "remember the DANISH keyboard layout automatically as with the
linux version so i dont have to find impossible keys on the danish keyboard"): the layout is the system's active input
source (`com.apple.keylayout.Danish` and its variants), read by each app through Text Input Sources and followed as the
person switches (`kTISNotifySelectedKeyboardInputSourceChanged`), with no setting. The menus, Go To's rows and the
tooltips need no other map than the tables': see "The Mac" below.

**The Danish map** (every Danish variant):

| Command | US keys (the tables') | Danish keys | Why |
|---|---|---|---|
| Quote More | Ctrl+', Ctrl+[ | Ctrl+', Ctrl+> | `[` is AltGr+8; Danish's own pair is `<` and `>` beside Z, and `>` is the quote's own mark; `'` has a key of its own by Return, as on a US keyboard |
| Quote Less | Ctrl+Alt+', Ctrl+] | Ctrl+Alt+', Ctrl+< | `]` is AltGr+9 |
| Zoom In (Mail's message text, Calendar's hours) | Ctrl+plus, Ctrl+equal | Ctrl+plus | `+` has a key of its own (right of 0); `=` is Shift+0, which reads as nothing like Zoom In |

The rest are reached on a Danish keyboard as they are: Ctrl+' (the key by Return), Ctrl+plus and Ctrl+minus (keys of
their own), Ctrl+comma, Ctrl+0 to 9, Ctrl+Shift+7 and 8 (known by the key that types the digit), and Ctrl+? as
Ctrl+Shift with the plus key, as GNOME's own apps have it. Checked on both VMs with the Danish layout (2026-12-28):
Ctrl+? opens the dialog, which lists Zoom In with Ctrl+plus alone; in the composer Ctrl+> and Ctrl+' quote a line two
levels deep and Ctrl+< and Ctrl+Alt+' take both off. A test holds every key every window names to the rule that a
Danish keyboard reaches it without AltGr (`cera_core::shortcuts`).

**The Mac** needs no map for the command tables: AppKit matches a menu's key equivalent by the character the key
types, and every key the Mac tables name is one a Danish Apple keyboard reaches with no ⌥ (`cera_core::keymap::danish_mac_reaches`;
a test, `every_mac_key_is_reached_on_a_danish_mac_keyboard`, holds the Mail, Calendar, Contacts and composer tables to
it: letters and digits, `'` (the key by Return), `+` (right of 0), `−` and `,`, the arrows and the named keys; `[`, `]`
and `=` are the ones a Danish keyboard does not reach, and no table's Mac key uses them). Seen on macOS test VM 2 with the
input source switched between U.S. and Danish while the apps ran (2027-01-01): Mail's Message and View menus show the
same keys in both (⌘+ and ⌘− in View's Zoom), Go To's rows say the same keys, ⇧⌘7 (the 7 key, not the "/" Shift gives
it) makes the composer's numbered list, and a key recorded for Go To from
Anywhere is named by the key, ⌃⇧7, not "/", and opens Go To (`mac/Shared/Settings/HotkeyField.swift`,
`mac/Core/Hotkey/GoToHotkey.swift`, which already follow the input source).

**The keys an app binds itself** and that no table holds are the ones a Danish keyboard can leave out of reach. Settings'
Back is ⌘[ as System Settings' is, and `[` is ⌥8 on a Danish Apple keyboard. **What the system does there** (macOS 27.2,
test VM 2, Danish input source, 2027-01-02): AppKit localises the key equivalents of a *menu item* whose key the layout
reaches only behind ⌥: Safari's History ▸ Back and System Settings' View ▸ Back show ⌘Æ and Forward ⌘Ø (the keys beside
L and Æ), and those keys work (⌘Æ goes back, ⌘Ø forward, ⌘[ does nothing); ⌘< is not Back in either. A SwiftUI button's
`keyboardShortcut` is not a menu item and is not localised: ⌘[ did nothing in Cera's Settings under Danish. **⌘< is
the system's own "Cycle Through Windows"** on an ISO keyboard (⌘ with the key left of Z, which types `<` on a Danish
one; in Finder with two windows it switched between them), so a Back on ⌘< took that key from the person whenever a
Settings window was in front. Settings' Back on a Danish input source is therefore ⌘Æ, Apple's own. The core's words say
which (`cera_wire::keys::settings_back`, asked by the apps with the input source's id,
`mac/Shared/Settings/InputSource.swift`), so the key follows a switch of source at once. Every key a Mac app binds in
Swift (`.keyboardShortcut("x"`) is held to `danish_mac_reaches` by a test (`cera_core::shortcuts`). Calendar's ZoomKey
(⌃⌘=, beside ⌃⌘+) needs Shift on a Danish keyboard and is only the extra; ⌃⌘+ is the key there.

**Another layout** (Norwegian, Swedish, German, which put the brackets behind AltGr too) gets a map the same way: a
list in `cera_core::keymap` and the layout's XKB name.

## Sources

Read on 2026-12-26; GNOME's and KDE's from their main branches.
- Apple: [Mail keyboard shortcuts](https://support.apple.com/guide/mail/keyboard-shortcuts-mlhlb94f262b/mac),
  [Calendar keyboard shortcuts](https://support.apple.com/guide/calendar/keyboard-shortcuts-ical002/mac),
  [Contacts keyboard shortcuts](https://support.apple.com/guide/contacts/adrb3a846770/mac),
  [Mac keyboard shortcuts](https://support.apple.com/en-us/102650),
  [HIG, Keyboards](https://developer.apple.com/design/human-interface-guidelines/keyboards).
- Mail clients: [Gmail's keyboard shortcuts](https://support.google.com/mail/answer/6594) (the lists, Remove
  Formatting); Thunderbird's composer keys (`mail/components/compose/content/editorOverlay.inc.xhtml` in
  comm-central: Remove All Text Styles on accel, Shift and Y, and accel and Space).
- GNOME: [HIG keyboard shortcuts](https://developer.gnome.org/hig/reference/keyboard.html),
  [GNOME Help, useful shortcuts](https://help.gnome.org/users/gnome-help/stable/shell-keyboard-shortcuts.html),
  [wm keybindings schema](https://gitlab.gnome.org/GNOME/gsettings-desktop-schemas/-/blob/main/schemas/org.gnome.desktop.wm.keybindings.gschema.xml.in),
  [gnome-shell schema](https://gitlab.gnome.org/GNOME/gnome-shell/-/blob/main/data/org.gnome.shell.gschema.xml.in),
  [mutter schema](https://gitlab.gnome.org/GNOME/mutter/-/blob/main/data/org.gnome.mutter.gschema.xml.in),
  [mutter Wayland schema](https://gitlab.gnome.org/GNOME/mutter/-/blob/main/data/org.gnome.mutter.wayland.gschema.xml.in),
  [media keys schema](https://gitlab.gnome.org/GNOME/gnome-settings-daemon/-/blob/master/data/org.gnome.settings-daemon.plugins.media-keys.gschema.xml.in),
  [Geary's shortcuts](https://gitlab.gnome.org/GNOME/geary/-/blob/main/ui/gtk/help-overlay.ui),
  [GNOME Calendar's](https://gitlab.gnome.org/GNOME/gnome-calendar/-/blob/main/src/gui/shortcuts-dialog.blp),
  [GNOME Contacts'](https://gitlab.gnome.org/GNOME/gnome-contacts/-/blob/main/data/ui/contacts-shortcuts-dialog.blp).
- KDE Plasma: KWin's [virtual desktops](https://invent.kde.org/plasma/kwin/-/blob/master/src/virtualdesktops.cpp),
  [user actions](https://invent.kde.org/plasma/kwin/-/blob/master/src/useractions.cpp),
  [task switcher](https://invent.kde.org/plasma/kwin/-/blob/master/src/tabbox/tabbox.cpp),
  [Present Windows](https://invent.kde.org/plasma/kwin/-/blob/master/src/plugins/windowview/windowvieweffect.cpp);
  Plasma's [shell](https://invent.kde.org/plasma/plasma-workspace/-/blob/master/shell/shellcorona.cpp),
  [KRunner](https://invent.kde.org/plasma/plasma-workspace/-/blob/master/krunner/org.kde.krunner.desktop.cmake),
  [Klipper](https://invent.kde.org/plasma/plasma-workspace/-/blob/master/klipper/klipper.cpp),
  [screen locker](https://invent.kde.org/plasma/kscreenlocker/-/blob/master/settings/kscreensaversettings.cpp),
  [Spectacle](https://invent.kde.org/plasma/spectacle/-/blob/master/desktop/org.kde.spectacle.desktop.cmake).
- The family: Vox Nubis's `docs/palette.md` (section 7, keyboard areas) and `DESIGN.md` ("Keyboard shortcuts"),
  `docs/mac-design.md` (its menus); Cera's `DESIGN.md`, `docs/design/gnome.md`, `docs/design/mac.md`.
