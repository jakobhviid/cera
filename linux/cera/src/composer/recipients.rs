//! One of the composer's recipient fields, To, Cc or Bcc, as tokens (DESIGN.md, "The composer"): a person or a
//! contact group each, showing Proton's encryption state as the core reads it (`cera_core::recipients::Protection`),
//! and a field at the end to type in. The composer knows a field only by what is here.
//!
//! - **Completion** under the field is a list on Go To's engine (`quickpick`) and follows Go To's rules (DESIGN.md,
//!   "What Go To is for, and its rules"): the contacts of every open account and their groups, ranked by what is
//!   typed; the first row highlighted; Up and Down (Page Up, Page Down) move; Enter or a click takes the highlighted
//!   row; Escape closes the list, and only then is the composer's. Typed text that is an address no row has shows
//!   as a row of its own, last, saying what it was read as. No checkboxes: a recipient is one pick.
//! - **Typing**: Return takes the highlighted row, or makes a token of an address typed when no row shows; a comma
//!   or a semicolon after an address makes it a token; a pasted list becomes tokens, what in it is no address left
//!   as text. Leaving the field makes a token of an address typed in it.
//! - **A token**: a click selects it; Backspace at the field's start selects the last, a second removes it; Delete
//!   too; Left and Right move between tokens. Its menu (a secondary click, the Menu key or Shift+F10): Edit, Copy
//!   Address, Move to the composer's other fields, Remove.
//! - **Dragging** (`docs/design/drag-and-drop.md`, section 3): a token dragged to another field of the same composer
//!   moves there, with Ctrl it is copied; to another composer it is copied (another container); the field under it
//!   shows the drop with GNOME's accent outline. Out of Cera it is text, "Name <address>". Address text dropped on a
//!   field from elsewhere becomes tokens, as a paste does.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::time::SystemTime;

use adw::prelude::*;
use cera_core::card_names::CardNames;
use cera_core::recipients::{self, Address, Field, Person, Protection, Suggestion, SuggestionKind, Token, Wanted};
use gtk::{gdk, gio, glib};
use quickpick::{Candidate, Entry, Kind, Query, Ranker};

/// At most this many rows show under the field.
const ROWS: usize = 8;

/// A recipient field.
#[derive(Clone)]
pub struct Recipients {
    inner: Rc<Inner>,
}

struct Inner {
    field: Field,
    root: adw::WrapBox,
    entry: gtk::Entry,
    tokens: RefCell<Vec<Shown>>,
    /// What can be completed, as gathered when the composer opened, and folded for the engine.
    suggestions: RefCell<Rc<Vec<Suggestion>>>,
    candidates: RefCell<Rc<Vec<Candidate>>>,
    popover: gtk::Popover,
    list: gtk::ListBox,
    /// The rows shown, as `list` holds them.
    choices: RefCell<Vec<Choice>>,
    changed: RefCell<Vec<Rc<dyn Fn()>>>,
    /// The field's text is being set from here: its change is not the person's.
    setting: Cell<bool>,
    /// The composer's recipient fields, this one among them (`Recipients::join`): where a token dragged moves, and
    /// what its menu's Move to offers.
    family: RefCell<Family>,
    /// An event's attendees rather than a message's recipients (`Recipients::attendees`): each token says the
    /// attendee's answer, by address in lower case, in place of how mail to it goes; one not listed is new.
    answers: RefCell<Option<std::collections::HashMap<String, String>>>,
    /// The attendees marked optional, by address in lower case (an event's attendees only: Proton keeps each one's
    /// role, `ICAL_ATTENDEE_ROLE`).
    optional: RefCell<std::collections::HashSet<String>>,
    /// Whether an address is a contact of an open account, as the Mail window holds them: a token of one has Show
    /// Contact in its menu. None where the field is no composer's (an event's attendees).
    contacts: RefCell<Option<Known>>,
    /// The account written from (an event's: the event's account), whose contacts' cards name a token first
    /// (`cera_core::card_names`).
    account: RefCell<Option<String>>,
    /// The window the field is in, for the person popover a person's token opens on a click (DESIGN.md, "One person
    /// popover everywhere"); none leaves a click to select the token.
    people: RefCell<Option<crate::person_popover::Host>>,
}

type Family = Rc<RefCell<Vec<Weak<Inner>>>>;

/// Tells whether an address is a contact.
type Known = Rc<dyn Fn(&str) -> bool>;

/// The token being dragged, while it is: its field and widget, and the text the drag carries, so a drop in another
/// field (or another composer) knows it for a token and not for text from elsewhere.
struct Dragged {
    from: Weak<Inner>,
    widget: gtk::Box,
    text: String,
}

thread_local! {
    static DRAGGED: RefCell<Option<Dragged>> = const { RefCell::new(None) };
}

/// A token shown: what it asks for, and how mail to it goes.
struct Shown {
    wanted: Wanted,
    protection: Protection,
    /// Each member's, for a group's tooltip.
    members: Vec<Person>,
    widget: gtk::Box,
}

/// A row under the field.
#[derive(Clone)]
enum Choice {
    Suggestion(Suggestion),
    /// The text typed, read as this address.
    Typed(Address),
}

impl Recipients {
    /// The field `field`, named for the screen reader ("To", "Cc", "Bcc").
    pub fn new(field: Field, name: &str) -> Self {
        let entry = gtk::Entry::builder()
            .hexpand(true)
            .has_frame(false)
            .width_chars(16)
            .input_purpose(gtk::InputPurpose::Email)
            .valign(gtk::Align::Center)
            .build();
        entry.update_property(&[gtk::accessible::Property::Label(name)]);
        let root = adw::WrapBox::builder().child_spacing(4).line_spacing(4).hexpand(true).build();
        root.add_css_class("cera-recipients");
        root.append(&entry);
        let list = gtk::ListBox::builder()
            .selection_mode(gtk::SelectionMode::Single)
            .activate_on_single_click(true)
            .width_request(360)
            .build();
        list.add_css_class("navigation-sidebar");
        list.update_property(&[gtk::accessible::Property::Label(&format!("{name}: suggestions"))]);
        let scrolled = gtk::ScrolledWindow::builder()
            .child(&list)
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(true)
            .propagate_natural_width(true)
            .max_content_height(360)
            .build();
        let popover = gtk::Popover::builder()
            .child(&scrolled)
            .autohide(false)
            .has_arrow(false)
            .can_focus(false)
            .position(gtk::PositionType::Bottom)
            .halign(gtk::Align::Start)
            .build();
        popover.add_css_class("cera-completion");
        popover.set_parent(&entry);
        // A popover is not a child GTK takes away with its parent.
        let held = popover.clone();
        entry.connect_destroy(move |_| held.unparent());
        let inner = Rc::new(Inner {
            field,
            root,
            entry,
            tokens: RefCell::default(),
            suggestions: RefCell::default(),
            candidates: RefCell::default(),
            popover,
            list,
            choices: RefCell::default(),
            changed: RefCell::default(),
            setting: Cell::new(false),
            family: RefCell::default(),
            answers: RefCell::default(),
            optional: RefCell::default(),
            contacts: RefCell::default(),
            account: RefCell::default(),
            people: RefCell::default(),
        });
        let this = Self { inner };
        // A card renamed, added or deleted names the tokens again.
        {
            let weak = this.weak();
            crate::card_names::connect(move |_| {
                let Some(this) = Self::from(&weak) else { return false };
                this.show_tokens();
                true
            });
        }
        this.follow();
        this.take_drops();
        this
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.inner.root.upcast_ref()
    }

