//! Calendars' and labels' colours as styles (DESIGN.md, principle 1: Proton's colours only as data): each colour a class
//! of its own, made once, for an event's fill and edge, an unanswered invitation's hatching and outline, the sidebar's
//! check, the agenda's dot and a label's chip in a message list. Preferences' Colours chooses how they are drawn
//! (`cera_core::preferences::Colours`):
//!
//! - **Soft** (the default): an event is a light tint of its colour with a strong edge, and its text is the theme's.
//!   In the dark style the colour is first lifted toward white until it has 3:1 on the window (`colours::Soft`), the
//!   edge and the fills made of the lifted colour, so Proton's darkest blues do not vanish. A chip's name is in the
//!   label's colour on a quiet pill.
//! - **Vivid**: an event is filled with the colour and its text white or black, whichever reads (`cera_core::colours`,
//!   at least 4.58:1 on any colour, the hovered fill too); a chip is a pill of the label's colour with the same text.
//!   An unanswered invitation keeps its hatching, outlined heavier, and a declined event is outlined with the theme's
//!   text, since a faded fill would drop its text under AA.
//!
//! An event that has ended is drawn quieter in Day, Week and Month, the same in both styles: a paler fill
//! (`cera_core::colours::PAST_FILL`) with its colour's edge and the window's text, never faded words. Fills are mixed
//! into the window's ground rather than laid over it, so an event drawn over another hides the one under it.
//!
//! An invitation the person answered Maybe is filled at half Soft's tint in both styles, with the window's text, and
//! says "?" before its time.
//!
//! An event with a change on its way to Proton (`EventOccurrence::sending`), and a change the card holds shown on the
//! grid, are outlined dashed in its colour (in Vivid, in its text's colour, which reads on the fill in light and
//! dark), over whatever else marks it.
//!
//! A change of the choice, or of the style (light or dark), rewrites every colour's styles, so every window shows it at
//! once.

use std::cell::RefCell;
use std::collections::HashMap;

use cera_core::colours::{self, Fill};
use cera_core::preferences::Colours;

