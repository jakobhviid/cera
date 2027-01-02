// The Mac's reminders through EventKit, for the Calendar window's Scheduled Reminders (cera-bridge's `SystemReminders`;
// DESIGN.md, "Reminders"; D-0082). Only EventKit's plain operations are here: which reminders show, where, in what
// words, what the ring or a drag means and how a rule reads are the core's (`cera_core::reminders`,
// `cera_calendar::reminders`, the bridge's `reminder_records`).
//
// The person is asked only when they turn Scheduled Reminders on (`ask`), never by a read: macOS asks in the core's
// name, whose Info.plist holds the words (`NSRemindersFullAccessUsageDescription`); the sandbox's calendars entitlement
// covers reminders too. Reminders is EventKit's separate permission from the calendars' (full access to reminders,
// macOS 14 and later). Nothing of a reminder is logged, and nothing of one leaves the Mac.
import AppKit
import CeraCoreBridge
import CoreGraphics
import EventKit
import Foundation
import OSLog

final class SystemReminders: CeraCoreBridge.SystemReminders, @unchecked Sendable {
    private let log: Logger
    /// One store for the core's life, made again once the person allows access (a store made before lists nothing).
    private var store = EKEventStore()
    private let lock = NSLock()
    /// The person allowed access in this process: EventKit's `authorizationStatus` keeps saying "not determined" after
    /// the grant until the process starts again (seen on macOS 27, 2027-01-02), so the answer to the request is kept.
    private var granted = false
    /// Called when EventKit says its store changed (Reminders, a sync): the core reads them again.
    var changed: (() -> Void)?
    private var observer: NSObjectProtocol?

    init(tree: Tree) {
        log = tree.log
        observe()
    }

    deinit {
        if let observer { NotificationCenter.default.removeObserver(observer) }
    }

    private func observe() {
        if let observer { NotificationCenter.default.removeObserver(observer) }
        observer = NotificationCenter.default.addObserver(forName: .EKEventStoreChanged, object: locked { store }, queue: nil) { [weak self] _ in
            self?.changed?()
        }
    }

    private func locked<T>(_ body: () throws -> T) rethrows -> T {
        lock.lock()
        defer { lock.unlock() }
        return try body()
    }

    // MARK: Access

    func access() -> CalendarAccess {
        switch EKEventStore.authorizationStatus(for: .reminder) {
        case .notDetermined: locked { granted } ? .allowed : .notAsked
        case .fullAccess: .allowed
        // Write-only access cannot read them back.
        case .writeOnly, .denied, .restricted: .denied
        @unknown default: .denied
        }
    }

    func ask() -> CalendarAccess {
        guard access() == .notAsked else { return access() }
        let answered = DispatchSemaphore(value: 0)
        locked { store }.requestFullAccessToReminders { [log, weak self] granted, error in
            if let error { log.notice("the Mac's reminders were not allowed: \(error.localizedDescription, privacy: .public)") }
            log.notice("the Mac's reminders allowed: \(granted, privacy: .public)")
            if let self { self.locked { self.granted = granted } }
            answered.signal()
        }
        answered.wait()
        let now = access()
        if now == .allowed {
            locked { store = EKEventStore() }
            observe()
        }
        return now
    }

    private func allowed() throws {
        guard access() == .allowed else { throw SystemError.Refused(said: "Cera may not use your reminders: System Settings, Privacy & Security, Reminders") }
    }

    // MARK: Lists

    func lists() throws -> [ReminderList] {
        try allowed()
        return locked {
            store.calendars(for: .reminder).map {
                ReminderList(id: $0.calendarIdentifier, name: $0.title, colour: Self.hex($0.cgColor), writable: $0.allowsContentModifications)
            }
        }
    }

    private static func hex(_ color: CGColor?) -> String {
        guard let color, let srgb = CGColorSpace(name: CGColorSpace.sRGB),
              let converted = color.converted(to: srgb, intent: .defaultIntent, options: nil),
              let parts = converted.components, parts.count >= 3
        else { return "" }
        let byte = { (part: CGFloat) in Int((min(max(part, 0), 1) * 255).rounded()) }
        return String(format: "#%02x%02x%02x", byte(parts[0]), byte(parts[1]), byte(parts[2]))
    }

    // MARK: Reminders

    /// The reminders to do due from `from` to `to`, and those done in the year before `from` or since (a done one shows
    /// on the day it was due, and EventKit finds done ones by when they were done).
    func reminders(from: Int64, to: Int64) throws -> [SystemReminder] {
        try allowed()
        let start = Date(timeIntervalSince1970: TimeInterval(from))
        let end = Date(timeIntervalSince1970: TimeInterval(to))
        let (toDo, done) = locked {
            (
                store.predicateForIncompleteReminders(withDueDateStarting: start, ending: end, calendars: nil),
                store.predicateForCompletedReminders(withCompletionDateStarting: start.addingTimeInterval(-366 * 86_400), ending: nil, calendars: nil)
            )
        }
        return (fetch(toDo) + fetch(done)).compactMap(Self.reminder(of:))
    }

