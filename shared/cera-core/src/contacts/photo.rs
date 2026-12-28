//! A contact's photo as Proton's web app writes it (`ContactImageModal.tsx`, `resizeImage`, `CONTACT_IMG_SIZE`): a JPEG
//! of at most 180 pixels a side, kept in the card as a `data:` URI, never scaled up. The decoding, the crop and the
//! encoding are the platform's own image code (GdkPixbuf on GNOME); what is fixed here is the numbers and the crop's
//! geometry, which both platforms follow, and the check that what is given to a card is one.

use super::ContactPicture;

/// The side a photo is shrunk to at most, in pixels (the web app's `CONTACT_IMG_SIZE`).
pub const PHOTO_SIDE: u32 = 180;

/// The JPEG quality the platform encodes at, out of 100 (the web app asks its canvas for the best).
pub const PHOTO_QUALITY: u8 = 95;

/// The largest a photo's JPEG may be in a card. A 180 pixel picture is a few tens of kilobytes; more is not one the
/// web app would have made, and a card with it would grow what Proton keeps for the contact.
pub const PHOTO_MAX_BYTES: usize = 150_000;

/// The largest a picture file chosen is read at: a decoder is given no more than this, so a huge file cannot fill
/// memory (a phone's photo is a few megabytes).
pub const PHOTO_MAX_SOURCE: u64 = 40_000_000;

/// How far a crop may be zoomed in: the square is never smaller than this fraction of the picture's short side.
pub const MAX_ZOOM: f64 = 8.0;

/// The square of a picture a photo is cut from, in the picture's own pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crop {
    pub x: f64,
    pub y: f64,
    pub side: f64,
}

impl Crop {
    /// The largest square, in the middle of a picture of `width` by `height` pixels.
    pub fn centred(width: u32, height: u32) -> Self {
        let side = f64::from(width.min(height));
        Self { x: (f64::from(width) - side) / 2.0, y: (f64::from(height) - side) / 2.0, side }
    }

    /// The crop `zoom` times closer (1.0 the largest square, `MAX_ZOOM` the smallest), about the point of the picture
    /// that is its middle now.
    pub fn zoomed(self, width: u32, height: u32, zoom: f64) -> Self {
        let largest = f64::from(width.min(height));
        let side = (largest / zoom.clamp(1.0, MAX_ZOOM)).max(1.0);
        let (middle_x, middle_y) = (self.x + self.side / 2.0, self.y + self.side / 2.0);
        Self { x: middle_x - side / 2.0, y: middle_y - side / 2.0, side }.kept_in(width, height)
    }

    /// The crop moved by `dx` and `dy` pixels of the picture, never off its edge.
    pub fn moved(self, width: u32, height: u32, dx: f64, dy: f64) -> Self {
        Self { x: self.x + dx, y: self.y + dy, ..self }.kept_in(width, height)
    }

    /// The zoom this crop is at: 1.0 for the largest square.
    pub fn zoom(self, width: u32, height: u32) -> f64 {
        f64::from(width.min(height)) / self.side
    }

    /// The crop pushed back inside a picture of `width` by `height` pixels.
    pub fn kept_in(self, width: u32, height: u32) -> Self {
        let side = self.side.clamp(1.0, f64::from(width.min(height)));
        let at = |from: f64, whole: u32| from.clamp(0.0, (f64::from(whole) - side).max(0.0));
        Self { x: at(self.x, width), y: at(self.y, height), side }
    }

    /// The whole pixels to cut: `(x, y, side)`, the side at least one pixel and never past the picture.
    pub fn pixels(self, width: u32, height: u32) -> (u32, u32, u32) {
        let crop = self.kept_in(width, height);
        // Rounding must not run the square off the picture's edge.
        let side = (crop.side.round() as u32).clamp(1, width.min(height));
        let x = (crop.x.round() as u32).min(width.saturating_sub(side));
        let y = (crop.y.round() as u32).min(height.saturating_sub(side));
        (x, y, side)
    }

