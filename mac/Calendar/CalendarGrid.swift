// The Calendar window's periods as the core lays them out (View::CalendarPeriod; cera_core::calendar_window, from
// cera_calendar::view, so the grid is GNOME's): Day and Week, the day heads, the all-day bars and the time grid, an
// NSView drawing the tiles side by side where they overlap, with an accessibility element for each; Month's weeks of
// bars; Year's twelve months shaded by how busy each day is. Each place, each word and each state is the core's; this
// file turns them into points. Past events are paler, an invitation not answered hatched, an event not yet at Proton
// outlined with a 2 pt dash (DESIGN.md, "Grid"). In Day and Week a click opens an event's card, a drag moves it (above
// the hours, into the all-day row), its top or bottom edge resizes it and ⌥ copies it (the core snaps each,
// mac/Calendar/Event/); a drag or a double click over empty time opens the new event's card there. A click on empty time
// chooses it, the arrows move it (Shift shorter or longer), Return makes an event there and Paste pastes there, as the
// core steps it. An all-day bar and a bar in Month move by days when dragged. While the move keys move an event, its
// ghost shows where it goes until the core makes the change.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI
import UniformTypeIdentifiers

/// The gutter the hours' labels take, and the second one for the secondary zone's.
private let gutter: CGFloat = 52
private let allDayLine: CGFloat = 22

// MARK: Day and Week

struct DaysView: View {
    @Bindable var calendar: CalendarModel
    @State private var scrolled = ScrollPosition(edge: .top)

    private var days: [PeriodRow] { calendar.rows.filter { $0.kind == "day" }.sorted { $0.day < $1.day } }
    private var allDay: [PeriodRow] { calendar.rows.filter { ($0.kind == "event" || $0.kind == "more") && $0.area == "all-day" } }
    private var secondary: Bool { !(calendar.hours?.secondary.isEmpty ?? true) }
    private var left: CGFloat { secondary ? gutter * 2 : gutter }

    var body: some View {
        VStack(spacing: 0) {
            heads
            allDayStrip
            Divider()
            GeometryReader { geometry in
                // The hours shown, the grid as tall as the day needs for them and never shorter than the window, so the
                // day ends at the foot (the core's sums, `cera_wire::zoom`, which GNOME's grid reads too).
                let shown = Int32(calendar.head?.count ?? 12)
                let page = geometry.size.height
                let total = CGFloat(calendarGridHeight(viewport: Double(page), hours: shown))
                let hour = total / 24
                ScrollView(.vertical) {
                    TimeGrid(rows: calendar.rows, secondary: secondary, hourHeight: hour,
                             ghost: EventModel.shared.ghost, slot: EventModel.shared.slot,
                             pinch: { scale, y in pinched(scale, at: y - offset) }) { key, view, rect in
                        CardPopover.show(key: key, from: view, at: rect)
                    }
                    .frame(height: total)
                }
                .scrollPosition($scrolled)
                .onScrollGeometryChange(for: CGFloat.self) { $0.contentOffset.y } action: { _, now in offset = now }
                .onAppear {
                    calendar.hour = UInt32(hour.rounded())
                    scrollToOpening(total)
                }
                .onChange(of: total) { before, now in
                    calendar.hour = UInt32(hour.rounded())
                    // A zoom keeps the hour under the pointer (or the view's centre, for the keys) where it is; a window
                    // made taller or shorter keeps the hour at the top at the top.
                    let anchor = calendar.zooming ? (calendar.zoomAnchor ?? page / 2) : nil
                    let value = calendarScrollAfterZoom(old: Double(before), new: Double(now), value: Double(offset),
                                                        anchor: anchor.map(Double.init), page: Double(page))
                    scrolled.scrollTo(y: CGFloat(value))
                    (calendar.zooming, calendar.zoomAnchor) = (false, nil)
                }
                .onChange(of: calendar.head?.start) { scrollToOpening(total) }
            }
        }
    }

    @State private var offset: CGFloat = 0

    /// A pinch on the grid, `scale` since it began: each step the core counts (`cera_wire::zoom::pinch_command`) is a
    /// zoom command, the hour under the pointer (`y` down the viewport) kept where it is. What is left of the scale is
    /// counted from again, which the grid keeps (`TimeGridView.pinching`).
    private func pinched(_ scale: Double, at y: CGFloat) -> Double {
        let step = calendarPinch(scale: scale)
        if let command = step.command { calendar.zoom(command, anchor: y) }
        return step.rest
    }

    /// The scroll Day and Week open at: the whole hour before now on a period holding today, never before Day Starts,
    /// the hour's label whole (the core's `cera_wire::zoom::opening_scroll`).
    private func scrollToOpening(_ total: CGFloat) {
        let today = calendar.head?.states.contains("today-shown") == true
        let hour = today ? Calendar.current.component(.hour, from: Date()) : nil
        let start = Int32((calendar.head?.start ?? 480) / 60)
        scrolled.scrollTo(y: CGFloat(calendarOpeningScroll(nowHour: hour.map(Int32.init), dayStarts: start, gridHeight: Double(total))))
    }

    private var heads: some View {
        HStack(spacing: 0) {
            VStack(alignment: .trailing, spacing: 0) {
                if secondary, let hours = calendar.hours {
                    Text("\(hours.title) · \(hours.detail ?? "")").font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            .frame(width: left)
            ForEach(days, id: \.key) { day in
                let today = day.states.contains("today")
                Button { if let date = day.date { calendar.show(day: date, in: .day) } } label: {
                    // A narrow column (the inspector showing) never wraps the heading ("We d 30"): the
                    // weekday and the date on one line if they fit, else the date alone.
                    let number = Text(day.detail ?? "")
                        .foregroundStyle(today ? Color.white : Color.primary)
                        .padding(.horizontal, today ? 5 : 0)
                        .background { if today { Capsule().fill(Color.red) } }
                        .lineLimit(1)
                        .fixedSize()
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 4) {
                            Text(day.title).foregroundStyle(today ? Color.red : Color.secondary).lineLimit(1).fixedSize()
                            number
                        }
                        number
                    }
                    .font(.callout.weight(.medium))
                    .frame(maxWidth: .infinity)
                }
                .buttonStyle(.plain)
                .help(day.labels.first ?? "")
                .accessibilityLabel(day.spoken)
            }
        }
        .padding(.vertical, 6)
    }

