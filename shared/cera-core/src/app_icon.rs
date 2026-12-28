//! The app icon's looks (DESIGN.md, "The icon"): nine designs, each by day and by night, and the seal's wax, red or
//! violet, so thirty-six looks, all offered under App Icon, each drawn for the three launchers, Mail, Calendar and
//! Contacts ([`Launcher`]), which follow the one look chosen (maintainer, 2026-12-28). What the choice is and what
//! each look is called is the core's; the drawings are `linux/packaging/icons/draw.py`'s and each platform shows them
//! its way (GNOME through the launcher entries' `Icon`, the Mac as the Dock's icon while Cera runs).
//!
//! A person chooses a look for the light style and one for the dark ([`AppIcon`]: a design, by day or by night), and
//! one wax for both ([`Wax`]). A build run from the checkout (the Dev build) shows the same designs in a wax of its own,
//! blue, whichever wax is chosen, so it is never taken for the release.

use serde::{Deserialize, Serialize};

use crate::commands::Platform;

/// The release's icon name in an icon theme, and the Dev build's.
pub const RELEASE_ICON: &str = "dev.hviid.Cera";
pub const DEV_ICON: &str = "dev.hviid.Cera.Dev";

/// One of the nine drawings.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Design {
    /// A shut Roman wax tablet, the object alone: GNOME's default.
    Tablet,
    /// The tablet's board is the icon, edge to edge: the Mac's default.
    SquareTablet,
    TabletOnTile,
    BoxwoodTablet,
    Envelope,
    SquareEnvelope,
    EnvelopeOnTile,
    BlueEnvelope,
    /// The Mac's way on Linux: the tablet's board as Apple's rounded square on Apple's grid, with its depth and a
    /// raised, glassy seal (maintainer, 2026-12-28).
    RoundedTablet,
}

impl Design {
    pub const ALL: [Design; 9] = [
        Design::Tablet,
        Design::SquareTablet,
        Design::TabletOnTile,
        Design::BoxwoodTablet,
        Design::Envelope,
        Design::SquareEnvelope,
        Design::EnvelopeOnTile,
        Design::BlueEnvelope,
        Design::RoundedTablet,
    ];

    /// Its name in files and in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Design::Tablet => "tablet",
            Design::SquareTablet => "tablet-square",
            Design::TabletOnTile => "tablet-tile",
            Design::BoxwoodTablet => "tablet-boxwood",
            Design::Envelope => "envelope",
            Design::SquareEnvelope => "envelope-square",
            Design::EnvelopeOnTile => "envelope-tile",
            Design::BlueEnvelope => "envelope-blue",
            Design::RoundedTablet => "tablet-rounded",
        }
    }

    /// Its name as Preferences shows it.
    pub fn title(self) -> &'static str {
        match self {
            Design::Tablet => "Tablet",
            Design::SquareTablet => "Square Tablet",
            Design::TabletOnTile => "Tablet on a Tile",
            Design::BoxwoodTablet => "Boxwood Tablet",
            Design::Envelope => "Envelope",
            Design::SquareEnvelope => "Square Envelope",
            Design::EnvelopeOnTile => "Envelope on a Tile",
            Design::BlueEnvelope => "Blue Envelope",
            Design::RoundedTablet => "Rounded Tablet",
        }
    }

    pub fn parse(key: &str) -> Option<Design> {
        Design::ALL.into_iter().find(|design| design.key() == key)
    }
}

/// The seal's wax: red by default (sealing wax's own), violet the alternative (Proton's colour, never its shapes).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Wax {
    #[default]
    Red,
    Violet,
}

impl Wax {
    pub const ALL: [Wax; 2] = [Wax::Red, Wax::Violet];

    pub fn title(self) -> &'static str {
        match self {
            Wax::Red => "Red",
            Wax::Violet => "Violet",
        }
    }
}

/// The launchers a look is drawn for (DESIGN.md, "Calendar and Contacts have launchers of their own"): Mail, the app's
/// own, and Calendar's and Contacts', each with an icon of its own in every look, and all three set at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Launcher {
    Mail,
    Calendar,
    Contacts,
}

impl Launcher {
    pub const ALL: [Launcher; 3] = [Launcher::Mail, Launcher::Calendar, Launcher::Contacts];

    /// What follows the app's name in the launcher's ID and in its icons' names: `.Calendar` in
    /// `dev.hviid.Cera.Calendar`, nothing for Mail's.
    pub fn suffix(self) -> &'static str {
        match self {
            Launcher::Mail => "",
            Launcher::Calendar => ".Calendar",
            Launcher::Contacts => ".Contacts",
        }
    }
}

