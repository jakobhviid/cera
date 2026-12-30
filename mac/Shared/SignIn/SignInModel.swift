// Signing an account in through Proton's page (docs/design/mac.md, 3.7; DESIGN.md, "Sign-in and accounts"): the
// core begins the fork and gives the page, its code and the waiting page's words; the app opens the page in the
// browser from the front, shows the code, and follows the wait to its end. One sign-in at a time in an app, as the
// core holds one at a time. Every word is the core's (cera_core::sign_in_page), and the sign-in runs in the core.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation

@MainActor
@Observable
final class SignInModel {
    enum Step: Equatable {
        /// The first page (the core's `sign-in` page).
        case start
        /// Asked: the core is asking Proton for a code.
        case asking
        /// The code shown while the person signs in on Proton's page.
        case waiting(address: String, code: String, spoken: String, page: Page)
        /// It ended without an account, in the core's words.
        case ended(Page)
        /// The account was in Cera already.
        case already(account: String, page: Page)
    }

    private(set) var step = Step.start
    var client: AppClient?
    private var handle: SignInHandle?
    /// Each attempt is numbered, so a late word of an earlier one is let go.
    private var attempt = 0

    func reset() {
        if case .waiting = step { return }
        if step == .asking { return }
        step = .start
    }

    func begin() {
        guard let client else { return }
        handle?.cancel()
        attempt += 1
        step = .asking
        handle = client.signIn(listener: SignInHeard(attempt: attempt))
    }

    func cancel() {
        handle?.cancel()
        handle = nil
        attempt += 1
        step = .start
    }

    /// Proton's page, from the front: the person asked for it.
    func openPage() {
        guard case .waiting(let address, _, _, _) = step, let url = URL(string: address) else { return }
        NSWorkspace.shared.open(url)
    }

    func copyLink() {
        guard case .waiting(let address, _, _, _) = step else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(address, forType: .string)
    }

    /// An account already in Cera: the window shows it.
    func showAccount() {
        if case .already(let account, _) = step { ClientModel.shared.selected = account }
        close()
        ClientModel.shared.present()
    }

    func close() {
        step = .start
        ClientModel.shared.dismissWindow?("signin")
    }

    // MARK: What the core says

    func heard(_ attempt: Int, page address: String, code: String, spoken: String, shown: Page) {
        guard attempt == self.attempt else { return }
        step = .waiting(address: address, code: code, spoken: spoken, page: shown)
        openPage()
    }

    func heard(_ attempt: Int, end: SignInEnd) {
        guard attempt == self.attempt else { return }
        handle = nil
        switch end {
        case .signedIn(let account):
            ClientModel.shared.note("an account signed in")
            ClientModel.shared.selected = account
            step = .start
            ClientModel.shared.dismissWindow?("signin")
            ClientModel.shared.present()
            ClientModel.shared.offerLogin()
        case .already(let account, let page):
            step = .already(account: account, page: page)
        case .ended(let page):
            step = .ended(page)
        case .cancelled:
            step = .start
        }
    }

    func lost(_ attempt: Int) {
        guard attempt == self.attempt else { return }
        handle = nil
        step = .start
    }
}

/// A sign-in's listener, taking what the core says to the model on the main actor.
final class SignInHeard: SignInListener {
    let attempt: Int

    init(attempt: Int) { self.attempt = attempt }

    func page(address: String, code: String, spoken: String, shown: Page) {
        let attempt = attempt
        onMain { ClientModel.shared.signIn.heard(attempt, page: address, code: code, spoken: spoken, shown: shown) }
    }

    func ended(end: SignInEnd) {
        let attempt = attempt
        onMain { ClientModel.shared.signIn.heard(attempt, end: end) }
    }

    func lost() {
        let attempt = attempt
        onMain { ClientModel.shared.signIn.lost(attempt) }
    }
}
#endif