    /// An event's attendees as tokens (DESIGN.md, rule 6: a form's several people are a token field completed by the
    /// same engine as the composer's recipients): `attendees` each with the words of their answer, as the event
    /// holds them; a token added says it is invited when the event is saved.
    pub fn attendees(name: &str, attendees: &[(Address, String)]) -> Self {
        let this = Self::new(Field::To, name);
        this.inner.entry.set_placeholder_text(Some("Add people by name or address"));
        let answers = attendees.iter().map(|(address, answer)| (address.email.to_lowercase(), answer.clone())).collect();
        this.inner.answers.replace(Some(answers));
        for (address, _) in attendees {
            this.insert(Wanted::Person(address.clone()), Protection::NotChecked, Vec::new());
        }
        this
    }

    /// Marks `emails` as the attendees who are optional, as the event holds them.
    pub fn set_optional(&self, emails: &[String]) {
        self.inner.optional.replace(emails.iter().map(|email| email.to_lowercase()).collect());
        self.show_tokens();
    }

    /// Whether the attendee at `email` is optional.
    pub fn is_optional(&self, email: &str) -> bool {
        self.inner.optional.borrow().contains(&email.to_lowercase())
    }

    /// Makes the attendee at `email` optional or required again, as the web calendar's toggle does
    /// (`ParticipantsInput.tsx`, `toggleIsOptional`), and says the field changed.
    pub fn make_optional(&self, email: &str, optional: bool) {
        {
            let mut held = self.inner.optional.borrow_mut();
            if optional {
                held.insert(email.to_lowercase());
            } else {
                held.remove(&email.to_lowercase());
            }
        }
        self.show_tokens();
        self.emit();
    }

    /// Adds `address` as a token the event invites when it is saved: one the one-line field read from its line.
    pub fn add_attendee(&self, address: Address) {
        self.insert(Wanted::Person(address), Protection::NotChecked, Vec::new());
    }

    /// Adds `people` as tokens, as typing each would (one the field holds already is left out), and says the field
    /// changed: contacts dropped beside the field (an event's Attendees).
    pub fn add_people(&self, people: &[Address]) {
        for person in people {
            self.add(Wanted::Person(person.clone()));
        }
        self.emit();
    }

    /// Makes `fields` one composer's: a token dragged between them moves, and each token's menu offers the others.
    pub fn join(fields: &[&Recipients]) {
        let family: Family = Rc::new(RefCell::new(fields.iter().map(|field| field.weak()).collect()));
        for field in fields {
            field.inner.family.replace(Rc::clone(&family));
        }
    }

    /// The field of the composer it is: To, Cc or Bcc.
    pub fn field(&self) -> Field {
        self.inner.field
    }

    /// What the field holds, token by token.
    pub fn wanted(&self) -> Vec<Wanted> {
        self.inner.tokens.borrow().iter().map(|shown| shown.wanted.clone()).collect()
    }

    /// The addresses it goes to, each once, in order (a group's members each).
    pub fn addresses(&self) -> Vec<String> {
        let mut found: Vec<String> = Vec::new();
        for shown in self.inner.tokens.borrow().iter() {
            let emails = match &shown.wanted {
                Wanted::Person(address) => vec![address.email.clone()],
                Wanted::Group { members, .. } => members.iter().map(|member| member.email.clone()).collect(),
            };
            for email in emails {
                if !found.iter().any(|known| known.eq_ignore_ascii_case(&email)) {
                    found.push(email);
                }
            }
        }
        found
    }

    /// Whether one token at least is one mail can go to: what Send waits for.
    pub fn can_send(&self) -> bool {
        self.inner.tokens.borrow().iter().any(|shown| match &shown.wanted {
            Wanted::Person(_) => shown.protection.can_send(),
            Wanted::Group { .. } => shown.members.iter().any(|member| member.protection.can_send()),
        })
    }

    /// Shows `tokens`, as a draft opened says them; the person changed nothing.
    pub fn set_tokens(&self, tokens: &[Token]) {
        let inner = &self.inner;
        for shown in inner.tokens.borrow_mut().drain(..) {
            inner.root.remove(&shown.widget);
        }
        for token in tokens {
            let wanted = match token {
                Token::Person(person) => Wanted::Person(Address { name: person.name.clone(), email: person.email.clone() }),
                Token::Group { name, members, total } => Wanted::Group {
                    name: name.clone(),
                    members: members.iter().map(|member| Address { name: member.name.clone(), email: member.email.clone() }).collect(),
                    total: *total,
                },
            };
            let members = match token {
                Token::Group { members, .. } => members.clone(),
                Token::Person(_) => Vec::new(),
            };
            self.insert(wanted, token.protection(), members);
        }
    }

    /// Takes up how mail to each token goes, from the SDK's checks: a person by its address, a group by its name.
    /// Tokens the draft does not hold yet keep theirs.
    pub fn update(&self, tokens: &[Token]) {
        let mut shown = self.inner.tokens.borrow_mut();
        for one in shown.iter_mut() {
            let found = tokens.iter().find(|token| match (token, &one.wanted) {
                (Token::Person(person), Wanted::Person(address)) => person.email.eq_ignore_ascii_case(&address.email),
                (Token::Group { name, .. }, Wanted::Group { name: wanted, .. }) => name == wanted,
                _ => false,
            });
            if let Some(token) = found {
                one.protection = token.protection();
                if let Token::Group { members, .. } = token {
                    one.members = members.clone();
                }
                self.show(&one.widget, &one.wanted, &one.protection, &one.members);
            }
        }
    }

