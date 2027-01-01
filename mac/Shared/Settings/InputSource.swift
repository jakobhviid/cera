// The keyboard's input source, for the keys an app binds itself that no command table holds (Settings' Back): the
// system says which source is active and the core's words say the key that source reaches (`settingsBackKey`,
// cera_wire::keys), so Swift decides nothing. A menu's keys need no such reading: AppKit matches them by the character
// the key types, and the tables' keys are all reached on a Danish Apple keyboard (docs/shortcuts.md, 7).
#if !CERA_CORE
import AppKit
import Carbon
import CeraClientBridge
import Observation

@MainActor
@Observable
final class InputSource {
    static let shared = InputSource()

    /// Settings' Back, as a menu writes a key, for the source in use now.
    private(set) var settingsBack = ""

    @ObservationIgnored private var observer: NSObjectProtocol?

    private init() {
        read()
        observer = DistributedNotificationCenter.default().addObserver(
            forName: NSNotification.Name(kTISNotifySelectedKeyboardInputSourceChanged as String), object: nil, queue: .main
        ) { _ in
            MainActor.assumeIsolated { InputSource.shared.read() }
        }
    }

    private func read() {
        var identifier = ""
        if let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
           let property = TISGetInputSourceProperty(source, kTISPropertyInputSourceID) {
            identifier = Unmanaged<CFString>.fromOpaque(property).takeUnretainedValue() as String
        }
        settingsBack = settingsBackKey(source: identifier)
    }
}
#endif
