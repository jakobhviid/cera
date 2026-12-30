// cera-bridge's errors in the core's own words, in place of UniFFI's, which name the Swift case and its fields
// (shared/cera-bridge/uniffi.toml, `omit_localized_error_conformance`). Beside the generated bindings
// (build/Generated/cera_bridge.swift) in the CeraCoreBridge module, which UniFFI writes for Swift 5's checking.
import Foundation

extension BridgeError: LocalizedError {
    public var errorDescription: String? {
        switch self {
        case .AnotherCore: "Another core of Cera's is running."
        case .Failed(let said): said
        }
    }
}

extension KeychainError: LocalizedError {
    public var errorDescription: String? {
        switch self {
        case .Locked: "The Keychain is locked."
        case .Failed(let said): said
        }
    }
}
