# Finding Calendar and Contacts in Cera: a UX review

Reviewer: an outside UX designer, asked not to anchor on the team's reasoning. Order of work: the screenshots and the
GNOME code first, then comparable apps, then DESIGN.md and `docs/design/gnome.md`. Date: 2026-12-27. Scope: GNOME as
built today, and the Mac as designed.

## 1. The short answer

A first-time person cannot tell from Mail that Cera has a Calendar or Contacts. Every way in that exists today is
either hidden (a hamburger menu, a key chord, a palette opened by key) or appears only when some content calls for it
(an invitation's Show in Calendar). The only visible hint is the sidebar header's text "Cera Mail", which reads as
the app's name, not as "one of three". The app icon is an envelope and the launcher's generic name is "Mail", so the
desktop says "mail app" too.

The separate-window model is right and should stay. What is missing is one **visible, persistent control in every
window** that names the three and shows which one this is. I recommend three icon toggles (Mail, Calendar, Contacts)
in the sidebar's header bar, where the "Cera Mail" text is now, on both platforms, plus the launcher's actions so
GNOME's dash knows about the other two. Everything else that exists (keys, the menu's first section, Go To, the
contextual links) stays as the second and third ways in.

## 2. What a first-time person sees, and where they would look

### What is on the screen

Evidence: `review/cera/cera-mail-redesign-merged.png`, `message-zoom-menu-row.png`, `sidebar-menus-header-plus.png`,
`calendar-week.png`, `calendar-agenda-narrow.png`, `contacts-card.png`, `cera-mail-narrow.png`.

- **Mail, wide.** Sidebar header: the text "Cera Mail" and the Main Menu button (`open-menu-symbolic`). Content
  header: New Message and Filter and Sort; the conversation header: reply, archive, trash, move, label, the message
  menu. Nothing names Calendar or Contacts. The sidebar lists mailboxes and the accounts.
- **Mail, narrow (at most 1000sp the sidebar overlays, at most 700sp one pane).** The sidebar and its header, with
  "Cera Mail" and the menu, are gone behind a toggle. At that width there is no hint at all.
- **The Main Menu** (`mail_window.rs:1638`): Calendar, Contacts as its first section, then New Message, Add Account…,
  Preferences…, About Cera. Good placement inside the menu, but the menu has to be opened first, and a hamburger
  is opened by people who are looking for settings, not for a second app. No screenshot in the review folder even
  shows this menu open, which says something about how rarely it is the route people take.
- **Calendar, wide.** Sidebar header "Cera Calendar" and its menu (Mail, Contacts, Show All Calendars, About). Narrow
  (`calendar-agenda-narrow.png`): sidebar toggle, Today, arrows, the month; the menu is hidden with the sidebar.
- **Contacts** (`contacts-card.png`): the Groups sidebar's header has no menu; the Main Menu is on the list pane's
  header instead. So the menu that leads to the other windows is above the sidebar in Mail and Calendar and somewhere
  else in Contacts. A person who found it in Mail does not find it in the same place here.

### Every way in that exists today, and how visible each is

