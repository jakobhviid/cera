//! The card (DESIGN.md, "The Contacts window"): the picture, the name with its job title and organisation, the
//! actions, then the fields (Email, Phone, Address, Work, Birthday, Other), each row with Copy and its own action (an
//! address: New Message; a website: Open), the groups the contact is in with the control to join one or leave one, and
//! the form that Edit and New Contact turn it into (`form.rs`). It is drawn from
//! what the core read of the card (`cera_core::contacts::ContactCard`), and is drawn again, block by block, only where it changed.

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::contacts::{AddressEncryption, Birthday, ContactCard, ContactEncryption, ContactGroupRow, ContactPicture, EncryptionChange, Entry, PostalAddress, Scheme};
use gtk::gdk;

/// What a row's buttons do with the address or number they hold.
pub struct Actions {
    pub copy: Rc<dyn Fn(&str)>,
    pub write_to: Rc<dyn Fn(&str)>,
    /// Puts the contact in the group (its ID) or takes it out (false).
    pub set_group: SetGroup,
    /// Changes an address's encryption (Encrypt emails, Sign emails, PGP scheme, a key removed).
    pub encryption: ChangeEncryption,
    /// Import Key… for an address: the file chooser, then the key pinned.
    pub import_key: Rc<dyn Fn(&str)>,
    /// Reads the card again from Proton, for a card that could not be fetched (the notice's Try Again).
    pub try_again: Rc<dyn Fn()>,
}

/// What a card lacks, in a line at its top (DESIGN.md, "The Contacts window": a card that is not whole says why).
pub struct Notice {
    pub line: String,
    /// Reading again may give the rest: Try Again is offered.
    pub retry: bool,
}

/// Joins the group (its ID) or leaves it (false).
pub type SetGroup = Rc<dyn Fn(&str, bool)>;
/// An address's encryption changed: the address, and the change.
pub type ChangeEncryption = Rc<dyn Fn(&str, EncryptionChange)>;

/// What the card shows beside its own fields, all from the store: the groups of the contact's account and which of
/// them the contact is in, and the contact's encryption.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Extras {
    /// The plan allows joining and leaving groups (Proton's web app: a paid Mail plan).
    pub paid: bool,
    pub all: Vec<ContactGroupRow>,
    /// The IDs of the groups any of the contact's addresses is in.
    pub joined: Vec<String>,
    /// Each address's keys and preferences, and whether the card is signed; none while the store lacks the whole card.
    pub encryption: Option<ContactEncryption>,
}

/// The card's page: an empty state, or one card.
pub struct Card {
    stack: gtk::Stack,
    body: gtk::Box,
    status: adw::StatusPage,
    scrolled: gtk::ScrolledWindow,
    /// The form's page, which holds whatever form it is given.
    editing: gtk::ScrolledWindow,
    many: adw::StatusPage,
    /// A contact deleted elsewhere while it was shown.
    gone: adw::StatusPage,
    /// What the card page shows now, so a card drawn again changes only what changed.
    drawn: RefCell<Drawn>,
    /// The addresses whose encryption row is open, kept open when the section is drawn again after a change.
    opened: Rc<RefCell<HashSet<String>>>,
}