thread_local! {
    /// Each colour's provider, by its six digits.
    static MADE: RefCell<HashMap<String, gtk::CssProvider>> = RefCell::new(HashMap::new());
    /// Whether the style's change (light or dark) is followed yet.
    static FOLLOWING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Whether the window is drawn in the dark style now.
fn dark() -> bool {
    adw::StyleManager::default().is_dark()
}

/// `#rrggbb` as six lowercase digits, or Proton's default blue for anything else.
fn digits(colour: &str) -> String {
    colours::hex(colours::parse(colour).unwrap_or(colours::DEFAULT)).trim_start_matches('#').to_owned()
}

/// The styles of the class named `name` for the colour `hex` (six digits), drawn `how`, in the dark style when `dark`.
fn css(name: &str, hex: &str, how: Colours, dark: bool) -> String {
    // Vivid's fill: Proton's colour in the light style, lifted to 3:1 on the window in the dark one.
    let fill = Fill::styled(hex, dark);
    // A label's name on its chip is text: its colour moved toward the window's text until it has 4.5:1 on the chip.
    let chip_text = colours::hex(colours::chip_text(colours::parse(hex).unwrap_or(colours::DEFAULT), dark));
    // Soft's colour: Proton's own in the light style, lifted in the dark one (the edge and every fill are made of it).
    let soft = colours::Soft::of(hex, dark);
    let lifted = colours::hex(soft.edge);
    // The tick on the check's fill: white or black, whichever reads on it.
    let check_text = Fill::of(&lifted).text.css();
    let (text, edge, hover, light) = (fill.text.css(), colours::hex(fill.edge), colours::hex(fill.hover), colours::hex(fill.fill));
    // Every mark that is a graphic is drawn in that colour (WCAG 1.4.11, 3:1 on the window): the hatching, an
    // invitation's outline, the dashes of a change on its way, the sidebar's check.
    let hatch = format!(
        "repeating-linear-gradient(135deg, alpha({lifted}, {h}) 0px, alpha({lifted}, {h}) 3px, transparent 3px, transparent 7px)",
        h = colours::HATCH
    );
    let ground = |part: f64| format!("mix(@window_bg_color, {lifted}, {part})");
    // An event that has ended: the same in both styles, a quieter fill with the colour's edge and the window's text
    // (an invitation keeps its hatching, a declined event its outline).
    let past = format!(
        ".{name}.cera-event.past:not(.invited):not(.declined) {{ background-color: {fill};
           color: @window_fg_color; border-left: 3px solid {lifted}; }}
         .{name}.cera-event.past:not(.invited):not(.declined):hover {{ background-color: {hover}; }}",
        fill = ground(soft.past_fill),
        hover = ground(soft.past_hover)
    );
    // Maybe (`cera_calendar::invitee::MAYBE_FILL`): Soft's tint at half its strength in both styles, the window's text
    // and the colour's edge, with "?" before its time in the words, so it is never told by colour alone.
    let maybe = format!(
        ".{name}.cera-event.maybe:not(.past):not(.dotted) {{ background-color: {fill}; color: @window_fg_color; border-left: 3px solid {lifted}; }}
         .{name}.cera-event.maybe:not(.past):not(.dotted):hover {{ background-color: {hover}; }}",
        fill = ground(soft.fill * cera_calendar::invitee::MAYBE_FILL),
        hover = ground(soft.hover * cera_calendar::invitee::MAYBE_FILL)
    );
    let events = match how {
        Colours::Soft => format!(
            ".{name}.cera-event {{ background-color: {fill}; border-left: 3px solid {lifted}; }}
             .{name}.cera-event:hover {{ background-color: {hover}; }}
             {past}
             .{name}.cera-event.invited {{ background-color: @window_bg_color; border: 1px solid {lifted}; border-left-width: 3px;
               background-image: {hatch}; }}
             .{name}.cera-event.sending, .{name}.cera-ghost.held {{ border: 2px dashed {lifted}; border-left: 3px dashed {lifted}; }}
             {ghost}
             .{name}.cera-chip {{ color: {chip_text}; }}",
            fill = ground(soft.fill),
            hover = ground(soft.hover),
            ghost = opaque_ghost(name, &ground(soft.fill))
        ),
        Colours::Vivid => format!(
            ".{name}.cera-event {{ background-color: {light}; color: {text}; border-left: 3px solid {edge}; }}
             .{name}.cera-event:hover {{ background-color: {hover}; }}
             .{name}.cera-event .cera-event-time {{ opacity: 1; }}
             {past}
             .{name}.cera-event.past .cera-event-time {{ opacity: 0.8; }}
             .{name}.cera-event.invited, .{name}.cera-event.declined {{ background-color: @window_bg_color; color: @window_fg_color;
               border: 2px solid {light}; border-left-width: 4px; }}
             .{name}.cera-event.invited {{ background-image: {hatch}; }}
             .{name}.cera-event.declined {{ opacity: 1; border-width: 1px; border-left-width: 4px; }}
             .{name}.cera-event.invited:hover, .{name}.cera-event.declined:hover {{ background-color: mix(@window_bg_color, {light}, 0.14); }}
             .{name}.cera-event.sending, .{name}.cera-ghost.held {{ border: 2px dashed {text}; border-left: 4px dashed {edge}; }}
             .{name}.cera-chip {{ background-color: {light}; color: {text}; }}"
        ),
    };
    // A timed event in Month is a dot row, no fill, in both styles (the calendar review's finding 5): the calendar's dot
    // (the lifted colour in the dark), a ring once the event is over, a hatched ring while an invitation is not
    // answered; the words are the window's and never faded.
    let dotted = format!(
        ".{name}.cera-event.dotted, .{name}.cera-event.dotted.invited, .{name}.cera-event.dotted.declined {{ background: none; color: @window_fg_color;
           border: none; border-radius: 4px; }}
         .{name}.cera-event.dotted:hover, .{name}.cera-event.dotted.invited:hover, .{name}.cera-event.dotted.declined:hover {{ background: alpha(currentColor, 0.08); }}
         .{name}.cera-event.dotted .cera-row-dot {{ background-color: {lifted}; }}
         .{name}.cera-event.dotted.ended .cera-row-dot {{ background: none; border: 2px solid {lifted}; min-width: 4px; min-height: 4px; }}
         .{name}.cera-event.dotted.invited .cera-row-dot {{ background-color: @window_bg_color; background-image: {hatch};
           border: 2px solid {lifted}; min-width: 4px; min-height: 4px; }}
         .{name}.cera-event.dotted.sending {{ border: 1px dashed {lifted}; }}"
    );
    format!(
        "{events}
         {maybe}
         {dotted}
         .{name}.cera-dot {{ background-color: {lifted}; }}
         .{name}.cera-glyph {{ color: {lifted}; }}
         checkbutton.{name} check {{ border-color: {lifted}; }}
         checkbutton.{name} check:checked {{ background-color: {lifted}; color: {check_text}; }}"
    )
}

