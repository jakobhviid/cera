// This computer's reminders in Cera Calendar (DESIGN.md, "Reminders"; D-0082): Apple's Reminders, read and changed
// through EventKit by the core process (mac/Core/SystemReminders/), laid out among the events by the core as `reminder`
// rows. Here are the pill's ring, its popover, a drag's move, New Reminder and the sidebar's row, each a CalendarRequest
// (remote::reminders). Nothing here decides: which show, their order, every word, what the ring, a drop and each field
// do, and what Undo takes back are the core's.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import SwiftUI

@MainActor
@Observable
final class ReminderModel {
    static let shared = ReminderModel()

    /// The reminder whose popover is open, as the core last said it, and its row's key.
    private(set) var pane: ReminderPane?
    private(set) var key: String?
    /// A reminder just made (`r:<id>`, the end of its row's key): its popover opens once the period lays it out.
    private var toOpen: String?

    private func ask(_ request: CalendarRequest, then: @escaping (CalendarAnswer) -> Void = { _ in }) {
        guard let client = ClientModel.shared.client else { return }
        Task {
            let answer = await client.calendar(request: request)
            self.told(answer, for: request)
            then(answer)
        }
    }

    private func told(_ answer: CalendarAnswer, for request: CalendarRequest) {
        switch answer {
        case .reminder(let pane, let said, let undo):
            if self.key == pane.key { self.pane = pane }
            if let said { EventModel.shared.reminderSaid(said, undo: undo) }
        case .done(let said, let undo, let made, _):
            EventModel.shared.reminderSaid(said, undo: undo)
            if case .newReminder = request, let made { toOpen = made }
        case .refused(let words, _):
            EventModel.shared.say(words, undo: false)
            if case .reminder(_, .pane) = request { ReminderPopover.close() }
        default:
            break
        }
    }

    /// The ring: completed at once, or taken back, with Undo (the core moves a repeating one on).
    func ring(_ key: String) {
        ask(.reminder(key: key, act: .ring))
    }

    /// The popover of the reminder `key`, beside `rect` of `view`, once the core has said it.
    func open(_ key: String, from view: NSView, at rect: NSRect) {
        self.key = key
        pane = nil
        ask(.reminder(key: key, act: .pane)) { answer in
            if case .reminder = answer { ReminderPopover.show(from: view, at: rect) }
        }
    }

    /// The popover of the reminder `key` where the period shows it (a bar's view, or a tile of the time grid).
    func open(_ key: String) {
        guard let (view, rect) = ReminderPopover.anchor(for: key) else { return }
        open(key, from: view, at: rect)
    }

    /// A field of the popover changed: written at once, with Undo.
    func edit(_ edit: ReminderEdit) {
        guard let key else { return }
        ask(.reminder(key: key, act: .edit(edit: edit)))
    }

    func delete() {
        guard let key else { return }
        ReminderPopover.close()
        ask(.reminder(key: key, act: .delete))
    }

    /// Show in Reminders: the reminder in Apple's app.
    func showInApp() {
        guard let key else { return }
        ask(.reminder(key: key, act: .show))
    }

    /// New Reminder (the + button's menu, Go To): at the time chosen in the grid, else the next whole hour (the core's
    /// choice), its popover opened once it shows.
    func newReminder(title: String = "", at: String? = nil) {
        let at = at ?? EventModel.shared.slot?.start
        // The empty time chosen is now the reminder's, and no longer drawn as chosen.
        EventModel.shared.clearSlot()
        ask(.newReminder(title: title, at: at, list: nil))
    }

    /// The period laid out again: a reminder just made opens its popover there; an open one no longer shown closes.
    func rowsChanged(_ rows: [PeriodRow]) {
        if let made = toOpen, let row = rows.first(where: { $0.kind == "reminder" && $0.key.hasSuffix(":" + String(made.dropFirst(2))) }) {
            toOpen = nil
            DispatchQueue.main.async { self.open(row.key) }
        }
        if let key, ReminderPopover.isShown, !rows.contains(where: { $0.key == key }) {
            // Moved (a drop, the date changed): the popover follows it under its new key, else it closes.
            let id = key.split(separator: ":").last.map(String.init) ?? ""
            self.key = rows.first { $0.kind == "reminder" && $0.key.hasSuffix(":" + id) }?.key
            if self.key == nil { ReminderPopover.close() }
        }
    }
}

