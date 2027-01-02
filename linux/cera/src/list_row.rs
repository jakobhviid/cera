//! A row of the Mail list as a widget (DESIGN.md, "The list", "A row"; docs/design/review-mail-list.md, section 4): the
//! picture, then the sender and the time over the subject and its marks, at one of three densities. Built once per
//! recycled row, drawn from the feed's row by [`fill`], resized by [`set_density`]. The measures are the same on both
//! platforms (points on the Mac): Comfortable 72 high with a 40 picture, Compact 56 with a 32 picture, Relaxed 112 with a 48 picture (a third line, the preview's, held), each line 20.

use std::sync::Arc;

use adw::prelude::*;
use cera_core::core::OpenAccount;
use cera_core::preferences::Density;
use cera_core::views::feed::FeedRow;
use gtk::glib;

use crate::message_list::when;

/// One line of text: 20 high in every density.
pub const LINE: i32 = Density::LINE;
/// At most this many characters of the account's label show, and only what the sender leaves.
const ACCOUNT_CHARS: i32 = 14;

/// The CSS class of each density, on the row.
fn class_of(density: Density) -> &'static str {
    match density {
        Density::Comfortable => "cera-comfortable",
        Density::Compact => "cera-compact",
        Density::Relaxed => "cera-relaxed",
    }
}

/// The first line: the sender and its count, the account's label, the time. The sender has priority for the width: the
/// time keeps what it needs, the sender takes what it wants of the rest, and the account's label gets what is left, if
/// that is enough to read (a box would squeeze the sender first, as it satisfies the smallest first).
mod top_line {
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;
    use gtk::{glib, graphene, gsk};

    const SPACING: i32 = 6;
    /// Narrower than this, the account's label is left out rather than shown as an ellipsis.
    const ACCOUNT_LEAST: i32 = 36;

    #[derive(Default)]
    pub struct Imp;

    #[glib::object_subclass]
    impl ObjectSubclass for Imp {
        const NAME: &'static str = "CeraTopLine";
        type Type = super::TopLine;
        type ParentType = gtk::Widget;
    }

    impl ObjectImpl for Imp {
        fn dispose(&self) {
            while let Some(child) = self.obj().first_child() {
                child.unparent();
            }
        }
    }

    impl Imp {
        /// The lead (sender and count), the account's label and the time, in the order they were appended.
        fn parts(&self) -> Option<(gtk::Widget, gtk::Widget, gtk::Widget)> {
            let lead = self.obj().first_child()?;
            let account = lead.next_sibling()?;
            let time = account.next_sibling()?;
            Some((lead, account, time))
        }
    }

    fn size(widget: &gtk::Widget, orientation: gtk::Orientation) -> (i32, i32) {
        let (minimum, natural, _, _) = widget.measure(orientation, -1);
        (minimum, natural)
    }

    impl WidgetImpl for Imp {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            let Some((lead, account, time)) = self.parts() else { return (0, 0, -1, -1) };
            let (lead, account, time) = (size(&lead, orientation), size(&account, orientation), size(&time, orientation));
            let with_account = account.1 > 0;
            match orientation {
                gtk::Orientation::Horizontal => {
                    // At least the lead's ellipsis and the whole time; naturally all three.
                    let minimum = lead.0 + SPACING + time.1;
                    let natural = lead.1 + SPACING + time.1 + if with_account { SPACING + account.1 } else { 0 };
                    (minimum, natural, -1, -1)
                }
                _ => {
                    let height = lead.1.max(account.1).max(time.1);
                    (lead.0.max(account.0).max(time.0), height, -1, -1)
                }
            }
        }

