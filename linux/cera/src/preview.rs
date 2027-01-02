//! An attachment previewed in the app (DESIGN.md, "Attachments, built on GNOME"), as Proton's web app does: a dialog
//! titled by the file's name with Open and Save… in its bar, over what the file is (`cera_core::files::PreviewKind`): a
//! picture (PNG, JPEG, GIF, WebP and HEIC, decoded by the system's image loading, off the window's thread), a PDF (its
//! pages drawn by the system's PDF library, [`crate::preview_pdf`]), a video or a sound (played by GStreamer,
//! [`crate::preview_media`]), or the start of a text file. Anything else says "No Preview" and offers Open.
//!
//! **One fetch, as Open's:** the preview reads the file through `OpenAccount::message_file_data`, the same bytes Open,
//! Save and a drag out read: Proton is asked once, the bytes are kept encrypted as Proton sent them, and a second look
//! reads the store (`tests/core/requests.rs`, "an attachment previewed, and again"). A file is fetched only when it is a
//! kind that shows and within `PREVIEW_BYTES`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::bodies::MessageFile;
use cera_core::files::PreviewKind;
use cera_core::reading::PREVIEW_TEXT;
use gtk::{gdk, glib};

use crate::attachments::{Message, open, open_words, save};
use crate::tasks;

/// What the preview read of a file, on the worker's side.
enum Read {
    /// A picture decoded, or why not: whether it was a HEIF one (a system without HEVC cannot read those).
    Picture(Result<Decoded, bool>),
    Text(Vec<u8>),
    /// The bytes of a PDF, a video or a sound, for the window's own reader.
    Bytes(Vec<u8>),
}

/// The dialog's size for a kind of file: pages and pictures in a tall one, a video in a wide one.
fn size_of(kind: PreviewKind) -> (i32, i32) {
    match kind {
        PreviewKind::Video => (900, 600),
        PreviewKind::Pdf => (720, 800),
        PreviewKind::Sound => (480, 240),
        _ => (640, 480),
    }
}

/// The preview: a dialog over the window, Open and Save… in its bar, its view shown when the file has been fetched
/// into memory.
pub fn show(message: &Rc<Message>, file: &MessageFile) {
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
    let kind = PreviewKind::of(&file.mime, &file.name);
    let (width, height) = size_of(kind);
    let dialog = adw::Dialog::builder().title(&file.name).content_width(width).content_height(height).child(&toolbar).build();
    {
        let (message, file) = (Rc::clone(message), file.clone());
        open_button.connect_clicked(move |_| open(&message, &file));
    }
    {
        let (message, file) = (Rc::clone(message), file.clone());
        save_button.connect_clicked(move |_| save(&message, &file));
    }
    dialog.present(Some(message.window.window()));

    let (account, id, name) = (Arc::clone(&message.account), file.id, file.name.clone());
    let closed = Rc::new(Cell::new(false));
    {
        let closed = Rc::clone(&closed);
        dialog.connect_closed(move |_| closed.set(true));
    }
    // Only a file the dialog can show is fetched for it, and only within the preview's size; any other offers Open,
    // which fetches it.
    let unplayable = !can_play(kind);
    if !kind.shows() || unplayable || file.size > cera_core::files::PREVIEW_BYTES {
        let (title, words) = if file.size > cera_core::files::PREVIEW_BYTES && kind.shows() { cera_core::files::too_large_words(&name) } else { cera_core::files::no_preview_words(&name) };
        put(&stack, &status(title, &words, "text-x-generic-symbolic").upcast());
        return;
    }
    // A picture is decoded on a worker thread, never the window's: a large photo took the window with it.
    let read = async move {
        let data = account.message_file_data(id).await?;
        Ok(match kind {
            PreviewKind::Picture => Read::Picture(tokio::task::spawn_blocking(move || decode(&data)).await.unwrap_or(Err(false))),
            PreviewKind::Text => Read::Text(data),
            _ => Read::Bytes(data),
        })
    };
    tasks::run(read, move |data: Result<Read, cera_core::mail::MailError>| {
        if closed.get() {
            return;
        }
        let shown: gtk::Widget = match data {
            Ok(Read::Picture(Ok(decoded))) => {
                let picture = gtk::Picture::for_paintable(&decoded.texture());
                picture.set_content_fit(gtk::ContentFit::ScaleDown);
                picture.set_can_shrink(true);
                picture.update_property(&[gtk::accessible::Property::Label(&name)]);
                picture.upcast()
            }
            Ok(Read::Picture(Err(heif))) => {
                let (title, words) = cera_core::files::no_picture_words(&name, heif);
                status(title, &words, "image-missing-symbolic").upcast()
            }
            Ok(Read::Text(data)) => text(&data).upcast(),
            Ok(Read::Bytes(data)) => match kind {
                PreviewKind::Pdf => {
                    let view = crate::preview_pdf::view(&name, &data);
                    put(&stack, &view);
                    // The pages take the keys, so the arrows and Page Down scroll them, not the Open button.
                    view.set_focusable(true);
                    dialog.set_focus(Some(&view));
                    return;
                }
                _ => {
                    let (player, focus) = play(&dialog, &name, kind == PreviewKind::Sound, data);
                    put(&stack, &player);
                    if let Some(focus) = focus {
                        dialog.set_focus(Some(&focus));
                    }
                    return;
                }
            },
            Err(error) => status("This File Could Not Be Fetched", &crate::sending::words(&error), "dialog-warning-symbolic").upcast(),
        };
        put(&stack, &shown);
    });
}

