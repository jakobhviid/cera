//! The opposite request of a change of the sender's or the clock's, for Ctrl+Z and the toast's Undo (`crate::sender`,
//! `crate::snooze`): what it is, whether it still stands, its requests and its words are the core's
//! (`cera_core::triage::again`); the window toasts them.

pub use cera_core::triage::again::{Again, What};

use crate::mail_window::MailWindow;
use crate::tasks;
use crate::triage;

/// Takes the change back, and says what was done or why it was not.
pub fn undo(window: &MailWindow, again: Again) {
    let (words, window) = (again.done_words(), window.clone());
    tasks::run(async move { again.undo().await }, move |taken| match taken {
        Ok(pending) => {
            window.toast(&words);
            triage::hear(&window, pending);
        }
        Err(words) => window.toast(&words),
    });
}
