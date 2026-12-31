//! The time zone picker on GNOME (DESIGN.md, "Time zones"): Go To's list (`crate::goto`) over the core's rows
//! (`cera_core::zone_picker`), under Go To's rules. It is a list a person opens from a row that holds a zone ([`ZoneRow`])
//! and gives the zone chosen to whatever asked (the event's pane, a setting), so the same picker serves the event's
//! zones, the secondary time zone and the auto-reply's.
//!
//! Each row is a place on the clock: its city, then the time there now, its offset and its country; typing finds any
//! word of the city, the country, the offset ("utc+2") or the abbreviation ("cet"). Enter chooses the row and closes;
//! Escape closes with nothing changed. Nothing is asked of Proton: the zones are local data.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::goto::Row;
use cera_core::zone_picker::{Opened, label, rows, zone_of_row};
use gtk::glib;
use jiff::tz::TimeZone;

use crate::goto::{Before, GoTo, Learned, Level};

/// A time of day as the desktop's clock writes it, for a moment in some zone: the clock there, not here.
fn clock(at: &jiff::Zoned) -> String {
    let time = at.datetime();
    glib::DateTime::from_utc(i32::from(time.year()), i32::from(time.month()), i32::from(time.day()), i32::from(time.hour()), i32::from(time.minute()), 0.0)
        .map(|time| crate::clock::clock_of(&time))
        .unwrap_or_else(|_| at.strftime("%H:%M").to_string())
}

/// The zone this computer is in, as Proton keeps it; None where it has no name.
pub fn system_zone() -> Option<String> {
    TimeZone::system().iana_name().map(|name| cera_calendar::zones::proton_zone(name).to_owned())
}

/// The picker's list for `title` ("Time Zone", "End Time Zone"), the field holding `current`: what Enter does on a row
/// is `chosen` with the zone's name as Proton keeps it.
pub fn level(title: &str, current: &str, learned: Rc<Learned>, chosen: Rc<dyn Fn(String)>) -> Level {
    let here = TimeZone::system();
    let system = system_zone();
    let opened = Opened { now: jiff::Timestamp::now(), here: &here, system: system.as_deref(), current: Some(cera_calendar::zones::proton_zone(current)) };
    let rows: Vec<Row> = rows(&opened, &clock);
    Level {
        title: title.to_owned(),
        placeholder: cera_core::zone_picker::PLACEHOLDER.to_owned(),
        header: None,
        person_card: None,
        rows,
        before: Before::All,
        create: None,
        reads: None,
        reads_first: false,
        line: None,
        search: None,
        suggest: false,
        learned,
        act: Rc::new(move |row, _| {
            if let Some(zone) = zone_of_row(&row.id) {
                chosen(zone.to_owned());
            }
            None
        }),
    }
}

/// What a [`ZoneRow`] tells when the person picks a zone.
type Chosen = Rc<dyn Fn(&str)>;

/// What a [`ZoneRow`] holds, apart from its widgets (which the row's own signals must not keep alive).
struct State {
    zone: RefCell<String>,
    chosen: RefCell<Option<Chosen>>,
    goto: Rc<GoTo>,
}

/// A row that holds a time zone and opens the picker: its title says what the zone is for, its value at the end the
/// zone ("New York · UTC-05:00", "UTC"), and a click or Enter opens the list.
#[derive(Clone)]
pub struct ZoneRow {
    row: adw::ActionRow,
    value: gtk::Label,
    state: Rc<State>,
}

/// A [`ZoneRow`] that does not keep its widgets alive, for what a request to Proton does when it comes back.
#[derive(Clone)]
pub struct WeakZoneRow {
    row: glib::WeakRef<adw::ActionRow>,
    value: glib::WeakRef<gtk::Label>,
    state: Rc<State>,
}

impl WeakZoneRow {
    pub fn upgrade(&self) -> Option<ZoneRow> {
        Some(ZoneRow { row: self.row.upgrade()?, value: self.value.upgrade()?, state: Rc::clone(&self.state) })
    }
}

impl std::ops::Deref for ZoneRow {
    type Target = adw::ActionRow;
    fn deref(&self) -> &adw::ActionRow {
        &self.row
    }
}

impl ZoneRow {
    /// A row titled `title` holding `zone` (as Proton keeps it; this computer's where none is given).
    pub fn new(title: &str, zone: Option<&str>) -> Self {
        let row = adw::ActionRow::builder().title(title).activatable(true).build();
        let value = gtk::Label::builder().valign(gtk::Align::Center).ellipsize(gtk::pango::EllipsizeMode::End).build();
        value.add_css_class("dim-label");
        row.add_suffix(&value);
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let this = Self { row, value, state: Rc::new(State { zone: RefCell::default(), chosen: RefCell::default(), goto: GoTo::new() }) };
        this.set_zone(zone.or(system_zone().as_deref()).unwrap_or("UTC"));
        let weak = this.downgrade();
        this.row.connect_activated(move |_| {
            if let Some(this) = weak.upgrade() {
                this.open();
            }
        });
        this
    }

