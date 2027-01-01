//! GNOME's Meet window (DESIGN.md, "Proton Meet in Cera"; ROADMAP.md, "Proton Meet inside Cera", MN4): one meeting,
//! drawn as Cera's other windows are, from the rows the core makes of it (`cera_core::meeting::rows`), every word the
//! core's. A header like Cera's with the meeting's name as its title, its state under it and the Beta mark; then the
//! meeting as it stands: opening, the lobby (the name to join as, the microphone and camera, Join Meeting or Ask to
//! Join, the waiting room's and the lock's notes), the wait for the host, the meeting (who asks to come in, with Admit
//! and Deny; the grid of people, each a tile with their picture or camera; the chat beside it; mute and camera below),
//! and how it ended, with Close. Closing the window leaves the meeting, which ends the session's fork.
//!
//! The window acts only through the meeting's acts (`cera_core::meeting::Act`), handed to what runs it
//! ([`crate::meeting`]); pictures from the call come in through [`MeetWindow::show_picture`] (`crate::meet_media`).
//! No list here is a list Enter acts in: the people are tiles, the chat a log, and each request to come in has its two
//! buttons in sight (DESIGN.md, "What Go To is for, and its rules").

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::meeting::{Act, State};
use cera_wire::meeting::{Asking, ChatLine, Device, Lobby, MeetingHead, MeetingNote, MeetingPerson, MeetingRow, Waiting};
use gtk::{gdk, glib};

/// The window's look beyond Adwaita's: the Beta mark as a small outlined capsule in the accent (DESIGN.md, "The
/// switch": the tint's outline and text, not a button), a tile's dark ground and its outline while its person speaks.
pub const STYLE: &str = "
.meet-beta { border: 1px solid alpha(@accent_color, 0.8); color: @accent_color; border-radius: 999px; padding: 0 6px; font-size: 0.8em; font-weight: 600; }
.meet-tile { background: alpha(@view_fg_color, 0.08); border-radius: 12px; }
.meet-tile.speaking { box-shadow: inset 0 0 0 3px @accent_color; }
.meet-tile-name { background: alpha(black, 0.45); color: white; border-radius: 6px; padding: 2px 6px; }
.meet-line-state { font-size: 0.85em; }
";

/// What a window hands its meeting: an act, for the meeting the window shows.
pub type Acts = Rc<dyn Fn(Act)>;

/// A person's tile in the grid.
struct Tile {
    child: gtk::FlowBoxChild,
    frame: gtk::Box,
    picture: gtk::Picture,
    avatar: adw::Avatar,
    name: gtk::Label,
    microphone: gtk::Image,
    /// The person's ID in the meeting, for the pictures their camera sends.
    id: String,
    /// The tile is the person's own, and their camera is on, as the rows said last.
    me: Cell<bool>,
    camera: Cell<bool>,
}

struct Parts {
    window: adw::ApplicationWindow,
    title: adw::WindowTitle,
    beta: gtk::Label,
    leave: gtk::Button,
    chat_shown: gtk::ToggleButton,
    stack: gtk::Stack,
    opening: gtk::Label,
    // The lobby.
    lobby_who: gtk::Label,
    lobby_notes: gtk::Label,
    name: adw::EntryRow,
    microphone_row: adw::SwitchRow,
    camera_row: adw::SwitchRow,
    join: gtk::Button,
    encrypted: gtk::Label,
    /// The lobby's name, microphone and camera were drawn once: after that they are the person's.
    lobby_drawn: Cell<bool>,
    // The wait.
    waiting: gtk::Label,
    cancel: gtk::Button,
    // In the meeting.
    asking: gtk::ListBox,
    grid: gtk::FlowBox,
    tiles: RefCell<Vec<Tile>>,
    split: adw::OverlaySplitView,
    chat_title: gtk::Label,
    chat: gtk::ListBox,
    chat_keys: RefCell<Vec<String>>,
    chat_scroll: gtk::ScrolledWindow,
    say: gtk::Entry,
    microphone: gtk::ToggleButton,
    camera: gtk::ToggleButton,
    /// What the toggles show, so a change drawn from the rows is not taken for the person's.
    drawing: Cell<bool>,
    // The end.
    ended: adw::StatusPage,
    close: gtk::Button,
    /// The last picture from each person's camera, by their ID in the meeting; the person's own under "me".
    pictures: RefCell<HashMap<String, gdk::Texture>>,
    acts: Acts,
    /// The meeting has ended: closing the window asks nothing more of it.
    over: Cell<bool>,
}

