//! A received message's files (DESIGN.md, "The conversation", Attachments): a strip of cards under the body, one per file
//! that is not a picture of the body, each with its icon, name and size. A click or Space previews it (a picture, or
//! text, in a dialog; any other file offers Open), its menu opens it with the default app, saves it where the file
//! chooser says, and Save All… saves every card into a folder. A card dragged out gives the file to Files, an email or
//! an editor.
//!
//! A file is fetched from Proton only when the person asks (preview, Open, Save, Save All or a drag that a receiving app
//! reads), once, and kept encrypted as Proton sent it. Save and the preview decrypt into memory; Open uses the SDK's
//! private folder of decrypted files, cleared at each start and stop; a drag out is written, when the receiving app
//! asks, into the runtime folder's `drag` folder, the person's alone and cleared at each start and stop (`docs/design/
//! drag-and-drop.md`, section 8). A message that expires is never dragged out. Flatpak: the file chooser and Open go
//! through the portals (`gtk::FileDialog`, `gtk::FileLauncher`); the runtime folder is the sandbox's own.

use std::cell::{Cell, RefCell};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::bodies::MessageFile;
use cera_core::core::OpenAccount;
use cera_core::drafts::size_words;
use cera_core::files::FileError;
use gtk::subclass::prelude::*;
use gtk::{gdk, gio, glib};

use crate::mail_window::MailWindow;
use crate::tasks;

/// The folder a drag out writes into: `$XDG_RUNTIME_DIR/dev.hviid.Cera/drag` (memory on a desktop; inside the
/// sandbox's own runtime folder in a Flatpak).
pub fn staging() -> PathBuf {
    glib::user_runtime_dir().join("dev.hviid.Cera").join("drag")
}

/// Clears what drags out wrote: at each start and stop, so no decrypted file stays beyond a run.
pub fn clear_staging() {
    cera_core::files::clear_staging(&staging());
}

/// What the cards of one message share.
struct Message {
    window: MailWindow,
    account: Arc<OpenAccount>,
    id: u64,
    /// When the message expires, if it does: its files are not dragged out.
    expires: Option<u64>,
}

/// Opens the attachment `file` of message `id` with the default app, as its card's Open does (Go To's row).
pub fn open_file(window: &MailWindow, account: &Arc<OpenAccount>, id: u64, file: &MessageFile) {
    open(&Rc::new(Message { window: window.clone(), account: Arc::clone(account), id, expires: None }), file);
}

/// Asks where to save the attachment `file` of message `id`, as its card's Save… does (Go To's row).
pub fn save_file(window: &MailWindow, account: &Arc<OpenAccount>, id: u64, file: &MessageFile) {
    save(&Rc::new(Message { window: window.clone(), account: Arc::clone(account), id, expires: None }), file);
}

/// Reads the files of message `id` (from the body the store holds, asking Proton nothing) and, if it has cards, puts
/// them at the end of `area`; `known` is told the cards' files (their ids and names), for Go To to list. Nothing is
/// added once `still` says the body they were read for was shown again or left.
pub fn add(
    window: &MailWindow,
    account: &Arc<OpenAccount>,
    id: u64,
    area: &gtk::Box,
    still: impl Fn() -> bool + 'static,
    known: impl Fn(Vec<MessageFile>) + 'static,
) {
    let reading = Arc::clone(account);
    let (window, account, area) = (window.clone(), Arc::clone(account), area.downgrade());
    tasks::run(
        async move {
            let files = reading.message_files(id).await.ok()?;
            let expires = reading.message_expires(id).await.ok().flatten();
            Some((files, expires))
        },
        move |read| {
            let Some((files, expires)) = read else { return };
            let Some(area) = area.upgrade().filter(|_| still()) else { return };
            let cards: Vec<MessageFile> = cera_core::files::cards(&files).into_iter().cloned().collect();
            if cards.is_empty() {
                return;
            }
            known(cards.clone());
            area.append(&strip(&Rc::new(Message { window, account, id, expires }), &cards));
        },
    );
}

