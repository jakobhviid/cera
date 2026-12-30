// A composer window (docs/design/mac.md, 3.2): From, To, Cc, Bcc and Subject as Mail has them, the text, the files,
// and at the foot the trash and the draft's state as one group at the far left, apart from the formatting tools
// (maintainer, 2026-12-30). The toolbar: Send with Schedule Send's choices in its menu, Attach, Password and
// Expiration. Every word, choice and rule is the core's (ComposerModel); this view draws them. The inline reply in
// the Mail window's conversation hosts `ComposerView` too.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import SwiftUI

/// A composer window's scene content: the model of its key, opened on appearing, closed with the window.
struct ComposerWindow: View {
    let key: ComposerKey

    var body: some View {
        let model = Composers.shared.model(for: key)
        ComposerView(model: model)
            .frame(minWidth: 560, minHeight: 420)
            .background(WindowReader { model.window = $0 })
            .navigationTitle(model.state?.windowTitle ?? "New Message")
            .onAppear { model.open() }
            .onDisappear { model.closed() }
    }
}

struct ComposerView: View {
    @Bindable var model: ComposerModel

    var body: some View {
        if let refusal = model.refusal {
            ContentUnavailableView(refusal, systemImage: "envelope.badge.shield.half.filled")
        } else if let state = model.state {
            VStack(spacing: 0) {
                Head(model: model, state: state)
                Divider()
                if let line = state.expiryLine { InfoLine(symbol: "hourglass", words: line) }
                if let line = state.passwordLine { InfoLine(symbol: "lock.fill", words: line) }
                BodyTextView(text: model.text)
                    .onAppear { wire(model) }
                if !state.files.isEmpty { Files(model: model, files: state.files) }
                Divider()
                Foot(model: model, state: state)
            }
            .toolbar { Tools(model: model, state: state) }
            .sheet(isPresented: $model.passwordShown) { PasswordSheet(model: model, state: state) }
            .sheet(item: $model.picking) { picking in TimeSheet(model: model, picking: picking) }
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func wire(_ model: ComposerModel) {
        model.text.askLink = { [weak model] in
            guard let model else { return }
            let alert = NSAlert()
            alert.messageText = "Add Link"
            alert.informativeText = "A web address, or an email address."
            let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 280, height: 24))
            alert.accessoryView = field
            alert.addButton(withTitle: "Add Link")
            alert.addButton(withTitle: "Cancel")
            alert.window.initialFirstResponder = field
            if alert.runModal() == .alertFirstButtonReturn { model.link(field.stringValue) }
        }
        model.text.dropped = { [weak model] urls, inline in model?.attach(urls, inline: inline) }
    }
}

extension TimePicking: @retroactive Identifiable {
    public var id: String { purpose }
}

/// The header's rows: From where there is a choice, To, Cc, Bcc once shown, Subject.
private struct Head: View {
    @Bindable var model: ComposerModel
    let state: ComposerState

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            if !state.senders.isEmpty {
                Row(label: "From") { FromMenu(model: model, state: state) }
                Divider().padding(.leading, 70)
            }
            Row(label: "To") { RecipientsLine(model: model, field: .to) }
            Divider().padding(.leading, 70)
            Row(label: "Cc") { RecipientsLine(model: model, field: .cc) }
            if model.bccShown {
                Divider().padding(.leading, 70)
                Row(label: "Bcc") { RecipientsLine(model: model, field: .bcc) }
            }
            Divider().padding(.leading, 70)
            Row(label: "Subject") {
                TextField("", text: $model.subject)
                    .textFieldStyle(.plain)
                    .accessibilityLabel("Subject")
                    .onChange(of: model.subject) { model.typed() }
            }
        }
        .zIndex(1)
        // Show Bcc (⌥⌘B), as Mail's.
        .background {
            Button("Show Bcc") { model.bccShown.toggle() }
                .keyboardShortcut("b", modifiers: [.command, .option])
                .hidden()
        }
    }
}

