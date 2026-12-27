//! Search in the Calendar window (DESIGN.md, "The Calendar window", Search; `docs/shortcuts.md`, Ctrl+F): a search bar
//! under the header whose finds, a list grouped by day, take the grid's place until Escape gives the grid back. The
//! finds are the events the store already holds (`OpenAccount::loaded_occurrences`: the weeks that have been looked at,
//! with **no request to Proton**, so typing never costs one), of the calendars shown, matched by title, place and notes
//! (`cera_calendar::search`) and laid out in days, from today on first, then the days before, nearest first. A find,
//! chosen by Return on the first or a click, shows the event in the grid with its popover open. The list says which
//! weeks were searched, and that Proton cannot search events on its server (they are sealed, so the web calendar
//! searches a copy it keeps on the computer too).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::search::{Days, Query, by_day};
use cera_calendar::view::event_of;
use gtk::glib;
use jiff::Zoned;
use jiff::civil::Date;

use super::{CalendarWindow, Item, today, views};
use crate::model::label;
use crate::tasks;

/// The most finds listed; the rest are counted.
const LIMIT: usize = 200;

/// What the store held when the search was last read, as items, and the weeks it covers.
struct Loaded {
    items: Vec<Item>,
    span: Option<(Zoned, Zoned)>,
}

struct State {
    toggle: gtk::ToggleButton,
    bar: gtk::SearchBar,
    entry: gtk::SearchEntry,
    loaded: RefCell<Option<Loaded>>,
    /// Counts the reads, so an older one's answer is dropped.
    generation: Cell<u64>,
    /// The first find, which Return chooses.
    first: RefCell<Option<Item>>,
    /// The list's first row, which the arrow down from the field reaches.
    first_row: RefCell<Option<gtk::Widget>>,
}

thread_local! {
    static STATE: RefCell<Option<Rc<State>>> = const { RefCell::new(None) };
}

fn state() -> Option<Rc<State>> {
    STATE.with(|state| state.borrow().clone())
}

/// The search toggle in the header and the bar under it, for `window`.
pub fn attach(window: &CalendarWindow) {
    let inner = window.inner();
    let toggle = gtk::ToggleButton::builder().icon_name("system-search-symbolic").tooltip_text("Search Events (Ctrl+F)").build();
    toggle.update_property(&[gtk::accessible::Property::Label("Search Events")]);
    let entry = gtk::SearchEntry::builder().placeholder_text("Search events by title, place or notes").hexpand(true).build();
    entry.update_property(&[gtk::accessible::Property::Label("Search events by title, place or notes")]);
    let clamp = adw::Clamp::builder().maximum_size(560).child(&entry).build();
    let bar = gtk::SearchBar::builder().child(&clamp).show_close_button(false).build();
    bar.connect_entry(&entry);
    toggle.bind_property("active", &bar, "search-mode-enabled").bidirectional().sync_create().build();
    inner.header.pack_end(&toggle);
    inner.content.add_top_bar(&bar);
    let this = Rc::new(State {
        toggle,
        bar: bar.clone(),
        entry: entry.clone(),
        loaded: RefCell::default(),
        generation: Cell::new(0),
        first: RefCell::default(),
        first_row: RefCell::default(),
    });
    STATE.with(|state| state.replace(Some(Rc::clone(&this))));
    {
        let window = window.clone();
        bar.connect_search_mode_enabled_notify(move |bar| {
            let Some(state) = state() else { return };
            if bar.is_search_mode() {
                window.set_searching(true);
                state.loaded.replace(None);
                load(&window);
                show(&window);
                state.entry.grab_focus();
            } else {
                state.entry.set_text("");
                state.first.replace(None);
                window.set_searching(false);
                window.redraw();
            }
        });
    }
    {
        let window = window.clone();
        entry.connect_search_changed(move |_| show(&window));
    }
    {
        let window = window.clone();
        entry.connect_activate(move |_| {
            let first = state().and_then(|state| state.first.borrow().clone());
            if let Some(item) = first {
                found(&window, &item);
            }
        });
    }
    entry.connect_next_match(move |_| {
        if let Some(row) = state().and_then(|state| state.first_row.borrow().clone()) {
            row.grab_focus();
        }
    });
}