// MARK: The pill

/// A reminder's ring: its list's colour, filled once done (Reminders' and Apple's Calendar's).
struct ReminderRing: View {
    let done: Bool
    let colour: Color
    /// The ring's size in points: a pill's, or the smaller one of a Month dot row, where an event has its dot.
    var size: CGFloat = 11

    var body: some View {
        ZStack {
            Circle().stroke(colour, lineWidth: 1.5)
            if done { Circle().fill(colour).padding(size > 9 ? 2.5 : 1.5) }
        }
        .frame(width: size, height: size)
    }
}

/// A reminder in the all-day row or in Month: a rounded pill in its list's tint with its ring, its time and its title,
/// the repeat's glyph at its end; dimmed once done. The ring completes it, a click opens its popover, a drag moves it
/// by the days it went (in Month a row down is a week).
struct ReminderBar: View {
    let row: PeriodRow
    var dayWidth: CGFloat = 0
    var weekHeight: CGFloat = 0
    /// A timed reminder in Month is a row as an event's is (area `dot`): its ring where an event has its dot, its time
    /// light and small, its title semibold, no fill, as `DotRow` draws an event.
    var asDotRow = false
    @Environment(\.colorScheme) private var scheme
    @GestureState private var moved = CGSize.zero

    var body: some View {
        let tint = row.soft[safe: scheme == .dark ? 1 : 0]
        let colour = tint.map { calendarColour($0.edge) } ?? calendarColour(row.colour)
        let ink: Color = tint.map { calendarColour($0.ink.isEmpty ? $0.edge : $0.ink) } ?? .primary
        let done = row.states.contains("done")
        let readOnly = row.states.contains("read-only")
        HStack(spacing: 4) {
            Button { ReminderModel.shared.ring(row.key) } label: { ReminderRing(done: done, colour: colour, size: asDotRow ? 8 : 11) }
                .buttonStyle(.plain)
                .disabled(readOnly)
                .help(row.labels.first ?? "")
                .accessibilityLabel(row.labels.first ?? "")
            // An overdue one's time in red, as Reminders shows it.
            if let time = row.startWords {
                if asDotRow {
                    Text(time).font(.caption2).foregroundStyle(row.states.contains("overdue") ? Color.red : Color.secondary)
                } else {
                    Text(time).font(.caption).foregroundStyle(row.states.contains("overdue") ? Color.red : ink.opacity(0.8))
                }
            }
            Text(row.title).strikethrough(done).lineLimit(1)
            Spacer(minLength: 0)
            if row.states.contains("repeats") { Image(systemName: "arrow.triangle.2.circlepath").font(.caption2) }
        }
        .font(.caption.weight(.semibold))
        .foregroundStyle(asDotRow ? Color.primary : ink)
        .padding(.horizontal, asDotRow ? 3 : 5)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .background { if !asDotRow { Capsule().fill(colour.opacity(Double(tint?.fill ?? 220) / 1000)) } }
        .opacity(done ? 0.55 : 1)
        .contentShape(asDotRow ? AnyShape(Rectangle()) : AnyShape(Capsule()))
        .background(ReminderAnchor(key: row.key))
        .offset(moved)
        .onTapGesture { ReminderModel.shared.open(row.key) }
        .highPriorityGesture(DragGesture(minimumDistance: 5, coordinateSpace: .global)
            .updating($moved) { drag, moved, _ in moved = drag.translation }
            .onEnded { drag in
                let across = Int((drag.translation.width / max(dayWidth, 1)).rounded())
                let down = weekHeight > 0 ? Int((drag.translation.height / weekHeight).rounded()) : 0
                let days = across + down * 7
                guard days != 0 else { return }
                EventModel.shared.drag(row.key, days: Int32(days), minutes: 0, endOnly: false, copy: false)
            }, including: dayWidth > 0 && !readOnly ? .all : .subviews)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(row.spoken)
        .accessibilityAction { ReminderModel.shared.open(row.key) }
    }
}

