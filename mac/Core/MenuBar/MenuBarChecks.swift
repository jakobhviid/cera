// The menu bar item's check-only rows, from 8A and 8C: Keep Running in the Background and the AI Agents rows are gone,
// Settings (9A) draws them. What is left (Open at Login, Show Next Event in Menu Bar) Settings draws too. They are in a group of their own at the menu's end, marked as
// checks, so they are easy to drop: delete this file and its one use in MenuBarItem.swift once Settings draws them.
import SwiftUI

struct MenuBarChecks: View {
    var body: some View {
        let state = CoreMenuState.shared
        Divider()
        Text("Checks, until Settings has them")
        Button("Post a Test Notification") { CoreDelegate.shared?.postTestNotification() }
        Button("Open at Login: \(state.openAtLogin)") { CoreDelegate.shared?.toggleOpenAtLogin() }
        Button("Show Next Event in Menu Bar: \(state.nextEvent ? "on" : "off")") {
            CoreDelegate.shared?.toggleShowNextEventInMenuBar()
        }
    }
}

extension CoreDelegate {
    func toggleShowNextEventInMenuBar() {
        setShowNextEventInMenuBar(!showNextEventInMenuBar)
        CoreMenuState.shared.nextEvent = showNextEventInMenuBar
    }
}
