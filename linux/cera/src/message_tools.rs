//! What one message offers beside its text (DESIGN.md, "The conversation"): Show Headers, Show Original, Save as File…,
//! Print… and, in the dark style, its background, a switcher of three: Standard, Light, Dark (DESIGN.md, "Message
//! backgrounds"). Each message's head has a sun or moon button with the three and a "…" menu with the tools and the
//! three; the window's menu, keys and Go To run the tools and Light or Dark Message on the conversation's newest message
//! (`cera_core::commands`). What is chosen on a message is kept for its sender (`cera_core::bodies::BySender`).
//!
//! Show Headers and Show Original read the body the store holds and ask Proton nothing. Save as File writes the message
//! as an `.eml` where the file chooser says (the portal in a Flatpak), after asking when the message expires, since a
//! saved copy will not. Print goes through GTK's print dialog (the portal in a Flatpak), from the body the store holds,
//! opened light, whether or not the message's web view is made yet.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::bodies::{Background, BySender, Showing};
use cera_core::core::OpenAccount;
use cera_core::one_list::BodyAct;
use cera_core::mail::MessageRow;
use gtk::{gio, glib};

use crate::mail_window::MailWindow;
use crate::message_answers::Answers;
use crate::tasks;
use crate::triage::{self, Verb};

/// What the message tools do, by the name of the window action that runs them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Headers,
    Original,
    SaveAsFile,
    Print,
    LightOrDark,
}

impl Tool {
    /// The window actions, which are the commands' names in `cera_core::commands`.
    pub const ALL: [(&'static str, Tool); 5] = [
        ("show-headers", Tool::Headers),
        ("show-original", Tool::Original),
        ("save-as-file", Tool::SaveAsFile),
        ("print", Tool::Print),
        ("light-or-dark", Tool::LightOrDark),
    ];
}

/// A message's own actions in its "…" menu (DESIGN.md, "A message's own actions"), by the commands' names in
/// `cera_core::commands`, whose titles they have: each acts on that message alone.
const OWN: [&str; 7] = ["mark-read", "mark-unread", "move-to", "label-as", "archive", "trash", "delete-forever"];

/// One message of the pane: its row, and once its body is shown, how, and what changes it.
struct Entry {
    row: MessageRow,
    /// When it expires, once read (the store, no request): such a message is not dragged out.
    expires: Option<u64>,
    showing: Option<Showing>,
    /// The body is shown light, on a white page as it was made (`cera_core::bodies::Opened::light`).
    light: bool,
    reload: Option<Rc<dyn Fn(Showing)>>,
    /// Told when the body is shown again, for the switch's look.
    watchers: Vec<Rc<dyn Fn()>>,
    /// What the body offers now besides its files and links, each with what it does ([`Tools::offer`]).
    offers: Vec<(BodyAct, Rc<dyn Fn()>)>,
    /// The body's box, which shows while the message is open: only then are its offers offered.
    body: glib::WeakRef<gtk::Box>,
    /// What the protection did to it, beside the background's switch (`shield`).
    shield: crate::shield::Shield,
    /// How it was kept and who vouches for the sender, in the head (`lock`).
    lock: crate::lock::Lock,
}

/// The tools of one conversation's messages; cloning shares them.
#[derive(Clone)]
pub struct Tools {
    window: MailWindow,
    account: Arc<OpenAccount>,
    entries: Rc<RefCell<HashMap<u64, Entry>>>,
    /// The account's own addresses, read once from the store (no request), and the heads waiting for them: Reply All
    /// has someone else to reply to only beside the account itself.
    own: Rc<RefCell<Own>>,
}

/// What a head does once the account's own addresses are read.
type WantsOwn = Box<dyn FnOnce(&[String])>;

/// The account's own addresses once read, or who waits for them.
#[derive(Default)]
struct Own {
    read: Option<Vec<String>>,
    waiting: Vec<WantsOwn>,
}

/// What a message's head has of the tools: the answers' buttons to place, and the rest as widgets for its far end.
pub struct HeadButtons {
    /// "Proton" for verified mail from Proton, which goes beside the sender's name.
    pub badge: gtk::Widget,
    /// Reply, Reply All and Forward, which show while the message is open and fold into the "…" when the card is narrow.
    pub answers: Answers,
    /// The light or dark switch and the "…" menu.
    pub widgets: Vec<gtk::Widget>,
}

impl Tools {
    pub fn new(window: &MailWindow, account: &Arc<OpenAccount>) -> Self {
        let own: Rc<RefCell<Own>> = Rc::default();
        {
            let (account, own) = (Arc::clone(account), Rc::clone(&own));
            tasks::run(async move { account.own_addresses().await.unwrap_or_default() }, move |addresses| {
                let waiting = {
                    let mut own = own.borrow_mut();
                    own.read = Some(addresses.clone());
                    std::mem::take(&mut own.waiting)
                };
                for then in waiting {
                    then(&addresses);
                }
            });
        }
        Self { window: window.clone(), account: Arc::clone(account), entries: Rc::default(), own }
    }

