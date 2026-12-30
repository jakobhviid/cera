// Cera Calendar: its window (for now its accounts, mac/Shared/Accounts/), the sign-in window, and the menus and the
// Dock menu the core makes (mac/Shared/Client/Menus.swift). The calendar takes the window's place in a later package.
import SwiftUI

@main
struct CalendarApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private let model = ClientModel.shared

    init() { ClientModel.shared.start() }

    var body: some Scene {
        SwiftUI.Window(Tree.current.name(of: .calendar), id: "main") { AccountsWindow(model: model).goToCard() }
            .commands {
                CoreMenus(model: model)
                CoreMenu(model: model, key: "event")
            }
        SignInWindow(model: model)
        KeyboardShortcutsWindow(model: model)
        SettingsWindow(model: model)
    }
}
