//! Share…: one of the person's own calendars shared with Proton users (People) and with anyone holding a link
//! (Links), in the web calendar's words (DESIGN.md, "Calendars, Proton's extras"). The core makes every request and
//! does the keys (`cera_core::calendar::sharing`); on a free plan the dialog is the web calendar's upgrade notice.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::calendar::{Access, CalendarInfo, CalendarKind, LinkAccess, SharedWith, Sharing, Standing, UPGRADE_TO_SHARE};
use cera_core::core::OpenAccount;
use gtk::gio;

use super::{CalendarWindow, edit, manage};
use crate::tasks;

/// Opens Share… for the calendar `calendar_id` of the account `user_id`: its people and links read first (three
/// requests), or the upgrade notice on a free plan (none).
pub fn show(window: &CalendarWindow, user_id: &str, calendar_id: &str) {
    let Some(open) = edit::account(window, user_id) else { return };
    let Some(calendar) = window
        .accounts()
        .into_iter()
        .find(|calendars| calendars.account.user_id == user_id)
        .and_then(|calendars| calendars.calendars.into_iter().find(|calendar| calendar.id == calendar_id))
    else {
        return;
    };
    if calendar.kind != CalendarKind::Mine {
        window.toast(words::ONLY_OWN);
        return;
    }
    let (window, id, reader) = (window.clone(), calendar.id.clone(), Arc::clone(&open));
    tasks::run(
        async move {
            if !reader.can_share_calendars().await? {
                return Ok(None);
            }
            reader.calendar_sharing(&id).await.map(Some)
        },
        move |read| match read {
            Ok(Some(sharing)) => build(&window, open, &calendar, sharing),
            Ok(None) => upgrade(&window, &calendar),
            Err(problem) => window.toast(&words::unread(&calendar.name, &problem.to_string())),
        },
    );
}

/// The web calendar's notice for a free plan, with its settings at Proton (where Proton offers the upgrade).
fn upgrade(window: &CalendarWindow, calendar: &CalendarInfo) {
    let dialog = adw::AlertDialog::new(Some(&words::title(&calendar.name)), Some(UPGRADE_TO_SHARE));
    dialog.add_responses(&[("close", "_Close"), ("open", "_Open in Browser")]);
    dialog.set_close_response("close");
    let (page, parent) = (cera_core::calendar::settings_page(&calendar.id), window.window());
    let launcher = parent.clone();
    dialog.connect_response(None, move |_, response| {
        if response == "open" {
            gtk::UriLauncher::new(&page).launch(Some(&launcher), gio::Cancellable::NONE, |_| {});
        }
    });
    dialog.present(Some(parent));
}

/// The dialog and what it shows; each change Proton takes is shown by filling it again.
struct Shared {
    window: CalendarWindow,
    open: Arc<OpenAccount>,
    calendar: CalendarInfo,
    sharing: RefCell<Sharing>,
    page: adw::PreferencesPage,
    groups: RefCell<Vec<adw::PreferencesGroup>>,
    banner: adw::Banner,
}

fn build(window: &CalendarWindow, open: Arc<OpenAccount>, calendar: &CalendarInfo, sharing: Sharing) {
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    let banner = adw::Banner::new("");
    toolbar.add_top_bar(&banner);
    let page = adw::PreferencesPage::new();
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder()
        .title(words::title(&calendar.name))
        .content_width(560)
        .content_height(640)
        .child(&toolbar)
        .build();
    let shared = Rc::new(Shared {
        window: window.clone(),
        open,
        calendar: calendar.clone(),
        sharing: RefCell::new(sharing),
        page,
        groups: RefCell::default(),
        banner,
    });
    fill(&shared);
    // The rows' handlers hold the dialog's state; emptying the page on closing lets both go.
    dialog.connect_closed(move |_| {
        for group in shared.groups.borrow_mut().drain(..) {
            shared.page.remove(&group);
        }
    });
    dialog.present(Some(window.window()));
}

