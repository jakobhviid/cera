// The Accounts page of the Settings window (docs/design/mac.md, 3.6): Add Account…, then each account with its name
// and tint, Proton's pages for its password and recovery, and Sign Out… last and apart. The rows, their words and the
// question Sign Out asks (its Cancel the default) are the core's (cera_core::settings_page, cera_core::account_pages);
// an account's section is headed by its label in its tint.
#if !CERA_CORE
import CeraClientBridge
import SwiftUI

struct AccountsPage: View {
    let model: ClientModel
    let page: SettingsPage

    var body: some View {
        Form {
            ForEach(page.groups, id: \.title) { group in
                Section {
                    ForEach(group.rows, id: \.key) { row in SettingRow(model: model, row: row).id(row.key) }
                } header: {
                    HStack(spacing: 6) {
                        if let account = account(of: group.rows) {
                            Circle().fill(tintColor(account.tint)).frame(width: 10, height: 10).accessibilityHidden(true)
                        }
                        Text(group.title)
                    }
                }
            }
        }
        .formStyle(.grouped)
    }

    /// The account a group of rows is for, where it is one.
    private func account(of rows: [SettingsRow]) -> AccountRow? {
        guard let key = rows.first?.slots.first?.account else { return nil }
        return model.accounts?.first { $0.key == key }
    }
}

/// An account's tint as the core says it (`#rrggbb`), the accent colour where it has none.
func tintColor(_ tint: String?) -> Color {
    guard let tint, tint.hasPrefix("#"), let value = UInt32(tint.dropFirst(), radix: 16) else { return .accentColor }
    return Color(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255,
                 blue: Double(value & 0xFF) / 255)
}
#endif
