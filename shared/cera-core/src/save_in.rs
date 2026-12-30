//! Save Contacts In (DESIGN.md, "Save Contacts In"; Preferences, Contacts): the account a person who keeps all their
//! contacts in one account (their private one, which syncs better and serves their work too) has Cera save contacts in
//! and read them from first. The setting is [`crate::preferences::Preferences::save_contacts_in`], the Proton user ID of
//! the account, or none for "The Account in Use", the rule before the choice (the group's or the card's account, asking
//! when unsure). What it decides is here, in the core, so GNOME's windows and the Mac's apps follow one rule:
//!
//! - **Where a new contact goes** ([`default_index`]): New Contact, Add to Contacts…, Save as New Contact and an
//!   import start in the chosen account, naming it, and the person can change it in the form. A chosen account that is
//!   not open (signed out, or Proton ended its session) is passed over, and today's rule holds until it is back.
//! - **Whose card is read first** ([`lookup_order`], `recipients::merge_suggestions`,
//!   [`prefer_chosen`]): the person card, a sender's name and picture, the composer's suggestions and Go To's people
//!   read the chosen account's card first and the other accounts' only as a fallback, where it has none.
//! - **Cards are never merged across accounts**, and the Contacts window shows every account as it did.
//!
//! Nothing here asks Proton: the order of what the stores already hold is all it changes, so the setting costs no
//! request (`tests/core/guard.rs`).

/// What the setting's choice says for "no account chosen" (its key is the empty string).
pub const IN_USE: &str = "The Account in Use";

/// The choice's key for [`IN_USE`].
pub const IN_USE_KEY: &str = "";

/// What Save Contacts In offers, with its selected choice: "The Account in Use" and each of `accounts` (its user ID, its
/// label, whether it is signed out) by its label. None with fewer than two accounts, where it shows nowhere. A signed-out
/// account is offered only while it is the one chosen, so the choice made is seen (and says it is signed out); a choice
/// of an account no longer here reads as "The Account in Use".
pub fn offered(accounts: &[(String, String, bool)], chosen: Option<&str>) -> Option<(Vec<(String, String)>, usize)> {
    if accounts.len() < 2 {
        return None;
    }
    let mut options = vec![(IN_USE_KEY.to_owned(), IN_USE.to_owned())];
    for (user_id, label, signed_out) in accounts {
        if !signed_out {
            options.push((user_id.clone(), label.clone()));
        } else if is_chosen(chosen, user_id) {
            options.push((user_id.clone(), format!("{label} (signed out)")));
        }
    }
    let selected = chosen.and_then(|chosen| options.iter().position(|(key, _)| key == chosen)).unwrap_or(0);
    Some((options, selected))
}

/// Whether `user_id` is the account chosen.
pub fn is_chosen(save_in: Option<&str>, user_id: &str) -> bool {
    save_in == Some(user_id)
}

/// `items` in the order a card is looked for in: the chosen account first, then the account the person was met in
/// (`met`), then the others as they were. A chosen account that is not among `items` (it is signed out) leaves the
/// order as it was before the choice.
pub fn lookup_order<T>(items: &mut [T], user_of: impl Fn(&T) -> &str, met: Option<&str>, save_in: Option<&str>) {
    items.sort_by_key(|item| {
        let user_id = user_of(item);
        if is_chosen(save_in, user_id) {
            0
        } else if met == Some(user_id) {
            1
        } else {
            2
        }
    });
}

/// Which of the open accounts `users` a new contact starts in: the chosen one when it is open, else the account
/// `hint` names (the account a message came to, the group shown's, the card shown's), else the first.
pub fn default_index<'a>(users: impl IntoIterator<Item = &'a str>, save_in: Option<&str>, hint: Option<&str>) -> usize {
    let users: Vec<&str> = users.into_iter().collect();
    let at = |wanted: Option<&str>| wanted.and_then(|wanted| users.iter().position(|user| *user == wanted));
    at(save_in).or_else(|| at(hint)).unwrap_or(0)
}

/// The open account a new contact is made in without being asked, when one is chosen and open.
pub fn chosen_of<'a>(users: impl IntoIterator<Item = &'a str>, save_in: Option<&str>) -> Option<&'a str> {
    let wanted = save_in?;
    users.into_iter().find(|user| *user == wanted)
}

