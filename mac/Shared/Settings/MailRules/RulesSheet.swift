// An account's Mail Rules forms over the Settings window (docs/design/mac.md, 3.6): a sheet with a stack of forms.
// Auto-Reply, Filters (with the builder and the Sieve editor each opens), Blocked Senders and Signatures are rows the
// core sends (`View::Rules`, `cera_core::rules`) and are drawn by the Settings window's own rows. What each row says, its
// order and what Save refuses are the core's; this shows the form in front, pushes the one a row opens (`open:<what>`
// or `open:<what>:<id>`), and closes a form the core has saved.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct RulesSheet: View {
    @State private var stack: [RulesTarget]
    let account: String

    init(root: RulesTarget) {
        _stack = State(initialValue: [root])
        account = root.account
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
        .frame(width: 520, height: 440)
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
        ClientModel.shared.rulesTarget = nil
    }
}

private struct RulesForm: View {
    @State private var model: RulesModel
    let canGoBack: Bool
    let back: () -> Void
    let close: () -> Void
    @Environment(\.rulesActions) private var outer

    init(target: RulesTarget, canGoBack: Bool, back: @escaping () -> Void, close: @escaping () -> Void) {
        _model = State(initialValue: RulesModel(target: target))
        self.canGoBack = canGoBack
        self.back = back
        self.close = close
    }

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                if canGoBack { Button("Back", action: back) }
                Spacer()
                Text(model.title).font(.headline)
                Spacer()
                if canGoBack { Color.clear.frame(width: 44, height: 1) }
            }
            .padding(12)
            Divider()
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
            Divider()
            HStack {
                Spacer()
                Button(model.leave.isEmpty ? (canGoBack ? "Back" : "Done") : model.leave, action: back).keyboardShortcut(.cancelAction)
            }
            .padding(12)
        }
        .environment(\.rulesActions, RulesActions(save: save, open: { outer?.open($0) }))
        .onAppear { model.start() }
        .onDisappear { model.stop() }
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
