//! Preferences, Sync (DESIGN.md, "Sync"; ROADMAP.md, "Contacts across accounts"): everything that moves data between
//! places, in two groups shown only where they apply, each with a line or two above it saying what it does.
//!
//! **Between Your Accounts** (two accounts or more): the Main Contacts Account (`cera_core::save_in`), a drawing of
//! the accounts as boxes with a one-way arrow and "copies" on a follower, and **Copy Contacts To**, a switch per
//! account. Turning one on asks first, with the preview from the stores (`bond::preview`: nothing is requested), then
//! backs both accounts up and joins; the copy goes on in the runner (`crate::contacts_area`) a few cards a minute and
//! this page shows how far it is. Beneath: what happened outside Cera, with Move to the main account and Delete; the
//! options (When a Contact Is Added Outside Cera, Copy Encryption Keys Too); the backups, with Restore… and Remove.
//! Turning a switch off asks whether the copies are removed or kept.
//!
//! **With Other Apps on This Computer**: Show Events in the System Calendar, Calendars from the System, Contacts from
//! the System and Serve to Other Apps (`system`, `crate::local_dav`), each with the direction it moves data.
//!
//! Every word of the first group is the core's (`cera_core::contacts::bond::page`, `Preview`), so the Mac's Settings can
//! take it later. The page reads the stores alone, again while a copy goes on, and asks Proton nothing itself
//! (`tests/core/guard.rs`); the requests are the bond's own, paced as ARCHITECTURE.md, "Contacts across accounts",
//! says.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::contacts::bond::page::{self, Between, Direction, Drawing, Follower, State};
use cera_core::contacts::bond::{self, BackupFile, Leave, Options, Outside, OwnContacts, Preview};
use cera_core::contacts::{FILL_GAP, IMPORT_GAP};
use cera_core::core::OpenAccount;
use cera_core::settings_rows::{BETWEEN_YOUR_ACCOUNTS, COPY_CONTACTS_TO, SettingId, WITH_OTHER_APPS};
use gtk::glib;

use super::{Accounts, Host, searchable, system};
use crate::{settings, tasks};

/// How often the page reads the stores again while a copy goes on, and while nothing does (each a read of the stores
/// alone).
const WHILE_COPYING: u32 = 3;
const WHILE_QUIET: u32 = 20;

/// The page: Between Your Accounts, and With Other Apps on This Computer.
pub fn page(host: &Host, accounts: &Accounts, signed_out: Vec<(String, String)>) -> adw::PreferencesPage {
    if accounts.is_empty() {
        return nothing_to_sync();
    }
    let page = adw::PreferencesPage::new();
    let panel = Panel::new(host, accounts, &signed_out);
    if let Some(panel) = &panel {
        for group in panel.groups() {
            page.add(&group);
        }
    }
    page.add(&heading(WITH_OTHER_APPS, page::WITH_OTHER_APPS_ABOUT));
    let tagged = |group: adw::PreferencesGroup, id: SettingId| {
        if let Some(direction) = Direction::of(id) {
            group.set_header_suffix(Some(&tag(direction)));
        }
        group
    };
    page.add(&tagged(system::group(accounts), SettingId::SystemCalendar));
    page.add(&tagged(system::calendars_group(accounts), SettingId::SystemCalendars));
    page.add(&tagged(system::contacts_group(accounts), SettingId::SystemContacts));
    let opened = host.opened();
    let several = accounts.len() > 1;
    let parent: gtk::Widget = page.clone().upcast();
    for (at, held) in accounts.iter().enumerate() {
        let Some((account, open)) = opened.iter().find(|(account, _)| account.user_id == held.account.user_id) else { continue };
        let toast: Rc<dyn Fn(&str)> = {
            let host = host.clone();
            Rc::new(move |message| host.toast(message))
        };
        let group = crate::local_dav::group(&parent, toast, open, account, several.then_some(held.label.as_str()), at == 0);
        page.add(&tagged(group, SettingId::ServeToOtherApps));
    }
    if let Some(panel) = panel {
        // The panel lives as long as the page does: its handlers hold it weakly.
        let keep = Rc::clone(&panel);
        page.connect_destroy(move |_| {
            let _kept = &keep;
        });
        panel.start();
    }
    page
}

/// With no account open there is nothing to sync, and the page says so.
fn nothing_to_sync() -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let none = adw::PreferencesGroup::new();
    none.add(&adw::ActionRow::builder().title("Add an account to sync").css_classes(["dim-label"]).build());
    page.add(&none);
    page
}

/// A title with a line of what it does under it, in a group of its own, so the groups below read as its parts.
fn heading(title: &str, about: &str) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::new();
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).build();
    column.append(&gtk::Label::builder().label(title).xalign(0.0).css_classes(["title-2"]).build());
    column.append(&gtk::Label::builder().label(about).xalign(0.0).wrap(true).css_classes(["dim-label"]).build());
    group.add(&column);
    group
}

