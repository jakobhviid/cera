// Drag and drop in Cera Contacts (docs/design/drag-and-drop.md, sections 6, 7 and 8), as GNOME's window does them
// (linux/cera/src/contacts/drops.rs, export.rs): a row dragged gives the contacts selected (that row alone when it is
// not among them) as one `.vcf` and as text, "Anna Berg <anna@example.com>" a line each, from the cards on this
// computer, and as Cera's own items, which Calendar's grid and a composer take (mac/Shared/Drag/); `.vcf` files dropped
// on the list are Import Contacts…, the core asking how many and in which account first; text dropped on it is a New
// Contact with its paste box filled. Cera's own contacts dragged back onto the list are neither. What everything is
// called and what a drop means are the core's.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI
import UniformTypeIdentifiers

extension ContactsModel {
    /// A list row as the start of a drag: the contacts selected where the row is among them, else that row alone.
    func dragProvider(_ key: String) -> NSItemProvider {
        let keys = selection.contains(key) && !selectedKeys.isEmpty ? selectedKeys : [key]
        guard editor == nil, let out = CeraDrag.out(.contacts, keys: keys) else { return NSItemProvider() }
        return CeraDrag.provider(out, type: .vCard)
    }

    /// The card a drag from `key`'s row shows: the first contact's name and the count, as the core words them.
    func dragCard(_ key: String) -> some View {
        let keys = selection.contains(key) && !selectedKeys.isEmpty ? selectedKeys : [key]
        let out = CeraDrag.out(.contacts, keys: keys)
        return DragCard(title: out?.title ?? "", badge: out?.badge)
    }

    /// What the list takes: files (`.vcf`s imported) and text (a New Contact from it), never Cera's own items.
    static let listDrops: [UTType] = [.ceraItems, .fileURL, .utf8PlainText, .plainText]

    /// A drop on the list: `.vcf` files imported, text made a New Contact. False where nothing was taken.
    func dropped(_ providers: [NSItemProvider]) -> Bool {
        guard editor == nil else { return false }
        if providers.contains(where: { $0.hasItemConformingToTypeIdentifier(UTType.ceraItems.identifier) }) { return false }
        let files = providers.filter { $0.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) }
        if !files.isEmpty {
            Task { @MainActor in
                var urls: [URL] = []
                for provider in files {
                    if let url = await Self.url(of: provider) { urls.append(url) }
                }
                if !urls.isEmpty { importFiles(urls) }
            }
            return true
        }
        guard let text = providers.first(where: { $0.canLoadObject(ofClass: NSString.self) }) else { return false }
        _ = text.loadObject(ofClass: NSString.self) { object, _ in
            guard let words = object as? String, !words.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else { return }
            Task { @MainActor in self.newContact(fromText: words) }
        }
        return true
    }

    /// New Contact with `text` in its paste box, as New Contact from Clipboard makes one.
    func newContact(fromText text: String) {
        guard editor == nil else { return }
        ask(.newFrom(name: "", address: "", pasted: text, account: hintAccount)) { [self] answer in openForm(answer) }
    }

    private static func url(of provider: NSItemProvider) async -> URL? {
        await withCheckedContinuation { done in
            _ = provider.loadObject(ofClass: NSURL.self) { object, _ in
                done.resume(returning: (object as? NSURL) as URL?)
            }
        }
    }
}

/// The contacts list as a drop target: files hovering over it say what the core makes of their names (only `.vcf` files
/// make contacts), the reason shown while they hover, and the drop is `dropped(_:)`'s.
struct ContactsListDrop: DropDelegate {
    let contacts: ContactsModel

    func validateDrop(info: DropInfo) -> Bool { info.hasItemsConforming(to: ContactsModel.listDrops) }

    func dropEntered(info: DropInfo) {
        let files = info.itemProviders(for: [.fileURL])
        guard !files.isEmpty else { return }
        Task { @MainActor in _ = CeraDrag.shared.files(await CeraDrag.fileNames(in: files), onto: .contactsList) }
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        DropProposal(operation: CeraDrag.shared.hint?.refused == true ? .forbidden : .copy)
    }

    func dropExited(info: DropInfo) { CeraDrag.shared.left() }

    func performDrop(info: DropInfo) -> Bool {
        let refused = CeraDrag.shared.hint?.refused == true
        CeraDrag.shared.left()
        if refused { return false }
        return contacts.dropped(info.itemProviders(for: ContactsModel.listDrops))
    }
}
#endif
