// The menu bar item's check-only rows, from 8A and 8C: switches the core keeps as settings, which Settings (9A) takes
// over (Keep Running in the Background in General, Allow AI Agents and its per-account switches on the AI Agents page,
// Open at Login with its offer, Show Next Event in Menu Bar). They are in a group of their own at the menu's end, marked as
// checks, so they are easy to drop: delete this file and its one use in MenuBarItem.swift once Settings draws them.
import SwiftUI

struct MenuBarChecks: View {
    var body: some View {
        let state = CoreMenuState.shared
        Divider()
        Text("Checks, until Settings has them")
        Button("Post a Test Notification") { CoreDelegate.shared?.postTestNotification() }
        Button("Open at Login: \(state.openAtLogin)") { CoreDelegate.shared?.toggleOpenAtLogin() }
        Button("Keep Running in the Background: \(state.keepRunning ? "on" : "off")") {
            CoreDelegate.shared?.toggleKeepRunning()
        }
        Button("Show Next Event in Menu Bar: \(state.nextEvent ? "on" : "off")") {
            CoreDelegate.shared?.toggleShowNextEventInMenuBar()
        }
        Button("Allow AI Agents: \(state.aiAgents ? "on" : "off")") { CoreDelegate.shared?.toggleAIAgents() }
        Button("AI Agents See Every Account") { CoreDelegate.shared?.setAgentsSeeEveryAccount(true) }
        Button("AI Agents See No Account") { CoreDelegate.shared?.setAgentsSeeEveryAccount(false) }
    }
}

extension CoreDelegate {
    func toggleShowNextEventInMenuBar() {
        setShowNextEventInMenuBar(!showNextEventInMenuBar)
        CoreMenuState.shared.nextEvent = showNextEventInMenuBar
    }
}