impl Shared {
    fn refused(&self, why: &str) {
        self.banner.set_title(why);
        self.banner.set_revealed(true);
    }

    fn done(&self, words: &str) {
        self.banner.set_revealed(false);
        self.window.toast(words);
    }
}

/// Fills the page from what is known: People, then Links.
fn fill(shared: &Rc<Shared>) {
    for group in shared.groups.borrow_mut().drain(..) {
        shared.page.remove(&group);
    }
    let people = people(shared);
    let links = links(shared);
    shared.page.add(&people);
    shared.page.add(&links);
    shared.groups.replace(vec![people, links]);
}

use cera_core::calendar_share::{self as words, ACCESS_CHOICES, LINK_CHOICES, link_meaning};

fn people(shared: &Rc<Shared>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(words::PEOPLE_TITLE)
        .description(words::PEOPLE_ABOUT)
        .build();
    let sharing = shared.sharing.borrow().clone();
    for person in &sharing.people {
        let row = adw::ActionRow::builder().title(&person.email).build();
        if let Some(status) = person.status() {
            row.set_subtitle(status);
        }
        if person.standing != Standing::Declined {
            let names: Vec<&str> = ACCESS_CHOICES.iter().map(|access| access.words()).collect();
            let choice = gtk::DropDown::from_strings(&names);
            choice.set_valign(gtk::Align::Center);
            choice.set_selected(ACCESS_CHOICES.iter().position(|access| *access == person.access).unwrap_or(0) as u32);
            choice.update_property(&[gtk::accessible::Property::Label(&words::permissions_of(&person.email))]);
            let (shared, person) = (Rc::clone(shared), person.clone());
            choice.connect_selected_notify(move |choice| {
                let access = ACCESS_CHOICES[choice.selected() as usize];
                change_access(&shared, &person, access);
            });
            row.add_suffix(&choice);
        }
        let (label, said) = words::remove_words(person.standing);
        let remove = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(label)
            .valign(gtk::Align::Center)
            .css_classes(["flat", crate::deleting::CLASS])
            .build();
        {
            let (shared, person) = (Rc::clone(shared), person.clone());
            remove.connect_clicked(move |_| stop_sharing(&shared, &person, said));
        }
        row.add_suffix(&remove);
        group.add(&row);
    }
    if !sharing.may_invite() {
        group.add(
            &adw::ActionRow::builder()
                .title(words::most_people())
                .build(),
        );
        return group;
    }
    let addresses = adw::EntryRow::builder().title(words::ADD_PEOPLE).build();
    addresses.set_input_purpose(gtk::InputPurpose::Email);
    let permissions = adw::ComboRow::builder()
        .title(words::PERMISSIONS)
        .subtitle(words::PERMISSIONS_ABOUT)
        .model(&gtk::StringList::new(&words::INVITE_CHOICES))
        .build();
    let share = adw::ButtonRow::builder().title(words::SHARE).start_icon_name("send-to-symbolic").build();
    {
        let (shared, addresses_row, permissions) = (Rc::clone(shared), addresses.clone(), permissions.clone());
        share.connect_activated(move |button| {
            let emails: Vec<String> = words::addresses(&addresses_row.text());
            if emails.is_empty() {
                shared.refused(words::ENTER_ADDRESS);
                addresses_row.grab_focus();
                return;
            }
            let access = ACCESS_CHOICES[permissions.selected() as usize];
            button.set_sensitive(false);
            let (open, id, shared, button) = (Arc::clone(&shared.open), shared.calendar.id.clone(), Rc::clone(&shared), button.clone());
            tasks::run(async move { open.share_calendar(&id, &emails, access).await }, move |made| {
                button.set_sensitive(true);
                match made {
                    Ok(invited) => {
                        let said = words::added_said(invited.len());
                        shared.sharing.borrow_mut().people.extend(invited);
                        shared.done(said);
                        fill(&shared);
                    }
                    Err(problem) => shared.refused(&manage::said(&problem)),
                }
            });
        });
    }
    {
        let share = share.clone();
        addresses.connect_entry_activated(move |_| {
            share.emit_by_name::<()>("activated", &[]);
        });
    }
    group.add(&addresses);
    group.add(&permissions);
    group.add(&share);
    group
}

