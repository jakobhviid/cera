// Cera's items dropped on a composer (docs/design/drag-and-drop.md, sections 3 and 4), as GNOME's composer takes them
// (linux/cera/src/composer/mod.rs, recipients.rs): contacts on To, Cc or Bcc become its tokens; rows of Cera Mail's list
// on the text are attached, an `.eml` each message (a conversation's every message but its drafts); an event of Cera
// Calendar's adds its details at the drop point and attaches its `.ics`. What each means, and the words while it
// hovers, are the core's (`cera_core::remote::drag`); the files are made by the core and attached as dropped files are.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import SwiftUI
import UniformTypeIdentifiers

extension ComposerModel {
    /// Cera's items dropped on the text: attached, an event's details inserted at the caret first.
    func droppedOnText(_ carried: [String]) {
        Task { @MainActor in
            guard let filed = await CeraDrag.shared.drop(carried, onto: .composer),
                  case .dropped(let then) = filed.answer,
                  case .attach(let names, let sizes, let words, let said) = then else { return }
            if let words, !words.isEmpty {
                text.insertText(words + "\n", replacementRange: text.selectedRange())
            }
            attach(names: names, sizes: sizes, tail: filed.file)
            NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested,
                                 userInfo: [.announcement: said, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
        }
    }

    /// The field `field` of this composer as a target for contacts and tokens.
    func tokenField(_ field: RecipientField) -> DropOnto {
        .tokenField(composer: composer ?? 0, field: field)
    }

    /// Contacts dropped on `field` become its tokens, as the addresses typed there and finished make them; a token
    /// dropped on it from another field of this composer moves here (⌥ copies), from another composer's is copied: the core
    /// says which, and what the token writes.
    func droppedOnField(_ field: RecipientField, carried: [String], modifier: DragModifier) {
        Task { @MainActor in
            guard let filed = await CeraDrag.shared.drop(carried, onto: tokenField(field), modifier: modifier),
                  case .dropped(let then) = filed.answer else { return }
            switch then {
            case .tokens(let into, let words):
                let typed = typing[into] ?? ""
                typing[into] = typed.isEmpty ? words : "\(typed), \(words)"
                finish(into)
            case .move(_, let from, let at, let to):
                move(from, at: Int(at), to: to)
            default:
                break
            }
        }
    }

    /// The token `at` of `field` as the start of a drag: its own text, and Cera's item for the composer's other fields.
    /// Begun by AppKit (`dragSource`), its pasteboard item written by `CeraDrag.writers`: SwiftUI's `onDrag` provider
    /// trips AppKit's `NSFilePromiseReceiver` on the drop in this process.
    func dragToken(_ field: RecipientField, at: Int, _ token: RecipientToken) -> DragOut? {
        guard let composer else { return nil }
        // A field being edited would take the token dropped on it as typed words: none is edited while it is carried.
        for other in Composers.shared.models.values { other.blurFields() }
        return CeraDrag.out(.recipients, keys: [dragRecipientKey(composer: composer, field: field, at: UInt32(at), text: token.copy)])
    }
}

#endif
