//! The composer (DESIGN.md, "The composer"): a new message or a draft in a window of its own (`AdwWindow`), several
//! at once. From (every address of every open account), To, Cc and Bcc, Subject, the body in a text view with its
//! format bar behind "Aa"; the draft saved as one types, a second and a half after typing stops and on closing, its
//! state dim in the footer. Closing never asks: the draft is in Drafts ("Draft saved" in the Mail window, with Undo
//! to open it again), and one with nothing written is thrown away. Delete Draft asks only for a draft Proton has.
//!
//! Recipients are plain fields for now (`recipients.rs`), and Send is shown but not yet built: tokens with
//! Proton's encryption state, and Send through the action queue with Undo Send, come next (ROADMAP.md).

mod body;
mod recipients;
mod spelling;
mod table;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::Duration;

use adw::prelude::*;
use cera_core::composer::Inline;
use cera_core::core::{Account, OpenAccount};
use cera_core::drafts::{DraftFields, OpenDraft, SenderAddress};
use gtk::{gdk, gio, glib};

use self::body::{Body, Formats, Mark};
use self::recipients::Recipients;
use crate::mail_window::MailWindow;
use crate::model::label;
use crate::tasks;

/// How long after the last change a draft is saved.
const SAVE_AFTER: Duration = Duration::from_millis(1500);
/// How long a save is waited for before asking whether the account is offline.
const PATIENCE: Duration = Duration::from_secs(3);

/// The account a draft is in, and the draft.
struct Held {
    /// Its place among the accounts the composer offers.
    account: usize,
    open: Arc<OpenAccount>,
    draft: Arc<OpenDraft>,
    /// Begun in this window (a new message): thrown away on closing when nothing is written in it.
    began_here: bool,
}

/// Where a save stands, as the footer says it.
enum Saving {
    Saved(Option<u64>),
    Offline,
    Failed(String),
}

/// A composer window.
pub struct Composer {
    window: adw::Window,
    mail: MailWindow,
    /// The open accounts, as when the window opened.
    accounts: Vec<(Account, Arc<OpenAccount>)>,
    /// Each account's sending addresses, as `accounts`.
    senders: RefCell<Vec<Vec<SenderAddress>>>,
    held: RefCell<Option<Held>>,
    /// What a new message said when it began (its signature, Proton's footer): closing on that, or on nothing, is
    /// closing on nothing written.
    initial: RefCell<Option<DraftFields>>,
    /// The draft's local ID, once it has one: a draft opened from Drafts again shows this window.
    draft_id: Cell<Option<u64>>,
    title: adw::WindowTitle,
    from_row: gtk::Box,
    from_button: gtk::MenuButton,
    from_label: gtk::Label,
    to: Recipients,
    cc: Recipients,
    bcc: Recipients,
    cc_row: gtk::Box,
    bcc_row: gtk::Box,
    subject: gtk::Entry,
    body: Body,
    status: gtk::Label,
    format_toggle: gtk::ToggleButton,
    fields_box: gtk::Box,
    actions: gio::SimpleActionGroup,
    pictures: RefCell<HashMap<String, gdk::Texture>>,
    timer: RefCell<Option<glib::SourceId>>,
    /// Counts the saves, so only the last one's state shows.
    generation: Cell<u64>,
    /// The fields are being filled from the draft, not by the person.
    loading: Cell<bool>,
    /// Closing has begun (or the draft was deleted): nothing more is saved from here.
    closing: Cell<bool>,
}

thread_local! {
    /// The composers open, so a draft opened again shows its window.
    static OPEN: RefCell<Vec<Weak<Composer>>> = const { RefCell::new(Vec::new()) };
}

impl Composer {
    /// A new message from `account` (its place among the Mail window's open accounts), from its default address.
    pub fn new_message(mail: &MailWindow, account: usize) {
        let Some(this) = Self::build(mail) else { return };
        let Some((_, open)) = this.accounts.get(account).cloned() else { return };
        this.status.set_label("Opening…");
        let weak = Rc::downgrade(&this);
        tasks::run(
            async move {
                let draft = open.new_draft().await.map_err(|error| error.to_string())?;
                Ok::<_, String>((open, draft))
            },
            move |made| {
                let Some(this) = weak.upgrade() else { return };
                match made {
                    Ok((open, draft)) => this.take(Held { account, open, draft: Arc::new(draft), began_here: true }, true),
                    Err(problem) => this.cannot_open(&problem),
                }
            },
        );
    }