fn change_access(shared: &Rc<Shared>, person: &SharedWith, access: Access) {
    let (open, id, shared, person) = (Arc::clone(&shared.open), shared.calendar.id.clone(), Rc::clone(shared), person.clone());
    let wanted = person.clone();
    tasks::run(async move { open.change_access(&id, &wanted, access).await }, move |changed| match changed {
        Ok(()) => {
            if let Some(kept) = shared.sharing.borrow_mut().people.iter_mut().find(|kept| kept.id == person.id) {
                kept.access = access;
            }
            shared.done(&words::access_changed_said(&person.email));
        }
        Err(problem) => {
            shared.refused(&manage::said(&problem));
            fill(&shared);
        }
    });
}

fn stop_sharing(shared: &Rc<Shared>, person: &SharedWith, said: &'static str) {
    let (open, id, shared, person) = (Arc::clone(&shared.open), shared.calendar.id.clone(), Rc::clone(shared), person.clone());
    let gone = person.clone();
    tasks::run(async move { open.stop_sharing(&id, &gone).await }, move |stopped| match stopped {
        Ok(()) => {
            shared.sharing.borrow_mut().people.retain(|kept| kept.id != person.id);
            shared.done(said);
            fill(&shared);
        }
        Err(problem) => shared.refused(&manage::said(&problem)),
    });
}

fn links(shared: &Rc<Shared>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(words::LINKS_TITLE)
        .description(words::LINKS_ABOUT)
        .build();
    let sharing = shared.sharing.borrow().clone();
    for link in &sharing.links {
        let row = adw::ActionRow::builder().title(link.label.as_deref().unwrap_or(words::UNLABELED)).subtitle(words::link_kind(link.access)).build();
        let copy = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text(words::COPY_LINK)
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .sensitive(!link.link.is_empty())
            .build();
        {
            let (shared, address) = (Rc::clone(shared), link.link.clone());
            copy.connect_clicked(move |_| {
                shared.window.window().clipboard().set_text(&address);
                shared.done(words::LINK_COPIED);
            });
        }
        let label = gtk::Button::builder()
            .icon_name("document-edit-symbolic")
            .tooltip_text(if link.label.is_some() { words::EDIT_LABEL } else { words::ADD_LABEL })
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        {
            let (shared, link) = (Rc::clone(shared), link.clone());
            label.connect_clicked(move |_| relabel(&shared, &link));
        }
        let delete =
            gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text(words::DELETE_LINK).valign(gtk::Align::Center).css_classes(["flat", crate::deleting::CLASS]).build();
        {
            let (shared, link_id) = (Rc::clone(shared), link.id.clone());
            delete.connect_clicked(move |_| delete_link(&shared, &link_id));
        }
        row.add_suffix(&copy);
        row.add_suffix(&label);
        row.add_suffix(&delete);
        group.add(&row);
    }
    if !sharing.may_link() {
        group.add(
            &adw::ActionRow::builder()
                .title(words::most_links())
                .build(),
        );
        return group;
    }
    let names: Vec<&str> = LINK_CHOICES.iter().map(|access| access.words()).collect();
    let access = adw::ComboRow::builder().title(words::ACCESS).model(&gtk::StringList::new(&names)).subtitle(link_meaning(LinkAccess::Limited)).build();
    access.connect_selected_notify(|row| row.set_subtitle(link_meaning(LINK_CHOICES[row.selected() as usize])));
    let label = adw::EntryRow::builder().title(words::LABEL_FIELD).build();
    let create = adw::ButtonRow::builder().title(words::CREATE_LINK).start_icon_name("insert-link-symbolic").build();
    {
        let (shared, access, label_row) = (Rc::clone(shared), access.clone(), label.clone());
        create.connect_activated(move |button| {
            let chosen = LINK_CHOICES[access.selected() as usize];
            let label = label_row.text().to_string();
            button.set_sensitive(false);
            let (open, id, shared, button) = (Arc::clone(&shared.open), shared.calendar.id.clone(), Rc::clone(&shared), button.clone());
            tasks::run(async move { open.make_link(&id, chosen, &label).await }, move |made| {
                button.set_sensitive(true);
                match made {
                    Ok(link) => {
                        shared.window.window().clipboard().set_text(&link.link);
                        shared.sharing.borrow_mut().links.push(link);
                        shared.done(words::LINK_CREATED);
                        fill(&shared);
                    }
                    Err(problem) => shared.refused(&manage::said(&problem)),
                }
            });
        });
    }
    group.add(&access);
    group.add(&label);
    group.add(&create);
    group
}

