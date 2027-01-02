// What the person can do to Mail's sidebar rows (docs/design/mac.md, 3.1; DESIGN.md, "The sidebar", "Context menus"):
// a row's menu (Mark All as Read, New Subfolder…, Rename…, Move to Folder…, Colour, Delete…, Empty…, Pin, Hide from Sidebar), the dialogs a name and a parent folder are asked in, the question a destroying act asks first, and the
// line at the sidebar's foot that says what was done, with Undo. Every entry, word, order, check, question and result
// is the core's (`cera_core::place_menus`, `remote::places`): this model asks, draws what the core answers and sends
// the choice back; nothing in Swift decides.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import Observation
import SwiftUI
import UniformTypeIdentifiers

@MainActor
@Observable
final class PlaceActions {

    /// Each row's menu as the core last said it, by the row's key: asked as a row shows, and again after each act.
    private(set) var menus: [String: [[PlaceItem]]] = [:]
    /// Counted up after each act, for the rows to ask their menus again.
    private(set) var generation = 0
    /// What the last act did, for the sidebar's foot, with the act that takes it back.
    var foot: Foot?
    /// The dialog a name is asked in, and the one a parent folder is chosen in.
    var naming: NameSheet?
    var picking: ParentSheet?
    private var clearing: Task<Void, Never>?

    struct Foot: Identifiable {
        let id = UUID()
        let key: String
        let words: String
        let undo: PlaceAct?
    }

    @Observable
    final class NameSheet: Identifiable {
        let id = UUID()
        let key: String
        let what: Naming
        let prompt: NamePrompt
        var text: String
        var ok = false
        var words = ""

        init(key: String, what: Naming, prompt: NamePrompt) {
            self.key = key
            self.what = what
            self.prompt = prompt
            text = prompt.initial
        }
    }

    @Observable
    final class ParentSheet: Identifiable {
        let id = UUID()
        let key: String
        let heading: String
        let words: String
        let choices: [ParentChoice]
        let confirm: String
        let cancel: String
        var chosen: Int

        init(key: String, heading: String, words: String, choices: [ParentChoice], current: Int, confirm: String,
             cancel: String) {
            self.key = key
            self.heading = heading
            self.words = words
            self.choices = choices
            chosen = current
            self.confirm = confirm
            self.cancel = cancel
        }
    }

    // MARK: Asking

    /// The menu of the row `key`, from the core (the store only).
    func load(_ key: String) async {
        guard let client = ClientModel.shared.client else { return }
        if case .menu(let sections) = await client.place(request: .menu(key: key)).answer {
            menus[key] = sections
        }
    }

    /// An entry chosen: what the core says it leads to.
    func choose(_ item: PlaceItem, on key: String) {
        switch item.then {
        case .do(let act): perform(act, on: key)
        case .ask(let act): ask(act, on: key)
        case .name(let what): beginNaming(what, on: key)
        case .parents: beginPicking(on: key)
        case .colours: break
        }
    }

    /// The act, done: its words go to the sidebar's foot, a refusal in an alert (the later refusal of Proton comes as
    /// the host's `failed`).
    func perform(_ act: PlaceAct, on key: String) {
        guard let client = ClientModel.shared.client else { return }
        Task { told(await client.place(request: .do(key: key, act: act)).answer, key: key) }
    }

    private func told(_ answer: PlaceAnswer, key: String) {
        generation += 1
        switch answer {
        case .done(let said, let undo):
            guard let said, !said.isEmpty else { foot = nil; return }
            let line = Foot(key: key, words: said, undo: undo)
            foot = line
            clearing?.cancel()
            clearing = Task {
                try? await Task.sleep(for: .seconds(20))
                if !Task.isCancelled, foot?.id == line.id { foot = nil }
            }
        case .refused(let words):
            ClientModel.shared.say(words)
        default:
            break
        }
    }

    /// Rows dropped on a place, done by the core: its words at the foot, with the Undo ⌘Z does (`DropThen::Done`).
    func said(dropped words: String) {
        told(.done(said: words, undo: .undo), key: "drop")
    }

