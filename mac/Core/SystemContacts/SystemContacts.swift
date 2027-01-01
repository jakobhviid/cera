// The Mac's address books, read only, for Contacts from the System (cera-bridge's `SystemContacts`; DESIGN.md,
// "Contacts from the system"; docs/design/system-calendars.md, "On the Mac"). The Contacts framework's containers are
// the books ("On My Mac", iCloud's, an account's), each contact its card as the framework writes it (vCard 3.0, which
// carries no UID: the contact's identifier names it). What is synced, when, and what Proton is asked are the core's
// (`cera_core::system_contacts`, `contacts::sync`); nothing here writes to the Mac's contacts.
//
// The person is asked only when they press Show Address Books… in Settings, Sync (`ask`), never by a read: macOS asks
// in Cera Mail's name, the outer bundle's, whose Info.plist holds the words.
import CeraCoreBridge
import Contacts
import Foundation
import OSLog

final class SystemContacts: CeraCoreBridge.SystemContacts, @unchecked Sendable {
    private let log: Logger

    init(tree: Tree) {
        log = tree.log
    }

    func access() -> ContactsAccess {
        switch CNContactStore.authorizationStatus(for: .contacts) {
        case .notDetermined: .notAsked
        case .authorized, .limited: .allowed
        case .denied, .restricted: .denied
        @unknown default: .denied
        }
    }

    func ask() -> ContactsAccess {
        guard access() == .notAsked else { return access() }
        let answered = DispatchSemaphore(value: 0)
        CNContactStore().requestAccess(for: .contacts) { [log] granted, error in
            if let error { log.notice("the Mac's contacts were not allowed: \(error.localizedDescription, privacy: .public)") }
            log.notice("the Mac's contacts allowed: \(granted, privacy: .public)")
            answered.signal()
        }
        answered.wait()
        return access()
    }

    func books() throws -> [AddressBook] {
        guard access() == .allowed else { throw SystemError.Refused(said: "not allowed") }
        let store = CNContactStore()
        do {
            return try store.containers(matching: nil).map { AddressBook(id: $0.identifier, name: Self.name(of: $0), place: "") }
        } catch {
            throw SystemError.Refused(said: error.localizedDescription)
        }
    }

    /// The book's name as Contacts shows it: the local container has none of its own (measured, macOS 27), and is
    /// "On My Mac" there.
    private static func name(of container: CNContainer) -> String {
        if !container.name.isEmpty { return container.name }
        switch container.type {
        case .local: return "On My Mac"
        case .exchange: return "Exchange"
        case .cardDAV: return "CardDAV"
        default: return "Address Book"
        }
    }

    func cards(id: String) throws -> [AddressCard] {
        guard access() == .allowed else { throw SystemError.Refused(said: "not allowed") }
        let store = CNContactStore()
        let keys: [CNKeyDescriptor] = [CNContactVCardSerialization.descriptorForRequiredKeys(), CNContactIdentifierKey as CNKeyDescriptor]
        let request = CNContactFetchRequest(keysToFetch: keys)
        request.predicate = CNContact.predicateForContactsInContainer(withIdentifier: id)
        // Each card as the book holds it, never merged with a linked card of another book's: its identifier is then
        // the book's own, and stays the same whatever is linked later.
        request.unifyResults = false
        var cards: [AddressCard] = []
        var unreadable = false
        do {
            try store.enumerateContacts(with: request) { contact, stop in
                guard let data = try? CNContactVCardSerialization.data(with: [contact]), let vcard = String(data: data, encoding: .utf8) else {
                    unreadable = true
                    stop.pointee = true
                    return
                }
                cards.append(AddressCard(id: contact.identifier, vcard: vcard))
            }
        } catch {
            throw SystemError.Refused(said: error.localizedDescription)
        }
        // A card left out would be taken for one deleted: the book is then not read at all, and nothing changes.
        if unreadable { throw SystemError.Refused(said: "a card could not be read") }
        return cards
    }
}
