//! A throwaway prototype of Preferences' Sync page, two ways, for the maintainer to choose between (ROADMAP.md,
//! "Contacts across accounts", package S3). Static words and widgets: nothing here is the core's.
//!
//! `s3-prototype WHICH`, WHICH being one of plain-off, plain-on, plain-one, guided-off, guided-on, guided-one, preview,
//! preview-call-out. With `S3_PNG=file.png` the window is drawn to that file and the program ends (broadway: see
//! `render.sh`).

use adw::prelude::*;
use gtk::glib;

const CSS: &str = "
.s3-box { padding: 8px 16px; border-radius: 10px; border: 1px solid alpha(currentColor, 0.28); background: alpha(currentColor, 0.04); }
.s3-box.main { border-color: @accent_bg_color; border-width: 2px; }
.s3-box.faded { background: none; border-style: dashed; }
.s3-pill { font-size: smaller; font-weight: bold; padding: 1px 9px; border-radius: 99px; background: alpha(@accent_bg_color, 0.18); color: @accent_color; }
.s3-way { font-size: smaller; padding: 0 8px; border-radius: 99px; background: alpha(currentColor, 0.08); }
.s3-callout { padding: 8px 12px; border-radius: 8px; background: alpha(@warning_bg_color, 0.25); }
";

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    gtk::Label::builder().label(text).css_classes(classes.to_vec()).wrap(true).xalign(0.0).build()
}

/// What `adw::PreferencesPage` is, without its scroller, so a picture can be drawn at the page's whole height.
#[derive(Clone)]
struct Page(gtk::Box);

impl Page {
    fn new() -> Self {
        Self(gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(24).margin_top(24).margin_bottom(24).margin_start(12).margin_end(12).build())
    }

    fn add(&self, group: &adw::PreferencesGroup) {
        self.0.append(group);
    }

    fn widget(&self) -> gtk::Widget {
        adw::Clamp::builder().maximum_size(640).child(&self.0).build().upcast()
    }
}

/// A small drawing: the accounts as boxes, an arrow for the direction, "copies" on the follower.
fn drawing(copying: bool) -> gtk::Widget {
    fn account(name: &str, line: &str, main: bool, copies: bool, faded: bool) -> gtk::Box {
        let inner = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).halign(gtk::Align::Center).build();
        let title = gtk::Box::builder().spacing(8).halign(gtk::Align::Center).build();
        title.append(&label(name, &["heading"]));
        if copies {
            title.append(&label("copies", &["s3-pill"]));
        }
        inner.append(&title);
        inner.append(&label(line, &["caption", "dim-label"]));
        let mut classes = vec!["s3-box"];
        if main {
            classes.push("main");
        }
        if faded {
            classes.push("faded");
        }
        let outer = gtk::Box::builder().css_classes(classes).build();
        outer.append(&inner);
        outer
    }
    let row = gtk::Box::builder().spacing(14).halign(gtk::Align::Center).margin_top(6).margin_bottom(12).build();
    if copying {
        row.append(&account("Private", "main · 400 contacts", true, false, false));
        let arrow = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
        arrow.append(&label("each change, one way", &["caption", "dim-label"]));
        arrow.append(&gtk::Image::builder().icon_name("go-next-symbolic").pixel_size(32).build());
        row.append(&arrow);
        row.append(&account("Work", "400 of Private's, kept for its web interface", false, true, false));
    } else {
        row.append(&account("Private", "main · 400 contacts", true, false, false));
        row.append(&gtk::Label::builder().label("nothing moves\nbetween them").css_classes(["caption", "dim-label"]).justify(gtk::Justification::Center).build());
        row.append(&account("Work", "its own 12 contacts", false, false, true));
    }
    row.upcast()
}

fn way_tag(text: &str) -> gtk::Label {
    let tag = gtk::Label::builder().label(text).css_classes(["s3-way"]).build();
    tag.set_valign(gtk::Align::Center);
    tag
}

fn group(title: &str, description: &str) -> adw::PreferencesGroup {
    adw::PreferencesGroup::builder().title(title).description(description).build()
}

fn switch(title: &str, subtitle: &str, on: bool) -> adw::SwitchRow {
    adw::SwitchRow::builder().title(title).subtitle(subtitle).active(on).build()
}

fn combo(title: &str, subtitle: &str, items: &[&str], at: u32) -> adw::ComboRow {
    adw::ComboRow::builder().title(title).subtitle(subtitle).model(&gtk::StringList::new(items)).selected(at).build()
}

fn action(title: &str, subtitle: &str) -> adw::ActionRow {
    adw::ActionRow::builder().title(title).subtitle(subtitle).build()
}

fn button(text: &str, suggested: bool) -> gtk::Button {
    let button = gtk::Button::builder().label(text).valign(gtk::Align::Center).build();
    if suggested {
        button.add_css_class("suggested-action");
    }
    button
}