impl Card {
    pub fn new() -> Self {
        let status = crate::states::page("avatar-default-symbolic", "No Contact Selected", None);
        let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).margin_top(24).margin_bottom(24).build();
        let clamp = adw::Clamp::builder().maximum_size(520).tightening_threshold(400).margin_start(12).margin_end(12).child(&body).build();
        // The card is an area of the window (`areas`): focused, it carries the ring and its arrows scroll it.
        let scrolled = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).focusable(true).css_classes(["cera-focus-ring"]).child(&clamp).build();
        let stack = gtk::Stack::new();
        stack.add_named(&status, Some("none"));
        stack.add_named(&scrolled, Some("card"));
        // Tab is the form's own while it shows (`areas`).
        let editing = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).css_classes([crate::areas::KEEPS_TAB]).build();
        stack.add_named(&editing, Some("edit"));
        let many = crate::states::page("system-users-symbolic", "", None);
        stack.add_named(&many, Some("many"));
        let gone = crate::states::page("user-trash-symbolic", "", None);
        stack.add_named(&gone, Some("gone"));
        Self { stack, body, status, scrolled, editing, many, gone, drawn: RefCell::default(), opened: Rc::default() }
    }

    /// The form, in place of the card.
    pub fn show_form(&self, form: &gtk::Box) {
        if form.parent().is_none() {
            let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).margin_top(24).margin_bottom(24).build();
            body.append(form);
            let clamp = adw::Clamp::builder().maximum_size(520).tightening_threshold(400).margin_start(12).margin_end(12).child(&body).build();
            self.editing.set_child(Some(&clamp));
        }
        self.stack.set_visible_child_name("edit");
        self.editing.vadjustment().set_value(0.0);
    }

    /// Several contacts selected: what can be done to them.
    pub fn show_many(&self, count: usize) {
        self.many.set_title(&format!("{count} Contacts Selected"));
        self.many.set_description(Some("Merge makes them one contact; Delete removes them from Proton."));
        let buttons = adw::WrapBox::builder().child_spacing(8).line_spacing(8).align(0.5).build();
        for (label, action, class) in [
            ("Add to Group…", "win.add-to-group", None),
            ("Merge…", "win.merge-contacts", None),
            ("Export…", "win.export-contacts", None),
            ("Delete…", "win.delete-contacts", Some("destructive-action")),
        ] {
            let button = gtk::Button::builder().label(label).action_name(action).css_classes(["pill"]).build();
            if let Some(class) = class {
                button.add_css_class(class);
            }
            buttons.append(&button);
        }
        self.many.set_child(Some(&buttons));
        self.stack.set_visible_child_name("many");
        self.drawn.borrow_mut().key = None;
    }

    /// The contact shown was deleted elsewhere (on another device, or on the web): says so in words, with the way back
    /// to the list.
    pub fn show_gone(&self, name: &str, back: Rc<dyn Fn()>) {
        self.gone.set_title(&format!("“{name}” Was Deleted"));
        self.gone.set_description(Some("It was deleted on another device or on the web, so there is nothing more to show."));
        let button = gtk::Button::builder().label("Back to Contacts").css_classes(["pill", "suggested-action"]).halign(gtk::Align::Center).build();
        button.connect_clicked(move |_| back());
        self.gone.set_child(Some(&button));
        self.stack.set_visible_child_name("gone");
        self.drawn.borrow_mut().key = None;
    }

    /// Whether the card page shows the deleted contact's page, for a test.
    #[cfg(test)]
    pub fn shows_gone(&self) -> bool {
        self.stack.visible_child_name().as_deref() == Some("gone")
    }

    /// Draws the block `id` anew at the next show, for a switch the person flipped that Proton did not take.
    pub fn forget(&self, id: &str) {
        for block in self.drawn.borrow_mut().blocks.iter_mut().filter(|block| block.id == id) {
            block.sig.clear();
        }
    }

    pub fn widget(&self) -> &gtk::Stack {
        &self.stack
    }

    /// The keyboard's focus into the card shown, whose arrows then scroll it; false while there is none (no contact
    /// selected, several, a form).
    pub fn enter(&self) -> bool {
        self.stack.visible_child_name().as_deref() == Some("card") && self.scrolled.grab_focus()
    }

    /// Nothing selected: `description` says what the list holds ("12 contacts").
    pub fn show_none(&self, description: &str) {
        self.status.set_description(Some(description));
        self.stack.set_visible_child_name("none");
        self.drawn.borrow_mut().key = None;
    }

    /// The card of `entry` as the core read it (`card` is none while it is being read, which draws the name alone),
    /// with the picture the store keeps for it (`CardRead::picture`: the card's own, or the one it names on the web as
    /// the contacts' fill fetched it) and the groups its addresses are in.
    ///
    /// The card is made of blocks (the head, the actions, each kind of field, the groups, the notes), each kept while
    /// what it shows is the same: drawing a card again after a change touches only the blocks that changed, so the
    /// scroll, the focus in the actions, a popover open and a selection in the notes stay. The view goes back to the
    /// top only for another contact than the one drawn.
    pub fn show(&self, entry: &Entry, card: Option<&ContactCard>, picture: Option<&[u8]>, notice: Option<&Notice>, groups: &Extras, actions: &Actions) {
        self.stack.set_visible_child_name("card");
        let key = entry.key();
        let name = card.map(|card| card.name.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| entry.title(cera_core::contacts::Style::FirstLast));
        if self.drawn.borrow().key.as_deref() != Some(key.as_str()) {
            self.opened.borrow_mut().clear();
        }
        let mut old = std::mem::take(&mut self.drawn.borrow_mut().blocks);
        let mut next: Vec<Block> = Vec::new();
        // A block of `id` showing `sig`: the one drawn already, else made by `make` (none: nothing to show).
        let mut block = |id: &'static str, sig: String, make: &dyn Fn() -> Option<gtk::Widget>| {
            match old.iter().position(|kept| kept.id == id && kept.sig == sig) {
                Some(at) => next.push(old.remove(at)),
                None => next.extend(make().map(|widget| Block { id, sig, widget })),
            }
        };

        // What the card lacks and why comes first, above the name.
        if let Some(notice) = notice {
            block("notice", format!("{}\n{}", notice.line, notice.retry), &|| {
                let notice_box = gtk::Box::builder()
                    .orientation(gtk::Orientation::Vertical)
                    .spacing(8)
                    .css_classes(["card"])
                    .build();
                let margins = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(10).margin_bottom(10).margin_start(12).margin_end(12).build();
                margins.append(&gtk::Label::builder().label(&notice.line).wrap(true).xalign(0.0).selectable(true).build());
                if notice.retry {
                    let retry = gtk::Button::builder().label("Try Again").halign(gtk::Align::Start).build();
                    let again = Rc::clone(&actions.try_again);
                    retry.connect_clicked(move |_| again());
                    margins.append(&retry);
                }
                notice_box.append(&margins);
                Some(notice_box.upcast())
            });
        }

        // Under the name: the job title and the organisation ("Associate Professor, University of Southern Denmark").
        let work = card.map(|card| {
            [card.titles.first().map(String::as_str), card.organizations.first().map(|organization| organization.name.as_str())]
                .into_iter()
                .flatten()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(", ")
        });
        let organization = work.filter(|work| !work.is_empty());
        block("head", format!("{name}\n{organization:?}\n{:?}\n{}", entry.whose, picture_sig(picture)), &|| {
            let head = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).build();
            let avatar = adw::Avatar::builder().size(96).text(cera_core::initials::avatar_name(&name)).show_initials(true).halign(gtk::Align::Center).build();
            if let Some(texture) = picture.and_then(crate::pictures::texture_of) {
                avatar.set_custom_image(Some(&texture));
            }
            head.append(&avatar);
            let titles = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
            titles.append(&gtk::Label::builder().label(&name).css_classes(["title-1"]).wrap(true).justify(gtk::Justification::Center).selectable(true).build());
            if let Some(organization) = &organization {
                titles.append(&gtk::Label::builder().label(organization).css_classes(["dimmed"]).wrap(true).justify(gtk::Justification::Center).build());
            }
            if let Some(whose) = &entry.whose {
                titles.append(&gtk::Label::builder().label(whose).css_classes(["caption", "dimmed"]).build());
            }
            head.append(&titles);
            Some(head.upcast())
        });

        // The card's own actions, which are the window's (`win.…`, the commands' places beside Go To).
        block("actions", String::new(), &|| {
            let buttons = adw::WrapBox::builder().child_spacing(8).line_spacing(8).align(0.5).justify_last_line(false).build();
            for (action, label, icon, suggested) in [
                // A person's actions in the one list's order and titles (`cera_core::one_list::person_actions`).
                ("win.show-mail-with", "Show Mail", "mail-unread-symbolic", false),
                ("win.new-message-to", "New Message", "mail-message-new-symbolic", true),
                ("win.new-event-with", "New Event With…", "x-office-calendar-symbolic", false),
                ("win.copy-address", "Copy Address", "edit-copy-symbolic", false),
            ] {
                let content = adw::ButtonContent::builder().icon_name(icon).label(label).build();
                let button = gtk::Button::builder().child(&content).action_name(action).css_classes(if suggested { vec!["pill", "suggested-action"] } else { vec!["pill"] }).build();
                buttons.append(&button);
            }
            Some(buttons.upcast())
        });

        // Read in a moment: the addresses the list knows are shown meanwhile.
        let emails = card.map_or(&entry.emails, |card| &card.emails);
        block("Email", format!("{emails:?}"), &|| group("Email", emails.iter().map(|address| address_row(address, actions)).collect()));
        if let Some(card) = card {
            block("Phone", format!("{:?}", card.phones), &|| group("Phone", card.phones.iter().map(|number| copy_row(number, "Phone", actions)).collect()));
            let postal: Vec<&PostalAddress> = card.addresses.iter().filter(|address| !address.is_empty()).collect();
            block("Address", format!("{postal:?}"), &|| group("Address", postal.iter().map(|address| copy_row(&address.line(), "Address", actions)).collect()));
            block("Work", format!("{:?}{:?}{:?}", card.titles, card.roles, card.organizations), &|| group("Work", work_rows(card, actions)));
            block("Birthday", format!("{:?}", card.birthday), &|| card.birthday.as_ref().and_then(|birthday| group("Birthday", vec![plain_row(&birthday_text(birthday), "Birthday")])));
            let other = format!(
                "{:?}{:?}{:?}{:?}{:?}{:?}{:?}{:?}",
                card.nicknames, card.websites, card.anniversary, card.gender, card.languages, card.time_zones, card.logos, card.members
            );
            block("Other", other, &|| group("Other", other_rows(card, actions)));
            if !card.emails.is_empty() {
                block("Groups", format!("{groups:?}"), &|| groups_section(groups, actions));
            }
            block("Notes", format!("{:?}", card.notes), &|| {
                if card.notes.is_empty() {
                    return None;
                }
                let notes = gtk::Label::builder().label(card.notes.join("\n\n")).wrap(true).xalign(0.0).selectable(true).margin_top(8).margin_bottom(8).margin_start(12).margin_end(12).build();
                let frame = gtk::Box::builder().css_classes(["card"]).build();
                frame.append(&notes);
                let section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).build();
                section.append(&heading("Notes"));
                section.append(&frame);
                Some(section.upcast())
            });
        }

        // Cera's sections: each address's encryption, then "Signed" at the foot for a card that verified.
        if let Some(encryption) = card.and(groups.encryption.as_ref()) {
            block("Encryption", format!("{:?}", encryption.addresses), &|| encryption_section(&encryption.addresses, actions, &self.opened));
            block("Signed", encryption.signed.to_string(), &|| {
                encryption.signed.then(|| {
                    let signed = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).css_classes(["dimmed"]).build();
                    signed.append(&gtk::Image::from_icon_name("emblem-ok-symbolic"));
                    signed.append(&gtk::Label::builder().label("Signed").css_classes(["caption"]).build());
                    signed.set_tooltip_text(Some("This contact's details were signed with your key and have not been changed since."));
                    signed.upcast()
                })
            });
        }

        // What is no longer drawn goes, and what is new is put in after the block before it.
        for gone in old {
            self.body.remove(&gone.widget);
        }
        let mut before: Option<gtk::Widget> = None;
        for block in &next {
            if block.widget.parent().is_none() {
                self.body.insert_child_after(&block.widget, before.as_ref());
            }
            before = Some(block.widget.clone());
        }
        let mut drawn = self.drawn.borrow_mut();
        drawn.blocks = next;
        if drawn.key.as_deref() != Some(key.as_str()) {
            drawn.key = Some(key);
            self.scrolled.vadjustment().set_value(0.0);
        }
    }
}

