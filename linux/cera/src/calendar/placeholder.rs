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
use super::{CalendarWindow, drag, edit, style};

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

/// A calendar the event can go to: its ID, name and colour.
pub type Choice = (String, String, String);

/// The popover's content: the title to type, the times, the calendar, the place, the notes. The tests read each line.
#[cfg_attr(not(test), allow(dead_code))]
pub struct Parts {
    pub column: gtk::Box,
    pub title: gtk::Entry,
    pub place: gtk::Entry,
    pub notes: gtk::TextView,
    pub when: WhenEditor,
}

fn icon(name: &str, spoken: &str) -> gtk::Image {
    let image = gtk::Image::builder().icon_name(name).valign(gtk::Align::Start).margin_top(4).css_classes(["dimmed"]).build();
    image.update_property(&[gtk::accessible::Property::Label(spoken)]);
    image
}

/// The popover's lines for a draft over `when` in `zone`, going to `current` of the calendars `calendars` (one or more).
pub fn parts(zone: &TimeZone, when: &Times, calendars: &[Choice], current: &str, lines: Lines) -> Parts {
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(10).margin_start(12).margin_end(12).margin_top(12).margin_bottom(12).width_request(320).build();
    let title = gtk::Entry::builder().placeholder_text(UNNAMED).hexpand(true).css_classes(["flat", "cera-popover-title"]).build();
    title.update_property(&[gtk::accessible::Property::Label("Title")]);
    {
        let on_title = Rc::clone(&lines.on_title);
        title.connect_changed(move |entry| on_title(entry.text().as_str()));
    }
    {
        let on_return = Rc::clone(&lines.on_return);
        title.connect_activate(move |_| on_return());
    }
    column.append(&title);

    let editor = WhenEditor::new(when, zone);
    let times = gtk::Grid::builder().row_spacing(6).column_spacing(6).build();
    times.attach(&icon("x-office-calendar-symbolic", "When"), 0, 0, 1, 1);
    times.attach(&gtk::Label::builder().label("All Day").xalign(0.0).hexpand(true).build(), 1, 0, 2, 1);
    times.attach(&editor.all_day, 3, 0, 1, 1);
    times.attach(&gtk::Label::builder().label("Starts").xalign(0.0).css_classes(["dimmed"]).build(), 1, 1, 1, 1);
    times.attach(&editor.start_date, 2, 1, 1, 1);
    times.attach(&editor.start_time, 3, 1, 1, 1);
    times.attach(&gtk::Label::builder().label("Ends").xalign(0.0).css_classes(["dimmed"]).build(), 1, 2, 1, 1);
    times.attach(&editor.end_date, 2, 2, 1, 1);
    times.attach(&editor.end_time, 3, 2, 1, 1);
    {
        let on_when = Rc::clone(&lines.on_when);
        editor.on_changed(move |when| on_when(when));
    }
    column.append(&times);

    // The calendar, among the account's that can be written.
    let row = gtk::Box::builder().spacing(10).build();
    let named = |id: &str| calendars.iter().find(|(this, _, _)| this == id).map(|(_, name, colour)| (name.clone(), colour.clone()));
    if calendars.len() > 1 {
        let names: Vec<&str> = calendars.iter().map(|(_, name, _)| name.as_str()).collect();
        let choose = gtk::DropDown::from_strings(&names);
        choose.set_hexpand(true);
        choose.set_selected(calendars.iter().position(|(id, _, _)| id == current).unwrap_or(0) as u32);
        choose.update_property(&[gtk::accessible::Property::Label("Calendar")]);
        let (on_calendar, ids) = (Rc::clone(&lines.on_calendar), calendars.iter().map(|(id, _, _)| id.clone()).collect::<Vec<_>>());
        choose.connect_selected_notify(move |choose| {
            if let Some(id) = ids.get(choose.selected() as usize) {
                on_calendar(id);
            }
        });
        row.append(&icon("view-list-symbolic", "Calendar"));
        row.append(&choose);
    } else if let Some((name, colour)) = named(current) {
        let dot = gtk::Box::builder().valign(gtk::Align::Center).halign(gtk::Align::Center).margin_start(3).margin_end(3).css_classes(["cera-dot"]).build();
        dot.add_css_class(&style::class(&colour));
        row.append(&dot);
        let label = gtk::Label::builder().label(&name).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        label.update_property(&[gtk::accessible::Property::Label(&format!("Calendar: {name}"))]);
        row.append(&label);
    }
    column.append(&row);

    // The place and the notes.
    let place_row = gtk::Box::builder().spacing(10).build();
    place_row.append(&icon("mark-location-symbolic", "Place"));
    let place = gtk::Entry::builder().placeholder_text("Add Place").hexpand(true).css_classes(["flat"]).build();
    place.update_property(&[gtk::accessible::Property::Label("Place")]);
    {
        let on_place = Rc::clone(&lines.on_place);
        place.connect_changed(move |entry| on_place(entry.text().as_str()));
    }
    place_row.append(&place);
    column.append(&place_row);

    let notes_row = gtk::Box::builder().spacing(10).build();
    notes_row.append(&icon("document-edit-symbolic", "Notes"));
    let notes = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).hexpand(true).top_margin(4).bottom_margin(4).left_margin(4).right_margin(4).accepts_tab(false).build();
    notes.update_property(&[gtk::accessible::Property::Label("Notes")]);
    {
        let on_notes = Rc::clone(&lines.on_notes);
        notes.buffer().connect_changed(move |buffer| on_notes(buffer.text(&buffer.start_iter(), &buffer.end_iter(), false).as_str()));
    }
    let frame = gtk::Frame::builder().child(&notes).height_request(64).css_classes(["view"]).hexpand(true).build();
    notes_row.append(&frame);
    column.append(&notes_row);

    let details = gtk::Button::builder().label("Add Details…").css_classes(["flat"]).halign(gtk::Align::Start).tooltip_text("Invitees, a Proton Meet link and the rest, in the full form").build();
    {
        let on_details = Rc::clone(&lines.on_details);
        details.connect_clicked(move |_| on_details());
    }
    column.append(&details);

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
    Parts { column, title, place, notes, when: editor }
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
                let draft = draft.borrow();
                let calendar = window.accounts().into_iter().filter(|calendars| calendars.account.user_id == user_id).flat_map(|calendars| calendars.calendars).find(|calendar| calendar.id == draft.calendar_id());
                if let Some(calendar) = calendar {
                    form::show_new(&window, &user_id, &calendar, draft.form_fields(), &[]);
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
