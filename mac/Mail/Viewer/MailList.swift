// The Mail list (docs/design/mac.md, 3.1), an NSTableView, since SwiftUI's List missed frames taking changes over
// 5,000 rows (docs/design/mac-process-model.md, 3; mac/Checks/ListCheck.swift). Its rows are the core's
// (View::Mailbox): the head is the window's title, the notes and messages are rows, a change is applied by the rows'
// keys, and the selection is kept by key as rows move. Swipes, hover buttons and the context menu do the core's
// commands on the rows by their keys; which apply and their words are the core's.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import SwiftUI

struct MailList: NSViewRepresentable {
    let mail: MailModel

    func makeCoordinator() -> Coordinator { Coordinator(mail: mail) }

    func makeNSView(context: Context) -> NSScrollView {
        let table = ListTable()
        table.addTableColumn(NSTableColumn(identifier: .init("row")))
        table.headerView = nil
        table.style = .inset
        table.allowsMultipleSelection = true
        table.allowsEmptySelection = true
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.dataSource = context.coordinator
        table.delegate = context.coordinator
        table.coordinator = context.coordinator
        // A double click, or Return on the row selected, opens it in a window of its own (Mail's), a draft in its
        // composer.
        table.target = context.coordinator
        table.doubleAction = #selector(Coordinator.opened(_:))
        table.setAccessibilityLabel("Messages")
        // Rows drag out as copies: Cera's items to a composer, an `.eml` each to another app (docs/design/drag-and-drop.md,
        // section 8); the list is no target, Proton sorting it.
        table.setDraggingSourceOperationMask(.copy, forLocal: false)
        table.setDraggingSourceOperationMask([.copy, .move], forLocal: true)
        let menu = NSMenu()
        // Each item's own state, the core's, not AppKit's guess from its target.
        menu.autoenablesItems = false
        menu.delegate = context.coordinator
        table.menu = menu
        let scroll = NSScrollView()
        scroll.documentView = table
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        context.coordinator.table = table
        return scroll
    }

    func updateNSView(_ scroll: NSScrollView, context: Context) {
        context.coordinator.use(mail.head?.metrics)
        context.coordinator.apply(mail.rows.filter(\.listed))
        if let (key, select) = mail.follow {
            mail.follow = nil
            context.coordinator.follow(key, select: select)
        }
        _ = mail.selection
    }

    @MainActor
    final class Coordinator: NSObject, NSTableViewDataSource, NSTableViewDelegate, NSMenuDelegate {
        let mail: MailModel
        weak var table: NSTableView?
        private(set) var shown: [MailRow] = []
        /// Set while the table is changed by the core's rows, so its selection change is not the person's.
        private var applying = false
        /// The measures of a row at the person's List Density, the core's (the head's), until the head says.
        private(set) var metrics = ListMetrics(row: 72, rowWithChips: 96, picture: 40, padding: 14, gap: 4, inset: 12, line: 20, mark: 12, preview: 0)

        init(mail: MailModel) {
            self.mail = mail
            super.init()
            // A sender's picture came: its row drawn again.
            mail.senders.arrived = { [weak self] keys in
                guard let self, let table = self.table else { return }
                let rows = IndexSet(self.shown.indices.filter { keys.contains(self.shown[$0].key) })
                if !rows.isEmpty { table.reloadData(forRowIndexes: rows, columnIndexes: IndexSet(integer: 0)) }
            }
        }

        /// The head's measures taken: every row drawn again when the density changed.
        func use(_ now: ListMetrics?) {
            guard let now, now != metrics, let table else { return }
            metrics = now
            table.reloadData()
        }

        // MARK: The core's rows

        /// The rows now: those gone removed and those new inserted where the rest keep their order, the changed
        /// reloaded, the selection kept by key; otherwise (rows reordered) all reloaded.
        func apply(_ now: [MailRow]) {
            guard let table, now != shown else { return }
            applying = true
            defer { applying = false }
            let old = shown.map(\.key)
            let new = now.map(\.key)
            let newSet = Set(new)
            let oldSet = Set(old)
            let removed = IndexSet(old.indices.filter { !newSet.contains(old[$0]) })
            let inserted = IndexSet(new.indices.filter { !oldSet.contains(new[$0]) })
            let keptOld = old.filter(newSet.contains)
            let keptNew = new.filter(oldSet.contains)
            if keptOld == keptNew, !shown.isEmpty {
                let before = Dictionary(shown.map { ($0.key, $0) }, uniquingKeysWith: { first, _ in first })
                // Rows come and go with a fade, none while Reduce Motion is on.
                let fade: NSTableView.AnimationOptions = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? [] : .effectFade
                table.beginUpdates()
                shown = shown.filter { newSet.contains($0.key) }
                table.removeRows(at: removed, withAnimation: fade)
                shown = now
                table.insertRows(at: inserted, withAnimation: fade)
                table.endUpdates()
                let changed = IndexSet(now.indices.filter { at in
                    guard let was = before[now[at].key] else { return false }
                    return was != now[at]
                })
                if !changed.isEmpty {
                    table.reloadData(forRowIndexes: changed, columnIndexes: IndexSet(integer: 0))
                    table.noteHeightOfRows(withIndexesChanged: changed)
                }
            } else {
                shown = now
                table.reloadData()
            }
            keepSelection()
        }

