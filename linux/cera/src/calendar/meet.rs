//! Proton Meet links in the Calendar window (DESIGN.md, "Making and changing events"): the form's group (Add Proton
//! Meet Link, made at once; the link once made, with Join Meeting, Copy Link and Remove Meet Link; "A Proton Meet link
//! will be added" once the first attendee is, as Proton's setting asks, with Turn Off and Don't Add, the link made only
//! when the event is saved, so a form cancelled leaves nothing at Proton), and the meeting's line of the event's card
//! (`card_line`). What a link is and how it is made is the core's (`cera_core::calendar`, `create_meet_link`,
//! `adds_meet_link`); removing one only takes it out of the event, and Proton deletes the meeting itself.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::calendar::{CalendarSetting, Conference, EventFields, Invitee};
use cera_core::core::OpenAccount;
use gtk::gio;

use super::line::{Does, Icon, Line};
use super::{CalendarWindow, Item, edit};
use crate::tasks;

/// The form's Proton Meet group: the event's conference as the person leaves it.
pub struct MeetGroup {
    pub group: adw::PreferencesGroup,
    window: CalendarWindow,
    open: Arc<OpenAccount>,
    conference: RefCell<Option<Conference>>,
    /// The link last removed in this form: added again, it comes back rather than a new meeting being made, as the
    /// web calendar brings back one it took out (`isConferenceTmpDeleted`).
    removed: RefCell<Option<Conference>>,
    busy: Cell<bool>,
    /// Proton's setting asks for a link: made when the event is saved (`edit::Meet::Add`).
    on_save: Cell<bool>,
    /// The link was asked for (the new event's card), not promised by the setting: no one invited keeps it.
    asked: Cell<bool>,
    add: adw::ButtonRow,
    adding: adw::ActionRow,
    link: adw::ActionRow,
    automatic: adw::ActionRow,
    /// The calendar the event is in now, and its title, for making a meeting.
    calendar: Box<dyn Fn() -> String>,
    title: Box<dyn Fn() -> String>,
}

