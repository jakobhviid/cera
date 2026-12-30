// The Mail list's own check (docs/design/mac-process-model.md, 3, "The lists are the risk"): 5,000 rows shaped as the
// Mail list's, taking changes by key as the core's view sends them, scrolled and walked with the arrow key at the
// display's rate, in SwiftUI's `List` and in an `NSTableView`, the model the same for both. Each phase counts the
// frames the display asked for and those the main thread missed, and the time each change took on the main thread
// with its layout. Run by mac/list-check.sh on a test VM; its lines are what the design's note quotes.
//
//   ListCheck --list swiftui|table [--rows 5000] [--out FILE]
import AppKit
import Observation
import QuartzCore
import SwiftUI

struct Row: Identifiable, Equatable {
    let id: String
    var sender: String
    var date: String
    var subject: String
    var preview: String
    var unread: Bool
    var starred: Bool
    var chips: [String]
}

func made(_ n: Int, _ salt: Int = 0) -> Row {
    let names = ["Anna Berg", "Jonas Holm", "Proton", "Mette Lund", "GitHub", "Kasper Nielsen", "Sofie Dahl"]
    let words = ["quarterly", "invoice", "meeting", "travel", "the draft", "photos", "your order", "release notes"]
    return Row(
        id: "m\(n)", sender: names[(n + salt) % names.count], date: "\(1 + n % 28) Dec",
        subject: "About \(words[n % words.count]) \(n) \(salt)",
        preview: "Here is what we said about \(words[(n + 3) % words.count]) and what comes next, as promised, "
            + "with the numbers attached for the \(n)th time.",
        unread: (n + salt) % 3 == 0, starred: n % 11 == 0, chips: n % 4 == 0 ? ["Work", "Travel"] : [])
}

@MainActor
@Observable
final class Model {
    var rows: [Row]
    var selection: Set<String> = []
    private var next: Int

    init(count: Int) {
        rows = (0..<count).map { made($0) }
        next = count
    }

    /// One change as the core's view sends it: a row in at the top, one gone, three changed (read, starred).
    func change(_ step: Int) -> (removed: [String], set: [Row], order: Bool) {
        let fresh = made(next, step)
        next += 1
        var set = [fresh]
        rows.insert(fresh, at: 0)
        let gone = rows.remove(at: (step * 97) % rows.count + 1 < rows.count ? (step * 97) % rows.count + 1 : 1)
        for offset in [3, 40, 400] {
            let at = (step * 13 + offset) % rows.count
            rows[at].unread.toggle()
            rows[at].starred = !rows[at].starred
            set.append(rows[at])
        }
        return ([gone.id], set, true)
    }
}

// MARK: The SwiftUI list

struct RowView: View {
    let row: Row
    var body: some View {
        HStack(alignment: .top, spacing: 6) {
            Circle().fill(row.unread ? Color.accentColor : .clear).frame(width: 8, height: 8).padding(.top, 5)
            VStack(alignment: .leading, spacing: 2) {
                HStack {
                    Text(row.sender).fontWeight(row.unread ? .semibold : .regular).lineLimit(1)
                    Spacer()
                    if row.starred { Image(systemName: "star.fill").foregroundStyle(.orange) }
                    Text(row.date).foregroundStyle(.secondary).font(.callout)
                }
                Text(row.subject).lineLimit(1)
                Text(row.preview).foregroundStyle(.secondary).lineLimit(2).font(.callout)
                if !row.chips.isEmpty {
                    HStack(spacing: 4) {
                        ForEach(row.chips, id: \.self) { chip in
                            Text(chip).font(.caption).padding(.horizontal, 6).padding(.vertical, 1)
                                .background(Capsule().fill(Color.blue.opacity(0.2)))
                        }
                    }
                }
            }
        }
        .padding(.vertical, 3)
    }
}

struct SwiftUIList: View {
    @Bindable var model: Model
    var body: some View {
        List(model.rows, selection: $model.selection) { row in RowView(row: row).tag(row.id) }
    }
}

// MARK: The table

final class TableRowView: NSTableCellView {
    let sender = NSTextField(labelWithString: "")
    let date = NSTextField(labelWithString: "")
    let subject = NSTextField(labelWithString: "")
    let preview = NSTextField(wrappingLabelWithString: "")
    let dot = NSView()

