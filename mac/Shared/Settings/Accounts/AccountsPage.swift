// The Accounts page of the Settings window (docs/design/mac-revamp.md, "Settings"), as System Settings' Internet
// Accounts: a box listing each account with a chevron, opening the account's own page in place, and Add Account… at
// the trailing end under it. The account's page holds the core's rows for it in the core's groups (its own, Plan and
// Storage, Mail Rules, Security, Sign Out… apart) and order; the rows, their words and the question Sign Out asks (its
// Cancel the default) are the core's (cera_core::settings_page, cera_core::account_pages). An account's label, address,
// tint and standing are the core's account rows'.
#if !CERA_CORE
import CeraClientBridge
import SwiftUI

struct AccountsPage: View {
    let model: ClientModel
    let page: SettingsPage

    var body: some View {
        Form {
            if !accounts.isEmpty {
                Section {
                    ForEach(accounts, id: \.self) { key in
                        NavigationLink(value: SettingsStep.account(key)) { AccountLine(account: model.accounts?.first { $0.key == key }, key: key) }
                    }
                } footer: {
                    adding
                }
            } else {
                Section { adding }
            }
        }
        .formStyle(.grouped)
    }

    /// The accounts, in the core's order, by the key each of their rows names.
    private var accounts: [String] {
        var keys: [String] = []
        for row in page.rows {
            guard let key = AccountPage.account(of: row), !keys.contains(key) else { continue }
            keys.append(key)
        }
        return keys
    }

    /// Add Account…, at the trailing end under the accounts, the core's line beside it.
    @ViewBuilder private var adding: some View {
        ForEach(page.rows.filter { AccountPage.account(of: $0) == nil }, id: \.key) { row in
            SettingRow(model: model, row: row)
        }
    }
}

/// An account in the list: its tint's dot, its label and address, and the key symbol where Proton signed it out.
private struct AccountLine: View {
    let account: AccountRow?
    let key: String

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: signedOut ? "key.fill" : "person.crop.circle.fill")
                .font(.system(size: 22))
                .foregroundStyle(signedOut ? Color.secondary : tintColor(account?.tint))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(account?.label ?? key)
                if let words = second { Text(words).font(.subheadline).foregroundStyle(.secondary) }
            }
        }
        .padding(.vertical, 2)
    }

    private var signedOut: Bool {
        if case .signedOut? = account?.standing { return true }
        return false
    }

    /// Under the label: the core's words for an account Proton signed out, else its address where the label is not it.
    private var second: String? {
        if case .signedOut(let words)? = account?.standing { return words }
        guard let address = account?.address, address != account?.label else { return nil }
        return address
    }
}

/// An account's own page: its rows in the core's groups, titled with its label.
struct AccountPage: View {
    let model: ClientModel
    let key: String
    let rows: [SettingsRow]

    var body: some View {
        Form {
            ForEach(SettingsPage.sections(of: rows), id: \.id) { group in
                Section(group.title) {
                    ForEach(group.rows, id: \.key) { row in SettingRow(model: model, row: row) }
                }
            }
        }
        .formStyle(.grouped)
        .navigationTitle(model.accounts?.first { $0.key == key }?.label ?? "")
        .scrolledToTarget(model: model, page: "accounts", rows: rows)
    }

    /// The account a row of the Accounts page is for (`account:<key>:<setting>`), none for the page's own rows.
    static func account(of row: SettingsRow) -> String? {
        let parts = row.key.split(separator: ":", maxSplits: 2, omittingEmptySubsequences: false)
        guard parts.count == 3, parts[0] == "account" else { return nil }
        return String(parts[1])
    }
}

/// An account's tint as the core says it (`#rrggbb`), the accent colour where it has none.
func tintColor(_ tint: String?) -> Color {
    guard let tint, tint.hasPrefix("#"), let value = UInt32(tint.dropFirst(), radix: 16) else { return .accentColor }
    return Color(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255,
                 blue: Double(value & 0xFF) / 255)
}
#endif
