// The Calendar window's periods as the core lays them out (View::CalendarPeriod; cera_core::calendar_window, from
// cera_calendar::view, so the grid is GNOME's): Day and Week, the day heads, the all-day bars and the time grid, an
// NSView drawing the tiles side by side where they overlap, with an accessibility element for each; Month's weeks of
// bars; Year's twelve months shaded by how busy each day is. Each place, each word and each state is the core's; this
// file turns them into points. As Apple's Calendar draws them (D-0081): Week's days scroll sideways, a day at a time, the
// core laying out a week on each side of the seven shown; the hours faint, untinted; an event a light tint of its
// calendar's colour with a bright edge, its title bold in the colour (the core's ink), a place line with a pin and a time
// line with a clock, the repeat and people glyphs at its top right. Past events are paler, an invitation not answered
// hatched, an event not yet at Proton outlined with a 2 pt dash (DESIGN.md, "Grid"); with Vivid, filled in the core's
// colour with its text colour. The busy times of the people invited are drawn behind the events (D-0085). A click
// selects an event (outlined in the accent), a double click or Return opens its popover (DESIGN.md, "The event's popover"); in Day
// and Week a drag moves it (above the hours, into the all-day row), its top or bottom edge resizes it and ⌥ copies it
// (the core snaps each, mac/Calendar/Event/); a drag or a double click over empty time opens the new event's card
// there. A click on empty time chooses it, the arrows move it (Shift shorter or longer), Return makes an event there and
// Paste pastes there, as the core steps it. An all-day bar and a bar in Month move by days when dragged, and out of the
// window as a system drag, as a tile does. While the move keys move an event, its ghost shows where it goes until the
// core makes the change. This computer's reminders (D-0082) are laid out among the events as pills with a ring
// (ReminderModel.swift draws them and opens their popover).
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI
import UniformTypeIdentifiers

/// The gutter the hours' labels take, and the second one for the secondary zone's.
private let gutter: CGFloat = 52
private let allDayLine: CGFloat = 24

// MARK: Day and Week

struct DaysView: View {
    @Bindable var calendar: CalendarModel
    @State private var scrolled = ScrollPosition(edge: .top)

    /// Every day laid out, the lead days on each side of Week's seven included.
    private var days: [PeriodRow] { calendar.rows.filter { $0.kind == "day" }.sorted { $0.day < $1.day } }
    private var allDay: [PeriodRow] { calendar.rows.filter { ($0.kind == "event" || $0.kind == "more" || $0.kind == "reminder") && $0.area == "all-day" } }
    private var secondary: Bool { !(calendar.hours?.secondary.isEmpty ?? true) }
    private var left: CGFloat { secondary ? gutter * 2 : gutter }
    /// The first day shown among those laid out, and how many are shown (the core's head).
    private var lead: Int { Int(calendar.head?.row ?? 0) }
    private var shown: Int { max(Int(calendar.head?.day ?? UInt32(days.count)), 1) }

