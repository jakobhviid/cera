// The Mac's calendars through EventKit, for Show Events in the System Calendar and Sync Calendars from the System
// (cera-bridge's `SystemCalendars`; DESIGN.md, "The system's calendars"; docs/design/system-calendars.md, "On the Mac").
// Only EventKit's plain operations are here: which calendar the mirror writes into, what it writes, what is read from
// the Mac's calendars and what Proton is asked are the core's (`cera_core::calendar::event_store`,
// `cera_core::system_calendars`, `cera_core::system_mirror`), which also write and read the iCalendar text.
//
// The mirror's calendars are made in the source of kind local ("On My Mac") and nowhere else, taken by its kind alone,
// never by its title nor the default calendar's source: where the Mac has none, `makeCalendar` refuses and the core
// offers no mirror, so no decrypted event reaches iCloud or another account (PRINCIPLES.md, 5).
//
// The person is asked only when they turn a row on in Settings, Sync (`ask`), never by a read: macOS asks in Cera
// Mail's name, the outer bundle's, whose Info.plist holds the words. Nothing of an event is logged.
import CeraCoreBridge
import CoreGraphics
import EventKit
import Foundation
import OSLog

final class SystemCalendars: CeraCoreBridge.SystemCalendars, @unchecked Sendable {
    private let log: Logger
    /// One store for the core's life, made again only once the person allows access (a store made before may list
    /// nothing until then). Its calls, and what is staged, are taken one at a time.
    private var store = EKEventStore()
    /// The events staged by `stage`, in order, for `commit` to name.
    private var staged: [EKEvent] = []
    private let lock = NSLock()
    /// The person allowed access in this process: EventKit's `authorizationStatus` may keep saying "not determined"
    /// after the grant until the process starts again (seen for reminders on macOS 27, 2027-01-02), so the answer to
    /// the request is kept.
    private var granted = false

    init(tree: Tree) {
        log = tree.log
    }

    private func locked<T>(_ body: () throws -> T) rethrows -> T {
        lock.lock()
        defer { lock.unlock() }
        return try body()
    }

    // MARK: Access

    func access() -> CalendarAccess {
        switch EKEventStore.authorizationStatus(for: .event) {
        case .notDetermined: locked { granted } ? .allowed : .notAsked
        case .fullAccess: .allowed
        // Write-only access is not enough: the mirror reads back what it wrote, and the sync reads every calendar.
        case .writeOnly, .denied, .restricted: .denied
        @unknown default: .denied
        }
    }

    func ask() -> CalendarAccess {
        guard access() == .notAsked else { return access() }
        let answered = DispatchSemaphore(value: 0)
        locked { store }.requestFullAccessToEvents { [log, weak self] granted, error in
            if let error { log.notice("the Mac's calendars were not allowed: \(error.localizedDescription, privacy: .public)") }
            log.notice("the Mac's calendars allowed: \(granted, privacy: .public)")
            if let self { self.locked { self.granted = granted } }
            answered.signal()
        }
        answered.wait()
        let now = access()
        if now == .allowed {
            locked {
                staged = []
                store = EKEventStore()
            }
        }
        return now
    }

    private func allowed() throws {
        guard access() == .allowed else { throw SystemError.Refused(said: "not allowed") }
    }

    // MARK: Calendars

    func localZone() -> String {
        TimeZone.current.identifier
    }

    /// The source of kind local, by its kind alone.
    private func local(_ store: EKEventStore) -> EKSource? {
        store.sources.first { $0.sourceType == .local }
    }

    func localSource() -> Bool {
        guard access() == .allowed else { return false }
        return locked { local(store) != nil }
    }

    func calendars() throws -> [EventCalendar] {
        try allowed()
        return locked {
            store.calendars(for: .event)
                // The birthdays are Contacts' cards shown as events, not a calendar of the person's.
                .filter { $0.type != .birthday }
                .map { EventCalendar(id: $0.calendarIdentifier, name: $0.title, place: Self.place(of: $0.source)) }
        }
    }

    /// Where a calendar lives as Calendar shows it: the local source is titled "Default" but shown as "On My Mac"
    /// (measured, macOS 27).
    private static func place(of source: EKSource?) -> String {
        guard let source else { return "" }
        return source.sourceType == .local ? "On My Mac" : source.title
    }

    func makeCalendar(name: String, red: Double, green: Double, blue: Double) throws -> String {
        try allowed()
        return try locked {
            guard let source = local(store) else { throw SystemError.Refused(said: "this Mac keeps no calendars of its own") }
            let calendar = EKCalendar(for: .event, eventStore: store)
            calendar.source = source
            calendar.title = name
            calendar.cgColor = CGColor(srgbRed: red, green: green, blue: blue, alpha: 1)
            do {
                try store.saveCalendar(calendar, commit: true)
            } catch {
                throw SystemError.Refused(said: error.localizedDescription)
            }
            return calendar.calendarIdentifier
        }
    }

