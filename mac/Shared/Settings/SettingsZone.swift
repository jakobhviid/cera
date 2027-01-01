// A time zone chosen in the Settings window (Secondary Time Zone): the core's row says the zone and its words
// (`Control.zone`), the button opens Go To's zone picker over this window (rules of DESIGN.md, "What Go To is for, and
// its rules": a list, Enter chooses), and the zone picked comes back as the act `zone` with this purpose, written to
// the setting as any other choice. Nothing here decides which zones there are, their order or their words.
#if !CERA_CORE
import Foundation

enum SettingsZone {
    /// The start of the purpose Go To's zone picker is opened with for a setting, then its name and, where it has one, `|` and the account (a rules form's setting has `/` in it).
    static let purposePrefix = "setting:"

    static func purpose(setting: String, account: String?) -> String {
        purposePrefix + setting + (account.map { "|" + $0 } ?? "")
    }

    /// The act's value, `<purpose> <zone>`: written to the setting the purpose names.
    @MainActor
    static func picked(_ value: String) {
        guard let space = value.firstIndex(of: " ") else { return }
        let purpose = String(value[value.startIndex..<space])
        let zone = String(value[value.index(after: space)...])
        let named = purpose.dropFirst(purposePrefix.count)
        let parts = named.split(separator: "|", maxSplits: 1).map(String.init)
        guard let setting = parts.first else { return }
        ClientModel.shared.change(setting, account: parts.count > 1 ? parts[1] : nil, to: .choice(zone))
    }
}
#endif