fn strip(message: &Rc<Message>, files: &[MessageFile]) -> gtk::Widget {
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).margin_start(12).margin_end(12).margin_bottom(12).build();
    let count = files.len();
    let head = gtk::Box::builder().spacing(6).build();
    let title = gtk::Label::builder().label(if count == 1 { "1 Attachment".to_owned() } else { format!("{count} Attachments") }).xalign(0.0).hexpand(true).build();
    title.add_css_class("dimmed");
    title.add_css_class("caption-heading");
    head.append(&title);
    if count > 1 {
        let all = gtk::Button::with_label("Save All…");
        all.add_css_class("flat");
        all.set_tooltip_text(Some("Save every attachment into a folder"));
        let message = Rc::clone(message);
        all.connect_clicked(move |_| save_all(&message));
        head.append(&all);
    }
    column.append(&head);
    let wrap = adw::WrapBox::builder().child_spacing(6).line_spacing(6).build();
    wrap.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label("Attachments")]);
    for file in files {
        wrap.append(&card(message, file));
    }
    column.append(&wrap);
    column.upcast()
}

/// One file's card.
fn card(message: &Rc<Message>, file: &MessageFile) -> gtk::Widget {
    let outer = gtk::Box::builder().build();
    outer.add_css_class("card");
    let content = gtk::Box::builder().spacing(10).margin_top(6).margin_bottom(6).margin_start(6).margin_end(6).build();
    let icon = gtk::Image::from_gicon(&gio::content_type_get_icon(&content_type(&file.mime, &file.name)));
    icon.set_pixel_size(32);
    content.append(&icon);
    let labels = gtk::Box::builder().orientation(gtk::Orientation::Vertical).valign(gtk::Align::Center).build();
    let name = gtk::Label::builder().label(&file.name).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(28).build();
    let size = gtk::Label::builder().label(size_words(file.size)).xalign(0.0).build();
    size.add_css_class("dimmed");
    size.add_css_class("caption");
    labels.append(&name);
    labels.append(&size);
    content.append(&labels);
    let button = gtk::Button::builder().child(&content).build();
    button.add_css_class("flat");
    button.set_tooltip_text(Some(&format!("{}\n{}\nClick or press Space to preview", file.name, size_words(file.size))));
    button.update_property(&[gtk::accessible::Property::Label(&format!("{}, {}", file.name, size_words(file.size)))]);
    {
        let (message, file) = (Rc::clone(message), file.clone());
        button.connect_clicked(move |_| preview(&message, &file));
    }
    outer.append(&button);

    // Its menu: the same three, on the card's own actions.
    let group = gio::SimpleActionGroup::new();
    for (action, run) in [("preview", preview as fn(&Rc<Message>, &MessageFile)), ("open", open), ("save", save)] {
        let entry = gio::SimpleAction::new(action, None);
        let (message, file) = (Rc::clone(message), file.clone());
        entry.connect_activate(move |_, _| run(&message, &file));
        group.add_action(&entry);
    }
    outer.insert_action_group("file", Some(&group));
    let menu = gio::Menu::new();
    menu.append(Some("Preview"), Some("file.preview"));
    menu.append(Some(open_words(&file.name)), Some("file.open"));
    menu.append(Some("Save…"), Some("file.save"));
    let more = gtk::MenuButton::builder().icon_name("view-more-symbolic").menu_model(&menu).valign(gtk::Align::Center).margin_end(6).build();
    more.add_css_class("flat");
    more.add_css_class("circular");
    more.set_tooltip_text(Some(&format!("{}: Open or Save…", file.name)));
    more.update_property(&[gtk::accessible::Property::Label(&format!("{}: more", file.name))]);
    outer.append(&more);

    // Dragged out, it gives the file, written when the receiving app asks; never from a message that expires.
    let source = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
    {
        let (message, file) = (Rc::clone(message), file.clone());
        source.connect_prepare(move |_, _, _| {
            if let Some(until) = message.expires {
                message.window.toast(&format!("This message expires on {}: use Save… to keep its files", when_long(until)));
                return None;
            }
            let (account, id, name) = (Arc::clone(&message.account), file.id, file.name.clone());
            Some(Staged::new(Box::new(move || {
                let (account, name) = (Arc::clone(&account), name.clone());
                Box::pin(async move { account.stage_message_file(id, &name, &staging()).await.map_err(|error| words(&error)) })
            })).upcast::<gdk::ContentProvider>())
        });
        let shown = content.clone();
        source.connect_drag_begin(move |source, _| {
            source.set_icon(Some(&gtk::WidgetPaintable::new(Some(&shown))), 0, 0);
        });
    }
    button.add_controller(source);
    outer.upcast()
}

