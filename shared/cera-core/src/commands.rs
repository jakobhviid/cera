//! The commands (ARCHITECTURE.md, "Commands, Go To and typed times"): one table both apps read, each command's ID,
//! title, the words people type for it, its keys on GNOME and on the Mac (`docs/shortcuts.md`), whether it asks
//! first, and when it applies, as a test over [`Context`]. Go To lists what applies; GNOME's accelerators come from
//! the table, so a key and its command never drift apart. Vox Nubis's table, in Cera's terms.
//!
//! [`rows`] is what Go To shows of it (DESIGN.md, "What Go To is for, and its rules"): only what applies (rule 10), a
//! verb with an opposite as the way or ways that apply with how many rows each changes (rule 5), and a key only on the
//! row the key does (rule 2).

use quickpick::{Command, Entry, Kind, Registry};

use crate::goto::{Held, Row, RowKind, Way, toggled};
use crate::places::Kind as PlaceKind;
use crate::views::shape::{Shape, Sort};

/// Which app the table is read for: keys and a few titles differ.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Linux,
    Mac,
}

/// What "applies when" is decided over: the window fills it in when Go To opens.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Context {
    /// How many rows are selected in the list.
    pub selected: usize,
    /// How many of them are unread, and how many starred.
    pub unread: usize,
    pub starred: usize,
    /// What the list shows: a place's kind, or none for search results.
    pub place: Option<PlaceKind>,
    /// The list shows search results.
    pub searching: bool,
    /// The list's filter and order.
    pub shape: Shape,
    /// A filter hides rows (one account's alone too), or the order is not the default.
    pub shaped: bool,
    /// Something can be undone.
    pub can_undo: bool,
    /// How many unread messages the place listed holds, as its sidebar row counts them.
    pub unread_here: usize,
    /// A conversation is shown in the reading pane, including one opened from search results.
    pub conversation: bool,
    /// The window is in the dark style, where a message can be shown with a light or a dark background.
    pub dark: bool,
    /// Every row selected is a conversation (Proton's conversation mode): only conversations can be snoozed.
    pub threads: bool,
    /// The message shown offers Unsubscribe (its list has a link the SDK can ask), as its notice found.
    pub unsubscribable: bool,
    /// The window is a viewer: one message in a window of its own, with no list, so Go To there offers only what can
    /// be done to that message ([`VIEWER_COMMANDS`]).
    pub viewer: bool,
    /// The folders sidebar shows (it is hidden and shown with F9, and kept per window).
    pub sidebar: bool,
    /// The person pane beside the conversation (`person_pane`): none where it has no place (no message shown, a window
    /// too narrow for four panes, a viewer), else whether it shows.
    pub person_pane: Option<bool>,
    /// How many Favorites the sidebar lists now, of which the first nine are on keys (`favorites`).
    pub favorites: usize,
    /// The message a reply to the one row selected answers has no one on it but its sender and the account's own
    /// addresses (`mail::has_others_to_reply_to`): Reply All is left out, as a message's own Reply All is dimmed with
    /// "No one else to reply to". The Mac's Go To reads it from the store; GNOME's window leaves it false.
    pub no_one_else: bool,
}

impl Context {
    /// How many rows selected are starred.
    fn stars(&self) -> Held {
        Held { have: self.starred, of: self.selected }
    }

    /// How many rows selected are read.
    fn reads(&self) -> Held {
        Held { have: self.selected - self.unread.min(self.selected), of: self.selected }
    }
}

/// One of a verb's two ways (Star and Unstar): how many rows selected have it, and the second line for how many a way
/// changes.
#[derive(Clone, Copy)]
pub struct Pair {
    pub way: Way,
    pub held: fn(&Context) -> Held,
    pub changes: fn(usize) -> String,
}

/// Where a command is offered outside Go To. A key counts only beside a visible place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandPlace {
    HeaderBar,
    Menu,
    ContextMenu,
    Key,
    Toast,
}

use CommandPlace::{ContextMenu, HeaderBar, Key, Menu, Toast};

/// A command as the table has it.
pub struct Definition {
    /// The ID's name: `cmd:<name>`.
    pub name: &'static str,
    pub title: &'static str,
    /// A few words people type for it, separated by commas; empty for none.
    pub aliases: &'static str,
    /// Its keys on GNOME, as GTK accelerators, the first the one shown.
    pub linux: &'static [&'static str],
    /// Its key on the Mac, as its menus draw it.
    pub mac: Option<&'static str>,
    /// Asks first: never shown before anything is typed.
    pub destructive: bool,
    pub applies: fn(&Context) -> bool,
    /// One way of a verb with an opposite, whose key turns it both ways (rule 5).
    pub pair: Option<Pair>,
    /// Enter opens a list in Go To's place, marked "›" (Move to…, Label As…).
    pub opens: bool,
    /// Its header bar, menu, context menu, toast and key places outside Go To.
    pub places: &'static [CommandPlace],
}

impl Definition {
    pub fn id(&self) -> String {
        format!("cmd:{}", self.name)
    }

    /// Its keys on GNOME for the keyboard's layout (`keymap`): the table's, or the layout's map's; the first is shown.
    pub fn linux_keys(&self) -> &'static [&'static str] {
        self.linux_keys_for(crate::keymap::current())
    }

    /// Its keys on GNOME for `layout`.
    pub fn linux_keys_for(&self, layout: crate::keymap::Layout) -> &'static [&'static str] {
        crate::keymap::linux_for(layout, crate::keymap::Table::Mail, self.name, self.linux)
    }

    /// Its key on `platform`, the one shown.
    pub fn key(&self, platform: Platform) -> Option<String> {
        match platform {
            Platform::Linux => self.linux_keys().first().map(|key| (*key).to_owned()),
            Platform::Mac => self.mac.map(str::to_owned),
        }
    }

    fn alias_list(&self) -> impl Iterator<Item = &'static str> {
        self.aliases.split(',').map(str::trim).filter(|alias| !alias.is_empty())
    }

    /// Its entry in the table's registry, for the alias rules.
    pub fn entry(&self, platform: Platform) -> Entry {
        Entry::new(self.id(), Kind::Command, self.title)
            .aliases(self.alias_list())
            .shortcut(self.key(platform))
            .destructive(self.destructive)
    }

    /// Its row in Go To as `context` stands: for one way of a pair, how many rows it changes, and its key only where
    /// the key does this way.
    pub fn row(&self, platform: Platform, context: &Context) -> Row {
        let (key, detail) = match self.pair {
            Some(pair) => {
                let held = (pair.held)(context);
                let changed = match pair.way {
                    Way::Add => held.of - held.have.min(held.of),
                    Way::Remove => held.have,
                };
                let key = (toggled(held) == pair.way).then(|| self.key(platform)).flatten();
                (key, (held.of > 1).then(|| (pair.changes)(changed)))
            }
            None => (self.key(platform), None),
        };
        let row = Row::new(self.id(), RowKind::Command, self.title)
            .aliases(self.alias_list())
            .key(key)
            .detail(detail)
            .destructive(self.destructive);
        if self.opens { row.opens() } else { row }
    }
}