| Way in | Where | Visible to a first-timer? |
|---|---|---|
| Main Menu, first section (Calendar, Contacts / Mail, Contacts / Mail, Calendar) | `mail_window.rs:1638`, `calendar/mod.rs:328`, `contacts/mod.rs:494` | No: behind a hamburger; hidden twice at narrow widths |
| Ctrl+Alt+1, 2, 3 | `application.rs:84` | No: shown only in the menu and in Go To |
| Go To (Ctrl+K): "Go to Calendar", "Go to Contacts", aliases "events, agenda, week" and "people, address book" | `cera_core::commands` | No: no button opens Go To; one must know Ctrl+K |
| Go To finding events and people by name from Mail (`calendar-goto-from-mail.png`) | `calendar/goto.rs`, `contacts/goto.rs` | No, same reason; but a strong second route once known |
| Show in Calendar on an invitation card | `invitation_card.rs:211` | Yes, only when an invitation is open |
| Show Mail and New Message on a contact's card | `contacts/card.rs:119` | Yes, but only once in Contacts |
| A person's actions (Show Contact, Add to Contacts…) | Go To's person list in Mail (`mail_window.rs:692`) | Yes (built 2026-12-27: `person_popover.rs`, a sender's and each recipient's name in a message's head) |
| The launcher's actions (right click on the dash icon) | `linux/packaging/dev.hviid.Cera.desktop` | Absent: the desktop file has no `Actions=` |
| GNOME's overview search for "calendar" | `Keywords=` in the desktop file | Finds "Cera" with an envelope icon, which opens Mail |
| The tray | designed | Not built; not shown on stock GNOME anyway |

### Where people would look

From the comparable apps (section 3), people who have used any multi-module mail client look in three places, in
this order: the **top-left** of the window (Proton's own app grid button in the sidebar header, the GNOME view
switcher's place in the title), the **left edge or the foot of the sidebar** (Outlook's rail and its older bottom
navigation bar, Thunderbird's Spaces toolbar, Evolution's switcher), and the **top-right** (Proton's side panel icons
for Calendar and Contacts). People from Apple's apps look at the Dock, where Cera is a single icon. Nobody looks in a
hamburger menu for an app.

The person most likely to use Cera, a Proton user who knows Proton's web app, has been taught by Proton to find
Calendar from the grid button at the top-left of the mail sidebar (`AppsDropdown`, placed by
`applications/mail/src/app/components/sidebar/MailSidebar.tsx` in WebClients) and Calendar and Contacts as icons at
the top right (the side panel).

### The diagnosis

GNOME and Apple split mail, calendar and contacts into separate apps, and those apps need no in-app switcher because
**the shell is the switcher**: three icons in the dash or Dock, three results in search. Cera chose separate windows
(good), but ships one launcher with an envelope icon. It has the cost of the split model (no switcher inside) without
its benefit (the shell showing three things). Either the shell has to learn about the three, or each window has to
show them, and in practice both.

## 3. How comparable apps do it

| App | How you get to calendar and contacts | Visible? |
|---|---|---|
| **Outlook, new for Windows, web and Mac** | A vertical app rail at the left of the folder pane: Mail, Calendar, People and more, icons only, Ctrl+1, Ctrl+2... in rail order. Moved there in 2022 from the foot of the folder pane; on the Mac on by default from 16.71. Users on small screens ask to hide it. | Always |
| **Classic Outlook (2013 to 2019)** | A navigation bar at the foot of the folder pane: Mail, Calendar, People, Tasks, as words or icons | Always |
| **Thunderbird 115 Supernova and later** | The Spaces toolbar, a vertical strip at the window's left edge: Mail, Address Book, Calendar, Tasks, Chat, Settings, icons only; a button at its foot hides it | Always, can be hidden |
| **Evolution** | The switcher at the foot of the sidebar: Mail, Contacts, Calendars, Tasks, Memos; View ▸ Switcher Appearance chooses icons and text, icons only, text only, or hidden | Always, can be hidden |
| **Proton web** | The app grid button at the top-left of the sidebar (Mail, Calendar, Drive, ...; the same app in the same tab, others in new tabs) and the side panel's Calendar and Contacts icons at the top right, opening them beside the mail | Always |
| **Geary with GNOME Calendar and GNOME Contacts** | Separate apps. Geary's contact popover has Open in Contacts (over D-Bus); no Calendar link (a request is open). The dash and overview are the switcher | Through the shell |
| **Apple Mail, Calendar, Contacts** | Separate apps. The Dock is the switcher. Mail's address popover has Add to Contacts (Show Contact Card where one exists); invitations and dates link through data detectors | Through the Dock |
| **Fantastical and Cardhop** | Separate apps, each with its own menu bar item and key; links are actions ("schedule with this contact"), not a switcher | Through actions |
| **Spark (desktop, 2024)** | Calendar inside the mail window, as a section of the sidebar | Always |
| **Mimestream** | Mail only; answers invitations in place and shows the day's other events beside the invitation; no calendar window | n/a |

Two lessons. First, **every single-icon multi-module client puts a persistent switcher on screen** (Outlook,
Thunderbird, Evolution, Proton, Spark); only the suites of separate apps (Apple, GNOME, Flexibits) do without, because
their shell does it. Second, the modern pattern is **icons only, a handful of them, with tooltips and keys**, and the
clients that made it big (Outlook's full-height rail) get complaints on small screens. Three destinations do not
justify a full-height rail.

## 4. The options

### A. Keep what exists (menu first section, Ctrl+Alt+1 to 3, Go To, contextual links)

- Comparable apps: none of the single-icon suites rely on this alone.
- GNOME cost: none. Mac cost: the Window menu (designed) is visible in the menu bar, which helps on the Mac more than
  the hamburger helps on GNOME.
- HIG and narrow widths: fine, but the menu disappears with the sidebar.
- Verdict: fails the question. Keep all of it as the second route.

### B. Three icon toggles in the sidebar's header bar (recommended)

Mail, Calendar, Contacts as three linked icon buttons with the current window's one shown as on, in the title slot of
the sidebar's header bar, replacing the visible text "Cera Mail" (the window's title stays "Cera Mail", so the
overview and Alt+Tab still tell the windows apart). Tooltips "Calendar (Ctrl+Alt+2)" from the core's command table;
accessible names "Mail, current window", "Calendar", "Contacts". A click raises the window, or opens it.

- Comparable apps: Proton's grid button sits exactly here; GNOME apps put a view switcher in the title slot (Clocks,
  Music); Thunderbird and Outlook use icons only with tooltips; Proton's side panel uses the same two icons.
