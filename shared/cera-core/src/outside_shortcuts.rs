//! **Shortcuts Outside Cera** (DESIGN.md, "Go To from anywhere"; the maintainer, 2026-12-29): the actions a key of
//! the desktop's can start from anywhere, with Cera's windows closed or behind others. Nothing is bound unless the
//! person asks: Preferences has a row per action, each with its own button, which asks the desktop (through its Global
//! Shortcuts portal) to bind the action, the desktop's own dialog being where the key is pressed. Cera records no key.
//! Only Go To comes with a suggested key, Super+K, which mirrors Go To's Ctrl+K inside the windows; the others none, so
//! the person picks one in the desktop's dialog.
//!
//! Where the desktop has no such portal (or for a key of one's own in any case), each action is a command line the
//! person can give their desktop's own custom shortcut, written for how Cera is installed ([`command`]).

/// One action a key outside Cera can start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Action {
    /// Its id with the desktop: stable, so the desktop's own settings keep showing the same entry.
    pub id: &'static str,
    /// Its row's title in Preferences.
    pub title: &'static str,
    /// What the desktop's dialog and settings say it does.
    pub description: &'static str,
    /// The launch option that does the same (`cera --go-to`).
    pub option: &'static str,
}

/// The actions, in the page's order.
pub const ACTIONS: [Action; 7] = [
    Action { id: "go-to", title: "Go To", description: "Open Go To", option: "--go-to" },
    Action { id: "new-message", title: "New Message", description: "Write a new message", option: "--new-message" },
    Action { id: "new-event", title: "New Event", description: "Make a new event", option: "--new-event" },
    Action { id: "new-contact", title: "New Contact", description: "Make a new contact", option: "--new-contact" },
    Action { id: "mail", title: "Mail", description: "Open the Mail window", option: "--mail" },
    Action { id: "calendar", title: "Calendar", description: "Open the Calendar window", option: "--calendar" },
    Action { id: "contacts", title: "Contacts", description: "Open the Contacts window", option: "--contacts" },
];

/// The action with the id `id`.
pub fn action(id: &str) -> Option<&'static Action> {
    ACTIONS.iter().find(|action| action.id == id)
}

/// Go To's suggested key, in the form the portal takes (the XDG shortcuts specification): Super+K on GNOME and KDE
/// Plasma alike (Meta+K there), the global twin of Go To's Ctrl+K; free in GNOME 50's and Plasma 6.8's own keys
/// (docs/shortcuts.md, "Against the systems' global shortcuts").
pub const GO_TO_TRIGGER: &str = "LOGO+k";

/// The key the desktop is asked to suggest for `id`: Go To's alone.
pub fn preferred_trigger(id: &str) -> Option<&'static str> {
    (id == "go-to").then_some(GO_TO_TRIGGER)
}

/// A shortcut as the desktop bound it: the action's id and the key, as the desktop describes it ("Super+K"), where
/// it said one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bound {
    pub id: String,
    pub trigger: Option<String>,
}

/// The actions set, as Cera keeps them between runs: one id a line, in its data folder. GNOME's portal keeps the
/// keys but lists none to a new session, so Cera binds these again at its start (the desktop knows them and asks
/// nothing); an id Cera does not know is left out.
pub fn remembered(text: &str) -> Vec<&'static str> {
    ACTIONS.iter().filter(|action| text.lines().any(|line| line.trim() == action.id)).map(|action| action.id).collect()
}

/// What [`remembered`] reads back: the ids of `bound`, in the page's order.
pub fn to_remember(bound: &[Bound]) -> String {
    ACTIONS
        .iter()
        .filter(|action| bound.iter().any(|bound| bound.id == action.id))
        .map(|action| format!("{}\n", action.id))
        .collect()
}

/// What an action's row says of its key: the desktop's own words for it, or "Not Set".
pub fn key_words(bound: &[Bound], id: &str) -> String {
    match bound.iter().find(|bound| bound.id == id) {
        Some(Bound { trigger: Some(trigger), .. }) if !trigger.trim().is_empty() => plain_key(trigger),
        // Bound with no key the desktop names (KDE Plasma's dialog let the person leave it empty).
        Some(_) => "Set, with no key".to_owned(),
        None => "Not Set".to_owned(),
    }
}

