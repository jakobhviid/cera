// Cera Mail: its window (the sidebar and the list, mac/Mail/Viewer/), the sign-in window, and the menus and the Dock
// menu the core makes (mac/Shared/Client/Menus.swift), the Message menu's items as the list's selection says.
import SwiftUI

@main
struct MailApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private let model = ClientModel.shared

    init() {
        ClientModel.shared.start()
        MenuServing.stands = { MailModel.shared.stands($0) }
        ClientModel.shared.windowCommand = { MailModel.shared.choose($0) }
        Looking.shows = { _, seen in MailModel.shared.shows(seen: seen) }
    }

    var body: some Scene {
        SwiftUI.Window(Tree.current.name(of: .mail), id: "main") { MailWindow(model: model).goToCard() }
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
