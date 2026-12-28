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
        window.toast("Only a calendar of your own can be shared");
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
            Err(problem) => window.toast(&format!("The sharing of “{}” could not be read: {problem}", calendar.name)),
        },
    );
}

/// The web calendar's notice for a free plan, with its settings at Proton (where Proton offers the upgrade).
fn upgrade(window: &CalendarWindow, calendar: &CalendarInfo) {
    let dialog = adw::AlertDialog::new(Some(&format!("Share “{}”", calendar.name)), Some(UPGRADE_TO_SHARE));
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
        .title(format!("Share “{}”", calendar.name))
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

const ACCESS_CHOICES: [Access; 2] = [Access::SeeAll, Access::Edit];

fn people(shared: &Rc<Shared>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Share with Proton Users")
        .description(
            "Share your calendar with other Proton users. Enable collaboration by allowing them to add and edit events \
             in your calendar. You can modify the user permissions anytime.",
        )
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
            choice.update_property(&[gtk::accessible::Property::Label(&format!("Permissions of {}", person.email))]);
            let (shared, person) = (Rc::clone(shared), person.clone());
            choice.connect_selected_notify(move |choice| {
                let access = ACCESS_CHOICES[choice.selected() as usize];
                change_access(&shared, &person, access);
            });
            row.add_suffix(&choice);
        }
        let (label, words) = match person.standing {
            Standing::Member => ("Remove this member", "Member deleted"),
            Standing::Invited => ("Revoke this invitation", "Invitation revoked"),
            Standing::Declined => ("Delete", "Invitation deleted"),
        };
        let remove = gtk::Button::builder()
            .icon_name("user-trash-symbolic")
            .tooltip_text(label)
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        {
            let (shared, person) = (Rc::clone(shared), person.clone());
            remove.connect_clicked(move |_| stop_sharing(&shared, &person, words));
        }
        row.add_suffix(&remove);
        group.add(&row);
    }
    if !sharing.may_invite() {
        group.add(
            &adw::ActionRow::builder()
                .title(format!("You have reached the maximum of {} members per calendar", cera_core::calendar::MOST_PEOPLE))
                .build(),
        );
        return group;
    }
    let addresses = adw::EntryRow::builder().title("Add people (email addresses, separated by commas)").build();
    addresses.set_input_purpose(gtk::InputPurpose::Email);
    let permissions = adw::ComboRow::builder()
        .title("Permissions")
        .subtitle("You can change or remove permissions at any time.")
        .model(&gtk::StringList::new(&["View (see all event details)", "Edit (view, create or edit event details)"]))
        .build();
    let share = adw::ButtonRow::builder().title("Share").start_icon_name("emblem-shared-symbolic").build();
    {
        let (shared, addresses_row, permissions) = (Rc::clone(shared), addresses.clone(), permissions.clone());
        share.connect_activated(move |button| {
            let emails: Vec<String> = addresses_row.text().split([',', ';', ' ', '\n']).map(str::trim).filter(|email| !email.is_empty()).map(str::to_owned).collect();
            if emails.is_empty() {
                shared.refused("Enter an email address");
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
                        let words = if invited.len() == 1 { "Member added" } else { "Members added" };
                        shared.sharing.borrow_mut().people.extend(invited);
                        shared.done(words);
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
            shared.done(&format!("Permissions changed for {}", person.email));
        }
        Err(problem) => {
            shared.refused(&manage::said(&problem));
            fill(&shared);
        }
    });
}

fn stop_sharing(shared: &Rc<Shared>, person: &SharedWith, words: &'static str) {
    let (open, id, shared, person) = (Arc::clone(&shared.open), shared.calendar.id.clone(), Rc::clone(shared), person.clone());
    let gone = person.clone();
    tasks::run(async move { open.stop_sharing(&id, &gone).await }, move |stopped| match stopped {
        Ok(()) => {
            shared.sharing.borrow_mut().people.retain(|kept| kept.id != person.id);
            shared.done(words);
            fill(&shared);
        }
        Err(problem) => shared.refused(&manage::said(&problem)),
    });
}

const LINK_CHOICES: [LinkAccess; 2] = [LinkAccess::Limited, LinkAccess::Full];

/// The web calendar's words for what a link's holder sees (`ShareLinkSuccessModal`).
fn link_meaning(access: LinkAccess) -> &'static str {
    match access {
        LinkAccess::Limited => {
            "Anyone with this link can see whether you’re free or busy on your calendar. They can’t see event details, \
             such as title, location, or participants."
        }
        LinkAccess::Full => {
            "Anyone with this link can see all the event details of this calendar such as title, location or \
             participants. By sharing them, you accept to grant Proton access to this calendar's encrypted information."
        }
    }
}

