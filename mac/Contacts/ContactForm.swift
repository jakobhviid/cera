// The form that makes or changes a contact (docs/design/mac.md, 3.4): a sheet over the window, as Contacts.app's card
// turns into its form. The fields, what they hold and every word said of them are the core's (cera_core::contacts::form,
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

struct ContactFormSheet: View {
    @Bindable var contacts: ContactsModel
    @State private var more = false

    var body: some View {
        if let editor = contacts.editor {
            VStack(spacing: 0) {
                Text(editor.title).font(.headline).padding(.top, 16).padding(.bottom, 8)
                Form {
                    if editor.contact == nil, editor.accounts.count > 1 {
                        Picker("Account", selection: $contacts.editorAccount) {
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
                        TextField("Name", text: field(\.name))
                        DisclosureGroup("Name Parts", isExpanded: $more) {
                            TextField("Prefix", text: field(\.prefix))
                            TextField("First", text: field(\.first))
                            TextField("Middle", text: field(\.middle))
                            TextField("Last", text: field(\.last))
                            TextField("Suffix", text: field(\.suffix))
                        }
                    }
                    Section("Email") { Lines(values: lines(\.emails), add: "Add Email") }
                    Section("Phone") { Lines(values: lines(\.phones), add: "Add Phone") }
                    Section("Address") { Addresses(addresses: addresses) }
                    Section("Work") {
                        TextField("Title", text: field(\.title))
                        TextField("Role", text: field(\.role))
                        TextField("Company", text: field(\.organization))
                        TextField("Department", text: field(\.department))
                    }
                    Section("Dates") {
                        TextField("Birthday", text: field(\.birthday), prompt: Text("1815-12-10, or 12-10"))
                        TextField("Anniversary", text: field(\.anniversary))
                    }
                    Section("Website") { Lines(values: lines(\.websites), add: "Add Website") }
                    Section("Other") {
                        Lines(values: lines(\.nicknames), add: "Add Nickname")
                        TextField("Gender", text: field(\.gender))
                        Lines(values: lines(\.languages), add: "Add Language")
                        Lines(values: lines(\.timeZones), add: "Add Time Zone")
                    }
                    Section("Notes") {
                        TextEditor(text: field(\.notes)).frame(minHeight: 70).font(.body)
                    }
                }
                .formStyle(.grouped)
                if let problem = editor.problem {
                    Text(problem).foregroundStyle(.red).font(.callout).frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, 20).padding(.top, 4)
                }
                HStack {
                    Spacer()
                    Button("Cancel", role: .cancel) { contacts.cancelEditing() }.keyboardShortcut(.cancelAction)
                    Button("Save") { contacts.save() }.keyboardShortcut(.defaultAction).disabled(editor.saving)
                }
                .padding(16)
            }
            .frame(width: 520, height: 640)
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

    var body: some View {
        ForEach(values.indices, id: \.self) { at in
            HStack {
                TextField("", text: Binding(get: { at < values.count ? values[at] : "" }, set: { if at < values.count { values[at] = $0 } }))
                Button { values.remove(at: at) } label: { Image(systemName: "minus.circle") }
                    .buttonStyle(.borderless)
                    .accessibilityLabel("Remove")
            }
        }
        Button(add) { values.append("") }.buttonStyle(.borderless)
    }
}

private struct Addresses: View {
    @Binding var addresses: [AddressForm]

    var body: some View {
        ForEach(addresses.indices, id: \.self) { at in
            VStack(alignment: .leading) {
                TextField("Street", text: part(at, \.street))
                HStack {
                    TextField("Postal Code", text: part(at, \.postalCode))
                    TextField("City", text: part(at, \.city))
                }
                HStack {
                    TextField("Region", text: part(at, \.region))
                    TextField("Country", text: part(at, \.country))
                }
                Button("Remove Address", role: .destructive) { addresses.remove(at: at) }.buttonStyle(.borderless)
            }
        }
        Button("Add Address") { addresses.append(AddressForm(street: "", postalCode: "", city: "", region: "", country: "")) }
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
            Button("Choose Photo…") { choose() }
            if contacts.editor?.typed.picture != nil {
                Button("Remove Photo", role: .destructive) { contacts.editor?.typed.picture = nil }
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
                TextField("Name", text: Binding(get: { contacts.groupEditor?.name ?? "" }, set: { contacts.groupEditor?.name = $0 }))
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
                    Button("Cancel", role: .cancel) { contacts.groupEditor = nil }.keyboardShortcut(.cancelAction)
                    Button("Save") { contacts.saveGroup() }.keyboardShortcut(.defaultAction)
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