/// A ghost (a drag's, a new event's placeholder, a held change's) in Soft: the tint laid on the window's ground, so it
/// is opaque and its words never mix with those of the events it covers (the calendar review's finding 11). Vivid's
/// fill is the colour itself, opaque already.
fn opaque_ghost(name: &str, fill: &str) -> String {
    format!(".{name}.cera-ghost {{ background-color: {fill}; }}")
}

/// The class for `colour`, its styles made the first time (in the choice kept).
pub fn class(colour: &str) -> String {
    follow_the_style();
    let hex = digits(colour);
    let name = format!("cera-cal-{hex}");
    MADE.with(|made| {
        if !made.borrow().contains_key(&hex) {
            let provider = gtk::CssProvider::new();
            provider.load_from_string(&css(&name, &hex, crate::settings::get().colours, dark()));
            if let Some(display) = gtk::gdk::Display::default() {
                gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
            }
            made.borrow_mut().insert(hex, provider);
        }
    });
    name
}

/// The choice of Colours changed: every colour's styles are written again, and every window shows it at once.
pub fn colours_changed(how: Colours) {
    MADE.with(|made| {
        for (hex, provider) in made.borrow().iter() {
            provider.load_from_string(&css(&format!("cera-cal-{hex}"), hex, how, dark()));
        }
    });
}

/// The style changed between light and dark (Preferences, or the desktop's): the styles are made again, once, since
/// dark Soft's colours are not light Soft's. Followed from the first class made.
fn follow_the_style() {
    if FOLLOWING.with(|following| following.replace(true)) {
        return;
    }
    adw::StyleManager::default().connect_dark_notify(|_| colours_changed(crate::settings::get().colours));
}

