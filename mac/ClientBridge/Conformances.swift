// cera-client's records as SwiftUI's lists take them, by the key each row has on the wire. Beside the generated
// bindings (build/GeneratedClient/cera_client.swift) in the CeraClientBridge module, which UniFFI writes for Swift 5's
// checking; the three apps import it, the core does not.
import Foundation

extension AccountRow: Identifiable {
    public var id: String { key }
}

extension PageRow: Identifiable {
    public var id: String { key }
}

extension MenuRow: Identifiable {
    public var id: String { key }
}
