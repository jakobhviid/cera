// What the Contacts window does beyond editing one card (docs/design/mac.md, 3.4; ARCHITECTURE.md, "The Contacts app"):
// importing and exporting vCard files, merging and looking for duplicates, sharing a card as a code, putting several
// contacts in a group, the card's Encryption section, a new contact from pasted text, the list's pictures, and the
// facts Go To's commands are decided from. Every word, every count and every order is the core's
// (cera_core::remote::contacts_files, cera_core::contacts::words); this file holds the open panels, moves the files
// and shows the sheets. A file's bytes ride the request's tail and the answer's, never its words.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI
import UniformTypeIdentifiers

/// An import under way: what the core asked, the account chosen, and how far it is.
struct ImportSheet {
    let session: UInt64
    let question: Question
    let accounts: [ContactsAccount]
    var account: String
    var running = false
    /// Stop was asked: the next answer of the core ends the import where it is.
    var stopping = false
    var progress: String?
}

/// The sets of duplicates, with the sheet's words.
struct DuplicatesSheet {
    var title: String
    var words: String
    var sets: [DuplicateSet]
}

/// A card's code: the modules row by row, the quiet edge among them.
struct ShareSheet {
    let name: String
    let label: String
    let caption: String
    let side: Int
    let dark: [Bool]
    let note: Note?
}

/// The groups the selected contacts can join.
struct GroupsSheet {
    let keys: [String]
    let title: String
    let words: String
    let groups: [GroupChoice]
}

extension ContactsModel {
    // MARK: What the core decides Go To's commands from

    /// The contacts selected, in the list's order.
    var selectedKeys: [String] {
        rows.filter { selection.contains($0.key) && $0.kind == "contact" }.map(\.key)
    }

    /// What the window shows and has selected, for the commands Go To offers over it. The core decides which apply.
    var facts: ContactsFacts {
        ContactsFacts(selection: selectedKeys, place: place, sidebar: sidebarShown,
                      editing: editor != nil || groupEditor != nil, order: order, style: style)
    }

    /// The account of what the window shows: the group's, else the card's.
    var hintAccount: String? {
        place == "all" ? selected?.account : sidebar.first { $0.key == place }?.account
    }

    // MARK: A new contact from a name and an address, or from pasted text

    func newContactFromClipboard() {
        newContact(fromText: NSPasteboard.general.string(forType: .string) ?? "")
    }

    /// Add to Contacts… from another app: the new contact's form, in the account the person was met in (else the one
    /// the window hints).
    func addToContacts(name: String, address: String, account: String? = nil) {
        guard editor == nil else { return }
        ask(.newFrom(name: name, address: address, pasted: nil, account: account ?? hintAccount)) { [self] answer in openForm(answer) }
    }

    /// The paste box changed: the core reads the text into the fields.
    func pasted(_ text: String) {
        guard let form = editor?.typed else { return }
        ask(.paste(text: text, form: form)) { [self] answer in
            if case .pasted(let filled) = answer { editor?.typed = filled }
        }
    }

    // MARK: Pictures

    /// The pictures the store holds of the contacts in sight: asked once for the ones not asked about, the store only.
    func wantPictures(_ keys: [String]) {
        let new = keys.filter { !askedPictures.contains($0) }
        guard !new.isEmpty else { return }
        askedPictures.formUnion(new)
        ask(.pictures(keys: new)) { [self] answer in
            guard case .pictures(let found) = answer else { return }
            for picture in found {
                if let data = Data(base64Encoded: picture.picture), let image = NSImage(data: data) {
                    pictures[picture.key] = image
                }
            }
        }
    }

    /// The list changed: the pictures are asked for again where a row appears.
    func forgetPictures() {
        askedPictures = []
        pictures = pictures.filter { key, _ in rows.contains { $0.key == key } }
    }

    // MARK: Import

    func importContacts() {
        guard importing == nil else { return }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = ["vcf", "vcard"].compactMap { UTType(filenameExtension: $0) } + [.vCard]
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK, !panel.urls.isEmpty else { return }
        importFiles(panel.urls)
    }