    /// What can be completed: every open account's contacts and groups, gathered once.
    pub fn set_suggestions(&self, suggestions: Rc<Vec<Suggestion>>) {
        let candidates = suggestions
            .iter()
            .enumerate()
            .map(|(at, suggestion)| {
                let entry = Entry::new(at.to_string(), Kind::Place, suggestion.name.clone());
                let entry = match &suggestion.kind {
                    SuggestionKind::Person { email, .. } => entry.detail(email.clone()).aliases([email.clone()]),
                    SuggestionKind::Group { members } => {
                        entry.detail(members_count(members.len())).terms(members.iter().map(|member| member.email.clone()))
                    }
                };
                Candidate::new(entry)
            })
            .collect();
        self.inner.candidates.replace(Rc::new(candidates));
        self.inner.suggestions.replace(suggestions);
    }

    /// The account written from (or the event's), whose contacts' cards name the tokens first.
    pub fn set_account(&self, user_id: &str) {
        if self.inner.account.borrow().as_deref() == Some(user_id) {
            return;
        }
        self.inner.account.replace(Some(user_id.to_owned()));
        self.show_tokens();
    }

    /// Draws every token again as it is.
    fn show_tokens(&self) {
        for one in self.inner.tokens.borrow().iter() {
            self.show(&one.widget, &one.wanted, &one.protection, &one.members);
        }
    }

    /// Draws a token, named by the card where its address is on one.
    fn show(&self, widget: &gtk::Box, wanted: &Wanted, protection: &Protection, members: &[Person]) {
        let account = self.inner.account.borrow().clone();
        show_token(widget, wanted, protection, members, self.note(wanted).as_deref(), &crate::card_names::get(), account.as_deref());
    }

    /// A person's token opens their popover in `host` on a click, or Enter or Space with it focused: the card and the
    /// person's actions, Add to Contacts… for an address that is no contact. Its menu stays as it is.
    pub fn open_people_in(&self, host: crate::person_popover::Host) {
        self.inner.people.replace(Some(host));
    }

    /// Opens the person popover of the token `token`, a person's (a group's has none).
    fn open_person(&self, token: &gtk::Box) -> bool {
        let Some(host) = self.inner.people.borrow().clone() else { return false };
        let Some(index) = self.index_of(token) else { return false };
        let Wanted::Person(address) = &self.inner.tokens.borrow()[index].wanted else { return false };
        let whom = crate::person_card::Whom { name: address.name.clone(), address: address.email.clone(), user_id: self.inner.account.borrow().clone(), account_name: None };
        crate::person_popover::open_person(token.upcast_ref(), &host, whom);
        true
    }

    /// Tells which addresses are contacts, so a token of one offers Show Contact.
    pub fn know_contacts(&self, is_contact: impl Fn(&str) -> bool + 'static) {
        self.inner.contacts.replace(Some(Rc::new(is_contact)));
    }

    /// Calls `changed` each time the tokens change (not as one types: text typed is no recipient yet).
    pub fn connect_changed(&self, changed: impl Fn() + 'static) {
        self.inner.changed.borrow_mut().push(Rc::new(changed));
    }

    pub fn grab_focus(&self) {
        self.inner.entry.grab_focus();
    }

    /// Makes a token of an address typed and not yet one: before the draft is saved for the last time.
    pub fn finish(&self) {
        self.tokenize_text();
    }

    // --- Inside.

    fn weak(&self) -> Weak<Inner> {
        Rc::downgrade(&self.inner)
    }

    fn from(weak: &Weak<Inner>) -> Option<Self> {
        weak.upgrade().map(|inner| Self { inner })
    }

    fn emit(&self) {
        let handlers: Vec<Rc<dyn Fn()>> = self.inner.changed.borrow().clone();
        for handler in handlers {
            handler();
        }
    }