/// A pill's own view, which its popover points at.
private struct ReminderAnchor: NSViewRepresentable {
    let key: String

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        ReminderPopover.register(key, view: view)
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        ReminderPopover.register(key, view: view)
    }
}

/// Draws a reminder's pill in the time grid (TimeGridView): its list's tint, its ring at its start, its time and
/// title, the repeat's glyph at its end; dimmed once done. `ringRect` is where a click completes it.
@MainActor
enum ReminderTile {
    static func ringRect(in rect: NSRect) -> NSRect {
        NSRect(x: rect.minX + 4, y: rect.minY + (min(rect.height, 20) - 11) / 2, width: 11, height: 11)
    }

    static func draw(_ row: PeriodRow, in rect: NSRect, dark: Bool, selected: Bool) {
        let tint = row.soft[safe: dark ? 1 : 0]
        let colour = tint.map { calendarNSColour($0.edge) } ?? calendarNSColour(row.colour)
        let ink = tint.map { calendarNSColour($0.ink.isEmpty ? $0.edge : $0.ink) } ?? NSColor.labelColor
        let done = row.states.contains("done")
        let pill = NSRect(x: rect.minX, y: rect.minY, width: rect.width, height: min(rect.height, 20))
        NSGraphicsContext.saveGraphicsState()
        if done { NSGraphicsContext.current?.cgContext.setAlpha(0.55) }
        let shape = NSBezierPath(roundedRect: pill, xRadius: pill.height / 2, yRadius: pill.height / 2)
        NSColor.windowBackgroundColor.setFill()
        shape.fill()
        colour.withAlphaComponent(CGFloat(tint?.fill ?? 220) / 1000).setFill()
        shape.fill()
        let ring = NSBezierPath(ovalIn: ringRect(in: rect))
        colour.setStroke()
        ring.lineWidth = 1.5
        ring.stroke()
        if done {
            colour.setFill()
            NSBezierPath(ovalIn: ringRect(in: rect).insetBy(dx: 2.5, dy: 2.5)).fill()
        }
        let repeats = row.states.contains("repeats")
        let words = NSMutableAttributedString()
        if let time = row.startWords {
            let timeColour = row.states.contains("overdue") ? NSColor.systemRed : ink.withAlphaComponent(0.85)
            words.append(NSAttributedString(string: time + " ", attributes: [.font: NSFont.systemFont(ofSize: 10), .foregroundColor: timeColour]))
        }
        var title: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 11, weight: .semibold), .foregroundColor: ink]
        if done { title[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        words.append(NSAttributedString(string: row.title, attributes: title))
        let text = NSRect(x: pill.minX + 19, y: pill.minY + (pill.height - 14) / 2, width: pill.width - 23 - (repeats ? 12 : 0), height: 14)
        words.draw(with: text, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        if repeats, let image = NSImage(systemSymbolName: "arrow.triangle.2.circlepath", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 9, weight: .semibold).applying(.init(paletteColors: [ink]))) {
            image.draw(in: NSRect(x: pill.maxX - 14, y: pill.minY + (pill.height - 10) / 2, width: 10, height: 10))
        }
        NSGraphicsContext.restoreGraphicsState()
        if selected {
            NSColor.controlAccentColor.setStroke()
            let outline = NSBezierPath(roundedRect: pill.insetBy(dx: -2, dy: -2), xRadius: pill.height / 2 + 2, yRadius: pill.height / 2 + 2)
            outline.lineWidth = 2
            outline.stroke()
        }
    }
}

// MARK: The popover

