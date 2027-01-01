// Go To's card (docs/design/mac.md, "Go To"; ⌘K): a glass card over the top centre of the window, as Spotlight's (a
// field at its top, the rows under it in the same glass, the highlighted row on a quiet rounded fill), not a sheet
// and not a panel. Adapted from Vox Nubis's (mac/VoxNubis/Views/GoToCard.swift). The focus stays in the field; the
// arrows, Page Up and Page Down move the highlight; Return does the row's one thing, a click is the same as Return,
// and no other key acts on a row (DESIGN.md, Go To's rule 1); Escape goes back a level, then closes, and Delete in
// the empty field goes back a level too. VoiceOver hears the highlighted row as one line, and the card is modal for
// it while it shows. What the rows say and do is the core's (GoToModel).
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

extension View {
    /// Go To's card over this window while it shows, and message mode's (Search Mail from Calendar and Contacts).
    /// `viewer`, a conversation's own window's row: Go To over it acts on that message, as over the list's selection.
    /// `forSettings`: the Settings window's, which shows the card a Settings row opened and no other; `covered`: a sheet
    /// over it shows the card instead.
    func goToCard(viewer key: String? = nil, forSettings: Bool = false, covered: Bool = false) -> some View {
        overlay {
            GoToOverlay(model: GoToModel.shared, forSettings: forSettings, covered: covered)
            FindOverlay(model: FindModel.shared)
        }
        .background { if let key { ViewerKey(key: key) } }
    }
}

private struct GoToOverlay: View {
    let model: GoToModel
    /// The Settings window's overlay shows the card a Settings row opened and no other; the apps' windows the rest, so
    /// a picker opened from Settings is not also drawn, and given the focus, in a window behind it.
    let forSettings: Bool
    /// A sheet over the window shows it instead (a Mail Rules form's zone picker).
    let covered: Bool
    /// Only the window in front draws the card: with several windows of an app open, it is shown over the key one. The
    /// Settings window and its sheets (one of each at most, and `overSettings` already picks them) draw it whenever it
    /// is theirs, so a sheet's key state never decides.
    @Environment(\.controlActiveState) private var active

    var body: some View {
        if model.shown, !model.outside, !covered, model.overSettings == forSettings, forSettings || active == .key {
            GoToCardView(model: model)
        }
    }
}

/// Records the conversation's own window a viewer's row is shown in, for Go To over it (`GoToModel.viewerKeys`).
private struct ViewerKey: NSViewRepresentable {
    let key: String

    func makeNSView(context: Context) -> Recorder { Recorder(key: key) }
    func updateNSView(_ view: Recorder, context: Context) { view.key = key }

    final class Recorder: NSView {
        var key: String

        init(key: String) {
            self.key = key
            super.init(frame: .zero)
        }

        required init?(coder: NSCoder) { nil }

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window else { return }
            let key = key
            MainActor.assumeIsolated { GoToModel.viewerKeys[ObjectIdentifier(window)] = key }
        }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }
    }
}

struct GoToCardView: View {
    let model: GoToModel
    @FocusState private var fieldFocused: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    /// About nine rows show without scrolling.
    private let listHeight: CGFloat = 396

    var body: some View {
        ZStack(alignment: .top) {
            // A click outside closes it, as Spotlight's does.
            Color.clear
                .contentShape(Rectangle())
                .onTapGesture { model.close() }
                .accessibilityHidden(true)
            card
                .padding(.top, 52)
                .padding(.horizontal, 24)
                .transition(reduceMotion ? .identity : .opacity.combined(with: .scale(scale: 0.98, anchor: .top)))
        }
    }

    private var card: some View {
        VStack(spacing: 0) {
            if let person = model.head?.card {
                // A person's level: their card, as the person popover's top (mac/Shared/Person/).
                PersonCardView(card: person).padding(.horizontal, 18).padding(.top, 8)
                Divider().padding(.horizontal, 14)
            } else if let title = model.head?.headerTitle {
                header(title, model.head?.headerDetail)
                Divider().padding(.horizontal, 14)
            }
            field
            if !model.rows.isEmpty {
                Divider().padding(.horizontal, 14)
                rowList
            }
        }
        .frame(maxWidth: 600)
        .glassEffect(.regular, in: .rect(cornerRadius: 22))
        .shadow(color: .black.opacity(0.18), radius: 24, y: 10)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .accessibilityLabel(model.head?.title ?? "")
        .onChange(of: model.selected) { _, _ in
            if let row = model.selectedRow { AccessibilityNotification.Announcement(row.spoken).post() }
        }
    }