    /// The account's own addresses, once read (none before).
    pub fn own_now(&self) -> Vec<String> {
        self.own.borrow().read.clone().unwrap_or_default()
    }

    /// Runs `then` with the account's own addresses: now when they are read, else when they are.
    fn with_own(&self, then: impl FnOnce(&[String]) + 'static) {
        let read = self.own.borrow().read.clone();
        match read {
            Some(addresses) => then(&addresses),
            None => self.own.borrow_mut().waiting.push(Box::new(then)),
        }
    }

    /// Answers message `id` as `how` (the buttons of its head, its "…" menu): the same as the header bar's Reply, Reply
    /// All and Forward, over this message and not the newest.
    fn answer(&self, how: cera_core::sending::Reply, id: u64) {
        self.window.reply_to(how, Some(id));
    }

    /// A message's body is shown (again) as `showing`, light or not (`light`), and `reload` shows it as another.
    pub fn shown(&self, id: u64, showing: Showing, light: bool, reload: Rc<dyn Fn(Showing)>) {
        let watchers = {
            let mut entries = self.entries.borrow_mut();
            let Some(entry) = entries.get_mut(&id) else { return };
            entry.showing = Some(showing);
            entry.light = light;
            entry.reload = Some(reload);
            // What the protection did is written as the body opens: read and followed from the first body shown.
            entry.shield.follow(&self.account, id);
            entry.lock.follow(&self.window, &self.account, id);
            entry.watchers.clone()
        };
        for watch in watchers {
            watch();
        }
    }

    /// Shows message `id` with a light or a dark background, the other of the two it has now (the dark style only),
    /// and keeps that for its sender.
    fn flip(&self, id: u64) {
        if let Some(light) = self.light(id) {
            self.choose(id, if light { Background::Dark } else { Background::Light });
        }
    }

    /// Shows message `id` with `background` (Standard, Light or Dark), and keeps it for its sender: the sender's next
    /// messages open so (Standard forgets the sender).
    fn choose(&self, id: u64, background: Background) {
        let (showing, reload, sender) = {
            let entries = self.entries.borrow();
            let Some(entry) = entries.get(&id) else { return };
            (entry.showing, entry.reload.clone(), entry.row.from.clone())
        };
        remember(&sender, background);
        if let (Some(showing), Some(reload)) = (showing, reload)
            && showing.background != background
        {
            reload(Showing { background, ..showing });
        }
    }

    /// Whether message `id` is shown light now: None before its body is.
    fn light(&self, id: u64) -> Option<bool> {
        self.entries.borrow().get(&id).filter(|entry| entry.showing.is_some()).map(|entry| entry.light)
    }

    /// The background chosen on message `id`: None before its body is shown.
    fn background(&self, id: u64) -> Option<Background> {
        self.entries.borrow().get(&id).and_then(|entry| entry.showing).map(|showing| showing.background)
    }

    /// What message `id`'s body in `body` offers now besides its files and links (its notices' Load and Show, Show or
    /// Hide Quoted Text, Open the Message Again), each with what it does: its "…" menu and Go To's rows offer them
    /// while the body shows, so none needs the pointer (DESIGN.md, "Notices between head and body").
    pub fn offer(&self, id: u64, body: &gtk::Box, offers: Vec<(BodyAct, Rc<dyn Fn()>)>) {
        if let Some(entry) = self.entries.borrow_mut().get_mut(&id) {
            entry.offers = offers;
            entry.body.set(Some(body));
        }
    }

    /// What opens message `id`'s shield (Show Trackers and Cleaned Links), for its offer: holding the tools weakly, as
    /// the tools keep it.
    pub fn shield_opener(&self, id: u64) -> Rc<dyn Fn()> {
        let entries = Rc::downgrade(&self.entries);
        Rc::new(move || {
            let shield = entries.upgrade().and_then(|entries| entries.borrow().get(&id).map(|entry| entry.shield.clone()));
            if let Some(shield) = shield {
                shield.popup();
            }
        })
    }