        /// The model's selection drawn: the rows selected by key, wherever they are now.
        private func keepSelection() {
            guard let table else { return }
            let selected = Set(mail.selected)
            let indexes = IndexSet(shown.indices.filter { selected.contains(shown[$0].key) })
            if indexes != table.selectedRowIndexes { table.selectRowIndexes(indexes, byExtendingSelection: false) }
        }

        /// The row the core said to go to after rows left: selected, or given the focus with nothing selected.
        func follow(_ key: String, select: Bool) {
            guard let table, let at = shown.firstIndex(where: { $0.key == key }) else { return }
            table.scrollRowToVisible(at)
            if select {
                table.selectRowIndexes(IndexSet(integer: at), byExtendingSelection: false)
            } else {
                table.deselectAll(nil)
            }
            table.window?.makeFirstResponder(table)
        }

        // MARK: The table

        func numberOfRows(in tableView: NSTableView) -> Int { shown.count }

        func tableView(_ tableView: NSTableView, heightOfRow row: Int) -> CGFloat {
            guard shown.indices.contains(row) else { return 24 }
            switch shown[row] {
            case .message(let line): return CGFloat(line.chips.isEmpty ? metrics.row : metrics.rowWithChips)
            case .note: return 44
            }
        }

        /// A row's start of a drag, as the core says it gives (`cera_core::remote::drag`): Cera's item for the row and an
        /// `.eml` promised for each of its messages (a conversation: every message, in the core's order), written only
        /// when an app asks; an expiring message or a draft carries Cera's items alone. A plain press on a row begins the
        /// drag in `ListTable` with every promise as an item of its own (AppKit takes one writer a row, and a promise put
        /// on the pasteboard after the drag began is one Finder never asks for); a press with a modifier (⌘, ⇧) begins
        /// the table's own drag, which asks this for each row it drags, and `ListTable` gives that session the same items
        /// as a plain press's, for the rows named here (W21P5). A note does not drag.
        func tableView(_ tableView: NSTableView, pasteboardWriterForRow row: Int) -> NSPasteboardWriting? {
            guard row < shown.count, case .message = shown[row] else { return nil }
            // A new drag's rows come one after another; the writers of the drag before are let go.
            let now = Date.timeIntervalSinceReferenceDate
            if now - lastWriter > 1 {
                CeraDrag.shared.writing = []
                writerRows = []
            }
            lastWriter = now
            writerRows.append(row)
            guard let out = CeraDrag.out(.messages, keys: [shown[row].key]) else { return nil }
            let writers = CeraDrag.writers(out)
            // Kept until the next drag or the quit: an app the files were dropped on may ask for them after the drag ends.
            CeraDrag.shared.writing += writers
            return writers.first
        }

        private var lastWriter: TimeInterval = 0
        /// The rows the table's own drag asked writers for, in its order: the rows that drag carries.
        private(set) var writerRows: [Int] = []

        /// Whether `row` is a message, which a press may drag.
        func draggable(_ row: Int) -> Bool {
            guard shown.indices.contains(row), case .message = shown[row] else { return false }
            return true
        }

        /// The items of a drag of `rows`: for each a picture of the row with its first file, and a further item with no
        /// picture, at the row's place, for each other file (a conversation: one `.eml` a message, named by the core).
        func dragItems(rows: IndexSet, in table: NSTableView) -> [NSDraggingItem] {
            CeraDrag.shared.writing = []
            var items: [NSDraggingItem] = []
            for row in rows where draggable(row) {
                guard let out = CeraDrag.out(.messages, keys: [shown[row].key]) else { continue }
                let writers = CeraDrag.writers(out)
                CeraDrag.shared.writing += writers
                let rect = table.rect(ofRow: row)
                let picture = table.bitmapImageRepForCachingDisplay(in: rect).map { rep -> NSImage in
                    table.cacheDisplay(in: rect, to: rep)
                    let image = NSImage(size: rect.size)
                    image.addRepresentation(rep)
                    return image
                }
                for (index, writer) in writers.enumerated() {
                    let item = NSDraggingItem(pasteboardWriter: writer)
                    item.setDraggingFrame(rect, contents: index == 0 ? picture : nil)
                    if index > 0 { item.imageComponentsProvider = { [] } }
                    items.append(item)
                }
            }
            return items
        }

