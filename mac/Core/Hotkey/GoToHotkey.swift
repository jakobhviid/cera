// Go To from anywhere (DESIGN.md, "Go To from anywhere"; docs/shortcuts.md, "Outside Cera's windows"): the one global
// key of Cera's, which the person sets in Settings and which is off until they do. The core process registers it with
// the system (Carbon's `RegisterEventHotKey`, which asks for no permission and sees no other key) and says only that it
// was pressed, and which of Cera's apps was in front; the core decides what shows (`cera_core::remote::go_to_anywhere`).
// What the key may be is the core's (`cera_core::hotkey`): this reads the key the core kept, written as a Mac menu writes
// it ("⇧⌘J"), and neither checks nor keeps one.
import AppKit
import Carbon.HIToolbox
import CeraCoreBridge

@MainActor
final class GoToHotkey {
    static let shared = GoToHotkey()

    private var reference: EventHotKeyRef?
    private var handler: EventHandlerRef?
    private var key = ""
    private var layout: NSObjectProtocol?
    private var pressed: (@MainActor () -> Void)?

    /// Registers `key` (the Mac's writing of a key; empty for none), replacing the one before.
    func set(_ key: String, pressed: @escaping @MainActor () -> Void) {
        self.pressed = pressed
        self.key = key
        unregister()
        if layout == nil {
            // A key named by its letter is the key that letter is on in the layout in use: another layout, another key.
            layout = DistributedNotificationCenter.default().addObserver(
                forName: NSNotification.Name(kTISNotifySelectedKeyboardInputSourceChanged as String), object: nil, queue: .main
            ) { _ in
                MainActor.assumeIsolated { GoToHotkey.shared.register() }
            }
        }
        register()
    }

    private func unregister() {
        if let reference { UnregisterEventHotKey(reference) }
        reference = nil
    }

    private func register() {
        unregister()
        guard !key.isEmpty, let (code, modifiers) = Self.parse(key) else { return }
        if handler == nil {
            var kind = EventTypeSpec(eventClass: OSType(kEventClassKeyboard), eventKind: UInt32(kEventHotKeyPressed))
            InstallEventHandler(GetApplicationEventTarget(), { _, _, _ in
                DispatchQueue.main.async { MainActor.assumeIsolated { GoToHotkey.shared.pressed?() } }
                return noErr
            }, 1, &kind, nil, &handler)
        }
        let id = EventHotKeyID(signature: OSType(0x4365_7261), id: 1)
        var made: EventHotKeyRef?
        let status = RegisterEventHotKey(code, modifiers, id, GetApplicationEventTarget(), 0, &made)
        if status == noErr {
            reference = made
        } else {
            CoreDelegate.shared?.tree.log.error("the key for Go To from anywhere was not taken by the system: \(status, privacy: .public)")
        }
    }

    /// The key code and Carbon's modifiers of a key written as a Mac menu writes it.
    static func parse(_ key: String) -> (UInt32, UInt32)? {
        var modifiers: UInt32 = 0
        var name = Substring(key)
        while let first = name.first {
            switch first {
            case "⌃": modifiers |= UInt32(controlKey)
            case "⌥": modifiers |= UInt32(optionKey)
            case "⇧": modifiers |= UInt32(shiftKey)
            case "⌘": modifiers |= UInt32(cmdKey)
            default:
                guard let code = code(of: String(name)) else { return nil }
                return (code, modifiers)
            }
            name = name.dropFirst()
        }
        return nil
    }

    private static let named: [String: Int] = [
        "Space": kVK_Space, "Return": kVK_Return, "Tab": kVK_Tab, "Escape": kVK_Escape, "Delete": kVK_Delete,
        "↑": kVK_UpArrow, "↓": kVK_DownArrow, "←": kVK_LeftArrow, "→": kVK_RightArrow,
        "F1": kVK_F1, "F2": kVK_F2, "F3": kVK_F3, "F4": kVK_F4, "F5": kVK_F5, "F6": kVK_F6, "F7": kVK_F7, "F8": kVK_F8,
        "F9": kVK_F9, "F10": kVK_F10, "F11": kVK_F11, "F12": kVK_F12, "F13": kVK_F13, "F14": kVK_F14, "F15": kVK_F15,
        "F16": kVK_F16, "F17": kVK_F17, "F18": kVK_F18, "F19": kVK_F19, "F20": kVK_F20,
    ]

    private static func code(of name: String) -> UInt32? {
        if let code = named[name] { return UInt32(code) }
        guard name.count == 1 else { return nil }
        return characterKeys[name.lowercased()]
    }

    /// Each character the keyboard layout in use types with no modifier, and the key code that types it.
    private static var characterKeys: [String: UInt32] {
        guard let source = TISCopyCurrentASCIICapableKeyboardLayoutInputSource()?.takeRetainedValue(),
              let property = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
        else { return [:] }
        let data = Unmanaged<CFData>.fromOpaque(property).takeUnretainedValue()
        var found: [String: UInt32] = [:]
        CFDataGetBytePtr(data).withMemoryRebound(to: UCKeyboardLayout.self, capacity: 1) { layout in
            for code in 0..<UInt32(128) {
                var dead: UInt32 = 0
                var length = 0
                var characters = [UniChar](repeating: 0, count: 4)
                let status = UCKeyTranslate(
                    layout, UInt16(code), UInt16(kUCKeyActionDown), 0, UInt32(LMGetKbdType()),
                    OptionBits(kUCKeyTranslateNoDeadKeysBit), &dead, characters.count, &length, &characters)
                guard status == noErr, length == 1 else { continue }
                let text = String(utf16CodeUnits: characters, count: 1).lowercased()
                // The first key that types it (the main block before the keypad).
                if found[text] == nil { found[text] = code }
            }
        }
        return found
    }
}
