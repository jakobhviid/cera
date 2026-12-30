//! Open at Login (DESIGN.md, "Sign-in and accounts": "then Open at Login is offered once, saying why"): what the offer
//! says and when it is made, for every platform. Putting Cera among the programs a login starts is the platform's
//! (an XDG autostart entry or the Background portal on GNOME, `SMAppService` on the Mac).

use crate::preferences::Preferences;

/// The offer's title.
pub const OFFER_TITLE: &str = "Open Cera at Login?";

/// Why: the one thing a person needs to decide it.
pub const OFFER_BODY: &str = "New mail and reminders reach this computer only while Cera is open. Cera opens with no window and keeps checking; Preferences, General has the switch.";

/// The answers, the one that says yes last.
pub const OFFER_DECLINE: &str = "Not Now";
pub const OFFER_ACCEPT: &str = "Open at Login";

/// Whether to offer it now, after a sign-in: once, ever, on this computer, and not when it is on already. Declining,
/// like accepting, spends the offer (`Preferences::told_login`): the switch in Preferences stays.
pub fn offer_due(preferences: &Preferences) -> bool {
    !preferences.told_login && !preferences.open_at_login
}

/// The settings after the offer was answered.
pub fn answered(preferences: Preferences, accepted: bool) -> Preferences {
    Preferences { told_login: true, open_at_login: preferences.open_at_login || accepted, ..preferences }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_offered_once_after_a_sign_in_and_says_why() {
        assert!(OFFER_BODY.starts_with("New mail and reminders reach this computer only while Cera is open"), "DESIGN.md's words");
        let fresh = Preferences::default();
        assert!(offer_due(&fresh));
        let declined = answered(fresh.clone(), false);
        assert!(declined.told_login && !declined.open_at_login, "declining spends the offer and turns nothing on");
        assert!(!offer_due(&declined), "never again");
        let accepted = answered(fresh, true);
        assert!(accepted.told_login && accepted.open_at_login);
        assert!(!offer_due(&accepted));
    }

    #[test]
    fn it_is_not_made_when_login_is_on_already() {
        assert!(!offer_due(&Preferences { open_at_login: true, ..Preferences::default() }), "turned on in Preferences before any offer");
        assert!(answered(Preferences { open_at_login: true, ..Preferences::default() }, false).open_at_login, "a no never turns it off");
    }
}