/// Whether this build can play a video or a sound (GStreamer is a feature of the build).
fn can_play(kind: PreviewKind) -> bool {
    cfg!(feature = "preview-media") || !matches!(kind, PreviewKind::Video | PreviewKind::Sound)
}

/// The view of a video or a sound: its player, stopped when the dialog closes, and what takes the focus.
#[cfg(feature = "preview-media")]
fn play(dialog: &adw::Dialog, name: &str, sound: bool, data: Vec<u8>) -> (gtk::Widget, Option<gtk::Widget>) {
    crate::preview_media::view(dialog, name, sound, data)
}

#[cfg(not(feature = "preview-media"))]
fn play(_: &adw::Dialog, name: &str, _: bool, _: Vec<u8>) -> (gtk::Widget, Option<gtk::Widget>) {
    let (title, words) = cera_core::files::no_preview_words(name);
    (status(title, &words, "text-x-generic-symbolic").upcast(), None)
}

/// Puts `shown` in the dialog, where the spinner was.
fn put(stack: &gtk::Stack, shown: &gtk::Widget) {
    if let Some(old) = stack.child_by_name("shown") {
        stack.remove(&old);
    }
    stack.add_named(shown, Some("shown"));
    stack.set_visible_child_name("shown");
}

/// A page saying `title` and `words`.
pub fn status(title: &str, words: &str, icon: &str) -> adw::StatusPage {
    adw::StatusPage::builder().icon_name(icon).title(title).description(words).build()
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

/// A picture's bytes decoded for the preview, off the window's thread: only a PNG, JPEG, GIF, WebP or HEIC, told by its
/// bytes, within the preview's pixels, scaled as it decodes to the dialog's most, with its camera's turn applied
/// (`cera_core::files::picture_size`). Err for anything else, or what does not decode, with whether it was a HEIC (which
/// a system without HEVC cannot read).
fn decode(data: &[u8]) -> Result<Decoded, bool> {
    use cera_core::files::{PictureFormat, picture_size, preview_size, previewable};
    let (format, width, height) = picture_size(data).ok_or(false)?;
    let heif = format == PictureFormat::Heif;
    if !previewable(width, height) {
        return Err(false);
    }
    // HEIF has no loader named for it: the system's finds it by the bytes (glycin's, with libheif).
    let loader = match format.loader() {
        Some(kind) => gtk::gdk_pixbuf::PixbufLoader::with_type(kind),
        None => Ok(gtk::gdk_pixbuf::PixbufLoader::new()),
    }
    .map_err(|_| heif)?;
    // The decoder's own reading of the size is the one it allocates by: held to the same limits.
    let refused = Rc::new(Cell::new(false));
    {
        let refused = Rc::clone(&refused);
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
        return Err(heif);
    }
    let pixbuf = loader.pixbuf().ok_or(heif)?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    Ok(Decoded {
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

#[cfg(test)]
mod tests {
    use super::decode;

    /// A picture is decoded off the window's thread, scaled to the dialog's most as it decodes; what is no PNG, JPEG,
    /// GIF, WebP or HEIC by its bytes is never decoded, whatever its declared type.
    #[test]
    fn a_picture_is_decoded_scaled_and_only_in_the_known_formats() {
        let pixbuf = gtk::gdk_pixbuf::Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, true, 8, 3000, 100).expect("a picture");
        pixbuf.fill(0x3366_99ff);
        let png = pixbuf.save_to_bufferv("png", &[]).expect("a PNG");
        let decoded = std::thread::spawn(move || decode(&png).map(|decoded| (decoded.width, decoded.height, decoded.alpha))).join().expect("the worker");
        assert_eq!(decoded, Ok((2048, 68, true)), "scaled as it decodes, on a thread of its own");
        let bitmap = pixbuf.save_to_bufferv("bmp", &[]).expect("a bitmap");
        assert!(decode(&bitmap).is_err(), "a rare format is never decoded");
        assert_eq!(decode(b"not a picture").err(), Some(false));
    }

    /// A HEIC is told by its bytes and handed to the system's image loading; where the system cannot decode HEVC (a
    /// Fedora without its freeworld packages) it is a picture with no preview, said as a HEIC's, never a crash.
    #[test]
    fn a_heic_is_decoded_where_the_system_has_hevc_and_is_said_not_to_be_otherwise() {
        let heic = include_bytes!("../../../shared/cera-core/tests/data/probe.heic");
        match decode(heic) {
            Ok(decoded) => assert_eq!((decoded.width, decoded.height), (64, 64)),
            Err(heif) => assert!(heif, "a HEIC that did not decode says it was one"),
        }
    }
}