        fn size_allocate(&self, width: i32, height: i32, baseline: i32) {
            let Some((lead, account, time)) = self.parts() else { return };
            let put = |child: &gtk::Widget, x: i32, wide: i32| {
                let at = gsk::Transform::new().translate(&graphene::Point::new(x as f32, 0.0));
                child.allocate(wide.max(1), height, baseline, Some(at));
            };
            let time_wide = size(&time, gtk::Orientation::Horizontal).1.min(width);
            put(&time, width - time_wide, time_wide);
            let rest = (width - time_wide - SPACING).max(0);
            let (lead_least, lead_natural) = size(&lead, gtk::Orientation::Horizontal);
            let lead_wide = lead_natural.min(rest).max(lead_least.min(rest));
            put(&lead, 0, lead_wide);
            let left = rest - lead_wide - SPACING;
            let account_natural = size(&account, gtk::Orientation::Horizontal).1;
            if account.is_visible() && account_natural > 0 && left >= ACCOUNT_LEAST {
                let wide = account_natural.min(left);
                account.set_child_visible(true);
                put(&account, width - time_wide - SPACING - wide, wide);
            } else {
                account.set_child_visible(false);
            }
        }
    }
}

glib::wrapper! {
    pub struct TopLine(ObjectSubclass<top_line::Imp>) @extends gtk::Widget, @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl TopLine {
    fn new(lead: &impl IsA<gtk::Widget>, account: &impl IsA<gtk::Widget>, time: &impl IsA<gtk::Widget>) -> Self {
        let line: Self = glib::Object::new();
        for child in [lead.upcast_ref::<gtk::Widget>(), account.upcast_ref(), time.upcast_ref()] {
            child.set_parent(&line);
        }
        line
    }
}

/// The widgets of a row, found again from the row's widget.
pub struct RowParts {
    pub body: gtk::Box,
    /// The two lines and the chips, beside the picture.
    pub column: gtk::Box,
    pub avatar: gtk::Overlay,
    /// The account's mark at the row's leading edge, where several accounts mix and it has a tint.
    pub mark: gtk::Box,
    pub from: gtk::Label,
    pub count: gtk::Label,
    pub account: gtk::Label,
    pub time: gtk::Label,
    pub subject: gtk::Label,
    /// Compact's one label chip and "+N", at the subject's end.
    pub inline: gtk::Box,
    pub attachment: gtk::Image,
    pub star: gtk::Image,
    /// Relaxed's preview line under the subject: one line of the message's text where the store holds its body, its
    /// place held whether it has one or not, so the row keeps its height and nothing moves when the body arrives.
    pub preview: gtk::Label,
    /// Comfortable's and Relaxed's label chips, a line under the subject (and the preview).
    pub chips: gtk::Box,
    pub hover: gtk::Box,
}

impl RowParts {
    /// The row's widgets, by their place: the overlay holds the body, which holds the picture and the column of two
    /// lines (the top line's sender, count, account and time; the subject and its marks), and the hover buttons over
    /// them.
    pub fn of(child: &gtk::Widget) -> Option<Self> {
        let overlay = child.downcast_ref::<gtk::Overlay>()?;
        let body = overlay.child()?.downcast::<gtk::Box>().ok()?;
        let hover = overlay.last_child()?.downcast::<gtk::Box>().ok()?;
        let mark = body.next_sibling()?.downcast::<gtk::Box>().ok()?;
        let avatar = body.first_child()?;
        let column = avatar.next_sibling()?;
        let top = column.first_child()?;
        let lead = top.first_child()?;
        let from = lead.first_child()?;
        let count = from.next_sibling()?;
        let account = lead.next_sibling()?;
        let time = account.next_sibling()?;
        let bottom = top.next_sibling()?;
        let subject = bottom.first_child()?;
        let inline = subject.next_sibling()?;
        let attachment = inline.next_sibling()?;
        let star = attachment.next_sibling()?;
        let preview = bottom.next_sibling()?;
        let chips = preview.next_sibling()?;
        Some(Self {
            body,
            column: column.clone().downcast().ok()?,
            avatar: avatar.downcast().ok()?,
            mark,
            from: from.downcast().ok()?,
            count: count.downcast().ok()?,
            account: account.downcast().ok()?,
            time: time.downcast().ok()?,
            subject: subject.downcast().ok()?,
            inline: inline.downcast().ok()?,
            attachment: attachment.downcast().ok()?,
            star: star.downcast().ok()?,
            preview: preview.downcast().ok()?,
            chips: chips.downcast().ok()?,
            hover,
        })
    }
}

/// A new row at `density`. The widget is the list item's child: the body under, the hover buttons' bar over.
pub fn new(density: Density) -> gtk::Overlay {
    let avatar = crate::pictures::avatar(density.picture(), crate::pictures::Ground::List);
    let from = gtk::Label::builder().xalign(0.0).ellipsize(gtk::pango::EllipsizeMode::End).build();
    // A conversation's count of messages as a pill beside its senders, as Proton's and Apple's mail apps show it; a
    // bare number would read as an unread count.
    let count = gtk::Label::builder().visible(false).valign(gtk::Align::Center).build();
    count.add_css_class("cera-count");
    count.add_css_class("caption");
    count.add_css_class("numeric");
    let lead = gtk::Box::builder().spacing(6).build();
    lead.append(&from);
    lead.append(&count);
    let account = gtk::Label::builder()
        .visible(false)
        .xalign(1.0)
        .ellipsize(gtk::pango::EllipsizeMode::End)
        .max_width_chars(ACCOUNT_CHARS)
        .width_chars(1)
        .build();
    account.add_css_class("dimmed");
    account.add_css_class("caption");
    account.add_css_class(crate::row_hover::TRAILING);
    let time = gtk::Label::builder().valign(gtk::Align::Center).build();
    time.add_css_class("dimmed");
    time.add_css_class("caption");
    time.add_css_class("numeric");
    time.add_css_class(crate::row_hover::TRAILING);
    let top = TopLine::new(&lead, &account, &time);
    top.set_height_request(LINE);
    let subject = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).build();
    subject.add_css_class("cera-subject");
    let attachment = gtk::Image::builder().icon_name("mail-attachment-symbolic").visible(false).build();
    attachment.add_css_class("dimmed");
    let star = gtk::Image::builder().icon_name("starred-symbolic").visible(false).build();
    let inline = gtk::Box::builder().spacing(4).visible(false).valign(gtk::Align::Center).build();
    let bottom = gtk::Box::builder().spacing(6).build();
    bottom.set_height_request(LINE);
    bottom.append(&subject);
    bottom.append(&inline);
    bottom.append(&attachment);
    bottom.append(&star);
    let preview = gtk::Label::builder().xalign(0.0).hexpand(true).ellipsize(gtk::pango::EllipsizeMode::End).visible(false).build();
    preview.add_css_class("dimmed");
    preview.add_css_class("cera-preview");
    preview.set_height_request(LINE);
    let chips = gtk::Box::builder().spacing(8).visible(false).build();
    chips.set_height_request(LINE);
    let column = gtk::Box::builder().orientation(gtk::Orientation::Vertical).spacing(density.gap()).hexpand(true).valign(gtk::Align::Center).build();
    column.append(&top);
    column.append(&bottom);
    column.append(&preview);
    column.append(&chips);
    let body = gtk::Box::builder().spacing(12).margin_start(12).margin_end(12).build();
    body.append(&avatar);
    body.append(&column);
    // The hover buttons' bar: made when the pointer has stayed (`crate::row_hover`), over the row's top right.
    let hover = gtk::Box::builder().spacing(4).halign(gtk::Align::End).valign(gtk::Align::Start).visible(false).build();
    hover.add_css_class("cera-hover");
    let overlay = gtk::Overlay::builder().child(&body).build();
    // The account's mark: a thin bar at the row's leading edge, in the account's tint (DESIGN.md, "Accounts"). Never a
    // dot (labels are dots) and never text.
    let mark = gtk::Box::builder().halign(gtk::Align::Start).valign(gtk::Align::Fill).visible(false).can_target(false).build();
    mark.add_css_class("cera-account-mark");
    mark.set_margin_top(8);
    mark.set_margin_bottom(8);
    overlay.add_overlay(&mark);
    overlay.set_measure_overlay(&mark, false);
    overlay.add_overlay(&hover);
    overlay.set_measure_overlay(&hover, false);
    overlay.set_clip_overlay(&hover, true);
    overlay.add_css_class("cera-row");
    set_density(&overlay, density);
    overlay
}