impl MeetGroup {
    pub fn new(
        window: &CalendarWindow,
        open: Arc<OpenAccount>,
        conference: Option<Conference>,
        calendar: impl Fn() -> String + 'static,
        title: impl Fn() -> String + 'static,
    ) -> Rc<Self> {
        let group = adw::PreferencesGroup::new();
        let add = adw::ButtonRow::builder().title("Add Proton Meet Link").start_icon_name("camera-web-symbolic").build();
        let adding = adw::ActionRow::builder().title("Adding a Proton Meet link…").build();
        adding.add_prefix(&adw::Spinner::new());
        let link = adw::ActionRow::builder().title("Proton Meet").subtitle_selectable(true).build();
        link.add_prefix(&gtk::Image::from_icon_name("camera-web-symbolic"));
        let join = gtk::Button::builder().label("Join Meeting").valign(gtk::Align::Center).css_classes(["flat"]).build();
        let copy = gtk::Button::builder().icon_name("edit-copy-symbolic").valign(gtk::Align::Center).tooltip_text("Copy Link").css_classes(["flat"]).build();
        let remove = gtk::Button::builder().icon_name("user-trash-symbolic").valign(gtk::Align::Center).tooltip_text("Remove Meet Link").css_classes(["flat"]).build();
        copy.update_property(&[gtk::accessible::Property::Label("Copy Link")]);
        remove.update_property(&[gtk::accessible::Property::Label("Remove Meet Link")]);
        link.add_suffix(&join);
        link.add_suffix(&copy);
        link.add_suffix(&remove);
        let automatic = adw::ActionRow::builder()
            .title("A Proton Meet link will be added")
            .subtitle("When the event is saved, as Proton’s Add Proton Meet Links Automatically asks")
            .build();
        automatic.add_prefix(&gtk::Image::from_icon_name("camera-web-symbolic"));
        let turn_off = gtk::Button::builder().label("Turn Off").valign(gtk::Align::Center).css_classes(["flat"]).build();
        turn_off.set_tooltip_text(Some("Turn off Add Proton Meet Links Automatically for this account"));
        let skip = gtk::Button::builder().icon_name("window-close-symbolic").valign(gtk::Align::Center).tooltip_text("Don’t Add").css_classes(["flat"]).build();
        skip.update_property(&[gtk::accessible::Property::Label("Don’t Add")]);
        automatic.add_suffix(&turn_off);
        automatic.add_suffix(&skip);
        for row in [add.upcast_ref::<gtk::Widget>(), adding.upcast_ref(), link.upcast_ref(), automatic.upcast_ref()] {
            group.add(row);
        }
        let this = Rc::new(Self {
            group,
            window: window.clone(),
            open,
            conference: RefCell::new(conference),
            removed: RefCell::new(None),
            busy: Cell::new(false),
            on_save: Cell::new(false),
            asked: Cell::new(false),
            add,
            adding,
            link,
            automatic,
            calendar: Box::new(calendar),
            title: Box::new(title),
        });
        this.refresh();
        {
            let this = Rc::downgrade(&this);
            this.upgrade().expect("just made").add.connect_activated(move |_| {
                if let Some(this) = this.upgrade() {
                    this.add_link();
                }
            });
        }
        let weak = Rc::downgrade(&this);
        join.connect_clicked(move |_| {
            let Some(this) = weak.upgrade() else { return };
            if let Some(conference) = this.conference.borrow().as_ref() {
                gtk::UriLauncher::new(&conference.url).launch(Some(this.window.window()), gio::Cancellable::NONE, |_| {});
            }
        });
        let weak = Rc::downgrade(&this);
        copy.connect_clicked(move |button| {
            let Some(this) = weak.upgrade() else { return };
            if let Some(conference) = this.conference.borrow().as_ref() {
                button.clipboard().set_text(&conference.url);
            }
        });
        let weak = Rc::downgrade(&this);
        remove.connect_clicked(move |_| {
            let Some(this) = weak.upgrade() else { return };
            let taken = this.conference.borrow_mut().take();
            if taken.is_some() {
                this.removed.replace(taken);
            }
            this.refresh();
        });
        let weak = Rc::downgrade(&this);
        turn_off.connect_clicked(move |_| {
            let Some(this) = weak.upgrade() else { return };
            this.on_save.set(false);
            this.refresh();
            turn_off_automatic(&this.window, Arc::clone(&this.open));
        });
        let weak = Rc::downgrade(&this);
        skip.connect_clicked(move |_| {
            let Some(this) = weak.upgrade() else { return };
            this.on_save.set(false);
            this.refresh();
        });
        this
    }

    /// The new event's card asked for a link: the form says one will be added, made when the event is saved, so a
    /// form cancelled leaves no meeting at Proton.
    pub fn promise(&self) {
        self.on_save.set(true);
        self.asked.set(true);
        self.automatic.set_subtitle("When the event is saved, as the new event’s card asked");
        self.refresh();
    }

    /// Saving makes a Proton Meet link for the event first, as Proton's setting asks.
    pub fn adds_on_save(&self) -> bool {
        self.on_save.get() && self.conference.borrow().is_none()
    }

    /// The conference as the person leaves it.
    pub fn conference(&self) -> Option<Conference> {
        self.conference.borrow().clone()
    }

    /// A link is being made: saving waits for it.
    pub fn busy(&self) -> bool {
        self.busy.get()
    }

    fn refresh(&self) {
        let busy = self.busy.get();
        let conference = self.conference.borrow();
        let on_save = self.on_save.get() && conference.is_none();
        self.automatic.set_visible(!busy && on_save);
        self.add.set_visible(!busy && conference.is_none() && !on_save);
        self.adding.set_visible(busy);
        self.link.set_visible(!busy && conference.is_some());
        if let Some(conference) = conference.as_ref() {
            self.link.set_title(conference.service());
            // The link without its password: Copy Link and Join Meeting give it whole.
            self.link.set_subtitle(&conference.shown());
        }
    }