        func tableView(_ tableView: NSTableView, shouldSelectRow row: Int) -> Bool {
            guard shown.indices.contains(row), case .message = shown[row] else { return false }
            return true
        }

        func tableView(_ tableView: NSTableView, rowViewForRow row: Int) -> NSTableRowView? {
            let view = tableView.makeView(withIdentifier: HoverRow.identifier, owner: nil) as? HoverRow ?? HoverRow()
            view.identifier = HoverRow.identifier
            return view
        }

        func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
            guard shown.indices.contains(row) else { return nil }
            switch shown[row] {
            case .message(let line):
                let cell = tableView.makeView(withIdentifier: MessageCell.identifier, owner: nil) as? MessageCell
                    ?? MessageCell()
                cell.show(line, metrics: metrics, picture: mail.senders.shown[line.key]) { [weak self] command in
                    self?.mail.run(command, on: [line.key])
                }
                mail.senders.want([line.key])
                return cell
            case .note(let note):
                let cell = tableView.makeView(withIdentifier: NoteCell.identifier, owner: nil) as? NoteCell ?? NoteCell()
                cell.show(note)
                return cell
            }
        }

        func tableView(_ tableView: NSTableView, didAdd rowView: NSTableRowView, forRow row: Int) {
            // Near the list's end: the core's next page, where it has one.
            if row >= shown.count - 5 { mail.more() }
        }

        func tableViewSelectionDidChange(_ notification: Notification) {
            guard !applying, let table else { return }
            let keys = table.selectedRowIndexes.compactMap { shown.indices.contains($0) ? shown[$0] : nil }
                .compactMap { row -> String? in if case .message = row { row.key } else { nil } }
            mail.select(keys)
        }

        /// A swipe: the row's own act on each edge, as the core says it (Mark as Read or Unread leading; Archive, or
        /// Move to Trash in Archive, trailing).
        func tableView(_ tableView: NSTableView, rowActionsForRow row: Int, edge: NSTableView.RowActionEdge)
            -> [NSTableViewRowAction] {
            guard shown.indices.contains(row), case .message(let line) = shown[row],
                  let act = edge == .leading ? line.leading : line.trailing else { return [] }
            let style: NSTableViewRowAction.Style = act.command == "trash" ? .destructive : .regular
            let action = NSTableViewRowAction(style: style, title: act.title) { [weak self] _, _ in
                tableView.rowActionsVisible = false
                self?.mail.run(act.command, on: [line.key])
            }
            if edge == .leading { action.backgroundColor = .controlAccentColor }
            return [action]
        }

        // MARK: The context menu

        /// The rows' menu, the core's for the selection: a row clicked outside the selection is selected first, and
        /// the menu waits a moment for the core to say what it can have done.
        func menuNeedsUpdate(_ menu: NSMenu) {
            menu.removeAllItems()
            guard let table, shown.indices.contains(table.clickedRow), case .message(let line) = shown[table.clickedRow]
            else { return }
            if !mail.selected.contains(line.key) {
                let said = mail.said
                table.selectRowIndexes(IndexSet(integer: table.clickedRow), byExtendingSelection: false)
                let until = Date().addingTimeInterval(0.3)
                while mail.said == said, Date() < until {
                    RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
                }
            }
            // A context menu leaves out what does not apply, never dims it (HIG, Context menus), and shows no keys; the
            // menu bar dims the same items.
            for item in mail.selection?.menu ?? [] {
                if item.separator {
                    if let last = menu.items.last, !last.isSeparatorItem { menu.addItem(.separator()) }
                    continue
                }
                // Reply, Reply All, Forward and Forward as Attachment are the composers', served where one row is chosen.
                guard item.served || Composers.shared.stands(item)?.enabled == true else { continue }
                let entry = NSMenuItem(title: item.title, action: #selector(chosen(_:)), keyEquivalent: "")
                entry.target = self
                entry.representedObject = item.command
                menu.addItem(entry)
            }
            if let last = menu.items.last, last.isSeparatorItem { menu.removeItem(last) }
        }

        /// A double click: the row in a window of its own (Open in New Window).
        @objc func opened(_ sender: Any?) {
            guard let table else { return }
            let at = table.clickedRow >= 0 ? table.clickedRow : table.selectedRow
            guard shown.indices.contains(at), case .message(let line) = shown[at] else { return }
            mail.run("open-in-window", on: [line.key])
        }

        /// Return on the one row selected: the same as a double click on it. False where no one row is selected, and
        /// the key is left to the table.
        func openSelected() -> Bool {
            guard let table, table.selectedRowIndexes.count == 1, shown.indices.contains(table.selectedRow),
                  case .message(let line) = shown[table.selectedRow] else { return false }
            mail.run("open-in-window", on: [line.key])
            return true
        }

        @objc private func chosen(_ sender: NSMenuItem) {
            guard let command = sender.representedObject as? String else { return }
            if Composers.shared.choose(command) { return }
            mail.run(command, on: mail.selected)
        }
    }
}

