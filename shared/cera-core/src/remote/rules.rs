//! An account's Mail Rules forms through the core process (`cera_core::rules`; docs/design/mac.md, 3.6): the form an app
//! opens as a view ([`View::Rules`](cera_wire::views::View::Rules)) is read from the store and, for the filters and the
//! auto-reply, from Proton once (as GNOME's Preferences reads them), kept here while the view is open, shown as rows
//! and changed through [`cera_wire::messages::ToCore::Change`] by the row's setting (`rules/<session>/<key>`). What a
//! form does at Proton is `OpenAccount`'s, the same calls GNOME's Preferences makes, one request for each act
//! (`tests/core/guard.rs`); the forms' words and rules are `cera_core::rules`.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};

use cera_wire::frame::Frame;
use cera_wire::messages::{Outcome, Value, ViewId};
use cera_wire::views::{Rows, SettingsRow, ViewChanges};
use tokio::sync::{mpsc, watch};

use super::commands::Ran;
use super::{Inner, Served};
use crate::core::OpenAccount;
use crate::filters::{FilterRefusal, targets};
use crate::mail::MailError;
use crate::commands::Platform;
use crate::places::Kind as PlaceKind;
use crate::rules::{Form, Kind, blocked, copy, filters, places, reply, signatures};

/// The forms open, by the number the app gave each.
#[derive(Default)]
pub(super) struct Sessions(Mutex<HashMap<u64, Arc<Session>>>);

struct Session {
    user: String,
    state: tokio::sync::Mutex<State>,
    rows: watch::Sender<Vec<SettingsRow>>,
}

struct State {
    form: Form,
    open: Arc<OpenAccount>,
}

/// Takes the session out of the registry when the view ends.
struct Registered<'a>(&'a Sessions, u64);

impl Drop for Registered<'_> {
    fn drop(&mut self) {
        self.0.0.lock().unwrap_or_else(PoisonError::into_inner).remove(&self.1);
    }
}

impl Sessions {
    fn get(&self, session: u64) -> Option<Arc<Session>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).get(&session).cloned()
    }

    fn of_account(&self, user: &str) -> Vec<(u64, Arc<Session>)> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).iter().filter(|(_, session)| session.user == user).map(|(number, session)| (*number, Arc::clone(session))).collect()
    }
}

fn open_of(inner: &Inner, account: &str) -> Result<Arc<OpenAccount>, String> {
    let accounts = inner.accounts.borrow();
    match accounts.iter().find(|served: &&Served| served.account.user_id == account) {
        Some(served) => served.open.clone().ok_or_else(|| crate::tray::sign_in_words(&served.label)),
        None => Err("Cera has no such account.".to_owned()),
    }
}

/// A form with nothing to show but why.
fn said_rows(words: &str) -> Vec<SettingsRow> {
    let mut rows = crate::rules::Rows::new(0);
    rows.said("said", words);
    rows.finish()
}

