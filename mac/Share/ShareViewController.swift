// Cera Mail in other apps' Share menu (DESIGN.md, "The desktop's integration"; docs/parity.md, "Share and Services"):
// Share, Cera Mail, from Safari, TextEdit or any app that shares text or a web address. It has no window of its own: it
// reads the words and the one web address shared, hands them to Cera Mail as a `cera-mail://share` address
// (mac/Shared/Outside/ShareLink.swift), and Cera Mail opens a composer the core fills (`cera_core::outside::share`) for
// the person to send or throw away. It has no network, no credential and no App Group: the sandbox alone, and nothing is
// sent from here. Files are not taken: an attachment is uploaded to Proton as it is added, which a share is not the
// person's word for.
import AppKit
import os
import UniformTypeIdentifiers

final class ShareViewController: NSViewController {
    override var nibName: NSNib.Name? { nil }

    override func loadView() {
        view = NSView(frame: NSRect(x: 0, y: 0, width: 1, height: 1))
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        let items = (extensionContext?.inputItems as? [NSExtensionItem]) ?? []
        let shared = Shared()
        let log = Logger(subsystem: "dev.hviid.Cera.Share", category: "share")
        log.notice("\(items.count) items; types: \(items.flatMap { $0.attachments ?? [] }.flatMap(\.registeredTypeIdentifiers).joined(separator: ", "), privacy: .public)")
        let group = DispatchGroup()
        for item in items {
            if shared.title.isEmpty { shared.title = item.attributedTitle?.string ?? "" }
            if shared.text.isEmpty { shared.text = item.attributedContentText?.string ?? "" }
            for provider in item.attachments ?? [] {
                // Safari's page title: Safari gives an extension the page's web address alone, with no title; the page's
                // own script (Preprocessing.js) says the title and address in a property list.
                if provider.hasItemConformingToTypeIdentifier(UTType.propertyList.identifier) {
                    group.enter()
                    provider.loadItem(forTypeIdentifier: UTType.propertyList.identifier, options: nil) { loaded, _ in
                        if let dictionary = loaded as? [String: Any],
                           let page = dictionary[NSExtensionJavaScriptPreprocessingResultsKey] as? [String: Any] {
                            if let title = page["title"] as? String, !title.isEmpty { shared.suggest(title: title) }
                            if let address = page["URL"] as? String, let url = URL(string: address), !url.isFileURL { shared.suggest(link: address) }
                        }
                        group.leave()
                    }
                    continue
                }
                // Else the web address's provider may name the page as its suggested name (the name a drag of it would
                // give a file), which an app that shares a web address with a title gives.
                if provider.canLoadObject(ofClass: URL.self), let name = provider.suggestedName, !name.isEmpty {
                    log.notice("a web address with a suggested name of \(name.count) characters")
                    shared.suggest(title: name)
                }
                if provider.canLoadObject(ofClass: URL.self) {
                    group.enter()
                    _ = provider.loadObject(ofClass: URL.self) { url, _ in
                        // A web address only: a file is not taken.
                        if let url, !url.isFileURL { shared.set(link: url.absoluteString) }
                        group.leave()
                    }
                } else if provider.canLoadObject(ofClass: String.self) {
                    group.enter()
                    _ = provider.loadObject(ofClass: String.self) { text, _ in
                        if let text { shared.set(text: text) }
                        group.leave()
                    }
                }
            }
        }
        group.notify(queue: .main) { [weak self] in self?.hand(shared) }
    }

    /// Cera Mail opened at the address, without coming forward first: its composer window does that.
    private func hand(_ shared: Shared) {
        let (title, text, link) = shared.values
        guard !(title.isEmpty && text.isEmpty && link.isEmpty) else {
            extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
            return
        }
        Logger(subsystem: "dev.hviid.Cera.Share", category: "share").notice("shared: title \(title.count), text \(text.count), link \(link.count) characters")
        // This appex is in Cera Mail.app/Contents/PlugIns: the app is three folders up, whichever build it is.
        let app = Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        guard let url = ShareLink.url(title: title, text: text, link: link) else {
            extensionContext?.cancelRequest(withError: CocoaError(.userCancelled))
            return
        }
        let configuration = NSWorkspace.OpenConfiguration()
        configuration.activates = true
        NSWorkspace.shared.open([url], withApplicationAt: app, configuration: configuration) { [weak self] _, error in
            DispatchQueue.main.async {
                if let error {
                    self?.extensionContext?.cancelRequest(withError: error)
                } else {
                    self?.extensionContext?.completeRequest(returningItems: nil)
                }
            }
        }
    }
}

/// What was read, filled from the providers' threads.
private final class Shared: @unchecked Sendable {
    private let lock = NSLock()
    private var words = (title: "", text: "", link: "")

    var title: String {
        get { lock.withLock { words.title } }
        set { lock.withLock { words.title = newValue } }
    }

    var text: String {
        get { lock.withLock { words.text } }
        set { lock.withLock { words.text = newValue } }
    }

    func set(link: String) { lock.withLock { words.link = link } }
    /// A title where the item gave none.
    func suggest(title: String) { lock.withLock { if words.title.isEmpty { words.title = title } } }
    /// An address where the item gave none.
    func suggest(link: String) { lock.withLock { if words.link.isEmpty { words.link = link } } }
    func set(text: String) { lock.withLock { words.text = text } }
    var values: (String, String, String) { lock.withLock { (words.title, words.text, words.link) } }
}