/// The small tag at a row's end: which way it moves data.
fn tag(direction: Direction) -> gtk::Label {
    gtk::Label::builder().label(direction.tag()).valign(gtk::Align::Center).css_classes(["caption", "dim-label"]).build()
}

/// The accounts as boxes: the main one first, the arrow, each follower; the arrow only while a copy is on.
fn draw(drawing: &Drawing) -> gtk::Widget {
    let account = |name: &str, tag: Option<&str>, detail: &str, main: bool| {
        let card = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).halign(gtk::Align::Center).valign(gtk::Align::Center).css_classes(["card"]).build();
        card.set_margin_top(4);
        card.set_margin_bottom(4);
        let head = gtk::Box::builder().spacing(6).halign(gtk::Align::Center).margin_top(8).build();
        head.append(
            &gtk::Label::builder()
                .label(name)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .max_width_chars(16)
                .css_classes(if main { vec!["heading", "accent"] } else { vec!["heading"] })
                .build(),
        );
        if let Some(tag) = tag {
            head.append(&gtk::Label::builder().label(tag).css_classes(["caption-heading", "accent"]).build());
        }
        card.append(&head);
        card.append(
            &gtk::Label::builder()
                .label(detail)
                .wrap(true)
                .max_width_chars(22)
                .justify(gtk::Justification::Center)
                .margin_start(12)
                .margin_end(12)
                .margin_bottom(8)
                .css_classes(["caption", "dim-label"])
                .build(),
        );
        card
    };
    let row = gtk::Box::builder().spacing(18).halign(gtk::Align::Center).margin_top(6).margin_bottom(6).build();
    row.append(&account(&drawing.main.name, drawing.main.tag, &drawing.main.detail, true));
    let arrow = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).valign(gtk::Align::Center).build();
    arrow.append(&gtk::Label::builder().label(drawing.arrow).wrap(true).max_width_chars(14).justify(gtk::Justification::Center).css_classes(["caption", "dim-label"]).build());
    if drawing.arrow_shown {
        arrow.append(&gtk::Image::builder().icon_name("go-next-symbolic").pixel_size(24).build());
    }
    row.append(&arrow);
    let followers = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(4).build();
    for follower in &drawing.followers {
        followers.append(&account(&follower.name, follower.tag, &follower.detail, false));
    }
    row.append(&followers);
    row.upcast()
}

/// The limit of a live check on the lab accounts (`cera-dev`'s `only`, kept in the bond's record so the runner keeps to
/// it too): only contacts whose name starts with `CERA_DEV_BOND_ONLY` are copied, brought in or deleted. Unset for a
/// person; the backups and the preview still read the whole account, and nothing is changed by them.
fn live_limit() -> Option<String> {
    std::env::var("CERA_DEV_BOND_ONLY").ok().filter(|prefix| !prefix.is_empty())
}

/// What the page holds of the accounts, kept while it is open: its groups' rows and what it last read.
struct Panel {
    host: Host,
    /// Each open account: its Proton user ID, its label and the account.
    held: Vec<(String, String, Arc<OpenAccount>)>,
    head: adw::PreferencesGroup,
    main: adw::PreferencesGroup,
    drawing: gtk::Box,
    copy: adw::PreferencesGroup,
    options: adw::PreferencesGroup,
    outside: adw::ComboRow,
    keys: adw::SwitchRow,
    backups: adw::PreferencesGroup,
    /// The rows added to the copy and backups groups at the last reading, taken away at the next.
    added: RefCell<Vec<(adw::PreferencesGroup, gtk::Widget)>>,
    /// What was last read, as words, so a reading that changes nothing redraws nothing.
    seen: RefCell<String>,
    last: RefCell<Option<Between>>,
    /// An account whose backup and join are under way, with what is said of it meanwhile.
    busy: RefCell<HashMap<String, String>>,
    /// Set while the rows are being filled from what was read, so filling them changes nothing.
    quiet: Cell<bool>,
    reading: Cell<bool>,
}

