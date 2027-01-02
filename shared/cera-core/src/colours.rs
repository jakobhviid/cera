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
//!
//! **In the dark style** a colour is first lifted toward white until it has [`GRAPHIC_FLOOR`] (3:1) against the dark
//! window ([`lifted`]), so a dark colour is never a dark shape on a dark ground: Soft's edge and fills, Vivid's fills
//! ([`Fill::styled`]), the dots, checks and swatches of a calendar or a label. A label's name drawn in its colour is
//! text and needs [`TEXT_FLOOR`] (4.5:1) on its chip, in either style ([`chip_text`]).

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

    /// The vivid fill for `colour` in the style drawn: Proton's colour itself in the light style, and in the dark one
    /// the colour [`lifted`] to 3:1 on the window, so the fill is no dark shape on a dark ground; its text, hover and
    /// edge are made of what the fill is, so the text keeps its 4.58:1 either way.
    pub fn styled(colour: &str, dark: bool) -> Fill {
        let rgb = parse(colour).unwrap_or(DEFAULT);
        Fill::of(&hex(if dark { lifted(rgb) } else { rgb }))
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

/// libadwaita's dark window ground (`@window_bg_color`), which dark Soft's edge is made to read on.
pub const DARK_GROUND: [u8; 3] = [0x22, 0x22, 0x26];

/// WCAG's floor for a graphic (success criterion 1.4.11): what a calendar's edge in the dark must keep against the
/// window.
pub const GRAPHIC_FLOOR: f64 = 3.0;

/// Soft's fill of an event in the dark style: this part of the *lifted* colour in the ground, and hovered. The window's
/// text on it keeps AA for every colour (the test walks the cube); a hover of 0.37 is as far as white text allows.
pub const SOFT_DARK_FILL: f64 = 0.32;
pub const SOFT_DARK_HOVER: f64 = 0.37;

/// How Soft draws a calendar's colour: the colour its edge and its fills are made of, and the part of it in the window's
/// ground for each fill. In the light style the colour is Proton's own; in the dark style it is **lifted** toward white
/// by the least step that gives it [`GRAPHIC_FLOOR`] against [`DARK_GROUND`] (at most 20% for Proton's twenty colours,
/// whose darkest, `#273eb2`, becomes `#5265c1`), since a dark tint of a dark colour on a dark window is a dark shape
/// on a dark ground (the calendar review's finding 4). Proton's colours stay data: Cera only chooses how to draw them.
/// Every graphic of a calendar's own colour (the sidebar's check, the agenda's dot, an invitation's outline) is drawn
/// in [`Soft::edge`] too, and the mini month's marks are the window's own colour.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Soft {
    /// The edge (3 points on the leading side) and what the fills are mixed from.
    pub edge: [u8; 3],
    /// An event's fill: this part of [`Soft::edge`] in the window's ground, and when hovered.
    pub fill: f64,
    pub hover: f64,
    /// An event that has ended: the same, quieter.
    pub past_fill: f64,
    pub past_hover: f64,
}

impl Soft {
    /// Soft for `colour` (`#rrggbb`, Proton's default blue for anything else), in the dark style when `dark`.
    pub fn of(colour: &str, dark: bool) -> Soft {
        let rgb = parse(colour).unwrap_or(DEFAULT);
        if dark {
            Soft { edge: lifted(rgb), fill: SOFT_DARK_FILL, hover: SOFT_DARK_HOVER, past_fill: PAST_FILL, past_hover: PAST_HOVER }
        } else {
            Soft { edge: rgb, fill: SOFT_FILL, hover: SOFT_HOVER, past_fill: PAST_FILL, past_hover: PAST_HOVER }
        }
    }

    /// The fill mixed into `ground`, `part` being [`Soft::fill`], [`Soft::hover`] or a past part.
    pub fn over(&self, ground: [u8; 3], part: f64) -> [u8; 3] {
        mix(ground, self.edge, part)
    }