/// A piece of the card drawn, and what it was drawn from.
struct Block {
    id: &'static str,
    sig: String,
    widget: gtk::Widget,
}

/// What is drawn on the card page: the contact's key, and the blocks.
#[derive(Default)]
struct Drawn {
    key: Option<String>,
    blocks: Vec<Block>,
}

/// What stands for a picture in a block's signature: a hash of its bytes.
fn picture_sig(picture: Option<&[u8]>) -> String {
    use std::hash::{Hash as _, Hasher as _};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    picture.hash(&mut hasher);
    format!("{:x}", hasher.finish())
}

/// The groups the contact is in, each with Remove from Group, and Add to Group; on a plan with no contact groups
/// the controls are dimmed with the reason beside them.
fn groups_section(view: &Extras, actions: &Actions) -> Option<gtk::Widget> {
    let joined: Vec<&ContactGroupRow> = view.joined.iter().filter_map(|id| view.all.iter().find(|group| group.id == *id)).collect();
    let others: Vec<&ContactGroupRow> = view.all.iter().filter(|group| !view.joined.contains(&group.id)).collect();
    if joined.is_empty() && view.paid && view.all.is_empty() {
        return None;
    }
    let section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).build();
    section.append(&heading("Groups"));
    if !joined.is_empty() {
        let leaving: Rc<dyn Fn(&str)> = {
            let set = Rc::clone(&actions.set_group);
            Rc::new(move |id| set(id, false))
        };
        let rows = joined
            .iter()
            .map(|group| {
                let row = plain_row(&group.name, "Group");
                let leave = button("list-remove-symbolic", "Remove from Group", &group.id, Rc::clone(&leaving));
                leave.set_sensitive(view.paid);
                row.add_suffix(&leave);
                row
            })
            .collect();
        section.append(&group("Groups", rows)?);
    }
    let menu = gtk::MenuButton::builder().label("Add to Group").halign(gtk::Align::Start).css_classes(["pill"]).build();
    let reason = if !view.paid {
        Some("Contact groups need a paid Proton plan")
    } else if others.is_empty() {
        Some("In every group of this account")
    } else {
        None
    };
    if reason.is_none() {
        let list = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        let popover = gtk::Popover::builder().child(&list).build();
        for group in &others {
            let join = gtk::Button::builder().label(&group.name).css_classes(["flat"]).build();
            let (set, id, popover) = (Rc::clone(&actions.set_group), group.id.clone(), popover.clone());
            join.connect_clicked(move |_| {
                popover.popdown();
                set(&id, true);
            });
            list.append(&join);
        }
        menu.set_popover(Some(&popover));
    } else {
        menu.set_sensitive(false);
    }
    section.append(&menu);
    if let Some(reason) = reason {
        section.append(&gtk::Label::builder().label(reason).xalign(0.0).wrap(true).css_classes(["caption", "dimmed"]).build());
    }
    Some(section.upcast())
}

