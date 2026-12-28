//! Preferences, AI Agents (DESIGN.md, "Settings and Preferences"; ROADMAP.md, "Cera for AI agents"): the one switch that
//! lets an AI agent on this computer reach Cera, off until switched on. The switch is Cera's own, kept in
//! `settings.json` (`cera_core::preferences::Preferences::ai_agents`); the server an agent connects to, its tools and
//! which accounts an agent sees are a package of their own and are not here yet, so with the switch on nothing is served.
//! The agents' budget (`cera_core::agents`) is the core's and stays with the server.

use adw::prelude::*;
use cera_core::settings_rows::{ACCESS, SettingId};

use super::own_switch;

/// The page: the switch, and a line saying what it waits for.
pub fn page() -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    let group = adw::PreferencesGroup::builder()
        .title(ACCESS)
        .description(
            "Cera's server for AI agents is not built yet. The switch is kept for it: while it is on, nothing is \
             served, and nothing leaves this computer.",
        )
        .build();
    group.add(&own_switch(SettingId::AiAgents, |kept| kept.ai_agents, |kept, on| kept.ai_agents = on));
    page.add(&group);
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The page has the one switch Go To names, as kept now (off until switched on).
    #[test]
    fn the_page_has_the_one_switch_go_to_names() {
        crate::gtk_test::run("the_page_has_the_one_switch_go_to_names", || {
            let page = page();
            let mut switches = Vec::new();
            fn walk(widget: &gtk::Widget, found: &mut Vec<adw::SwitchRow>) {
                if let Some(row) = widget.downcast_ref::<adw::SwitchRow>() {
                    found.push(row.clone());
                }
                let mut child = widget.first_child();
                while let Some(each) = child {
                    walk(&each, found);
                    child = each.next_sibling();
                }
            }
            walk(page.upcast_ref(), &mut switches);
            assert_eq!(switches.len(), 1);
            assert_eq!(switches[0].widget_name(), "ai-agents");
            assert_eq!(switches[0].title(), "Allow AI Agents");
            assert_eq!(switches[0].is_active(), crate::settings::get().ai_agents);
        });
    }
}