    /// A level about one person or event: who or what, above its actions.
    private func header(_ title: String, _ detail: String?) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.headline).lineLimit(1)
            if let detail { Text(detail).font(.callout).foregroundStyle(.secondary).lineLimit(1) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, 18)
        .padding(.vertical, 10)
        .accessibilityElement(children: .combine)
    }

    private var field: some View {
        let placeholder = model.head?.placeholder ?? ""
        return HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.title3).foregroundStyle(.secondary)
                .accessibilityHidden(true)
            TextField(placeholder, text: Binding(get: { model.text }, set: { model.edited($0) }), prompt: Text(placeholder))
                .textFieldStyle(.plain)
                .font(.title2)
                .focused($fieldFocused)
                .onSubmit { model.enter() }
                .onKeyPress(keys: [.upArrow, .downArrow, .pageUp, .pageDown, .tab, .escape], phases: [.down, .repeat]) { press in
                    key(press)
                }
                .modifier(DeleteAtStart(armed: model.text.isEmpty && (model.head?.depth ?? 0) > 0) { model.deleteAtStart() })
                .accessibilityLabel(placeholder)
        }
        .padding(.horizontal, 16)
        .frame(height: 52)
        // The focus goes to the field the moment the card shows, every time: SwiftUI's focus alone is dropped while
        // an AppKit view holds it.
        .background(KeyField(serial: model.focusSerial))
        .onAppear { fieldFocused = true }
        .onChange(of: model.focusSerial) { _, _ in fieldFocused = true }
    }

    private func key(_ press: KeyPress) -> KeyPress.Result {
        switch press.key {
        case .upArrow: model.move(by: -1)
        case .downArrow: model.move(by: 1)
        case .pageUp: model.move(by: -8)
        case .pageDown: model.move(by: 8)
        // Tab stays in the field: the card has nowhere else for the focus, and no key but Return acts on a row.
        case .tab: break
        case .escape: model.escape()
        default: return .ignored
        }
        return .handled
    }

    private var rowList: some View {
        ScrollViewReader { scroll in
            ScrollView {
                LazyVStack(spacing: 2) {
                    ForEach(Array(model.rows.enumerated()), id: \.offset) { index, row in
                        GoToRowView(row: row, chosen: index == model.selected)
                            .id(index)
                            .contentShape(Rectangle())
                            // A click is the same as Return on the row.
                            .onTapGesture {
                                guard !row.held else { return }
                                model.selected = index
                                model.enter(at: index)
                            }
                            // VoiceOver's default action does the row's one thing, as Return does.
                            .accessibilityAction {
                                guard !row.held else { return }
                                model.selected = index
                                model.enter(at: index)
                            }
                    }
                }
                .padding(8)
            }
            .frame(maxHeight: listHeight)
            .fixedSize(horizontal: false, vertical: true)
            .scrollIndicators(.automatic)
            .onChange(of: model.selected) { _, index in
                if let index { scroll.scrollTo(index) }
            }
        }
    }
}

/// Delete (backspace) in the field, which never reaches `onKeyPress` (the field's editor takes it first), watched for
/// in the app's events while the card shows: in the empty field of a level above the top it goes back a level (in
/// Mail's search field, the last chip taken off). Anywhere else Delete edits the text as it always does.
struct DeleteAtStart: ViewModifier {
    let armed: Bool
    let back: () -> Bool
    @State private var watch = Watch()

    final class Watch {
        var armed = false
        var back: () -> Bool = { false }
        var monitor: Any?
    }

    func body(content: Content) -> some View {
        content
            .onChange(of: armed, initial: true) {
                watch.armed = armed
                watch.back = back
            }
            .onAppear {
                let watch = watch
                watch.monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
                    guard event.keyCode == 51 else { return event }
                    let modifiers = event.modifierFlags.intersection([.command, .option, .control, .shift])
                    if modifiers.isEmpty && watch.armed && watch.back() { return nil }
                    return event
                }
            }
            .onDisappear {
                if let monitor = watch.monitor { NSEvent.removeMonitor(monitor) }
                watch.monitor = nil
            }
    }
}

/// Makes the text field it sits behind the window's first responder whenever `serial` changes and when it first
/// shows, tried again on the next turns of the run loop while the card is put in place.
private struct KeyField: NSViewRepresentable {
    let serial: Int

    func makeNSView(context: Context) -> KeyFieldView { KeyFieldView() }

    func updateNSView(_ view: KeyFieldView, context: Context) {
        if view.serial != serial {
            view.serial = serial
            view.focusSoon()
        }
    }

