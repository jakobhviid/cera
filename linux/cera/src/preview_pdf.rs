//! A PDF's pages in the preview (DESIGN.md, "Attachments, built on GNOME"), drawn by the system's PDF library, Poppler
//! (`poppler-glib`, loaded when first needed, [`crate::poppler`]): a scrolling column of pages, each at the width the dialog has, on
//! white as paper is, only the pages in view drawn and held (a long report is no memory of its pages). No link is followed, no form filled and no script run: Poppler shows a page and nothing more.
//! Poppler is C in this process reading a file that came in the mail: the preview is only for a file within
//! `PREVIEW_BYTES`, and ARCHITECTURE.md ("Attachments previewed") says what that costs and what the Flatpak carries. A
//! system without Poppler shows the preview's words of what it lacks, not a page.

use std::cell::RefCell;
use std::rc::Rc;

use adw::prelude::*;
use gtk::cairo;

/// The page `page` drawn on white, as paper is, `pixels` wide, at the height its shape gives; none where it has no size
/// or the surface cannot be made.
pub fn render(page: &crate::poppler::Page, pixels: i32) -> Option<cairo::ImageSurface> {
    let (width, height) = page.size();
    if width <= 0.0 || height <= 0.0 || pixels < 1 {
        return None;
    }
    let scale = f64::from(pixels) / width;
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, pixels, ((height * scale).round() as i32).max(1)).ok()?;
    {
        let cr = cairo::Context::new(&surface).ok()?;
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.paint().ok()?;
        cr.scale(scale, scale);
        page.render(&cr);
    }
    Some(surface)
}

/// The words of a PDF this system has no library to draw: which library, and the packages that have it, as the
/// launcher names a missing one (`cera-launcher.sh`).
pub fn no_library_words(name: &str) -> (&'static str, String) {
    (
        "No Preview",
        format!(
            "This system lacks Poppler's PDF library ({}), which draws the pages: install poppler-glib (Ubuntu and \
             Debian: libpoppler-glib8t64). Open {name} with another app, or save it.",
            crate::poppler::LIBRARY
        ),
    )
}

/// The pages of the PDF in `data` as a view, or the words of why there are none (a PDF locked with a password, or one
/// that is damaged).
pub fn view(name: &str, data: &[u8]) -> gtk::Widget {
    let document = match crate::poppler::Document::from_bytes(data) {
        Ok(document) => document,
        Err(why) => {
            let (title, words) = match why {
                crate::poppler::Refused::NoLibrary => no_library_words(name),
                crate::poppler::Refused::Locked => cera_core::files::no_pdf_words(name, true),
                crate::poppler::Refused::Unreadable => cera_core::files::no_pdf_words(name, false),
            };
            return crate::preview::status(title, &words, "x-office-document-symbolic").upcast();
        }
    };
    let pages = document.n_pages();
    if pages < 1 {
        let (title, words) = cera_core::files::no_pdf_words(name, false);
        return crate::preview::status(title, &words, "x-office-document-symbolic").upcast();
    }
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).hexpand(true).spacing(12).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).build();
    for index in 0..pages {
        let Some(page) = document.page(index) else { continue };
        let (width, height) = page.size();
        if width <= 0.0 || height <= 0.0 {
            continue;
        }
        let area = gtk::DrawingArea::builder().hexpand(true).content_height((660.0 * height / width) as i32).build();
        area.update_property(&[gtk::accessible::Property::Label(&format!("Page {} of {pages}", index + 1))]);
        // The page's shape sets its height from the width it is given: set as the width is allocated.
        area.connect_resize(move |area, shown_width, _| {
            let wanted = (f64::from(shown_width) * height / width).round() as i32;
            if area.content_height() != wanted {
                area.set_content_height(wanted);
            }
        });
        column.append(&area);
        // The page is drawn into a surface of its own, at the pixels it shows in (the scale of the screen counted), once
        // for each width it is given, and the surface painted: Poppler draws onto a plain image, never onto the
        // window's recording of a widget's drawing. Only the pages in view are drawn, and a page out of view lets its
        // surface go, so a long report holds no more than a screen of pages.
        let drawn: Rc<RefCell<Option<cairo::ImageSurface>>> = Rc::default();
        {
            let drawn = Rc::clone(&drawn);
            area.connect_unmap(move |_| {
                drawn.borrow_mut().take();
            });
        }
        area.set_draw_func(move |area, cr, drawn_width, _| {
            let scale_factor = area.scale_factor().max(1);
            let pixels = drawn_width * scale_factor;
            let mut held = drawn.borrow_mut();
            if held.as_ref().is_none_or(|surface| surface.width() != pixels) {
                *held = render(&page, pixels);
            }
            let Some(surface) = held.as_ref() else { return };
            cr.scale(1.0 / f64::from(scale_factor), 1.0 / f64::from(scale_factor));
            if cr.set_source_surface(surface, 0.0, 0.0).is_ok() {
                let _ = cr.paint();
            }
        });
    }
    gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).child(&column).vexpand(true).build().upcast()
}

#[cfg(test)]
mod tests {
    /// A one-page PDF of A4 with a blue rectangle, made by hand: its objects, and the offsets its cross-reference names.
    pub(super) fn one_page() -> Vec<u8> {
        let content = "0.2 0.4 0.8 rg 72 600 300 100 re f";
        let objects = [
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R >>".to_owned(),
            format!("<< /Length {} >>\nstream\n{content}\nendstream", content.len()),
        ];
        let mut pdf = String::from("%PDF-1.4\n");
        let mut offsets = Vec::new();
        for (number, object) in objects.iter().enumerate() {
            offsets.push(pdf.len());
            pdf.push_str(&format!("{} 0 obj\n{object}\nendobj\n", number + 1));
        }
        let xref = pdf.len();
        pdf.push_str(&format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1));
        for offset in offsets {
            pdf.push_str(&format!("{offset:010} 00000 n \n"));
        }
        pdf.push_str(&format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1));
        pdf.into_bytes()
    }

    /// The system's Poppler draws a page's shapes where the page puts them (the top left is the page's top left), on
    /// the surface it is given; a file that is no PDF is an error, not a page.
    #[test]
    fn poppler_draws_a_page_and_refuses_what_is_no_pdf() {
        let Ok(document) = crate::poppler::Document::from_bytes(&one_page()) else { panic!("a PDF") };
        assert_eq!(document.n_pages(), 1);
        let page = document.page(0).expect("its page");
        assert_eq!(page.size(), (595.0, 842.0));
        let mut surface = super::render(&page, 595).expect("a surface");
        let stride = surface.stride() as usize;
        let data = surface.data().expect("its pixels");
        let at = |x: usize, y: usize| [data[y * stride + x * 4 + 2], data[y * stride + x * 4 + 1], data[y * stride + x * 4]];
        // The rectangle is 100 points tall from 600 above the bottom: rows 142 to 242 from the top.
        assert_eq!(at(200, 190), [0x33, 0x66, 0xcc], "the blue rectangle");
        assert_eq!(at(10, 10), [255, 255, 255], "paper elsewhere");
        assert!(matches!(crate::poppler::Document::from_bytes(b"not a pdf at all"), Err(crate::poppler::Refused::Unreadable)));
    }

    /// With no Poppler, the preview names the library and the packages, and the file still opens elsewhere.
    #[test]
    fn no_library_names_it_and_its_packages() {
        let (title, words) = super::no_library_words("report.pdf");
        assert_eq!(title, "No Preview");
        assert!(words.contains("libpoppler-glib.so.8") && words.contains("poppler-glib") && words.contains("report.pdf"), "{words}");
    }
}