    /// The draft `id` of `account`, in its window if it has one open already.
    pub fn open_draft(mail: &MailWindow, account: usize, id: u64) {
        let Some((kept, _)) = mail.opened().get(account).cloned() else { return };
        if let Some(open) = Self::find(&kept.user_id, id) {
            open.window.present();
            return;
        }
        let Some(this) = Self::build(mail) else { return };
        let Some((_, open)) = this.accounts.get(account).cloned() else { return };
        this.draft_id.set(Some(id));
        this.status.set_label("Opening…");
        let weak = Rc::downgrade(&this);
        tasks::run(
            async move {
                let draft = open.open_draft(id).await.map_err(|error| error.to_string())?;
                Ok::<_, String>((open, draft))
            },
            move |opened| {
                let Some(this) = weak.upgrade() else { return };
                match opened {
                    Ok((open, draft)) => this.take(Held { account, open, draft: Arc::new(draft), began_here: false }, false),
                    Err(problem) => this.cannot_open(&problem),
                }
            },
        );
    }

    /// A draft closed moments ago, open again as it was (the "Draft saved" toast's Undo).
    fn reopen(mail: &MailWindow, account: usize, open: Arc<OpenAccount>, draft: Arc<OpenDraft>, began_here: bool, id: Option<u64>) {
        let Some(this) = Self::build(mail) else { return };
        this.draft_id.set(id);
        this.take(Held { account, open, draft, began_here }, false);
    }

    fn find(user_id: &str, id: u64) -> Option<Rc<Composer>> {
        OPEN.with(|open| {
            let mut open = open.borrow_mut();
            open.retain(|composer| composer.strong_count() > 0);
            open.iter().filter_map(Weak::upgrade).find(|composer| {
                composer.draft_id.get() == Some(id)
                    && composer.held.borrow().as_ref().is_some_and(|held| composer.accounts[held.account].0.user_id == user_id)
            })
        })
    }

    /// The window, empty until a draft is taken up.
    fn build(mail: &MailWindow) -> Option<Rc<Self>> {
        let accounts = mail.opened();
        if accounts.is_empty() {
            return None;
        }
        let window = adw::Window::builder()
            .title("New Message")
            .default_width(760)
            .default_height(640)
            .width_request(360)
            .height_request(320)
            .build();
        if let Some(app) = mail.window().application() {
            window.set_application(Some(&app));
        }
        let title = adw::WindowTitle::new("New Message", "");
        let header = adw::HeaderBar::builder().title_widget(&title).build();
        // Send is shown where it goes; it comes with the next part of the composer.
        let send = gtk::Button::builder()
            .label("Send")
            .action_name("composer.send")
            .tooltip_text("Send (Ctrl+Return): not built yet")
            .build();
        send.add_css_class("suggested-action");
        header.pack_end(&send);
        let menu = gio::Menu::new();
        menu.append(Some("Delete Draft…"), Some("composer.delete-draft"));
        let menu_button = gtk::MenuButton::builder()
            .icon_name("view-more-symbolic")
            .menu_model(&menu)
            .tooltip_text("Message Menu")
            .build();
        header.pack_end(&menu_button);

        let labels = gtk::SizeGroup::new(gtk::SizeGroupMode::Horizontal);
        let row = |name: &str, field: &gtk::Widget| {
            let label = gtk::Label::builder().label(name).xalign(1.0).build();
            label.add_css_class("dimmed");
            labels.add_widget(&label);
            let row = gtk::Box::builder().spacing(12).margin_start(12).margin_end(12).margin_top(4).margin_bottom(4).build();
            row.append(&label);
            row.append(field);
            row
        };
        let from_label = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
        let from_button = gtk::MenuButton::builder().child(&from_label).build();
        from_button.add_css_class("flat");
        from_button.update_property(&[gtk::accessible::Property::Label("From")]);
        let from_row = row("From", from_button.upcast_ref());
        let to = Recipients::new("To");
        let to_row = row("To", to.widget());
        let cc_button = gtk::Button::builder().label("Cc").action_name("composer.show-cc").tooltip_text("Show Cc (Ctrl+Alt+C)").build();
        let bcc_button = gtk::Button::builder().label("Bcc").action_name("composer.show-bcc").tooltip_text("Show Bcc (Ctrl+Alt+B)").build();
        for button in [&cc_button, &bcc_button] {
            button.add_css_class("flat");
            to_row.append(button);
        }
        let cc = Recipients::new("Cc");
        let cc_row = row("Cc", cc.widget());
        cc_row.set_visible(false);
        let bcc = Recipients::new("Bcc");
        let bcc_row = row("Bcc", bcc.widget());
        bcc_row.set_visible(false);
        // A field shown needs no button.
        for (field, button) in [(&cc_row, &cc_button), (&bcc_row, &bcc_button)] {
            field.bind_property("visible", button, "visible").invert_boolean().sync_create().build();
        }
        let subject = gtk::Entry::builder().hexpand(true).has_frame(false).build();
        subject.update_property(&[gtk::accessible::Property::Label("Subject")]);
        let subject_row = row("Subject", subject.upcast_ref());
        let fields_box = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        for (at, part) in [&from_row, &to_row, &cc_row, &bcc_row, &subject_row].into_iter().enumerate() {
            if at > 0 {
                let line = gtk::Separator::new(gtk::Orientation::Horizontal);
                // A row's line hides with it.
                part.bind_property("visible", &line, "visible").sync_create().build();
                fields_box.append(&line);
            }
            fields_box.append(part);
        }
        fields_box.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
        fields_box.set_sensitive(false);

        let body = Body::new();
        let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
        content.append(&fields_box);
        content.append(body.widget());

        let format_toggle = gtk::ToggleButton::builder().label("Aa").tooltip_text("Show Formatting").focus_on_click(false).build();
        format_toggle.add_css_class("flat");
        let status = gtk::Label::builder().build();
        status.add_css_class("dimmed");
        let footer = gtk::ActionBar::new();
        footer.pack_start(&format_toggle);
        footer.pack_end(&status);
        let format_bar = format_bar();
        let revealer = gtk::Revealer::builder().child(&format_bar).reveal_child(false).build();
        format_toggle.bind_property("active", &revealer, "reveal-child").sync_create().build();

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&header);
        toolbar.set_content(Some(&content));
        toolbar.add_bottom_bar(&revealer);
        toolbar.add_bottom_bar(&footer);
        window.set_content(Some(&toolbar));

