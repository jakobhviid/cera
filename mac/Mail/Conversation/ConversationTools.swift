// What one message offers beside its text, and what the menus and keys do on the conversation in front (DESIGN.md, "The
// conversation"): its lock with the popover and Trust This Key, the shield, its background remembered for its sender,
// Print…, Save as File…, Report Phishing… and Block Sender…, and the text size. Each asks the core (`ReadingAsk`), which
// makes the calls GNOME's window makes and words everything; this file draws and sends, and decides nothing.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import UniformTypeIdentifiers
import WebKit

extension ConversationModel {
    // MARK: The lock and the shield

    /// The lock of `id`, read once its body shows (the SDK builds it from the body, so a folded message fetches
    /// nothing); again after a key is trusted or taken back.
    func readLock(_ id: UInt64) {
        guard let view, locksAsked.insert(id).inserted else { return }
        Task {
            let reply = await view.reading(ask: .lock(message: id))
            if case .lock(let lock) = reply.answer {
                self.locks[id] = lock
            } else {
                // A lock that cannot be read says nothing, and is read again with the next body shown.
                self.locksAsked.remove(id)
            }
        }
    }

    /// What the protection did to `id`, followed while the core says more may come (its tracker service writes as the
    /// body opens); the core waits for the store to change, so this asks nothing of Proton and nothing while it is quiet.
    func followShield(_ id: UInt64) {
        guard let view, following[id] == nil else { return }
        following[id] = Task {
            var wait = false
            while !Task.isCancelled {
                let reply = await view.reading(ask: .shield(message: id, wait: wait))
                guard !Task.isCancelled, case .shield(let shield) = reply.answer else { return }
                self.shields[id] = shield
                if !shield.more { return }
                wait = true
            }
        }
    }

    /// Trust This Key on the lock's popover: the sender's key pinned in their contact; the foot says so, with Undo.
    func trust(_ id: UInt64) {
        guard let view else { return }
        Task {
            let reply = await view.reading(ask: .trustKey(message: id))
            switch reply.answer {
            case .trusted(let said, let undo, let token):
                self.say(said, undo: (undo, { self.untrust(id, token: token) }))
                self.locksAsked.remove(id)
                self.readLock(id)
            case .refused(let words, _): self.say(words)
            default: break
            }
        }
    }

    private func untrust(_ id: UInt64, token: UInt64) {
        guard let view else { return }
        Task {
            let reply = await view.reading(ask: .untrustKey(message: id, token: token))
            switch reply.answer {
            case .done(let said): if let said { self.say(said) }
            case .refused(let words, _): self.say(words)
            default: break
            }
            self.locksAsked.remove(id)
            self.readLock(id)
        }
    }

    /// A line at the conversation's foot, gone after a few seconds, with an Undo where the core has one.
    func say(_ words: String, undo: (String, () -> Void)? = nil) {
        let line = Foot(words: words, undo: undo)
        foot = line
        Task {
            try? await Task.sleep(for: .seconds(8))
            if self.foot?.id == line.id { self.foot = nil }
        }
    }

    // MARK: The message's background

    /// The message `card` on the background `key` (`standard`, `light`, `dark`), remembered for its sender by the core;
    /// the body is read again from the store as it was shown.
    func background(_ key: String, of card: MessageCard) {
        guard let view, var showing = bodies[card.id]?.showing else { return }
        Task {
            let reply = await view.reading(ask: .background(message: card.id, background: key))
            if case .refused(let words, _) = reply.answer {
                self.say(words)
                return
            }
            showing.background = key
            self.load(card.id, showing: showing)
        }
    }

    /// Light or Dark Message: the message shown light goes dark, and the other way.
    func lightOrDark(_ card: MessageCard) {
        guard let shown = bodies[card.id]?.shown else { return }
        background(shown.light ? "dark" : "light", of: card)
    }

    // MARK: Print, Save as File, the sender

    /// Print…: the core's page, its head over the body opened light, through the system's print panel.
    func print(_ card: MessageCard) {
        guard let view else { return }
        Task {
            let reply = await view.reading(ask: .print(message: card.id))
            switch reply.answer {
            case .print(let title):
                PrintJob.run(model: self, message: card.id, title: title, html: String(decoding: reply.tail, as: UTF8.self))
            case .refused(let words, _): self.say(words)
            default: break
            }
        }
    }

    /// Save as File…: the message as an `.eml` where the person chooses, after the core's question for one that expires.
    func saveAsFile(_ card: MessageCard, confirmed: Bool = false) {
        guard let view else { return }
        Task {
            let reply = await view.reading(ask: .saveAsFile(message: card.id, confirmed: confirmed))
            switch reply.answer {
            case .asks(let question):
                if ClientModel.shared.confirm(question) { self.saveAsFile(card, confirmed: true) }
            case .file(let name, _, _):
                let panel = NSSavePanel()
                panel.nameFieldStringValue = name
                panel.allowedContentTypes = [UTType(filenameExtension: "eml") ?? .data]
                guard panel.runModal() == .OK, let target = panel.url else { return }
                do { try reply.tail.write(to: target, options: .atomic) } catch {
                    self.say(error.localizedDescription)
                }
            case .refused(let words, _): self.say(words)
            default: break
            }
        }
    }