    private var allDayStrip: some View {
        let lines = CGFloat((allDay.map(\.row).max() ?? 0) + (allDay.isEmpty ? 0 : 1))
        return GeometryReader { geometry in
            let width = (geometry.size.width - left) / CGFloat(max(days.count, 1))
            ZStack(alignment: .topLeading) {
                ForEach(allDay, id: \.key) { row in
                    let x = left + CGFloat(row.day) * width + 1
                    let w = CGFloat(max(row.days, 1)) * width - 2
                    if row.kind == "more" {
                        Text(row.title).font(.caption).foregroundStyle(.secondary)
                            .frame(width: w, height: allDayLine - 2, alignment: .leading)
                            .offset(x: x, y: CGFloat(row.row) * allDayLine)
                            .accessibilityLabel(row.spoken)
                    } else {
                        EventBar(calendar: calendar, row: row, dayWidth: width)
                            .frame(width: w, height: allDayLine - 2)
                            .offset(x: x, y: CGFloat(row.row) * allDayLine)
                    }
                }
                // The empty days the keyboard chose, in the all-day row.
                if let slot = EventModel.shared.slot, slot.allDay,
                   let first = days.firstIndex(where: { $0.date == slot.start }) {
                    let last = days.firstIndex(where: { $0.date == slot.end }) ?? first
                    RoundedRectangle(cornerRadius: 4).fill(Color.accentColor.opacity(0.25))
                        .frame(width: CGFloat(max(last - first, 0) + 1) * width - 2, height: allDayLine - 2)
                        .offset(x: left + CGFloat(first) * width + 1, y: 0)
                        .allowsHitTesting(false)
                        .accessibilityLabel(slot.spoken)
                }
            }
        }
        .frame(height: max(lines, 1) * allDayLine)
    }
}

/// A bar of an all-day event or of Month, its card shown by a click; dragged, it moves by the days it went (in Month a
/// row down is a week), ⌥ copying it.
struct EventBar: View {
    let calendar: CalendarModel
    let row: PeriodRow
    /// A day's width, and in Month a week's height, for a drag's days.
    var dayWidth: CGFloat = 0
    var weekHeight: CGFloat = 0
    @State private var open = false
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let tint = row.soft[safe: scheme == .dark ? 1 : 0]
        let colour = tint.map { calendarColour($0.edge) } ?? calendarColour(row.colour)
        let past = row.states.contains("past")
        let fill = Double((past ? tint?.pastFill : tint?.fill) ?? 220) / 1000
        Button { open = true } label: {
            HStack(spacing: 3) {
                Text(row.title).strikethrough(row.states.contains("cancelled") || row.states.contains("declined")).lineLimit(1)
                Spacer(minLength: 0)
                if row.states.contains("waiting") { Image(systemName: "clock") }
                if row.states.contains("refused") { Image(systemName: "exclamationmark.triangle") }
                if row.states.contains("booked") { Image(systemName: "person.crop.circle.badge.plus") }
            }
            .font(.caption)
            .padding(.horizontal, 4)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            .background {
                let shape = RoundedRectangle(cornerRadius: 4)
                if row.states.contains("invitation") {
                    shape.stroke(colour, lineWidth: 1)
                } else {
                    shape.fill(colour.opacity(fill))
                }
                if row.states.contains("sending") {
                    shape.stroke(colour, style: StrokeStyle(lineWidth: 2, dash: [4, 3]))
                }
            }
        }
        .buttonStyle(.plain)
        .modifier(DaysDrag(row: row, dayWidth: dayWidth, weekHeight: weekHeight))
        .accessibilityLabel(row.spoken)
        .popover(isPresented: $open) { EventCardView(inspector: false) }
        .onChange(of: open) { _, shown in if shown { EventModel.shared.open(row.key) } else { EventModel.shared.leave(row.key) } }
    }
}

/// A bar dragged by days: across a day's width, in Month down a week's height; the core snaps it and says what it did,
/// ⌥ copying it. An invitation, which only its organiser moves, stays.
private struct DaysDrag: ViewModifier {
    let row: PeriodRow
    let dayWidth: CGFloat
    let weekHeight: CGFloat
    @State private var moved = CGSize.zero

    func body(content: Content) -> some View {
        content
            .offset(moved)
            .highPriorityGesture(DragGesture(minimumDistance: 5)
                .onChanged { moved = $0.translation }
                .onEnded { drag in
                    moved = .zero
                    let across = Int((drag.translation.width / dayWidth).rounded())
                    let down = weekHeight > 0 ? Int((drag.translation.height / weekHeight).rounded()) : 0
                    let days = across + down * 7
                    guard days != 0 else { return }
                    EventModel.shared.drag(row.key, days: Int32(days), minutes: 0, endOnly: false, copy: NSEvent.modifierFlags.contains(.option))
                }, including: dayWidth > 0 && !row.states.contains("invitation") ? .all : .subviews)
    }
}

/// The card of an event in the time grid, as an NSPopover from its tile: the core's card for it, left when it closes.
@MainActor
enum CardPopover {
    private static var shown: NSPopover?
    private static var closing: Closing?

    static var isShown: Bool { shown != nil }

    static func show(key: String, from view: NSView, at rect: NSRect) {
        guard CalendarModel.shared.rows.contains(where: { $0.key == key }) else { return }
        shown?.close()
        EventModel.shared.open(key)
        CalendarModel.shared.opened = key
        // With the inspector shown, a click shows the event there, as Calendar.app's does.
        if EventModel.shared.inspectorShown { return }
        let popover = NSPopover()
        popover.behavior = .transient
        let closing = Closing(key: key)
        self.closing = closing
        popover.delegate = closing
        popover.contentViewController = NSHostingController(rootView: EventCardView(inspector: false))
        popover.show(relativeTo: rect, of: view, preferredEdge: .maxX)
        shown = popover
    }

    static func close() {
        shown?.close()
    }

    /// A card's close leaves its own event, never one opened since.
    private final class Closing: NSObject, NSPopoverDelegate {
        let key: String
        init(key: String) { self.key = key }

        func popoverDidClose(_ notification: Notification) {
            MainActor.assumeIsolated {
                if CardPopover.shown === notification.object as? NSPopover { CardPopover.shown = nil }
                EventModel.shared.leave(key)
            }
        }
    }
}

/// The time grid of Day and Week.
private struct TimeGrid: NSViewRepresentable {
    let rows: [PeriodRow]
    let secondary: Bool
    let hourHeight: CGFloat
    let ghost: EventGhost?
    let slot: ChosenTime?
    /// A pinch's scale since it began and where the pointer is (points down the grid): what is left of the scale.
    let pinch: @MainActor (Double, CGFloat) -> Double
    let open: @MainActor (String, NSView, NSRect) -> Void

    func makeNSView(context: Context) -> TimeGridView {
        let view = TimeGridView()
        view.open = open
        view.pinch = pinch
        return view
    }

    func updateNSView(_ view: TimeGridView, context: Context) {
        view.open = open
        view.pinch = pinch
        view.update(rows: rows, secondary: secondary, hourHeight: hourHeight, ghost: ghost, slot: slot)
    }
}

