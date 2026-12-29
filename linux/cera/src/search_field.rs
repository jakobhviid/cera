//! The Mail window's search field (DESIGN.md, "Search"), shown on demand over the list by the search button in the
//! list's header (`crate::search_toggle`), and kept shown while it holds words or chips: its tokens as chips before the
//! words, and as one types Go To's message mode under it, the suggestions of `cera_core::finding` on the one list of
//! every list on the engine ([`RowList`]) in a popover. The first row, highlighted from the start, is "Search Mail for
//! “…”": Return lists every result, as it always has. ↓ reaches the tokens ("From: Anna Berg", Enter adds it in place
//! of the words) and the messages already on this computer (Enter opens one), then what the content index finds;
//! Proton's matches come below them once typing rests, appended, so nothing moves under the highlight. Each source
//! is asked through the core's one search over them (`cera_core::searching`): a message found by both is one row,
//! and each message row says where it was found in its tooltip ("Found on this computer", "Found at Proton"). The
//! line under the list says what is awaited.
//!
//! **The test** for the suggestions, as for every list on the engine: from what is on the screen, can the person tell
//! exactly what Enter will do, without remembering anything done earlier in the list? Enter (or a click) is the only
//! key that acts on a row; ↑, ↓, Page Up, Page Down, Home and End move the highlight; Escape clears the field, hides it and
//! gives the place back, the focus going to the list (one Escape does all of it); Backspace at the field's start takes the last token off.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::finding::{self, Found, Gathered, Pace, Pacer, Pick, Query, Said, Scope, Sources, Suggested, Token};
use cera_core::mail::MessageRow;
use cera_core::searching::{self, Merged, Origin, Part, Source};
use gtk::{gdk, glib};
use jiff::Zoned;

use crate::goto::{RowList, Shown};
use crate::search_toggle::{self, SearchToggle};
use crate::tasks;

/// An account a search covers: its place among the window's open accounts, the account, the place searched in it
/// (none for every mailbox), its Proton user ID, and its label (shown on rows when several are searched).
#[derive(Clone)]
pub struct Target {
    pub opened: usize,
    pub account: Arc<OpenAccount>,
    pub place: Option<u64>,
    pub user_id: String,
    pub label: String,
    /// The account's places as last read, for the Folder and Label tokens.
    pub places: cera_core::places::Places,
}

impl Target {
    /// This account's part in the core's search for `query`, as the `at`th account searched; none when it is not
    /// searched for it (another account's token, or no place of the name a Folder or Label token gives).
    pub fn part(&self, at: usize, query: &Query) -> Option<Part> {
        Part::of(at, Arc::clone(&self.account), &self.user_id, &self.places, self.place, query)
    }

    /// Where this account looks for `query`: its scope's place, or the place a Folder or Label token names; none when
    /// the account has no place of that name, so it is not asked.
    pub fn searched(&self, query: &Query) -> Option<Option<u64>> {
        match finding::searched(query, &self.places, self.place) {
            finding::Searched::In(place) => Some(place),
            finding::Searched::Nowhere => None,
        }
    }
}

/// Where a search looks now: the accounts and the scope.
#[derive(Clone)]
pub struct Targets {
    pub accounts: Vec<Target>,
    pub scope: Scope,
}

/// Opens a message found, in the account searched it was found in.
pub type Opens = Box<dyn Fn(&Target, MessageRow)>;

/// What the window does for the field.
pub struct Hooks {
    /// Where a search looks now.
    pub targets: Box<dyn Fn() -> Targets>,
    /// Lists every result of the query (Return, the first row).
    pub search: Box<dyn Fn(Query)>,
    /// The field was emptied: the place comes back.
    pub cleared: Box<dyn Fn()>,
    /// Escape: the focus goes to the list.
    pub leave: Box<dyn Fn()>,
    /// Opens a message found in an account searched.
    pub open: Opens,
    /// Says something in a toast.
    pub toast: Box<dyn Fn(&str)>,
}

/// Proton's answer to one pause: each account's matches, or why it gave none.
type Answer = Rc<Vec<(usize, Result<Vec<Found>, Said>)>>;