/// Ctrl+F: the bar opens with the field ready, or takes the focus back if it is open.
pub fn open(_window: &CalendarWindow) {
    let Some(state) = state() else { return };
    if state.bar.is_search_mode() {
        state.entry.grab_focus();
    } else {
        state.toggle.set_active(true);
    }
}

/// Reads what the store holds of the calendars shown, in the background, and shows the finds again once it is read.
pub fn load(window: &CalendarWindow) {
    let Some(state) = state() else { return };
    let generation = state.generation.get() + 1;
    state.generation.set(generation);
    let zone = window.zone_of();
    let several = window.accounts().len() > 1;
    let reading: Vec<_> = window
        .accounts()
        .into_iter()
        .map(|calendars| {
            let visible: Vec<_> = calendars.calendars.iter().filter(|calendar| window.is_shown(&calendars.account.user_id, calendar)).cloned().collect();
            (calendars, visible)
        })
        .collect();
    let window = window.clone();
    let reading_zone = zone.clone();
    tasks::run(
        async move {
            let mut read = Vec::new();
            for (calendars, visible) in reading {
                if visible.is_empty() {
                    continue;
                }
                let loaded = calendars.open.loaded_occurrences(&visible, &reading_zone).await;
                read.push((calendars, visible, loaded));
            }
            read
        },
        move |read| {
            let Some(state) = self::state() else { return };
            if state.generation.get() != generation {
                return;
            }
            let show_declined = crate::settings::get().show_declined;
            let mut items = Vec::new();
            let mut span: Option<(Zoned, Zoned)> = None;
            for (calendars, visible, loaded) in read {
                let loaded = match loaded {
                    Ok(loaded) => loaded,
                    Err(error) => {
                        window.toast(&format!("The events of {} could not be searched: {error}", label(&calendars.account)));
                        continue;
                    }
                };
                if let Some((from, to)) = loaded.span {
                    span = Some(match span {
                        Some((first, last)) => (if from.timestamp() < first.timestamp() { from } else { first }, if to.timestamp() > last.timestamp() { to } else { last }),
                        None => (from, to),
                    });
                }
                for occurrence in loaded.occurrences {
                    let Some(calendar) = visible.iter().find(|calendar| calendar.id == occurrence.calendar_id).cloned() else { continue };
                    let laid = event_of(&occurrence.occurrence.when, &zone);
                    let item = Item {
                        user_id: calendars.account.user_id.clone(),
                        calendar,
                        whose: several.then(|| label(&calendars.account)),
                        occurrence,
                        laid,
                    };
                    if show_declined || !item.declined() {
                        items.push(item);
                    }
                }
            }
            items.sort_by_key(|item| (item.laid.start, item.laid.end));
            state.loaded.replace(Some(Loaded { items, span }));
            show(&window);
        },
    );
}

/// The finds of the line typed, or what to type, in the grid's place.
fn show(window: &CalendarWindow) {
    let Some(state) = state() else { return };
    if !state.bar.is_search_mode() {
        return;
    }
    state.first.replace(None);
    state.first_row.replace(None);
    let page = page(window, &state);
    window.host().set_child(Some(&page));
}