    override init(frame: NSRect) {
        super.init(frame: frame)
        preview.maximumNumberOfLines = 2
        preview.textColor = .secondaryLabelColor
        date.textColor = .secondaryLabelColor
        dot.wantsLayer = true
        dot.layer?.cornerRadius = 4
        for view in [sender, date, subject, preview, dot] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        sender.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        preview.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        NSLayoutConstraint.activate([
            dot.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 4),
            dot.topAnchor.constraint(equalTo: topAnchor, constant: 8),
            dot.widthAnchor.constraint(equalToConstant: 8), dot.heightAnchor.constraint(equalToConstant: 8),
            sender.leadingAnchor.constraint(equalTo: dot.trailingAnchor, constant: 6),
            sender.topAnchor.constraint(equalTo: topAnchor, constant: 3),
            date.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -4),
            date.firstBaselineAnchor.constraint(equalTo: sender.firstBaselineAnchor),
            sender.trailingAnchor.constraint(lessThanOrEqualTo: date.leadingAnchor, constant: -6),
            subject.leadingAnchor.constraint(equalTo: sender.leadingAnchor),
            subject.trailingAnchor.constraint(equalTo: date.trailingAnchor),
            subject.topAnchor.constraint(equalTo: sender.bottomAnchor, constant: 2),
            preview.leadingAnchor.constraint(equalTo: sender.leadingAnchor),
            preview.trailingAnchor.constraint(equalTo: date.trailingAnchor),
            preview.topAnchor.constraint(equalTo: subject.bottomAnchor, constant: 2),
        ])
    }

    required init?(coder: NSCoder) { nil }

    func show(_ row: Row) {
        sender.stringValue = row.sender
        sender.font = .systemFont(ofSize: NSFont.systemFontSize, weight: row.unread ? .semibold : .regular)
        date.stringValue = row.date
        subject.stringValue = row.subject
        preview.stringValue = row.preview
        dot.layer?.backgroundColor = row.unread ? NSColor.controlAccentColor.cgColor : NSColor.clear.cgColor
    }
}

final class TableController: NSObject, NSTableViewDataSource, NSTableViewDelegate {
    let model: Model
    let table = NSTableView()
    let scroll = NSScrollView()
    private var shown: [String] = []

    init(model: Model) {
        self.model = model
        super.init()
        let column = NSTableColumn(identifier: .init("row"))
        column.resizingMask = .autoresizingMask
        table.addTableColumn(column)
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.headerView = nil
        table.style = .inset
        table.rowHeight = 72
        table.allowsMultipleSelection = true
        table.dataSource = self
        table.delegate = self
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        shown = MainActor.assumeIsolated { model.rows.map(\.id) }
        table.reloadData()
    }

    func numberOfRows(in tableView: NSTableView) -> Int { shown.count }

    func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let cell = tableView.makeView(withIdentifier: .init("cell"), owner: nil) as? TableRowView
            ?? { let made = TableRowView(); made.identifier = .init("cell"); return made }()
        MainActor.assumeIsolated { cell.show(model.rows[row]) }
        return cell
    }

    /// A change by key, as `views::apply` gives it, made into the table's own inserts, removals and reloads.
    @MainActor
    func apply(removed: [String], set: [Row]) {
        let now = model.rows.map(\.id)
        let gone = IndexSet(removed.compactMap { shown.firstIndex(of: $0) })
        // The data source says each step's rows before the table is told of it, as NSTableView checks at once.
        let kept = shown.enumerated().filter { !gone.contains($0.offset) }.map(\.element)
        let keptSet = Set(kept)
        let inserted = IndexSet(now.enumerated().filter { !keptSet.contains($0.element) }.map(\.offset))
        table.beginUpdates()
        shown = kept
        table.removeRows(at: gone, withAnimation: [])
        shown = now
        table.insertRows(at: inserted, withAnimation: [])
        table.endUpdates()
        let changed = IndexSet(set.compactMap { row in inserted.contains(now.firstIndex(of: row.id) ?? -1) ? nil : now.firstIndex(of: row.id) })
        table.reloadData(forRowIndexes: changed, columnIndexes: [0])
    }
}

