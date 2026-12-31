//! The app icon's looks (DESIGN.md, "The icon"): one dot of wax in three roles, the seal on Mail's letter, today on
//! Calendar's page, the head on Contacts' card. A look is a ground ([`Ground`]: Ivory, Ink or Red), the dot's wax
//! ([`Wax`]: red or violet; Red's dot is ivory) and a frame ([`Frame`]: GNOME's objects or the Mac's rounded square),
//! each drawn for the three launchers, Mail, Calendar and Contacts ([`Launcher`]), which follow the one look chosen.
//! What the choice is and what each look is called is the core's; the drawings are `linux/packaging/icons/draw.py`'s and
//! each platform shows them its way (GNOME through the launcher entries' `Icon`, the Mac as the Dock's icon while Cera
//! runs).
//!
//! A person chooses a ground for the light style and one for the dark, and one wax and (on Linux) one frame for both.
//! Ivory is the default in both styles on both platforms (maintainer, 2026-12-29). A build run from the checkout (the
//! Dev build) shows the same drawings with a dot of its own, blue, whichever wax is chosen, so it is never taken for the
//! release.

use serde::{Deserialize, Serialize};

use crate::commands::Platform;

/// The release's icon name in an icon theme, and the Dev build's.
pub const RELEASE_ICON: &str = "dev.hviid.Cera";
pub const DEV_ICON: &str = "dev.hviid.Cera.Dev";

/// The ground the drawing stands on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Ground {
    /// Warm white paper, its dot red: the default on both platforms, and the only one used for branding.
    #[default]
    Ivory,
    /// Near black.
    Ink,
    /// Sealing wax's red, its dot ivory whatever wax is chosen.
    Red,
}

impl Ground {
    pub const ALL: [Ground; 3] = [Ground::Ivory, Ground::Ink, Ground::Red];

    /// Its name in files and in the settings.
    pub fn key(self) -> &'static str {
        match self {
            Ground::Ivory => "ivory",
            Ground::Ink => "ink",
            Ground::Red => "red",
        }
    }

    /// Its name as Preferences shows it.
    pub fn title(self) -> &'static str {
        match self {
            Ground::Ivory => "Ivory",
            Ground::Ink => "Ink",
            Ground::Red => "Red",
        }
    }

    pub fn parse(key: &str) -> Option<Ground> {
        Ground::ALL.into_iter().find(|ground| ground.key() == key)
    }

    /// Whether the dot takes the wax chosen: on Ivory and Ink; Red's is ivory.
    pub fn takes_wax(self) -> bool {
        self != Ground::Red
    }
}

/// The dot's wax: red by default (sealing wax's own), violet the alternative (Proton's colour on the dot only, never a
/// violet ground, which is Proton Mail's shape).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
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

impl AppIcon {
    /// The name of the Mac's picture of this look in the apps' assets: `AppIconImage-` and the ground, with `-violet`
    /// where the ground takes the wax (`mac/make-icons.py`; the rounded square is the only frame there).
    pub fn mac_image(self) -> String {
        let drawn = self.drawn();
        format!("AppIconImage-{}{}", drawn.ground.key(), if drawn.wax == Wax::Violet { "-violet" } else { "" })
    }

    /// The Dev build's picture of the ground: its blue dot stands for every wax.
    pub fn mac_dev_image(self) -> String {
        format!("AppIconImageDev-{}", self.ground.key())
    }
}

/// The frame the three drawings stand in: on GNOME each is its own object with a lower edge (a landscape letter, a
/// page, a portrait card); on the Mac all three are in Apple's rounded square. Linux offers both; the Mac is held to its
/// rounded square by Apple's design (maintainer, 2026-12-29).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Frame {
    #[default]
    Object,
    Rounded,
}

impl Frame {
    pub const ALL: [Frame; 2] = [Frame::Object, Frame::Rounded];