impl Panel {
    /// The panel of the group Between Your Accounts, None where it does not apply (fewer than two accounts).
    fn new(host: &Host, accounts: &Accounts, signed_out: &[(String, String)]) -> Option<Rc<Self>> {
        let mut known: Vec<(String, String, bool)> = accounts.iter().map(|held| (held.account.user_id.clone(), held.label.clone(), false)).collect();
        known.extend(signed_out.iter().map(|(user_id, label)| (user_id.clone(), label.clone(), true)));
        let chosen = settings::get().save_contacts_in;
        let (options, selected) = cera_core::save_in::offered(&known, chosen.as_deref())?;
        let held: Vec<(String, String, Arc<OpenAccount>)> =
            accounts.iter().map(|held| (held.account.user_id.clone(), held.label.clone(), Arc::clone(&held.account))).collect();

        let head = heading(BETWEEN_YOUR_ACCOUNTS, page::BETWEEN_ABOUT);
        let main = adw::PreferencesGroup::new();
        let titles: Vec<&str> = options.iter().map(|(_, title)| title.as_str()).collect();
        let combo = searchable(
            adw::ComboRow::builder().model(&gtk::StringList::new(&titles)).selected(u32::try_from(selected).unwrap_or(0)).build(),
            SettingId::SaveContactsIn,
        );
        combo.set_subtitle("Where new contacts are saved, and whose card is read first");
        main.add(&combo);
        let drawing = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        main.add(&drawing);

        let copy = adw::PreferencesGroup::builder().title(COPY_CONTACTS_TO).build();
        let outside = searchable(adw::ComboRow::builder().build(), SettingId::ContactsAddedOutside);
        outside.set_subtitle("Said here, and asked about, until you choose");
        let keys = searchable(adw::SwitchRow::builder().active(settings::get().copy_encryption_keys).build(), SettingId::CopyEncryptionKeys);
        keys.set_subtitle("Off: a copy carries the details only, and the other account keeps its own keys and trust for each address");
        let options_group = adw::PreferencesGroup::new();
        options_group.add(&outside);
        options_group.add(&keys);
        let backups = adw::PreferencesGroup::builder().title("Backups").build();

        let panel = Rc::new(Self {
            host: host.clone(),
            held,
            head,
            main,
            drawing,
            copy,
            options: options_group,
            outside,
            keys,
            backups,
            added: RefCell::new(Vec::new()),
            seen: RefCell::new(String::new()),
            last: RefCell::new(None),
            busy: RefCell::new(HashMap::new()),
            quiet: Cell::new(false),
            reading: Cell::new(false),
        });
        for group in [&panel.copy, &panel.options, &panel.backups] {
            group.set_visible(false);
        }
        let weak = Rc::downgrade(&panel);
        combo.connect_selected_notify(move |row| {
            if let Some((key, _)) = options.get(row.selected() as usize) {
                let account = Some(key.clone()).filter(|key| !key.is_empty());
                settings::change(|kept| kept.save_contacts_in = account);
            }
            if let Some(panel) = weak.upgrade() {
                panel.read();
            }
        });
        let weak = Rc::downgrade(&panel);
        panel.outside.connect_selected_notify(move |row| {
            let Some(panel) = weak.upgrade() else { return };
            if panel.quiet.get() {
                return;
            }
            let choice = [Outside::Ask, Outside::MoveToMain, Outside::Delete].get(row.selected() as usize).copied().unwrap_or_default();
            settings::change(|kept| kept.contacts_added_outside = choice);
        });
        let weak = Rc::downgrade(&panel);
        panel.keys.connect_active_notify(move |row| {
            let Some(panel) = weak.upgrade() else { return };
            if panel.quiet.get() {
                return;
            }
            let on = row.is_active();
            settings::change(|kept| kept.copy_encryption_keys = on);
            // The runner reads the option at its next run: start it again, so the copies are written again at once, at
            // the first copy's pace.
            crate::contacts_area::bond_changed();
            panel.host.toast(if on { "Each copy will be written again, with its keys, a few a minute" } else { "Each copy will be written again, without its keys, a few a minute" });
        });
        Some(panel)
    }

    /// The groups, in the page's order.
    fn groups(&self) -> Vec<adw::PreferencesGroup> {
        vec![self.head.clone(), self.main.clone(), self.copy.clone(), self.options.clone(), self.backups.clone()]
    }

    /// Reads the page now, and again while it is open.
    fn start(self: &Rc<Self>) {
        self.read();
        let weak = Rc::downgrade(self);
        glib::timeout_add_seconds_local(WHILE_COPYING, move || {
            let Some(panel) = weak.upgrade() else { return glib::ControlFlow::Break };
            // Mapped alone: a page that is not shown reads nothing.
            if panel.main.is_mapped() && (panel.copying() || panel.ticks_quiet()) {
                panel.read();
            }
            glib::ControlFlow::Continue
        });
    }

    /// Whether a copy is going on, or an account is being backed up: the page reads more often.
    fn copying(&self) -> bool {
        !self.busy.borrow().is_empty()
            || self.last.borrow().as_ref().is_some_and(|between| {
                between.followers.iter().any(|follower| matches!(&follower.state, State::On(on) if on.fraction.is_some()))
            })
    }

    /// Every [`WHILE_QUIET`] seconds while nothing goes on, in steps of the quicker tick.
    fn ticks_quiet(&self) -> bool {
        thread_local!(static TICKS: Cell<u32> = const { Cell::new(0) });
        TICKS.with(|ticks| {
            ticks.set(ticks.get() + 1);
            ticks.get() % (WHILE_QUIET / WHILE_COPYING).max(1) == 0
        })
    }