    /// Adds a link by hand: the one removed in this form again, else a new meeting made at once, as the person asked.
    fn add_link(self: &Rc<Self>) {
        if self.busy.get() || self.conference.borrow().is_some() {
            return;
        }
        self.on_save.set(false);
        if let Some(again) = self.removed.borrow_mut().take() {
            self.conference.replace(Some(again));
            self.refresh();
            return;
        }
        self.busy.set(true);
        self.refresh();
        let (open, calendar, title) = (Arc::clone(&self.open), (self.calendar)(), (self.title)());
        let this = Rc::clone(self);
        tasks::run(async move { open.create_meet_link(&calendar, &title).await }, move |made| {
            this.busy.set(false);
            match made {
                Ok(conference) => {
                    this.conference.replace(Some(conference));
                }
                Err(problem) => this.window.toast(&format!("The Proton Meet link could not be made: {problem}")),
            }
            this.refresh();
        });
    }

    /// The attendees changed from `before` to what `now` says: Proton's setting may ask for a link
    /// (`OpenAccount::adds_meet_link`), as the web calendar asks when the first is added. The one removed in this
    /// form comes back at once (nothing is made); a new one is promised and made when the event is saved. With
    /// nobody invited any more, none is.
    pub fn attendees_changed(self: &Rc<Self>, before: Vec<Invitee>, now: EventFields) {
        if now.attendees.is_empty() && self.on_save.get() && !self.asked.get() {
            self.on_save.set(false);
            self.refresh();
            return;
        }
        if self.busy.get() || self.conference.borrow().is_some() || self.on_save.get() {
            return;
        }
        let (open, calendar) = (Arc::clone(&self.open), (self.calendar)());
        let this = Rc::clone(self);
        tasks::run(async move { open.adds_meet_link(&calendar, &before, &now).await }, move |wanted| {
            if !matches!(wanted, Ok(true)) || this.conference.borrow().is_some() {
                return;
            }
            if let Some(again) = this.removed.borrow_mut().take() {
                this.conference.replace(Some(again));
            } else {
                this.on_save.set(true);
            }
            this.refresh();
        });
    }
}

/// Turns Proton's Add Proton Meet Links Automatically off for `open`'s account, as the web calendar's notice does.
pub fn turn_off_automatic(window: &CalendarWindow, open: Arc<OpenAccount>) {
    let window = window.clone();
    tasks::run(async move { open.set_calendar_setting(CalendarSetting::MeetLinksAutomatically(false)).await }, move |done| match done {
        Ok(_) => window.toast("Proton Meet links are no longer added automatically"),
        Err(problem) => window.toast(&format!("The setting could not be changed: {problem}")),
    });
}

/// The card's meeting line (DESIGN.md, "The event line"), right under When: where the event has a link, the meeting's
/// service by name ("Proton Meet") and never the link, which carries the meeting's password; while joining is on offer
/// (from ten minutes before until the end, as the notification and the tray offer it) **Join** with the service's name
/// as the card's one prominent button, and pressing the line joins too. Its menu (also the Menu key and Shift+F10 on
/// the line): Join Meeting while the button is not shown, Copy Link, and Remove Meet Link where the link is the
/// event's conference and the person organizes it. Where the person organizes an event with no link, the line says
/// "Add Proton Meet Link", dimmed, and pressing it makes one with the change (`edit::add_meet_link`) while the card
/// waits, saying "Adding a Proton Meet link…", then shows the link's line; a change that asks first ("Send Update?")
/// closes the card for the question, and one cancelled or refused offers Add Proton Meet Link again. None for an event
/// with no link the person cannot add one to.
pub fn card_line(window: &CalendarWindow, item: &Item, organizing: bool) -> Option<Line> {
    let occurrence = &item.occurrence;
    // A cancelled event has no meeting: its link goes nowhere, and the card does not offer it.
    if occurrence.cancelled {
        return None;
    }
    let icon = Icon::Named("camera-video-symbolic", "Meeting");
    match &occurrence.link {
        Some(link) => {
            let line = Line::new(icon, cera_calendar::links::service_name(link), None, Does::Reads);
            show_link(window, item, &line, link, organizing && occurrence.conference);
            Some(line)
        }
        None if organizing && !occurrence.cancelled => {
            let line = Line::new(icon, "Add Proton Meet Link", None, Does::Acts);
            line.set_hint(true);
            let (window, item) = (window.clone(), item.clone());
            line.on_press(move |line| add_from_card(&window, &item, line));
            Some(line)
        }
        None => None,
    }
}

