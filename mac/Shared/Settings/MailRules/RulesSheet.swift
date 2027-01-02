// An account's Mail Rules over the Settings window (docs/design/mac.md, 3.6; docs/design/mac-revamp.md, "Settings"):
// Auto-Reply, Filters, Folders and Labels, Blocked Senders and Signatures are pages opened in place over the account's
// page (RulesPage), Back in the toolbar; a form such a page opens to edit one thing (a filter's builder, the Sieve
// editor, a folder or label, a copy's question) is a sheet with a stack of forms (RulesSheet). Their rows are the core's
// (`View::Rules`, `cera_core::rules`) and are drawn by the Settings window's own rows. What each row says, its order and
// what Save refuses are the core's; this shows the form in front, opens the one a row opens (`open:<what>` or
// `open:<what>:<id>`), and closes a form the core has saved.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct RulesSheet: View {
    @State private var stack: [RulesTarget]
    let account: String
    /// What closing the sheet does: the Settings window's sheet is its model's, a page's its own.
    let closing: () -> Void

    init(root: RulesTarget, closing: @escaping () -> Void = { ClientModel.shared.rulesTarget = nil }) {
        _stack = State(initialValue: [root])
        account = root.account
        self.closing = closing
    }

    var body: some View {
        VStack(spacing: 0) {
            if let said = ClientModel.shared.said { SaidLine(model: ClientModel.shared, words: said) }
            if let target = stack.last {
                RulesForm(target: target, canGoBack: stack.count > 1, back: back, close: close)
                    .id(target.id)
                    .environment(\.rulesActions, RulesActions(save: { _, _ in }, open: open))
            }
        }
        // A form sheet's size, as tall as the person makes it.
        .frame(minWidth: 520, idealWidth: 560, minHeight: 360, idealHeight: 520)
        .presentationSizing(.form)
        .goToCard(forSettings: true)
    }

    /// A form a row opens, pushed over this one.
    private func open(_ act: String) {
        if let next = RulesTarget.of(act: act, account: account) { stack.append(next) }
    }

    private func back() {
        if stack.count > 1 { stack.removeLast() } else { close() }
    }

    private func close() {
        closing()
    }
}

/// A Mail Rules page in place in the Settings window, titled in the toolbar, Back there; what it opens to edit one thing
/// is a sheet over the window.
struct RulesPage: View {
    let target: RulesTarget
    let back: () -> Void
    @State private var editing: RulesTarget?

    var body: some View {
        RulesForm(target: target, canGoBack: true, inPlace: true, back: back, close: back)
            .id(target.id)
            .environment(\.rulesActions, RulesActions(save: { _, _ in }, open: { act in
                editing = RulesTarget.of(act: act, account: target.account)
            }))
            .sheet(item: $editing) { form in RulesSheet(root: form, closing: { editing = nil }) }
    }
}

private struct RulesForm: View {
    @State private var model: RulesModel
    let canGoBack: Bool
    /// A page in place: the toolbar holds its title and Back, so no head or foot of its own.
    let inPlace: Bool
    let back: () -> Void
    let close: () -> Void
    @Environment(\.rulesActions) private var outer

    init(target: RulesTarget, canGoBack: Bool, inPlace: Bool = false, back: @escaping () -> Void, close: @escaping () -> Void) {
        _model = State(initialValue: RulesModel(target: target))
        self.canGoBack = canGoBack
        self.inPlace = inPlace
        self.back = back
        self.close = close
    }

    var body: some View {
        if inPlace {
            fields
                .navigationTitle(model.title)
                .environment(\.rulesActions, RulesActions(save: save, open: { outer?.open($0) }))
                .onAppear { model.start() }
                .onDisappear { model.stop() }
        } else {
            sheet
        }
    }

    @ViewBuilder private var fields: some View {
        if model.rows.isEmpty {
            Waiting(words: "").frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            Form {
                ForEach(SettingsPage.sections(of: model.body), id: \.id) { group in
                    Section(group.title) {
                        ForEach(group.rows, id: \.key) { row in SettingRow(model: ClientModel.shared, row: row) }
                    }
                }
            }
            .formStyle(.grouped)
        }
    }

    private var sheet: some View {
        VStack(spacing: 0) {
            HStack {
                // The standard Back, a chevron, never the word (HIG, Toolbars).
                if canGoBack {
                    Button(action: back) { Image(systemName: "chevron.backward") }
                        .accessibilityLabel("Back")
                }
                Spacer()
                Text(model.title).font(.headline)
                Spacer()
                if canGoBack { Color.clear.frame(width: 44, height: 1) }
            }
            .padding(12)
            Divider()
            fields
            Divider()
            HStack {
                Spacer()
                Button(model.leave.isEmpty ? (canGoBack ? "Back" : "Done") : model.leave, action: leave).keyboardShortcut(.cancelAction)
            }
            .padding(12)
        }
        .environment(\.rulesActions, RulesActions(save: save, open: { outer?.open($0) }))
        .onAppear { model.start() }
        .onDisappear { model.stop() }
    }

    /// Leaving: what was typed is sent first (the field is left) and answered, else the form would close under it
    /// ("That form is not open.").
    private func leave() {
        NSApp.keyWindow?.makeFirstResponder(nil)
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: 80_000_000)
            await ClientModel.shared.settled()
            back()
        }
    }

    /// Save: what was typed is sent first (the field is left), then the press; the form is left where the core did it.
    private func save(_ setting: String, _ account: String?) {
        NSApp.keyWindow?.makeFirstResponder(nil)
        Task { @MainActor in
            try? await Task.sleep(nanoseconds: 80_000_000)
            if await model.send(setting, account: account, .press).value { back() }
        }
    }
}
#endif