    func styleCalendar(id: String, name: String, red: Double, green: Double, blue: Double) throws -> Bool {
        try allowed()
        return try locked {
            // Only a calendar of the local source is the mirror's to write into.
            guard let calendar = store.calendar(withIdentifier: id), calendar.source?.sourceType == .local else { return false }
            let color = CGColor(srgbRed: red, green: green, blue: blue, alpha: 1)
            guard calendar.title != name || calendar.cgColor != color else { return true }
            calendar.title = name
            calendar.cgColor = color
            do {
                try store.saveCalendar(calendar, commit: true)
            } catch {
                throw SystemError.Refused(said: error.localizedDescription)
            }
            return true
        }
    }

    func removeCalendar(id: String) throws {
        try allowed()
        try locked {
            guard let calendar = store.calendar(withIdentifier: id) else { return }
            do {
                try store.removeCalendar(calendar, commit: true)
            } catch {
                throw SystemError.Refused(said: error.localizedDescription)
            }
        }
    }

    // MARK: Writing

    func present(calendar: String, items: [String]) throws -> [String] {
        try allowed()
        return locked {
            items.filter { (store.calendarItem(withIdentifier: $0) as? EKEvent)?.calendar?.calendarIdentifier == calendar }
        }
    }

    func stage(calendar: String, writes: [EventWrite], removes: [String]) throws -> [String] {
        try allowed()
        return try locked {
            store.reset()
            staged = []
            guard let into = store.calendar(withIdentifier: calendar), into.source?.sourceType == .local else {
                throw SystemError.Refused(said: "the calendar is gone")
            }
            do {
                for item in removes {
                    // A series' event is its first occurrence; with the following ones it is the whole series.
                    guard let event = store.calendarItem(withIdentifier: item) as? EKEvent, event.calendar?.calendarIdentifier == calendar else { continue }
                    try store.remove(event, span: .futureEvents, commit: false)
                }
                for write in writes {
                    let event = EKEvent(eventStore: store)
                    event.calendar = into
                    Self.apply(write.fields, to: event)
                    if let rule = write.rule { event.recurrenceRules = [Self.rule(of: rule)] }
                    try store.save(event, span: .thisEvent, commit: false)
                    staged.append(event)
                }
            } catch {
                store.reset()
                staged = []
                throw SystemError.Refused(said: error.localizedDescription)
            }
            return staged.map(\.calendarItemIdentifier)
        }
    }

    func commit() throws -> [String] {
        try locked {
            defer { staged = [] }
            do {
                try store.commit()
            } catch {
                store.reset()
                throw SystemError.Refused(said: error.localizedDescription)
            }
            return staged.map(\.calendarItemIdentifier)
        }
    }

    func reset() {
        locked {
            store.reset()
            staged = []
        }
    }

    func amend(calendar: String, item: String, exceptions: [Int64], changed: [ChangedOccurrence]) throws {
        try allowed()
        try locked {
            guard let into = store.calendar(withIdentifier: calendar) else { throw SystemError.Refused(said: "the calendar is gone") }
            do {
                for original in exceptions {
                    guard let occurrence = occurrence(of: item, at: original, in: into) else { continue }
                    try store.remove(occurrence, span: .thisEvent, commit: false)
                }
                for each in changed {
                    guard let occurrence = occurrence(of: item, at: each.original, in: into) else {
                        log.notice("a changed occurrence was not found in its series on this Mac")
                        continue
                    }
                    Self.apply(each.fields, to: occurrence)
                    try store.save(occurrence, span: .thisEvent, commit: false)
                }
                try store.commit()
            } catch {
                store.reset()
                throw SystemError.Refused(said: error.localizedDescription)
            }
        }
    }

    /// The occurrence the series `item`'s rule gives at `original`, changed or not.
    private func occurrence(of item: String, at original: Int64, in calendar: EKCalendar) -> EKEvent? {
        let at = Date(timeIntervalSince1970: TimeInterval(original))
        let predicate = store.predicateForEvents(withStart: at.addingTimeInterval(-86_400), end: at.addingTimeInterval(86_400), calendars: [calendar])
        return store.events(matching: predicate).first { $0.calendarItemIdentifier == item && Self.seconds($0.occurrenceDate) == original }
    }

    // MARK: Reading

    func occurrences(calendar: String, from: Int64, to: Int64) throws -> [ListedOccurrence] {
        try allowed()
        return try locked {
            guard let source = store.calendar(withIdentifier: calendar) else { throw SystemError.Refused(said: "the calendar is gone") }
            let predicate = store.predicateForEvents(
                withStart: Date(timeIntervalSince1970: TimeInterval(from)), end: Date(timeIntervalSince1970: TimeInterval(to)), calendars: [source])
            return store.events(matching: predicate).map { event in
                ListedOccurrence(
                    item: event.calendarItemIdentifier, uid: event.calendarItemExternalIdentifier ?? event.calendarItemIdentifier,
                    occurrence: Self.seconds(event.occurrenceDate ?? event.startDate), detached: event.isDetached,
                    repeats: event.hasRecurrenceRules, fields: Self.fields(of: event))
            }
        }
    }