    /// The colour an event's title and lines are drawn in on its tint, as Apple's Calendar draws them in the calendar's
    /// colour (the Mac's grid, D-0081): the edge moved toward the style's text colour (black in the light style, white
    /// in the dark) by the least whole percent that gives it [`TEXT_FLOOR`] on the fill hovered over the window's ground,
    /// the worst of the tile's grounds; the edge itself where it has that already.
    pub fn ink(&self, dark: bool) -> [u8; 3] {
        let (ground, toward) = if dark { (DARK_GROUND, [255, 255, 255]) } else { (LIGHT_GROUND, [0, 0, 0]) };
        let fill = self.over(ground, self.hover);
        (0..=100).map(|percent| mix(self.edge, toward, f64::from(percent) / 100.0)).find(|ink| contrast_of(*ink, fill) >= TEXT_FLOOR).unwrap_or(toward)
    }
}

/// The Mac's tile, as Apple's Calendar draws it (D-0144, measured beside it on the same VM, 2027-01-02): in the dark
/// style the colour's part is mixed into black, not into the window's grey, so the tile is a deep shade of the colour
/// (Apple's blue calendar: 31 per cent of the colour on black) and its words are in the colour, lifted only as far as
/// [`TEXT_FLOOR`] needs on the fill hovered; in the light style Soft's own. An ended event keeps Soft's parts in the
/// window's ground, so it is quieter, never a dark hole in the grid. GNOME's tiles stay [`Soft`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AppleTile {
    pub soft: Soft,
    /// What [`Soft::fill`] and [`Soft::hover`] are mixed into.
    pub ground: [u8; 3],
    /// The words on the fill.
    pub ink: [u8; 3],
    /// The tile selected, as Apple's: the colour whole ([`Fill::styled`]), its words white or black.
    pub selected: Fill,
}

/// The dark Mac tile's parts of the colour in black, and hovered.
pub const APPLE_DARK_FILL: f64 = 0.31;
pub const APPLE_DARK_HOVER: f64 = 0.38;

impl AppleTile {
    pub fn of(colour: &str, dark: bool) -> AppleTile {
        let mut soft = Soft::of(colour, dark);
        let ground = if dark {
            soft.fill = APPLE_DARK_FILL;
            soft.hover = APPLE_DARK_HOVER;
            [0, 0, 0]
        } else {
            LIGHT_GROUND
        };
        let toward = if dark { [255, 255, 255] } else { [0, 0, 0] };
        let worst = [soft.over(ground, soft.hover), soft.over(if dark { DARK_GROUND } else { LIGHT_GROUND }, soft.past_hover)];
        let ink = (0..=100)
            .map(|percent| mix(soft.edge, toward, f64::from(percent) / 100.0))
            .find(|ink| worst.iter().all(|fill| contrast_of(*ink, *fill) >= TEXT_FLOOR))
            .unwrap_or(toward);
        AppleTile { soft, ground, ink, selected: Fill::styled(colour, dark) }
    }
}

/// `rgb` moved toward white by the least whole percent that gives it [`GRAPHIC_FLOOR`] against [`DARK_GROUND`]; itself
/// when it has that already.
pub fn lifted(rgb: [u8; 3]) -> [u8; 3] {
    (0..=100)
        .map(|percent| mix(rgb, [255, 255, 255], f64::from(percent) / 100.0))
        .find(|lifted| contrast_of(*lifted, DARK_GROUND) >= GRAPHIC_FLOOR)
        .unwrap_or([255, 255, 255])
}

/// libadwaita's light window ground (`@window_bg_color`), which a label's chip is drawn on in the light style.
pub const LIGHT_GROUND: [u8; 3] = [0xfa, 0xfa, 0xfb];

/// The ground a label's chip is the worst case on: a row at its most tinted (selected and hovered, libadwaita's 13% of
/// the text colour over the window) with the chip's own pill (10% of the text colour, `.cera-chip`) over it. The window's
/// text colour is white in the dark style and black at 80% in the light one.
fn chip_ground(dark: bool) -> [u8; 3] {
    let (window, text, alpha) = if dark { (DARK_GROUND, [255, 255, 255], 1.0) } else { (LIGHT_GROUND, [0, 0, 0], 0.8) };
    mix(mix(window, text, 0.13 * alpha), text, 0.10 * alpha)
}

