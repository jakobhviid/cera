// What an AI agent sees of the Contacts window (mac/Shared/Looking/): which place the list shows, how many contacts
// it lists, and the contact selected; never an account the agent does not see.
#if !CERA_CORE
import AppKit
import CeraClientBridge

extension Looking {
    @MainActor
    static func sayContacts() {
        let before = shows
        shows = { window, seen in
            let model = ClientModel.shared
            let said = before(window, seen)
            // Only the app's own window: the rest say what they said.
            guard said["shows"] == "accounts", case .connected? = model.connection else { return said }
            let contacts = ContactsModel.shared
            let listed = contacts.rows.filter { $0.kind == "contact" && seen.contains($0.account) }
            var now = ["shows": "contacts", "place": contacts.place == "all" ? "All Contacts" : (contacts.sidebar.first { $0.key == contacts.place }?.name ?? "a group")]
            now["contacts"] = String(listed.count)
            if !contacts.find.isEmpty { now["find"] = contacts.find }
            if let selected = contacts.selected, seen.contains(selected.account) { now["selected"] = selected.title }
            return now
        }
    }
}
#endif