    /// What adds one offer to message `id`'s body as `act` (Some, in place of one it had as `act`) or takes it back
    /// (None), beside those [`Tools::offer`] gave: the Try Again of a body whose web view crashed. It holds the tools
    /// weakly, as the body view keeps it.
    pub fn offering(&self, id: u64, act: BodyAct) -> impl Fn(Option<Rc<dyn Fn()>>) + 'static {
        let entries = Rc::downgrade(&self.entries);
        move |what| {
            let Some(entries) = entries.upgrade() else { return };
            if let Some(entry) = entries.borrow_mut().get_mut(&id) {
                entry.offers.retain(|(offered, _)| *offered != act);
                if let Some(what) = what {
                    entry.offers.push((act, what));
                }
            }
        }
    }

    /// The body of message `id`, while it shows (the message is open).
    pub fn open_body(&self, id: u64) -> Option<gtk::Box> {
        self.entries.borrow().get(&id).and_then(|entry| entry.body.upgrade()).filter(WidgetExt::is_visible)
    }

    /// What message `id`'s body offers now ([`Tools::offer`]), in order; none while it is folded.
    pub fn offers(&self, id: u64) -> Vec<BodyAct> {
        if self.open_body(id).is_none() {
            return Vec::new();
        }
        self.entries.borrow().get(&id).map(|entry| entry.offers.iter().map(|(act, _)| *act).collect()).unwrap_or_default()
    }

    /// Does what message `id`'s body offers as `act`, if it offers it now.
    pub fn do_offer(&self, id: u64, act: BodyAct) {
        if self.open_body(id).is_none() {
            return;
        }
        let what = self.entries.borrow().get(&id).and_then(|entry| entry.offers.iter().find(|(offered, _)| *offered == act).map(|(_, what)| Rc::clone(what)));
        if let Some(what) = what {
            what();
        }
    }

    /// Message `row`'s row changed in the store (read, starred, moved): its menu says what it now does.
    pub fn changed(&self, row: &MessageRow) {
        if let Some(entry) = self.entries.borrow_mut().get_mut(&row.id) {
            entry.row = row.clone();
        }
    }

    /// Does the message's own action `name` ([`OWN`]) to message `id` alone, as the window's command does to the rows
    /// selected (`triage`): Move to Trash and Archive with Undo, Move to… and Label As… in their lists, Delete Forever…
    /// after asking. The conversation stays while other messages remain in this place, and leaves the list as a
    /// conversation does once this was its last here; where the pane shows this message alone, the command is the
    /// conversation's own, as the header bar's.
    fn act(&self, id: u64, name: &'static str) {
        let (row, alone) = {
            let entries = self.entries.borrow();
            let Some(entry) = entries.get(&id) else { return };
            (entry.row.clone(), entries.len() == 1)
        };
        let window = self.window.clone();
        let run = move || match name {
            "mark-read" => triage::set_mark(&window, cera_core::actions::Act::Read),
            "mark-unread" => triage::set_mark(&window, cera_core::actions::Act::Unread),
            "move-to" => crate::pickers::move_to(&window),
            "label-as" => crate::pickers::label_as(&window),
            "archive" => triage::run(&window, Verb::Archive),
            "trash" => triage::run(&window, Verb::Trash),
            "delete-forever" => triage::run(&window, Verb::DeleteForever),
            _ => {}
        };
        if alone {
            return run();
        }
        // The message may be the conversation's last in this place: then its row leaves as by the person's own act.
        if matches!(name, "move-to" | "archive" | "trash" | "delete-forever") {
            self.window.with_list(crate::message_list::MessageList::may_leave);
        }
        let Some(account) = self.window.account_index(&self.account) else { return };
        triage::on_message(cera_core::views::feed::FeedRow { account, row, found: None }, run);
    }

