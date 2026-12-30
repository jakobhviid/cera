// The core's items in the Mac's Keychain (mac-process-model.md, section 6, "The Keychain"), as cera-bridge's
// `Keychain`: generic passwords in the data-protection Keychain, in the core's own access group, which no app holds by
// any route, readable after the first unlock, this device only. Each item is the core's keyring's (`session-key`,
// `device-key`, `pin-hash`), named by the tree's identity, so a Dev build's are its own.
//
// The lessons of a locked Keychain (Vox Nubis's, and section 6): before this Mac is unlocked once after it starts,
// every read answers errSecInteractionNotAllowed, which is Locked, never "not found" (taking it for no key would make
// a new key over the kept one and lose every account); an item that reads as empty is Locked too, in the core
// (`keyring::kept`). Nothing here asks the person anything: the data-protection Keychain shows no prompt.
import CeraCoreBridge
import Foundation
import Security

final class CoreKeychain: Keychain, @unchecked Sendable {
    private let service: String
    private let group: String

    init(tree: Tree) {
        service = tree.identity
        group = tree.keychainGroup
    }

    private func query(_ name: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: name,
            kSecAttrAccessGroup as String: group,
            kSecUseDataProtectionKeychain as String: true,
        ]
    }

    private static func refusal(_ status: OSStatus, _ what: String) -> KeychainError {
        if status == errSecInteractionNotAllowed { return .Locked }
        return .Failed(said: "the Keychain refused to \(what): \(describe(status))")
    }

    func load(name: String) throws -> String? {
        var query = query(name)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        switch status {
        case errSecSuccess:
            guard let data = result as? Data, let text = String(data: data, encoding: .utf8) else {
                throw KeychainError.Failed(said: "the Keychain's \(name) is not text")
            }
            return text
        case errSecItemNotFound:
            return nil
        default:
            throw Self.refusal(status, "read \(name)")
        }
    }

    func store(name: String, secret: String) throws {
        let data = Data(secret.utf8)
        let updated = SecItemUpdate(query(name) as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if updated == errSecSuccess { return }
        guard updated == errSecItemNotFound else { throw Self.refusal(updated, "keep \(name)") }
        var adding = query(name)
        adding[kSecValueData as String] = data
        adding[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        let added = SecItemAdd(adding as CFDictionary, nil)
        guard added == errSecSuccess else { throw Self.refusal(added, "keep \(name)") }
    }

    func delete(name: String) throws {
        let status = SecItemDelete(query(name) as CFDictionary)
        guard status == errSecSuccess || status == errSecItemNotFound else { throw Self.refusal(status, "forget \(name)") }
    }
}
