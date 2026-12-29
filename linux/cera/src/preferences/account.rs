//! Preferences, Accounts (DESIGN.md, "Settings and Preferences"; "Sign-in and accounts"): each account kept, and Add
//! Account…; an account opens to its own page: its name and tint (kept on this computer), its addresses with each
//! one's signature (Proton's, edited here as plain lines), Mail Rules (`rules.rs`), Calendars and Contacts for Other
//! Apps (`crate::local_dav`), Security (Proton's own pages, which Cera only opens: the
//! password and every second factor stay with Proton) and Sign Out…, which asks first with no default button.
//!
//! An account Proton has signed out says so, and offers Sign In Again… and removing it from this computer.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::account_names::{NameError, Tint};
use cera_core::account_pages::{AccountPage, OPENED};
use cera_core::core::{Account, OpenAccount};
use cera_core::plan::Plan;
use cera_core::signatures::{AddressSignature, to_html};
use gtk::{gio, glib};

use super::open_window;
use super::Host as MailWindow;
use crate::model::{label, shown_name};
use crate::{account_names, tasks};

/// Accounts: each account kept, and Add Account….
pub(super) fn page(mail: &MailWindow) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::new();
    let row = |account: &Account, held: Option<&Arc<OpenAccount>>| {
        let closed = held.is_none();
        let named = account_names::get().name(&account.user_id).is_some();
        let who = if named { format!("{} · {}", shown_name(account), cera_core::account_names::address_label(account)) } else { shown_name(account) };
        let subtitle = if closed { format!("{who} · Must sign in again") } else { who };
        let row = adw::ActionRow::builder()
            .title(glib::markup_escape_text(&label(account)))
            .subtitle(glib::markup_escape_text(&subtitle))
            .activatable(true)
            .build();
        match held {
            Some(held) => row.add_prefix(&crate::account_picture::avatar(held, &label(account), 32)),
            None => row.add_prefix(&gtk::Image::from_icon_name("dialog-warning-symbolic")),
        }
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let (window, user_id) = (mail.clone(), account.user_id.clone());
        row.connect_activated(move |_| open(&window, &user_id));
        row
    };
    for (account, open) in mail.opened() {
        group.add(&row(&account, Some(&open)));
    }
    for (account, _) in mail.closed_accounts() {
        group.add(&row(&account, None));
    }
    let add = adw::ButtonRow::builder().title("Add Account…").start_icon_name("list-add-symbolic").build();
    let window = mail.clone();
    add.connect_activated(move |_| {
        if let Some(open) = open_window() {
            open.close();
        }
        window.add_account();
        window.present();
    });
    group.add(&add);
    page.add(&group);
    page
}

/// An account's page, over Preferences: for the account `user_id`, open or signed out by Proton.
pub(super) fn open(mail: &MailWindow, user_id: &str) {
    open_at(mail, user_id, false);
}

/// An account's page with its Blocked Senders pushed over it, where Go To's Blocked Senders lands.
pub(super) fn open_blocked(mail: &MailWindow, user_id: &str) {
    open_at(mail, user_id, true);
}

fn open_at(mail: &MailWindow, user_id: &str, blocked: bool) {
    if let Some((account, open)) = mail.opened().into_iter().find(|(account, _)| account.user_id == user_id) {
        // The addresses are read from the store first (no request), so the page shows each signature from the start.
        let (mail, held) = (mail.clone(), Arc::clone(&open));
        // And the plan and storage, from the same store.
        tasks::run(async move { (held.address_signatures().await, held.plan().await.ok()) }, move |(read, plan)| match read {
            Ok(signatures) => present(&mail, account, Some((open, signatures)), plan, blocked),
            Err(problem) => {
                mail.toast(&format!("The addresses of {} could not be read: {problem}", label(&account)));
                present(&mail, account, Some((open, Vec::new())), plan, blocked);
            }
        });
    } else if let Some((account, _)) = mail.closed_accounts().into_iter().find(|(account, _)| account.user_id == user_id) {
        present(mail, account, None, None, false);
    }
}

/// What the page changes as the person works: the title follows a new name.
struct Page {
    mail: MailWindow,
    dialog: adw::PreferencesDialog,
    account: Account,
}