        let this = Rc::new(Self {
            window,
            mail: mail.clone(),
            accounts,
            senders: RefCell::default(),
            held: RefCell::default(),
            initial: RefCell::default(),
            draft_id: Cell::new(None),
            title,
            from_row,
            from_button,
            from_label,
            to,
            cc,
            bcc,
            cc_row,
            bcc_row,
            subject,
            body,
            status,
            format_toggle,
            fields_box,
            actions: gio::SimpleActionGroup::new(),
            pictures: RefCell::default(),
            timer: RefCell::default(),
            generation: Cell::new(0),
            loading: Cell::new(true),
            closing: Cell::new(false),
        });
        this.add_actions();
        this.add_keys();
        this.follow_changes();
        OPEN.with(|open| open.borrow_mut().push(Rc::downgrade(&this)));
        // The window holds the composer while it is open.
        let held = RefCell::new(Some(Rc::clone(&this)));
        this.window.connect_close_request(move |_| {
            if let Some(this) = held.borrow_mut().take() {
                this.closed();
            }
            glib::Propagation::Proceed
        });
        this.window.present();
        Some(this)
    }

    fn cannot_open(&self, problem: &str) {
        self.status.set_label(&format!("Could not open: {problem}"));
        self.closing.set(true);
    }

    /// Takes up `held`'s draft: reads what it says and the addresses it can go from, and shows them.
    fn take(self: &Rc<Self>, held: Held, new: bool) {
        let draft = Arc::clone(&held.draft);
        let accounts: Vec<Arc<OpenAccount>> = self.accounts.iter().map(|(_, open)| Arc::clone(open)).collect();
        self.held.replace(Some(held));
        let weak = Rc::downgrade(self);
        tasks::run(
            async move {
                let fields = draft.fields().await.map_err(|error| error.to_string())?;
                let sender = draft.sender().await.map_err(|error| error.to_string())?;
                let plain = draft.writes_plain().await.unwrap_or(false);
                let mut senders = Vec::new();
                for account in &accounts {
                    senders.push(account.sending_addresses().await.unwrap_or_default());
                }
                let mut pictures = Vec::new();
                for line in fields.body.lines() {
                    for inline in &line.content {
                        if let Inline::Picture(picture) = inline
                            && let Ok(loaded) = draft.picture(&format!("cid:{}", picture.cid)).await
                        {
                            pictures.push((picture.cid.clone(), loaded.data));
                        }
                    }
                }
                Ok::<_, String>((fields, sender, plain, senders, pictures))
            },
            move |read| {
                let Some(this) = weak.upgrade() else { return };
                match read {
                    Ok((fields, sender, plain, senders, pictures)) => {
                        let mut textures = this.pictures.borrow_mut();
                        for (cid, data) in pictures {
                            if let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_owned(data)) {
                                textures.insert(cid, texture);
                            }
                        }
                        drop(textures);
                        this.senders.replace(senders);
                        this.show(&fields, &sender, plain, new);
                    }
                    Err(problem) => this.cannot_open(&problem),
                }
            },
        );
    }

    /// Shows what the draft says, from `sender`.
    fn show(&self, fields: &DraftFields, sender: &str, plain: bool, new: bool) {
        self.loading.set(true);
        self.to.set_addresses(&fields.to);
        self.cc.set_addresses(&fields.cc);
        self.bcc.set_addresses(&fields.bcc);
        self.cc_row.set_visible(!fields.cc.is_empty() || self.cc_row.is_visible());
        self.bcc_row.set_visible(!fields.bcc.is_empty() || self.bcc_row.is_visible());
        self.subject.set_text(&fields.subject);
        self.body.load(&fields.body, &self.pictures.borrow());
        // A plain-text account's mail has no formatting to offer.
        self.format_toggle.set_visible(!plain);
        if plain {
            self.format_toggle.set_active(false);
        }
        self.show_from(sender);
        if new {
            // As read back from the view, so the two compare alike.
            self.initial.replace(Some(self.fields()));
        }
        self.fields_box.set_sensitive(true);
        self.status.set_label(if new { "" } else { "Saved" });
        self.loading.set(false);
        self.show_title();
        if fields.to.is_empty() {
            self.to.grab_focus();
        } else {
            self.body.view().grab_focus();
        }
    }

    /// The From row: shown with two accounts or more, or one account with more than one address.
    fn show_from(&self, sender: &str) {
        let Some(account) = self.held.borrow().as_ref().map(|held| held.account) else { return };
        let senders = self.senders.borrow();
        let menu = gio::Menu::new();
        for (index, (kept, _)) in self.accounts.iter().enumerate() {
            let section = gio::Menu::new();
            for address in senders.get(index).into_iter().flatten() {
                let item = gio::MenuItem::new(Some(&shown(address)), None);
                item.set_action_and_target_value(Some("composer.from"), Some(&format!("{index}:{}", address.email).to_variant()));
                section.append_item(&item);
            }
            let heading = (self.accounts.len() > 1).then(|| label(kept));
            menu.append_section(heading.as_deref(), &section);
        }
        self.from_button.set_menu_model(Some(&menu));
        let current = senders.get(account).and_then(|addresses| addresses.iter().find(|address| address.email == sender));
        self.from_label.set_label(&current.map_or_else(|| sender.to_owned(), shown));
        if let Some(action) = self.actions.lookup_action("from").and_downcast::<gio::SimpleAction>() {
            action.set_state(&format!("{account}:{sender}").to_variant());
        }
        let several = senders.get(account).is_some_and(|addresses| addresses.len() > 1);
        self.from_row.set_visible(self.accounts.len() > 1 || several);
    }

    /// The window's title: the subject, or "New Message", naming the account when several are open.
    fn show_title(&self) {
        let subject = self.subject.text();
        let subject = subject.trim();
        let mut title = if subject.is_empty() { "New Message".to_owned() } else { subject.to_owned() };
        if self.accounts.len() > 1
            && let Some(held) = &*self.held.borrow()
        {
            title = format!("{title}, {}", label(&self.accounts[held.account].0));
        }
        self.title.set_title(&title);
        self.window.set_title(Some(&title));
    }

    /// Whether nothing is written in a new message: it says nothing, or only what it began with.
    fn nothing_written(&self, fields: &DraftFields) -> bool {
        fields.is_blank() || self.initial.borrow().as_ref().is_some_and(|initial| initial.says_the_same(fields))
    }

    fn fields(&self) -> DraftFields {
        DraftFields {
            to: self.to.addresses(),
            cc: self.cc.addresses(),
            bcc: self.bcc.addresses(),
            subject: self.subject.text().to_string(),
            body: self.body.document(),
        }
    }

    // --- Saving.

    fn follow_changes(self: &Rc<Self>) {
        let changed = {
            let weak = Rc::downgrade(self);
            move || {
                if let Some(this) = weak.upgrade() {
                    this.changed();
                }
            }
        };
        for field in [&self.to, &self.cc, &self.bcc] {
            field.connect_changed(changed.clone());
        }
        let subject = changed.clone();
        self.subject.connect_changed(move |_| subject());
        self.body.connect_changed(changed);
        let weak = Rc::downgrade(self);
        self.body.connect_formats(move |formats| {
            if let Some(this) = weak.upgrade() {
                this.show_formats(formats);
            }
        });
    }

    /// Something changed: the title follows, and the draft is saved once typing stops.
    fn changed(self: &Rc<Self>) {
        if self.loading.get() || self.closing.get() {
            return;
        }
        self.show_title();
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
        let weak = Rc::downgrade(self);
        let timer = glib::timeout_add_local_once(SAVE_AFTER, move || {
            if let Some(this) = weak.upgrade() {
                this.timer.replace(None);
                this.save();
            }
        });
        self.timer.replace(Some(timer));
    }

    /// Saves the draft now through the SDK's queue, the footer saying how it stands. A new message with nothing
    /// written is not saved: nothing goes to Proton until something is.
    fn save(self: &Rc<Self>) {
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
        if self.loading.get() || self.closing.get() {
            return;
        }
        let Some((draft, began_here)) = self.held.borrow().as_ref().map(|held| (Arc::clone(&held.draft), held.began_here)) else {
            return;
        };
        let fields = self.fields();
        if began_here && !draft.at_proton() && self.nothing_written(&fields) {
            return;
        }
        let generation = self.generation.get() + 1;
        self.generation.set(generation);
        self.status.set_label("Saving…");
        let (tell, told) = async_channel::unbounded::<Saving>();
        tasks::runtime().spawn(async move {
            let mut pending = match draft.save(&fields).await {
                Ok(pending) => pending,
                Err(error) => {
                    let _ = tell.send(Saving::Failed(error.to_string())).await;
                    return;
                }
            };
            loop {
                match pending.settled(PATIENCE).await {
                    Some(Ok(())) => {
                        let _ = tell.send(Saving::Saved(draft.id().await.ok())).await;
                        break;
                    }
                    Some(Err(error)) => {
                        // Tried again at the next change.
                        draft.forget_saved();
                        let _ = tell.send(Saving::Failed(error.to_string())).await;
                        break;
                    }
                    None if !draft.online() && tell.send(Saving::Offline).await.is_err() => break,
                    None => {}
                }
            }
        });
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            while let Ok(saving) = told.recv().await {
                let Some(this) = weak.upgrade() else { break };
                if let Saving::Saved(Some(id)) = saving {
                    this.draft_id.set(Some(id));
                }
                if this.generation.get() != generation {
                    continue;
                }
                this.status.set_label(&match saving {
                    Saving::Saved(_) => "Saved".to_owned(),
                    Saving::Offline => "Not saved: offline".to_owned(),
                    Saving::Failed(problem) => format!("Not saved: {problem}"),
                });
            }
        });
    }

    /// The window closed: the draft saved and kept, with "Draft saved" and Undo in the Mail window; or, with nothing
    /// written in a new message, thrown away.
    fn closed(&self) {
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
        OPEN.with(|open| open.borrow_mut().retain(|composer| !std::ptr::eq(composer.as_ptr(), self)));
        if self.closing.replace(true) {
            return;
        }
        let Some(held) = self.held.borrow_mut().take() else { return };
        let draft = Arc::clone(&held.draft);
        // Closed before the draft showed: its fields say nothing yet, and must never be saved over it.
        if self.loading.get() {
            if held.began_here {
                tasks::runtime().spawn(async move {
                    if let Ok(pending) = draft.discard().await {
                        let _ = pending.done(Duration::from_secs(60)).await;
                    }
                });
            }
            return;
        }
        let fields = self.fields();
        if held.began_here && self.nothing_written(&fields) {
            tasks::runtime().spawn(async move {
                if let Ok(pending) = draft.discard().await {
                    let _ = pending.done(Duration::from_secs(60)).await;
                }
            });
            return;
        }
        tasks::runtime().spawn(async move {
            if let Ok(pending) = draft.save(&fields).await {
                let _ = pending.done(Duration::from_secs(60)).await;
            }
        });
        let mail = self.mail.clone();
        let id = self.draft_id.get();
        let again = RefCell::new(Some(held));
        self.mail.toast_with("Draft saved", "Undo", move || {
            if let Some(held) = again.borrow_mut().take() {
                Composer::reopen(&mail, held.account, held.open, held.draft, held.began_here, id);
            }
        });
    }

    // --- Commands.

    fn add_actions(self: &Rc<Self>) {
        let plain = |name: &str, run: fn(&Rc<Composer>)| {
            let action = gio::SimpleAction::new(name, None);
            let weak = Rc::downgrade(self);
            action.connect_activate(move |_, _| {
                if let Some(this) = weak.upgrade() {
                    run(&this);
                }
            });
            self.actions.add_action(&action);
        };
        plain("show-cc", |this| {
            this.cc_row.set_visible(true);
            this.cc.grab_focus();
        });
        plain("show-bcc", |this| {
            this.bcc_row.set_visible(true);
            this.bcc.grab_focus();
        });
        plain("save", |this| this.save());
        plain("close", |this| this.window.close());
        plain("delete-draft", |this| this.delete_draft());
        plain("link", |this| this.link());
        plain("remove-formatting", |this| this.body.remove_formatting());
        plain("quote-more", |this| this.body.quote(true));
        plain("quote-less", |this| this.body.quote(false));
        let send = gio::SimpleAction::new("send", None);
        send.set_enabled(false);
        self.actions.add_action(&send);
        for (name, mark) in [("bold", Mark::Bold), ("italic", Mark::Italic), ("underline", Mark::Underline), ("strikethrough", Mark::Strike)] {
            let action = gio::SimpleAction::new_stateful(name, None, &false.to_variant());
            let body = self.body.clone();
            action.connect_activate(move |_, _| body.toggle(mark));
            self.actions.add_action(&action);
        }
        for (name, ordered) in [("bulleted-list", false), ("numbered-list", true)] {
            let action = gio::SimpleAction::new_stateful(name, None, &false.to_variant());
            let body = self.body.clone();
            action.connect_activate(move |_, _| body.toggle_list(ordered));
            self.actions.add_action(&action);
        }
        let from = gio::SimpleAction::new_stateful("from", Some(glib::VariantTy::STRING), &"".to_variant());
        let weak = Rc::downgrade(self);
        from.connect_activate(move |_, chosen| {
            let (Some(this), Some(chosen)) = (weak.upgrade(), chosen.and_then(|chosen| chosen.get::<String>())) else { return };
            if let Some((account, email)) = chosen.split_once(':')
                && let Ok(account) = account.parse::<usize>()
            {
                this.change_from(account, email.to_owned());
            }
        });
        self.actions.add_action(&from);
        self.window.insert_action_group("composer", Some(&self.actions));
    }

    /// The composer's keys (`docs/shortcuts.md`, "Composer"): the window's, and the body's while it has the focus.
    fn add_keys(&self) {
        let shortcut = |keys: &str, action: &str| {
            gtk::Shortcut::new(gtk::ShortcutTrigger::parse_string(keys), Some(gtk::NamedAction::new(action)))
        };
        let window = gtk::ShortcutController::new();
        window.set_scope(gtk::ShortcutScope::Local);
        for (keys, action) in [
            ("<Control>Return", "composer.send"),
            ("<Control>s", "composer.save"),
            ("<Control><Alt>c", "composer.show-cc"),
            ("<Control><Alt>b", "composer.show-bcc"),
            ("Escape", "composer.close"),
        ] {
            window.add_shortcut(shortcut(keys, action));
        }
        self.window.add_controller(window);
        // Before the text: GTK's text views and fields take Ctrl+Shift+Delete for deleting to the line's end.
        let first = gtk::ShortcutController::new();
        first.set_propagation_phase(gtk::PropagationPhase::Capture);
        first.add_shortcut(shortcut("<Control><Shift>Delete", "composer.delete-draft"));
        self.window.add_controller(first);
        let body = gtk::ShortcutController::new();
        body.set_propagation_phase(gtk::PropagationPhase::Capture);
        for (keys, action) in [
            ("<Control>b", "composer.bold"),
            ("<Control>i", "composer.italic"),
            ("<Control>u", "composer.underline"),
            ("<Control><Shift>x", "composer.strikethrough"),
            ("<Control>k", "composer.link"),
            ("<Control>apostrophe|<Control>bracketleft", "composer.quote-more"),
            ("<Control><Alt>apostrophe|<Control>bracketright", "composer.quote-less"),
        ] {
            body.add_shortcut(shortcut(keys, action));
        }
        self.body.view().add_controller(body);
    }

    /// The format bar's buttons as the caret's or the selection's look is.
    fn show_formats(&self, formats: &Formats) {
        let set = |name: &str, on: bool| {
            if let Some(action) = self.actions.lookup_action(name).and_downcast::<gio::SimpleAction>() {
                action.set_state(&on.to_variant());
            }
        };
        set("bold", formats.marks.bold);
        set("italic", formats.marks.italic);
        set("underline", formats.marks.underline);
        set("strikethrough", formats.marks.strike);
        set("bulleted-list", formats.list == Some(false));
        set("numbered-list", formats.list == Some(true));
        if let Some(action) = self.actions.lookup_action("quote-less").and_downcast::<gio::SimpleAction>() {
            action.set_enabled(formats.quote > 0);
        }
    }

    /// Link… (Ctrl+K): an address for the selection or the link at the caret, or text and an address at the caret.
    fn link(self: &Rc<Self>) {
        let (text, address) = self.body.link_start();
        let dialog = adw::AlertDialog::builder().heading(if address.is_some() { "Edit Link" } else { "Add Link" }).build();
        let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).build();
        list.add_css_class("boxed-list");
        let words = adw::EntryRow::builder().title("Text").build();
        if text.is_none() {
            list.append(&words);
        }
        let place = adw::EntryRow::builder().title("Address").text(address.clone().unwrap_or_default()).build();
        place.set_input_purpose(gtk::InputPurpose::Url);
        list.append(&place);
        dialog.set_extra_child(Some(&list));
        dialog.add_response("cancel", "Cancel");
        if address.is_some() {
            dialog.add_response("remove", "Remove Link");
            dialog.set_response_appearance("remove", adw::ResponseAppearance::Destructive);
        }
        dialog.add_response("apply", if address.is_some() { "Change" } else { "Add" });
        dialog.set_response_appearance("apply", adw::ResponseAppearance::Suggested);
        dialog.set_default_response(Some("apply"));
        dialog.set_close_response("cancel");
        place.set_activates_default(true);
        words.set_activates_default(true);
        let check = {
            let (dialog, place) = (dialog.clone(), place.clone());
            move || dialog.set_response_enabled("apply", link_address(&place.text()).is_some())
        };
        check();
        place.connect_changed(move |_| check());
        let weak = Rc::downgrade(self);
        let (typed_words, typed_place) = (words.clone(), place.clone());
        dialog.connect_response(None, move |_, response| {
            let (words, place) = (&typed_words, &typed_place);
            let Some(this) = weak.upgrade() else { return };
            match response {
                "apply" => {
                    if let Some(address) = link_address(&place.text()) {
                        this.body.set_link(Some(&address), &words.text());
                    }
                }
                "remove" => this.body.set_link(None, ""),
                _ => {}
            }
            this.body.view().grab_focus();
        });
        dialog.present(Some(&self.window));
        if text.is_none() {
            words.grab_focus();
        } else {
            place.grab_focus();
        }
    }

    /// Delete Draft…: asks first only when Proton has the draft; then it goes, and the window closes.
    fn delete_draft(self: &Rc<Self>) {
        let Some(draft) = self.held.borrow().as_ref().map(|held| Arc::clone(&held.draft)) else { return };
        if !draft.at_proton() {
            self.discard_and_close();
            return;
        }
        let dialog = adw::AlertDialog::builder()
            .heading("Delete Draft?")
            .body("It is deleted from Drafts on every device.")
            .build();
        dialog.add_response("cancel", "Cancel");
        dialog.add_response("delete", "Delete");
        dialog.set_response_appearance("delete", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let weak = Rc::downgrade(self);
        dialog.connect_response(None, move |_, response| {
            if response == "delete"
                && let Some(this) = weak.upgrade()
            {
                this.discard_and_close();
            }
        });
        dialog.present(Some(&self.window));
    }

    fn discard_and_close(&self) {
        self.closing.set(true);
        if let Some(timer) = self.timer.borrow_mut().take() {
            timer.remove();
        }
        if let Some(held) = self.held.borrow_mut().take() {
            let draft = held.draft;
            tasks::runtime().spawn(async move {
                if let Ok(pending) = draft.discard().await {
                    let _ = pending.done(Duration::from_secs(60)).await;
                }
            });
        }
        self.window.close();
    }

    /// From: another address of the same account (its signature swapped in), or one of another account (the draft
    /// moves there: a new draft with what is written, the old one thrown away).
    fn change_from(self: &Rc<Self>, account: usize, email: String) {
        let Some((current, draft, began_here)) =
            self.held.borrow().as_ref().map(|held| (held.account, Arc::clone(&held.draft), held.began_here))
        else {
            return;
        };
        let Some((_, open)) = self.accounts.get(account).cloned() else { return };
        let fields = self.fields();
        // A From changed before anything is written leaves nothing written.
        let untouched = self.nothing_written(&fields);
        let weak = Rc::downgrade(self);
        if account == current {
            let chosen = email.clone();
            tasks::run(async move { draft.change_sender(&chosen, &fields).await.map_err(|error| error.to_string()) }, move |body| {
                let Some(this) = weak.upgrade() else { return };
                match body {
                    Ok(body) => {
                        this.loading.set(true);
                        this.body.load(&body, &this.pictures.borrow());
                        this.loading.set(false);
                        this.show_from(&email);
                        if untouched {
                            this.initial.replace(Some(this.fields()));
                        }
                        this.changed();
                    }
                    Err(problem) => this.status.set_label(&format!("Not changed: {problem}")),
                }
            });
            return;
        }
        let saved = draft.at_proton();
        let chosen = email.clone();
        tasks::run(
            async move {
                let (moved, body) = open.new_draft_with(&chosen, &fields).await.map_err(|error| error.to_string())?;
                // The draft now lives in the other account: the old one goes, from Proton too when it has it.
                if let Ok(pending) = draft.discard().await {
                    let _ = pending.done(Duration::from_secs(30)).await;
                }
                Ok::<_, String>((open, moved, body))
            },
            move |moved| {
                let Some(this) = weak.upgrade() else { return };
                match moved {
                    Ok((open, moved, body)) => {
                        this.held.replace(Some(Held { account, open, draft: Arc::new(moved), began_here: began_here || saved }));
                        this.draft_id.set(None);
                        this.loading.set(true);
                        this.body.load(&body, &this.pictures.borrow());
                        this.loading.set(false);
                        this.show_from(&email);
                        this.show_title();
                        if untouched {
                            this.initial.replace(Some(this.fields()));
                        }
                        if saved {
                            this.save();
                        } else {
                            this.changed();
                        }
                    }
                    Err(problem) => this.status.set_label(&format!("Not moved: {problem}")),
                }
            },
        );
    }
}

