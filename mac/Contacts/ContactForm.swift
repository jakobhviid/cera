// The form that makes or changes a contact (docs/design/mac-revamp.md, "Cera Contacts"): the card turned into its form in
// place, as Contacts.app's card turns into its form. The fields, what they hold and every word said of them are the core's (cera_core::contacts::form,
// ContactsRequest::Form and ::Save): this file draws the fields and types into them, and the core reads them back,
// trims them, drops the empty ones and says what is wrong.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI
import UniformTypeIdentifiers

/// A form open: where it saves, the form as the core gave it (`shown`) and as it is now (`typed`).
struct Editor: Identifiable {
    let id = UUID()
    let title: String
    let account: String
    let contact: UInt64?
    let shown: ContactForm
    var typed: ContactForm
    let accounts: [ContactsAccount]
    /// What is wrong, or what could not be saved, in the core's words.
    var problem: String?
    var saving = false
    /// The account chosen in the picker for a new contact.
    var accountChosen: String?
    /// A new contact's paste box: its words from the core (none for a contact edited), and what is pasted in it.
    var paste: Note?
    var pastedText = ""
}

/// The card turned into its form, in place (Contacts.app's Edit and New Contact): Cancel and a prominent Done over the
/// fields, Escape cancels. Opened by Edit at the card's top trailing corner, by Edit Contact and by New Contact.
struct ContactFormView: View {
    @Bindable var contacts: ContactsModel
    @State private var more = false

