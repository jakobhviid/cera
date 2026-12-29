//! The contact form (DESIGN.md, "The Contacts window", Edit and New Contact): the card as fields in place, for an
//! existing contact and a new one. It holds what the core's `ContactFields` holds (the name, addresses, phones, postal
//! addresses, birthday, organisation and notes); the picture and everything else the card has stay as they were, which
//! the core's `update_contact` keeps (it is given the fields as the card showed them). What is wrong with the fields is
//! the core's to say (`ContactFields::problem`, `Birthday::parse`), shown above the form as it is typed.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_core::contacts::{Birthday, ContactFields, ContactPicture, PostalAddress};

use super::photo::PhotoRow;

/// What is done when the form changes, which can be set once the window exists.
type Hook = Rc<RefCell<Option<Rc<dyn Fn()>>>>;

/// A list of single-line values (addresses, phones, organisations), each a row with a Remove button, then an Add row.
#[derive(Clone)]
struct Rows(Rc<RowsInner>);

struct RowsInner {
    section: gtk::Box,
    list: gtk::ListBox,
    entries: RefCell<Vec<adw::EntryRow>>,
    kind: &'static str,
    changed: Rc<dyn Fn()>,
    /// Set while the form is being filled, so what it fills is not taken for a change.
    loading: Rc<Cell<bool>>,
}

impl Rows {
    fn new(heading: &str, kind: &'static str, add: &str, changed: Rc<dyn Fn()>, loading: Rc<Cell<bool>>) -> Self {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        list.update_property(&[gtk::accessible::Property::Label(heading)]);
        let section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        section.append(&gtk::Label::builder().label(heading).xalign(0.0).css_classes(["heading"]).build());
        section.append(&list);
        let this = Self(Rc::new(RowsInner { section, list, entries: RefCell::default(), kind, changed, loading }));
        let button = adw::ButtonRow::builder().title(add).start_icon_name("list-add-symbolic").build();
        let again = this.clone();
        button.connect_activated(move |_| {
            let row = again.push("");
            row.grab_focus();
        });
        this.0.list.append(&button);
        this
    }

    fn widget(&self) -> &gtk::Box {
        &self.0.section
    }

    /// An entry row with `value`, before the Add row.
    fn push(&self, value: &str) -> adw::EntryRow {
        let inner = &self.0;
        let row = adw::EntryRow::builder().title(inner.kind).text(value).build();
        let remove = gtk::Button::builder().icon_name("list-remove-symbolic").tooltip_text("Remove").valign(gtk::Align::Center).css_classes(["flat"]).build();
        remove.update_property(&[gtk::accessible::Property::Label(&format!("Remove {}", inner.kind))]);
        row.add_suffix(&remove);
        let (changed, loading) = (Rc::clone(&inner.changed), Rc::clone(&inner.loading));
        row.connect_changed(move |_| {
            if !loading.get() {
                changed();
            }
        });
        let (this, weak) = (self.clone(), row.downgrade());
        remove.connect_clicked(move |_| {
            if let Some(row) = weak.upgrade() {
                this.0.list.remove(&row);
                this.0.entries.borrow_mut().retain(|kept| kept != &row);
                (this.0.changed)();
            }
        });
        let at = i32::try_from(inner.entries.borrow().len()).unwrap_or(0);
        inner.list.insert(&row, at);
        inner.entries.borrow_mut().push(row.clone());
        if !inner.loading.get() {
            (inner.changed)();
        }
        row
    }

    fn set(&self, values: &[String]) {
        for row in self.0.entries.borrow_mut().drain(..) {
            self.0.list.remove(&row);
        }
        for value in values {
            self.push(value);
        }
    }

    /// What is written, as written (empty rows too: the core drops them).
    fn values(&self) -> Vec<String> {
        self.0.entries.borrow().iter().map(|row| row.text().to_string()).collect()
    }
}

/// One postal address: its parts as rows, and a Remove row.
struct AddressRows {
    list: gtk::ListBox,
    parts: [adw::EntryRow; 5],
}

impl AddressRows {
    fn address(&self) -> PostalAddress {
        let [street, postal_code, city, region, country] = &self.parts;
        PostalAddress {
            street: street.text().to_string(),
            postal_code: postal_code.text().to_string(),
            city: city.text().to_string(),
            region: region.text().to_string(),
            country: country.text().to_string(),
        }
    }
}