private extension MailRow {
    var key: String {
        switch self {
        case .message(let line): line.key
        case .note(let note): note.key
        }
    }

    /// Whether the row is one of the list's: the head is the window's title, and an empty, held or loading list is
    /// drawn over the table as the shared states, not as rows.
    var listed: Bool {
        if case .note(let note) = self { note.kind != "head" && !MailModel.wholeList.contains(note.kind) } else { true }
    }
}

private final class ListTable: NSTableView, NSMenuItemValidation {
    weak var coordinator: MailList.Coordinator?

    /// A plain press on a message row: the row is chosen as the table does, and a move of 4 points drags it out (or
    /// every chosen row, when it is one of several) as a session of our own, each file of each row an item of its own,
    /// which the table's own drag cannot give (AppKit takes one writer a row). A press without a move is the click it
    /// was, and any other press is the table's.
    override func mouseDown(with event: NSEvent) {
        let start = convert(event.locationInWindow, from: nil)
        let row = self.row(at: start)
        let plain = event.modifierFlags.intersection([.command, .shift, .control, .option]).isEmpty
        guard plain, event.clickCount == 1, let coordinator, coordinator.draggable(row), let window else {
            super.mouseDown(with: event)
            return
        }
        window.makeFirstResponder(self)
        let rows = selectedRowIndexes.contains(row) ? selectedRowIndexes : IndexSet(integer: row)
        if !selectedRowIndexes.contains(row) { selectRowIndexes(rows, byExtendingSelection: false) }
        while let next = window.nextEvent(matching: [.leftMouseDragged, .leftMouseUp]) {
            if next.type == .leftMouseUp {
                if selectedRowIndexes.count > 1 { selectRowIndexes(IndexSet(integer: row), byExtendingSelection: false) }
                return
            }
            let now = convert(next.locationInWindow, from: nil)
            guard hypot(now.x - start.x, now.y - start.y) > 4 else { continue }
            let items = coordinator.dragItems(rows: rows, in: self)
            if !items.isEmpty {
                ownItems = true
                _ = beginDraggingSession(with: items, event: next, source: self)
                ownItems = false
            }
            return
        }
    }

    /// The table's own drag (a press with ⌘ or ⇧ held, which `mouseDown` leaves to the table): the rows it carries, each
    /// with every file of its messages as an item of its own, as a plain press's drag has them, in place of the one
    /// writer a row AppKit asked for (W21P5). A session of ours is passed on as it is.
    override func beginDraggingSession(with items: [NSDraggingItem], event: NSEvent, source: any NSDraggingSource) -> NSDraggingSession {
        guard !ownItems, let coordinator, !coordinator.writerRows.isEmpty else {
            return super.beginDraggingSession(with: items, event: event, source: source)
        }
        let own = coordinator.dragItems(rows: IndexSet(coordinator.writerRows), in: self)
        guard !own.isEmpty else { return super.beginDraggingSession(with: items, event: event, source: source) }
        ownItems = true
        defer { ownItems = false }
        return super.beginDraggingSession(with: own, event: event, source: source)
    }

    /// Set while a session of our own items begins, so it is not replaced again.
    private var ownItems = false

    /// Edit ▸ Undo (⌘Z) with the list in front: the core takes back what was last done (a mark, a move).
    @objc func undo(_ sender: Any?) { ClientModel.shared.command("undo") }

