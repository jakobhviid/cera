//! The Mac apps' menu bars and Dock menus (docs/design/mac.md, "The menu bar" and "The Dock and the app's life"),
//! laid out from the core's command tables, so a menu item has the title and the key Go To and GNOME give the same
//! command (`commands`, `calendar_commands`, `contacts_commands`): where an item sits is the Mac's, what it is called
//! and what it does the core's. The core serves them to each app (`remote`, `View::Menus`); the apps draw them.
//!
//! Within a menu the commands of one thing come in the core's one order (`one_list::MESSAGE_ACTIONS`). An item is
//! dimmed until its window's package serves it, never hidden. The app's own acts (Add Account…, About Cera, Quit
//! Cera, the Window menu's three apps, Sign In Again) are the app's to do and are served from the start.

use cera_wire::hello::App;
use cera_wire::views::{MenuItem, MenuRow};

use crate::commands::Platform;

/// The apps' own acts, by their names on the wire.
pub mod act {
    pub const ABOUT: &str = "about";
    pub const ADD_ACCOUNT: &str = "add-account";
    pub const QUIT_CERA: &str = "quit-cera";
    pub const SHOW_MAIL: &str = "show-mail";
    pub const SHOW_CALENDAR: &str = "show-calendar";
    pub const SHOW_CONTACTS: &str = "show-contacts";
    pub const SIGN_IN_AGAIN: &str = "sign-in-again";
    /// Go To's card over the app's window (⌘K).
    pub const GO_TO: &str = "go-to";
    /// Help ▸ Keyboard Shortcuts, read from the menu bar.
    pub const KEYBOARD_SHORTCUTS: &str = "keyboard-shortcuts";
    /// View ▸ Customize Toolbar…: the window's toolbar palette (Cera Mail's toolbar is customizable, D-0067).
    pub const CUSTOMIZE_TOOLBAR: &str = "customize-toolbar";
}

/// Which table a command is read from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Table {
    Mail,
    Calendar,
    Contacts,
}

/// A command's title and Mac key, from its table; none where the table has no such command.
fn from_table(table: Table, name: &str) -> Option<(String, Option<String>)> {
    match table {
        Table::Mail => crate::commands::definition(name).map(|definition| (definition.title.to_owned(), definition.key(Platform::Mac))),
        Table::Calendar => crate::calendar_commands::definition(name)
            .and_then(|definition| Some((definition.shortcut_title()?, definition.mac.map(str::to_owned)))),
        Table::Contacts => crate::contacts_commands::definition(name)
            .and_then(|definition| Some((definition.shortcut_title()?, definition.mac.map(str::to_owned)))),
    }
}

/// The commands the apps can do now, through the wire. Each window's package adds those it serves (ROADMAP.md, M3):
/// Mail's list (10A), the triage of the rows selected, on their keys; the conversation (10B), the row selected opened in
/// a window of its own and its message's headers and original; Move to…, Label As… and Snooze… (MC), the pickers on Go
/// To's card over the rows selected or a hover button's row; Search Messages and the search field (MD), Mail's search
/// field and, in Calendar and Contacts, message mode; Refresh (MR), the core's own command, asked of every open account
/// once and served to all three apps alike.
pub const SERVED: &[&str] = &[
    // Settings… and the settings Go To finds (MG2): the act `settings` opens the Settings window at the row.
    "preferences",
    "archive",
    "trash",
    "spam",
    "not-spam",
    "mark-read",
    "mark-unread",
    "star",
    "unstar",
    // Delete Forever… (FM1): the app asks the core's question first (`MenuItem::confirm`), then the core deletes.
    "delete-forever",
    "open-in-window",
    "show-headers",
    "show-original",
    "save-as-file",
    "print",
    "light-or-dark",
    "report-phishing",
    "block-sender",
    "zoom-in",
    "zoom-out",
    "zoom-reset",
    "new-event-from-message",
    "move-to",
    "label-as",
    "snooze",
    "mark-all-read",
    "new-folder",
    "new-label",
    "empty-spam",
    "empty-trash",
    "go-to-favorite-1",
    "go-to-favorite-2",
    "go-to-favorite-3",
    "go-to-favorite-4",
    "go-to-favorite-5",
    "go-to-favorite-6",
    "go-to-favorite-7",
    "go-to-favorite-8",
    "go-to-favorite-9",
    "move-to-favorite-1",
    "move-to-favorite-2",
    "move-to-favorite-3",
    "move-to-favorite-4",
    "move-to-favorite-5",
    "move-to-favorite-6",
    "move-to-favorite-7",
    "move-to-favorite-8",
    "move-to-favorite-9",
    "show-unread",
    "show-starred",
    "show-attachments",
    "show-to-me",
    "clear-filter",
    "sort-date",
    "sort-sender",
    "sort-subject",
    "sort-size",
    "sort-unread",
    "next-message",
    "previous-message",
    "next-unread",
    "previous-unread",
    "filter",
    "search-messages",
    "search-field",
    "refresh",
];

