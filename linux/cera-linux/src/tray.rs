//! The top bar icon (DESIGN.md, "The tray and the menu bar item"): a StatusNotifierItem with a `com.canonical.dbusmenu`
//! menu, served on the session bus from the app's own process. Both are D-Bus alone, so nothing here needs the toolkit:
//! the window hands it a [`View`] and takes its [`Command`]s. KDE Plasma shows it in its system tray; GNOME shows it
//! where the AppIndicator extension is on (Ubuntu and Bazzite ship it), and nowhere on stock GNOME, where the
//! registration fails quietly and is made again whenever a tray starts ([`Tray::is_shown`] says which).
//!
//! What the menu says, and the icon's state, are the core's (`cera_core::tray`), as the Mac's menu bar item has them.
//! A tray's activation token, sent before a click, is kept for the window the click shows.
//!
//! Copied from Vox Nubis (`linux/vox-linux/src/tray.rs`, revision 76c9a3d), MIT License, Copyright (c) 2026 Jakob
//! Hviid, and changed for Cera's menu; Cera depends on none of the maintainer's other apps (DESIGN.md, "Direction").
//! Flatpak impact: the app talks to `org.kde.StatusNotifierWatcher` (`--talk-name`) and owns nothing beyond its own
//! connection's unique name, which the watcher is given; the icon names it sends are the app's exported icons, so
//! `IconThemePath` is empty there.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cera_core::tray::{Badge, Command, Line};
use tokio::sync::mpsc::UnboundedSender;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

const ITEM_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const WATCHER: &str = "org.kde.StatusNotifierWatcher";
/// A menu item's properties, by dbusmenu's names (`label`, `enabled`, `type`).
type Properties = HashMap<String, OwnedValue>;
/// One item and its children, dbusmenu's `(ia{sv}av)`.
type Layout = (i32, Properties, Vec<OwnedValue>);
/// Icons as pixels, which the item never sends (it names an icon): StatusNotifierItem's `a(iiay)`.
type Pixmaps = Vec<(i32, i32, Vec<u8>)>;

/// What the icon and its menu show, as the app last said: made from the core's summary at the time (`lines`, `badge`
/// and `status_line` of `cera_core::tray::Summary`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct View {
    pub lines: Vec<Line>,
    pub badge: Badge,
    /// What the tooltip says under the app's name.
    pub status_line: String,
    /// The icon shows (Preferences, Show in Top Bar); hidden, the item says it is `Passive`.
    pub shown: bool,
    /// Where the icons are when the icon theme has none (`IconThemePath`): the app's own icon folder.
    pub icon_folder: String,
    /// The icon in colour (Preferences, General: Colour Icon), rather than the symbolic one in the bar's own colour.
    pub colour: bool,
}

impl View {
    /// The icon for the state: the symbolic icon, which the top bar colours as its own, with the state's badge; or the
    /// colour icon of the same state.
    pub fn icon(&self) -> String {
        cera_core::tray::icon_name(crate::ICON, self.badge, self.colour)
    }
}

/// A line's id in the menu, the same for the same item whatever else the menu holds: a tray keeps what it knows of an
/// item by its id, so an id that came to mean another item (a grey line where an action was) showed the old one's look.
/// Separators and grey lines are numbered by their place.
fn item_id(lines: &[Line], index: usize) -> i32 {
    match &lines[index] {
        Line::Separator => 100 + index as i32,
        Line::Text(_) => 200 + index as i32,
        Line::Action(_, command) => match command {
            Command::Mail => 1,
            Command::Calendar => 2,
            Command::Contacts => 3,
            Command::Inbox => 4,
            Command::Invitations => 5,
            Command::NewMessage => 6,
            Command::NewEvent => 7,
            Command::NewContact => 8,
            Command::Join(_) => 9,
            Command::Tomorrow => 10,
            Command::Preferences => 11,
            Command::Quit => 12,
            Command::Event(place) => 20 + (*place).min(29) as i32,
            Command::Message(place) => 95 + (*place).min(4) as i32,
            // One per account, in the order the menu lists them.
            Command::SignIn(_) => 50 + lines[..index].iter().filter(|line| matches!(line, Line::Action(_, Command::SignIn(_)))).count().min(40) as i32,
        },
    }
}

