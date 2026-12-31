// What every App Intent of Cera's shares (docs/design/mac.md, "Sharing, Services, Shortcuts"): an intent runs in the app
// it belongs to, which Shortcuts or a Focus may have just opened, so it first waits for the app to reach the core (and
// for its window, where it opens one), then does what the menu item of the same name does; what it says is the core's
// (`cera_wire::intents`). An intent asks Proton nothing of its own.
#if !CERA_CORE
import AppIntents
import CeraClientBridge

@MainActor
enum IntentSupport {
    struct NotReady: Error, CustomLocalizedStringResourceConvertible {
        var localizedStringResource: LocalizedStringResource { LocalizedStringResource(stringLiteral: intentNotReadyWords()) }
    }

    /// Waits up to fifteen seconds for the connection to be the core's and `window` to be true, where the intent opens
    /// one; throws the core's words where it never is.
    static func ready(window: @MainActor () -> Bool = { ClientModel.shared.openWindow != nil }) async throws {
        for _ in 0..<150 {
            if case .connected = ClientModel.shared.connection, window() { return }
            try? await Task.sleep(for: .milliseconds(100))
        }
        throw NotReady()
    }

    /// The intent a check on the test VM runs at the start (`-runIntent NAME`, the name the core's table gives it): its
    /// `perform()`, the very code Shortcuts runs, so the effect is seen where no Shortcuts window can be driven. Nothing
    /// in a person's use passes it.
    static var launchArgument: String? { UserDefaults.standard.string(forKey: "runIntent") }

    /// The log's line for a check's intent that ended.
    static func ended(_ name: String, _ error: Error?) {
        let tree = Tree.current
        if let error {
            tree.log.error("intent \(name, privacy: .public) failed: \(String(describing: error), privacy: .public)")
        } else {
            tree.log.notice("intent \(name, privacy: .public) done")
        }
    }

    /// What the intent says when it has run, in the core's words.
    static func done(_ name: String) -> IntentDialog {
        IntentDialog(stringLiteral: intentWords(name: name)?.done ?? "")
    }

    /// One of the core's commands by its name, with the rows it is for, answered once: the core's refusal is thrown.
    static func command(_ name: String, rows: [String] = []) async throws {
        guard let client = ClientModel.shared.client else { throw NotReady() }
        let command = Command(name: name, account: nil, ids: [], threads: false, place: nil, rows: rows, view: nil, to: nil)
        switch await client.command(command: command) {
        case .done: return
        case .refused(let words), .lost(let words): throw Refused(words: words)
        }
    }

    struct Refused: Error, CustomLocalizedStringResourceConvertible {
        let words: String
        var localizedStringResource: LocalizedStringResource { LocalizedStringResource(stringLiteral: words) }
    }
}
#endif
