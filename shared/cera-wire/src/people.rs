//! Words about a person every app says the same (DESIGN.md, "One person popover everywhere"), GNOME's and the Mac's
//! alike: what a name that opens the person popover says of itself.

/// A name's tooltip, and what a screen reader hears of it: "Actions for Anna Berg, anna@example.com", the address
/// alone where the name shown is it or is empty.
pub fn actions_for(shown: &str, address: &str) -> String {
    let who = if shown.trim().is_empty() || shown == address { address.to_owned() } else { format!("{shown}, {address}") };
    format!("Actions for {who}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_says_whose_actions_it_opens() {
        assert_eq!(actions_for("Anna Berg", "anna@example.com"), "Actions for Anna Berg, anna@example.com");
        assert_eq!(actions_for("", "anna@example.com"), "Actions for anna@example.com");
        assert_eq!(actions_for("anna@example.com", "anna@example.com"), "Actions for anna@example.com");
    }
}