/// The reminder's popover: one at a time, beside its pill; it closes on a click elsewhere or Escape.
@MainActor
enum ReminderPopover {
    private static var shown: NSPopover?
    private static var anchors: [String: Weak] = [:]
    private static var grids: [Weak] = []

    private final class Weak {
        weak var view: NSView?
        init(_ view: NSView) { self.view = view }
    }

    static var isShown: Bool { shown != nil }

    static func register(_ key: String, view: NSView) {
        anchors = anchors.filter { $0.value.view != nil }
        anchors[key] = Weak(view)
    }

    static func register(grid: TimeGridView) {
        grids = grids.filter { $0.view != nil && $0.view !== grid }
        grids.append(Weak(grid))
    }

    /// Where the reminder `key` is drawn: a tile of a time grid, else a pill's view.
    static func anchor(for key: String) -> (NSView, NSRect)? {
        for grid in grids.compactMap({ $0.view as? TimeGridView }) where grid.window != nil {
            if let rect = grid.reminderRect(key) { return (grid, rect) }
        }
        if let view = anchors[key]?.view, view.window != nil { return (view, view.bounds) }
        return nil
    }

    static func show(from view: NSView, at rect: NSRect) {
        shown?.close()
        CardPopover.close()
        let popover = NSPopover()
        popover.behavior = .transient
        popover.animates = !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        popover.delegate = closing
        let hosting = NSHostingController(rootView: ReminderCard())
        hosting.sizingOptions = .preferredContentSize
        popover.contentViewController = hosting
        popover.show(relativeTo: rect, of: view, preferredEdge: .maxX)
        shown = popover
    }

    static func close() {
        shown?.close()
    }

    private static let closing = Closing()

    private final class Closing: NSObject, NSPopoverDelegate {
        func popoverDidClose(_ notification: Notification) {
            MainActor.assumeIsolated {
                if ReminderPopover.shown === notification.object as? NSPopover { ReminderPopover.shown = nil }
            }
        }
    }
}

/// The popover's fields, as the core gives them (`ReminderPane`): the title, the date, At a Time and the time, the list,
/// the priority, the flag where the platform keeps one, the repeat, the URL and the notes; the ring's words, Show in
/// Reminders and Delete at its foot. Each field is written as it changes (a text field when it is left or Return is
/// pressed).
struct ReminderCard: View {
    @Bindable var model = ReminderModel.shared
    @State private var title = ""
    @State private var url = ""
    @State private var notes = ""
    @FocusState private var focus: Field?

    private enum Field { case title, url, notes }