/// Draws the hours, the day's hours untinted, the now line and the tiles where the core placed them, and gives each
/// tile an accessibility element saying what the core says of it.
final class TimeGridView: NSView, NSViewToolTipOwner {
    var open: (@MainActor (String, NSView, NSRect) -> Void)?
    var pinch: (@MainActor (Double, CGFloat) -> Double)?
    /// The scale of a pinch (the product of its changes since it began) not yet counted as a step.
    private var pinching = 1.0
    private var rows: [PeriodRow] = []
    private var secondary = false
    private var hourHeight: CGFloat = 48
    private var tiles: [(row: PeriodRow, rect: NSRect)] = []
    private var timer: Timer?
    private var ghost: EventGhost?
    private var slot: ChosenTime?

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        // Contacts dragged from Cera Contacts, and `.ics` files, which Import… takes (the extension at this file's end).
        registerForDraggedTypes([.ceraItems, .fileURL])
    }

    required init?(coder: NSCoder) { fatalError("not from a nib") }

    func update(rows: [PeriodRow], secondary: Bool, hourHeight: CGFloat, ghost: EventGhost?, slot: ChosenTime?) {
        if let ghost, ghost != self.ghost, !ghost.words.isEmpty {
            // Where the move keys take it, said as it goes.
            NSAccessibility.post(element: self, notification: .announcementRequested,
                                 userInfo: [.announcement: ghost.words, .priority: NSAccessibilityPriorityLevel.high.rawValue])
        }
        if let slot, slot != self.slot, !slot.spoken.isEmpty {
            NSAccessibility.post(element: self, notification: .announcementRequested,
                                 userInfo: [.announcement: slot.spoken, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
        }
        self.rows = rows
        self.secondary = secondary
        self.hourHeight = hourHeight
        self.ghost = ghost
        self.slot = slot
        needsLayout = true
        needsDisplay = true
        if timer == nil {
            // The now line moves with the clock; the core's rows say when an event has ended.
            timer = Timer.scheduledTimer(withTimeInterval: 60, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.needsDisplay = true }
            }
        }
    }

    private var left: CGFloat { secondary ? gutter * 2 : gutter }
    private var dayCount: Int { max(rows.filter { $0.kind == "day" }.count, 1) }
    private var dayWidth: CGFloat { (bounds.width - left) / CGFloat(dayCount) }

    private func y(_ minutes: Int32) -> CGFloat { CGFloat(minutes) / 60 * hourHeight }

    override func layout() {
        super.layout()
        tiles = rows.filter { ($0.kind == "event" || $0.kind == "more") && $0.area == "grid" }.map { row in
            let x = left + CGFloat(row.day) * dayWidth + CGFloat(row.left) / 10_000 * dayWidth
            let width = CGFloat(row.width) / 10_000 * dayWidth
            let top = y(row.start)
            // A tile's height is the core's (never under 20 points, so its title is a readable line); a "+3" count has none.
            let height = row.height > 0 ? CGFloat(row.height) : max(y(row.end) - top - 2, 14)
            return (row, NSRect(x: x + 1, y: top + 1, width: max(width - 2, 4), height: height))
        }
        // Later tiles drawn over earlier: the deeper one is on top.
        tiles.sort { $0.row.depth < $1.row.depth }
        // A tile with a change waiting to be sent, or refused, says so (the clock and the warning are not words).
        removeAllToolTips()
        for tile in tiles where tile.row.states.contains("waiting") || tile.row.states.contains("refused") {
            addToolTip(tile.rect, owner: self, userData: nil)
        }
        setAccessibilityChildren(tiles.map { tile in
            let element = TileElement(key: tile.row.key, grid: self)
            element.setAccessibilityLabel(tile.row.spoken)
            element.setAccessibilityRole(.button)
            element.setAccessibilityFrameInParentSpace(tile.rect)
            element.setAccessibilityParent(self)
            return element
        })
    }

    /// A touchpad pinch zooms the hours: the core says when it has passed a step, the hour under the pointer staying.
    override func magnify(with event: NSEvent) {
        if event.phase == .began { pinching = 1.0 }
        pinching *= 1.0 + Double(event.magnification)
        pinching = pinch?(pinching, convert(event.locationInWindow, from: nil).y) ?? 1.0
    }

    /// What the core says of the tile under the pointer: its words, which name the wait or the refusal.
    func view(_ view: NSView, stringForToolTip tag: NSView.ToolTipTag, point: NSPoint, userData data: UnsafeMutableRawPointer?) -> String {
        tiles.last { $0.rect.contains(point) && ($0.row.states.contains("waiting") || $0.row.states.contains("refused")) }?.row.spoken ?? ""
    }

    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .group }
    override func accessibilityLabel() -> String? { CalendarModel.shared.head?.spoken }

    fileprivate func press(_ key: String) {
        guard let tile = tiles.first(where: { $0.row.key == key }), tile.row.kind == "event" else { return }
        open?(key, self, tile.rect)
    }

    // MARK: The pointer: a click opens a card; a drag moves, resizes or (⌥) copies an event, or chooses empty time for
    // a new one; a double click on empty time makes one there. How far it went is said to the core, which snaps it.

    private enum Edge {
        case none, top, bottom
    }

    private enum Grab {
        case tile(PeriodRow, NSRect, edge: Edge)
        case empty(day: Int, minutes: Int)
    }

    private var grab: Grab?
    private var down = NSPoint.zero
    private var now: NSPoint?
    private var copying = false

    private func dayAt(_ x: CGFloat) -> Int? {
        guard x >= left else { return nil }
        return min(Int((x - left) / dayWidth), dayCount - 1)
    }

    private func minutesAt(_ y: CGFloat) -> Int { max(0, min(Int(y / hourHeight * 60), 24 * 60 - 1)) }

    private func dateOf(day: Int) -> String? { rows.first { $0.kind == "day" && Int($0.day) == day }?.date }

    private func dayOf(date: String) -> Int? { rows.first { $0.kind == "day" && $0.date == date }.map { Int($0.day) } }

    /// The wire's minutes of `text` (`YYYY-MM-DDTHH:MM`) into its day.
    private func minutesOf(_ text: String) -> Int? {
        guard text.count >= 16, let hour = Int(text.dropFirst(11).prefix(2)), let minute = Int(text.dropFirst(14).prefix(2)) else { return nil }
        return hour * 60 + minute
    }

    /// The empty time the keyboard chose, in the hours: its rectangle where the period shows its day.
    private var slotRect: NSRect? {
        guard let slot, !slot.allDay, let day = dayOf(date: String(slot.start.prefix(10))),
              let from = minutesOf(slot.start), let to = minutesOf(slot.end) else { return nil }
        let top = y(Int32(from)), bottom = max(y(Int32(to)), top + 8)
        return NSRect(x: left + CGFloat(day) * dayWidth + 1, y: top, width: dayWidth - 2, height: bottom - top)
    }

    // MARK: The keyboard: the arrows move the empty time chosen, Return makes an event there, Escape lets it go.

    override func keyDown(with event: NSEvent) {
        let shift = event.modifierFlags.contains(.shift)
        let plain = event.modifierFlags.intersection([.command, .control, .option]).isEmpty
        guard plain else { return super.keyDown(with: event) }
        switch event.keyCode {
        case 126: EventModel.shared.slotKey(shift ? "shorter" : "up")
        case 125: EventModel.shared.slotKey(shift ? "longer" : "down")
        case 123: EventModel.shared.slotKey("left")
        case 124: EventModel.shared.slotKey("right")
        case 36, 76:
            guard let slot = EventModel.shared.slot, EventModel.shared.newEventAtSlot() else { return super.keyDown(with: event) }
            if let rect = slotRect {
                NewEventPopover.show(from: self, at: rect)
            } else if slot.allDay, let day = dayOf(date: slot.start) {
                NewEventPopover.show(from: self, at: NSRect(x: left + CGFloat(day) * dayWidth, y: visibleRect.minY, width: dayWidth, height: 4))
            }
        case 53:
            if EventModel.shared.slot != nil { EventModel.shared.clearSlot() } else { super.keyDown(with: event) }
        default:
            super.keyDown(with: event)
        }
    }

    /// The new event's card over `day` from `from` to `to` (minutes of the day; the same twice for a click).
    private func newEvent(day: Int, from: Int, to: Int) {
        guard let date = dateOf(day: day) else { return }
        let time = { (minutes: Int) in String(format: "%@T%02d:%02d", date, minutes / 60, minutes % 60) }
        EventModel.shared.newEvent(.init(allDay: false, start: time(from), end: time(to)))
        let top = y(Int32(min(from, to)))
        let bottom = max(y(Int32(max(from, to))), top + hourHeight)
        NewEventPopover.show(from: self, at: NSRect(x: left + CGFloat(day) * dayWidth, y: top, width: dayWidth, height: bottom - top))
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        let point = convert(event.locationInWindow, from: nil)
        (down, now, copying) = (point, nil, event.modifierFlags.contains(.option))
        if let tile = tiles.last(where: { $0.rect.contains(point) }), tile.row.kind == "event" {
            let resizes = tile.rect.height > 18
            let edge: Edge = resizes && point.y > tile.rect.maxY - 6 ? .bottom : (resizes && point.y < tile.rect.minY + 5 ? .top : .none)
            grab = .tile(tile.row, tile.rect, edge: edge)
        } else if let day = dayAt(point.x) {
            grab = .empty(day: day, minutes: minutesAt(point.y))
            if event.clickCount == 1, let date = dateOf(day: day) {
                // A click on empty time chooses it, for the keyboard and Paste.
                let minutes = minutesAt(point.y)
                EventModel.shared.slotClicked(String(format: "%@T%02d:%02d", date, minutes / 60, minutes % 60))
            }
            if event.clickCount == 2 {
                grab = nil
                newEvent(day: day, from: minutesAt(point.y), to: minutesAt(point.y))
            }
        } else {
            grab = nil
        }
    }

    override func mouseDragged(with event: NSEvent) {
        guard grab != nil else { return }
        now = convert(event.locationInWindow, from: nil)
        needsDisplay = true
        // An event held past the window's edge goes out as a system drag: its `.ics` and its words to another app, Cera's
        // own item to a composer (docs/design/drag-and-drop.md, section 5, "On the Mac").
        // Held over the sidebar or the inspector, beside the grid, it goes the same way: a calendar's row takes it there.
        if case .tile(let row, _, edge: .none) = grab, let content = window?.contentView,
           !content.bounds.contains(content.convert(event.locationInWindow, from: nil))
            || now.map({ $0.x < visibleRect.minX - 6 || $0.x > visibleRect.maxX + 6 }) == true {
            dragOut(row, with: event)
        }
    }

    override func mouseUp(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        let moved = hypot(point.x - down.x, point.y - down.y) > 3
        let grabbed = grab
        (grab, now) = (nil, nil)
        needsDisplay = true
        switch grabbed {
        case .tile(let row, let rect, let edge):
            guard moved else {
                open?(row.key, self, rect)
                return
            }
            let days = (dayAt(point.x) ?? 0) - (dayAt(down.x) ?? 0)
            let minutes = Int(((point.y - down.y) / hourHeight * 60).rounded())
            // Above the hours shown, into the all-day row: an all-day event on its day.
            let toAllDay = edge == .none && point.y < visibleRect.minY - 4
            EventModel.shared.drag(row.key, days: Int32(edge == .none ? days : 0), minutes: Int32(toAllDay ? 0 : minutes), endOnly: edge == .bottom,
                                   startOnly: edge == .top, to: toAllDay ? "all-day" : nil, copy: copying && edge == .none)
        case .empty(let day, let from):
            if moved { newEvent(day: day, from: from, to: minutesAt(point.y)) }
        case nil:
            break
        }
    }

    /// Where the pointer holds what it grabbed: the event's place as it is dragged, or the empty time chosen.
    private func drawGrab() {
        guard let grab, let now else { return }
        NSColor.controlAccentColor.withAlphaComponent(0.25).setFill()
        NSColor.controlAccentColor.setStroke()
        switch grab {
        case .tile(_, let rect, let edge):
            var ghost = rect
            if edge == .bottom {
                ghost.size.height = max(rect.height + now.y - down.y, 8)
            } else if edge == .top {
                let top = min(rect.minY + now.y - down.y, rect.maxY - 8)
                ghost = NSRect(x: rect.minX, y: top, width: rect.width, height: rect.maxY - top)
            } else {
                ghost.origin.x += CGFloat((dayAt(now.x) ?? 0) - (dayAt(down.x) ?? 0)) * dayWidth
                ghost.origin.y += now.y - down.y
            }
            let shape = NSBezierPath(roundedRect: ghost, xRadius: 4, yRadius: 4)
            shape.fill()
            shape.lineWidth = 2
            shape.setLineDash([4, 3], count: 2, phase: 0)
            shape.stroke()
        case .empty(let day, let from):
            let top = y(Int32(min(from, minutesAt(now.y)))), bottom = y(Int32(max(from, minutesAt(now.y))))
            NSBezierPath(roundedRect: NSRect(x: left + CGFloat(day) * dayWidth + 1, y: top, width: dayWidth - 2, height: max(bottom - top, 4)), xRadius: 4, yRadius: 4).fill()
        }
    }

    /// Where the move keys take an event, until the core makes the change: a dashed outline over its days.
    private func drawGhost() {
        guard let ghost, !ghost.allDay, let first = dayOf(date: ghost.date) else { return }
        NSColor.controlAccentColor.withAlphaComponent(0.18).setFill()
        NSColor.controlAccentColor.setStroke()
        // `days` counts the days it touches; its start and end are minutes into the first.
        let last = max(Int(ghost.days) - 1, 0)
        for offset in 0...last {
            let day = first + offset
            guard day < dayCount else { break }
            let from = offset == 0 ? Int(ghost.start) : 0
            let to = offset == last ? Int(ghost.end) - last * 24 * 60 : 24 * 60
            let top = y(Int32(from)), bottom = max(y(Int32(max(to, from))), top + 8)
            let shape = NSBezierPath(roundedRect: NSRect(x: left + CGFloat(day) * dayWidth + 1, y: top, width: dayWidth - 2, height: bottom - top), xRadius: 4, yRadius: 4)
            shape.fill()
            shape.lineWidth = 2
            shape.setLineDash([4, 3], count: 2, phase: 0)
            shape.stroke()
        }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        let head = rows.first { $0.kind == "head" }
        let hours = rows.first { $0.kind == "hours" }
        // Outside the day's hours, tinted.
        NSColor.quaternaryLabelColor.withAlphaComponent(0.08).setFill()
        let (dayStarts, dayEnds) = (head?.start ?? 480, head?.end ?? 1080)
        NSRect(x: left, y: 0, width: bounds.width - left, height: y(dayStarts)).fill()
        NSRect(x: left, y: y(dayEnds), width: bounds.width - left, height: bounds.height - y(dayEnds)).fill()
        // The hours, their lines and labels.
        let label: [NSAttributedString.Key: Any] = [.font: NSFont.monospacedDigitSystemFont(ofSize: 10, weight: .regular), .foregroundColor: NSColor.secondaryLabelColor]
        NSColor.separatorColor.setFill()
        for hour in 1..<24 {
            let lineY = CGFloat(hour) * hourHeight
            NSRect(x: left, y: lineY, width: bounds.width - left, height: 0.5).fill()
            if let words = hours?.labels[safe: hour - 1] {
                let text = NSAttributedString(string: words, attributes: label)
                text.draw(at: NSPoint(x: gutter - text.size().width - 6, y: lineY - text.size().height / 2))
            }
            if secondary, let words = hours?.secondary[safe: hour - 1] {
                let text = NSAttributedString(string: words, attributes: label)
                text.draw(at: NSPoint(x: gutter * 2 - text.size().width - 6, y: lineY - text.size().height / 2))
            }
        }
        for day in 0...dayCount {
            NSRect(x: left + CGFloat(day) * dayWidth, y: 0, width: 0.5, height: bounds.height).fill()
        }
        for tile in tiles { draw(tile.row, in: tile.rect) }
        if let slotRect {
            NSColor.controlAccentColor.withAlphaComponent(0.2).setFill()
            NSBezierPath(roundedRect: slotRect, xRadius: 4, yRadius: 4).fill()
        }
        drawGhost()
        drawGrab()
        drawGhost()
        // Now, on today's column.
        if let today = rows.first(where: { $0.kind == "day" && $0.states.contains("today") }) {
            let parts = Calendar.current.dateComponents([.hour, .minute], from: Date())
            let nowY = y(Int32((parts.hour ?? 0) * 60 + (parts.minute ?? 0)))
            NSColor.systemRed.setFill()
            NSRect(x: left + CGFloat(today.day) * dayWidth, y: nowY - 1, width: dayWidth, height: 2).fill()
            NSBezierPath(ovalIn: NSRect(x: left + CGFloat(today.day) * dayWidth - 4, y: nowY - 4, width: 8, height: 8)).fill()
        }
    }

    private func draw(_ row: PeriodRow, in rect: NSRect) {
        if row.kind == "more" {
            let text = NSAttributedString(string: row.title, attributes: [.font: NSFont.systemFont(ofSize: 10, weight: .semibold), .foregroundColor: NSColor.secondaryLabelColor])
            text.draw(in: rect.insetBy(dx: 3, dy: 2))
            return
        }
        // Soft's tint for the style shown: the edge (lifted in the dark) and its part in the window's ground.
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let tint = row.soft[safe: dark ? 1 : 0]
        let colour = tint.map { calendarNSColour($0.edge) } ?? calendarNSColour(row.colour)
        let past = row.states.contains("past")
        let fill = CGFloat((past ? tint?.pastFill : tint?.fill) ?? 220) / 1000
        let shape = NSBezierPath(roundedRect: rect, xRadius: 4, yRadius: 4)
        if row.states.contains("declined") {
            // Outlined on the window's ground with its title struck through, never faded (fading drops the words under AA).
            NSColor.windowBackgroundColor.setFill()
            shape.fill()
            colour.setStroke()
            shape.lineWidth = 2
            shape.stroke()
        } else if row.states.contains("invitation") {
            // Not answered: hatched at 30% of the colour with a heavier outline, 2 points and 4 on the edge.
            NSColor.windowBackgroundColor.setFill()
            shape.fill()
            NSGraphicsContext.saveGraphicsState()
            shape.addClip()
            colour.withAlphaComponent(0.3).setStroke()
            let hatch = NSBezierPath()
            var x = rect.minX - rect.height
            while x < rect.maxX {
                hatch.move(to: NSPoint(x: x, y: rect.maxY))
                hatch.line(to: NSPoint(x: x + rect.height, y: rect.minY))
                x += 6
            }
            hatch.lineWidth = 2
            hatch.stroke()
            NSGraphicsContext.restoreGraphicsState()
            colour.setStroke()
            shape.lineWidth = 2
            shape.stroke()
            colour.setFill()
            NSBezierPath(roundedRect: NSRect(x: rect.minX, y: rect.minY, width: 4, height: rect.height), xRadius: 2, yRadius: 2).fill()
        } else {
            NSColor.windowBackgroundColor.setFill()
            shape.fill()
            colour.withAlphaComponent(fill).setFill()
            shape.fill()
            colour.setFill()
            NSBezierPath(roundedRect: NSRect(x: rect.minX, y: rect.minY, width: 3, height: rect.height), xRadius: 1.5, yRadius: 1.5).fill()
        }
        if row.states.contains("sending") {
            colour.setStroke()
            shape.lineWidth = 2
            shape.setLineDash([4, 3], count: 2, phase: 0)
            shape.stroke()
        }
        // Its title, wrapping, and its time where there is room; one line has the time after the title.
        // The words are never faded: an ended event is quieter by its fill alone.
        let ink = NSColor.labelColor
        let titleFont = NSFont.systemFont(ofSize: 11, weight: .semibold)
        var titleAttributes: [NSAttributedString.Key: Any] = [.font: titleFont, .foregroundColor: ink]
        if row.states.contains("cancelled") || row.states.contains("declined") { titleAttributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        let inner = rect.insetBy(dx: 6, dy: 2)
        // The lines the tile holds are the core's: none (`line` 0) is the title and its start on one line, else the title
        // wrapped over `line` lines and the time on one of its own (`cera_wire::zoom::tile_lines`).
        let oneLine = row.line == 0
        let title = NSMutableAttributedString(string: row.title, attributes: titleAttributes)
        let timeAttributes: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 10), .foregroundColor: NSColor.secondaryLabelColor]
        if oneLine {
            if let start = row.startWords { title.append(NSAttributedString(string: " · \(start)", attributes: timeAttributes)) }
            title.draw(with: inner, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        } else {
            let titleLine = CGFloat(CalendarModel.tileFont.title) / 10
            let timeLine = CGFloat(CalendarModel.tileFont.time) / 10
            let room = min(CGFloat(row.line) * titleLine, inner.height - timeLine)
            let wanted = title.boundingRect(with: NSSize(width: inner.width, height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin]).height
            let titleHeight = min(wanted, max(room, titleLine))
            title.draw(with: NSRect(x: inner.minX, y: inner.minY, width: inner.width, height: titleHeight),
                       options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
            if let detail = row.detail {
                NSAttributedString(string: detail, attributes: timeAttributes)
                    .draw(with: NSRect(x: inner.minX, y: inner.minY + titleHeight, width: inner.width, height: timeLine),
                          options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
            }
        }
        // A change waiting to be sent, or refused.
        let badge = row.states.contains("refused") ? "exclamationmark.triangle" : (row.states.contains("waiting") ? "clock" : nil)
        if let badge, let image = NSImage(systemSymbolName: badge, accessibilityDescription: nil) {
            image.draw(in: NSRect(x: rect.maxX - 14, y: rect.minY + 2, width: 11, height: 11))
        }
    }
}

/// One tile, as a screen reader finds it: what the core says of it, and pressing it opens its card.
@MainActor
private final class TileElement: NSAccessibilityElement {
    let key: String
    weak var grid: TimeGridView?

    init(key: String, grid: TimeGridView) {
        self.key = key
        self.grid = grid
        super.init()
    }

    override func accessibilityPerformPress() -> Bool {
        grid?.press(key)
        return true
    }
}

extension Array {
    subscript(safe index: Int) -> Element? { indices.contains(index) ? self[index] : nil }
}

// MARK: Month

struct MonthView: View {
    @Bindable var calendar: CalendarModel

    private var cells: [PeriodRow] { calendar.rows.filter { $0.kind == "day" } }
    private var weeks: Int { Int((cells.map(\.row).max() ?? 4) + 1) }
    private var weekNumbers: [PeriodRow] { calendar.rows.filter { $0.kind == "week" } }
    private var bars: [PeriodRow] { calendar.rows.filter { ($0.kind == "event" || $0.kind == "more") && ($0.area == "month" || $0.area == "dot") } }

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                if !weekNumbers.isEmpty { Color.clear.frame(width: 28, height: 1) }
                ForEach(cells.filter { $0.row == 0 }, id: \.key) { cell in
                    Text(cell.detail ?? "").font(.caption.weight(.medium)).foregroundStyle(.secondary).frame(maxWidth: .infinity)
                }
            }
            .padding(.vertical, 4)
            Divider()
            GeometryReader { geometry in
                MonthBody(calendar: calendar, cells: cells, weekNumbers: weekNumbers, bars: bars, weeks: weeks, size: geometry.size)
            }
            // The keyboard's empty day: the arrows move it, Return makes an all-day event there, Escape lets it go.
            .focusable()
            .focusEffectDisabled()
            .onKeyPress(.upArrow) { EventModel.shared.slotKey("up"); return .handled }
            .onKeyPress(.downArrow) { EventModel.shared.slotKey("down"); return .handled }
            .onKeyPress(.leftArrow) { EventModel.shared.slotKey("left"); return .handled }
            .onKeyPress(.rightArrow) { EventModel.shared.slotKey("right"); return .handled }
            .onKeyPress(.return) {
                guard EventModel.shared.newEventAtSlot() else { return .ignored }
                // Month has no time to point at: the card shows from the toolbar's New Event.
                EventModel.shared.newShown = true
                return .handled
            }
            .onKeyPress(.escape) {
                guard EventModel.shared.slot != nil else { return .ignored }
                EventModel.shared.clearSlot()
                return .handled
            }
            .onGeometryChange(for: CGFloat.self) { proxy in proxy.size.height } action: { height in
                calendar.monthRoom = Self.room(height: height, weeks: weeks)
            }
        }
    }
}