private struct Row<Content: View>: View {
    let label: String
    @ViewBuilder let content: Content

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text(label).foregroundStyle(.secondary).frame(width: 62, alignment: .trailing)
            content.frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
    }
}

/// From: every address of every account, under its account's label where there are two or more.
private struct FromMenu: View {
    let model: ComposerModel
    let state: ComposerState

    var body: some View {
        let groups = Dictionary(grouping: state.senders, by: { $0.group ?? "" })
        let order = state.senders.reduce(into: [String]()) { order, sender in
            if !order.contains(sender.group ?? "") { order.append(sender.group ?? "") }
        }
        let current = state.senders.first { $0.account == state.account && $0.email == state.sender }
        Menu(current?.shown ?? state.sender) {
            ForEach(order, id: \.self) { group in
                Section(group) {
                    ForEach(groups[group] ?? [], id: \.email) { sender in
                        Button(sender.shown) { model.from(sender) }
                    }
                }
            }
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .accessibilityLabel("From")
    }
}

/// A line of the draft's extras: its expiry, its password.
private struct InfoLine: View {
    let symbol: String
    let words: String

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: symbol).foregroundStyle(.secondary).accessibilityHidden(true)
            Text(words).font(.callout).foregroundStyle(.secondary)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(.quaternary.opacity(0.4))
    }
}

/// The files under the text, each a chip: its name, size and state, × to take it off, Retry where it failed.
private struct Files: View {
    let model: ComposerModel
    let files: [ComposerFile]

    var body: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 6) {
                ForEach(files, id: \.id) { file in
                    HStack(spacing: 4) {
                        Image(systemName: symbol(file)).foregroundStyle(colour(file)).accessibilityHidden(true)
                        Text(file.name).lineLimit(1)
                        Text(file.size).foregroundStyle(.secondary)
                        if file.look == "failed" {
                            Button("Retry") { model.retry(file) }.buttonStyle(.link)
                        }
                        Button {
                            model.detach(file)
                        } label: {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Remove \(file.name)")
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(Capsule().fill(.quaternary))
                    .help(file.tip ?? file.name)
                    .accessibilityElement(children: .combine)
                }
            }
            .padding(8)
        }
    }

    private func symbol(_ file: ComposerFile) -> String {
        switch file.look {
        case "waiting", "uploading": "arrow.up.circle"
        case "offline": "wifi.slash"
        case "failed": "exclamationmark.triangle.fill"
        default: file.publicKey ? "key" : "doc"
        }
    }

    private func colour(_ file: ComposerFile) -> Color { file.look == "failed" ? .orange : .secondary }
}

/// The foot: the trash and the draft's state as one group at the far left, then the formatting tools apart.
private struct Foot: View {
    let model: ComposerModel
    let state: ComposerState

    var body: some View {
        HStack(spacing: 4) {
            HStack(spacing: 6) {
                Button {
                    model.discard()
                } label: {
                    Image(systemName: "trash")
                }
                .buttonStyle(.borderless)
                .help("Discard Draft (⌘⌫)")
                .accessibilityLabel("Discard Draft")
                .keyboardShortcut(.delete, modifiers: .command)
                if !state.saved.isEmpty {
                    if state.problem {
                        Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                            .accessibilityHidden(true)
                    }
                    Text(state.saved).font(.callout).foregroundStyle(.secondary).lineLimit(1)
                        .truncationMode(.tail)
                        .layoutPriority(-1)
                }
            }
            Spacer(minLength: 24)
            if !state.plain { FormatTools(text: model.text) }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background {
            // ⌘S saves now (drafts also save as one types); ⇧⌘T Plain Text or Rich.
            Button("Save Now") { model.saveNow() }.keyboardShortcut("s", modifiers: .command).hidden()
            // Send: ⌘Return (Mimestream's, Spark's) and ⇧⌘D (Mail's), held while the core says it cannot.
            Button("Send") { model.send() }.keyboardShortcut(.return, modifiers: .command).hidden()
                .disabled(!state.canSend)
            Button("Send") { model.send() }.keyboardShortcut("d", modifiers: [.command, .shift]).hidden()
                .disabled(!state.canSend)
            Button("Plain Text or Rich") { model.format(plain: !state.plain) }
                .keyboardShortcut("t", modifiers: [.command, .shift]).hidden()
        }
    }
}

/// Bold, Italic, Underline, Strikethrough, the lists, Link… and Remove Formatting, on the text view.
private struct FormatTools: View {
    let text: BodyText