/// The card's Encryption section: each address as a row that opens to its keys and Proton's settings for it, in the web
/// app's words, and Import Key… (also by dropping an `.asc` on the row).
fn encryption_section(addresses: &[AddressEncryption], actions: &Actions, opened: &Rc<RefCell<HashSet<String>>>) -> Option<gtk::Widget> {
    if addresses.is_empty() {
        return None;
    }
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    list.update_property(&[gtk::accessible::Property::Label("Encryption")]);
    for address in addresses {
        list.append(&address_encryption(address, actions, opened));
    }
    let section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).build();
    section.append(&heading("Encryption"));
    section.append(&list);
    Some(section.upcast())
}

fn address_encryption(address: &AddressEncryption, actions: &Actions, opened: &Rc<RefCell<HashSet<String>>>) -> adw::ExpanderRow {
    let row = adw::ExpanderRow::builder()
        .title(glib_escape(&address.email))
        .subtitle(glib_escape(&address.summary()))
        .expanded(opened.borrow().contains(&address.email))
        .build();
    let (kept, email) = (Rc::clone(opened), address.email.clone());
    row.connect_expanded_notify(move |row| {
        if row.is_expanded() {
            kept.borrow_mut().insert(email.clone());
        } else {
            kept.borrow_mut().remove(&email);
        }
    });
    let secure = address.proton || (address.keys.iter().any(|key| key.can_encrypt) && address.encrypt != Some(false));
    let icon = if secure { "channel-secure-symbolic" } else { "channel-insecure-symbolic" };
    row.add_prefix(&gtk::Image::from_icon_name(icon));
    let email = address.email.clone();
    let change = |change: EncryptionChange| {
        let (run, email) = (Rc::clone(&actions.encryption), email.clone());
        move || run(&email, change.clone())
    };
    for key in &address.keys {
        let line = adw::ActionRow::builder().title("Public key").subtitle(glib_escape(&key.fingerprint)).subtitle_selectable(true).css_classes(["property"]).build();
        if let Some(why) = key.why_not {
            line.add_suffix(&gtk::Label::builder().label(why).css_classes(["caption", "warning"]).build());
        }
        let remove = gtk::Button::builder().icon_name("user-trash-symbolic").tooltip_text("Remove Key").valign(gtk::Align::Center).css_classes(["flat"]).build();
        remove.update_property(&[gtk::accessible::Property::Label("Remove Key")]);
        let run = change(EncryptionChange::RemoveKey(key.fingerprint.clone()));
        remove.connect_clicked(move |_| run());
        line.add_suffix(&remove);
        row.add_row(&line);
    }
    if !address.proton {
        if !address.keys.is_empty() {
            let encrypt = adw::SwitchRow::builder().title("Encrypt emails").active(address.encrypt != Some(false)).build();
            let (on, off) = (change(EncryptionChange::Encrypt(true)), change(EncryptionChange::Encrypt(false)));
            encrypt.connect_active_notify(move |switch| if switch.is_active() { on() } else { off() });
            row.add_row(&encrypt);
        }
        let encrypted = !address.keys.is_empty() && address.encrypt != Some(false);
        let sign = adw::SwitchRow::builder()
            .title("Sign emails")
            .subtitle(if encrypted { "Emails are automatically signed" } else { "" })
            .active(encrypted || address.sign == Some(true))
            .sensitive(!encrypted)
            .build();
        let (on, off) = (change(EncryptionChange::Sign(true)), change(EncryptionChange::Sign(false)));
        sign.connect_active_notify(move |switch| if switch.is_active() { on() } else { off() });
        row.add_row(&sign);
        if encrypted || address.sign == Some(true) {
            let scheme = adw::ComboRow::builder()
                .title("PGP scheme")
                .model(&gtk::StringList::new(&["PGP/MIME", "PGP/Inline"]))
                .selected(u32::from(address.scheme == Some(Scheme::Inline)))
                .build();
            let (mime, inline) = (change(EncryptionChange::Scheme(Scheme::Mime)), change(EncryptionChange::Scheme(Scheme::Inline)));
            scheme.connect_selected_notify(move |combo| if combo.selected() == 1 { inline() } else { mime() });
            row.add_row(&scheme);
        }
    }
    let import = adw::ButtonRow::builder().title("Import Key…").start_icon_name("document-open-symbolic").build();
    let (run, email_for) = (Rc::clone(&actions.import_key), email.clone());
    import.connect_activated(move |_| run(&email_for));
    row.add_row(&import);
    // An `.asc` dropped on the address pins it, as Import Key… does.
    let target = gtk::DropTarget::new(gdk::FileList::static_type(), gdk::DragAction::COPY);
    let (run, email_for) = (Rc::clone(&actions.encryption), email);
    target.connect_drop(move |_, value, _, _| {
        let Ok(files) = value.get::<gdk::FileList>() else { return false };
        let Some(file) = files.files().into_iter().find(|file| file.basename().is_some_and(|name| {
            let name = name.to_string_lossy().to_ascii_lowercase();
            name.ends_with(".asc") || name.ends_with(".gpg") || name.ends_with(".pgp") || name.ends_with(".key")
        })) else {
            return false;
        };
        let size = file.query_info("standard::size", gtk::gio::FileQueryInfoFlags::NONE, gtk::gio::Cancellable::NONE).map(|info| info.size()).unwrap_or(0);
        if usize::try_from(size).unwrap_or(usize::MAX) > cera_core::contacts::MAX_KEY_FILE {
            return false;
        }
        match file.load_contents(gtk::gio::Cancellable::NONE) {
            Ok((bytes, _)) => {
                run(&email_for, EncryptionChange::PinKey(bytes.to_vec()));
                true
            }
            Err(_) => false,
        }
    });
    row.add_controller(target);
    row
}