/// How long typing rests before the content index is searched (Search Message Content on), shorter than Proton's.
const CONTENT_REST: std::time::Duration = std::time::Duration::from_millis(120);

/// Each searched account's content index matches, by its place among the targets.
type ContentMatches = Vec<(usize, Vec<Found>)>;

struct Inner {
    bar: gtk::Box,
    chips: gtk::Box,
    entry: gtk::SearchEntry,
    popover: gtk::Popover,
    list: RowList,
    footer: gtk::Label,
    hooks: Hooks,
    tokens: RefCell<Vec<Token>>,
    /// What Enter on each row shown does, in the list's order.
    picks: RefCell<Vec<Pick>>,
    suggested: RefCell<Suggested>,
    /// What was gathered on this computer as the suggestions opened, and for which targets.
    gathered: RefCell<Option<(Vec<String>, Vec<Gathered>)>>,
    /// Counts the gatherings, so an older one's answer is dropped.
    gathering: Cell<u64>,
    targets: RefCell<Option<Targets>>,
    pacer: RefCell<Pacer<Answer>>,
    /// The text was set by the window, not typed: no suggestions for it.
    quiet: Cell<bool>,
    /// What each account's content index (Search Message Content) matched, for which query: none for an account
    /// with it off. Read from the store as one types, no request.
    content: RefCell<Option<(String, ContentMatches)>>,
    /// Every message the rows show, each once, with where it was found: the core's one search over the sources.
    merged: RefCell<Merged>,
    /// The button and the revealer that show the field on demand, in the Mail window; none where it is always shown
    /// (Go To's message mode).
    toggle: RefCell<Option<SearchToggle>>,
    /// The window is showing or hiding the field itself, not the person: no focus taken, nothing dismissed.
    moving: Cell<bool>,
}

/// The field, kept for the window's life; cloning it shares it.
#[derive(Clone)]
pub struct SearchField {
    inner: Rc<Inner>,
}

impl SearchField {
    pub fn new(hooks: Hooks) -> Self {
        let entry = gtk::SearchEntry::builder()
            .placeholder_text("Search Mail")
            .tooltip_text(crate::tooltips::mail("search-messages", "Search Mail"))
            .hexpand(true)
            .build();
        let chips = gtk::Box::builder().spacing(4).visible(false).build();
        let bar = gtk::Box::builder().spacing(6).margin_start(6).margin_end(6).margin_bottom(6).build();
        bar.append(&chips);
        bar.append(&entry);
        let list = RowList::new("Suggestions");
        list.widget().set_propagate_natural_height(true);
        list.widget().set_max_content_height(420);
        list.widget().set_vexpand(false);
        let footer = gtk::Label::builder()
            .xalign(0.0)
            .wrap(true)
            .margin_start(12)
            .margin_end(12)
            .margin_top(4)
            .margin_bottom(6)
            .visible(false)
            .build();
        footer.add_css_class("dimmed");
        footer.add_css_class("caption");
        let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        column.append(list.widget());
        column.append(&footer);
        let popover = gtk::Popover::builder()
            .child(&column)
            .autohide(false)
            .has_arrow(false)
            .position(gtk::PositionType::Bottom)
            .can_focus(false)
            .build();
        popover.set_parent(&bar);
        // A popover's parent must let it go before it goes itself.
        {
            let popover = popover.downgrade();
            bar.connect_destroy(move |_| {
                if let Some(popover) = popover.upgrade() {
                    popover.unparent();
                }
            });
        }
        let inner = Rc::new(Inner {
            bar,
            chips,
            entry,
            popover,
            list,
            footer,
            hooks,
            tokens: RefCell::default(),
            picks: RefCell::default(),
            suggested: RefCell::default(),
            gathered: RefCell::default(),
            gathering: Cell::new(0),
            targets: RefCell::default(),
            pacer: RefCell::default(),
            quiet: Cell::new(false),
            content: RefCell::new(None),
            merged: RefCell::default(),
            toggle: RefCell::new(None),
            moving: Cell::new(false),
        });
        let field = SearchField { inner };
        field.connect();
        field
    }

