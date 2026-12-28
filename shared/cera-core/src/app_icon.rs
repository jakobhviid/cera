//! The app icon's looks (DESIGN.md, "The icon"): eight designs, each by day and by night, and the seal's wax, red or
//! violet, so thirty-two looks, all offered under App Icon. What the choice is and what each look is called is the
//! core's; the drawings are `linux/packaging/icons/draw.py`'s and each platform shows them its way (GNOME through the
//! launcher entry's `Icon`, the Mac as the Dock's icon while Cera runs).
//!
//! A person chooses a look for the light style and one for the dark ([`AppIcon`]: a design, by day or by night), and
//! one wax for both ([`Wax`]). A build run from the checkout (the Dev build) shows the same designs in a wax of its own,
//! blue, whichever wax is chosen, so it is never taken for the release.

use serde::{Deserialize, Serialize};

use crate::commands::Platform;

/// The release's icon name in an icon theme, and the Dev build's.
pub const RELEASE_ICON: &str = "dev.hviid.Cera";
pub const DEV_ICON: &str = "dev.hviid.Cera.Dev";

/// One of the eight drawings.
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
}

impl Design {
    pub const ALL: [Design; 8] = [
        Design::Tablet,
        Design::SquareTablet,
        Design::TabletOnTile,
        Design::BoxwoodTablet,
        Design::Envelope,
        Design::SquareEnvelope,
        Design::EnvelopeOnTile,
        Design::BlueEnvelope,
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

/// A look for one style: a design, by day or by night. Written as its design's key with `-night` for the night drawing
/// (`tablet-square-night`), which is how the settings keep it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AppIcon {
    pub design: Design,
    pub night: bool,
}

impl AppIcon {
    /// Every choice, each design by day and then by night: sixteen.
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
    /// in both, since the Calendar and Contacts launchers have no night drawings and the three icons are one set
    /// (maintainer, 2026-12-28). The night looks stay offered under App Icon.
    pub fn default_for(platform: Platform, dark: bool) -> AppIcon {
        match platform {
            Platform::Linux => AppIcon { design: Design::Tablet, night: false },
            Platform::Mac => AppIcon { design: Design::SquareTablet, night: dark },
        }
    }

    /// The look's name in an icon theme: the app's ID for Tablet by day in red (the icon every install puts in the
    /// theme), the design's key and `-night` and `-violet` after it for the others. The Dev build's own wax stands for
    /// every wax (`dev.hviid.Cera.Dev-tablet-night`), so a Dev build's look is never a release's.
    pub fn icon_name(self, wax: Wax, dev: bool) -> String {
        let base = if dev { DEV_ICON } else { RELEASE_ICON };
        let violet = !dev && wax == Wax::Violet;
        if self.design == Design::Tablet && !self.night && !violet {
            return base.to_owned();
        }
        format!("{base}-{}{}", self.key(), if violet { "-violet" } else { "" })
    }

    /// Whether the icon theme of an install has this look under [`icon_name`](Self::icon_name): only the default look
    /// of the release does. Every other name is a drawing the program carries, so a desktop outside Cera's process
    /// can be given its path instead.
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
    fn sixteen_choices_and_thirty_two_looks_with_names_of_their_own() {
        assert_eq!(AppIcon::all().count(), 16);
        let names: HashSet<String> = AppIcon::all().flat_map(|icon| Wax::ALL.map(|wax| icon.icon_name(wax, false))).collect();
        assert_eq!(names.len(), 32, "every look, one name");
        let dev: HashSet<String> = AppIcon::all().flat_map(|icon| Wax::ALL.map(|wax| icon.icon_name(wax, true))).collect();
        assert_eq!(dev.len(), 16, "the Dev build's wax stands for every wax: sixteen names");
        assert!(names.is_disjoint(&dev));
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
        assert_eq!(titles.len(), 16);
        assert_eq!(AppIcon { design: Design::BlueEnvelope, night: true }.title(), "Blue Envelope by Night");
    }
}
