// Who is at the other end of a socket (mac-process-model.md, section 3, "Who may connect"): the kernel's audit token
// for the peer (LOCAL_PEERTOKEN), from it the peer's code (SecCodeCopyGuestWithAttributes), held by Security to Cera's
// team and the identifiers allowed (SecCodeCheckValidity). Security reads the peer's bundle from disk, which the
// sandbox allows for a tree in `/Applications` alone, so Cera runs from there (Tree.inApplications). What the kernel
// holds of the peer without the disk (SecTask) is said beside a refusal, never trusted: an ad-hoc signature can claim
// any application identifier, and the kernel reports it (measured, 8A). The core checks each app, each app the core.
import Darwin
import Foundation
import Security

enum PeerCheck {
    /// The code requirement a peer must meet: signed through Apple by `team`, as one of `identifiers`.
    static func requirement(team: String, identifiers: [String]) -> String {
        let named = identifiers.map { "identifier \"\($0)\"" }.joined(separator: " or ")
        return "anchor apple generic and certificate leaf[subject.OU] = \"\(team)\" and (\(named))"
    }

    static func check(_ socket: UnixSocket, team: String, identifiers: [String]) -> Result<String, PeerRefusal> {
        check(fd: socket.fd, team: team, identifiers: identifiers)
    }

    /// The peer's identifier when it passes; why not when it does not.
    static func check(fd: Int32, team: String, identifiers: [String]) -> Result<String, PeerRefusal> {
        var token = audit_token_t()
        var length = socklen_t(MemoryLayout<audit_token_t>.size)
        guard getsockopt(fd, 0 /* SOL_LOCAL */, 0x006 /* LOCAL_PEERTOKEN */, &token, &length) == 0 else {
            return .failure(PeerRefusal("LOCAL_PEERTOKEN refused: \(String(cString: strerror(errno)))"))
        }
        guard !team.isEmpty else {
            return .failure(PeerRefusal("this build is not signed with a team, so no peer can pass (\(kernelRecord(token)))"))
        }
        return codeCheck(token, team: team, identifiers: identifiers)
    }

    /// Security's check of the peer's code on disk, against the team and the identifiers.
    static func codeCheck(_ token: audit_token_t, team: String, identifiers: [String]) -> Result<String, PeerRefusal> {
        let tokenData = withUnsafeBytes(of: token) { Data($0) }
        var code: SecCode?
        var status = SecCodeCopyGuestWithAttributes(
            nil, [kSecGuestAttributeAudit as String: tokenData] as CFDictionary, [], &code)
        guard status == errSecSuccess, let code else {
            return .failure(PeerRefusal("no code for the peer's token: \(describe(status)); \(kernelRecord(token))"))
        }
        let identifier = signingIdentifier(code)
        var requirement: SecRequirement?
        status = SecRequirementCreateWithString(
            Self.requirement(team: team, identifiers: identifiers) as CFString, [], &requirement)
        guard status == errSecSuccess, let requirement else {
            return .failure(PeerRefusal("the requirement did not compile: \(describe(status))"))
        }
        status = SecCodeCheckValidity(code, [], requirement)
        guard status == errSecSuccess else {
            return .failure(PeerRefusal("\(identifier) does not pass: \(describe(status))"))
        }
        return .success(identifier)
    }

    /// What the kernel holds of the peer's signature, said beside a refusal.
    static func kernelRecord(_ token: audit_token_t) -> String {
        guard let task = SecTaskCreateWithAuditToken(nil, token) else { return "no task for the token" }
        let identifier = SecTaskCopySigningIdentifier(task, nil) as String? ?? "none"
        let application = SecTaskCopyValueForEntitlement(task, "com.apple.application-identifier" as CFString, nil)
        let team = SecTaskCopyValueForEntitlement(task, "com.apple.developer.team-identifier" as CFString, nil)
        return "the kernel's record: identifier \(identifier), application-identifier \(application.map { "\($0)" } ?? "none"), team-identifier \(team.map { "\($0)" } ?? "none")"
    }

    static func signingIdentifier(_ code: SecCode) -> String {
        var staticCode: SecStaticCode?
        guard SecCodeCopyStaticCode(code, [], &staticCode) == errSecSuccess, let staticCode else { return "unknown code" }
        var information: CFDictionary?
        guard SecCodeCopySigningInformation(staticCode, SecCSFlags(rawValue: kSecCSSigningInformation), &information)
            == errSecSuccess, let information = information as? [String: Any]
        else { return "unknown code" }
        let identifier = information[kSecCodeInfoIdentifier as String] as? String ?? "unsigned code"
        let team = information[kSecCodeInfoTeamIdentifier as String] as? String
        return team == nil ? "\(identifier) (no team)" : identifier
    }
}

struct PeerRefusal: Error, CustomStringConvertible {
    let description: String
    init(_ description: String) { self.description = description }
}

func describe(_ status: OSStatus) -> String {
    let message = SecCopyErrorMessageString(status, nil) as String? ?? "no message"
    return "\(message) (\(status))"
}

/// The core's Keychain item, as the core keeps it and as an app is refused it (section 6, "The Keychain"): a generic
/// password in the data-protection Keychain, in the core's own access group.
enum KeptItem {
    static func query(_ tree: Tree, group: String?) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: tree.identity + ".session",
            kSecAttrAccount as String: "frame-check",
            kSecUseDataProtectionKeychain as String: true,
        ]
        if let group { query[kSecAttrAccessGroup as String] = group }
        return query
    }

    /// Reads the item; the text it holds or the status.
    static func read(_ tree: Tree, group: String?) -> (OSStatus, String?) {
        var query = query(tree, group: group)
        query[kSecReturnData as String] = true
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        let text = (result as? Data).flatMap { String(data: $0, encoding: .utf8) }
        return (status, text)
    }

    static func write(_ tree: Tree, group: String?, text: String) -> OSStatus {
        var query = query(tree, group: group)
        query[kSecValueData as String] = Data(text.utf8)
        query[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        return SecItemAdd(query as CFDictionary, nil)
    }
}