/// The served commands that act on the rows selected in a Mail window, or on the place it lists: served through the
/// window's own menus and keys, and in Go To over that window, whose session knows its list and selection
/// ([`mail_go_to_serves`]); out of Go To elsewhere.
const ON_SELECTION: &[&str] = &[
    "archive",
    "trash",
    "spam",
    "not-spam",
    "mark-read",
    "mark-unread",
    "star",
    "unstar",
    "delete-forever",
    "open-in-window",
    "show-headers",
    "show-original",
    "save-as-file",
    "print",
    "light-or-dark",
    "report-phishing",
    "block-sender",
    "zoom-in",
    "zoom-out",
    "zoom-reset",
    "new-event-from-message",
    "move-to",
    "label-as",
    "snooze",
    "mark-all-read",
    "new-folder",
    "new-label",
    "empty-spam",
    "empty-trash",
    "go-to-favorite-1",
    "go-to-favorite-2",
    "go-to-favorite-3",
    "go-to-favorite-4",
    "go-to-favorite-5",
    "go-to-favorite-6",
    "go-to-favorite-7",
    "go-to-favorite-8",
    "go-to-favorite-9",
    "move-to-favorite-1",
    "move-to-favorite-2",
    "move-to-favorite-3",
    "move-to-favorite-4",
    "move-to-favorite-5",
    "move-to-favorite-6",
    "move-to-favorite-7",
    "move-to-favorite-8",
    "move-to-favorite-9",
    "show-unread",
    "show-starred",
    "show-attachments",
    "show-to-me",
    "clear-filter",
    "sort-date",
    "sort-sender",
    "sort-subject",
    "sort-size",
    "sort-unread",
    "next-message",
    "previous-message",
    "next-unread",
    "previous-unread",
    "filter",
];

/// The commands the Contacts app does from its menu with what it has selected or shows (10F, 10F2): enabled in its menus
/// and, over its window, offered by Go To (`contacts_go_to_serves`); New Event With… in Cera Calendar (10G). Show Mail
/// waits for Mail's search.
pub const CONTACTS_IN_THE_MENUS: &[&str] = &[
    "new-contact",
    "new-group",
    "new-contact-from-clipboard",
    "edit-contact",
    "delete-contacts",
    "add-to-group",
    "merge-contacts",
    "look-for-duplicates",
    "rename-group",
    "delete-group",
    "import-contacts",
    "export-contacts",
    "share-contact",
    "refresh",
    "new-message-to",
    "new-event-with",
    "copy-address",
    "undo",
    "sidebar",
    "sort-first-name",
    "sort-surname",
    "names-first-last",
    "names-last-first",
    "find-contacts",
];

/// The commands the Calendar app does from its menus and Go To with what its window shows: the views, the steps
/// between periods and Go to Date, the sidebar and its checks, and Search Events (10D); New Event, and on the event
/// selected Edit Event (its popover), Duplicate, Join Meeting and Delete, and Undo (10E; the inspector and its Show or
/// Hide Details went with FM2, the popover holding all: D-0040); New
/// Calendar, Subscribe to Calendar, Add Holidays and Import (10E2); Show Invitation and Get Info (10E3); Zoom In, Zoom
/// Out and Reset Zoom for the hours of Day and Week, and Refresh (MH, served to every app since MR).
pub const CALENDAR_IN_THE_MENUS: &[&str] = &[
    "view-day",
    "view-week",
    "view-month",
    "view-year",
    "today",
    "next",
    "previous",
    "go-to-date",
    "sidebar",
    "show-all-calendars",
    "show-up-next",
    "find-events",
    "new-event",
    "new-reminder",
    "show-reminders",
    "edit-event",
    "duplicate-event",
    "join-meeting",
    "delete-event",
    "undo",
    "new-calendar",
    "subscribe-calendar",
    "add-holidays",
    "import-events",
    "copy-event",
    "paste-event",
    "event-earlier",
    "event-later",
    "event-day-earlier",
    "event-day-later",
    "accept-invitation",
    "maybe-invitation",
    "decline-invitation",
    "show-invitation",
    "get-info",
    "zoom-in",
    "zoom-out",
    "zoom-reset",
    "refresh",
];

/// Whether Go To over the Calendar window offers the row `id`: one of the commands the Calendar app does itself, the
/// calendars' Show, Hide and Show Only (the core keeps which show), Calendar Settings for a calendar, the date row and
/// Search Events for “…”.
pub fn calendar_go_to_serves(id: &str) -> bool {
    let (kind, rest) = id.split_once(':').unwrap_or((id, ""));
    match kind {
        "cmd" => CALENDAR_IN_THE_MENUS.contains(&rest),
        "calendar-show" | "calendar-hide" | "calendar-only" | "calendar-settings" | "date" | "date-week" | "search-events" => true,
        "act" if CALENDAR_EVENT_ACTS.contains(&rest) => true,
        _ => go_to_serves(id),
    }
}