/// The lines with their ids.
fn with_ids(lines: &[Line]) -> Vec<(i32, &Line)> {
    (0..lines.len()).map(|index| (item_id(lines, index), &lines[index])).collect()
}

/// The menu's layout as dbusmenu wants it: the root (id 0) with one child per line.
fn layout(lines: &[Line]) -> Layout {
    let children = with_ids(lines)
        .into_iter()
        .filter_map(|(id, line)| {
            let item: Layout = (id, properties(line), Vec::new());
            OwnedValue::try_from(Value::from(item)).ok()
        })
        .collect();
    let mut root = HashMap::new();
    root.insert("children-display".to_owned(), owned("submenu"));
    (0, root, children)
}

/// Every property an item has, each said even where it is dbusmenu's default, so a tray that merges what it is told
/// into what it knew is left nothing stale.
fn properties(line: &Line) -> Properties {
    let (kind, label, enabled, icon) = match line {
        Line::Text(label) => ("standard", label.as_str(), false, None),
        Line::Separator => ("separator", "", true, None),
        Line::Action(label, command) => ("standard", label.as_str(), true, command.icon()),
    };
    let mut properties = HashMap::new();
    properties.insert("type".to_owned(), owned(kind));
    properties.insert("label".to_owned(), owned(label));
    properties.insert("enabled".to_owned(), OwnedValue::from(enabled));
    properties.insert("visible".to_owned(), OwnedValue::from(true));
    properties.insert("toggle-type".to_owned(), owned(""));
    properties.insert("toggle-state".to_owned(), OwnedValue::from(-1));
    // The alert's and Join's icon (`Command::icon`); every other row says none, so an id reused keeps no stale icon.
    properties.insert("icon-name".to_owned(), owned(icon.unwrap_or("")));
    properties
}

fn owned(text: &str) -> OwnedValue {
    OwnedValue::try_from(Value::from(text)).expect("a string is a value")
}

/// How long an activation token a tray sent is kept for the click it came before: the click's command follows it at
/// once, so an older one belongs to a click that showed nothing.
const TOKEN_KEPT: Duration = Duration::from_secs(5);

/// Whether a tray took the item: unknown until the first registration has its answer.
const TRAY_UNKNOWN: u8 = 0;
const TRAY_SHOWN: u8 = 1;
const TRAY_NONE: u8 = 2;

struct Shared {
    view: Mutex<View>,
    revision: Mutex<u32>,
    commands: UnboundedSender<Command>,
    tray: AtomicU8,
    /// The activation token the tray sent last, and when.
    activation: Mutex<Option<(String, Instant)>>,
}

impl Shared {
    fn view(&self) -> View {
        self.view.lock().expect("tray view lock").clone()
    }

    fn send(&self, command: Command) {
        let _ = self.commands.send(command);
    }

    fn take_token(&self) -> Option<String> {
        let taken = self.activation.lock().expect("tray token lock").take();
        taken.filter(|(_, when)| when.elapsed() < TOKEN_KEPT).map(|(token, _)| token)
    }
}

/// `org.kde.StatusNotifierItem`: the icon itself.
struct Item {
    shared: Arc<Shared>,
}

/// The item's status: `Passive` while hidden, which GNOME's AppIndicator extension hides and KDE's tray keeps among its
/// hidden items; `NeedsAttention` while an account must sign in again, which trays mark.
fn item_status(view: &View) -> &'static str {
    match (view.shown, view.badge) {
        (false, _) => "Passive",
        (true, Badge::SignIn) => "NeedsAttention",
        (true, _) => "Active",
    }
}