/// A meeting's window.
#[derive(Clone)]
pub struct MeetWindow {
    parts: Rc<Parts>,
}

fn label(classes: &[&str]) -> gtk::Label {
    let label = gtk::Label::builder().wrap(true).justify(gtk::Justification::Center).build();
    for class in classes {
        label.add_css_class(class);
    }
    label
}

fn centred(child: &impl IsA<gtk::Widget>) -> adw::Clamp {
    adw::Clamp::builder().maximum_size(420).valign(gtk::Align::Center).child(child).build()
}

impl MeetWindow {
    /// A window for a meeting, its acts handed to `acts`, one of `app`'s windows (none in a test).
    pub fn new(app: Option<&adw::Application>, acts: Acts) -> Self {
        let window = adw::ApplicationWindow::builder().default_width(960).default_height(640).build();
        window.set_application(app);
        window.set_size_request(360, 360);
        crate::icons::show_in_window(window.upcast_ref(), cera_core::app_icon::Launcher::Mail);
        let title = adw::WindowTitle::new(cera_core::meeting::words::TITLE, "");
        let beta = gtk::Label::new(Some(cera_core::meet::words::BETA));
        beta.add_css_class("meet-beta");
        beta.set_valign(gtk::Align::Center);
        let heading = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        heading.append(&title);
        heading.append(&beta);
        let header = adw::HeaderBar::builder().title_widget(&heading).build();
        let leave = gtk::Button::with_label(cera_core::meeting::words::LEAVE);
        leave.add_css_class("destructive-action");
        header.pack_end(&leave);
        let chat_shown = gtk::ToggleButton::builder().icon_name("chat-symbolic").visible(false).build();
        header.pack_end(&chat_shown);

        let stack = gtk::Stack::builder().transition_type(gtk::StackTransitionType::Crossfade).build();

        // Opening.
        let opening = label(&["title-4"]);
        let spinner = adw::Spinner::builder().width_request(32).height_request(32).build();
        let opening_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).valign(gtk::Align::Center).build();
        opening_box.append(&spinner);
        opening_box.append(&opening);
        stack.add_named(&centred(&opening_box), Some("opening"));

