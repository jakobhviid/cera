//! The time grid's zoom (DESIGN.md, "Calendar", "Zoom of the hours"): how many hours of the day Day and Week show at
//! once, the steps between the choices, and the sums a window needs to resize the grid and keep the hour under the
//! pointer where it is. No platform code: both apps read these.

/// The hours in view the person can choose, fewest last. 24 is the whole day.
pub const HOURS_STEPS: &[i32] = &[24, 20, 16, 12, 10, 8, 6, 5, 4];
pub const MAX_HOURS: i32 = 24;
pub const MIN_HOURS: i32 = 4;
/// How many hours Day and Week show at first: the working day and a little beyond, with a 15 or 30 minute event tall
/// enough to read.
pub const DEFAULT_HOURS: i32 = 12;
/// No hour is drawn shorter than this many logical pixels, so a window too small for the day scrolls.
pub const MIN_HOUR_HEIGHT: f64 = 20.0;
/// An event in the grid is never drawn shorter than this many logical pixels, so its title is one readable line.
pub const MIN_EVENT_HEIGHT: i32 = 20;
/// An event shorter than this shows its title alone on one line; taller, the title and its time on two.
pub const TWO_LINES_HEIGHT: f64 = 36.0;
/// How far a touchpad pinch must scale before it counts as one step.
pub const PINCH_STEP: f64 = 1.25;

/// The step nearest `hours`, for a value read from a file or a step list that changed.
pub fn snap(hours: i32) -> i32 {
    HOURS_STEPS.iter().copied().min_by_key(|step| (step - hours).abs()).unwrap_or(DEFAULT_HOURS)
}

/// One step fewer hours (a closer look), from `current`; the fewest stays.
pub fn zoom_in(current: i32) -> i32 {
    let current = current.clamp(MIN_HOURS, MAX_HOURS);
    HOURS_STEPS.iter().copied().find(|step| *step < current).unwrap_or(MIN_HOURS)
}

/// One step more hours (the day seen from further), from `current`; the whole day stays.
pub fn zoom_out(current: i32) -> i32 {
    let current = current.clamp(MIN_HOURS, MAX_HOURS);
    HOURS_STEPS.iter().copied().rev().find(|step| *step > current).unwrap_or(MAX_HOURS)
}

/// What a pinch of `scale` (the gesture's scale since it began, 1.0 at rest) does from `current`: the next step when it
/// has passed [`PINCH_STEP`] either way, and the scale that is left to count from (1.0 after a step), so one long
/// pinch can take several steps.
pub fn pinched(current: i32, scale: f64) -> (i32, f64) {
    if scale >= PINCH_STEP {
        (zoom_in(current), 1.0)
    } else if scale <= 1.0 / PINCH_STEP {
        (zoom_out(current), 1.0)
    } else {
        (current, scale)
    }
}

/// The height the grid's 24 hours need when `hours` of them fill a viewport `viewport` tall: never less than the
/// viewport (the day ends at the foot, with no blank band), and never an hour below [`MIN_HOUR_HEIGHT`].
pub fn grid_height(viewport: f64, hours: i32) -> i32 {
    let hours = f64::from(hours.clamp(MIN_HOURS, MAX_HOURS));
    let wanted = (viewport * 24.0 / hours).max(24.0 * MIN_HOUR_HEIGHT).max(viewport);
    wanted.round() as i32
}

/// The scroll value that keeps the point of the day under `anchor` (pixels from the viewport's top) where it is when
/// the grid's height goes from `old` to `new`, `value` being the scroll now and `page` the viewport's height. Clamped
/// to what the new grid can scroll.
pub fn anchored_scroll(old: f64, new: f64, value: f64, anchor: f64, page: f64) -> f64 {
    if old <= 0.0 {
        return value.max(0.0);
    }
    let fraction = (value + anchor) / old;
    (fraction * new - anchor).clamp(0.0, (new - page).max(0.0))
}

/// The scroll when the grid's height goes from `old` to `new` with no anchor given (the window was made taller or
/// shorter, or its first size came): the hour at the top of the view stays at the top, and a view scrolled to the foot
/// of the day stays at the foot.
pub fn resized_scroll(old: f64, new: f64, value: f64, page: f64) -> f64 {
    if old > 0.0 && value + page >= old - 1.0 {
        return (new - page).max(0.0);
    }
    anchored_scroll(old, new, value, 0.0, page)
}

