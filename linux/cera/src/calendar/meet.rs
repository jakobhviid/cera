//! Proton Meet links in the Calendar window (DESIGN.md, "Making and changing events"): the form's group (Add Proton
//! Meet Link, made at once; the link once made, with Join Meeting, Copy Link and Remove Meet Link; "A Proton Meet link
//! will be added" once the first attendee is, as Proton's setting asks, with Turn Off and Don't Add, the link made only
//! when the event is saved, so a form cancelled leaves nothing at Proton), and adding or removing one from the
//! popover. What a link is and how it is made is the core's (`cera_core::calendar`, `create_meet_link`,
//! `adds_meet_link`); removing one only takes it out of the event, and Proton deletes the meeting itself.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::calendar::{CalendarSetting, Conference, EventFields, Invitee};
use cera_core::core::OpenAccount;
use gtk::gio;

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
        if now.attendees.is_empty() && self.on_save.get() {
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

/// Adds a new Proton Meet link to `item`'s event from its popover, made with the change (`edit::add_meet_link`).
pub fn add_to(window: &CalendarWindow, item: &Item) {
    edit::add_meet_link(window, item);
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