    /// What the act asks first (Delete…, Empty…), or says instead.
    private func ask(_ act: PlaceAct, on key: String) {
        guard let client = ClientModel.shared.client else { return }
        Task {
            switch await client.place(request: .ask(key: key, act: act)).answer {
            case .ask(let question, let said):
                if let question {
                    if ClientModel.shared.confirm(question) { perform(act, on: key) }
                } else if let said, !said.isEmpty {
                    foot = Foot(key: key, words: said, undo: nil)
                }
            case .refused(let words): ClientModel.shared.say(words)
            default: break
            }
        }
    }

    private func beginNaming(_ what: Naming, on key: String) {
        guard let client = ClientModel.shared.client else { return }
        Task {
            switch await client.place(request: .prompt(key: key, what: what)).answer {
            case .prompt(let prompt): naming = NameSheet(key: key, what: what, prompt: prompt)
            case .refused(let words): ClientModel.shared.say(words)
            default: break
            }
        }
    }

    /// Whether the name typed can be used, and what to say under the field: the core's.
    func check(_ sheet: NameSheet) {
        guard let client = ClientModel.shared.client else { return }
        let typed = sheet.text
        Task {
            let request = PlaceRequest.name(key: sheet.key, what: sheet.what, name: typed)
            if case .name(let ok, let words) = await client.place(request: request).answer, typed == sheet.text {
                sheet.ok = ok
                sheet.words = words
            }
        }
    }

    func confirm(_ sheet: NameSheet) {
        guard sheet.ok else { return }
        naming = nil
        let act: PlaceAct = sheet.what == .rename
            ? .rename(name: sheet.text) : .create(what: sheet.what, name: sheet.text)
        perform(act, on: sheet.key)
    }

    private func beginPicking(on key: String) {
        guard let client = ClientModel.shared.client else { return }
        Task {
            switch await client.place(request: .parents(key: key)).answer {
            case .parents(let heading, let words, let choices, let current, let confirm, let cancel):
                picking = ParentSheet(
                    key: key, heading: heading, words: words, choices: choices, current: Int(current),
                    confirm: confirm, cancel: cancel)
            case .refused(let words): ClientModel.shared.say(words)
            default: break
            }
        }
    }

    func confirm(_ sheet: ParentSheet) {
        picking = nil
        guard sheet.choices.indices.contains(sheet.chosen) else { return }
        perform(.move(parent: sheet.choices[sheet.chosen].id), on: sheet.key)
    }

    // MARK: The Mailbox menu's place commands

    /// The Mailbox menu's commands that act on the sidebar's place and not on rows: each is the entry of the place's
    /// own menu, or its account's heading's, that says the same words.
    private static let placeCommands: Set<String> = ["mark-all-read", "new-folder", "new-label", "empty-spam", "empty-trash"]

    /// The number of a Go to Favorite command, the core's name for the key.
    private static func favoriteNumber(_ command: String) -> UInt8? {
        command.hasPrefix("go-to-favorite-") ? UInt8(command.dropFirst("go-to-favorite-".count)) : nil
    }

    /// The row menu entry the menu item's words name, in the menu of the place shown or of its account's heading.
    private func entry(titled title: String, in model: MailModel) -> (key: String, item: PlaceItem)? {
        for key in keysForMenu(in: model) {
            if let item = menus[key]?.joined().first(where: { $0.title == title }) { return (key, item) }
        }
        return nil
    }

    /// The keys whose menus the Mailbox menu needs: the place shown, and its account's heading.
    func keysForMenu(in model: MailModel) -> [String] {
        var keys = [model.place]
        if let account = model.places.first(where: { $0.key == model.place })?.account {
            keys.append("account:\(account)")
        } else if let first = model.places.first(where: { $0.kind == "account" }) {
            keys.append(first.key)
        }
        return keys
    }

