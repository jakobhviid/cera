//! The answers in an open message's head (DESIGN.md, "The conversation"): Reply, Reply All and Forward as flat icon
//! buttons before the "…", each acting on its own message, as Proton's web app and Thunderbird have them. The header
//! bar's Reply keeps answering the conversation's newest message. Only an open message shows them; Reply All is
//! always there, insensitive while the message has no one else to reply to (so Forward never moves); in a card too
//! narrow for them they go (`header_fit`), and the "…" menu, which holds the same three, is how they are reached.
//! Archive, Delete and Move are the conversation's, in the header bar, and stay out of the head.

use std::rc::Rc;

use adw::prelude::*;
use cera_core::sending::Reply;
use gtk::gio;

/// The three buttons of one message, and the three window-less actions the "…" menu runs.
#[derive(Clone)]
pub struct Answers {
    /// All of it: shown while the message is open.
    pub shown: gtk::Box,
    /// The three buttons, which a narrow card lets go (`header_fit`).
    pub fold: gtk::Box,
    reply_all: gtk::Button,
    actions: [(&'static str, Reply, gio::SimpleAction); 3],
}

impl Answers {
    /// The buttons, `answer` told which was pressed (a button or its menu entry): the message's id is the caller's.
    pub fn new(answer: impl Fn(Reply) + 'static) -> Self {
        let answer: Rc<dyn Fn(Reply)> = Rc::new(answer);
        let button = |icon: &str, command: &str, title: &str, how: Reply| {
            let button = gtk::Button::builder().icon_name(icon).valign(gtk::Align::Center).tooltip_text(crate::tooltips::mail(command, title)).build();
            button.add_css_class("flat");
            button.add_css_class("circular");
            button.update_property(&[gtk::accessible::Property::Label(title)]);
            let answer = Rc::clone(&answer);
            button.connect_clicked(move |_| answer(how));
            button
        };
        let reply = button("mail-reply-sender-symbolic", "reply", "Reply", Reply::Sender);
        let reply_all = button("mail-reply-all-symbolic", "reply-all", "Reply All", Reply::All);
        let forward = button("mail-forward-symbolic", "forward", "Forward", Reply::Forward);
        let fold = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        for button in [&reply, &reply_all, &forward] {
            fold.append(button);
        }
        let shown = gtk::Box::builder().visible(false).build();
        shown.append(&fold);
        let action = |name: &'static str, how: Reply| {
            let action = gio::SimpleAction::new(name, None);
            let answer = Rc::clone(&answer);
            action.connect_activate(move |_, _| answer(how));
            (name, how, action)
        };
        let actions = [action("reply", Reply::Sender), action("reply-all", Reply::All), action("forward", Reply::Forward)];
        Self { shown, fold, reply_all, actions }
    }

    /// The message is open (its buttons show) or folded (they do not).
    pub fn set_open(&self, open: bool) {
        self.shown.set_visible(open);
    }

    /// Whether the message has anyone else to reply to: Reply All is there in any case, and does nothing more than
    /// Reply while there is no one.
    pub fn set_others(&self, others: bool) {
        self.reply_all.set_sensitive(others);
        let tip = if others { crate::tooltips::mail("reply-all", "Reply All") } else { cera_core::reading::NO_ONE_ELSE.to_owned() };
        self.reply_all.set_tooltip_text(Some(&tip));
        if let Some((_, _, action)) = self.actions.iter().find(|(_, how, _)| *how == Reply::All) {
            action.set_enabled(others);
        }
    }

    /// The three actions, in `group` (as `message.reply`, `message.reply-all` and `message.forward`).
    pub fn add_to(&self, group: &gio::SimpleActionGroup) {
        for (_, _, action) in &self.actions {
            group.add_action(action);
        }
    }

    /// The three entries of the "…" menu, first in it: where the buttons go when the card is narrow, and always.
    pub fn menu_section() -> gio::Menu {
        let section = gio::Menu::new();
        section.append(Some("Reply"), Some("message.reply"));
        section.append(Some("Reply All"), Some("message.reply-all"));
        section.append(Some("Forward"), Some("message.forward"));
        section
    }

    #[cfg(test)]
    fn buttons(&self) -> [gtk::Button; 3] {
        let found: Vec<gtk::Button> = std::iter::successors(self.fold.first_child(), |child| child.next_sibling()).filter_map(|child| child.downcast().ok()).collect();
        found.try_into().expect("Reply, Reply All, Forward")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn spin(milliseconds: u64) {
        let context = gtk::glib::MainContext::default();
        let until = std::time::Instant::now() + std::time::Duration::from_millis(milliseconds);
        while std::time::Instant::now() < until {
            context.iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// What was asked, in order: which answer, on which message.
    type Log = Rc<RefCell<Vec<(u64, Reply)>>>;

    fn answers_of(id: u64, log: &Log) -> Answers {
        let log = Rc::clone(log);
        Answers::new(move |how| log.borrow_mut().push((id, how)))
    }

    /// Only an open message has the buttons; folded again, they go.
    #[test]
    fn the_buttons_show_on_an_open_message_only() {
        crate::gtk_test::run("the_buttons_show_on_an_open_message_only", || {
            let answers = answers_of(1, &Log::default());
            assert!(!answers.shown.is_visible(), "a folded message shows none");
            answers.set_open(true);
            assert!(answers.shown.is_visible());
            assert_eq!(answers.fold.observe_children().n_items(), 3, "Reply, Reply All, Forward");
            answers.set_open(false);
            assert!(!answers.shown.is_visible());
        });
    }

    /// Reply All stays in its place whoever the message went to, insensitive and saying why while there is no one else.
    #[test]
    fn reply_all_is_insensitive_with_no_one_else_and_never_hidden() {
        crate::gtk_test::run("reply_all_is_insensitive_with_no_one_else_and_never_hidden", || {
            let answers = answers_of(1, &Log::default());
            answers.set_open(true);
            answers.set_others(false);
            let [_, all, _] = answers.buttons();
            assert!(all.is_visible() && !all.is_sensitive());
            assert_eq!(all.tooltip_text().as_deref(), Some("No one else to reply to"));
            let group = gio::SimpleActionGroup::new();
            answers.add_to(&group);
            assert!(!group.lookup_action("reply-all").and_downcast::<gio::SimpleAction>().expect("the action").is_enabled(), "the menu's entry follows");
            answers.set_others(true);
            assert!(all.is_sensitive());
            assert!(all.tooltip_text().is_some_and(|tip| tip.starts_with("Reply All")), "{:?}", all.tooltip_text());
            assert!(group.lookup_action("reply-all").and_downcast::<gio::SimpleAction>().expect("the action").is_enabled());
            // Forward is third either way: it never moves.
            assert_eq!(answers.fold.last_child().as_ref(), Some(answers.buttons()[2].upcast_ref::<gtk::Widget>()));
        });
    }

    /// Each message's buttons and menu entries act on that message, and not on another.
    #[test]
    fn each_message_answers_for_itself() {
        crate::gtk_test::run("each_message_answers_for_itself", || {
            let log = Log::default();
            let (first, second) = (answers_of(7, &log), answers_of(9, &log));
            for answers in [&first, &second] {
                answers.set_open(true);
                answers.set_others(true);
            }
            second.buttons()[0].emit_clicked();
            first.buttons()[2].emit_clicked();
            first.buttons()[1].emit_clicked();
            let group = gio::SimpleActionGroup::new();
            second.add_to(&group);
            group.activate_action("forward", None);
            // A message with no one else does not answer all, by button or menu.
            second.set_others(false);
            second.buttons()[1].emit_clicked();
            assert_eq!(*log.borrow(), [(9, Reply::Sender), (7, Reply::Forward), (7, Reply::All), (9, Reply::Forward), (9, Reply::All)]);
        });
    }

    /// A head with the buttons at several widths: the buttons stay while the card has room, go when it has not, and
    /// the "…" is always there; the head never asks for more than its card has.
    #[test]
    fn the_buttons_fold_into_the_menu_when_the_card_is_narrow() {
        crate::gtk_test::run("the_buttons_fold_into_the_menu_when_the_card_is_narrow", || {
            let seen: Vec<(i32, bool)> = [360, 420, 480, 560, 700, 1000]
                .into_iter()
                .map(|width| {
                    let answers = answers_of(1, &Log::default());
                    answers.set_open(true);
                    answers.set_others(true);
                    let sender = gtk::Label::builder().label("Jakob Hviid, PhD jakob@example.org").ellipsize(gtk::pango::EllipsizeMode::End).xalign(0.0).build();
                    let recipients = gtk::Label::builder().label("to Jakob Hviid, PhD").ellipsize(gtk::pango::EllipsizeMode::End).xalign(0.0).build();
                    let corner = gtk::Label::new(Some("Account name 27 Nov, 17:51"));
                    let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 0);
                    buttons.append(&answers.shown);
                    let menu = gtk::MenuButton::builder().icon_name("view-more-symbolic").build();
                    buttons.append(&menu);
                    let avatar = adw::Avatar::new(40, Some("Jakob Hviid"), true);
                    let head = crate::conversation::lay_out_head(&avatar, &sender, &recipients, &corner, &buttons);
                    let bin = crate::header_fit::fit_head(&head, &answers.fold);
                    let window = gtk::Window::builder().default_width(width).default_height(200).child(&bin).build();
                    window.present();
                    spin(300);
                    let kept = answers.fold.is_visible();
                    assert!(head.width() <= width, "{width}: the head fits its card ({})", head.width());
                    let more = menu.compute_bounds(&head).expect("the menu is laid out");
                    assert!(more.x() + more.width() <= width as f32 + 1.0, "{width}: the menu is inside the card");
                    if kept {
                        let forward = answers.buttons()[2].compute_bounds(&head).expect("laid out");
                        assert!(forward.x() + forward.width() <= more.x() + 1.0, "{width}: Forward is before the menu");
                    }
                    window.close();
                    (width, kept)
                })
                .collect();
            assert!(!seen[0].1, "the narrowest card has no buttons: {seen:?}");
            assert!(seen[seen.len() - 1].1, "the widest card has them: {seen:?}");
            // Once they stay at a width they stay at every wider one.
            assert!(seen.windows(2).all(|pair| !pair[0].1 || pair[1].1), "{seen:?}");
        });
    }
}
