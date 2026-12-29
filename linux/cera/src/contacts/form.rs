//! The contact form (DESIGN.md, "The Contacts window", Edit and New Contact): the card as fields in place, for an
//! existing contact and a new one. It holds what the core's `ContactFields` holds: the name in its parts and the name
//! shown, the work fields, the addresses, phones, postal addresses, birthday, notes, and the rarer fields Add Field
//! brings; the picture is the photo row's. Everything else the card has (a logo, another client's properties) stays as
//! it was, which the core's `update_contact` keeps (it is given the fields as the card showed them). What is wrong with
//! the fields, and how the name shown follows the parts, is the core's to say (`ContactFields::problem`,
//! `Birthday::parse`, `NameParts::follow`), shown above the form as it is typed.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_core::contacts::{Birthday, ContactFields, ContactPicture, NameParts, Organization, PostalAddress};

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

/// One organisation after the first: its name and department as rows, and a Remove row.
struct OrganizationRows {
    list: gtk::ListBox,
    name: adw::EntryRow,
    department: adw::EntryRow,
}

impl OrganizationRows {
    fn organization(&self) -> Organization {
        Organization { name: self.name.text().trim().to_owned(), department: self.department.text().trim().to_owned() }
    }
}

/// A field Add Field brings (DESIGN.md, "The Contacts window": the rarer fields), in the order the form and the card
/// show them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Other {
    Nickname,
    Website,
    Anniversary,
    Gender,
    Language,
    TimeZone,
}

impl Other {
    const ALL: [Self; 6] = [Self::Nickname, Self::Website, Self::Anniversary, Self::Gender, Self::Language, Self::TimeZone];

    fn title(self) -> &'static str {
        match self {
            Self::Nickname => "Nickname",
            Self::Website => "Website",
            Self::Anniversary => "Anniversary",
            Self::Gender => "Gender",
            Self::Language => "Language",
            Self::TimeZone => "Time Zone",
        }
    }

    /// A card has at most one of it, so Add Field offers it only while the form has none.
    fn is_single(self) -> bool {
        matches!(self, Self::Anniversary | Self::Gender)
    }
}