struct TableList: NSViewRepresentable {
    let controller: TableController
    func makeNSView(context: Context) -> NSScrollView { controller.scroll }
    func updateNSView(_ view: NSScrollView, context: Context) {}
}

// MARK: Measuring

@MainActor
final class Frames: NSObject {
    private var link: CADisplayLink?
    private var last: CFTimeInterval = 0
    private(set) var frames = 0
    private(set) var missed = 0
    private(set) var worst: CFTimeInterval = 0
    private var expected: CFTimeInterval = 1.0 / 60
    var onFrame: (() -> Void)?

    func start(on view: NSView) {
        link = view.displayLink(target: self, selector: #selector(tick(_:)))
        link?.add(to: .main, forMode: .common)
    }

    func reset() {
        frames = 0
        missed = 0
        worst = 0
        last = 0
    }

    var rate: Double { 1 / expected }

    @objc private func tick(_ link: CADisplayLink) {
        let now = link.timestamp
        expected = max(link.duration, 1.0 / 240)
        if last > 0 {
            let gap = now - last
            frames += 1
            // A gap past one and a half frames: the main thread missed at least one.
            if gap > expected * 1.5 { missed += Int((gap / expected).rounded()) - 1 }
            worst = max(worst, gap)
        }
        last = now
        onFrame?()
    }
}

func scrollView(in view: NSView) -> NSScrollView? {
    if let found = view as? NSScrollView, found.documentView is NSTableView || found.documentView != nil,
       found.frame.height > 100 { return found }
    for sub in view.subviews { if let found = scrollView(in: sub) { return found } }
    return nil
}

func tableView(in view: NSView) -> NSTableView? {
    if let found = view as? NSTableView { return found }
    for sub in view.subviews { if let found = tableView(in: sub) { return found } }
    return nil
}

@MainActor
final class Check {
    let kind: String
    let model: Model
    let window: NSWindow
    let frames = Frames()
    var controller: TableController?
    var lines: [String] = []
    let out: String
    var applyTimes: [Double] = []

    init(kind: String, count: Int, out: String) {
        self.kind = kind
        self.out = out
        model = Model(count: count)
        window = NSWindow(contentRect: NSRect(x: 80, y: 80, width: 520, height: 900),
                          styleMask: [.titled, .resizable, .closable], backing: .buffered, defer: false)
        window.title = "List check: \(kind)"
        let started = CACurrentMediaTime()
        if kind == "table" {
            let controller = TableController(model: model)
            self.controller = controller
            window.contentView = controller.scroll
            controller.table.sizeLastColumnToFit()
        } else {
            window.contentView = NSHostingView(rootView: SwiftUIList(model: model))
        }
        window.makeKeyAndOrderFront(nil)
        NSApp.activate()
        window.displayIfNeeded()
        CATransaction.flush()
        say("first-frame-ms", (CACurrentMediaTime() - started) * 1000)
        frames.start(on: window.contentView!)
    }

    func say(_ what: String, _ value: Double) {
        let line = "\(kind) \(what) \(String(format: "%.2f", value))"
        print(line)
        fflush(stdout)
        lines.append(line)
    }

    func phase(_ name: String) {
        say("\(name)-frames", Double(frames.frames))
        say("\(name)-missed", Double(frames.missed))
        say("\(name)-missed-pct", frames.frames > 0 ? 100 * Double(frames.missed) / Double(frames.frames + frames.missed) : 0)
        say("\(name)-worst-ms", frames.worst * 1000)
        frames.reset()
    }

    /// One change applied and laid out, timed on the main thread.
    func change(_ step: Int) {
        let started = CACurrentMediaTime()
        let made = model.change(step)
        controller?.apply(removed: made.removed, set: made.set)
        window.contentView?.layoutSubtreeIfNeeded()
        window.displayIfNeeded()
        applyTimes.append((CACurrentMediaTime() - started) * 1000)
    }

    func report(_ name: String) {
        let sorted = applyTimes.sorted()
        if !sorted.isEmpty {
            say("\(name)-change-median-ms", sorted[sorted.count / 2])
            say("\(name)-change-p95-ms", sorted[min(sorted.count - 1, sorted.count * 95 / 100)])
            say("\(name)-change-max-ms", sorted.last!)
        }
        applyTimes = []
    }