/// An address as From shows it: "Jane Doe <jane@example.com>", or the address alone.
fn shown(address: &SenderAddress) -> String {
    if address.name.trim().is_empty() { address.email.clone() } else { format!("{} <{}>", address.name, address.email) }
}

/// The address a link may take, as typed: `http`, `https` and `mailto` as they are, an address with "@" as `mailto:`,
/// anything else as a web address; the composer's document holds only these.
fn link_address(typed: &str) -> Option<String> {
    let typed = typed.trim();
    if typed.is_empty() || typed.contains(char::is_whitespace) {
        return None;
    }
    let lower = typed.to_ascii_lowercase();
    if ["http://", "https://", "mailto:"].iter().any(|scheme| lower.starts_with(scheme)) {
        return (typed.len() > lower.find(':').unwrap_or(0) + 1).then(|| typed.to_owned());
    }
    if lower.contains("://") || lower.starts_with("javascript:") {
        return None;
    }
    if !typed.contains('/') && typed.contains('@') {
        return Some(format!("mailto:{typed}"));
    }
    typed.contains('.').then(|| format!("https://{typed}"))
}

/// The format bar (DESIGN.md, "The composer"): Bold, Italic, Underline, Strikethrough, the lists, Link…, Remove
/// Formatting, and the quote level.
fn format_bar() -> gtk::Box {
    let bar = gtk::Box::builder().spacing(4).margin_start(6).margin_end(6).margin_top(6).margin_bottom(6).build();
    let group = |buttons: &[(&str, &str, &str, bool)]| {
        let linked = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        linked.add_css_class("linked");
        for (icon, tip, action, toggle) in buttons {
            // The caret stays in the text: a click formats where it is.
            let button: gtk::Widget = if *toggle {
                gtk::ToggleButton::builder().icon_name(*icon).tooltip_text(*tip).action_name(*action).focus_on_click(false).build().upcast()
            } else {
                gtk::Button::builder().icon_name(*icon).tooltip_text(*tip).action_name(*action).focus_on_click(false).build().upcast()
            };
            linked.append(&button);
        }
        linked
    };
    bar.append(&group(&[
        ("format-text-bold-symbolic", "Bold (Ctrl+B)", "composer.bold", true),
        ("format-text-italic-symbolic", "Italic (Ctrl+I)", "composer.italic", true),
        ("format-text-underline-symbolic", "Underline (Ctrl+U)", "composer.underline", true),
        ("format-text-strikethrough-symbolic", "Strikethrough (Ctrl+Shift+X)", "composer.strikethrough", true),
    ]));
    bar.append(&group(&[
        ("view-list-bullet-symbolic", "Bulleted List", "composer.bulleted-list", true),
        ("view-list-ordered-symbolic", "Numbered List", "composer.numbered-list", true),
    ]));
    bar.append(&group(&[
        ("format-indent-more-symbolic", "Quote More (Ctrl+')", "composer.quote-more", false),
        ("format-indent-less-symbolic", "Quote Less (Ctrl+Alt+')", "composer.quote-less", false),
    ]));
    bar.append(&group(&[("insert-link-symbolic", "Link… (Ctrl+K)", "composer.link", false)]));
    bar.append(&group(&[("edit-clear-all-symbolic", "Remove Formatting", "composer.remove-formatting", false)]));
    bar
}

#[cfg(test)]
mod tests {
    use super::link_address;

    #[test]
    fn links_take_only_what_the_document_holds() {
        assert_eq!(link_address("https://proton.me").as_deref(), Some("https://proton.me"));
        assert_eq!(link_address("proton.me/mail").as_deref(), Some("https://proton.me/mail"));
        assert_eq!(link_address("anna@example.com").as_deref(), Some("mailto:anna@example.com"));
        assert_eq!(link_address("MAILTO:anna@example.com").as_deref(), Some("MAILTO:anna@example.com"));
        for refused in ["", "javascript:alert(1)", "ftp://example.com", "two words", "plain", "https:"] {
            assert_eq!(link_address(refused), None, "{refused}");
        }
    }
}
