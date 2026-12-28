//! Share a card as a QR code (DESIGN.md, "The Contacts window", Share as QR Code; GNOME Contacts has the same): a dialog
//! with the code of the card's vCard for a phone's camera to read. What is in the code is the core's
//! (`cera_core::contacts::share_vcards`): the card without its picture and, if that is more than a code holds, with less
//! of itself until it fits. The code is drawn here, in black on white with its quiet edge, whatever the theme. Nothing
//! is asked of Proton: the card is the one the window shows.

use adw::prelude::*;
use qrcode::{Color, EcLevel, QrCode};

use super::ContactsWindow;

/// The code for the first of `candidates` it can hold (the fullest first), and which that was.
fn encode(candidates: &[String]) -> Option<(QrCode, usize)> {
    candidates.iter().enumerate().find_map(|(at, text)| QrCode::with_error_correction_level(text.as_bytes(), EcLevel::M).ok().map(|code| (code, at)))
}

/// The side of the drawing in pixels, and the quiet edge round the modules, in modules (the code's own rule is four).
const SIDE: i32 = 288;
const QUIET: usize = 4;

/// Draws `code` filling the area's square.
fn draw(code: &QrCode, cr: &gtk::cairo::Context, width: i32, height: i32) -> Result<(), gtk::cairo::Error> {
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.paint()?;
    let modules = code.width();
    let whole = modules + 2 * QUIET;
    let side = f64::from(width.min(height));
    let cell = (side / whole as f64).floor().max(1.0);
    let edge = ((side - cell * whole as f64) / 2.0).max(0.0);
    cr.set_source_rgb(0.0, 0.0, 0.0);
    for (at, color) in code.to_colors().into_iter().enumerate() {
        if color == Color::Dark {
            let (column, row) = (at % modules, at / modules);
            cr.rectangle(edge + (column + QUIET) as f64 * cell, edge + (row + QUIET) as f64 * cell, cell, cell);
        }
    }
    cr.fill()
}

impl ContactsWindow {
    /// Share as QR Code…: the card shown, as a code for a camera.
    pub(super) fn share_chosen(&self) {
        let Some(card) = self.shown_card() else { return };
        let candidates = cera_core::contacts::share_vcards(&card);
        let name = if card.name.is_empty() { "this contact".to_owned() } else { card.name.clone() };
        let page = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(12).margin_top(12).margin_bottom(24).margin_start(24).margin_end(24).halign(gtk::Align::Center).build();
        match encode(&candidates) {
            Some((code, level)) => {
                let area = gtk::DrawingArea::builder().content_width(SIDE).content_height(SIDE).halign(gtk::Align::Center).css_classes(["card"]).build();
                area.update_property(&[gtk::accessible::Property::Label(&format!("QR code of the card of {name}"))]);
                area.set_draw_func(move |_, cr, width, height| {
                    let _ = draw(&code, cr, width, height);
                });
                page.append(&area);
                page.append(&gtk::Label::builder().label(&name).css_classes(["title-3"]).wrap(true).justify(gtk::Justification::Center).build());
                let left_out = match level {
                    0 => "Scan it with a phone's camera to add this contact. The picture is not in the code.",
                    1 => "Scan it with a phone's camera to add this contact. The picture and the notes are not in the code: it holds only so much.",
                    _ => "Scan it with a phone's camera to add this contact. The code holds only so much, so it has the name, the addresses and the numbers, not the picture or the rest.",
                };
                page.append(&gtk::Label::builder().label(left_out).css_classes(["caption", "dimmed"]).wrap(true).max_width_chars(36).justify(gtk::Justification::Center).build());
            }
            None => {
                let status = adw::StatusPage::builder().icon_name("dialog-warning-symbolic").title("Too Much for a Code").description("This card has more than a QR code can hold.").build();
                page.append(&status);
            }
        }
        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&page));
        let dialog = adw::Dialog::builder().title("Share Card").content_width(360).child(&toolbar).build();
        dialog.present(Some(self.window()));
    }

    /// Whether the card shown can be shared: one contact, its card read.
    pub(super) fn can_share(&self) -> bool {
        self.inner().chosen.borrow().len() == 1 && self.shown_card().is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_vcard_the_code_holds_is_the_one_shown() {
        let small = "BEGIN:VCARD\r\nVERSION:3.0\r\nFN:Ada\r\nEND:VCARD".to_owned();
        let big = "x".repeat(4000);
        let (code, at) = encode(&[big.clone(), small.clone()]).expect("the small one fits");
        assert_eq!(at, 1);
        assert!(code.width() >= 21);
        assert_eq!(encode(&[small.clone(), big.clone()]).map(|(_, at)| at), Some(0));
        assert!(encode(&[big]).is_none(), "more than a code holds");
        assert!(encode(&[]).is_none());
    }

    #[test]
    fn a_code_is_drawn_black_on_white_inside_a_quiet_edge() {
        let (code, _) = encode(&["hello".to_owned()]).expect("a code");
        let surface = gtk::cairo::ImageSurface::create(gtk::cairo::Format::Rgb24, SIDE, SIDE).expect("a surface");
        let cr = gtk::cairo::Context::new(&surface).expect("a context");
        draw(&code, &cr, SIDE, SIDE).expect("drawn");
        drop(cr);
        let mut surface = surface;
        let data = surface.data().expect("pixels");
        let pixel = |x: usize, y: usize| data[y * SIDE as usize * 4 + x * 4];
        assert_eq!(pixel(2, 2), 255, "the quiet edge is white");
        assert!((0..SIDE as usize).any(|x| pixel(x, SIDE as usize / 2) == 0), "some modules are black");
    }
}