/// Gives the row `density`'s measures and class: the air above and below, the picture's size, where the hover buttons
/// sit (centred on the first line).
pub fn set_density(row: &gtk::Overlay, density: Density) {
    let Some(parts) = RowParts::of(row.upcast_ref()) else { return };
    for other in Density::ALL {
        if other == density {
            row.add_css_class(class_of(other));
        } else {
            row.remove_css_class(class_of(other));
        }
    }
    parts.column.set_spacing(density.gap());
    // Relaxed holds the preview line's place, filled or empty (the core's `Density::preview`).
    parts.preview.set_visible(density.preview() > 0);
    parts.body.set_margin_start(density.inset());
    parts.body.set_spacing(density.inset());
    parts.body.set_margin_top(density.padding());
    parts.body.set_margin_bottom(density.padding());
    crate::pictures::set_size(&parts.avatar, density.picture());
    // Centred on the first line: 32 high buttons over a 20 high line.
    parts.hover.set_margin_top(density.padding() + LINE / 2 - crate::row_hover::BUTTON / 2);
    parts.hover.set_margin_end(6);
    show_chips(&parts, density);
}

/// A label's chip: its name in its colour on a quiet pill, or filled with its colour when Colours is Vivid
/// (`calendar::style`); "+N" for the labels left out.
fn chip(text: &str, colour: Option<&str>) -> gtk::Label {
    let chip = gtk::Label::builder().label(text).ellipsize(gtk::pango::EllipsizeMode::End).max_width_chars(16).build();
    chip.add_css_class("cera-chip");
    chip.add_css_class("caption");
    if let Some(colour) = colour {
        chip.add_css_class(&crate::calendar::colour_class(colour));
    }
    chip
}

