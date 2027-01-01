//! Recent Mail and Upcoming Events drawn (DESIGN.md, "The Contacts window", the card, and "The person pane"): the core's
//! two lists (`cera_core::person_lists`, its rule and its words) as two boxed lists of rows, one module for the contact
//! card and the person pane, so they cannot differ. Nothing here decides which mail or which events: it reads the lists
//! from the open accounts' stores (no request to Proton), and opens a line in its window as a notification's click does.

use std::rc::Rc;

use adw::prelude::*;
use cera_core::one_list::people::Labelled;
use cera_core::person_lists::{Lists, Route, Section};

/// The open accounts whose stores the lists are read from, each with its label where several are open: the model's, so
/// a Contacts window reads them with no Mail window open.
pub fn accounts(model: &crate::model::Model) -> Vec<Labelled> {
    labelled(&model.open_accounts())
}

/// `opened` labelled for the lists: each account's user ID, its label where several are open, its store.
pub fn labelled(opened: &[(cera_core::core::Account, std::sync::Arc<cera_core::core::OpenAccount>)]) -> Vec<Labelled> {
    let several = opened.len() > 1;
    opened.iter().map(|(account, open)| (account.user_id.clone(), several.then(|| crate::model::label(account)), std::sync::Arc::clone(open))).collect()
}

/// Reads both lists for the person whose addresses are `seeds` from every open account's store, then tells `then`.
pub fn read(seeds: Vec<String>, then: impl FnOnce(Lists) + 'static) {
    crate::application::with_model(move |model| {
        let accounts = accounts(&model);
        crate::tasks::run(
            async move { cera_core::person_lists::read(&accounts, &seeds, &jiff::Zoned::now(), &crate::clock::clock_of_zoned, crate::calendar::date_names()).await },
            then,
        );
    });
}

/// Calls `changed` on the main thread a moment after the stores of `accounts` change in what the lists read (their mail
/// and their events, `cera_core::person_lists::watch`), so a card or a pane shows mail that came and an event that
/// arrived. The lists are read again from the stores then, never fetched. `changed` says whether it is still wanted
/// (false once its window is gone); the handle stops the watching (abort it when the window stops following).
pub fn follow(accounts: Vec<Labelled>, changed: impl Fn() -> bool + 'static) -> tokio::task::AbortHandle {
    let (sender, receiver) = async_channel::unbounded::<()>();
    let task = crate::tasks::runtime().spawn(async move {
        let mut rings = cera_core::person_lists::watch(&accounts);
        while rings.next().await {
            if sender.send(()).await.is_err() {
                break;
            }
        }
    });
    gtk::glib::spawn_future_local(async move {
        while receiver.recv().await.is_ok() {
            if !changed() {
                break;
            }
        }
    });
    task.abort_handle()
}

/// Opens where a line says: Mail's window at the message, Calendar's at the event, as a notification's click opens them.
pub fn open(route: &Route) {
    match route.clone() {
        Route::Message { account, id } => crate::application::in_mail(move |mail| crate::notifications::open_message(mail, account, id)),
        Route::Event { account, calendar, event, start, all_day } => {
            crate::application::in_calendar(move |window| crate::notifications::open_event(window, (account, calendar, event, start, all_day)));
        }
        _ => {}
    }
}

/// A row's title is markup in libadwaita: text from a message or an event never is.
fn escape(text: &str) -> String {
    gtk::glib::markup_escape_text(text).to_string()
}

/// One list: its heading, and under it a boxed list of lines (each activatable, opening its window) or the words the list
/// says when the stores hold nothing; Recent Mail ends with "Show All Mail" where `show_all` is given.
pub fn section(section: &Section, show_all: Option<&Rc<dyn Fn()>>) -> gtk::Widget {
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    list.update_property(&[gtk::accessible::Property::Label(section.title)]);
    for line in &section.lines {
        let title = if line.unread { format!("<b>{}</b>", escape(&line.title)) } else { escape(&line.title) };
        let row = adw::ActionRow::builder().title(title).subtitle(escape(&line.detail)).activatable(true).title_lines(1).subtitle_lines(1).build();
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        row.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label(&line.spoken)]);
        let route = line.route.clone();
        row.connect_activated(move |_| open(&route));
        list.append(&row);
    }
    if section.lines.is_empty() {
        list.append(&adw::ActionRow::builder().title(escape(section.empty)).css_classes(["dimmed"]).build());
    }
    if let (Some(title), Some(run)) = (section.show_all, show_all) {
        let row = adw::ActionRow::builder().title(escape(title)).activatable(true).build();
        row.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
        let run = Rc::clone(run);
        row.connect_activated(move |_| run());
        list.append(&row);
    }
    let block = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).build();
    block.append(&gtk::Label::builder().label(section.title).xalign(0.0).css_classes(["heading"]).build());
    block.append(&list);
    block.upcast()
}
