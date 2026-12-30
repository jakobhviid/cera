// A message's body in a WKWebView (ARCHITECTURE.md, "The Mac"; mac-process-model.md, section 11, row 8): the core's
// cleaned HTML served through Cera's own scheme, JavaScript from the page off, and a content rule list that blocks
// every load but the body's own schemes, so a body never reaches the network. Its pictures come through the schemes
// the SDK writes them with (`cid:` inside the message, `proton-https:` from the web once allowed), each asked of the
// core, which fetches web pictures through Proton's proxy. A link clicked goes to the core, which says whether it opens
// at once or asks first. The view is as tall as its body: Cera measures the page from its own script world (the page's
// scripts never run), so the conversation scrolls as one page and a body never scrolls in a box of its own.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import SwiftUI
import WebKit

struct ConversationBody: NSViewRepresentable {
    let model: ConversationModel
    let card: MessageCard
    let body: ConversationModel.Body
    @Binding var height: CGFloat

    func makeCoordinator() -> BodyLoader { BodyLoader() }

    func makeNSView(context: Context) -> BodyWebView {
        let configuration = WKWebViewConfiguration()
        for scheme in BodyLoader.schemes {
            configuration.setURLSchemeHandler(context.coordinator, forURLScheme: scheme)
        }
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        // Nothing kept on disk: no cookies, no cache.
        configuration.websiteDataStore = .nonPersistent()
        configuration.userContentController.add(context.coordinator, contentWorld: .defaultClient, name: BodyLoader.resized)
        configuration.userContentController.addUserScript(
            WKUserScript(source: BodyLoader.observer, injectionTime: .atDocumentEnd, forMainFrameOnly: true,
                         in: .defaultClient))
        let view = BodyWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = context.coordinator
        view.setAccessibilityLabel(card.subject)
        context.coordinator.view = view
        return view
    }

    func updateNSView(_ view: BodyWebView, context: Context) {
        let loader = context.coordinator
        loader.model = model
        loader.message = card.id
        loader.measured = { measured in if abs(measured - height) > 0.5 { height = measured } }
        guard let shown = body.shown, loader.generation != body.generation else { return }
        loader.generation = body.generation
        loader.html = body.html
        // A body drawn on the window takes its colours; one shown light keeps the white page it was made on.
        view.appearance = shown.light ? NSAppearance(named: .aqua) : nil
        view.setValue(!shown.onWindow, forKey: "drawsBackground")
        loader.load()
    }

    static func dismantleNSView(_ view: BodyWebView, coordinator: BodyLoader) {
        coordinator.model?.shows(coordinator.message, false)
        view.stopLoading()
    }
}

/// A web view that never scrolls itself: the wheel goes to the conversation's column.
final class BodyWebView: WKWebView {
    override func scrollWheel(with event: NSEvent) { nextResponder?.scrollWheel(with: event) }
}

@MainActor
final class BodyLoader: NSObject, WKURLSchemeHandler, WKNavigationDelegate, WKScriptMessageHandler {
    /// Cera's own scheme for the body, and the SDK's for its pictures.
    static let scheme = "cera-body"
    static let schemes = [scheme, "cid", "proton-http", "proton-https"]
    /// The message the page sends from Cera's own script world when its size changed.
    static let resized = "ceraResized"
    /// Watches the page's size from Cera's script world: a picture that came, a font, the width.
    static let observer = """
        if (!window.ceraObserving) { window.ceraObserving = true;
          const tell = () => window.webkit.messageHandlers.\(resized).postMessage(
            Math.ceil(document.documentElement.scrollHeight));
          const watch = new ResizeObserver(tell); watch.observe(document.documentElement);
          if (document.body) watch.observe(document.body);
          for (const picture of document.images) if (!picture.complete) picture.addEventListener('load', tell);
          tell(); }
        """
    /// Every load blocked, then the body's own schemes let through. One rule per scheme: the rules' patterns have no
    /// alternation.
    private static let rules = """
        [{"trigger":{"url-filter":".*"},"action":{"type":"block"}},
         {"trigger":{"url-filter":"^cera-body:"},"action":{"type":"ignore-previous-rules"}},
         {"trigger":{"url-filter":"^cid:"},"action":{"type":"ignore-previous-rules"}},
         {"trigger":{"url-filter":"^proton-https?:"},"action":{"type":"ignore-previous-rules"}},
         {"trigger":{"url-filter":"^data:"},"action":{"type":"ignore-previous-rules"}},
         {"trigger":{"url-filter":"^about:"},"action":{"type":"ignore-previous-rules"}}]
        """
    /// The rule list, compiled once for every body; none loads until it is in.
    private static var compiled: WKContentRuleList?
    private static var waiting: [() -> Void] = []
    private static var compiling = false
    private static var failed: String?

