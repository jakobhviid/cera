//! Search in the Calendar window (DESIGN.md, "The Calendar window", Search; `docs/shortcuts.md`, Ctrl+F): a search
//! button always in the header, at its end before New Event's +, which shows a field under the header (a revealer;
//! `crate::search_toggle`) whose finds, a list grouped by day, take the grid's place until Escape gives the grid back. The
//! finds are the events the store already holds (`OpenAccount::loaded_occurrences`: every event of a calendar once it
//! is filled whole, else the weeks that have been looked at, with **no request to Proton**, so typing never costs
//! one), of the calendars shown, matched by title, place and notes
//! (`cera_calendar::search`) and laid out in days, from today on first, then the days before, nearest first. A find,
//! chosen by Return on the first or a click, shows the event in the grid with its popover open. The list says which
//! events were searched (all, or how far the fill has come), and that Proton cannot search events on its server (they are sealed, so the web calendar
//! searches a copy it keeps on the computer too).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::search::{Days, Query, by_day};
use cera_calendar::view::event_of;
use cera_core::calendar::Filled;
use gtk::glib;
use jiff::Zoned;
use jiff::civil::Date;

use super::{CalendarWindow, Item, today, views};
use crate::model::label;
use crate::search_toggle::{self, SearchToggle, Slots};
use crate::tasks;

/// The most finds listed; the rest are counted.
const LIMIT: usize = 200;

/// What the store held when the search was last read, as items, and the weeks it covers.
struct Loaded {
    items: Vec<Item>,
    span: Option<(Zoned, Zoned)>,
    /// How much of the shown calendars the store holds (`cera_core::calendar::Filled`).
    filled: Filled,
}