    var body: some View {
        if let editor = contacts.editor {
            VStack(spacing: 0) {
                HStack {
                    Button(contacts.word(\.cancel), role: .cancel) { contacts.cancelEditing() }.keyboardShortcut(.cancelAction)
                    Spacer()
                    Text(editor.title).font(.headline)
                    Spacer()
                    Button(contacts.word(\.done)) { contacts.save() }
                        .buttonStyle(.borderedProminent)
                        .keyboardShortcut(.defaultAction)
                        .disabled(editor.saving)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                if let problem = editor.problem {
                    Text(problem).foregroundStyle(.red).font(.callout).frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 20).padding(.bottom, 4)
                }
                Form {
                    if editor.contact == nil, editor.accounts.count > 1 {
                        Picker(contacts.formWord(\.account), selection: $contacts.editorAccount) {
                            ForEach(editor.accounts, id: \.userId) { Text($0.label).tag($0.userId) }
                        }
                    }
                    // A new contact's paste box: the core reads the text into the fields below.
                    if editor.contact == nil, let paste = editor.paste {
                        Section(paste.title) {
                            TextEditor(text: Binding(get: { contacts.editor?.pastedText ?? "" },
                                                     set: { contacts.editor?.pastedText = $0; contacts.pasted($0) }))
                                .frame(minHeight: 56).font(.body)
                                .accessibilityLabel(paste.title)
                            Text(paste.words).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    Section {
                        PhotoWell(contacts: contacts)
                        TextField(contacts.formWord(\.name), text: field(\.name))
                        DisclosureGroup(contacts.formWord(\.nameParts), isExpanded: $more) {
                            TextField(contacts.formWord(\.prefix), text: field(\.prefix))
                            TextField(contacts.formWord(\.first), text: field(\.first))
                            TextField(contacts.formWord(\.middle), text: field(\.middle))
                            TextField(contacts.formWord(\.last), text: field(\.last))
                            TextField(contacts.formWord(\.suffix), text: field(\.suffix))
                        }
                    }
                    Section(contacts.formWord(\.email)) { Lines(values: lines(\.emails), add: contacts.formWord(\.addEmail), remove: contacts.formWord(\.remove)) }
                    Section(contacts.formWord(\.phone)) { Lines(values: lines(\.phones), add: contacts.formWord(\.addPhone), remove: contacts.formWord(\.remove)) }
                    Section(contacts.formWord(\.address)) { Addresses(contacts: contacts, addresses: addresses) }
                    Section(contacts.formWord(\.work)) {
                        TextField(contacts.formWord(\.jobTitle), text: field(\.title))
                        TextField(contacts.formWord(\.role), text: field(\.role))
                        TextField(contacts.formWord(\.company), text: field(\.organization))
                        TextField(contacts.formWord(\.department), text: field(\.department))
                    }
                    Section(contacts.formWord(\.dates)) {
                        TextField(contacts.formWord(\.birthday), text: field(\.birthday), prompt: Text(contacts.formWord(\.birthdayPrompt)))
                        TextField(contacts.formWord(\.anniversary), text: field(\.anniversary))
                    }
                    Section(contacts.formWord(\.website)) { Lines(values: lines(\.websites), add: contacts.formWord(\.addWebsite), remove: contacts.formWord(\.remove)) }
                    Section(contacts.formWord(\.other)) {
                        Lines(values: lines(\.nicknames), add: contacts.formWord(\.addNickname), remove: contacts.formWord(\.remove))
                        TextField(contacts.formWord(\.gender), text: field(\.gender))
                        Lines(values: lines(\.languages), add: contacts.formWord(\.addLanguage), remove: contacts.formWord(\.remove))
                        Lines(values: lines(\.timeZones), add: contacts.formWord(\.addTimeZone), remove: contacts.formWord(\.remove))
                    }
                    Section(contacts.formWord(\.notes)) {
                        TextEditor(text: field(\.notes)).frame(minHeight: 70).font(.body)
                    }
                }
                .formStyle(.grouped)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            // A contact being edited holds a restart for an update until the form is closed (ToCore::Editing).
            .editingHoldsRestart()
        }
    }

    private func field(_ path: WritableKeyPath<ContactForm, String>) -> Binding<String> {
        Binding(get: { contacts.editor?.typed[keyPath: path] ?? "" }, set: { contacts.editor?.typed[keyPath: path] = $0 })
    }

    private func lines(_ path: WritableKeyPath<ContactForm, [String]>) -> Binding<[String]> {
        Binding(get: { contacts.editor?.typed[keyPath: path] ?? [] }, set: { contacts.editor?.typed[keyPath: path] = $0 })
    }

    private var addresses: Binding<[AddressForm]> {
        Binding(get: { contacts.editor?.typed.addresses ?? [] }, set: { contacts.editor?.typed.addresses = $0 })
    }
}

/// A list of one-line fields, a new empty one added by its button.
private struct Lines: View {
    @Binding var values: [String]
    let add: String
    let remove: String

    var body: some View {
        ForEach(values.indices, id: \.self) { at in
            HStack {
                TextField("", text: Binding(get: { at < values.count ? values[at] : "" }, set: { if at < values.count { values[at] = $0 } }))
                Button { values.remove(at: at) } label: { Image(systemName: "minus.circle") }
                    .buttonStyle(.borderless)
                    .help(remove)
                    .accessibilityLabel(remove)
            }
        }
        Button(add) { values.append("") }.buttonStyle(.borderless)
    }
}

private struct Addresses: View {
    let contacts: ContactsModel
    @Binding var addresses: [AddressForm]

    var body: some View {
        ForEach(addresses.indices, id: \.self) { at in
            VStack(alignment: .leading) {
                TextField(contacts.formWord(\.street), text: part(at, \.street))
                HStack {
                    TextField(contacts.formWord(\.postalCode), text: part(at, \.postalCode))
                    TextField(contacts.formWord(\.city), text: part(at, \.city))
                }
                HStack {
                    TextField(contacts.formWord(\.region), text: part(at, \.region))
                    TextField(contacts.formWord(\.country), text: part(at, \.country))
                }
                Button(contacts.formWord(\.removeAddress), role: .destructive) { addresses.remove(at: at) }.buttonStyle(.borderless)
            }
        }
        Button(contacts.formWord(\.addAddress)) { addresses.append(AddressForm(street: "", postalCode: "", city: "", region: "", country: "")) }
            .buttonStyle(.borderless)
    }

    private func part(_ at: Int, _ path: WritableKeyPath<AddressForm, String>) -> Binding<String> {
        Binding(get: { at < addresses.count ? addresses[at][keyPath: path] : "" }, set: { if at < addresses.count { addresses[at][keyPath: path] = $0 } })
    }
}

/// The picture: chosen from a file, shrunk with the Mac's own image code to what the card holds (a JPEG of at most
/// 180 pixels a side), or taken away. The form carries it as a `data:` URI.
private struct PhotoWell: View {
    @Bindable var contacts: ContactsModel

    var body: some View {
        HStack {
            picture.frame(width: 64, height: 64).clipShape(Circle()).accessibilityHidden(true)
            Button(contacts.formWord(\.choosePhoto)) { choose() }
            if contacts.editor?.typed.picture != nil {
                Button(contacts.formWord(\.removePhoto), role: .destructive) { contacts.editor?.typed.picture = nil }
            }
        }
    }

    @ViewBuilder
    private var picture: some View {
        if let uri = contacts.editor?.typed.picture, let data = Self.bytes(of: uri), let image = NSImage(data: data) {
            Image(nsImage: image).resizable().scaledToFill()
        } else {
            ZStack {
                Circle().fill(.quaternary)
                Image(systemName: "person.fill").foregroundStyle(.secondary)
            }
        }
    }

    private func choose() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url, let image = NSImage(contentsOf: url),
              let jpeg = Self.shrunk(image) else { return }
        contacts.editor?.typed.picture = "data:image/jpeg;base64," + jpeg.base64EncodedString()
    }

    /// The picture's bytes, from the `data:` URI the form carries; none for a picture on the web, which is never loaded.
    static func bytes(of uri: String) -> Data? {
        guard uri.hasPrefix("data:"), let comma = uri.firstIndex(of: ",") else { return nil }
        return Data(base64Encoded: String(uri[uri.index(after: comma)...]))
    }

    /// `image` as a JPEG whose longest side is at most 180 pixels (`CONTACT_IMG_SIZE`, as Proton's web app writes it).
    static func shrunk(_ image: NSImage) -> Data? {
        guard let rep = image.representations.first else { return nil }
        let (width, height) = (CGFloat(rep.pixelsWide > 0 ? rep.pixelsWide : Int(image.size.width)),
                               CGFloat(rep.pixelsHigh > 0 ? rep.pixelsHigh : Int(image.size.height)))
        guard width > 0, height > 0 else { return nil }
        let scale = min(1, 180 / max(width, height))
        let (w, h) = (max(1, Int((width * scale).rounded())), max(1, Int((height * scale).rounded())))
        guard let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h, bitsPerSample: 8,
                                            samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                            colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0) else { return nil }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        NSColor.white.setFill()
        NSRect(x: 0, y: 0, width: w, height: h).fill()
        image.draw(in: NSRect(x: 0, y: 0, width: w, height: h), from: .zero, operation: .sourceOver, fraction: 1)
        NSGraphicsContext.restoreGraphicsState()
        return bitmap.representation(using: .jpeg, properties: [.compressionFactor: 0.85])
    }
}

/// A group's name and colour: its sheet.
struct GroupEditor: Identifiable {
    let id = UUID()
    let title: String
    let account: String
    /// The group's key, for one renamed.
    let group: String?
    var name: String
    var color: String
    let colours: [GroupColour]
    var problem: String?
}

struct GroupSheet: View {
    @Bindable var contacts: ContactsModel

