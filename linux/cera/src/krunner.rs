//! KDE Plasma's KRunner (DESIGN.md, "The desktop's integration"): a D-Bus runner, `org.kde.krunner1`, beside GNOME
//! Shell's search provider on the application's own bus connection, at [`PATH`], which
//! `linux/packaging/dev.hviid.Cera.krunner.desktop` names to KRunner. The same rows as the Shell's, from the same
//! gathering and matching (`search_provider::with_items`, `cera_core::desktop_search::matches_query`): each account's
//! store alone, five rows at most, nothing asked of Proton however it is typed. It answers while Cera runs; with Cera
//! not running KRunner's call finds no owner of the name and the runner shows nothing, as the Shell's provider does.
//! A row picked opens in its window, as the notifications' actions do (`search_provider::activate`).
//!
//! Flatpak impact: none beyond the provider's. KRunner calls the app's own bus name, which the sandbox owns already, and
//! the runner's file is exported with the app (`share/krunner/dbusplugins`).

use adw::prelude::*;
use cera_core::desktop_search::{self, Item, Kind};
use gtk::{gio, glib};

use crate::search_provider::{account_labels, activate, description, with_items};

/// Where the runner is on the application's connection; the `.desktop` file's `X-Plasma-DBusRunner-Path`.
pub const PATH: &str = "/dev/hviid/Cera/KRunner";

/// KRunner's `QueryMatch::Type` for a row that is a likely answer, listed above plain possible matches.
const HELPER_MATCH: i32 = 70;

const INTERFACE: &str = r#"
<node>
  <interface name="org.kde.krunner1">
    <method name="Actions">
      <arg type="a(sss)" name="matches" direction="out"/>
    </method>
    <method name="Match">
      <arg type="s" name="query" direction="in"/>
      <arg type="a(sssida{sv})" name="matches" direction="out"/>
    </method>
    <method name="SetActivationToken">
      <arg type="s" name="token" direction="in"/>
    </method>
    <method name="Run">
      <arg type="s" name="matchId" direction="in"/>
      <arg type="s" name="actionId" direction="in"/>
    </method>
    <method name="Teardown"/>
  </interface>
</node>
"#;

/// Puts the runner on the application's bus connection; once, at startup, beside the search provider.
pub fn register(app: &adw::Application) {
    let Some(connection) = app.dbus_connection() else { return };
    let info = match gio::DBusNodeInfo::for_xml(INTERFACE) {
        Ok(node) => node.lookup_interface("org.kde.krunner1"),
        Err(error) => {
            tracing::warn!(%error, "the KRunner runner's interface could not be read");
            return;
        }
    };
    let Some(info) = info else { return };
    let registered = connection
        .register_object(PATH, &info)
        .method_call(|_, _, _, _, method, parameters, invocation| answer(method, &parameters, invocation))
        .build();
    if let Err(error) = registered {
        tracing::warn!(%error, "the KRunner runner could not be put on the bus");
    }
}

fn answer(method: &str, parameters: &glib::Variant, invocation: gio::DBusMethodInvocation) {
    match method {
        "Match" => {
            let query = parameters.child_value(0).get::<String>().unwrap_or_default();
            matched(query, invocation);
        }
        // No action beside a row's own (opening it).
        "Actions" => {
            let none: Vec<(String, String, String)> = Vec::new();
            invocation.return_value(Some(&(none,).to_variant()));
        }
        // KRunner gives the token for the window a pick shows just before `Run`, as the tray's click does: the next
        // window presented takes the focus with it, even from a minimized state, where Plasma would otherwise only
        // mark it as wanting attention.
        "SetActivationToken" => {
            if let Some(token) = parameters.child_value(0).get::<String>().filter(|token| !token.is_empty()) {
                crate::tray::focus_next_with(&token);
            }
            invocation.return_value(None);
        }
        "Run" => {
            let id = parameters.child_value(0).get::<String>().unwrap_or_default();
            if let Some(opens) = desktop_search::Opens::read(&id) {
                activate(&opens);
            }
            invocation.return_value(None);
        }
        "Teardown" => invocation.return_value(None),
        _ => invocation.return_dbus_error("org.freedesktop.DBus.Error.UnknownMethod", method),
    }
}

/// The rows for what was typed: five at most, from the stores (gathered again when what was kept is old).
fn matched(query: String, invocation: gio::DBusMethodInvocation) {
    with_items(move |items| {
        let found = desktop_search::matches_query(&items, &query, jiff::Timestamp::now());
        let labels = account_labels();
        let several = labels.len() > 1;
        let rows: Vec<glib::Variant> = found
            .iter()
            .enumerate()
            .map(|(position, item)| {
                let account = labels.iter().find(|(user_id, _)| *user_id == item.user_id).map(|(_, label)| label.as_str());
                row(item, position, several.then_some(account).flatten())
            })
            .collect();
        let array = glib::Variant::array_from_iter_with_type(glib::VariantTy::new("(sssida{sv})").expect("a valid type"), rows);
        invocation.return_value(Some(&glib::Variant::tuple_from_iter([array])));
    });
}

/// One row: its ID, its title, its icon, how sure, how relevant (in the order given), and its second line.
fn row(item: &Item, position: usize, account: Option<&str>) -> glib::Variant {
    let properties = glib::VariantDict::new(None);
    properties.insert("subtext", description(item, account));
    glib::Variant::tuple_from_iter([
        item.opens.id().to_variant(),
        item.title.to_variant(),
        icon(item.kind).to_variant(),
        HELPER_MATCH.to_variant(),
        relevance(position).to_variant(),
        properties.end(),
    ])
}

/// KRunner orders rows of one type by this, highest first: the order `matches` gave, which a runner must not shuffle.
fn relevance(position: usize) -> f64 {
    1.0 - position as f64 * 0.05
}

/// Names Breeze has (the theme Plasma's apps draw KRunner's rows with), not Adwaita's symbolic ones.
fn icon(kind: Kind) -> &'static str {
    match kind {
        Kind::Contact => "im-user",
        Kind::Event => "view-calendar",
        Kind::Message => "mail-unread",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_interface_reads_as_krunners_own() {
        let node = gio::DBusNodeInfo::for_xml(INTERFACE).expect("the interface reads");
        let interface = node.lookup_interface("org.kde.krunner1").expect("KRunner's interface");
        for method in ["Actions", "Match", "SetActivationToken", "Run", "Teardown"] {
            assert!(interface.lookup_method(method).is_some(), "{method}");
        }
    }

    #[test]
    fn rows_are_ranked_in_the_order_given() {
        assert!(relevance(0) > relevance(1) && relevance(1) > relevance(4));
        assert!(relevance(4) > 0.0);
    }
}
