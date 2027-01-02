// An account's Mail Rules forms on the Mac (docs/design/mac.md, 3.6): Auto-Reply, Filters (and the builder and Sieve
// forms each opens), Blocked Senders and Signatures, each a view the core holds the state of (`View::Rules`,
// `cera_core::rules`, answered as the same rows as the Settings window's). Every row, word, choice, the order, what
// is shown for a choice and what Save refuses is the core's; this keeps the rows it last said and sends a change of a
// control by the row's setting, one after another, and shows what the core refused in its words. Nothing here decides.
#if !CERA_CORE
import CeraClientBridge
import Observation
import SwiftUI

/// A form an app opens over the Settings window: what it is (`auto-reply`, `filters`, `filter`, `sieve`, `blocked`,
/// `signatures`, `signature`), the account and, for one thing of a list, its ID.
struct RulesTarget: Identifiable, Hashable {
    let what: String
    let account: String
    let thing: String?
    /// One of the account's Mail Rules pages, opened from the Accounts page (`open:rules:<what>`): it opens in place in
    /// the Settings window; a form that edits one thing opens as a sheet.
    var page = false
    /// Each opening is its own, so one shown again opens again.
    let id = UUID()

    static func == (lhs: RulesTarget, rhs: RulesTarget) -> Bool { lhs.id == rhs.id }
    func hash(into hasher: inout Hasher) { hasher.combine(id) }
}

extension RulesTarget {
    /// The form an `open:` act of a row names, in `account`: `open:rules:<what>` (from the Accounts page),
    /// `open:<what>` (a new one) or `open:<what>:<id>`.
    static func of(act: String, account: String) -> RulesTarget? {
        let parts = act.split(separator: ":", maxSplits: 2, omittingEmptySubsequences: false).map(String.init)
        guard parts.count >= 2, parts[0] == "open" else { return nil }
        if parts[1] == "rules", parts.count == 3 { return RulesTarget(what: parts[2], account: account, thing: nil, page: true) }
        return RulesTarget(what: parts[1], account: account, thing: parts.count == 3 ? parts[2] : nil)
    }
}

@MainActor
@Observable
final class RulesModel {
    let target: RulesTarget
    /// The rows of the form as the core last said them: a head with the sheet's title, then the rows.
    private(set) var rows: [SettingsRow] = []
    private(set) var view: OpenView?
    /// The number the core knows this form by, told in each row's setting.
    let session: UInt64 = UInt64.random(in: 1...(UInt64(1) << 52))

    init(target: RulesTarget) {
        self.target = target
    }

    var title: String { rows.first(where: { $0.head })?.title ?? "" }
    var body: [SettingsRow] { rows.filter { !$0.head } }
    /// What leaving the form is called where it is a question put to the person (the core's words: Cancel); empty where
    /// leaving is simply Done.
    var leave: String { rows.first(where: { $0.head })?.meaning ?? "" }

    func start() {
        guard view == nil else { return }
        view = ClientModel.shared.open(
            .rules(session: session, what: target.what, account: target.account, id: target.thing),
            listener: RulesListener(model: self)
        )
    }

    /// The form is closed in the core only after what was typed in it (a field left as the form goes) has been sent
    /// and answered, else the core says "That form is not open." and the text is lost.
    func stop() {
        guard let held = view else { return }
        view = nil
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: 150_000_000)
            await ClientModel.shared.settled()
            held.close()
        }
    }

    func told(_ rows: ViewRows) {
        if case .settings(let now) = rows { self.rows = now }
    }

    /// A change of a control, after those before it (a text still being typed is sent before the button pressed after
    /// it): true where the core did it.
    @discardableResult
    func send(_ setting: String, account: String? = nil, _ value: Value) -> Task<Bool, Never> {
        ClientModel.shared.enqueue(setting, account: account, to: value)
    }
}

/// What a form's rows do that the Settings window's do not: Save (which closes the form where the core did it) and a
/// row that opens another form (which pushes it).
struct RulesActions {
    let save: (_ setting: String, _ account: String?) -> Void
    let open: (_ act: String) -> Void
}

private struct RulesActionsKey: EnvironmentKey {
    nonisolated(unsafe) static let defaultValue: RulesActions? = nil
}

extension EnvironmentValues {
    var rulesActions: RulesActions? {
        get { self[RulesActionsKey.self] }
        set { self[RulesActionsKey.self] = newValue }
    }
}

final class RulesListener: ViewListener, @unchecked Sendable {
    private weak var model: RulesModel?

    init(model: RulesModel) {
        self.model = model
    }

    func rows(rows: ViewRows) {
        onMain { [weak model] in model?.told(rows) }
    }

    func selected(selection: Selection) {}
    func follow(key: String, select: Bool) {}
}
#endif
