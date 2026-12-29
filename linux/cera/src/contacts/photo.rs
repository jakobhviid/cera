//! A contact's photo on GNOME (DESIGN.md, "The Contacts window", Photos): a picture chosen through the file chooser
//! (the portal's in a Flatpak) or dropped on the card, shown in a square to move and zoom, then cut and shrunk to the
//! JPEG of at most 180 pixels that Proton's web app writes (`cera_core::contacts::photo`: the numbers and the crop's
//! geometry; here the decoding, the dialog and the encoding, which are GdkPixbuf's). Nothing is asked of Proton: the
//! photo is a field of the card, saved with it.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use adw::prelude::*;
use cera_core::contacts::{ContactPicture, Crop, MAX_ZOOM, PHOTO_MAX_SOURCE, PHOTO_QUALITY, photo_from_jpeg};
use gtk::gdk_pixbuf::{InterpType, Pixbuf, PixbufLoader};
use gtk::{gdk, gio, glib};

/// What is done with a photo once it is made.
pub type Chosen = Rc<dyn Fn(ContactPicture)>;

/// What is done when the photo is removed.
type Removed = Rc<dyn Fn()>;

/// The longest side the picture is held at while it is cropped: a zoom of eight on it still has more than the 180
/// pixels a photo is made of, and a phone's twelve megapixels are not kept in memory for it.
const WORKING_SIDE: i32 = 1600;

/// The side of the square the crop is shown in, in pixels.
const VIEW: i32 = 320;

/// The picture in `bytes`, turned upright and shrunk to the working size.
pub fn load(bytes: &[u8]) -> Result<Pixbuf, String> {
    let loader = PixbufLoader::new();
    loader.connect_size_prepared(|loader, width, height| {
        let longest = width.max(height);
        if longest > WORKING_SIDE {
            let scale = f64::from(WORKING_SIDE) / f64::from(longest);
            loader.set_size((f64::from(width) * scale).round().max(1.0) as i32, (f64::from(height) * scale).round().max(1.0) as i32);
        }
    });
    loader.write(bytes).map_err(|error| error.message().to_owned())?;
    loader.close().map_err(|error| error.message().to_owned())?;
    let pixbuf = loader.pixbuf().ok_or_else(|| "it is not a picture Cera can read".to_owned())?;
    Ok(pixbuf.apply_embedded_orientation().unwrap_or(pixbuf))
}

/// The photo cut from `pixbuf` by `crop`: the square, shrunk to at most 180 pixels (never enlarged), as a JPEG.
pub fn render(pixbuf: &Pixbuf, crop: Crop) -> Result<ContactPicture, String> {
    let (width, height) = (u32::try_from(pixbuf.width()).unwrap_or(1), u32::try_from(pixbuf.height()).unwrap_or(1));
    let (x, y, side) = crop.pixels(width, height);
    let out = i32::try_from(crop.output_side(width, height)).unwrap_or(1);
    let (x, y, side) = (i32::try_from(x).unwrap_or(0), i32::try_from(y).unwrap_or(0), i32::try_from(side).unwrap_or(1));
    let part = pixbuf.new_subpixbuf(x, y, side, side);
    let scaled = if side == out { part } else { part.scale_simple(out, out, InterpType::Hyper).ok_or_else(|| "the picture could not be shrunk".to_owned())? };
    // A JPEG has no transparency: what is clear shows white.
    let flat = if scaled.has_alpha() {
        let flat = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, out, out).ok_or_else(|| "the picture could not be made".to_owned())?;
        flat.fill(0xffff_ffff);
        scaled.composite(&flat, 0, 0, out, out, 0.0, 0.0, 1.0, 1.0, InterpType::Nearest, 255);
        flat
    } else {
        scaled
    };
    let quality = PHOTO_QUALITY.to_string();
    let jpeg = flat.save_to_bufferv("jpeg", &[("quality", quality.as_str())]).map_err(|error| error.message().to_owned())?;
    photo_from_jpeg(jpeg)
}

/// Says in a dialog over `parent` that a picture could not be used, and why.
fn say(parent: &gtk::Widget, why: &str) {
    let dialog = adw::AlertDialog::builder().heading("This Picture Could Not Be Used").body(why).build();
    dialog.add_response("ok", "OK");
    dialog.present(Some(parent));
}