/// The content type a card shows a file as: the one its name gives, as the desktop opens it by its name
/// (`report.pdf.exe` is a program, whatever the sender declared), else the declared MIME type's where the name says
/// nothing.
fn content_type(mime: &str, name: &str) -> glib::GString {
    let named = gio::content_type_guess(Some(name), None).0;
    if !gio::content_type_is_unknown(&named) {
        return named;
    }
    match gio::content_type_from_mime_type(mime) {
        Some(known) if mime != "application/octet-stream" => known,
        _ => named,
    }
}

/// A time in words: "2 January at 14:00".
pub fn when_long(seconds: u64) -> String {
    glib::DateTime::from_unix_local(seconds as i64)
        .ok()
        .and_then(|time| time.format("%e %B").ok().map(|day| format!("{} at {}", day.trim(), crate::clock::clock_of(&time))))
        .unwrap_or_default()
}

/// What a failed file said, in words.
pub fn words(error: &FileError) -> String {
    match error {
        FileError::Mail(error) => crate::sending::words(error),
        FileError::Write { path, why } => format!("{} could not be written: {why}", path.display()),
    }
}

/// Opens the file with the default app (through the portal in a Flatpak): the SDK decrypts it into the private folder.
/// A file that runs when opened (a program, a script, a launcher, a Java archive, a web page: `cera_core::files::risk`,
/// from its name and its first bytes) is not handed over at once: the window asks, Save… the default.
fn open(message: &Rc<Message>, file: &MessageFile) {
    let (window, account, id) = (message.window.clone(), Arc::clone(&message.account), file.id);
    let name = file.name.clone();
    window.toast(&format!("Opening {name}…"));
    let (message, file) = (Rc::clone(message), file.clone());
    tasks::run(async move { account.message_file_to_open(id, &file.name).await.map(|opened| (opened, file)) }, move |opened| match opened {
        Ok(((path, None), _)) => launch(&window, &name, &path),
        Ok(((path, Some(risk)), file)) => ask_before_opening(&message, &file, &path, risk),
        Err(error) => window.toast(&format!("{name} could not be opened: {}", crate::sending::words(&error))),
    });
}

/// Hands the decrypted file at `path` to the default app; one that does not open says so.
fn launch(window: &MailWindow, name: &str, path: &Path) {
    let launcher = gtk::FileLauncher::new(Some(&gio::File::for_path(path)));
    let (toasts, name) = (window.clone(), name.to_owned());
    launcher.launch(Some(window.window()), gio::Cancellable::NONE, move |launched| {
        if let Err(error) = launched
            && !error.matches(gtk::DialogError::Dismissed)
            && !error.matches(gtk::DialogError::Cancelled)
        {
            toasts.toast(&format!("{name} could not be opened: {}", error.message()));
        }
    });
}

/// The question before a file that runs when opened: what it is and why that matters; Save… is the default and the
/// suggested choice, Open Anyway the destructive one, Cancel closes it.
fn ask_before_opening(message: &Rc<Message>, file: &MessageFile, path: &Path, risk: cera_core::files::Risk) {
    let dialog = adw::AlertDialog::builder().heading("Open This File?").body(risk.words(&file.name)).build();
    dialog.add_responses(&[("cancel", "Cancel"), ("open", "Open Anyway"), ("save", "Save…")]);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");
    dialog.set_response_appearance("open", adw::ResponseAppearance::Destructive);
    dialog.set_response_appearance("save", adw::ResponseAppearance::Suggested);
    let (asking, file, path) = (Rc::clone(message), file.clone(), path.to_owned());
    dialog.connect_response(None, move |_, response| match response {
        "open" => launch(&asking.window, &file.name, &path),
        "save" => save(&asking, &file),
        _ => {}
    });
    dialog.present(Some(message.window.window()));
}