/// The hour (a fraction of the day, 0 to 24) at `y` pixels down a grid `height` tall.
pub fn hour_at(y: f64, height: f64) -> f64 {
    if height <= 0.0 { 0.0 } else { (y / height * 24.0).clamp(0.0, 24.0) }
}

/// The height an event of `minutes` is drawn at when an hour is `hour_height` tall: its length less the gap that sets it
/// off from its neighbours, but never less than [`MIN_EVENT_HEIGHT`].
pub fn event_height(minutes: i64, hour_height: f64) -> i32 {
    let length = minutes as f64 / 60.0 * hour_height;
    ((length as i32) - 2).max(MIN_EVENT_HEIGHT)
}

/// Whether an event of `minutes` shows only its title (on one line) when an hour is `hour_height` tall.
pub fn one_line(minutes: i64, hour_height: f64) -> bool {
    minutes as f64 / 60.0 * hour_height < TWO_LINES_HEIGHT
}

/// The title Go To and the menu give a zoom to `hours`, so a row says what Enter does.
pub fn hours_words(hours: i32) -> String {
    if hours >= MAX_HOURS { "the Whole Day".to_owned() } else { format!("{hours} Hours") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_steps_run_from_the_whole_day_to_four_hours() {
        assert_eq!(HOURS_STEPS.first(), Some(&MAX_HOURS));
        assert_eq!(HOURS_STEPS.last(), Some(&MIN_HOURS));
        assert!(HOURS_STEPS.windows(2).all(|pair| pair[0] > pair[1]), "strictly fewer hours");
        assert!(HOURS_STEPS.contains(&DEFAULT_HOURS));
    }

    #[test]
    fn zooming_steps_both_ways_and_stops_at_the_ends() {
        for pair in HOURS_STEPS.windows(2) {
            assert_eq!(zoom_in(pair[0]), pair[1]);
            assert_eq!(zoom_out(pair[1]), pair[0]);
        }
        assert_eq!(zoom_in(MIN_HOURS), MIN_HOURS);
        assert_eq!(zoom_out(MAX_HOURS), MAX_HOURS);
        assert_eq!(zoom_in(DEFAULT_HOURS), 10);
        assert_eq!(zoom_out(DEFAULT_HOURS), 16);
        assert_eq!(zoom_in(11), 10, "a value between steps goes to the next fewer");
        assert_eq!(zoom_out(11), 12);
        assert_eq!(zoom_in(100), 20);
        assert_eq!(zoom_out(-3), 5);
    }

    #[test]
    fn a_stray_value_snaps_to_a_step() {
        assert_eq!(snap(12), 12);
        assert_eq!(snap(0), 4);
        assert_eq!(snap(99), 24);
        assert_eq!(snap(11), 12, "the nearer step, the one with more hours at a tie");
        assert!(HOURS_STEPS.contains(&snap(7)));
    }

    #[test]
    fn a_pinch_takes_a_step_once_it_has_gone_far_enough() {
        assert_eq!(pinched(12, 1.1), (12, 1.1));
        assert_eq!(pinched(12, 0.9), (12, 0.9));
        assert_eq!(pinched(12, 1.3), (10, 1.0));
        assert_eq!(pinched(12, 0.7), (16, 1.0));
        assert_eq!(pinched(4, 2.0), (4, 1.0));
        assert_eq!(pinched(24, 0.5), (24, 1.0));
    }

    #[test]
    fn the_day_always_ends_at_the_foot_of_the_view() {
        for viewport in [300.0, 480.0, 700.0, 1300.0, 2000.0] {
            for hours in HOURS_STEPS {
                let height = f64::from(grid_height(viewport, *hours));
                assert!(height >= viewport, "{viewport} {hours}: no blank band under the day");
                if *hours == MAX_HOURS && viewport >= 24.0 * MIN_HOUR_HEIGHT {
                    assert!((height - viewport).abs() <= 1.0, "{viewport}: the whole day fills the view exactly");
                }
                assert!(height >= (24.0 * MIN_HOUR_HEIGHT) as i32 as f64, "no hour shorter than the least");
            }
        }
        assert_eq!(grid_height(600.0, 12), 1200);
        assert_eq!(grid_height(600.0, 4), 3600);
        assert_eq!(grid_height(240.0, 24), 480, "a small window scrolls the whole day");
    }

    #[test]
    fn the_view_holds_the_asked_number_of_hours() {
        for hours in HOURS_STEPS {
            let viewport = 960.0;
            let hour = f64::from(grid_height(viewport, *hours)) / 24.0;
            assert!((viewport / hour - f64::from(*hours)).abs() < 0.01, "{hours} hours in {viewport}px");
        }
    }

    #[test]
    fn the_hour_under_the_anchor_stays_under_it() {
        // 12 hours in 600px (1200 tall) scrolled to 08:00 (400px), zoomed to 6 hours (2400 tall), the pointer 150px down.
        let before = hour_at(400.0 + 150.0, 1200.0);
        let value = anchored_scroll(1200.0, 2400.0, 400.0, 150.0, 600.0);
        let after = hour_at(value + 150.0, 2400.0);
        assert!((before - after).abs() < 1e-9, "{before} {after}");
        // The other way: zoomed out, where the grid can scroll less.
        let back = anchored_scroll(2400.0, 1200.0, value, 150.0, 600.0);
        assert!((back - 400.0).abs() < 1e-9, "{back}");
    }

    #[test]
    fn a_scroll_is_clamped_to_the_day() {
        assert_eq!(anchored_scroll(1200.0, 2400.0, 600.0, 0.0, 600.0), 1200.0, "the foot of the day stays at the foot");
        assert_eq!(anchored_scroll(1200.0, 2400.0, 0.0, 0.0, 600.0), 0.0);
        assert_eq!(anchored_scroll(2400.0, 600.0, 1800.0, 300.0, 600.0), 0.0, "the day fits: nothing to scroll");
        assert_eq!(anchored_scroll(0.0, 600.0, 50.0, 0.0, 600.0), 50.0, "no grid before: the value stays");
        assert_eq!(anchored_scroll(1200.0, 1200.0, 300.0, 100.0, 600.0), 300.0, "no change in height");
    }

    #[test]
    fn a_resize_keeps_the_hour_at_the_top_and_the_foot_at_the_foot() {
        let value = resized_scroll(1200.0, 1500.0, 400.0, 600.0);
        assert!((hour_at(value, 1500.0) - hour_at(400.0, 1200.0)).abs() < 1e-9);
        assert_eq!(resized_scroll(1200.0, 1218.0, 600.0, 609.0), 609.0, "a grid at its foot stays there");
        assert_eq!(resized_scroll(1200.0, 1500.0, 599.5, 600.0), 900.0, "within a pixel of the foot counts");
        assert_eq!(resized_scroll(0.0, 1200.0, 0.0, 600.0), 0.0);
        assert_eq!(resized_scroll(1200.0, 480.0, 300.0, 600.0), 0.0, "the day fits: nothing to scroll");
    }

    #[test]
    fn a_short_event_keeps_a_line_for_its_title_at_every_zoom() {
        for viewport in [400.0, 700.0, 1300.0] {
            for hours in HOURS_STEPS {
                let hour = f64::from(grid_height(viewport, *hours)) / 24.0;
                for minutes in [5, 15, 30, 45, 60, 90] {
                    assert!(event_height(minutes, hour) >= MIN_EVENT_HEIGHT, "{minutes} min, {hours} hours in {viewport}");
                }
            }
        }
        assert_eq!(event_height(15, 48.0), MIN_EVENT_HEIGHT, "a quarter hour at 48px an hour is 12px less its gap");
        assert_eq!(event_height(60, 100.0), 98);
        assert!(one_line(15, 48.0) && one_line(30, 48.0), "a short event shows its title only");
        assert!(!one_line(60, 48.0), "an hour's event has its time on a second line");
        assert!(one_line(60, 25.0), "the whole day in a small window: an hour is a line");
        assert!(!one_line(30, 100.0), "zoomed in, a half hour has room for two lines");
    }

    #[test]
    fn titles_say_the_result() {
        assert_eq!(hours_words(8), "8 Hours");
        assert_eq!(hours_words(24), "the Whole Day");
    }
}