    var body: some View {
        HStack(spacing: 2) {
            tool("bold", "Bold (⌘B)", key: "b", modifiers: .command) { text.toggleTrait(.bold) }
            tool("italic", "Italic (⌘I)", key: "i", modifiers: .command) { text.toggleTrait(.italic) }
            tool("underline", "Underline (⌘U)", key: "u", modifiers: .command) { text.toggle(.underlineStyle) }
            tool("strikethrough", "Strikethrough (⇧⌘X)", key: "x", modifiers: [.command, .shift]) { text.toggle(.strikethroughStyle) }
            Divider().frame(height: 16)
            tool("list.number", "Numbered List (⇧⌘7)", key: "7", modifiers: [.command, .shift]) { text.list(ordered: true) }
            tool("list.bullet", "Bulleted List (⇧⌘8)", key: "8", modifiers: [.command, .shift]) { text.list(ordered: false) }
            tool("decrease.indent", "Outdent (⇧Tab)") { text.deeper(-1) }
            tool("increase.indent", "Indent (Tab)") { text.deeper(1) }
            Divider().frame(height: 16)
            tool("link", "Add Link… (⌘K)", key: "k", modifiers: .command) { text.askLink?() }
            tool("textformat", "Remove Formatting (⇧⌘Y)", key: "y", modifiers: [.command, .shift]) { text.plainSelection() }
        }
    }

    @ViewBuilder
    private func tool(_ symbol: String, _ help: String, key: KeyEquivalent? = nil, modifiers: EventModifiers = [],
                      _ act: @escaping () -> Void) -> some View {
        let button = Button {
            // A key acts only while the text has the focus (⌘B in Subject bolds nothing); a click gives it the focus.
            if NSApp.currentEvent?.type == .keyDown {
                guard text.window?.firstResponder === text else { return }
            } else {
                text.window?.makeFirstResponder(text)
            }
            act()
        } label: {
            Image(systemName: symbol)
        }
        .buttonStyle(.borderless)
        .help(help)
        .accessibilityLabel(String(help.prefix(while: { $0 != "(" })).trimmingCharacters(in: .whitespaces))
        if let key { button.keyboardShortcut(key, modifiers: modifiers) } else { button }
    }
}

/// The toolbar: Send with Schedule Send's choices in its menu, then Attach, Password and Expiration.
private struct Tools: ToolbarContent {
    let model: ComposerModel
    let state: ComposerState

    var body: some ToolbarContent {
        ToolbarItem(placement: .primaryAction) {
            Menu {
                Section("Schedule Send") {
                    ForEach(state.schedule, id: \.words) { offer in
                        Button(offer.words) { model.choose(offer) }
                    }
                }
                Section {
                    ForEach(state.menu.filter { $0.act == "public-key" }, id: \.words) { offer in
                        Toggle(offer.words, isOn: Binding(get: { offer.checked }, set: { _ in model.choose(offer) }))
                    }
                }
            } label: {
                Label("Send", systemImage: "paperplane")
            } primaryAction: {
                model.send()
            }
            .disabled(!state.canSend)
            .help(state.sendTip)
        }
        ToolbarItemGroup(placement: .secondaryAction) {
            Button {
                model.chooseFiles()
            } label: {
                Label("Attach Files…", systemImage: "paperclip")
            }
            .help("Attach Files… (⇧⌘A)")
            .keyboardShortcut("a", modifiers: [.command, .shift])
            Button {
                model.openPassword()
            } label: {
                Label("Password", systemImage: state.password ? "lock.fill" : "lock")
            }
            .help(state.passwordTip)
            Menu {
                ForEach(state.expiration, id: \.words) { offer in
                    if offer.section > 0 { Divider() }
                    Toggle(offer.words, isOn: Binding(get: { offer.checked }, set: { _ in model.choose(offer) }))
                }
            } label: {
                Label(state.expiryButton ?? "Expiration", systemImage: "hourglass")
            }
            .help(state.expiryButton ?? "Expiration")
            Menu {
                ForEach(Array(groups(state.menu).enumerated()), id: \.offset) { at, offers in
                    if at > 0 { Divider() }
                    ForEach(offers, id: \.words) { offer in
                        if offer.act == "format" || offer.act == "public-key" {
                            Toggle(offer.words, isOn: Binding(get: { offer.checked }, set: { _ in model.choose(offer) }))
                        } else {
                            Button(offer.words, role: offer.act == "delete-draft" ? .destructive : nil) {
                                model.choose(offer)
                            }
                        }
                    }
                }
            } label: {
                Label("More", systemImage: "ellipsis.circle")
            }
        }
    }

