// Cera Contacts' App Intents (docs/design/mac.md, "Sharing, Services, Shortcuts"): New Contact does what File ▸ New
// Contact does, Find Contact puts the words given in the list's search field, which the core answers from the store
// alone. The titles and descriptions are the core's (`cera_wire::intents`, held to by a test).
import AppIntents
import CeraClientBridge

struct NewContactIntent: AppIntent {
    static let title: LocalizedStringResource = "New Contact"
    static let description = IntentDescription("Opens a new contact in Cera Contacts.")
    static let openAppWhenRun = true

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        try await IntentSupport.ready()
        ClientModel.shared.present()
        ContactsModel.shared.newContact()
        return .result(dialog: IntentSupport.done("new-contact"))
    }
}

struct FindContactIntent: AppIntent {
    static let title: LocalizedStringResource = "Find Contact"
    static let description = IntentDescription("Shows the contacts whose name or address begins with the words you give, in Cera Contacts.")
    static let openAppWhenRun = true

    @Parameter(title: "Name or Address")
    var words: String

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        try await IntentSupport.ready()
        ClientModel.shared.present()
        ContactsModel.shared.place = "all"
        ContactsModel.shared.find = words
        return .result(dialog: IntentSupport.done("find-contact"))
    }
}

/// `-runIntent new-contact`, or `-runIntent find-contact -intentWords WORDS`, for the checks on the test VM
/// (`IntentSupport.launchArgument`).
@MainActor
enum IntentCheck {
    static func launch() {
        guard let name = IntentSupport.launchArgument else { return }
        Task {
            do {
                switch name {
                case "new-contact": _ = try await NewContactIntent().perform()
                case "find-contact":
                    let intent = FindContactIntent()
                    intent.words = UserDefaults.standard.string(forKey: "intentWords") ?? ""
                    _ = try await intent.perform()
                default: return
                }
                IntentSupport.ended(name, nil)
            } catch {
                IntentSupport.ended(name, error)
            }
        }
    }
}

struct ContactsShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: NewContactIntent(),
            phrases: ["New contact in \(.applicationName)"],
            shortTitle: "New Contact",
            systemImageName: "person.crop.circle.badge.plus")
        AppShortcut(
            intent: FindContactIntent(),
            phrases: ["Find a contact in \(.applicationName)"],
            shortTitle: "Find Contact",
            systemImageName: "magnifyingglass")
    }
}
