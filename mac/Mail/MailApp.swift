// Cera Mail: its window (for now its accounts, mac/Shared/Accounts/), the sign-in window, and the menus and the Dock
// menu the core makes (mac/Shared/Client/Menus.swift). The mailboxes take the window's place in a later package.
import SwiftUI

@main
struct MailApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private let model = ClientModel.shared

    init() { ClientModel.shared.start() }

    var body: some Scene {
        SwiftUI.Window(Tree.current.name(of: .mail), id: "main") { AccountsWindow(model: model).goToCard() }
            .commands {
                CoreMenus(model: model)
                CoreMenu(model: model, key: "mailbox")
                CoreMenu(model: model, key: "message")
            }
        SignInWindow(model: model)
        KeyboardShortcutsWindow(model: model)
        SettingsWindow(model: model)
    }
}