    /// Return (or the keypad's Enter), with no other key held, on the row selected opens it in a window of its own.
    override func keyDown(with event: NSEvent) {
        let plain = event.modifierFlags.intersection(.deviceIndependentFlagsMask).isDisjoint(with: [.command, .option, .control, .shift])
        if plain, event.keyCode == 36 || event.keyCode == 76, coordinator?.openSelected() == true { return }
        super.keyDown(with: event)
    }

    func validateMenuItem(_ item: NSMenuItem) -> Bool {
        item.action == #selector(undo(_:)) ? true : responds(to: item.action)
    }
}

/// A row that shows its message's hover buttons while the pointer is over it.
private final class HoverRow: NSTableRowView {
    static let identifier = NSUserInterfaceItemIdentifier("hover-row")
    private var tracking: NSTrackingArea?

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let tracking { removeTrackingArea(tracking) }
        let area = NSTrackingArea(rect: bounds, options: [.mouseEnteredAndExited, .activeInKeyWindow, .inVisibleRect],
                                  owner: self, userInfo: nil)
        addTrackingArea(area)
        tracking = area
    }

    override func mouseEntered(with event: NSEvent) { hovering(true) }
    override func mouseExited(with event: NSEvent) { hovering(false) }

    private func hovering(_ over: Bool) {
        for view in subviews { (view as? MessageCell)?.hovering = over }
    }
}

/// A message's row as GNOME's (DESIGN.md, "The list"): the sender's picture at the start, then who and when over the
/// subject and its marks, a line of label chips under them where the density has one (inline at the subject's end in
/// Compact); the account's label where the list holds several; the hover buttons over its trailing end. Its measures
/// are the core's (`ListMetrics`, the person's List Density) and its spoken words too.
private final class MessageCell: NSTableCellView {
    static let identifier = NSUserInterfaceItemIdentifier("message")
    private let avatar = AvatarView()
    private let person = NSTextField(labelWithString: "")
    private let time = NSTextField(labelWithString: "")
    private let subject = NSTextField(labelWithString: "")
    /// Relaxed's preview line under the subject: one line of the message's text where the store holds its body, the
    /// core's (`MessageLine.preview`); its place is held whether it has text or not, so the row keeps its height.
    private let preview = NSTextField(labelWithString: "")
    private let account = NSTextField(labelWithString: "")
    private let count = PillView()
    private let chipsBelow = NSStackView()
    private let chipsInline = NSStackView()
    private let unread = NSImageView()
    private let star = NSImageView()
    private let paperclip = NSImageView()
    private let buttons = NSStackView()
    private var act: ((String) -> Void)?
    private var hover: [RowAct] = []
    private var top: NSLayoutConstraint?
    private var gap: NSLayoutConstraint?
    private var previewTop: NSLayoutConstraint?
    private var previewHeight: NSLayoutConstraint?
    private var chipsTop: NSLayoutConstraint?
    private var pictureSize: [NSLayoutConstraint] = []
    private var textStart: NSLayoutConstraint?
    private var pictureStart: NSLayoutConstraint?

    /// The hover buttons take the place of the account's label and the time under them, hidden by opacity so nothing
    /// moves, as GNOME's row (DESIGN.md, "The list", D-0156).
    var hovering = false {
        didSet {
            let shown = hovering && !hover.isEmpty
            buttons.isHidden = !shown
            time.alphaValue = shown ? 0 : 1
            account.alphaValue = shown ? 0 : 1
        }
    }