/// The actions of a contact's card the Mac does: their mail in Cera Mail's search (Show Mail, and Show All Mail under
/// Recent Mail), a new message to them in Cera Mail's composer, a new event with them in Cera Calendar (10G), Copy Address.
pub const CARD_ACTS: &[&str] = &["show-mail", "new-message", "new-event-with", "copy-address"];

/// Whether Go To over the Contacts window offers the row `id`: one of the commands the Contacts app does itself.
pub fn contacts_go_to_serves(id: &str) -> bool {
    id.strip_prefix("cmd:").is_some_and(|name| CONTACTS_IN_THE_MENUS.contains(&name))
}

/// The actions of a person's and an event's level that the Mac does now: the address put on the pasteboard, the events
/// found with them in place, a meeting's link in the browser, their card shown, edited or made in the Contacts window,
/// a new event with them in the Calendar's, a new message to them in a composer, and their mail in Mail's search for
/// the address (FM1), as GNOME's Show Mail searches.
const GO_TO_OWN: &[&str] = &[
    "act:copy-address",
    "act:events-with",
    "act:join",
    "act:show-contact",
    "act:edit-contact",
    "act:add-contact",
    "act:add-existing-contact",
    "act:new-event-with",
    "act:new-message",
    "act:show-mail",
];

/// The actions of the event in view the Mac's Calendar window does from Go To, on the event selected, as its menu
/// does them (`calendar_pane::MAC_DOES`).
pub const CALENDAR_EVENT_ACTS: &[&str] = &["open-event", "join", "accept", "maybe", "decline", "duplicate", "show-invitation", "show-message", "email-attendees"];

/// The commands of a message the Mac's Mail window does itself from Go To, as its menus do them: the replies, in a
/// composer (10C), on the one row selected; and New Viewer Window (MV), a second whole Mail window.
pub const MAIL_WINDOW_DOES: &[&str] = &["reply", "reply-all", "forward", "forward-as-attachment", "new-viewer-window"];

/// Whether Go To over the Mail window, which knows the window's list and the rows selected in it (`GoTo::OpenMail`),
/// offers the row `id`: what [`go_to_serves`] offers everywhere, the commands on the rows selected and on the place
/// listed ([`SERVED`]), the replies ([`MAIL_WINDOW_DOES`]), and the verbs on the selection, "Move to Receipts", "Label
/// As Travel" and "Remove Label Travel" (DESIGN.md, "What Go To is for, and its rules", rules 4 and 5).
pub fn mail_go_to_serves(id: &str) -> bool {
    let (kind, rest) = id.split_once(':').unwrap_or((id, ""));
    match kind {
        "cmd" => SERVED.contains(&rest) || MAIL_WINDOW_DOES.contains(&rest) || go_to_serves(id),
        "move" | "add" | "remove" => true,
        _ => go_to_serves(id),
    }
}

/// Whether Go To on the Mac offers the row `id` now: the places (Cera Mail at the place), people and events (their
/// levels in place), the three apps and New Message (a composer in Cera Mail), and what their levels do with no
/// window; a command, a setting (Settings, at `preferences`), the search row (Mail's search field, at
/// `search-messages`) and a thing's other actions once [`SERVED`] has their command. A row whose window is missing is left out, never dimmed (rule 10: a row is dimmed only
/// while it waits).
pub fn go_to_serves(id: &str) -> bool {
    let (kind, rest) = id.split_once(':').unwrap_or((id, ""));
    match kind {
        "place" | "person" | "contact" | "event" => true,
        "cmd" => {
            matches!(rest, "mail-window" | "calendar-window" | "contacts-window" | "new-message") || (SERVED.contains(&rest) && !ON_SELECTION.contains(&rest))
        }
        "set" => SERVED.contains(&"preferences"),
        "search" => SERVED.contains(&"search-messages"),
        "act" => GO_TO_OWN.contains(&id) || SERVED.contains(&rest),
        _ => false,
    }
}

fn command(table: Table, name: &str) -> MenuItem {
    command_titled(table, name, None)
}

/// A command whose title in the Mac's frame differs from the table's (Settings… for Preferences…). One the table
/// titles only in a state (Accept, while an invitation is shown; Show All Calendars, while some are hidden), which a
/// menu bar read once cannot say, has no title here and is left out by [`tidy`]: it waits for its window's package.
fn command_titled(table: Table, name: &str, title: Option<&str>) -> MenuItem {
    let (titled, key) = from_table(table, name).unwrap_or_default();
    MenuItem {
        title: title.map_or(titled, str::to_owned),
        key,
        command: Some(name.to_owned()),
        served: SERVED.contains(&name)
            || (table == Table::Contacts && CONTACTS_IN_THE_MENUS.contains(&name))
            || (table == Table::Calendar && CALENDAR_IN_THE_MENUS.contains(&name)),
        ..MenuItem::default()
    }
}

fn own(act: &str, title: &str, key: Option<&str>) -> MenuItem {
    MenuItem { title: title.to_owned(), key: key.map(str::to_owned), act: Some(act.to_owned()), served: true, ..MenuItem::default() }
}