    fn follow(&self) {
        let inner = &self.inner;
        let weak = self.weak();
        inner.entry.connect_changed(move |_| {
            if let Some(this) = Self::from(&weak) {
                this.typed();
            }
        });
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = self.weak();
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let Some(this) = Self::from(&weak) else { return glib::Propagation::Proceed };
            this.key(key, modifiers)
        });
        inner.entry.add_controller(keys);
        let focus = gtk::EventControllerFocus::new();
        let weak = self.weak();
        focus.connect_leave(move |_| {
            if let Some(this) = Self::from(&weak) {
                this.inner.popover.popdown();
                this.tokenize_text();
            }
        });
        inner.entry.add_controller(focus);
        let weak = self.weak();
        inner.list.connect_row_activated(move |_, row| {
            if let Some(this) = Self::from(&weak) {
                this.take(row.index());
            }
        });
        // A click in the field's empty room is a click in its text.
        let click = gtk::GestureClick::new();
        let entry = inner.entry.clone();
        click.connect_released(move |gesture, _, x, y| {
            if let Some(root) = gesture.widget()
                && root.pick(x, y, gtk::PickFlags::DEFAULT).is_some_and(|picked| picked == root)
            {
                entry.grab_focus();
            }
        });
        inner.root.add_controller(click);
    }

    /// The field's keys while its text has the focus.
    fn key(&self, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
        let inner = &self.inner;
        let plain = !modifiers.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK);
        let open = inner.popover.is_visible() && !inner.choices.borrow().is_empty();
        let at_start = inner.entry.position() == 0 && inner.entry.selection_bounds().is_none();
        match key {
            gdk::Key::Down | gdk::Key::Up | gdk::Key::Page_Down | gdk::Key::Page_Up if open && plain => {
                let step: i32 = match key {
                    gdk::Key::Down => 1,
                    gdk::Key::Up => -1,
                    gdk::Key::Page_Down => 5,
                    _ => -5,
                };
                self.move_highlight(step);
                glib::Propagation::Stop
            }
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::ISO_Enter if plain && !modifiers.contains(gdk::ModifierType::SHIFT_MASK) => {
                if open {
                    let at = inner.list.selected_row().map_or(0, |row| row.index());
                    self.take(at);
                    glib::Propagation::Stop
                } else if self.tokenize_text() {
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }
            gdk::Key::Escape if open => {
                inner.popover.popdown();
                glib::Propagation::Stop
            }
            gdk::Key::BackSpace | gdk::Key::Left if plain && at_start => {
                if let Some(last) = inner.tokens.borrow().last() {
                    last.widget.grab_focus();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
            _ => glib::Propagation::Proceed,
        }
    }

    /// The text changed: a comma, a semicolon or a line end after addresses makes tokens of them (as typed or
    /// pasted); then the list under the field follows what is left.
    fn typed(&self) {
        let inner = &self.inner;
        if inner.setting.get() {
            return;
        }
        let text = inner.entry.text().to_string();
        if let Some((head, tail)) = split_last(&text) {
            let (found, rest) = recipients::addresses(head);
            if !found.is_empty() {
                for address in found {
                    self.add(Wanted::Person(address));
                }
                let mut left = rest.join(", ");
                if !left.is_empty() {
                    left.push_str(", ");
                }
                left.push_str(tail.trim_start());
                self.set_text(&left);
                self.emit();
            }
        }
        self.show_choices();
    }

    fn set_text(&self, text: &str) {
        let entry = &self.inner.entry;
        self.inner.setting.set(true);
        entry.set_text(text);
        entry.set_position(-1);
        self.inner.setting.set(false);
    }

    /// Makes a token of the text typed when it is an address; gives whether it did.
    fn tokenize_text(&self) -> bool {
        let Some(address) = recipients::address(&self.inner.entry.text()) else { return false };
        self.add(Wanted::Person(address));
        self.set_text("");
        self.inner.popover.popdown();
        self.emit();
        true
    }

    /// The rows for the text typed: the contacts and groups it matches, ranked by the engine, those already in the
    /// field left out; then, last, the address typed if no row is it.
    fn choices(&self, text: &str) -> Vec<Choice> {
        let query = Query::parse(text);
        if text.trim().is_empty() || query.commands_only {
            return Vec::new();
        }
        let suggestions = Rc::clone(&self.inner.suggestions.borrow());
        let candidates = Rc::clone(&self.inner.candidates.borrow());
        let store = quickpick::Store::new();
        let hits = Ranker::new(&store, SystemTime::now()).rank(&query, &candidates);
        let held = self.addresses();
        let held_groups: Vec<String> = self
            .inner
            .tokens
            .borrow()
            .iter()
            .filter_map(|shown| match &shown.wanted {
                Wanted::Group { name, .. } => Some(name.clone()),
                Wanted::Person(_) => None,
            })
            .collect();
        let mut rows: Vec<Choice> = hits
            .iter()
            .filter_map(|hit| hit.entry.id.parse::<usize>().ok().and_then(|at| suggestions.get(at)))
            .filter(|suggestion| match &suggestion.kind {
                SuggestionKind::Person { email, .. } => !held.iter().any(|known| known.eq_ignore_ascii_case(email)),
                SuggestionKind::Group { .. } => !held_groups.contains(&suggestion.name),
            })
            .take(ROWS)
            .cloned()
            .map(Choice::Suggestion)
            .collect();
        if let Some(address) = recipients::address(text) {
            let listed = rows.iter().any(|row| {
                matches!(row, Choice::Suggestion(Suggestion { kind: SuggestionKind::Person { email, .. }, .. })
                    if email.eq_ignore_ascii_case(&address.email))
            });
            if !listed && !held.iter().any(|known| known.eq_ignore_ascii_case(&address.email)) {
                rows.push(Choice::Typed(address));
            }
        }
        rows
    }

    fn show_choices(&self) {
        let inner = &self.inner;
        let rows = self.choices(&inner.entry.text());
        inner.list.remove_all();
        for choice in &rows {
            inner.list.append(&choice_row(choice));
        }
        let any = !rows.is_empty();
        inner.choices.replace(rows);
        if any {
            if let Some(first) = inner.list.row_at_index(0) {
                inner.list.select_row(Some(&first));
            }
            if !inner.popover.is_visible() && inner.entry.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN) {
                inner.popover.popup();
            }
        } else {
            inner.popover.popdown();
        }
    }

    fn move_highlight(&self, step: i32) {
        let inner = &self.inner;
        let count = inner.choices.borrow().len() as i32;
        if count == 0 {
            return;
        }
        let now = inner.list.selected_row().map_or(0, |row| row.index());
        let next = (now + step).clamp(0, count - 1);
        if let Some(row) = inner.list.row_at_index(next) {
            inner.list.select_row(Some(&row));
            // Seen, if the list scrolls.
            if let Some(adjustment) = inner.list.adjustment()
                && let Some(bounds) = row.compute_bounds(&inner.list)
            {
                let (top, bottom) = (f64::from(bounds.y()), f64::from(bounds.y() + bounds.height()));
                if top < adjustment.value() {
                    adjustment.set_value(top);
                } else if bottom > adjustment.value() + adjustment.page_size() {
                    adjustment.set_value(bottom - adjustment.page_size());
                }
            }
        }
    }

    /// Takes the row at `at`: a token of it, the text cleared.
    fn take(&self, at: i32) {
        let Some(choice) = usize::try_from(at).ok().and_then(|at| self.inner.choices.borrow().get(at).cloned()) else { return };
        let wanted = match choice {
            Choice::Typed(address) => Wanted::Person(address),
            Choice::Suggestion(suggestion) => match suggestion.kind {
                SuggestionKind::Person { email, .. } => {
                    let name = if suggestion.name.eq_ignore_ascii_case(&email) { String::new() } else { suggestion.name };
                    Wanted::Person(Address { name, email })
                }
                SuggestionKind::Group { members } => {
                    let total = members.len() as u64;
                    Wanted::Group { name: suggestion.name, members, total }
                }
            },
        };
        self.add(wanted);
        self.set_text("");
        self.inner.popover.popdown();
        self.inner.entry.grab_focus();
        self.emit();
    }

    /// A new token, being checked, unless the field goes to every address of it already.
    fn add(&self, wanted: Wanted) {
        let held = self.addresses();
        let new = |email: &str| !held.iter().any(|known| known.eq_ignore_ascii_case(email));
        let fresh = match &wanted {
            Wanted::Person(address) => new(&address.email),
            Wanted::Group { members, .. } => members.iter().any(|member| new(&member.email)),
        };
        if fresh {
            let members = match &wanted {
                Wanted::Group { members, .. } => members
                    .iter()
                    .map(|member| Person { name: member.name.clone(), email: member.email.clone(), protection: Protection::Checking })
                    .collect(),
                Wanted::Person(_) => Vec::new(),
            };
            self.insert(wanted, Protection::Checking, members);
        }
    }

    /// Puts a token last, before the text.
    fn insert(&self, wanted: Wanted, protection: Protection, members: Vec<Person>) {
        let inner = &self.inner;
        let widget = gtk::Box::builder().spacing(4).focusable(true).valign(gtk::Align::Center).build();
        widget.add_css_class("cera-token");
        self.show(&widget, &wanted, &protection, &members);
        let after = inner.entry.prev_sibling();
        inner.root.insert_child_after(&widget, after.as_ref());
        inner.tokens.borrow_mut().push(Shown { wanted, protection, members, widget: widget.clone() });
        self.follow_token(&widget);
    }

    /// What an attendee's token says of them: their answer, or that they are invited on saving; none for a message's
    /// recipient.
    fn note(&self, wanted: &Wanted) -> Option<String> {
        let answers = self.inner.answers.borrow();
        let answers = answers.as_ref()?;
        Some(match wanted {
            Wanted::Person(address) => {
                let said = answers.get(&address.email.to_lowercase()).cloned().unwrap_or_else(|| "Invited when saved".to_owned());
                if self.is_optional(&address.email) { format!("{said}, optional") } else { said }
            }
            Wanted::Group { .. } => "Each invited when saved".to_owned(),
        })
    }

    fn index_of(&self, widget: &gtk::Box) -> Option<usize> {
        self.inner.tokens.borrow().iter().position(|shown| &shown.widget == widget)
    }

    fn remove(&self, widget: &gtk::Box) {
        let Some(at) = self.index_of(widget) else { return };
        let shown = self.inner.tokens.borrow_mut().remove(at);
        self.inner.root.remove(&shown.widget);
        self.emit();
    }

    /// A token's keys, clicks and menu.
    fn follow_token(&self, widget: &gtk::Box) {
        let keys = gtk::EventControllerKey::new();
        let (weak, token) = (self.weak(), widget.downgrade());
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let (Some(this), Some(token)) = (Self::from(&weak), token.upgrade()) else { return glib::Propagation::Proceed };
            this.token_key(&token, key, modifiers)
        });
        widget.add_controller(keys);
        let click = gtk::GestureClick::builder().button(0).build();
        let (weak, token) = (self.weak(), widget.downgrade());
        click.connect_pressed(move |gesture, _, x, y| {
            let (Some(this), Some(token)) = (Self::from(&weak), token.upgrade()) else { return };
            token.grab_focus();
            // The primary button's press is left to the drag, which needs it too.
            if gesture.current_button() == gdk::BUTTON_SECONDARY {
                this.menu(&token, Some((x, y)));
                gesture.set_state(gtk::EventSequenceState::Claimed);
            }
        });
        // A click with no drag: a person's popover (a drag begun takes the press, and no release comes here).
        let (weak, token) = (self.weak(), widget.downgrade());
        click.connect_released(move |gesture, presses, _, _| {
            let (Some(this), Some(token)) = (Self::from(&weak), token.upgrade()) else { return };
            if gesture.current_button() == gdk::BUTTON_PRIMARY && presses == 1 {
                this.open_person(&token);
            }
        });
        widget.add_controller(click);
        self.drag_token(widget);
        let actions = gio::SimpleActionGroup::new();
        let move_to = gio::SimpleAction::new("move-to", Some(glib::VariantTy::STRING));
        let (weak, token) = (self.weak(), widget.downgrade());
        move_to.connect_activate(move |_, field| {
            let (Some(this), Some(token)) = (Self::from(&weak), token.upgrade()) else { return };
            let Some(field) = field.and_then(|field| field.get::<String>()) else { return };
            if let Some(to) = this.relatives().into_iter().find(|other| field_name(other.field()) == field) {
                this.hand_over(&token, &to, true);
                to.reveal();
            }
        });
        actions.add_action(&move_to);
        for name in ["edit", "copy", "show-contact", "optional", "remove"] {
            let action = gio::SimpleAction::new(name, None);
            let (weak, token) = (self.weak(), widget.downgrade());
            action.connect_activate(move |action, _| {
                let (Some(this), Some(token)) = (Self::from(&weak), token.upgrade()) else { return };
                match action.name().as_str() {
                    "edit" => this.edit(&token),
                    "copy" => this.copy(&token),
                    "show-contact" => this.show_contact(&token),
                    "optional" => {
                        if let Some(Wanted::Person(address)) = this.index_of(&token).map(|at| this.inner.tokens.borrow()[at].wanted.clone()) {
                            this.make_optional(&address.email, !this.is_optional(&address.email));
                        }
                    }
                    _ => {
                        this.remove(&token);
                        this.inner.entry.grab_focus();
                    }
                }
            });
            actions.add_action(&action);
        }
        widget.insert_action_group("token", Some(&actions));
    }

    fn token_key(&self, token: &gtk::Box, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
        let tokens: Vec<gtk::Box> = self.inner.tokens.borrow().iter().map(|shown| shown.widget.clone()).collect();
        let Some(at) = tokens.iter().position(|widget| widget == token) else { return glib::Propagation::Proceed };
        let plain = !modifiers.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK | gdk::ModifierType::SUPER_MASK);
        match key {
            gdk::Key::BackSpace | gdk::Key::Delete | gdk::Key::KP_Delete if plain => {
                // Delete goes on to the token after; Backspace, and a last token, back to the text.
                let after = (key != gdk::Key::BackSpace).then(|| tokens.get(at + 1).cloned()).flatten();
                self.remove(token);
                match after {
                    Some(widget) => widget.grab_focus(),
                    None => self.inner.entry.grab_focus(),
                };
                glib::Propagation::Stop
            }
            gdk::Key::Left if plain => {
                if let Some(before) = at.checked_sub(1).and_then(|at| tokens.get(at)) {
                    before.grab_focus();
                }
                glib::Propagation::Stop
            }
            gdk::Key::Right if plain => {
                match tokens.get(at + 1) {
                    Some(after) => after.grab_focus(),
                    None => self.inner.entry.grab_focus(),
                };
                glib::Propagation::Stop
            }
            gdk::Key::Menu => {
                self.menu(token, None);
                glib::Propagation::Stop
            }
            // As a name's button: Enter or Space opens the person's popover.
            gdk::Key::Return | gdk::Key::KP_Enter | gdk::Key::space if plain && self.open_person(token) => glib::Propagation::Stop,
            gdk::Key::F10 if modifiers.contains(gdk::ModifierType::SHIFT_MASK) => {
                self.menu(token, None);
                glib::Propagation::Stop
            }
            _ => {
                // A letter typed on a token goes to the text.
                if plain && let Some(letter) = key.to_unicode().filter(|letter| !letter.is_control()) {
                    let entry = &self.inner.entry;
                    entry.grab_focus();
                    let mut at = entry.text().chars().count() as i32;
                    entry.insert_text(&letter.to_string(), &mut at);
                    entry.set_position(-1);
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            }
        }
    }

    /// The token's menu: Edit, Copy Address, Show Contact (for a person who is a contact), Move to, Remove.
    fn menu(&self, token: &gtk::Box, at: Option<(f64, f64)>) {
        let Some(index) = self.index_of(token) else { return };
        let (group, contact, contact_email) = match &self.inner.tokens.borrow()[index].wanted {
            Wanted::Group { .. } => (true, None, None),
            Wanted::Person(address) => (false, self.is_contact(&address.email).then(|| address.email.clone()), Some(address.email.clone())),
        };
        let model = gio::Menu::new();
        let first = gio::Menu::new();
        first.append(Some("Edit"), Some("token.edit"));
        first.append(Some(if group { "Copy Addresses" } else { "Copy Address" }), Some("token.copy"));
        if contact.is_some() {
            first.append(Some("Show Contact"), Some("token.show-contact"));
        }
        // An event's attendee: the role Proton keeps for each (Make Optional, Make Required).
        if self.inner.answers.borrow().is_some()
            && let Some(email) = &contact_email
        {
            first.append(Some(if self.is_optional(email) { "Make Required" } else { "Make Optional" }), Some("token.optional"));
        }
        model.append_section(None, &first);
        // Move to the composer's other fields: the keys' way to what a drag does.
        let moves = gio::Menu::new();
        for other in self.relatives() {
            let name = field_name(other.field());
            let item = gio::MenuItem::new(Some(&format!("Move to {name}")), None);
            item.set_action_and_target_value(Some("token.move-to"), Some(&name.to_variant()));
            moves.append_item(&item);
        }
        model.append_section(None, &moves);
        let last = gio::Menu::new();
        last.append(Some("Remove"), Some("token.remove"));
        model.append_section(None, &last);
        let popover = gtk::PopoverMenu::from_model(Some(&model));
        popover.set_parent(token);
        popover.set_has_arrow(false);
        if let Some((x, y)) = at {
            popover.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
        }
        popover.connect_closed(|popover| {
            let popover = popover.clone();
            glib::idle_add_local_once(move || popover.unparent());
        });
        popover.popup();
    }

    /// Edit: the token back as text, to change and finish again.
    fn edit(&self, token: &gtk::Box) {
        let Some(at) = self.index_of(token) else { return };
        let wanted = self.inner.tokens.borrow()[at].wanted.clone();
        let text = match &wanted {
            Wanted::Person(address) => written(address),
            Wanted::Group { members, .. } => members.iter().map(written).collect::<Vec<_>>().join(", "),
        };
        self.remove(token);
        self.inner.entry.grab_focus();
        self.set_text(&text);
        self.show_choices();
    }

    /// The composer's other recipient fields, in their order.
    fn relatives(&self) -> Vec<Recipients> {
        let family = Rc::clone(&self.inner.family.borrow());
        let family = family.borrow();
        family.iter().filter_map(Self::from).filter(|other| !Rc::ptr_eq(&other.inner, &self.inner)).collect()
    }

    /// Whether `other` is a field of the same composer as this one.
    fn is_relative(&self, other: &Inner) -> bool {
        self.inner.family.borrow().borrow().iter().any(|field| std::ptr::eq(field.as_ptr(), other))
    }

    /// Shows the field's row, which may be folded away (Cc and Bcc until asked for).
    fn reveal(&self) {
        if let Some(row) = self.inner.root.parent() {
            row.set_visible(true);
        }
    }

    /// Puts the token `token` of this field into `to` as it is, its state kept, unless `to` goes to every address
    /// of it already; taken out of this field when `moving`.
    fn hand_over(&self, token: &gtk::Box, to: &Recipients, moving: bool) {
        let Some(at) = self.index_of(token) else { return };
        let (wanted, protection, members) = {
            let tokens = self.inner.tokens.borrow();
            let shown = &tokens[at];
            (shown.wanted.clone(), shown.protection.clone(), shown.members.clone())
        };
        let held = to.addresses();
        let new = |email: &str| !held.iter().any(|known| known.eq_ignore_ascii_case(email));
        let fresh = match &wanted {
            Wanted::Person(address) => new(&address.email),
            Wanted::Group { members, .. } => members.iter().any(|member| new(&member.email)),
        };
        if fresh {
            to.insert(wanted, protection, members);
            to.emit();
        }
        if moving {
            self.remove(token);
        }
    }

    /// A token can be dragged: to another field, another composer, or out as text.
    fn drag_token(&self, widget: &gtk::Box) {
        let source = gtk::DragSource::builder().actions(gdk::DragAction::MOVE | gdk::DragAction::COPY).build();
        let (weak, token) = (self.weak(), widget.downgrade());
        source.connect_prepare(move |_, _, _| {
            let (this, token) = (Self::from(&weak)?, token.upgrade()?);
            let at = this.index_of(&token)?;
            let text = match &this.inner.tokens.borrow()[at].wanted {
                Wanted::Person(address) => written(address),
                Wanted::Group { members, .. } => members.iter().map(written).collect::<Vec<_>>().join(", "),
            };
            DRAGGED.with(|dragged| dragged.replace(Some(Dragged { from: Rc::downgrade(&this.inner), widget: token, text: text.clone() })));
            Some(gdk::ContentProvider::for_value(&text.to_value()))
        });
        let (weak, token) = (self.weak(), widget.downgrade());
        source.connect_drag_begin(move |_, drag| {
            let (Some(this), Some(token)) = (Self::from(&weak), token.upgrade()) else { return };
            // The drag's icon is a copy of the token as it shows, while the token itself stays faint where it was.
            if let Some(at) = this.index_of(&token) {
                let tokens = this.inner.tokens.borrow();
                let shown = &tokens[at];
                let copy = gtk::Box::builder().spacing(4).build();
                copy.add_css_class("cera-token");
                this.show(&copy, &shown.wanted, &shown.protection, &shown.members);
                gtk::DragIcon::for_drag(drag).set_child(Some(&copy));
            }
            token.add_css_class("dragged");
        });
        let token = widget.downgrade();
        source.connect_drag_end(move |_, _, _| {
            if let Some(token) = token.upgrade() {
                token.remove_css_class("dragged");
            }
            DRAGGED.with(|dragged| dragged.take());
        });
        widget.add_controller(source);
    }

    /// The field takes drops: a token from another field (moved, or copied with Ctrl or from another composer), and
    /// address text from elsewhere, as tokens. Before the text in it, which would take the text as typed.
    fn take_drops(&self) {
        let target = gtk::DropTarget::new(String::static_type(), gdk::DragAction::MOVE | gdk::DragAction::COPY);
        target.set_propagation_phase(gtk::PropagationPhase::Capture);
        let weak = self.weak();
        let decide = move |target: &gtk::DropTarget| -> gdk::DragAction {
            let Some(this) = Self::from(&weak) else { return gdk::DragAction::empty() };
            DRAGGED.with(|dragged| match &*dragged.borrow() {
                // A token dropped back on its own field does nothing, so it shows no drop.
                Some(dragged) if std::ptr::eq(dragged.from.as_ptr(), Rc::as_ptr(&this.inner)) => gdk::DragAction::empty(),
                Some(dragged) if this.is_relative_ptr(&dragged.from) && !copying(target) => gdk::DragAction::MOVE,
                _ => gdk::DragAction::COPY,
            })
        };
        let enter = decide.clone();
        target.connect_enter(move |target, _, _| enter(target));
        target.connect_motion(move |target, _, _| decide(target));
        let weak = self.weak();
        target.connect_drop(move |target, value, _, _| {
            let (Some(this), Ok(text)) = (Self::from(&weak), value.get::<String>()) else { return false };
            let dragged = DRAGGED.with(|dragged| {
                dragged.borrow().as_ref().filter(|dragged| dragged.text == text).map(|dragged| (dragged.from.clone(), dragged.widget.clone()))
            });
            match dragged {
                Some((from, widget)) => {
                    let Some(from) = Self::from(&from) else { return false };
                    if Rc::ptr_eq(&from.inner, &this.inner) {
                        return false;
                    }
                    let moving = this.is_relative(&from.inner) && !copying(target);
                    from.hand_over(&widget, &this, moving);
                }
                None => {
                    let (found, _) = recipients::addresses(&text);
                    if found.is_empty() {
                        return false;
                    }
                    for address in found {
                        this.add(Wanted::Person(address));
                    }
                    this.emit();
                }
            }
            this.inner.entry.grab_focus();
            true
        });
        self.inner.root.add_controller(target);
    }

    fn is_relative_ptr(&self, other: &Weak<Inner>) -> bool {
        other.upgrade().is_some_and(|other| self.is_relative(&other))
    }

    /// Whether `address` is a contact of an open account.
    fn is_contact(&self, address: &str) -> bool {
        self.inner.contacts.borrow().as_ref().is_some_and(|is_contact| is_contact(address))
    }

    /// Show Contact: the Contacts window, at the person's card.
    fn show_contact(&self, token: &gtk::Box) {
        let Some(at) = self.index_of(token) else { return };
        if let Wanted::Person(address) = &self.inner.tokens.borrow()[at].wanted {
            crate::contacts::show_address(&address.email);
        }
    }

    fn copy(&self, token: &gtk::Box) {
        let Some(at) = self.index_of(token) else { return };
        let text = match &self.inner.tokens.borrow()[at].wanted {
            Wanted::Person(address) => address.email.clone(),
            Wanted::Group { members, .. } => members.iter().map(|member| member.email.clone()).collect::<Vec<_>>().join(", "),
        };
        token.clipboard().set_text(&text);
    }
}

