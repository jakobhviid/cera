//! The Invitations row's list (DESIGN.md, "Invitations"): the invitations waiting for the person's answer, from every
//! account and every calendar of their own, shown or not, as the core finds them (`OpenAccount::waiting_invitations`,
//! half a year ahead, from the store). Each row its title, time, organiser and calendar, with Accept, Maybe and
//! Decline and Show Invitation in Mail; answering one takes it off the list. Picking a row (a click, Return) shows the
//! event in the grid with its popover open.

use std::sync::Arc;

use adw::prelude::*;
use cera_calendar::view::event_of;
use cera_core::calendar::INVITATIONS_AHEAD_DAYS;
use jiff::ToSpan as _;

use super::answers::{self, ANSWERS};
use super::views::{first_day, title_of};
use super::{CalendarWindow, Item};
use crate::model::label;
use crate::tasks;

/// Reads the invitations waiting from each account's store and shows their count in the sidebar.
pub fn read(window: &CalendarWindow) {
    let accounts = window.accounts();
    let several = accounts.len() > 1;
    let zone = window.zone_of();
    // The core reads whole days from the store, so a look a minute later asks Proton nothing.
    let now = jiff::Timestamp::now().to_zoned(zone.clone());
    let Ok(until) = now.checked_add(INVITATIONS_AHEAD_DAYS.days()) else { return };
    let window = window.clone();
    tasks::run(
        async move {
            let mut items = Vec::new();
            for calendars in accounts {
                match calendars.open.waiting_invitations(&calendars.calendars, &now, &until).await {
                    Ok(found) => {
                        for occurrence in found {
                            let Some(calendar) = calendars.calendars.iter().find(|calendar| calendar.id == occurrence.calendar_id).cloned() else { continue };
                            let laid = event_of(&occurrence.occurrence.when, &zone);
                            items.push(Item {
                                user_id: calendars.account.user_id.clone(),
                                calendar,
                                whose: several.then(|| label(&calendars.account)),
                                occurrence,
                                laid,
                            });
                        }
                    }
                    Err(error) => tracing_warn(&error.to_string()),
                }
            }
            items.sort_by_key(|item| item.occurrence.occurrence.moment);
            items
        },
        move |items: Vec<Item>| window.set_invitations(items),
    );
}

fn tracing_warn(why: &str) {
    gtk::glib::g_warning!("cera", "The invitations could not be read: {why}");
}

/// The list, in a popover at the Invitations row `at`.
pub fn show(window: &CalendarWindow, at: &gtk::Widget) {
    let items = window.invitations();
    if items.is_empty() {
        return;
    }
    let list = gtk::ListBox::builder().selection_mode(gtk::SelectionMode::None).css_classes(["boxed-list"]).build();
    list.update_property(&[gtk::accessible::Property::Label(cera_core::calendar_invitations::LIST_SAID)]);
    let popover = gtk::Popover::builder().position(gtk::PositionType::Right).build();
    for item in &items {
        list.append(&row(window, item, &popover, &list));
    }
    let heading = gtk::Label::builder().label(cera_core::calendar_invitations::TITLE).xalign(0.0).css_classes(["heading"]).build();
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(12).margin_bottom(12).margin_start(12).margin_end(12).width_request(380).build();
    column.append(&heading);
    column.append(&list);
    let scrolled = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).propagate_natural_height(true).max_content_height(520).child(&column).build();
    popover.set_child(Some(&scrolled));
    popover.set_parent(at);
    crate::popovers::unparent_when_closed(&popover);
    {
        let (window, items, popover) = (window.clone(), items.clone(), popover.clone());
        list.connect_row_activated(move |_, row| {
            let Some(item) = row.widget_name().parse::<usize>().ok().and_then(|at| items.get(at)) else { return };
            popover.popdown();
            let date = first_day(&item.occurrence.occurrence.when, &window.zone_of());
            window.open_occurrence(&item.key(), date);
        });
    }
    // Each row is named by its place, for its activation.
    let mut at = 0;
    while let Some(row) = list.row_at_index(at) {
        row.set_widget_name(&at.to_string());
        at += 1;
    }
    popover.popup();
    if let Some(first) = list.row_at_index(0) {
        first.grab_focus();
    }
}

