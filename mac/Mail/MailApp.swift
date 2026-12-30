// Cera Mail, empty for now: its window says hello from the core (mac/Shared/Frame/) and draws one message body in a
// WKWebView from Cera's own scheme, the check of mac-process-model.md, section 11, row 8.
import SwiftUI
import WebKit

@main
struct MailApp: App {
    init() { Connection.shared.start() }

    var body: some Scene {
        Window(Tree.current.name(of: .mail), id: "main") {
            FrameWindow(connection: Connection.shared) {
                BodyView().frame(minHeight: 160).border(.separator)
            }
        }
        .commands { FrameCommands(connection: Connection.shared) }
    }
}

/// A body served by Cera's scheme, as Mail's conversation will draw one (ARCHITECTURE.md, "The Mac"): JavaScript off,
/// and a content rule list that blocks every load but the scheme's. The body asks for a picture of its own and a remote
/// one; launch arguments for the measurement: `-remotePicture URL` (default a server on the Mac's loopback, whose log
/// shows whether it was asked) and `-bodyRules NO` (the rule list left off, to show it is what refuses).
struct BodyView: NSViewRepresentable {
    func makeNSView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.setURLSchemeHandler(context.coordinator, forURLScheme: BodyScheme.scheme)
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = context.coordinator
        context.coordinator.load(into: view)
        return view
    }

    func updateNSView(_ view: WKWebView, context: Context) {}

    func makeCoordinator() -> BodyScheme { BodyScheme() }
}

@MainActor
final class BodyScheme: NSObject, WKURLSchemeHandler, WKNavigationDelegate {
    static let scheme = "cera-body"
    private let remote = UserDefaults.standard.string(forKey: "remotePicture") ?? "http://127.0.0.1:8765/remote.png"
    // A launch argument arrives as text ("NO"), which bool(forKey:) reads; absent, the rules are on.
    private let rules = UserDefaults.standard.object(forKey: "bodyRules") == nil || UserDefaults.standard.bool(forKey: "bodyRules")

    func load(into view: WKWebView) {
        let request = URLRequest(url: URL(string: "\(Self.scheme)://message/body")!)
        guard rules else {
            note("the body loaded with no rule list")
            view.load(request)
            return
        }
        // Every load blocked, then the scheme's let through.
        let list = """
            [{"trigger":{"url-filter":".*"},"action":{"type":"block"}},
             {"trigger":{"url-filter":"^\(Self.scheme):"},"action":{"type":"ignore-previous-rules"}}]
            """
        WKContentRuleListStore.default().compileContentRuleList(
            forIdentifier: "cera-body", encodedContentRuleList: list
        ) { compiled, error in
            MainActor.assumeIsolated {
                if let compiled {
                    view.configuration.userContentController.add(compiled)
                    self.note("the body loaded under the rule list")
                } else {
                    self.note("the rule list did not compile: \(error?.localizedDescription ?? "?")")
                }
                view.load(request)
            }
        }
    }

    func webView(_ webView: WKWebView, start task: any WKURLSchemeTask) {
        let url = task.request.url!
        note("served \(url.absoluteString)")
        let (data, type): (Data, String)
        if url.path == "/picture.png" {
            (data, type) = (Self.picture(), "image/png")
        } else {
            let html = """
                <html><body style="font: 14px -apple-system">
                <p>A message body from Cera's scheme. The square is its own picture; the remote picture beside it
                (\(remote)) is refused by the rule list.</p>
                <img src="\(Self.scheme)://message/picture.png" width="48" height="48">
                <img src="\(remote)" width="48" height="48" alt="remote">
                </body></html>
                """
            (data, type) = (Data(html.utf8), "text/html")
        }
        task.didReceive(URLResponse(url: url, mimeType: type, expectedContentLength: data.count, textEncodingName: "utf-8"))
        task.didReceive(data)
        task.didFinish()
    }

    func webView(_ webView: WKWebView, stop task: any WKURLSchemeTask) {}

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        note("the body drawn")
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation!, withError error: any Error) {
        note("the body failed: \(error.localizedDescription)")
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: any Error) {
        note("the body did not start: \(error.localizedDescription)")
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        note("WebKit's content process ended")
    }

    private func note(_ text: String) { Connection.shared.note("web view: \(text)") }

    private static func picture() -> Data {
        let image = NSImage(size: NSSize(width: 48, height: 48), flipped: false) { rect in
            NSColor.systemTeal.setFill()
            rect.fill()
            return true
        }
        guard let tiff = image.tiffRepresentation, let bitmap = NSBitmapImageRep(data: tiff),
            let png = bitmap.representation(using: .png, properties: [:])
        else { return Data() }
        return png
    }
}
