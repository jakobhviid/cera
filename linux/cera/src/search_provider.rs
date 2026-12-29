//! GNOME Shell's search (DESIGN.md, "The desktop's integration"): `org.gnome.Shell.SearchProvider2` on the
//! application's own bus connection, at [`PATH`], which `linux/packaging/dev.hviid.Cera.search-provider.ini` names to
//! the Shell. Contacts, events and messages by subject and sender, five rows at most, from each account's store alone
//! (`cera_core::desktop_search`): nothing typed in the overview asks Proton anything. It answers while Cera runs; with
//! Cera not running the Shell shows nothing of it, since the provider has no D-Bus activation of its own. A row
//! clicked opens in its window, the same actions the notifications use; Cera's icon in the results opens Go To with
//! the words.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use cera_core::calendar::shown::Shown;
use cera_core::desktop_search::{self, Item, Kind, Opens};
use gtk::{gio, glib};

use crate::model::Model;
use crate::tasks;

/// Where the provider is on the application's connection; the `.ini` file's `ObjectPath`.
pub const PATH: &str = "/dev/hviid/Cera/SearchProvider";

/// How long what was gathered from the stores answers the overview before it is gathered again: one search's
/// keystrokes read the stores once.
const KEPT_FOR: Duration = Duration::from_secs(30);

const INTERFACE: &str = r#"
<node>
  <interface name="org.gnome.Shell.SearchProvider2">
    <method name="GetInitialResultSet">
      <arg type="as" name="terms" direction="in"/>
      <arg type="as" name="results" direction="out"/>
    </method>
    <method name="GetSubsearchResultSet">
      <arg type="as" name="previous_results" direction="in"/>
      <arg type="as" name="terms" direction="in"/>
      <arg type="as" name="results" direction="out"/>
    </method>
    <method name="GetResultMetas">
      <arg type="as" name="identifiers" direction="in"/>
      <arg type="aa{sv}" name="metas" direction="out"/>
    </method>
    <method name="ActivateResult">
      <arg type="s" name="identifier" direction="in"/>
      <arg type="as" name="terms" direction="in"/>
      <arg type="u" name="timestamp" direction="in"/>
    </method>
    <method name="LaunchSearch">
      <arg type="as" name="terms" direction="in"/>
      <arg type="u" name="timestamp" direction="in"/>
    </method>
  </interface>
</node>
"#;

/// What the provider holds: the model once the core is open, and the rows gathered last with when.
#[derive(Default)]
struct Provider {
    model: RefCell<Option<std::rc::Weak<Model>>>,
    gathered: RefCell<Option<(Instant, Rc<Vec<Item>>)>>,
}

thread_local! {
    static PROVIDER: Rc<Provider> = Rc::new(Provider::default());
}

/// Puts the provider on the application's bus connection; once, at startup. Until [`start`] gives it the core it
/// finds nothing.
pub fn register(app: &adw::Application) {
    let Some(connection) = app.dbus_connection() else { return };
    let info = match gio::DBusNodeInfo::for_xml(INTERFACE) {
        Ok(node) => node.lookup_interface("org.gnome.Shell.SearchProvider2"),
        Err(error) => {
            tracing::warn!(%error, "the search provider's interface could not be read");
            return;
        }
    };
    let Some(info) = info else { return };
    let registered = connection
        .register_object(PATH, &info)
        .method_call(|_, _, _, _, method, parameters, invocation| answer(method, &parameters, invocation))
        .build();
    if let Err(error) = registered {
        tracing::warn!(%error, "the search provider could not be put on the bus");
    }
}

/// Gives the provider the open core, for its stores.
pub fn start(model: &Rc<Model>) {
    PROVIDER.with(|provider| {
        provider.model.replace(Some(Rc::downgrade(model)));
        provider.gathered.replace(None);
    });
}

fn answer(method: &str, parameters: &glib::Variant, invocation: gio::DBusMethodInvocation) {
    match method {
        "GetInitialResultSet" => {
            let terms = parameters.child_value(0).get::<Vec<String>>().unwrap_or_default();
            results(terms, invocation);
        }
        "GetSubsearchResultSet" => {
            let terms = parameters.child_value(1).get::<Vec<String>>().unwrap_or_default();
            results(terms, invocation);
        }
        "GetResultMetas" => {
            let ids = parameters.child_value(0).get::<Vec<String>>().unwrap_or_default();
            metas(ids, invocation);
        }
        "ActivateResult" => {
            if let Some(opens) = parameters.child_value(0).get::<String>().as_deref().and_then(Opens::read) {
                activate(&opens);
            }
            invocation.return_value(None);
        }
        "LaunchSearch" => {
            let terms = parameters.child_value(0).get::<Vec<String>>().unwrap_or_default();
            if let Some(app) = gio::Application::default() {
                app.activate_action("go-to", Some(&terms.join(" ").to_variant()));
            }
            invocation.return_value(None);
        }
        _ => invocation.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", method),
    }
}

/// The rows for `terms`, five at most, from the stores (gathered again when what was kept is old).
fn results(terms: Vec<String>, invocation: gio::DBusMethodInvocation) {
    with_items(move |items| {
        let ids: Vec<String> =
            desktop_search::matches(&items, &terms, jiff::Timestamp::now()).iter().map(|item| item.opens.id()).collect();
        invocation.return_value(Some(&(ids,).to_variant()));
    });
}