/// Between Your Accounts, as the core would say it for two accounts, with or without the copy on.
fn between(page: &Page, on: bool) {
    let main = group(
        "Between Your Accounts",
        "One of your accounts is the main one: new contacts are saved there and its cards are read first. The others can \
         hold a copy of its contacts, for their own web interface.",
    );
    main.add(&drawing(on));
    main.add(&combo("Main Contacts Account", "Private", &["The Account in Use", "Private", "Work"], 1));
    page.add(&main);

    let copy = group("Copy Contacts To", "A change to a contact in Private reaches Work. Never the other way: Work's copies are Cera's, not yours to edit.");
    if on {
        let row = switch("Work", "Copied 120 of 400 · about an hour more", true);
        let bar = gtk::ProgressBar::builder().fraction(0.3).valign(gtk::Align::Center).width_request(120).build();
        row.add_suffix(&bar);
        copy.add(&row);
        let added = action("1 contact added in Work outside Cera", "“Cera test: Anna Berg”. Moved into Private, it is copied back to Work");
        let (move_to, delete) = (button("Move to Private", false), button("Delete", false));
        added.add_suffix(&move_to);
        added.add_suffix(&delete);
        copy.add(&added);
        copy.add(&action("2 copies were changed in Work outside Cera", "Private's version replaces each at its next change"));
        copy.add(&combo("When a Contact Is Added Outside Cera", "Said here, and asked about, until you choose", &["Ask", "Move to Private", "Delete"], 0));
        copy.add(&switch(
            "Copy Encryption Keys Too",
            "Off: a copy carries the details only, and Work keeps its own keys and trust for each address",
            false,
        ));
        let backups = action("Backups", "Private (400) and Work (12), today 12:04, with every picture · ~/.local/share/cera/contacts-bond/backups");
        backups.add_suffix(&button("Restore…", false));
        backups.add_suffix(&button("Remove", false));
        copy.add(&backups);
    } else {
        copy.add(&switch("Work", "Off", false));
    }
    page.add(&copy);
}

fn other_apps(page: &Page, accounts: usize) {
    let apps = group("With Other Apps on This Computer", "Calendars and contacts that other apps here can read, or that Cera reads from them. The arrow says which way each goes.");
    let rows: [(&str, &str, &str, bool); 4] = [
        ("Show Events in the System Calendar", "Your events appear in the top bar’s clock and GNOME Calendar, read-only there", "Cera → System", false),
        ("Calendars from the System", "A calendar on this computer is copied into a Proton calendar, and kept in step", "System → Proton", false),
        ("Contacts from the System", "An address book on this computer is copied into Proton, and kept in step", "System → Proton", false),
        ("Serve to Other Apps", "Thunderbird, Evolution and others read and change your calendars and contacts through Cera", "both ways", false),
    ];
    for (title, subtitle, way, on) in rows {
        let row = adw::ExpanderRow::builder().title(title).subtitle(subtitle).show_enable_switch(true).enable_expansion(on).build();
        row.add_suffix(&way_tag(way));
        if accounts > 1 {
            row.add_row(&switch("Private", "", false));
            row.add_row(&switch("Work", "", false));
        }
        apps.add(&row);
    }
    page.add(&apps);
}

fn plain(on: bool, accounts: usize) -> Page {
    let page = Page::new();
    if accounts > 1 {
        between(&page, on);
    }
    other_apps(&page, accounts);
    page
}

fn guided(on: bool, accounts: usize) -> Page {
    let page = Page::new();
    let ways = group("How do you keep your contacts?", "Choose the way that fits; it sets up the rows below, which you can still change one by one.");
    let first = gtk::CheckButton::new();
    let mut at = 0;
    let mut choices: Vec<(&str, &str)> = Vec::new();
    if accounts > 1 {
        choices.push(("Each account keeps its own", "Nothing moves between accounts. Private's contacts stay in Private, Work's in Work"));
        choices.push(("All in one account", "New contacts are saved in Private, and its cards are read first. The others are left as they are"));
        choices.push(("One account, copied to the others", "Private's contacts are copied to Work for its web interface. Cera shows one list"));
    } else {
        choices.push(("Only in Proton", "Your contacts live in your Proton account"));
    }
    for (index, (title, subtitle)) in choices.iter().enumerate() {
        let radio = gtk::CheckButton::new();
        radio.set_group(Some(&first));
        let row = action(title, subtitle);
        row.add_prefix(&radio);
        row.set_activatable_widget(Some(&radio));
        let chosen = if on { 2 } else { 0 };
        if index == chosen && accounts > 1 {
            radio.set_active(true);
            at = index;
        }
        ways.add(&row);
    }
    let apps = switch("Also in Other Apps on This Computer", "GNOME Calendar and Contacts, Thunderbird, Evolution: shows the rows at the end of this page", false);
    let _ = (first, at);
    page.add(&ways);
    let other = group("", "");
    other.add(&apps);
    page.add(&other);
    if accounts > 1 {
        between(&page, on);
    }
    other_apps(&page, accounts);
    page
}