- GNOME cost: small. One shared widget for the three windows, an `adw::ToggleGroup` (libadwaita 1.7, so within 1.8)
  or three linked `gtk::ToggleButton`s, packed with `set_title_widget` in the header bars that already exist. The
  sidebar is about 300sp wide; three 34px buttons plus the menu button fit, also when a person has put minimize and
  maximize on the left.
- Mac cost: small. A segmented control of three SF Symbols (envelope, calendar, person.2) in the sidebar column's
  toolbar area of the `NavigationSplitView`, beside the Window menu items that are designed already.
- HIG: the HIG's view switcher is for "a small set of predefined views" and sits in the header's centre; this is
  three, in the sidebar's header, which keeps the content header free (Mail's has no room). The one stretch is that
  these are windows, not views; I judge that harmless, since the button looks the same in every window and the
  window that comes forward shows its own button on. Primary menu stays at the end of the same header, as the HIG
  asks with a sidebar.
- Narrow widths: the control goes with the sidebar, as the primary menu does today; it is one tap away behind the
  sidebar toggle, which is the HIG's normal place for "everything else" at narrow sizes. Keys and Go To remain.
- Risk to check on the VM: that `present()` from a click raises the other window on GNOME 50 with the click's
  activation token, without "Cera is ready" instead (gnome.md already intends the token).

### C. A switcher at the foot of the sidebar (Evolution, classic Outlook)

The same three as a bottom bar of the sidebar's `adw::ToolbarView` (`add_bottom_bar`), icon and word each.

