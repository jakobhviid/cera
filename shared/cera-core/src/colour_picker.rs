//! The one colour picker for folders and labels (DESIGN.md, "The colour picker", maintainer, 2027-01-02, D-0104): round
//! swatches of about 24 points in Proton's twenty colours ([`crate::places::palette`]), Automatic first as a
//! multicoloured dot, the chosen one ringed, each named in its tooltip and to a screen reader. It is the same control in
//! New Folder, New Label, the folder and label editor and the folder menu, on both platforms; this holds its list and
//! its words, so the two cannot differ, and each platform draws the dots.

/// A swatch's size in points, the dot alone (the ring is drawn around it).
pub const SIZE: u32 = 24;

/// What Automatic is called: the first swatch, drawn as a multicoloured dot, where a new place may take the colour its
/// name gives it (`crate::rules::places::colour_for`).
pub const AUTOMATIC: &str = "Automatic";

/// Said in Automatic's tooltip and beside it where the row explains: what it does.
pub const AUTOMATIC_MEANING: &str = "One of Proton\u{2019}s colours, chosen from the name";

/// One swatch: what it is called (its tooltip, and what a screen reader says) and its colour, none for Automatic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Swatch {
    pub name: String,
    /// `#RRGGBB`, Proton's; none for Automatic.
    pub hex: Option<String>,
}

impl Swatch {
    /// What a screen reader says for the swatch: its name, and that it is the chosen one.
    pub fn spoken(&self, chosen: bool) -> String {
        if chosen { format!("{}, chosen", self.name) } else { self.name.clone() }
    }
}

/// A colour's name as the picker says it: "Purple", where Proton's palette has "purple".
pub fn titled(name: &str) -> String {
    let mut letters = name.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}

/// The swatches in the picker's one order: Automatic first where `automatic` (a new place, whose colour may follow its
/// name), then Proton's twenty in Proton's order.
pub fn swatches(automatic: bool) -> Vec<Swatch> {
    let first = automatic.then(|| Swatch { name: AUTOMATIC.to_owned(), hex: None });
    first.into_iter().chain(crate::places::palette().into_iter().map(|(name, hex)| Swatch { name: titled(name), hex: Some(hex.to_owned()) })).collect()
}

/// Whether `swatch` is the chosen one for a place whose colour is `current` (`#RRGGBB`, none or empty for Automatic).
pub fn is_chosen(swatch: &Swatch, current: Option<&str>) -> bool {
    match (&swatch.hex, current.filter(|hex| !hex.is_empty())) {
        (None, current) => current.is_none(),
        (Some(hex), Some(current)) => hex.eq_ignore_ascii_case(current),
        (Some(_), None) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_comes_first_and_proton_s_twenty_follow_named_in_capitals() {
        let with = swatches(true);
        assert_eq!(with.len(), 21);
        assert_eq!((with[0].name.as_str(), with[0].hex.as_deref()), ("Automatic", None));
        assert_eq!(with[1].name, "Purple");
        assert!(with[1..].iter().all(|swatch| swatch.hex.as_deref().is_some_and(|hex| hex.len() == 7 && hex.starts_with('#'))));
        assert_eq!(swatches(false).len(), 20, "an existing place has its colour: no Automatic");
    }

    #[test]
    fn one_is_chosen_by_its_colour_and_automatic_by_having_none() {
        let all = swatches(true);
        let purple = all[1].hex.clone().expect("purple");
        assert_eq!(all.iter().filter(|swatch| is_chosen(swatch, Some(&purple.to_lowercase()))).map(|swatch| swatch.name.as_str()).collect::<Vec<_>>(), ["Purple"]);
        assert_eq!(all.iter().filter(|swatch| is_chosen(swatch, None)).map(|swatch| swatch.name.as_str()).collect::<Vec<_>>(), ["Automatic"]);
        assert!(is_chosen(&all[0], Some("")));
        assert_eq!(all[1].spoken(true), "Purple, chosen");
        assert_eq!(all[1].spoken(false), "Purple");
    }
}
