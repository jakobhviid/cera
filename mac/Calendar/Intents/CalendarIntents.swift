// Cera Calendar's App Intents and its Focus filter (docs/design/mac.md, "Sharing, Services, Shortcuts"): New Event does
// what File ▸ New Event does; the Focus filter shows only the accounts chosen while a Focus is on, through the core's
// `focus-accounts` command, which leaves what the person chose to show as it was and writes nothing to Proton. The
// titles and descriptions are the core's (`cera_wire::intents`, held to by a test).
import AppIntents
import CeraClientBridge

struct NewEventIntent: AppIntent {
    static let title: LocalizedStringResource = "New Event"
    static let description = IntentDescription("Opens a new event in Cera Calendar.")
    static let openAppWhenRun = true

    @MainActor
    func perform() async throws -> some IntentResult & ProvidesDialog {
        try await IntentSupport.ready()
        ClientModel.shared.present()
        EventModel.shared.newEvent()
        return .result(dialog: IntentSupport.done("new-event"))
    }
}

/// An account a Focus may show, by Proton's user ID, named as the person calls it.
struct AccountEntity: AppEntity {
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Account"
    static let defaultQuery = AccountQuery()

    let id: String
    let label: String

    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: LocalizedStringResource(stringLiteral: label)) }
}

struct AccountQuery: EntityQuery {
    @MainActor
    private func accounts() async -> [AccountEntity] {
        // A Focus may open the app only to ask: the accounts come once it reaches the core.
        try? await IntentSupport.ready(window: { true })
        return (ClientModel.shared.accounts ?? []).map { AccountEntity(id: $0.key, label: $0.label) }
    }

    func entities(for identifiers: [String]) async throws -> [AccountEntity] {
        await accounts().filter { identifiers.contains($0.id) }
    }

    func suggestedEntities() async throws -> [AccountEntity] {
        await accounts()
    }
}

struct ShowAccountsFilter: SetFocusFilterIntent {
    static let title: LocalizedStringResource = "Show Accounts"
    static let description = IntentDescription("Shows only the calendars of the accounts you choose in Cera Calendar while this Focus is on.")

    @Parameter(title: "Accounts")
    var accounts: [AccountEntity]?

    var displayRepresentation: DisplayRepresentation {
        let chosen = accounts ?? []
        guard !chosen.isEmpty else { return DisplayRepresentation(title: "All Accounts") }
        return DisplayRepresentation(title: LocalizedStringResource(stringLiteral: chosen.map(\.label).joined(separator: ", ")))
    }

    @MainActor
    func perform() async throws -> some IntentResult {
        // No account chosen, or the Focus ending, shows them all again: the filter is the accounts named, never more.
        try await IntentSupport.ready(window: { true })
        try await IntentSupport.command(focusAccountsCommand(), rows: (accounts ?? []).map(\.id))
        return .result()
    }
}

/// `-runIntent new-event`, or `-runIntent show-accounts -intentAccounts first|none|ID` (the first account only, all
/// again, or one account by its key: a key no account has shows none), for the checks on the test VM
/// (`IntentSupport.launchArgument`).
@MainActor
enum IntentCheck {
    static func launch() {
        guard let name = IntentSupport.launchArgument else { return }
        Task {
            do {
                switch name {
                case "new-event": _ = try await NewEventIntent().perform()
                case "show-accounts":
                    try await IntentSupport.ready(window: { true })
                    let filter = ShowAccountsFilter()
                    let first = (ClientModel.shared.accounts ?? []).first.map { [AccountEntity(id: $0.key, label: $0.label)] }
                    switch UserDefaults.standard.string(forKey: "intentAccounts") {
                    case nil, "none": filter.accounts = nil
                    case "first": filter.accounts = first
                    case let id?: filter.accounts = [AccountEntity(id: id, label: id)]
                    }
                    _ = try await filter.perform()
                default: return
                }
                IntentSupport.ended(name, nil)
            } catch {
                IntentSupport.ended(name, error)
            }
        }
    }
}

struct CalendarShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: NewEventIntent(),
            phrases: ["New event in \(.applicationName)"],
            shortTitle: "New Event",
            systemImageName: "calendar.badge.plus")
    }
}
