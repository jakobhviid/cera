//! The desktop's clock format, 12 or 24 hours, for every time Cera shows.
//!
//! Copied from Vox Nubis (`linux/vox-nubis/src/util.rs`, revision 8a399d0), MIT License, Copyright (c) 2026 Jakob
//! Hviid; Cera depends on none of the maintainer's other apps (DESIGN.md, "Direction").

use gtk::glib;

/// Whether Cera runs in a Flatpak.
pub fn sandboxed() -> bool {
    std::path::Path::new("/.flatpak-info").exists()
}

/// Whether the desktop's clock is 12-hour (`follow_clock_format`).
pub fn twelve_hour() -> bool {
    TWELVE_HOUR.with(std::cell::Cell::get)
}

/// A time of day as the desktop's clock shows it: "14:05", or "2:05 PM".
pub fn clock_of(time: &glib::DateTime) -> String {
    time.format(clock_pattern(twelve_hour())).map(|text| text.trim().to_string()).unwrap_or_default()
}

/// A time of day as the desktop's clock shows it ("14:05", or "2:05 PM"), for the core's words of typed times
/// (`cera_core::times`).
pub fn time_words(time: jiff::civil::Time) -> String {
    glib::DateTime::from_local(2026, 1, 1, i32::from(time.hour()), i32::from(time.minute()), 0.0).map(|time| clock_of(&time)).unwrap_or_default()
}

/// Whether numeric dates are written day first in the person's locale ("23/04/2026"; "04/23/2026" is month first).
pub fn day_first() -> bool {
    let sample = glib::DateTime::from_utc(2026, 4, 23, 12, 0, 0.0).ok().and_then(|time| time.format("%x").ok());
    sample.is_none_or(|text| match (text.find("23"), text.find('4')) {
        (Some(day), Some(month)) => day < month,
        _ => true,
    })
}

/// How the person writes times, for the one reader of typed times (`cera_core::times::Writing`): the desktop's clock,
/// the locale's order of a numeric date, and the week's first day as `week_start` says.
pub fn writing(week_start: jiff::civil::Weekday) -> cera_core::times::Writing {
    cera_core::times::Writing { twelve_hour: twelve_hour(), day_first: day_first(), week_start }
}

/// The time of day as GNOME's clock shows it: "14:05", or "2:05 PM".
pub fn clock_pattern(twelve_hour: bool) -> &'static str {
    if twelve_hour { "%-l:%M %p" } else { "%H:%M" }
}

thread_local! {
    /// The desktop's clock format (`follow_clock_format`): whether times are 12-hour.
    static TWELVE_HOUR: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What tells of the clock format's changes, kept for the app's lifetime.
    static CLOCK_SOURCE: std::cell::RefCell<Option<glib::Object>> = const { std::cell::RefCell::new(None) };
}

/// Whether the session is KDE Plasma's, as `XDG_CURRENT_DESKTOP` says (a Flatpak is given it too).
pub fn on_plasma() -> bool {
    std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktops| desktops.split(':').any(|desktop| desktop.eq_ignore_ascii_case("KDE")))
}

/// Whether the time locale (`LC_TIME`) writes the time of day with a 12-hour clock: whether 13:00 in its own format
/// (`%X`) says 1 rather than 13. Plasma's Region & Language sets the session's `LC_TIME`, and Plasma's clock and KDE's
/// apps follow it.
fn locale_twelve_hour() -> bool {
    glib::DateTime::from_utc(2026, 1, 1, 13, 0, 0.0).ok().and_then(|time| time.format("%X").ok()).is_some_and(|text| says_one_for_thirteen(&text))
}

/// Whether a time of day written for 13:00 says 1 rather than 13.
fn says_one_for_thirteen(text: &str) -> bool {
    !text.contains("13")
}

/// Whether the C library writes times in the locale the environment names (`LC_ALL`, `LC_TIME` or `LANG`): false where
/// that locale's data is missing, as in a Flatpak whose runtime lacks the language, and times would come out in C's
/// 24-hour format whatever the region.
fn time_locale_in_effect() -> bool {
    // SAFETY: setlocale with a null locale only reads the current one; GTK set it as it started.
    let current = unsafe { libc::setlocale(libc::LC_TIME, std::ptr::null()) };
    let current = if current.is_null() { String::new() } else { unsafe { std::ffi::CStr::from_ptr(current) }.to_string_lossy().into_owned() };
    let named = ["LC_ALL", "LC_TIME", "LANG"].iter().find_map(|name| std::env::var(name).ok().filter(|value| !value.is_empty())).unwrap_or_default();
    let plain = |locale: &str| locale.is_empty() || locale == "C" || locale == "POSIX" || locale.starts_with("C.");
    plain(&named) || !plain(&current)
}