    var body: some View {
        VStack(spacing: 0) {
            heads
            allDayStrip
            // A heavier rule under the all-day row, as Apple's Calendar draws it.
            Rectangle().fill(Color(nsColor: .separatorColor)).frame(height: 1.5)
            GeometryReader { geometry in
                // The hours shown, the grid as tall as the day needs for them and never shorter than the window, so the
                // day ends at the foot (the core's sums, `cera_wire::zoom`, which GNOME's grid reads too).
                let shownHours = Int32(calendar.head?.count ?? 12)
                let page = geometry.size.height
                let total = CGFloat(calendarGridHeight(viewport: Double(page), hours: shownHours))
                let hour = total / 24
                ScrollView(.vertical) {
                    TimeGrid(rows: calendar.rows, secondary: secondary, hourHeight: hour, lead: lead, shown: shown, shift: calendar.shift,
                             busy: EventModel.shared.busyBlocks,
                             ghost: EventModel.shared.ghost, slot: EventModel.shared.slot, selected: EventModel.shared.paneKey,
                             pinch: { scale, y in pinched(scale, at: y - offset) })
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

    /// Where the day `index` (among those laid out) starts, in the days' area of `width`: Week's lead days are off its
    /// sides until a sideways scroll brings them in.
    private func x(_ index: Int, width: CGFloat) -> CGFloat {
        CGFloat(index - lead) * (width / CGFloat(shown)) + calendar.shift
    }

    /// The day heads, as Apple's Calendar has them: the gutter's corner with the week's number ("W53") where week
    /// numbers show, then each day's weekday and number, regular and larger, the weekend's dimmer and today's red.
    private var heads: some View {
        HStack(spacing: 0) {
            VStack(alignment: .trailing, spacing: 0) {
                if secondary, let hours = calendar.hours {
                    Text("\(hours.title) · \(hours.detail ?? "")").font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                } else if let corner = calendar.head?.detail {
                    Text(corner).font(.callout).foregroundStyle(.secondary)
                }
            }
            .frame(width: left - 8, alignment: .trailing)
            .padding(.trailing, 8)
            GeometryReader { geometry in
                let width = geometry.size.width / CGFloat(shown)
                ZStack(alignment: .topLeading) {
                    ForEach(days, id: \.key) { day in
                        DayHead(calendar: calendar, day: day)
                            .frame(width: width, height: geometry.size.height)
                            .offset(x: x(Int(day.day), width: geometry.size.width))
                    }
                }
            }
            .clipped()
        }
        .frame(height: 30)
        .padding(.vertical, 2)
    }

    private var allDayStrip: some View {
        let lines = CGFloat((allDay.map(\.row).max() ?? 0) + (allDay.isEmpty ? 0 : 1))
        return HStack(spacing: 0) {
            // The all-day row's label in the hours' gutter.
            Text(CalendarWords.allDay).font(.caption).foregroundStyle(.secondary)
                .frame(width: left - 6, alignment: .trailing)
                .padding(.trailing, 6)
                .frame(maxHeight: .infinity, alignment: .top)
                .padding(.top, 4)
            GeometryReader { geometry in
                let width = geometry.size.width / CGFloat(shown)
                ZStack(alignment: .topLeading) {
                    ForEach(allDay, id: \.key) { row in
                        let place = x(Int(row.day), width: geometry.size.width) + 1
                        let w = CGFloat(max(row.days, 1)) * width - 2
                        if row.kind == "more" {
                            Text(row.title).font(.caption).foregroundStyle(.secondary)
                                .frame(width: w, height: allDayLine - 3, alignment: .leading)
                                .offset(x: place + 4, y: CGFloat(row.row) * allDayLine + 2)
                                .accessibilityLabel(row.spoken)
                        } else if row.kind == "reminder" {
                            ReminderBar(row: row, dayWidth: width)
                                .frame(width: w, height: allDayLine - 3)
                                .offset(x: place, y: CGFloat(row.row) * allDayLine + 2)
                        } else {
                            EventBar(calendar: calendar, row: row, dayWidth: width)
                                .frame(width: w, height: allDayLine - 3)
                                .offset(x: place, y: CGFloat(row.row) * allDayLine + 2)
                        }
                    }
                    // The empty days the keyboard chose, in the all-day row.
                    if let slot = EventModel.shared.slot, slot.allDay,
                       let first = days.firstIndex(where: { $0.date == slot.start }) {
                        let last = days.firstIndex(where: { $0.date == slot.end }) ?? first
                        RoundedRectangle(cornerRadius: 5).fill(Color.accentColor.opacity(0.25))
                            .frame(width: CGFloat(max(last - first, 0) + 1) * width - 2, height: allDayLine - 3)
                            .offset(x: x(first, width: geometry.size.width) + 1, y: 2)
                            .allowsHitTesting(false)
                            .accessibilityLabel(slot.spoken)
                    }
                }
            }
            .clipped()
        }
        .frame(height: max(lines, 1) * allDayLine + 4)
    }
}

/// A day's head in Day and Week: its weekday and number ("Sat 2"), regular and larger, the weekend's dimmer, today's
/// number white on red; a narrow column shows the number alone rather than wrap. A click shows the day in Day.
private struct DayHead: View {
    let calendar: CalendarModel
    let day: PeriodRow

    var body: some View {
        let today = day.states.contains("today")
        let weekend = day.states.contains("weekend")
        Button { if let date = day.date { calendar.show(day: date, in: .day) } } label: {
            let number = Text(day.detail ?? "")
                .foregroundStyle(today ? Color.white : (weekend ? Color.secondary : Color.primary))
                .padding(.horizontal, today ? 6 : 0)
                .padding(.vertical, today ? 1 : 0)
                .background { if today { Capsule().fill(Color.red) } }
                .lineLimit(1)
                .fixedSize()
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 5) {
                    Text(day.title).foregroundStyle(today ? Color.red : (weekend ? Color.secondary : Color.primary)).lineLimit(1).fixedSize()
                    number
                }
                number
            }
            .font(.title3)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(day.labels.first ?? "")
        .accessibilityLabel(day.spoken)
    }
}

/// A bar of an all-day event or of Month: a click selects it, a double click opens its popover; dragged, it moves by the
/// days it went (in Month a row down is a week), ⌥ copying it, and out of the window it goes as a system drag.
struct EventBar: View {
    let calendar: CalendarModel
    let row: PeriodRow
    /// A day's width, and in Month a week's height, for a drag's days.
    var dayWidth: CGFloat = 0
    var weekHeight: CGFloat = 0
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let dark = scheme == .dark
        let tint = row.soft[safe: dark ? 1 : 0]
        let vivid = row.vivid[safe: dark ? 1 : 0]
        let colour = tint.map { calendarColour($0.edge) } ?? calendarColour(row.colour)
        let past = row.states.contains("past")
        let fill = Double((past ? tint?.pastFill : tint?.fill) ?? 220) / 1000
        let selected = EventModel.shared.isSelected(row.key)
        // Selected, filled with the colour whole as Apple's Calendar does, its words the core's white or black (D-0157).
        let solid = selected ? tint.flatMap { $0.selected.isEmpty ? nil : $0 } : nil
        // The words in the calendar's colour, as the core makes it read on the tint; Vivid's in its text colour.
        let ink: Color = solid.map { calendarColour($0.selectedInk) }
            ?? vivid.map { Color(nsColor: vividInk($0.text)) } ?? (tint.map { calendarColour($0.ink.isEmpty ? $0.edge : $0.ink) } ?? .primary)
        // What the tint's part is mixed into: the core's ground (black in the dark, as Apple's), else the window's.
        let ground: Color? = past ? nil : tint.flatMap { $0.ground.isEmpty ? nil : calendarColour($0.ground) }
        HStack(spacing: 4) {
            // The calendar's glyph, as Apple's all-day capsules carry theirs.
            Image(systemName: calendarGlyph(row.states)).font(.caption2).foregroundStyle(solid == nil ? colour : ink)
            Text(row.title).strikethrough(row.states.contains("cancelled") || row.states.contains("declined")).lineLimit(1)
            Spacer(minLength: 0)
            if row.states.contains("waiting") { Image(systemName: "clock") }
            if row.states.contains("refused") { Image(systemName: "exclamationmark.triangle") }
            if row.states.contains("booked") { Image(systemName: "person.crop.circle.badge.plus") }
        }
        .font(.caption.weight(.semibold))
        .foregroundStyle(ink)
        .padding(.horizontal, 5)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
        .background {
            let shape = RoundedRectangle(cornerRadius: 5)
            if let solid {
                shape.fill(calendarColour(solid.selected))
            } else if row.states.contains("invitation") {
                shape.stroke(colour, lineWidth: 1)
            } else if let vivid {
                shape.fill(calendarColour(vivid.fill))
            } else {
                if let ground { shape.fill(ground) }
                shape.fill(colour.opacity(fill))
            }
            if row.states.contains("sending") {
                shape.stroke(vivid == nil ? colour : ink, style: StrokeStyle(lineWidth: 2, dash: [4, 3]))
            }
        }
        .overlay { if selected && solid == nil { SelectedRing() } }
        .contentShape(Rectangle())
        .background(CardAnchor(key: row.key))
        .modifier(EventClicks(key: row.key))
        .modifier(DaysDrag(row: row, dayWidth: dayWidth, weekHeight: weekHeight))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row.spoken)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { EventModel.shared.open(row.key); CardPopover.show(key: row.key) }
    }
}

/// The glyph of an event's calendar on its all-day capsule: a shared calendar's person, a subscribed one's waves, the
/// holidays' star, else a calendar's.
func calendarGlyph(_ states: [String]) -> String {
    if states.contains("calendar-shared") { return "person.crop.circle.fill" }
    if states.contains("calendar-subscribed") { return "dot.radiowaves.right" }
    if states.contains("calendar-holidays") { return "star.circle.fill" }
    return "calendar.circle.fill"
}

/// A click on an event selects it, a double click opens its popover (Calendar.app's).
private struct EventClicks: ViewModifier {
    let key: String

