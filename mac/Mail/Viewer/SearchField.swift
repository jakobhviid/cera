// Mail's search field on the Mac (DESIGN.md, "Search", "On the Mac"; docs/design/mac.md, "Search"): always in the
// toolbar's trailing end, Mail's place, the tokens as chips before the words, and the suggestions under it drawn by
// Go To's own list (never the system's completion), the focus staying in the field. Return on the first row shows
// every result in the list, with the scope's switch over it (SearchScopeBar.swift) and the sidebar's highlight as the
// scope; a message's row opens it in the pane at that message; Escape empties the field and gives the place back,
// the focus going to the list. Every row, word and act is the core's (FindModel, cera_core::remote::search).
#if CERA_MAIL
import AppKit
import CeraClientBridge
import SwiftUI

/// The field, in the window's toolbar.
struct SearchToolbarItem: CustomizableToolbarContent {
    var body: some CustomizableToolbarContent {
        ToolbarItem(id: "cera.mail.search", placement: .automatic, showsByDefault: true) { SearchFieldView(model: FindModel.shared) }
    }
}

private struct SearchFieldView: View {
    let model: FindModel
    @FocusState private var focused: Bool

    var body: some View {
        HStack(spacing: 5) {
            Image(systemName: "magnifyingglass").foregroundStyle(.secondary).accessibilityHidden(true)
            SearchChips(model: model)
            TextField(model.placeholder, text: Binding(get: { model.words }, set: { model.edited($0) }), prompt: Text(model.placeholder))
                .textFieldStyle(.plain)
                .focused($focused)
                .onSubmit { model.enter() }
                .onKeyPress(keys: [.upArrow, .downArrow, .pageUp, .pageDown, .tab, .escape], phases: [.down, .repeat]) { press in
                    SearchKeys.press(press, model: model)
                }
                .modifier(DeleteAtStart(armed: focused && model.words.isEmpty && !model.chips.isEmpty) { model.untokenLast() })
                .accessibilityLabel(model.placeholder)
                .frame(minWidth: 120)
        }
        .padding(.horizontal, 8)
        .frame(width: 260, height: 28)
        // The system's search field's capsule in a toolbar of macOS 26 and later.
        .background(Capsule().fill(Color.primary.opacity(0.06)))
        .background(SearchFocus(serial: model.focusSerial))
        .onChange(of: model.focusSerial) { _, _ in focused = true }
        .onChange(of: focused) { _, now in
            // A click elsewhere closes the suggestions and keeps what is typed; a click on a row comes first.
            guard !now else { return }
            Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(250))
                if !focused { model.dismiss() }
            }
        }
    }
}

/// The suggestions under the field, over the top of the window's trailing end.
struct SearchSuggestions: View {
    let model: FindModel

    var body: some View {
        if model.suggesting, !model.carded, !model.rows.isEmpty || model.line != nil {
            SearchRows(model: model)
                .frame(width: 420)
                .frame(maxHeight: 420)
                .fixedSize(horizontal: false, vertical: true)
                .glassEffect(.regular, in: .rect(cornerRadius: 14))
                .shadow(color: .black.opacity(0.16), radius: 18, y: 8)
                .padding(.top, 6)
                .padding(.trailing, 10)
                .accessibilityElement(children: .contain)
        }
    }
}

/// What Mail's window does for the search: registered as the window opens.
@MainActor
enum SearchField {
    /// Mail's search field is one for the app (one session with the core): what it does lands in the Mail window in
    /// front.
    static func register() {
        MailPlace.current = { MailWindows.front?.place }
        MailSearchHooks.show = { MailWindows.front?.showSearch($0) }
        MailSearchHooks.open = { MailWindows.front?.openFound($0) }
        MailSearchHooks.end = { MailWindows.front?.endSearch(at: $0) }
        MailSearchHooks.focusList = { focusList() }
    }

    /// The focus to the list: the window's first table, Mail's list.
    private static func focusList() {
        guard let window = NSApp.keyWindow, let content = window.contentView else { return }
        func table(in view: NSView) -> NSTableView? {
            if let table = view as? NSTableView { return table }
            for sub in view.subviews { if let found = table(in: sub) { return found } }
            return nil
        }
        // The sidebar's outline comes first in the window's views; the list is the table after it.
        var tables: [NSTableView] = []
        func all(_ view: NSView) {
            if let table = view as? NSTableView, !(table is NSOutlineView) { tables.append(table) }
            view.subviews.forEach(all)
        }
        all(content)
        if let list = tables.first ?? table(in: content) { window.makeFirstResponder(list) }
    }
}
#endif