/// The form `what` for the account, read from the store and, where it must be, from Proton.
async fn read(inner: &Inner, open: &Arc<OpenAccount>, kind: Kind, id: Option<&str>) -> Result<Form, String> {
    match kind {
        Kind::CopyOn => super::sync::read_on(inner, open).await,
        Kind::CopyOff => super::sync::read_off(inner, open).await,
        Kind::Folders => read_folders(open).await.map(|list| Form::Folders(Box::new(list))),
        Kind::Place => {
            let id = id.and_then(|id| id.parse::<u64>().ok()).ok_or("That folder or label is gone.")?;
            read_editor(open, Some(id), PlaceKind::Folder).await
        }
        Kind::NewFolder => read_editor(open, None, PlaceKind::Folder).await,
        Kind::NewLabel => read_editor(open, None, PlaceKind::Label).await,
        Kind::Blocked => {
            let (list, unread) = match open.blocked_senders().await {
                Ok(list) => (list, None),
                Err(error) => (Vec::new(), Some(error.to_string())),
            };
            Ok(Form::Blocked(blocked::Blocked { list, unread }))
        }
        Kind::Signatures => Ok(Form::Signatures(signatures::Signatures { list: open.address_signatures().await.map_err(|error| error.to_string())? })),
        Kind::Signature => {
            let all = open.address_signatures().await.map_err(|error| error.to_string())?;
            let found = all.into_iter().find(|address| Some(address.address_id.as_str()) == id).ok_or("That address is gone.")?;
            Ok(Form::Signature(signatures::Signature::new(found)))
        }
        Kind::AutoReply => {
            let paid = open.paid_mail().await.unwrap_or(false);
            let kept = open.auto_reply().await.map_err(|error| reply::not_read_words(&error.to_string()))?;
            let zone = crate::settings_page::system_zone().unwrap_or_else(|| "UTC".to_owned());
            Ok(Form::Reply(Box::new(reply::Reply::new(kept, paid, &zone, jiff::Timestamp::now()))))
        }
        Kind::Filters | Kind::Filter | Kind::Sieve => {
            let list = read_list(open).await?;
            let found = match (kind, id) {
                (Kind::Filters, _) | (_, None) => None,
                (_, Some(id)) => Some(list.filter(id).cloned().ok_or(FilterRefusal::Gone.to_string())?),
            };
            Ok(match kind {
                Kind::Filters => Form::Filters(Box::new(list)),
                Kind::Filter => Form::Filter(Box::new(filters::Builder::new(found.as_ref(), &list))),
                _ => Form::Sieve(filters::Script::new(found.as_ref(), &list)),
            })
        }
    }
}

/// The account's folders and labels and whether its folders are coloured, from the store (no request).
async fn read_folders(open: &Arc<OpenAccount>) -> Result<places::List, String> {
    let (use_colours, inherit) = open.folder_colours().await;
    let places = open.own_places().await.map_err(|error| places::not_read_words(&error.to_string()))?;
    Ok(places::List { places, use_colours, inherit, platform: Platform::Mac })
}

/// The editor of the folder or label `id`, or of a new one of `kind`.
async fn read_editor(open: &Arc<OpenAccount>, id: Option<u64>, kind: PlaceKind) -> Result<Form, String> {
    let all = open.own_places().await.map_err(|error| places::not_read_words(&error.to_string()))?;
    let Some(id) = id else { return Ok(Form::Place(Box::new(places::Editor::new(kind, all, Platform::Mac)))) };
    fn find(list: &[crate::places::Place], id: u64) -> Option<&crate::places::Place> {
        list.iter().find_map(|place| if place.id == id { Some(place) } else { find(&place.children, id) })
    }
    let place = find(&all.folders, id).or_else(|| find(&all.labels, id)).cloned().ok_or("That folder or label is gone.")?;
    let messages = open.messages_in(id).await.unwrap_or(0);
    Ok(Form::Place(Box::new(places::Editor::of(&place, all, messages, Platform::Mac))))
}

/// The filters page's list: Proton's filters (kept a few minutes), the plan and the account's folders and labels.
async fn read_list(open: &Arc<OpenAccount>) -> Result<filters::List, String> {
    let paid = open.paid_mail().await.unwrap_or(false);
    let places = open.places().await;
    let list = open.filters().await.map_err(|error| filters::not_read_words(&error.to_string()))?;
    let (folders, labels) = places.as_ref().map(targets).unwrap_or_default();
    Ok(filters::List { filters: list, paid, folders, labels })
}

/// Feeds the form `session` to one subscription: read, kept until the view ends, shown as rows.
pub(super) async fn subscribe(
    inner: Arc<Inner>,
    view: ViewId,
    session: u64,
    what: String,
    account: String,
    id: Option<String>,
    out: mpsc::Sender<Frame>,
) {
    let made = async {
        let kind = Kind::of(&what).ok_or_else(|| format!("Cera has no form {what}."))?;
        let open = open_of(&inner, &account)?;
        let form = read(&inner, &open, kind, id.as_deref()).await?;
        Ok::<_, String>((form, open))
    }
    .await;
    let (rows, state) = match made {
        Ok((form, open)) => (form.rows(session), Some(State { form, open })),
        Err(words) => (said_rows(&words), None),
    };
    let (sender, current) = watch::channel(rows);
    // Registered for as long as this task lives: the view closing aborts it, and the form goes with it.
    let _kept = state.map(|state| {
        let held = Arc::new(Session { user: account.clone(), state: tokio::sync::Mutex::new(state), rows: sender.clone() });
        inner.rules.0.lock().unwrap_or_else(PoisonError::into_inner).insert(session, held);
        Registered(&inner.rules, session)
    });
    super::views::feed(view, current, |rows| Some(rows.clone()), Rows::Settings, ViewChanges::Settings, out).await;
    drop(sender);
}

