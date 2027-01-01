//! The composer's files (DESIGN.md, "The composer", Attachments): a strip of chips between the body and the bottom
//! bar, one per file attached (a picture in the body shows there, not here). Each chip shows the file's icon, or a
//! picture's thumbnail, its name and size, where its upload stands (a spinner while it goes, a warning with Retry
//! when it failed, saying why, the network's mark while offline) and a button that removes it; Delete or BackSpace on
//! a focused chip removes it too. The sender's own public key is drawn plainly as the key (D-0032): a key and "Your
//! public key", the file's name in its tooltip, no size.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use adw::prelude::*;
use cera_core::drafts::{DraftFile, FileState, size_words};
use gtk::{gdk, gio, glib};

/// What a chip asks of the composer: take a file off, or try its upload again.
type Ask = Rc<dyn Fn(u64)>;

/// What a chip dragged out gives: the file, found when the receiving app asks, or nothing for a file that cannot go
/// (one not uploaded yet).
type Provide = Rc<dyn Fn(u64) -> Option<gdk::ContentProvider>>;

struct Chip {
    widget: gtk::Box,
    icon: gtk::Image,
    state: gtk::Box,
    shown: RefCell<Option<FileState>>,
    /// It is drawn as the sender's own public key.
    own_key: bool,
}

struct Inner {
    strip: adw::WrapBox,
    revealer: gtk::Revealer,
    chips: RefCell<Vec<(u64, Chip)>>,
    thumbnails: RefCell<HashMap<u64, gdk::Texture>>,
    remove: RefCell<Option<Ask>>,
    retry: RefCell<Option<Ask>>,
    provide: RefCell<Option<Provide>>,
}

/// The strip; cloning it shares it.
#[derive(Clone)]
pub struct Files(Rc<Inner>);

impl Files {
    pub fn new() -> Self {
        let strip = adw::WrapBox::builder()
            .child_spacing(6)
            .line_spacing(6)
            .margin_start(12)
            .margin_end(12)
            .margin_top(6)
            .margin_bottom(6)
            .build();
        strip.upcast_ref::<gtk::Widget>().update_property(&[gtk::accessible::Property::Label("Attachments")]);
        let revealer = gtk::Revealer::builder().child(&strip).reveal_child(false).build();
        Files(Rc::new(Inner {
            strip,
            revealer,
            chips: RefCell::default(),
            thumbnails: RefCell::default(),
            remove: RefCell::default(),
            retry: RefCell::default(),
            provide: RefCell::default(),
        }))
    }

    pub fn widget(&self) -> &gtk::Widget {
        self.0.revealer.upcast_ref()
    }

    pub fn connect_remove(&self, remove: impl Fn(u64) + 'static) {
        self.0.remove.replace(Some(Rc::new(remove)));
    }

    pub fn connect_retry(&self, retry: impl Fn(u64) + 'static) {
        self.0.retry.replace(Some(Rc::new(retry)));
    }

    /// Asks for what a chip dragged out gives (`docs/design/drag-and-drop.md`, section 3: an attachment card out of the
    /// composer is the file, to Files or another composer).
    pub fn connect_provide(&self, provide: impl Fn(u64) -> Option<gdk::ContentProvider> + 'static) {
        self.0.provide.replace(Some(Rc::new(provide)));
    }

    /// A picture's thumbnail for the file `id`, read from the file attached.
    pub fn set_thumbnail(&self, id: u64, texture: gdk::Texture) {
        if let Some((_, chip)) = self.0.chips.borrow().iter().find(|(known, _)| *known == id) {
            chip.icon.set_paintable(Some(&texture));
        }
        self.0.thumbnails.borrow_mut().insert(id, texture);
    }