- Comparable apps: Evolution today, Outlook until 2022, Spark's sidebar section is a cousin.
- GNOME cost: as B. Mac cost: as B, as a `safeAreaInset(edge: .bottom)` on the sidebar list.
- HIG: fine; bottom bars are part of `ToolbarView`.
- Weaker than B: the foot of a long sidebar is the last place eyes reach (Microsoft moved Outlook's off it), and in
  Mail it competes with the accounts' sections that grow downwards. A good second choice if B's header turns out too
  tight in some locale.

### D. A full-height app rail (new Outlook, Thunderbird Spaces)

- Comparable apps: the two biggest. GNOME has no app with one.
- GNOME cost: medium. A 48px column in every window, a new breakpoint so it turns into a bottom bar or hides at
  narrow widths, and it takes space from Mail's three panes. Mac cost: medium, and foreign to Apple's apps.
- HIG: no precedent; fights "few controls so the window can narrow". Justified for six or more destinations, not
  three.
- Verdict: no.

### E. One window with a view switcher (Proton's desktop app, Outlook)

- DESIGN.md rejected it for good reasons (a week beside the inbox; each window its platform's own app). I agree. B
  gives the visibility of this option without its cost.

### F. Teach the shell: desktop actions, categories, a generic name, perhaps separate launchers

- Desktop actions (`Actions=calendar;contacts;new-message;new-event;` in the desktop file): GNOME Shell shows them on
  right click of the dash icon and in the app grid. Very cheap; designed already, not built. Needs `cera --calendar`
  style options or `DBusActivatable=true` so GApplication receives the action.
- `Categories=Network;Email;Calendar;ContactManagement;` and a generic name that is not only "Mail" ("Mail, Calendar
  and Contacts"): software centres and menus list Cera where people look for a calendar.
- Separate launchers ("Cera Calendar" and "Cera Contacts", own icons, Exec with an option) are what makes a search
  for "calendar" in the overview show a calendar, as LibreOffice ships Writer and Calc as launchers of one program.
  The catch: on Wayland all windows carry the app's one id, so a running Calendar window groups under the "Cera"
  icon, not its own launcher (unverified whether GTK 4 lets a window set its own application id; check on the VM).
  Flatpak impact: none blocking; extra desktop files must be prefixed with the app id
  (`dev.hviid.Cera.Calendar.desktop`), which is allowed.
- Verdict: actions, categories and the name now; separate launchers only as an experiment after B, judged on the VM.

### G. Show the other windows' things inside Mail (principle 3)

DESIGN.md's own principle 3 says each window can show a summary of the others' things. Nothing does yet. A quiet row
under the mailboxes, "Next: Design review, 14:00" with a calendar icon, opening Calendar at the event, would teach that
Calendar exists through content rather than chrome (Spark, Thunderbird's Today Pane, Proton's side panel). It reads
the store only; reminders and the tray need events fetched with no window open anyway, so it should add no request,
but it must be checked against the request guard before it is designed further.

- Verdict: worth it later; not the first fix, since it does nothing for Contacts.

### H. Rejected outright

- A coach mark or first-run tour: a visible control is cheaper and permanent.
- "Go to Calendar" rows in the Search Mail field's suggestions: it would make the mail search field a launcher and
  blur rule 11; Go To is the place for it.
- A Go To button in a header bar: GNOME apps do not have one, and it would not help someone who does not yet know
  there is a Calendar to go to.

## 5. Recommendation

**B, the three toggles in every sidebar's header bar, on both platforms, plus F's cheap half (desktop actions,
categories, generic name), plus the person popover that is designed but not built.** Reasons:

1. It is the only option that answers "intuitively and without being told" at once: the person sees three icons
   where Proton taught them to look, one of them on, and the other two are the answer.
2. It also answers "how do they move between the three once in one": the same control, in the same place, in every
   window, with the key in its tooltip, so the key is learnt from it as Go To's rows teach theirs.
3. It costs one small shared widget per platform, no new layout, no breakpoint, and keeps the content headers as
   they are.
4. It fits GNOME (a switcher in a title slot, the primary menu at the header's end, everything behind the sidebar
   toggle at narrow widths) and the Mac (a segmented control in the sidebar's toolbar, the Window menu for the
   rest).

**Keep from the current design:** separate windows, Calendar and Contacts one each and raised, never duplicated; the
window titles "Cera Mail", "Cera Calendar", "Cera Contacts"; Ctrl+Alt+1 to 3 and ⌥⌘1 to ⌥⌘3; the windows as each
main menu's first section (a second route, and where keyboard and screen reader users look); Go To's window rows and
their aliases; Go To finding events and people from every window; Show in Calendar on the invitation card; Show
Invitation in Mail; Show Mail on a contact; the tray and Dock menus as designed.

## 6. Changes, in order, each one task

1. **A shared window switcher in the GNOME sidebars.** A `window_switcher.rs` widget (three linked icon toggles,
   the current one on and inert, tooltips and accessible names with the keys from the core's command table, a click
   activating `app.mail`, `app.calendar`, `app.contacts`), set as the title widget of Mail's and Calendar's sidebar
   header bars in place of the "Cera Mail" and "Cera Calendar" text. Window titles unchanged. Docs: DESIGN.md
   "Moving between the windows" item 9 and "The three windows", gnome.md 3.x headers and section 4, the parity row.
2. **Contacts gets a sidebar header like the others.** Move the Main Menu from the list pane to the Groups sidebar's
   header (HIG: with a sidebar, the primary menu goes above it), with the switcher as its title. Check the list
   pane's header still holds Add and the sidebar toggle at narrow widths.
3. **Desktop file actions and words.** `Actions=` for Calendar, Contacts, New Message, New Event (New Contact when it
   is in the tray too), handled through `cera --calendar` style options or `DBusActivatable=true`; add
   `Calendar;ContactManagement;` to `Categories`; change `GenericName=Mail` to cover all three. Check the dash's right
   click on the VM. Flatpak: no change needed.
4. **The person popover on names in a message** (designed in DESIGN.md "Moving between the windows", item 1; built
   on GNOME 2026-12-27 for the sender and recipients, from the core's `person_actions`, so with Go To's titles). A click on a sender or recipient: Show in Contacts or Add to Contacts…, New
   Message, Search Mail From…, Copy Address. This is the natural road from Mail to Contacts, as in Apple Mail and
   Geary.
5. **The Mac switcher**, when the Mac windows are built: a three-segment control in the sidebar column's toolbar with
   the same tooltips and keys, beside the Window menu items and the Dock menu already designed.
6. **Later, measured:** a "Next event" row in Mail's sidebar (option G), after a request-guard check; separate
   launchers for Calendar and Contacts (option F's second half) as a VM experiment on window grouping; restoring
   the set of windows open at quit on launch, so a person who keeps Calendar open finds it again (the Mac does this
   by itself).

## 7. Where I disagree with DESIGN.md

- **"Moving between Mail, Calendar and Contacts is first-class on both"** is the stated direction, but every route
  the design lists for it ("each window opens the others by key, menu, tray and dock", item 9) is hidden on stock
  GNOME: the menu is a hamburger, the keys are chords, the tray is not shown without an extension, and the dock's
  actions are not built. First-class means visible. As designed, it is first-class for people who already know.
- **gnome.md section 4, "Not chosen":** "GNOME groups the windows under one app icon already" is offered as a reason
  no switcher is needed. Grouping only shows windows that are open; it offers no road to a Calendar that has never
  been opened. And the rejection treats "a visible switcher" and "one window with tabs" as one choice. They are two:
  a switcher can raise separate windows, which keeps everything the team rightly wanted from separate windows.
- **The visible title "Cera Mail" in the sidebar header is doing a switcher's job badly.** It is the only hint of the
  other two, and it reads as a name. Once the switcher exists, the text is redundant there (the window title keeps
  it).
- **Contacts' Main Menu is not above the sidebar,** against the HIG rule gnome.md itself cites ("the primary menu
  above the sidebar") and against Mail and Calendar. Small, but it breaks the one route that exists today.
- **The desktop file contradicts the three-window design:** `GenericName=Mail`, `Categories=Network;Email;` only, no
  `Actions`, and an envelope icon. The design says the dash icon's actions open the windows; the shipped file has
  none. (The icon itself is the maintainer's choice and fine; the words and actions are cheap to fix.)
- **On the Mac, "when unsure, the Mac's side" does not settle this.** Apple's apps need no switcher because each is in
  the Dock; Cera is one Dock icon. Mirroring Calendar.app and Contacts.app window by window leaves out the one thing
  the Dock gives them. The Mac needs the same visible control.
- **Agreed, for the record:** separate windows over one window; Go To's rules (nothing here adds a checkbox, an Apply
  button, a modifier on Enter or a hidden key; the switcher's keys are the existing Ctrl+Alt+1 to 3, shown in its
  tooltips); the contextual links; Ctrl+Alt rather than Ctrl+1 to 3, since Ctrl+1 is taken by favourites and Day.

## Sources

- GNOME HIG: [View switchers](https://developer.gnome.org/hig/patterns/nav/view-switchers.html),
  [Header bars](https://developer.gnome.org/hig/patterns/containers/header-bars.html),
  [Menus](https://developer.gnome.org/hig/patterns/controls/menus.html),
  [Navigation](https://developer.gnome.org/hig/guidelines/navigation.html),
  [Primary menus (older HIG)](https://developer-old.gnome.org/hig/stable/primary-menus.html.en)
- libadwaita: [Adaptive layouts](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/1.8/adaptive-layouts.html),
  [AdwViewSwitcherBar](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/1-latest/class.ViewSwitcherBar.html),
  [Migrating to breakpoints](https://gnome.pages.gitlab.gnome.org/libadwaita/doc/1.8/migrating-to-breakpoints.html)
- Desktop entries: [freedesktop Additional application actions](https://specifications.freedesktop.org/desktop-entry/1.5/extra-actions.html),
  [GNOME Shell desktop actions in the dash](https://mail.gnome.org/archives/commits-list/2014-January/msg04930.html)
- Outlook: [New location for Mail, Calendar, People](https://techcommunity.microsoft.com/blog/outlookglobalcustomerservice/new-location-for-the-mail-calendar-people-and-other-modules/3596278),
  [Outlook for Mac, new location for key functions](https://support.microsoft.com/en-US/Outlook/new-location-for-key-functions-and-direct-access-to-other-microsoft-365-apps-in-outlook-for-mac-f145193e-68ca-4513-ada9-9a182f107dd9),
  [Request to hide the left bar on small screens](https://techcommunity.microsoft.com/discussions/outlookgeneral/new-outlook-left-navigation-bar/4510541)
- Thunderbird: [Getting started with the Supernova main window](https://support.mozilla.org/bm/kb/getting-started-thunderbird-main-window-supernova),
  [New in Thunderbird 115](https://support.mozilla.org/kb/new-thunderbird-115-supernova)
- Evolution: [The main window](https://help.gnome.org/users/evolution/stable/intro-main-window.html),
  [Changing the switcher appearance](https://help.gnome.org/users/evolution/stable/change-switcher-appearance.html)
- Proton: [Side panel](https://proton.me/support/side-panel), [Side panel announcement](https://proton.me/blog/side-panel);
  the app grid in WebClients, `packages/components/containers/app/AppsDropdown.tsx`, placed in `MailSidebar.tsx` and
  `CalendarSidebar.tsx` (read locally in `../proton-ref/WebClients`)
- Geary: [Open in Contacts](https://lists.gnome.org/archives/commits-list/2019-April/msg02271.html),
  [GNOME Calendar integration request](https://gitlab.gnome.org/GNOME/geary/issues/363)
- Apple Mail: [Add to Contacts from a Smart Address](https://support.apple.com/guide/mail/mlhleed80167)
- Flexibits: [Cardhop's Fantastical integration](https://flexibits.com:443/cardhop/help/fantastical-integration),
  [Six Colors on the two menu bar items](https://sixcolors.com/link/2021/05/flexibits-rolls-cardhop-into-fantastical-subscription/)
- Spark: [Calendar for desktop](https://sparkmailapp.com/blog/calendar-for-desktop),
  [Calendars in the sidebar](https://support.readdle.com/spark/using-calendar-in-spark/enable-and-view-calendars-in-spark)
- Mimestream: [mimestream.com](https://mimestream.com/)
