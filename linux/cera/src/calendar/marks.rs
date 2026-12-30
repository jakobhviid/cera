//! The marks an event carries wherever it is listed (DESIGN.md, "Grid": the grid, Month, the agenda and the search's
//! list): a clock for one whose change made offline waits to be sent, an exclamation for one whose change made
//! offline Proton refused once it went, with Proton's reason. One with a change on its way to Proton is outlined
//! dashed (`style`, DESIGN.md, "Changes show at once") and says so to a screen reader. The event's card says each in words, the refused one with
//! Dismiss, which takes the mark off (the event stays as Proton keeps it). A refusal is told once in a toast as the
//! window hears of it; one for an event made offline has no event left to mark.

use adw::prelude::*;
use cera_core::calendar::{OfflineChange, RefusedChange};

use super::line::{Does, Icon, Line};
use super::{CalendarWindow, Item, edit};

/// The icon of a refused change.
const REFUSED_ICON: &str = "dialog-warning-symbolic";
/// The icon of a change waiting to be sent.
const WAITING_ICON: &str = "document-open-recent-symbolic";

/// The mark `item` carries, `size` pixels (the grid's small one) or the icon's own size: a refusal before a wait,
/// as the refusal is what the person needs to look at.
pub(super) fn mark(item: &Item, size: Option<i32>) -> Option<gtk::Image> {
    let (icon, tip) = if let Some(why) = &item.occurrence.refused {
        (REFUSED_ICON, format!("Proton refused the change made offline: {why}"))
    } else if item.occurrence.waiting {
        (WAITING_ICON, "Waiting to be sent".to_owned())
    } else {
        return None;
    };
    let image = gtk::Image::from_icon_name(icon);
    if let Some(size) = size {
        image.set_pixel_size(size);
    }
    if item.occurrence.refused.is_some() {
        image.add_css_class("warning");
    }
    image.set_tooltip_text(Some(&tip));
    Some(image)
}

/// What a screen reader adds for the mark, after the event's title, time and calendar.
pub(super) fn spoken(item: &Item) -> Option<&'static str> {
    if item.occurrence.refused.is_some() {
        Some("a change made offline was refused by Proton")
    } else if item.occurrence.waiting {
        Some("waiting to be sent")
    } else if item.occurrence.sending {
        Some("not yet at Proton")
    } else {
        None
    }
}

/// The card's line for the mark: the wait, or the refusal in Proton's words with Dismiss at its end.
pub(super) fn card_line(window: &CalendarWindow, item: &Item) -> Option<Line> {
    if let Some(why) = &item.occurrence.refused {
        let line = Line::new(Icon::Named(REFUSED_ICON, "Refused"), &format!("Proton refused the change made offline, so the event is as Proton keeps it: {why}"), None, Does::Reads);
        line.row().add_css_class("warning");
        let dismiss = gtk::Button::builder().label("Dismiss").css_classes(["flat"]).valign(gtk::Align::Center).build();
        dismiss.update_property(&[gtk::accessible::Property::Label("Dismiss the refusal")]);
        let (window, item) = (window.clone(), item.clone());
        dismiss.connect_clicked(move |button| {
            button.set_sensitive(false);
            if let Some(open) = edit::account(&window, &item.user_id) {
                let (calendar, event) = (item.occurrence.calendar_id.clone(), item.occurrence.event_id.clone());
                // The store's watch rings, and the window reads the event unmarked.
                crate::tasks::run(async move { open.dismiss_refusal(&calendar, &event).await }, |_| {});
            }
        });
        line.add_end(&dismiss);
        Some(line)
    } else if item.occurrence.waiting {
        Some(Line::new(Icon::Named(WAITING_ICON, "Waiting"), "Waiting to be sent: Cera sends the change once it is online", None, Does::Reads))
    } else if item.occurrence.sending {
        Some(Line::new(Icon::Named(WAITING_ICON, "Sending"), "Not yet at Proton: shown as it will be once Proton has it", None, Does::Reads))
    } else {
        None
    }
}

/// Tells each refusal Proton gave since the last ring, one toast each, read from the store only (Proton is asked
/// nothing): the store's watch rings as a refused change is put back.
pub(super) fn tell(window: &CalendarWindow) {
    let opens: Vec<_> = window.accounts().into_iter().map(|calendars| calendars.open).collect();
    let window = window.clone();
    crate::tasks::run(
        async move {
            let mut refused = Vec::new();
            for open in opens {
                refused.extend(open.refused_calendar_changes().await.unwrap_or_default());
            }
            refused
        },
        move |refused| {
            for refusal in &refused {
                window.toast(&refusal_words(refusal));
            }
        },
    );
}

/// What a toast says of a refusal heard: what was refused, in Proton's words, and that it was put back.
pub(super) fn refusal_words(refusal: &RefusedChange) -> String {
    let what = match refusal.kind {
        OfflineChange::Made => "an event made offline, so it was not made",
        OfflineChange::Changed => "a change made offline, so the event is as it was",
        OfflineChange::Deleted => "a deletion made offline, so the event is back",
    };
    format!("Proton refused {what}: {}", refusal.why)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_says_what_was_put_back() {
        let refusal = |kind| RefusedChange { calendar_id: "c".into(), event_id: "e".into(), kind, why: "The event does not exist".into() };
        assert_eq!(refusal_words(&refusal(OfflineChange::Made)), "Proton refused an event made offline, so it was not made: The event does not exist");
        assert!(refusal_words(&refusal(OfflineChange::Deleted)).contains("the event is back"));
    }
}