    pub fn downgrade(&self) -> WeakZoneRow {
        WeakZoneRow { row: self.row.downgrade(), value: self.value.downgrade(), state: Rc::clone(&self.state) }
    }

    /// The zone held, as Proton keeps it.
    pub fn zone(&self) -> String {
        self.state.zone.borrow().clone()
    }

    /// Holds `zone` and shows it, without telling who chose.
    pub fn set_zone(&self, zone: &str) {
        let kept = cera_calendar::zones::proton_zone(zone).to_owned();
        let words = label(&kept, jiff::Timestamp::now());
        self.value.set_label(&words);
        self.state.zone.replace(kept);
    }

    /// Calls `chosen` with the zone the person picks, never for a zone set by [`ZoneRow::set_zone`].
    pub fn connect_chosen(&self, chosen: impl Fn(&str) + 'static) {
        self.state.chosen.replace(Some(Rc::new(chosen)));
    }

    /// Opens the picker over the row.
    pub fn open(&self) {
        let (weak, title) = (self.downgrade(), self.row.title().to_string());
        let picked: Rc<dyn Fn(String)> = Rc::new(move |zone| {
            let Some(this) = weak.upgrade() else { return };
            this.set_zone(&zone);
            let chosen = this.state.chosen.borrow().clone();
            if let Some(chosen) = chosen {
                chosen(&zone);
            }
        });
        self.state.goto.open(&self.row, level(&title, &self.zone(), Learned::open("pickers.json"), picked), "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spin(for_ms: u64) {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(for_ms);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Types `text` in the open picker as a person does, lets the rows follow it, and returns Return.
    fn type_and_return(row: &ZoneRow, text: &str) {
        let entry = row.state.goto.entry().expect("the picker shows");
        entry.set_text(text);
        spin(300);
        entry.emit_by_name::<()>("activate", &[]);
        spin(150);
    }

    /// D5 and D6 on the screen: a city found by any word of it ("york"), Return chooses the top row and the row says
    /// it; Escape chooses nothing; a zone Proton refuses (`Etc/UTC`, this computer's on the lab VM) shows as UTC.
    #[test]
    fn the_picker_finds_a_city_by_any_word_and_return_chooses_it() {
        crate::gtk_test::run("the_picker_finds_a_city_by_any_word_and_return_chooses_it", || {
            let window = gtk::Window::new();
            let row = ZoneRow::new("Time Zone", Some("Europe/Copenhagen"));
            let list = gtk::ListBox::new();
            list.append(&*row);
            window.set_child(Some(&list));
            window.present();
            let chosen: Rc<RefCell<Vec<String>>> = Rc::default();
            let told = Rc::clone(&chosen);
            row.connect_chosen(move |zone| told.borrow_mut().push(zone.to_owned()));
            assert!(row.value.label().starts_with("Copenhagen · UTC+0"), "{}", row.value.label());

            // "york" is a word of New York, not the start of its name.
            row.open();
            spin(100);
            type_and_return(&row, "york");
            assert_eq!(*chosen.borrow(), ["America/New_York"]);
            assert_eq!(row.zone(), "America/New_York");
            assert!(row.value.label().starts_with("New York · UTC-0"), "{}", row.value.label());
            assert!(!row.state.goto.is_open(), "Return chooses and closes");

            // The country, and the offset as it is typed.
            row.open();
            spin(100);
            type_and_return(&row, "japan");
            assert_eq!(row.zone(), "Asia/Tokyo");
            row.open();
            spin(100);
            type_and_return(&row, "utc+5:30");
            let india = row.zone();
            // Several zones are UTC+5:30 (India's two names, Sri Lanka's): the top one is one of them.
            let offset = jiff::tz::TimeZone::get(&india).map(|zone| zone.to_offset(jiff::Timestamp::now()).seconds()).ok();
            assert_eq!(offset, Some(5 * 3600 + 1800), "{india}");

            // Escape closes with nothing chosen.
            row.open();
            spin(100);
            let entry = row.state.goto.entry().expect("the picker shows");
            entry.set_text("sydney");
            spin(300);
            entry.emit_by_name::<()>("stop-search", &[]);
            spin(100);
            assert!(!row.state.goto.is_open());
            assert_eq!(row.zone(), india);
            assert_eq!(chosen.borrow().len(), 3);

            // UTC is UTC, and a zone Proton refuses is shown as the one it keeps.
            let utc = ZoneRow::new("Time Zone", Some("Etc/UTC"));
            assert_eq!(utc.zone(), "UTC");
            assert_eq!(utc.value.label(), "UTC");
            row.open();
            spin(100);
            type_and_return(&row, "utc");
            assert_eq!(row.zone(), "UTC", "UTC is a row, and the first match of \"utc\"");
            window.destroy();
        });
    }
}