        // The lobby.
        let lobby_who = label(&["title-2"]);
        let lobby_notes = label(&["dim-label"]);
        let name = adw::EntryRow::new();
        let microphone_row = adw::SwitchRow::new();
        let camera_row = adw::SwitchRow::new();
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.add_css_class("boxed-list");
        list.append(&name);
        list.append(&microphone_row);
        list.append(&camera_row);
        let join = gtk::Button::builder().halign(gtk::Align::Center).build();
        join.add_css_class("suggested-action");
        join.add_css_class("pill");
        let encrypted = label(&["dim-label", "caption"]);
        let lobby = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).margin_top(24).margin_bottom(24).margin_start(12).margin_end(12).build();
        for child in [lobby_who.upcast_ref::<gtk::Widget>(), lobby_notes.upcast_ref(), list.upcast_ref(), join.upcast_ref(), encrypted.upcast_ref()] {
            lobby.append(child);
        }
        stack.add_named(&gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&centred(&lobby)).build(), Some("lobby"));

        // The wait for the host.
        let waiting = label(&["title-4"]);
        let cancel = gtk::Button::builder().halign(gtk::Align::Center).build();
        cancel.add_css_class("pill");
        let wait_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).valign(gtk::Align::Center).build();
        wait_box.append(&adw::Spinner::builder().width_request(32).height_request(32).build());
        wait_box.append(&waiting);
        wait_box.append(&cancel);
        stack.add_named(&centred(&wait_box), Some("waiting"));

        // In the meeting: who asks to come in, the grid, the bar below, the chat beside.
        let asking = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).margin_start(12).margin_end(12).margin_top(12).visible(false).build();
        asking.add_css_class("boxed-list");
        let grid = gtk::FlowBox::builder()
            .selection_mode(gtk::SelectionMode::None)
            .homogeneous(true)
            .min_children_per_line(1)
            .max_children_per_line(4)
            .row_spacing(8)
            .column_spacing(8)
            .margin_start(12)
            .margin_end(12)
            .margin_top(12)
            .margin_bottom(12)
            .valign(gtk::Align::Center)
            .build();
        grid.set_focusable(false);
        let microphone = gtk::ToggleButton::builder().icon_name("audio-input-microphone-symbolic").build();
        let camera = gtk::ToggleButton::builder().icon_name("camera-web-symbolic").build();
        for button in [&microphone, &camera] {
            button.add_css_class("circular");
            button.add_css_class("flat");
        }
        let bar = gtk::Box::builder().spacing(12).halign(gtk::Align::Center).margin_top(6).margin_bottom(12).build();
        bar.append(&microphone);
        bar.append(&camera);
        let stage = gtk::Box::new(gtk::Orientation::Vertical, 0);
        stage.append(&asking);
        stage.append(&gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).child(&grid).build());
        stage.append(&bar);
        let chat_title = gtk::Label::builder().xalign(0.0).margin_start(12).margin_top(12).margin_bottom(6).build();
        chat_title.add_css_class("heading");
        let chat = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        chat.add_css_class("navigation-sidebar");
        chat.set_focusable(false);
        let chat_scroll = gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).child(&chat).build();
        let say = gtk::Entry::builder().margin_start(12).margin_end(12).margin_bottom(12).margin_top(6).build();
        let pane = gtk::Box::new(gtk::Orientation::Vertical, 0);
        pane.append(&chat_title);
        pane.append(&chat_scroll);
        pane.append(&say);
        let split = adw::OverlaySplitView::builder().sidebar_position(gtk::PackType::End).content(&stage).sidebar(&pane).show_sidebar(false).build();
        stack.add_named(&split, Some("in"));

        // The end.
        let close = gtk::Button::builder().halign(gtk::Align::Center).build();
        close.add_css_class("pill");
        let ended = adw::StatusPage::builder().icon_name("call-stop-symbolic").child(&close).build();
        stack.add_named(&ended, Some("ended"));

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&stack));
        window.set_content(Some(&toolbar));
        // Narrow, the chat lies over the meeting rather than beside it.
        let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(adw::BreakpointConditionLengthType::MaxWidth, 640.0, adw::LengthUnit::Sp));
        narrow.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(narrow);

        let parts = Rc::new(Parts {
            window,
            title,
            beta,
            leave,
            chat_shown,
            stack,
            opening,
            lobby_who,
            lobby_notes,
            name,
            microphone_row,
            camera_row,
            join,
            encrypted,
            lobby_drawn: Cell::new(false),
            waiting,
            cancel,
            asking,
            grid,
            tiles: RefCell::default(),
            split,
            chat_title,
            chat,
            chat_keys: RefCell::default(),
            chat_scroll,
            say,
            microphone,
            camera,
            drawing: Cell::new(false),
            ended,
            close,
            pictures: RefCell::default(),
            acts,
            over: Cell::new(false),
        });
        let window = Self { parts };
        window.connect();
        window
    }

    fn connect(&self) {
        let parts = &self.parts;
        let weak = Rc::downgrade(parts);
        let with = move |then: fn(&Rc<Parts>)| {
            let weak = weak.clone();
            move || {
                if let Some(parts) = weak.upgrade() {
                    then(&parts);
                }
            }
        };
        let leave = with(|parts| (parts.acts)(Act::Leave));
        parts.leave.connect_clicked(move |_| leave());
        let cancel = with(|parts| (parts.acts)(Act::Leave));
        parts.cancel.connect_clicked(move |_| cancel());
        let close = with(|parts| parts.window.close());
        parts.close.connect_clicked(move |_| close());
        let join = with(|parts| {
            let name = parts.name.text().trim().to_owned();
            (parts.acts)(Act::Join { name, microphone: parts.microphone_row.is_active(), camera: parts.camera_row.is_active() });
        });
        parts.join.connect_clicked(move |_| join());
        // Return in the name joins, as the lobby's one button.
        let joined = with(|parts| parts.join.emit_clicked());
        parts.name.connect_entry_activated(move |_| joined());
        let said = with(|parts| {
            let text = parts.say.text().trim().to_owned();
            if !text.is_empty() {
                (parts.acts)(Act::Say(text));
                parts.say.set_text("");
            }
        });
        parts.say.connect_activate(move |_| said());
        let microphone = with(|parts| {
            if !parts.drawing.get() {
                (parts.acts)(Act::Mute { device: Device::Microphone, muted: !parts.microphone.is_active() });
            }
        });
        parts.microphone.connect_toggled(move |_| microphone());
        let camera = with(|parts| {
            if !parts.drawing.get() {
                (parts.acts)(Act::Mute { device: Device::Camera, muted: !parts.camera.is_active() });
            }
        });
        parts.camera.connect_toggled(move |_| camera());
        parts.chat_shown.bind_property("active", &parts.split, "show-sidebar").bidirectional().sync_create().build();
        // Closing the window leaves the meeting (its session's fork ended); an ended meeting's window just closes.
        let weak = Rc::downgrade(parts);
        parts.window.connect_close_request(move |_| {
            if let Some(parts) = weak.upgrade()
                && !parts.over.get()
            {
                (parts.acts)(Act::Leave);
            }
            glib::Propagation::Proceed
        });
    }

    pub fn window(&self) -> &adw::ApplicationWindow {
        &self.parts.window
    }

    pub fn present(&self) {
        self.parts.window.present();
    }

    /// Draws the meeting as `state` stands, in the core's rows.
    pub fn show(&self, state: &State) {
        let rows = cera_core::meeting::rows(state, &|at_ms| {
            glib::DateTime::from_unix_local((at_ms / 1000) as i64).map(|time| crate::clock::clock_of(&time)).unwrap_or_default()
        });
        self.draw(&rows, state.ended());
    }

    /// Draws `rows` (`cera_core::meeting::rows`): the head first, then what the meeting's phase shows.
    pub fn draw(&self, rows: &[MeetingRow], ended: bool) {
        let parts = &self.parts;
        parts.over.set(ended);
        let mut people = Vec::new();
        let mut lines = Vec::new();
        let mut asking = Vec::new();
        let mut page = "opening";
        for row in rows {
            match row {
                MeetingRow::Head(head) => self.head(head),
                MeetingRow::Lobby(lobby) => {
                    page = "lobby";
                    self.lobby(lobby, rows);
                }
                MeetingRow::Waiting(waiting) => {
                    page = "waiting";
                    self.waiting(waiting);
                }
                MeetingRow::Note(note) => {
                    page = "ended";
                    self.note(note);
                }
                MeetingRow::Asking(row) => asking.push(row),
                MeetingRow::Person(row) => people.push(row),
                MeetingRow::Line(row) => lines.push(row),
            }
        }
        if let Some(MeetingRow::Head(head)) = rows.first()
            && head.joined
        {
            page = "in";
        }
        if page == "in" {
            self.asking(&asking);
            self.people(&people);
            self.chat(&lines);
        }
        if parts.stack.visible_child_name().as_deref() != Some(page) {
            parts.stack.set_visible_child_name(page);
            if page == "lobby" {
                parts.name.grab_focus();
            } else if page == "in" {
                parts.say.grab_focus();
            }
        }
    }

    fn head(&self, head: &MeetingHead) {
        let parts = &self.parts;
        parts.title.set_title(&head.title);
        parts.title.set_subtitle(&head.status);
        parts.window.set_title(Some(&head.title));
        parts.beta.set_label(&head.beta);
        parts.leave.set_visible(head.leave.is_some() && head.joined);
        if let Some(leave) = &head.leave {
            parts.leave.set_label(leave);
        }
        parts.opening.set_label(&head.status);
        parts.chat_shown.set_visible(head.joined);
        parts.chat_shown.set_tooltip_text(Some(&head.chat));
        parts.chat_title.set_label(&head.chat);
        parts.say.set_placeholder_text(Some(&head.chat_placeholder));
        parts.drawing.set(true);
        parts.microphone.set_active(head.microphone_on);
        parts.camera.set_active(head.camera_on);
        parts.drawing.set(false);
        parts.microphone.set_icon_name(if head.microphone_on { "audio-input-microphone-symbolic" } else { "microphone-disabled-symbolic" });
        parts.camera.set_icon_name(if head.camera_on { "camera-web-symbolic" } else { "camera-disabled-symbolic" });
        parts.microphone.set_tooltip_text(Some(&head.microphone));
        parts.camera.set_tooltip_text(Some(&head.camera));
        parts.microphone.update_property(&[gtk::accessible::Property::Label(&head.microphone)]);
        parts.camera.update_property(&[gtk::accessible::Property::Label(&head.camera)]);
        if !parts.lobby_drawn.get() {
            parts.microphone_row.set_active(head.microphone_on);
            parts.camera_row.set_active(head.camera_on);
        }
    }

    fn lobby(&self, lobby: &Lobby, rows: &[MeetingRow]) {
        let parts = &self.parts;
        parts.lobby_who.set_label(&lobby.who);
        let notes: Vec<&str> = [lobby.waiting_room.as_deref(), lobby.locked.as_deref()].into_iter().flatten().collect();
        parts.lobby_notes.set_label(&notes.join("\n"));
        parts.lobby_notes.set_visible(!notes.is_empty());
        parts.name.set_title(&lobby.name_label);
        parts.microphone_row.set_title(&lobby.microphone);
        parts.camera_row.set_title(&lobby.camera);
        parts.join.set_label(&lobby.join);
        parts.encrypted.set_label(&lobby.encrypted);
        if !parts.lobby_drawn.get() {
            parts.name.set_text(&lobby.name);
            if let Some(MeetingRow::Head(head)) = rows.first() {
                parts.microphone_row.set_active(head.microphone_on);
                parts.camera_row.set_active(head.camera_on);
            }
            parts.lobby_drawn.set(true);
        }
    }

    fn waiting(&self, waiting: &Waiting) {
        self.parts.waiting.set_label(&waiting.words);
        self.parts.cancel.set_label(&waiting.cancel);
    }

    fn note(&self, note: &MeetingNote) {
        let parts = &self.parts;
        parts.ended.set_title(&note.title);
        parts.ended.set_description((!note.words.is_empty()).then_some(note.words.as_str()));
        parts.close.set_label(&note.close);
        parts.close.grab_focus();
    }

    fn asking(&self, asking: &[&Asking]) {
        let list = &self.parts.asking;
        while let Some(child) = list.first_child() {
            list.remove(&child);
        }
        for row in asking {
            let line = adw::ActionRow::builder().title(&row.words).build();
            let deny = gtk::Button::builder().label(&row.deny).valign(gtk::Align::Center).build();
            let admit = gtk::Button::builder().label(&row.admit).valign(gtk::Align::Center).build();
            admit.add_css_class("suggested-action");
            deny.update_property(&[gtk::accessible::Property::Label(&row.deny_spoken)]);
            admit.update_property(&[gtk::accessible::Property::Label(&row.admit_spoken)]);
            let acts = Rc::clone(&self.parts.acts);
            let request = row.request.clone();
            deny.connect_clicked(move |_| acts(Act::Deny(request.clone())));
            let acts = Rc::clone(&self.parts.acts);
            let request = row.request.clone();
            admit.connect_clicked(move |_| acts(Act::Admit(request.clone())));
            line.add_suffix(&deny);
            line.add_suffix(&admit);
            list.append(&line);
        }
        list.set_visible(!asking.is_empty());
    }

    fn people(&self, people: &[&MeetingPerson]) {
        let parts = &self.parts;
        let mut tiles = parts.tiles.borrow_mut();
        // Those gone leave the grid; the rest keep their tiles (and their pictures) in the rows' order.
        tiles.retain(|tile| {
            let here = people.iter().any(|person| person.id == tile.id);
            if !here {
                parts.grid.remove(&tile.child);
            }
            here
        });
        for (at, person) in people.iter().enumerate() {
            let index = match tiles.iter().position(|tile| tile.id == person.id) {
                Some(index) => index,
                None => {
                    let tile = tile(&person.id);
                    parts.grid.insert(&tile.child, at as i32);
                    tiles.push(tile);
                    tiles.len() - 1
                }
            };
            let tile = &tiles[index];
            if tile.child.index() != at as i32 {
                parts.grid.remove(&tile.child);
                parts.grid.insert(&tile.child, at as i32);
            }
            let shown = if person.tag.is_empty() { person.name.clone() } else { format!("{} ({})", person.name, person.tag) };
            tile.name.set_label(&shown);
            tile.avatar.set_text(Some(&person.name));
            tile.microphone.set_visible(!person.microphone_on);
            tile.child.update_property(&[gtk::accessible::Property::Label(&person.spoken)]);
            if person.speaking {
                tile.frame.add_css_class("speaking");
            } else {
                tile.frame.remove_css_class("speaking");
            }
            tile.me.set(person.me);
            tile.camera.set(person.camera_on);
            let key = if person.me { "me" } else { person.id.as_str() };
            let picture = person.camera_on.then(|| parts.pictures.borrow().get(key).cloned()).flatten();
            tile.picture.set_paintable(picture.as_ref());
            tile.picture.set_visible(picture.is_some());
            tile.avatar.set_visible(picture.is_none());
        }
    }

    fn chat(&self, lines: &[&ChatLine]) {
        let parts = &self.parts;
        let keys: Vec<String> = lines.iter().map(|line| format!("{}|{}", line.key, line.state.clone().unwrap_or_default())).collect();
        if *parts.chat_keys.borrow() == keys {
            return;
        }
        let at_end = {
            let adjustment = parts.chat_scroll.vadjustment();
            adjustment.value() + adjustment.page_size() >= adjustment.upper() - 4.0
        };
        while let Some(child) = parts.chat.first_child() {
            parts.chat.remove(&child);
        }
        for line in lines {
            let from = gtk::Label::builder().label(format!("{}  {}", line.from, line.time)).xalign(0.0).build();
            from.add_css_class("caption-heading");
            let text = gtk::Label::builder().label(&line.text).xalign(0.0).wrap(true).wrap_mode(gtk::pango::WrapMode::WordChar).selectable(true).build();
            let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).margin_top(4).margin_bottom(4).build();
            body.append(&from);
            body.append(&text);
            if let Some(state) = &line.state {
                let state = gtk::Label::builder().label(state).xalign(0.0).build();
                state.add_css_class("dim-label");
                state.add_css_class("meet-line-state");
                body.append(&state);
            }
            let row = gtk::ListBoxRow::builder().child(&body).activatable(false).selectable(false).build();
            row.set_focusable(false);
            parts.chat.append(&row);
        }
        *parts.chat_keys.borrow_mut() = keys;
        if at_end {
            let scroll = parts.chat_scroll.clone();
            glib::idle_add_local_once(move || {
                let adjustment = scroll.vadjustment();
                adjustment.set_value(adjustment.upper());
            });
        }
    }

    /// Shows `picture` as the camera of the person `id` in the meeting ("me" for the person's own), until the next.
    // The call's pictures come only where Meet is built in (`crate::meet_media`).
    #[cfg_attr(not(feature = "meet"), allow(dead_code))]
    pub fn show_picture(&self, id: &str, picture: gdk::Texture) {
        let parts = &self.parts;
        parts.pictures.borrow_mut().insert(id.to_owned(), picture.clone());
        for tile in parts.tiles.borrow().iter().filter(|tile| tile.id == id || (id == "me" && tile.me.get())) {
            tile.picture.set_paintable(Some(&picture));
            tile.picture.set_visible(tile.camera.get());
            tile.avatar.set_visible(!tile.camera.get());
        }
    }

    /// Forgets the picture of `id` (their camera stopped): their tile shows their initials again.
    // The call's pictures come only where Meet is built in (`crate::meet_media`).
    #[cfg_attr(not(feature = "meet"), allow(dead_code))]
    pub fn forget_picture(&self, id: &str) {
        self.parts.pictures.borrow_mut().remove(id);
        for tile in self.parts.tiles.borrow().iter().filter(|tile| tile.id == id) {
            tile.picture.set_paintable(None::<&gdk::Paintable>);
            tile.picture.set_visible(false);
            tile.avatar.set_visible(true);
        }
    }
}