    func masters(items: [String]) throws -> [EventMaster] {
        try allowed()
        return locked {
            items.compactMap { item in
                guard let event = store.calendarItem(withIdentifier: item) as? EKEvent else { return nil }
                return EventMaster(item: item, fields: Self.fields(of: event), rules: (event.recurrenceRules ?? []).compactMap(Self.rule(from:)))
            }
        }
    }

    // MARK: Fields and rules

    private static func seconds(_ date: Date?) -> Int64 {
        Int64((date ?? .distantPast).timeIntervalSince1970.rounded())
    }

    private static func date(_ seconds: Int64) -> Date {
        Date(timeIntervalSince1970: TimeInterval(seconds))
    }

    private static func apply(_ fields: EventFields, to event: EKEvent) {
        event.title = fields.title
        event.location = fields.location.isEmpty ? nil : fields.location
        event.notes = fields.notes.isEmpty ? nil : fields.notes
        event.isAllDay = fields.allDay
        // No zone is a floating time, read in the Mac's zone as the core wrote it.
        event.timeZone = fields.allDay ? nil : fields.zone.flatMap(TimeZone.init(identifier:))
        event.startDate = date(fields.start)
        event.endDate = date(fields.end)
        event.availability = fields.free ? .free : .busy
        event.alarms = fields.alarms.isEmpty ? nil : fields.alarms.map { EKAlarm(relativeOffset: TimeInterval($0)) }
    }

    private static func fields(of event: EKEvent) -> EventFields {
        let start = event.startDate ?? .distantPast
        let alarms = (event.alarms ?? []).map { alarm -> Int64 in
            if let absolute = alarm.absoluteDate { return Int64(absolute.timeIntervalSince(start).rounded()) }
            return Int64(alarm.relativeOffset.rounded())
        }
        return EventFields(
            title: event.title ?? "", location: event.location ?? "", notes: event.notes ?? "", start: seconds(start),
            end: seconds(event.endDate), allDay: event.isAllDay, zone: event.isAllDay ? nil : event.timeZone?.identifier,
            free: event.availability == .free, alarms: alarms)
    }

    private static func numbers(_ values: [Int32]) -> [NSNumber]? {
        values.isEmpty ? nil : values.map { NSNumber(value: $0) }
    }

    private static func rule(of rule: EventRule) -> EKRecurrenceRule {
        let frequency: EKRecurrenceFrequency = switch rule.frequency {
        case .daily: .daily
        case .weekly: .weekly
        case .monthly: .monthly
        case .yearly: .yearly
        }
        let days = rule.daysOfWeek.compactMap { day in
            EKWeekday(rawValue: Int(day.weekday)).map { EKRecurrenceDayOfWeek($0, weekNumber: Int(day.week)) }
        }
        let end: EKRecurrenceEnd? = if let count = rule.count {
            EKRecurrenceEnd(occurrenceCount: Int(count))
        } else if let until = rule.until {
            EKRecurrenceEnd(end: date(until))
        } else {
            nil
        }
        return EKRecurrenceRule(
            recurrenceWith: frequency, interval: Int(max(rule.interval, 1)), daysOfTheWeek: days.isEmpty ? nil : days,
            daysOfTheMonth: numbers(rule.daysOfMonth), monthsOfTheYear: numbers(rule.months), weeksOfTheYear: numbers(rule.weeksOfYear),
            daysOfTheYear: numbers(rule.daysOfYear), setPositions: numbers(rule.setPositions), end: end)
    }

    private static func rule(from rule: EKRecurrenceRule) -> EventRule? {
        let frequency: RuleFrequency
        switch rule.frequency {
        case .daily: frequency = .daily
        case .weekly: frequency = .weekly
        case .monthly: frequency = .monthly
        case .yearly: frequency = .yearly
        @unknown default: return nil
        }
        let ints = { (values: [NSNumber]?) in (values ?? []).map(\.int32Value) }
        let end = rule.recurrenceEnd
        return EventRule(
            frequency: frequency, interval: UInt32(max(rule.interval, 1)),
            count: end.flatMap { $0.occurrenceCount > 0 ? UInt32($0.occurrenceCount) : nil },
            until: end?.endDate.map(seconds),
            daysOfWeek: (rule.daysOfTheWeek ?? []).map { RuleDay(weekday: UInt8($0.dayOfTheWeek.rawValue), week: Int32($0.weekNumber)) },
            daysOfMonth: ints(rule.daysOfTheMonth), months: ints(rule.monthsOfTheYear), weeksOfYear: ints(rule.weeksOfTheYear),
            daysOfYear: ints(rule.daysOfTheYear), setPositions: ints(rule.setPositions), firstWeekday: UInt8(clamping: rule.firstDayOfTheWeek))
    }
}

// The rules' translation, for the reminders' adapter beside this one (SystemReminders/SystemReminders.swift), which
// hands EventKit's rules to the core whole.
extension SystemCalendars {
    static func recurrenceRule(of rule: EventRule) -> EKRecurrenceRule {
        self.rule(of: rule)
    }

    static func eventRule(from rule: EKRecurrenceRule) -> EventRule? {
        self.rule(from: rule)
    }
}
