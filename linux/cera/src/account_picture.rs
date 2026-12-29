//! An account's picture on GNOME (DESIGN.md, "Sign-in and accounts", "An account's picture"; `cera_core::
//! account_picture` has the order and keeps the file): the avatar that draws an account in Preferences, and Choose
//! Picture… and Remove Picture on the account's page. A picture is chosen through the file chooser (the portal's in a
//! Flatpak, which hands Cera the one file), read by GdkPixbuf (PNG, JPEG, WebP, GIF's first frame, HEIC where the
//! system's loader reads it; never SVG), cut to the largest square in its middle, scaled to 256 pixels and kept as a
//! PNG in Cera's own data folder, never sent to Proton.

use std::cell::RefCell;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::account_picture::{LARGEST_SOURCE, OFFERED_TYPES, SIDE, refused};
use cera_core::contacts::Crop;
use cera_core::core::OpenAccount;
use gtk::gdk_pixbuf::{InterpType, Pixbuf};
use gtk::{gio, glib};

use crate::tasks;

/// An avatar drawing an account: the account's user ID, the avatar, and the account.
type Shown = (String, glib::WeakRef<adw::Avatar>, Arc<OpenAccount>);

thread_local! {
    /// The avatars drawing an account: drawn again when its picture changes.
    static SHOWN: RefCell<Vec<Shown>> = RefCell::default();
}

/// An avatar drawing the account `open`: its initials of `name` at once, its picture when the core gives one.
pub fn avatar(open: &Arc<OpenAccount>, name: &str, size: i32) -> adw::Avatar {
    let avatar = adw::Avatar::builder().size(size).text(cera_core::initials::avatar_name(name)).show_initials(true).valign(gtk::Align::Center).build();
    SHOWN.with_borrow_mut(|shown| {
        shown.retain(|(_, weak, _)| weak.upgrade().is_some());
        shown.push((open.user_id.clone(), avatar.downgrade(), Arc::clone(open)));
    });
    draw(&avatar, open);
    avatar
}

/// Puts the account's picture in `avatar` (initials while none).
fn draw(avatar: &adw::Avatar, open: &Arc<OpenAccount>) {
    let (held, shown) = (Arc::clone(open), avatar.downgrade());
    let dark = adw::StyleManager::default().is_dark();
    tasks::run(async move { held.account_picture(dark).await }, move |picture| {
        if let Some(avatar) = shown.upgrade() {
            let texture = picture.image.as_deref().and_then(crate::pictures::texture_of);
            avatar.set_custom_image(texture.as_ref());
        }
    });
}

/// Draws every avatar of the account `user_id` again: its picture was chosen or removed.
fn redraw(user_id: &str) {
    let shown: Vec<(adw::Avatar, Arc<OpenAccount>)> = SHOWN.with_borrow(|shown| {
        shown.iter().filter(|(id, ..)| id == user_id).filter_map(|(_, weak, open)| weak.upgrade().map(|avatar| (avatar, Arc::clone(open)))).collect()
    });
    for (avatar, open) in shown {
        draw(&avatar, &open);
    }
}

/// The square PNG of `pixbuf` an account keeps: its largest square from the middle, scaled to [`SIDE`] (a smaller
/// picture is not enlarged), its transparency kept.
pub fn square_png(pixbuf: &Pixbuf) -> Result<Vec<u8>, String> {
    let (width, height) = (u32::try_from(pixbuf.width()).unwrap_or(1), u32::try_from(pixbuf.height()).unwrap_or(1));
    let (x, y, side) = Crop::centred(width, height).pixels(width, height);
    let out = i32::try_from(side.min(SIDE)).unwrap_or(1);
    let (x, y, side) = (i32::try_from(x).unwrap_or(0), i32::try_from(y).unwrap_or(0), i32::try_from(side).unwrap_or(1));
    let part = pixbuf.new_subpixbuf(x, y, side, side);
    let scaled = if side == out { part.copy().unwrap_or(part) } else { part.scale_simple(out, out, InterpType::Hyper).ok_or("the picture could not be scaled")? };
    scaled.save_to_bufferv("png", &[]).map_err(|error| error.message().to_owned())
}