fn tile(id: &str) -> Tile {
    let picture = gtk::Picture::builder().content_fit(gtk::ContentFit::Cover).hexpand(true).vexpand(true).visible(false).build();
    let avatar = adw::Avatar::builder().size(72).show_initials(true).halign(gtk::Align::Center).valign(gtk::Align::Center).build();
    let name = gtk::Label::builder().ellipsize(gtk::pango::EllipsizeMode::End).build();
    name.add_css_class("meet-tile-name");
    let microphone = gtk::Image::from_icon_name("microphone-disabled-symbolic");
    microphone.add_css_class("meet-tile-name");
    let foot = gtk::Box::builder().spacing(6).halign(gtk::Align::Start).valign(gtk::Align::End).margin_start(8).margin_bottom(8).build();
    foot.append(&microphone);
    foot.append(&name);
    let overlay = gtk::Overlay::new();
    let under = gtk::Box::new(gtk::Orientation::Vertical, 0);
    under.append(&picture);
    under.append(&avatar);
    avatar.set_vexpand(true);
    overlay.set_child(Some(&under));
    overlay.add_overlay(&foot);
    let frame = gtk::Box::builder().overflow(gtk::Overflow::Hidden).width_request(200).height_request(150).build();
    frame.add_css_class("meet-tile");
    frame.append(&overlay);
    overlay.set_hexpand(true);
    let child = gtk::FlowBoxChild::builder().child(&frame).focusable(false).build();
    child.set_accessible_role(gtk::AccessibleRole::Group);
    Tile { child, frame, picture, avatar, name, microphone, id: id.to_owned(), me: Cell::new(false), camera: Cell::new(false) }
}

