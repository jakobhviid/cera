// The sign-in window's content (docs/design/mac.md, 3.7): Cera's icon, the core's first page with Sign In…, the code
// large and monospaced while Proton's page is open, the end, and an account already in Cera; the non-affiliation
// notice under it all. It is also every window's content while no account is in Cera. Closing the window cancels a
// sign-in waiting.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct SignInView: View {
    let model: ClientModel
    /// In its own window (closing it cancels), or in an app's window while no account is in Cera.
    var own = true

    var body: some View {
        VStack(spacing: 16) {
            Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 64, height: 64)
                .accessibilityHidden(true)
            step
            Text(unofficialNotice).font(.footnote).foregroundStyle(.secondary)
                .multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
        }
        .padding(24)
        .frame(width: 420)
        .onDisappear { if own { model.signIn.cancel() } }
    }

    @ViewBuilder private var step: some View {
        switch model.signIn.step {
        case .start:
            if let page = model.pages["sign-in"] { Words(page: page) } else { ProgressView().controlSize(.small) }
        case .asking:
            ProgressView().controlSize(.small)
        case .waiting(_, let code, let spoken, let page):
            VStack(spacing: 12) {
                if let title = page.title { Text(title).font(.headline) }
                Text(code)
                    .font(.system(size: 34, weight: .semibold, design: .monospaced))
                    .textSelection(.enabled)
                    .accessibilityLabel(spoken)
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text(page.words).foregroundStyle(.secondary)
                }
                OffersView(offers: page.offers)
            }
        case .ended(let page), .already(_, let page):
            Words(page: page)
        }
    }
}

/// A page of the sign-in: its heading, its line and its offers.
private struct Words: View {
    let page: Page

    var body: some View {
        VStack(spacing: 12) {
            if let title = page.title { Text(title).font(.title2.weight(.semibold)) }
            Text(page.words).multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
            OffersView(offers: page.offers)
        }
    }
}
#endif

#if !CERA_CORE
/// The sign-in window (Add Account…, Sign In Again): small, centred, one at a time.
struct SignInWindow: Scene {
    let model: ClientModel

    var body: some Scene {
        SwiftUI.Window("", id: "signin") { SignInView(model: model) }
            .windowResizability(.contentSize)
            .defaultPosition(.center)
            .restorationBehavior(.disabled)
            .commandsRemoved()
    }
}
#endif