/// Plasma's layout file, where each of its widgets keeps its settings (`plasmashell` writes it).
fn plasma_layout_file() -> std::path::PathBuf {
    glib::user_config_dir().join("plasma-org.kde.plasma.desktop-appletsrc")
}

/// The 12 or 24-hour choice of Plasma's digital clocks, from the layout file's text: each clock's `use24hFormat`
/// (Appearance, "Use 24-hour clock"), 0 for 12 hours, 2 for 24, 1 (its default) to follow the region. Some when the
/// clocks that choose agree (true for 12 hours); None when none chooses, or they differ.
fn plasma_clock_choice(layout: &str) -> Option<bool> {
    const CLOCK: &str = "org.kde.plasma.digitalclock";
    let mut clocks = Vec::new();
    let mut choices = Vec::new();
    let mut group = String::new();
    for line in layout.lines().map(str::trim) {
        if line.starts_with('[') && line.ends_with(']') {
            group = line.to_owned();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else { continue };
        // A key may carry a KConfig mark, `use24hFormat[$i]`.
        let key = key.split('[').next().unwrap_or_default().trim();
        if key == "plugin" && value.trim() == CLOCK {
            clocks.push(group.clone());
        } else if key == "use24hFormat" {
            choices.push((group.clone(), value.trim().to_owned()));
        }
    }
    let mut chosen = None;
    for (group, value) in choices {
        let Some(clock) = group.strip_suffix("[Configuration][Appearance]") else { continue };
        if !clocks.iter().any(|known| known == clock) {
            continue;
        }
        let twelve = match value.as_str() {
            "0" => true,
            "2" => false,
            _ => continue,
        };
        if chosen.is_some_and(|earlier| earlier != twelve) {
            return None;
        }
        chosen = Some(twelve);
    }
    chosen
}

/// Whether times are 12-hour on Plasma: as its clock in the panel shows them, which follows the region unless the
/// clock's own settings choose (`plasma_clock_choice`).
fn plasma_twelve_hour() -> bool {
    std::fs::read_to_string(plasma_layout_file()).ok().and_then(|layout| plasma_clock_choice(&layout)).unwrap_or_else(locale_twelve_hour)
}

/// Follows the desktop's clock format (12 or 24 hours) for every time the app shows, calling `changed` when it
/// changes so what shows times draws them again. On KDE Plasma, as its clock in the panel shows times
/// (`plasma_twelve_hour`): the clock's own choice where it makes one, followed as Plasma saves it, else the time
/// locale's (`locale_twelve_hour`; a new login takes a change of region). Plasma sets no `clock-format`, and
/// GSettings' default for it is 12-hour only where gsettings-desktop-schemas translates it so (American English, not
/// Canadian or Indian). A Flatpak cannot read the clock's file, so it follows the region alone there, and the portal
/// where the sandbox lacks the region's locale. Elsewhere, in a Flatpak, the setting is read through the Settings
/// portal, as the sandbox's own GSettings are the app's, not the desktop's; outside one, GNOME's `clock-format` from
/// GSettings, where the portal may not run. GTK and libadwaita do not expose it. Without either, times stay 24-hour.
pub fn follow_clock_format(changed: impl Fn() + 'static) {
    use gtk::gio;
    use gtk::prelude::*;
    let changed = std::rc::Rc::new(changed);
    let take = move |value: &str| {
        let twelve = value == "12h";
        if TWELVE_HOUR.with(|current| current.replace(twelve)) != twelve {
            changed();
        }
    };
    if on_plasma() && (!sandboxed() || time_locale_in_effect()) {
        let format = || if plasma_twelve_hour() { "12h" } else { "24h" };
        take(format());
        let Ok(monitor) = gio::File::for_path(plasma_layout_file()).monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE) else { return };
        monitor.connect_changed(move |_, _, _, event| {
            if matches!(event, gio::FileMonitorEvent::ChangesDoneHint | gio::FileMonitorEvent::Created | gio::FileMonitorEvent::MovedIn | gio::FileMonitorEvent::Renamed) {
                take(format());
            }
        });
        CLOCK_SOURCE.with(|source| *source.borrow_mut() = Some(monitor.upcast()));
        return;
    }
    if sandboxed() {
        gio::DBusProxy::for_bus(
            gio::BusType::Session,
            gio::DBusProxyFlags::DO_NOT_AUTO_START_AT_CONSTRUCTION,
            None,
            "org.freedesktop.portal.Desktop",
            "/org/freedesktop/portal/desktop",
            "org.freedesktop.portal.Settings",
            gio::Cancellable::NONE,
            move |proxy| {
                let Ok(proxy) = proxy else { return };
                let take = std::rc::Rc::new(take);
                proxy.connect_local("g-signal", false, glib::clone!(
                    #[strong]
                    take,
                    move |values| {
                        let name = values.get(2).and_then(|value| value.get::<String>().ok());
                        let parameters = values.get(3).and_then(|value| value.get::<glib::Variant>().ok());
                        if let (Some("SettingChanged"), Some(parameters)) = (name.as_deref(), parameters)
                            && let Some((namespace, key, value)) = parameters.get::<(String, String, glib::Variant)>()
                            && namespace == "org.gnome.desktop.interface"
                            && key == "clock-format"
                            && let Some(value) = portal_string(&value)
                        {
                            take(&value);
                        }
                        None
                    }
                ));
                // ReadOne is the portal's second version; Read, which wraps the value once more, its first.
                let arguments = ("org.gnome.desktop.interface", "clock-format").to_variant();
                let (first, again) = (proxy.clone(), arguments.clone());
                proxy.call("ReadOne", Some(&arguments), gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, move |answer| {
                    let read = |answer: Result<glib::Variant, glib::Error>| answer.ok().and_then(|answer| answer.child_value(0).get::<glib::Variant>()).and_then(|value| portal_string(&value));
                    match read(answer) {
                        Some(value) => take(&value),
                        None => first.call("Read", Some(&again), gio::DBusCallFlags::NONE, 2000, gio::Cancellable::NONE, move |answer| {
                            if let Some(value) = read(answer) {
                                take(&value);
                            }
                        }),
                    }
                });
                CLOCK_SOURCE.with(|source| *source.borrow_mut() = Some(proxy.upcast()));
            },
        );
        return;
    }
    let Some(schema) = gio::SettingsSchemaSource::default().and_then(|source| source.lookup("org.gnome.desktop.interface", true)) else { return };
    if !schema.has_key("clock-format") {
        return;
    }
    let settings = gio::Settings::new("org.gnome.desktop.interface");
    take(&settings.string("clock-format"));
    settings.connect_changed(Some("clock-format"), move |settings, key| take(&settings.string(key)));
    CLOCK_SOURCE.with(|source| *source.borrow_mut() = Some(settings.upcast()));
}