/// Drops from `items` every one that belongs to another account than the chosen one's and whose `key` (an address,
/// folded) the chosen account's items hold: the chosen account's card decides for that address, the others are the
/// fallback for an address it has no card for. With no account chosen, or none of its items, nothing is dropped.
pub fn prefer_chosen<T>(items: &mut Vec<T>, user_of: impl Fn(&T) -> Option<&str>, key_of: impl Fn(&T) -> Option<String>, save_in: Option<&str>) {
    let Some(chosen) = save_in else { return };
    let held: std::collections::HashSet<String> =
        items.iter().filter(|item| user_of(item) == Some(chosen)).filter_map(&key_of).collect();
    if held.is_empty() {
        return;
    }
    items.retain(|item| user_of(item) == Some(chosen) || key_of(item).is_none_or(|key| !held.contains(&key)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chosen_account_is_read_first_then_the_one_met_then_the_rest() {
        let mut accounts = vec!["work", "school", "private"];
        lookup_order(&mut accounts, |user| user, Some("school"), Some("private"));
        assert_eq!(accounts, ["private", "school", "work"]);
        let mut none_chosen = vec!["work", "school", "private"];
        lookup_order(&mut none_chosen, |user| user, Some("school"), None);
        assert_eq!(none_chosen, ["school", "work", "private"], "today's rule: the account met first");
        let mut signed_out = vec!["work", "school"];
        lookup_order(&mut signed_out, |user| user, Some("school"), Some("private"));
        assert_eq!(signed_out, ["school", "work"], "a chosen account not open leaves today's order");
    }

    #[test]
    fn the_choice_is_offered_with_two_accounts_or_more() {
        let account = |id: &str, label: &str, out: bool| (id.to_owned(), label.to_owned(), out);
        assert_eq!(offered(&[account("a", "Work", false)], None), None, "one account: nothing to choose");
        let two = [account("a", "Work", false), account("b", "Private", false)];
        let (options, selected) = offered(&two, Some("b")).expect("offered");
        assert_eq!(options.iter().map(|(_, title)| title.as_str()).collect::<Vec<_>>(), ["The Account in Use", "Work", "Private"]);
        assert_eq!((options[2].0.as_str(), selected), ("b", 2));
        assert_eq!(offered(&two, None).map(|(_, selected)| selected), Some(0), "none chosen is The Account in Use");
        let out = [account("a", "Work", false), account("b", "Private", true)];
        assert_eq!(offered(&out, None).map(|(options, _)| options.len()), Some(2), "a signed-out account is not offered");
        let (options, selected) = offered(&out, Some("b")).expect("offered");
        assert_eq!((options[2].1.as_str(), selected), ("Private (signed out)", 2), "but shown while it is the choice");
        assert_eq!(offered(&two, Some("gone")).map(|(_, selected)| selected), Some(0));
    }

    #[test]
    fn a_new_contact_starts_in_the_chosen_account_else_where_it_always_did() {
        let users = ["work", "private"];
        assert_eq!(default_index(users, Some("private"), Some("work")), 1, "the choice beats the group or message's account");
        assert_eq!(default_index(users, None, Some("private")), 1, "no choice: the hint");
        assert_eq!(default_index(users, Some("gone"), Some("private")), 1, "signed out: the hint holds");
        assert_eq!(default_index(users, Some("gone"), None), 0);
        assert_eq!(chosen_of(users, Some("private")), Some("private"));
        assert_eq!(chosen_of(users, Some("gone")), None);
        assert_eq!(chosen_of(users, None), None);
    }

    #[test]
    fn another_accounts_card_is_a_fallback_only_for_an_address_the_chosen_has() {
        let mut people = vec![("work", "anna@x.example"), ("private", "anna@x.example"), ("work", "bob@x.example"), ("private", "carol@x.example")];
        prefer_chosen(&mut people, |(user, _)| Some(user), |(_, address)| Some((*address).to_owned()), Some("private"));
        assert_eq!(people, [("private", "anna@x.example"), ("work", "bob@x.example"), ("private", "carol@x.example")]);
        let mut unchanged = vec![("work", "anna@x.example"), ("private", "anna@x.example")];
        prefer_chosen(&mut unchanged, |(user, _)| Some(user), |(_, address)| Some((*address).to_owned()), None);
        assert_eq!(unchanged.len(), 2, "no choice: every card stays");
        let mut gone = vec![("work", "anna@x.example"), ("work", "bob@x.example")];
        prefer_chosen(&mut gone, |(user, _)| Some(user), |(_, address)| Some((*address).to_owned()), Some("private"));
        assert_eq!(gone.len(), 2, "a chosen account with no cards drops none");
    }
}