/// The colour a label's name is drawn in on its chip: the label's own colour moved toward the window's text colour
/// (black in the light style, white in the dark one) by the least whole percent that gives it [`TEXT_FLOOR`] (4.5:1,
/// success criterion 1.4.3, it being text) on the chip's worst ground ([`chip_ground`]); itself when it has that
/// already. A graphic (the dot) needs only 3:1 and is [`lifted`].
pub fn chip_text(rgb: [u8; 3], dark: bool) -> [u8; 3] {
    let (ground, toward) = (chip_ground(dark), if dark { [255, 255, 255] } else { [0, 0, 0] });
    (0..=100)
        .map(|percent| mix(rgb, toward, f64::from(percent) / 100.0))
        .find(|text| contrast_of(*text, ground) >= TEXT_FLOOR)
        .unwrap_or(toward)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The words on a tile in its calendar's colour read at 4.5:1 on the tint in both styles, for every Proton colour.
    #[test]
    fn a_tiles_ink_reads_on_its_tint() {
        for colour in crate::calendar::CALENDAR_COLOURS {
            for dark in [false, true] {
                let soft = Soft::of(colour, dark);
                let ground = if dark { DARK_GROUND } else { LIGHT_GROUND };
                for part in [soft.fill, soft.hover, soft.past_fill] {
                    assert!(contrast_of(soft.ink(dark), soft.over(ground, part)) >= TEXT_FLOOR, "{colour} dark {dark} at {part}");
                }
            }
        }
    }

    /// The Mac's tile (D-0144): in the dark a deep shade of the colour on black with the colour's own words, which read at
    /// 4.5:1 on it hovered and on an ended event's fill, for every Proton colour; in the light Soft's.
    #[test]
    fn the_macs_tile_is_apples_deep_shade_with_words_that_read() {
        for colour in crate::calendar::CALENDAR_COLOURS {
            for dark in [false, true] {
                let tile = AppleTile::of(colour, dark);
                let window = if dark { DARK_GROUND } else { LIGHT_GROUND };
                for fill in [tile.soft.over(tile.ground, tile.soft.fill), tile.soft.over(tile.ground, tile.soft.hover), tile.soft.over(window, tile.soft.past_fill)] {
                    assert!(contrast_of(tile.ink, fill) >= TEXT_FLOOR, "{colour} dark {dark}");
                }
                assert!(tile.selected.contrast() >= TEXT_FLOOR);
            }
        }
        let blue = AppleTile::of("#273eb2", true);
        assert_eq!(blue.ground, [0, 0, 0]);
        assert_eq!(blue.soft.over(blue.ground, blue.soft.fill), [25, 31, 60], "a deep blue, not a grey");
        let soft = Soft::of("#273eb2", true);
        assert!(contrast_of(blue.ink, [0, 0, 0]) < contrast_of(soft.ink(true), [0, 0, 0]), "nearer the colour than Soft's ink");
    }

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

    /// Dark Soft's edge is Proton's colour lifted to 3:1 on the dark window, by at most 20% toward white for each of
    /// Proton's twenty, and the lift leaves a colour that has it already as it is. #273eb2 becomes #5265c1.
    #[test]
    fn dark_soft_lifts_the_edge_to_three_to_one() {
        for (name, colour) in crate::places::palette() {
            let soft = Soft::of(colour, true);
            let at = contrast_of(soft.edge, DARK_GROUND);
            assert!(at >= GRAPHIC_FLOOR, "{name} {colour}: edge {} at {at:.2}", hex(soft.edge));
            let raw = parse(colour).unwrap();
            let step = (0..=20).find(|percent| mix(raw, [255, 255, 255], f64::from(*percent) / 100.0) == soft.edge);
            assert!(step.is_some() || contrast_of(raw, DARK_GROUND) >= GRAPHIC_FLOOR, "{name} {colour} lifts by more than 20%");
            if contrast_of(raw, DARK_GROUND) >= GRAPHIC_FLOOR {
                assert_eq!(soft.edge, raw, "{name} {colour} has 3:1 already and stays");
            }
            // The light style keeps Proton's colour itself.
            assert_eq!(Soft::of(colour, false).edge, raw);
        }
        assert_eq!(hex(Soft::of("#273eb2", true).edge), "#5265c1");
        assert_eq!(Soft::of("nonsense", true), Soft::of("#273eb2", true));
        assert_eq!(lifted([255, 255, 255]), [255, 255, 255]);
        assert!(contrast_of(lifted([0, 0, 0]), DARK_GROUND) >= GRAPHIC_FLOOR);
    }

    /// What a calendar draws as a graphic in the dark (its check in the sidebar, its dot, an invitation's outline and
    /// hatching, the dashes of a change on its way) is [`Soft::edge`], the lifted colour: 3:1 on the window for each of
    /// Proton's twenty and the default blue, where the colours themselves reach it for only some of them (the events
    /// flow review, D18). The figures are in the failure message of a change that loses it.
    #[test]
    fn a_calendars_marks_have_three_to_one_in_the_dark() {
        let mut colours: Vec<(&str, &str)> = crate::places::palette();
        colours.push(("default blue", "#273eb2"));
        let (mut raw_worst, mut lifted_worst, mut under) = ((f64::MAX, ""), (f64::MAX, ""), 0);
        for (name, colour) in &colours {
            let raw = contrast_of(parse(colour).unwrap(), DARK_GROUND);
            let mark = contrast_of(Soft::of(colour, true).edge, DARK_GROUND);
            if raw < raw_worst.0 {
                raw_worst = (raw, name);
            }
            if mark < lifted_worst.0 {
                lifted_worst = (mark, name);
            }
            under += usize::from(raw < GRAPHIC_FLOOR);
            // The tick on a check filled with it reads too.
            let fill = Fill::of(&hex(Soft::of(colour, true).edge));
            assert!(fill.contrast() >= TEXT_FLOOR, "{name}: the tick on the lifted check");
        }
        eprintln!("marks on the dark window: the colours themselves from {:.2} ({}), under 3:1 for {under} of {}; lifted from {:.2} ({})", raw_worst.0, raw_worst.1, colours.len(), lifted_worst.0, lifted_worst.1);
        assert!(lifted_worst.0 >= GRAPHIC_FLOOR, "{} lifted is at {:.2}", lifted_worst.1, lifted_worst.0);
        assert!(raw_worst.0 < GRAPHIC_FLOOR, "the lift is needed: the darkest colour is at {:.2}", raw_worst.0);
    }

    /// The window's text on dark Soft's fills, hovered and past too, keeps AA for every colour, however bright.
    #[test]
    fn dark_softs_text_keeps_aa() {
        let mut values: Vec<u8> = (0..=255u8).step_by(15).collect();
        values.push(255);
        for &r in &values {
            for &g in &values {
                for &b in &values {
                    let soft = Soft::of(&hex([r, g, b]), true);
                    for part in [soft.fill, soft.hover, soft.past_fill, soft.past_hover] {
                        let at = contrast_of([255, 255, 255], soft.over(DARK_GROUND, part));
                        assert!(at >= TEXT_FLOOR, "{r} {g} {b} at {part}: {at:.2}");
                    }
                }
            }
        }
    }

    /// Light Soft is as it was: the colour itself, 22% in the ground, 32% hovered.
    #[test]
    fn light_soft_is_as_it_was() {
        let soft = Soft::of("#273eb2", false);
        assert_eq!((soft.fill, soft.hover), (SOFT_FILL, SOFT_HOVER));
        assert_eq!(soft.over([0xfa, 0xfa, 0xfb], soft.fill), mix([0xfa, 0xfa, 0xfb], [0x27, 0x3e, 0xb2], 0.22));
    }
    /// Vivid's fills in the dark are lifted to 3:1 on the window as Soft's edge is, for each of Proton's twenty and the
    /// default blue; the text on them keeps 4.5:1, the hovered fill too, for every colour of the cube; and the light
    /// style keeps Proton's colour itself. The figures are in the failure messages of a change that loses them.
    #[test]
    fn vivid_fills_in_the_dark_have_three_to_one_and_their_text_four_and_a_half() {
        let mut colours: Vec<(&str, &str)> = crate::places::palette();
        colours.push(("default blue", "#273eb2"));
        let (mut raw_worst, mut fill_worst) = ((f64::MAX, ""), (f64::MAX, ""));
        for (name, colour) in &colours {
            let raw = contrast_of(parse(colour).unwrap(), DARK_GROUND);
            let fill = Fill::styled(colour, true);
            let at = contrast_of(fill.fill, DARK_GROUND);
            assert!(at >= GRAPHIC_FLOOR, "{name} {colour}: Vivid's fill {} is at {at:.2} on the dark window", hex(fill.fill));
            assert!(fill.contrast() >= TEXT_FLOOR, "{name}: its text at {:.2}", fill.contrast());
            if raw < raw_worst.0 {
                raw_worst = (raw, name);
            }
            if at < fill_worst.0 {
                fill_worst = (at, name);
            }
            assert_eq!(Fill::styled(colour, false), Fill::of(colour), "the light style keeps Proton's colour");
        }
        eprintln!("Vivid fills on the dark window: Proton's colours from {:.2} ({}); lifted from {:.2} ({})", raw_worst.0, raw_worst.1, fill_worst.0, fill_worst.1);
        assert!(raw_worst.0 < GRAPHIC_FLOOR, "the lift is needed: the darkest colour is at {:.2}", raw_worst.0);
        let mut values: Vec<u8> = (0..=255u8).step_by(15).collect();
        values.push(255);
        for &r in &values {
            for &g in &values {
                for &b in &values {
                    let fill = Fill::styled(&hex([r, g, b]), true);
                    assert!(fill.contrast() >= TEXT_FLOOR, "{r} {g} {b}: {:.2}", fill.contrast());
                    assert!(contrast_of(fill.fill, DARK_GROUND) >= GRAPHIC_FLOOR, "{r} {g} {b}: {:.2}", contrast_of(fill.fill, DARK_GROUND));
                }
            }
        }
    }

    /// A label's name on its chip is text: its colour moved toward the window's text colour until it has 4.5:1 on the
    /// chip's worst ground, in both styles, for each of Proton's twenty and the default blue; one that has it already
    /// stays as it is. The figures are in the failure message of a change that loses it.
    #[test]
    fn a_labels_name_on_its_chip_has_four_and_a_half_to_one() {
        let mut colours: Vec<(&str, &str)> = crate::places::palette();
        colours.push(("default blue", "#273eb2"));
        for dark in [false, true] {
            let ground = chip_ground(dark);
            let (mut raw_worst, mut text_worst, mut under) = ((f64::MAX, ""), (f64::MAX, ""), 0);
            for (name, colour) in &colours {
                let raw = parse(colour).unwrap();
                let text = chip_text(raw, dark);
                let (before, after) = (contrast_of(raw, ground), contrast_of(text, ground));
                assert!(after >= TEXT_FLOOR, "{name} {colour} ({}): its name at {after:.2} on the chip", if dark { "dark" } else { "light" });
                if before >= TEXT_FLOOR {
                    assert_eq!(text, raw, "{name} {colour} has 4.5:1 already and stays");
                }
                under += usize::from(before < TEXT_FLOOR);
                if before < raw_worst.0 {
                    raw_worst = (before, name);
                }
                if after < text_worst.0 {
                    text_worst = (after, name);
                }
            }
            eprintln!(
                "label names on the {} chip: the colours themselves from {:.2} ({}), under 4.5:1 for {under} of {}; moved from {:.2} ({})",
                if dark { "dark" } else { "light" },
                raw_worst.0,
                raw_worst.1,
                colours.len(),
                text_worst.0,
                text_worst.1
            );
            assert!(under > 0, "the move is needed in the {} style", if dark { "dark" } else { "light" });
        }
        let mut values: Vec<u8> = (0..=255u8).step_by(15).collect();
        values.push(255);
        for &r in &values {
            for &g in &values {
                for &b in &values {
                    for dark in [false, true] {
                        assert!(contrast_of(chip_text([r, g, b], dark), chip_ground(dark)) >= TEXT_FLOOR, "{r} {g} {b} dark={dark}");
                    }
                }
            }
        }
    }
}