/// The Work section's rows: each job title, role, and organisation with its department, in GNOME Contacts' words.
fn work_rows(card: &ContactCard, actions: &Actions) -> Vec<adw::ActionRow> {
    let mut rows: Vec<adw::ActionRow> = Vec::new();
    rows.extend(card.titles.iter().map(|title| copy_row(title, "Job Title", actions)));
    rows.extend(card.roles.iter().map(|role| copy_row(role, "Role", actions)));
    for organization in &card.organizations {
        if !organization.name.is_empty() {
            rows.push(copy_row(&organization.name, "Organisation", actions));
        }
        if !organization.department.is_empty() {
            rows.push(copy_row(&organization.department, "Department", actions));
        }
    }
    rows
}

/// The Other section's rows, in the form's order (Nickname, Website, Anniversary, Gender, Language, Time Zone), then
/// what is shown and never edited: a logo (one on the web by its address alone, never loaded) and a group's members.
fn other_rows(card: &ContactCard, actions: &Actions) -> Vec<adw::ActionRow> {
    let mut rows: Vec<adw::ActionRow> = Vec::new();
    rows.extend(card.nicknames.iter().map(|nickname| copy_row(nickname, "Nickname", actions)));
    rows.extend(card.websites.iter().map(|website| website_row(website, actions)));
    rows.extend(card.anniversary.iter().map(|anniversary| plain_row(&birthday_text(anniversary), "Anniversary")));
    rows.extend(card.gender.iter().map(|gender| plain_row(gender, "Gender")));
    rows.extend(card.languages.iter().map(|language| copy_row(language, "Language", actions)));
    rows.extend(card.time_zones.iter().map(|zone| copy_row(zone, "Time Zone", actions)));
    for logo in &card.logos {
        rows.push(match logo {
            ContactPicture::Data { data, .. } => {
                let row = adw::ActionRow::builder().title("Logo").css_classes(["property"]).build();
                if let Some(texture) = crate::pictures::texture_of(data) {
                    let picture = gtk::Picture::builder().paintable(&texture).content_fit(gtk::ContentFit::Contain).height_request(48).width_request(96).build();
                    picture.update_property(&[gtk::accessible::Property::Label("Logo")]);
                    row.add_suffix(&picture);
                }
                row
            }
            ContactPicture::Remote(url) => copy_row(url, "Logo", actions),
        });
    }
    rows.extend(card.members.iter().map(|member| copy_row(member, "Member", actions)));
    rows
}