/// What Open is called for `name`: "Open…" where it will ask first (the name says the file runs when opened), as Go
/// To's row says it (`cera_core::one_list::thing_rows`).
fn open_words(name: &str) -> &'static str {
    if cera_core::files::named_risk(name).is_some() { "Open…" } else { "Open" }
}

/// Save…: the file chooser (the portal in a Flatpak) names where, and the file is decrypted into memory and written there.
fn save(message: &Rc<Message>, file: &MessageFile) {
    let dialog = gtk::FileDialog::builder().title("Save Attachment").accept_label("Save").initial_name(cera_core::files::safe_name(&file.name)).modal(true).build();
    let (window, account, id, name) = (message.window.clone(), Arc::clone(&message.account), file.id, file.name.clone());
    dialog.save(Some(message.window.window()), gio::Cancellable::NONE, move |chosen| {
        let Some(path) = chosen_path(&window, chosen, "The file chooser did not open") else { return };
        window.toast(&format!("Saving {name}…"));
        let toasts = window.clone();
        tasks::run(async move { account.save_message_file(id, &path).await.map(|()| path) }, move |saved| match saved {
            Ok(path) => toasts.toast(&format!("Saved {}", path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default())),
            Err(error) => toasts.toast(&format!("{name} was not saved: {}", words(&error))),
        });
    });
}

/// The path a chooser gave, or none when it was closed (said nothing) or could not open (said).
fn chosen_path(window: &MailWindow, chosen: Result<gio::File, glib::Error>, failed: &str) -> Option<PathBuf> {
    match chosen {
        Ok(file) => file.path(),
        Err(error) => {
            if !error.matches(gtk::DialogError::Dismissed) && !error.matches(gtk::DialogError::Cancelled) {
                window.toast(&format!("{failed}: {}", error.message()));
            }
            None
        }
    }
}

/// Save All…: a folder from the chooser, every card saved into it under its own name (a taken name gets a number), each
/// fetched once.
fn save_all(message: &Rc<Message>) {
    let dialog = gtk::FileDialog::builder().title("Save All Attachments").accept_label("Save").modal(true).build();
    let (window, account, id) = (message.window.clone(), Arc::clone(&message.account), message.id);
    dialog.select_folder(Some(message.window.window()), gio::Cancellable::NONE, move |chosen| {
        let Some(folder) = chosen_path(&window, chosen, "The file chooser did not open") else { return };
        window.toast("Saving the attachments…");
        let toasts = window.clone();
        tasks::run(async move { account.save_message_files(id, &folder).await.map(|done| (folder, done)) }, move |saved| match saved {
            Ok((folder, done)) => toasts.toast(&saved_words(&folder, done.saved.len(), &done.failed)),
            Err(error) => toasts.toast(&format!("The attachments were not saved: {}", words(&error))),
        });
    });
}

/// What Save All says: how many went where, and which did not and why.
fn saved_words(folder: &Path, saved: usize, failed: &[(String, FileError)]) -> String {
    let place = folder.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_else(|| folder.display().to_string());
    let done = if saved == 1 { format!("Saved 1 attachment to {place}") } else { format!("Saved {saved} attachments to {place}") };
    match failed.first() {
        None => done,
        Some((name, error)) => format!("{done}; {name} was not saved: {}", words(error)),
    }
}

/// How much of a text file the preview shows.
const PREVIEW_TEXT: usize = 200 * 1024;