/// Puts the row's labels in both places they may show, using the core's per-density chip counts for the line under the
/// subject and inline at its end, and shows the one `density` uses.
fn set_chips(parts: &RowParts, labels: &[cera_core::mail::RowLabel], density: Density) {
    for (boxed, most) in [
        (&parts.chips, Density::Comfortable.chips_shown()),
        (&parts.inline, Density::Compact.chips_shown()),
    ] {
        while let Some(old) = boxed.first_child() {
            boxed.remove(&old);
        }
        for chip in cera_core::mail_window::chips(labels, most) {
            boxed.append(&self::chip(&chip.name, chip.colour.as_deref()));
        }
    }
    show_chips(parts, density);
}

/// Shows the line of chips or the inline ones, whichever has labels and suits `density`, by the core's `chips_below` rule.
fn show_chips(parts: &RowParts, density: Density) {
    let any = parts.chips.first_child().is_some();
    parts.chips.set_visible(any && density.chips_below());
    parts.inline.set_visible(any && !density.chips_below());
}

/// The density a row was last given.
fn density_of(row: &gtk::Widget) -> Density {
    Density::ALL.into_iter().find(|density| row.has_css_class(class_of(*density))).unwrap_or(Density::Comfortable)
}

/// The CSS class of a tint's mark.
fn mark_class(tint: cera_core::account_names::Tint) -> String {
    format!("cera-tint-{}", tint.title().to_lowercase())
}

/// The account's tint as a bar at the row's leading edge, or none (one account, or no tint chosen). The account's
/// name stays in the dim text; a tint never colours text.
pub(crate) fn show_mark(mark: &gtk::Box, tint: Option<cera_core::account_names::Tint>) {
    for each in cera_core::account_names::Tint::ALL {
        mark.remove_css_class(&mark_class(each));
    }
    if let Some(tint) = tint {
        mark.add_css_class(&mark_class(tint));
    }
    mark.set_visible(tint.is_some());
}

