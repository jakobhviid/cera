// Each empty app's window and app menu: the hello from the core, the checks of section 11 a person (or an agent's
// synthetic click on the test VM) can start, and About with the non-affiliation notice.
#if !CERA_CORE
import AppKit
import SwiftUI

struct FrameWindow<Extra: View>: View {
    let connection: Connection
    @ViewBuilder var extra: Extra

    var body: some View {
        let tree = connection.tree
        VStack(alignment: .leading, spacing: 12) {
            Text(tree.name(of: tree.kind)).font(.largeTitle)
            status
            HStack {
                ForEach(Kind.apps.filter { $0 != tree.kind }, id: \.self) { kind in
                    Button("Show in \(tree.name(of: kind))") { connection.show(kind) }
                }
                Button("Sign In…") { connection.signIn() }
                    .disabled(connection.signingIn != nil)
                Button("Ask for the Core's Keychain Item") { connection.askForTheCoresItem() }
            }
            .disabled(connection.state == .moveToApplications)
            extra
            ScrollView {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(Array(connection.events.enumerated()), id: \.offset) { _, line in
                        Text(line).font(.caption.monospaced()).textSelection(.enabled)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .frame(minHeight: 120)
            Text(unofficialNotice).font(.footnote).foregroundStyle(.secondary)
        }
        .padding()
        .frame(minWidth: 640, minHeight: 420)
    }

    @ViewBuilder private var status: some View {
        switch connection.state {
        case .starting:
            HStack { ProgressView().controlSize(.small); Text("Starting Cera…") }
        case .reconnecting:
            HStack { ProgressView().controlSize(.small); Text("Reconnecting…") }
        case .connected(let hello):
            Label(hello, systemImage: "checkmark.circle")
            if let signing = connection.signingIn {
                HStack {
                    Text(signing.code.map { "Sign in on Proton's page in your browser. Code: \($0)" } ?? "Starting the sign-in…")
                    Button("Cancel") { connection.cancelSignIn() }
                }
            }
        case .holding(let page):
            VStack(alignment: .leading) {
                if let title = page.title { Text(title).font(.headline) }
                Text(page.words)
                HStack {
                    ForEach(Array(page.offers.enumerated()), id: \.offset) { _, offer in
                        Button(offer.title, role: offer.destructive == true ? .destructive : nil) { connection.choose(offer) }
                    }
                }
            }
        case .failed(let text):
            VStack(alignment: .leading) {
                Text(text)
                Button("Try Again") { connection.tryAgain() }
            }
        case .moveToApplications:
            VStack(alignment: .leading) {
                Text("Move \(connection.tree.name(of: .mail)) to Applications").font(.headline)
                Text(connection.tree.isTransient
                    ? "It is running from a place that goes away, so Cera has not started its background part."
                    : "Cera runs from the Applications folder, where its parts can check each other. Move it there and open it again.")
            }
        }
    }
}

/// The app menu's additions (docs/design/mac.md, "The menu bar"): About Cera with the notice, and Quit Cera with no
/// key below the app's own Quit.
struct FrameCommands: Commands {
    let connection: Connection

    var body: some Commands {
        CommandGroup(replacing: .appInfo) {
            Button("About Cera") {
                NSApp.orderFrontStandardAboutPanel(options: [
                    .credits: NSAttributedString(string: unofficialNotice),
                ])
            }
        }
        CommandGroup(after: .appTermination) {
            Button("Quit Cera") { connection.command("quit-cera") }
        }
    }
}
#endif
