//! The Mac's Shortcuts and Focus (docs/design/mac.md, "Sharing, Services, Shortcuts"): the App Intents each app offers,
//! and the words they say. An intent acts through the core as the menus do (a new message, a new event, a new contact
//! are the apps' own `New…` commands; Find Contact shows the Contacts list for the words given; the Focus filter
//! shows chosen accounts' calendars through the core's `focus-accounts` command), so what the person can ask of Cera
//! from Shortcuts, Siri or a Focus is what the menus already do, and no more.
//!
//! The Mac's metadata of an intent (its title and description, which Shortcuts lists before any code runs) has to be
//! literals in the Swift source, which the build reads; [`INTENTS`] is the one place the words are written, and a test
//! (`cera_core::intents`' `the_swift_sources_say_what_the_core_says`) holds every literal to it. What an intent says
//! when it has run (its dialog) is read from here at run time (`cera_client::intent_words`).
//!
//! **Nothing here asks Proton:** an intent opens a window or reads the store the apps read, never Proton on its own
//! (`tests/core/guard.rs`, `a_focus_filter_asks_proton_nothing`).

/// The command a Focus filter sends the Calendar app's core: the accounts whose calendars show while the Focus is on,
/// none (no row) for all of them, as before the Focus.
pub const FOCUS_ACCOUNTS: &str = "focus-accounts";

/// One intent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Intent {
    /// Its name, as the apps ask for its words.
    pub name: &'static str,
    /// The app that offers it: `mail`, `calendar` or `contacts`.
    pub app: &'static str,
    /// The Swift type that is the intent, in `mac/<App>/Intents/`.
    pub type_name: &'static str,
    /// Its title in Shortcuts, and the same as the menu's command where it is one.
    pub title: &'static str,
    /// What Shortcuts says it does.
    pub description: &'static str,
    /// What it says when it has run.
    pub done: &'static str,
}

/// Every intent, by app. New Message, New Event and New Contact take their titles from the command tables.
pub const INTENTS: &[Intent] = &[
    Intent {
        name: "new-message",
        app: "mail",
        type_name: "NewMessageIntent",
        title: "New Message",
        description: "Opens a new message in Cera Mail, to the people and about the subject you give.",
        done: "A new message is open.",
    },
    Intent {
        name: "new-event",
        app: "calendar",
        type_name: "NewEventIntent",
        title: "New Event",
        description: "Opens a new event in Cera Calendar.",
        done: "A new event is open.",
    },
    Intent {
        name: "show-accounts",
        app: "calendar",
        type_name: "ShowAccountsFilter",
        title: "Show Accounts",
        description: "Shows only the calendars of the accounts you choose in Cera Calendar while this Focus is on.",
        done: "Cera Calendar shows the accounts chosen.",
    },
    Intent {
        name: "new-contact",
        app: "contacts",
        type_name: "NewContactIntent",
        title: "New Contact",
        description: "Opens a new contact in Cera Contacts.",
        done: "A new contact is open.",
    },
    Intent {
        name: "find-contact",
        app: "contacts",
        type_name: "FindContactIntent",
        title: "Find Contact",
        description: "Shows the contacts whose name or address begins with the words you give, in Cera Contacts.",
        done: "Cera Contacts shows the contacts found.",
    },
];

/// What an intent says when the app it opened has not reached Cera's background part in time.
pub const NOT_READY: &str = "Cera did not open in time. Try again.";

/// The words of a parameter or a result an intent has, by the name Swift gives it.
pub mod words {
    /// The Focus filter's account choice, and what none chosen means.
    pub const ACCOUNTS: &str = "Accounts";
    pub const ALL_ACCOUNTS: &str = "All Accounts";
    /// The parameters of New Message, Find Contact.
    pub const TO: &str = "To";
    pub const SUBJECT: &str = "Subject";
    pub const NAME_OR_ADDRESS: &str = "Name or Address";
}

/// The intent called `name`.
pub fn find(name: &str) -> Option<&'static Intent> {
    INTENTS.iter().find(|intent| intent.name == name)
}
