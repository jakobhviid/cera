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

    /// Contacts dropped on `field`: their tokens, as the addresses typed there and finished make them.
    func droppedOnField(_ field: RecipientField, carried: [String]) {
        Task { @MainActor in
            guard let filed = await CeraDrag.shared.drop(carried, onto: .field(field: field)),
                  case .dropped(let then) = filed.answer,
                  case .tokens(let into, let words) = then else { return }
            let typed = typing[into] ?? ""
            typing[into] = typed.isEmpty ? words : "\(typed), \(words)"
            finish(into)
        }
    }
}

/// A recipient field as a target for Cera's contacts: outlined while they hover, the core's words in the passing line.
struct FieldDrop: DropDelegate {
    let model: ComposerModel
    let field: RecipientField
    @Binding var targeted: Bool

    func dropEntered(info: DropInfo) {
        let providers = info.itemProviders(for: [.ceraItems])
        Task { @MainActor in
            let carried = await CeraDrag.carried(in: providers)
            let operation = CeraDrag.shared.over(carried, onto: .field(field: field))
            targeted = !operation.isEmpty
        }
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        DropProposal(operation: CeraDrag.shared.hint?.refused == true ? .forbidden : .copy)
    }

    func dropExited(info: DropInfo) {
        targeted = false
        CeraDrag.shared.left()
    }

    func performDrop(info: DropInfo) -> Bool {
        targeted = false
        CeraDrag.shared.left()
        let providers = info.itemProviders(for: [.ceraItems])
        let (model, field) = (model, field)
        Task { @MainActor in
            let carried = await CeraDrag.carried(in: providers)
            if !carried.isEmpty { model.droppedOnField(field, carried: carried) }
        }
        return true
    }
}

#endif
