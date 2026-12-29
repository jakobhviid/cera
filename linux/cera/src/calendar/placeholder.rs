//! A new event before anything is changed (DESIGN.md, "Making and changing events"; maintainer, 2026-12-27: "no changes
//! means no event"). A drag across empty time, a double click or Return on a chosen hour makes a placeholder: a
//! [`Draft`] of the core, on this computer only, shown in the grid with the ghost's look and its own popover, where
//! the title is typed over "New Event" and the place, notes, calendar and times can be changed (the fields, or the keys
//! as an event's are). It is made at Proton once, as soon as anything is changed and the popover is left (Return in the
//! title, Escape, a click elsewhere); left as it was made it is gone, and Proton was never told. Add Details… hands
//! what it says to the full form, where invitees and a Proton Meet link are added and Save makes the event. What is
//! made is the core's (`Draft::fields`, `OpenAccount::make_draft`), which sends nothing for a draft nothing was
//! changed in; this module is the window's side of it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_calendar::editing;
use cera_calendar::recurrence::When as Times;
use cera_calendar::view::event_of;
use cera_core::calendar::{Draft, UNNAMED};
use gtk::{gdk, glib};
use jiff::tz::TimeZone;

use super::form::{self, WhenEditor};
use super::views::when_text;
use super::fields::{self, GAP, ICONS, LINES};
use super::{CalendarWindow, drag, edit};

/// What the popover's lines tell the placeholder.
pub struct Lines {
    /// The title as typed so far.
    pub on_title: Rc<dyn Fn(&str)>,
    /// The times, changed by the fields or the keys.
    pub on_when: Rc<dyn Fn(&Times)>,
    pub on_place: Rc<dyn Fn(&str)>,
    pub on_notes: Rc<dyn Fn(&str)>,
    /// Another calendar of the account, by its ID.
    pub on_calendar: Rc<dyn Fn(&str)>,
    /// Return in the title.
    pub on_return: Rc<dyn Fn()>,
    /// Add Details…
    pub on_details: Rc<dyn Fn()>,
}

pub use super::fields::Choice;

/// The popover's content: the title to type, the times, the calendar, the place, the notes. The tests read each line.
#[cfg_attr(not(test), allow(dead_code))]
pub struct Parts {
    pub column: gtk::Grid,
    pub title: gtk::Entry,
    pub place: gtk::Entry,
    pub notes: gtk::TextView,
    pub when: WhenEditor,
    pub details: gtk::Button,
}