/// Asks for a picture with the file chooser, then crops it: `then` is given the photo. A chooser that is dismissed
/// does nothing.
pub fn choose(parent: &gtk::Widget, then: Chosen) {
    let filter = gtk::FileFilter::new();
    filter.set_name(Some("Pictures"));
    filter.add_pixbuf_formats();
    let filters = gio::ListStore::new::<gtk::FileFilter>();
    filters.append(&filter);
    let dialog = gtk::FileDialog::builder().title("Choose a Photo").accept_label("Choose").filters(&filters).modal(true).build();
    let window = parent.root().and_downcast::<gtk::Window>();
    let parent = parent.clone();
    dialog.open(window.as_ref(), gio::Cancellable::NONE, move |chosen| match chosen {
        Ok(file) => from_file(&parent, file, then),
        Err(error) => {
            if !error.matches(gtk::DialogError::Dismissed) && !error.matches(gtk::DialogError::Cancelled) {
                say(&parent, &format!("The file chooser did not open: {}", error.message()));
            }
        }
    });
}

/// Reads the picture `file` (a chosen or a dropped one) and opens the crop for it.
pub fn from_file(parent: &gtk::Widget, file: gio::File, then: Chosen) {
    let parent = parent.clone();
    glib::spawn_future_local(async move {
        let size = file.query_info_future("standard::size", gio::FileQueryInfoFlags::NONE, glib::Priority::DEFAULT).await.map(|info| info.size()).unwrap_or(0);
        if u64::try_from(size).unwrap_or(0) > PHOTO_MAX_SOURCE {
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
        match load(&bytes) {
            Ok(pixbuf) => crop(&parent, pixbuf, then),
            Err(why) => say(&parent, &format!("The file could not be read as a picture: {why}.")),
        }
    });
}

/// The crop's state while the dialog is open.
struct Cut {
    pixbuf: Pixbuf,
    /// The picture shrunk to fit the view, drawn under the square.
    shown: Pixbuf,
    /// The picture's place in the view, and how much smaller it is drawn than it is.
    at: (f64, f64),
    fit: f64,
    crop: Cell<Crop>,
}

impl Cut {
    fn new(pixbuf: Pixbuf) -> Self {
        let (width, height) = (f64::from(pixbuf.width()), f64::from(pixbuf.height()));
        let fit = (f64::from(VIEW) / width).min(f64::from(VIEW) / height);
        let shown = pixbuf
            .scale_simple((width * fit).round().max(1.0) as i32, (height * fit).round().max(1.0) as i32, InterpType::Bilinear)
            .unwrap_or_else(|| pixbuf.clone());
        let at = ((f64::from(VIEW) - f64::from(shown.width())) / 2.0, (f64::from(VIEW) - f64::from(shown.height())) / 2.0);
        let crop = Cell::new(Crop::centred(u32::try_from(pixbuf.width()).unwrap_or(1), u32::try_from(pixbuf.height()).unwrap_or(1)));
        Self { pixbuf, shown, at, fit, crop }
    }

    fn size(&self) -> (u32, u32) {
        (u32::try_from(self.pixbuf.width()).unwrap_or(1), u32::try_from(self.pixbuf.height()).unwrap_or(1))
    }
}

/// The crop dialog over `parent`: the picture with a square to move (drag, or the arrow keys) and zoom (the slider, the
/// scroll wheel, plus and minus), and Use Photo, which gives `then` the photo.
pub fn crop(parent: &gtk::Widget, pixbuf: Pixbuf, then: Chosen) {
    let cut = Rc::new(Cut::new(pixbuf));
    let area = gtk::DrawingArea::builder().content_width(VIEW).content_height(VIEW).halign(gtk::Align::Center).focusable(true).build();
    area.update_property(&[gtk::accessible::Property::Label("Photo crop: move with the arrow keys, zoom with plus and minus")]);
    {
        let cut = Rc::clone(&cut);
        area.set_draw_func(move |_, cr, _, _| {
            let _ = draw(&cut, cr);
        });
    }
    let zoom = gtk::Scale::with_range(gtk::Orientation::Horizontal, 1.0, MAX_ZOOM, 0.05);
    zoom.set_draw_value(false);
    zoom.update_property(&[gtk::accessible::Property::Label("Zoom")]);
    zoom.set_hexpand(true);
    let moving = Rc::new(Cell::new(false));
    let set_zoom = {
        let (cut, area, zoom, moving) = (Rc::clone(&cut), area.clone(), zoom.clone(), Rc::clone(&moving));
        move |to: f64| {
            let (width, height) = cut.size();
            cut.crop.set(cut.crop.get().zoomed(width, height, to));
            moving.set(true);
            zoom.set_value(cut.crop.get().zoom(width, height));
            moving.set(false);
            area.queue_draw();
        }
    };
    {
        let (cut, area, moving) = (Rc::clone(&cut), area.clone(), Rc::clone(&moving));
        zoom.connect_value_changed(move |scale| {
            if moving.get() {
                return;
            }
            let (width, height) = cut.size();
            cut.crop.set(cut.crop.get().zoomed(width, height, scale.value()));
            area.queue_draw();
        });
    }
    let nudge = {
        let (cut, area) = (Rc::clone(&cut), area.clone());
        move |dx: f64, dy: f64| {
            let (width, height) = cut.size();
            cut.crop.set(cut.crop.get().moved(width, height, dx / cut.fit, dy / cut.fit));
            area.queue_draw();
        }
    };
    {
        let drag = gtk::GestureDrag::new();
        let last = Rc::new(RefCell::new((0.0_f64, 0.0_f64)));
        let (nudge, last_begin) = (nudge.clone(), Rc::clone(&last));
        drag.connect_drag_begin(move |_, _, _| *last_begin.borrow_mut() = (0.0, 0.0));
        let last_update = Rc::clone(&last);
        drag.connect_drag_update(move |_, dx, dy| {
            let mut last = last_update.borrow_mut();
            nudge(dx - last.0, dy - last.1);
            *last = (dx, dy);
        });
        area.add_controller(drag);
    }
    {
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
        let (cut, set_zoom) = (Rc::clone(&cut), set_zoom.clone());
        scroll.connect_scroll(move |_, _, dy| {
            let (width, height) = cut.size();
            set_zoom(cut.crop.get().zoom(width, height) * if dy < 0.0 { 1.1 } else { 1.0 / 1.1 });
            glib::Propagation::Stop
        });
        area.add_controller(scroll);
    }
    {
        let keys = gtk::EventControllerKey::new();
        let (cut, set_zoom, nudge) = (Rc::clone(&cut), set_zoom.clone(), nudge);
        keys.connect_key_pressed(move |_, key, _, _| {
            let (width, height) = cut.size();
            let step = 8.0;
            match key {
                gdk::Key::Left => nudge(-step, 0.0),
                gdk::Key::Right => nudge(step, 0.0),
                gdk::Key::Up => nudge(0.0, -step),
                gdk::Key::Down => nudge(0.0, step),
                gdk::Key::plus | gdk::Key::equal | gdk::Key::KP_Add => set_zoom(cut.crop.get().zoom(width, height) * 1.1),
                gdk::Key::minus | gdk::Key::KP_Subtract => set_zoom(cut.crop.get().zoom(width, height) / 1.1),
                _ => return glib::Propagation::Proceed,
            }
            glib::Propagation::Stop
        });
        area.add_controller(keys);
    }

    let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(18).margin_start(18).margin_end(18).build();
    page.append(&area);
    page.append(&zoom);
    page.append(&gtk::Label::builder().label("Drag the square to move it. The photo is kept at most 180 pixels wide.").css_classes(["caption", "dimmed"]).wrap(true).build());
    let cancel = gtk::Button::builder().label("Cancel").build();
    let use_photo = gtk::Button::builder().label("Use Photo").css_classes(["suggested-action"]).build();
    let header = adw::HeaderBar::builder().show_start_title_buttons(false).show_end_title_buttons(false).build();
    header.pack_start(&cancel);
    header.pack_end(&use_photo);
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&page));
    let dialog = adw::Dialog::builder().title("Crop Photo").content_width(380).child(&toolbar).build();
    {
        let dialog = dialog.clone();
        cancel.connect_clicked(move |_| {
            dialog.close();
        });
    }
    {
        let (dialog, cut, parent) = (dialog.clone(), Rc::clone(&cut), parent.clone());
        use_photo.connect_clicked(move |_| match render(&cut.pixbuf, cut.crop.get()) {
            Ok(photo) => {
                dialog.close();
                then(photo);
            }
            Err(why) => say(&parent, &format!("The photo could not be made: {why}.")),
        });
    }
    dialog.set_default_widget(Some(&use_photo));
    dialog.set_focus(Some(&area));
    dialog.present(Some(parent));
}

