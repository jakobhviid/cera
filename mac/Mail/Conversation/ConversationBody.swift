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
        configuration.userContentController.add(context.coordinator, contentWorld: .defaultClient, name: BodyLoader.hovered)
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
        // The person's text size, from the core's head row; the body is drawn at it times the fit that brings a wide
        // body into the column (`messageFittingZoom`, the same sum GNOME's pane makes).
        loader.setPerson(CGFloat(model.zoom) / 100)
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
    /// The message the page sends from Cera's own script world when its size changed: its height, the width of its
    /// content and the width of its view, in CSS pixels.
    static let resized = "ceraResized"
    /// The message it sends when the pointer enters or leaves a link: the link's address, empty for none.
    static let hovered = "ceraHover"
    /// What is measured of the page, from Cera's script world.
    static let measure = """
        return [Math.ceil(document.documentElement.scrollHeight), Math.ceil(document.documentElement.scrollWidth),
                window.innerWidth];
        """
    /// Watches the page's size from Cera's script world: a picture that came, a font, the width; and the link the
    /// pointer is over.
    static let observer = """
        if (!window.ceraObserving) { window.ceraObserving = true;
          const tell = () => window.webkit.messageHandlers.\(resized).postMessage([
            Math.ceil(document.documentElement.scrollHeight), Math.ceil(document.documentElement.scrollWidth),
            window.innerWidth]);
          const watch = new ResizeObserver(tell); watch.observe(document.documentElement);
          if (document.body) watch.observe(document.body);
          for (const picture of document.images) if (!picture.complete) picture.addEventListener('load', tell);
          const over = (address) => window.webkit.messageHandlers.\(hovered).postMessage(address);
          document.addEventListener('mouseover', (event) => {
            const link = event.target.closest ? event.target.closest('a[href]') : null;
            over(link ? link.href : ''); }, true);
          document.addEventListener('mouseout', (event) => { if (!event.relatedTarget) over(''); }, true);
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
    /// The body is a page being printed, not one shown: nothing is marked read, and `onFinish` runs once it loaded.
    var printing = false
    var onFinish: (() -> Void)?
    private var ruled = false
    /// The person's text size, 1 at 100%, and the last width fitted at, for the corrections below.
    private var person: CGFloat = 1
    private var lastWidth = 0.0
    private var tries = BodyLoader.tries
    private static let tries = 20

    /// The person's size changed (or is first known): the page is drawn at it, and fitted again.
    func setPerson(_ size: CGFloat) {
        guard abs(size - person) > 0.001 || view?.pageZoom != size && tries == Self.tries && lastWidth == 0 else { return }
        person = size
        tries = Self.tries
        view?.pageZoom = size
        measureNow()
    }

    /// The page measured again from Cera's own script world.
    func measureNow() {
        guard let view else { return }
        Task { @MainActor [weak self] in
            let result = try? await view.callAsyncJavaScript(Self.measure, contentWorld: .defaultClient)
            guard let numbers = (result as? [Any])?.compactMap({ ($0 as? NSNumber)?.doubleValue }), numbers.count == 3
            else { return }
            self?.sized(numbers)
        }
    }

    /// A body's size as the page says it: the zoom that fits it to its view at the person's size, made as the page takes
    /// the view's new width (a zoom reaches the page a moment after it is set), then its height.
    private func sized(_ numbers: [Double]) {
        guard let view else { return }
        let (height, content, inner) = (numbers[0], numbers[1], numbers[2])
        let zoom = Double(view.pageZoom)
        if Double(view.bounds.width) != lastWidth {
            lastWidth = Double(view.bounds.width)
            tries = Self.tries
        }
        if view.bounds.width > 0, abs(inner * zoom - Double(view.bounds.width)) > 2, tries > 0 {
            tries -= 1
            retry()
            return
        }
        let fit = messageFittingZoom(zoom: zoom, content: content, inner: inner, person: Double(person))
        if abs(fit - zoom) > 0.01, tries > 0 {
            tries -= 1
            view.pageZoom = CGFloat(fit)
            retry()
            return
        }
        measured(CGFloat((height * zoom).rounded(.up)))
    }

    private func retry() {
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: .milliseconds(60))
            self?.measureNow()
        }
    }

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
        tries = Self.tries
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
        if printing {
            onFinish?()
            return
        }
        model?.shows(message, true)
        webView.pageZoom = person
        measureNow()
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) {
        ClientModel.shared.note("web view: the body failed: \(error.localizedDescription)")
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        ClientModel.shared.note("web view: WebKit's content process ended; the body is loaded again")
        load()
    }

    func userContentController(_ controller: WKUserContentController, didReceive message: WKScriptMessage) {
        if message.name == Self.hovered {
            model?.hover = (message.body as? String).flatMap { $0.isEmpty ? nil : $0 }
            return
        }
        guard let numbers = (message.body as? [Any])?.compactMap({ ($0 as? NSNumber)?.doubleValue }), numbers.count == 3
        else { return }
        sized(numbers)
    }
}
#endif