fn separator() -> MenuItem {
    MenuItem { separator: true, ..MenuItem::default() }
}

fn menu(key: &str, title: &str, items: Vec<MenuItem>) -> MenuRow {
    MenuRow { key: key.to_owned(), title: title.to_owned(), items: tidy(items) }
}

/// The items with a title, and no separator first, last or beside another.
fn tidy(items: Vec<MenuItem>) -> Vec<MenuItem> {
    let mut kept: Vec<MenuItem> = Vec::new();
    for item in items.into_iter().filter(|item| item.separator || !item.title.is_empty()) {
        if item.separator && kept.last().is_none_or(|last| last.separator) {
            continue;
        }
        kept.push(item);
    }
    if kept.last().is_some_and(|last| last.separator) {
        kept.pop();
    }
    kept
}

/// The Window menu's three apps (⌥⌘1 to ⌥⌘3), each the app's own act of opening it.
fn apps(but: Option<App>) -> Vec<MenuItem> {
    [(App::Mail, act::SHOW_MAIL, "Cera Mail", "⌥⌘1"), (App::Calendar, act::SHOW_CALENDAR, "Cera Calendar", "⌥⌘2"), (
        App::Contacts,
        act::SHOW_CONTACTS,
        "Cera Contacts",
        "⌥⌘3",
    )]
    .into_iter()
    .filter(|(app, ..)| Some(*app) != but)
    .map(|(_, act, title, key)| own(act, title, but.is_none().then_some(key)))
    .collect()
}

/// Go To… (⌘K), the app's own act: Go To's card over its window (DESIGN.md, "What Go To is for, and its rules"). In
/// Mail's Mailbox menu (docs/design/mac.md, "The menu bar"), and at the top of Calendar's and Contacts' View menus,
/// Search Messages (⇧⌘K) below it in each: Mail's search field, and message mode in the other two.
fn go_to() -> MenuItem {
    own(act::GO_TO, "Go To…", Some("⌘K"))
}

/// The Help menu's own items, after the system's search: Keyboard Shortcuts, read from the menu bar (Vox Nubis's).
fn help() -> MenuRow {
    menu("help", "Help", vec![own(act::KEYBOARD_SHORTCUTS, "Keyboard Shortcuts", None)])
}

/// The app's own menu, after the system's name for it: About Cera, Check for Updates… (Sparkle's window, the core's:
/// `crate::updates`), Add Account…, and Quit Cera with no key below the app's own Quit (mac-process-model.md, 5). Settings… (⌘,) is the Settings scene's own item, which SwiftUI puts in
/// this menu whatever a menu says, so the core does not list a second.
fn app_menu() -> MenuRow {
    menu(
        "app",
        "",
        vec![
            own(act::ABOUT, "About Cera", None),
            own(crate::updates::CHECK_FOR_UPDATES, crate::updates::CHECK_TITLE, None),
            separator(),
            own(act::ADD_ACCOUNT, &from_table(Table::Mail, "add-account").map_or_else(|| "Add Account…".to_owned(), |(title, _)| title), None),
            separator(),
            own(act::QUIT_CERA, "Quit Cera", None),
        ],
    )
}

fn mail_menus() -> Vec<MenuRow> {
    let message: Vec<MenuItem> = crate::one_list::MESSAGE_ACTIONS
        .iter()
        .enumerate()
        .flat_map(|(at, group)| {
            let mut items: Vec<MenuItem> = if at == 0 { Vec::new() } else { vec![separator()] };
            items.extend(group.iter().map(|name| command(Table::Mail, name)));
            items
        })
        .chain(std::iter::once(separator()))
        .chain((1..=crate::favorites::KEYED).map(|number| command(Table::Mail, &crate::favorites::move_command(number))))
        .collect();
    vec![
        app_menu(),
        menu(
            "file",
            "File",
            vec![command(Table::Mail, "new-message"), command(Table::Mail, "new-viewer-window")],
        ),
        menu(
            "view",
            "View",
            vec![
                command(Table::Mail, "show-sidebar"),
                separator(),
                command(Table::Mail, "filter"),
                command(Table::Mail, "show-unread"),
                command(Table::Mail, "show-starred"),
                command(Table::Mail, "show-attachments"),
                command(Table::Mail, "show-to-me"),
                command(Table::Mail, "clear-filter"),
                separator(),
                command(Table::Mail, "sort-date"),
                command(Table::Mail, "sort-sender"),
                command(Table::Mail, "sort-subject"),
                command(Table::Mail, "sort-size"),
                command(Table::Mail, "sort-unread"),
                separator(),
                command(Table::Mail, "next-message"),
                command(Table::Mail, "previous-message"),
                command(Table::Mail, "next-unread"),
                command(Table::Mail, "previous-unread"),
                separator(),
                command(Table::Mail, "zoom-in"),
                command(Table::Mail, "zoom-out"),
                command(Table::Mail, "zoom-reset"),
                separator(),
                own(act::CUSTOMIZE_TOOLBAR, "Customize Toolbar…", None),
            ],
        ),
        menu(
            "mailbox",
            "Mailbox",
            vec![
                go_to(),
                command(Table::Mail, "search-messages"),
                command(Table::Mail, "search-field"),
                separator(),
                command(Table::Mail, "refresh"),
                separator(),
                command(Table::Mail, "mark-all-read"),
                separator(),
                command(Table::Mail, "new-folder"),
                command(Table::Mail, "new-label"),
                separator(),
                command(Table::Mail, "empty-trash"),
                command(Table::Mail, "empty-spam"),
                separator(),
                command(Table::Mail, "go-to-favorite-1"),
                command(Table::Mail, "go-to-favorite-2"),
                command(Table::Mail, "go-to-favorite-3"),
                command(Table::Mail, "go-to-favorite-4"),
                command(Table::Mail, "go-to-favorite-5"),
                command(Table::Mail, "go-to-favorite-6"),
                command(Table::Mail, "go-to-favorite-7"),
                command(Table::Mail, "go-to-favorite-8"),
                command(Table::Mail, "go-to-favorite-9"),
            ],
        ),
        menu("message", "Message", message),
        menu("window", "Window", apps(None)),
        help(),
        conversation_toolbar(false),
        conversation_toolbar(true),
        offered_toolbar(false),
        offered_toolbar(true),
        toolbar_opposites(),
    ]
}