    func body(content: Content) -> some View {
        content
            .gesture(TapGesture(count: 2).onEnded {
                EventModel.shared.open(key)
                CardPopover.show(key: key)
            })
            .simultaneousGesture(TapGesture().onEnded { EventModel.shared.open(key) })
    }
}

/// The event selected's ring: the accent, 2 points, a point outside its edge (DESIGN.md, "Grid"), whatever its colour.
private struct SelectedRing: View {
    var body: some View {
        RoundedRectangle(cornerRadius: 6).stroke(Color.accentColor, lineWidth: 2).padding(-2).allowsHitTesting(false)
    }
}

/// The text colour Vivid names (`white`, `black`).
func vividInk(_ name: String) -> NSColor {
    name == "black" ? .black : .white
}

/// A bar dragged by days: across a day's width, in Month down a week's height; the core snaps it and says what it did,
/// ⌥ copying it. An invitation, which only its organiser moves, stays in time but goes out to a calendar's row
/// (its own copy moves between the account's calendars, `cera_core::drag::event_onto`). Held past the window's edge, it goes out as a
/// system drag: its `.ics` and its words to another app, Cera's item to a calendar's row or a composer, as a tile does
/// (docs/design/drag-and-drop.md, section 5).
private struct DaysDrag: ViewModifier {
    let row: PeriodRow
    let dayWidth: CGFloat
    let weekHeight: CGFloat
    @GestureState private var moved = CGSize.zero
    @State private var out = false

    func body(content: Content) -> some View {
        content
            .offset(out || invitation ? .zero : moved)
            .highPriorityGesture(DragGesture(minimumDistance: 5, coordinateSpace: .global)
                .updating($moved) { drag, moved, _ in moved = drag.translation }
                .onChanged { drag in
                    guard !out, BarDragOut.leaves(at: drag.location) else { return }
                    out = true
                    BarDragOut.begin(row.key)
                }
                .onEnded { drag in
                    defer { out = false }
                    guard !out else { return }
                    // An invitation's time is its organiser's: it goes out to a calendar's row, never across the days.
                    guard !invitation else { return }
                    let across = Int((drag.translation.width / dayWidth).rounded())
                    let down = weekHeight > 0 ? Int((drag.translation.height / weekHeight).rounded()) : 0
                    let days = across + down * 7
                    guard days != 0 else { return }
                    EventModel.shared.drag(row.key, days: Int32(days), minutes: 0, endOnly: false, copy: NSEvent.modifierFlags.contains(.option))
                }, including: dayWidth > 0 ? .all : .subviews)
    }

    private var invitation: Bool { row.states.contains("invitation") }
}

/// A bar's drag out of the window: begun from the bar's own view (its `CardAnchor`) on the drag under way, with the
/// core's item, `.ics` and words, as the time grid's tiles go.
@MainActor
enum BarDragOut {
    private static let source = Source()

    /// Whether a drag at `location` (in the window's content, from its top) has left the period: past the window's
    /// content, or over the sidebar.
    static func leaves(at location: CGPoint) -> Bool {
        guard let window = NSApp.keyWindow, let content = window.contentView else { return false }
        let size = content.bounds.size
        return location.x < 0 || location.y < 0 || location.x > size.width || location.y > size.height
            || (CalendarModel.shared.sidebarShown && location.x < sidebarWidth(in: content))
    }

    /// The sidebar's width: the split view's first column.
    private static func sidebarWidth(in content: NSView) -> CGFloat {
        func split(_ view: NSView) -> NSSplitView? {
            if let split = view as? NSSplitView { return split }
            for sub in view.subviews { if let found = split(sub) { return found } }
            return nil
        }
        return split(content)?.arrangedSubviews.first?.frame.width ?? 0
    }

    static func begin(_ key: String) {
        guard let event = NSApp.currentEvent, event.type == .leftMouseDragged,
              let view = CardPopover.anchorView(for: key), let out = CeraDrag.out(.events, keys: [key]) else { return }
        let rect = view.bounds
        let image = NSImage(size: rect.size, flipped: false) { bounds in
            NSColor.controlAccentColor.withAlphaComponent(0.6).setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 4, yRadius: 4).fill()
            (out.title as NSString).draw(in: bounds.insetBy(dx: 4, dy: 2), withAttributes: [.font: NSFont.systemFont(ofSize: 11, weight: .medium), .foregroundColor: NSColor.white])
            return true
        }
        let writers = CeraDrag.writers(out)
        CeraDrag.shared.writing = writers
        let items = writers.map { writer -> NSDraggingItem in
            let item = NSDraggingItem(pasteboardWriter: writer)
            item.setDraggingFrame(rect, contents: image)
            return item
        }
        view.beginDraggingSession(with: items, event: event, source: source)
    }

    private final class Source: NSObject, NSDraggingSource {
        func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
            // Within Cera a calendar's row moves it, ⌥ copies; to another app it is a copy.
            context == .withinApplication ? [.copy, .move] : .copy
        }
    }
}

/// The event's popover (DESIGN.md, "The event's popover"): one at a time, beside the event wherever the period shows it
/// (a tile of the time grid, an all-day bar, a bar or dot row of Month), the core's words for the event selected. It
/// stays while the person works in another app (so Contacts can be dropped on Add Invitees) and closes on a click
/// elsewhere in the window, Escape, or another event opened; closing it sends what it kept.
@MainActor
enum CardPopover {
    private static var shown: NSPopover?
    private static var showing: String?
    /// The bars' views by their rows' keys (`CardAnchor`), and the time grids, which find their tiles.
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

    /// The event under a click `event` in its window: its row's key, and the view and point to show a menu at.
    static func hit(_ event: NSEvent) -> (key: String, view: NSView, point: NSPoint)? {
        guard let window = event.window else { return nil }
        for grid in grids.compactMap({ $0.view as? TimeGridView }) where grid.window === window {
            let point = grid.convert(event.locationInWindow, from: nil)
            if grid.visibleRect.contains(point), let key = grid.tileKey(at: point) { return (key, grid, point) }
        }
        for (key, anchor) in anchors {
            guard let view = anchor.view, view.window === window else { continue }
            let point = view.convert(event.locationInWindow, from: nil)
            if view.bounds.contains(point) { return (key, view, point) }
        }
        return nil
    }