/// The picture under the dimmed edge, the square and the circle the avatar will show.
fn draw(cut: &Cut, cr: &gtk::cairo::Context) -> Result<(), gtk::cairo::Error> {
    cr.set_source_rgb(0.12, 0.12, 0.12);
    cr.paint()?;
    cr.set_source_pixbuf(&cut.shown, cut.at.0, cut.at.1);
    cr.paint()?;
    let crop = cut.crop.get();
    let (x, y, side) = (cut.at.0 + crop.x * cut.fit, cut.at.1 + crop.y * cut.fit, crop.side * cut.fit);
    // The edge outside the square, dimmed.
    cr.set_source_rgba(0.0, 0.0, 0.0, 0.55);
    cr.set_fill_rule(gtk::cairo::FillRule::EvenOdd);
    cr.rectangle(0.0, 0.0, f64::from(VIEW), f64::from(VIEW));
    cr.rectangle(x, y, side, side);
    cr.fill()?;
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
    cr.set_line_width(2.0);
    cr.rectangle(x, y, side, side);
    cr.stroke()?;
    // The avatar is a circle: its edge, lightly.
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.5);
    cr.set_line_width(1.0);
    cr.arc(x + side / 2.0, y + side / 2.0, side / 2.0, 0.0, std::f64::consts::TAU);
    cr.stroke()?;
    Ok(())
}