    var body: some View {
        if let editor = contacts.groupEditor {
            VStack(alignment: .leading, spacing: 12) {
                Text(editor.title).font(.headline)
                TextField(contacts.formWord(\.name), text: Binding(get: { contacts.groupEditor?.name ?? "" }, set: { contacts.groupEditor?.name = $0 }))
                    .onSubmit { contacts.saveGroup() }
                LazyVGrid(columns: Array(repeating: GridItem(.fixed(26)), count: 10), spacing: 6) {
                    ForEach(editor.colours, id: \.hex) { colour in
                        Button {
                            contacts.groupEditor?.color = colour.hex
                        } label: {
                            Circle().fill(Color(groupHex: colour.hex)).frame(width: 20, height: 20)
                                .overlay { if colour.hex.caseInsensitiveCompare(editor.color) == .orderedSame { Image(systemName: "checkmark").font(.caption2.bold()).foregroundStyle(.white) } }
                        }
                        .buttonStyle(.plain)
                        .help(colour.words)
                        .accessibilityLabel(colour.words)
                    }
                }
                if let problem = editor.problem { Text(problem).foregroundStyle(.red).font(.callout) }
                HStack {
                    Spacer()
                    Button(contacts.word(\.cancel), role: .cancel) { contacts.groupEditor = nil }.keyboardShortcut(.cancelAction)
                    Button(contacts.word(\.save)) { contacts.saveGroup() }.keyboardShortcut(.defaultAction)
                }
            }
            .padding(20)
            .frame(width: 340)
        }
    }
}

extension Color {
    init(groupHex hex: String) {
        let value = hex.hasPrefix("#") ? UInt32(hex.dropFirst(), radix: 16) : nil
        let bits = value ?? 0x808080
        self.init(red: Double((bits >> 16) & 0xFF) / 255, green: Double((bits >> 8) & 0xFF) / 255, blue: Double(bits & 0xFF) / 255)
    }
}
#endif