/// The Calendar window's styles beyond the colours'.
pub const STYLE: &str = "
popover.menu button.external-item { font-weight: normal; min-height: 30px; padding: 0 12px; border-radius: 6px; }
.cera-event { border-radius: 6px; padding: 1px 4px; min-height: 0; min-width: 0; font-weight: normal; }
.cera-event-title { font-size: 0.9em; font-weight: 600; }
/* A timed event in Month: a dot row, one line, no fill (its colours are in each calendar's styles). */
.cera-event.dotted { padding: 0 4px; }
.cera-event.dotted .cera-event-title { font-size: 0.85em; }
.cera-row-dot { min-width: 8px; min-height: 8px; border-radius: 999px; }
/* A popover hangs off its event (or the placeholder's ghost) and takes its styles: its text is the window's size. */
.cera-event > popover { font-size: initial; }
.cera-event .cera-event-time { font-size: 0.8em; font-weight: normal; opacity: 0.8; }
/* The event selected (the focus is in it, or in its popover) is outlined in the accent, outside its edge. */
.cera-event:focus, .cera-event:focus-within { outline: 2px solid @accent_color; outline-offset: 1px; }
/* The event an open card is for, outlined so while the focus is in the card, wherever the grid has drawn it. */
.cera-event.carded { outline: 2px solid @accent_color; outline-offset: 1px; }
/* An event drawn over an earlier one is set off from it by an edge of the ground's colour. */
.cera-event.over { box-shadow: 0 0 0 1px @window_bg_color; }
.cera-event.cancelled label.cera-event-title { text-decoration: line-through; }
.cera-event.declined { opacity: 0.5; }
.cera-event.declined label.cera-event-title { text-decoration: line-through; }
.cera-more { padding: 0 4px; min-height: 0; font-size: 0.85em; font-weight: normal; }
.cera-day-number { padding: 0 6px; min-height: 0; min-width: 0; font-size: 1.05em; font-weight: 600; }
.cera-day-number.dimmed { font-weight: normal; }
.cera-day-number.today { background-color: @accent_bg_color; color: @accent_fg_color; border-radius: 999px; }
/* A day's head: the weekday small and dim, its number large (the number is what is scanned). */
.cera-day-head { padding: 0; min-height: 0; }
.cera-day-head .cera-day-name { font-size: 0.85em; opacity: 0.7; }
.cera-day-head .cera-day-figure { font-size: 1.5em; font-weight: 600; padding: 1px 9px; border-radius: 999px; }
.cera-day-head.today .cera-day-name { color: @accent_color; opacity: 1; font-weight: 600; }
.cera-day-head.today .cera-day-figure { background-color: @accent_bg_color; color: @accent_fg_color; }
.cera-mini-day { padding: 0; min-width: 30px; min-height: 30px; font-weight: normal; border-radius: 999px; }
.cera-mini-day.other { opacity: 0.45; }
.cera-mini-day.today { color: @accent_color; font-weight: bold; }
.cera-mini-day.selected { background-color: alpha(@accent_bg_color, 0.2); }
.cera-mini-dot { min-width: 4px; min-height: 4px; border-radius: 999px; background-color: currentColor; opacity: 0.6; }
.cera-mini-dot.idle { opacity: 0; }
.cera-year-day { padding: 0; min-width: 26px; min-height: 26px; font-weight: normal; font-size: 0.85em; border-radius: 6px; }
.cera-year-day.heat-1 { background-color: alpha(@accent_bg_color, 0.15); }
.cera-year-day.heat-2 { background-color: alpha(@accent_bg_color, 0.32); }
.cera-year-day.heat-3 { background-color: alpha(@accent_bg_color, 0.55); }
.cera-year-day.today { background-color: @accent_bg_color; color: @accent_fg_color; font-weight: bold; }
.cera-search-section { padding: 18px 12px 0 12px; }
.cera-year flowboxchild { padding: 0; background: none; }
.cera-year flowboxchild:hover, .cera-year flowboxchild:focus { background: none; }
.cera-year-month { padding: 2px 6px; }
.cera-year-month.today { color: @accent_color; }
.cera-dot { min-width: 10px; min-height: 10px; border-radius: 999px; }
.cera-agenda-day { font-weight: bold; padding: 12px 12px 4px 12px; }
.cera-agenda-day.today { color: @accent_color; }
.cera-agenda-day.past { opacity: 0.7; }
/* The folded earlier days of the month, one row above today. */
button.cera-agenda-earlier { margin: 8px 0 0 0; font-weight: normal; opacity: 0.8; }
.cera-event.cera-dragging { opacity: 0.4; }
/* What is dragged leaves its place as a faint shape, so the ghost's words over it read clean. */
.cera-event.cera-dragging label { opacity: 0; }
row.cera-drop-target { background-color: alpha(@accent_bg_color, 0.25); box-shadow: inset 0 0 0 2px @accent_color; }
row.cera-drop-refused { box-shadow: inset 0 0 0 2px @error_color; }
.cera-ghost { padding: 2px 6px; box-shadow: 0 2px 6px alpha(black, 0.25); font-size: 0.9em; }
/* A change the card holds, shown where it puts the event: no shadow, as it is not being dragged. */
.cera-ghost.held { box-shadow: none; }
.cera-week-number { font-size: 0.75em; padding-top: 2px; }
.cera-popover-title { font-size: 1.25em; font-weight: bold; }
button.cera-person { font-weight: normal; min-height: 24px; padding: 2px 6px; margin-left: -6px; }
.cera-time-entry { min-width: 0; }
entry.cera-new-title { min-height: 36px; }
/* The new event's card: a line filled from the sentence says so, its × taking the reading back; what the event
   overlaps, under When. */