/// A key as the desktop describes it, in the words Cera's windows use for keys. KDE Plasma says "Meta+K", which
/// stays; GNOME 50 says "Press <Super>k", a GTK accelerator after a verb, which becomes "Super+K".
pub fn plain_key(trigger: &str) -> String {
    let trigger = trigger.trim();
    let Some(start) = trigger.find('<') else { return trigger.to_owned() };
    let mut parts = Vec::new();
    let mut rest = &trigger[start..];
    while let Some(after) = rest.strip_prefix('<') {
        let Some(end) = after.find('>') else { return trigger.to_owned() };
        parts.push(match &after[..end] {
            "Control" | "Ctrl" | "Primary" => "Ctrl".to_owned(),
            "Super" | "Meta" | "Logo" => "Super".to_owned(),
            other => other.to_owned(),
        });
        rest = &after[end + 1..];
    }
    let key = rest.trim();
    if key.is_empty() {
        return trigger.to_owned();
    }
    parts.push(if key.chars().count() == 1 { key.to_uppercase() } else { key.to_owned() });
    parts.join("+")
}

/// The row's button: "Set…" while the action has no shortcut, "Change…" once it has one. Both open the desktop's
/// own dialog, hence the ellipsis.
pub fn button(bound: &[Bound], id: &str) -> &'static str {
    if bound.iter().any(|bound| bound.id == id) { "Change…" } else { "Set…" }
}

/// What a bind asks the desktop for, to add `adding`: every action bound already, then `adding`, each once and in the
/// page's order, so binding one never drops another (a portal session binds once, and a bind with fewer shortcuts
/// than before would leave the others out). Each with its description and, for Go To, its suggested key.
pub fn to_bind(bound: &[Bound], adding: &str) -> Vec<(&'static str, &'static str, Option<&'static str>)> {
    ACTIONS
        .iter()
        .filter(|action| action.id == adding || bound.iter().any(|bound| bound.id == action.id))
        .map(|action| (action.id, action.description, preferred_trigger(action.id)))
        .collect()
}

/// How Cera is installed, for the command a person's own shortcut runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Install {
    /// The Flatpak, run by its app ID.
    Flatpak { app_id: String },
    /// The tarball's launcher, by its full path (Homebrew's `bin/cera`): a desktop's shortcut may not see the PATH a
    /// shell is given.
    Program(String),
    /// On the PATH, as a distribution's package or a build of one's own put it there.
    OnPath,
}

impl Install {
    /// Read from the facts: a Flatpak (`/.flatpak-info`), else the launcher's path when it ran Cera (`CERA_PROGRAM`).
    pub fn of(flatpak: bool, app_id: &str, launcher: Option<&str>) -> Install {
        if flatpak {
            return Install::Flatpak { app_id: app_id.to_owned() };
        }
        match launcher.map(str::trim).filter(|path| path.starts_with('/')) {
            Some(path) => Install::Program(path.to_owned()),
            None => Install::OnPath,
        }
    }
}

/// The command that starts `option` from a desktop's own shortcut: `flatpak run dev.hviid.Cera --new-event` in the
/// Flatpak, the launcher's full path for the tarball, else `cera --new-event`. A path with a space or a quote in it is
/// quoted, as a desktop's command line reads it.
pub fn command(install: &Install, option: &str) -> String {
    match install {
        Install::Flatpak { app_id } => format!("flatpak run {app_id} {option}"),
        Install::Program(path) => format!("{} {option}", quoted(path)),
        Install::OnPath => format!("cera {option}"),
    }
}

fn quoted(path: &str) -> String {
    if path.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c)) {
        path.to_owned()
    } else {
        format!("'{}'", path.replace('\'', r"'\''"))
    }
}

/// The steps to a shortcut of one's own on GNOME.
pub const GNOME_STEPS: &str = "Settings, Keyboard, View and Customize Shortcuts, Custom Shortcuts, then +: a name, a command from above, and the key";

/// The steps on KDE Plasma.
pub const KDE_STEPS: &str = "System Settings, Keyboard, Shortcuts, Add New, Command or Script: a command from above, then the key";