/// An account's mark for a message's head in the conversation (DESIGN.md, "Accounts"): the same bar as a list row's,
/// at the head's leading edge, in `overlay` over the head; none until [`show_mark`] gives it a tint.
pub(crate) fn head_mark(overlay: &gtk::Overlay) -> gtk::Box {
    let mark = gtk::Box::builder().halign(gtk::Align::Start).valign(gtk::Align::Fill).visible(false).can_target(false).build();
    mark.add_css_class("cera-account-mark");
    mark.set_margin_top(8);
    mark.set_margin_bottom(8);
    overlay.add_overlay(&mark);
    overlay.set_measure_overlay(&mark, false);
    mark
}

/// The style for the marks: a bar 3 pixels wide in each tint.
pub fn mark_style() -> String {
    let mut css = String::from(".cera-account-mark { min-width: 3px; border-radius: 2px; }\n");
    for tint in cera_core::account_names::Tint::ALL {
        css.push_str(&format!(".{} {{ background-color: {}; }}\n", mark_class(tint), tint.hex()));
    }
    css
}

/// Fills the row from its feed row: `name` is the account's label where several accounts show (with the account, for
/// the sender's picture, none for initials only); `recipients` says Sent's and Drafts' rows name who the mail went to.
pub fn fill(child: &gtk::Widget, feed: &FeedRow, name: Option<&str>, account: Option<&Arc<OpenAccount>>, recipients: bool) {
    let Some(parts) = RowParts::of(child) else { return };
    let row = &feed.row;
    // The name, a card's where the person's address is on one (`cera_core::card_names`), else the one the message
    // gives, with the address beside it for the pointer; the address alone when the message names no one.
    // Its words are the core's (`cera_core::mail_window::row_words`), the Mac's too.
    let names = crate::card_names::get();
    let user_id = account.map(|account| account.user_id.as_str());
    let time = when(row.time);
    // Relaxed's preview line, where it shows, is the row's last words to a screen reader (D-0106).
    let shown_preview = feed.preview.as_deref().filter(|_| density_of(child).preview() > 0);
    let words = cera_core::mail_window::row_words(feed, &names, user_id, recipients, &time, shown_preview);
    parts.from.set_label(&words.person);
    parts.from.set_tooltip_text(words.address.as_deref());
    // The avatar is the first sender's (or recipient's): initials in libadwaita's colours, the sender's picture
    // where the rules allow one (none for recipients, whose mail this is not). A row with no one shows the generic
    // person picture, never initials taken from "(No Recipients)".
    let first = words.first.clone();
    match account.filter(|_| !recipients) {
        Some(account) => crate::pictures::show(&parts.avatar, account, row, &first, |_| {}),
        None => crate::pictures::initials(&parts.avatar, &first),
    }
    parts.subject.set_label(&words.subject);
    parts.preview.set_label(feed.preview.as_deref().unwrap_or(""));
    let named = account.filter(|_| !recipients);
    parts.time.set_label(&time);
    parts.count.set_label(&row.messages.to_string());
    parts.count.set_visible(row.messages > 1);
    parts.attachment.set_visible(row.attachments);
    parts.star.set_visible(row.starred);
    set_chips(&parts, &row.labels, density_of(child));
    // Unread is bold on the sender and the time alone; the subject stays regular, at full colour when unread and
    // quieter when read, so the eye has a step between the two lines (review-mail-list.md, B2).
    for label in [&parts.from, &parts.time] {
        if row.unread {
            label.add_css_class(if label == &parts.time { "cera-unread-time" } else { "heading" });
        } else {
            label.remove_css_class("heading");
            label.remove_css_class("cera-unread-time");
        }
    }
    if row.unread {
        parts.subject.remove_css_class("cera-read-subject");
    } else {
        parts.subject.add_css_class("cera-read-subject");
    }
    match name {
        Some(name) => {
            parts.account.set_label(name);
            parts.account.set_visible(true);
            show_mark(&parts.mark, crate::account_names::tint_of_label(name));
        }
        None => {
            parts.account.set_visible(false);
            show_mark(&parts.mark, None);
        }
    }
    // A search's row says where it was found in its tooltip and to a screen reader, never as a mark: a row's marks say
    // only what Enter does (DESIGN.md, "What Go To is for, and its rules").
    child.set_tooltip_text(words.found);
    child.update_property(&[gtk::accessible::Property::Label(&words.spoken)]);
    // An invitation's mail says its event where the calendar's store names it (`invite_rows`), after the row's own words.
    match named {
        Some(account) => crate::invite_rows::show(account, row, &parts.subject, child, (&words.subject, &words.spoken)),
        None => parts.subject.set_widget_name(""),
    }
}

