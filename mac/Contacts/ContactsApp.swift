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
        IntentCheck.launch()
        // Where the window is, for the next opening (the group listed and the one contact selected).
        KeptPlace.shared.follow {
            let contacts = ContactsModel.shared
            return .contacts(group: contacts.place, contact: contacts.selection.count == 1 ? contacts.selection.first : nil)
        }
        // vCard files opened with this app: Import Contacts on them, which asks which account before anything is added.
        Outside.shared.handler = { urls in
            let files = urls.filter(\.isFileURL)
            guard !files.isEmpty else { return }
            ClientModel.shared.present()
            ContactsModel.shared.importFiles(files)
        }
    }

    var body: some Scene {
        SwiftUI.Window(Tree.current.name(of: .contacts), id: "main") { ContactsWindow(model: model).goToCard() }
            .defaultLaunchBehavior(GoToModel.startedForGoTo ? .suppressed : .automatic)
            .restorationBehavior(GoToModel.startedForGoTo ? .disabled : .automatic)
            .commands {
                CoreMenus(model: model)
                CoreMenu(model: model, key: "file")
                CoreMenu(model: model, key: "card")
                CommandGroup(replacing: .undoRedo) {
                    Button(ContactsModel.shared.word(\.undo)) { ContactsModel.shared.undo() }
                        .keyboardShortcut("z")
                        .disabled(!ContactsModel.shared.canUndo)
                }
            }
        SignInWindow(model: model)
        KeyboardShortcutsWindow(model: model)
        SettingsWindow(model: model)
    }
}