    func run() async {
        try? await Task.sleep(for: .seconds(2))
        frames.reset()
        say("display-hz", frames.rate)
        if let table = window.contentView.flatMap(tableView(in:)) { say("table-rows", Double(table.numberOfRows)) }
        guard let content = window.contentView, let scroll = scrollView(in: content) else {
            print("\(kind) no scroll view found")
            NSApp.terminate(nil)
            return
        }
        // Idle: nothing moving.
        try? await Task.sleep(for: .seconds(2))
        phase("idle")
        // Scrolling: down 40 points a frame, as a trackpad's flick, for 6 seconds.
        var down = true
        frames.onFrame = {
            let clip = scroll.contentView
            let top = (scroll.documentView?.frame.height ?? 0) - clip.bounds.height
            var y = clip.bounds.origin.y + (down ? 40 : -40)
            if y > top { y = top; down = false }
            if y < 0 { y = 0; down = true }
            clip.setBoundsOrigin(NSPoint(x: 0, y: y))
            scroll.reflectScrolledClipView(clip)
        }
        try? await Task.sleep(for: .seconds(6))
        phase("scroll")
        // Scrolling with changes arriving: ten a second, each a row in, one gone and three changed.
        var step = 0
        let changes = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { _ in
            MainActor.assumeIsolated {
                step += 1
                self.change(step)
            }
        }
        try? await Task.sleep(for: .seconds(6))
        changes.invalidate()
        frames.onFrame = nil
        phase("scroll-changing")
        report("scroll-changing")
        // A burst: two hundred changes at once, as a page arriving.
        let started = CACurrentMediaTime()
        for _ in 0..<200 {
            step += 1
            let made = model.change(step)
            controller?.apply(removed: made.removed, set: made.set)
        }
        window.contentView?.layoutSubtreeIfNeeded()
        window.displayIfNeeded()
        say("burst-200-ms", (CACurrentMediaTime() - started) * 1000)
        // Walking down with the arrow key held, a key a frame, from the top, changes still arriving.
        scroll.contentView.setBoundsOrigin(.zero)
        scroll.reflectScrolledClipView(scroll.contentView)
        if let table = tableView(in: content) {
            window.makeFirstResponder(table)
            table.selectRowIndexes([0], byExtendingSelection: false)
        }
        try? await Task.sleep(for: .seconds(1))
        frames.reset()
        let walking = Timer.scheduledTimer(withTimeInterval: 0.1, repeats: true) { _ in
            MainActor.assumeIsolated {
                step += 1
                self.change(step)
            }
        }
        frames.onFrame = { [window] in
            guard let event = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: [.function, .numericPad], timestamp: ProcessInfo.processInfo.systemUptime,
                windowNumber: window.windowNumber, context: nil, characters: String(UnicodeScalar(NSDownArrowFunctionKey)!),
                charactersIgnoringModifiers: String(UnicodeScalar(NSDownArrowFunctionKey)!), isARepeat: true, keyCode: 125)
            else { return }
            window.sendEvent(event)
        }
        try? await Task.sleep(for: .seconds(5))
        walking.invalidate()
        frames.onFrame = nil
        let selected = tableView(in: content)?.selectedRow ?? -1
        phase("walk-changing")
        report("walk-changing")
        say("walk-reached-row", Double(selected))
        say("model-selection-count", Double(model.selection.count))
        try? lines.joined(separator: "\n").appending("\n").write(toFile: out, atomically: true, encoding: .utf8)
        NSApp.terminate(nil)
    }
}

@main
@MainActor
struct ListCheck {
    static func main() {
        let arguments = CommandLine.arguments
        func value(_ name: String) -> String? {
            arguments.firstIndex(of: name).flatMap { arguments.indices.contains($0 + 1) ? arguments[$0 + 1] : nil }
        }
        let kind = value("--list") ?? "swiftui"
        let count = Int(value("--rows") ?? "") ?? 5000
        let out = value("--out") ?? "/tmp/list-check-\(kind).txt"
        let app = NSApplication.shared
        app.setActivationPolicy(.regular)
        let check = Check(kind: kind, count: count, out: out)
        Task { await check.run() }
        app.run()
    }
}