    /// Which of the message's own actions ([`OWN`]) its menu offers, as it stands and where it is read: Mark as Read
    /// or Unread as it is, none of them on a draft but Move to Trash; Archive and Move to Trash where the message is
    /// not there already; Delete Forever… on a message in Trash, read in Trash.
    fn offered(&self, id: u64) -> Vec<&'static str> {
        let Some(row) = self.entries.borrow().get(&id).map(|entry| entry.row.clone()) else { return Vec::new() };
        let here = self.window.kind();
        OWN.into_iter()
            .filter(|name| match *name {
                "mark-read" => !row.draft && row.unread,
                "mark-unread" => !row.draft && !row.unread,
                "move-to" | "label-as" => !row.draft,
                "archive" => !row.draft && here != Some(cera_core::places::Kind::Archive),
                "trash" => !row.trashed,
                "delete-forever" => row.trashed && here == Some(cera_core::places::Kind::Trash),
                _ => false,
            })
            .collect()
    }

    /// Lets every message's entry go, for a conversation left: their ways to show a body again hold the bodies, and the
    /// bodies' buttons hold these tools.
    pub fn forget(&self) {
        let entries = std::mem::take(&mut *self.entries.borrow_mut());
        drop(entries);
        self.own.borrow_mut().waiting.clear();
    }

    /// Lets message `id`'s entry go: its card left the pane.
    pub fn forget_message(&self, id: u64) {
        let entry = self.entries.borrow_mut().remove(&id);
        drop(entry);
    }

    /// Runs `tool` on message `id`.
    pub fn run(&self, tool: Tool, id: u64) {
        let Some(row) = self.entries.borrow().get(&id).map(|entry| entry.row.clone()) else { return };
        match tool {
            Tool::Headers => show_text(&self.window, &self.account, id, "Headers", false),
            Tool::Original => show_text(&self.window, &self.account, id, "Original", true),
            Tool::SaveAsFile => save_as_file(&self.window, &self.account, id, &row.subject),
            Tool::Print => {
                let showing = self.entries.borrow().get(&id).and_then(|entry| entry.showing).unwrap_or_default();
                print(&self.window, &self.account, &row, showing);
            }
            Tool::LightOrDark => {
                if !adw::StyleManager::default().is_dark() {
                    self.window.toast("Messages have a light background in the light style");
                } else if self.light(id).is_none() {
                    self.window.toast("The message is still opening");
                } else {
                    self.flip(id);
                }
            }
        }
    }

    /// What dragging message `id`'s head out gives: its `.eml`, written when the receiving app asks (a waiting content
    /// provider), in the runtime folder's `drag` folder (`attachments::staging`). A message that expires is not dragged
    /// out, and says why: a copy would outlive it (`docs/design/drag-and-drop.md`, section 8).
    pub fn drag_source(&self, id: u64) -> gtk::DragSource {
        let source = gtk::DragSource::builder().actions(gtk::gdk::DragAction::COPY).build();
        let tools = self.clone();
        source.connect_prepare(move |_, _, _| {
            let expires = tools.entries.borrow().get(&id).and_then(|entry| entry.expires);
            if let Some(until) = expires {
                tools.window.toast(&cera_core::reading::expiring_drag(&crate::attachments::when_long(until), false));
                return None;
            }
            let account = Arc::clone(&tools.account);
            let make: crate::attachments::Make = Box::new(move || {
                let account = Arc::clone(&account);
                Box::pin(async move {
                    account.stage_message_eml(id, &crate::attachments::staging()).await.map_err(|error| crate::attachments::words(&error))
                })
            });
            Some(crate::attachments::Staged::new(make).upcast::<gtk::gdk::ContentProvider>())
        });
        source
    }

    /// The buttons of message `row`'s head: Reply, Reply All and Forward (a draft has none: a reply is never to a draft),
    /// the sun or moon switch, then the "…" menu. The switch shows only in the dark style, once the body is shown.
    pub fn head_buttons(&self, row: &MessageRow) -> HeadButtons {
        let id = row.id;
        let shield = crate::shield::Shield::new();
        let lock = crate::lock::Lock::new();
        self.entries.borrow_mut().insert(id, Entry {
                row: row.clone(),
                expires: None,
                showing: None,
                light: false,
                reload: None,
                watchers: Vec::new(),
                offers: Vec::new(),
                body: glib::WeakRef::new(),
                shield: shield.clone(),
                lock: lock.clone(),
            });
        {
            let (account, entries) = (Arc::clone(&self.account), Rc::downgrade(&self.entries));
            tasks::run(async move { account.message_expires(id).await.ok().flatten() }, move |expires| {
                if let Some(entries) = entries.upgrade()
                    && let Some(entry) = entries.borrow_mut().get_mut(&id)
                {
                    entry.expires = expires;
                }
            });
        }
        // The background's switcher of three (DESIGN.md, "Message backgrounds"): its icon is what the message shows, the
        // sun while light and the moon while dark, and its menu the three, the one chosen marked.
        let switch = gtk::MenuButton::builder().valign(gtk::Align::Center).visible(false).build();
        switch.add_css_class("flat");
        switch.add_css_class("circular");
        switch.set_menu_model(Some(&backgrounds_section()));
        // What the switch looks like follows the message's state and the style; held weakly, so neither outlives the other.
        let entries = Rc::downgrade(&self.entries);
        let weak = switch.downgrade();
        let chosen = gio::SimpleAction::new_stateful("background", Some(glib::VariantTy::STRING), &Background::Standard.key().to_variant());
        let weak_chosen = chosen.downgrade();
        let look: Rc<dyn Fn()> = Rc::new(move || {
            let (Some(entries), Some(switch)) = (entries.upgrade(), weak.upgrade()) else { return };
            let state = entries
                .borrow()
                .get(&id)
                .and_then(|entry| entry.showing.map(|showing| (entry.light, showing.background)));
            switch.set_visible(state.is_some() && adw::StyleManager::default().is_dark());
            let (light, background) = state.unwrap_or((true, Background::Standard));
            if let Some(chosen) = weak_chosen.upgrade() {
                chosen.set_state(&background.key().to_variant());
            }
            let (icon, shown) = if light { ("weather-clear-symbolic", "light") } else { ("weather-clear-night-symbolic", "dark") };
            switch.set_icon_name(icon);
            switch.set_tooltip_text(Some(&crate::tooltips::mail("light-or-dark", "Message Background")));
            let words = format!("Message background: {}, shown {shown}", background.title());
            switch.update_property(&[gtk::accessible::Property::Label(&words)]);
        });
        if let Some(entry) = self.entries.borrow_mut().get_mut(&id) {
            entry.watchers.push(Rc::clone(&look));
        }
        let style = adw::StyleManager::default();
        let handler = {
            let look = Rc::clone(&look);
            style.connect_dark_notify(move |_| look())
        };
        let handler = std::cell::Cell::new(Some(handler));
        switch.connect_destroy(move |_| {
            if let Some(handler) = handler.take() {
                adw::StyleManager::default().disconnect(handler);
            }
        });

        let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").valign(gtk::Align::Center).build();
        menu.add_css_class("flat");
        menu.add_css_class("circular");
        menu.set_tooltip_text(Some("More"));
        menu.update_property(&[gtk::accessible::Property::Label("More actions for this message")]);
        let group = gio::SimpleActionGroup::new();
        for (name, tool) in Tool::ALL {
            let action = gio::SimpleAction::new(name, None);
            let tools = self.clone();
            action.connect_activate(move |_, _| tools.run(tool, id));
            group.add_action(&action);
        }
        for name in OWN {
            let action = gio::SimpleAction::new(name, None);
            let tools = self.clone();
            action.connect_activate(move |_, _| tools.act(id, name));
            group.add_action(&action);
        }
        {
            let tools = self.clone();
            let body = gio::SimpleAction::new("body", Some(glib::VariantTy::STRING));
            body.connect_activate(move |_, target| {
                if let Some(act) = target.and_then(|target| target.str()).and_then(BodyAct::parse) {
                    tools.do_offer(id, act);
                }
            });
            group.add_action(&body);
        }
        {
            let tools = self.clone();
            chosen.connect_activate(move |_, target| {
                if let Some(background) = target.and_then(|target| target.str()).and_then(Background::parse) {
                    tools.choose(id, background);
                }
            });
        }
        group.add_action(&chosen);
        let answers = {
            let tools = self.clone();
            Answers::new(move |how| tools.answer(how, id))
        };
        answers.add_to(&group);
        // Reply All answers someone Reply does not only where the message had others besides its sender and the account.
        answers.set_others(cera_core::mail::has_others_to_reply_to(&row.from, &row.recipients, &[]));
        if !row.draft {
            let (answers, row) = (answers.clone(), row.clone());
            self.with_own(move |own| answers.set_others(cera_core::mail::has_others_to_reply_to(&row.from, &row.recipients, own)));
        }
        menu.insert_action_group("message", Some(&group));
        switch.insert_action_group("message", Some(&group));
        {
            let (tools, draft) = (self.clone(), row.draft);
            // In the one order of a message's actions (`cera_core::one_list::MESSAGE_ACTIONS`): the answers; the mark;
            // Move to… and Label As…; the message's tools and its background; Archive and Move to Trash together;
            // Delete Forever… last, alone.
            let (watched, sizes) = (std::cell::Cell::new(false), Rc::new(MenuSizes::default()));
            menu.set_create_popup_func(move |button| {
                let model = gio::Menu::new();
                if !draft {
                    model.append_section(None, &Answers::menu_section());
                }
                let offered = tools.offered(id);
                let section = |names: &[&str]| {
                    let section = gio::Menu::new();
                    for name in names.iter().filter(|name| offered.contains(name)) {
                        let title = cera_core::commands::definition(name).map_or(*name, |definition| definition.title);
                        section.append(Some(title), Some(&format!("message.{name}")));
                    }
                    section
                };
                for names in [&["mark-read", "mark-unread"][..], &["move-to", "label-as"]] {
                    let made = section(names);
                    if made.n_items() > 0 {
                        model.append_section(None, &made);
                    }
                }
                // What the body offers (Load Remote Content, Show Pictures in the Message, Show or Hide Quoted Text),
                // beside the message's tools.
                let body = gio::Menu::new();
                for act in tools.offers(id) {
                    let item = gio::MenuItem::new(Some(act.title()), None);
                    item.set_action_and_target_value(Some("message.body"), Some(&act.key().to_variant()));
                    body.append_item(&item);
                }
                if body.n_items() > 0 {
                    model.append_section(None, &body);
                }
                let words = gio::Menu::new();
                words.append(Some("Show Headers"), Some("message.show-headers"));
                words.append(Some("Show Original"), Some("message.show-original"));
                words.append(Some("Save as File…"), Some("message.save-as-file"));
                words.append(Some("Print…"), Some("message.print"));
                model.append_section(None, &words);
                if adw::StyleManager::default().is_dark() && tools.background(id).is_some() {
                    model.append_section(Some("Background"), &backgrounds_section());
                }
                for names in [&["archive", "trash"][..], &["delete-forever"]] {
                    let made = section(names);
                    if made.n_items() > 0 {
                        model.append_section(None, &made);
                    }
                }
                button.set_menu_model(Some(&model));
                // The button gives its popover the side of its direction as it opens.
                if let Some(popover) = button.popover() {
                    button.set_direction(side_for(button.upcast_ref(), &popover, &sizes));
                    if !watched.replace(true) {
                        beside_when_cut(button, &popover, Rc::clone(&sizes));
                    }
                }
            });
        }
        HeadButtons { answers, badge: lock.badge.clone().upcast(), widgets: vec![lock.button.clone().upcast(), shield.button.clone().upcast(), switch.upcast(), menu.upcast()] }
    }
}

