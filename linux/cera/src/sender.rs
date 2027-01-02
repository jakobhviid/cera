//! What the person does about a sender (DESIGN.md, "The conversation"): Report Phishing…, Block Sender…, Unsubscribe,
//! and the Not Spam of a verdict's notice, over the message shown (the conversation's newest, as Reply answers it; the
//! one whose notice offers Unsubscribe for that). Each is the SDK's own call through the core
//! (`cera_core::sender_actions`), one request to Proton as it makes it.
//!
//! - **Report Phishing…** asks first, since it sends the message to Proton and cannot be taken back: it moves the
//!   message to Spam, and Proton's team gets its body.
//! - **Block Sender…** asks first, then Undo (Ctrl+Z, the toast) unblocks again; Preferences, Accounts lists them.
//! - **Unsubscribe** asks the list's own link at once and says so; it cannot be taken back.
//! - **Not Spam** (the notice's button) moves the message to the Inbox and tells Proton, which allows the sender.
//! - **Send Read Receipt** (the notice's button, `cera_core::read_receipt`) sends the receipt the sender asked for.

use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use cera_core::bodies::Notice;
use cera_core::core::OpenAccount;

use crate::again::{Again, What};
use crate::mail_window::MailWindow;
use crate::tasks;
use crate::triage::{self, Undo};

/// A notice's button that changes something at Proton: its words, and what it does (the window, the account, the
/// message, and what shows the notices again once it is done).
pub type NoticeAct = fn(&MailWindow, &Arc<OpenAccount>, u64, Rc<dyn Fn()>);

/// The button of a notice that has an act of this module's: Not Spam on Proton's or the person's verdict, Unsubscribe
/// where the message offers it.
pub fn notice_button(notice: &Notice) -> Option<(&'static str, NoticeAct)> {
    match notice {
        Notice::Phishing { .. } | Notice::Spam { .. } => Some((cera_core::reading::NoticeAct::NotSpam.title(), not_spam)),
        Notice::Unsubscribe { already: false } => Some((cera_core::reading::NoticeAct::Unsubscribe.title(), unsubscribe_notice)),
        Notice::ReadReceipt { sent: false } => Some((cera_core::reading::NoticeAct::SendReadReceipt.title(), read_receipt_notice)),
        _ => None,
    }
}

/// Asks first with a dialog that has one destructive answer; `then` runs on it.
fn ask(window: &MailWindow, title: &str, text: &str, answer: &str, then: impl Fn() + 'static) {
    let dialog = adw::AlertDialog::new(Some(title), Some(text));
    dialog.add_responses(&[("cancel", "_Cancel"), ("go", answer)]);
    dialog.set_response_appearance("go", adw::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");
    dialog.connect_response(None, move |_, response| {
        if response == "go" {
            then();
        }
    });
    dialog.present(Some(window.window()));
}

/// Report Phishing…: asks, then moves the message shown to Spam and reports it.
pub fn report_phishing(window: &MailWindow) {
    let Some((account, id)) = window.shown_message() else { return };
    let target = window.clone();
    let (title, words, confirm) = cera_core::sender_actions::REPORT_PHISHING_ASKS;
    ask(
        window,
        title,
        words,
        confirm,
        move || {
            let (window, account) = (target.clone(), Arc::clone(&account));
            leave_list(&window);
            tasks::run(async move { account.report_phishing(id).await }, move |reported| match reported {
                Ok(pending) => {
                    window.toast(cera_core::sender_actions::REPORTED);
                    triage::hear(&window, pending);
                }
                Err(error) => window.toast(&format!("Could not report the message: {error}")),
            });
        },
    );
}

/// The rows selected leave the list with the message moved to Spam, and the next row is selected, as after any move.
fn leave_list(window: &MailWindow) {
    if let Some(selection) = triage::selection(window) {
        triage::leaving(window, &selection.keys);
    }
}

/// Block Sender…: asks, then blocks the address of the message shown; Undo unblocks it.
pub fn block_sender(window: &MailWindow) {
    let Some((account, id)) = window.shown_message() else { return };
    let target = window.clone();
    tasks::run(
        {
            let account = Arc::clone(&account);
            async move { account.sender_of(id).await }
        },
        move |sender| {
            let sender = match sender {
                Ok(sender) => sender,
                Err(error) => return target.toast(&format!("Could not read the sender: {error}")),
            };
            let (window, address) = (target.clone(), sender.address.clone());
            let (title, words, confirm) = cera_core::sender_actions::block_asks(&sender);
            ask(
                &target,
                title,
                &words,
                confirm,
                move || {
                    let (window, account, address) = (window.clone(), Arc::clone(&account), address.clone());
                    let taken = address.clone();
                    tasks::run(
                        {
                            let account = Arc::clone(&account);
                            async move { account.block_sender(&taken).await }
                        },
                        move |blocked| match blocked {
                            Ok(pending) => {
                                window.push_undo(Undo::Again(Again::new(account, What::Unblock { address: address.clone() })));
                                window.toast_with_undo(&cera_core::sender_actions::blocked_words(&address));
                                triage::hear(&window, vec![pending]);
                            }
                            Err(error) => window.toast(&format!("Could not block the sender: {error}")),
                        },
                    );
                },
            );
        },
    );
}

/// Unsubscribe: from the message whose notice offers it.
pub fn unsubscribe(window: &MailWindow) {
    let Some((account, id)) = window.unsubscribable() else { return };
    let none: Rc<dyn Fn()> = Rc::new(|| {});
    unsubscribe_notice(window, &account, id, none);
}

fn unsubscribe_notice(window: &MailWindow, account: &Arc<OpenAccount>, id: u64, reload: Rc<dyn Fn()>) {
    let (window, account) = (window.clone(), Arc::clone(account));
    window.toast(cera_core::reading::UNSUBSCRIBING);
    tasks::run(async move { account.unsubscribe(id).await }, {
        let window = window.clone();
        move |started| match started {
            Ok(pending) => {
                tasks::run(async move { pending.done(std::time::Duration::from_secs(60)).await }, move |done| match done {
                    Ok(()) => {
                        window.toast(cera_core::reading::UNSUBSCRIBED);
                        reload();
                    }
                    Err(error) => window.toast(&cera_core::reading::unsubscribe_failed(&error)),
                });
            }
            Err(error) => window.toast(&cera_core::reading::unsubscribe_failed(&error)),
        }
    });
}

/// Send Read Receipt, on the notice of a message that asks for one (D-0058): one request, sent only on this press;
/// the notice then says it is sent.
fn read_receipt_notice(window: &MailWindow, account: &Arc<OpenAccount>, id: u64, reload: Rc<dyn Fn()>) {
    let (window, account) = (window.clone(), Arc::clone(account));
    tasks::run(async move { account.send_read_receipt(id).await }, move |sent| match sent {
        Ok(()) => {
            window.toast(cera_core::read_receipt::SENT);
            reload();
        }
        Err(error) => window.toast(&cera_core::read_receipt::failed(&error)),
    });
}

/// Not Spam, on the notice of a verdict: the message to the Inbox, and Proton told, which allows its sender.
fn not_spam(window: &MailWindow, account: &Arc<OpenAccount>, id: u64, reload: Rc<dyn Fn()>) {
    let (window, account) = (window.clone(), Arc::clone(account));
    tasks::run(async move { account.not_spam(&[id]).await }, move |moved| match moved {
        Ok(pending) => {
            window.toast("Moved to the Inbox. Proton allows this sender from now on");
            triage::hear(&window, pending);
            reload();
        }
        Err(error) => window.toast(&format!("Could not mark the message as not spam: {error}")),
    });
}