fn refused(words: impl Into<String>) -> Ran {
    Ran { outcome: Outcome::Refused { words: words.into() }, pending: Vec::new() }
}

fn done() -> Ran {
    Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() }
}

/// One change of a form's control or press of its button: `key` the control's, `part` the slot's (a time's hours), the
/// value the person's.
pub(super) async fn change(inner: &Inner, session: u64, key: &str, part: Option<&str>, value: Value) -> Ran {
    let Some(held) = inner.rules.get(session) else { return refused("That form is not open.") };
    let key = match part {
        Some(part) if !part.is_empty() => format!("{key}/{part}"),
        _ => key.to_owned(),
    };
    let ran = {
        let mut guard = held.state.lock().await;
        let state = &mut *guard;
        let open = Arc::clone(&state.open);
        let ran = match &mut state.form {
            Form::Blocked(form) => blocked_change(form, &open, &key).await,
            Form::Signatures(_) => refused("That is not a control of this form."),
            Form::Signature(form) => signature_change(form, &open, &key, &value).await,
            Form::Reply(form) => reply_change(form, &open, &key, &value).await,
            Form::Filters(form) => filters_change(form, &open, &key, &value).await,
            Form::Filter(form) => builder_change(form, &open, &key, &value).await,
            Form::Sieve(form) => script_change(form, &open, &key, &value).await,
            Form::CopyOn(form) => copy_on_change(inner, form, &open, &key, &value),
            Form::CopyOff(_) => copy_off_change(inner, &open, &key),
            Form::Folders(list) => folders_change(list, &open, &key, &value).await,
            Form::Place(editor) => place_change(editor, &open, &key, &value).await,
        };
        held.rows.send_replace(state.form.rows(session));
        ran
    };
    // A filter saved changes what the filters list shows: it reads again from what the core kept (Proton's answer to
    // each change is kept in the list at once, so this asks nothing).
    if key == "save" && matches!(ran.outcome, Outcome::Done { .. }) {
        refresh_lists(inner, &held.user, session).await;
    }
    // A folder or label made, changed or deleted changes what the folders' list shows.
    if matches!(ran.outcome, Outcome::Done { .. }) && matches!(key.as_str(), "save" | "delete") && held.state.lock().await.form.is_place() {
        refresh_folders(inner, &held.user, session).await;
    }
    ran
}

/// The filters lists open for the account, except `except`, read again from what the core kept.
async fn refresh_lists(inner: &Inner, user: &str, except: u64) {
    for (number, other) in inner.rules.of_account(user) {
        if number == except {
            continue;
        }
        let Ok(mut state) = other.state.try_lock() else { continue };
        let open = Arc::clone(&state.open);
        let Form::Filters(list) = &mut state.form else { continue };
        if let Ok(read) = open.filters().await {
            list.filters = read;
        }
        other.rows.send_replace(state.form.rows(number));
    }
}

/// The folders' lists open for the account, except `except`, read again from the store.
async fn refresh_folders(inner: &Inner, user: &str, except: u64) {
    for (number, other) in inner.rules.of_account(user) {
        if number == except {
            continue;
        }
        let Ok(mut state) = other.state.try_lock() else { continue };
        let open = Arc::clone(&state.open);
        let Form::Folders(list) = &mut state.form else { continue };
        if let Ok(read) = read_folders(&open).await {
            **list = read;
        }
        other.rows.send_replace(state.form.rows(number));
    }
}