/// A website: Copy, and Open in the browser for one on the web (`www.example.com` too, as Proton's web app opens it).
fn website_row(website: &str, actions: &Actions) -> adw::ActionRow {
    let row = copy_row(website, "Website", actions);
    if let Some(link) = web_link(website) {
        let open = gtk::Button::builder().icon_name("adw-external-link-symbolic").tooltip_text("Open Website").valign(gtk::Align::Center).css_classes(["flat"]).build();
        open.update_property(&[gtk::accessible::Property::Label("Open Website")]);
        open.connect_clicked(move |button| {
            let window = button.root().and_downcast::<gtk::Window>();
            gtk::UriLauncher::new(&link).launch(window.as_ref(), gtk::gio::Cancellable::NONE, |_| {});
        });
        row.add_suffix(&open);
    }
    row
}

/// The link a website opens: one with `http` or `https`, or one starting `www.` given `https`; none for anything else
/// (a `file:` or `javascript:` address is never opened from a card).
fn web_link(website: &str) -> Option<String> {
    let website = website.trim();
    let lower = website.to_ascii_lowercase();
    if lower.starts_with("https://") || lower.starts_with("http://") {
        return Some(website.to_owned());
    }
    (lower.starts_with("www.") && !website.contains(char::is_whitespace)).then(|| format!("https://{website}"))
}

fn heading(title: &str) -> gtk::Label {
    gtk::Label::builder().label(title).xalign(0.0).css_classes(["heading"]).build()
}

/// A list of rows under `title`, or nothing when there are none.
fn group(title: &str, rows: Vec<adw::ActionRow>) -> Option<gtk::Widget> {
    if rows.is_empty() {
        return None;
    }
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    list.update_property(&[gtk::accessible::Property::Label(title)]);
    for row in rows {
        list.append(&row);
    }
    Some(list.upcast())
}


fn plain_row(text: &str, kind: &str) -> adw::ActionRow {
    // The "property" look puts the value (the subtitle) large under its kind.
    adw::ActionRow::builder().title(kind).subtitle(glib_escape(text)).subtitle_selectable(true).css_classes(["property"]).build()
}

/// A row with a Copy button.
fn copy_row(text: &str, kind: &str, actions: &Actions) -> adw::ActionRow {
    let row = plain_row(text, kind);
    row.add_suffix(&button("edit-copy-symbolic", "Copy", text, Rc::clone(&actions.copy)));
    row
}

/// An address: Copy and New Message to it.
fn address_row(address: &str, actions: &Actions) -> adw::ActionRow {
    let row = plain_row(address, "Email");
    row.add_suffix(&button("edit-copy-symbolic", "Copy Address", address, Rc::clone(&actions.copy)));
    row.add_suffix(&button("mail-message-new-symbolic", "New Message", address, Rc::clone(&actions.write_to)));
    row
}