fn present(mail: &MailWindow, account: Account, signed_in: Option<(Arc<OpenAccount>, Vec<AddressSignature>)>, plan: Option<Plan>, blocked: bool) {
    let dialog = adw::PreferencesDialog::builder().title(label(&account)).search_enabled(false).build();
    let here = Rc::new(Page { mail: mail.clone(), dialog: dialog.clone(), account: account.clone() });
    let page = adw::PreferencesPage::new();
    if let Some((open, _)) = &signed_in {
        page.add(&picture_group(&here, open));
    }
    page.add(&name_group(&here));
    if let Some(plan) = plan {
        page.add(&plan_group(plan));
    }
    if let Some((open, signatures)) = &signed_in {
        page.add(&signatures_group(&here, open, signatures));
        let rules = super::rules::Rules { dialog: dialog.clone(), mail: mail.clone(), open: Arc::clone(open) };
        page.add(&super::rules::group(&rules));
        page.add(&crate::local_dav::group(&dialog, open, &account));
        page.add(&security_group(&here));
        page.add(&sign_out_group(&here));
    } else {
        page.add(&signed_out_group(&here));
    }
    dialog.add(&page);
    dialog.present(open_window().as_ref());
    if blocked && let Some((open, _)) = &signed_in {
        super::rules::blocked_page(&super::rules::Rules { dialog: dialog.clone(), mail: mail.clone(), open: Arc::clone(open) });
    }
}

/// The account's picture at the top, as GNOME's Settings shows a user's (`crate::account_picture`: one chosen here,
/// else the domain's, else the person's own, else initials), with Choose Picture… and Remove Picture under it. A
/// picture chosen is kept on this computer only.
fn picture_group(here: &Rc<Page>, open: &Arc<OpenAccount>) -> adw::PreferencesGroup {
    let top = adw::PreferencesGroup::new();
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).halign(gtk::Align::Center).build();
    column.append(&crate::account_picture::avatar(open, &label(&here.account), 64));
    let buttons = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).build();
    let choose = gtk::Button::builder().label("Choose Picture…").tooltip_text("Kept on this computer only, never at Proton").build();
    let remove = gtk::Button::builder().label("Remove Picture").visible(crate::account_picture::chosen(open)).build();
    choose.add_css_class("pill");
    remove.add_css_class("pill");
    let (dialog, held, shown) = (here.dialog.clone(), Arc::clone(open), remove.downgrade());
    choose.connect_clicked(move |_| {
        let (dialog_done, shown) = (dialog.clone(), shown.clone());
        crate::account_picture::choose(dialog.upcast_ref(), &held, move || {
            if let Some(remove) = shown.upgrade() {
                remove.set_visible(true);
            }
            dialog_done.add_toast(adw::Toast::new("Picture chosen"));
        });
    });
    let (dialog, held) = (here.dialog.clone(), Arc::clone(open));
    remove.connect_clicked(move |button| {
        crate::account_picture::remove(&held);
        button.set_visible(false);
        dialog.add_toast(adw::Toast::new("Picture removed"));
    });
    buttons.append(&choose);
    buttons.append(&remove);
    column.append(&buttons);
    top.add(&column);
    top
}

/// Name, tint, and what Proton knows of the account.
fn name_group(here: &Rc<Page>) -> adw::PreferencesGroup {
    let account = &here.account;
    let group = adw::PreferencesGroup::builder()
        .description(
            "The name shown beside this account’s mail, events and contacts when there are several accounts; until you \
             name it, the address is. Kept on this computer, never at Proton.",
        )
        .build();
    let kept = account_names::get();
    let name = adw::EntryRow::builder().title("Name").show_apply_button(true).text(kept.name(&account.user_id).unwrap_or_default()).build();
    let page = Rc::clone(here);
    name.connect_apply(move |row| {
        match account_names::set_name(&page.account.user_id, &row.text()) {
            Ok(()) => {
                row.remove_css_class("error");
                page.dialog.set_title(&label(&page.account));
                renamed(&page.mail);
            }
            Err(NameError::Taken) => {
                row.add_css_class("error");
                page.dialog.add_toast(adw::Toast::new("Another account has that name"));
            }
            Err(error @ NameError::TooLong) => {
                row.add_css_class("error");
                page.dialog.add_toast(adw::Toast::new(&error.to_string()));
            }
        }
    });
    group.add(&name);

    let tint = adw::ActionRow::builder().title("Tint").subtitle("Marks its messages with a bar where accounts mix. Off unless you choose one").build();
    tint.add_suffix(&tints(here));
    group.add(&tint);

    let display = adw::ActionRow::builder().title("Display Name").subtitle(glib::markup_escape_text(&shown_name(account))).subtitle_selectable(true).build();
    group.add(&display);
    let address = adw::ActionRow::builder()
        .title("Address")
        .subtitle(glib::markup_escape_text(&cera_core::account_names::address_label(account)))
        .subtitle_selectable(true)
        .build();
    group.add(&address);
    group
}