/// The rows Add Field brought, and the fields' values that are in rows.
fn others_of(fields: &ContactFields) -> Vec<(Other, String)> {
    let mut found = Vec::new();
    found.extend(fields.nicknames.iter().map(|value| (Other::Nickname, value.clone())));
    found.extend(fields.websites.iter().map(|value| (Other::Website, value.clone())));
    found.extend(fields.anniversary.iter().map(|value| (Other::Anniversary, value.text())));
    found.extend(fields.gender.iter().map(|value| (Other::Gender, value.clone())));
    found.extend(fields.languages.iter().map(|value| (Other::Language, value.clone())));
    found.extend(fields.time_zones.iter().map(|value| (Other::TimeZone, value.clone())));
    found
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
    /// The name's parts: Prefix, First Name, Middle Name, Last Name and Suffix.
    parts: [adw::EntryRow; 5],
    /// The name shown (Display Name), which follows the parts until the person types one of their own.
    name: adw::EntryRow,
    /// The parts the rows were filled with, and what they stand for: the card's own, or none for a card with only its
    /// name shown, whose rows show it split. Rows left as filled give back what they stand for, so a card without parts
    /// gets none from a save that did not change them.
    filled_parts: RefCell<(NameParts, NameParts)>,
    /// The parts before the latest change of one, which the name shown is held against (`NameParts::follow`).
    last_parts: RefCell<NameParts>,
    /// The work fields, always shown: Job Title, Role, Organisation and Department (the first of each the card has;
    /// a second title or role another client wrote is kept as it is).
    title: adw::EntryRow,
    role: adw::EntryRow,
    organization: adw::EntryRow,
    department: adw::EntryRow,
    organizations_box: gtk::Box,
    more_organizations: RefCell<Vec<OrganizationRows>>,
    /// The rarer fields' rows, in [`Other`]'s order, and Add Field.
    others_section: gtk::Box,
    others_list: gtk::ListBox,
    others: RefCell<Vec<(Other, adw::EntryRow)>>,
    add_field: gtk::MenuButton,
    /// Add Field's menu, made once: a button for each rarer field, shown while the field may be added.
    offered: RefCell<Vec<(Other, gtk::Button)>>,
    /// The photo, which the form holds as the person left it (`fields` gives it back) and shows in its avatar.
    photo: PhotoRow,
    picture: RefCell<Option<ContactPicture>>,
    /// The pasted text of a new contact, which fills the fields below it as it is typed (`parse_pasted`).
    paste_section: gtk::Box,
    paste: gtk::TextView,
    emails: Rows,
    phones: Rows,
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
        // The name in its parts, then the name shown (DESIGN.md, "The Contacts window": the name in parts).
        let list = || gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let section = |heading: &str, list: &gtk::ListBox| {
            list.update_property(&[gtk::accessible::Property::Label(heading)]);
            let section = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
            section.append(&gtk::Label::builder().label(heading).xalign(0.0).css_classes(["heading"]).build());
            section.append(list);
            section
        };
        let name_list = list();
        let parts: [adw::EntryRow; 5] = std::array::from_fn(|at| {
            let row = adw::EntryRow::builder().title(["Prefix", "First Name", "Middle Name", "Last Name", "Suffix"][at]).build();
            name_list.append(&row);
            row
        });
        let name = adw::EntryRow::builder().title("Display Name").build();
        name_list.append(&name);
        let name_section = section("Name", &name_list);
        name_section.append(&gtk::Label::builder().label("The display name is made from the parts until you type one of your own").xalign(0.0).wrap(true).css_classes(["caption", "dimmed"]).build());
        root.append(&name_section);

        // The work fields, always shown, then any further organisation, and Add Organisation.
        let work_list = list();
        let [title, role, organization, department]: [adw::EntryRow; 4] = std::array::from_fn(|at| {
            let row = adw::EntryRow::builder().title(["Job Title", "Role", "Organisation", "Department"][at]).build();
            work_list.append(&row);
            row
        });
        let work_section = section("Work", &work_list);
        let organizations_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
        work_section.append(&organizations_box);
        root.append(&work_section);

        let emails = Rows::new("Email", "Email", "Add Email", Rc::clone(&changed), Rc::clone(&loading));
        let phones = Rows::new("Phone", "Phone", "Add Phone", Rc::clone(&changed), Rc::clone(&loading));
        root.append(emails.widget());
        root.append(phones.widget());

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

        // The rarer fields, shown when they have a value or were added, before the notes; Add Field at the form's end.
        let others_list = list();
        let others_section = section("Other", &others_list);
        others_section.set_visible(false);
        root.append(&others_section);
        root.append(&notes_section);
        let add_field = gtk::MenuButton::builder().label("Add Field").halign(gtk::Align::Start).css_classes(["pill"]).build();
        let add_content = adw::ButtonContent::builder().icon_name("list-add-symbolic").label("Add Field").build();
        add_field.set_child(Some(&add_content));
        root.append(&add_field);


        let this = Rc::new(Self {
            root,
            elsewhere_box,
            elsewhere_sig: RefCell::default(),
            account,
            account_group,
            accounts: RefCell::default(),
            parts,
            name,
            filled_parts: RefCell::default(),
            last_parts: RefCell::default(),
            title,
            role,
            organization,
            department,
            organizations_box,
            more_organizations: RefCell::default(),
            others_section,
            others_list,
            others: RefCell::default(),
            add_field,
            offered: RefCell::default(),
            photo,
            picture: RefCell::default(),
            paste_section,
            paste,
            emails,
            phones,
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
        // A part changed: the name shown follows the parts while it reads as they made it.
        for part in &this.parts {
            let (hear, weak) = (hear(&this), Rc::downgrade(&this));
            part.connect_changed(move |_| {
                if let Some(form) = weak.upgrade()
                    && !form.loading.get()
                {
                    let now = form.typed_parts();
                    let before = form.last_parts.replace(now.clone());
                    if let Some(name) = NameParts::follow(&form.name.text(), &before, &now)
                        && name != form.name.text().as_str()
                    {
                        form.name.set_text(&name);
                    }
                }
                hear()
            });
        }
        for row in [&this.title, &this.role, &this.organization, &this.department] {
            let hear = hear(&this);
            row.connect_changed(move |_| hear());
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
        // Add Organisation, after the organisations.
        let add = adw::ButtonRow::builder().title("Add Organisation").start_icon_name("list-add-symbolic").build();
        let add_list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        add_list.append(&add);
        this.organizations_box.insert_child_after(&add_list, None::<&gtk::Widget>);
        let again = Rc::clone(&this);
        add.connect_activated(move |_| {
            again.push_organization(&Organization::default()).grab_focus();
        });
        this.make_add_field();
        this
    }

    /// The parts as typed in their rows.
    fn typed_parts(&self) -> NameParts {
        let [prefix, first, middle, last, suffix] = &self.parts;
        let text = |row: &adw::EntryRow| row.text().trim().to_owned();
        NameParts { prefix: text(prefix), first: text(first), middle: text(middle), last: text(last), suffix: text(suffix) }
    }

    /// An organisation after the first, as rows with a Remove row, before Add Organisation; gives its name's row.
    fn push_organization(self: &Rc<Self>, organization: &Organization) -> adw::EntryRow {
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        list.update_property(&[gtk::accessible::Property::Label("Organisation")]);
        let row = |title: &str, value: &str| {
            let row = adw::EntryRow::builder().title(title).text(value).build();
            let (loading, changed) = (Rc::clone(&self.loading), Rc::clone(&self.changed));
            row.connect_changed(move |_| {
                if !loading.get() {
                    changed();
                }
            });
            list.append(&row);
            row
        };
        let (name, department) = (row("Organisation", &organization.name), row("Department", &organization.department));
        let remove = adw::ButtonRow::builder().title("Remove Organisation").start_icon_name("user-trash-symbolic").css_classes(["destructive-action"]).build();
        list.append(&remove);
        let (this, gone) = (Rc::clone(self), list.clone());
        remove.connect_activated(move |_| {
            this.organizations_box.remove(&gone);
            this.more_organizations.borrow_mut().retain(|kept| kept.list != gone);
            (this.changed)();
        });
        // Before Add Organisation, the box's last child.
        let before = self.more_organizations.borrow().last().map(|kept| kept.list.clone().upcast::<gtk::Widget>());
        self.organizations_box.insert_child_after(&list, before.as_ref());
        self.more_organizations.borrow_mut().push(OrganizationRows { list, name: name.clone(), department });
        if !self.loading.get() {
            (self.changed)();
        }
        name
    }

    /// A row of a rarer field with `value`, in its place among the others, with a Remove button; gives it.
    fn push_other(self: &Rc<Self>, kind: Other, value: &str) -> adw::EntryRow {
        let row = adw::EntryRow::builder().title(kind.title()).text(value).build();
        let remove = gtk::Button::builder().icon_name("list-remove-symbolic").tooltip_text("Remove").valign(gtk::Align::Center).css_classes(["flat"]).build();
        remove.update_property(&[gtk::accessible::Property::Label(&format!("Remove {}", kind.title()))]);
        row.add_suffix(&remove);
        let (loading, changed) = (Rc::clone(&self.loading), Rc::clone(&self.changed));
        row.connect_changed(move |_| {
            if !loading.get() {
                changed();
            }
        });
        let (this, weak) = (Rc::clone(self), row.downgrade());
        remove.connect_clicked(move |_| {
            if let Some(row) = weak.upgrade() {
                this.others_list.remove(&row);
                this.others.borrow_mut().retain(|(_, kept)| kept != &row);
                this.offer_fields();
                (this.changed)();
            }
        });
        let mut others = self.others.borrow_mut();
        let at = others.iter().take_while(|(other, _)| *other <= kind).count();
        self.others_list.insert(&row, i32::try_from(at).unwrap_or(-1));
        others.insert(at, (kind, row.clone()));
        drop(others);
        self.offer_fields();
        if !self.loading.get() {
            (self.changed)();
        }
        row
    }

    /// Add Field's menu, made once, so that choosing a field never replaces the popover while it closes (which threw
    /// the form back to its top): a button for each rarer field, its label at the start as in GNOME's menus.
    fn make_add_field(self: &Rc<Self>) {
        let list = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        let popover = gtk::Popover::builder().child(&list).build();
        let mut offered = Vec::new();
        for kind in Other::ALL {
            let label = gtk::Label::builder().label(kind.title()).xalign(0.0).build();
            let button = gtk::Button::builder().child(&label).css_classes(["flat"]).build();
            let (weak, shown) = (Rc::downgrade(self), popover.clone());
            button.connect_clicked(move |_| {
                shown.popdown();
                let weak = weak.clone();
                // After the popover has closed and given the focus back, so the new row keeps it.
                gtk::glib::idle_add_local_once(move || {
                    if let Some(form) = weak.upgrade() {
                        form.push_other(kind, "").grab_focus();
                    }
                });
            });
            list.append(&button);
            offered.push((kind, button));
        }
        self.add_field.set_popover(Some(&popover));
        *self.offered.borrow_mut() = offered;
        self.offer_fields();
    }

    /// Add Field's menu: each rarer field, but one a card has at most one of while the form has it; the Other section
    /// shown while it has rows.
    fn offer_fields(self: &Rc<Self>) {
        let others = self.others.borrow();
        self.others_section.set_visible(!others.is_empty());
        for (kind, button) in self.offered.borrow().iter() {
            button.set_visible(!kind.is_single() || !others.iter().any(|(other, _)| other == kind));
        }
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    /// The first name's row, where a person starts.
    pub fn focus_name(&self) {
        self.parts[1].grab_focus();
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

    /// The fields in their rows (the picture and the base are the caller's). A name without its parts shows them
    /// split from the name shown, standing for none.
    fn show_fields(self: &Rc<Self>, fields: &ContactFields) {
        let shown = if fields.name_parts.is_empty() { NameParts::split(&fields.name) } else { fields.name_parts.clone() };
        let [prefix, first, middle, last, suffix] = &self.parts;
        for (row, part) in [(prefix, &shown.prefix), (first, &shown.first), (middle, &shown.middle), (last, &shown.last), (suffix, &shown.suffix)] {
            row.set_text(part);
        }
        self.last_parts.replace(shown.trimmed());
        self.filled_parts.replace((shown.trimmed(), fields.name_parts.clone()));
        self.name.set_text(&fields.name);
        self.title.set_text(fields.titles.first().map_or("", String::as_str));
        self.role.set_text(fields.roles.first().map_or("", String::as_str));
        let first = fields.organizations.first().cloned().unwrap_or_default();
        self.organization.set_text(&first.name);
        self.department.set_text(&first.department);
        for kept in self.more_organizations.borrow_mut().drain(..) {
            self.organizations_box.remove(&kept.list);
        }
        for organization in fields.organizations.iter().skip(1) {
            self.push_organization(organization);
        }
        for (_, row) in self.others.borrow_mut().drain(..) {
            self.others_list.remove(&row);
        }
        for (kind, value) in others_of(fields) {
            self.push_other(kind, &value);
        }
        self.offer_fields();
        self.emails.set(&fields.emails);
        self.phones.set(&fields.phones);
        self.birthday.set_text(&fields.birthday.as_ref().map(Birthday::text).unwrap_or_default());
        self.notes.buffer().set_text(&fields.notes.join("\n\n"));
        for address in self.addresses.borrow_mut().drain(..) {
            self.addresses_box.remove(&address.list);
        }
        for address in fields.addresses.iter().filter(|address| !address.is_empty()) {
            self.push_address(address);
        }
    }

    /// One more email row with `address`, as a change (Add to Existing Contact…): the row is returned for the focus.
    pub fn add_email(&self, address: &str) -> adw::EntryRow {
        self.emails.push(address)
    }

    /// Puts a photo in the form (none: takes it out), as a change the person made.
    pub fn set_picture(&self, picture: Option<ContactPicture>) {
        // The initials of the name shown, else of the one the parts make.
        let name = if self.name.text().trim().is_empty() { self.typed_parts().display() } else { self.name.text().to_string() };
        self.picture.replace(picture.clone());
        self.photo.show(picture.as_ref(), &name);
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
        let mut fields = cera_core::contacts::parse_pasted(text);
        // A new contact's parts are what the form shows, saved with it.
        fields.name_parts = NameParts::split(&fields.name);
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
        // Parts left as filled give back what they stand for: none, for a card that had none.
        let typed = self.typed_parts();
        let name_parts = match &*self.filled_parts.borrow() {
            (filled, meant) if *filled == typed => meant.clone(),
            _ => typed,
        };
        // The first of each work field is the row's; another client's second title or role stays.
        let first_and_rest = |row: &adw::EntryRow, kept: &[String]| trimmed(std::iter::once(row.text().to_string()).chain(kept.iter().skip(1).cloned()).collect());
        let mut organizations = vec![Organization { name: self.organization.text().trim().to_owned(), department: self.department.text().trim().to_owned() }];
        organizations.extend(self.more_organizations.borrow().iter().map(OrganizationRows::organization));
        organizations.retain(|organization| !organization.is_empty());
        let others = self.others.borrow();
        let of = |kind: Other| trimmed(others.iter().filter(|(other, _)| *other == kind).map(|(_, row)| row.text().to_string()).collect());
        let typed_anniversary = of(Other::Anniversary).into_iter().next().unwrap_or_default();
        // An anniversary left as it was keeps its form, as the birthday does.
        let anniversary = match &base.anniversary {
            Some(kept) if kept.text() == typed_anniversary => Some(kept.clone()),
            _ => Birthday::parse(&typed_anniversary).map_err(|_| "the anniversary is not a day".to_owned())?,
        };
        let fields = ContactFields {
            name: self.name.text().trim().to_owned(),
            name_parts,
            emails: trimmed(self.emails.values()),
            phones: trimmed(self.phones.values()),
            addresses: self.addresses.borrow().iter().map(AddressRows::address).filter(|address| !address.is_empty()).collect(),
            birthday,
            picture: self.picture.borrow().clone(),
            titles: first_and_rest(&self.title, &base.titles),
            roles: first_and_rest(&self.role, &base.roles),
            organizations,
            notes,
            nicknames: of(Other::Nickname),
            websites: of(Other::Website),
            anniversary,
            gender: of(Other::Gender).into_iter().next(),
            languages: of(Other::Language),
            time_zones: of(Other::TimeZone),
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Add to Existing Contact…: the card's form with the address one more email, changed from the card so Save is on.
    #[test]
    fn an_address_added_to_a_card_is_a_change_of_it() {
        crate::gtk_test::run("an_address_added_to_a_card_is_a_change_of_it", || {
            let form = Form::new();
            form.fill(&ContactFields { name: "Anna Berg".to_owned(), emails: vec!["anna@acme.example".to_owned()], ..ContactFields::default() });
            assert!(!form.is_changed());
            let row = form.add_email("anna@home.example");
            assert_eq!(row.text(), "anna@home.example");
            assert!(form.is_changed(), "the new address is a change from the card");
            assert_eq!(form.fields().expect("fields").emails, ["anna@acme.example", "anna@home.example"]);
        });
    }

    #[test]
    fn the_name_shown_follows_its_parts_until_it_is_typed() {
        crate::gtk_test::run("the_name_shown_follows_its_parts_until_it_is_typed", || {
            let form = Form::new();
            // A card with only its name shown: the rows show it split, and stand for no parts.
            form.fill(&ContactFields { name: "Prof. Jane Doe, PhD".to_owned(), ..ContactFields::default() });
            let texts = |form: &Form| form.parts.iter().map(|row| row.text().to_string()).collect::<Vec<_>>();
            assert_eq!(texts(&form), ["Prof.", "Jane", "", "Doe", "PhD"]);
            assert!(!form.is_changed(), "filled is not changed");
            assert!(form.fields().expect("fields").name_parts.is_empty(), "no parts for a card that had none");

            form.parts[4].set_text("PhD, MD");
            assert_eq!(form.name.text(), "Prof. Jane Doe, PhD, MD", "the name follows the parts");
            let fields = form.fields().expect("fields");
            assert_eq!((fields.name.as_str(), fields.name_parts.suffix.as_str()), ("Prof. Jane Doe, PhD, MD", "PhD, MD"));

            form.name.set_text("Janie");
            form.parts[1].set_text("Janet");
            assert_eq!(form.name.text(), "Janie", "a name typed is kept");

            // A new contact, typed part by part.
            form.fill(&ContactFields::default());
            for (at, part) in [(0, "Dr."), (1, "Ada"), (3, "Lovelace")] {
                form.parts[at].set_text(part);
            }
            assert_eq!(form.name.text(), "Dr. Ada Lovelace");
            assert_eq!(form.fields().expect("fields").name_parts.prefix, "Dr.");
        });
    }

    #[test]
    fn the_work_fields_and_the_rarer_ones_read_back_as_filled() {
        crate::gtk_test::run("the_work_fields_and_the_rarer_ones_read_back_as_filled", || {
            let form = Form::new();
            let filled = ContactFields {
                name: "Jane Doe".to_owned(),
                name_parts: NameParts { first: "Jane".to_owned(), last: "Doe".to_owned(), ..NameParts::default() },
                titles: vec!["Associate Professor".to_owned(), "Dean".to_owned()],
                roles: vec!["Supervisor".to_owned()],
                organizations: vec![
                    Organization { name: "SDU".to_owned(), department: "Computer Science; Software".to_owned() },
                    Organization::named("Aarhus University"),
                ],
                websites: vec!["https://example.com".to_owned()],
                gender: Some("Female".to_owned()),
                anniversary: Some(Birthday::Date { year: Some(2010), month: 6, day: 12 }),
                ..ContactFields::default()
            };
            form.fill(&filled);
            assert_eq!((form.title.text().as_str(), form.department.text().as_str()), ("Associate Professor", "Computer Science; Software"));
            assert_eq!(form.more_organizations.borrow().len(), 1, "the second organisation as its own rows");
            assert_eq!(form.others.borrow().iter().map(|(kind, _)| *kind).collect::<Vec<_>>(), [Other::Website, Other::Anniversary, Other::Gender]);
            assert!(form.others_section.is_visible());
            let offered: Vec<Other> = form.offered.borrow().iter().filter(|(_, button)| button.get_visible()).map(|(kind, _)| *kind).collect();
            assert_eq!(offered, [Other::Nickname, Other::Website, Other::Language, Other::TimeZone], "one anniversary and one gender");
            assert_eq!(form.fields().expect("fields"), filled, "every field reads back as filled, the second title kept");
            assert!(!form.is_changed());

            form.department.set_text("Computer Science");
            form.push_other(Other::TimeZone, "Europe/Copenhagen");
            let fields = form.fields().expect("fields");
            assert_eq!(fields.organizations[0].department, "Computer Science");
            assert_eq!(fields.time_zones, ["Europe/Copenhagen"]);

            let anniversary = form.others.borrow().iter().find(|(kind, _)| *kind == Other::Anniversary).map(|(_, row)| row.clone()).expect("a row");
            anniversary.set_text("2010-13-12");
            assert_eq!(form.fields(), Err("the anniversary is not a day".to_owned()));
        });
    }
}