/// Add Label… or Edit Label…: the label only the person sees; empty takes it away.
fn relabel(shared: &Rc<Shared>, link: &cera_core::calendar::SharedLink) {
    let had = link.label.clone();
    let dialog = adw::AlertDialog::new(Some(words::label_title(had.is_some())), Some(words::LABEL_ABOUT));
    let entry = gtk::Entry::builder().placeholder_text(words::LABEL_PLACEHOLDER).activates_default(true).build();
    entry.set_text(had.as_deref().unwrap_or_default());
    dialog.set_extra_child(Some(&entry));
    dialog.add_responses(&[("cancel", "_Cancel"), ("save", "_Save")]);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");
    let (shared_, link_id) = (Rc::clone(shared), link.id.clone());
    dialog.connect_response(Some("save"), move |_, _| {
        let typed = entry.text().trim_end().to_owned();
        let Some(said) = words::label_said(had.is_some(), typed.is_empty()) else { return };
        let (open, id, shared, link_id, typed) = (Arc::clone(&shared_.open), shared_.calendar.id.clone(), Rc::clone(&shared_), link_id.clone(), typed);
        let label = typed.clone();
        tasks::run(async move { open.relabel_link(&id, &link_id, &typed).await.map(|()| link_id) }, move |changed| match changed {
            Ok(link_id) => {
                if let Some(kept) = shared.sharing.borrow_mut().links.iter_mut().find(|kept| kept.id == link_id) {
                    kept.label = (!label.is_empty()).then(|| label.clone());
                }
                shared.done(said);
                fill(&shared);
            }
            Err(problem) => shared.refused(&manage::said(&problem)),
        });
    });
    dialog.present(Some(shared.window.window()));
}

/// Delete Link…: asks first, in the web calendar's words.
fn delete_link(shared: &Rc<Shared>, link_id: &str) {
    let dialog = adw::AlertDialog::new(Some(words::DELETE_TITLE), Some(words::DELETE_BODY));
    dialog.add_responses(&[("cancel", "_Cancel"), ("delete", "_Delete Link")]);
    dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
    dialog.set_close_response("cancel");
    let (shared_, link_id) = (Rc::clone(shared), link_id.to_owned());
    dialog.connect_response(Some("delete"), move |_, _| {
        let (open, id, shared, link_id) = (Arc::clone(&shared_.open), shared_.calendar.id.clone(), Rc::clone(&shared_), link_id.clone());
        let gone = link_id.clone();
        tasks::run(async move { open.delete_link(&id, &gone).await }, move |deleted| match deleted {
            Ok(()) => {
                shared.sharing.borrow_mut().links.retain(|kept| kept.id != link_id);
                shared.done(words::LINK_DELETED);
                fill(&shared);
            }
            Err(problem) => shared.refused(&manage::said(&problem)),
        });
    });
    dialog.present(Some(shared.window.window()));
}