button.cera-from-words { min-height: 22px; padding: 0 6px; font-weight: normal; font-size: 0.8em; color: @accent_color; }
.cera-clash { font-size: 0.9em; }
.cera-notes { background-color: alpha(currentColor, 0.1); border-radius: 6px; }
.cera-notes:focus-within { outline: 2px solid alpha(@accent_color, 0.5); outline-offset: -2px; }
.cera-notes textview, .cera-notes textview text { background: none; }
.cera-hint { opacity: 0.5; }
/* The event line (DESIGN.md, the event line): a navigation sidebar rows, padded for two lines of text. */
.cera-lines { background: none; padding: 0; }
.cera-lines > row.cera-line { padding: 7px 8px; margin: 0 0 1px 0; min-height: 22px; border-radius: 8px; }
.cera-lines > row.cera-line-heading { padding-top: 6px; padding-bottom: 8px; }
.cera-lines > row.cera-line-control { padding-top: 0; padding-bottom: 8px; }
.cera-lines > row.cera-line-control:hover { background: none; }
.cera-lines > row.editing, .cera-lines > row.editing:hover { background-color: alpha(@accent_bg_color, 0.07); box-shadow: inset 0 0 0 1px alpha(@accent_color, 0.35); }
.cera-line-pencil { opacity: 0; transition: opacity 150ms; }
.cera-lines > row.activatable:hover .cera-line-pencil { opacity: 0.55; }
.cera-lines > row.editing .cera-line-pencil { opacity: 0; }
";

#[cfg(test)]
mod tests {
    use super::*;

    /// Soft is the tint with the strong edge and the label's colour as text; no fill of the colour itself.
    #[test]
    fn soft_is_a_tint_with_an_edge() {
        let css = css("cera-cal-273eb2", "273eb2", Colours::Soft, false);
        assert!(css.contains("background-color: mix(@window_bg_color, #273eb2, 0.22)") && css.contains("border-left: 3px solid #273eb2"), "{css}");
        assert!(css.contains(".cera-cal-273eb2.cera-chip { color: #273eb2; }"), "{css}");
    }

    /// Vivid fills with the colour and sets the text white on a dark colour and black on a light one, the chip too;
    /// the invitation keeps its hatching and a declined event is outlined, never faded.
    #[test]
    fn vivid_fills_with_the_colour_and_picks_the_text() {
        let dark = css("cera-cal-273eb2", "273eb2", Colours::Vivid, false);
        assert!(dark.contains(".cera-cal-273eb2.cera-event { background-color: #273eb2; color: white;"), "{dark}");
        assert!(dark.contains(".cera-cal-273eb2.cera-chip { background-color: #273eb2; color: white; }"), "{dark}");
        let light = css("cera-cal-f78400", "f78400", Colours::Vivid, false);
        assert!(light.contains(".cera-cal-f78400.cera-event { background-color: #f78400; color: black;"), "{light}");
        assert!(dark.contains("repeating-linear-gradient"), "the invitation is hatched in Vivid too");
        assert!(dark.contains("cera-event.declined") && dark.contains("opacity: 1"), "a declined event is outlined, not faded: {dark}");
        assert!(dark.contains(".cera-event-time { opacity: 1; }"), "the time is never faded under the fill");
    }