/// The open window of each meeting, by the meeting's key: the same meeting opened again comes forward.
pub fn window_of(key: &str) -> Option<MeetWindow> {
    WINDOWS.with_borrow(|windows| windows.get(key).cloned())
}

pub fn remember(key: &str, window: &MeetWindow) {
    WINDOWS.with_borrow_mut(|windows| windows.insert(key.to_owned(), window.clone()));
    let key = key.to_owned();
    window.window().connect_destroy(move |_| {
        WINDOWS.with_borrow_mut(|windows| windows.remove(&key));
    });
}

/// The window of the meeting open now, if any (one meeting at a time): where the call's pictures go.
// The call's pictures come only where Meet is built in (`crate::meet_media`).
#[cfg_attr(not(feature = "meet"), allow(dead_code))]
pub fn current() -> Option<MeetWindow> {
    WINDOWS.with_borrow(|windows| windows.values().next().cloned())
}

thread_local! {
    static WINDOWS: RefCell<HashMap<String, MeetWindow>> = RefCell::default();
}

/// Follows `state` on the main loop, drawing each change in `window`, until the meeting's state is gone.
pub fn follow(window: &MeetWindow, mut state: tokio::sync::watch::Receiver<Arc<State>>) {
    let weak = Rc::downgrade(&window.parts);
    window.show(&state.borrow_and_update());
    glib::spawn_future_local(async move {
        while state.changed().await.is_ok() {
            let Some(parts) = weak.upgrade() else { return };
            let now = state.borrow_and_update().clone();
            MeetWindow { parts }.show(&now);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_core::meeting::{Asking as Asks, Ending, Line, Person, Phase, Sent};

    fn state() -> State {
        let mut state = State::opening("user", "Jane Doe");
        state.title = Some("Design sync".to_owned());
        state
    }

    /// The window draws each phase from the core's rows: the lobby's words, the meeting's people, requests and chat,
    /// and the end's note; the acts it hands on are the person's.
    #[test]
    fn the_window_draws_the_meeting_from_the_cores_rows() {
        crate::gtk_test::run("the_window_draws_the_meeting_from_the_cores_rows", drawn);
    }

    fn drawn() {
        let acts: Rc<RefCell<Vec<Act>>> = Rc::default();
        let kept = Rc::clone(&acts);
        let window = MeetWindow::new(None, Rc::new(move |act| kept.borrow_mut().push(act)));
        let parts = Rc::clone(&window.parts);

        let mut now = state();
        window.show(&now);
        assert_eq!(parts.stack.visible_child_name().as_deref(), Some("opening"));
        assert_eq!(parts.opening.label(), "Opening the meeting…");

        now.phase = Phase::Lobby;
        now.count = Some(2);
        now.waiting_room = true;
        window.show(&now);
        assert_eq!(parts.stack.visible_child_name().as_deref(), Some("lobby"));
        assert_eq!(parts.title.title(), "Design sync");
        assert_eq!(parts.beta.label(), "Beta");
        assert_eq!(parts.join.label().as_deref(), Some("Ask to Join"));
        assert_eq!(parts.name.text(), "Jane Doe");
        parts.name.set_text("Jane");
        parts.camera_row.set_active(false);
        window.show(&now);
        assert_eq!(parts.name.text(), "Jane", "the name typed stays the person's");
        parts.join.emit_clicked();
        assert_eq!(acts.borrow().last(), Some(&Act::Join { name: "Jane".to_owned(), microphone: true, camera: false }));

        now.phase = Phase::Waiting;
        window.show(&now);
        assert_eq!(parts.stack.visible_child_name().as_deref(), Some("waiting"));
        parts.cancel.emit_clicked();
        assert_eq!(acts.borrow().last(), Some(&Act::Leave));

        now.phase = Phase::In;
        now.camera = false;
        now.people = vec![
            Person { id: "p1".to_owned(), me: true, microphone: true, ..Person::default() },
            Person { id: "p2".to_owned(), name: Some("Anna Berg".to_owned()), host: true, speaking: true, ..Person::default() },
        ];
        now.asking = vec![Asks { request: "r1".to_owned(), participant: "p9".to_owned(), name: Some("Bo".to_owned()) }];
        now.chat = vec![Line { id: "a".to_owned(), from: "p2".to_owned(), text: "Hello".to_owned(), at_ms: 0, mine: None }, Line {
            id: "b".to_owned(),
            from: "p1".to_owned(),
            text: "Hi".to_owned(),
            at_ms: 0,
            mine: Some(Sent::Failed),
        }];
        window.show(&now);
        assert_eq!(parts.stack.visible_child_name().as_deref(), Some("in"));
        assert_eq!(parts.title.subtitle(), "2 people");
        assert!(parts.leave.get_visible() && parts.chat_shown.get_visible());
        let tiles = parts.tiles.borrow();
        assert_eq!(tiles.iter().map(|tile| tile.name.label().to_string()).collect::<Vec<_>>(), ["Jane Doe (You)", "Anna Berg (Host)"]);
        assert!(tiles[1].frame.has_css_class("speaking"));
        assert!(tiles[1].microphone.get_visible(), "Anna's microphone is off");
        drop(tiles);
        assert!(parts.asking.get_visible());
        assert_eq!(parts.chat_keys.borrow().len(), 2);
        assert!(!parts.camera.is_active(), "the camera's toggle as the state says");
        parts.camera.set_active(true);
        assert_eq!(acts.borrow().last(), Some(&Act::Mute { device: Device::Camera, muted: false }));
        parts.say.set_text("  Thanks ");
        parts.say.emit_activate();
        assert_eq!(acts.borrow().last(), Some(&Act::Say("Thanks".to_owned())));
        assert_eq!(parts.say.text(), "");

        now.phase = Phase::Ended(Ending::HostEnded);
        window.show(&now);
        assert_eq!(parts.stack.visible_child_name().as_deref(), Some("ended"));
        assert_eq!(parts.ended.title(), "The host ended the meeting");
        let before = acts.borrow().len();
        window.window().close();
        assert_eq!(acts.borrow().len(), before, "an ended meeting's window closes asking nothing");
    }
}