    final class KeyFieldView: NSView {
        var serial = -1

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            if window != nil { focusSoon() }
        }

        override func hitTest(_ point: NSPoint) -> NSView? { nil }

        func focusSoon() {
            Task { @MainActor [weak self] in
                for pause in [0, 50, 150] {
                    try? await Task.sleep(for: .milliseconds(pause))
                    self?.focus()
                }
            }
        }

        private func focus() {
            guard let window, let field = field(in: window) else { return }
            if let editor = window.firstResponder as? NSTextView, editor.delegate === field { return }
            if !window.isKeyWindow { window.makeKeyAndOrderFront(nil) }
            window.makeFirstResponder(field)
        }

        /// The card's field: of the window's editable text fields, the one that lies most within the row this view
        /// backs.
        private func field(in window: NSWindow) -> NSTextField? {
            guard let content = window.contentView else { return nil }
            let row = convert(bounds, to: nil)
            var best: (field: NSTextField, area: CGFloat)?
            func search(_ view: NSView) {
                if let field = view as? NSTextField, !(field is NSSearchField), field.isEditable, !field.isHiddenOrHasHiddenAncestor {
                    let overlap = field.convert(field.bounds, to: nil).intersection(row)
                    let area = overlap.isNull ? 0 : overlap.width * overlap.height
                    if area > 0, area > (best?.area ?? 0) { best = (field, area) }
                }
                view.subviews.forEach(search)
            }
            search(content)
            return best?.field
        }
    }
}

/// A row: a person's initials or a symbol for what it is, the title, the second line dim, then the note and the
/// kind in a word, the key that does the same as the menus draw it, and "›" where Return opens a list in place.
struct GoToRowView: View {
    let row: GoToRow
    let chosen: Bool
    /// Drawn as a person popover's row: its title alone, no symbol and no kind (GNOME's `person_popover`).
    var bare = false

    var body: some View {
        HStack(spacing: 10) {
            if !bare { icon.frame(width: 28, height: 28) }
            VStack(alignment: .leading, spacing: 1) {
                Text(row.title).lineLimit(1)
                    .foregroundStyle(row.held ? .secondary : .primary)
                if let detail = row.detail, !detail.isEmpty {
                    Text(detail).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
            }
            Spacer(minLength: 8)
            if let note = row.note, !note.isEmpty {
                Text(note).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            if !bare, !row.kind.isEmpty {
                Text(row.kind).font(.caption).foregroundStyle(.secondary)
            }
            if let key = row.key {
                Text(key).font(.callout.monospacedDigit()).foregroundStyle(.secondary)
                    .frame(minWidth: 34, alignment: .trailing)
            }
            // Return opens a list in the card's place (rule 2); VoiceOver hears it in the row's line.
            if row.opens {
                Text("›").font(.title3).foregroundStyle(.secondary).accessibilityHidden(true)
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 4)
        .frame(minHeight: bare ? 28 : 40)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(chosen ? Color.primary.opacity(0.1) : .clear))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(row.spoken)
        // Where a search found the message (rule 2: never a mark on the row): its tooltip, and to a screen reader.
        .accessibilityHint(row.found ?? "")
        .help(row.found ?? "")
        .accessibilityAddTraits(chosen ? [.isSelected, .isButton] : (row.held ? [] : .isButton))
    }

    @ViewBuilder private var icon: some View {
        if let initials = row.initials {
            Text(initials)
                .font(.caption.weight(.semibold))
                .foregroundStyle(.white)
                .frame(width: 26, height: 26)
                .background(Circle().fill(.tint))
                .accessibilityHidden(true)
        } else {
            Image(systemName: Self.symbol(row.id)).font(.body).foregroundStyle(.secondary).accessibilityHidden(true)
        }
    }

    /// The symbol for what the row is, by its id's kind (`place:`, `cmd:`, `set:`, `event:`, `act:`, `zone:`).
    static func symbol(_ id: String) -> String {
        let kind = id.split(separator: ":", maxSplits: 1).first.map(String.init) ?? ""
        switch kind {
        case "place": return "tray"
        case "person", "contact": return "person.crop.circle"
        case "event": return "calendar"
        case "set": return "gearshape"
        case "search": return "text.magnifyingglass"
        case "act": return "arrow.right.circle"
        // The time zone picker's cities.
        case "zone": return "globe"
        // The search field's: a token's row, and a message on this computer or at Proton.
        case "token": return "line.3.horizontal.decrease.circle"
        case "message", "remote": return "envelope"
        default: return "command"
        }
    }
}
#endif