    func importFiles(_ urls: [URL]) {
        var files: [ImportFile] = []
        var tail = Data()
        let limit = longestImportFile()
        for url in urls {
            let name = url.lastPathComponent
            do {
                let size = UInt64(try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0)
                // A file longer than the core reads is named, its bytes not sent.
                if size > limit {
                    files.append(ImportFile(name: name, length: size, unreadable: nil))
                    continue
                }
                let data = try Data(contentsOf: url)
                tail.append(data)
                files.append(ImportFile(name: name, length: UInt64(data.count), unreadable: nil))
            } catch {
                files.append(ImportFile(name: name, length: 0, unreadable: error.localizedDescription))
            }
        }
        Task { @MainActor in
            guard let client = ClientModel.shared.client else { return }
            let filed = await client.contactsFile(request: .importRead(files: files, hint: hintAccount), tail: tail)
            switch filed.answer {
            case .importAsk(let session, let question, let accounts):
                importing = ImportSheet(session: session, question: question, accounts: accounts,
                                        account: accounts.first?.userId ?? "")
            case .importNothing(let note): notice = note
            case .refused(let words, _): say(words)
            default: break
            }
        }
    }

    /// Import, in the account chosen: one request after another until the core says it ended.
    func startImport() {
        guard var open = importing, !open.running else { return }
        open.running = true
        importing = open
        stepImport(open.session, account: open.account)
    }

    private func stepImport(_ session: UInt64, account: String) {
        // Stop was asked: the core ends it where it is, what was made staying.
        let stop = importing?.stopping == true
        let request: ContactsRequest = stop ? .importStop(session: session, account: account)
                                            : .importRun(session: session, account: account)
        ask(request) { [self] answer in
            switch answer {
            case .importProgress(_, _, let words):
                guard importing?.session == session else { return }
                importing?.progress = words
                stepImport(session, account: account)
            case .importEnded(let said, _, let undo, let offer, let told, _):
                importing = nil
                canUndo = undo
                say(said)
                if let told { notice = told }
                if let offer {
                    // Its no (Not Now) ends the session the core kept for it, so nothing of the import is held until a
                    // restart.
                    asking = Asking(question: offer, yes: { [self] in
                        importing = ImportSheet(session: session, question: offer, accounts: [], account: account,
                                                running: true)
                        stepImport(session, account: account)
                    }, no: { [self] in
                        ask(.importCancel(session: session)) { _ in }
                    })
                }
            case .refused(let words, _):
                importing = nil
                say(words)
            default:
                importing = nil
            }
        }
    }

    func stopImport() {
        importing?.stopping = true
    }

    func cancelImport() {
        guard let open = importing, !open.running else { return }
        importing = nil
        ask(.importCancel(session: open.session)) { _ in }
    }

    // MARK: Export

    /// Export the contacts selected, or all where none is.
    func exportContacts() {
        let keys = selectedKeys.isEmpty ? rows.filter { $0.kind == "contact" }.map(\.key) : selectedKeys
        ask(.exportName(keys: keys)) { [self] answer in
            switch answer {
            case .exportName(let name, _):
                let panel = NSSavePanel()
                panel.nameFieldStringValue = name
                panel.allowedContentTypes = [.vCard]
                guard panel.runModal() == .OK, let url = panel.url else { return }
                writeExport(keys: keys, to: url)
            case .refused(let words, _): say(words)
            default: break
            }
        }
    }

    private func writeExport(keys: [String], to url: URL) {
        Task { @MainActor in
            guard let client = ClientModel.shared.client else { return }
            let filed = await client.contactsFile(request: .export(keys: keys, file: url.lastPathComponent), tail: Data())
            switch filed.answer {
            case .exported(_, let said, let told):
                if !filed.file.isEmpty {
                    do { try filed.file.write(to: url, options: .atomic) } catch {
                        say(error.localizedDescription)
                        return
                    }
                }
                if let said { say(said) }
                if let told { notice = told }
            case .refused(let words, _): say(words)
            default: break
            }
        }
    }

    // MARK: Merge and duplicates

    /// Merge the contacts selected into the first of them; the core asks first.
    func mergeSelected() {
        merge([selectedKeys])
    }

    func merge(_ sets: [[String]], fromSheet: Bool = false) {
        guard sets.contains(where: { $0.count > 1 }) else { return }
        ask(.merge(sets: sets, asked: false, style: style)) { [self] answer in
            switch answer {
            case .ask(let question):
                asking = Asking(question: question) { [self] in
                    ask(.merge(sets: sets, asked: true, style: style)) { [self] done in
                        merged(done, sets: sets, fromSheet: fromSheet)
                    }
                }
            default:
                merged(answer, sets: sets, fromSheet: fromSheet)
            }
        }
    }

    /// A merge answered: said as every change is, and the sets it made one taken off the sheet (the store changes a
    /// moment later; asking the core again at once would show them still).
    private func merged(_ answer: ContactsAnswer, sets: [[String]], fromSheet: Bool) {
        answered(answer)
        guard fromSheet, case .done = answer else { return }
        duplicates?.sets.removeAll { sets.contains($0.keys) }
        if duplicates?.sets.isEmpty == true { duplicates = nil }
    }