    /// How a place command's menu item stands: on as the core's entry says, dimmed where the place has none; a
    /// Go to Favorite on where the core numbered a favorite.
    func stands(_ item: MenuItem, in model: MailModel) -> (shown: Bool, enabled: Bool)? {
        guard let command = item.command else { return nil }
        if let number = Self.favoriteNumber(command) { return (true, model.places.contains { $0.favorite == number }) }
        guard Self.placeCommands.contains(command) else { return nil }
        return (true, entry(titled: item.title, in: model)?.item.enabled ?? false)
    }

    /// A place command (or a Go to Favorite) chosen in the menu; true where it was one.
    func choose(_ command: String, in model: MailModel) -> Bool {
        if let number = Self.favoriteNumber(command) {
            if let row = model.places.first(where: { $0.favorite == number }) { model.show(row.opens ?? row.key) }
            return true
        }
        guard Self.placeCommands.contains(command) else { return false }
        if let title = ClientModel.shared.menus["mailbox"]?.items.first(where: { $0.command == command })?.title
            ?? ClientModel.shared.menus["file"]?.items.first(where: { $0.command == command })?.title,
           let found = entry(titled: title, in: model), found.item.enabled {
            choose(found.item, on: found.key)
        }
        return true
    }

    /// The Undo of the foot's line.
    func undo(_ line: Foot) {
        guard let act = line.undo else { return }
        foot = nil
        perform(act, on: line.key)
    }
}

// MARK: Drawing

/// A row's context menu, as the core's sections say it, drawn as an `NSMenu`: SwiftUI's context menus draw no coloured
/// images, and the Colour submenu shows each of Proton's colours as a swatch beside its name. The entries, their order,
/// their words, the tick and the note are the core's; this only draws them and sends the choice back.
@MainActor
enum PlaceNSMenu {
    /// The menu of the row `key` as the core last said it; none where it has none yet.
    static func make(key: String, actions: PlaceActions) -> NSMenu? {
        guard let sections = actions.menus[key], !sections.isEmpty else { return nil }
        let menu = NSMenu()
        menu.autoenablesItems = false
        for (index, section) in sections.enumerated() {
            if index > 0 { menu.addItem(.separator()) }
            for item in section {
                if case .colours(let colours) = item.then {
                    let parent = NSMenuItem(title: item.title, action: nil, keyEquivalent: "")
                    parent.isEnabled = item.enabled
                    let sub = NSMenu(title: item.title)
                    sub.autoenablesItems = false
                    if let note = colours.note {
                        let line = NSMenuItem(title: note, action: nil, keyEquivalent: "")
                        line.isEnabled = false
                        sub.addItem(line)
                        sub.addItem(.separator())
                    }
                    for swatch in colours.swatches {
                        let entry = ActionItem(title: swatch.name) { actions.perform(.colour(hex: swatch.hex), on: key) }
                        // The colour now is ticked, as a menu ticks a choice.
                        entry.state = swatch.current ? .on : .off
                        Self.drawSwatch(swatch.hex, name: swatch.name, on: entry)
                        sub.addItem(entry)
                    }
                    parent.submenu = sub
                    menu.addItem(parent)
                } else {
                    let entry = ActionItem(title: item.title) { actions.choose(item, on: key) }
                    entry.isEnabled = item.enabled
                    menu.addItem(entry)
                }
            }
        }
        return menu
    }

    /// The colour `hex` as a round swatch before the item's name, drawn in its own colour. An `NSMenuItem`'s `image` is
    /// not drawn by macOS 27's menus (seen on test VM 2: a handler's, a bitmap's and a symbol's alike, in Cera's menu and
    /// in a plain one), so the swatch is an attachment of the item's attributed title, which is drawn; the item still says
    /// only the colour's name to a screen reader.
    private static func drawSwatch(_ hex: String, name: String, on entry: NSMenuItem) {
        guard let value = Color(hex: hex) else { return }
        let colour = NSColor(value)
        let image = NSImage(size: NSSize(width: 14, height: 14), flipped: false) { rect in
            colour.setFill()
            NSBezierPath(ovalIn: rect.insetBy(dx: 1, dy: 1)).fill()
            NSColor.black.withAlphaComponent(0.25).setStroke()
            let ring = NSBezierPath(ovalIn: rect.insetBy(dx: 1.5, dy: 1.5))
            ring.lineWidth = 0.5
            ring.stroke()
            return true
        }
        image.isTemplate = false
        let attachment = NSTextAttachment()
        attachment.image = image
        attachment.bounds = NSRect(x: 0, y: -2, width: 14, height: 14)
        let title = NSMutableAttributedString(attachment: attachment)
        title.append(NSAttributedString(string: "  " + name))
        entry.attributedTitle = title
        entry.setAccessibilityLabel(name)
    }
}