/// The commands a viewer window has (DESIGN.md, "Viewer windows"): what is done to the one message it shows, and the
/// message tools. What needs a list (the steps between messages, the filter and the order, Mark All as Read, the empty
/// buttons), another window or another place (Go to Calendar, New Folder…, Preferences…) is not there.
pub const VIEWER_COMMANDS: &[&str] = &[
    "archive", "trash", "spam", "not-spam", "snooze", "unsnooze", "report-phishing", "block-sender", "unsubscribe", "move-to", "label-as",
    "mark-read", "mark-unread", "star", "unstar", "delete-forever", "reply", "reply-all", "forward", "forward-as-attachment",
    "new-event-from-message", "undo", "zoom-in", "zoom-out", "zoom-reset", "show-headers", "show-original", "save-as-file", "print",
    "light-or-dark", "new-message", "search-messages", "search-field",
];

/// Whether the command `name` is a viewer's.
pub fn in_viewer(name: &str) -> bool {
    VIEWER_COMMANDS.contains(&name)
}

/// Go To's command rows for `platform` as `context` stands, in the table's order: only those that apply (in a viewer,
/// only the viewer's).
pub fn rows(platform: Platform, context: &Context) -> Vec<Row> {
    COMMANDS
        .iter()
        .filter(|definition| (!context.viewer || in_viewer(definition.name)) && (definition.applies)(context))
        .map(|definition| definition.row(platform, context))
        .collect()
}

fn some(context: &Context) -> bool {
    context.selected > 0
}

fn always(_: &Context) -> bool {
    true
}

fn conversation(context: &Context) -> bool {
    context.conversation
}

/// One conversation or message selected that one can answer: not a draft's or a scheduled message's.
fn answerable(context: &Context) -> bool {
    context.selected == 1 && !in_place(context, &[PlaceKind::Drafts, PlaceKind::Scheduled])
}

/// Reply All: [`answerable`], with someone else on the message to answer.
fn answerable_to_all(context: &Context) -> bool {
    answerable(context) && !context.no_one_else
}

/// The places Delete Forever… is offered in, as Proton's web app offers its Delete.
pub const DELETES_FOREVER: [PlaceKind; 4] = [PlaceKind::Trash, PlaceKind::Spam, PlaceKind::Drafts, PlaceKind::Sent];

fn in_place(context: &Context, kinds: &[PlaceKind]) -> bool {
    context.place.is_some_and(|kind| kinds.contains(&kind))
}

/// One conversation or message selected that was received (not a draft, a scheduled message, one sent or on its way):
/// the ones that have a sender to block or report.
fn received(context: &Context) -> bool {
    context.selected == 1 && !in_place(context, &[PlaceKind::Drafts, PlaceKind::Scheduled, PlaceKind::Sent, PlaceKind::Outbox])
}

/// Conversations that Proton's snooze takes: listed in the Inbox or the Snoozed place, as the SDK's `is_snooze_location`.
pub fn snoozable(context: &Context) -> bool {
    some(context) && context.threads && in_place(context, &[PlaceKind::Inbox, PlaceKind::Snoozed])
}

fn listing(context: &Context) -> bool {
    !context.searching
}

const fn command(name: &'static str, title: &'static str, applies: fn(&Context) -> bool) -> Definition {
    Definition {
        name,
        title,
        aliases: "",
        linux: &[],
        mac: None,
        destructive: false,
        applies,
        pair: None,
        opens: false,
        places: &[],
    }
}

const fn pair(way: Way, held: fn(&Context) -> Held, changes: fn(usize) -> String) -> Option<Pair> {
    Some(Pair { way, held, changes })
}