    func lookForDuplicates() {
        ask(.duplicates) { [self] answer in
            guard case .duplicates(let title, let words, let sets, let empty) = answer else {
                if case .refused(let said, _) = answer { say(said) }
                return
            }
            if let empty {
                duplicates = nil
                notice = empty
            } else {
                duplicates = DuplicatesSheet(title: title, words: words, sets: sets)
            }
        }
    }

    // MARK: Share

    func shareSelected() {
        guard let key = selected?.key else { return }
        ask(.share(key: key)) { [self] answer in
            switch answer {
            case .shared(let name, let label, let caption, let side, let dark, let note):
                if side == 0 {
                    notice = note
                } else {
                    sharing = ShareSheet(name: name, label: label, caption: caption, side: Int(side), dark: dark, note: note)
                }
            case .refused(let words, _): say(words)
            default: break
            }
        }
    }

    // MARK: Add to Group for the contacts selected

    func addSelectedToGroup() {
        let keys = selectedKeys
        guard !keys.isEmpty else { return }
        ask(.groups(keys: keys, style: style)) { [self] answer in
            switch answer {
            case .groups(let title, let words, let groups):
                choosingGroup = GroupsSheet(keys: keys, title: title, words: words, groups: groups)
            case .refused(let words, _): say(words)
            default: break
            }
        }
    }

    func add(_ keys: [String], toGroup group: String) {
        choosingGroup = nil
        ask(.addToGroup(keys: keys, group: group)) { [self] answer in answered(answer) }
    }

    // MARK: The card's Encryption section

    func changeEncryption(address: String, _ change: EncryptionAsk, file: Data = Data()) {
        guard let key = selected?.key else { return }
        Task { @MainActor in
            guard let client = ClientModel.shared.client else { return }
            let filed = await client.contactsFile(request: .encryption(key: key, address: address, change: change), tail: file)
            answered(filed.answer)
        }
    }

    func importKey(address: String) {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = ["asc", "gpg", "pgp", "key"].compactMap { UTType(filenameExtension: $0) } + [.data]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        let size = UInt64((try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0)
        // A file no key can be: the core says so in its words, the bytes not sent.
        let bytes = size > longestKeyFile() ? Data() : ((try? Data(contentsOf: url)) ?? Data())
        changeEncryption(address: address, .pinKey, file: bytes)
    }

    /// What a control of the Encryption section does: the core's name for the act and the row it is on.
    func encryptionAct(_ act: String, _ row: CardRow, on: Bool? = nil) {
        guard let address = row.address else { return }
        switch act {
        case "remove-key": changeEncryption(address: address, .removeKey(fingerprint: row.value))
        case "encrypt": changeEncryption(address: address, .encrypt(on: on ?? false))
        case "sign": changeEncryption(address: address, .sign(on: on ?? false))
        case "scheme-mime": changeEncryption(address: address, .scheme(mime: true))
        case "scheme-inline": changeEncryption(address: address, .scheme(mime: false))
        case "import-key": importKey(address: address)
        default: ClientModel.shared.note("an Encryption act this build does not know: \(act)")
        }
    }

    // MARK: Commands on the card

    /// The first address on the card shown, for New Message to and Copy Address.
    var firstAddress: String {
        card.first { $0.kind == "line" && $0.acts.contains("new-message") }?.value ?? ""
    }

    /// New Message on the card: a composer in Cera Mail to `address` (the card's first), from the contact's account.
    func newMessageToSelected(_ address: String? = nil) {
        let address = address ?? firstAddress
        guard !address.isEmpty, let account = selected?.account else { return }
        ClientModel.shared.show(.mail, route: .newMessageTo(account: account, to: [address], subject: ""))
    }

    /// New Event With… on the card: the new event's card in Cera Calendar with the contact invited, in their account.
    func newEventWithSelected() {
        let address = firstAddress
        guard !address.isEmpty, let contact = selected else { return }
        ClientModel.shared.show(.calendar, route: .newEventWith(name: contact.title, address: address, account: contact.account))
    }

    /// Show Mail in the menus: Cera Mail's search for the contact shown, as the card's Show Mail carries it (the core's).
    func showMailOfSelected() {
        guard let route = card.first(where: { $0.kind == "action" && $0.acts.contains("show-mail") })?.route else { return }
        ClientModel.shared.show(.mail, route: route)
    }

    func copyAddress() {
        let address = firstAddress
        guard !address.isEmpty else { return }
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(address, forType: .string)
    }
}
#endif