/// A string from the portal, unwrapping the variants it may be boxed in.
fn portal_string(value: &glib::Variant) -> Option<String> {
    let mut value = value.clone();
    while value.is_type(glib::VariantTy::VARIANT) {
        value = value.as_variant()?;
    }
    value.get::<String>()
}

/// A moment's time of day as the desktop's clock writes it, in this computer's zone: the core's words take it
/// (`cera_core::composer::window`).
pub fn clock_of_zoned(time: &jiff::Zoned) -> String {
    let time = time.with_time_zone(jiff::tz::TimeZone::system());
    glib::DateTime::from_local(
        i32::from(time.year()),
        i32::from(time.month()),
        i32::from(time.day()),
        i32::from(time.hour()),
        i32::from(time.minute()),
        0.0,
    )
    .map(|time| clock_of(&time))
    .unwrap_or_default()
}

/// Now, in this computer's zone.
pub fn now_zoned() -> jiff::Zoned {
    jiff::Zoned::now()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_clock_follows_the_desktops_format() {
        let time = glib::DateTime::from_utc(2026, 12, 26, 14, 5, 0.0).expect("a time");
        assert_eq!(time.format(clock_pattern(false)).expect("formats"), "14:05");
        assert!(time.format(clock_pattern(true)).expect("formats").starts_with("2:05"));
    }

    #[test]
    fn a_locale_that_writes_1_pm_for_13_00_has_a_12_hour_clock() {
        assert!(!says_one_for_thirteen("13:00:00"));
        assert!(!says_one_for_thirteen("kl. 13.00 +0000"));
        assert!(says_one_for_thirteen("01:00:00 PM"));
    }

    #[test]
    fn plasmas_clocks_choose_only_when_they_agree() {
        let clock = "[Containments][1][Applets][2]\nplugin=org.kde.plasma.digitalclock\n";
        let twelve = format!("{clock}[Containments][1][Applets][2][Configuration][Appearance]\nuse24hFormat=0\n");
        assert_eq!(plasma_clock_choice(&twelve), Some(true));
        let region = format!("{clock}[Containments][1][Applets][2][Configuration][Appearance]\nuse24hFormat=1\n");
        assert_eq!(plasma_clock_choice(&region), None);
    }
}