    /// The view the event `key` is drawn in, a bar's own, for a drag out.
    static func anchorView(for key: String) -> NSView? { anchors[key]?.view }

    /// Where the event `key` is drawn: a tile of a time grid, else a bar's view.
    private static func anchor(for key: String) -> (NSView, NSRect)? {
        let model = CalendarModel.shared
        let wanted = model.eventKey(key)
        for grid in grids.compactMap({ $0.view as? TimeGridView }) where grid.window != nil {
            if let rect = grid.tileRect(where: { $0 == key || model.eventKey($0) == wanted }) { return (grid, rect) }
        }
        if let view = anchors[key]?.view, view.window != nil { return (view, view.bounds) }
        if let (_, found) = anchors.first(where: { model.eventKey($0.key) == wanted && $0.value.view?.window != nil }), let view = found.view {
            return (view, view.bounds)
        }
        return nil
    }

    /// The popover of the event `key`, where the period shows it; soon after a route, once the grid has laid it out.
    static func show(key: String, tries: Int = 3) {
        guard let (view, rect) = anchor(for: key) else {
            if tries > 0 { DispatchQueue.main.async { show(key: key, tries: tries - 1) } }
            return
        }
        show(key: key, from: view, at: rect)
    }

    static func show(key: String, from view: NSView, at rect: NSRect) {
        let model = CalendarModel.shared
        guard model.rows.contains(where: { $0.key == key }) || model.found.contains(where: { $0.key == key }) else { return }
        if shown != nil, showing == key { return }
        shown?.close()
        if EventModel.shared.paneKey != key { EventModel.shared.open(key) }
        let popover = NSPopover()
        // Not transient: another app made active keeps it (Contacts dropped on Add Invitees).
        popover.behavior = .semitransient
        popover.animates = !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
        popover.delegate = closing
        let hosting = NSHostingController(rootView: EventCardView())
        hosting.sizingOptions = .preferredContentSize
        popover.contentViewController = hosting
        popover.show(relativeTo: rect, of: view, preferredEdge: .maxX)
        (shown, showing) = (popover, key)
    }

    static func close() {
        shown?.close()
    }

    /// The popover unseen (and deaf) while Go To's zone picker is over the window, and seen again once it is gone: a
    /// popover's window is above the window's own content, so the picker would open partly under it. Nothing is
    /// closed, so what the popover holds (a repeating event's held change) stays held.
    static func cover(_ covered: Bool) {
        guard let window = shown?.contentViewController?.view.window else { return }
        window.alphaValue = covered ? 0 : 1
        window.ignoresMouseEvents = covered
    }

    private static let closing = Closing()

    /// A popover's close sends what it kept; the event stays selected.
    private final class Closing: NSObject, NSPopoverDelegate {
        func popoverDidClose(_ notification: Notification) {
            MainActor.assumeIsolated {
                guard CardPopover.shown === notification.object as? NSPopover else { return }
                let key = CardPopover.showing
                (CardPopover.shown, CardPopover.showing) = (nil, nil)
                EventModel.shared.leave(key)
            }
        }
    }
}

/// A bar's own view, which its popover points at and its drag out begins from.
private struct CardAnchor: NSViewRepresentable {
    let key: String

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        CardPopover.register(key, view: view)
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        CardPopover.register(key, view: view)
    }
}

/// The time grid of Day and Week.
private struct TimeGrid: NSViewRepresentable {
    let rows: [PeriodRow]
    let secondary: Bool
    let hourHeight: CGFloat
    /// The first day shown among those laid out, how many are shown, and how far a sideways scroll has moved them.
    let lead: Int
    let shown: Int
    let shift: CGFloat
    /// The busy blocks of the people invited, each with its person's colour.
    let busy: [(colour: String, block: BusyBlock)]
    let ghost: EventGhost?
    let slot: ChosenTime?
    /// The event selected, ringed in the accent.
    let selected: String?
    /// A pinch's scale since it began and where the pointer is (points down the grid): what is left of the scale.
    let pinch: @MainActor (Double, CGFloat) -> Double

    func makeNSView(context: Context) -> TimeGridView {
        let view = TimeGridView()
        view.pinch = pinch
        CardPopover.register(grid: view)
        ReminderPopover.register(grid: view)
        return view
    }

    func updateNSView(_ view: TimeGridView, context: Context) {
        view.pinch = pinch
        view.update(rows: rows, secondary: secondary, hourHeight: hourHeight, lead: lead, shown: shown, shift: shift, busy: busy,
                    ghost: ghost, slot: slot, selected: selected)
    }
}