    /// Report Phishing… or Block Sender… (`act`) on the sender of `card`, asked first in the core's words; Block
    /// Sender's Undo is the core's one Undo.
    func sender(_ act: String, of card: MessageCard, confirmed: Bool = false) {
        guard let view else { return }
        Task {
            let reply = await view.reading(ask: .sender(message: card.id, act: act, confirmed: confirmed))
            switch reply.answer {
            case .asks(let question):
                if ClientModel.shared.confirm(question) { self.sender(act, of: card, confirmed: true) }
            case .done(let said):
                guard let said else { return }
                self.say(said, undo: act == "block-sender" ? (readingUndoWords(), { ClientModel.shared.command("undo") }) : nil)
            case .refused(let words, _): self.say(words)
            default: break
            }
        }
    }

    // MARK: The message the keys and menus act on

    /// The message with focus in the conversation (the one last clicked), else the newest: what the tools act on.
    var target: MessageCard? {
        if let focus, let card = cards.first(where: { $0.id == focus }) { return card }
        return newest ?? cards.first
    }

    /// The conversation the menus, Go To and the keys act on: the one in the key window.
    @MainActor static weak var front: ConversationModel?
}

/// Print…: the core's page loaded in a web view of its own, then the system's print panel over the window.
@MainActor
enum PrintJob {
    private static var running: [(BodyLoader, WKWebView, NSWindow)] = []

    static func run(model: ConversationModel, message: UInt64, title: String, html: String) {
        let loader = BodyLoader()
        loader.model = model
        loader.message = message
        loader.html = html
        loader.printing = true
        let configuration = WKWebViewConfiguration()
        for scheme in BodyLoader.schemes { configuration.setURLSchemeHandler(loader, forURLScheme: scheme) }
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        configuration.websiteDataStore = .nonPersistent()
        let page = NSRect(x: 0, y: 0, width: 612, height: 792)
        let web = WKWebView(frame: page, configuration: configuration)
        web.navigationDelegate = loader
        // Laid out in a window that is never shown: a web view outside any window prints nothing.
        let holder = NSWindow(contentRect: page, styleMask: [.borderless], backing: .buffered, defer: false)
        holder.isReleasedWhenClosed = false
        holder.contentView = web
        loader.view = web
        running.append((loader, web, holder))
        loader.onFinish = {
            let operation = web.printOperation(with: NSPrintInfo.shared.copy() as? NSPrintInfo ?? NSPrintInfo.shared)
            operation.jobTitle = title
            operation.view?.frame = page
            if let window = NSApp.keyWindow {
                operation.runModal(for: window, delegate: nil, didRun: nil, contextInfo: nil)
            } else {
                operation.run()
            }
            running.removeAll { $0.1 === web }
        }
        loader.load()
    }
}

/// What the menu bar, Go To and the keys do on the conversation in the key window: the text size, the tools on its
/// message with focus, and the Message menu's commands in a viewer, which has no list to select in.
@MainActor
enum ConversationCommands {
    /// The commands the conversation does itself on a message.
    private static let tools: Set<String> = [
        "show-headers", "show-original", "save-as-file", "print", "light-or-dark", "report-phishing", "block-sender",
    ]
    private static let zoom: Set<String> = ["zoom-in", "zoom-out", "zoom-reset"]
    /// What a viewer's Message menu sends to the core on its conversation's row, as the window's toolbar does.
    private static let onRow: Set<String> = [
        "archive", "trash", "spam", "not-spam", "mark-read", "mark-unread", "star", "unstar", "move-to", "label-as",
        "snooze", "unsnooze", "delete-forever",
    ]

    /// Whether `item` shows and is on in the window in front, where the conversation has an opinion.
    static func stands(_ item: MenuItem) -> (shown: Bool, enabled: Bool)? {
        guard let command = item.command else { return nil }
        if command == "show-person-pane" || command == "hide-person-pane" {
            // A viewer has no pane; a Mail window has its own.
            if ConversationModel.front?.viewer == true { return (false, false) }
            return MailWindows.front?.pane.stands(command)
        }
        guard let conversation = ConversationModel.front else { return nil }
        if zoom.contains(command) { return (true, true) }
        if tools.contains(command) {
            if command == "light-or-dark" {
                return (NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua, conversation.target != nil)
            }
            return (true, conversation.target != nil)
        }
        // A viewer's Message menu: the core's selection for its one message (`Select` on its view).
        if conversation.actsOnItsRow, onRow.contains(command) || ConversationModel.answers.contains(command) {
            return conversation.standing(item)
        }
        return nil
    }

    /// Does `command` on the conversation in front; false where it is not the conversation's.
    static func choose(_ command: String) -> Bool {
        if command == "show-person-pane" || command == "hide-person-pane" { return MailWindows.front?.pane.choose(command) ?? false }
        guard let conversation = ConversationModel.front else { return false }
        if zoom.contains(command) {
            ClientModel.shared.command(command)
            return true
        }
        if tools.contains(command), let card = conversation.target {
            switch command {
            case "show-headers": conversation.text(of: card, original: false)
            case "show-original": conversation.text(of: card, original: true)
            case "save-as-file": conversation.saveAsFile(card)
            case "print": conversation.print(card)
            case "light-or-dark": conversation.lightOrDark(card)
            default: conversation.sender(command, of: card)
            }
            return true
        }
        guard conversation.actsOnItsRow else { return false }
        if ConversationModel.answers.contains(command) {
            if let card = conversation.replyTarget { conversation.answer(command, to: card) }
            return true
        }
        if onRow.contains(command) {
            conversation.run(command, onRow: conversation.key)
            return true
        }
        return false
    }
}
#endif