/// A look for one style: a design, by day or by night. Written as its design's key with `-night` for the night drawing
/// (`tablet-square-night`), which is how the settings keep it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AppIcon {
    pub design: Design,
    pub night: bool,
}

impl AppIcon {
    /// Every choice, each design by day and then by night: eighteen.
    pub fn all() -> impl Iterator<Item = AppIcon> {
        Design::ALL.into_iter().flat_map(|design| [false, true].map(|night| AppIcon { design, night }))
    }

    /// Its name in the settings.
    pub fn key(self) -> String {
        format!("{}{}", self.design.key(), if self.night { "-night" } else { "" })
    }

    pub fn parse(key: &str) -> Option<AppIcon> {
        let (design, night) = key.strip_suffix("-night").map_or((key, false), |design| (design, true));
        Some(AppIcon { design: Design::parse(design)?, night })
    }

    /// Its name as Preferences shows it: "Tablet by Day", "Square Tablet by Night".
    pub fn title(self) -> String {
        format!("{} by {}", self.design.title(), if self.night { "Night" } else { "Day" })
    }

    /// What each platform shows until the person chooses (DESIGN.md, "The icon"): Tablet on GNOME and Square Tablet on
    /// the Mac. The Mac's follows the appearance, by day in the light style and by night in the dark; GNOME's is by day
    /// in both (maintainer, 2026-12-28). The night looks are offered under App Icon.
    pub fn default_for(platform: Platform, dark: bool) -> AppIcon {
        match platform {
            Platform::Linux => AppIcon { design: Design::Tablet, night: false },
            Platform::Mac => AppIcon { design: Design::SquareTablet, night: dark },
        }
    }

    /// Mail's look's name in an icon theme ([`icon_name_for`](Self::icon_name_for) Mail).
    pub fn icon_name(self, wax: Wax, dev: bool) -> String {
        self.icon_name_for(Launcher::Mail, wax, dev)
    }

    /// The look's name in an icon theme for a launcher: the launcher's ID for Tablet by day in red (the icon every
    /// install puts in the theme: `dev.hviid.Cera`, `dev.hviid.Cera.Calendar`), the design's key and `-night` and
    /// `-violet` after it for the others (`dev.hviid.Cera.Contacts-envelope-night-violet`). The Dev build's own wax
    /// stands for every wax (`dev.hviid.Cera.Dev.Calendar-tablet-night`), so a Dev build's look is never a release's.
    pub fn icon_name_for(self, launcher: Launcher, wax: Wax, dev: bool) -> String {
        let base = format!("{}{}", if dev { DEV_ICON } else { RELEASE_ICON }, launcher.suffix());
        let violet = !dev && wax == Wax::Violet;
        if self.design == Design::Tablet && !self.night && !violet {
            return base;
        }
        format!("{base}-{}{}", self.key(), if violet { "-violet" } else { "" })
    }

    /// Whether the icon theme of an install has this look under [`icon_name_for`](Self::icon_name_for): only the
    /// release's default look does, for each launcher. Every other name is a drawing the program carries, so a desktop
    /// outside Cera's process can be given its path instead.
    pub fn in_the_theme(self, wax: Wax, dev: bool) -> bool {
        !dev && self.icon_name(wax, dev) == RELEASE_ICON
    }
}

impl TryFrom<String> for AppIcon {
    type Error = String;

    fn try_from(key: String) -> Result<Self, Self::Error> {
        AppIcon::parse(&key).ok_or_else(|| format!("no app icon is called {key:?}"))
    }
}