    /// Reads the accounts' stores (no request) and draws what they say.
    fn read(self: &Rc<Self>) {
        if self.reading.replace(true) {
            return;
        }
        let held: Vec<(Arc<OpenAccount>, String)> = self.held.iter().map(|(_, label, account)| (Arc::clone(account), label.clone())).collect();
        let save_in = settings::get().save_contacts_in;
        let data = cera_linux::paths::paths().map(|paths| paths.data);
        let options = Options::from_preferences(&settings::get());
        let weak = Rc::downgrade(self);
        tasks::run(
            async move {
                let Some(data) = data else { return Err("Cera has no data folder".to_owned()) };
                let seen: Vec<page::Held<'_>> = held.iter().map(|(account, label)| page::Held { account, label }).collect();
                page::read(&seen, save_in.as_deref(), &data, &options).await.map_err(|error| error.to_string())
            },
            move |read| {
                let Some(panel) = weak.upgrade() else { return };
                panel.reading.set(false);
                match read {
                    Ok(page) => panel.show(page.between),
                    Err(problem) => glib::g_warning!("cera", "the Sync page could not read the accounts: {problem}"),
                }
            },
        );
    }

    /// Draws `between`, unless it is what is drawn already.
    fn show(self: &Rc<Self>, between: Option<Between>) {
        let words = format!("{between:?} {:?}", self.busy.borrow());
        if self.seen.replace(words.clone()) == words {
            return;
        }
        self.last.replace(between.clone());
        self.draw(between.as_ref());
    }

    /// Draws what was last read again, with what is said of an account that is being backed up.
    fn redraw(self: &Rc<Self>) {
        self.seen.replace(String::new());
        let last = self.last.borrow().clone();
        self.draw(last.as_ref());
    }

    fn draw(self: &Rc<Self>, between: Option<&Between>) {
        self.quiet.set(true);
        while let Some(child) = self.drawing.first_child() {
            self.drawing.remove(&child);
        }
        for (group, row) in self.added.take() {
            group.remove(&row);
        }
        let Some(between) = between else {
            for group in [&self.copy, &self.options, &self.backups] {
                group.set_visible(false);
            }
            self.quiet.set(false);
            return;
        };
        if let Some(drawing) = between.drawing() {
            self.drawing.append(&draw(&drawing));
        }
        self.copy.set_visible(true);
        self.copy.set_description(Some(&between.copy_about()));
        let main = between.main.as_ref();
        for (at, follower) in between.followers.iter().enumerate() {
            // With no main account, only a follower still bound is shown, to be turned off.
            if main.is_none() && !follower.is_on() {
                continue;
            }
            self.follower_rows(between, follower, at == 0);
        }
        self.options.set_visible(between.any_on());
        let choices = between.outside_choices();
        self.outside.set_model(Some(&gtk::StringList::new(&choices.iter().map(String::as_str).collect::<Vec<_>>())));
        self.outside.set_selected(match settings::get().contacts_added_outside {
            Outside::Ask => 0,
            Outside::MoveToMain => 1,
            Outside::Delete => 2,
        });
        self.keys.set_active(settings::get().copy_encryption_keys);
        self.backups.set_visible(!between.backups.is_empty());
        if !between.backups.is_empty() {
            let place = cera_linux::paths::paths().map(|paths| bond::backup_place(&paths.data).display().to_string()).unwrap_or_default();
            self.backups.set_description(Some(&format!("Made before anything is copied, with every picture in the file. Kept in {place} until you remove them")));
        }
        for backup in &between.backups {
            self.backup_row(backup);
        }
        self.quiet.set(false);
    }

    fn add(&self, group: &adw::PreferencesGroup, row: &impl IsA<gtk::Widget>) {
        group.add(row);
        self.added.borrow_mut().push((group.clone(), row.clone().upcast()));
    }