/// What `side_for` knows of a message's menu: its content's height as measured before it was last shown, and how much
/// taller it was when shown (1 before it has been).
#[derive(Default)]
struct MenuSizes {
    measured: std::cell::Cell<i32>,
    shown_over_measured: std::cell::Cell<Option<f64>>,
}

/// Where a message's menu opens from its button: below it where the window has room for the whole menu there, and
/// beside it, to its left, where it has not. The menu is taller than half a laptop's screen, and a popover keeps the
/// side it is given unless the other side holds it whole, cut to the screen with a scroll (a head low in the pane
/// opened its menu above or below and scrolled to reach Archive and Move to Trash); beside its button it slides along
/// the screen's height instead, whole.
fn side_for(button: &gtk::Widget, popover: &gtk::Popover, sizes: &MenuSizes) -> gtk::ArrowType {
    // The popover itself measures nothing before it is shown; its content does (the menu's scrolled window, whose own
    // content is the menu's height), if short of what is shown (on the lab's GNOME by a fifth): so it is scaled by
    // what the last showing found, and the first time `beside_when_cut` makes up the rest.
    let measured = std::iter::successors(popover.child(), gtk::Widget::first_child)
        .take(4)
        .map(|widget| widget.measure(gtk::Orientation::Vertical, -1).1)
        .max()
        .unwrap_or(0);
    sizes.measured.set(measured);
    let tall = (f64::from(measured) * sizes.shown_over_measured.get().unwrap_or(1.0)).ceil() as i32;
    let Some(root) = button.root() else { return gtk::ArrowType::Down };
    let below = button
        .compute_point(&root, &gtk::graphene::Point::new(0.0, button.height() as f32))
        .map_or(0, |bottom| root.height() - bottom.y() as i32);
    // The popover's frame, its padding and margin, comes on top of its content.
    const FRAME: i32 = 60;
    if tall + FRAME <= below { gtk::ArrowType::Down } else { gtk::ArrowType::Left }
}

