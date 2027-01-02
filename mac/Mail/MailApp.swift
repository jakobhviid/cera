// Cera Mail: its window (the sidebar and the list, mac/Mail/Viewer/), the sign-in window, and the menus and the Dock
// menu the core makes (mac/Shared/Client/Menus.swift), the Message menu's items as the list's selection says.
import AppKit
import CeraClientBridge
import SwiftUI

@main
struct MailApp: App {
    @NSApplicationDelegateAdaptor(MailAppDelegate.self) private var delegate
    private let model = ClientModel.shared

    init() {
        ClientModel.shared.start()
        IntentCheck.launch()
        // The conversation in the key window answers first (its tools, the text size, the person pane), then a composer,
        // then the list's window.
        MenuServing.stands = {
            // Drawn again when the Mail window in front changes, or the first one opens.
            _ = MailWindows.Seen.shared.changes
            return ConversationCommands.stands($0) ?? Composers.shared.stands($0) ?? MailWindows.front?.stands($0)
        }
        ClientModel.shared.windowCommand = {
            ConversationCommands.choose($0) || Composers.shared.choose($0) || MailWindows.front?.choose($0) == true
        }
        Looking.shows = { window, seen in
            (MailWindows.all.first { $0.window === window } ?? MailWindows.front)?.shows(seen: seen) ?? [:]
        }
        // Where the main window is, for the next opening (the list's place and the conversation shown); a New Viewer
        // Window and a viewer are not kept.
        KeptPlace.shared.follow {
            MailWindows.primary.map { KeptRequest.mail(list: $0.place, shown: $0.conversation?.key) }
        }
        // A conversation's own window is a viewer, for an agent's look.
        let classify = Looking.classify
        Looking.classify = { window, app in
            window.identifier?.rawValue.hasPrefix("conversation") == true ? "viewer" : classify(window, app)
        }
    }

    var body: some Scene {
        SwiftUI.Window(Tree.current.name(of: .mail), id: "main") {
            MailWindow(model: model, primary: true).goToCard().composerOpener().meetingOpener()
        }
            .defaultLaunchBehavior(GoToModel.startedForGoTo ? .suppressed : .automatic)
            .restorationBehavior(GoToModel.startedForGoTo ? .disabled : .automatic)
            .commands {
                CoreMenus(model: model)
                // A Window scene shows no File menu of its own: the core's, with New Message (as Contacts').
                CoreMenu(model: model, key: "file")
                CoreMenu(model: model, key: "mailbox")
                CoreMenu(model: model, key: "message")
            }
        // A second whole Mail window on the same mailboxes (New Viewer Window, ⌥⌘N): its own places, list, selection and
        // conversation, tabbed where the system says "Prefer tabs", never restored at launch.
        WindowGroup(Tree.current.name(of: .mail), id: MailWindows.viewerID) {
            MailWindow(model: model, primary: false).goToCard().composerOpener()
        }
        .restorationBehavior(.disabled)
        .defaultSize(width: 1100, height: 720)
        // A composer per message being written (mac/Mail/Composer/), never restored at launch: a draft is in Drafts.
        WindowGroup("New Message", id: "composer", for: ComposerKey.self) { $key in
            if let key { ComposerWindow(key: key) }
        }
        .restorationBehavior(.disabled)
        // Never shown by the system on its own (a launch, a reopen by `open -a`): only by a message being written.
        .defaultLaunchBehavior(.suppressed)
        .defaultSize(width: 720, height: 620)
        // A conversation in a window of its own, by its mailbox row's key (Open in New Window).
        WindowGroup(id: "conversation", for: String.self) { $key in
            if let key { ConversationWindow(key: key).goToCard(viewer: key) }
        }
        .defaultLaunchBehavior(.suppressed)
        // A Proton Meet meeting's window (mac/Mail/Meet/), one per meeting.
        MeetingScene()
        SignInWindow(model: model)
        KeyboardShortcutsWindow(model: model)
        SettingsWindow(model: model)
    }
}

/// Mail's app delegate: Edit ▸ Undo (⌘Z) reaches it from whatever window is in front when no text being edited takes
/// the key first (the list has its own, the conversation and the sidebar have none), and the core takes back the last
/// thing done that it can take back (a mark, a move, a snooze, a send still waiting; `undo` in `cera_core::remote`),
/// or says there is nothing to undo. The core decides what and whether; this only sends the command.
@MainActor
final class MailAppDelegate: AppDelegate {
    @objc func undo(_ sender: Any?) { ClientModel.shared.command("undo") }

    func applicationWillFinishLaunching(_ notification: Notification) { NSApp.servicesProvider = self }

    /// Services, New Message with Selection (Info.plist's `NSServices`): the selected text of any app, a composer on it
    /// as the Share menu's is, the same address taken the same way (`ShareLink`, `Outside`); the core makes the message.
    @objc func newMessageWithSelection(_ pasteboard: NSPasteboard, userData: String, error: AutoreleasingUnsafeMutablePointer<NSString>) {
        guard let text = pasteboard.string(forType: .string), !text.isEmpty, let url = ShareLink.url(title: "", text: text, link: "") else {
            error.pointee = "There is no text selected."
            return
        }
        Outside.shared.take([url])
        // The composer comes forward as a `mailto:` link's does; the main window is not raised over it.
        NSApp.activate()
    }
}