/// The preview: a picture, or the start of a text file, in a dialog with Open and Save…; for any other file the words
/// "No preview" and Open. The file is fetched when this opens, into memory.
fn preview(message: &Rc<Message>, file: &MessageFile) {
    let toolbar = adw::ToolbarView::new();
    let header = adw::HeaderBar::new();
    let open_button = gtk::Button::with_label(open_words(&file.name));
    let save_button = gtk::Button::with_label("Save…");
    header.pack_start(&open_button);
    header.pack_start(&save_button);
    toolbar.add_top_bar(&header);
    let stack = gtk::Stack::new();
    stack.add_named(&adw::Spinner::builder().halign(gtk::Align::Center).valign(gtk::Align::Center).width_request(32).height_request(32).build(), Some("loading"));
    toolbar.set_content(Some(&stack));
    let dialog = adw::Dialog::builder().title(&file.name).content_width(640).content_height(480).child(&toolbar).build();
    {
        let (message, file) = (Rc::clone(message), file.clone());
        open_button.connect_clicked(move |_| open(&message, &file));
    }
    {
        let (message, file) = (Rc::clone(message), file.clone());
        save_button.connect_clicked(move |_| save(&message, &file));
    }
    dialog.present(Some(message.window.window()));

    let (account, id, mime, name) = (Arc::clone(&message.account), file.id, file.mime.clone(), file.name.clone());
    let closed = Rc::new(Cell::new(false));
    {
        let closed = Rc::clone(&closed);
        dialog.connect_closed(move |_| closed.set(true));
    }
    let kind = Kind::of(&mime, &name);
    // Only a file the dialog can show is fetched for it, and only within the preview's size; any other offers Open,
    // which fetches it.
    if kind == Kind::None || file.size > cera_core::files::PREVIEW_BYTES {
        stack.add_named(&nothing(&file.name, &mime), Some("shown"));
        stack.set_visible_child_name("shown");
        return;
    }
    // A picture is decoded on a worker thread, never the window's: a large photo took the window with it.
    let read = async move {
        let data = account.message_file_data(id).await?;
        Ok(match kind {
            Kind::Picture => Read::Picture(tokio::task::spawn_blocking(move || decode(&data)).await.ok().flatten()),
            _ => Read::Text(data),
        })
    };
    tasks::run(read, move |data: Result<Read, cera_core::mail::MailError>| {
        if closed.get() {
            return;
        }
        let shown: gtk::Widget = match data {
            Ok(Read::Picture(Some(decoded))) => {
                let picture = gtk::Picture::for_paintable(&decoded.texture());
                picture.set_content_fit(gtk::ContentFit::ScaleDown);
                picture.set_can_shrink(true);
                picture.update_property(&[gtk::accessible::Property::Label(&name)]);
                picture.upcast()
            }
            Ok(Read::Picture(None)) => nothing(&name, &mime).upcast(),
            Ok(Read::Text(data)) => text(&data).upcast(),
            Err(error) => adw::StatusPage::builder()
                .icon_name("dialog-warning-symbolic")
                .title("This File Could Not Be Fetched")
                .description(crate::sending::words(&error))
                .build()
                .upcast(),
        };
        if let Some(old) = stack.child_by_name("shown") {
            stack.remove(&old);
        }
        stack.add_named(&shown, Some("shown"));
        stack.set_visible_child_name("shown");
    });
}

/// What the preview can show of a file.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Picture,
    Text,
    None,
}

impl Kind {
    fn of(mime: &str, name: &str) -> Self {
        let mime = mime.to_ascii_lowercase();
        if mime.starts_with("image/") && !mime.contains("svg") {
            Self::Picture
        } else if (mime.starts_with("text/") && !mime.contains("html")) || (mime == "application/octet-stream" && name.to_ascii_lowercase().ends_with(".txt")) {
            Self::Text
        } else {
            Self::None
        }
    }
}

/// What the preview read of a file, on the worker's side.
enum Read {
    /// A picture decoded, or none where it is not one the preview shows.
    Picture(Option<Decoded>),
    Text(Vec<u8>),
}

/// A picture decoded on a worker thread: its pixels, made a texture in the window's thread.
struct Decoded {
    width: i32,
    height: i32,
    stride: usize,
    alpha: bool,
    pixels: glib::Bytes,
}

