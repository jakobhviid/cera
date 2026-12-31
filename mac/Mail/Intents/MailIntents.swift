// Cera Mail's App Intents (docs/design/mac.md, "Sharing, Services, Shortcuts"): New Message, in Shortcuts and to Siri.
// It does what File ▸ New Message does, with the people and the subject given; the core fills the composer in
// (`cera_core::remote::composer`) and the person sends it or throws it away. The titles and descriptions are the core's
// (`cera_wire::intents`, held to by a test).
import AppIntents
import CeraClientBridge

struct NewMessageIntent: AppIntent {
    static let title: LocalizedStringResource = "New Message"
    static let description = IntentDescription("Opens a new message in Cera Mail, to the people and about the subject you give.")
    static let openAppWhenRun = true

    @Parameter(title: "To")
    var to: [String]?

    @Parameter(title: "Subject")
    var subject: String?

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        try await IntentSupport.ready { Composers.shared.openWindow != nil }
        ClientModel.shared.present()
        Composers.shared.open(.new(to: to ?? [], subject: subject ?? ""))
        return .result(dialog: IntentSupport.done("new-message"))
    }
}

/// `-runIntent new-message`, for the checks on the test VM (`IntentSupport.launchArgument`).
@MainActor
enum IntentCheck {
    static func launch() {
        guard IntentSupport.launchArgument == "new-message" else { return }
        Task {
            var intent = NewMessageIntent()
            intent.to = ["cera-test-intent@example.com"]
            intent.subject = "Cera test: intent"
            do {
                _ = try await intent.perform()
                IntentSupport.ended("new-message", nil)
            } catch {
                IntentSupport.ended("new-message", error)
            }
        }
    }
}

struct MailShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: NewMessageIntent(),
            phrases: ["New message in \(.applicationName)"],
            shortTitle: "New Message",
            systemImageName: "square.and.pencil")
    }
}