/// What Change… says where the desktop's portal can neither open its settings of Cera's shortcuts (ConfigureShortcuts,
/// version 2) nor asks again when they are bound again (GNOME 50's, version 1, binds a known shortcut silently):
/// where the desktop keeps the keys. `desktop` is `XDG_CURRENT_DESKTOP`, `app` the name the desktop shows for Cera.
pub fn change_where(desktop: &str, app: &str) -> String {
    if desktop.split(':').any(|desktop| desktop.eq_ignore_ascii_case("GNOME")) {
        format!("Change the key in Settings, Apps, {app}, Global Shortcuts")
    } else {
        "Change the key in your desktop's keyboard settings".to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn change_says_where_the_desktop_keeps_the_keys() {
        assert_eq!(change_where("GNOME", "Cera Mail"), "Change the key in Settings, Apps, Cera Mail, Global Shortcuts");
        assert_eq!(change_where("ubuntu:GNOME", "Cera"), "Change the key in Settings, Apps, Cera, Global Shortcuts");
        assert_eq!(change_where("KDE", "Cera"), "Change the key in your desktop's keyboard settings");
    }

    fn bound(id: &str, trigger: Option<&str>) -> Bound {
        Bound { id: id.to_owned(), trigger: trigger.map(str::to_owned) }
    }

    #[test]
    fn each_action_has_its_stable_id_and_option() {
        let ids: Vec<&str> = ACTIONS.iter().map(|action| action.id).collect();
        assert_eq!(ids, ["go-to", "new-message", "new-event", "new-contact", "mail", "calendar", "contacts"]);
        assert!(ACTIONS.iter().all(|action| action.option == format!("--{}", action.id)), "the option is the id");
        assert_eq!(action("calendar").map(|action| action.title), Some("Calendar"));
    }

    #[test]
    fn only_go_to_suggests_a_key_and_it_is_super_k() {
        assert_eq!(preferred_trigger("go-to"), Some("LOGO+k"));
        assert!(ACTIONS.iter().filter(|action| action.id != "go-to").all(|action| preferred_trigger(action.id).is_none()));
    }

    #[test]
    fn a_row_says_the_key_the_desktop_gave_or_not_set() {
        let set = [bound("go-to", Some("Super+K")), bound("mail", None)];
        assert_eq!(key_words(&set, "go-to"), "Super+K");
        assert_eq!(key_words(&set, "new-event"), "Not Set");
        assert_eq!(key_words(&set, "mail"), "Set, with no key");
        assert_eq!(button(&set, "go-to"), "Change…");
        assert_eq!(button(&set, "new-event"), "Set…");
    }

    #[test]
    fn the_actions_set_are_kept_between_runs() {
        let set = [bound("mail", None), bound("go-to", Some("Super+K")), bound("someone-else", None)];
        assert_eq!(to_remember(&set), "go-to\nmail\n");
        assert_eq!(remembered(&to_remember(&set)), ["go-to", "mail"]);
        assert_eq!(remembered(" new-event \nunknown\n"), ["new-event"]);
        assert!(remembered("").is_empty());
    }

    #[test]
    fn gnome_s_and_kde_s_words_for_a_key_read_as_cera_s() {
        // GNOME 50's portal, as seen on the lab VM on 2026-12-29.
        assert_eq!(plain_key("Press <Super>k"), "Super+K");
        assert_eq!(plain_key("Press <Control><Alt>Delete"), "Ctrl+Alt+Delete");
        assert_eq!(plain_key("<Shift><Super>space"), "Shift+Super+space");
        // KDE Plasma's words stay, as does anything Cera cannot read.
        assert_eq!(plain_key("Meta+K"), "Meta+K");
        assert_eq!(plain_key("Press <Super"), "Press <Super");
        assert_eq!(key_words(&[bound("go-to", Some("Press <Super>k"))], "go-to"), "Super+K");
    }

    #[test]
    fn binding_one_keeps_every_other_bound() {
        let set = [bound("contacts", Some("Super+C")), bound("go-to", Some("Super+K"))];
        let asked: Vec<&str> = to_bind(&set, "new-event").iter().map(|(id, _, _)| *id).collect();
        assert_eq!(asked, ["go-to", "new-event", "contacts"], "every bound one, the new one, in the page's order");
        assert_eq!(to_bind(&set, "go-to").len(), 2, "each once");
        assert_eq!(to_bind(&[], "go-to"), [("go-to", "Open Go To", Some("LOGO+k"))]);
    }

    #[test]
    fn the_command_is_written_for_how_cera_is_installed() {
        let flatpak = Install::of(true, "dev.hviid.Cera", Some("/home/linuxbrew/.linuxbrew/bin/cera"));
        assert_eq!(command(&flatpak, "--new-event"), "flatpak run dev.hviid.Cera --new-event");
        let tarball = Install::of(false, "dev.hviid.Cera", Some("/home/linuxbrew/.linuxbrew/bin/cera"));
        assert_eq!(command(&tarball, "--go-to"), "/home/linuxbrew/.linuxbrew/bin/cera --go-to");
        let spaced = Install::of(false, "dev.hviid.Cera", Some("/opt/My Apps/cera"));
        assert_eq!(command(&spaced, "--mail"), "'/opt/My Apps/cera' --mail");
        assert_eq!(command(&Install::of(false, "dev.hviid.Cera", None), "--contacts"), "cera --contacts");
        assert_eq!(Install::of(false, "dev.hviid.Cera", Some("cera")), Install::OnPath, "a name, not a path");
    }
}