/// The account's plan and storage, as the SDK's store has them (`cera_core::plan`): Free or Paid, and how much storage
/// is used. Proton's, read-only here; changing a plan is the web app's.
fn plan_group(plan: Plan) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder().title("Plan and Storage").description("Kept in your Proton account.").build();
    group.add(&adw::ActionRow::builder().title("Plan").subtitle(plan.plan_words()).build());
    let storage = adw::ActionRow::builder().title("Storage").subtitle(plan.storage_words()).build();
    if plan.max > 0 {
        let used = gtk::ProgressBar::builder().fraction(plan.fraction()).valign(gtk::Align::Center).width_request(120).build();
        storage.add_suffix(&used);
    }
    group.add(&storage);
    group
}

/// Every open window draws the accounts' labels again: the model tells Calendar and Contacts, and Mail's if it is
/// open. Through the model Preferences works on, so no Mail window needs to be open for it.
fn renamed(host: &MailWindow) {
    if let Some(model) = host.model() {
        model.renamed();
    }
}

/// The tint's choices: None and each colour, one chosen.
fn tints(here: &Rc<Page>) -> gtk::Box {
    let row = gtk::Box::builder().spacing(6).valign(gtk::Align::Center).build();
    let current = account_names::get().tint(&here.account.user_id);
    let mut first: Option<gtk::ToggleButton> = None;
    let choices: Vec<Option<Tint>> = std::iter::once(None).chain(Tint::ALL.into_iter().map(Some)).collect();
    for choice in choices {
        let button = gtk::ToggleButton::builder().css_classes(["flat", "circular"]).active(choice == current).build();
        let words = choice.map_or("No tint", Tint::title);
        button.set_tooltip_text(Some(words));
        button.update_property(&[gtk::accessible::Property::Label(words)]);
        match choice {
            Some(tint) => {
                let dot = gtk::Label::new(Some("●"));
                account_names::tinted(&dot, Some(tint));
                button.set_child(Some(&dot));
            }
            None => button.set_icon_name("action-unavailable-symbolic"),
        }
        match &first {
            Some(first) => button.set_group(Some(first)),
            None => first = Some(button.clone()),
        }
        let page = Rc::clone(here);
        button.connect_toggled(move |button| {
            if button.is_active() {
                account_names::set_tint(&page.account.user_id, choice);
                renamed(&page.mail);
            }
        });
        row.append(&button);
    }
    row
}

/// The addresses the account sends from, each with its signature.
fn signatures_group(here: &Rc<Page>, open: &Arc<OpenAccount>, signatures: &[AddressSignature]) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Signatures")
        .description("Added to the end of a new message from each address. Kept in your Proton account, the same on every device.")
        .build();
    // What each address has now, as the person changes them.
    let kept: Rc<RefCell<Vec<AddressSignature>>> = Rc::new(RefCell::new(signatures.to_vec()));
    for (at, signature) in signatures.iter().enumerate() {
        let row = adw::ActionRow::builder().title(glib::markup_escape_text(&signature.email)).activatable(true).build();
        row.set_subtitle(&summary(signature));
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let (page, open, kept) = (Rc::clone(here), Arc::clone(open), Rc::clone(&kept));
        row.connect_activated(move |row| edit(&page, &open, &kept, at, row));
        group.add(&row);
    }
    group
}

/// The first line of a signature, for under its address.
fn summary(signature: &AddressSignature) -> String {
    let line = match signature.text() {
        Some(text) => text.lines().find(|line| !line.trim().is_empty()).map(str::to_owned),
        None => Some("Formatted on Proton’s page".to_owned()),
    };
    glib::markup_escape_text(&line.unwrap_or_else(|| "No signature".to_owned())).into()
}

