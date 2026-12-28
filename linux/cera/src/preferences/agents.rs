//! Preferences, AI Agents (DESIGN.md, "Settings and Preferences"; ARCHITECTURE.md, "Cera for AI agents"): Allow AI
//! Agents, off until switched on, which starts and stops Cera's server for agents (`crate::mcp`); while it is on, a
//! switch per account for which accounts an agent sees, all off at first, and the command that adds Cera to an agent,
//! with Copy, and how many agents are connected. The switch is kept in `settings.json`
//! (`cera_core::preferences::Preferences::ai_agents`), the accounts in `ai-agents.json` (`cera_core::mcp::accounts`).

use adw::prelude::*;
use cera_core::settings_rows::{ACCESS, SettingId};
use gtk::glib;

use super::{Accounts, own_switch};

/// The page: the switch, then, while it is on, the accounts an agent sees and how to connect one.
pub fn page(accounts: &Accounts) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let access = adw::PreferencesGroup::builder()
        .title(ACCESS)
        .description(
            "An AI agent on this computer (an MCP client, such as Claude Code) can read the mail, calendars and contacts \
             of the accounts chosen below as Cera holds them, and look at Cera's windows. Nothing it does sends, moves, \
             deletes or changes anything, and nothing listens on the network.",
        )
        .build();
    let switch = own_switch(SettingId::AiAgents, |kept| kept.ai_agents, |kept, on| kept.ai_agents = on);
    access.add(&switch);
    page.add(&access);

    let seen = adw::PreferencesGroup::builder()
        .title("Accounts an Agent Sees")
        .description("Off at first. A picture of Cera's windows is offered only while every account is on, since a window may show any of them.")
        .build();
    let chosen = crate::mcp::agent_accounts();
    for held in accounts.iter() {
        let user_id = held.account.user_id.clone();
        let row = adw::SwitchRow::builder().title(held.label.as_str()).active(chosen.sees(&user_id)).build();
        row.set_widget_name("ai-agents-account");
        row.connect_active_notify(move |row| crate::mcp::set_seen(&user_id, row.is_active()));
        seen.add(&row);
    }
    if accounts.is_empty() {
        seen.add(&adw::ActionRow::builder().title("No account is signed in").sensitive(false).build());
    }
    page.add(&seen);

    let connect = adw::PreferencesGroup::builder()
        .title("Connecting an Agent")
        .description("Add Cera to the agent as a local (stdio) MCP server with this command. Each call that must ask Proton counts against a budget per account the size of a very active person's.")
        .build();
    let command = crate::mcp::command();
    let command_row = adw::ActionRow::builder().title("Command").subtitle(command.as_str()).subtitle_selectable(true).build();
    command_row.add_css_class("property");
    let copy = gtk::Button::builder().icon_name("edit-copy-symbolic").tooltip_text("Copy").valign(gtk::Align::Center).css_classes(["flat"]).build();
    copy.connect_clicked(move |button| {
        button.clipboard().set_text(&command);
        if let Some(root) = button.root().and_downcast::<adw::Window>()
            && let Some(toasts) = root.content().and_downcast::<adw::ToastOverlay>()
        {
            toasts.add_toast(adw::Toast::new("Command copied"));
        }
    });
    command_row.add_suffix(&copy);
    connect.add(&command_row);
    let count = gtk::Label::builder().label(connected_words(crate::mcp::connected())).css_classes(["dim-label"]).build();
    let connected = adw::ActionRow::builder().title("Agents Connected").build();
    connected.add_suffix(&count);
    connect.add(&connected);
    let weak = count.downgrade();
    crate::mcp::watch(move |agents| {
        if let Some(count) = weak.upgrade() {
            count.set_label(&connected_words(agents));
        }
    });
    page.add(&connect);

    // The rest shows while the switch is on.
    let shown = |on: bool, groups: &[&adw::PreferencesGroup]| groups.iter().for_each(|group| group.set_visible(on));
    shown(switch.is_active(), &[&seen, &connect]);
    switch.connect_active_notify(glib::clone!(
        #[weak]
        seen,
        #[weak]
        connect,
        move |switch| shown(switch.is_active(), &[&seen, &connect])
    ));
    page
}

/// How many agents are connected, in words.
fn connected_words(count: usize) -> String {
    match count {
        0 => "None".to_owned(),
        count => count.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn walk<T: IsA<gtk::Widget>>(widget: &gtk::Widget, found: &mut Vec<T>) {
        if let Some(row) = widget.downcast_ref::<T>() {
            found.push(row.clone());
        }
        let mut child = widget.first_child();
        while let Some(each) = child {
            walk(&each, found);
            child = each.next_sibling();
        }
    }

    /// The page has the switch Go To names, as kept now (off until switched on), and what follows it shows only while
    /// it is on.
    #[test]
    fn the_page_has_the_switch_go_to_names_and_the_rest_while_it_is_on() {
        crate::gtk_test::run("the_page_has_the_switch_go_to_names_and_the_rest_while_it_is_on", || {
            let page = page(&std::rc::Rc::new(Vec::new()));
            let mut switches: Vec<adw::SwitchRow> = Vec::new();
            walk(page.upcast_ref(), &mut switches);
            assert_eq!(switches.len(), 1, "no account signed in: the one switch");
            assert_eq!(switches[0].widget_name(), "ai-agents");
            assert_eq!(switches[0].title(), "Allow AI Agents");
            assert_eq!(switches[0].is_active(), crate::settings::get().ai_agents);
            let mut groups: Vec<adw::PreferencesGroup> = Vec::new();
            walk(page.upcast_ref(), &mut groups);
            assert_eq!(groups.len(), 3);
            let on = switches[0].is_active();
            assert!(groups[1..].iter().all(|group| group.is_visible() == on), "the accounts and the command follow the switch");
            let mut rows: Vec<adw::ActionRow> = Vec::new();
            walk(page.upcast_ref(), &mut rows);
            let command = rows.iter().find(|row| row.title() == "Command").expect("the command's row");
            assert!(command.subtitle().is_some_and(|line| line.ends_with(" --mcp")));
            assert!(!rows.iter().any(|row| row.subtitle().is_some_and(|line| line.contains("not built"))), "no line says the server waits");
        });
    }

    #[test]
    fn the_agents_connected_read_as_words() {
        assert_eq!(connected_words(0), "None");
        assert_eq!(connected_words(2), "2");
    }
}