/// A picture on the web a card names, as the store keeps it: its address and bytes.
pub type WebPicture = (String, Vec<u8>);

/// The form's photo: the avatar as it will be, with Choose Photo… and Remove Photo.
#[derive(Clone)]
pub struct PhotoRow {
    root: gtk::Box,
    avatar: adw::Avatar,
    remove: gtk::Button,
    note: gtk::Label,
    /// The picture on the web the card names, as the store keeps it: its address and bytes.
    web: Rc<RefCell<Option<WebPicture>>>,
    chosen: Rc<RefCell<Option<Chosen>>>,
    removed: Rc<RefCell<Option<Removed>>>,
}

impl PhotoRow {
    pub fn new() -> Self {
        let avatar = adw::Avatar::builder().size(72).show_initials(true).valign(gtk::Align::Center).build();
        let choose_button = gtk::Button::builder().label("Choose Photo…").build();
        let remove = gtk::Button::builder().label("Remove Photo").sensitive(false).build();
        let note = gtk::Label::builder().xalign(0.0).wrap(true).css_classes(["caption", "dimmed"]).visible(false).build();
        let buttons = gtk::Box::builder().spacing(8).build();
        buttons.append(&choose_button);
        buttons.append(&remove);
        let side = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(6).valign(gtk::Align::Center).hexpand(true).build();
        side.append(&buttons);
        side.append(&note);
        let root = gtk::Box::builder().spacing(18).build();
        root.append(&avatar);
        root.append(&side);
        let this = Self { root, avatar, remove, note, web: Rc::default(), chosen: Rc::default(), removed: Rc::default() };
        let chosen = Rc::clone(&this.chosen);
        choose_button.connect_clicked(move |button| {
            let then = chosen.borrow().clone();
            if let Some(then) = then {
                choose(button.upcast_ref(), then);
            }
        });
        let removed = Rc::clone(&this.removed);
        this.remove.connect_clicked(move |_| {
            let run = removed.borrow().clone();
            if let Some(run) = run {
                run();
            }
        });
        this
    }

    /// What is done with a photo the person made.
    pub fn on_chosen(&self, run: impl Fn(ContactPicture) + 'static) {
        self.chosen.replace(Some(Rc::new(run)));
    }

    /// What is done when the person removes the photo.
    pub fn on_removed(&self, run: impl Fn() + 'static) {
        self.removed.replace(Some(Rc::new(run)));
    }

    pub fn widget(&self) -> &gtk::Box {
        &self.root
    }