    /// The bar: the chips and the field.
    pub fn widget(&self) -> &gtk::Box {
        &self.inner.bar
    }

    pub fn entry(&self) -> &gtk::SearchEntry {
        &self.inner.entry
    }

    /// What the field asks: its words and tokens.
    pub fn query(&self) -> Query {
        Query { words: self.inner.entry.text().to_string(), tokens: self.inner.tokens.borrow().clone() }
    }

    /// Puts `query` in the field without suggesting anything for it: a search the window starts itself (Go To's last
    /// row, a person's Show Mail).
    pub fn set_quietly(&self, query: &Query) {
        self.inner.quiet.set(true);
        self.inner.tokens.replace(query.tokens.clone());
        self.draw_chips();
        self.inner.entry.set_text(&query.words);
        self.inner.quiet.set(false);
        self.hide();
        // A search with words or chips is in sight, whoever started it.
        if !query.is_empty() {
            self.slide(true);
        }
    }

    /// Empties the field, quietly, and hides it: the search is over.
    pub fn clear(&self) {
        self.set_quietly(&Query::default());
        self.slide(false);
    }

    /// Takes `toggle`, the button and the revealer that show the field on demand: the button shows it with the focus in
    /// it, and hides it as Escape does.
    pub fn attach_toggle(&self, toggle: SearchToggle) {
        let field = self.clone();
        toggle.connect_changed(move |shown| {
            if field.inner.moving.get() {
                return;
            }
            if shown {
                search_toggle::focus(&field.inner.entry);
            } else {
                field.dismiss();
            }
        });
        self.inner.toggle.replace(Some(toggle));
    }

    /// Shows the field, where it is shown on demand, and gives it the focus with its words selected.
    pub fn reveal(&self) {
        if let Some(toggle) = &*self.inner.toggle.borrow() {
            toggle.show();
        }
        search_toggle::focus(&self.inner.entry);
    }

    /// Shows or hides the field for the window, with no focus moved.
    fn slide(&self, shown: bool) {
        let toggle = self.inner.toggle.borrow().clone();
        if let Some(toggle) = toggle {
            self.inner.moving.set(true);
            if shown { toggle.show() } else { toggle.hide() }
            self.inner.moving.set(false);
        }
    }

    /// The suggestions closed.
    pub fn hide(&self) {
        self.inner.popover.popdown();
        self.inner.pacer.borrow_mut().listed();
    }

