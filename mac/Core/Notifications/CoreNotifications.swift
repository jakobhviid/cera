// The core process's notifications (docs/design/mac-process-model.md, 6, "Notifications"; docs/design/mac.md, 3.8),
// posted under the core's bundle, "Cera", through UNUserNotificationCenter. The core decides each one and every word
// of it (cera_core::notify::notice, through cera-bridge's `Notifications`): its title, the account's label as the
// subtitle, its body, its kind's buttons, what its click and buttons do, its conversation, whether it is
// time-sensitive, and the reminders handed to the system a day ahead so they fire though the core has quit. Swift lays
// them out: a new message as a communication notification (INSendMessageIntent, the sender's picture, a Focus that
// lets chosen people through), the rest as they are.
//
// A click or a button comes back to the core (`CoreProcess.answer`) with what the notice carried (`userInfo`'s
// "answers"), so one answered after the core had quit, or in a later run, is answered as it was posted; the core says
// which app to bring forward and which link to open, and does the rest itself (CoreApp.swift's delegate).
import AppKit
import CeraCoreBridge
import Intents
import UserNotifications

final class CoreNotifications: Notifications, @unchecked Sendable {
    private let tree: Tree
    private var center: UNUserNotificationCenter { UNUserNotificationCenter.current() }

    init(tree: Tree) {
        self.tree = tree
    }

    /// Where a notice's answers are kept in its `userInfo`.
    static let answersKey = "answers"

    /// Every kind the core posts, registered before any is posted: its buttons in the core's words (one that opens a
    /// window or a link brings Cera forward), and what the lock screen says in its place while previews are hidden.
    static func register() {
        let kinds = categories().map { kind in
            UNNotificationCategory(
                identifier: kind.id,
                actions: kind.buttons.map { button in
                    UNNotificationAction(identifier: button.key, title: button.title, options: button.opens ? [.foreground] : [])
                },
                intentIdentifiers: [],
                hiddenPreviewsBodyPlaceholder: kind.hiddenWords,
                options: []
            )
        }
        UNUserNotificationCenter.current().setNotificationCategories(Set(kinds))
    }

    // MARK: What the core tells (on the bridge's threads)

    func post(notice: Posted) {
        add(notice)
    }

    func withdraw(ids: [String]) {
        center.removeDeliveredNotifications(withIdentifiers: ids)
        center.removePendingNotificationRequests(withIdentifiers: ids)
        tree.log.notice("withdrew \(ids.count) notification(s)")
    }

    func handAhead(account: String, notices: [Posted]) {
        // The account's reminders held ahead that are no longer in the set go; those in it are added again over
        // themselves (their words may have changed). One already shown is not touched.
        let prefix = "reminder/\(account)/"
        let wanted = Set(notices.map(\.id))
        let pending = pendingIdentifiers()
        let gone = pending.filter { $0.hasPrefix(prefix) && !wanted.contains($0) }
        if !gone.isEmpty { center.removePendingNotificationRequests(withIdentifiers: gone) }
        for notice in notices { add(notice) }
        tree.log.notice("reminders handed ahead for an account: \(notices.count), \(gone.count) taken back")
    }

    /// The person's leave, asked once an account is there (the core calls it after the first sign-in, or at a start
    /// with an account); the system asks only the first time.
    func allow() {
        let tree = self.tree
        center.requestAuthorization(options: [.alert, .sound, .badge]) { granted, error in
            tree.log.notice("notifications allowed: \(granted)\(error.map { " (\($0.localizedDescription))" } ?? "", privacy: .public)")
        }
    }

    func shown() -> [String] {
        let delivered = DispatchSemaphore(value: 0)
        let shown = Heard()
        center.getDeliveredNotifications { notifications in
            shown.identifiers = notifications.map(\.request.identifier)
            delivered.signal()
        }
        delivered.wait()
        return shown.identifiers + pendingIdentifiers()
    }

    // MARK: Laying a notice out

    /// What the center answered, read once its answer has been waited for.
    private final class Heard: @unchecked Sendable {
        var identifiers: [String] = []
    }

    private func pendingIdentifiers() -> [String] {
        let done = DispatchSemaphore(value: 0)
        let pending = Heard()
        center.getPendingNotificationRequests { requests in
            pending.identifiers = requests.map(\.identifier)
            done.signal()
        }
        done.wait()
        return pending.identifiers
    }

    private func add(_ notice: Posted) {
        let content = UNMutableNotificationContent()
        content.title = notice.title
        if let subtitle = notice.subtitle { content.subtitle = subtitle }
        content.body = notice.body
        content.categoryIdentifier = notice.category
        content.userInfo = [CoreNotifications.answersKey: notice.answers]
        content.sound = .default
        content.interruptionLevel = notice.urgent ? .timeSensitive : .active
        if let group = notice.group { content.threadIdentifier = group }
        var shown: UNNotificationContent = content
        if let sender = notice.sender {
            do {
                shown = try content.updating(from: message(from: sender, notice: notice))
            } catch {
                tree.log.error("a message's notification not made a communication one: \(error.localizedDescription, privacy: .public)")
            }
        }
        var trigger: UNNotificationTrigger?
        if let at = notice.at {
            let date = Date(timeIntervalSince1970: TimeInterval(at))
            if date.timeIntervalSinceNow >= 1 {
                let parts = Calendar.current.dateComponents([.year, .month, .day, .hour, .minute, .second], from: date)
                trigger = UNCalendarNotificationTrigger(dateMatching: parts, repeats: false)
            }
        }
        let request = UNNotificationRequest(identifier: notice.id, content: shown, trigger: trigger)
        let tree = self.tree
        let kind = notice.category
        let ahead = trigger != nil
        center.add(request) { error in
            if let error {
                tree.log.error("a \(kind, privacy: .public) notification not posted: \(error.localizedDescription, privacy: .public)")
            } else {
                tree.log.notice("\(ahead ? "handed ahead" : "posted", privacy: .public) a \(kind, privacy: .public) notification")
            }
        }
    }

    /// The message as an incoming one from its sender, donated, for the communication notification.
    private func message(from sender: PostedSender, notice: Posted) -> INSendMessageIntent {
        let handle = INPersonHandle(value: sender.address, type: .emailAddress)
        let person = INPerson(
            personHandle: handle,
            nameComponents: nil,
            displayName: sender.name,
            image: sender.picture.map { INImage(imageData: $0) },
            contactIdentifier: nil,
            customIdentifier: sender.address
        )
        let intent = INSendMessageIntent(
            recipients: nil,
            outgoingMessageType: .outgoingMessageText,
            content: notice.body,
            speakableGroupName: nil,
            conversationIdentifier: notice.group,
            serviceName: nil,
            sender: person,
            attachments: nil
        )
        let interaction = INInteraction(intent: intent, response: nil)
        interaction.direction = .incoming
        let tree = self.tree
        interaction.donate { error in
            if let error { tree.log.error("a message's sender not donated: \(error.localizedDescription, privacy: .public)") }
        }
        return intent
    }
}