    /// The side of the photo made from this crop: `PHOTO_SIDE`, or the crop's own side when that is smaller (a photo is
    /// shrunk, never scaled up).
    pub fn output_side(self, width: u32, height: u32) -> u32 {
        self.pixels(width, height).2.min(PHOTO_SIDE)
    }
}

/// A photo for a card from the JPEG the platform made, or why it is not one.
pub fn photo_from_jpeg(data: Vec<u8>) -> Result<ContactPicture, String> {
    if !data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Err("the picture is not a JPEG".to_owned());
    }
    if data.len() > PHOTO_MAX_BYTES {
        return Err(format!("the picture is too large for a card ({} KB of at most {} KB)", data.len().div_ceil(1000), PHOTO_MAX_BYTES / 1000));
    }
    Ok(ContactPicture::Data { mime: "image/jpeg".to_owned(), data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_largest_square_sits_in_the_middle() {
        assert_eq!(Crop::centred(400, 300), Crop { x: 50.0, y: 0.0, side: 300.0 });
        assert_eq!(Crop::centred(300, 400), Crop { x: 0.0, y: 50.0, side: 300.0 });
        assert_eq!(Crop::centred(300, 300).pixels(300, 300), (0, 0, 300));
    }

    #[test]
    fn a_crop_zooms_about_its_middle_and_stays_in_the_picture() {
        let whole = Crop::centred(400, 300);
        let closer = whole.zoomed(400, 300, 2.0);
        assert_eq!(closer, Crop { x: 125.0, y: 75.0, side: 150.0 });
        assert!((closer.zoom(400, 300) - 2.0).abs() < 1e-9);
        // Out of range zooms are held to it.
        assert_eq!(whole.zoomed(400, 300, 0.1), whole);
        assert!((whole.zoomed(400, 300, 100.0).side - 300.0 / MAX_ZOOM).abs() < 1e-9);
        // Zooming out from a corner pushes the square back in.
        let corner = Crop { x: 250.0, y: 150.0, side: 150.0 };
        assert_eq!(corner.zoomed(400, 300, 1.0), Crop { x: 100.0, y: 0.0, side: 300.0 });
    }

    #[test]
    fn a_crop_moves_but_never_off_the_edge() {
        let crop = Crop { x: 100.0, y: 75.0, side: 150.0 };
        assert_eq!(crop.moved(400, 300, -500.0, 500.0), Crop { x: 0.0, y: 150.0, side: 150.0 });
        assert_eq!(crop.moved(400, 300, 10.0, -10.0), Crop { x: 110.0, y: 65.0, side: 150.0 });
        assert_eq!(Crop { x: 390.4, y: 0.0, side: 10.0 }.pixels(400, 300), (390, 0, 10));
        // A side the picture cannot hold is shortened.
        assert_eq!(Crop { x: 0.0, y: 0.0, side: 900.0 }.pixels(400, 300), (0, 0, 300));
    }

    #[test]
    fn a_photo_is_shrunk_never_scaled_up() {
        assert_eq!(Crop::centred(4000, 3000).output_side(4000, 3000), PHOTO_SIDE);
        assert_eq!(Crop::centred(100, 80).output_side(100, 80), 80);
        assert_eq!(Crop::centred(180, 180).output_side(180, 180), 180);
        assert_eq!(Crop::centred(181, 400).output_side(181, 400), PHOTO_SIDE);
    }

    #[test]
    fn only_a_small_jpeg_is_a_photo() {
        let jpeg = |len: usize| {
            let mut data = vec![0xFF, 0xD8, 0xFF, 0xE0];
            data.resize(len, 0);
            data
        };
        assert!(matches!(photo_from_jpeg(jpeg(40_000)), Ok(ContactPicture::Data { ref mime, .. }) if mime == "image/jpeg"));
        assert!(photo_from_jpeg(jpeg(PHOTO_MAX_BYTES + 1)).expect_err("too large").contains("too large"));
        assert!(photo_from_jpeg(b"\x89PNG....".to_vec()).expect_err("a PNG").contains("not a JPEG"));
        assert!(photo_from_jpeg(Vec::new()).is_err());
    }
}