/// Back Up and Copy: the answer of the preview. The backups and the bond run in the core process from here.
fn copy_on_change(inner: &Inner, form: &mut copy::TurnOn, open: &Arc<OpenAccount>, key: &str, value: &Value) -> Ran {
    if key == "save" {
        return super::sync::turn_on(inner, &open.user_id, form.own);
    }
    match form.set(key, value) {
        Ok(()) => done(),
        Err(words) => refused(words),
    }
}

/// Keep Them as Ordinary Cards or Remove the Copies: the answer of Turn Off's question.
fn copy_off_change(inner: &Inner, open: &Arc<OpenAccount>, key: &str) -> Ran {
    match copy::TurnOff::leave_of(key) {
        Some(leave) => super::sync::turn_off(inner, &open.user_id, leave),
        None => refused("That is not a control of this form."),
    }
}

/// Use Folder Colours or Inherit Colour from Parent Folder: one request for a value that differs, none for the value it
/// has; the form shows what is kept, so a refusal leaves the switch as it was.
async fn folders_change(list: &mut places::List, open: &Arc<OpenAccount>, key: &str, value: &Value) -> Ran {
    let (inherit, on) = match places::List::switch_of(key, value) {
        Ok(found) => found,
        Err(words) => return refused(words),
    };
    match open.set_folder_colour(inherit, on).await {
        Ok(()) => {
            if let Ok(read) = read_folders(open).await {
                *list = read;
            }
            done()
        }
        Err(error) => refused(places::not_changed_words(&error.to_string())),
    }
}

/// Save, or Delete, of a folder's or label's editor: one request each.
async fn place_change(editor: &mut places::Editor, open: &Arc<OpenAccount>, key: &str, value: &Value) -> Ran {
    match key {
        "save" => {
            if let Some(problem) = editor.problem() {
                return refused(problem);
            }
            let (name, hex) = (editor.name.trim().to_owned(), editor.colour_hex());
            let label = editor.kind == PlaceKind::Label;
            let saved = match editor.id {
                Some(id) => open.change_place(id, &name, &hex, editor.parent).await.map(|pending| pending.into_iter().collect::<Vec<_>>()),
                None if label => open.create_label(&name, &hex).await.map(|created| vec![created.pending]),
                None => open.create_folder(&name, &hex, editor.parent, true).await.map(|created| vec![created.pending]),
            };
            match saved {
                Ok(pending) => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: pending.into_iter().map(|pending| (Arc::clone(open), pending)).collect() },
                Err(error) => refused(places::not_saved_words(&error.to_string())),
            }
        }
        "delete" => {
            let Some(id) = editor.id else { return refused("Nothing to delete.") };
            match open.delete_place(id).await {
                Ok(pending) => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: vec![(Arc::clone(open), pending)] },
                Err(error) => refused(places::not_deleted_words(&error.to_string())),
            }
        }
        other => match editor.set(other, value) {
            Ok(()) => done(),
            Err(words) => refused(words),
        },
    }
}

async fn blocked_change(form: &mut blocked::Blocked, open: &Arc<OpenAccount>, key: &str) -> Ran {
    let Some(address) = blocked::Blocked::unblock_of(key) else { return refused("That is not a control of this form.") };
    match open.unblock(address).await {
        Ok(pending) => {
            form.without(address);
            Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: vec![(Arc::clone(open), pending)] }
        }
        Err(error) => refused(blocked::not_unblocked_words(address, &error.to_string())),
    }
}

async fn signature_change(form: &mut signatures::Signature, open: &Arc<OpenAccount>, key: &str, value: &Value) -> Ran {
    if key != "save" {
        return match form.set(key, value) {
            Ok(()) => done(),
            Err(words) => refused(words),
        };
    }
    let html = form.html();
    match open.set_address_signature(&form.address.address_id, &html).await {
        Ok(()) => {
            form.address.html = html;
            done()
        }
        Err(error) => refused(signatures::not_saved_words(&error.to_string())),
    }
}

