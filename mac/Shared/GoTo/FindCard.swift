// Go To's message mode (DESIGN.md, "Search", "The same search everywhere"): Search Mail (⇧⌘K) from Calendar's and
// Contacts' windows, Go To's card holding Mail's search field, its suggestions as the field's (FindModel). Return on
// the first row lists every result in Cera Mail, and Enter on a message opens it there. In Mail, ⇧⌘K gives the focus
// to the window's own field (mac/Mail/Viewer/SearchField.swift), which shows the same mode.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct FindOverlay: View {
    let model: FindModel

    var body: some View {
        if model.carded { FindCardView(model: model) }
    }
}

private struct FindCardView: View {
    let model: FindModel
    @FocusState private var fieldFocused: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    private let words = searchWords()

    var body: some View {
        ZStack(alignment: .top) {
            // A click outside closes it, as Go To's does.
            Color.clear
                .contentShape(Rectangle())
                .onTapGesture { model.escape() }
                .accessibilityHidden(true)
            card
                .padding(.top, 52)
                .padding(.horizontal, 24)
                .transition(reduceMotion ? .identity : .opacity.combined(with: .scale(scale: 0.98, anchor: .top)))
        }
    }

    private var card: some View {
        VStack(spacing: 0) {
            Text(words.messageModeTitle)
                .font(.headline)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 18)
                .padding(.top, 10)
            HStack(spacing: 8) {
                Image(systemName: "magnifyingglass").font(.title3).foregroundStyle(.secondary).accessibilityHidden(true)
                SearchChips(model: model)
                TextField(model.placeholder, text: Binding(get: { model.words }, set: { model.edited($0) }), prompt: Text(model.placeholder))
                    .textFieldStyle(.plain)
                    .font(.title2)
                    .focused($fieldFocused)
                    .onSubmit { model.enter() }
                    .onKeyPress(keys: [.upArrow, .downArrow, .pageUp, .pageDown, .tab, .escape], phases: [.down, .repeat]) { press in
                        SearchKeys.press(press, model: model)
                    }
                    .modifier(DeleteAtStart(armed: fieldFocused && model.words.isEmpty && !model.chips.isEmpty) { model.untokenLast() })
                    .accessibilityLabel(model.placeholder)
            }
            .padding(.horizontal, 16)
            .frame(height: 52)
            .background(SearchFocus(serial: model.focusSerial, first: true))
            .onAppear { fieldFocused = true }
            .onChange(of: model.focusSerial) { _, _ in fieldFocused = true }
            Divider().padding(.horizontal, 14)
            SearchRows(model: model, empty: words.messageModeWords)
                .frame(maxHeight: 396)
                .fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: 600)
        .glassEffect(.regular, in: .rect(cornerRadius: 22))
        .shadow(color: .black.opacity(0.18), radius: 24, y: 10)
        .accessibilityElement(children: .contain)
        .accessibilityAddTraits(.isModal)
        .accessibilityLabel(words.messageModeTitle)
    }
}

/// The keys of a search field, as Go To's card has them: the arrows, Page Up and Page Down move the highlight, Tab
/// stays, Escape empties the field and ends the search; Return is the field's submit, Delete at its start the last
/// chip's.
@MainActor
enum SearchKeys {
    static func press(_ press: KeyPress, model: FindModel) -> KeyPress.Result {
        switch press.key {
        case .upArrow: model.move(by: -1)
        case .downArrow: model.move(by: 1)
        case .pageUp: model.move(by: -8)
        case .pageDown: model.move(by: 8)
        case .tab: break
        case .escape: model.escape()
        default: return .ignored
        }
        return .handled
    }
}

/// Makes the search field it sits behind the window's first responder whenever `serial` changes (⇧⌘K, ⌥⌘F, message
/// mode shown): SwiftUI's focus alone is dropped while an AppKit view holds it (the list), and a toolbar's field is
/// outside the window's content view. The field is the editable text field nearest this view, found up its ancestors.
struct SearchFocus: NSViewRepresentable {
    let serial: Int
    /// Focused as it first shows too (message mode's card).
    var first = false

    func makeNSView(context: Context) -> Focuser {
        let focuser = Focuser()
        focuser.focusFirst = first
        return focuser
    }

    func updateNSView(_ view: Focuser, context: Context) {
        if view.serial != serial {
            let first = view.serial < 0
            view.serial = serial
            // Not as the field first shows in the toolbar: no window opens with the focus in a search field.
            if !first || view.focusFirst { view.focusSoon() }
        }
    }

    final class Focuser: NSView {
        var serial = -1
        var focusFirst = false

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
            guard let window, let field = nearestField() else { return }
            if let editor = window.firstResponder as? NSTextView, editor.delegate === field { return }
            if !window.isKeyWindow { window.makeKeyAndOrderFront(nil) }
            window.makeFirstResponder(field)
        }

        private func nearestField() -> NSTextField? {
            var ancestor: NSView? = superview
            while let view = ancestor {
                if let field = Self.field(in: view) { return field }
                ancestor = view.superview
            }
            return nil
        }

        private static func field(in view: NSView) -> NSTextField? {
            if let field = view as? NSTextField, !(field is NSSearchField), field.isEditable, !field.isHiddenOrHasHiddenAncestor {
                return field
            }
            for sub in view.subviews { if let found = field(in: sub) { return found } }
            return nil
        }
    }
}

/// The field's chips, before its words: each the token's words, its × taking it off.
struct SearchChips: View {
    let model: FindModel

    var body: some View {
        ForEach(Array(model.chips.enumerated()), id: \.offset) { index, chip in
            HStack(spacing: 3) {
                Text(chip.words).lineLimit(1)
                Button {
                    model.untoken(at: index)
                } label: {
                    Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .help(chip.remove)
                .accessibilityLabel(chip.remove)
            }
            .font(.callout)
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(Capsule().fill(Color.accentColor.opacity(0.18)))
            .fixedSize()
        }
    }
}

/// The suggestions, drawn by Go To's own row, and the line under them saying what is awaited; `empty`, what shows
/// before anything is typed.
struct SearchRows: View {
    let model: FindModel
    var empty: String?

    var body: some View {
        VStack(spacing: 0) {
            if !model.rows.isEmpty {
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
                                    .accessibilityAction {
                                        guard !row.held else { return }
                                        model.selected = index
                                        model.enter(at: index)
                                    }
                            }
                        }
                        .padding(8)
                    }
                    .onChange(of: model.selected) { _, index in
                        if let index { scroll.scrollTo(index) }
                    }
                }
            }
            if let line = model.line ?? (model.words.isEmpty && model.chips.isEmpty ? empty : nil) {
                Text(line)
                    .font(.callout)
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 18)
                    .padding(.vertical, 8)
                    .accessibilityAddTraits(.updatesFrequently)
            }
        }
        .onChange(of: model.selected) { _, _ in
            if let row = model.selectedRow { AccessibilityNotification.Announcement(row.spoken).post() }
        }
    }
}
#endif