/// A menu item that runs a closure: its own target, kept alive by the menu that holds it.
private final class ActionItem: NSMenuItem {
    private let handler: () -> Void

    init(title: String, handler: @escaping () -> Void) {
        self.handler = handler
        super.init(title: title, action: #selector(fire), keyEquivalent: "")
        target = self
    }

    required init(coder: NSCoder) { fatalError("not from a nib") }

    @objc private func fire() { handler() }
}

/// Lays over a sidebar row and takes only the secondary click (or Control-click) for the row's `NSMenu`, leaving every
/// other mouse event to the row underneath (selection, drag).
struct PlaceMenuCatcher: NSViewRepresentable {
    let key: String
    let actions: PlaceActions

    func makeNSView(context: Context) -> Catcher { Catcher() }

    func updateNSView(_ view: Catcher, context: Context) {
        view.build = { PlaceNSMenu.make(key: key, actions: actions) }
    }

    final class Catcher: NSView {
        var build: (() -> NSMenu?)?

        override func hitTest(_ point: NSPoint) -> NSView? {
            guard let event = NSApp.currentEvent else { return nil }
            let secondary = event.type == .rightMouseDown
                || (event.type == .leftMouseDown && event.modifierFlags.contains(.control))
            return secondary ? super.hitTest(point) : nil
        }

        override func menu(for event: NSEvent) -> NSMenu? { build?() }

        /// VoiceOver's Show Menu.
        override func accessibilityPerformShowMenu() -> Bool {
            guard let menu = build?() else { return false }
            menu.popUp(positioning: nil, at: NSPoint(x: 0, y: bounds.height), in: self)
            return true
        }
    }
}

/// Whether a place is being dragged, for the sidebar to show Pinned as a target while none is pinned. SwiftUI says when
/// a drag begins but not when it ends, so the drag is over once no mouse button is held.
@MainActor
@Observable
final class PlaceDragging {
    static let shared = PlaceDragging()
    private(set) var active = false
    private var watching: Task<Void, Never>?

    func begin() {
        active = true
        watching?.cancel()
        watching = Task { @MainActor in
            // A moment for the drag to take hold, then until the button is let go.
            try? await Task.sleep(for: .milliseconds(300))
            while !Task.isCancelled, NSEvent.pressedMouseButtons != 0 { try? await Task.sleep(for: .milliseconds(100)) }
            guard !Task.isCancelled else { return }
            active = false
        }
    }
}

/// What a sidebar place carries when it is dragged: its key, in a type of Cera's own that stays in the app.
enum PlaceDrag {
    static let type = UTType(exportedAs: "dev.hviid.cera.place")

    static func provider(_ key: String) -> NSItemProvider {
        let provider = NSItemProvider()
        provider.registerDataRepresentation(forTypeIdentifier: type.identifier, visibility: .ownProcess) { done in
            done(Data(key.utf8), nil)
            return nil
        }
        return provider
    }