/// The window the preview of the bond is shown in, as an alert dialog's content.
fn preview(call_out: bool) -> gtk::Widget {
    let content = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).width_request(520).margin_top(4).build();
    if call_out {
        content.append(&label("Private has 20 contacts and Work has 400. Did you mean Work as the main account?", &["s3-callout"]));
    }
    content.append(&drawing(true));
    let facts = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    facts.append(&action("Private → Work", "Cera’s copies follow Private"));
    facts.append(&action("Private’s 400 contacts are copied to Work", "30 of them there already by address"));
    facts.append(&action("Backed up first", "Private and Work, every contact with its picture (3 pictures fetched for it)"));
    facts.append(&action("Takes about an hour and a half", "Five contacts a minute, nearest first. You will not see it: Cera shows Private’s list"));
    content.append(&facts);
    content.append(&label("Work has 12 contacts of its own", &["heading"]));
    let own = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    let first = gtk::CheckButton::new();
    for (index, (title, subtitle)) in [
        ("Bring Them Into Private", "Copied into Private, matched by address so no one is there twice (3 there already), then back to Work as copies"),
        ("Delete Them from Work", "Deleted from Work, which then holds exactly what Private gives it"),
    ]
    .into_iter()
    .enumerate()
    {
        let radio = gtk::CheckButton::new();
        radio.set_group(Some(&first));
        radio.set_active(index == 0);
        let row = action(title, subtitle);
        row.add_prefix(&radio);
        row.set_activatable_widget(Some(&radio));
        own.append(&row);
    }
    content.append(&own);
    content.upcast()
}

fn main() -> glib::ExitCode {
    let which = std::env::args().nth(1).unwrap_or_else(|| "plain-off".to_owned());
    let app = adw::Application::builder().application_id("dev.hviid.CeraS3Prototype").flags(gtk::gio::ApplicationFlags::NON_UNIQUE).build();
    app.connect_activate(move |app| {
        let provider = gtk::CssProvider::new();
        provider.load_from_string(CSS);
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let (widget, height): (gtk::Widget, i32) = match which.as_str() {
            "plain-off" => (plain(false, 2).widget(), 0),
            "plain-on" => (plain(true, 2).widget(), 0),
            "plain-one" => (plain(false, 1).widget(), 0),
            "guided-off" => (guided(false, 2).widget(), 0),
            "guided-on" => (guided(true, 2).widget(), 0),
            "guided-one" => (guided(false, 1).widget(), 0),
            "preview" | "preview-call-out" => {
                // Drawn as a window of the dialog's size: the real one is an `adw::AlertDialog` with this as its extra child.
                let call_out = which.ends_with("call-out");
                let body = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(14).margin_top(18).margin_bottom(18).margin_start(18).margin_end(18).build();
                body.append(&gtk::Label::builder().label("Copy Private’s Contacts to Work?").css_classes(["title-2"]).build());
                body.append(&preview(call_out));
                let buttons = gtk::Box::builder().spacing(12).homogeneous(true).margin_top(6).build();
                buttons.append(&button("Cancel", false));
                buttons.append(&button("Back Up and Copy", true));
                body.append(&buttons);
                (body.upcast(), 0)
            }
            other => panic!("unknown picture {other}"),
        };
        let window = adw::ApplicationWindow::builder().application(app).default_width(780).default_height(if height == 0 { -1 } else { height }).title("Sync").build();
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::builder().title_widget(&adw::WindowTitle::new("Sync", "Preferences")).build());
        toolbar.set_content(Some(&widget));
        window.set_content(Some(&toolbar));
        window.present();
        finish(&window, &window);
    });
    app.run_with_args::<&str>(&[])
}

/// Draws `window` into the file `S3_PNG` names, if set, and ends.
fn finish(window: &adw::ApplicationWindow, root: &adw::ApplicationWindow) {
    let Ok(path) = std::env::var("S3_PNG") else { return };
    let (window, root) = (window.clone(), root.clone());
    glib::timeout_add_local_once(std::time::Duration::from_millis(2200), move || {
        let (w, h) = (window.width(), window.height());
        let paintable = gtk::WidgetPaintable::new(Some(&window));
        let snapshot = gtk::Snapshot::new();
        paintable.snapshot(&snapshot, f64::from(w), f64::from(h));
        let node = snapshot.to_node().expect("something drawn");
        let renderer = window.native().and_then(|native| native.renderer()).expect("a renderer");
        let texture = renderer.render_texture(&node, Some(&gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32)));
        texture.save_to_png(&path).expect("the picture is saved");
        root.application().unwrap().quit();
    });
}