#[cfg(test)]
mod tests {
    use cera_core::mail::MessageRow;

    use super::*;

    fn sample(from: &str, subject: &str, unread: bool) -> FeedRow {
        FeedRow {
            account: 0,
            found: None,
            preview: None,
            row: MessageRow {
                trashed: false,
                id: 1,
                conversation: true,
                from: "sender@example.org".into(),
                from_name: from.into(),
                to: String::new(),
                subject: subject.into(),
                time: 1_700_000_000,
                unread,
                messages: 12,
                starred: true,
                attachments: true,
                size: 0,
                draft: false,
                recipients: Vec::new(),
                labels: Vec::new(),
                senders: Vec::new(),
                addressees: Vec::new(),
            },
        }
    }

    /// A sender or recipient whose address is on a card is named by it, a card renamed names them anew, and with no card
    /// the name the message gives stays; the address is the tooltip whenever a name shows. Filling a row with the names
    /// in memory is timed over a few thousand rows, as a list scrolled through draws them.
    #[test]
    fn a_row_with_no_one_shows_the_generic_picture() {
        crate::gtk_test::run("a_row_with_no_one_shows_the_generic_picture", || {
            let mut feed = sample("", "Notes", false);
            feed.row.from = String::new();
            let row = new(Density::Comfortable);
            let parts = RowParts::of(row.upcast_ref()).expect("the row's parts");
            let avatar = parts.avatar.child().and_downcast::<adw::Avatar>().expect("the avatar");
            fill(row.upcast_ref(), &feed, None, None, true);
            assert_eq!(parts.from.label(), "(No Recipients)");
            assert!(!avatar.shows_initials(), "no initials from the placeholder: the generic picture");
            let colour = avatar.text();
            fill(row.upcast_ref(), &feed, None, None, false);
            assert_eq!(parts.from.label(), "(No Sender)");
            assert!(!avatar.shows_initials());
            assert_eq!(avatar.text(), colour, "one steady colour, not one at random");
            feed.row.to = "Bob Lind".into();
            fill(row.upcast_ref(), &feed, None, None, true);
            assert!(avatar.shows_initials(), "a row filled again with someone names them");
            assert_eq!(avatar.text().unwrap_or_default(), "Bob Lind");
        });
    }