    weak var view: WKWebView?
    weak var model: ConversationModel?
    var message: UInt64 = 0
    var generation = 0
    var html = ""
    var measured: (CGFloat) -> Void = { _ in }
    private var ruled = false

    /// The body loaded, once the rule list is on its view.
    func load() {
        guard let view else { return }
        if let failed = Self.failed {
            ClientModel.shared.note("web view: the rule list did not compile, so no body loads: \(failed)")
            return
        }
        guard let compiled = Self.compiled else {
            Self.waiting.append { [weak self] in self?.load() }
            Self.compile()
            return
        }
        if !ruled {
            view.configuration.userContentController.add(compiled)
            ruled = true
        }
        view.load(URLRequest(url: URL(string: "\(Self.scheme)://message/\(message)/\(generation)")!))
    }

    private static func compile() {
        guard !compiling else { return }
        compiling = true
        WKContentRuleListStore.default().compileContentRuleList(forIdentifier: "cera-body", encodedContentRuleList: rules) {
            list, error in
            MainActor.assumeIsolated {
                compiled = list
                if list == nil { failed = error?.localizedDescription ?? "?" }
                let ready = waiting
                waiting = []
                for load in ready { load() }
            }
        }
    }

    // MARK: The schemes

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url else { return }
        if url.scheme == Self.scheme {
            reply(task, url: url, data: Data(html.utf8), type: "text/html")
            return
        }
        let message = self.message
        Task { @MainActor [weak self] in
            guard let picture = await self?.model?.picture(message, url: url.absoluteString) else {
                task.didFailWithError(URLError(.resourceUnavailable))
                return
            }
            self?.reply(task, url: url, data: picture.0, type: picture.1)
        }
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}

    private func reply(_ task: any WKURLSchemeTask, url: URL, data: Data, type: String) {
        task.didReceive(URLResponse(url: url, mimeType: type, expectedContentLength: data.count, textEncodingName: "utf-8"))
        task.didReceive(data)
        task.didFinish()
    }

    // MARK: Links and the body's life

    func webView(_ webView: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard let url = action.request.url else { return .cancel }
        if url.scheme == Self.scheme, action.navigationType == .other { return .allow }
        // Any other navigation is a link the person clicked: the core says what it does.
        if action.navigationType == .linkActivated || action.targetFrame?.isMainFrame != false {
            model?.link(message, href: url.absoluteString)
        }
        return .cancel
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        model?.shows(message, true)
        Task { @MainActor [weak self] in
            let height = try? await webView.callAsyncJavaScript(
                "return Math.ceil(document.documentElement.scrollHeight)", contentWorld: .defaultClient)
            if let height = height as? Double { self?.measured(CGFloat(height)) }
        }
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) {
        ClientModel.shared.note("web view: the body failed: \(error.localizedDescription)")
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        ClientModel.shared.note("web view: WebKit's content process ended; the body is loaded again")
        load()
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        if let height = message.body as? Double { measured(CGFloat(height)) }
        if let height = message.body as? Int { measured(CGFloat(height)) }
    }
}
#endif