    var body: some View {
        if let pane = model.pane {
            let label = { (at: Int) in pane.labels[safe: at] ?? "" }
            VStack(alignment: .leading, spacing: 10) {
                TextField(pane.placeholder, text: $title)
                    .textFieldStyle(.plain)
                    .font(.title3.weight(.semibold))
                    .focused($focus, equals: .title)
                    .onSubmit { model.edit(.title(text: title)) }
                    .accessibilityLabel(label(0))
                Form {
                    DatePicker(label(1), selection: Binding(get: { Self.day(pane.date) }, set: { model.edit(.date(date: Self.dayText($0))) }), displayedComponents: .date)
                    Toggle(label(3), isOn: Binding(get: { pane.time != nil }, set: { model.edit(.time(time: $0 ? "" : nil)) }))
                    if pane.time != nil {
                        DatePicker(label(2), selection: Binding(get: { Self.time(pane.time ?? "") }, set: { model.edit(.time(time: Self.timeText($0))) }), displayedComponents: .hourAndMinute)
                    }
                    Picker(label(4), selection: Binding(get: { pane.list }, set: { model.edit(.list(list: $0)) })) {
                        ForEach(pane.lists, id: \.key) { choice in
                            Label { Text(choice.words) } icon: { Image(systemName: "circle.fill").foregroundStyle(calendarColour(choice.colour)) }.tag(choice.key)
                        }
                    }
                    Picker(label(7), selection: Binding(get: { pane.priority }, set: { model.edit(.priority(priority: $0)) })) {
                        ForEach(pane.priorities, id: \.key) { Text($0.words).tag($0.key) }
                    }
                    if pane.flaggable {
                        Toggle(label(8), isOn: Binding(get: { pane.flagged }, set: { model.edit(.flagged(on: $0)) }))
                    }
                    Picker(label(9), selection: Binding(get: { pane.repeat }, set: { model.edit(.repeat(repeat: $0)) })) {
                        ForEach(pane.repeats, id: \.key) { Text($0.words).tag($0.key) }
                    }
                    TextField(label(6), text: $url)
                        .focused($focus, equals: .url)
                        .onSubmit { model.edit(.url(text: url)) }
                    TextField(label(5), text: $notes, axis: .vertical)
                        .lineLimit(2...5)
                        .focused($focus, equals: .notes)
                }
                .formStyle(.columns)
                .disabled(pane.readOnly)
                HStack {
                    Button(label(11)) {
                        ReminderPopover.close()
                        model.ring(pane.key)
                    }
                    .disabled(pane.readOnly)
                    .fixedSize()
                    if let showIn = pane.showIn {
                        Button(showIn) { model.showInApp() }
                            .fixedSize()
                    }
                    Spacer(minLength: 8)
                    Button(label(10), role: .destructive) { model.delete() }
                        .disabled(pane.readOnly)
                        .fixedSize()
                }
            }
            .padding(14)
            // Wide enough for the three buttons' whole words side by side, "Mark as Not Completed" the longest.
            .frame(width: 440, alignment: .leading)
            .onAppear { (title, url, notes) = (pane.title, pane.url, pane.notes) }
            .onChange(of: pane.key) { (title, url, notes) = (pane.title, pane.url, pane.notes) }
            .onChange(of: focus) { before, _ in leave(before, pane) }
            .onDisappear { leave(.title, pane); leave(.url, pane); leave(.notes, pane) }
            .accessibilityLabel(pane.spoken)
            .editingHoldsRestart()
        }
    }

    /// A text field left: what it holds written, where it changed.
    private func leave(_ field: Field?, _ pane: ReminderPane) {
        switch field {
        case .title where title != pane.title: model.edit(.title(text: title))
        case .url where url != pane.url: model.edit(.url(text: url))
        case .notes where notes != pane.notes: model.edit(.notes(text: notes))
        default: break
        }
    }

    // The wire's `YYYY-MM-DD` and `HH:MM` to and from the pickers' dates, in this Mac's calendar.
    private static func day(_ text: String) -> Date {
        let parts = text.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return Date() }
        return Calendar.current.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2])) ?? Date()
    }

    private static func dayText(_ date: Date) -> String {
        let parts = Calendar.current.dateComponents([.year, .month, .day], from: date)
        return String(format: "%04d-%02d-%02d", parts.year ?? 0, parts.month ?? 0, parts.day ?? 0)
    }

    private static func time(_ text: String) -> Date {
        let parts = text.split(separator: ":").compactMap { Int($0) }
        guard parts.count == 2 else { return Date() }
        return Calendar.current.date(from: DateComponents(hour: parts[0], minute: parts[1])) ?? Date()
    }

    private static func timeText(_ date: Date) -> String {
        let parts = Calendar.current.dateComponents([.hour, .minute], from: date)
        return String(format: "%02d:%02d", parts.hour ?? 0, parts.minute ?? 0)
    }
}

// MARK: The sidebar

/// Scheduled Reminders in the sidebar's On My Mac group: its check in Reminders' colour, which turns them on (asking for
/// access the first time) and off, as a calendar's check shows and hides it.
struct ReminderLine: View {
    let calendar: CalendarModel
    let line: CalendarRow

    var body: some View {
        Toggle(isOn: Binding(get: { line.shown }, set: { _ in calendar.toggle(line) })) {
            Text(line.name).lineLimit(1)
        }
        .toggleStyle(.checkbox)
        .tint(calendarColour(line.colour))
        .padding(.vertical, 3)
        .accessibilityLabel(line.spoken)
    }
}
#endif