    /// Shows `files` (pictures in the body left out), keeping each chip that stays so a focused one keeps the focus;
    /// `sender` the draft's address, whose public key is drawn as the key.
    pub fn show(&self, files: &[DraftFile], sender: &str) {
        let files: Vec<&DraftFile> = files.iter().filter(|file| !file.inline).collect();
        let mut chips = self.0.chips.borrow_mut();
        chips.retain(|(id, chip)| {
            let stays = files.iter().any(|file| file.id == *id);
            if !stays {
                let focused = chip.widget.has_focus();
                self.0.strip.remove(&chip.widget);
                if focused {
                    // The focus goes to the chip before, or to the body.
                    self.0.strip.child_focus(gtk::DirectionType::TabBackward);
                }
            }
            stays
        });
        for file in &files {
            // A chip shows its file as the sender's key or not; a sender changed makes it afresh.
            let own_key = file.is_public_key_of(sender);
            if let Some(at) = chips.iter().position(|(id, chip)| *id == file.id && chip.own_key != own_key) {
                let (_, chip) = chips.remove(at);
                self.0.strip.remove(&chip.widget);
            }
            if !chips.iter().any(|(id, _)| *id == file.id) {
                let chip = self.chip(file, sender);
                self.0.strip.append(&chip.widget);
                chips.push((file.id, chip));
            }
            if let Some((_, chip)) = chips.iter().find(|(id, _)| *id == file.id) {
                self.show_state(chip, file, sender);
            }
        }
        self.0.revealer.set_reveal_child(!files.is_empty());
    }