/// An address's signature, as a page over the account's: lines to write and Save, or, for a signature with more than
/// lines in it, what it is and Edit on Proton….
fn edit(here: &Rc<Page>, open: &Arc<OpenAccount>, kept: &Rc<RefCell<Vec<AddressSignature>>>, at: usize, row: &adw::ActionRow) {
    let signature = kept.borrow()[at].clone();
    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let save = gtk::Button::builder().label("Save").css_classes(["suggested-action"]).sensitive(false).build();
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
    let words = |text: &str| gtk::Label::builder().label(text).wrap(true).xalign(0.0).css_classes(["dimmed"]).build();
    match signature.text() {
        Some(text) => {
            header.pack_end(&save);
            let view = gtk::TextView::builder().wrap_mode(gtk::WrapMode::WordChar).top_margin(8).bottom_margin(8).left_margin(8).right_margin(8).accepts_tab(false).build();
            view.buffer().set_text(&text);
            view.update_property(&[gtk::accessible::Property::Label(&format!("Signature of {}", signature.email))]);
            let scroller = gtk::ScrolledWindow::builder().child(&view).min_content_height(160).vexpand(true).css_classes(["card"]).build();
            content.append(&scroller);
            content.append(&words("Plain lines. Links, pictures and styling are written on Proton’s page."));
            content.append(&proton_link(here, AccountPage::Addresses));
            let (original, buffer) = (text, view.buffer());
            let sensitive = save.clone();
            buffer.connect_changed(move |buffer| {
                let now = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
                sensitive.set_sensitive(to_html(&now) != to_html(&original));
            });
            let (page, open, kept, row, id) = (Rc::clone(here), Arc::clone(open), Rc::clone(kept), row.clone(), signature.address_id.clone());
            save.connect_clicked(move |button| {
                let text = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
                let html = to_html(&text);
                button.set_sensitive(false);
                let (id, held) = (id.clone(), Arc::clone(&open));
                let (page, kept, row, button, written) = (Rc::clone(&page), Rc::clone(&kept), row.clone(), button.clone(), html.clone());
                tasks::run(async move { held.set_address_signature(&id, &html).await }, move |result| match result {
                    Ok(()) => {
                        kept.borrow_mut()[at].html = written;
                        row.set_subtitle(&summary(&kept.borrow()[at]));
                        page.dialog.pop_subpage();
                        page.dialog.add_toast(adw::Toast::new("Signature saved"));
                    }
                    Err(problem) => {
                        button.set_sensitive(true);
                        page.dialog.add_toast(adw::Toast::new(&format!("The signature could not be saved: {problem}")));
                    }
                });
            });
        }
        None => {
            content.append(&words("This signature has formatting, links or pictures, which Cera shows as they are but does not edit. Proton’s page does."));
            content.append(&proton_link(here, AccountPage::Addresses));
        }
    }
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&content));
    let subpage = adw::NavigationPage::builder().title(glib::markup_escape_text(&signature.email)).child(&toolbar).build();
    here.dialog.push_subpage(&subpage);
}

/// A button that opens one of Proton's pages.
fn proton_link(here: &Rc<Page>, page: AccountPage) -> gtk::Button {
    let button = gtk::Button::builder().halign(gtk::Align::Start).build();
    let content = adw::ButtonContent::builder().label(page.title()).icon_name("adw-external-link-symbolic").build();
    button.set_child(Some(&content));
    let here = Rc::clone(here);
    button.connect_clicked(move |_| open_proton_page(&here, page));
    button
}

/// Opens one of Proton's pages in the browser, and says so.
fn open_proton_page(here: &Page, page: AccountPage) {
    let parent = here.dialog.root().and_downcast::<gtk::Window>().or_else(|| open_window().map(|window| window.upcast()));
    let dialog = here.dialog.clone();
    gtk::UriLauncher::new(page.url()).launch(parent.as_ref(), gio::Cancellable::NONE, move |result| {
        dialog.add_toast(adw::Toast::new(if result.is_ok() { OPENED } else { "Cera could not open the browser" }));
    });
}

/// Proton's own pages for what needs the password: Cera opens them and never asks for it.
fn security_group(here: &Rc<Page>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Security")
        .description("Proton asks for your password on its own page. It stays with Proton.")
        .build();
    for page in AccountPage::SECURITY {
        let row = adw::ActionRow::builder().title(page.title()).subtitle(page.meaning()).activatable(true).build();
        row.add_suffix(&gtk::Image::from_icon_name("adw-external-link-symbolic"));
        let here = Rc::clone(here);
        row.connect_activated(move |_| open_proton_page(&here, page));
        group.add(&row);
    }
    group
}