/// The toolbar over Mail's conversation (docs/design/mac.md, 3.1, "The toolbar"; docs/design/mac-revamp.md, "Cera
/// Mail"), not a menu: its three groups in the order GNOME's header bar has them, each item dimmed until its command is
/// served, as the menus' are. Apple's Toolbars page asks for three groups at most, so the steps to the previous and next
/// message stay in the View menu on their keys, as Mail has them. A viewer's is `viewer-toolbar`, the same row.
fn conversation_toolbar(viewer: bool) -> MenuRow {
    let mut items = Vec::new();
    for (at, group) in TOOLBAR.iter().enumerate() {
        if at > 0 {
            items.push(separator());
        }
        items.extend(group.iter().map(|name| command(Table::Mail, name)));
    }
    menu(if viewer { "viewer-toolbar" } else { "toolbar" }, "", items)
}

/// What Customize Toolbar… offers beyond the default (D-0067, docs/design/mac-revamp.md, "Cera Mail"), not a menu
/// either: `toolbar-offered`, and `viewer-toolbar-offered` (a viewer has no list to step in). Each group is one
/// toolbar item; a group of two commands is a verb and its opposite (Star and Unstar), the one that applies
/// being drawn, as the menus leave out the other. The items are the core's commands, so each has its title and key.
fn offered_toolbar(viewer: bool) -> MenuRow {
    let mut items = Vec::new();
    for (at, group) in OFFERED.iter().enumerate() {
        if viewer && group.iter().any(|name| STEPS.contains(name)) {
            continue;
        }
        if at > 0 && !items.is_empty() {
            items.push(separator());
        }
        items.extend(group.iter().map(|name| command(Table::Mail, name)));
    }
    menu(if viewer { "viewer-toolbar-offered" } else { "toolbar-offered" }, "", items)
}

/// The default toolbar's items drawn as one with their opposite, not a menu either: `toolbar-opposites`, each group a
/// default item's command and its opposite, the one that applies drawn (Move to Spam, and Not Spam in Spam), as an
/// offered pair is.
fn toolbar_opposites() -> MenuRow {
    let mut items = Vec::new();
    for (at, pair) in OPPOSITES.iter().enumerate() {
        if at > 0 {
            items.push(separator());
        }
        items.extend(pair.iter().map(|name| command(Table::Mail, name)));
    }
    menu("toolbar-opposites", "", items)
}

/// What the toolbar offers besides its default groups, each group one item: Star, Mark as Unread, Print, and the steps
/// to the previous and next message.
const OFFERED: [&[&str]; 5] = [&["star", "unstar"], &["mark-unread", "mark-read"], &["print"], &["previous-message"], &["next-message"]];

/// The default items with an opposite the toolbar draws in their place where it applies.
const OPPOSITES: [[&str; 2]; 1] = [["spam", "not-spam"]];

/// The offered items that step in the list, which a viewer has none of.
const STEPS: [&str; 2] = ["previous-message", "next-message"];

/// The conversation toolbar's groups: the answers, the three ways of "done with this" (Move to Spam beside Archive and
/// Trash, as Apple Mail has it, D-0147), and where it goes.
const TOOLBAR: [&[&str]; 3] = [&["reply", "reply-all", "forward"], &["archive", "trash", "spam"], &["move-to", "label-as", "snooze"]];

