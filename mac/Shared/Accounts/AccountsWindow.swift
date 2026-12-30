// Each app's first window (docs/design/mac.md, 3.7): its accounts as the core says them, the one notice over them, an
// account Proton signed out named at once with Sign In…, and, while no account is in Cera, the sign-in window's
// content in its place. The mailboxes, the calendar and the cards take this window's place in later packages; the
// rows, the words and the order are the core's (View::Accounts, View::Pages).
#if !CERA_CORE
import CeraClientBridge
import SwiftUI

struct AccountsWindow: View {
    let model: ClientModel
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        Connected(model: model) {
            if let accounts = model.accounts {
                if accounts.isEmpty {
                    SignInView(model: model, own: false).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    VStack(spacing: 0) {
                        if let said = model.said { SaidLine(model: model, words: said) }
                        if let notice = model.pages["signed-out"] ?? model.pages["notice"] { NoticeLine(page: notice) }
                        AccountList(model: model, accounts: accounts)
                    }
                }
            } else {
                Waiting(words: "")
            }
        }
        .frame(minWidth: 560, minHeight: 380)
        .onAppear {
            let open = openWindow
            let dismiss = dismissWindow
            model.openWindow = { open(id: $0) }
            model.dismissWindow = { dismiss(id: $0) }
            let settings = openSettings
            model.openSettings = { settings() }
            model.start()
        }
    }
}

private struct AccountList: View {
    let model: ClientModel
    let accounts: [AccountRow]

    var body: some View {
        List(accounts, selection: Binding(get: { model.selected }, set: { model.selected = $0 })) { account in
            AccountLine(account: account).tag(account.key)
        }
    }
}

private struct AccountLine: View {
    let account: AccountRow

    var body: some View {
        HStack(spacing: 10) {
            Circle().fill(tint).frame(width: 10, height: 10).accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(account.label)
                switch account.standing {
                case .open(let notice):
                    if let notice { Text(notice.words).font(.caption).foregroundStyle(.secondary) }
                case .signedOut(let words):
                    Text(words).font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer()
            if case .signedOut = account.standing {
                Image(systemName: "key").foregroundStyle(.secondary).accessibilityHidden(true)
                Button(ClientModel.shared.pages["signed-out"]?.offers.first?.title ?? "") {
                    ClientModel.shared.perform("sign-in-again", account: account.key)
                }
                .controlSize(.small)
            }
        }
        .padding(.vertical, 2)
    }

    private var tint: Color {
        guard let tint = account.tint, tint.hasPrefix("#"), let value = UInt32(tint.dropFirst(), radix: 16) else {
            return .accentColor
        }
        return Color(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255,
                     blue: Double(value & 0xFF) / 255)
    }
}
#endif