/// When joining `item` is on offer now, in words: "starts in 6 min", "on now".
fn on_offer(item: &Item, now: &jiff::Zoned) -> Option<String> {
    let cera_calendar::recurrence::When::Timed { start, end } = &item.occurrence.occurrence.when else { return None };
    let event = cera_core::tray::Event {
        title: String::new(),
        start: start.clone(),
        end: end.clone(),
        all_day: false,
        link: Some(String::new()),
        account: String::new(),
        calendar_id: String::new(),
        event_id: String::new(),
    };
    if item.occurrence.cancelled || !cera_core::tray::join_open(&event, now) {
        return None;
    }
    Some(if start.timestamp() > now.timestamp() { format!("starts {}", cera_core::tray::in_words(start, now)) } else { "on now".to_owned() })
}

/// Fills `line` with the meeting at `link`: Join while it is on offer, the service's name otherwise, and its menu.
fn show_link(window: &CalendarWindow, item: &Item, line: &Line, link: &str, removable: bool) {
    let service = cera_calendar::links::service_name(link);
    let offered = on_offer(item, &jiff::Zoned::now());
    let open = {
        let (link, window) = (link.to_owned(), window.clone());
        Rc::new(move |widget: &gtk::Widget| {
            super::popover::close_popover(widget);
            gtk::UriLauncher::new(&link).launch(Some(window.window()), gio::Cancellable::NONE, |_| {});
        })
    };
    match &offered {
        Some(when) => {
            let join = gtk::Button::builder().label(format!("Join {service}")).css_classes(["suggested-action"]).halign(gtk::Align::Start).build();
            let open_now = Rc::clone(&open);
            join.connect_clicked(move |button| open_now(button.upcast_ref()));
            let content = gtk::Box::builder().spacing(12).build();
            content.append(&join);
            content.append(&gtk::Label::builder().label(when).xalign(0.0).css_classes(["dimmed"]).build());
            line.set_content(&content);
            line.set_text(&format!("Join {service}"), when);
            line.set_does(Does::Acts);
            let open_now = Rc::clone(&open);
            line.on_press(move |line| open_now(line.row().upcast_ref()));
        }
        None => {
            line.set_hint(false);
            line.set_text(service, "");
            line.set_does(Does::Reads);
        }
    }
    let menu = gio::Menu::new();
    if offered.is_none() {
        menu.append(Some("Join Meeting"), Some("meet.join"));
    }
    menu.append(Some("Copy Link"), Some("meet.copy"));
    if removable {
        menu.append(Some("Remove Meet Link"), Some("meet.remove"));
    }
    let button = gtk::MenuButton::builder().icon_name("view-more-symbolic").menu_model(&menu).css_classes(["flat"]).tooltip_text("Meeting Menu").valign(gtk::Align::Center).build();
    let actions = gio::SimpleActionGroup::new();
    let join = gio::SimpleAction::new("join", None);
    {
        let (open, weak) = (Rc::clone(&open), button.downgrade());
        join.connect_activate(move |_, _| {
            if let Some(button) = weak.upgrade() {
                open(button.upcast_ref());
            }
        });
    }
    let copy = gio::SimpleAction::new("copy", None);
    {
        let (link, window) = (link.to_owned(), window.clone());
        copy.connect_activate(move |_, _| {
            window.window().clipboard().set_text(&link);
            window.toast("Meeting link copied");
        });
    }
    let remove = gio::SimpleAction::new("remove", None);
    {
        let (window, item, weak) = (window.clone(), item.clone(), button.downgrade());
        remove.connect_activate(move |_, _| {
            if let Some(button) = weak.upgrade() {
                super::popover::close_popover(&button);
            }
            remove_from(&window, &item);
        });
    }
    for action in [join, copy, remove] {
        actions.add_action(&action);
    }
    button.insert_action_group("meet", Some(&actions));
    line.add_menu(&button);
}