    fn connect(&self) {
        let inner = &self.inner;
        // The rows follow every change at once (`changed`, not the field's late `search-changed`), so Return always
        // acts on the rows of the text in the field (DESIGN.md, "What Go To is for, and its rules", 7).
        {
            let field = self.clone();
            inner.entry.connect_changed(move |_| field.changed());
        }
        {
            let field = self.clone();
            inner.entry.connect_activate(move |_| field.enter());
        }
        // Escape is the field's own: it clears the field and gives the place back.
        {
            let field = self.clone();
            inner.entry.connect_stop_search(move |_| field.escape());
        }
        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        {
            let field = self.clone();
            keys.connect_key_pressed(move |_, key, _, modifiers| {
                let inner = &field.inner;
                if key == gdk::Key::Escape {
                    field.escape();
                    return glib::Propagation::Stop;
                }
                if key == gdk::Key::BackSpace
                    && inner.entry.position() == 0
                    && inner.entry.text().is_empty()
                    && !inner.tokens.borrow().is_empty()
                    && !modifiers.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK)
                {
                    inner.tokens.borrow_mut().pop();
                    field.draw_chips();
                    field.changed();
                    return glib::Propagation::Stop;
                }
                if inner.popover.is_visible() && inner.list.step(key, modifiers) {
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
        }
        inner.entry.add_controller(keys);
        {
            let field = self.clone();
            inner.list.connect_activate(move |at| field.act(at));
        }
        // The suggestions close when the focus leaves the field (a click elsewhere, Tab).
        let focus = gtk::EventControllerFocus::new();
        {
            let field = self.clone();
            focus.connect_leave(move |_| {
                let field = field.clone();
                glib::timeout_add_local_once(std::time::Duration::from_millis(150), move || {
                    let entry = &field.inner.entry;
                    let inside = entry.has_focus() || entry.delegate().is_some_and(|inner| inner.has_focus());
                    if !inside {
                        field.hide();
                    }
                });
            });
        }
        inner.entry.add_controller(focus);
    }

    /// The tokens as chips before the words, each with its × to take it off.
    fn draw_chips(&self) {
        let inner = &self.inner;
        while let Some(child) = inner.chips.first_child() {
            inner.chips.remove(&child);
        }
        let tokens = inner.tokens.borrow().clone();
        for (at, token) in tokens.iter().enumerate() {
            let chip = gtk::Box::builder().spacing(2).valign(gtk::Align::Center).build();
            chip.add_css_class("cera-token");
            chip.append(&gtk::Label::new(Some(&token.words())));
            let remove = gtk::Button::builder()
                .icon_name("window-close-symbolic")
                .tooltip_text(format!("Remove {}", token.words()))
                .valign(gtk::Align::Center)
                .build();
            remove.add_css_class("flat");
            remove.add_css_class("circular");
            remove.set_size_request(20, 20);
            let field = self.clone();
            remove.connect_clicked(move |_| {
                {
                    let mut tokens = field.inner.tokens.borrow_mut();
                    if at < tokens.len() {
                        tokens.remove(at);
                    }
                }
                field.draw_chips();
                field.inner.entry.grab_focus();
                field.changed();
            });
            chip.append(&remove);
            inner.chips.append(&chip);
        }
        inner.chips.set_visible(!tokens.is_empty());
        inner.entry.set_placeholder_text(Some(if tokens.is_empty() { "Search Mail" } else { "Add words" }));
    }

    /// The field changed: the suggestions for it, at once from this computer, Proton's once typing rests.
    fn changed(&self) {
        let inner = &self.inner;
        if inner.quiet.get() {
            return;
        }
        let query = self.query();
        if query.is_empty() {
            self.hide();
            (inner.hooks.cleared)();
            return;
        }
        // A Folder or Label token put in or taken off makes what is searched on this computer another place's:
        // gathered again as the suggestions open (rule 7), the rows meanwhile as they were.
        if !inner.popover.is_visible() || self.gathered_for_another_place(&query) {
            self.open();
        }
        self.refill(&query);
        // The content index once typing rests a moment: a word in many messages takes the index a while.
        let (field, key) = (self.clone(), query.key());
        glib::timeout_add_local_once(CONTENT_REST, move || {
            let query = field.query();
            if query.key() == key {
                field.read_content(&query);
            }
        });
        let pace = inner.pacer.borrow_mut().typed(&query, Instant::now());
        match pace {
            Pace::Short => self.say(Some(Said::TypeMore)),
            Pace::Rest(wait) => {
                self.say(Some(Said::Searching));
                let field = self.clone();
                glib::timeout_add_local_once(wait, move || field.due());
            }
            Pace::Asking => self.say(Some(Said::Searching)),
            Pace::Known(answer) => self.take(&answer),
        }
    }

    /// Whether what was gathered is of other places than `query` searches.
    fn gathered_for_another_place(&self, query: &Query) -> bool {
        let inner = &self.inner;
        let (Some(targets), Some((kept, _))) = (inner.targets.borrow().clone(), inner.gathered.borrow().clone()) else { return false };
        kept != Self::gather_keys(&targets, query)
    }

    /// What identifies what is gathered: each account and the place it is searched in for `query`.
    fn gather_keys(targets: &Targets, query: &Query) -> Vec<String> {
        targets.accounts.iter().map(|target| format!("{}:{:?}", target.user_id, target.searched(query))).collect()
    }

    /// The suggestions open: what is searched on this computer is gathered now, once (rule 7).
    fn open(&self) {
        let inner = &self.inner;
        let targets = (inner.hooks.targets)();
        let width = inner.bar.width().max(320);
        if let Some(child) = inner.popover.child() {
            child.set_size_request(width - 12, -1);
        }
        inner.popover.popup();
        let query = self.query();
        let keys = Self::gather_keys(&targets, &query);
        let known = inner.gathered.borrow().as_ref().is_some_and(|(gathered_for, _)| *gathered_for == keys);
        inner.targets.replace(Some(targets.clone()));
        if known {
            return;
        }
        inner.gathered.replace(Some((keys.clone(), vec![Gathered::default(); targets.accounts.len()])));
        let generation = inner.gathering.get() + 1;
        inner.gathering.set(generation);
        let field = self.clone();
        // An account with no place of the name a Folder or Label token gives has nothing to gather.
        let work: Vec<(Arc<OpenAccount>, Option<Option<u64>>)> =
            targets.accounts.iter().map(|target| (Arc::clone(&target.account), target.searched(&query))).collect();
        tasks::run(
            async move {
                let mut gathered = Vec::new();
                for (account, place) in work {
                    gathered.push(match place {
                        Some(place) => account.gather(place).await.unwrap_or_default(),
                        None => Gathered::default(),
                    });
                }
                gathered
            },
            move |gathered| {
                let inner = &field.inner;
                if inner.gathering.get() != generation {
                    return;
                }
                inner.gathered.replace(Some((keys, gathered)));
                // Shown again only while the highlight is on the first row, so nothing moves under it.
                if inner.popover.is_visible() && inner.list.highlighted() == 0 {
                    let query = field.query();
                    field.refill(&query);
                    if let Pace::Known(answer) = inner.pacer.borrow_mut().typed(&query, Instant::now()) {
                        field.take(&answer);
                    }
                }
            },
        );
    }

    /// The rows for `query` from this computer, in place of what showed.
    fn refill(&self, query: &Query) {
        let inner = &self.inner;
        let Some(targets) = inner.targets.borrow().clone() else { return };
        let gathered = inner.gathered.borrow().as_ref().map(|(_, gathered)| gathered.clone()).unwrap_or_default();
        let accounts: Vec<(String, String)> =
            targets.accounts.iter().map(|target| (target.user_id.clone(), target.label.clone())).collect();
        let places: Vec<cera_core::places::Places> = targets.accounts.iter().map(|target| target.places.clone()).collect();
        let names = crate::card_names::get();
        let sources = Sources { gathered: &gathered, accounts: &accounts, places: &places, scope: &targets.scope, names: &names };
        let mut suggested = finding::suggestions(query, &sources, &Zoned::now());
        // Every message shown so far was found on this computer: the store's, then the content index's.
        let mut merged = Merged::default();
        for (_, pick) in &suggested.rows {
            if let Some((account, found)) = found_of(pick) {
                merged.add(account, Source::ThisComputer, &[found]);
            }
        }
        // The content index's matches for this query, read already: among the local results, before Proton's.
        if let Some((key, content)) = inner.content.borrow().as_ref()
            && *key == query.key()
        {
            for (at, found) in content {
                let added = merged.add(*at, Source::ThisComputer, found);
                let fresh: Vec<Found> = added.new.iter().map(|&hit| merged.hits()[hit].found.clone()).collect();
                let name = (accounts.len() > 1).then(|| accounts.get(*at).map(|(_, label)| label.as_str())).flatten();
                suggested.append(*at, &fresh, name);
            }
        }
        let (shown, picks): (Vec<Shown>, Vec<Pick>) =
            suggested.rows.iter().cloned().map(|(row, pick)| (dated(row, &pick, &merged, &accounts), pick)).unzip();
        inner.merged.replace(merged);
        inner.list.set(shown);
        inner.picks.replace(picks);
        inner.suggested.replace(suggested);
    }

    /// The content index's matches for `query`, from each searched account's store with Search Message Content on
    /// (no request): appended below the local rows as soon as read, unless the field has changed since.
    fn read_content(&self, query: &Query) {
        let inner = &self.inner;
        let Some(targets) = inner.targets.borrow().clone() else { return };
        let key = query.key();
        if query.text().trim().chars().count() < 2 || inner.content.borrow().as_ref().is_some_and(|(kept, _)| *kept == key) {
            return;
        }
        let parts: Vec<Part> = targets.accounts.iter().enumerate().filter_map(|(at, target)| target.part(at, query)).collect();
        let (field, asked) = (self.clone(), query.clone());
        tasks::run(
            async move { searching::ask(&parts, Source::ThisComputer, &asked, finding::ANSWER_WAIT, &Zoned::now()).await },
            move |content| {
                let inner = &field.inner;
                if field.query().key() != key {
                    return;
                }
                let content: ContentMatches =
                    content.into_iter().filter_map(|(at, found)| found.ok().filter(|found| !found.is_empty()).map(|found| (at, found))).collect();
                for (at, found) in &content {
                    field.show_found(&targets, *at, Source::ThisComputer, found);
                }
                inner.content.replace(Some((key, content)));
            },
        );
    }

    /// What `source` found for the `at`th account searched: the messages new to the rows appended below them, and a
    /// message shown already that this source found too says so in place.
    fn show_found(&self, targets: &Targets, at: usize, source: Source, found: &[Found]) {
        let inner = &self.inner;
        let added = inner.merged.borrow_mut().add(at, source, found);
        let merged = inner.merged.borrow();
        for &hit in &added.widened {
            let hit = &merged.hits()[hit];
            let position = inner.picks.borrow().iter().position(|pick| {
                found_of(pick).is_some_and(|(account, shown)| account == hit.account && same_message(&shown, &hit.found))
            });
            if let Some(position) = position {
                inner.list.found_at(position as u32, hit.origin.words());
            }
        }
        let fresh: Vec<Found> = added.new.iter().map(|&hit| merged.hits()[hit].found.clone()).collect();
        let name = (targets.accounts.len() > 1).then(|| targets.accounts.get(at).map(|target| target.label.as_str())).flatten();
        let late = inner.suggested.borrow_mut().append(at, &fresh, name);
        let accounts: Vec<(String, String)> = targets.accounts.iter().map(|target| (target.user_id.clone(), target.label.clone())).collect();
        let (shown, picks): (Vec<Shown>, Vec<Pick>) = late.into_iter().map(|(row, pick)| (dated(row, &pick, &merged, &accounts), pick)).unzip();
        inner.list.append(shown);
        inner.picks.borrow_mut().extend(picks);
    }

    /// Typing has rested: Proton is asked once, each account searched, unless the field has changed since.
    fn due(&self) {
        let inner = &self.inner;
        let Some(number) = inner.pacer.borrow_mut().due(Instant::now()) else { return };
        let Some(targets) = inner.targets.borrow().clone() else { return };
        let query = self.query();
        let parts: Vec<Part> = targets.accounts.iter().enumerate().filter_map(|(at, target)| target.part(at, &query)).collect();
        let field = self.clone();
        tasks::run(
            // Each account's Proton once, at the same time: the core's search over the sources, its Proton step.
            async move { searching::ask(&parts, Source::Proton, &query, finding::ANSWER_WAIT, &Zoned::now()).await },
            move |answers| {
                let inner = &field.inner;
                if answers.iter().all(|(_, answer)| answer.is_err()) {
                    let why = answers.iter().find_map(|(_, answer)| answer.as_ref().err().copied()).unwrap_or(Said::NoAnswer);
                    if inner.pacer.borrow_mut().failed(number) {
                        field.say(Some(why));
                    }
                    return;
                }
                let answer: Answer = Rc::new(answers);
                let current = inner.pacer.borrow_mut().answered(number, Rc::clone(&answer));
                if let Some(answer) = current {
                    field.take(&answer);
                }
            },
        );
    }

    /// Proton's answer for what the field asks: each account's matches appended below what shows.
    fn take(&self, answer: &Answer) {
        let inner = &self.inner;
        let Some(targets) = inner.targets.borrow().clone() else { return };
        let mut failed = None;
        for (at, found) in answer.iter() {
            match found {
                Ok(found) => self.show_found(&targets, *at, Source::Proton, found),
                Err(why) => failed = Some(*why),
            }
        }
        let any = inner.picks.borrow().iter().any(|pick| matches!(pick, Pick::Message { .. } | Pick::Remote { .. }));
        self.say(failed.or((!any).then_some(Said::NoneFound)));
    }

    /// The line under the list.
    fn say(&self, said: Option<Said>) {
        let footer = &self.inner.footer;
        match said {
            Some(said) => {
                footer.set_label(said.words());
                footer.set_visible(true);
            }
            None => footer.set_visible(false),
        }
    }

    /// Return: what the highlighted row does, or with no suggestions shown, every result listed.
    fn enter(&self) {
        let inner = &self.inner;
        if inner.popover.is_visible() && inner.list.len() > 0 {
            self.act(inner.list.highlighted());
        } else {
            let query = self.query();
            if !query.is_empty() {
                self.hide();
                (inner.hooks.search)(query);
            }
        }
    }

    /// Enter on row `at`.
    fn act(&self, at: u32) {
        let inner = &self.inner;
        let Some(pick) = inner.picks.borrow().get(at as usize).cloned() else { return };
        match pick {
            Pick::Search => {
                self.hide();
                (inner.hooks.search)(self.query());
            }
            Pick::Token(token) => {
                let query = self.query().with(token);
                inner.tokens.replace(query.tokens);
                self.draw_chips();
                inner.quiet.set(true);
                inner.entry.set_text("");
                inner.quiet.set(false);
                self.changed();
            }
            Pick::Message { account, row } => {
                self.hide();
                let target = inner.targets.borrow().as_ref().and_then(|targets| targets.accounts.get(account).cloned());
                if let Some(target) = target {
                    (inner.hooks.open)(&target, row);
                }
            }
            Pick::Remote { account, remote, .. } => {
                self.hide();
                let Some(target) = inner.targets.borrow().as_ref().and_then(|targets| targets.accounts.get(account).cloned()) else {
                    return;
                };
                let field = self.clone();
                let opening = Arc::clone(&target.account);
                tasks::run(async move { opening.found_message(&remote).await }, move |found| match found {
                    Ok(row) => (field.inner.hooks.open)(&target, row),
                    Err(error) => (field.inner.hooks.toast)(&format!("The message could not open: {error}")),
                });
            }
        }
    }

    /// Escape: the field emptied and hidden, the place back, the focus on the list.
    fn escape(&self) {
        self.dismiss();
    }

    /// The search is over: the field emptied and hidden, the place back, the focus on the list.
    fn dismiss(&self) {
        self.clear();
        (self.inner.hooks.cleared)();
        (self.inner.hooks.leave)();
    }
}

/// The message a row opens, as found, with its account's place among those searched; none for another row.
fn found_of(pick: &Pick) -> Option<(usize, Found)> {
    match pick {
        Pick::Message { account, row } => Some((*account, Found { row: row.clone(), remote: None })),
        Pick::Remote { account, remote, row } => Some((*account, Found { row: row.clone(), remote: Some(remote.clone()) })),
        _ => None,
    }
}

/// Whether two of one account's messages found are the same: by store ID, or by Proton ID.
fn same_message(a: &Found, b: &Found) -> bool {
    (a.row.id != 0 && a.row.id == b.row.id) || (a.remote.is_some() && a.remote == b.remote)
}

/// A suggestion as shown: a message's second line gains its time, as the list shows it, and its tooltip where it was
/// found (`merged`). `accounts` are the accounts searched (user ID and label), by their places in the picks.
fn dated(mut row: cera_core::goto::Row, pick: &Pick, merged: &Merged, accounts: &[(String, String)]) -> Shown {
    let message = match pick {
        Pick::Message { row: message, account } | Pick::Remote { row: message, account, .. } => Some((message, *account)),
        _ => None,
    };
    // After who sent it (named as the core's row names them, by a card's name first), before whose account it is: the
    // account's name may be long and is cut first.
    if let (Some((message, account)), Some(detail)) = (message, row.detail.as_mut()) {
        let user_id = accounts.get(account).map(|(user_id, _)| user_id.as_str());
        let sender = crate::card_names::get().senders(user_id, message);
        let sender = if sender.is_empty() { &message.from } else { &sender };
        let time = crate::message_list::when(message.time);
        *detail = match detail.strip_prefix(sender.as_str()) {
            Some(rest) => format!("{sender} · {time}{rest}"),
            None => format!("{detail} · {time}"),
        };
    }
    let origin = found_of(pick).and_then(|(account, found)| merged.origin(account, found.row.id, found.remote.as_deref()));
    Shown { found: origin.map(Origin::words), ..Shown::of(row) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spin() {
        let until = std::time::Instant::now() + std::time::Duration::from_millis(400);
        while std::time::Instant::now() < until {
            glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// A field with a toggle in a window, and what its hooks were told: how many times a search and a clear were asked.
    type Fixture = (SearchField, SearchToggle, gtk::Window, Rc<Cell<(u32, u32)>>);

    fn field() -> Fixture {
        let told = Rc::new(Cell::new((0, 0)));
        let (cleared, left) = (told.clone(), told.clone());
        let field = SearchField::new(Hooks {
            targets: Box::new(|| Targets { accounts: Vec::new(), scope: Scope::All }),
            search: Box::new(|_| {}),
            cleared: Box::new(move || cleared.set((cleared.get().0 + 1, cleared.get().1))),
            leave: Box::new(move || left.set((left.get().0, left.get().1 + 1))),
            open: Box::new(|_, _| {}),
            toast: Box::new(|_| {}),
        });
        let slots = crate::search_toggle::Slots::new();
        let toggle = SearchToggle::new("Search Mail (Ctrl+Shift+K)", field.widget(), slots.clone());
        field.attach_toggle(toggle.clone());
        let list = gtk::Button::with_label("List");
        let column = gtk::Box::new(gtk::Orientation::Vertical, 0);
        column.append(&slots.next);
        column.append(toggle.revealer());
        column.append(&list);
        let window = gtk::Window::builder().child(&column).build();
        window.present();
        spin();
        (field, toggle, window, told)
    }

    fn in_field(window: &gtk::Window, field: &SearchField) -> bool {
        gtk::prelude::GtkWindowExt::focus(window).is_some_and(|focus| focus == *field.entry().upcast_ref::<gtk::Widget>() || focus.is_ancestor(field.entry()))
    }

    /// Mail's field is hidden at the start with no focus, the button and the key show it with the focus, a search
    /// started by the window shows it and keeps it, and Escape empties it, hides it and gives the list the focus.
    #[test]
    fn the_field_shows_on_demand_and_escape_hides_it() {
        crate::gtk_test::run("the_field_shows_on_demand_and_escape_hides_it", || {
            let (field, toggle, window, told) = field();
            assert!(!toggle.is_shown() && !in_field(&window, &field), "hidden at the start, no focus in it");

            toggle.button().set_active(true);
            spin();
            assert!(toggle.is_shown() && in_field(&window, &field), "the button shows it with the focus in it");
            toggle.button().set_active(false);
            spin();
            assert!(!toggle.is_shown() && told.get().1 == 1, "pressed again it hides, the focus going to the list");

            field.reveal();
            spin();
            assert!(toggle.is_shown() && toggle.button().is_active() && in_field(&window, &field), "the key shows it and focuses it");
            field.entry().set_text("budget");
            spin();
            assert!(toggle.is_shown(), "words keep it shown");
            let before = told.get();
            field.escape();
            spin();
            assert!(field.entry().text().is_empty() && !toggle.is_shown() && !toggle.button().is_active(), "Escape empties and hides it");
            assert_eq!((told.get().0 > before.0, told.get().1), (true, before.1 + 1), "once: the place back, the focus on the list");

            // The window's own leave hook moves the focus to the list; the test's only counts.
            gtk::prelude::GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);
            field.set_quietly(&Query::new("from the window"));
            assert!(toggle.is_shown(), "a search the window starts is in sight");
            assert!(!in_field(&window, &field), "and takes no focus");
            field.clear();
            assert!(!toggle.is_shown(), "cleared by the window, it hides");
            window.destroy();
        });
    }
}