/// Month's cells, week numbers and bars, placed in `size`.
private struct MonthBody: View {
    let calendar: CalendarModel
    let cells: [PeriodRow]
    let weekNumbers: [PeriodRow]
    let bars: [PeriodRow]
    let weeks: Int
    let size: CGSize

    private var numbers: CGFloat { weekNumbers.isEmpty ? 0 : 28 }
    private var width: CGFloat { (size.width - numbers) / 7 }
    private var height: CGFloat { size.height / CGFloat(max(weeks, 1)) }

    var body: some View {
        ZStack(alignment: .topLeading) {
            ForEach(cells, id: \.key) { cell in
                MonthCell(calendar: calendar, cell: cell)
                    .frame(width: width, height: height)
                    .offset(x: numbers + CGFloat(cell.day) * width, y: CGFloat(cell.row) * height)
            }
            ForEach(weekNumbers, id: \.key) { week in
                Text(week.title).font(.caption2).foregroundStyle(.tertiary)
                    .frame(width: numbers, height: 18)
                    .offset(y: CGFloat(week.row) * height + 4)
                    .accessibilityLabel(week.spoken)
            }
            ForEach(bars, id: \.key) { bar in
                MonthBar(calendar: calendar, bar: bar, frame: place(bar), dayWidth: width, weekHeight: height)
            }
        }
    }