/// The popover's lines for a draft over `when` in `zone`, going to `current` of the calendars `calendars` (one or more),
/// laid out as every event popover is (`fields`): the title across both columns, the times, the calendar, the place and
/// the notes at the one edge, the end's date only where it differs from the start's, and Add Details… a button at the
/// bottom right, where GNOME Calendar has Edit Details….
pub fn parts(zone: &TimeZone, when: &Times, calendars: &[Choice], current: &str, lines: Lines) -> Parts {
    let column = fields::grid();
    column.set_margin_start(6);
    column.set_margin_end(6);
    column.set_margin_top(6);
    column.set_margin_bottom(6);
    let title = gtk::Entry::builder().placeholder_text(UNNAMED).hexpand(true).css_classes(["cera-new-title"]).build();
    title.update_property(&[gtk::accessible::Property::Label("Title")]);
    {
        let on_title = Rc::clone(&lines.on_title);
        title.connect_changed(move |entry| on_title(entry.text().as_str()));
    }
    {
        let on_return = Rc::clone(&lines.on_return);
        title.connect_activate(move |_| on_return());
    }
    fields::put(&column, &title, ICONS, 0, 4, 0);

    let editor = WhenEditor::new(when, zone).compact();
    let mut row = fields::times(&column, 1, &editor);
    {
        let on_when = Rc::clone(&lines.on_when);
        editor.on_changed(move |when| on_when(when));
    }

    // The calendar, among the account's that can be written, each with its colour.
    fields::put(&column, &fields::icon("x-office-calendar-symbolic", "Calendar"), ICONS, row, 1, GAP);
    let calendars = Rc::new(calendars.to_vec());
    if calendars.len() > 1 {
        let choose = fields::calendar_picker(&calendars, current);
        let (on_calendar, calendars) = (Rc::clone(&lines.on_calendar), Rc::clone(&calendars));
        choose.connect_selected_notify(move |choose| {
            if let Some((id, _, _)) = calendars.get(choose.selected() as usize) {
                on_calendar(id);
            }
        });
        fields::put(&column, &choose, LINES, row, 3, GAP);
    } else if let Some((_, name, colour)) = calendars.iter().find(|(id, _, _)| id == current) {
        let line = fields::calendar_line(name, colour);
        line.update_property(&[gtk::accessible::Property::Label(&format!("Calendar: {name}"))]);
        fields::put(&column, &line, LINES, row, 3, GAP);
    }
    row += 1;

    // The place and the notes, fields of one look with their placeholders.
    fields::put(&column, &fields::icon("mark-location-symbolic", "Place"), ICONS, row, 1, 0);
    let place = gtk::Entry::builder().placeholder_text("Add Place").hexpand(true).build();
    place.update_property(&[gtk::accessible::Property::Label("Place")]);
    {
        let on_place = Rc::clone(&lines.on_place);
        place.connect_changed(move |entry| on_place(entry.text().as_str()));
    }
    fields::put(&column, &place, LINES, row, 3, 0);
    row += 1;

    fields::put(&column, &fields::notes_icon(), ICONS, row, 1, fields::NOTES_ICON_TOP);
    let (field, notes) = fields::notes("");
    {
        let on_notes = Rc::clone(&lines.on_notes);
        notes.buffer().connect_changed(move |buffer| on_notes(buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).as_str()));
    }
    fields::put(&column, &field, LINES, row, 3, 0);
    row += 1;

    let details = gtk::Button::builder().label("Add Details…").halign(gtk::Align::End).tooltip_text("Invitees, a Proton Meet link and the rest, in the full form").build();
    {
        let on_details = Rc::clone(&lines.on_details);
        details.connect_clicked(move |_| on_details());
    }
    fields::put(&column, &details, ICONS, row, 4, GAP);

    // The keys move the times as they move an event: Alt+Shift and the arrows 15 minutes or a day anywhere in the
    // popover; in the title (where Up and Down mean nothing else) Up and Down half an hour, Shift+Up and Shift+Down
    // shorter or longer by 15 minutes.
    let keys = gtk::EventControllerKey::builder().propagation_phase(gtk::PropagationPhase::Capture).build();
    {
        let (editor, title) = (editor.clone(), title.clone());
        keys.connect_key_pressed(move |_, key, _, state| {
            let (zone, now) = (editor.zone(), editor.when());
            let (alt, shift) = (state.contains(gdk::ModifierType::ALT_MASK), state.contains(gdk::ModifierType::SHIFT_MASK));
            let plain = !state.intersects(gdk::ModifierType::ALT_MASK | gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::SUPER_MASK);
            let moved = if alt && shift && !state.contains(gdk::ModifierType::CONTROL_MASK) {
                match key {
                    gdk::Key::Up => editing::by_minutes(&now, -15, &zone),
                    gdk::Key::Down => editing::by_minutes(&now, 15, &zone),
                    gdk::Key::Left => editing::by_days(&now, -1, &zone),
                    gdk::Key::Right => editing::by_days(&now, 1, &zone),
                    _ => return glib::Propagation::Proceed,
                }
            } else if plain && in_title(&title) && matches!(key, gdk::Key::Up | gdk::Key::Down) {
                let down = key == gdk::Key::Down;
                if shift {
                    let laid = event_of(&now, &zone);
                    let end = if down { laid.end + editing::SNAP } else { (laid.end - editing::SNAP).max(laid.start + editing::SNAP) };
                    editing::ending_at(&now, end, &zone)
                } else {
                    editing::by_minutes(&now, if down { 30 } else { -30 }, &zone)
                }
            } else {
                return glib::Propagation::Proceed;
            };
            if let Ok(moved) = moved {
                editor.set(moved);
            }
            glib::Propagation::Stop
        });
    }
    column.add_controller(keys);
    Parts { column, title, place, notes, when: editor, details }
}

