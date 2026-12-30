//! A calendar's or label's colour drawn vivid (Preferences, Appearance: Colours; DESIGN.md, "The calendar's colours").
//! Proton's colours are data only (principle 1): this is how Cera turns one into a fill with its text, the same on
//! both platforms. The windows draw it.
//!
//! **The rule.** A fill is the colour itself; its text is white or black, whichever has the higher WCAG contrast on it.
//! Text of that kind is never under 4.58:1, so no colour needs a different fill to carry it: the two contrasts meet
//! where the fill's relative luminance is about 0.179, and there each is 4.58 (the proof is the test below, which
//! walks the whole sRGB cube). What does need care is what is drawn on the fill besides the text: the hovered fill
//! moves *away* from the text (darker under white text, lighter under black), so it only gains contrast, and no text
//! is drawn at less than full opacity on a fill.

use crate::picture_contrast::{Colour, contrast, luminance};

/// WCAG's floor for text (success criterion 1.4.3, level AA).
pub const TEXT_FLOOR: f64 = 4.5;

/// Proton's default blue (a calendar with no colour, or one that is not `#rrggbb`).
pub const DEFAULT: [u8; 3] = [0x27, 0x3e, 0xb2];

/// The colour of the text on a fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    White,
    Black,
}

impl Text {
    pub fn rgb(self) -> [u8; 3] {
        match self {
            Text::White => [255, 255, 255],
            Text::Black => [0, 0, 0],
        }
    }

    /// `white` or `black`, as CSS says it.
    pub fn css(self) -> &'static str {
        match self {
            Text::White => "white",
            Text::Black => "black",
        }
    }
}

/// `#rrggbb` (with or without the `#`, any case) as its bytes, or None.
pub fn parse(colour: &str) -> Option<[u8; 3]> {
    let hex = colour.trim().trim_start_matches('#');
    if hex.len() != 6 || !hex.chars().all(|digit| digit.is_ascii_hexdigit()) {
        return None;
    }
    let value = u32::from_str_radix(hex, 16).ok()?;
    Some([(value >> 16) as u8, (value >> 8) as u8, value as u8])
}

/// `rgb` as `#rrggbb`, lowercase.
pub fn hex(rgb: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

fn unit(rgb: [u8; 3]) -> Colour {
    rgb.map(|channel| f64::from(channel) / 255.0)
}

/// The WCAG contrast of `a` on `b`.
pub fn contrast_of(a: [u8; 3], b: [u8; 3]) -> f64 {
    contrast(luminance(unit(a)), luminance(unit(b)))
}

/// The text colour that reads on `fill`: whichever of white and black has the higher contrast.
pub fn text_on(fill: [u8; 3]) -> Text {
    if contrast_of(Text::Black.rgb(), fill) > contrast_of(Text::White.rgb(), fill) { Text::Black } else { Text::White }
}

/// `from` moved `part` (0 to 1) of the way to `toward`.
fn mix(from: [u8; 3], toward: [u8; 3], part: f64) -> [u8; 3] {
    let mixed = |at: usize| (f64::from(from[at]) + (f64::from(toward[at]) - f64::from(from[at])) * part).round() as u8;
    [mixed(0), mixed(1), mixed(2)]
}

/// A vivid fill: the colour, its text, the same fill when hovered, and the edge drawn on its leading side.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fill {
    pub fill: [u8; 3],
    pub text: Text,
    /// The fill under the pointer: a step away from the text's colour, so its contrast only grows.
    pub hover: [u8; 3],
    /// The fill a little darker, for the edge that sets an event off from its neighbour of the same colour.
    pub edge: [u8; 3],
}

impl Fill {
    /// The vivid fill for `colour` (`#rrggbb`), Proton's default blue for anything else.
    pub fn of(colour: &str) -> Fill {
        let fill = parse(colour).unwrap_or(DEFAULT);
        let text = text_on(fill);
        let away = match text {
            Text::White => [0, 0, 0],
            Text::Black => [255, 255, 255],
        };
        Fill { fill, text, hover: mix(fill, away, 0.12), edge: mix(fill, [0, 0, 0], 0.25) }
    }

    /// The contrast of the text on the fill, and on the hovered fill (the lower of the two).
    pub fn contrast(&self) -> f64 {
        contrast_of(self.text.rgb(), self.fill).min(contrast_of(self.text.rgb(), self.hover))
    }
}

/// The text of an unanswered invitation is the window's, over hatching of its calendar's colour at this opacity (0 to
/// 1); with the window's text on the window's ground (libadwaita's, in both styles) the contrast stays above
/// [`TEXT_FLOOR`] for every colour, which the test checks.
pub const HATCH: f64 = 0.3;

/// Soft's fill of an event: this part of its calendar's colour mixed into the window's ground (0 to 1), opaque, so an
/// event drawn over another shows none of the one under it; hovered, [`SOFT_HOVER`].
pub const SOFT_FILL: f64 = 0.22;
pub const SOFT_HOVER: f64 = 0.32;

/// An event that has ended, in Day, Week and Month, in Soft and Vivid alike: quieter by its fill alone, this part of its
/// colour in the ground with the colour's edge and the window's text, never faded words (the calendar review's
/// finding 3, question 1). Hovered, [`PAST_HOVER`]. The test checks the text keeps AA on every colour.
pub const PAST_FILL: f64 = 0.10;
pub const PAST_HOVER: f64 = 0.18;