impl Decoded {
    fn texture(&self) -> gdk::Texture {
        let format = if self.alpha { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
        gdk::MemoryTexture::new(self.width, self.height, format, &self.pixels, self.stride).upcast()
    }
}

/// A picture's bytes decoded for the preview, off the window's thread: only a PNG, JPEG, GIF or WebP, told by its
/// bytes, within the preview's pixels, scaled as it decodes to the dialog's most, with its camera's turn applied
/// (`cera_core::files::picture_size`). None for anything else, or what does not decode.
fn decode(data: &[u8]) -> Option<Decoded> {
    use cera_core::files::{picture_size, preview_size, previewable};
    let (format, width, height) = picture_size(data)?;
    if !previewable(width, height) {
        return None;
    }
    let loader = gtk::gdk_pixbuf::PixbufLoader::with_type(format.loader()).ok()?;
    // The decoder's own reading of the size is the one it allocates by: held to the same limits.
    let refused = std::rc::Rc::new(Cell::new(false));
    {
        let refused = std::rc::Rc::clone(&refused);
        loader.connect_size_prepared(move |loader, width, height| {
            let (width, height) = (width.max(1) as u32, height.max(1) as u32);
            if !previewable(width, height) {
                refused.set(true);
            }
            let (to_width, to_height) = preview_size(width, height);
            loader.set_size(to_width as i32, to_height as i32);
        });
    }
    let written = loader.write(data).is_ok();
    let closed = loader.close().is_ok();
    if !written || !closed || refused.get() {
        return None;
    }
    let pixbuf = loader.pixbuf()?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    Some(Decoded {
        width: pixbuf.width(),
        height: pixbuf.height(),
        stride: pixbuf.rowstride() as usize,
        alpha: pixbuf.has_alpha(),
        pixels: pixbuf.read_pixel_bytes(),
    })
}

/// A text file's start in a read-only view, with a note when it was cut.
fn text(data: &[u8]) -> gtk::Widget {
    let cut = data.len() > PREVIEW_TEXT;
    let shown = String::from_utf8_lossy(&data[..data.len().min(PREVIEW_TEXT)]).into_owned();
    let view = gtk::TextView::builder().editable(false).cursor_visible(false).monospace(true).wrap_mode(gtk::WrapMode::WordChar).top_margin(12).bottom_margin(12).left_margin(12).right_margin(12).build();
    view.buffer().set_text(&shown);
    let scrolled = gtk::ScrolledWindow::builder().child(&view).vexpand(true).build();
    if !cut {
        return scrolled.upcast();
    }
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).build();
    column.append(&scrolled);
    let note = gtk::Label::builder().label("Only the start is shown. Open or save the file for all of it.").margin_top(6).margin_bottom(6).build();
    note.add_css_class("dimmed");
    column.append(&note);
    column.upcast()
}

/// A file with no preview, in words.
fn nothing(name: &str, _mime: &str) -> adw::StatusPage {
    adw::StatusPage::builder().icon_name("text-x-generic-symbolic").title("No Preview").description(format!("Open {name} with another app, or save it.")).build()
}

/// The file a drag out gives, found only when the receiving app asks for it (a waiting content provider): `text/uri-list`
/// names the file, which is fetched, decrypted into memory and staged then. A drag within Cera, or one cancelled before
/// any app asked, writes nothing. In a Flatpak an app outside the sandbox cannot read a path in it, so the drag offers
/// the FileTransfer portal's key first (`cera_linux::portal::transfer`), as GTK does for a file list: the receiving
/// app asks the portal for the file with it, which the document portal then shows it alone, read-only.
pub type Make = Box<dyn Fn() -> Pin<Box<dyn Future<Output = Result<PathBuf, String>> + Send>>>;