/// Whether the keyboard focus is in `title` (an entry's focus is held by the text inside it).
fn in_title(title: &gtk::Entry) -> bool {
    let focus = title.root().and_then(|root| root.focus());
    focus.is_some_and(|focus| focus == *title.upcast_ref::<gtk::Widget>() || focus.is_ancestor(title))
}

/// What `popover` closing means for `draft`: with anything changed `changed` is called with the draft, else
/// `unchanged` (Escape, a click elsewhere, the popover closed as it was made). Once.
pub fn settle_on_close(popover: &gtk::Popover, draft: Rc<RefCell<Draft>>, changed: impl FnOnce(Draft) + 'static, unchanged: impl FnOnce() + 'static) {
    let once = RefCell::new(Some((changed, unchanged)));
    popover.connect_closed(move |_| {
        let Some((changed, unchanged)) = once.borrow_mut().take() else { return };
        let draft = draft.borrow().clone();
        if draft.is_changed() { changed(draft) } else { unchanged() }
    });
}

/// A placeholder shown: its draft, its label in the grid and the calendar's colour.
struct Shown {
    window: CalendarWindow,
    draft: Rc<RefCell<Draft>>,
    label: gtk::Label,
    colour: RefCell<String>,
}

impl Shown {
    /// Draws the placeholder where its times are: its title (or "New Event") and its time, in the calendar's colour.
    fn draw(&self) {
        let draft = self.draft.borrow();
        let when: Times = draft.when().clone().into();
        let (area, start, end) = drag::area_of(&self.window, &when);
        let words = format!("{}\n{}", draft.shown_title(), when_text(&when, &self.window.zone_of()));
        drag::place_label(&self.window, &self.label, area, start, end, &words, &self.colour.borrow());
    }

    /// The placeholder leaves the grid.
    fn remove(&self) {
        if self.label.parent().is_some() {
            self.window.ghost_layer().remove(&self.label);
        }
    }
}

thread_local! {
    /// The popover of the placeholder shown, if any: one at a time.
    static OPEN: RefCell<Option<glib::WeakRef<gtk::Popover>>> = const { RefCell::new(None) };
}