    /// An account's switch, and under it what the bond has to say of it: the progress, what was added or changed outside
    /// Cera, what Proton refused.
    fn follower_rows(self: &Rc<Self>, between: &Between, follower: &Follower, first: bool) {
        let main = between.main.as_ref();
        let busy = self.busy.borrow().get(&follower.user_id).cloned();
        let row = adw::ActionRow::builder().title(follower.label.as_str()).subtitle(busy.clone().unwrap_or_else(|| follower.line(main))).use_markup(false).build();
        if first {
            row.set_widget_name(SettingId::CopyContactsTo.key());
        }
        // The switch only shows what the stores say; it cannot be toggled itself. The row is what is activated (a click,
        // Enter or Space), and it asks the question: a switch that reverted itself in its own notify looped in GTK.
        let switch = gtk::Switch::builder().valign(gtk::Align::Center).active(follower.is_on() || busy.is_some()).can_target(false).can_focus(false).build();
        if let State::On(on) = &follower.state
            && let Some(fraction) = on.fraction
        {
            let bar = gtk::ProgressBar::builder().fraction(fraction).valign(gtk::Align::Center).width_request(120).build();
            row.add_suffix(&bar);
        }
        if busy.is_some() {
            row.add_suffix(&gtk::Spinner::builder().spinning(true).valign(gtk::Align::Center).build());
        }
        row.add_suffix(&switch);
        row.set_activatable(busy.is_none());
        let (weak, user_id, is_on) = (Rc::downgrade(self), follower.user_id.clone(), follower.is_on());
        row.connect_activated(move |_| {
            let Some(panel) = weak.upgrade() else { return };
            if is_on {
                panel.turn_off(&user_id);
            } else {
                panel.turn_on(&user_id);
            }
        });
        self.add(&self.copy, &row);
        let State::On(on) = &follower.state else { return };
        let main_label = main.map_or("the main account", |main| main.label.as_str());
        if let Some(line) = &on.added_line {
            let names: Vec<String> = on.added.iter().take(3).map(|contact| format!("“{}”", contact.name)).collect();
            let more = on.added.len().saturating_sub(3);
            let subtitle = if more > 0 { format!("{} and {more} more", names.join(", ")) } else { names.join(", ") };
            let row = adw::ActionRow::builder().title(line.as_str()).subtitle(subtitle).use_markup(false).build();
            let [move_words, delete_words] = bond::OutsideContact::actions(main_label);
            let move_button = gtk::Button::builder().label(move_words).valign(gtk::Align::Center).build();
            let delete_button = gtk::Button::builder().label(delete_words).valign(gtk::Align::Center).build();
            row.add_suffix(&move_button);
            row.add_suffix(&delete_button);
            let (weak, user_id, ids) = (Rc::downgrade(self), follower.user_id.clone(), on.added.iter().map(|contact| contact.id).collect::<Vec<_>>());
            move_button.connect_clicked({
                let (weak, user_id, ids) = (weak.clone(), user_id.clone(), ids.clone());
                move |_| {
                    if let Some(panel) = weak.upgrade() {
                        panel.move_outside(&user_id, ids.clone());
                    }
                }
            });
            delete_button.connect_clicked(move |button| {
                if let Some(panel) = weak.upgrade() {
                    panel.delete_outside(button, &user_id, ids.clone());
                }
            });
            self.add(&self.copy, &row);
        }
        if let Some(line) = &on.changed_outside {
            self.add(&self.copy, &adw::ActionRow::builder().title(line.as_str()).use_markup(false).build());
        }
        for (name, why) in &on.refused {
            self.add(&self.copy, &adw::ActionRow::builder().title(format!("Proton refused “{name}”")).subtitle(why.as_str()).use_markup(false).build());
        }
    }

    fn account(&self, user_id: &str) -> Option<(String, Arc<OpenAccount>)> {
        self.held.iter().find(|(id, _, _)| id == user_id).map(|(_, label, account)| (label.clone(), Arc::clone(account)))
    }

    fn main_account(&self) -> Option<(String, Arc<OpenAccount>)> {
        let main = self.last.borrow().as_ref()?.main.as_ref()?.user_id.clone();
        self.account(&main)
    }

    fn say(&self, heading: &str, body: &str) {
        let dialog = adw::AlertDialog::builder().heading(heading).body(body).build();
        dialog.add_response("close", "Close");
        dialog.set_close_response("close");
        dialog.present(Some(&self.main));
    }

    /// Copy Contacts To turned on: the preview from the stores, asked about before anything is done.
    fn turn_on(self: &Rc<Self>, user_id: &str) {
        let (Some((main_label, main)), Some((label, follower))) = (self.main_account(), self.account(user_id)) else { return };
        let (weak, main_for_run, follower_for_run) = (Rc::downgrade(self), Arc::clone(&main), Arc::clone(&follower));
        let (main_name, follower_name) = (main_label.clone(), label.clone());
        tasks::run(
            async move { bond::preview(&main, &main_label, &follower, &label).await.map_err(|error| error.to_string()) },
            move |preview| {
                let Some(panel) = weak.upgrade() else { return };
                match preview {
                    Ok(preview) => panel.confirm(preview, main_for_run, follower_for_run, main_name, follower_name),
                    Err(problem) => panel.say("Copying Could Not Be Looked At", &problem),
                }
            },
        );
    }