async fn reply_change(form: &mut reply::Reply, open: &Arc<OpenAccount>, key: &str, value: &Value) -> Ran {
    match key {
        "on" => {
            let Value::Switch(on) = value else { return refused("That control is a switch.") };
            if *on && !form.paid {
                // The web app's refusal, in its words; the switch stays off.
                return refused(reply::PAID_REFUSAL);
            }
            if !*on && form.kept.enabled {
                // Turning off an auto-reply that is on saves at once; the switch stays on if Proton refuses.
                return match open.set_auto_reply(&form.off()).await {
                    Ok(saved) => {
                        form.kept = saved;
                        form.on = false;
                        done()
                    }
                    Err(error) => refused(reply::not_turned_off_words(&error.to_string())),
                };
            }
            form.on = *on;
            done()
        }
        "save" => {
            let reply = match form.reply() {
                Ok(reply) => reply,
                Err(words) => return refused(words),
            };
            match open.set_auto_reply(&reply).await {
                Ok(saved) => {
                    form.kept = saved;
                    done()
                }
                Err(error) => refused(reply::not_saved_words(&error.to_string())),
            }
        }
        other => match form.set(other, value) {
            Ok(()) => done(),
            Err(words) => refused(words),
        },
    }
}

async fn filters_change(list: &mut filters::List, open: &Arc<OpenAccount>, key: &str, value: &Value) -> Ran {
    use filters::Act;
    let Some(act) = Act::of(key) else { return refused("That is not a control of this form.") };
    match act {
        Act::Toggle(id) => {
            let Value::Switch(on) = value else { return refused("That control is a switch.") };
            match open.set_filter_enabled(&id, *on).await {
                Ok(changed) => {
                    list.replace(changed);
                    done()
                }
                Err(error) => refused(filters::refused_words(&error, "The filter could not be changed")),
            }
        }
        Act::Up(id) | Act::Down(id) => {
            let up = key.ends_with("/up");
            let Some(ids) = list.reordered(&id, up) else { return done() };
            match open.order_filters(&ids).await {
                Ok(ordered) => {
                    list.filters = ordered;
                    done()
                }
                Err(error) => refused(filters::refused_words(&error, "The filters could not be ordered")),
            }
        }
        Act::Apply(id) => match open.apply_filter(&id).await {
            Ok(()) => Ran { outcome: Outcome::Done { changed: Vec::new() }, pending: Vec::new() },
            Err(error) => refused(filters::refused_words(&error, "The filter could not be applied")),
        },
        Act::Delete(id) => match open.delete_filter(&id).await {
            Ok(()) => {
                list.filters.retain(|filter| filter.id != id);
                done()
            }
            Err(error) => refused(filters::refused_words(&error, "The filter could not be deleted")),
        },
    }
}

async fn builder_change(form: &mut filters::Builder, open: &Arc<OpenAccount>, key: &str, value: &Value) -> Ran {
    if key != "save" {
        return match form.set(key, value) {
            Ok(()) => done(),
            Err(words) => refused(words),
        };
    }
    if let Some(problem) = form.problem() {
        return refused(problem.to_string());
    }
    let (name, simple) = (form.name(), form.simple());
    let saved = match &form.id {
        Some(id) => open.update_filter(id, &name, &simple).await,
        None => open.create_filter(&name, &simple).await,
    };
    match saved {
        Ok(_) => done(),
        Err(error) => refused(filters::refused_words(&error, "The filter could not be saved")),
    }
}

async fn script_change(form: &mut filters::Script, open: &Arc<OpenAccount>, key: &str, value: &Value) -> Ran {
    if key != "save" {
        return match form.set(key, value) {
            Ok(()) => done(),
            Err(words) => refused(words),
        };
    }
    if let Some(problem) = form.problem() {
        return refused(problem.to_string());
    }
    let (name, script) = (form.name(), form.script().to_owned());
    let saved = match &form.id {
        Some(id) => open.update_sieve_filter(id, &name, &script).await,
        None => open.create_sieve_filter(&name, &script).await,
    };
    match saved {
        Ok(_) => done(),
        Err(MailError::Filter(FilterRefusal::Sieve(found))) => {
            let words = FilterRefusal::Sieve(found.clone()).to_string();
            form.found(found);
            refused(words)
        }
        Err(error) => refused(filters::refused_words(&error, "The filter could not be saved")),
    }
}
