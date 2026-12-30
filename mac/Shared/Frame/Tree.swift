// The bundle tree and the identities each of the four processes reads from its Info.plist (mac/Config/*-Info.plist,
// docs/design/mac-process-model.md, section 7): which process this is, where the others are, the App Group's
// container and the sockets in it. A placeholder frame until cera-client is bridged (ROADMAP.md, M3, 8B); what it
// proves is written in mac-process-model.md, section 11.
import Foundation
import os

/// Which of the four processes.
enum Kind: String, Codable, Sendable, CaseIterable {
    case mail, calendar, contacts, core

    static let apps: [Kind] = [.mail, .calendar, .contacts]
}

struct Tree: Sendable {
    let kind: Kind
    /// The identities' stem: `dev.hviid.Cera`, or `dev.hviid.Cera.Dev` in a Dev build.
    let identity: String
    /// "" or " Dev".
    let nameSuffix: String
    let appGroup: String
    let keychainGroup: String
    /// The team every peer is held to; empty in a build not signed.
    let team: String
    let version: String
    let build: String
    /// The build number built into the core's Rust (`cera_core::product::BUILD`), which hello carries: a release's,
    /// empty in a build of one's own (mac/build-rust.sh), whose core says no build number.
    let coreBuild: String
    let bundleURL: URL
    /// The outer bundle, Cera Mail.app, which holds the other three.
    let root: URL

    static let current = Tree(bundle: .main)

    init(bundle: Bundle) {
        let info = { (key: String) in bundle.object(forInfoDictionaryKey: key) as? String ?? "" }
        kind = Kind(rawValue: info("CeraKind")) ?? .mail
        identity = info("CeraIdentity")
        nameSuffix = info("CeraNameSuffix")
        appGroup = info("CeraAppGroup")
        keychainGroup = info("CeraKeychainGroup")
        team = info("CeraTeam")
        version = info("CeraFullVersion")
        build = info("CFBundleVersion")
        coreBuild = info("CeraCoreBuild")
        bundleURL = bundle.bundleURL
        root = Tree.root(of: bundle.bundleURL, kind: kind)
    }

    init(kind: Kind, identity: String, nameSuffix: String, bundleURL: URL) {
        self.kind = kind
        self.identity = identity
        self.nameSuffix = nameSuffix
        appGroup = ""
        keychainGroup = ""
        team = ""
        version = ""
        build = ""
        coreBuild = ""
        self.bundleURL = bundleURL
        root = Tree.root(of: bundleURL, kind: kind)
    }

    /// Cera Mail is the tree; the other three sit two folders down in it (Contents/Applications, Contents/Helpers).
    static func root(of bundleURL: URL, kind: Kind) -> URL {
        if kind == .mail { return bundleURL }
        return bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
    }

    func identifier(of kind: Kind) -> String {
        switch kind {
        case .mail: identity
        case .calendar: identity + ".Calendar"
        case .contacts: identity + ".Contacts"
        case .core: identity + ".Core"
        }
    }

    func name(of kind: Kind) -> String {
        switch kind {
        case .mail: "Cera Mail" + nameSuffix
        case .calendar: "Cera Calendar" + nameSuffix
        case .contacts: "Cera Contacts" + nameSuffix
        case .core: "Cera" + nameSuffix
        }
    }

    /// Where each of the four is in this tree: never found by its identifier, so a second copy of Cera Mail on the Mac
    /// never starts the other copy's core (section 5). The nested three have one file name in every build (Cera Mail
    /// embeds them by it); a Dev build's suffix is in their display names alone.
    func bundleURL(of kind: Kind) -> URL {
        let contents = root.appendingPathComponent("Contents")
        switch kind {
        case .mail: return root
        case .calendar: return contents.appendingPathComponent("Applications/Cera Calendar.app")
        case .contacts: return contents.appendingPathComponent("Applications/Cera Contacts.app")
        case .core: return contents.appendingPathComponent("Helpers/Cera.app")
        }
    }

    var groupContainer: URL? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: appGroup)
    }

    var coreSocketPath: String? { groupContainer?.appendingPathComponent("core.sock").path }
    var mcpSocketPath: String? { groupContainer?.appendingPathComponent("mcp.sock").path }

    /// The tree runs from a place that goes away (section 7): Gatekeeper's translocation of a downloaded copy, or a
    /// read-only volume such as the disk image. No core is started from there.
    var isTransient: Bool { Tree.isTransient(root) }

    /// Whether the tree is in `/Applications` (or a folder in it), the one place the processes can check each other's
    /// code: the sandbox lets none of them read another's bundle anywhere else (mac-process-model.md, section 3).
    var inApplications: Bool { Tree.inApplications(root) }

    static func inApplications(_ url: URL) -> Bool { url.standardizedFileURL.path.hasPrefix("/Applications/") }

    static func isTransient(_ url: URL) -> Bool {
        if url.path.contains("/AppTranslocation/") { return true }
        let readOnly = try? url.resourceValues(forKeys: [.volumeIsReadOnlyKey]).volumeIsReadOnly
        return readOnly == true
    }

    var log: Logger { Logger(subsystem: identity.isEmpty ? "dev.hviid.Cera" : identity, category: kind.rawValue) }
}

/// The non-affiliation notice (AGENTS.md, "Say that we are unofficial"), as the Info.plists carry it for About.
let unofficialNotice =
    "Cera is an independent, unofficial project. It is not affiliated with, endorsed by, or sponsored by Proton AG."