/// Several files a drag out gives (messages dragged from the list, one `.eml` each), written as [`Make`]'s one is.
pub type MakeAll = Box<dyn Fn() -> Pin<Box<dyn Future<Output = Result<Vec<PathBuf>, String>> + Send>>>;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct Staged {
        pub make: RefCell<Option<Rc<MakeAll>>>,
        /// Where they were staged, once: an app may ask more than once (Files asks as the pointer enters it).
        pub staged: RefCell<Option<Vec<PathBuf>>>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for Staged {
        const NAME: &'static str = "CeraStagedFile";
        type Type = super::Staged;
        type ParentType = gdk::ContentProvider;
    }

    impl ObjectImpl for Staged {}

    impl ContentProviderImpl for Staged {
        fn formats(&self) -> gdk::ContentFormats {
            if cera_linux::portal::sandboxed() {
                gdk::ContentFormats::new(&[cera_linux::portal::FILE_TRANSFER, "text/uri-list"])
            } else {
                gdk::ContentFormats::new(&["text/uri-list"])
            }
        }

        fn write_mime_type_future(
            &self,
            mime_type: &str,
            stream: &gio::OutputStream,
            io_priority: glib::Priority,
        ) -> Pin<Box<dyn Future<Output = Result<(), glib::Error>> + 'static>> {
            let portal = mime_type == cera_linux::portal::FILE_TRANSFER;
            let wanted = portal || mime_type == "text/uri-list";
            let (make, staged, stream) = (self.make.borrow().clone(), self.staged.borrow().clone(), stream.clone());
            let this = self.obj().clone();
            Box::pin(async move {
                let (true, Some(make)) = (wanted, make) else {
                    return Err(glib::Error::new(gio::IOErrorEnum::NotSupported, "only a file's address can be given"));
                };
                let paths = match staged {
                    Some(paths) => paths,
                    None => {
                        let work = make();
                        let paths = tasks::runtime()
                            .spawn(work)
                            .await
                            .map_err(|error| glib::Error::new(gio::IOErrorEnum::Failed, &error.to_string()))?
                            .map_err(|why| glib::Error::new(gio::IOErrorEnum::Failed, &why))?;
                        this.imp().staged.replace(Some(paths.clone()));
                        paths
                    }
                };
                let bytes = if portal {
                    // The key, ended by a NUL as GTK writes it.
                    let key = tasks::runtime()
                        .spawn(async move { cera_linux::portal::transfer(&paths).await })
                        .await
                        .map_err(|error| glib::Error::new(gio::IOErrorEnum::Failed, &error.to_string()))?
                        .map_err(|why| glib::Error::new(gio::IOErrorEnum::Failed, &why))?;
                    let mut bytes = key.into_bytes();
                    bytes.push(0);
                    bytes
                } else {
                    let line: String = paths.into_iter().map(|path| format!("{}\r\n", gio::File::for_path(path).uri())).collect();
                    line.into_bytes()
                };
                stream.write_all_future(bytes, io_priority).await.map_err(|(_, error)| error)?;
                Ok(())
            })
        }
    }
}

glib::wrapper! {
    /// A file waiting to be written: what a drag out holds.
    pub struct Staged(ObjectSubclass<imp::Staged>) @extends gdk::ContentProvider;
}

impl Staged {
    /// A file that `make` writes, at the first request of an app, and says where.
    pub fn new(make: Make) -> Self {
        let make = Rc::new(make);
        Self::all(Box::new(move || {
            let work = make();
            Box::pin(async move { work.await.map(|path| vec![path]) })
        }))
    }

    /// Files that `make` writes together, at the first request of an app, and says where.
    pub fn all(make: MakeAll) -> Self {
        let provider: Staged = glib::Object::new();
        provider.imp().make.replace(Some(Rc::new(make)));
        provider
    }
}

#[cfg(test)]
mod tests {
    use super::{decode, open_words};

    /// Open says it will ask for a file whose name says it runs when opened, as Go To's row does.
    /// A picture is decoded off the window's thread, scaled to the dialog's most as it decodes; what is no PNG, JPEG,
    /// GIF or WebP by its bytes is never decoded, whatever its declared type.
    #[test]
    fn a_picture_is_decoded_scaled_and_only_in_the_four_formats() {
        let pixbuf = gtk::gdk_pixbuf::Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, true, 8, 3000, 100).expect("a picture");
        pixbuf.fill(0x3366_99ff);
        let png = pixbuf.save_to_bufferv("png", &[]).expect("a PNG");
        let decoded = std::thread::spawn(move || decode(&png).map(|decoded| (decoded.width, decoded.height, decoded.alpha))).join().expect("the worker");
        assert_eq!(decoded, Some((2048, 68, true)), "scaled as it decodes, on a thread of its own");
        let bitmap = pixbuf.save_to_bufferv("bmp", &[]).expect("a bitmap");
        assert!(decode(&bitmap).is_none(), "a rare format is never decoded");
        assert!(decode(b"not a picture").is_none());
    }

    #[test]
    fn open_says_it_will_ask_before_a_program() {
        assert_eq!(open_words("Setup.exe"), "Open…");
        assert_eq!(open_words("report.pdf.exe"), "Open…");
        assert_eq!(open_words("page.html"), "Open…");
        assert_eq!(open_words("report.pdf"), "Open");
    }
}