    /// A bar on its line, or a dot row (and its count) at the core's `top`, under the day's number.
    private func place(_ bar: PeriodRow) -> CGRect {
        let x = numbers + CGFloat(bar.day) * width + 2
        let w = CGFloat(max(bar.days, 1)) * width - 4
        if bar.area == "dot" {
            return CGRect(x: x, y: CGFloat(bar.row) * height + MonthView.number + CGFloat(bar.top), width: w, height: MonthView.dot - 1)
        }
        let y = CGFloat(bar.row) * height + MonthView.number + CGFloat(bar.line) * MonthView.bar
        return CGRect(x: x, y: y, width: w, height: MonthView.bar - 2)
    }
}

/// One of Month's bars, or its "3 more", which shows the day.
private struct MonthBar: View {
    let calendar: CalendarModel
    let bar: PeriodRow
    let frame: CGRect
    let dayWidth: CGFloat
    let weekHeight: CGFloat

    var body: some View {
        if bar.kind == "more" {
            Button { if let date = bar.date { calendar.show(day: date, in: .day) } } label: {
                Text(bar.title).font(.caption).foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
            .frame(width: frame.width, height: frame.height, alignment: .leading)
            .offset(x: frame.minX + 4, y: frame.minY)
            .accessibilityLabel(bar.spoken)
        } else if bar.area == "dot" {
            DotRow(row: bar).modifier(DaysDrag(row: bar, dayWidth: dayWidth, weekHeight: weekHeight))
                .frame(width: frame.width, height: frame.height).offset(x: frame.minX, y: frame.minY)
        } else {
            EventBar(calendar: calendar, row: bar, dayWidth: dayWidth, weekHeight: weekHeight)
                .frame(width: frame.width, height: frame.height).offset(x: frame.minX, y: frame.minY)
        }
    }
}

extension MonthView {
    /// A Month cell's parts, in points: the day's number at the top, a bar's row and a dot row, each with its gap.
    static let number: CGFloat = 24
    static let bar: CGFloat = 19
    static let dot: CGFloat = 16