    /// The tile's title is semibold over a lighter, smaller time, the day's number is the large part of a head, and the
    /// event the focus is in (or its popover) is outlined in the accent, outside its edge.
    #[test]
    fn a_tile_leads_with_its_title_and_the_selected_one_is_outlined() {
        let rule = |selector: &str| {
            let at = STYLE.find(selector).unwrap_or_else(|| panic!("{selector} has no rule"));
            STYLE[at..].split_once('}').expect("a rule").0.to_owned()
        };
        assert!(rule(".cera-event-title {").contains("font-weight: 600"));
        let time = rule(".cera-event .cera-event-time {");
        assert!(time.contains("font-weight: normal") && time.contains("font-size: 0.8em"), "{time}");
        assert!(rule(".cera-event:focus, .cera-event:focus-within {").contains("outline: 2px solid @accent_color"));
        let (name, figure) = (rule(".cera-day-head .cera-day-name {"), rule(".cera-day-head .cera-day-figure {"));
        assert!(name.contains("0.85em") && figure.contains("1.5em") && figure.contains("font-weight: 600"), "{name} {figure}");
        assert!(rule(".cera-day-head.today .cera-day-figure {").contains("@accent_bg_color"));
        assert!(rule(".cera-event.cera-dragging label {").contains("opacity: 0"), "what is dragged leaves no words under its ghost");
    }

    /// An event that has ended is drawn quieter by its fill alone, in both styles, never by fading its words; an
    /// invitation and a declined event keep their own look. Soft's fill is opaque, so an event over another hides it.
    #[test]
    fn the_past_is_a_paler_fill_and_never_faded_words() {
        for how in [Colours::Soft, Colours::Vivid] {
            let css = css("cera-cal-273eb2", "273eb2", how, false);
            let at = css.find(".cera-cal-273eb2.cera-event.past:not(.invited):not(.declined) {").expect("a past rule");
            let rule = css[at..].split_once('}').expect("a rule").0;
            assert!(rule.contains("mix(@window_bg_color, #273eb2, 0.1)") && rule.contains("color: @window_fg_color"), "{rule}");
            assert!(!rule.contains("opacity"), "{rule}");
            assert!(!css.contains("background-color: transparent"), "nothing drawn over another shows it through: {css}");
        }
        assert!(STYLE.contains(".cera-event.over {"), "an event over another has an edge of the ground's colour");
    }

    /// A ghost is opaque in Soft, the tint on the window's ground, so its words never mix with the events under it; the
    /// dashed "not yet at Proton" outline is 2 points in both styles.
    #[test]
    fn a_ghost_is_opaque_and_the_dashed_outline_is_two_points() {
        let soft = css("cera-cal-273eb2", "273eb2", Colours::Soft, false);
        assert!(soft.contains(".cera-cal-273eb2.cera-ghost { background-color: mix(@window_bg_color, #273eb2, 0.22); }"), "{soft}");
        assert!(soft.contains("border: 2px dashed #273eb2"), "{soft}");
        let vivid = css("cera-cal-273eb2", "273eb2", Colours::Vivid, false);
        assert!(vivid.contains("border: 2px dashed white"), "{vivid}");
    }