/// A field's name, as its label and the token menu's Move to say it.
fn field_name(field: Field) -> &'static str {
    match field {
        Field::To => "To",
        Field::Cc => "Cc",
        Field::Bcc => "Bcc",
    }
}

/// Whether a drop is a copy: Ctrl held (GNOME's copy key, `docs/design/drag-and-drop.md`, rule 2), read from the
/// drop's own event or else from the keyboard, since the drop may come without its modifiers.
fn copying(target: &gtk::DropTarget) -> bool {
    let from_event = target.current_event_state();
    let from_keyboard = target
        .widget()
        .and_then(|widget| widget.display().default_seat())
        .and_then(|seat| seat.keyboard())
        .map(|keyboard| keyboard.modifier_state())
        .unwrap_or_else(gdk::ModifierType::empty);
    (from_event | from_keyboard).contains(gdk::ModifierType::CONTROL_MASK)
}

/// An address as one would type it: "Anna Berg <anna@example.com>", or the address alone.
fn written(address: &Address) -> String {
    if address.name.is_empty() { address.email.clone() } else { format!("{} <{}>", address.name, address.email) }
}

fn members_count(count: usize) -> String {
    if count == 1 { "1 member".to_owned() } else { format!("{count} members") }
}

/// `text` split at its last comma, semicolon or line end outside quotes and angle brackets, if it has one.
fn split_last(text: &str) -> Option<(&str, &str)> {
    let (mut quoted, mut angled) = (false, false);
    let mut last = None;
    for (at, c) in text.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '<' if !quoted => angled = true,
            '>' if !quoted => angled = false,
            ',' | ';' | '\n' | '\r' if !quoted && !angled => last = Some(at),
            _ => {}
        }
    }
    last.map(|at| (&text[..at], &text[at + 1..]))
}

