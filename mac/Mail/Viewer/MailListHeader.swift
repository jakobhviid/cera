// The list header's filter and sort button (DESIGN.md, "The list"): a button whose menu is the core's
// (`cera_core::list_views::menu`, in the head's `menu`): what to show, one account's mail, the order, Show All Messages,
// each choice checked while it is on, the button drawn as active while the list is filtered or not in its default
// order. Filter and Sort… (⌘L) pops the same menu. Every word and which choice is on is the core's.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import SwiftUI

struct FilterButton: NSViewRepresentable {
    let mail: MailModel

    func makeCoordinator() -> Coordinator { Coordinator(mail: mail) }

    func makeNSView(context: Context) -> NSButton {
        let button = NSButton()
        button.bezelStyle = .toolbar
        button.isBordered = true
        button.imagePosition = .imageOnly
        button.target = context.coordinator
        button.action = #selector(Coordinator.pop(_:))
        context.coordinator.button = button
        mail.popFilter = { [weak coordinator = context.coordinator] in coordinator?.pop(nil) }
        return button
    }

    func updateNSView(_ button: NSButton, context: Context) {
        let shaped = mail.head?.shaped ?? false
        let title = ClientModel.shared.menus["view"]?.items.first { $0.command == "filter" }?.title ?? ""
        // A system symbol without a border (HIG, Toolbars), tinted with the accent while the list is filtered or sorted.
        button.image = NSImage(systemSymbolName: "line.3.horizontal.decrease", accessibilityDescription: title)
        button.contentTintColor = shaped ? .controlAccentColor : nil
        button.toolTip = [title, mail.head?.words].compactMap { $0 }.joined(separator: ": ")
        button.setAccessibilityLabel(title)
        // Dimmed over a search's results, which keep the search's order (`remote::search`).
        button.isEnabled = mail.searching == nil && !(mail.head?.menu.isEmpty ?? true)
    }

    @MainActor
    final class Coordinator: NSObject {
        let mail: MailModel
        weak var button: NSButton?

        init(mail: MailModel) { self.mail = mail }

        /// The core's menu, drawn below the button.
        @objc func pop(_ sender: Any?) {
            guard let button, let choices = mail.head?.menu, !choices.isEmpty else { return }
            let menu = NSMenu()
            menu.autoenablesItems = false
            for choice in choices {
                if choice.separator {
                    menu.addItem(.separator())
                } else if choice.heading {
                    menu.addItem(NSMenuItem.sectionHeader(title: choice.title))
                } else {
                    let item = NSMenuItem(title: choice.title, action: #selector(chosen(_:)), keyEquivalent: "")
                    item.target = self
                    item.state = choice.checked ? .on : .off
                    item.representedObject = Chosen(command: choice.command, to: choice.to)
                    menu.addItem(item)
                }
            }
            menu.popUp(positioning: nil, at: NSPoint(x: 0, y: button.bounds.height + 4), in: button)
        }

        @objc private func chosen(_ sender: NSMenuItem) {
            guard let chosen = sender.representedObject as? Chosen else { return }
            mail.onList(chosen.command, to: chosen.to)
        }
    }

    private final class Chosen: NSObject {
        let command: String
        let to: String?
        init(command: String, to: String?) {
            self.command = command
            self.to = to
        }
    }
}
#endif