struct State {
    entry: gtk::SearchEntry,
    /// The header's button and the revealer of the field under it.
    toggle: SearchToggle,
    /// The field holds words: the finds are shown in the grid's place.
    searching: Cell<bool>,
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

/// The search button in the header and the field it shows under it (DESIGN.md, "Search"), for `window`. The grid gives
/// its place to the finds while the field holds words, and back when it is empty.
pub fn attach(window: &CalendarWindow, slots: Slots, menu: &gtk::MenuButton, sidebar_toggle: &gtk::ToggleButton) {
    let inner = window.inner();
    let entry = gtk::SearchEntry::builder().placeholder_text("Search events by title, place or notes").hexpand(true).build();
    entry.set_tooltip_text(Some("Search Events (Ctrl+F)"));
    entry.update_property(&[gtk::accessible::Property::Label("Search events by title, place or notes")]);
    let clamp = adw::Clamp::builder().maximum_size(560).child(&entry).build();
    let bar = gtk::Box::builder().margin_top(6).margin_bottom(6).margin_start(12).margin_end(12).build();
    bar.append(&clamp);
    // The button, with the sidebar's toggle after it, is at the window's top left, the start of the sidebar's header, and
    // moves to the start of the content's header while the sidebar is hidden; the field slides in under the content's header and pushes the grid
    // down, nothing else moving.
    let toggle = SearchToggle::new(&crate::tooltips::calendar("find-events", "Search Events"), &bar, slots);
    toggle.pair_with(sidebar_toggle);
    inner.content.add_top_bar(toggle.revealer());
    toggle.follow_menu(menu, true);
    {
        let sync = {
            let toggle = toggle.clone();
            move |split: &adw::OverlaySplitView| toggle.set_in_sidebar(split.shows_sidebar())
        };
        sync(&inner.split);
        inner.split.connect_show_sidebar_notify(sync.clone());
        inner.split.connect_collapsed_notify(sync);
    }
    let this = Rc::new(State {
        entry: entry.clone(),
        toggle: toggle.clone(),
        searching: Cell::new(false),
        loaded: RefCell::default(),
        generation: Cell::new(0),
        first: RefCell::default(),
        first_row: RefCell::default(),
    });
    STATE.with(|state| state.replace(Some(Rc::clone(&this))));
    {
        let window = window.clone();
        entry.connect_search_changed(move |entry| {
            let Some(state) = state() else { return };
            let words = !entry.text().trim().is_empty();
            if words && !state.searching.get() {
                state.searching.set(true);
                window.set_searching(true);
                state.loaded.replace(None);
                load(&window);
            } else if !words && state.searching.get() {
                state.searching.set(false);
                state.first.replace(None);
                window.set_searching(false);
                window.redraw();
                return;
            }
            show(&window);
        });
    }
    // Escape in the field empties it, hides it and gives the grid back.
    {
        let window = window.clone();
        entry.connect_stop_search(move |_| dismiss(&window, true));
    }
    // The button shown, the field takes the focus; the button pressed again, the field closes as Escape closes it.
    {
        let window = window.clone();
        toggle.connect_changed(move |shown| {
            if shown {
                if let Some(state) = state() {
                    search_toggle::focus(&state.entry);
                }
            } else {
                dismiss(&window, true);
            }
        });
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

/// Ctrl+F: the field is shown and takes the focus.
pub fn open(_window: &CalendarWindow) {
    if let Some(state) = state() {
        state.toggle.show();
        search_toggle::focus(&state.entry);
    }
}

/// Shows the field with `text` in it, the finds for it listed (Go To's "Search Events for “…”").
pub fn open_with(window: &CalendarWindow, text: &str) {
    open(window);
    if let Some(state) = state() {
        state.entry.set_text(text);
        state.entry.set_position(-1);
    }
}

/// Empties the field and hides it; the grid takes the focus back when `focus` says so (a find chosen gives it to the
/// event's popover instead).
fn dismiss(window: &CalendarWindow, focus: bool) {
    let Some(state) = state() else { return };
    if !state.entry.text().is_empty() {
        state.entry.set_text("");
    }
    state.toggle.hide();
    if focus {
        window.focus_grid();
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
            let mut filled = Filled { whole: true, ..Filled::default() };
            for (calendars, visible, loaded) in read {
                let loaded = match loaded {
                    Ok(loaded) => loaded,
                    Err(error) => {
                        window.toast(&format!("The events of {} could not be searched: {error}", label(&calendars.account)));
                        continue;
                    }
                };
                filled = filled.and(loaded.filled);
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
            state.loaded.replace(Some(Loaded { items, span, filled }));
            show(&window);
        },
    );
}

/// The finds of the line typed, or what to type, in the grid's place.
fn show(window: &CalendarWindow) {
    let Some(state) = state() else { return };
    if !state.searching.get() {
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
        return crate::states::waiting("Reading the events on this computer…").upcast();
    };
    let note = scope_note(loaded);
    let Some(query) = Query::new(&state.entry.text()) else {
        let page = crate::states::page("system-search-symbolic", "Search Events", Some(&note));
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
        let page = crate::states::page("system-search-symbolic", "No Events Found", Some(&note));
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
                // The calendar with its account where two or more are open, as the card says it ("My calendar ·
                // Work"): two accounts' calendars often share a name (the calendar review's finding 12).
                if let Some(whose) = &item.whose {
                    row.set_subtitle(&format!("{} · {}", row.subtitle().unwrap_or_default(), gtk::glib::markup_escape_text(whose)));
                }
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

/// What was searched, and what was not (DESIGN.md, Search): every event once the shown calendars are whole, else how
/// far the fill has come, else the weeks already looked at; Proton cannot search events on its server.
fn scope_note(loaded: &Loaded) -> String {
    const PROTON: &str = "Proton cannot search calendar events on its server, as they are encrypted.";
    if let Some(says) = loaded.filled.says() {
        return format!("{says} {PROTON}");
    }
    match &loaded.span {
        Some((from, to)) => {
            let (from, to) = (from.strftime("%B %Y").to_string(), to.strftime("%B %Y").to_string());
            let weeks = if from == to { from } else { format!("{from} to {to}") };
            format!("Searching the weeks already loaded, {weeks}, while every event is brought onto this computer. {PROTON}")
        }
        None => format!("No weeks are loaded yet, and every event is being brought onto this computer. {PROTON}"),
    }
}

/// Escape in the list or the page gives the grid back, as it does in the field.
fn leave_on_escape(page: gtk::Widget) -> gtk::Widget {
    let keys = gtk::EventControllerKey::new();
    keys.set_propagation_phase(gtk::PropagationPhase::Bubble);
    keys.connect_key_pressed(|_, key, _, _| {
        if key == gtk::gdk::Key::Escape
            && let Some(window) = super::open_window()
        {
            dismiss(&window, true);
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    page.add_controller(keys);
    page
}

/// Shows the event `item` is in the grid, its popover open, and gives the grid back.
fn found(window: &CalendarWindow, item: &Item) {
    dismiss(window, false);
    window.show_found(item);
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::gio;

    fn spin() {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    fn window(name: &str) -> CalendarWindow {
        let app = adw::Application::builder().application_id(format!("dk.hviid.cera.test.calendar.search.{name}")).build();
        let _ = app.register(gio::Cancellable::NONE);
        let window = CalendarWindow::new(&app);
        window.present();
        spin();
        window
    }

    fn in_field(window: &CalendarWindow, state: &State) -> bool {
        gtk::prelude::GtkWindowExt::focus(window.window()).is_some_and(|focus| focus == *state.entry.upcast_ref::<gtk::Widget>() || focus.is_ancestor(&state.entry))
    }

    /// The button is always in the header; the field is hidden at the start and never has the focus; the button, Ctrl+F
    /// and Escape show and hide it.
    #[test]
    fn the_search_button_shows_the_field_and_escape_hides_it() {
        crate::gtk_test::run("the_search_button_shows_the_field_and_escape_hides_it", || {
            let _animations = crate::gtk_test::Animations::set(false);
            let window = window("toggle");
            let state = state().expect("the search");
            let inner = window.inner();
            assert!(state.toggle.button().is_visible(), "the button is always in sight");
            inner.split.set_show_sidebar(true);
            inner.split.set_collapsed(false);
            assert!(state.toggle.in_sidebar() && state.toggle.menu_in_sidebar(), "at the top left, the start of the sidebar's header, while the sidebar shows, and its menu at the end");
            assert!(state.toggle.pair_leads(true), "search, then the sidebar's toggle, first in the sidebar's header");
            inner.split.set_show_sidebar(false);
            assert!(!state.toggle.in_sidebar() && state.toggle.button().is_ancestor(&inner.header), "the sidebar hidden (F9): the start of the next header");
            assert!(state.toggle.pair_leads(true), "the same pair, first in the next header");
            assert!(state.toggle.after_pair_tooltip().is_some_and(|tip| tip.starts_with("New Event")), "New Event is the next thing, the content header's own first");
            assert!(!state.toggle.menu_in_sidebar(), "and its menu at the next header's end");
            inner.split.set_collapsed(true);
            assert!(!state.toggle.in_sidebar() && state.toggle.button().is_ancestor(&inner.header), "folded: the start of the next header");
            assert!(state.toggle.pair_leads(true), "folded: the toggle is in sight to bring the sidebar over the grid");
            assert!(!state.toggle.menu_in_sidebar(), "folded: the menu at the next header's end");
            inner.split.set_show_sidebar(true);
            assert!(state.toggle.in_sidebar() && state.toggle.menu_in_sidebar() && state.toggle.pair_leads(true), "folded, the sidebar over the grid: the pair and the menu in its header, the same corner");
            inner.split.set_show_sidebar(false);
            inner.split.set_collapsed(false);
            inner.split.set_show_sidebar(true);
            assert!(state.toggle.in_sidebar() && state.toggle.menu_in_sidebar());
            assert_eq!(state.toggle.button().tooltip_text().as_deref(), Some("Search Events (Ctrl+F)"));
            assert!(!state.toggle.is_shown() && !state.toggle.button().is_active(), "no field at the start");
            assert!(!in_field(&window, &state), "the window never opens with the focus in the field");

            state.toggle.button().set_active(true);
            spin();
            assert!(state.toggle.is_shown() && in_field(&window, &state), "the button shows the field with the focus in it");
            state.toggle.button().set_active(false);
            spin();
            assert!(!state.toggle.is_shown() && !in_field(&window, &state), "pressed again, it hides it");

            open(&window);
            spin();
            assert!(state.toggle.is_shown() && state.toggle.button().is_active() && in_field(&window, &state), "Ctrl+F shows it and takes the focus");
            state.entry.set_text("lunch");
            spin();
            assert!(state.searching.get() && state.toggle.is_shown(), "a field with words stays shown");
            state.entry.emit_by_name::<()>("stop-search", &[]);
            spin();
            assert!(state.entry.text().is_empty() && !state.toggle.is_shown() && !state.searching.get(), "Escape empties it and hides it");
            assert!(!state.toggle.button().is_active() && !in_field(&window, &state));
            window.window().destroy();
        });
    }

    /// The first view drawn gives the grid the focus, never the search field.
    #[test]
    fn the_grid_has_the_focus_at_the_start() {
        crate::gtk_test::run("the_grid_has_the_focus_at_the_start", || {
            let window = window("start");
            let state = state().expect("the search");
            window.redraw();
            spin();
            let focus = gtk::prelude::GtkWindowExt::focus(window.window());
            assert!(!in_field(&window, &state), "not in the search field");
            assert!(focus.is_some_and(|focus| focus.is_ancestor(&window.inner().host)), "the grid has it");
            window.window().destroy();
        });
    }
}