    private func groups(_ offers: [ComposerOffer]) -> [[ComposerOffer]] {
        Dictionary(grouping: offers, by: \.section).sorted { $0.key < $1.key }.map(\.value)
    }
}

/// Protect with Password…: the password twice, its hint, what recipients outside Proton get, and Set once the core
/// says it may.
private struct PasswordSheet: View {
    let model: ComposerModel
    let state: ComposerState
    @State private var password = ""
    @State private var again = ""
    @State private var hint = ""

    var body: some View {
        Form {
            Text(state.passwordAbout).fixedSize(horizontal: false, vertical: true)
            SecureField("Password", text: $password)
            SecureField("Repeat", text: $again)
            TextField("Hint (optional)", text: $hint)
            Text(model.passwordWords).font(.callout).foregroundStyle(model.passwordAllowed ? Color.secondary : .orange)
        }
        .formStyle(.grouped)
        .frame(width: 420)
        .onChange(of: password) { check() }
        .onChange(of: again) { check() }
        .toolbar {
            ToolbarItem(placement: .cancellationAction) { Button("Cancel") { model.passwordShown = false } }
            if state.password {
                ToolbarItem(placement: .destructiveAction) { Button("Remove Password") { model.removePassword() } }
            }
            ToolbarItem(placement: .confirmationAction) {
                Button("Set") { model.setPassword(password, again, hint: hint) }.disabled(!model.passwordAllowed)
            }
        }
    }

    private func check() { model.checkPassword(password, again, hint: hint) }
}

/// Schedule Send's and Expiration's Custom…: a date and a time, what the core says of it, and the core's Accept.
private struct TimeSheet: View {
    let model: ComposerModel
    let picking: TimePicking
    @State private var chosen = Date()

    var body: some View {
        Form {
            Text(picking.heading).font(.headline)
            DatePicker("Date", selection: $chosen, displayedComponents: [.date, .hourAndMinute])
                .datePickerStyle(.graphical)
            Text(model.pickedWords).font(.callout).foregroundStyle(model.pickedAllowed ? Color.secondary : .orange)
        }
        .formStyle(.grouped)
        .frame(width: 380)
        .onAppear { chosen = Date(timeIntervalSince1970: TimeInterval(picking.suggested)) }
        .onChange(of: chosen) { model.pick(seconds) }
        .toolbar {
            ToolbarItem(placement: .cancellationAction) { Button("Cancel") { model.picking = nil } }
            ToolbarItem(placement: .confirmationAction) {
                Button(picking.accept) { model.picked(seconds) }.disabled(!model.pickedAllowed)
            }
        }
    }

    private var seconds: UInt64 { UInt64(max(0, chosen.timeIntervalSince1970)) }
}

/// The NSWindow a view is in, for the model to close it when the core says the composer is gone.
private struct WindowReader: NSViewRepresentable {
    let found: (NSWindow?) -> Void

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        DispatchQueue.main.async { [weak view] in found(view?.window) }
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        if view.window != nil { found(view.window) }
    }
}
#endif