    fn chip(&self, file: &DraftFile, sender: &str) -> Chip {
        let widget = gtk::Box::builder().spacing(6).focusable(true).build();
        widget.add_css_class("cera-file");
        let own_key = file.is_public_key_of(sender);
        let icon = match self.0.thumbnails.borrow().get(&file.id) {
            Some(texture) => gtk::Image::from_paintable(Some(texture)),
            // Adwaita's key.
            None if own_key => gtk::Image::from_icon_name("dialog-password-symbolic"),
            None => gtk::Image::from_gicon(&gio::content_type_get_symbolic_icon(&mime_content_type(&file.mime))),
        };
        icon.set_pixel_size(20);
        widget.append(&icon);
        let title = cera_core::composer::window::file_title(file, sender);
        let name = gtk::Label::builder().label(&title).ellipsize(gtk::pango::EllipsizeMode::Middle).max_width_chars(24).build();
        widget.append(&name);
        // A key is a few kilobytes: its size says nothing, and stays in the tooltip.
        if !own_key {
            let size = gtk::Label::new(Some(&size_words(file.size)));
            size.add_css_class("dimmed");
            widget.append(&size);
        }
        let state = gtk::Box::builder().spacing(4).build();
        widget.append(&state);
        let id = file.id;
        let remove = gtk::Button::builder()
            .icon_name("window-close-symbolic")
            .tooltip_text(format!("Remove {title} (Delete)"))
            .valign(gtk::Align::Center)
            .focus_on_click(false)
            .build();
        remove.add_css_class("flat");
        remove.add_css_class("circular");
        let asks = Rc::clone(&self.0);
        remove.connect_clicked(move |_| {
            if let Some(remove) = asks.remove.borrow().clone() {
                remove(id);
            }
        });
        widget.append(&remove);
        // Delete or BackSpace on a focused chip takes it off, as on a token.
        let keys = gtk::EventControllerKey::new();
        let asks = Rc::clone(&self.0);
        keys.connect_key_pressed(move |_, key, _, modifiers| {
            let plain = !modifiers.intersects(gdk::ModifierType::CONTROL_MASK | gdk::ModifierType::ALT_MASK);
            if plain && matches!(key, gdk::Key::Delete | gdk::Key::KP_Delete | gdk::Key::BackSpace) {
                if let Some(remove) = asks.remove.borrow().clone() {
                    remove(id);
                }
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
        widget.add_controller(keys);
        let click = gtk::GestureClick::new();
        let focused = widget.clone();
        click.connect_pressed(move |_, _, _, _| {
            focused.grab_focus();
        });
        widget.add_controller(click);
        // Dragged out, it gives the file, written when the receiving app asks.
        let source = gtk::DragSource::builder().actions(gdk::DragAction::COPY).build();
        let asks = Rc::clone(&self.0);
        source.connect_prepare(move |_, _, _| {
            let provide = asks.provide.borrow().clone()?;
            provide(id)
        });
        let shown = widget.clone();
        source.connect_drag_begin(move |source, _| {
            source.set_icon(Some(&gtk::WidgetPaintable::new(Some(&shown))), 0, 0);
        });
        widget.add_controller(source);
        Chip { widget, icon, state, shown: RefCell::default(), own_key }
    }

    /// The chip's state part: a spinner while the file goes, a warning and Retry when it failed, the network's mark
    /// while offline; its tooltip and spoken name saying the same in words.
    fn show_state(&self, chip: &Chip, file: &DraftFile, sender: &str) {
        if chip.shown.borrow().as_ref() == Some(&file.state) {
            return;
        }
        chip.shown.replace(Some(file.state.clone()));
        while let Some(child) = chip.state.first_child() {
            chip.state.remove(&child);
        }
        chip.widget.remove_css_class("failed");
        let (_, look) = cera_core::composer::window::file_said(file);
        match &file.state {
            FileState::Waiting if file.until_saved => {}
            FileState::Waiting | FileState::Uploading => {
                chip.state.append(&adw::Spinner::builder().width_request(14).height_request(14).build());
            }
            FileState::Uploaded => {}
            FileState::Offline => {
                let image = gtk::Image::from_icon_name("network-offline-symbolic");
                image.add_css_class("dimmed");
                chip.state.append(&image);
            }
            FileState::Failed(_) => {
                chip.widget.add_css_class(look);
                let image = gtk::Image::from_icon_name("dialog-warning-symbolic");
                chip.state.append(&image);
                let retry = gtk::Button::builder().label("Retry").valign(gtk::Align::Center).build();
                retry.add_css_class("flat");
                let (asks, id) = (Rc::clone(&self.0), file.id);
                retry.connect_clicked(move |_| {
                    if let Some(retry) = asks.retry.borrow().clone() {
                        retry(id);
                    }
                });
                chip.state.append(&retry);
            }
        }
        chip.widget.set_tooltip_text(Some(&cera_core::composer::window::file_tip(file)));
        chip.widget.update_property(&[gtk::accessible::Property::Label(&cera_core::composer::window::file_spoken(file, sender))]);
    }
}

/// The desktop's content type for a MIME type, for its icon.
fn mime_content_type(mime: &str) -> glib::GString {
    gio::content_type_from_mime_type(mime).unwrap_or_else(|| "application/octet-stream".into())
}

/// A picture's bytes as a texture no wider or taller than `most` pixels (never made larger), for the body or a
/// chip's thumbnail; none when they are no picture GDK reads.
pub fn picture_texture(data: &[u8], most: i32) -> Option<gdk::Texture> {
    let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from(data));
    let pixbuf = gtk::gdk_pixbuf::Pixbuf::from_stream(&stream, gio::Cancellable::NONE).ok()?;
    let pixbuf = pixbuf.apply_embedded_orientation().unwrap_or(pixbuf);
    let (width, height) = (pixbuf.width(), pixbuf.height());
    let scale = (f64::from(most) / f64::from(width.max(height))).min(1.0);
    let pixbuf = if scale < 1.0 {
        let (to_width, to_height) = ((f64::from(width) * scale).round().max(1.0) as i32, (f64::from(height) * scale).round().max(1.0) as i32);
        pixbuf.scale_simple(to_width, to_height, gtk::gdk_pixbuf::InterpType::Bilinear)?
    } else {
        pixbuf
    };
    let format = if pixbuf.has_alpha() { gdk::MemoryFormat::R8g8b8a8 } else { gdk::MemoryFormat::R8g8b8 };
    let bytes = pixbuf.read_pixel_bytes();
    Some(gdk::MemoryTexture::new(pixbuf.width(), pixbuf.height(), format, &bytes, pixbuf.rowstride() as usize).upcast())
}
