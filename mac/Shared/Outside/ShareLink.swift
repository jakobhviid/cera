// What the Share menu's extension and the Services item hand to Cera Mail: a `cera-mail://share` address carrying the
// title, the text and the web link, percent-encoded. Both sides read and write it here (the extension compiles this file
// too), so they agree. It carries words and an address only, never a file: what becomes of them (the subject, the
// body, the link left out where it is not a web address) is the core's (`cera_core::outside::share`), and nothing is sent
// until the person does.
import Foundation

enum ShareLink {
    static let scheme = "cera-mail"

    struct Shared {
        let title: String
        let text: String
        let link: String
    }

    static func url(title: String, text: String, link: String) -> URL? {
        var parts = URLComponents()
        parts.scheme = scheme
        parts.host = "share"
        parts.queryItems = [("title", title), ("text", text), ("link", link)].filter { !$0.1.isEmpty }.map { URLQueryItem(name: $0.0, value: $0.1) }
        return parts.url
    }

    static func read(_ url: URL) -> Shared? {
        guard url.scheme?.lowercased() == scheme, url.host?.lowercased() == "share",
              let parts = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return nil }
        let value = { (name: String) in parts.queryItems?.first { $0.name == name }?.value ?? "" }
        return Shared(title: value("title"), text: value("text"), link: value("link"))
    }
}