#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl Item {
    #[zbus(property)]
    fn category(&self) -> &str {
        "Communications"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        crate::APP_ID
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        cera_core::PRODUCT_NAME
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        item_status(&self.shared.view())
    }

    #[zbus(property)]
    fn window_id(&self) -> i32 {
        0
    }

    #[zbus(property)]
    fn icon_name(&self) -> String {
        self.shared.view().icon()
    }

    /// Where the icons are when the desktop's icon theme lacks them: the release tarball and a checkout keep them in a
    /// folder of their own. Empty in a Flatpak, whose exported icons the desktop's theme has.
    #[zbus(property)]
    fn icon_theme_path(&self) -> String {
        self.shared.view().icon_folder
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Pixmaps {
        Vec::new()
    }

    #[zbus(property)]
    fn overlay_icon_name(&self) -> &str {
        ""
    }

    #[zbus(property)]
    fn attention_icon_name(&self) -> String {
        View { badge: Badge::SignIn, ..self.shared.view() }.icon()
    }

    #[zbus(property)]
    fn tool_tip(&self) -> (String, Pixmaps, String, String) {
        let view = self.shared.view();
        (view.icon(), Vec::new(), cera_core::PRODUCT_NAME.to_owned(), view.status_line)
    }

    /// A click shows the menu rather than calling `Activate`.
    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn menu(&self) -> ObjectPath<'_> {
        ObjectPath::from_static_str_unchecked(MENU_PATH)
    }

    /// A double click, as GNOME's AppIndicator extension sends it (a click shows the menu): the Mail window.
    fn activate(&self, _x: i32, _y: i32) {
        self.shared.send(Command::Mail);
    }

    /// An activation token, which a tray sends just before a click (StatusNotifierItem's newer method): GNOME's
    /// AppIndicator extension sends one before each menu item's click and before `Activate`. With it, the window the
    /// click shows may take the focus on Wayland ([`Tray::take_activation_token`]).
    fn provide_xdg_activation_token(&self, token: String) {
        *self.shared.activation.lock().expect("tray token lock") = Some((token, Instant::now()));
    }

    /// A middle click, as Plasma sends it: the Mail window, as a double click on GNOME.
    fn secondary_activate(&self, _x: i32, _y: i32) {
        self.shared.send(Command::Mail);
    }

    fn context_menu(&self, _x: i32, _y: i32) {}

    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(signal)]
    async fn new_tool_tip(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_attention_icon(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn new_status(emitter: &SignalEmitter<'_>, status: &str) -> zbus::Result<()>;
}

/// `com.canonical.dbusmenu`: the menu, flat, built anew from the view at each change.
struct Menu {
    shared: Arc<Shared>,
}

#[zbus::interface(name = "com.canonical.dbusmenu")]
impl Menu {
    #[zbus(property)]
    fn version(&self) -> u32 {
        3
    }

    #[zbus(property)]
    fn text_direction(&self) -> &str {
        "ltr"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "normal"
    }

    #[zbus(property)]
    fn icon_theme_path(&self) -> Vec<String> {
        let folder = self.shared.view().icon_folder;
        if folder.is_empty() { Vec::new() } else { vec![folder] }
    }

    fn get_layout(&self, _parent_id: i32, _recursion_depth: i32, _property_names: Vec<String>) -> (u32, Layout) {
        (*self.shared.revision.lock().expect("tray revision lock"), layout(&self.shared.view().lines))
    }

    fn get_group_properties(&self, ids: Vec<i32>, _property_names: Vec<String>) -> Vec<(i32, Properties)> {
        let view = self.shared.view();
        let wanted = |id: &i32| ids.is_empty() || ids.contains(id);
        with_ids(&view.lines).into_iter().map(|(id, line)| (id, properties(line))).filter(|(id, _)| wanted(id)).collect()
    }

    fn get_property(&self, id: i32, name: &str) -> zbus::fdo::Result<OwnedValue> {
        let view = self.shared.view();
        let lines = with_ids(&view.lines);
        let (_, line) = lines.into_iter().find(|(known, _)| *known == id).ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no item {id}")))?;
        properties(line).remove(name).ok_or_else(|| zbus::fdo::Error::InvalidArgs(format!("no property {name}")))
    }

    fn event(&self, id: i32, event_id: &str, _data: OwnedValue, _timestamp: u32) {
        if event_id != "clicked" {
            return;
        }
        let view = self.shared.view();
        let found = with_ids(&view.lines).into_iter().find(|(known, _)| *known == id).map(|(_, line)| line.clone());
        if let Some(Line::Action(_, command)) = found {
            self.shared.send(command);
        }
    }

    fn event_group(&self, events: Vec<(i32, String, OwnedValue, u32)>) -> Vec<i32> {
        for (id, event_id, data, timestamp) in events {
            self.event(id, &event_id, data, timestamp);
        }
        Vec::new()
    }

    fn about_to_show(&self, _id: i32) -> bool {
        false
    }

    fn about_to_show_group(&self, _ids: Vec<i32>) -> (Vec<i32>, Vec<i32>) {
        (Vec::new(), Vec::new())
    }

    #[zbus(signal)]
    async fn layout_updated(emitter: &SignalEmitter<'_>, revision: u32, parent: i32) -> zbus::Result<()>;
}

/// The icon on the session bus, for as long as this lives: dropping it takes the item off the bus, and the tray drops
/// it.
pub struct Tray {
    connection: zbus::Connection,
    shared: Arc<Shared>,
    keeper: tokio::task::JoinHandle<()>,
}

impl Drop for Tray {
    fn drop(&mut self) {
        self.keeper.abort();
    }
}

impl Tray {
    /// Serves the icon on a connection of its own to the session bus and registers it with the desktop's tray, again
    /// whenever a tray starts. Runs on a tokio runtime. None where the session bus cannot be reached.
    pub async fn start(view: View, commands: UnboundedSender<Command>) -> Option<Tray> {
        let connection = zbus::Connection::session().await.ok()?;
        let shared = Arc::new(Shared { view: Mutex::new(view), revision: Mutex::new(1), commands, tray: AtomicU8::new(TRAY_UNKNOWN), activation: Mutex::new(None) });
        let server = connection.object_server();
        if server.at(ITEM_PATH, Item { shared: shared.clone() }).await.is_err() || server.at(MENU_PATH, Menu { shared: shared.clone() }).await.is_err() {
            return None;
        }
        let (kept, registered) = (connection.clone(), shared.clone());
        let keeper = tokio::spawn(async move {
            register(&kept, &registered).await;
            let Ok(bus) = zbus::fdo::DBusProxy::new(&kept).await else { return };
            let Ok(mut owners) = bus.receive_name_owner_changed_with_args(&[(0, WATCHER)]).await else { return };
            use futures_util::StreamExt;
            while let Some(change) = owners.next().await {
                if change.args().is_ok_and(|args| args.new_owner().is_some()) {
                    register(&kept, &registered).await;
                } else {
                    registered.tray.store(TRAY_NONE, Ordering::Relaxed);
                }
            }
        });
        Some(Tray { connection, shared, keeper })
    }

    /// Whether a tray shows the icon: one took it, and it is not hidden. False until the tray has answered.
    pub fn is_shown(&self) -> bool {
        self.shared.view().shown && self.shared.tray.load(Ordering::Relaxed) == TRAY_SHOWN
    }

    /// Whether a tray took the item, hidden by the person or not: false until one has answered, and where none runs.
    pub fn has_host(&self) -> bool {
        self.shared.tray.load(Ordering::Relaxed) == TRAY_SHOWN
    }

    /// The activation token the tray sent with the click just made, once: the window that click shows takes the focus
    /// with it. None when the tray sent none, or only long ago.
    pub fn take_activation_token(&self) -> Option<String> {
        self.shared.take_token()
    }

    /// Shows `view`: the icon, its tooltip, its status and the menu follow. Nothing is said when nothing changed.
    pub async fn update(&self, view: View) {
        let (revision, before) = {
            let mut current = self.shared.view.lock().expect("tray view lock");
            if *current == view {
                return;
            }
            let before = std::mem::replace(&mut *current, view.clone());
            let mut revision = self.shared.revision.lock().expect("tray revision lock");
            *revision += 1;
            (*revision, before)
        };
        let server = self.connection.object_server();
        if before.lines != view.lines
            && let Ok(menu) = server.interface::<_, Menu>(MENU_PATH).await
        {
            let _ = Menu::layout_updated(menu.signal_emitter(), revision, 0).await;
        }
        if let Ok(item) = server.interface::<_, Item>(ITEM_PATH).await {
            let emitter = item.signal_emitter();
            if before.badge != view.badge || before.colour != view.colour {
                let _ = Item::new_icon(emitter).await;
                let _ = Item::new_attention_icon(emitter).await;
            }
            if before.status_line != view.status_line || before.badge != view.badge || before.colour != view.colour {
                let _ = Item::new_tool_tip(emitter).await;
            }
            if item_status(&before) != item_status(&view) {
                let _ = Item::new_status(emitter, item_status(&view)).await;
            }
        }
    }
}

async fn register(connection: &zbus::Connection, shared: &Shared) {
    let outcome = connection.call_method(Some(WATCHER), "/StatusNotifierWatcher", Some(WATCHER), "RegisterStatusNotifierItem", &(ITEM_PATH,)).await;
    shared.tray.store(if outcome.is_ok() { TRAY_SHOWN } else { TRAY_NONE }, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_core::tray::{Event, SignIn, Summary, Unread};
    use std::collections::HashSet;

    fn now() -> jiff::Zoned {
        "2027-01-12T13:50[Europe/Copenhagen]".parse().expect("a time")
    }

    fn clock(time: &jiff::Zoned) -> String {
        format!("{:02}:{:02}", time.hour(), time.minute())
    }

    fn view_of(summary: &Summary) -> View {
        View { lines: summary.lines(&now(), &clock), badge: summary.badge(), status_line: summary.status_line(&now(), &clock), shown: true, icon_folder: String::new(), colour: false }
    }

    fn busy() -> Summary {
        let event = |title: &str, start: &str, end: &str| Event {
            title: title.into(),
            start: format!("2027-01-12T{start}[Europe/Copenhagen]").parse().unwrap(),
            end: format!("2027-01-12T{end}[Europe/Copenhagen]").parse().unwrap(),
            all_day: false,
            link: Some("https://meet.proton.me/join/id-a#pwd-b".into()),
            account: String::new(),
            calendar_id: String::new(),
            event_id: String::new(),
            colour: None,
            place: None,
        };
        let tomorrow = Event { start: "2027-01-13T09:00[Europe/Copenhagen]".parse().unwrap(), end: "2027-01-13T10:00[Europe/Copenhagen]".parse().unwrap(), ..event("Standup", "09:00", "10:00") };
        Summary {
            unread: 12,
            invitations: 2,
            events: vec![event("Design review", "14:00", "15:00"), event("Dentist", "16:00", "16:30"), tomorrow],
            sign_in: vec![SignIn { key: "u1".into(), name: "Jane Doe".into() }, SignIn { key: "u2".into(), name: "John Smith".into() }],
            messages: vec![
                Unread { account: "u1".into(), id: 7, from: "Anna Berg".into(), sender: Default::default(), subject: "Re: Budget".into(), time: 30, whose: Some("Work".into()) },
                Unread { account: "u3".into(), id: 4, from: "Per Holm".into(), sender: Default::default(), subject: "Lunch?".into(), time: 20, whose: Some("Home".into()) },
            ],
            has_accounts: true,
            ..Summary::default()
        }
    }

    fn shared() -> Arc<Shared> {
        let (commands, _asked) = tokio::sync::mpsc::unbounded_channel();
        Arc::new(Shared { view: Mutex::new(view_of(&busy())), revision: Mutex::new(1), commands, tray: AtomicU8::new(TRAY_UNKNOWN), activation: Mutex::new(None) })
    }

    #[test]
    fn an_activation_token_is_taken_once_and_only_while_fresh() {
        let shared = shared();
        let item = Item { shared: shared.clone() };
        assert_eq!(shared.take_token(), None, "none before the tray sends one");
        item.provide_xdg_activation_token("token-1".into());
        assert_eq!(shared.take_token().as_deref(), Some("token-1"));
        assert_eq!(shared.take_token(), None, "a token is used once");
        *shared.activation.lock().unwrap() = Some(("stale".into(), Instant::now() - TOKEN_KEPT));
        assert_eq!(shared.take_token(), None, "an old one belonged to another click");
    }

    #[test]
    fn the_layout_has_one_child_per_line_with_ids_that_are_each_once() {
        let lines = view_of(&busy()).lines;
        let (root, root_properties, children) = layout(&lines);
        assert_eq!(root, 0);
        assert!(root_properties.contains_key("children-display"));
        assert_eq!(children.len(), lines.len());
        assert_eq!(children[0].value_signature().to_string(), "(ia{sv}av)");
        let ids: Vec<i32> = with_ids(&lines).into_iter().map(|(id, _)| id).collect();
        assert_eq!(ids.len(), ids.iter().collect::<HashSet<_>>().len(), "every id once: {ids:?}");
    }

    #[test]
    fn an_item_keeps_its_id_as_others_come_and_go() {
        let busy_lines = view_of(&busy()).lines;
        let quiet_lines = view_of(&Summary { has_accounts: true, ..Summary::default() }).lines;
        let id_of = |lines: &[Line], command: Command| with_ids(lines).into_iter().find(|(_, line)| matches!(line, Line::Action(_, known) if *known == command)).map(|(id, _)| id);
        for command in [Command::Mail, Command::Calendar, Command::Contacts, Command::Preferences, Command::Quit, Command::NewMessage, Command::Inbox] {
            assert_eq!(id_of(&busy_lines, command.clone()), id_of(&quiet_lines, command.clone()), "{command:?}");
        }
    }

    #[test]
    fn the_item_is_hidden_marked_and_named_by_its_state() {
        let view = view_of(&busy());
        assert_eq!(item_status(&view), "NeedsAttention", "an account must sign in again");
        assert_eq!(item_status(&View { shown: false, ..view.clone() }), "Passive", "hidden stays hidden");
        let quiet = view_of(&Summary { has_accounts: true, ..Summary::default() });
        assert_eq!(item_status(&quiet), "Active");
        assert_eq!(quiet.icon(), "dev.hviid.Cera-symbolic", "the release's icon in every build");
        assert_eq!(view.icon(), "dev.hviid.Cera-sign-in-symbolic");
        let colour = View { colour: true, ..quiet.clone() };
        assert_eq!(colour.icon(), "dev.hviid.Cera-tray", "Colour Icon: the envelope with its seal in colour");
        assert_eq!(View { colour: true, ..view }.icon(), "dev.hviid.Cera-tray-sign-in", "its states in colour too");
    }

    #[test]
    fn a_click_sends_the_items_command_and_nothing_else() {
        let (commands, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let shared = Arc::new(Shared { view: Mutex::new(view_of(&busy())), revision: Mutex::new(1), commands, tray: AtomicU8::new(TRAY_UNKNOWN), activation: Mutex::new(None) });
        let menu = Menu { shared: shared.clone() };
        let view = shared.view();
        let ids = with_ids(&view.lines);
        let id = |wanted: Command| ids.iter().find(|(_, line)| matches!(line, Line::Action(_, command) if *command == wanted)).map(|(id, _)| *id).expect("an item");
        let none = || OwnedValue::from(0);
        menu.event(id(Command::NewEvent), "hovered", none(), 0);
        assert!(asked.try_recv().is_err(), "a hover is not a click");
        menu.event(id(Command::NewEvent), "clicked", none(), 0);
        assert_eq!(asked.try_recv().ok(), Some(Command::NewEvent));
        menu.event(id(Command::Message(1)), "clicked", none(), 0);
        assert_eq!(asked.try_recv().ok(), Some(Command::Message(1)), "a message's row opens that message");
        menu.event(id(Command::SignIn("u2".into())), "clicked", none(), 0);
        assert_eq!(asked.try_recv().ok(), Some(Command::SignIn("u2".into())), "the second account's own item");
        let separator = ids.iter().find(|(_, line)| **line == Line::Separator).map(|(id, _)| *id).expect("a separator");
        menu.event(separator, "clicked", none(), 0);
        assert!(asked.try_recv().is_err(), "a separator does nothing");
    }

    #[test]
    fn the_alert_and_join_carry_an_icon_and_no_other_row_does() {
        let view = view_of(&busy());
        let icon = |line: &Line| properties(line).get("icon-name").and_then(|value| <&str>::try_from(value).ok().map(str::to_owned)).unwrap_or_default();
        let with: Vec<_> = view.lines.iter().filter(|line| !icon(line).is_empty()).cloned().collect();
        assert_eq!(with.len(), 3, "two sign-in rows and Join: {with:?}");
        assert!(with.iter().all(|line| matches!(line, Line::Action(_, Command::SignIn(_) | Command::Join(_)))));
        assert!(view.lines.iter().all(|line| properties(line).contains_key("icon-name")), "every row says its icon, none included");
    }

    #[test]
    fn a_middle_click_and_a_double_click_show_mail() {
        let (commands, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let shared = Arc::new(Shared { view: Mutex::new(view_of(&busy())), revision: Mutex::new(1), commands, tray: AtomicU8::new(TRAY_UNKNOWN), activation: Mutex::new(None) });
        let item = Item { shared };
        item.secondary_activate(0, 0);
        assert_eq!(asked.try_recv().ok(), Some(Command::Mail), "Plasma's middle click");
        item.activate(0, 0);
        assert_eq!(asked.try_recv().ok(), Some(Command::Mail), "GNOME's double click");
    }

    #[test]
    fn events_kept_while_the_poll_is_held_back_say_so_on_a_dimmed_item() {
        let held = Summary { held: true, updated: Some("2027-01-12T13:05[Europe/Copenhagen]".parse::<jiff::Zoned>().unwrap().timestamp()), ..busy() };
        let lines = view_of(&held).lines;
        let place = lines.iter().position(|line| *line == Line::Text("Not updated since 13:05".into())).expect("the line, under the events");
        assert!(lines[..place].iter().any(|line| matches!(line, Line::Action(_, Command::Event(_)))), "the events are kept above it");
        assert_eq!(lines[place + 1], Line::Separator, "the last line of the events' part");
        assert_eq!(properties(&lines[place]).get("enabled").cloned(), Some(OwnedValue::from(false)), "dimmed, and nothing to click");
        assert_eq!(layout(&lines).2.len(), lines.len(), "an item of the menu");
        assert!(!view_of(&busy()).lines.iter().any(|line| matches!(line, Line::Text(_))), "kept current, nothing said");
        let (commands, mut asked) = tokio::sync::mpsc::unbounded_channel();
        let menu = Menu { shared: Arc::new(Shared { view: Mutex::new(view_of(&held)), revision: Mutex::new(1), commands, tray: AtomicU8::new(TRAY_UNKNOWN), activation: Mutex::new(None) }) };
        menu.event(item_id(&lines, place), "clicked", OwnedValue::from(0), 0);
        assert!(asked.try_recv().is_err(), "the line does nothing");
    }
}
