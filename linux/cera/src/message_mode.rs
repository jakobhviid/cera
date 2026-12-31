//! Go To's message mode, from the Calendar and Contacts windows (DESIGN.md, "Search"; ⇧⌘K, Ctrl+Shift+K): Go To's
//! window holding the search field, so the same suggestions as Mail's field show (the search itself, the tokens, the
//! messages already on this computer, Proton's below them once typing rests), kept to Go To's rules. Return lists
//! every result in the Mail window, with the query in its field; Enter on a message opens it there, in its
//! conversation at that message; Escape closes it, the focus going back where it was.

use adw::prelude::*;

use crate::search_field::{Hooks, SearchField};

/// Opens message mode over `parent`, once a Mail window shows an account to hold the results: with none open, one is
/// made, left hidden until a result opens in it (`application::with_mail_for`, as Go To's rows that need Mail's
/// accounts but not its window).
pub fn open(parent: &impl IsA<gtk::Widget>) {
    let parent = parent.clone().upcast::<gtk::Widget>();
    crate::application::with_mail_for(cera_core::one_list::Needs::InPlace, move |mail| {
        if !mail.opened().is_empty() && parent.root().is_some() {
            over(&parent, mail.clone());
        }
    });
}

fn over(parent: &gtk::Widget, mail: crate::mail_window::MailWindow) {
    let dialog = adw::Dialog::builder().title(cera_core::finding::MESSAGE_MODE_TITLE).content_width(560).content_height(560).build();
    let field = SearchField::new(Hooks {
        targets: Box::new({
            let mail = mail.clone();
            move || mail.find_targets()
        }),
        search: Box::new({
            let (mail, dialog) = (mail.clone(), dialog.clone());
            move |query| {
                dialog.close();
                mail.find(query);
            }
        }),
        cleared: Box::new(|| {}),
        leave: Box::new({
            let dialog = dialog.clone();
            move || {
                dialog.close();
            }
        }),
        open: Box::new({
            let (mail, dialog) = (mail.clone(), dialog.clone());
            move |target, row| {
                dialog.close();
                mail.show_message(&target.user_id, row);
            }
        }),
        toast: Box::new({
            let mail = mail.clone();
            move |text| mail.toast(text)
        }),
    });
    let toolbar = adw::ToolbarView::new();
    let top = gtk::Box::builder().margin_top(6).margin_start(6).margin_end(6).build();
    top.append(field.widget());
    toolbar.add_top_bar(&top);
    let empty = adw::StatusPage::builder()
        .icon_name("system-search-symbolic")
        .title(cera_core::finding::MESSAGE_MODE_TITLE)
        .description(cera_core::finding::MESSAGE_MODE_WORDS)
        .build();
    toolbar.set_content(Some(&empty));
    dialog.set_child(Some(&toolbar));
    dialog.set_focus(Some(field.entry()));
    dialog.present(Some(parent));
}