fn calendar_menus() -> Vec<MenuRow> {
    let c = |name| command(Table::Calendar, name);
    vec![
        app_menu(),
        menu(
            "file",
            "File",
            vec![c("new-event"), c("new-calendar"), c("subscribe-calendar"), c("add-holidays"), c("new-booking-page"), separator(), c("import-events")],
        ),
        menu(
            "view",
            "View",
            vec![
                go_to(),
                command(Table::Mail, "search-messages"),
                c("go-to-date"),
                c("find-events"),
                separator(),
                c("view-day"),
                c("view-week"),
                c("view-month"),
                c("view-year"),
                separator(),
                c("today"),
                c("next"),
                c("previous"),
                separator(),
                c("sidebar"),
                c("show-all-calendars"),
                // Titled by the state (Show or Hide Up Next), so left out until the window says which (D-0072).
                c("show-up-next"),
                separator(),
                command_titled(Table::Calendar, "zoom-in", Some("Zoom In")),
                command_titled(Table::Calendar, "zoom-out", Some("Zoom Out")),
                command_titled(Table::Calendar, "zoom-reset", Some("Reset Zoom")),
                separator(),
                c("refresh"),
            ],
        ),
        menu(
            "event",
            "Event",
            vec![
                c("edit-event"),
                command_titled(Table::Calendar, "get-info", Some("Get Info")),
                c("duplicate-event"),
                separator(),
                c("accept-invitation"),
                c("maybe-invitation"),
                c("decline-invitation"),
                c("join-meeting"),
                c("show-invitation"),
                separator(),
                c("event-earlier"),
                c("event-later"),
                c("event-day-earlier"),
                c("event-day-later"),
                separator(),
                c("delete-event"),
            ],
        ),
        menu("window", "Window", apps(None)),
        help(),
    ]
}

fn contacts_menus() -> Vec<MenuRow> {
    let c = |name| command(Table::Contacts, name);
    // What a menu bar read once cannot say (whose card, how many) is said by the command's own words in Go To and in the
    // window; the menu names the command, and the window does it for what is selected (nothing selected, nothing happens).
    let titled = |name, title| command_titled(Table::Contacts, name, Some(title));
    vec![
        app_menu(),
        menu(
            "file",
            "File",
            vec![c("new-contact"), c("new-group"), c("new-contact-from-clipboard"), separator(), c("import-contacts"), titled("export-contacts", "Export Contacts…")],
        ),
        menu(
            "view",
            "View",
            vec![
                go_to(),
                command(Table::Mail, "search-messages"),
                c("find-contacts"),
                separator(),
                c("sidebar"),
                separator(),
                c("sort-first-name"),
                c("sort-surname"),
                c("names-first-last"),
                c("names-last-first"),
                separator(),
                c("refresh"),
            ],
        ),
        menu(
            "card",
            "Card",
            vec![
                c("edit-contact"),
                titled("add-to-group", "Add to Group…"),
                c("merge-contacts"),
                c("look-for-duplicates"),
                separator(),
                titled("new-message-to", "New Message"),
                c("new-event-with"),
                c("show-mail-with"),
                titled("copy-address", "Copy Address"),
                titled("share-contact", "Share as QR Code…"),
                separator(),
                c("delete-contacts"),
            ],
        ),
        menu("window", "Window", apps(None)),
        help(),
    ]
}

/// The Dock menu of `app`: its new item (and Mail's New Viewer Window), the other two apps, Sign In Again for each
/// account Proton signed out (by its label and key), and Quit Cera.
fn dock(app: App, signed_out: &[(String, String)]) -> MenuRow {
    let mut items = match app {
        App::Calendar => vec![command(Table::Calendar, "new-event")],
        App::Contacts => vec![command(Table::Contacts, "new-contact")],
        App::Mail | App::Tool => vec![command(Table::Mail, "new-message"), command(Table::Mail, "new-viewer-window")],
    };
    // A Dock menu draws no keys.
    for item in &mut items {
        item.key = None;
    }
    items.push(separator());
    items.extend(apps(Some(app)));
    if !signed_out.is_empty() {
        items.push(separator());
        for (key, label) in signed_out {
            items.push(MenuItem { account: Some(key.clone()), ..own(act::SIGN_IN_AGAIN, &crate::tray::sign_in_words(label), None) });
        }
    }
    items.push(separator());
    items.push(own(act::QUIT_CERA, "Quit Cera", None));
    menu("dock", "", items)
}

/// The menus of `app`, its menu bar's in order and then its Dock menu, with `signed_out` (an account's key and label)
/// offered Sign In Again.
pub fn menus(app: App, signed_out: &[(String, String)]) -> Vec<MenuRow> {
    let mut menus = match app {
        App::Calendar => calendar_menus(),
        App::Contacts => contacts_menus(),
        App::Mail | App::Tool => mail_menus(),
    };
    menus.push(dock(app, signed_out));
    menus
}

#[cfg(test)]
mod tests {
    use super::*;

    fn items(app: App) -> Vec<MenuItem> {
        menus(app, &[]).into_iter().flat_map(|menu| menu.items).collect()
    }