fn page(window: &CalendarWindow, state: &Rc<State>) -> gtk::Widget {
    let loaded = state.loaded.borrow();
    let Some(loaded) = loaded.as_ref() else {
        return crate::mail_window::waiting("Reading the events on this computer…").upcast();
    };
    let note = scope_note(loaded);
    let Some(query) = Query::new(&state.entry.text()) else {
        let page = adw::StatusPage::builder().icon_name("system-search-symbolic").title("Search Events").description(note).build();
        return leave_on_escape(page.upcast());
    };
    let zone = window.zone_of();
    let finds: Vec<&Item> = loaded
        .items
        .iter()
        .filter(|item| {
            let (title, place, notes) = (views::title_of(item), item.occurrence.location.clone().unwrap_or_default(), item.occurrence.description.clone().unwrap_or_default());
            query.matches(&[&title, &place, &notes])
        })
        .collect();
    if finds.is_empty() {
        let page = adw::StatusPage::builder().icon_name("system-search-symbolic").title("No Events Found").description(note).build();
        return leave_on_escape(page.upcast());
    }
    let days: Vec<Date> = finds.iter().map(|item| views::first_day(&item.occurrence.occurrence.when, &zone)).collect();
    let today = today(&zone);
    let laid = by_day(&days, today, LIMIT);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_start(12).margin_end(12).margin_bottom(24).build();
    let mut first = true;
    let mut section = |heading: Option<&str>, groups: &[(Date, Vec<usize>)], column: &gtk::Box| {
        if groups.is_empty() {
            return;
        }
        if let Some(heading) = heading {
            column.append(&gtk::Label::builder().label(heading).xalign(0.0).css_classes(["title-4", "cera-search-section"]).build());
        }
        for (date, at) in groups {
            let name = day_name(*date, today);
            let label = gtk::Label::builder().label(&name).xalign(0.0).css_classes(["cera-agenda-day"]).build();
            if *date == today {
                label.add_css_class("today");
            }
            column.append(&label);
            let rows = gtk::ListBox::builder().css_classes(["boxed-list"]).selection_mode(gtk::SelectionMode::None).build();
            for at in at {
                let item = finds[*at];
                let row = views::event_row(item, &zone, true);
                if first {
                    first = false;
                    state.first.replace(Some(item.clone()));
                    state.first_row.replace(Some(row.clone().upcast()));
                }
                let (window, item) = (window.clone(), item.clone());
                row.connect_activated(move |_| found(&window, &item));
                rows.append(&row);
            }
            column.append(&rows);
        }
    };
    let Days { upcoming, earlier, left_out } = laid;
    section(None, &upcoming, &column);
    section(Some("Earlier"), &earlier, &column);
    if left_out > 0 {
        let more = if left_out == 1 { "1 more event is not shown.".to_owned() } else { format!("{left_out} more events are not shown.") };
        column.append(&gtk::Label::builder().label(format!("{more} Add a word to narrow the search.")).xalign(0.0).margin_top(12).css_classes(["caption", "dimmed"]).build());
    }
    column.append(&gtk::Label::builder().label(note).xalign(0.0).wrap(true).margin_top(12).css_classes(["caption", "dimmed"]).build());
    let clamp = adw::Clamp::builder().maximum_size(720).child(&column).build();
    let scrolled = gtk::ScrolledWindow::builder().vexpand(true).hscrollbar_policy(gtk::PolicyType::Never).child(&clamp).build();
    leave_on_escape(scrolled.upcast())
}

/// "Today", "Tomorrow" or the day with its weekday, its year only when it is not this one.
fn day_name(date: Date, today: Date) -> String {
    if date == today {
        "Today".to_owned()
    } else if Some(date) == today.tomorrow().ok() {
        "Tomorrow".to_owned()
    } else if date.year() == today.year() {
        date.strftime("%A %-d %B").to_string()
    } else {
        date.strftime("%A %-d %B %Y").to_string()
    }
}

/// What was searched, and what was not (DESIGN.md, Search): the weeks already looked at, as Proton cannot search events.
fn scope_note(loaded: &Loaded) -> String {
    const PROTON: &str = "Proton cannot search calendar events on its server, as they are encrypted, so weeks you have not looked at are not searched.";
    match &loaded.span {
        Some((from, to)) => {
            let (from, to) = (from.strftime("%B %Y").to_string(), to.strftime("%B %Y").to_string());
            let weeks = if from == to { from } else { format!("{from} to {to}") };
            format!("Searching the weeks already loaded, {weeks}. {PROTON}")
        }
        None => format!("No weeks are loaded yet: look at some and they are searched. {PROTON}"),
    }
}

/// Escape in the list or the page gives the grid back, as it does in the field.
fn leave_on_escape(page: gtk::Widget) -> gtk::Widget {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Bubble);
    keys.connect_key_pressed(|_, key, _, _| {
        if key == gtk::gdk::Key::Escape
            && let Some(state) = state()
        {
            state.bar.set_search_mode(false);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    page.add_controller(keys);
    page
}

/// Shows the event `item` is in the grid, its popover open, and gives the grid back.
fn found(window: &CalendarWindow, item: &Item) {
    if let Some(state) = state() {
        state.bar.set_search_mode(false);
    }
    window.show_found(item);
}
