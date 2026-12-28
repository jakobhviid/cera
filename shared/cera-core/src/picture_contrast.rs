//! A sender's picture on a ground it may vanish on (DESIGN.md, "Sender pictures"): a logo drawn in one colour on a
//! transparent ground (GitHub's black octocat) is lost on a dark list. The maths here is the platform's to share: how
//! light a picture's opaque pixels are, whether that is enough against the ground it sits on (WCAG's 3:1 floor for
//! non-text), and which plate (light or dark) to put behind it when it is not. The windows draw it.

/// WCAG's contrast floor for what is not text (success criterion 1.4.11).
pub const FLOOR: f64 = 3.0;

/// A picture whose pixels are at least this opaque, on average, brings its own ground (a photo, an icon on a solid
/// square): there is no transparency to lose it in, so it is never plated.
pub const OWN_GROUND: f64 = 0.85;

/// The plate behind a picture that would not stand out: white, or a dark grey.
const LIGHT: [u8; 3] = [255, 255, 255];
const DARK: [u8; 3] = [0x30, 0x30, 0x30];

/// A colour in sRGB, each of red, green and blue from 0 to 1.
pub type Colour = [f64; 3];

/// What a picture's pixels come to: how light the picture is where it is drawn, and how much of it is drawn.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ink {
    /// The relative luminance (WCAG's, 0 black to 1 white) of the pixels, each weighted by its opacity.
    pub luminance: f64,
    /// The mean opacity over the whole picture: 1 for a solid picture, near 0 for a thin mark on nothing.
    pub coverage: f64,
}

/// What goes behind a picture that would not stand out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Plate {
    /// White, behind a dark picture.
    Light,
    /// A dark grey, behind a light picture.
    Dark,
}

impl Plate {
    /// The plate's colour, as red, green and blue bytes.
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Plate::Light => LIGHT,
            Plate::Dark => DARK,
        }
    }

    fn colour(self) -> Colour {
        let [r, g, b] = self.rgb();
        [f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0]
    }
}

fn linear(channel: f64) -> f64 {
    if channel <= 0.04045 { channel / 12.92 } else { ((channel + 0.055) / 1.055).powf(2.4) }
}

/// WCAG's relative luminance of an sRGB colour.
pub fn luminance(colour: Colour) -> f64 {
    0.2126 * linear(colour[0]) + 0.7152 * linear(colour[1]) + 0.0722 * linear(colour[2])
}

/// WCAG's contrast ratio of two relative luminances, from 1 (the same) to 21 (black on white).
pub fn contrast(a: f64, b: f64) -> f64 {
    let (light, dark) = if a >= b { (a, b) } else { (b, a) };
    (light + 0.05) / (dark + 0.05)
}

impl Ink {
    /// The ink of a picture's pixels, four bytes each (red, green, blue, opacity; not premultiplied). None for no
    /// pixels or a picture with nothing drawn.
    pub fn of_rgba(pixels: &[u8]) -> Option<Self> {
        let count = pixels.len() / 4;
        let (mut weighted, mut opacity) = (0.0, 0.0);
        for pixel in pixels.as_chunks::<4>().0 {
            let alpha = f64::from(pixel[3]) / 255.0;
            if alpha > 0.0 {
                let colour = [f64::from(pixel[0]) / 255.0, f64::from(pixel[1]) / 255.0, f64::from(pixel[2]) / 255.0];
                weighted += alpha * luminance(colour);
                opacity += alpha;
            }
        }
        (count > 0 && opacity > 0.0).then(|| Self { luminance: weighted / opacity, coverage: opacity / count as f64 })
    }
}

/// The plate a picture needs on `ground`: none when it stands out (3:1 or better) or brings its own ground, else the
/// plate it stands out on better, white behind a dark picture and dark behind a light one.
pub fn plate_for(ink: Ink, ground: Colour) -> Option<Plate> {
    if ink.coverage >= OWN_GROUND || contrast(ink.luminance, luminance(ground)) >= FLOOR {
        return None;
    }
    let on = |plate: Plate| contrast(ink.luminance, luminance(plate.colour()));
    Some(if on(Plate::Light) >= on(Plate::Dark) { Plate::Light } else { Plate::Dark })
}

/// The plate a picture needs on any of `grounds` (a row at rest, hovered and selected are each a ground): the first
/// that asks for one. One plate for all of them, so a row does not change as the pointer crosses it.
pub fn plate_over(ink: Ink, grounds: &[Colour]) -> Option<Plate> {
    grounds.iter().find_map(|ground| plate_for(ink, *ground))
}

