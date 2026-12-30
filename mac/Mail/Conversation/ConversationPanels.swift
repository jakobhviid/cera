// What a conversation shows beside itself: a message's headers or original in a window of its own, and the question
// before a link the core does not trust. Every word is the core's (`cera_core::reading`, `cera_core::links`).
#if CERA_MAIL
import AppKit
import CeraClientBridge

/// Show Headers and Show Original: the core's text (cut at 1 MiB, saying so) in a window that only reads it.
@MainActor
enum TextWindow {
    private static var open: [NSWindow] = []

    static func show(title: String, text: String) {
        let scroll = NSTextView.scrollableTextView()
        guard let view = scroll.documentView as? NSTextView else { return }
        view.isEditable = false
        view.isSelectable = true
        view.font = .monospacedSystemFont(ofSize: NSFont.smallSystemFontSize, weight: .regular)
        view.string = text
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 720, height: 520),
            styleMask: [.titled, .closable, .resizable, .miniaturizable], backing: .buffered, defer: false)
        window.title = title
        window.identifier = NSUserInterfaceItemIdentifier("text")
        window.contentView = scroll
        window.isReleasedWhenClosed = false
        window.center()
        window.makeKeyAndOrderFront(nil)
        open.removeAll { !$0.isVisible }
        open.append(window)
    }
}

/// A link clicked that the core asks about first, and one it does not open.
@MainActor
enum LinkQuestion {
    /// The core's question, the host bold where it stands in the address; Cancel the default, Copy Link, Open Anyway.
    static func ask(
        href: String, title: String, words: String, address: (String, String, String),
        cancel: String, copy: String, open: String
    ) {
        let alert = NSAlert()
        alert.messageText = title
        alert.informativeText = words
        let shown = NSMutableAttributedString(string: address.0, attributes: [.font: NSFont.systemFont(ofSize: 12)])
        shown.append(NSAttributedString(string: address.1, attributes: [.font: NSFont.boldSystemFont(ofSize: 12)]))
        shown.append(NSAttributedString(string: address.2, attributes: [.font: NSFont.systemFont(ofSize: 12)]))
        let field = NSTextField(labelWithAttributedString: shown)
        field.lineBreakMode = .byCharWrapping
        field.preferredMaxLayoutWidth = 320
        field.isSelectable = true
        alert.accessoryView = field
        alert.addButton(withTitle: cancel)
        alert.addButton(withTitle: copy)
        alert.addButton(withTitle: open)
        alert.buttons[2].hasDestructiveAction = true
        switch alert.runModal() {
        case .alertSecondButtonReturn: put(href)
        case .alertThirdButtonReturn: if let url = URL(string: href) { NSWorkspace.shared.open(url) }
        default: break
        }
    }

    /// The core's words for a link it does not open, with Copy Link.
    static func refused(href: String, words: String, copy: String) {
        let alert = NSAlert()
        alert.messageText = words
        alert.addButton(withTitle: "OK")
        alert.addButton(withTitle: copy)
        if alert.runModal() == .alertSecondButtonReturn { put(href) }
    }

    private static func put(_ href: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(href, forType: .string)
    }
}
#endif