/// A message's menu shown cut, scrolling, goes beside its button, where it slides along the screen's height whole; and
/// how much taller it is shown than `side_for` measured it is kept for the next time.
fn beside_when_cut(button: &gtk::MenuButton, popover: &gtk::Popover, sizes: Rc<MenuSizes>) {
    let Some(scrolled) = popover.child().and_downcast::<gtk::ScrolledWindow>() else { return };
    let (button, popover) = (button.downgrade(), popover.downgrade());
    scrolled.vadjustment().connect_changed(move |adjustment| {
        let (Some(button), Some(popover)) = (button.upgrade(), popover.upgrade()) else { return };
        if !popover.is_visible() || adjustment.page_size() <= 0.0 {
            return;
        }
        if sizes.measured.get() > 0 {
            sizes.shown_over_measured.set(Some((adjustment.upper() / f64::from(sizes.measured.get())).max(1.0)));
        }
        let cut = adjustment.page_size() + 0.5 < adjustment.upper();
        if cut && button.direction() != gtk::ArrowType::Left {
            button.set_direction(gtk::ArrowType::Left);
        }
    });
}

/// The background's three as radio items of the message's `background` action: Standard, Light, Dark.
fn backgrounds_section() -> gio::Menu {
    let section = gio::Menu::new();
    for background in Background::ALL {
        let item = gio::MenuItem::new(Some(background.title()), None);
        item.set_action_and_target_value(Some("message.background"), Some(&background.key().to_variant()));
        section.append_item(&item);
    }
    section
}