/// What happened to the contact under an open form, said above its fields (DESIGN.md, "The Contacts window": changes
/// made elsewhere): the words, and what the person may do about it, each a button.
pub struct Elsewhere {
    pub line: String,
    pub buttons: Vec<Button>,
}

/// A button's label and what it does.
pub type Button = (&'static str, Rc<dyn Fn()>);

pub struct Form {
    root: gtk::Box,
    /// The line above the fields for a contact changed or deleted elsewhere, and what it was made of.
    elsewhere_box: gtk::Box,
    elsewhere_sig: RefCell<Option<String>>,
    account: adw::ComboRow,
    account_group: gtk::ListBox,
    /// The accounts the combo offers, as `(user ID, label)`, in its order: the choice is read back by key, never by
    /// a place in a list that may have changed since.
    accounts: RefCell<Vec<(String, String)>>,
    name: adw::EntryRow,
    /// The photo, which the form holds as the person left it (`fields` gives it back) and shows in its avatar.
    photo: PhotoRow,
    picture: RefCell<Option<ContactPicture>>,
    /// The pasted text of a new contact, which fills the fields below it as it is typed (`parse_pasted`).
    paste_section: gtk::Box,
    paste: gtk::TextView,
    emails: Rows,
    phones: Rows,
    organizations: Rows,
    addresses_box: gtk::Box,
    addresses: RefCell<Vec<AddressRows>>,
    birthday: adw::EntryRow,
    notes: gtk::TextView,
    problem: gtk::Label,
    /// What the form was filled with, which a change is held against and which keeps the picture.
    base: RefCell<ContactFields>,
    loading: Rc<Cell<bool>>,
    changed: Rc<dyn Fn()>,
    hook: Hook,
}

impl Form {
    /// What is done whenever the person changes something in the form.
    pub fn on_change(&self, run: impl Fn() + 'static) {
        self.hook.replace(Some(Rc::new(run)));
    }

    /// A form; [`Form::on_change`] says what is done whenever the person changes something in it.
    pub fn new() -> Rc<Self> {
        let hook: Hook = Rc::default();
        let changed: Rc<dyn Fn()> = Rc::new({
            let hook = Rc::clone(&hook);
            move || {
                let run = hook.borrow().clone();
                if let Some(run) = run {
                    run();
                }
            }
        });
        let loading = Rc::new(Cell::new(false));
        let root = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(18).build();
        let problem = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["error"]).visible(false).build();
        problem.set_accessible_role(gtk::AccessibleRole::Alert);
        let elsewhere_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).css_classes(["card"]).visible(false).build();
        elsewhere_box.set_accessible_role(gtk::AccessibleRole::Alert);
        root.append(&elsewhere_box);
        root.append(&problem);
        let account = adw::ComboRow::builder().title("Account").model(&gtk::StringList::new(&[])).build();
        let account_group = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).visible(false).build();
        account_group.append(&account);
        root.append(&account_group);

        let photo = PhotoRow::new();
        root.append(photo.widget());
        let paste = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .accepts_tab(false)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(12)
            .right_margin(12)
            .build();
        paste.update_property(&[gtk::accessible::Property::Label("Paste details")]);
        let paste_frame = gtk::ScrolledWindow::builder().min_content_height(64).max_content_height(160).propagate_natural_height(true).hscrollbar_policy(gtk::PolicyType::Never).child(&paste).css_classes(["card"]).build();
        let paste_section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).visible(false).build();
        paste_section.append(&gtk::Label::builder().label("Paste Details").xalign(0.0).css_classes(["heading"]).build());
        paste_section.append(&paste_frame);
        paste_section.append(&gtk::Label::builder().label("A name, addresses, numbers and the rest: the fields below fill in as you type").xalign(0.0).wrap(true).css_classes(["caption", "dimmed"]).build());
        root.append(&paste_section);
        let name = adw::EntryRow::builder().title("Name").build();
        let name_list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        name_list.append(&name);
        root.append(&name_list);

        let emails = Rows::new("Email", "Email", "Add Email", Rc::clone(&changed), Rc::clone(&loading));
        let phones = Rows::new("Phone", "Phone", "Add Phone", Rc::clone(&changed), Rc::clone(&loading));
        let organizations = Rows::new("Organisation", "Organisation", "Add Organisation", Rc::clone(&changed), Rc::clone(&loading));
        root.append(emails.widget());
        root.append(phones.widget());
        root.append(organizations.widget());

        let addresses_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
        let address_section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        address_section.append(&gtk::Label::builder().label("Address").xalign(0.0).css_classes(["heading"]).build());
        address_section.append(&addresses_box);
        root.append(&address_section);

        let birthday = adw::EntryRow::builder().title("Birthday").build();
        let birthday_list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        birthday_list.append(&birthday);
        let birthday_section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        birthday_section.append(&gtk::Label::builder().label("Birthday").xalign(0.0).css_classes(["heading"]).build());
        birthday_section.append(&birthday_list);
        birthday_section.append(&gtk::Label::builder().label("Written 1815-12-10, or 12-10 without the year").xalign(0.0).css_classes(["caption", "dimmed"]).build());
        root.append(&birthday_section);

        let notes = gtk::TextView::builder()
            .wrap_mode(gtk::WrapMode::WordChar)
            .accepts_tab(false)
            .top_margin(8)
            .bottom_margin(8)
            .left_margin(12)
            .right_margin(12)
            .build();
        notes.update_property(&[gtk::accessible::Property::Label("Notes")]);
        let frame = gtk::ScrolledWindow::builder().min_content_height(96).max_content_height(240).propagate_natural_height(true).hscrollbar_policy(gtk::PolicyType::Never).child(&notes).css_classes(["card"]).build();
        let notes_section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
        notes_section.append(&gtk::Label::builder().label("Notes").xalign(0.0).css_classes(["heading"]).build());
        notes_section.append(&frame);
        root.append(&notes_section);


        let this = Rc::new(Self {
            root,
            elsewhere_box,
            elsewhere_sig: RefCell::default(),
            account,
            account_group,
            accounts: RefCell::default(),
            name,
            photo,
            picture: RefCell::default(),
            paste_section,
            paste,
            emails,
            phones,
            organizations,
            addresses_box,
            addresses: RefCell::default(),
            birthday,
            notes,
            problem,
            base: RefCell::default(),
            loading,
            changed,
            hook,
        });
        let hear = |this: &Rc<Self>| {
            let (loading, changed) = (Rc::clone(&this.loading), Rc::clone(&this.changed));
            move || {
                if !loading.get() {
                    changed();
                }
            }
        };
        this.name.connect_changed({
            let (hear, this) = (hear(&this), Rc::downgrade(&this));
            move |_| {
                // Initials follow the name while there is no picture.
                if let Some(form) = this.upgrade() {
                    let picture = form.picture.borrow().clone();
                    form.photo.show(picture.as_ref(), &form.name.text());
                }
                hear()
            }
        });
        {
            let weak = Rc::downgrade(&this);
            this.photo.on_chosen(move |picture| {
                if let Some(form) = weak.upgrade() {
                    form.set_picture(Some(picture));
                }
            });
            let weak = Rc::downgrade(&this);
            this.photo.on_removed(move || {
                if let Some(form) = weak.upgrade() {
                    form.set_picture(None);
                }
            });
            let weak = Rc::downgrade(&this);
            this.paste.buffer().connect_changed(move |buffer| {
                if let Some(form) = weak.upgrade() {
                    let (start, end) = buffer.bounds();
                    form.apply_pasted(buffer.text(&start, &end, false).as_str());
                }
            });
        }
        this.account.connect_selected_notify({
            let hear = hear(&this);
            move |_| hear()
        });
        this.birthday.connect_changed({
            let hear = hear(&this);
            move |_| hear()
        });
        this.notes.buffer().connect_changed({
            let hear = hear(&this);
            move |_| hear()
        });
        // Add Address, after the addresses.
        let add = adw::ButtonRow::builder().title("Add Address").start_icon_name("list-add-symbolic").build();
        let add_list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        add_list.append(&add);
        this.root.insert_child_after(&add_list, Some(&address_section));
        let again = Rc::clone(&this);
        add.connect_activated(move |_| {
            if let Some(first) = again.push_address(&PostalAddress::default()) {
                first.grab_focus();
            }
        });
        this
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    pub fn focus_name(&self) {
        self.name.grab_focus();
    }

    /// Offers the accounts a new contact can be made in, `(user ID, label)` each, `selected` the one chosen first; with
    /// one the choice is not shown.
    pub fn set_accounts(&self, accounts: &[(String, String)], selected: usize) {
        let model = gtk::StringList::new(&accounts.iter().map(|(_, label)| label.as_str()).collect::<Vec<_>>());
        self.accounts.replace(accounts.to_vec());
        self.account.set_model(Some(&model));
        self.account.set_selected(u32::try_from(selected).unwrap_or(0));
        self.account_group.set_visible(accounts.len() > 1);
    }

    /// The account chosen, `(user ID, label)`, by what [`Form::set_accounts`] was given, not by a place in the
    /// accounts open now.
    pub fn account(&self) -> Option<(String, String)> {
        self.accounts.borrow().get(self.account.selected() as usize).cloned()
    }

    /// The picture on the web the card being edited names, as the store keeps it: its address and bytes.
    pub fn set_web_picture(&self, kept: Option<super::photo::WebPicture>) {
        self.photo.set_web(kept);
    }

    /// Fills the form with `fields`, which a change is held against.
    pub fn fill(self: &Rc<Self>, fields: &ContactFields) {
        self.loading.set(true);
        self.base.replace(fields.clone());
        self.picture.replace(fields.picture.clone());
        self.paste.buffer().set_text("");
        self.paste_section.set_visible(false);
        self.show_fields(fields);
        self.photo.show(fields.picture.as_ref(), &fields.name);
        self.loading.set(false);
        self.problem.set_visible(false);
    }

    /// The fields in their rows (the picture and the base are the caller's).
    fn show_fields(self: &Rc<Self>, fields: &ContactFields) {
        self.name.set_text(&fields.name);
        self.emails.set(&fields.emails);
        self.phones.set(&fields.phones);
        self.organizations.set(&fields.organizations);
        self.birthday.set_text(&fields.birthday.as_ref().map(Birthday::text).unwrap_or_default());
        self.notes.buffer().set_text(&fields.notes.join("\n\n"));
        for address in self.addresses.borrow_mut().drain(..) {
            self.addresses_box.remove(&address.list);
        }
        for address in fields.addresses.iter().filter(|address| !address.is_empty()) {
            self.push_address(address);
        }
    }

    /// Puts a photo in the form (none: takes it out), as a change the person made.
    pub fn set_picture(&self, picture: Option<ContactPicture>) {
        self.picture.replace(picture.clone());
        self.photo.show(picture.as_ref(), &self.name.text());
        (self.changed)();
    }

    /// A new contact has the pasted-text field (DESIGN.md, "The Contacts window"): `shown` says whether it is there.
    pub fn set_pasting(&self, shown: bool) {
        self.paste_section.set_visible(shown);
    }

    /// Puts `text` in the pasted-text field, which fills the fields from it.
    pub fn paste_text(&self, text: &str) {
        self.paste_section.set_visible(true);
        self.paste.buffer().set_text(text);
    }

    /// Fills the fields from pasted `text`, the photo and the account as they are: the fields are the person's to
    /// correct, and what is pasted next fills them again. Nothing pasted leaves them as they are.
    fn apply_pasted(self: &Rc<Self>, text: &str) {
        if text.trim().is_empty() {
            return;
        }
        let fields = cera_core::contacts::parse_pasted(text);
        self.loading.set(true);
        self.show_fields(&fields);
        self.loading.set(false);
        (self.changed)();
    }

    /// A postal address as a list of its parts, with a Remove row; gives its first row.
    fn push_address(self: &Rc<Self>, address: &PostalAddress) -> Option<adw::EntryRow> {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        list.update_property(&[gtk::accessible::Property::Label("Address")]);
        let titles = ["Street", "Postal Code", "City", "Region", "Country"];
        let values = [&address.street, &address.postal_code, &address.city, &address.region, &address.country];
        let parts: [adw::EntryRow; 5] = std::array::from_fn(|at| {
            let row = adw::EntryRow::builder().title(titles[at]).text(values[at].as_str()).build();
            let (loading, changed) = (Rc::clone(&self.loading), Rc::clone(&self.changed));
            row.connect_changed(move |_| {
                if !loading.get() {
                    changed();
                }
            });
            list.append(&row);
            row
        });
        let remove = adw::ButtonRow::builder().title("Remove Address").start_icon_name("user-trash-symbolic").css_classes(["destructive-action"]).build();
        list.append(&remove);
        let (this, gone) = (Rc::clone(self), list.clone());
        remove.connect_activated(move |_| {
            this.addresses_box.remove(&gone);
            this.addresses.borrow_mut().retain(|kept| kept.list != gone);
            (this.changed)();
        });
        self.addresses_box.append(&list);
        let first = parts[0].clone();
        self.addresses.borrow_mut().push(AddressRows { list, parts });
        if !self.loading.get() {
            (self.changed)();
        }
        Some(first)
    }

    /// What the form says now, or what is wrong with it in words.
    pub fn fields(&self) -> Result<ContactFields, String> {
        let base = self.base.borrow();
        let (start, end) = self.notes.buffer().bounds();
        let notes_text = self.notes.buffer().text(&start, &end, false).to_string();
        // Notes the person did not touch stay as the card has them, several notes as several.
        let notes = if notes_text.trim() == base.notes.join("\n\n").trim() {
            base.notes.clone()
        } else if notes_text.trim().is_empty() {
            Vec::new()
        } else {
            vec![notes_text.trim().to_owned()]
        };
        let typed = self.birthday.text().to_string();
        // A birthday left as it was keeps its form (a date's year, words).
        let birthday = match &base.birthday {
            Some(kept) if kept.text() == typed.trim() => Some(kept.clone()),
            _ => Birthday::parse(&typed)?,
        };
        let trimmed = |values: Vec<String>| values.into_iter().map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()).collect::<Vec<_>>();
        let fields = ContactFields {
            name: self.name.text().trim().to_owned(),
            emails: trimmed(self.emails.values()),
            phones: trimmed(self.phones.values()),
            addresses: self.addresses.borrow().iter().map(AddressRows::address).filter(|address| !address.is_empty()).collect(),
            birthday,
            picture: self.picture.borrow().clone(),
            organizations: trimmed(self.organizations.values()),
            notes,
        };
        match fields.problem() {
            Some(problem) => Err(problem),
            None => Ok(fields),
        }
    }

    /// What was filled in, as the window read the card: what the core's `update_contact` is told was shown.
    pub fn shown(&self) -> ContactFields {
        self.base.borrow().clone()
    }

    /// Says what happened to the contact elsewhere above the fields, or nothing. Said again with the same words and
    /// buttons it leaves the widgets as they are, so the focus on a button stays.
    pub fn elsewhere(&self, notice: Option<&Elsewhere>) {
        let sig = notice.map(|notice| format!("{}\n{}", notice.line, notice.buttons.iter().map(|(label, _)| *label).collect::<Vec<_>>().join("\n")));
        if *self.elsewhere_sig.borrow() == sig {
            return;
        }
        while let Some(child) = self.elsewhere_box.first_child() {
            self.elsewhere_box.remove(&child);
        }
        self.elsewhere_box.set_visible(notice.is_some());
        if let Some(notice) = notice {
            let inside = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(10).margin_bottom(10).margin_start(12).margin_end(12).build();
            inside.append(&gtk::Label::builder().label(&notice.line).wrap(true).xalign(0.0).selectable(true).build());
            if !notice.buttons.is_empty() {
                let row = gtk::Box::builder().spacing(8).build();
                for (label, run) in &notice.buttons {
                    let button = gtk::Button::builder().label(*label).build();
                    let run = Rc::clone(run);
                    button.connect_clicked(move |_| run());
                    row.append(&button);
                }
                inside.append(&row);
            }
            self.elsewhere_box.append(&inside);
        }
        self.elsewhere_sig.replace(sig);
    }

    /// Whether a line about the contact elsewhere is shown, for a test.
    #[cfg(test)]
    pub fn elsewhere_shown(&self) -> Option<String> {
        self.elsewhere_sig.borrow().clone()
    }

    /// Shows what is wrong, or nothing; the sentence starts with a capital.
    pub fn say(&self, problem: Option<&str>) {
        match problem {
            Some(text) => {
                let mut letters = text.chars();
                let sentence: String = letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default();
                self.problem.set_label(&format!("{sentence}."));
                self.problem.set_visible(true);
            }
            None => self.problem.set_visible(false),
        }
    }

    /// Whether the person changed anything from what was filled in.
    pub fn is_changed(&self) -> bool {
        match self.fields() {
            Ok(fields) => fields != *self.base.borrow(),
            Err(_) => true,
        }
    }
}