/// Add Proton Meet Link pressed on the card: the link made with the change, the line saying so while it waits.
fn add_from_card(window: &CalendarWindow, item: &Item, line: &Line) {
    line.set_does(Does::Reads);
    line.set_hint(false);
    line.set_text("Adding a Proton Meet link…", "");
    crate::drag::announce(window.window(), "Adding a Proton Meet link");
    let (asking, ended) = (line.clone(), line.clone());
    let (window_then, item_then) = (window.clone(), item.clone());
    edit::add_meet_link(
        window,
        item,
        edit::MeetHeard {
            asking: Box::new(move || super::popover::close_popover(asking.row())),
            ended: Box::new(move |conference| match conference {
                Some(conference) => show_link(&window_then, &item_then, &ended, &conference.url, true),
                None => {
                    ended.set_text("Add Proton Meet Link", "");
                    ended.set_hint(true);
                    ended.set_does(Does::Acts);
                }
            }),
        },
    );
}

/// Takes the conference out of `item`'s event from its popover; Proton deletes its meeting itself.
pub fn remove_from(window: &CalendarWindow, item: &Item) {
    let said = format!("Removed the meeting link from “{}”", super::views::title_of(item));
    edit::change(window, item, "Remove Meet Link", said, false, |fields| fields.conference = None);
}

/// What Join Meeting (Ctrl+J, Go To) joins: the event selected where it has a meeting link, else the soonest shown
/// whose Join is on offer now, from ten minutes before it starts until it ends (`cera_core::tray::join_open`), as the
/// notification and the tray offer it.
pub fn to_join(window: &CalendarWindow) -> Option<Item> {
    let inner = window.inner();
    let selected = inner.selected.borrow().clone().and_then(|key| window.item(&key));
    if let Some(item) = selected.filter(|item| item.occurrence.link.is_some() && !item.occurrence.cancelled) {
        return Some(item);
    }
    let now = jiff::Zoned::now();
    let items = inner.items.borrow();
    items
        .iter()
        .filter(|item| !item.occurrence.cancelled && !item.declined())
        .filter_map(|item| {
            let cera_calendar::recurrence::When::Timed { start, end } = &item.occurrence.occurrence.when else { return None };
            let event = cera_core::tray::Event { title: String::new(), start: start.clone(), end: end.clone(), all_day: false, link: item.occurrence.link.clone(), account: String::new(), calendar_id: String::new(), event_id: String::new() };
            cera_core::tray::join_open(&event, &now).then(|| (start.timestamp(), item))
        })
        .min_by_key(|(start, _)| *start)
        .map(|(_, item)| item.clone())
}

/// Join Meeting: opens the meeting's link, or says there is none to join now.
pub fn join(window: &CalendarWindow) {
    match to_join(window).and_then(|item| item.occurrence.link) {
        Some(link) => gtk::UriLauncher::new(&link).launch(Some(window.window()), gio::Cancellable::NONE, |_| {}),
        None => window.toast("No meeting to join now"),
    }
}