/// Where what was chosen for each sender is kept: in the data folder.
fn by_sender_path() -> Option<std::path::PathBuf> {
    cera_linux::paths::paths().map(|paths| paths.data.join(cera_core::bodies::BACKGROUNDS_FILE))
}

thread_local! {
    static BY_SENDER: RefCell<Option<BySender>> = const { RefCell::new(None) };
}

/// The background last chosen on a message from `sender`, else Standard: read once from the data folder.
pub fn remembered(sender: &str) -> Background {
    BY_SENDER.with(|kept| {
        kept.borrow_mut().get_or_insert_with(|| by_sender_path().map(|path| BySender::load(&path)).unwrap_or_default()).get(sender)
    })
}

/// Keeps `background` for `sender` (Standard forgets the sender), on disk at once.
fn remember(sender: &str, background: Background) {
    remembered(sender);
    let changed = BY_SENDER.with(|kept| kept.borrow_mut().as_mut().map(|kept| kept.set(sender, background).then(|| kept.clone())));
    if let (Some(Some(kept)), Some(path)) = (changed, by_sender_path())
        && let Err(error) = kept.save(&path)
    {
        glib::g_warning!("cera", "Cera could not keep a sender's message background: {error}");
    }
}

/// Adds the window's actions for the tools (disabled until a conversation is shown): the keys, the menu and Go To run
/// them on the conversation's newest message.
pub fn add_actions(window: &MailWindow) {
    for (name, tool) in Tool::ALL {
        let action = gio::SimpleAction::new(name, None);
        action.set_enabled(false);
        let this = window.clone();
        action.connect_activate(move |_, _| this.with_conversation(|view| {
            if let Some(&newest) = view.messages().first() {
                view.tools().run(tool, newest);
            } else {
                this.toast("The conversation is still opening");
            }
        }));
        window.window().add_action(&action);
    }
}

/// The window's tool actions, by name.
pub use cera_core::mail_window::MESSAGE_TOOLS as ACTIONS;

/// The most of a message's text the dialog shows (the core's limit).
use cera_core::reading::MOST_SHOWN;

/// Show Headers (`original` false) or Show Original: the message's own text, read from the store, in a dialog with Copy.
fn show_text(window: &MailWindow, account: &Arc<OpenAccount>, id: u64, title: &str, original: bool) {
    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let copy = gtk::Button::with_label("Copy");
    copy.set_sensitive(false);
    header.pack_start(&copy);
    toolbar.add_top_bar(&header);
    let view = gtk::TextView::builder()
        .editable(false)
        .cursor_visible(false)
        .monospace(true)
        .wrap_mode(if original { gtk::WrapMode::Char } else { gtk::WrapMode::WordChar })
        .top_margin(12)
        .bottom_margin(12)
        .left_margin(12)
        .right_margin(12)
        .build();
    view.update_property(&[gtk::accessible::Property::Label(title)]);
    let scrolled = gtk::ScrolledWindow::builder().child(&view).vexpand(true).build();
    toolbar.set_content(Some(&scrolled));
    let dialog = adw::Dialog::builder().title(title).content_width(760).content_height(560).child(&toolbar).build();
    {
        let view = view.clone();
        copy.connect_clicked(move |button| {
            let buffer = view.buffer();
            let (start, end) = buffer.bounds();
            button.clipboard().set_text(&buffer.text(&start, &end, false));
        });
    }
    dialog.present(Some(window.window()));
    let (account, shown, title) = (Arc::clone(account), window.clone(), title.to_owned());
    tasks::run(
        async move { if original { account.message_original(id).await } else { account.message_headers(id).await } },
        move |text| match text {
            Ok(text) => {
                let (shown, cut) = cera_core::reading::cut(&text, MOST_SHOWN);
                view.buffer().set_text(shown);
                if cut {
                    view.buffer().insert_at_cursor(cera_core::reading::CUT_NOTE);
                }
                copy.set_sensitive(true);
            }
            Err(error) => {
                dialog.close();
                shown.toast(&format!("The {} could not be read: {}", title.to_lowercase(), crate::sending::words(&error)));
            }
        },
    );
}

