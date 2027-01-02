// A message's head and an attachment's card dragged out of the conversation (docs/design/drag-and-drop.md, section 8), as
// GNOME's conversation does them: the head gives the message as an `.eml` (Cera's item for a composer as well, and its
// words as text), written only when an app asks for it; the card gives its file, fetched when asked, as Save does. What
// is given, its name and why a message does not go out (an expiring message, a draft) are the core's
// (`cera_core::remote::drag`); the file is Proton's attachment read through the core as Save reads it.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import SwiftUI
import UniformTypeIdentifiers

extension ConversationModel {
    /// The message `card` as the start of a drag from its head: the core says what it gives.
    func headProvider(_ card: MessageCard) -> NSItemProvider {
        guard let out = CeraDrag.out(.messages, keys: [card.key]) else { return NSItemProvider() }
        return CeraDrag.provider(out, type: .emailMessage)
    }

    /// The file `file` of `card` as the start of a drag from its card: fetched from the core once an app asks for it.
    func fileProvider(_ card: MessageCard, _ file: FileCard) -> NSItemProvider {
        let provider = NSItemProvider()
        let type = UTType(mimeType: file.mime) ?? UTType(filenameExtension: (file.name as NSString).pathExtension) ?? .data
        // The system gives a file the type's extension itself (seen on a VM: "invite.ics" dropped in Finder as
        // "invite.ics.ics"), so the name goes without it when its extension is one of the type's.
        let name = file.name as NSString
        let own = type.tags[.filenameExtension]?.contains { $0.caseInsensitiveCompare(name.pathExtension) == .orderedSame } ?? false
        provider.suggestedName = own ? name.deletingPathExtension : file.name
        let (message, number) = (card.id, file.id)
        provider.registerFileRepresentation(forTypeIdentifier: type.identifier, fileOptions: [], visibility: .all) { [weak self] handler in
            let done = Handed(handler)
            Task { @MainActor in
                if let (url, _) = await self?.file(message, number) {
                    done.value(url, false, nil)
                } else {
                    done.value(nil, false, DragFailed(words: "The file could not be read"))
                }
            }
            return nil
        }
        return provider
    }
}
#endif