    init() {
        super.init(frame: .zero)
        identifier = Self.identifier
        for label in [person, time, subject, preview, account] {
            label.lineBreakMode = .byTruncatingTail
            label.maximumNumberOfLines = 1
            label.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        }
        time.setContentCompressionResistancePriority(.required, for: .horizontal)
        count.setContentCompressionResistancePriority(.required, for: .horizontal)
        time.textColor = .secondaryLabelColor
        time.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        account.textColor = .secondaryLabelColor
        account.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        preview.textColor = .secondaryLabelColor
        preview.font = .systemFont(ofSize: NSFont.systemFontSize)
        unread.image = NSImage(systemSymbolName: "circle.fill", accessibilityDescription: nil)
        unread.contentTintColor = .controlAccentColor
        unread.symbolConfiguration = .init(pointSize: 7, weight: .regular)
        star.image = NSImage(systemSymbolName: "star.fill", accessibilityDescription: nil)
        star.contentTintColor = .systemOrange
        star.symbolConfiguration = .init(pointSize: 10, weight: .regular)
        paperclip.image = NSImage(systemSymbolName: "paperclip", accessibilityDescription: nil)
        paperclip.contentTintColor = .secondaryLabelColor
        paperclip.symbolConfiguration = .init(pointSize: 10, weight: .regular)
        buttons.orientation = .horizontal
        buttons.spacing = 2
        buttons.isHidden = true
        for stack in [chipsBelow, chipsInline] {
            stack.orientation = .horizontal
            stack.spacing = 8
            stack.alignment = .centerY
            stack.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        }
        for view in [avatar, person, count, account, time, subject, preview, chipsBelow, chipsInline, unread, star, paperclip, buttons] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        let size = avatar.widthAnchor.constraint(equalToConstant: 40)
        let tall = avatar.heightAnchor.constraint(equalToConstant: 40)
        pictureSize = [size, tall]
        let pictureStart = avatar.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12)
        let textStart = person.leadingAnchor.constraint(equalTo: avatar.trailingAnchor, constant: 12)
        let top = person.topAnchor.constraint(equalTo: topAnchor, constant: 14)
        let gap = subject.topAnchor.constraint(equalTo: person.bottomAnchor, constant: 4)
        let previewTop = preview.topAnchor.constraint(equalTo: subject.bottomAnchor, constant: 0)
        let previewHeight = preview.heightAnchor.constraint(equalToConstant: 0)
        let chipsTop = chipsBelow.topAnchor.constraint(equalTo: preview.bottomAnchor, constant: 4)
        (self.pictureStart, self.textStart, self.top, self.gap) = (pictureStart, textStart, top, gap)
        (self.previewTop, self.previewHeight, self.chipsTop) = (previewTop, previewHeight, chipsTop)
        NSLayoutConstraint.activate([
            size, tall, pictureStart, textStart, top, gap,
            avatar.centerYAnchor.constraint(equalTo: centerYAnchor),
            unread.trailingAnchor.constraint(equalTo: avatar.leadingAnchor, constant: -2),
            unread.centerYAnchor.constraint(equalTo: avatar.centerYAnchor),
            count.leadingAnchor.constraint(equalTo: person.trailingAnchor, constant: 6),
            count.centerYAnchor.constraint(equalTo: person.centerYAnchor),
            account.leadingAnchor.constraint(greaterThanOrEqualTo: count.trailingAnchor, constant: 6),
            account.firstBaselineAnchor.constraint(equalTo: person.firstBaselineAnchor),
            time.leadingAnchor.constraint(equalTo: account.trailingAnchor, constant: 6),
            time.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
            time.firstBaselineAnchor.constraint(equalTo: person.firstBaselineAnchor),
            buttons.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            buttons.centerYAnchor.constraint(equalTo: person.centerYAnchor),
            subject.leadingAnchor.constraint(equalTo: person.leadingAnchor),
            chipsInline.leadingAnchor.constraint(greaterThanOrEqualTo: subject.trailingAnchor, constant: 6),
            chipsInline.centerYAnchor.constraint(equalTo: subject.centerYAnchor),
            star.leadingAnchor.constraint(equalTo: chipsInline.trailingAnchor, constant: 4),
            star.centerYAnchor.constraint(equalTo: subject.centerYAnchor),
            paperclip.leadingAnchor.constraint(equalTo: star.trailingAnchor, constant: 2),
            paperclip.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
            paperclip.centerYAnchor.constraint(equalTo: subject.centerYAnchor),
            chipsBelow.leadingAnchor.constraint(equalTo: person.leadingAnchor),
            previewTop, previewHeight, chipsTop,
            preview.leadingAnchor.constraint(equalTo: person.leadingAnchor),
            preview.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
            chipsBelow.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -12),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not from a nib") }

    func show(_ line: MessageLine, metrics: ListMetrics, picture: SenderPictures.Shown?, act: @escaping (String) -> Void) {
        self.act = act
        top?.constant = CGFloat(metrics.padding)
        gap?.constant = CGFloat(metrics.gap)
        // The preview line (Relaxed) holds its place under the subject, filled or empty; no other density has one.
        let held = metrics.preview > 0
        preview.isHidden = !held
        previewTop?.constant = held ? CGFloat(metrics.gap) : 0
        previewHeight?.constant = CGFloat(metrics.preview)
        chipsTop?.constant = CGFloat(metrics.gap)
        preview.stringValue = line.preview ?? ""
        pictureStart?.constant = CGFloat(metrics.inset)
        textStart?.constant = CGFloat(metrics.inset)
        pictureSize.forEach { $0.constant = CGFloat(metrics.picture) }
        avatar.show(initials: line.initials, picture: picture?.image, verified: picture?.verified ?? false,
                    lookalike: picture?.lookalike, size: CGFloat(metrics.picture), mark: CGFloat(metrics.mark))
        // Unread is semibold on the sender and the time; the subject is never bold, at full colour unread and at 75 % read.
        let weight: NSFont.Weight = line.unread ? .semibold : .regular
        person.font = .systemFont(ofSize: NSFont.systemFontSize, weight: weight)
        person.stringValue = line.person
        person.toolTip = line.address
        count.text = line.count.map { "\($0)" }
        time.stringValue = line.time
        time.font = .systemFont(ofSize: NSFont.smallSystemFontSize, weight: weight)
        subject.font = .systemFont(ofSize: NSFont.systemFontSize)
        subject.textColor = line.unread ? .labelColor : NSColor.labelColor.withAlphaComponent(0.75)
        subject.stringValue = line.subject
        subject.toolTip = line.found
        // The account's label is dim secondary text; its tint never colours text (D-0156).
        account.stringValue = line.accountLabel ?? ""
        let below = metrics.rowWithChips > metrics.row
        for (stack, here) in [(chipsBelow, below), (chipsInline, !below)] {
            for view in stack.arrangedSubviews { view.removeFromSuperview() }
            stack.isHidden = !here || line.chips.isEmpty
            if here {
                for chip in line.chips {
                    stack.addArrangedSubview(PillView(text: chip.name, tint: chip.colour.flatMap { NSColor(hex: $0) }))
                }
            }
        }
        unread.isHidden = !line.unread
        star.isHidden = !line.starred
        paperclip.isHidden = !line.attachments
        hover = line.hover
        for view in buttons.arrangedSubviews { view.removeFromSuperview() }
        for act in line.hover {
            let button = NSButton(image: NSImage(systemSymbolName: Self.symbol(act.command), accessibilityDescription: act.title)
                ?? NSImage(), target: self, action: #selector(pressed(_:)))
            button.bezelStyle = .accessoryBarAction
            button.isBordered = false
            button.toolTip = act.title
            button.identifier = NSUserInterfaceItemIdentifier(act.command)
            buttons.addArrangedSubview(button)
        }
        hovering = false
        setAccessibilityLabel(line.spoken)
        setAccessibilityElement(true)
        setAccessibilityCustomActions(line.hover.map { act in
            NSAccessibilityCustomAction(name: act.title) { [weak self] in
                self?.act?(act.command)
                return true
            }
        })
    }

    @objc private func pressed(_ sender: NSButton) {
        guard let command = sender.identifier?.rawValue else { return }
        act?(command)
    }

    /// The Mac's symbol for a hover button's command.
    private static func symbol(_ command: String) -> String {
        switch command {
        case "mark-read": "envelope.open"
        case "mark-unread": "envelope.badge"
        case "star": "star"
        case "unstar": "star.slash"
        case "snooze": "clock"
        case "move-to": "folder"
        case "archive": "archivebox"
        case "trash": "trash"
        case "spam": "xmark.bin"
        case "not-spam": "tray"
        default: "ellipsis"
        }
    }
}

/// A sender's picture in a circle: the picture where there is one, else the initials the core chose, with the verified
/// mark on its corner for Proton's logo.
private final class AvatarView: NSView {
    private let image = NSImageView()
    private let initials = NSTextField(labelWithString: "")
    private let mark = NSImageView()
    private let disc = NSView()
    private var markSize: [NSLayoutConstraint] = []

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        disc.wantsLayer = true
        disc.layer?.backgroundColor = NSColor.quaternaryLabelColor.cgColor
        image.imageScaling = .scaleProportionallyUpOrDown
        image.wantsLayer = true
        image.layer?.masksToBounds = true
        initials.alignment = .center
        initials.textColor = .secondaryLabelColor
        mark.image = NSImage(systemSymbolName: "checkmark.seal.fill", accessibilityDescription: nil)
        mark.contentTintColor = .controlAccentColor
        for view in [disc, image, initials, mark] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        let width = mark.widthAnchor.constraint(equalToConstant: 12)
        let height = mark.heightAnchor.constraint(equalToConstant: 12)
        markSize = [width, height]
        NSLayoutConstraint.activate([
            disc.leadingAnchor.constraint(equalTo: leadingAnchor), disc.trailingAnchor.constraint(equalTo: trailingAnchor),
            disc.topAnchor.constraint(equalTo: topAnchor), disc.bottomAnchor.constraint(equalTo: bottomAnchor),
            image.leadingAnchor.constraint(equalTo: leadingAnchor), image.trailingAnchor.constraint(equalTo: trailingAnchor),
            image.topAnchor.constraint(equalTo: topAnchor), image.bottomAnchor.constraint(equalTo: bottomAnchor),
            initials.centerXAnchor.constraint(equalTo: centerXAnchor), initials.centerYAnchor.constraint(equalTo: centerYAnchor),
            mark.trailingAnchor.constraint(equalTo: trailingAnchor, constant: 2), mark.bottomAnchor.constraint(equalTo: bottomAnchor, constant: 2),
            width, height,
        ])
        setAccessibilityElement(false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not from a nib") }

    func show(initials text: String, picture: NSImage?, verified: Bool, lookalike: String?, size: CGFloat, mark side: CGFloat) {
        disc.layer?.cornerRadius = size / 2
        image.layer?.cornerRadius = size / 2
        initials.stringValue = text
        initials.font = .systemFont(ofSize: size * 0.36, weight: .medium)
        initials.isHidden = picture != nil
        image.image = picture
        image.isHidden = picture == nil
        mark.isHidden = !verified
        markSize.forEach { $0.constant = side }
        toolTip = lookalike
    }
}

/// A small rounded label: a conversation's count beside its senders, a label's chip under the subject.
private final class PillView: NSView {
    private let label = NSTextField(labelWithString: "")

    var text: String? {
        didSet {
            label.stringValue = text ?? ""
            isHidden = text == nil
        }
    }

    init(text: String? = nil, tint: NSColor? = nil) {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 9
        let tint = tint ?? .secondaryLabelColor
        layer?.backgroundColor = tint.withAlphaComponent(0.18).cgColor
        label.font = .systemFont(ofSize: NSFont.smallSystemFontSize - 1)
        label.textColor = .labelColor
        label.lineBreakMode = .byTruncatingTail
        label.translatesAutoresizingMaskIntoConstraints = false
        addSubview(label)
        NSLayoutConstraint.activate([
            label.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 7),
            label.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -7),
            label.centerYAnchor.constraint(equalTo: centerYAnchor),
            heightAnchor.constraint(equalToConstant: 18),
            widthAnchor.constraint(lessThanOrEqualToConstant: 160),
        ])
        // A property's `didSet` does not run inside its own class's initializer, so the words are set here by hand:
        // a chip made with its name was an empty pill until this did.
        label.stringValue = text ?? ""
        isHidden = text == nil
        setAccessibilityElement(false)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not from a nib") }
}

/// A note in the list's first section, as Mail shows its tips (docs/design/mac.md, "Notices are list rows"; the shared
/// `ListNotice`): a symbol, the core's one line, and nothing to press. A list that failed, the accounts still loading,
/// the order read from part of a place, what a search searched.
private final class NoteCell: NSTableCellView {
    static let identifier = NSUserInterfaceItemIdentifier("note")
    private let symbol = NSImageView()
    private let words = NSTextField(wrappingLabelWithString: "")

    init() {
        super.init(frame: .zero)
        identifier = Self.identifier
        words.textColor = .secondaryLabelColor
        words.font = .systemFont(ofSize: NSFont.smallSystemFontSize)
        words.maximumNumberOfLines = 2
        symbol.contentTintColor = .secondaryLabelColor
        symbol.setAccessibilityElement(false)
        for view in [symbol, words] as [NSView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
        }
        NSLayoutConstraint.activate([
            symbol.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            symbol.centerYAnchor.constraint(equalTo: centerYAnchor),
            words.leadingAnchor.constraint(equalTo: symbol.trailingAnchor, constant: 8),
            words.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -12),
            words.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not from a nib") }

    func show(_ note: NoteLine) {
        let failed = note.kind == "failed"
        symbol.image = NSImage(systemSymbolName: failed ? "exclamationmark.circle" : "info.circle", accessibilityDescription: nil)
        words.stringValue = [note.title, note.words].compactMap(\.self).joined(separator: ". ")
        setAccessibilityElement(true)
        setAccessibilityLabel(words.stringValue)
    }
}

extension NSColor {
    /// A colour the core writes as `#rrggbb`.
    convenience init?(hex: String) {
        guard hex.hasPrefix("#"), hex.count == 7, let value = UInt32(hex.dropFirst(), radix: 16) else { return nil }
        self.init(srgbRed: CGFloat((value >> 16) & 0xFF) / 255, green: CGFloat((value >> 8) & 0xFF) / 255,
                  blue: CGFloat(value & 0xFF) / 255, alpha: 1)
    }
}
#endif