    private func fetch(_ predicate: NSPredicate) -> [EKReminder] {
        let answered = DispatchSemaphore(value: 0)
        var found: [EKReminder] = []
        _ = locked { store }.fetchReminders(matching: predicate) { reminders in
            found = reminders ?? []
            answered.signal()
        }
        answered.wait()
        return found
    }

    private static func reminder(of reminder: EKReminder) -> SystemReminder? {
        guard let due = reminder.dueDateComponents, let year = due.year, let month = due.month, let day = due.day else { return nil }
        let hasTime = due.hour != nil && due.hour != NSDateComponentUndefined
        return SystemReminder(
            id: reminder.calendarItemIdentifier,
            list: reminder.calendar?.calendarIdentifier ?? "",
            title: reminder.title ?? "",
            dueDay: String(format: "%04d-%02d-%02d", year, month, day),
            dueTime: hasTime ? String(format: "%02d:%02d", due.hour ?? 0, due.minute ?? 0) : nil,
            zone: hasTime ? due.timeZone?.identifier : nil,
            done: reminder.isCompleted,
            priority: UInt32(max(reminder.priority, 0)),
            notes: reminder.notes ?? "",
            url: reminder.url?.absoluteString ?? "",
            rules: (reminder.recurrenceRules ?? []).compactMap(SystemCalendars.eventRule(from:)),
            keepRules: false)
    }

    /// The fields the core wrote, put on `reminder`.
    private func apply(_ fields: SystemReminder, to reminder: EKReminder) throws {
        if reminder.calendar?.calendarIdentifier != fields.list {
            guard let list = store.calendar(withIdentifier: fields.list) else { throw SystemError.Refused(said: "the list is gone") }
            reminder.calendar = list
        }
        reminder.title = fields.title
        reminder.dueDateComponents = Self.components(day: fields.dueDay, time: fields.dueTime, zone: fields.zone)
        reminder.isCompleted = fields.done
        reminder.priority = Int(fields.priority)
        reminder.notes = fields.notes.isEmpty ? nil : fields.notes
        reminder.url = fields.url.isEmpty ? nil : URL(string: fields.url)
        if !fields.keepRules {
            reminder.recurrenceRules = fields.rules.isEmpty ? nil : fields.rules.map(SystemCalendars.recurrenceRule(of:))
        }
    }

    private static func components(day: String?, time: String?, zone: String?) -> DateComponents? {
        guard let day else { return nil }
        let parts = day.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return nil }
        var components = DateComponents(calendar: Calendar(identifier: .gregorian), year: parts[0], month: parts[1], day: parts[2])
        if let time {
            let clock = time.split(separator: ":").compactMap { Int($0) }
            if clock.count == 2 {
                components.hour = clock[0]
                components.minute = clock[1]
                components.timeZone = zone.flatMap(TimeZone.init(identifier:)) ?? .current
            }
        }
        return components
    }

    func write(reminder fields: SystemReminder) throws {
        try allowed()
        try locked {
            guard let reminder = store.calendarItem(withIdentifier: fields.id) as? EKReminder else { throw SystemError.Refused(said: "the reminder is gone") }
            try apply(fields, to: reminder)
            do {
                try store.save(reminder, commit: true)
            } catch {
                throw SystemError.Refused(said: error.localizedDescription)
            }
        }
    }

    func make(reminder fields: SystemReminder) throws -> String {
        try allowed()
        return try locked {
            let reminder = EKReminder(eventStore: store)
            guard let list = store.calendar(withIdentifier: fields.list) else { throw SystemError.Refused(said: "the list is gone") }
            reminder.calendar = list
            try apply(fields, to: reminder)
            do {
                try store.save(reminder, commit: true)
            } catch {
                throw SystemError.Refused(said: error.localizedDescription)
            }
            return reminder.calendarItemIdentifier
        }
    }

    func remove(id: String) throws {
        try allowed()
        try locked {
            guard let reminder = store.calendarItem(withIdentifier: id) as? EKReminder else { return }
            do {
                try store.remove(reminder, commit: true)
            } catch {
                throw SystemError.Refused(said: error.localizedDescription)
            }
        }
    }

    /// Opens Reminders at the reminder: its ReminderKit link, or Reminders itself where that is refused.
    func show(id: String) throws {
        DispatchQueue.main.async {
            let workspace = NSWorkspace.shared
            if let link = URL(string: "x-apple-reminderkit://REMCDReminder/\(id)"), workspace.urlForApplication(toOpen: link) != nil {
                workspace.open(link)
            } else if let app = workspace.urlForApplication(withBundleIdentifier: "com.apple.reminders") {
                workspace.openApplication(at: app, configuration: NSWorkspace.OpenConfiguration())
            }
        }
    }
}
