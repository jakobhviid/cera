//! What the person calls each account, and its tint (`cera_core::account_names`), kept in `account-names.json` in the
//! data folder, read once and kept for the process. The label every window shows for an account comes from here
//! (`crate::model::label`); a change is kept at once and the windows draw again.

use std::cell::RefCell;
use std::path::PathBuf;

use cera_core::account_names::{AccountNames, FILE, NameError, Tint};
use cera_core::core::Account;
use gtk::glib;
use gtk::pango;

thread_local! {
    static KEPT: RefCell<Option<AccountNames>> = const { RefCell::new(None) };
    /// The accounts the model holds, for [`tint_of_label`].
    static KNOWN: RefCell<Vec<Account>> = const { RefCell::new(Vec::new()) };
}

/// The model's accounts now (open or not), as a label is told back to its account.
pub fn know(accounts: Vec<Account>) {
    KNOWN.with(|known| known.replace(accounts));
}

fn path() -> Option<PathBuf> {
    cera_linux::paths::paths().map(|paths| paths.data.join(FILE))
}

/// The names now.
pub fn get() -> AccountNames {
    KEPT.with(|kept| kept.borrow_mut().get_or_insert_with(|| path().map(|path| AccountNames::load(&path)).unwrap_or_default()).clone())
}

fn keep(names: AccountNames) {
    if let Some(path) = path()
        && let Err(error) = names.save(&path)
    {
        glib::g_warning!("cera", "Cera could not keep the accounts' names: {error}");
    }
    KEPT.with(|kept| kept.replace(Some(names)));
}

/// The account's label: its name where the person gave one, else its primary address.
pub fn label(account: &Account) -> String {
    get().label(account)
}

/// Names the account (an empty name takes the name away) and keeps it.
pub fn set_name(user_id: &str, name: &str) -> Result<(), NameError> {
    let mut names = get();
    names.set_name(user_id, name)?;
    keep(names);
    Ok(())
}

/// Tints the account, or takes its tint away, and keeps it.
pub fn set_tint(user_id: &str, tint: Option<Tint>) {
    let mut names = get();
    names.set_tint(user_id, tint);
    keep(names);
}

/// Forgets a signed-out account's name and tint.
pub fn forget(user_id: &str) {
    let mut names = get();
    names.forget(user_id);
    keep(names);
}

/// The tint of the account whose label is `label`, for a label shown as text only (a row's end in a merged list, a
/// section's title): the labels of two accounts are never the same, so the text names the account.
pub fn tint_of_label(label: &str) -> Option<Tint> {
    let names = get();
    KNOWN.with(|known| known.borrow().iter().find(|account| names.label(account) == label).and_then(|account| names.tint(&account.user_id)))
}

/// `label` drawn in `tint`, as Pango's foreground; no tint leaves the label as the style draws it.
pub fn tinted(label: &gtk::Label, tint: Option<Tint>) {
    let attributes = pango::AttrList::new();
    if let Some(tint) = tint
        && let Ok(colour) = gtk::gdk::RGBA::parse(tint.hex())
    {
        let channel = |value: f32| (value * 65535.0) as u16;
        attributes.insert(pango::AttrColor::new_foreground(channel(colour.red()), channel(colour.green()), channel(colour.blue())));
    }
    label.set_attributes(Some(&attributes));
}