    /// The key the first provider that carries one holds, handed to `then` on the main actor.
    static func first(_ providers: [NSItemProvider], then: @escaping @MainActor @Sendable (String) -> Void) {
        guard let provider = providers.first(where: { $0.hasItemConformingToTypeIdentifier(type.identifier) }) else { return }
        _ = provider.loadDataRepresentation(forTypeIdentifier: type.identifier) { data, _ in
            guard let data, let key = String(data: data, encoding: .utf8) else { return }
            Task { @MainActor in then(key) }
        }
    }
}

/// The dialog a name is asked in: the core's heading, line, first name, checks and button.
struct NameSheetView: View {
    @Bindable var sheet: PlaceActions.NameSheet
    let actions: PlaceActions
    @FocusState private var focused: Bool

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(sheet.prompt.heading).font(.headline)
            if !sheet.prompt.words.isEmpty { Text(sheet.prompt.words).foregroundStyle(.secondary) }
            TextField("", text: $sheet.text)
                .focused($focused)
                .onSubmit { actions.confirm(sheet) }
            Text(sheet.words.isEmpty ? " " : sheet.words)
                .font(.callout)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityHidden(sheet.words.isEmpty)
            HStack {
                Spacer()
                Button("Cancel", role: .cancel) { actions.naming = nil }.keyboardShortcut(.cancelAction)
                Button(sheet.prompt.button) { actions.confirm(sheet) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!sheet.ok)
            }
        }
        .padding(20)
        .frame(width: 360)
        .onAppear { focused = true }
        .onChange(of: sheet.text, initial: true) { actions.check(sheet) }
    }
}

/// The dialog a folder's parent is chosen in: the core's heading, line, choices and buttons.
struct ParentSheetView: View {
    @Bindable var sheet: PlaceActions.ParentSheet
    let actions: PlaceActions

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(sheet.heading).font(.headline)
            if !sheet.words.isEmpty { Text(sheet.words).foregroundStyle(.secondary) }
            Picker("", selection: $sheet.chosen) {
                ForEach(Array(sheet.choices.enumerated()), id: \.offset) { index, choice in
                    Text(choice.words).tag(index)
                }
            }
            .labelsHidden()
            HStack {
                Spacer()
                Button(sheet.cancel, role: .cancel) { actions.picking = nil }.keyboardShortcut(.cancelAction)
                Button(sheet.confirm) { actions.confirm(sheet) }.keyboardShortcut(.defaultAction)
            }
        }
        .padding(20)
        .frame(width: 360)
    }
}

/// What the last act did, at the sidebar's foot, with Undo where the core gave one.
struct PlaceFoot: View {
    let actions: PlaceActions

    var body: some View {
        if let line = actions.foot {
            HStack(spacing: 6) {
                Text(line.words).lineLimit(2).font(.callout)
                Spacer(minLength: 4)
                if line.undo != nil {
                    Button("Undo") { actions.undo(line) }.buttonStyle(.link)
                }
            }
            .padding(10)
            .background(.bar)
            .accessibilityElement(children: .contain)
        }
    }
}

/// The Next event row at the sidebar's foot: its name cut with an ellipsis where the sidebar is narrow and its time
/// never, in the core's words; it opens the event in Cera Calendar.
struct NextEventRow: View {
    let row: PlaceRow

    var body: some View {
        Button {
            if let route = row.route { ClientModel.shared.show(.calendar, route: route) }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "calendar").foregroundStyle(.secondary).accessibilityHidden(true)
                HStack(spacing: 0) {
                    Text(row.name).lineLimit(1).truncationMode(.tail)
                    if let detail = row.detail { Text(detail).lineLimit(1).fixedSize() }
                }
                .font(.callout)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(row.tip ?? "")
        .accessibilityLabel(row.spoken ?? row.name)
        .background(.bar)
    }
}

/// An account's problem beside its name: the symbol of its notice, the short words as its help and for a screen
/// reader, the line the window says in a popover.
struct ProblemMark: View {
    let notice: NoticeRow
    @State private var shown = false

    var body: some View {
        if let problem = notice.problem {
            Button { shown.toggle() } label: {
                Image(systemName: symbol(of: notice.kind)).foregroundStyle(.orange)
            }
            .buttonStyle(.plain)
            .help(problem)
            .accessibilityLabel(problem)
            .popover(isPresented: $shown) {
                Text(notice.words).padding(12).frame(maxWidth: 280, alignment: .leading)
            }
        }
    }
}
#endif