    /// The picture on the web the card being edited names, as the store keeps it (`CardRead::picture`), for the
    /// avatar to show it as the card does.
    pub fn set_web(&self, kept: Option<WebPicture>) {
        self.web.replace(kept);
    }

    /// Shows `picture` (none: initials of `name`).
    pub fn show(&self, picture: Option<&ContactPicture>, name: &str) {
        self.avatar.set_text(Some(&cera_core::initials::avatar_name(name)));
        let texture = match picture {
            Some(ContactPicture::Data { data, .. }) => crate::pictures::texture_of(data),
            Some(ContactPicture::Remote(url)) => {
                self.web.borrow().as_ref().filter(|(kept, _)| kept == url).and_then(|(_, bytes)| crate::pictures::texture_of(bytes))
            }
            None => None,
        };
        self.avatar.set_custom_image(texture.as_ref());
        self.remove.set_sensitive(picture.is_some());
        let web = matches!(picture, Some(ContactPicture::Remote(_)));
        self.note.set_visible(web);
        self.note.set_label(if web { "This contact's picture is on the web. Choosing a photo replaces it." } else { "" });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A picture of `width` by `height` pixels as a PNG, left half red and right half blue.
    fn png(width: i32, height: i32, alpha: bool) -> Vec<u8> {
        let pixbuf = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, alpha, 8, width, height).expect("a pixbuf");
        pixbuf.fill(0xff00_00ff);
        pixbuf.new_subpixbuf(width / 2, 0, width - width / 2, height).fill(0x0000_ffff);
        pixbuf.save_to_bufferv("png", &[]).expect("a PNG")
    }

    #[test]
    fn a_large_picture_is_shrunk_to_a_square_of_180_and_a_small_one_is_not_enlarged() {
        let big = load(&png(2400, 1800, false)).expect("loaded");
        assert_eq!((big.width(), big.height()), (WORKING_SIDE, 1200), "held at the working size");
        let ContactPicture::Data { mime, data } = render(&big, Crop::centred(1600, 1200)).expect("a photo") else { panic!("a data photo") };
        assert_eq!(mime, "image/jpeg");
        let photo = load(&data).expect("a JPEG");
        assert_eq!((photo.width(), photo.height()), (180, 180));
        assert!(data.len() < cera_core::contacts::PHOTO_MAX_BYTES);

        let small = load(&png(100, 80, false)).expect("loaded");
        let ContactPicture::Data { data, .. } = render(&small, Crop::centred(100, 80)).expect("a photo") else { panic!("a data photo") };
        let photo = load(&data).expect("a JPEG");
        assert_eq!((photo.width(), photo.height()), (80, 80), "never scaled up");
    }

    #[test]
    fn a_crop_cuts_the_part_of_the_picture_it_covers_and_a_clear_picture_goes_white() {
        let picture = load(&png(400, 200, false)).expect("loaded");
        // The right half of the picture is blue: a crop at the right is blue, one at the left is red.
        let colour = |crop: Crop| {
            let ContactPicture::Data { data, .. } = render(&picture, crop).expect("a photo") else { panic!("a data photo") };
            let pixel = load(&data).expect("a JPEG");
            let at = usize::try_from(pixel.height() / 2 * pixel.rowstride() + pixel.width() / 2 * pixel.n_channels()).expect("an offset");
            let bytes = pixel.read_pixel_bytes();
            (bytes[at], bytes[at + 2])
        };
        let (red, blue) = colour(Crop { x: 0.0, y: 0.0, side: 200.0 });
        assert!(red > 200 && blue < 60, "the left is red: {red} {blue}");
        let (red, blue) = colour(Crop { x: 200.0, y: 0.0, side: 200.0 });
        assert!(red < 60 && blue > 200, "the right is blue: {red} {blue}");

        let clear = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, true, 8, 50, 50).expect("a pixbuf");
        clear.fill(0x0000_0000);
        let ContactPicture::Data { data, .. } = render(&clear, Crop::centred(50, 50)).expect("a photo") else { panic!("a data photo") };
        let pixel = load(&data).expect("a JPEG");
        assert!(pixel.read_pixel_bytes()[0] > 240, "white where it was clear");
    }

    #[test]
    fn what_is_no_picture_is_said_in_words() {
        assert!(load(b"not a picture at all").is_err());
        assert!(load(&[]).is_err());
    }
}