/// Every command, in the order `>` lists them before any is used and Go To breaks its ties by: a message's first, in
/// the one order of its menus (`one_list::MESSAGE_ACTIONS`: the frequent first, the destructive last), then the rest.
pub const COMMANDS: &[Definition] = &[
    Definition {
        aliases: "own window, separate window, viewer",
        linux: &["<Control>o"],
        mac: Some("⌘O"),
        places: &[Menu, ContextMenu, Key],
        ..command("open-in-window", "Open in New Window", answerable)
    },
    Definition {
        aliases: "answer, respond",
        linux: &["<Control>r"],
        mac: Some("⌘R"),
        places: &[HeaderBar, Menu, ContextMenu, Key],
        ..command("reply", "Reply", answerable)
    },
    Definition {
        aliases: "answer all, respond all",
        linux: &["<Control><Shift>r"],
        mac: Some("⇧⌘R"),
        places: &[HeaderBar, Menu, ContextMenu, Key],
        ..command("reply-all", "Reply All", answerable_to_all)
    },
    Definition {
        aliases: "fwd, send on",
        linux: &["<Control><Shift>f"],
        mac: Some("⇧⌘F"),
        places: &[HeaderBar, Menu, ContextMenu, Key],
        ..command("forward", "Forward", answerable)
    },
    Definition {
        aliases: "eml, whole message",
        places: &[HeaderBar, Menu, ContextMenu],
        ..command("forward-as-attachment", "Forward as Attachment", answerable)
    },
    Definition {
        aliases: "seen",
        linux: &["<Control>u"],
        mac: Some("⇧⌘U"),
        pair: pair(Way::Add, Context::reads, |count| format!("marks {count} read")),
        places: &[Menu, ContextMenu, Key],
        ..command("mark-read", "Mark as Read", |context| some(context) && context.unread > 0)
    },
    Definition {
        aliases: "unseen",
        linux: &["<Control>u"],
        mac: Some("⇧⌘U"),
        pair: pair(Way::Remove, Context::reads, |count| format!("marks {count} unread")),
        places: &[Menu, ContextMenu, Key],
        ..command("mark-unread", "Mark as Unread", |context| some(context) && context.unread < context.selected)
    },
    Definition {
        aliases: "flag, favourite, favorite",
        linux: &["<Control>d"],
        mac: Some("⇧⌘L"),
        pair: pair(Way::Add, Context::stars, |count| format!("stars {count}")),
        places: &[Menu, ContextMenu, Key],
        ..command("star", "Star", |context| some(context) && context.starred < context.selected)
    },
    Definition {
        aliases: "unflag",
        linux: &["<Control>d"],
        mac: Some("⇧⌘L"),
        pair: pair(Way::Remove, Context::stars, |count| format!("unstars {count}")),
        places: &[Menu, ContextMenu, Key],
        ..command("unstar", "Unstar", |context| some(context) && context.starred > 0)
    },
    Definition {
        aliases: "file, folder",
        linux: &["<Control><Shift>m"],
        mac: Some("⇧⌘M"),
        opens: true,
        places: &[HeaderBar, Menu, ContextMenu, Key],
        ..command("move-to", "Move to…", some)
    },
    Definition {
        aliases: "tag",
        linux: &["<Control>b"],
        mac: Some("⌃⌘L"),
        opens: true,
        places: &[HeaderBar, Menu, ContextMenu, Key],
        ..command("label-as", "Label As…", some)
    },
    Definition {
        aliases: "later, postpone, remind me",
        linux: &["<Control>h"],
        mac: Some("⌃⌘H"),
        opens: true,
        places: &[HeaderBar, Menu, ContextMenu, Key],
        ..command("snooze", "Snooze…", snoozable)
    },
    Definition {
        aliases: "wake, back to inbox",
        places: &[Menu, ContextMenu],
        ..command("unsnooze", "Unsnooze", |context| snoozable(context) && in_place(context, &[PlaceKind::Snoozed]))
    },
    Definition {
        aliases: "event, meeting, calendar",
        opens: false,
        places: &[Menu],
        ..command("new-event-from-message", "New Event from Message…", answerable)
    },
    Definition {
        aliases: "all headers, raw headers",
        linux: &["<Control><Shift>h"],
        mac: Some("⇧⌘H"),
        places: &[Menu, Key],
        ..command("show-headers", "Show Headers", conversation)
    },
    Definition {
        aliases: "source, raw, raw source",
        linux: &["<Control><Alt>u"],
        mac: Some("⌥⌘U"),
        places: &[Menu, Key],
        ..command("show-original", "Show Original", conversation)
    },
    Definition {
        aliases: "export, download",
        linux: &["<Control><Shift>s"],
        mac: Some("⇧⌘S"),
        places: &[Menu, Key],
        ..command("save-as-file", "Save as File…", conversation)
    },
    Definition {
        aliases: "printer, paper",
        linux: &["<Control>p"],
        mac: Some("⌘P"),
        places: &[Menu, Key],
        ..command("print", "Print…", conversation)
    },
    Definition {
        aliases: "sun, moon, invert",
        linux: &["<Control><Alt>l"],
        mac: Some("⌥⌘L"),
        places: &[HeaderBar, Menu, Key],
        ..command("light-or-dark", "Light or Dark Message", |context| context.conversation && context.dark)
    },
    Definition {
        aliases: "junk",
        linux: &["<Control>j"],
        mac: Some("⇧⌘J"),
        places: &[Menu, ContextMenu, Key],
        ..command("spam", "Move to Spam", |context| some(context) && !in_place(context, &[PlaceKind::Spam]))
    },
    Definition {
        aliases: "not junk, ham",
        linux: &["<Control>j"],
        mac: Some("⇧⌘J"),
        places: &[Menu, ContextMenu, Key],
        ..command("not-spam", "Not Spam", |context| some(context) && in_place(context, &[PlaceKind::Spam]))
    },
    Definition {
        aliases: "block, ban, never again",
        destructive: true,
        places: &[Menu, ContextMenu],
        ..command("block-sender", "Block Sender…", received)
    },
    Definition {
        aliases: "scam, fraud, report",
        destructive: true,
        places: &[Menu, ContextMenu],
        ..command("report-phishing", "Report Phishing…", received)
    },
    Definition {
        aliases: "leave list, newsletter, mailing list",
        places: &[Menu],
        ..command("unsubscribe", "Unsubscribe", |context| received(context) && context.unsubscribable)
    },
    Definition {
        aliases: "put away, done",
        linux: &["<Control>e"],
        mac: Some("⌃⌘A"),
        places: &[HeaderBar, ContextMenu, Key],
        ..command("archive", "Archive", |context| some(context) && !in_place(context, &[PlaceKind::Archive]))
    },
    Definition {
        aliases: "delete, bin",
        linux: &["Delete", "BackSpace"],
        mac: Some("⌫"),
        places: &[HeaderBar, ContextMenu, Key],
        ..command("trash", "Move to Trash", |context| some(context) && !in_place(context, &[PlaceKind::Trash]))
    },
    Definition {
        aliases: "erase, destroy",
        linux: &["<Shift>Delete"],
        mac: Some("⌥⌘⌫"),
        destructive: true,
        places: &[Menu, ContextMenu, Key],
        ..command("delete-forever", "Delete Forever…", |context| {
            // Where Proton's web app offers its Delete: Trash and Spam, and Drafts and Sent (`useLabelActions`).
            some(context) && in_place(context, &DELETES_FOREVER)
        })
    },
    Definition {
        aliases: "second window, another window, new mail window",
        linux: &["<Control><Alt>n"],
        mac: Some("⌥⌘N"),
        places: &[Menu, Key],
        ..command("new-viewer-window", "New Viewer Window", |context| !context.viewer)
    },
    Definition {
        linux: &["<Control>z"],
        mac: Some("⌘Z"),
        places: &[Toast, Key],
        ..command("undo", "Undo", |context| context.can_undo)
    },
    Definition {
        linux: &["<Alt>Down"],
        mac: Some("⌃⌘↓"),
        places: &[HeaderBar, Key],
        ..command("next-message", "Next Message", always)
    },
    Definition {
        linux: &["<Alt>Up"],
        mac: Some("⌃⌘↑"),
        places: &[HeaderBar, Key],
        ..command("previous-message", "Previous Message", always)
    },
    Definition {
        linux: &["<Alt><Shift>Down"],
        mac: Some("⌥⌘↓"),
        places: &[Menu, Key],
        ..command("next-unread", "Next Unread Message", always)
    },
    Definition {
        linux: &["<Alt><Shift>Up"],
        mac: Some("⌥⌘↑"),
        places: &[Menu, Key],
        ..command("previous-unread", "Previous Unread Message", always)
    },
    Definition {
        linux: &["<Control>plus", "<Control>equal"],
        mac: Some("⌘+"),
        places: &[Menu, Key],
        ..command("zoom-in", "Zoom In", conversation)
    },
    Definition {
        linux: &["<Control>minus"],
        mac: Some("⌘−"),
        places: &[Menu, Key],
        ..command("zoom-out", "Zoom Out", conversation)
    },
    Definition {
        linux: &["<Control>0"],
        mac: Some("⌘0"),
        places: &[Menu, Key],
        ..command("zoom-reset", "Actual Size", conversation)
    },
    Definition {
        aliases: "find",
        linux: &["<Control><Shift>k"],
        mac: Some("⇧⌘K"),
        places: &[HeaderBar, Key],
        ..command("search-messages", "Search Messages", always)
    },
    Definition {
        aliases: "search box",
        linux: &["<Control><Alt>f"],
        mac: Some("⌥⌘F"),
        places: &[HeaderBar, Key],
        ..command("search-field", "Go to the Search Field", always)
    },
    Definition {
        linux: &["<Control>l"],
        mac: Some("⌘L"),
        places: &[HeaderBar, Key],
        ..command("filter", "Filter and Sort…", listing)
    },
    Definition {
        aliases: "mailboxes, folders, places",
        linux: &["F9"],
        mac: Some("⌃⌘S"),
        places: &[HeaderBar, Key],
        ..command("hide-sidebar", "Hide Sidebar", |context| context.sidebar)
    },
    Definition {
        aliases: "show mailboxes, show folders",
        linux: &["F9"],
        mac: Some("⌃⌘S"),
        places: &[HeaderBar, Key],
        ..command("show-sidebar", "Show Sidebar", |context| !context.sidebar)
    },
    Definition {
        aliases: "hide inspector, hide sender, hide person",
        linux: &["<Control><Alt>i"],
        mac: Some("⌥⌘I"),
        places: &[Menu, Key],
        ..command("hide-person-pane", "Hide Person Pane", |context| context.person_pane == Some(true))
    },
    Definition {
        aliases: "inspector, sender, person",
        linux: &["<Control><Alt>i"],
        mac: Some("⌥⌘I"),
        places: &[Menu, Key],
        ..command("show-person-pane", "Show Person Pane", |context| context.person_pane == Some(false))
    },
    Definition {
        places: &[Menu],
        ..command("show-unread", "Show Unread Only", |context| listing(context) && !context.shape.unread)
    },
    Definition {
        places: &[Menu],
        ..command("show-starred", "Show Starred Only", |context| listing(context) && !context.shape.starred)
    },
    Definition {
        places: &[Menu],
        ..command("show-attachments", "Show Only With Attachments", |context| {
            listing(context) && !context.shape.attachments
        })
    },
    Definition {
        aliases: "to me, mine, addressed",
        places: &[Menu],
        ..command("show-to-me", "Show Only Mail to Me", |context| listing(context) && !context.shape.to_me)
    },
    Definition {
        aliases: "reset",
        places: &[Menu],
        ..command("clear-filter", "Show All Messages", |context| context.shaped)
    },
    Definition {
        places: &[Menu],
        ..command("sort-date", "Sort by Date", |context| listing(context) && context.shape.sort != Sort::Date)
    },
    Definition {
        aliases: "from",
        places: &[Menu],
        ..command("sort-sender", "Sort by Sender", |context| listing(context) && context.shape.sort != Sort::Sender)
    },
    Definition {
        places: &[Menu],
        ..command("sort-subject", "Sort by Subject", |context| listing(context) && context.shape.sort != Sort::Subject)
    },
    Definition {
        places: &[Menu],
        ..command("sort-size", "Sort by Size", |context| listing(context) && context.shape.sort != Sort::Size)
    },
    Definition {
        places: &[Menu],
        ..command("sort-unread", "Sort Unread First", |context| {
            listing(context) && context.shape.sort != Sort::UnreadFirst
        })
    },
    Definition {
        aliases: "favorite 1, favourite 1, pinned 1",
        linux: &["<Control>1"],
        mac: Some("⌘1"),
        places: &[Menu, Key],
        ..command("go-to-favorite-1", "Go to Favorite 1", |context| context.favorites >= 1)
    },
    Definition {
        aliases: "favorite 2, favourite 2, pinned 2",
        linux: &["<Control>2"],
        mac: Some("⌘2"),
        places: &[Menu, Key],
        ..command("go-to-favorite-2", "Go to Favorite 2", |context| context.favorites >= 2)
    },
    Definition {
        aliases: "favorite 3, favourite 3, pinned 3",
        linux: &["<Control>3"],
        mac: Some("⌘3"),
        places: &[Menu, Key],
        ..command("go-to-favorite-3", "Go to Favorite 3", |context| context.favorites >= 3)
    },
    Definition {
        aliases: "favorite 4, favourite 4, pinned 4",
        linux: &["<Control>4"],
        mac: Some("⌘4"),
        places: &[Menu, Key],
        ..command("go-to-favorite-4", "Go to Favorite 4", |context| context.favorites >= 4)
    },
    Definition {
        aliases: "favorite 5, favourite 5, pinned 5",
        linux: &["<Control>5"],
        mac: Some("⌘5"),
        places: &[Menu, Key],
        ..command("go-to-favorite-5", "Go to Favorite 5", |context| context.favorites >= 5)
    },
    Definition {
        aliases: "favorite 6, favourite 6, pinned 6",
        linux: &["<Control>6"],
        mac: Some("⌘6"),
        places: &[Menu, Key],
        ..command("go-to-favorite-6", "Go to Favorite 6", |context| context.favorites >= 6)
    },
    Definition {
        aliases: "favorite 7, favourite 7, pinned 7",
        linux: &["<Control>7"],
        mac: Some("⌘7"),
        places: &[Menu, Key],
        ..command("go-to-favorite-7", "Go to Favorite 7", |context| context.favorites >= 7)
    },
    Definition {
        aliases: "favorite 8, favourite 8, pinned 8",
        linux: &["<Control>8"],
        mac: Some("⌘8"),
        places: &[Menu, Key],
        ..command("go-to-favorite-8", "Go to Favorite 8", |context| context.favorites >= 8)
    },
    Definition {
        aliases: "favorite 9, favourite 9, pinned 9",
        linux: &["<Control>9"],
        mac: Some("⌘9"),
        places: &[Menu, Key],
        ..command("go-to-favorite-9", "Go to Favorite 9", |context| context.favorites >= 9)
    },
    Definition {
        aliases: "move to favourite 1, move to pinned 1, file in favorite 1",
        mac: Some("⌃⌘1"),
        places: &[Menu, Key],
        ..command("move-to-favorite-1", "Move to Favorite 1", |context| some(context) && context.favorites >= 1)
    },
    Definition {
        aliases: "move to favourite 2, move to pinned 2, file in favorite 2",
        mac: Some("⌃⌘2"),
        places: &[Menu, Key],
        ..command("move-to-favorite-2", "Move to Favorite 2", |context| some(context) && context.favorites >= 2)
    },
    Definition {
        aliases: "move to favourite 3, move to pinned 3, file in favorite 3",
        mac: Some("⌃⌘3"),
        places: &[Menu, Key],
        ..command("move-to-favorite-3", "Move to Favorite 3", |context| some(context) && context.favorites >= 3)
    },
    Definition {
        aliases: "move to favourite 4, move to pinned 4, file in favorite 4",
        mac: Some("⌃⌘4"),
        places: &[Menu, Key],
        ..command("move-to-favorite-4", "Move to Favorite 4", |context| some(context) && context.favorites >= 4)
    },
    Definition {
        aliases: "move to favourite 5, move to pinned 5, file in favorite 5",
        mac: Some("⌃⌘5"),
        places: &[Menu, Key],
        ..command("move-to-favorite-5", "Move to Favorite 5", |context| some(context) && context.favorites >= 5)
    },
    Definition {
        aliases: "move to favourite 6, move to pinned 6, file in favorite 6",
        mac: Some("⌃⌘6"),
        places: &[Menu, Key],
        ..command("move-to-favorite-6", "Move to Favorite 6", |context| some(context) && context.favorites >= 6)
    },
    Definition {
        aliases: "move to favourite 7, move to pinned 7, file in favorite 7",
        mac: Some("⌃⌘7"),
        places: &[Menu, Key],
        ..command("move-to-favorite-7", "Move to Favorite 7", |context| some(context) && context.favorites >= 7)
    },
    Definition {
        aliases: "move to favourite 8, move to pinned 8, file in favorite 8",
        mac: Some("⌃⌘8"),
        places: &[Menu, Key],
        ..command("move-to-favorite-8", "Move to Favorite 8", |context| some(context) && context.favorites >= 8)
    },
    Definition {
        aliases: "move to favourite 9, move to pinned 9, file in favorite 9",
        mac: Some("⌃⌘9"),
        places: &[Menu, Key],
        ..command("move-to-favorite-9", "Move to Favorite 9", |context| some(context) && context.favorites >= 9)
    },
    Definition {
        aliases: "read all, seen all, clear unread",
        linux: &["<Control><Alt><Shift>c"],
        mac: Some("⌥⇧⌘C"),
        places: &[ContextMenu, Key],
        ..command("mark-all-read", "Mark All as Read", |context| listing(context) && context.place.is_some() && context.unread_here > 0)
    },
    Definition {
        aliases: "erase junk, clear spam",
        linux: &["<Control><Alt>j"],
        mac: Some("⌥⌘J"),
        destructive: true,
        places: &[ContextMenu, Key],
        ..command("empty-spam", "Empty Spam…", |context| listing(context) && in_place(context, &[PlaceKind::Spam]))
    },
    Definition {
        aliases: "empty bin, clear trash",
        destructive: true,
        places: &[ContextMenu],
        ..command("empty-trash", "Empty Trash…", |context| listing(context) && in_place(context, &[PlaceKind::Trash]))
    },
    Definition {
        aliases: "make folder, create folder",
        linux: &["<Control><Shift>n"],
        places: &[ContextMenu, Key],
        ..command("new-folder", "New Folder…", always)
    },
    Definition {
        aliases: "make label, create label",
        places: &[ContextMenu],
        ..command("new-label", "New Label…", always)
    },
    Definition {
        aliases: "compose, write, email",
        linux: &["<Control>n"],
        mac: Some("⌘N"),
        places: &[HeaderBar, Menu, Key],
        ..command("new-message", "New Message", always)
    },
    Definition {
        aliases: "events, agenda, week",
        linux: &["<Control><Alt>2"],
        mac: Some("⌥⌘2"),
        places: &[Menu, Key],
        ..command("calendar-window", "Go to Calendar", always)
    },
    Definition {
        aliases: "people, address book, contacts",
        linux: &["<Control><Alt>3"],
        mac: Some("⌥⌘3"),
        places: &[Menu, Key],
        ..command("contacts-window", "Go to Contacts", always)
    },
    Definition {
        aliases: "reload, sync, fetch or check for new mail",
        linux: &["<Control><Alt>r"],
        mac: Some("⌥⌘R"),
        places: &[Menu, Key],
        ..command("refresh", "Refresh", always)
    },
    Definition {
        aliases: "sign in, login",
        places: &[Menu],
        ..command("add-account", "Add Account…", always)
    },
    Definition {
        aliases: "settings, options",
        linux: &["<Control>comma"],
        mac: Some("⌘,"),
        places: &[Menu, Key],
        ..command("preferences", "Preferences…", always)
    },
    Definition {
        places: &[Menu],
        ..command("about", "About Cera", always)
    },
];