    #[test]
    fn a_row_names_people_by_their_cards() {
        crate::gtk_test::run("a_row_names_people_by_their_cards", || {
            use cera_core::card_names::CardNames;
            use cera_core::contacts::ContactRow;
            use cera_core::mail::MessagePerson;
            let card = |name: &str| ContactRow { id: 1, name: name.to_owned(), emails: vec!["Sender@Example.org".to_owned()] };
            let mut feed = sample("Jane D.", "Hello", false);
            feed.row.conversation = false;
            feed.row.senders = vec![MessagePerson { name: "Jane D.".into(), address: "sender@example.org".into() }];
            feed.row.to = "Bob".into();
            feed.row.addressees = vec![MessagePerson { name: "Bob".into(), address: "sender@example.org".into() }];
            let row = new(Density::Comfortable);
            let parts = RowParts::of(row.upcast_ref()).expect("the row's parts");
            let shown = |recipients: bool| {
                fill(row.upcast_ref(), &feed, None, None, recipients);
                (parts.from.label().to_string(), parts.from.tooltip_text().map(|text| text.to_string()))
            };
            crate::card_names::set_for_test(CardNames::default());
            assert_eq!(shown(false), ("Jane D.".to_owned(), Some("sender@example.org".to_owned())));
            crate::card_names::set_for_test(CardNames::of([("u".to_owned(), vec![card("Prof. Jane Doe, PhD")])]));
            assert_eq!(shown(false), ("Prof. Jane Doe, PhD".to_owned(), Some("sender@example.org".to_owned())));
            assert_eq!(shown(true).0, "Prof. Jane Doe, PhD");
            // Initials leave the title and the degree out.
            assert_eq!(cera_core::initials::initials(&parts.from.label()), "JD");
            crate::card_names::set_for_test(CardNames::of([("u".to_owned(), vec![card("Jane Lind")])]));
            assert_eq!(shown(false).0, "Jane Lind");

            // The cost: 3,000 rows filled with 2,000 cards in memory, against the same with none.
            let cards: Vec<ContactRow> =
                (0..2000).map(|at| ContactRow { id: at, name: format!("Person {at}"), emails: vec![format!("p{at}@example.org")] }).collect();
            let rows: Vec<FeedRow> = (0..3000)
                .map(|at| {
                    let mut one = feed.clone();
                    one.row.from = format!("p{at}@example.org");
                    one.row.senders = vec![MessagePerson { name: format!("Given {at}"), address: one.row.from.clone() }];
                    one
                })
                .collect();
            let time = |names: CardNames| {
                crate::card_names::set_for_test(names);
                let began = std::time::Instant::now();
                for one in &rows {
                    fill(row.upcast_ref(), one, None, None, false);
                }
                began.elapsed()
            };
            let without = time(CardNames::default());
            let began = std::time::Instant::now();
            let names = CardNames::of([("u".to_owned(), cards)]);
            let made = began.elapsed();
            let with = time(names);
            eprintln!("card names: 2,000 cards held in {made:?}; 3,000 rows filled in {with:?} with them, {without:?} without");
            crate::card_names::set_for_test(CardNames::default());
        });
    }

    /// The height a row takes at `width` (the list's inner width): its measure, as the list gives it.
    fn height_at(density: Density, width: i32, feed: &FeedRow, account_label: Option<&str>) -> i32 {
        let row = new(density);
        fill(row.upcast_ref(), feed, account_label, None, false);
        row.measure(gtk::Orientation::Vertical, width).0.max(row.measure(gtk::Orientation::Vertical, width).1)
    }

    /// All three heights, at the list's narrowest (320, less the rows' inset) and at 560, with a long sender, a long
    /// subject, a long account label and every mark: the row is 72, 56 or 112 high whatever it holds.
    #[test]
    fn a_row_is_72_56_or_112_high_at_320_and_560_whatever_it_holds() {
        crate::gtk_test::run("a_row_is_72_56_or_112_high_at_320_and_560_whatever_it_holds", || {
            let long = sample(
                "A Very Long Sender Name That Goes On, Another Quite Long Sender, And A Third One",
                "An exceedingly long subject line that would wrap if it were allowed to, with every mark beside it",
                true,
            );
            let short = sample("Jane Doe", "Hello", false);
            for (density, expected) in [(Density::Comfortable, 72), (Density::Compact, 56), (Density::Relaxed, 112)] {
                for width in [320, 560] {
                    for (feed, label) in [(&long, Some("ceralab-pimb-account@proton.me")), (&short, None), (&long, None)] {
                        let height = height_at(density, width, feed, label);
                        assert!(
                            (expected..=expected + 2).contains(&height),
                            "{density:?} at {width}: {height} high, not {expected} (a font taller than 20 may add a pixel or two)"
                        );
                    }
                }
            }
        });
    }