/// A token as it shows: the lock, the warning or the error at its start, or a spinner while being checked; the name
/// (the card's where the address is on one, `names` looked up in `account` first; else the name given, or the address);
/// dimmed while being checked or not checked; the address and how mail to it goes in its tooltip.
fn show_token(widget: &gtk::Box, wanted: &Wanted, protection: &Protection, members: &[Person], note: Option<&str>, names: &CardNames, account: Option<&str>) {
    while let Some(child) = widget.first_child() {
        widget.remove(&child);
    }
    // A person by the card's name; what the message will say stays the name given (`written`).
    let named = |address: &Address| names.name(account, &address.name, &address.email);
    // An event's attendee: their name and answer, mail's protection not asked for.
    if let Some(note) = note {
        let (title, detail) = match wanted {
            Wanted::Person(address) if named(address).is_empty() => (address.email.clone(), address.email.clone()),
            Wanted::Person(address) => (named(address), written(address)),
            Wanted::Group { name, members, .. } => (format!("{name} ({})", members.len()), members.iter().map(written).collect::<Vec<_>>().join("\n")),
        };
        widget.append(&gtk::Label::builder().label(&title).ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(32).build());
        let answer = gtk::Label::builder().label(note).css_classes(["dimmed", "caption"]).build();
        widget.append(&answer);
        widget.set_tooltip_text(Some(&format!("{detail}\n{note}")));
        for name in ["waiting", "invalid"] {
            widget.remove_css_class(name);
        }
        widget.update_property(&[gtk::accessible::Property::Label(&format!("{title}, {note}"))]);
        return;
    }
    let icon = match protection {
        Protection::EndToEnd { .. } | Protection::PasswordProtected => Some(("channel-secure-symbolic", "lock")),
        Protection::Problem(_) => Some(("dialog-warning-symbolic", "warning")),
        Protection::Invalid(_) => Some(("dialog-error-symbolic", "error")),
        Protection::Checking | Protection::NotChecked | Protection::Plain { .. } => None,
    };
    if *protection == Protection::Checking {
        widget.append(&adw::Spinner::builder().width_request(12).height_request(12).build());
    } else if let Some((name, class)) = icon {
        let image = gtk::Image::from_icon_name(name);
        image.add_css_class(class);
        widget.append(&image);
    }
    let (title, detail) = match wanted {
        Wanted::Person(address) if named(address).is_empty() => (address.email.clone(), address.email.clone()),
        Wanted::Person(address) => (named(address), written(address)),
        Wanted::Group { name, members: wanted, .. } => {
            let detail = if members.is_empty() {
                wanted.iter().map(written).collect::<Vec<_>>().join("\n")
            } else {
                members.iter().map(|member| format!("{}: {}", member.email, member.protection.words())).collect::<Vec<_>>().join("\n")
            };
            (format!("{name} ({})", wanted.len()), detail)
        }
    };
    widget.append(&gtk::Label::builder().label(&title).ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(32).build());
    let tooltip = match wanted {
        Wanted::Group { .. } => detail,
        Wanted::Person(_) => format!("{detail}\n{}", protection.words()),
    };
    widget.set_tooltip_text(Some(&tooltip));
    for name in ["waiting", "invalid"] {
        widget.remove_css_class(name);
    }
    match protection {
        Protection::Checking | Protection::NotChecked => widget.add_css_class("waiting"),
        Protection::Invalid(_) => widget.add_css_class("invalid"),
        _ => {}
    }
    let spoken = format!("{title}, {}", protection.words());
    widget.update_property(&[gtk::accessible::Property::Label(&spoken)]);
}

