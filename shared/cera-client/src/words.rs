//! What an app says of its connection while there is no core to say it (docs/design/mac.md, 3.9, "The core process
//! not there"; mac-process-model.md, 5): starting, reconnecting, the core that did not start or would not talk, Cera
//! updated, and a tree outside `/Applications`. Every other word is the core's, through the wire.

use cera_wire::messages::{Offer, Page};
use cera_wire::tree::Placement;

/// While the core starts, in the window's place until it answers.
pub const STARTING: &str = "Starting Cera…";

/// Over what was last drawn, while the core is opened again.
pub const RECONNECTING: &str = "Reconnecting…";

/// Cera was updated, and the app restarts once as the bundle on disk now is.
pub const RESTARTING: &str = "Cera was updated; this app restarts.";

/// A command whose connection ended before the core answered: never sent again (rule 7).
pub const LOST: &str = "Cera’s background part stopped before it answered. What was done shows once it is back.";

/// The Keyboard Shortcuts window's search field, empty (Help ▸ Keyboard Shortcuts, read from the menus).
pub const SEARCH_SHORTCUTS: &str = "Search Shortcuts";

/// A link the platform could not open, where the core could not be asked (`cera_core::reading::link_not_opened`'s).
pub const LINK_NOT_OPENED: &str = "The link could not be opened";

/// The space bar, as a key in the Keyboard Shortcuts window.
pub const SPACE: &str = "Space";

/// The app's own acts on these pages, by their names (`Offer::act`), beside the core's.
pub mod act {
    pub const TRY_AGAIN: &str = "try-again";
    pub const COPY_TROUBLESHOOTING: &str = "copy-troubleshooting";
    /// Show the tree in the Finder, to move it.
    pub const REVEAL: &str = "reveal";
    pub const QUIT: &str = "quit";
}

const TRY_AGAIN: &str = "Try Again";
const COPY_TROUBLESHOOTING: &str = "Copy Troubleshooting Information";

fn stopped(words: String) -> Page {
    Page {
        kind: Some("stopped".to_owned()),
        title: None,
        words,
        offers: vec![
            Offer { title: TRY_AGAIN.to_owned(), act: Some(act::TRY_AGAIN.to_owned()), suggested: true, ..Offer::default() },
            Offer { title: COPY_TROUBLESHOOTING.to_owned(), act: Some(act::COPY_TROUBLESHOOTING.to_owned()), ..Offer::default() },
        ],
    }
}

/// Nothing answered for ten seconds after the core was opened.
pub fn did_not_start() -> Page {
    stopped("Cera’s background part did not start.".to_owned())
}

/// The core closed the connection before it answered hello: its check of this app refused it, and asking again at
/// once would be refused again, without end.
pub fn closed_unanswered() -> Page {
    stopped("Cera’s background part closed the connection without answering.".to_owned())
}

/// The core did not pass this app's check of its code.
pub fn not_passed() -> Page {
    stopped("Cera’s background part did not pass this app’s check of its code, so this app did not connect to it.".to_owned())
}

/// The connection kept ending as soon as it was made: the app stops making it again until Try Again.
pub fn keeps_closing() -> Page {
    stopped("Cera’s background part keeps closing the connection.".to_owned())
}

/// The app restarted once for an update, and the core is still another build.
pub fn still_earlier() -> Page {
    stopped("Cera was updated, and its background part still runs the earlier version. Quit Cera, then open this app again.".to_owned())
}

/// No App Group container was given to the app.
pub fn no_container() -> Page {
    stopped("Cera’s background part cannot be reached: macOS gave this app no shared folder.".to_owned())
}

/// The core is another copy's, in the core's words (`Another copy of Cera is running from Downloads…`).
pub fn other_tree(words: String) -> Page {
    stopped(words)
}

/// Move to Applications, for a tree outside `/Applications`, naming the outer app (`Cera Mail`); quitting the app
/// `name` (this one).
pub fn move_to_applications(placement: Placement, outer: &str, name: &str) -> Option<Page> {
    let (title, words) = cera_wire::tree::move_words(placement, outer)?;
    let mut offers = Vec::new();
    if placement == Placement::Elsewhere {
        offers.push(Offer { title: "Show in Finder".to_owned(), act: Some(act::REVEAL.to_owned()), suggested: true, ..Offer::default() });
    }
    offers.push(Offer { title: format!("Quit {name}"), act: Some(act::QUIT.to_owned()), ..Offer::default() });
    Some(Page { kind: Some("move".to_owned()), title: Some(title), words: words.to_owned(), offers })
}