    /// The preview as the confirm step: what is copied and where, the backup, how long it takes, and what becomes of
    /// the follower's own contacts, with Back Up and Copy as the answer.
    fn confirm(self: &Rc<Self>, preview: Preview, main: Arc<OpenAccount>, follower: Arc<OpenAccount>, main_label: String, follower_label: String) {
        let dialog = adw::AlertDialog::builder().heading(format!("Copy {main_label}’s Contacts to {follower_label}?")).prefer_wide_layout(true).build();
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).build();
        if let Some(call_out) = preview.call_out() {
            content.append(&gtk::Label::builder().label(call_out).wrap(true).xalign(0.0).css_classes(["card", "warning"]).build());
        }
        let facts = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
        let fact = |title: String, subtitle: Option<String>| {
            let row = adw::ActionRow::builder().title(title).use_markup(false).build();
            if let Some(subtitle) = subtitle {
                row.set_subtitle(&subtitle);
            }
            row.set_subtitle_lines(0);
            row.set_title_lines(0);
            row
        };
        let direction = preview.direction();
        let (way, follows) = direction.split_once(". ").unwrap_or((direction.as_str(), ""));
        facts.append(&fact(way.to_owned(), (!follows.is_empty()).then(|| follows.to_owned())));
        facts.append(&fact(preview.copied(), None));
        if let Some(found) = preview.copies_found_line() {
            facts.append(&fact(found, None));
        }
        facts.append(&fact(preview.backup_line(), None));
        if let Some(title) = preview.pace_title() {
            facts.append(&fact(title, Some(preview.pace_detail())));
        }
        content.append(&facts);
        let own = Rc::new(Cell::new(OwnContacts::default()));
        if let Some(line) = preview.own_line() {
            content.append(&gtk::Label::builder().label(line).xalign(0.0).css_classes(["heading"]).margin_top(6).build());
            let choices = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
            let mut first: Option<gtk::CheckButton> = None;
            for (choice, title) in preview.own_choices() {
                let radio = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
                radio.set_group(first.as_ref());
                radio.set_active(choice == own.get());
                let row = adw::ActionRow::builder().title(title).subtitle(preview.own_choice_line(choice)).use_markup(false).activatable_widget(&radio).build();
                row.set_subtitle_lines(0);
                row.add_prefix(&radio);
                let own = Rc::clone(&own);
                radio.connect_toggled(move |radio| {
                    if radio.is_active() {
                        own.set(choice);
                    }
                });
                choices.append(&row);
                first.get_or_insert(radio);
            }
            content.append(&choices);
        }
        dialog.set_extra_child(Some(&content));
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("copy", "Back Up and Copy");
        dialog.set_response_appearance("copy", adw::ResponseAppearance::Suggested);
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(Some("copy"), move |_, _| {
            if let Some(panel) = weak.upgrade() {
                panel.begin(Arc::clone(&main), main_label.clone(), Arc::clone(&follower), follower_label.clone(), own.get());
            }
        });
        dialog.present(Some(&self.main));
    }

    /// Backs both accounts up, then makes the bond; the runner copies from there.
    fn begin(self: &Rc<Self>, main: Arc<OpenAccount>, main_label: String, follower: Arc<OpenAccount>, follower_label: String, own: OwnContacts) {
        let user_id = follower.user_id.clone();
        self.busy.borrow_mut().insert(user_id.clone(), format!("Backing up {main_label} and {follower_label}, with their pictures…"));
        self.redraw();
        let options = Options { only: live_limit(), ..Options::from_preferences(&settings::get()) };
        let weak = Rc::downgrade(self);
        tasks::run(
            async move {
                let first = bond::back_up(&main, &main_label, FILL_GAP).await.map_err(|error| error.to_string())?;
                let second = bond::back_up(&follower, &follower_label, FILL_GAP).await.map_err(|error| error.to_string())?;
                for backed in [&first, &second] {
                    if !backed.left_out.is_empty() {
                        return Err(format!("{} Nothing was copied.", backed.line()));
                    }
                }
                bond::join(&main, &main_label, &follower, &follower_label, own, &[first.file, second.file], &options).await.map_err(|error| error.to_string())?;
                Ok(format!("Copying {main_label}’s contacts to {follower_label}, a few at a time"))
            },
            move |done: Result<String, String>| {
                let Some(panel) = weak.upgrade() else { return };
                panel.busy.borrow_mut().remove(&user_id);
                match done {
                    Ok(said) => {
                        crate::contacts_area::bond_changed();
                        panel.host.toast(&said);
                    }
                    Err(problem) => panel.say("The Copy Did Not Start", &problem),
                }
                panel.redraw();
                panel.read();
            },
        );
    }

    /// Copy Contacts To turned off: the copies removed or kept, as the person says.
    fn turn_off(self: &Rc<Self>, user_id: &str) {
        let Some((label, follower)) = self.account(user_id) else { return };
        let recorded = self
            .last
            .borrow()
            .as_ref()
            .and_then(|between| between.followers.iter().find(|each| each.user_id == user_id).map(|each| match &each.state {
                State::FollowsAnother { recorded } => recorded.clone(),
                _ => between.main.as_ref().map(|main| main.label.clone()).unwrap_or_default(),
            }))
            .unwrap_or_default();
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Turn Off Copy Contacts To for {label}?"))
            .body(format!("{label} holds Cera’s copies of {recorded}’s contacts. They can be removed from {label}, or kept there as ordinary cards. {recorded} keeps every contact either way."))
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("keep", Leave::KeepCopies.title());
        dialog.add_response("remove", Leave::RemoveCopies.title());
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            let leave = match response {
                "keep" => Leave::KeepCopies,
                "remove" => Leave::RemoveCopies,
                _ => return,
            };
            let Some(panel) = weak.upgrade() else { return };
            panel.leave(Arc::clone(&follower), label.clone(), leave);
        });
        dialog.present(Some(&self.main));
    }

    fn leave(self: &Rc<Self>, follower: Arc<OpenAccount>, label: String, leave: Leave) {
        let user_id = follower.user_id.clone();
        self.busy.borrow_mut().insert(user_id.clone(), "Turning off…".to_owned());
        self.redraw();
        // The runner stops first: it would copy to the account it is being taken from.
        crate::contacts_area::stop_runner();
        let options = Options::from_preferences(&settings::get());
        let weak = Rc::downgrade(self);
        tasks::run(async move { bond::leave(&follower, leave, &options).await.map_err(|error| error.to_string()) }, move |done| {
            let Some(panel) = weak.upgrade() else { return };
            panel.busy.borrow_mut().remove(&user_id);
            crate::contacts_area::bond_changed();
            match done {
                Ok(ran) if leave == Leave::RemoveCopies => panel.host.toast(&format!("Removed {} of Cera’s copies from {label}", ran.deleted)),
                Ok(_) => panel.host.toast(&format!("{label}’s copies are ordinary cards now")),
                Err(problem) => panel.say("Copy Contacts To Could Not Be Turned Off", &problem),
            }
            panel.redraw();
            panel.read();
        });
    }

    /// Move to the main account: the contacts added outside Cera made there, matched by address, and copied back.
    fn move_outside(self: &Rc<Self>, user_id: &str, ids: Vec<u64>) {
        let (Some((main_label, main)), Some((_, follower))) = (self.main_account(), self.account(user_id)) else { return };
        let options = Options::from_preferences(&settings::get());
        let weak = Rc::downgrade(self);
        tasks::run(async move { bond::move_to_main(&main, &follower, &ids, &options).await.map_err(|error| error.to_string()) }, move |done| {
            let Some(panel) = weak.upgrade() else { return };
            match done {
                Ok(ran) => {
                    crate::contacts_area::bond_changed();
                    panel.host.toast(&format!("Moved into {main_label}: {} written", ran.written + ran.brought));
                }
                Err(problem) => panel.say("The Contacts Could Not Be Moved", &problem),
            }
            panel.read();
        });
    }

    /// Delete, asked about first: a backup of them is written before they go.
    fn delete_outside(self: &Rc<Self>, over: &gtk::Button, user_id: &str, ids: Vec<u64>) {
        let Some((label, follower)) = self.account(user_id) else { return };
        let count = ids.len();
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Delete {} from {label}?", if count == 1 { "1 Contact".to_owned() } else { format!("{count} Contacts") }))
            .body("A backup of them is kept first, with Backups below.")
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("delete", "Delete");
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(Some("delete"), move |_, _| {
            let (follower, weak, ids) = (Arc::clone(&follower), weak.clone(), ids.clone());
            tasks::run(async move { bond::delete_outside(&follower, "added outside Cera", &ids).await.map_err(|error| error.to_string()) }, move |done| {
                let Some(panel) = weak.upgrade() else { return };
                match done {
                    Ok(ran) => panel.host.toast(&format!("Deleted {}", if ran.deleted == 1 { "1 contact".to_owned() } else { format!("{} contacts", ran.deleted) })),
                    Err(problem) => panel.say("The Contacts Could Not Be Deleted", &problem),
                }
                panel.read();
            });
        });
        dialog.present(Some(over));
    }

    fn backup_row(self: &Rc<Self>, backup: &page::Backup) {
        let made = glib::DateTime::from_unix_local(backup.file.made).ok().and_then(|time| time.format("%e %B %Y, %H:%M").ok()).map(|text| text.trim().to_owned()).unwrap_or_default();
        let row = adw::ActionRow::builder().title(backup.file.line()).subtitle(made).use_markup(false).build();
        let restore = gtk::Button::builder().label("Restore…").valign(gtk::Align::Center).build();
        let remove = gtk::Button::builder().label("Remove").valign(gtk::Align::Center).build();
        if let Some(waits) = &backup.restore_waits {
            restore.set_sensitive(false);
            restore.set_tooltip_text(Some(waits));
        }
        row.add_suffix(&restore);
        row.add_suffix(&remove);
        let (weak, file) = (Rc::downgrade(self), backup.file.clone());
        restore.connect_clicked({
            let (weak, file) = (weak.clone(), file.clone());
            move |button| {
                if let Some(panel) = weak.upgrade() {
                    panel.restore(button, file.clone());
                }
            }
        });
        remove.connect_clicked(move |button| {
            if let Some(panel) = weak.upgrade() {
                panel.remove(button, file.clone());
            }
        });
        self.add(&self.backups, &row);
    }

    fn restore(self: &Rc<Self>, over: &gtk::Button, file: BackupFile) {
        let Some(account) = file.user_id.as_deref().and_then(|id| self.account(id)) else { return };
        let (label, account) = account;
        let dialog = adw::AlertDialog::builder()
            .heading(format!("Restore {label} from This Backup?"))
            .body(format!("Each contact in {label} is put back as the backup has it. What Cera copied or brought in since is removed; a contact you made since is left alone."))
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("restore", "Restore");
        dialog.set_response_appearance("restore", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(Some("restore"), move |_, _| {
            let (account, label, file, weak) = (Arc::clone(&account), label.clone(), file.clone(), weak.clone());
            tasks::run(async move { bond::restore(&account, &label, &file, IMPORT_GAP).await.map_err(|error| error.to_string()) }, move |done| {
                let Some(panel) = weak.upgrade() else { return };
                match done {
                    Ok(restored) => panel.host.toast(&restored.line()),
                    Err(problem) => panel.say("The Backup Could Not Be Restored", &problem),
                }
                panel.read();
            });
        });
        dialog.present(Some(over));
    }

    fn remove(self: &Rc<Self>, over: &gtk::Button, file: BackupFile) {
        let dialog = adw::AlertDialog::builder()
            .heading("Remove This Backup?")
            .body(format!("{}, as they were. It cannot be made again.", file.line()))
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("remove", "Remove");
        dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(Some("remove"), move |_, _| {
            let Some(panel) = weak.upgrade() else { return };
            if let Some(paths) = cera_linux::paths::paths()
                && let Err(error) = bond::remove_backup(&paths.data, &file)
            {
                panel.say("The Backup Could Not Be Removed", &error.to_string());
            }
            panel.read();
        });
        dialog.present(Some(over));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cera_core::settings_rows::SettingRow;

    fn labels(widget: &gtk::Widget, found: &mut Vec<String>) {
        if let Some(label) = widget.downcast_ref::<gtk::Label>() {
            found.push(label.label().to_string());
        }
        let mut child = widget.first_child();
        while let Some(each) = child {
            labels(&each, found);
            child = each.next_sibling();
        }
    }

    /// The accounts as boxes: the main one and the follower, "copies" on the follower and the arrow only while a copy is
    /// on; the words are the core's.
    #[test]
    fn the_drawing_shows_the_accounts_and_the_arrow_only_while_a_copy_is_on() {
        crate::gtk_test::run("the_drawing_shows_the_accounts_and_the_arrow_only_while_a_copy_is_on", || {
            let drawn = |name: &str, tag, detail: &str| page::Drawn { name: name.to_owned(), tag, detail: detail.to_owned() };
            let copying = Drawing {
                main: drawn("Private", None, "main · 400 contacts"),
                followers: vec![drawn("Work", Some("copies"), "400 of Private's, kept for its web interface")],
                arrow: "each change, one way",
                arrow_shown: true,
            };
            let mut found = Vec::new();
            labels(&draw(&copying), &mut found);
            assert_eq!(found, ["Private", "main · 400 contacts", "each change, one way", "Work", "copies", "400 of Private's, kept for its web interface"]);
            let off = Drawing { arrow: "nothing moves between them", arrow_shown: false, ..copying };
            let mut images = Vec::new();
            fn pictures(widget: &gtk::Widget, found: &mut Vec<gtk::Image>) {
                if let Some(image) = widget.downcast_ref::<gtk::Image>() {
                    found.push(image.clone());
                }
                let mut child = widget.first_child();
                while let Some(each) = child {
                    pictures(&each, found);
                    child = each.next_sibling();
                }
            }
            pictures(&draw(&off), &mut images);
            assert!(images.is_empty(), "no arrow with nothing moving");
        });
    }

    /// With no account open there is nothing to sync, and the page says so; the rest waits for an account.
    #[test]
    fn with_no_account_the_page_says_there_is_nothing_to_sync() {
        crate::gtk_test::run("with_no_account_the_page_says_there_is_nothing_to_sync", || {
            let page = nothing_to_sync();
            let mut found = Vec::new();
            labels(page.upcast_ref(), &mut found);
            assert!(found.iter().any(|line| line == "Add an account to sync"), "{found:?}");
            assert!(!found.iter().any(|line| line == BETWEEN_YOUR_ACCOUNTS || line == WITH_OTHER_APPS), "{found:?}");
        });
    }

    /// The setting rows Go To names are on this page, under the titles of the catalog.
    #[test]
    fn go_to_names_what_the_page_holds() {
        for id in [SettingId::SaveContactsIn, SettingId::CopyContactsTo, SettingId::ContactsAddedOutside, SettingId::CopyEncryptionKeys, SettingId::ServeToOtherApps] {
            assert_eq!(SettingRow::of(id).page, cera_core::settings_rows::Page::Sync);
        }
    }
}
