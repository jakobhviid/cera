//! Calendars' colours as styles (DESIGN.md, principle 1: Proton's colours only as data): each colour a class of its
//! own, made once, for an event's light fill and strong edge, an unanswered invitation's hatching and outline, the
//! sidebar's check and the agenda's dot. The text stays the theme's, over a fill light enough in both styles, so its
//! contrast is the window's own; the check's mark is white or black, whichever reads on the colour.

use std::cell::RefCell;
use std::collections::HashSet;

thread_local! {
    static MADE: RefCell<HashSet<String>> = RefCell::new(HashSet::new());
}

/// `#rrggbb` as six lowercase digits, or Proton's default blue for anything else.
fn digits(colour: &str) -> String {
    let hex = colour.trim().trim_start_matches('#').to_ascii_lowercase();
    if hex.len() == 6 && hex.chars().all(|digit| digit.is_ascii_hexdigit()) { hex } else { "273eb2".to_owned() }
}

/// Whether black reads better than white on the colour (its relative luminance, WCAG's).
fn light(hex: &str) -> bool {
    let channel = |at: usize| {
        let value = f64::from(u8::from_str_radix(&hex[at..at + 2], 16).unwrap_or(0)) / 255.0;
        if value <= 0.039_28 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    let luminance = 0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4);
    // Contrast with white (1.05 / (L + 0.05)) against with black ((L + 0.05) / 0.05).
    (luminance + 0.05) / 0.05 > 1.05 / (luminance + 0.05)
}

/// The class for `colour`, its styles made the first time.
pub fn class(colour: &str) -> String {
    let hex = digits(colour);
    let name = format!("cera-cal-{hex}");
    let made = MADE.with(|made| !made.borrow_mut().insert(hex.clone()));
    if !made {
        let mark = if light(&hex) { "black" } else { "white" };
        let css = format!(
            ".{name}.cera-event {{ background-color: alpha(#{hex}, 0.22); border-left: 3px solid #{hex}; }}
             .{name}.cera-event:hover {{ background-color: alpha(#{hex}, 0.32); }}
             .{name}.cera-event.invited {{ background-color: transparent; border: 1px solid #{hex}; border-left-width: 3px;
               background-image: repeating-linear-gradient(135deg, alpha(#{hex}, 0.3) 0px, alpha(#{hex}, 0.3) 3px,
               transparent 3px, transparent 7px); }}
             .{name}.cera-dot {{ background-color: #{hex}; }}
             checkbutton.{name} check {{ border-color: #{hex}; }}
             checkbutton.{name} check:checked {{ background-color: #{hex}; color: {mark}; }}"
        );
        let provider = gtk::CssProvider::new();
        provider.load_from_string(&css);
        if let Some(display) = gtk::gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
    }
    name
}

/// The Calendar window's styles beyond the colours'.
pub const STYLE: &str = "
popover.menu button.external-item { font-weight: normal; min-height: 30px; padding: 0 12px; border-radius: 6px; }
.cera-event { border-radius: 6px; padding: 1px 4px; min-height: 0; min-width: 0; font-weight: normal; }
.cera-event-title { font-size: 0.9em; }
/* A popover hangs off its event (or the placeholder's ghost) and takes its styles: its text is the window's size. */
.cera-event > popover { font-size: initial; }
.cera-event .cera-event-time { font-size: 0.8em; opacity: 0.8; }
.cera-event.cancelled label.cera-event-title { text-decoration: line-through; }
.cera-event.declined { opacity: 0.5; }
.cera-event.declined label.cera-event-title { text-decoration: line-through; }
.cera-more { padding: 0 4px; min-height: 0; font-size: 0.85em; font-weight: normal; }
.cera-day-number { padding: 0 6px; min-height: 0; min-width: 0; font-weight: normal; }
.cera-day-number.today { background-color: @accent_bg_color; color: @accent_fg_color; border-radius: 999px; }
.cera-day-head { font-size: 0.9em; }
.cera-day-head.today { color: @accent_color; font-weight: bold; }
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
.cera-event.cera-dragging { opacity: 0.4; }
row.cera-drop-target { background-color: alpha(@accent_bg_color, 0.25); box-shadow: inset 0 0 0 2px @accent_color; }
row.cera-drop-refused { box-shadow: inset 0 0 0 2px @error_color; }
.cera-ghost { padding: 2px 6px; box-shadow: 0 2px 6px alpha(black, 0.25); font-size: 0.9em; }
.cera-week-number { font-size: 0.75em; padding-top: 2px; }
.cera-popover-title { font-size: 1.25em; font-weight: bold; }
button.cera-person { font-weight: normal; min-height: 24px; padding: 2px 6px; margin-left: -6px; }
.cera-time-entry { min-width: 0; }
entry.cera-new-title { min-height: 40px; font-size: 1.2em; font-weight: 600; }
.cera-notes { background-color: alpha(currentColor, 0.1); border-radius: 6px; }
.cera-notes:focus-within { outline: 2px solid alpha(@accent_color, 0.5); outline-offset: -2px; }
.cera-notes textview, .cera-notes textview text { background: none; }
.cera-hint { opacity: 0.5; }
button.cera-action { font-weight: normal; color: @accent_color; min-height: 24px; padding: 2px 6px; margin-left: -6px; }
";