/// One invitation's row: its title, when, from whom and in which calendar, "Changed: Moved to 13:00 (was 10:00)" where
/// an update changed it since; its answers and Show Invitation in Mail.
fn row(window: &CalendarWindow, item: &Item, popover: &gtk::Popover, list: &gtk::ListBox) -> gtk::ListBoxRow {
    let zone = window.zone_of();
    let when = &item.occurrence.occurrence.when;
    let time = cera_core::calendar_invitations::when_line(when, &zone, &super::views::clock, super::date_names());
    let organizer = item.occurrence.organizer.as_ref().map(|organizer| super::popover::shown_name(&item.user_id, organizer));
    let from = cera_core::calendar_invitations::from_line(organizer.as_deref(), &item.calendar.name, item.whose.as_deref());
    let detail = format!("{time}\n{from}");
    let title = gtk::Label::builder().label(title_of(item)).xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).css_classes(["heading"]).build();
    let under = gtk::Label::builder().label(&detail).xalign(0.0).wrap(true).css_classes(["dimmed", "caption"]).build();
    let texts = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(2).build();
    texts.append(&title);
    texts.append(&under);
    // Changed since the person last had it: what changed, from the store (`invitee::changed_line`).
    texts.append(&super::invitee::changed_caption(window, item));
    // What it overlaps among the person's own events, from the store (`OpenAccount::clashes_of`, no request), where
    // something does.
    texts.append(&overlap_caption(window, item));
    let buttons = gtk::Box::builder().spacing(6).build();
    let linked = gtk::Box::builder().css_classes(["linked"]).build();
    let row = gtk::ListBoxRow::builder().activatable(true).build();
    for (answer, words) in ANSWERS {
        let button = gtk::Button::with_label(words);
        let (window, item, row, popover, list) = (window.clone(), item.clone(), row.clone(), popover.clone(), list.clone());
        button.connect_clicked(move |_| {
            let Some(open) = super::edit::account(&window, &item.user_id) else { return };
            let (row, popover, list) = (row.clone(), popover.clone(), list.clone());
            answers::answer_telling(open, item.calendar.clone(), item.occurrence.event_id.clone(), (title_of(&item), answers::organiser_of(&item)), answer, move |ok| {
                if ok {
                    list.remove(&row);
                    if list.row_at_index(0).is_none() {
                        popover.popdown();
                    }
                }
            });
        });
        linked.append(&button);
    }
    buttons.append(&linked);
    let mail = gtk::Button::builder().icon_name("mail-unread-symbolic").tooltip_text(cera_core::calendar_invitations::SHOW_IN_MAIL).css_classes(["flat"]).build();
    mail.update_property(&[gtk::accessible::Property::Label(cera_core::calendar_invitations::SHOW_IN_MAIL)]);
    {
        let (window, item, popover) = (window.clone(), item.clone(), popover.clone());
        mail.connect_clicked(move |_| {
            popover.popdown();
            if let Some(open) = super::edit::account(&window, &item.user_id) {
                let organizer = item.occurrence.organizer.as_ref().map(|organizer| organizer.email.clone());
                answers::show_in_mail(Arc::clone(&open), item.user_id.clone(), item.calendar.id.clone(), item.occurrence.event_id.clone(), organizer);
            }
        });
    }
    buttons.append(&mail);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(8).margin_top(8).margin_bottom(8).margin_start(10).margin_end(10).build();
    column.append(&texts);
    column.append(&buttons);
    row.set_child(Some(&column));
    row.set_tooltip_text(Some(cera_core::calendar_invitations::ROW_TIP));
    let spoken = cera_core::calendar_invitations::spoken(&title_of(item), &time, &from);
    row.update_property(&[gtk::accessible::Property::Label(&spoken)]);
    row
}

/// A row's caption naming the events its invitation overlaps ("Overlaps “Standup” and “Lunch”"), hidden until the store
/// says some do.
fn overlap_caption(window: &CalendarWindow, item: &Item) -> gtk::Label {
    let label = gtk::Label::builder().xalign(0.0).wrap(true).visible(false).css_classes(["caption", "warning"]).build();
    // Across every open account's calendars, the same meeting in two of them named once (D-0063), each from its store.
    let opens: Vec<Arc<cera_core::core::OpenAccount>> = window.accounts().into_iter().map(|calendars| calendars.open).collect();
    let (occurrence, weak) = (item.occurrence.clone(), label.downgrade());
    tasks::run(async move { cera_core::core::OpenAccount::clashes_across(&opens, &occurrence).await }, move |found| {
        let (Some(label), Ok(titles)) = (weak.upgrade(), found) else { return };
        if let Some(words) = cera_core::calendar_invitations::overlaps_line(&titles) {
            label.set_label(&words);
            label.set_visible(true);
        }
    });
    label
}