    #[test]
    fn every_command_is_one_the_tables_have_with_their_title_and_key() {
        for app in [App::Mail, App::Calendar, App::Contacts] {
            for menu in menus(app, &[]) {
                assert!(menu.items.first().is_some_and(|item| !item.separator), "{} starts with an item", menu.key);
                assert!(menu.items.windows(2).all(|two| !(two[0].separator && two[1].separator)), "{}", menu.key);
            }
            for item in items(app) {
                assert!(item.separator || !item.title.is_empty(), "an item without a title in {app:?}");
                assert!(item.separator || item.command.is_some() != item.act.is_some(), "{} is a command or an act", item.title);
            }
        }
        let mail = items(App::Mail);
        let reply = mail.iter().find(|item| item.command.as_deref() == Some("reply")).expect("Reply");
        assert_eq!((reply.title.as_str(), reply.key.as_deref()), ("Reply", Some("⌘R")));
        assert!(mail.iter().all(|item| item.title != "Settings…"), "the Settings scene supplies it, with ⌘,");
        let calendar = items(App::Calendar);
        let day = calendar.iter().find(|item| item.command.as_deref() == Some("view-day")).expect("Day");
        assert_eq!((day.title.as_str(), day.key.as_deref()), ("Day View", Some("⌘1")));
        assert!(calendar.iter().all(|item| item.command.as_deref() != Some("accept-invitation")), "titled only in its state");
    }

    #[test]
    fn the_message_menu_is_in_the_one_order_of_a_messages_actions() {
        let message = menus(App::Mail, &[]).into_iter().find(|menu| menu.key == "message").expect("Message");
        let names: Vec<&str> = message.items.iter().filter_map(|item| item.command.as_deref()).collect();
        let mut order: Vec<String> = crate::one_list::MESSAGE_ACTIONS.iter().flat_map(|group| group.iter().map(|name| (*name).to_owned())).collect();
        // Then, apart, Move to Favorite 1 to 9 (their numbers are the Favorites', not a message's action).
        order.extend((1..=crate::favorites::KEYED).map(crate::favorites::move_command));
        assert_eq!(names, order.iter().map(String::as_str).collect::<Vec<_>>());
    }

    #[test]
    fn the_apps_own_acts_are_served_and_the_commands_wait_for_their_windows() {
        for item in items(App::Contacts) {
            // Search Messages, Mail's command, is message mode in every app (MD), and Refresh is every app's (MR).
            let in_the_menus =
                item.command.as_deref().is_some_and(|command| CONTACTS_IN_THE_MENUS.contains(&command) || command == "search-messages" || command == "refresh");
            assert_eq!(item.served, item.act.is_some() || in_the_menus, "{}", item.title);
        }
        // Each app's own commands are its own: the Calendar's sidebar is served by the Calendar app, its New Calendar waits.
        for item in items(App::Calendar) {
            // Search Messages, Mail's command, is message mode in every app (MD), and Refresh is every app's (MR).
            let in_the_menus =
                item.command.as_deref().is_some_and(|command| CALENDAR_IN_THE_MENUS.contains(&command) || command == "search-messages" || command == "refresh");
            assert_eq!(item.served, item.act.is_some() || in_the_menus, "{}", item.title);
        }
        assert!(calendar_go_to_serves("calendar-hide:a/b") && calendar_go_to_serves("date:2027-03-05") && calendar_go_to_serves("cmd:view-week"));
        assert!(calendar_go_to_serves("cmd:new-event") && calendar_go_to_serves("cmd:undo"));
        assert!(calendar_go_to_serves("calendar-settings:a/b") && calendar_go_to_serves("cmd:new-calendar"));
        assert!(!calendar_go_to_serves("cmd:new-booking-page") && !calendar_go_to_serves("new:event"));
    }

    #[test]
    fn every_app_has_go_to_on_command_k_and_the_keyboard_shortcuts_in_help() {
        for app in [App::Mail, App::Calendar, App::Contacts] {
            let menus = menus(app, &[]);
            let go_to: Vec<&MenuItem> = menus.iter().flat_map(|menu| &menu.items).filter(|item| item.act.as_deref() == Some(act::GO_TO)).collect();
            assert_eq!(go_to.len(), 1, "{app:?}: one Go To…");
            assert_eq!((go_to[0].title.as_str(), go_to[0].key.as_deref(), go_to[0].served), ("Go To…", Some("⌘K"), true));
            let help = menus.iter().find(|menu| menu.key == "help").expect("Help");
            assert!(help.items.iter().any(|item| item.act.as_deref() == Some(act::KEYBOARD_SHORTCUTS)));
        }
        let mailbox = menus(App::Mail, &[]).into_iter().find(|menu| menu.key == "mailbox").expect("Mailbox");
        assert_eq!(mailbox.items[0].act.as_deref(), Some(act::GO_TO), "Mail's Mailbox menu, as docs/design/mac.md has it");
    }

