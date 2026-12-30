// What this package's windows say to an AI agent's look (mac/Shared/Looking/): the app's window says how the
// connection stands and the accounts it lists, naming only those the agent sees; the sign-in window is `other` and
// says its step, never its code. A window's package that takes the app's window's place says its own.
#if !CERA_CORE
import AppKit
import CeraClientBridge

extension Looking {
    /// Installs the sayings of the accounts window and the sign-in window.
    @MainActor
    static func sayAccounts() {
        let app = classify
        classify = { window, kind in
            if signInWindow(window) { return "other" }
            return app(window, kind)
        }
        shows = { window, seen in
            let model = ClientModel.shared
            if signInWindow(window) { return ["shows": "sign-in", "step": step(model.signIn.step)] }
            switch model.connection {
            case .connected?: break
            case .starting(let words)?, .reconnecting(let words)?, .restarting(let words)?: return ["state": words]
            case .holding(let page)?, .stopped(let page)?, .moving(let page)?: return ["state": page.title ?? page.words]
            case nil: return ["state": "starting"]
            }
            guard let accounts = model.accounts else { return ["state": "starting"] }
            if accounts.isEmpty { return ["shows": "sign-in", "step": step(model.signIn.step)] }
            let named = accounts.filter { seen.contains($0.key) }
            var said = ["shows": "accounts", "accounts": named.map(\.label).joined(separator: ", ")]
            if let selected = model.selected, let account = named.first(where: { $0.key == selected }) {
                said["selected"] = account.label
            }
            return said
        }
    }

    private static func signInWindow(_ window: NSWindow) -> Bool {
        window.identifier?.rawValue.hasPrefix("signin") == true
    }

    private static func step(_ step: SignInModel.Step) -> String {
        switch step {
        case .start: "start"
        case .asking: "asking"
        case .waiting: "waiting"
        case .ended: "ended"
        case .already: "already"
        }
    }
}
#endif