    /// The room a week has under its day numbers, to the nearest four points (so a resize asks the core again only when
    /// it could change what fits).
    static func room(height: CGFloat, weeks: Int) -> UInt32 {
        let week = height / CGFloat(max(weeks, 1))
        let room = max(0, week - number - 4)
        return UInt32(room / 4) * 4
    }
}

/// A timed event in Month as a dot row: the calendar's dot (a ring once ended, a dashed ring while unanswered), its
/// start light and small, its title semibold; no fill, the words never faded, a declined or cancelled title struck
/// through. Its card shows on a click.
private struct DotRow: View {
    let row: PeriodRow
    @State private var open = false

    var body: some View {
        let colour = calendarColour(row.colour)
        Button { open = true } label: {
            HStack(spacing: 4) {
                Group {
                    if row.states.contains("invitation") {
                        Circle().stroke(colour, style: StrokeStyle(lineWidth: 1.5, dash: [2, 1.5]))
                    } else if row.states.contains("past") {
                        Circle().stroke(colour, lineWidth: 1.5)
                    } else {
                        Circle().fill(colour)
                    }
                }
                .frame(width: 7, height: 7)
                if let start = row.startWords {
                    Text(start).font(.caption2).foregroundStyle(.secondary)
                }
                Text(row.title).font(.caption.weight(.semibold))
                    .strikethrough(row.states.contains("cancelled") || row.states.contains("declined"))
                    .lineLimit(1)
                Spacer(minLength: 0)
                if row.states.contains("waiting") { Image(systemName: "clock").font(.caption2) }
                if row.states.contains("refused") { Image(systemName: "exclamationmark.triangle").font(.caption2) }
            }
            .padding(.horizontal, 3)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(row.spoken)
        .popover(isPresented: $open) { EventCardView(inspector: false) }
        .onChange(of: open) { _, shown in if shown { EventModel.shared.open(row.key) } else { EventModel.shared.leave(row.key) } }
    }
}

private struct MonthCell: View {
    let calendar: CalendarModel
    let cell: PeriodRow
    @State private var dropping = false

