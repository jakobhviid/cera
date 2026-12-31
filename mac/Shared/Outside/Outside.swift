// What the system hands an app to open (docs/design/mac.md, "Default apps"; DESIGN.md, "The desktop's integration"): a
// `mailto:` link for Cera Mail, `.vcf` files for Cera Contacts. Each app declares its own types (the Info.plists), so
// Launch Services carries each to the app it belongs to; what a link or a file means is the core's (a link is read
// strictly by `cera_core::outside::mailto`, a vCard by the contacts import), and nothing is made, sent or added before
// the person says so. An open that comes before the app has its window and its connection (the app was started by it)
// waits for both.
#if !CERA_CORE
import AppKit
import CeraClientBridge

@MainActor
final class Outside {
    static let shared = Outside()

    /// What the app does with the links and files it was given, set once the app can: Mail's when its window can open a
    /// composer, Contacts' at its start.
    var handler: (([URL]) -> Void)? {
        didSet { flush() }
    }
    private var held: [URL] = []

    /// Links and files the system gave the app, done now where the app is ready, else once it is.
    func take(_ urls: [URL]) {
        ClientModel.shared.note("asked to open \(urls.count) from outside")
        held += urls
        flush()
    }

    /// Done once the connection is the core's and the app's handler is set.
    func flush() {
        guard !held.isEmpty, let handler else { return }
        guard case .connected = ClientModel.shared.connection else { return }
        let urls = held
        held = []
        handler(urls)
    }
}
#endif