/// `pixels` (four bytes each, not premultiplied) drawn over `plate`, solid.
pub fn on_plate(pixels: &[u8], plate: Plate) -> Vec<u8> {
    let [r, g, b] = plate.rgb();
    let mut out = Vec::with_capacity(pixels.len());
    for pixel in pixels.as_chunks::<4>().0 {
        let alpha = u32::from(pixel[3]);
        for (over, under) in pixel[..3].iter().zip([r, g, b]) {
            // Rounded to the nearest byte.
            out.push(((u32::from(*over) * alpha + u32::from(under) * (255 - alpha) + 127) / 255) as u8);
        }
        out.push(255);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DARK_LIST: Colour = [0.12, 0.12, 0.12];
    const LIGHT_LIST: Colour = [0.98, 0.98, 0.98];

    /// A picture of `size` squared pixels: the left `drawn` share one colour, solid; the rest nothing.
    fn mark(colour: [u8; 3], drawn: f64) -> Vec<u8> {
        let count = 100;
        (0..count)
            .flat_map(|i| {
                if (i as f64) < drawn * count as f64 { [colour[0], colour[1], colour[2], 255] } else { [0, 0, 0, 0] }
            })
            .collect()
    }

    #[test]
    fn the_contrast_of_black_and_white_is_twenty_one() {
        assert!((contrast(0.0, 1.0) - 21.0).abs() < 1e-9);
        assert!((contrast(0.3, 0.3) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn a_black_logo_on_a_dark_list_gets_a_white_plate() {
        let ink = Ink::of_rgba(&mark([0, 0, 0], 0.4)).expect("ink");
        assert_eq!(plate_for(ink, DARK_LIST), Some(Plate::Light));
    }

    #[test]
    fn a_white_logo_on_a_light_list_gets_a_dark_plate() {
        let ink = Ink::of_rgba(&mark([255, 255, 255], 0.4)).expect("ink");
        assert_eq!(plate_for(ink, LIGHT_LIST), Some(Plate::Dark));
    }

    #[test]
    fn a_logo_with_enough_contrast_gets_none() {
        // Black on light, white on dark, and a blue that stands off both.
        let black = Ink::of_rgba(&mark([0, 0, 0], 0.4)).expect("ink");
        let white = Ink::of_rgba(&mark([255, 255, 255], 0.4)).expect("ink");
        let blue = Ink::of_rgba(&mark([0x35, 0x84, 0xe4], 0.4)).expect("ink");
        assert_eq!(plate_for(black, LIGHT_LIST), None);
        assert_eq!(plate_for(white, DARK_LIST), None);
        assert_eq!(plate_for(blue, LIGHT_LIST), None);
        assert_eq!(plate_for(blue, DARK_LIST), None);
    }

    #[test]
    fn a_dark_colour_is_judged_by_its_luminance_not_its_name() {
        // Navy has little luminance: lost on a dark list, fine on a light one.
        let navy = Ink::of_rgba(&mark([0x10, 0x18, 0x40], 0.4)).expect("ink");
        assert_eq!(plate_for(navy, DARK_LIST), Some(Plate::Light));
        assert_eq!(plate_for(navy, LIGHT_LIST), None);
    }

    #[test]
    fn a_picture_that_is_solid_brings_its_own_ground() {
        // A black photo on a dark list: no transparency to lose it in, so no plate.
        let solid = Ink::of_rgba(&mark([0, 0, 0], 1.0)).expect("ink");
        assert_eq!(plate_for(solid, DARK_LIST), None);
    }

    #[test]
    fn the_ink_weighs_each_pixel_by_its_opacity() {
        // A half drawn white pixel over a solid black one: weighted by opacity, a third of the way to white.
        let pixels = [255, 255, 255, 128, 0, 0, 0, 255];
        let ink = Ink::of_rgba(&pixels).expect("ink");
        assert!((ink.luminance - (128.0 / 255.0) / (128.0 / 255.0 + 1.0)).abs() < 1e-9);
        assert!((ink.coverage - (128.0 / 255.0 + 1.0) / 2.0).abs() < 1e-9);
        // Pixels with no opacity count for coverage, not for colour: the colour under nothing is nothing.
        let nothing_black = [255, 255, 255, 255, 0, 0, 0, 0];
        assert_eq!(Ink::of_rgba(&nothing_black).expect("ink").luminance, 1.0);
    }

    #[test]
    fn nothing_drawn_has_no_ink() {
        assert_eq!(Ink::of_rgba(&[]), None);
        assert_eq!(Ink::of_rgba(&[9, 9, 9, 0, 1, 1, 1, 0]), None);
    }

    #[test]
    fn a_logo_that_fails_on_any_ground_gets_one_plate_for_all() {
        // Mid grey: fine on the row at rest, lost on the selected row's lighter ground.
        let grey = Ink::of_rgba(&mark([0x80, 0x80, 0x80], 0.4)).expect("ink");
        let rest = [0.12, 0.12, 0.12];
        let selected = [0.3, 0.3, 0.3];
        assert_eq!(plate_for(grey, rest), None);
        assert_eq!(plate_over(grey, &[rest, selected]), plate_for(grey, selected));
        assert!(plate_over(grey, &[rest, selected]).is_some());
    }

    #[test]
    fn the_plate_is_the_one_the_logo_stands_out_on() {
        // A mid grey the dark list loses is drawn better on white than on the dark plate.
        let grey = Ink::of_rgba(&mark([0x30, 0x30, 0x30], 0.4)).expect("ink");
        assert_eq!(plate_for(grey, [0.2, 0.2, 0.2]), Some(Plate::Light));
        let pale = Ink::of_rgba(&mark([0xe0, 0xe0, 0xe0], 0.4)).expect("ink");
        assert_eq!(plate_for(pale, [0.9, 0.9, 0.9]), Some(Plate::Dark));
    }

    #[test]
    fn the_logo_is_drawn_over_the_plate_and_the_plate_shows_where_it_is_clear() {
        let pixels = [0, 0, 0, 255, 0, 0, 0, 0, 255, 0, 0, 128];
        let out = on_plate(&pixels, Plate::Light);
        assert_eq!(&out[0..4], &[0, 0, 0, 255], "the logo's solid pixel stays");
        assert_eq!(&out[4..8], &[255, 255, 255, 255], "where it is clear, the plate");
        assert_eq!(&out[8..12], &[255, 127, 127, 255], "half drawn red over white");
        assert_eq!(on_plate(&pixels, Plate::Dark)[4..8], [0x30, 0x30, 0x30, 255]);
    }
}
