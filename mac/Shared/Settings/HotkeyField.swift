// The key for Go To from Anywhere, recorded in the Settings window (Control.hotkey; docs/shortcuts.md, "Outside
// Cera's windows"). The person presses the key; this only writes what was pressed as the Mac's menus write a key
// ("⇧⌘J") and sends it as the setting's text. Whether it may be the key (needs ⌘, ⌃ or ⌥; not the system's; not one
// of Cera's own) and what the row says is the core's: a refusal comes back through the window's notice, and nothing is
// kept here.
#if !CERA_CORE
import AppKit
import Carbon.HIToolbox
import SwiftUI

/// What a key press is, written as the core reads a key (`cera_core::hotkey::canonical`).
enum KeyChord {
    /// The key's name for the core, or nil for a key this cannot name (the core says "not a key").
    static func text(of event: NSEvent) -> String? {
        let held = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        var text = ""
        if held.contains(.control) { text += "⌃" }
        if held.contains(.option) { text += "⌥" }
        if held.contains(.shift) { text += "⇧" }
        if held.contains(.command) { text += "⌘" }
        guard let key = name(of: event) else { return nil }
        return text + key
    }

    private static func name(of event: NSEvent) -> String? {
        switch event.keyCode {
        case 49: return "Space"
        case 36, 76: return "Return"
        case 48: return "Tab"
        case 53: return "Escape"
        case 51: return "Delete"
        case 126: return "↑"
        case 125: return "↓"
        case 123: return "←"
        case 124: return "→"
        case 122: return "F1"
        case 120: return "F2"
        case 99: return "F3"
        case 118: return "F4"
        case 96: return "F5"
        case 97: return "F6"
        case 98: return "F7"
        case 100: return "F8"
        case 101: return "F9"
        case 109: return "F10"
        case 103: return "F11"
        case 111: return "F12"
        default:
            // The character the key types with nothing held, in the layout in use, whatever Shift or Option did to it:
            // ⇧⌘7 on a Danish keyboard is the 7 key, not the "/" Shift gives it, and the core process registers the key
            // that types the 7 (mac/Core/Hotkey/GoToHotkey.swift reads the same layout).
            guard let characters = unmodified(event.keyCode) ?? event.charactersIgnoringModifiers, characters.count == 1 else { return nil }
            return characters.uppercased()
        }
    }

    /// What `code` types with no modifier in the keyboard layout in use; nil where the layout cannot say.
    private static func unmodified(_ code: UInt16) -> String? {
        guard let source = TISCopyCurrentKeyboardLayoutInputSource()?.takeRetainedValue(),
              let property = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData)
        else { return nil }
        let data = Unmanaged<CFData>.fromOpaque(property).takeUnretainedValue()
        var dead: UInt32 = 0
        var length = 0
        var characters = [UniChar](repeating: 0, count: 4)
        let status = CFDataGetBytePtr(data).withMemoryRebound(to: UCKeyboardLayout.self, capacity: 1) { layout in
            UCKeyTranslate(
                layout, code, UInt16(kUCKeyActionDown), 0, UInt32(LMGetKbdType()),
                OptionBits(kUCKeyTranslateNoDeadKeysBit), &dead, characters.count, &length, &characters)
        }
        guard status == noErr, length == 1 else { return nil }
        return String(utf16CodeUnits: characters, count: 1)
    }
}

/// A Settings row that records a key: the core's words for what is kept, a button that waits for the next key press,
/// and Clear.
struct HotkeyField<Label: View>: View {
    let key: String
    let words: String
    let set: (String) -> Void
    @ViewBuilder let label: Label

    @State private var recording = false
    @State private var monitor: Any?

    var body: some View {
        LabeledContent {
            HStack {
                Text(recording ? "Press a key…" : words).foregroundStyle(.secondary)
                Button(recording ? "Cancel" : "Record") { recording ? stop() : start() }
                if !key.isEmpty, !recording {
                    Button("Clear") { set("") }
                }
            }
        } label: {
            label
        }
        .onDisappear { stop() }
    }

    private func start() {
        recording = true
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown]) { event in
            // Escape with nothing held gives the recording up; every other key is the person's answer.
            if event.keyCode == 53, event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty {
                stop()
                return nil
            }
            if let chord = KeyChord.text(of: event) { set(chord) } else { set("?") }
            stop()
            return nil
        }
    }

    private func stop() {
        recording = false
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}
#endif