fn button(icon: &str, tooltip: &str, text: &str, run: Rc<dyn Fn(&str)>) -> gtk::Button {
    let button = gtk::Button::builder().icon_name(icon).tooltip_text(tooltip).valign(gtk::Align::Center).css_classes(["flat"]).build();
    button.update_property(&[gtk::accessible::Property::Label(tooltip)]);
    let text = text.to_owned();
    button.connect_clicked(move |_| run(&text));
    button
}

/// A row's title is markup in libadwaita: text from a card never is.
fn glib_escape(text: &str) -> String {
    gtk::glib::markup_escape_text(text).to_string()
}

const MONTHS: [&str; 12] =
    ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// A birthday as words: "10 December 1815", or "10 December" when the year is not known.
fn birthday_text(birthday: &Birthday) -> String {
    match birthday {
        Birthday::Date { year, month, day } => {
            let month = MONTHS.get(usize::from(month.saturating_sub(1))).copied().unwrap_or("");
            match year {
                Some(year) => format!("{day} {month} {year}"),
                None => format!("{day} {month}"),
            }
        }
        Birthday::Text(text) => text.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_birthday_reads_as_words_with_or_without_its_year() {
        assert_eq!(birthday_text(&Birthday::Date { year: Some(1815), month: 12, day: 10 }), "10 December 1815");
        assert_eq!(birthday_text(&Birthday::Date { year: None, month: 1, day: 2 }), "2 January");
        assert_eq!(birthday_text(&Birthday::Text("circa 1900".to_owned())), "circa 1900");
    }

    fn actions() -> Actions {
        Actions {
            copy: Rc::new(|_| {}),
            write_to: Rc::new(|_| {}),
            set_group: Rc::new(|_, _| {}),
            encryption: Rc::new(|_, _| {}),
            import_key: Rc::new(|_| {}),
            try_again: Rc::new(|| {}),
        }
    }

    fn children(card: &Card) -> Vec<gtk::Widget> {
        std::iter::successors(card.body.first_child(), |child| child.next_sibling()).collect()
    }

    /// A card drawn again after a change touches only the blocks that changed: the actions (and the focus on them),
    /// the other fields and the scroll stay, and another contact's card starts at the top.
    #[test]
    fn a_card_drawn_again_changes_only_what_changed() {
        crate::gtk_test::run("a_card_drawn_again_changes_only_what_changed", || {
            let card = Card::new();
            let entry = |id: u64| Entry { user_id: "u".to_owned(), id, name: "Anna".to_owned(), emails: vec!["anna@example.com".to_owned()], whose: None };
            let read = ContactCard {
                id: 1,
                name: "Anna".to_owned(),
                emails: vec!["anna@example.com".to_owned()],
                phones: vec!["+45 1234".to_owned()],
                organizations: vec![cera_core::contacts::Organization::named("Analytical Engines")],
            notes: vec!["Met at the lab".to_owned()],
                ..ContactCard::default()
            };
            let groups = Extras::default();
            // Read: the name and addresses first.
            card.show(&entry(1), None, None, None, &groups, &actions());
            let placeholder = children(&card);
            card.show(&entry(1), Some(&read), None, None, &groups, &actions());
            let drawn = children(&card);
            assert_eq!(drawn.len(), 7, "head, actions, email, phone, work, groups, notes");
            assert!(drawn[1] == placeholder[1] && drawn[2] == placeholder[2], "the actions and the addresses were kept");
            assert!(drawn[0] != placeholder[0], "the head is drawn again for the full card");

            let adjustment = card.scrolled.vadjustment();
            adjustment.set_upper(1000.0);
            adjustment.set_page_size(100.0);
            adjustment.set_value(80.0);
            let again = ContactCard { phones: vec!["+45 9999".to_owned()], ..read.clone() };
            card.show(&entry(1), Some(&again), None, None, &groups, &actions());
            let changed = children(&card);
            assert_eq!(changed.len(), 7);
            assert!(changed[0] == drawn[0] && changed[1] == drawn[1] && changed[2] == drawn[2] && changed[4..] == drawn[4..], "the rest stays");
            assert!(changed[3] != drawn[3], "the phone changed");
            assert_eq!(adjustment.value(), 80.0, "the view stays");

            card.show(&entry(1), Some(&again), None, None, &groups, &actions());
            assert_eq!(children(&card), changed, "an unchanged card touches nothing");
            card.show(&entry(2), Some(&again), None, None, &groups, &actions());
            assert_eq!(adjustment.value(), 0.0, "another contact starts at the top");
        });
    }

    /// What a card lacks is a line at its top, with Try Again only when asking again may help, and it goes when the
    /// card is whole.
    #[test]
    fn a_card_that_lacks_something_says_so_at_its_top() {
        crate::gtk_test::run("a_card_that_lacks_something_says_so_at_its_top", || {
            let card = Card::new();
            let entry = Entry { user_id: "u".to_owned(), id: 1, name: "Anna".to_owned(), emails: vec!["anna@example.com".to_owned()], whose: None };
            let groups = Extras::default();
            let notice = Notice { line: "This contact's details could not be fetched: Proton could not be reached.".to_owned(), retry: true };
            card.show(&entry, None, None, Some(&notice), &groups, &actions());
            let first = card.body.first_child().expect("a first block");
            assert!(first.has_css_class("card"), "the notice is the first block");
            let label = |widget: &gtk::Widget| -> Vec<String> {
                let mut found = Vec::new();
                let mut stack = vec![widget.clone()];
                while let Some(next) = stack.pop() {
                    if let Some(label) = next.downcast_ref::<gtk::Label>() {
                        found.push(label.label().to_string());
                    }
                    if let Some(button) = next.downcast_ref::<gtk::Button>() {
                        found.push(button.label().map(|label| label.to_string()).unwrap_or_default());
                    }
                    stack.extend(std::iter::successors(next.first_child(), |child| child.next_sibling()));
                }
                found
            };
            let shown = label(&first);
            assert!(shown.iter().any(|text| text.contains("could not be fetched")) && shown.iter().any(|text| text == "Try Again"), "{shown:?}");
            let sure = Notice { retry: false, ..notice };
            card.show(&entry, None, None, Some(&sure), &groups, &actions());
            assert!(!label(&card.body.first_child().expect("the notice")).iter().any(|text| text == "Try Again"), "no Try Again for what asking again does not mend");
            card.show(&entry, None, None, None, &groups, &actions());
            assert!(!card.body.first_child().expect("the head").has_css_class("card"), "the line goes with the problem");
        });
    }

    /// The Encryption section: each address with how its mail is sent, Proton's switches only for an address outside
    /// Proton, a switch flipped asking for the change, and "Signed" at the foot for a signed card.
    #[test]
    fn the_encryption_section_offers_what_each_address_can_change() {
        crate::gtk_test::run("the_encryption_section_offers_what_each_address_can_change", || {
            let card = Card::new();
            let entry = Entry { user_id: "u".to_owned(), id: 1, name: "Anna".to_owned(), emails: vec!["anna@example.com".to_owned()], whose: None };
            let read = ContactCard { id: 1, name: "Anna".to_owned(), emails: vec!["anna@proton.me".to_owned(), "anna@example.com".to_owned()], ..ContactCard::default() };
            let outside = AddressEncryption {
                email: "anna@example.com".to_owned(),
                proton: false,
                keys: vec![cera_core::contacts::PinnedKey { fingerprint: "ABCD EF01".to_owned(), can_encrypt: true, why_not: None }],
                encrypt: Some(true),
                sign: Some(true),
                scheme: None,
            };
            let proton = AddressEncryption { email: "anna@proton.me".to_owned(), proton: true, keys: Vec::new(), encrypt: None, sign: None, scheme: None };
            let extras = Extras { encryption: Some(ContactEncryption { signed: true, addresses: vec![proton, outside] }), ..Extras::default() };
            let asked: Rc<std::cell::RefCell<Vec<(String, EncryptionChange)>>> = Rc::default();
            let mut acts = actions();
            let kept = Rc::clone(&asked);
            acts.encryption = Rc::new(move |email, change| kept.borrow_mut().push((email.to_owned(), change)));
            card.show(&entry, Some(&read), None, None, &extras, &acts);

            let all = |widget: &gtk::Widget| -> Vec<gtk::Widget> {
                let mut found = Vec::new();
                let mut stack = vec![widget.clone()];
                while let Some(next) = stack.pop() {
                    stack.extend(std::iter::successors(next.first_child(), |child| child.next_sibling()));
                    found.push(next);
                }
                found
            };
            let widgets = all(card.body.upcast_ref());
            let expanders: Vec<adw::ExpanderRow> = widgets.iter().filter_map(|widget| widget.downcast_ref::<adw::ExpanderRow>().cloned()).collect();
            assert_eq!(expanders.len(), 2, "a row for each address");
            let proton = expanders.iter().find(|row| row.title() == "anna@proton.me").expect("the Proton address");
            assert_eq!(proton.subtitle(), glib_escape("Uses Proton's keys"), "the subtitle is markup");
            let switch = |title: &str| widgets.iter().filter_map(|widget| widget.downcast_ref::<adw::SwitchRow>().cloned()).filter(|switch| switch.title() == title).collect::<Vec<_>>();
            let (encrypt, sign) = (switch("Encrypt emails"), switch("Sign emails"));
            assert_eq!((encrypt.len(), sign.len()), (1, 1), "the switches are the outside address's alone");
            assert!(!sign[0].is_sensitive() && sign[0].is_active(), "encrypting signs");
            encrypt[0].set_active(false);
            assert_eq!(asked.borrow().as_slice(), [("anna@example.com".to_owned(), EncryptionChange::Encrypt(false))]);
            assert!(
                widgets.iter().filter_map(|widget| widget.downcast_ref::<gtk::Label>()).any(|label| label.label() == "Signed"),
                "a signed card says so"
            );
        });
    }
}