    /// In the dark style Soft's edge, fill, hover, past fill and ghost are made of the lifted colour (Proton's blue
    /// #273eb2 as #5265c1) at 32%, 37% and 10%, and Vivid's past takes the lifted edge too; the light style is as it was.
    #[test]
    fn dark_soft_is_made_of_the_lifted_colour() {
        let soft = css("cera-cal-273eb2", "273eb2", Colours::Soft, true);
        assert!(soft.contains(".cera-cal-273eb2.cera-event { background-color: mix(@window_bg_color, #5265c1, 0.32); border-left: 3px solid #5265c1; }"), "{soft}");
        assert!(soft.contains(".cera-cal-273eb2.cera-event:hover { background-color: mix(@window_bg_color, #5265c1, 0.37); }"), "{soft}");
        assert!(soft.contains(".cera-cal-273eb2.cera-ghost { background-color: mix(@window_bg_color, #5265c1, 0.32); }"), "{soft}");
        let past = |css: &str| {
            let at = css.find(".cera-cal-273eb2.cera-event.past:not(.invited):not(.declined) {").expect("a past rule");
            css[at..].split_once('}').expect("a rule").0.to_owned()
        };
        assert!(past(&soft).contains("mix(@window_bg_color, #5265c1, 0.1)") && past(&soft).contains("border-left: 3px solid #5265c1"), "{soft}");
        let vivid = css("cera-cal-273eb2", "273eb2", Colours::Vivid, true);
        assert!(past(&vivid).contains("mix(@window_bg_color, #5265c1, 0.1)"), "{vivid}");
        assert!(vivid.contains(".cera-cal-273eb2.cera-event { background-color: #5265c1; color: white;"), "Vivid's fill is the lifted colour in the dark, 3:1 on the window: {vivid}");
        assert!(vivid.contains(".cera-cal-273eb2.cera-chip { background-color: #5265c1; color: white; }"), "{vivid}");
        assert!(vivid.contains("border: 2px solid #5265c1") && !vivid.contains("#273eb2"), "an invitation's outline is a graphic too: {vivid}");
        assert!(soft.contains(".cera-cal-273eb2.cera-glyph { color: #5265c1; }"), "a dot or swatch drawn as a glyph is lifted: {soft}");
        let named = colours::hex(colours::chip_text([0x27, 0x3e, 0xb2], true));
        assert!(named != "#273eb2" && soft.contains(&format!(".cera-cal-273eb2.cera-chip {{ color: {named}; }}")), "a label's name in the dark is text, moved toward white for 4.5:1: {soft}");
        assert!(soft.contains(".cera-cal-273eb2.cera-dot { background-color: #5265c1; }"), "a list's dot is a graphic and is lifted too: {soft}");
        assert!(
            soft.contains("checkbutton.cera-cal-273eb2 check:checked { background-color: #5265c1; color: white; }") && soft.contains("check { border-color: #5265c1; }"),
            "the sidebar's check is a graphic and is lifted in the dark too (the events flow review, D18): {soft}"
        );
        assert!(
            soft.contains("border: 1px solid #5265c1; border-left-width: 3px") && soft.contains("2px dashed #5265c1") && soft.contains("alpha(#5265c1, 0.3)"),
            "an invitation's outline and hatching and a change's dashes are lifted: {soft}"
        );
        let light = css("cera-cal-273eb2", "273eb2", Colours::Soft, false);
        assert!(!light.contains("5265c1"), "{light}");
        assert!(light.contains(".cera-cal-273eb2.cera-dot { background-color: #273eb2; }"), "{light}");
        assert!(light.contains(".cera-cal-273eb2.cera-glyph { color: #273eb2; }") && light.contains(".cera-cal-273eb2.cera-chip { color: #273eb2; }"), "{light}");
        let vivid_light = css("cera-cal-273eb2", "273eb2", Colours::Vivid, false);
        assert!(vivid_light.contains(".cera-cal-273eb2.cera-event { background-color: #273eb2; color: white;"), "the light style keeps Proton's colour: {vivid_light}");
        assert!(light.contains("checkbutton.cera-cal-273eb2 check:checked { background-color: #273eb2; color: white; }"), "the light style keeps the colour itself: {light}");
    }

    /// Anything that is not `#rrggbb` is Proton's default blue.
    #[test]
    fn a_bad_colour_takes_protons_blue() {
        assert_eq!(digits("blue"), "273eb2");
        assert_eq!(digits("#A1B2C3"), "a1b2c3");
    }
}