    /// The keyboard's empty day is this one.
    private var chosen: Bool {
        guard let slot = EventModel.shared.slot, let date = cell.date else { return false }
        return slot.start.prefix(10) <= date && date <= slot.end.prefix(10)
    }

    var body: some View {
        let today = cell.states.contains("today")
        VStack(alignment: .trailing) {
            Button { if let date = cell.date { calendar.show(day: date, in: .day) } } label: {
                Text(cell.title)
                    .font(.callout.monospacedDigit())
                    .foregroundStyle(today ? Color.white : (cell.states.contains("other-month") ? Color.secondary : Color.primary))
                    .padding(.horizontal, 5)
                    .background { if today { Capsule().fill(Color.red) } }
            }
            .buttonStyle(.plain)
            .help(cell.labels.first ?? "")
            .accessibilityLabel(cell.spoken)
            Spacer()
        }
        .padding(4)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
        .background(chosen ? Color.accentColor.opacity(0.18) : (cell.states.contains("other-month") ? Color.secondary.opacity(0.05) : Color.clear))
        .overlay(Rectangle().stroke(Color(nsColor: .separatorColor), lineWidth: 0.5))
        .contentShape(Rectangle())
        .onTapGesture { if let date = cell.date { EventModel.shared.slotClicked(date) } }
        // Contacts dropped on a day: the new event's card all that day with them invited; an `.ics`, Import….
        .onDrop(of: CalendarDrop.types, delegate: CalendarDrop(date: cell.date, dropping: $dropping))
        .overlay { if dropping { Rectangle().stroke(Color.accentColor, lineWidth: 2) } }
    }
}

// MARK: Year

struct YearView: View {
    let calendar: CalendarModel

    private var months: [PeriodRow] { calendar.rows.filter { $0.kind == "month" }.sorted { $0.row < $1.row } }

    var body: some View {
        ScrollView {
            LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 18), count: 4), spacing: 18) {
                ForEach(months, id: \.key) { month in
                    VStack(alignment: .leading, spacing: 4) {
                        Button { if let date = month.date { calendar.show(day: date, in: .month) } } label: {
                            Text(month.title).font(.headline).foregroundStyle(month.states.contains("today") ? Color.red : Color.primary)
                        }
                        .buttonStyle(.plain)
                        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 1), count: 7), spacing: 1) {
                            ForEach(Array(month.labels.enumerated()), id: \.offset) { _, label in
                                Text(label).font(.caption2).foregroundStyle(.secondary)
                            }
                            ForEach(month.cells, id: \.date) { cell in
                                if cell.states.contains("blank") {
                                    Color.clear.frame(height: 18)
                                } else {
                                    Button { calendar.show(day: cell.date, in: .day) } label: {
                                        Text(cell.number).font(.caption2.monospacedDigit())
                                            .foregroundStyle(cell.states.contains("today") ? Color.white : Color.primary)
                                            .frame(maxWidth: .infinity, minHeight: 18)
                                            .background {
                                                RoundedRectangle(cornerRadius: 3).fill(cell.states.contains("today") ? Color.red : Color.accentColor.opacity(Double(cell.heat) * 0.18))
                                            }
                                    }
                                    .buttonStyle(.plain)
                                    .accessibilityLabel(cell.spoken)
                                }
                            }
                        }
                    }
                }
            }
            .padding(18)
        }
    }
}