fn links(shared: &Rc<Shared>) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("Share with Anyone")
        .description("Create a link to your calendar and share it with anyone outside Proton. Only you can add or remove events.")
        .build();
    let sharing = shared.sharing.borrow().clone();
    for link in &sharing.links {
        let access = match link.access {
            LinkAccess::Full => "Full view",
            LinkAccess::Limited => "Limited view",
        };
        let row = adw::ActionRow::builder().title(link.label.as_deref().unwrap_or("Unlabeled")).subtitle(access).build();
        let copy = gtk::Button::builder()
            .icon_name("edit-copy-symbolic")
            .tooltip_text("Copy Link")
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .sensitive(!link.link.is_empty())
            .build();
        {
            let (shared, address) = (Rc::clone(shared), link.link.clone());
            copy.connect_clicked(move |_| {
                shared.window.window().clipboard().set_text(&address);
                shared.done("Link copied to clipboard");
            });
        }
        let label = gtk::Button::builder()
            .icon_name("document-edit-symbolic")
            .tooltip_text(if link.label.is_some() { "Edit Label…" } else { "Add Label…" })
            .valign(gtk::Align::Center)
            .css_classes(["flat"])
            .build();
        {
            let (shared, link) = (Rc::clone(shared), link.clone());
            label.connect_clicked(move |_| relabel(&shared, &link));
        }
        let delete =
            gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Delete Link…").valign(gtk::Align::Center).css_classes(["flat"]).build();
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
                .title(format!("You can create up to {} links per calendar", cera_core::calendar::MOST_LINKS))
                .build(),
        );
        return group;
    }
    let names: Vec<&str> = LINK_CHOICES.iter().map(|access| access.words()).collect();
    let access = adw::ComboRow::builder().title("Access").model(&gtk::StringList::new(&names)).subtitle(link_meaning(LinkAccess::Limited)).build();
    access.connect_selected_notify(|row| row.set_subtitle(link_meaning(LINK_CHOICES[row.selected() as usize])));
    let label = adw::EntryRow::builder().title("Link label (optional): only you can see the label").build();
    let create = adw::ButtonRow::builder().title("Create Link").start_icon_name("insert-link-symbolic").build();
    {
        let (shared, access, label_row) = (Rc::clone(shared), access.clone(), label.clone());
        create.connect_activated(move |button| {
            let chosen = LINK_CHOICES[access.selected() as usize];
            let words = label_row.text().to_string();
            button.set_sensitive(false);
            let (open, id, shared, button) = (Arc::clone(&shared.open), shared.calendar.id.clone(), Rc::clone(&shared), button.clone());
            tasks::run(async move { open.make_link(&id, chosen, &words).await }, move |made| {
                button.set_sensitive(true);
                match made {
                    Ok(link) => {
                        shared.window.window().clipboard().set_text(&link.link);
                        shared.sharing.borrow_mut().links.push(link);
                        shared.done("Link created and copied to the clipboard");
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
    let dialog = adw::AlertDialog::new(Some(if had.is_some() { "Edit Label" } else { "Add Label" }), Some("Only you can see the label."));
    let entry = gtk::Entry::builder().placeholder_text("Add label").activates_default(true).build();
    entry.set_text(had.as_deref().unwrap_or_default());
    dialog.set_extra_child(Some(&entry));
    dialog.add_responses(&[("cancel", "_Cancel"), ("save", "_Save")]);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");
    let (shared_, link_id) = (Rc::clone(shared), link.id.clone());
    dialog.connect_response(Some("save"), move |_, _| {
        let words = entry.text().trim_end().to_owned();
        let said = match (&had, words.is_empty()) {
            (None, true) => return,
            (None, false) => "Label added",
            (Some(_), true) => "Label deleted",
            (Some(_), false) => "Label edited",
        };
        let (open, id, shared, link_id, words) = (Arc::clone(&shared_.open), shared_.calendar.id.clone(), Rc::clone(&shared_), link_id.clone(), words);
        let label = words.clone();
        tasks::run(async move { open.relabel_link(&id, &link_id, &words).await.map(|()| link_id) }, move |changed| match changed {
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
    let dialog = adw::AlertDialog::new(
        Some("Delete link?"),
        Some(
            "Anyone with this link won't be able to sync or get future updates for your calendar. If you want to give \
             them access again, you will have to create a new link.",
        ),
    );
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
                shared.done("Link deleted");
                fill(&shared);
            }
            Err(problem) => shared.refused(&manage::said(&problem)),
        });
    });
    dialog.present(Some(shared.window.window()));
}