/// Says in a dialog over `parent` that a picture could not be used, and why.
fn say(parent: &gtk::Widget, why: &str) {
    let dialog = adw::AlertDialog::builder().heading("This Picture Could Not Be Used").body(why).build();
    dialog.add_response("ok", "OK");
    dialog.present(Some(parent));
}

/// Choose Picture…: asks for a picture with the file chooser and keeps it for the account `open`; `then` is told once
/// it is kept. A chooser that is dismissed does nothing.
pub fn choose(parent: &gtk::Widget, open: &Arc<OpenAccount>, then: impl Fn() + 'static) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Pictures"));
    for kind in OFFERED_TYPES {
        filter.add_mime_type(kind);
    }
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder().title("Choose a Picture").accept_label("Choose").filters(&filters).modal(true).build();
    let window = parent.root().and_downcast::<gtk::Window>();
    let (parent, open) = (parent.clone(), Arc::clone(open));
    dialog.open(window.as_ref(), gio::Cancellable::NONE, move |chosen| match chosen {
        Ok(file) => keep(&parent, &open, file, then),
        Err(error) => {
            if !error.matches(gtk::DialogError::Dismissed) && !error.matches(gtk::DialogError::Cancelled) {
                say(&parent, &format!("The file chooser did not open: {}", error.message()));
            }
        }
    });
}

/// Reads `file`, makes the account's square of it and keeps it.
fn keep(parent: &gtk::Widget, open: &Arc<OpenAccount>, file: gio::File, then: impl Fn() + 'static) {
    let (parent, open) = (parent.clone(), Arc::clone(open));
    glib::spawn_future_local(async move {
        let size = file.query_info_future("standard::size", gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await.map(|info| info.size()).unwrap_or(0);
        if u64::try_from(size).unwrap_or(0) > LARGEST_SOURCE {
            say(&parent, "The file is larger than 40 MB. Choose a smaller picture.");
            return;
        }
        let bytes = match file.load_bytes_future().await {
            Ok((bytes, _)) => bytes,
            Err(error) => {
                say(&parent, &format!("The file could not be read: {}", error.message()));
                return;
            }
        };
        if let Some(why) = refused(&bytes[..bytes.len().min(64)]) {
            say(&parent, &format!("{why}."));
            return;
        }
        let made = crate::contacts::photo::load(&bytes).and_then(|pixbuf| square_png(&pixbuf));
        let png = match made {
            Ok(png) => png,
            Err(why) => {
                say(&parent, &format!("The file could not be read as a picture: {why}."));
                return;
            }
        };
        match open.choose_account_picture(&png) {
            Ok(()) => {
                redraw(&open.user_id);
                then();
            }
            Err(why) => say(&parent, &format!("The picture could not be kept: {why}.")),
        }
    });
}

/// Remove Picture: the account shows the next picture in the order.
pub fn remove(open: &Arc<OpenAccount>) {
    open.remove_account_picture();
    redraw(&open.user_id);
}

/// Whether a picture was chosen in Cera for the account.
pub fn chosen(open: &OpenAccount) -> bool {
    open.chosen_account_picture().is_some()
}

/// A texture of `png`, for tests.
#[cfg(test)]
fn texture(png: &[u8]) -> gtk::gdk::Texture {
    gtk::gdk::Texture::from_bytes(&glib::Bytes::from(png)).expect("a texture")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(width: i32, height: i32, alpha: bool) -> Pixbuf {
        let pixbuf = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, alpha, 8, width, height).expect("a pixbuf");
        pixbuf.fill(0x3584_e4ff);
        pixbuf
    }

    /// A wide picture is cut to its middle square and scaled to 256; a small one is cut but never enlarged; a clear
    /// ground stays clear.
    #[test]
    fn a_chosen_picture_is_cut_square_and_scaled_to_256() {
        let png = square_png(&picture(1200, 800, false)).expect("a PNG");
        assert!(png.starts_with(b"\x89PNG"));
        let made = texture(&png);
        assert_eq!((made.width(), made.height()), (256, 256));
        let small = texture(&square_png(&picture(100, 140, true)).expect("a PNG"));
        assert_eq!((small.width(), small.height()), (100, 100));
        let clear = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, true, 8, 300, 300).expect("a pixbuf");
        clear.fill(0);
        let kept = crate::contacts::photo::load(&square_png(&clear).expect("a PNG")).expect("read back");
        assert!(kept.has_alpha(), "the transparency is kept");
    }
}