impl From<AppIcon> for String {
    fn from(icon: AppIcon) -> String {
        icon.key()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn eighteen_choices_and_thirty_six_looks_with_names_of_their_own() {
        assert_eq!(AppIcon::all().count(), 18);
        let names: HashSet<String> = AppIcon::all().flat_map(|icon| Wax::ALL.map(|wax| icon.icon_name(wax, false))).collect();
        assert_eq!(names.len(), 36, "every look, one name");
        let dev: HashSet<String> = AppIcon::all().flat_map(|icon| Wax::ALL.map(|wax| icon.icon_name(wax, true))).collect();
        assert_eq!(dev.len(), 18, "the Dev build's wax stands for every wax: eighteen names");
        assert!(names.is_disjoint(&dev));
    }

    #[test]
    fn each_look_has_three_names_one_for_each_launcher() {
        let mut every = HashSet::new();
        for icon in AppIcon::all() {
            for wax in Wax::ALL {
                for dev in [false, true] {
                    let names = Launcher::ALL.map(|launcher| icon.icon_name_for(launcher, wax, dev));
                    assert_eq!(names[0], icon.icon_name(wax, dev), "Mail's is the app's");
                    assert_eq!(names[1], names[0].replacen(".Cera", ".Cera.Calendar", 1).replacen(".Calendar.Dev", ".Dev.Calendar", 1));
                    assert_eq!(names[2], names[0].replacen(".Cera", ".Cera.Contacts", 1).replacen(".Contacts.Dev", ".Dev.Contacts", 1));
                    every.extend(names);
                }
            }
        }
        assert_eq!(every.len(), 3 * (36 + 18), "every launcher's every look, one name");
        let rounded = AppIcon::parse("tablet-rounded-night").unwrap();
        assert_eq!(rounded.icon_name_for(Launcher::Calendar, Wax::Violet, false), "dev.hviid.Cera.Calendar-tablet-rounded-night-violet");
        assert_eq!(rounded.icon_name_for(Launcher::Contacts, Wax::Red, true), "dev.hviid.Cera.Dev.Contacts-tablet-rounded-night");
        let tablet = AppIcon::parse("tablet").unwrap();
        assert_eq!(tablet.icon_name_for(Launcher::Calendar, Wax::Red, false), "dev.hviid.Cera.Calendar", "the launcher's own ID");
        assert_eq!(tablet.icon_name_for(Launcher::Contacts, Wax::Red, true), "dev.hviid.Cera.Dev.Contacts");
    }

    #[test]
    fn a_choice_reads_back_from_its_key_and_anything_else_is_none() {
        for icon in AppIcon::all() {
            assert_eq!(AppIcon::parse(&icon.key()), Some(icon));
            let json = serde_json::to_string(&icon).unwrap();
            assert_eq!(serde_json::from_str::<AppIcon>(&json).unwrap(), icon);
        }
        assert_eq!(AppIcon::parse("tablet-square-night"), Some(AppIcon { design: Design::SquareTablet, night: true }));
        for wrong in ["", "sand", "night", "tablet-night-night", "tablet-violet", "Tablet"] {
            assert_eq!(AppIcon::parse(wrong), None, "{wrong:?}");
        }
    }

    #[test]
    fn names_follow_the_drawings_files() {
        let day = AppIcon { design: Design::Tablet, night: false };
        assert_eq!(day.icon_name(Wax::Red, false), "dev.hviid.Cera");
        assert_eq!(day.icon_name(Wax::Violet, false), "dev.hviid.Cera-tablet-violet");
        let night = AppIcon { design: Design::Tablet, night: true };
        assert_eq!(night.icon_name(Wax::Red, false), "dev.hviid.Cera-tablet-night");
        assert_eq!(night.icon_name(Wax::Violet, false), "dev.hviid.Cera-tablet-night-violet");
        let square = AppIcon { design: Design::SquareTablet, night: false };
        assert_eq!(square.icon_name(Wax::Red, false), "dev.hviid.Cera-tablet-square");
        assert_eq!(day.icon_name(Wax::Violet, true), "dev.hviid.Cera.Dev", "the Dev build ignores the wax");
        assert_eq!(night.icon_name(Wax::Red, true), "dev.hviid.Cera.Dev-tablet-night");
    }

    #[test]
    fn only_the_releases_default_is_in_every_icon_theme() {
        for icon in AppIcon::all() {
            for wax in Wax::ALL {
                let in_theme = icon.in_the_theme(wax, false);
                assert_eq!(in_theme, icon == AppIcon { design: Design::Tablet, night: false } && wax == Wax::Red, "{icon:?} {wax:?}");
                assert!(!icon.in_the_theme(wax, true), "the Dev build's icon is in no theme");
            }
        }
    }

    #[test]
    fn the_defaults_are_designs() {
        assert_eq!(AppIcon::default_for(Platform::Linux, false).key(), "tablet");
        assert_eq!(AppIcon::default_for(Platform::Linux, true).key(), "tablet", "GNOME's is by day in the dark style too");
        assert_eq!(AppIcon::default_for(Platform::Mac, false).key(), "tablet-square");
        assert_eq!(AppIcon::default_for(Platform::Mac, true).key(), "tablet-square-night");
        assert_eq!(Wax::default(), Wax::Red, "red unless chosen (DESIGN.md)");
    }

    #[test]
    fn titles_differ_and_say_day_or_night() {
        let titles: HashSet<String> = AppIcon::all().map(AppIcon::title).collect();
        assert_eq!(titles.len(), 18);
        assert_eq!(AppIcon { design: Design::BlueEnvelope, night: true }.title(), "Blue Envelope by Night");
    }
}