#[cfg(test)]
mod tests {
    use super::*;

    /// No fill in the whole sRGB cube (every 5th value of each channel, and the edges at 255) leaves its text under
    /// 4.5:1, nor its hovered fill. The worst is where white and black meet, at 4.58.
    #[test]
    fn every_colour_carries_its_text_at_aa_hovered_too() {
        let mut worst = f64::MAX;
        let mut values: Vec<u8> = (0..=255u8).step_by(5).collect();
        values.push(255);
        for &r in &values {
            for &g in &values {
                for &b in &values {
                    let fill = Fill::of(&hex([r, g, b]));
                    assert_eq!(fill.fill, [r, g, b]);
                    let at = fill.contrast();
                    assert!(at >= TEXT_FLOOR, "{} gives {:?} text at {at:.2}", hex([r, g, b]), fill.text);
                    worst = worst.min(contrast_of(fill.text.rgb(), fill.fill));
                }
            }
        }
        assert!(worst > 4.57, "the weakest colour still carries its text at {worst:.3}");
    }

    /// The colours at the turning point, where white gives way to black, are the weakest; they still pass.
    #[test]
    fn the_turning_point_still_passes() {
        // Greys around relative luminance 0.179 (about #767676), and Proton's mid-tone blues and oranges.
        for grey in 0x70..=0x7c_u8 {
            let fill = Fill::of(&hex([grey, grey, grey]));
            assert!(fill.contrast() >= TEXT_FLOOR, "grey {grey:#x}: {:.3}", fill.contrast());
        }
    }

    /// Proton's twenty label colours and the calendar colours of Proton's web client read in white or black as their
    /// lightness says, each at AA.
    #[test]
    fn protons_palette_is_readable() {
        for (name, colour) in crate::places::palette() {
            let fill = Fill::of(colour);
            assert!(fill.contrast() >= TEXT_FLOOR, "{name} {colour}: {:.2}", fill.contrast());
        }
        assert_eq!(Fill::of("#ffffff").text, Text::Black);
        assert_eq!(Fill::of("#000000").text, Text::White);
        assert_eq!(Fill::of("#ffee00").text, Text::Black, "a yellow takes black");
        assert_eq!(Fill::of("#273eb2").text, Text::White, "Proton's blue takes white");
    }

    /// Hovering moves the fill away from the text: lighter under black text, darker under white.
    #[test]
    fn hover_moves_away_from_the_text() {
        let dark = Fill::of("#273eb2");
        assert!(luminance(unit(dark.hover)) < luminance(unit(dark.fill)));
        let light = Fill::of("#f0e060");
        assert!(luminance(unit(light.hover)) > luminance(unit(light.fill)));
        assert!(luminance(unit(dark.edge)) < luminance(unit(dark.fill)), "the edge is darker");
    }

    /// Anything that is not `#rrggbb` is Proton's default blue, as before.
    #[test]
    fn a_bad_colour_is_the_default_blue() {
        for bad in ["", "red", "#12345", "#gggggg", "#1234567"] {
            assert_eq!(Fill::of(bad).fill, DEFAULT, "{bad:?}");
        }
        assert_eq!(parse(" #A1B2C3 "), Some([0xa1, 0xb2, 0xc3]));
        assert_eq!(parse("a1b2c3"), Some([0xa1, 0xb2, 0xc3]));
    }

    /// An unanswered invitation's window text over the hatching at [`HATCH`], on libadwaita's lightest and darkest
    /// grounds with the strongest hatch there can be (white on dark, black on light), keeps AA.
    #[test]
    fn the_text_over_hatching_keeps_aa() {
        // libadwaita 1.x: light window #fafafb with text at 80% black; dark window #222226 with white text.
        let blended = |ground: [u8; 3], stripe: [u8; 3]| mix(ground, stripe, HATCH);
        let light_text = mix([0xfa, 0xfa, 0xfb], [0, 0, 0], 0.8);
        assert!(contrast_of(light_text, blended([0xfa, 0xfa, 0xfb], [0, 0, 0])) >= TEXT_FLOOR);
        assert!(contrast_of([255, 255, 255], blended([0x22, 0x22, 0x26], [255, 255, 255])) >= TEXT_FLOOR);
    }

    /// An ended event's window text on its quieter fill, hovered too, keeps AA for every colour on libadwaita's light
    /// and dark grounds.
    #[test]
    fn an_ended_events_text_keeps_aa() {
        let light = [0xfa, 0xfa, 0xfb];
        let light_text = mix(light, [0, 0, 0], 0.8);
        let dark = [0x22, 0x22, 0x26];
        let mut values: Vec<u8> = (0..=255u8).step_by(15).collect();
        values.push(255);
        for &r in &values {
            for &g in &values {
                for &b in &values {
                    for part in [PAST_FILL, PAST_HOVER] {
                        assert!(contrast_of(light_text, mix(light, [r, g, b], part)) >= TEXT_FLOOR, "{r} {g} {b} light");
                        assert!(contrast_of([255, 255, 255], mix(dark, [r, g, b], part)) >= TEXT_FLOOR, "{r} {g} {b} dark");
                    }
                }
            }
        }
    }
}