    /// Relaxed holds the preview line's place: a row with a line and one without are the same 112 high, so a body
    /// arriving moves nothing, and the line shows at Relaxed only.
    #[test]
    fn the_preview_line_keeps_relaxed_at_112_with_or_without_it() {
        crate::gtk_test::run("the_preview_line_keeps_relaxed_at_112_with_or_without_it", || {
            let mut with = sample("Jane Doe", "Hello", true);
            with.preview = Some("The plan for Monday is ready and a long tail of words that would wrap if it were allowed to, so it is cut".into());
            let without = sample("Jane Doe", "Hello", true);
            for width in [320, 560] {
                let (a, b) = (height_at(Density::Relaxed, width, &with, None), height_at(Density::Relaxed, width, &without, None));
                assert!((112..=114).contains(&a) && a == b, "Relaxed at {width}: {a} with a line, {b} without");
                let comfortable = height_at(Density::Comfortable, width, &with, None);
                assert!((72..=74).contains(&comfortable), "Comfortable draws no preview: {comfortable}");
            }
            let row = new(Density::Relaxed);
            fill(row.upcast_ref(), &with, None, None, false);
            let parts = RowParts::of(row.upcast_ref()).expect("parts");
            assert!(parts.preview.is_visible() && parts.preview.label().starts_with("The plan for Monday"));
            set_density(&row, Density::Comfortable);
            assert!(!parts.preview.is_visible(), "only Relaxed shows it");
        });
    }

    /// Label chips make a Comfortable row a line taller (96) and a Relaxed one too (138), and leave Compact at 56,
    /// whatever the labels' number.
    #[test]
    fn label_chips_add_a_line_to_comfortable_and_relaxed_and_never_to_compact() {
        crate::gtk_test::run("label_chips_add_a_line_to_comfortable_and_relaxed_and_never_to_compact", || {
            use cera_core::mail::RowLabel;
            let mut labelled = sample("Jane Doe", "Hello", true);
            labelled.row.labels = ["Travel", "Receipts", "A label with a rather long name indeed", "Four"]
                .iter()
                .map(|name| RowLabel { name: (*name).to_owned(), colour: "#8080FF".to_owned() })
                .collect();
            for width in [320, 560] {
                let comfortable = height_at(Density::Comfortable, width, &labelled, None);
                assert!((96..=98).contains(&comfortable), "Comfortable with chips at {width}: {comfortable}");
                let relaxed = height_at(Density::Relaxed, width, &labelled, None);
                assert!((138..=140).contains(&relaxed), "Relaxed with chips at {width}: {relaxed}");
                let compact = height_at(Density::Compact, width, &labelled, None);
                assert!((56..=58).contains(&compact), "Compact with chips at {width}: {compact}");
            }
        });
    }

    /// The sender wins the width: the account's label gives way first, and is left out when too little is left, while
    /// the time always shows whole (320, a long sender: the sender takes what it wants of what the time leaves).
    #[test]
    fn the_account_label_gives_way_to_the_sender() {
        crate::gtk_test::run("the_account_label_gives_way_to_the_sender", || {
            let place = |width: i32, feed: &FeedRow, label: &str| {
                let row = new(Density::Comfortable);
                fill(row.upcast_ref(), feed, Some(label), None, false);
                let window = gtk::Window::builder().default_width(width).default_height(200).child(&row).build();
                window.present();
                let main = glib::MainContext::default();
                for _ in 0..40 {
                    while main.iteration(false) {}
                }
                let parts = RowParts::of(row.upcast_ref()).expect("parts");
                let result = (parts.from.width(), parts.account.width(), parts.account.is_child_visible(), parts.time.width());
                window.destroy();
                result
            };
            let short = sample("Jane Doe", "Hello", false);
            let (from, account, shown, _) = place(560, &short, "Work account");
            assert!(shown && account > 0 && from > 0, "room for all three at 560: {from} {account}");
            let long = sample("A Very Long Sender Name That Goes On, Another Quite Long Sender", "Hello", false);
            let (from, _, shown, time) = place(320, &long, "ceralab-pimb-account@proton.me");
            assert!(!shown, "no room left for the account's label beside a long sender at 320");
            assert!(from > 120 && time > 20, "the sender and the time keep their room: {from} {time}");
        });
    }
}