/// The definition named `name`.
pub fn definition(name: &str) -> Option<&'static Definition> {
    COMMANDS.iter().find(|definition| definition.name == name)
}

/// The table as the engine's registry, for its alias rules ([`Registry::check`]); Go To shows [`rows`].
pub fn registry(platform: Platform) -> Registry<Context> {
    Registry::new(
        COMMANDS
            .iter()
            .map(|definition| Command { entry: definition.entry(platform), applies: definition.applies, exclusive: None })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Commands with no place outside Go To yet, each to leave this list when it gets one (ROADMAP.md, "Next": every
    /// command has a place outside Go To). Empty now that the conversation has the four steps' visible places.
    const KNOWN_GAPS: &[&str] = &[];

    fn shown(context: &Context) -> Vec<Row> {
        rows(Platform::Linux, context)
    }

    fn titles(context: &Context) -> Vec<String> {
        shown(context).into_iter().map(|row| row.title).collect()
    }

    fn row<'a>(rows: &'a [Row], title: &str) -> Option<&'a Row> {
        rows.iter().find(|row| row.title == title)
    }

    fn inbox(selected: usize, unread: usize, starred: usize) -> Context {
        Context { selected, unread, starred, place: Some(PlaceKind::Inbox), ..Context::default() }
    }

    #[test]
    fn commands_apply_as_the_selection_stands() {
        let nothing = titles(&inbox(0, 0, 0));
        for title in ["Archive", "Move to…", "Label As…", "Star", "Unstar", "Mark as Read", "Mark as Unread", "Undo"] {
            assert!(!nothing.contains(&title.to_owned()), "{title} with nothing selected or done");
        }
        assert!(nothing.contains(&"Next Message".to_owned()));

        let offered = titles(&Context { can_undo: true, ..inbox(2, 1, 0) });
        for title in ["Archive", "Move to Trash", "Move to Spam", "Mark as Read", "Mark as Unread", "Star", "Move to…", "Label As…", "Undo"] {
            assert!(offered.contains(&title.to_owned()), "{title}");
        }
        for title in ["Unstar", "Not Spam", "Delete Forever…", "Show All Messages", "Sort by Date"] {
            assert!(!offered.contains(&title.to_owned()), "{title} would do nothing here");
        }

        let in_spam = titles(&Context { selected: 1, starred: 1, place: Some(PlaceKind::Spam), ..Context::default() });
        for title in ["Not Spam", "Mark as Unread", "Unstar", "Delete Forever…"] {
            assert!(in_spam.contains(&title.to_owned()), "{title}");
        }
        assert!(!in_spam.contains(&"Move to Spam".to_owned()));
        for place in [PlaceKind::Drafts, PlaceKind::Sent] {
            let there = titles(&Context { selected: 1, place: Some(place), ..Context::default() });
            assert!(there.contains(&"Delete Forever…".to_owned()), "Delete Forever… in {place:?}, as Proton's web app offers it");
            assert!(there.contains(&"Move to Trash".to_owned()), "and Move to Trash beside it in {place:?}");
        }

        let sorted = titles(&Context { shape: Shape { unread: true, sort: Sort::Sender, ..Shape::default() }, shaped: true, ..inbox(0, 0, 0) });
        assert!(sorted.contains(&"Sort by Date".to_owned()) && !sorted.contains(&"Sort by Sender".to_owned()));
        assert!(!sorted.contains(&"Show Unread Only".to_owned()) && sorted.contains(&"Show All Messages".to_owned()));
    }

    /// Reply All is left out where the message answered has no one else on it, never offered to be refused; Reply and
    /// Forward stay.
    #[test]
    fn reply_all_is_left_out_with_no_one_else_to_reply_to() {
        let offered = titles(&inbox(1, 0, 0));
        assert!(offered.contains(&"Reply All".to_owned()), "{offered:?}");
        let alone = titles(&Context { no_one_else: true, ..inbox(1, 0, 0) });
        assert!(!alone.contains(&"Reply All".to_owned()), "{alone:?}");
        for title in ["Reply", "Forward", "Forward as Attachment"] {
            assert!(alone.contains(&title.to_owned()), "{title}: {alone:?}");
        }
    }

    /// A viewer's Go To lists what is done to its message and what the message offers, in the places the message is
    /// in, and nothing that needs a list or another window.
    #[test]
    fn a_viewer_offers_only_what_its_one_message_allows() {
        let viewer = Context { viewer: true, conversation: true, threads: true, can_undo: true, ..inbox(1, 1, 0) };
        let offered = titles(&viewer);
        for title in ["Archive", "Move to Trash", "Move to…", "Label As…", "Mark as Read", "Star", "Reply", "Print…", "Undo", "Snooze…"] {
            assert!(offered.contains(&title.to_owned()), "{title}");
        }
        for title in ["Next Message", "Previous Unread Message", "Filter and Sort…", "Show Unread Only", "Go to Calendar", "New Folder…", "Preferences…", "Open in New Window", "Mark All as Read"] {
            assert!(!offered.contains(&title.to_owned()), "{title} is not a viewer's");
        }
        for name in VIEWER_COMMANDS {
            assert!(definition(name).is_some(), "{name} is a command");
        }
        assert!(titles(&Context { viewer: false, ..viewer }).contains(&"Next Message".to_owned()), "the Mail window still has them");
    }

    /// Rule 5 for each verb with an opposite: none, some and all; rule 2 for its key.
    #[test]
    fn a_verb_with_an_opposite_shows_its_ways_with_counts_and_the_key_on_the_one_it_does() {
        let pairs = [("Star", "Unstar", "<Control>d"), ("Mark as Read", "Mark as Unread", "<Control>u")];
        for (add, remove, key) in pairs {
            let held = |have: usize| if add == "Star" { inbox(5, 0, have) } else { inbox(5, 5 - have, 0) };
            let none = shown(&held(0));
            let all = shown(&held(5));
            let some = shown(&held(2));
            assert!(row(&none, add).is_some() && row(&none, remove).is_none(), "{add}: none has it");
            assert!(row(&all, add).is_none() && row(&all, remove).is_some(), "{remove}: all have it");
            let (adding, removing) = (row(&some, add).expect(add), row(&some, remove).expect(remove));
            let at = |title: &str| some.iter().position(|row| row.title == title);
            assert!(at(add) < at(remove), "adding first");
            assert_eq!(adding.key.as_deref(), Some(key), "{key} does {add} while any row lacks it");
            assert_eq!(removing.key, None, "{key} would not do {remove} here");
            assert_eq!(row(&all, remove).expect(remove).key.as_deref(), Some(key));
            assert!(adding.detail.as_deref().is_some_and(|detail| detail.contains('3')), "{:?}", adding.detail);
            assert!(removing.detail.as_deref().is_some_and(|detail| detail.contains('2')), "{:?}", removing.detail);
        }
        assert_eq!(row(&shown(&inbox(5, 0, 2)), "Star").and_then(|row| row.detail.as_deref()), Some("stars 3"));
        assert_eq!(row(&shown(&inbox(5, 3, 0)), "Mark as Unread").and_then(|row| row.detail.as_deref()), Some("marks 2 unread"));
        assert_eq!(row(&shown(&inbox(1, 1, 0)), "Mark as Read").and_then(|row| row.detail.clone()), None, "one row: no count");
    }

    #[test]
    fn no_two_commands_share_a_title_and_every_key_shows() {
        let mut names: Vec<&str> = COMMANDS.iter().map(|definition| definition.name).collect();
        let mut titles: Vec<&str> = COMMANDS.iter().map(|definition| definition.title).collect();
        names.sort_unstable();
        names.dedup();
        titles.sort_unstable();
        titles.dedup();
        assert_eq!(names.len(), COMMANDS.len());
        assert_eq!(titles.len(), COMMANDS.len(), "two commands of one title");
        // Every command with a key shows it in a context where it applies and the selection agrees.
        let contexts = [
            Context {
                can_undo: true,
                shaped: true,
                shape: Shape { sort: Sort::Size, ..Shape::default() },
                conversation: true,
                threads: true,
                unsubscribable: true,
                ..inbox(3, 3, 0)
            },
            Context { can_undo: true, conversation: true, dark: true, sidebar: true, person_pane: Some(true), ..inbox(3, 0, 3) },
            Context { place: Some(PlaceKind::Spam), unread_here: 5, conversation: true, favorites: 9, ..inbox(3, 3, 3) },
            Context { place: Some(PlaceKind::Trash), conversation: true, person_pane: Some(false), ..inbox(1, 0, 0) },
        ];
        for definition in COMMANDS.iter().filter(|definition| !definition.linux.is_empty()) {
            let shown_with_key = contexts.iter().any(|context| {
                rows(Platform::Linux, context).iter().any(|row| row.id == definition.id() && row.key.as_deref() == Some(definition.linux[0]))
            });
            assert!(shown_with_key, "{} shows its key", definition.name);
        }
        for context in &contexts {
            let rows = rows(Platform::Linux, context);
            let mut seen: Vec<&str> = rows.iter().map(|row| row.title.as_str()).collect();
            seen.sort_unstable();
            seen.dedup();
            assert_eq!(seen.len(), rows.len(), "one title once");
        }
        assert!(registry(Platform::Linux).check(&[]).is_empty(), "{:?}", registry(Platform::Linux).check(&[]));
        assert_eq!(definition("archive").expect("archive").key(Platform::Mac).as_deref(), Some("⌃⌘A"));
        assert!(definition("delete-forever").expect("delete").destructive);
    }

    /// New Event from Message… (DESIGN.md, "What Go To is for, and its rules", 4) shows with one conversation or
    /// message selected, received or sent, never for a draft or a scheduled message, and never with nothing selected.
    #[test]
    fn new_event_from_message_needs_one_message_shown() {
        let has = |context: &Context| titles(context).contains(&"New Event from Message…".to_owned());
        let shown = |place: PlaceKind, selected: usize| Context { place: Some(place), selected, ..Context::default() };
        assert!(has(&shown(PlaceKind::Inbox, 1)) && has(&shown(PlaceKind::Sent, 1)));
        assert!(!has(&shown(PlaceKind::Drafts, 1)) && !has(&shown(PlaceKind::Scheduled, 1)), "no event from a message not sent");
        assert!(!has(&shown(PlaceKind::Inbox, 2)), "one message, so its people are clear");
        assert!(!has(&shown(PlaceKind::Inbox, 0)), "nothing selected");
    }

    /// Snooze is for conversations in the Inbox or the Snoozed place (the SDK's snooze locations), Unsnooze only in the
    /// Snoozed place; Report Phishing and Block Sender for one received message; Unsubscribe where its list allows.
    #[test]
    fn the_sender_and_clock_commands_apply_where_proton_allows() {
        let has = |context: &Context, title: &str| titles(context).contains(&title.to_owned());
        let threads = |place: PlaceKind, selected: usize| Context { threads: true, place: Some(place), selected, ..Context::default() };
        assert!(has(&threads(PlaceKind::Inbox, 2), "Snooze…") && !has(&threads(PlaceKind::Inbox, 2), "Unsnooze"));
        assert!(has(&threads(PlaceKind::Snoozed, 1), "Snooze…") && has(&threads(PlaceKind::Snoozed, 1), "Unsnooze"));
        assert!(!has(&threads(PlaceKind::Archive, 1), "Snooze…"), "the SDK snoozes from the Inbox and Snoozed only");
        assert!(!has(&threads(PlaceKind::Inbox, 0), "Snooze…"), "nothing selected");
        let messages = Context { threads: false, ..threads(PlaceKind::Inbox, 1) };
        assert!(!has(&messages, "Snooze…"), "the SDK snoozes conversations, not messages");
        assert!(has(&messages, "Report Phishing…") && has(&messages, "Block Sender…"));
        assert!(!has(&messages, "Unsubscribe"), "only where the message's list has a link");
        assert!(has(&Context { unsubscribable: true, ..messages.clone() }, "Unsubscribe"));
        assert!(!has(&threads(PlaceKind::Inbox, 2), "Block Sender…"), "one sender at a time");
        for place in [PlaceKind::Sent, PlaceKind::Drafts, PlaceKind::Scheduled, PlaceKind::Outbox] {
            assert!(!has(&threads(place, 1), "Block Sender…") && !has(&threads(place, 1), "Report Phishing…"), "{place:?} has no sender to block");
        }
        for name in ["report-phishing", "block-sender"] {
            assert!(definition(name).expect(name).destructive, "{name} asks first");
        }
        assert_eq!(definition("snooze").expect("snooze").key(Platform::Linux).as_deref(), Some("<Control>h"));
        assert!(definition("snooze").expect("snooze").opens, "Snooze… opens its times in Go To's place");
    }

    /// The place's commands (the sidebar's context menus): Mark All as Read where something is unread, Empty Spam… and
    /// Empty Trash… in their own place and asking first, New Folder… and New Label… anywhere; none over search results.
    #[test]
    fn the_places_commands_apply_where_the_place_says() {
        let here = |place: PlaceKind, unread_here: usize| Context { place: Some(place), unread_here, ..Context::default() };
        let has = |context: &Context, title: &str| titles(context).contains(&title.to_owned());
        assert!(has(&here(PlaceKind::Inbox, 2), "Mark All as Read"));
        assert!(!has(&here(PlaceKind::Inbox, 0), "Mark All as Read"), "nothing unread, nothing to read");
        assert!(!has(&Context { searching: true, ..here(PlaceKind::Inbox, 2) }, "Mark All as Read"), "not over search results");
        assert!(has(&here(PlaceKind::Spam, 0), "Empty Spam…") && !has(&here(PlaceKind::Trash, 0), "Empty Spam…"));
        assert!(has(&here(PlaceKind::Trash, 0), "Empty Trash…") && !has(&here(PlaceKind::Inbox, 0), "Empty Trash…"));
        for title in ["New Folder…", "New Label…"] {
            assert!(has(&Context::default(), title) && has(&here(PlaceKind::Label, 0), title), "{title}");
            assert!(row(&shown(&Context::default()), title).is_some_and(|row| !row.opens), "{title} asks in a window, no list");
        }
        for name in ["empty-spam", "empty-trash"] {
            assert!(definition(name).expect(name).destructive, "{name} asks first");
        }
        let keys = |name: &str| definition(name).expect(name).linux.first().copied();
        assert_eq!(keys("mark-all-read"), Some("<Control><Alt><Shift>c"));
        assert_eq!(keys("empty-spam"), Some("<Control><Alt>j"));
        assert_eq!(keys("new-folder"), Some("<Control><Shift>n"));
    }

    /// F9 hides and shows the folders: Go To offers the one that applies, in Contacts' words, with the key; no other
    /// command takes F9.
    #[test]
    fn the_sidebar_is_hidden_and_shown_by_one_key_in_contacts_words() {
        let at = |sidebar| shown(&Context { sidebar, ..Context::default() });
        let hide = at(true);
        assert_eq!(row(&hide, "Hide Sidebar").expect("hide").key.as_deref(), Some("F9"));
        assert!(row(&hide, "Show Sidebar").is_none());
        let show = at(false);
        assert_eq!(row(&show, "Show Sidebar").expect("show").key.as_deref(), Some("F9"));
        assert!(row(&show, "Hide Sidebar").is_none());
        assert_eq!(COMMANDS.iter().filter(|definition| definition.linux.contains(&"F9")).count(), 2, "the two ways of one key");
        assert!(!in_viewer("hide-sidebar") && !in_viewer("show-sidebar"), "a viewer has no sidebar");
    }

    /// Ctrl+Alt+I shows and hides the person pane where the window has one, the one that applies in Go To with the key;
    /// not where it has no place (no message, a narrow window) and not in a viewer.
    #[test]
    fn the_person_pane_is_shown_and_hidden_by_one_key_where_it_has_a_place() {
        let at = |person_pane| shown(&Context { person_pane, ..Context::default() });
        assert_eq!(row(&at(Some(false)), "Show Person Pane").expect("show").key.as_deref(), Some("<Control><Alt>i"));
        assert!(row(&at(Some(false)), "Hide Person Pane").is_none());
        assert_eq!(row(&at(Some(true)), "Hide Person Pane").expect("hide").key.as_deref(), Some("<Control><Alt>i"));
        assert!(row(&at(Some(true)), "Show Person Pane").is_none());
        let none = at(None);
        assert!(row(&none, "Show Person Pane").is_none() && row(&none, "Hide Person Pane").is_none());
        assert!(!in_viewer("hide-person-pane") && !in_viewer("show-person-pane"), "a viewer has no pane");
    }

    #[test]
    fn every_command_has_a_place_outside_go_to() {
        for command in COMMANDS {
            let visible = command.places.iter().any(|place| !matches!(*place, CommandPlace::Key));
            let known_gap = KNOWN_GAPS.contains(&command.name);
            assert_eq!(visible, !known_gap, "{} has an incorrect place record", command.name);
        }
        for name in KNOWN_GAPS {
            assert!(definition(name).is_some(), "unknown command in KNOWN_GAPS: {name}");
        }
    }

    #[test]
    fn rows_mark_what_enter_does() {
        let rows = shown(&inbox(1, 0, 0));
        assert!(row(&rows, "Move to…").expect("move").opens && row(&rows, "Label As…").expect("label").opens, "›");
        assert!(rows.iter().filter(|row| row.opens).all(|row| row.title.ends_with('…')));
        assert!(!row(&rows, "Archive").expect("archive").opens);
    }

    #[test]
    fn every_pair_covers_selection_sizes_counts_and_keys() {
        for (add, remove, key) in [
            ("Star", "Unstar", "<Control>d"),
            ("Mark as Read", "Mark as Unread", "<Control>u"),
        ] {
            for selected in [0, 1, 2, 50] {
                let context = |have| {
                    if add == "Star" {
                        inbox(selected, 0, have)
                    } else {
                        inbox(selected, selected - have, 0)
                    }
                };
                for have in 0..=selected {
                    let rows = shown(&context(have));
                    let adding = row(&rows, add);
                    let removing = row(&rows, remove);
                    if selected == 0 {
                        assert!(adding.is_none() && removing.is_none());
                        continue;
                    }
                    match (have, selected) {
                        (0, _) => {
                            assert!(adding.is_some());
                            assert!(removing.is_none());
                        }
                        (have, _) if have == selected => {
                            assert!(adding.is_none());
                            assert!(removing.is_some());
                        }
                        _ => {
                            assert!(adding.is_some() && removing.is_some());
                            let at = |title| rows.iter().position(|row| row.title == title).expect("a row");
                            assert!(at(add) < at(remove));
                        }
                    }
                    let words = |title: &str, count: usize| match title {
                        "Star" => format!("stars {count}"),
                        "Unstar" => format!("unstars {count}"),
                        "Mark as Read" => format!("marks {count} read"),
                        "Mark as Unread" => format!("marks {count} unread"),
                        _ => unreachable!(),
                    };
                    if let Some(row) = adding {
                        let expected = (selected > 1).then(|| words(add, selected - have));
                        assert_eq!(row.detail.as_deref(), expected.as_deref());
                        assert_eq!(row.key.as_deref(), Some(key));
                    }
                    if let Some(row) = removing {
                        let expected = (selected > 1).then(|| words(remove, have));
                        assert_eq!(row.detail.as_deref(), expected.as_deref());
                        let expected_key = (have == selected).then_some(key);
                        assert_eq!(row.key.as_deref(), expected_key);
                    }
                }
            }
        }
    }

    #[test]
    fn message_zoom_commands_apply_only_with_a_conversation() {
        let reading = Context { conversation: true, ..Context::default() };
        for name in ["zoom-in", "zoom-out", "zoom-reset"] {
            let definition = definition(name).expect(name);
            assert!(!(definition.applies)(&Context::default()), "{name} without a conversation");
            assert!((definition.applies)(&reading), "{name} with a conversation");
            assert!(definition.places.contains(&Menu));
            assert!(definition.places.contains(&Key));
        }
        let zoom_in = definition("zoom-in").expect("zoom in");
        assert_eq!(zoom_in.linux, &["<Control>plus", "<Control>equal"][..]);
        assert_eq!(zoom_in.key(Platform::Mac).as_deref(), Some("⌘+"));
        let zoom_out = definition("zoom-out").expect("zoom out");
        assert_eq!(zoom_out.linux, &["<Control>minus"][..]);
        assert_eq!(zoom_out.key(Platform::Mac).as_deref(), Some("⌘−"));
        let reset = definition("zoom-reset").expect("actual size");
        assert_eq!(reset.linux, &["<Control>0"][..]);
        assert_eq!(reset.key(Platform::Mac).as_deref(), Some("⌘0"));
    }
}