/// Each row's name, second line and icon, for the IDs given; an ID no longer gathered is left out.
fn metas(ids: Vec<String>, invocation: gio::DBusMethodInvocation) {
    with_items(move |items| {
        let labels = account_labels();
        let several = labels.len() > 1;
        let metas: Vec<glib::VariantDict> = ids
            .iter()
            .filter_map(|id| items.iter().find(|item| item.opens.id() == *id))
            .map(|item| {
                let meta = glib::VariantDict::new(None);
                meta.insert("id", item.opens.id());
                meta.insert("name", item.title.as_str());
                let account = labels.iter().find(|(user_id, _)| *user_id == item.user_id).map(|(_, label)| label.as_str());
                meta.insert("description", description(item, several.then_some(account).flatten()));
                // A themed icon's string form is its name (`g_icon_to_string`).
                meta.insert("gicon", icon(item.kind));
                meta
            })
            .collect();
        let metas: Vec<glib::Variant> = metas.iter().map(glib::VariantDict::end).collect();
        let array = glib::Variant::array_from_iter_with_type(glib::VariantTy::VARDICT, metas);
        invocation.return_value(Some(&glib::Variant::tuple_from_iter([array])));
    });
}

/// Each open account's user ID and label, for the second line of a row with two or more accounts.
pub(crate) fn account_labels() -> Vec<(String, String)> {
    PROVIDER
        .with(|provider| provider.model())
        .map(|model| model.open_accounts().iter().map(|(account, _)| (account.user_id.clone(), crate::model::label(account))).collect())
        .unwrap_or_default()
}

impl Provider {
    fn model(&self) -> Option<Rc<Model>> {
        self.model.borrow().as_ref().and_then(std::rc::Weak::upgrade)
    }
}

/// Runs `then` with every open account's rows: those kept while fresh, else read again from the stores (no request).
pub(crate) fn with_items(then: impl FnOnce(Rc<Vec<Item>>) + 'static) {
    let (kept, model) = PROVIDER.with(|provider| {
        let kept = provider.gathered.borrow().as_ref().filter(|(at, _)| at.elapsed() < KEPT_FOR).map(|(_, items)| Rc::clone(items));
        (kept, provider.model())
    });
    if let Some(items) = kept {
        return then(items);
    }
    let Some(model) = model else { return then(Rc::new(Vec::new())) };
    let accounts = model.open_accounts();
    let shown = cera_linux::paths::paths().map(|paths| Shown::load(&paths.data.join(cera_core::calendar::shown::FILE))).unwrap_or_default();
    let names = crate::card_names::get();
    tasks::run(
        async move {
            let (zone, now) = (jiff::tz::TimeZone::system(), jiff::Timestamp::now());
            let mut items = Vec::new();
            for (_, open) in accounts {
                match open.desktop_items(&shown, &zone, now, &names).await {
                    Ok(found) => items.extend(found),
                    Err(error) => tracing::info!(%error, "an account's rows for the desktop's search could not be read"),
                }
            }
            items
        },
        move |items| {
            let items = Rc::new(items);
            PROVIDER.with(|provider| provider.gathered.replace(Some((Instant::now(), Rc::clone(&items)))));
            then(items);
        },
    );
}

/// A row's second line: a contact's address, an event's day and time, a message's sender and day; with two or more
/// accounts, the account's label after it.
pub(crate) fn description(item: &Item, account: Option<&str>) -> String {
    let when = item.at.and_then(|at| glib::DateTime::from_unix_local(at).ok());
    let mut parts: Vec<String> = Vec::new();
    match item.kind {
        Kind::Contact => parts.push(item.detail.clone()),
        Kind::Event => {
            if let Some(when) = &when {
                let day = when.format("%a %-d %b").map(|day| day.to_string()).unwrap_or_default();
                parts.push(if item.all_day { day } else { format!("{day}, {}", crate::clock::clock_of(when)) });
            }
        }
        Kind::Message => {
            parts.push(item.detail.clone());
            if let Some(day) = when.as_ref().and_then(|when| when.format("%-d %b %Y").ok()) {
                parts.push(day.to_string());
            }
        }
    }
    parts.extend(account.map(str::to_owned));
    parts.retain(|part| !part.is_empty());
    parts.join(" · ")
}

fn icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Contact => "avatar-default-symbolic",
        Kind::Event => "x-office-calendar-symbolic",
        Kind::Message => "mail-unread-symbolic",
    }
}

/// Opens what a row stands for in its window: the notifications' own actions for a message and an event, Show
/// Contact for a contact.
pub(crate) fn activate(opens: &Opens) {
    let Some(app) = gio::Application::default() else { return };
    match opens {
        Opens::Message { user_id, id } => app.activate_action("notification-open", Some(&(user_id.as_str(), *id).to_variant())),
        Opens::Event { user_id, calendar_id, event_id, start, all_day } => app.activate_action(
            "notification-event",
            Some(&(user_id.as_str(), calendar_id.as_str(), event_id.as_str(), *start, *all_day).to_variant()),
        ),
        Opens::Contact { address: Some(address) } => crate::contacts::show_address(address),
        Opens::Contact { address: None } => app.activate_action("contacts", None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interface_reads_as_the_shells_own() {
        let node = gio::DBusNodeInfo::for_xml(INTERFACE).expect("the interface reads");
        let interface = node.lookup_interface("org.gnome.Shell.SearchProvider2").expect("the Shell's interface");
        for method in ["GetInitialResultSet", "GetSubsearchResultSet", "GetResultMetas", "ActivateResult", "LaunchSearch"] {
            assert!(interface.lookup_method(method).is_some(), "{method}");
        }
    }
}
