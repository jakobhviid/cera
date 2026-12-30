// Cera Contacts: its window (mac/Contacts/: the sidebar, the list and the card), the sign-in window, and the menus and
// the Dock menu the core makes (mac/Shared/Client/Menus.swift).
import SwiftUI

@main
struct ContactsApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private let model = ClientModel.shared

    init() {
        ClientModel.shared.start()
        Looking.sayContacts()
    }

    var body: some Scene {
        SwiftUI.Window(Tree.current.name(of: .contacts), id: "main") { ContactsWindow(model: model).goToCard() }
            .commands {
                CoreMenus(model: model)
                CoreMenu(model: model, key: "file")
                CoreMenu(model: model, key: "card")
                CommandGroup(replacing: .undoRedo) {
                    Button("Undo") { ContactsModel.shared.undo() }
                        .keyboardShortcut("z")
                        .disabled(!ContactsModel.shared.canUndo)
                }
            }
        SignInWindow(model: model)
        KeyboardShortcutsWindow(model: model)
        SettingsWindow(model: model)
    }
}