// MARK: Drag and drop (docs/design/drag-and-drop.md, sections 4, 5 and 7)

extension TimeGridView: NSDraggingSource {
    /// The event `row` dragged out of the window: Cera's item, its `.ics` promised and its words, as the core gives
    /// them; the grid's own drag ends there.
    fileprivate func dragOut(_ row: PeriodRow, with event: NSEvent) {
        (grab, now) = (nil, nil)
        needsDisplay = true
        guard let out = CeraDrag.out(.events, keys: [row.key]) else { return }
        let rect = tiles.first { $0.row.key == row.key }?.rect ?? NSRect(origin: convert(event.locationInWindow, from: nil), size: NSSize(width: 120, height: 24))
        let image = NSImage(size: rect.size, flipped: false) { bounds in
            NSColor.controlAccentColor.withAlphaComponent(0.6).setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 4, yRadius: 4).fill()
            (out.title as NSString).draw(in: bounds.insetBy(dx: 4, dy: 2), withAttributes: [.font: NSFont.systemFont(ofSize: 11, weight: .medium), .foregroundColor: NSColor.white])
            return true
        }
        let items = CeraDrag.writers(out).map { writer -> NSDraggingItem in
            let item = NSDraggingItem(pasteboardWriter: writer)
            item.setDraggingFrame(rect, contents: image)
            return item
        }
        beginDraggingSession(with: items, event: event, source: self)
    }

    func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        // Within Cera a calendar's row moves it, ⌥ copies; to another app it is a copy.
        context == .withinApplication ? [.copy, .move] : .copy
    }

    /// Where on the hours a drop at `info` lands: `YYYY-MM-DDTHH:MM`, the core taking the time from it.
    private func dropTime(_ info: NSDraggingInfo) -> String? {
        let point = convert(info.draggingLocation, from: nil)
        guard let day = dayAt(point.x), let date = dateOf(day: day) else { return nil }
        let minutes = minutesAt(point.y)
        return String(format: "%@T%02d:%02d", date, minutes / 60, minutes % 60)
    }

    override func draggingEntered(_ info: NSDraggingInfo) -> NSDragOperation { dropOperation(info) }

    override func draggingUpdated(_ info: NSDraggingInfo) -> NSDragOperation { dropOperation(info) }

    private func dropOperation(_ info: NSDraggingInfo) -> NSDragOperation {
        if info.draggingSource as? TimeGridView === self { return [] }
        let carried = CeraDrag.carried(on: info.draggingPasteboard)
        if !carried.isEmpty {
            guard let at = dropTime(info) else { return [] }
            defer { needsDisplay = true }
            return CeraDrag.shared.over(carried, onto: .grid(at: at))
        }
        // Files: only `.ics` are taken, and what the core says of them shows while they hover.
        return CeraDrag.shared.files(CeraDrag.fileNames(on: info.draggingPasteboard), onto: .calendar)
    }

    override func draggingExited(_ info: NSDraggingInfo?) {
        CeraDrag.shared.left()
        needsDisplay = true
    }

    /// Where the event a drop of contacts would make would be, drawn while they hover: the core's time for the drop.
    private func drawGhost() {
        guard let ghost = CeraDrag.shared.ghost, !ghost.allDay, let day = dayOf(date: String(ghost.start.prefix(10))),
              let from = minutesOf(ghost.start), let to = minutesOf(ghost.end) else { return }
        let top = y(Int32(from)), bottom = max(y(Int32(to)), top + 8)
        let rect = NSRect(x: left + CGFloat(day) * dayWidth + 1, y: top, width: dayWidth - 2, height: bottom - top)
        NSColor.controlAccentColor.withAlphaComponent(0.25).setFill()
        NSColor.controlAccentColor.setStroke()
        let path = NSBezierPath(roundedRect: rect, xRadius: 4, yRadius: 4)
        path.fill()
        path.lineWidth = 2
        path.setLineDash([4, 3], count: 2, phase: 0)
        path.stroke()
        if let words = CeraDrag.shared.hint?.words {
            (words as NSString).draw(in: rect.insetBy(dx: 4, dy: 2), withAttributes: [.font: NSFont.systemFont(ofSize: 11, weight: .medium), .foregroundColor: NSColor.labelColor])
        }
    }

    override func performDragOperation(_ info: NSDraggingInfo) -> Bool {
        CeraDrag.shared.left()
        needsDisplay = true
        let carried = CeraDrag.carried(on: info.draggingPasteboard)
        if !carried.isEmpty {
            guard let at = dropTime(info) else { return false }
            EventModel.shared.dropped(carried, at: at)
            return true
        }
        guard let file = CalendarDrop.files(on: info.draggingPasteboard).first else { return false }
        CalendarSheets.shared.importOpened(file)
        return true
    }
}

/// A drop on a day of Month: contacts make the new event's card all that day with them invited; an `.ics`, Import….
struct CalendarDrop: DropDelegate {
    static let types: [UTType] = [.ceraItems, .fileURL]

    let date: String?
    @Binding var dropping: Bool

    /// The files on `pasteboard` (Import… reads the first, and says what it holds).
    static func files(on pasteboard: NSPasteboard) -> [URL] {
        pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
    }

    func validateDrop(info: DropInfo) -> Bool { date != nil }

    func dropEntered(info: DropInfo) {
        dropping = true
        guard let date else { return }
        let providers = info.itemProviders(for: [.ceraItems])
        let files = info.itemProviders(for: [.fileURL])
        Task { @MainActor in
            let carried = await CeraDrag.carried(in: providers)
            if !carried.isEmpty {
                _ = CeraDrag.shared.over(carried, onto: .grid(at: date))
            } else {
                // Files: what the core says of them by their names, while they hover.
                _ = CeraDrag.shared.files(await CeraDrag.fileNames(in: files), onto: .calendar)
            }
        }
    }

    func dropExited(info: DropInfo) {
        dropping = false
        CeraDrag.shared.left()
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        DropProposal(operation: CeraDrag.shared.hint?.refused == true ? .forbidden : .copy)
    }

    func performDrop(info: DropInfo) -> Bool {
        dropping = false
        CeraDrag.shared.left()
        guard let date else { return false }
        let cera = info.itemProviders(for: [.ceraItems])
        if !cera.isEmpty {
            Task { @MainActor in
                let carried = await CeraDrag.carried(in: cera)
                if !carried.isEmpty { EventModel.shared.dropped(carried, at: date) }
            }
            return true
        }
        guard let file = info.itemProviders(for: [.fileURL]).first else { return false }
        _ = file.loadObject(ofClass: NSURL.self) { object, _ in
            guard let url = (object as? NSURL) as URL? else { return }
            Task { @MainActor in CalendarSheets.shared.importOpened(url) }
        }
        return true
    }
}
#endif