/// Save as File…: the message as an `.eml`. A message that expires asks first, since the saved copy will not.
fn save_as_file(window: &MailWindow, account: &Arc<OpenAccount>, id: u64, subject: &str) {
    let (reading, window, account, name) = (Arc::clone(account), window.clone(), Arc::clone(account), cera_core::forwarding::eml_name(subject));
    tasks::run(async move { reading.message_expires(id).await.ok().flatten() }, move |expires| {
        if expires.is_none() {
            choose(&window, &account, id, &name);
            return;
        }
        let (heading, body, cancel, save) = cera_core::reading::SAVE_A_COPY;
        let dialog = adw::AlertDialog::builder().heading(heading).body(body).build();
        dialog.add_responses(&[("cancel", cancel), ("save", save)]);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let parent = window.window().clone();
        dialog.connect_response(None, move |_, response| {
            if response == "save" {
                choose(&window, &account, id, &name);
            }
        });
        dialog.present(Some(&parent));
    });
}

/// The file chooser for the `.eml`, then the writing.
fn choose(window: &MailWindow, account: &Arc<OpenAccount>, id: u64, name: &str) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Messages (.eml)"));
    filter.add_suffix("eml");
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder().title("Save as File").accept_label("Save").initial_name(name).filters(&filters).modal(true).build();
    let (window, account) = (window.clone(), Arc::clone(account));
    dialog.save(Some(&window.window().clone()), gio::Cancellable::NONE, move |chosen| {
        let path = match chosen {
            Ok(file) => file.path(),
            Err(error) => {
                if !error.matches(gtk::DialogError::Dismissed) && !error.matches(gtk::DialogError::Cancelled) {
                    window.toast(&format!("The file chooser did not open: {}", error.message()));
                }
                None
            }
        };
        let Some(path) = path else { return };
        window.toast("Saving the message…");
        let toasts = window.clone();
        tasks::run(async move { account.save_message_as_file(id, &path).await.map(|()| path) }, move |saved| match saved {
            Ok(path) => toasts.toast(&format!("Saved {}", path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default())),
            Err(error) => toasts.toast(&format!("The message was not saved: {}", crate::attachments::words(&error))),
        });
    });
}

/// Print…: message `row` as the store holds its body, shown as `showing` says but light, as paper is; the window's own
/// colours, which a body on its background takes on the screen, are never printed. A body the store has is read from it,
/// asking Proton nothing.
fn print(window: &MailWindow, account: &Arc<OpenAccount>, row: &MessageRow, showing: Showing) {
    let (reading, account, window, head, id) = (Arc::clone(account), Arc::clone(account), window.clone(), print_head(row), row.id);
    tasks::run(async move { reading.open(id, Showing { background: Background::Light, ..showing }).await }, move |opened| match opened {
        Ok(opened) => crate::body_view::BodyView::print(window.window(), account, id, &head, &opened.html),
        Err(error) => window.toast(&format!("The message could not be printed: {}", crate::sending::words(&error))),
    });
}

/// The head a printed message begins with: its subject, who it is from and to, and when.
fn print_head(row: &MessageRow) -> String {
    let escape = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let from = if row.from_name.is_empty() { escape(&row.from) } else { format!("{} &lt;{}&gt;", escape(&row.from_name), escape(&row.from)) };
    let when = glib::DateTime::from_unix_local(row.time as i64)
        .ok()
        .and_then(|time| time.format("%A %e %B %Y").ok().map(|day| format!("{}, {}", day.replace("  ", " ").trim(), crate::clock::clock_of(&time))))
        .unwrap_or_default();
    let to = if row.to.is_empty() { String::new() } else { format!("<div>To: {}</div>", escape(&row.to)) };
    format!(
        "<div style=\"font-family:sans-serif;font-size:11pt;color:#000;border-bottom:1px solid #888;margin:0 0 16px;padding:0 0 10px\">\
         <div style=\"font-size:14pt;font-weight:bold\">{}</div><div>From: {from}</div>{to}<div>{}</div></div>",
        escape(&row.subject),
        escape(&when)
    )
}