/// Shows `draft`, a new event in `user_id`'s account, in the grid with its popover open on the title.
pub fn open(window: &CalendarWindow, user_id: String, draft: Draft) {
    // One at a time: another is settled first, as its popover closing does.
    if let Some(popover) = OPEN.with(|open| open.borrow_mut().take()).and_then(|popover| popover.upgrade()) {
        popover.popdown();
    }
    let calendars = writable(window, &user_id);
    let colour = calendars.iter().find(|(id, _, _)| id == draft.calendar_id()).map_or_else(|| "#273EB2".to_owned(), |(_, _, colour)| colour.clone());
    let when: Times = draft.when().clone().into();
    let current = draft.calendar_id().to_owned();
    let draft = Rc::new(RefCell::new(draft));
    let shown = Rc::new(Shown { window: window.clone(), draft: Rc::clone(&draft), label: drag::ghost_label(window), colour: RefCell::new(colour) });
    shown.draw();
    // Return in the title closes the popover, which settles the placeholder as any close does; Add Details… hands it
    // to the form, which makes the event itself.
    let popover_of = Rc::new(RefCell::new(None::<glib::WeakRef<gtk::Popover>>));
    let handed = Rc::new(Cell::new(false));
    let close = {
        let popover_of = Rc::clone(&popover_of);
        Rc::new(move || {
            if let Some(popover) = popover_of.borrow().as_ref().and_then(|popover| popover.upgrade()) {
                popover.popdown();
            }
        })
    };
    // What a line tells the draft, and the grid.
    let edit_draft = |change: fn(&mut Draft, &str)| -> Rc<dyn Fn(&str)> {
        let (shown, draft) = (Rc::clone(&shown), Rc::clone(&draft));
        Rc::new(move |text| {
            change(&mut draft.borrow_mut(), text);
            shown.draw();
        })
    };
    let lines = Lines {
        on_title: edit_draft(Draft::set_title),
        on_place: edit_draft(Draft::set_location),
        on_notes: edit_draft(Draft::set_description),
        on_calendar: {
            let (shown, draft, calendars) = (Rc::clone(&shown), Rc::clone(&draft), calendars.clone());
            Rc::new(move |id| {
                draft.borrow_mut().set_calendar(id);
                if let Some((_, _, colour)) = calendars.iter().find(|(this, _, _)| this == id) {
                    shown.colour.replace(colour.clone());
                }
                shown.draw();
            })
        },
        on_when: {
            let (shown, draft) = (Rc::clone(&shown), Rc::clone(&draft));
            Rc::new(move |when| {
                draft.borrow_mut().set_when(when.clone().into());
                shown.draw();
            })
        },
        on_return: {
            let close = Rc::clone(&close);
            Rc::new(move || close())
        },
        on_details: {
            let (window, draft, handed, close, user_id) = (window.clone(), Rc::clone(&draft), Rc::clone(&handed), Rc::clone(&close), user_id.clone());
            Rc::new(move || {
                handed.set(true);
                close();
                let draft = draft.borrow().clone();
                let calendar = window.accounts().into_iter().filter(|calendars| calendars.account.user_id == user_id).flat_map(|calendars| calendars.calendars).find(|calendar| calendar.id == draft.calendar_id());
                if let Some(calendar) = calendar {
                    // Cancel in the form puts the person back in this popover with what they typed in it.
                    let back = {
                        let (window, user_id, draft) = (window.clone(), user_id.clone(), draft.clone());
                        Rc::new(move || open(&window, user_id.clone(), draft.clone())) as Rc<dyn Fn()>
                    };
                    form::show_new_or(&window, &user_id, &calendar, draft.form_fields(), &[], Some(back));
                }
            })
        },
    };
    let parts = parts(&window.zone_of(), &when, &calendars, &current, lines);
    let popover = gtk::Popover::builder().child(&parts.column).position(gtk::PositionType::Right).build();
    popover.set_parent(&shown.label);
    popover_of.replace(Some(popover.downgrade()));
    OPEN.with(|open| open.replace(Some(popover.downgrade())));
    window.set_editing(true);
    {
        let close = Rc::clone(&close);
        window.editing_for(&user_id, move || close());
    }
    {
        let (changed_shown, unchanged_shown, handed_changed) = (Rc::clone(&shown), Rc::clone(&shown), Rc::clone(&handed));
        let window = window.clone();
        settle_on_close(
            &popover,
            draft,
            move |draft| {
                changed_shown.remove();
                window.set_editing(false);
                if handed_changed.get() {
                    return;
                }
                // Changed: the placeholder stays in the grid, as the ghost of a change on its way, until the store has
                // the event.
                drag::show_made(&window, &Times::from(draft.when().clone()), draft.shown_title(), &changed_shown.colour.borrow());
                edit::make_draft(&window, user_id, draft);
            },
            move || {
                // As it was made: gone, and nothing was sent.
                unchanged_shown.remove();
                unchanged_shown.window.set_editing(false);
            },
        );
    }
    popover.connect_closed(|popover| {
        let popover = popover.clone();
        glib::idle_add_local_once(move || popover.unparent());
    });
    popover.popup();
    parts.title.grab_focus();
}