    #[test]
    fn go_to_on_the_mac_offers_what_it_can_do_and_leaves_out_what_waits_for_a_window() {
        for served in [
            "place:all:inbox",
            "person:anna@example.org",
            "contact:u/1",
            "event:u/c/e",
            "cmd:calendar-window",
            "act:copy-address",
            "act:events-with",
            "act:join",
            "act:show-contact",
            "act:edit-contact",
            "act:add-contact",
            "act:new-event-with",
            "act:new-message",
            "cmd:new-message",
        ] {
            assert!(go_to_serves(served), "{served}");
        }
        for searching in ["search:", "cmd:search-messages", "cmd:search-field"] {
            assert!(go_to_serves(searching) && mail_go_to_serves(searching), "{searching}: Mail's search, from every window");
        }
        for waiting in ["cmd:archive", "cmd:new-viewer-window", "act:open-event", "move:folder:1", "calendar-hide:a/b"] {
            assert!(!go_to_serves(waiting), "{waiting}: its window is not built, or Go To does not know the selection");
        }
        // Over the Mail window Go To knows the list's selection: its commands, moves and labels, and the window's own.
        for over_mail in [
            "cmd:archive",
            "cmd:move-to",
            "cmd:label-as",
            "cmd:snooze",
            "cmd:reply",
            "cmd:new-viewer-window",
            "move:folder:1",
            "add:travel",
            "remove:travel",
        ] {
            assert!(mail_go_to_serves(over_mail), "{over_mail}");
        }
        assert!(go_to_serves("act:show-mail") && mail_go_to_serves("act:show-mail"), "a person's Show Mail: Mail's search for them");
        assert_eq!(go_to_serves("set:forget-go-to"), SERVED.contains(&"preferences"), "settings with the Settings window");
    }

    #[test]
    fn the_dock_offers_the_other_apps_and_each_account_to_sign_in_again() {
        let signed_out = [("u2".to_owned(), "Work".to_owned())];
        let dock = menus(App::Calendar, &signed_out).pop().expect("the Dock menu");
        assert_eq!(dock.key, "dock");
        let titles: Vec<&str> = dock.items.iter().filter(|item| !item.separator).map(|item| item.title.as_str()).collect();
        assert_eq!(titles, ["New Event", "Cera Mail", "Cera Contacts", "Work Must Sign In Again…", "Quit Cera"]);
        assert!(dock.items.iter().all(|item| item.key.is_none()), "a Dock menu draws no keys");
        let again = dock.items.iter().find(|item| item.act.as_deref() == Some(act::SIGN_IN_AGAIN)).expect("Sign In Again");
        assert_eq!(again.account.as_deref(), Some("u2"));
    }

    #[test]
    fn the_conversation_toolbar_has_three_groups_and_the_steps_stay_in_view() {
        for key in ["toolbar", "viewer-toolbar"] {
            let row = menus(App::Mail, &[]).into_iter().find(|row| row.key == key).expect("the toolbar");
            let groups = row.items.iter().filter(|item| item.separator).count() + 1;
            assert_eq!(groups, 3, "Apple's Toolbars page: three groups at most");
            let names: Vec<&str> = row.items.iter().filter_map(|item| item.command.as_deref()).collect();
            assert_eq!(names, ["reply", "reply-all", "forward", "archive", "trash", "spam", "move-to", "label-as", "snooze"]);
        }
        let view = menus(App::Mail, &[]).into_iter().find(|row| row.key == "view").expect("View");
        assert!(view.items.iter().any(|item| item.command.as_deref() == Some("next-message")), "the steps on their keys in View");
        assert!(!view.items.iter().any(|item| item.command.as_deref().is_some_and(|command| command.ends_with("person-pane"))), "no person pane on the Mac (D-0147)");
        let opposites = menus(App::Mail, &[]).into_iter().find(|row| row.key == "toolbar-opposites").expect("the opposites");
        let pairs: Vec<Option<&str>> = opposites.items.iter().map(|item| item.command.as_deref()).collect();
        assert_eq!(pairs, [Some("spam"), Some("not-spam")], "Move to Spam drawn as Not Spam in Spam");
        assert!(opposites.items.iter().all(|item| item.served));
    }

    #[test]
    fn customize_toolbar_offers_star_unread_print_and_the_steps_but_a_viewer_has_no_steps() {
        let names = |key: &str| -> Vec<Vec<String>> {
            let row = menus(App::Mail, &[]).into_iter().find(|row| row.key == key).expect("the offered row");
            row.items
                .split(|item| item.separator)
                .map(|group| group.iter().filter_map(|item| item.command.clone()).collect())
                .collect()
        };
        let offered = names("toolbar-offered");
        assert_eq!(offered.len(), 5);
        assert_eq!(offered[0], ["star", "unstar"]);
        assert_eq!(offered[1], ["mark-unread", "mark-read"]);
        assert_eq!(offered[2], ["print"]);
        assert_eq!(offered[3], ["previous-message"]);
        assert_eq!(offered[4], ["next-message"]);
        let viewer = names("viewer-toolbar-offered");
        assert_eq!(viewer.len(), 3, "a viewer has no list to step in");
        // Nothing offered is in the default, and every offered command is a real one with a title.
        let default = names("toolbar").concat();
        for command in offered.concat() {
            assert!(!default.contains(&command));
            assert!(crate::commands::definition(&command).is_some(), "{command}");
        }
    }
}