/// Sign Out…, last and apart.
fn sign_out_group(here: &Rc<Page>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let row = adw::ButtonRow::builder().title("Sign Out…").css_classes(["destructive-action"]).build();
    let here = Rc::clone(here);
    row.connect_activated(move |_| {
        let dialog = sign_out_dialog(&who(&here.account));
        let (page, user_id) = (Rc::clone(&here), here.account.user_id.clone());
        dialog.connect_response(Some("sign-out"), move |_, _| leave(&page, &user_id, "Signed out of"));
        dialog.present(Some(&here.dialog));
    });
    group.add(&row);
    group
}

/// How the sign-out words name an account: its address, with its name before it where it has one.
fn who(account: &Account) -> String {
    let address = cera_core::account_names::address_label(account);
    match account_names::get().name(&account.user_id) {
        Some(name) => format!("{name} ({address})"),
        None => address,
    }
}

/// Sign Out…'s question (DESIGN.md, "Settings and Preferences"): no default button, so Return answers nothing and the
/// person must choose; Escape and Cancel leave the account signed in.
fn sign_out_dialog(who: &str) -> adw::AlertDialog {
    let dialog = adw::AlertDialog::builder()
        .heading(format!("Sign out of {who}?"))
        .body("Its mail, drafts not yet saved to Proton, and its keys leave this computer.")
        .close_response("cancel")
        .build();
    dialog.add_responses(&[("cancel", "_Cancel"), ("sign-out", "_Sign Out")]);
    dialog.set_response_appearance("sign-out", adw::ResponseAppearance::Destructive);
    dialog
}

/// What Proton's own sign-out of an account leaves to do.
fn signed_out_group(here: &Rc<Page>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Signed Out")
        .description("Proton ended this account’s session. Its mail is not kept on this computer.")
        .build();
    let again = adw::ButtonRow::builder().title("Sign In Again…").build();
    let page = Rc::clone(here);
    again.connect_activated(move |_| {
        page.dialog.close();
        if let Some(open) = open_window() {
            open.close();
        }
        page.mail.show_sign_in(&page.account.user_id);
        page.mail.present();
    });
    group.add(&again);
    let remove = adw::ButtonRow::builder().title("Remove from This Computer…").css_classes(["destructive-action"]).build();
    let page = Rc::clone(here);
    remove.connect_activated(move |_| {
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Remove {}?", who(&page.account)))
            .body("Proton has signed this account out. Its files and keys leave this computer. You can add it again by signing in.")
            .close_response("cancel")
            .build();
        dialog.add_responses(&[("cancel", "_Cancel"), ("remove", "_Remove")]);
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        let (confirmed, user_id) = (Rc::clone(&page), page.account.user_id.clone());
        dialog.connect_response(Some("remove"), move |_, _| leave(&confirmed, &user_id, "Removed"));
        dialog.present(Some(&page.dialog));
    });
    group.add(&remove);
    group
}

/// The account goes: Preferences closes (it holds the account's stores open), the windows let go of the account, and
/// the model signs it out; a toast in the Mail window says how it went.
fn leave(here: &Rc<Page>, user_id: &str, done: &str) {
    let name = label(&here.account);
    here.dialog.close();
    if let Some(open) = open_window() {
        open.close();
    }
    let mail = here.mail.clone();
    let Some(model) = mail.model() else { return };
    let done = done.to_owned();
    model.sign_out(user_id, move |problem| match problem {
        None => crate::application::toast_in_front(&format!("{done} {name}")),
        Some(why) => crate::application::toast_in_front(&format!("Cera could not sign out of {name}: {why}")),
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gtk_test;

    /// Sign Out… asks with no default button: Return answers nothing, and Escape is Cancel.
    #[test]
    fn sign_out_asks_with_no_default_button() {
        gtk_test::run("sign_out_asks_with_no_default_button", || {
            let dialog = sign_out_dialog("jane@proton.me");
            assert_eq!(dialog.heading().as_deref(), Some("Sign out of jane@proton.me?"));
            assert!(dialog.default_response().is_none_or(|response| response.is_empty()), "no default response");
            assert_eq!(dialog.close_response(), "cancel");
            assert!(dialog.has_response("cancel") && dialog.has_response("sign-out"));
            assert_eq!(dialog.response_appearance("sign-out"), adw::ResponseAppearance::Destructive);
        });
    }
}