    pub fn title(self) -> &'static str {
        match self {
            Frame::Object => "Own Shapes",
            Frame::Rounded => "Rounded Square",
        }
    }

    /// The frame `platform` shows until the person chooses, and the Mac's always.
    pub fn default_for(platform: Platform) -> Frame {
        match platform {
            Platform::Linux => Frame::Object,
            Platform::Mac => Frame::Rounded,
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

/// A look: a ground, the dot's wax and a frame. Written as the ground's key, `-violet` for a violet dot where the
/// ground takes it, and `-rounded` for the rounded square (`ink-violet-rounded`), which is how its drawings are named.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct AppIcon {
    pub ground: Ground,
    pub wax: Wax,
    pub frame: Frame,
}

impl AppIcon {
    /// Every look that is drawn differently: each ground in each wax it takes, in each frame (ten).
    pub fn all() -> impl Iterator<Item = AppIcon> {
        Frame::ALL.into_iter().flat_map(|frame| {
            Ground::ALL.into_iter().flat_map(move |ground| {
                let waxes: &[Wax] = if ground.takes_wax() { &Wax::ALL } else { &[Wax::Red] };
                waxes.iter().map(move |&wax| AppIcon { ground, wax, frame })
            })
        })
    }

    /// The same look with the wax it is drawn in: a Red ground's dot is ivory whatever wax was chosen.
    pub fn drawn(self) -> AppIcon {
        if self.ground.takes_wax() { self } else { AppIcon { wax: Wax::Red, ..self } }
    }

    /// Its name in the drawings' files.
    pub fn key(self) -> String {
        let drawn = self.drawn();
        format!(
            "{}{}{}",
            drawn.ground.key(),
            if drawn.wax == Wax::Violet { "-violet" } else { "" },
            if drawn.frame == Frame::Rounded { "-rounded" } else { "" }
        )
    }

    /// What each platform shows until the person chooses (DESIGN.md, "The icon"): Ivory with a red dot in both styles
    /// (maintainer, 2026-12-29), in GNOME's objects on Linux and the rounded square on the Mac.
    pub fn default_for(platform: Platform) -> AppIcon {
        AppIcon { ground: Ground::Ivory, wax: Wax::Red, frame: Frame::default_for(platform) }
    }

    /// Mail's look's name in an icon theme ([`icon_name_for`](Self::icon_name_for) Mail).
    pub fn icon_name(self, dev: bool) -> String {
        self.icon_name_for(Launcher::Mail, dev)
    }

    /// The look's name in an icon theme for a launcher: the launcher's ID for Ivory with its red dot in GNOME's frame
    /// (the icon every install puts in the theme: `dev.hviid.Cera`, `dev.hviid.Cera.Calendar`), the look's key after it
    /// for the others (`dev.hviid.Cera.Contacts-ink-violet`). The Dev build's own wax stands for every wax
    /// (`dev.hviid.Cera.Dev.Calendar-ink-rounded`), so a Dev build's look is never a release's.
    pub fn icon_name_for(self, launcher: Launcher, dev: bool) -> String {
        let base = format!("{}{}", if dev { DEV_ICON } else { RELEASE_ICON }, launcher.suffix());
        let drawn = if dev { AppIcon { wax: Wax::Red, ..self } } else { self };
        if drawn.drawn() == AppIcon::default_for(Platform::Linux) {
            return base;
        }
        format!("{base}-{}", drawn.key())
    }

    /// Whether the icon theme of an install has this look under [`icon_name_for`](Self::icon_name_for): only the
    /// release's default look does, for each launcher. Every other name is a drawing the program carries, so a desktop
    /// outside Cera's process can be given its path instead.
    pub fn in_the_theme(self, dev: bool) -> bool {
        !dev && self.icon_name(dev) == RELEASE_ICON
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ten_looks_each_with_a_name_of_its_own() {
        assert_eq!(AppIcon::all().count(), 10, "Ivory and Ink in two waxes and Red in one, in two frames");
        let names: HashSet<String> = AppIcon::all().map(|icon| icon.icon_name(false)).collect();
        assert_eq!(names.len(), 10, "every look, one name");
        let dev: HashSet<String> = AppIcon::all().map(|icon| icon.icon_name(true)).collect();
        assert_eq!(dev.len(), 6, "the Dev build's wax stands for every wax: each ground in each frame");
        assert!(names.is_disjoint(&dev));
    }

    #[test]
    fn each_look_has_three_names_one_for_each_launcher() {
        let mut every = HashSet::new();
        for icon in AppIcon::all() {
            for dev in [false, true] {
                let names = Launcher::ALL.map(|launcher| icon.icon_name_for(launcher, dev));
                assert_eq!(names[0], icon.icon_name(dev), "Mail's is the app's");
                assert_eq!(names[1], names[0].replacen(".Cera", ".Cera.Calendar", 1).replacen(".Calendar.Dev", ".Dev.Calendar", 1));
                assert_eq!(names[2], names[0].replacen(".Cera", ".Cera.Contacts", 1).replacen(".Contacts.Dev", ".Dev.Contacts", 1));
                every.extend(names);
            }
        }
        assert_eq!(every.len(), 3 * (10 + 6), "every launcher's every look, one name");
        let ink = AppIcon { ground: Ground::Ink, wax: Wax::Violet, frame: Frame::Rounded };
        assert_eq!(ink.icon_name_for(Launcher::Calendar, false), "dev.hviid.Cera.Calendar-ink-violet-rounded");
        assert_eq!(ink.icon_name_for(Launcher::Contacts, true), "dev.hviid.Cera.Dev.Contacts-ink-rounded");
        let ivory = AppIcon::default_for(Platform::Linux);
        assert_eq!(ivory.icon_name_for(Launcher::Calendar, false), "dev.hviid.Cera.Calendar", "the launcher's own ID");
        assert_eq!(ivory.icon_name_for(Launcher::Contacts, true), "dev.hviid.Cera.Dev.Contacts");
    }

    #[test]
    fn names_follow_the_drawings_files() {
        let look = |ground, wax, frame| AppIcon { ground, wax, frame };
        assert_eq!(look(Ground::Ivory, Wax::Red, Frame::Object).icon_name(false), "dev.hviid.Cera");
        assert_eq!(look(Ground::Ivory, Wax::Violet, Frame::Object).icon_name(false), "dev.hviid.Cera-ivory-violet");
        assert_eq!(look(Ground::Ivory, Wax::Red, Frame::Rounded).icon_name(false), "dev.hviid.Cera-ivory-rounded");
        assert_eq!(look(Ground::Ink, Wax::Red, Frame::Object).icon_name(false), "dev.hviid.Cera-ink");
        assert_eq!(look(Ground::Red, Wax::Violet, Frame::Object).icon_name(false), "dev.hviid.Cera-red", "Red's dot is ivory");
        assert_eq!(look(Ground::Red, Wax::Red, Frame::Rounded).icon_name(false), "dev.hviid.Cera-red-rounded");
        assert_eq!(look(Ground::Ivory, Wax::Violet, Frame::Object).icon_name(true), "dev.hviid.Cera.Dev", "the Dev build ignores the wax");
        assert_eq!(look(Ground::Ink, Wax::Violet, Frame::Object).icon_name(true), "dev.hviid.Cera.Dev-ink");
    }

    #[test]
    fn only_the_releases_default_is_in_every_icon_theme() {
        for icon in AppIcon::all() {
            assert_eq!(icon.in_the_theme(false), icon == AppIcon::default_for(Platform::Linux), "{icon:?}");
            assert!(!icon.in_the_theme(true), "the Dev build's icon is in no theme");
        }
        let red_violet = AppIcon { ground: Ground::Red, wax: Wax::Violet, frame: Frame::Object };
        assert_eq!(red_violet.drawn(), AppIcon { wax: Wax::Red, ..red_violet });
    }

    #[test]
    fn ivory_is_the_default_on_both_platforms_and_the_mac_keeps_its_rounded_square() {
        assert_eq!(AppIcon::default_for(Platform::Linux).key(), "ivory");
        assert_eq!(AppIcon::default_for(Platform::Mac).key(), "ivory-rounded");
        assert_eq!(Wax::default(), Wax::Red, "red unless chosen (DESIGN.md)");
        assert_eq!(Ground::default(), Ground::Ivory);
    }

    #[test]
    fn settings_read_back_and_an_old_look_is_none() {
        for ground in Ground::ALL {
            assert_eq!(Ground::parse(ground.key()), Some(ground));
            assert_eq!(serde_json::from_str::<Ground>(&serde_json::to_string(&ground).unwrap()).unwrap(), ground);
        }
        assert_eq!(serde_json::to_string(&Frame::Rounded).unwrap(), "\"rounded\"");
        for old in ["tablet", "tablet-night", "envelope-blue", "tablet-rounded", "Ivory", ""] {
            assert_eq!(Ground::parse(old), None, "{old:?}");
            assert!(serde_json::from_value::<Ground>(serde_json::Value::String(old.to_owned())).is_err());
        }
    }

    #[test]
    fn titles_differ() {
        let titles: HashSet<&str> = Ground::ALL.map(Ground::title).into_iter().collect();
        assert_eq!(titles.len(), 3);
        assert_ne!(Frame::Object.title(), Frame::Rounded.title());
    }
}