/// The calendars of `user_id`'s account that can be written and show: their ID, name and colour.
fn writable(window: &CalendarWindow, user_id: &str) -> Vec<Choice> {
    window
        .accounts()
        .into_iter()
        .filter(|calendars| calendars.account.user_id == user_id)
        .flat_map(|calendars| calendars.calendars.into_iter().filter(|calendar| calendar.writable && window.is_shown(user_id, calendar)).map(|calendar| (calendar.id, calendar.name, calendar.color)))
        .collect()
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use adw::prelude::*;
    use cera_calendar::recurrence::When as Times;
    use cera_core::calendar::{Draft, When};

    use super::{Lines, Parts, parts, settle_on_close};
    use crate::calendar::form::WhenEditor;

    /// What a test does to a draft, and whether that makes it an event.
    type Case = (&'static str, fn(&mut Draft), bool);

    fn zone() -> jiff::tz::TimeZone {
        jiff::tz::TimeZone::get("Europe/Copenhagen").expect("a zone")
    }

    fn hour() -> Times {
        let start = jiff::civil::date(2027, 2, 1).at(10, 0, 0, 0).to_zoned(zone()).expect("a time");
        let end = start.checked_add(jiff::Span::new().hours(1)).expect("later");
        Times::Timed { start, end }
    }

    /// What the popover's lines told the placeholder.
    #[derive(Default)]
    struct Told {
        titles: RefCell<Vec<String>>,
        whens: RefCell<Vec<Times>>,
        places: RefCell<Vec<String>>,
        notes: RefCell<Vec<String>>,
        calendars: RefCell<Vec<String>>,
        returned: Cell<u32>,
        details: Cell<u32>,
    }

    fn lines(told: &Rc<Told>) -> Lines {
        Lines {
            on_title: {
                let told = Rc::clone(told);
                Rc::new(move |text| told.titles.borrow_mut().push(text.to_owned()))
            },
            on_when: {
                let told = Rc::clone(told);
                Rc::new(move |when| told.whens.borrow_mut().push(when.clone()))
            },
            on_place: {
                let told = Rc::clone(told);
                Rc::new(move |text| told.places.borrow_mut().push(text.to_owned()))
            },
            on_notes: {
                let told = Rc::clone(told);
                Rc::new(move |text| told.notes.borrow_mut().push(text.to_owned()))
            },
            on_calendar: {
                let told = Rc::clone(told);
                Rc::new(move |id| told.calendars.borrow_mut().push(id.to_owned()))
            },
            on_return: {
                let told = Rc::clone(told);
                Rc::new(move || told.returned.set(told.returned.get() + 1))
            },
            on_details: {
                let told = Rc::clone(told);
                Rc::new(move || told.details.set(told.details.get() + 1))
            },
        }
    }

    fn built(told: &Rc<Told>) -> Parts {
        let calendars = vec![("a".to_owned(), "Work".to_owned(), "#273EB2".to_owned()), ("b".to_owned(), "Home".to_owned(), "#0A77A6".to_owned())];
        parts(&zone(), &hour(), &calendars, "a", lines(told))
    }

    #[test]
    fn each_line_tells_the_placeholder_what_changed() {
        crate::gtk_test::run("each_line_tells_the_placeholder_what_changed", || {
            let told = Rc::new(Told::default());
            let parts = built(&told);
            assert_eq!(parts.title.text().as_str(), "", "the title waits to be typed");
            assert_eq!(parts.title.placeholder_text().as_deref(), Some("New Event"));
            assert!(told.titles.borrow().is_empty() && told.whens.borrow().is_empty(), "showing it changes nothing");
            parts.title.set_text("Lunch");
            assert_eq!(told.titles.borrow().last().map(String::as_str), Some("Lunch"));
            assert_eq!(told.returned.get(), 0, "typing is not Return");
            parts.title.emit_activate();
            assert_eq!(told.returned.get(), 1, "Return in the title");
            parts.place.set_text("Café Noir");
            assert_eq!(told.places.borrow().last().map(String::as_str), Some("Café Noir"));
            parts.notes.buffer().set_text("Bring the plans");
            assert_eq!(told.notes.borrow().last().map(String::as_str), Some("Bring the plans"));
        });
    }

    #[test]
    fn the_times_can_be_changed_before_it_is_made() {
        crate::gtk_test::run("the_times_can_be_changed_before_it_is_made", || {
            let told = Rc::new(Told::default());
            let parts = built(&told);
            parts.when.start_time.set_text("14:00");
            parts.when.start_time.emit_activate();
            let moved = told.whens.borrow().last().cloned().expect("the new times were told");
            let Times::Timed { start, .. } = moved else { panic!("still timed") };
            assert_eq!(start.time(), jiff::civil::time(14, 0, 0, 0));
            // The keys' move, as an event's: 15 minutes later.
            let before = told.whens.borrow().len();
            parts.when.set(cera_calendar::editing::by_minutes(&parts.when.when(), 15, &zone()).expect("later"));
            assert_eq!(told.whens.borrow().len(), before + 1);
        });
    }

    /// Runs the main loop until `done`, five seconds at most.
    fn spin_until(done: impl Fn() -> bool) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !done() && std::time::Instant::now() < until {
            gtk::glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// The maintainer, 2026-12-29: two columns, the icons and one edge where every label and field starts; All Day's
    /// switch at its own size, never stretched; Add Details… at the bottom right.
    #[test]
    fn two_columns_one_edge_and_a_switch_at_its_own_size() {
        crate::gtk_test::run("two_columns_one_edge_and_a_switch_at_its_own_size", || {
            let told = Rc::new(Told::default());
            let parts = built(&told);
            // A switch on its own beside the popover's, at its natural size.
            let alone = gtk::Switch::builder().halign(gtk::Align::Start).valign(gtk::Align::Start).build();
            let both = gtk::Box::new(gtk::Orientation::Vertical, 0);
            both.append(&parts.column);
            both.append(&alone);
            let window = gtk::Window::builder().child(&both).build();
            window.present();
            spin_until(|| parts.when.all_day.width() > 0 && parts.details.width() > 0 && alone.width() > 0);
            let switch = &parts.when.all_day;
            assert!(!switch.hexpands() && switch.halign() == gtk::Align::End && switch.valign() == gtk::Align::Center, "the switch is not stretched");
            assert_eq!((switch.width(), switch.height()), (alone.width(), alone.height()), "the switch keeps its natural size");

            let grid = &parts.column;
            let left = |widget: &gtk::Widget| widget.compute_bounds(grid).expect("in the grid").x();
            let right = |widget: &gtk::Widget| widget.compute_bounds(grid).map(|bounds| bounds.x() + bounds.width()).expect("in the grid");
            let at = |column: i32, line: i32| grid.child_at(column, line).unwrap_or_else(|| panic!("a widget at {column}, {line}"));
            // Lines 1 to 6: All Day, Starts, Ends, the calendar, the place, the notes.
            let edge = left(&at(super::fields::LINES, 1));
            for line in 2..=6 {
                assert_eq!(left(&at(super::fields::LINES, line)), edge, "line {line} starts at the one edge");
            }
            let icons = left(&at(super::fields::ICONS, 1));
            for line in [4, 5, 6] {
                assert_eq!(left(&at(super::fields::ICONS, line)), icons, "line {line}'s icon is in the icons' column");
            }
            assert!(icons < edge, "the icons left of the edge");
            assert_eq!(left(parts.title.upcast_ref()), icons, "the title spans both columns");
            assert_eq!(left(parts.place.upcast_ref()), edge, "the place is a field at the edge");
            assert_eq!(right(parts.details.upcast_ref()), right(parts.title.upcast_ref()), "Add Details… at the right");
            assert!(parts.details.compute_bounds(grid).expect("in the grid").y() > parts.notes.compute_bounds(grid).expect("in the grid").y(), "and at the bottom");
            window.destroy();
        });
    }

    /// GNOME Calendar's way: the end's date only where it differs from the start's. An all-day event keeps both, and
    /// the full form always shows both.
    #[test]
    fn the_end_date_shows_only_where_it_differs() {
        crate::gtk_test::run("the_end_date_shows_only_where_it_differs", || {
            let told = Rc::new(Told::default());
            let parts = built(&told);
            let shown = |widget: &gtk::MenuButton| gtk::prelude::WidgetExt::is_visible(widget);
            assert!(!shown(&parts.when.end_date), "the same day: the end's date hidden");
            assert!(gtk::prelude::WidgetExt::is_visible(&parts.when.end_time), "its time shown");
            let late = jiff::civil::date(2027, 2, 1).at(23, 0, 0, 0).to_zoned(zone()).expect("a time");
            parts.when.set(Times::Timed { start: late.clone(), end: late.checked_add(jiff::Span::new().hours(2)).expect("later") });
            assert!(shown(&parts.when.end_date), "over midnight: the end's date shown");
            parts.when.set(hour());
            assert!(!shown(&parts.when.end_date), "and hidden again");
            let day = jiff::civil::date(2027, 2, 1);
            parts.when.set(Times::AllDay { first: day, last: day });
            assert!(shown(&parts.when.end_date), "all day: both days");
            let form = WhenEditor::new(&hour(), &zone());
            assert!(shown(&form.end_date), "the form shows both");
        });
    }

    /// With no end date shown, an end typed before the start is the next day's: an event over midnight is reachable.
    #[test]
    fn an_end_before_the_start_is_the_next_day() {
        crate::gtk_test::run("an_end_before_the_start_is_the_next_day", || {
            let told = Rc::new(Told::default());
            let parts = built(&told);
            parts.when.end_time.set_text("01:00");
            parts.when.end_time.emit_activate();
            let Some(Times::Timed { start, end }) = told.whens.borrow().last().cloned() else { panic!("the new times were told") };
            assert_eq!(start.datetime(), jiff::civil::date(2027, 2, 1).at(10, 0, 0, 0), "the start stays");
            assert_eq!(end.with_time_zone(zone()).datetime(), jiff::civil::date(2027, 2, 2).at(1, 0, 0, 0), "the end the next day");
            assert!(gtk::prelude::WidgetExt::is_visible(&parts.when.end_date), "its date now shown");
            // A later time on the same day is that day's.
            parts.when.set(hour());
            parts.when.end_time.set_text("12:30");
            parts.when.end_time.emit_activate();
            let Some(Times::Timed { end, .. }) = told.whens.borrow().last().cloned() else { panic!("told") };
            assert_eq!(end.with_time_zone(zone()).datetime(), jiff::civil::date(2027, 2, 1).at(12, 30, 0, 0));
        });
    }

    #[test]
    fn closed_unchanged_nothing_is_made_and_changed_it_is() {
        crate::gtk_test::run("closed_unchanged_nothing_is_made_and_changed_it_is", || {
            let day = jiff::civil::date(2027, 2, 1);
            const LATER: jiff::civil::Date = jiff::civil::date(2027, 2, 2);
            let changes: [Case; 7] = [
                ("nothing", |_| {}, false),
                ("spaces", |draft| draft.set_title("   "), false),
                ("a title put back", |draft| { draft.set_title("Lunch"); draft.set_title("") }, false),
                ("a title", |draft| draft.set_title("Lunch"), true),
                ("a note", |draft| draft.set_description("Bring the plans"), true),
                ("a place", |draft| draft.set_location("Café Noir"), true),
                ("a time", |draft| draft.set_when(When::AllDay { first: jiff::civil::date(2027, 2, 1), last: LATER }), true),
            ];
            for (what, change, made) in changes {
                let draft = Rc::new(RefCell::new(Draft::new("cal", When::AllDay { first: day, last: day })));
                let popover = gtk::Popover::new();
                let outcome = Rc::new(RefCell::new(Vec::<&str>::new()));
                let (changed, unchanged) = (Rc::clone(&outcome), Rc::clone(&outcome));
                settle_on_close(&popover, Rc::clone(&draft), move |_| changed.borrow_mut().push("made"), move || unchanged.borrow_mut().push("dropped"));
                change(&mut draft.borrow_mut());
                popover.emit_by_name::<()>("closed", &[]);
                popover.emit_by_name::<()>("closed", &[]);
                assert_eq!(*outcome.borrow(), [if made { "made" } else { "dropped" }], "{what}: settled once");
            }
        });
    }
}