/// Draws the hours, the day's hours untinted, the now line and the tiles where the core placed them, and gives each
/// tile an accessibility element saying what the core says of it.
final class TimeGridView: NSView, NSViewToolTipOwner {
    var pinch: (@MainActor (Double, CGFloat) -> Double)?
    /// The scale of a pinch (the product of its changes since it began) not yet counted as a step.
    private var pinching = 1.0
    private var rows: [PeriodRow] = []
    private var secondary = false
    private var hourHeight: CGFloat = 48
    private var tiles: [(row: PeriodRow, rect: NSRect)] = []
    private var lead = 0
    private var shown = 7
    private var shift: CGFloat = 0
    private var busy: [(colour: String, block: BusyBlock)] = []
    private var timer: Timer?
    private var ghost: EventGhost?
    private var slot: ChosenTime?
    private var selected: String?

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        // Contacts dragged from Cera Contacts, and `.ics` files, which Import… takes (the extension at this file's end).
        registerForDraggedTypes([.ceraItems, .fileURL])
    }

    required init?(coder: NSCoder) { fatalError("not from a nib") }

    func update(rows: [PeriodRow], secondary: Bool, hourHeight: CGFloat, lead: Int, shown: Int, shift: CGFloat,
                busy: [(colour: String, block: BusyBlock)], ghost: EventGhost?, slot: ChosenTime?, selected: String?) {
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
        self.lead = lead
        self.shown = max(shown, 1)
        self.shift = shift
        self.busy = busy
        self.ghost = ghost
        self.slot = slot
        self.selected = selected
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
    /// Every day laid out, Week's lead days on each side of its seven included.
    private var dayCount: Int { max(rows.filter { $0.kind == "day" }.count, 1) }
    private var dayWidth: CGFloat { (bounds.width - left) / CGFloat(shown) }
    /// Where the day `index` (among those laid out) starts: Week's lead days are off the sides until a sideways scroll
    /// brings them in.
    private func xOf(_ index: Int) -> CGFloat { left + CGFloat(index - lead) * dayWidth + shift }
    /// The days' area, right of the hours' gutter.
    private var daysArea: NSRect { NSRect(x: left, y: 0, width: max(bounds.width - left, 0), height: bounds.height) }

    private func y(_ minutes: Int32) -> CGFloat { CGFloat(minutes) / 60 * hourHeight }

    override func layout() {
        super.layout()
        tiles = rows.filter { ($0.kind == "event" || $0.kind == "more" || $0.kind == "reminder") && $0.area == "grid" }.map { row in
            let x = xOf(Int(row.day)) + CGFloat(row.left) / 10_000 * dayWidth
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
        // Only the tiles of the days shown: a lead day's are off the grid's sides.
        setAccessibilityChildren(tiles.filter { $0.rect.intersects(daysArea) }.map { tile in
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

    /// The rectangle of the first tile whose key `matches`, for the popover to point at.
    func tileRect(where matches: (String) -> Bool) -> NSRect? {
        if needsLayout { layoutSubtreeIfNeeded() }
        return tiles.first { $0.row.kind == "event" && matches($0.row.key) }?.rect
    }

    /// The rectangle of the reminder `key`'s pill, for its popover to point at.
    func reminderRect(_ key: String) -> NSRect? {
        if needsLayout { layoutSubtreeIfNeeded() }
        return tiles.first { $0.row.kind == "reminder" && $0.row.key == key }?.rect
    }

    /// The event of the tile at `point`, the one drawn on top.
    func tileKey(at point: NSPoint) -> String? {
        guard point.x >= left else { return nil }
        return tiles.last { $0.rect.contains(point) && $0.row.kind == "event" }?.row.key
    }

    /// VoiceOver's press on a tile: the event selected and its popover open.
    fileprivate func press(_ key: String) {
        if let tile = tiles.first(where: { $0.row.key == key }), tile.row.kind == "reminder" {
            return ReminderModel.shared.open(key, from: self, at: tile.rect)
        }
        guard let tile = tiles.first(where: { $0.row.key == key }), tile.row.kind == "event" else { return }
        EventModel.shared.open(key)
        CardPopover.show(key: key, from: self, at: tile.rect)
    }

    private func isSelected(_ row: PeriodRow) -> Bool {
        guard let selected else { return false }
        return row.key == selected || CalendarModel.shared.eventKey(row.key) == CalendarModel.shared.eventKey(selected)
    }

    // MARK: The pointer: a click selects an event, a double click opens its popover; a drag moves, resizes or (⌥) copies an event, or chooses empty time for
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
        return max(0, min(lead + Int(((x - left - shift) / dayWidth).rounded(.down)), dayCount - 1))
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
        return NSRect(x: xOf(day) + 1, y: top, width: dayWidth - 2, height: bottom - top)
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
            // Return on the event selected opens its popover; on the empty time chosen, the new event's card.
            if EventModel.shared.slot == nil, EventModel.shared.paneKey != nil { return EventModel.shared.showPopover() }
            guard let slot = EventModel.shared.slot, EventModel.shared.newEventAtSlot() else { return super.keyDown(with: event) }
            if let rect = slotRect {
                NewEventPopover.show(from: self, at: rect)
            } else if slot.allDay, let day = dayOf(date: slot.start) {
                NewEventPopover.show(from: self, at: NSRect(x: xOf(day), y: visibleRect.minY, width: dayWidth, height: 4))
            }
        case 53:
            if EventModel.shared.slot != nil {
                EventModel.shared.clearSlot()
            } else if EventModel.shared.paneKey != nil {
                EventModel.shared.deselect()
            } else {
                super.keyDown(with: event)
            }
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
        NewEventPopover.show(from: self, at: NSRect(x: xOf(day), y: top, width: dayWidth, height: bottom - top))
    }

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        let point = convert(event.locationInWindow, from: nil)
        (down, now, copying) = (point, nil, event.modifierFlags.contains(.option))
        if point.x >= left, let tile = tiles.last(where: { $0.rect.contains(point) }), tile.row.kind == "reminder" {
            // A reminder's pill: its ring completes it at the click's end, a drag moves it, no edge resizes it.
            grab = .tile(tile.row, tile.rect, edge: .none)
        } else if point.x >= left, let tile = tiles.last(where: { $0.rect.contains(point) }), tile.row.kind == "event" {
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
        // Held over the sidebar, beside the grid, it goes the same way: a calendar's row takes it there.
        if case .tile(let row, _, edge: .none) = grab, row.kind == "event", let content = window?.contentView,
           !content.bounds.contains(content.convert(event.locationInWindow, from: nil))
            || now.map({ $0.x < bounds.minX - 6 || $0.x > bounds.maxX + 6 }) == true {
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
        case .tile(let row, let rect, _) where row.kind == "reminder" && !moved:
            // The ring completes it; anywhere else on the pill opens its popover.
            if ReminderTile.ringRect(in: rect).insetBy(dx: -3, dy: -3).contains(down) {
                ReminderModel.shared.ring(row.key)
            } else {
                ReminderModel.shared.open(row.key, from: self, at: rect)
            }
        case .tile(let row, let rect, let edge):
            guard moved else {
                EventModel.shared.open(row.key)
                if event.clickCount >= 2 { CardPopover.show(key: row.key, from: self, at: rect) }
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
            NSBezierPath(roundedRect: NSRect(x: xOf(day) + 1, y: top, width: dayWidth - 2, height: max(bottom - top, 4)), xRadius: 4, yRadius: 4).fill()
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
            let shape = NSBezierPath(roundedRect: NSRect(x: xOf(day) + 1, y: top, width: dayWidth - 2, height: bottom - top), xRadius: 4, yRadius: 4)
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
        let hours = rows.first { $0.kind == "hours" }
        // The hours, their lines faint and their labels with a leading zero (the core's), centred on their lines; no
        // shading outside the day's hours, as Apple's Calendar draws them (D-0081).
        let label: [NSAttributedString.Key: Any] = [.font: NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .regular), .foregroundColor: NSColor.secondaryLabelColor]
        NSColor.separatorColor.withAlphaComponent(0.6).setFill()
        for hour in 1..<24 {
            let lineY = CGFloat(hour) * hourHeight
            NSRect(x: left, y: lineY, width: bounds.width - left, height: 0.5).fill()
            if let words = hours?.labels[safe: hour - 1] {
                let text = NSAttributedString(string: words, attributes: label)
                text.draw(at: NSPoint(x: gutter - text.size().width - 8, y: lineY - text.size().height / 2))
            }
            if secondary, let words = hours?.secondary[safe: hour - 1] {
                let text = NSAttributedString(string: words, attributes: label)
                text.draw(at: NSPoint(x: gutter * 2 - text.size().width - 8, y: lineY - text.size().height / 2))
            }
        }
        // What belongs to the days is drawn inside their area: Week's lead days are off its sides.
        NSGraphicsContext.saveGraphicsState()
        daysArea.clip()
        NSColor.separatorColor.withAlphaComponent(0.35).setFill()
        for day in 0...dayCount {
            NSRect(x: xOf(day), y: 0, width: 0.5, height: bounds.height).fill()
        }
        drawBusy()
        for tile in tiles { draw(tile.row, in: tile.rect) }
        if let slotRect {
            NSColor.controlAccentColor.withAlphaComponent(0.2).setFill()
            NSBezierPath(roundedRect: slotRect, xRadius: 4, yRadius: 4).fill()
        }
        drawGhost()
        drawGrab()
        drawDropGhost()
        // Now, on today's column.
        if let today = rows.first(where: { $0.kind == "day" && $0.states.contains("today") }) {
            let parts = Calendar.current.dateComponents([.hour, .minute], from: Date())
            let nowY = y(Int32((parts.hour ?? 0) * 60 + (parts.minute ?? 0)))
            NSColor.systemRed.setFill()
            NSRect(x: xOf(Int(today.day)), y: nowY - 1, width: dayWidth, height: 2).fill()
            NSBezierPath(ovalIn: NSRect(x: xOf(Int(today.day)) - 4, y: nowY - 4, width: 8, height: 8)).fill()
        }
        NSGraphicsContext.restoreGraphicsState()
    }

    /// The busy times of the people invited, behind the events and never taking a column (DESIGN.md, "Busy Times";
    /// D-0085): each a light block across its day in its person's colour, with an edge of the colour at its start, one
    /// edge's width further in for each person, so two people busy at once show both; as GNOME's grid draws them.
    private func drawBusy() {
        for (colour, block) in busy {
            guard let day = dayOf(date: block.date) else { continue }
            let tint = calendarNSColour(colour)
            let x = xOf(day)
            let (top, bottom) = (y(Int32(block.start)), y(Int32(block.end)))
            let height = max(bottom - top, 2)
            tint.withAlphaComponent(0.16).setFill()
            NSRect(x: x + 1, y: top, width: dayWidth - 2, height: height).fill()
            tint.withAlphaComponent(0.85).setFill()
            NSRect(x: x + 1 + CGFloat(block.lane) * 3, y: top, width: 3, height: height).fill()
        }
    }

    // MARK: Week's sideways scroll (D-0081): a horizontal scroll moves the days as it goes, and lets go on a whole day.

    private enum Axis { case across, down }
    /// The way the gesture under way goes, decided by its first movement.
    private var axis: Axis?

    override func scrollWheel(with event: NSEvent) {
        let model = CalendarModel.shared
        guard model.scrollsSideways else { return super.scrollWheel(with: event) }
        let (dx, dy) = (event.scrollingDeltaX, event.scrollingDeltaY)
        // A mouse's wheel (no phases): a notch across with Shift is a day.
        if event.phase.isEmpty && event.momentumPhase.isEmpty {
            guard abs(dx) > abs(dy), dx != 0 else { return super.scrollWheel(with: event) }
            model.scrolled(byDays: dx > 0 ? -1 : 1)
            return
        }
        if event.phase.contains(.began) { axis = abs(dx) > abs(dy) ? .across : .down }
        guard axis == .across else {
            super.scrollWheel(with: event)
            if event.phase.contains(.ended) || event.phase.contains(.cancelled) || event.momentumPhase.contains(.ended) { axis = nil }
            return
        }
        // The momentum after the fingers leave is the scroll's own: it has let go already.
        if !event.momentumPhase.isEmpty {
            if event.momentumPhase.contains(.ended) { axis = nil }
            return
        }
        let most = CGFloat(CalendarModel.lead) * dayWidth
        model.shift = min(max(model.shift + dx, -most), most)
        if event.phase.contains(.ended) || event.phase.contains(.cancelled) {
            // Let go on the nearest whole day: the core lays out the seven from it.
            let days = Int((-model.shift / dayWidth).rounded())
            if days == 0 {
                model.shift = 0
            } else {
                model.shift = -CGFloat(days) * dayWidth
                model.scrolled(byDays: days)
            }
        }
    }

    private func draw(_ row: PeriodRow, in rect: NSRect) {
        if row.kind == "reminder" {
            let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            return ReminderTile.draw(row, in: rect, dark: dark, selected: ReminderModel.shared.key == row.key && ReminderPopover.isShown)
        }
        if row.kind == "more" {
            let text = NSAttributedString(string: row.title, attributes: [.font: NSFont.systemFont(ofSize: 10, weight: .semibold), .foregroundColor: NSColor.secondaryLabelColor])
            text.draw(in: rect.insetBy(dx: 3, dy: 2))
            return
        }
        // Soft's tint for the style shown: the edge (lifted in the dark) and its part in the window's ground.
        let dark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let tint = row.soft[safe: dark ? 1 : 0]
        // Vivid's fill where the core gives one (Settings, Colours): the colour whole, its text white or black.
        let vivid = row.vivid[safe: dark ? 1 : 0]
        let colour = tint.map { calendarNSColour($0.edge) } ?? calendarNSColour(row.colour)
        let past = row.states.contains("past")
        let fill = CGFloat((past ? tint?.pastFill : tint?.fill) ?? 220) / 1000
        let shape = NSBezierPath(roundedRect: rect, xRadius: 5, yRadius: 5)
        // The words in the calendar's colour, the core's ink that reads on the tint (Apple's Calendar's, D-0081).
        var ink = tint.map { calendarNSColour($0.ink.isEmpty ? $0.edge : $0.ink) } ?? NSColor.labelColor
        // Selected, filled with the colour whole as Apple's Calendar does, its words the core's white or black (D-0157).
        let solid = isSelected(row) ? tint.flatMap { $0.selected.isEmpty ? nil : $0 } : nil
        if let solid {
            calendarNSColour(solid.selected).setFill()
            shape.fill()
            ink = calendarNSColour(solid.selectedInk)
        } else if let vivid, !row.states.contains("declined"), !row.states.contains("invitation") {
            calendarNSColour(vivid.fill).setFill()
            shape.fill()
            ink = vividInk(vivid.text)
        } else if row.states.contains("declined") {
            // Outlined on the window's ground with its title struck through, never faded (fading drops the words under AA).
            ink = NSColor.labelColor
            NSColor.windowBackgroundColor.setFill()
            shape.fill()
            colour.setStroke()
            shape.lineWidth = 2
            shape.stroke()
        } else if row.states.contains("invitation") {
            // Not answered: hatched at 30% of the colour with a heavier outline, 2 points and 4 on the edge.
            ink = NSColor.labelColor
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
            // The tint's part in the core's ground (black in the dark, a deep shade as Apple's, D-0144), else the window's;
            // an ended event's always in the window's.
            (tint.flatMap { past || $0.ground.isEmpty ? nil : calendarNSColour($0.ground) } ?? NSColor.windowBackgroundColor).setFill()
            shape.fill()
            colour.withAlphaComponent(fill).setFill()
            shape.fill()
            colour.setFill()
            NSBezierPath(roundedRect: NSRect(x: rect.minX, y: rect.minY, width: 3, height: rect.height), xRadius: 1.5, yRadius: 1.5).fill()
        }
        if row.states.contains("sending") {
            // On a filled tile the dash is in its text's colour, so it shows on the colour.
            (vivid == nil ? colour : ink).setStroke()
            shape.lineWidth = 2
            shape.setLineDash([4, 3], count: 2, phase: 0)
            shape.stroke()
        }
        // Its title bold in the calendar's colour, wrapping, then its place with a pin and its time with a clock, where the
        // core says there is room; one line has the start after the title. The words are never faded: an ended event is
        // quieter by its fill alone.
        let titleFont = CalendarModel.tileTitleFont
        var titleAttributes: [NSAttributedString.Key: Any] = [.font: titleFont, .foregroundColor: ink]
        if row.states.contains("cancelled") || row.states.contains("declined") { titleAttributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        // The glyphs at the top right (the repeat's, the people's, a wait's or a refusal's) keep the title clear of them.
        let glyphs = tileGlyphs(row)
        var inner = rect.insetBy(dx: 6, dy: 2)
        inner.size.width -= CGFloat(glyphs.count) * 12
        // The lines the tile holds are the core's: none (`line` 0) is the title and its start on one line, else the title
        // wrapped over `line` lines, its place on one where `place-line` says so, and the time on one of its own
        // (`cera_wire::zoom::tile_lines`).
        let oneLine = row.line == 0
        let title = NSMutableAttributedString(string: row.title, attributes: titleAttributes)
        let lineAttributes: [NSAttributedString.Key: Any] = [.font: CalendarModel.tileLineFont, .foregroundColor: ink]
        if oneLine {
            if let start = row.startWords { title.append(NSAttributedString(string: " · \(start)", attributes: lineAttributes)) }
            title.draw(with: inner, options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
        } else {
            let titleLine = CGFloat(CalendarModel.tileFont.title) / 10
            let timeLine = CGFloat(CalendarModel.tileFont.time) / 10
            let placed = row.states.contains("place-line") && row.place != nil
            let under = timeLine * (placed ? 2 : 1)
            let room = min(CGFloat(row.line) * titleLine, inner.height - under)
            let wanted = title.boundingRect(with: NSSize(width: inner.width, height: .greatestFiniteMagnitude), options: [.usesLineFragmentOrigin]).height
            let titleHeight = min(wanted, max(room, titleLine))
            title.draw(with: NSRect(x: inner.minX, y: inner.minY, width: inner.width, height: titleHeight),
                       options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
            var lineY = inner.minY + titleHeight
            let glyphLine = { (symbol: String, words: String) in
                let box = NSRect(x: inner.minX, y: lineY, width: rect.maxX - 4 - inner.minX, height: timeLine)
                if let image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
                    .withSymbolConfiguration(.init(pointSize: 10, weight: .regular).applying(.init(paletteColors: [ink]))) {
                    image.draw(in: NSRect(x: box.minX, y: box.minY + (timeLine - 11) / 2, width: 11, height: 11))
                }
                NSAttributedString(string: words, attributes: lineAttributes)
                    .draw(with: NSRect(x: box.minX + 14, y: box.minY, width: box.width - 14, height: timeLine), options: [.usesLineFragmentOrigin, .truncatesLastVisibleLine])
                lineY += timeLine
            }
            if placed, let place = row.place { glyphLine("mappin.circle", place) }
            if let detail = row.detail, lineY + timeLine <= rect.maxY - 1 { glyphLine("clock", detail) }
        }
        // The event selected with no fill of its own to show it (a platform drawing its own): the accent's ring.
        if isSelected(row), solid == nil {
            NSColor.controlAccentColor.setStroke()
            let ring = NSBezierPath(roundedRect: rect.insetBy(dx: -2, dy: -2), xRadius: 6, yRadius: 6)
            ring.lineWidth = 2
            ring.stroke()
        }
        // Its glyphs at the top right: a change waiting to be sent or refused, a repeating event's, one with people's.
        for (at, symbol) in glyphs.enumerated() {
            guard let image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil) else { continue }
            let tinted = image.withSymbolConfiguration(.init(pointSize: 9, weight: .semibold).applying(.init(paletteColors: [ink]))) ?? image
            tinted.draw(in: NSRect(x: rect.maxX - 14 - CGFloat(at) * 12, y: rect.minY + 3, width: 10, height: 10))
        }
    }

    /// The glyphs at a tile's top right, the rightmost first: a refusal's or a wait's, a repeating event's, one with
    /// people's (Apple's Calendar's repeat and people glyphs, D-0081).
    private func tileGlyphs(_ row: PeriodRow) -> [String] {
        var glyphs: [String] = []
        if row.states.contains("refused") { glyphs.append("exclamationmark.triangle") } else if row.states.contains("waiting") { glyphs.append("clock") }
        if row.states.contains("repeats") { glyphs.append("arrow.triangle.2.circlepath") }
        if row.states.contains("invitees") { glyphs.append("person.2.fill") }
        return glyphs
    }
}

/// One tile, as a screen reader finds it: what the core says of it, and pressing it selects the event and opens its
/// popover. AppKit asks on the main thread; the element itself is not the main actor's, so its press says so.
private final class TileElement: NSAccessibilityElement {
    let key: String
    private weak var grid: TimeGridView?

    init(key: String, grid: TimeGridView) {
        self.key = key
        self.grid = grid
        super.init()
    }

    override func accessibilityPerformPress() -> Bool {
        let key = key
        let grid = grid
        MainActor.assumeIsolated { grid?.press(key) }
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
    private var bars: [PeriodRow] { calendar.rows.filter { ($0.kind == "event" || $0.kind == "more" || $0.kind == "reminder") && ($0.area == "month" || $0.area == "dot") } }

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
                // Return on the event selected opens its popover; on the empty day chosen, the new event's card.
                if EventModel.shared.slot == nil, EventModel.shared.paneKey != nil {
                    EventModel.shared.showPopover()
                    return .handled
                }
                guard EventModel.shared.newEventAtSlot() else { return .ignored }
                // Month has no time to point at: the card shows from the toolbar's New Event.
                EventModel.shared.newShown = true
                return .handled
            }
            .onKeyPress(.escape) {
                if EventModel.shared.slot != nil {
                    EventModel.shared.clearSlot()
                } else if EventModel.shared.paneKey != nil {
                    EventModel.shared.deselect()
                } else {
                    return .ignored
                }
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
        } else if bar.kind == "reminder" {
            // A reminder as an event is: a dot row (its ring for the dot) where the core lays it out as one, else a pill.
            ReminderBar(row: bar, dayWidth: dayWidth, weekHeight: weekHeight, asDotRow: bar.area == "dot")
                .frame(width: frame.width, height: frame.height).offset(x: frame.minX, y: frame.minY)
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
/// through; ringed in the accent while selected. A click selects it, a double click opens its popover.
private struct DotRow: View {
    let row: PeriodRow

    var body: some View {
        let colour = calendarColour(row.colour)
        let selected = EventModel.shared.isSelected(row.key)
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
        .overlay { if selected { SelectedRing() } }
        .contentShape(Rectangle())
        .background(CardAnchor(key: row.key))
        .modifier(EventClicks(key: row.key))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row.spoken)
        .accessibilityAddTraits(selected ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { EventModel.shared.open(row.key); CardPopover.show(key: row.key) }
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

    /// Apple's Year (D-0144): four months across and three down, filling the window, each month six weeks (the core's
    /// cells), so the months' rows line up; scrolled only where the window is too short for them.
    var body: some View {
        GeometryReader { room in
            let gap: CGFloat = 24
            let across = 4
            let width = max(150, (room.size.width - gap * CGFloat(across + 1)) / CGFloat(across))
            let height = max(190, (room.size.height - gap * 4) / 3)
            ScrollView {
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(width), spacing: gap), count: across), spacing: gap) {
                    ForEach(months, id: \.key) { month in
                        YearMonth(calendar: calendar, month: month).frame(width: width, height: height)
                    }
                }
                .padding(gap)
            }
        }
    }
}

/// One month of Year: its name in red as Apple's, the weekdays' letters, a week-number column where the person shows
/// week numbers (the core's `secondary`), and six weeks of days.
private struct YearMonth: View {
    let calendar: CalendarModel
    let month: PeriodRow

    var body: some View {
        GeometryReader { room in
            let numbered = !month.secondary.isEmpty
            let head: CGFloat = min(34, room.size.height * 0.16)
            let line = (room.size.height - head) / 7
            let size = min(max(line * 0.45, 10), 16)
            let column = room.size.width / CGFloat(numbered ? 8 : 7)
            VStack(alignment: .leading, spacing: 0) {
                Button { if let date = month.date { calendar.show(day: date, in: .month) } } label: {
                    Text(month.title).font(.system(size: size + 4)).foregroundStyle(Color.red)
                }
                .buttonStyle(.plain)
                .frame(height: head, alignment: .topLeading)
                .padding(.leading, numbered ? column : 0)
                Grid(horizontalSpacing: 0, verticalSpacing: 0) {
                    GridRow {
                        if numbered { Color.clear.frame(width: column, height: line) }
                        ForEach(Array(month.labels.enumerated()), id: \.offset) { _, label in
                            Text(label).font(.system(size: size * 0.8, weight: .medium)).foregroundStyle(.secondary)
                                .frame(width: column, height: line)
                                .accessibilityHidden(true)
                        }
                    }
                    ForEach(0..<6, id: \.self) { week in
                        GridRow {
                            if numbered {
                                Text(week < month.secondary.count ? month.secondary[week] : "")
                                    .font(.system(size: size * 0.75).monospacedDigit()).foregroundStyle(.tertiary)
                                    .frame(width: column, height: line)
                                    .accessibilityHidden(true)
                            }
                            ForEach(0..<7, id: \.self) { day in
                                let at = week * 7 + day
                                if at < month.cells.count {
                                    YearDay(calendar: calendar, cell: month.cells[at], size: size, round: min(column, line) * 0.9)
                                        .frame(width: column, height: line)
                                } else {
                                    Color.clear.frame(width: column, height: line)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

/// A day of Year: today in a red circle, as Apple's; the days with events shaded by how many (Cera's own, kept by the
/// maintainer); the weekend's numbers dimmer and the months around dimmer still, as Apple's.
private struct YearDay: View {
    let calendar: CalendarModel
    let cell: DayCell
    let size: CGFloat
    let round: CGFloat

    var body: some View {
        let today = cell.states.contains("today")
        let around = cell.states.contains("other-month")
        let ink: AnyShapeStyle = today ? AnyShapeStyle(Color.white)
            : around ? AnyShapeStyle(.quaternary)
            : cell.states.contains("weekend") ? AnyShapeStyle(.secondary) : AnyShapeStyle(.primary)
        Button { calendar.show(day: cell.date, in: .day) } label: {
            Text(cell.number).font(.system(size: size, weight: .medium).monospacedDigit())
                .foregroundStyle(ink)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background {
                    Circle().fill(today ? Color.red : Color.accentColor.opacity(Double(cell.heat) * 0.2)).frame(width: round, height: round)
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(cell.spoken)
        .accessibilityHidden(around)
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
        CardPopover.close()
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
    private func drawDropGhost() {
        guard let ghost = CeraDrag.shared.ghost, !ghost.allDay, let day = dayOf(date: String(ghost.start.prefix(10))),
              let from = minutesOf(ghost.start), let to = minutesOf(ghost.end) else { return }
        let top = y(Int32(from)), bottom = max(y(Int32(to)), top + 8)
        let rect = NSRect(x: xOf(day) + 1, y: top, width: dayWidth - 2, height: bottom - top)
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