/// A row under the field: the name, the address under it, and its kind, dimly, at the end.
fn choice_row(choice: &Choice) -> gtk::ListBoxRow {
    let (title, detail, kind) = match choice {
        Choice::Suggestion(suggestion) => match &suggestion.kind {
            SuggestionKind::Person { email, .. } => {
                let title = if suggestion.name.is_empty() { email.clone() } else { suggestion.name.clone() };
                let detail = (!title.eq_ignore_ascii_case(email)).then(|| email.clone());
                (title, detail, "Person")
            }
            SuggestionKind::Group { members } => (suggestion.name.clone(), Some(members_count(members.len())), "Group"),
        },
        Choice::Typed(address) if address.name.is_empty() => (address.email.clone(), None, "Address"),
        Choice::Typed(address) => (address.name.clone(), Some(address.email.clone()), "Address"),
    };
    let title_label = gtk::Label::builder().label(&title).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).valign(gtk::Align::Center).build();
    texts.append(&title_label);
    if let Some(detail) = &detail {
        let label = gtk::Label::builder().label(detail).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        label.add_css_class("dimmed");
        label.add_css_class("caption");
        texts.append(&label);
    }
    let kind_label = gtk::Label::new(Some(kind));
    kind_label.add_css_class("dimmed");
    kind_label.add_css_class("caption");
    let row_box = gtk::Box::builder().spacing(12).build();
    row_box.append(&texts);
    row_box.append(&kind_label);
    let row = gtk::ListBoxRow::builder().child(&row_box).focusable(false).build();
    let spoken = [Some(title.as_str()), detail.as_deref(), Some(kind)].into_iter().flatten().collect::<Vec<_>>().join(", ");
    row.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    row
}

#[cfg(test)]
mod tests {
    use super::split_last;

    #[test]
    fn a_separator_inside_a_name_is_no_separator() {
        assert_eq!(split_last("anna@example.com, bo"), Some(("anna@example.com", " bo")));
        assert_eq!(split_last("\"Berg, Anna\" <anna@example.com>"), None);
        assert_eq!(split_last("a@x.ch; b@x.ch\n"), Some(("a@x.ch; b@x.ch", "")));
        assert_eq!(split_last("anna"), None);
    }

    /// An attendee is made optional or required again, as the web calendar's participant row does, and the token says
    /// it; the field says it changed, which is what makes the form's Save find a change to write.
    #[test]
    fn an_attendee_is_made_optional_and_required_again() {
        crate::gtk_test::run("an_attendee_is_made_optional_and_required_again", || {
            use adw::prelude::*;
            let anna = cera_core::recipients::Address { name: "Anna Berg".to_owned(), email: "Anna@example.com".to_owned() };
            let field = super::Recipients::attendees("Attendees", &[(anna, "Going".to_owned())]);
            let changes = std::rc::Rc::new(std::cell::Cell::new(0));
            let counted = std::rc::Rc::clone(&changes);
            field.connect_changed(move || counted.set(counted.get() + 1));
            let token = field.inner.tokens.borrow()[0].widget.clone();
            let said = |token: &gtk::Box| token.tooltip_text().map(|words| words.to_string()).unwrap_or_default();
            assert!(!field.is_optional("anna@example.com") && said(&token).ends_with("Going"));
            field.make_optional("anna@example.com", true);
            assert!(field.is_optional("ANNA@example.com"), "by address, whatever its case");
            assert!(said(&token).ends_with("Going, optional"), "{}", said(&token));
            assert_eq!(changes.get(), 1);
            field.make_optional("anna@example.com", false);
            assert!(!field.is_optional("anna@example.com") && said(&token).ends_with("Going"));
            // As the event holds them.
            field.set_optional(&["Anna@Example.com".to_owned()]);
            assert!(said(&token).ends_with("Going, optional"));
        });
    }

    /// A person's token opens their popover, as a name does: on Enter (and a click, which calls the same), the card at
    /// its top and Add to Contacts… for an address that is no contact. A token in a field with no window to act in
    /// opens nothing, and the key goes on.
    #[test]
    fn a_person_s_token_opens_their_popover() {
        crate::gtk_test::run("a_person_s_token_opens_their_popover", || {
            use adw::prelude::*;
            let field = super::Recipients::attendees("Attendees", &[]);
            field.add_attendee(cera_core::recipients::Address { name: "Anna Berg".to_owned(), email: "anna@example.com".to_owned() });
            let window = gtk::Window::builder().child(field.widget()).build();
            window.present();
            let token = field.inner.tokens.borrow()[0].widget.clone();
            let none = gtk::gdk::ModifierType::empty();
            assert_eq!(field.token_key(&token, gtk::gdk::Key::Return, none), gtk::glib::Propagation::Proceed, "no window to act in");
            field.open_people_in(crate::person_popover::Host::elsewhere(Vec::new, |_| {}));
            assert_eq!(field.token_key(&token, gtk::gdk::Key::Return, none), gtk::glib::Propagation::Stop);
            let context = gtk::glib::MainContext::default();
            let until = std::time::Instant::now() + std::time::Duration::from_secs(5);
            let popover = loop {
                if let Some(popover) = token.last_child().and_downcast::<gtk::Popover>() {
                    break popover;
                }
                assert!(std::time::Instant::now() < until, "the popover opened");
                context.iteration(false);
            };
            let content = popover.child().and_downcast::<gtk::Box>().expect("the popover's column");
            assert!(content.first_child().is_some_and(|card| card.has_css_class("cera-person-card")), "the card at the top");
            let list = content.last_child().and_downcast::<gtk::ListBox>().expect("the actions");
            let mut ids = Vec::new();
            while let Some(row) = list.row_at_index(i32::try_from(ids.len()).expect("a few")) {
                ids.push(row.widget_name().to_string());
            }
            assert!(ids.iter().any(|id| id == "act:add-contact"), "{ids:?}");
            popover.popdown();
            window.close();
        });
    }
}
