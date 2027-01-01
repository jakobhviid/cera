// A composer window (docs/design/mac.md, 3.2): From, To, Cc, Bcc and Subject as Mail has them, the text, the files,
// and at the foot the trash and the draft's state as one group at the far left, apart from the formatting tools
// (maintainer, 2026-12-30). The toolbar: Send with Schedule Send's choices in its menu, Attach, Password and
// Expiration. Every word, choice and rule is the core's (ComposerModel); this view draws them. `InlineReply` draws the
// same model as a card (the inline reply of a conversation, a draft written in the pane): its fields folded to one
// line with Pop Out beside them, and the bottom bar carrying what the toolbar carries in a window.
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
            .overlay(alignment: .bottom) { DragHintLine() }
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
            .composerSheets(model, state)
            // Escape in a field or the subject closes the window too, as in the text (the core's rule).
            .onExitCommand { model.escape() }
            .onChange(of: model.focusing, initial: true) { _, now in
                // A reply in a window begun, or asked for again, takes the focus in its text.
                guard now > 0 else { return }
                DispatchQueue.main.async { model.text.window?.makeFirstResponder(model.text) }
            }
        } else {
            ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }
}

extension View {
    /// A key that acts only while `live`: a button stays pressable by the pointer either way.
    @ViewBuilder
    func keyWhen(_ key: KeyEquivalent, _ modifiers: EventModifiers, live: Bool) -> some View {
        if live { keyboardShortcut(key, modifiers: modifiers) } else { self }
    }

    /// The password's sheet and the time dialog of a composer, over whichever window shows it.
    func composerSheets(_ model: ComposerModel, _ state: ComposerState) -> some View {
        modifier(ComposerSheets(model: model, state: state))
    }
}

private struct ComposerSheets: ViewModifier {
    @Bindable var model: ComposerModel
    let state: ComposerState

    func body(content: Content) -> some View {
        content
            .sheet(isPresented: $model.passwordShown) { PasswordSheet(model: model, state: state) }
            .sheet(item: $model.picking) { picking in TimeSheet(model: model, picking: picking) }
            .sheet(item: $model.freeWeek) { week in FreeTimesSheet(model: model, week: week) }
    }
}

/// What the text view calls for: Add Link…'s question, and files dropped on it.
@MainActor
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
    model.text.droppedItems = { [weak model] carried in model?.droppedOnText(carried) }
}

extension TimePicking: @retroactive Identifiable {
    public var id: String { purpose }
}

extension FreeWeek: @retroactive Identifiable {
    public var id: String { title }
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
                        Text(file.title).lineLimit(1)
                        // The sender's own key is a few kilobytes: its size says nothing, and stays in the tooltip.
                        if !file.publicKey { Text(file.size).foregroundStyle(.secondary) }
                        switch file.look {
                        case "waiting", "uploading":
                            ProgressView().controlSize(.small).scaleEffect(0.7).frame(width: 14, height: 14)
                                .accessibilityHidden(true)
                        case "offline":
                            Image(systemName: "wifi.slash").foregroundStyle(.secondary).accessibilityHidden(true)
                        case "failed":
                            Button("Retry") { model.retry(file) }.buttonStyle(.link)
                        default: EmptyView()
                        }
                        Button {
                            model.detach(file)
                        } label: {
                            Image(systemName: "xmark.circle.fill").foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel("Remove \(file.title)")
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(Capsule().fill(.quaternary))
                    .help(file.tip ?? file.name)
                    .accessibilityElement(children: .combine)
                    .accessibilityLabel(file.spoken)
                }
            }
            .padding(8)
        }
    }

    /// The file's own picture (a key for the sender's public key, D-0032), a warning where it failed; where it stands
    /// while it goes is said after its name.
    private func symbol(_ file: ComposerFile) -> String {
        if file.look == "failed" { return "exclamationmark.triangle.fill" }
        return file.publicKey ? "key.fill" : "doc"
    }

    private func colour(_ file: ComposerFile) -> Color { file.look == "failed" ? .orange : .secondary }
}

/// The foot: the trash and the draft's state as one group at the far left, then the formatting tools apart; in a card,
/// the card having no toolbar, Attach, Password, Expiration and the "…" menu, and Send at the end.
private struct Foot: View {
    let model: ComposerModel
    let state: ComposerState
    var card = false

    /// In a card the keys act only while the focus is in it: the list is in the same window.
    private var live: Bool { !card || model.cardFocused }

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
                .keyWhen(.delete, .command, live: live)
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
            if card {
                AttachButton(model: model, card: true)
                PasswordButton(model: model, state: state, card: true)
                ExpirationMenu(model: model, state: state, card: true)
                MoreMenu(model: model, state: state, card: true)
                SendButton(model: model, state: state, card: true).padding(.leading, 6)
            } else if !state.plain {
                FormatTools(text: model.text)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background {
            // ⌘S saves now (drafts also save as one types); ⇧⌘T Plain Text or Rich.
            Button("Save Now") { model.saveNow() }.keyboardShortcut("s", modifiers: .command).hidden()
                .disabled(!live)
            // Send: ⌘Return (Mimestream's, Spark's) and ⇧⌘D (Mail's), held while the core says it cannot.
            Button("Send") { model.send() }.keyboardShortcut(.return, modifiers: .command).hidden()
                .disabled(!state.canSend || !live)
            Button("Send") { model.send() }.keyboardShortcut("d", modifiers: [.command, .shift]).hidden()
                .disabled(!state.canSend || !live)
            // Quote More and Less (Mail's ⌘' and ⌥⌘'), on the lines of the text that has the focus.
            Button("Quote More") { if model.text.window?.firstResponder === model.text { model.text.quote(more: true) } }
                .keyboardShortcut("'", modifiers: .command).hidden()
                .disabled(!live || state.plain)
            Button("Quote Less") { if model.text.window?.firstResponder === model.text { model.text.quote(more: false) } }
                .keyboardShortcut("'", modifiers: [.command, .option]).hidden()
                .disabled(!live || state.plain)
            Button("Plain Text or Rich") { model.format(plain: !state.plain) }
                .keyboardShortcut("t", modifiers: [.command, .shift]).hidden()
                .disabled(!live)
        }
    }
}

/// Bold, Italic, Underline, Strikethrough, the lists, Link… and Remove Formatting, on the text view.
private struct FormatTools: View {
    let text: BodyText
    /// In a card: ⌘K stays Go To's, as GNOME's Ctrl+K does in an inline reply; Add Link… is the button.
    var card = false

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
            tool("link", card ? "Add Link…" : "Add Link… (⌘K)", key: card ? nil : "k", modifiers: .command) { text.askLink?() }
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
            SendButton(model: model, state: state, card: false)
        }
        ToolbarItemGroup(placement: .secondaryAction) {
            AttachButton(model: model, card: false)
            PasswordButton(model: model, state: state, card: false)
            ExpirationMenu(model: model, state: state, card: false)
            MoreMenu(model: model, state: state, card: false)
        }
    }
}

/// Send, with Schedule Send's choices and Attach Public Key in its menu.
private struct SendButton: View {
    let model: ComposerModel
    let state: ComposerState
    let card: Bool

    var body: some View {
        let menu = Menu {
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
        if card { menu.menuStyle(.button).fixedSize() } else { menu }
    }
}

/// Attach Files… (⇧⌘A).
private struct AttachButton: View {
    let model: ComposerModel
    let card: Bool

    var body: some View {
        let button = Button {
            model.chooseFiles()
        } label: {
            Label("Attach Files…", systemImage: "paperclip")
        }
        .help("Attach Files… (⇧⌘A)")
        .keyWhen("a", [.command, .shift], live: !card || model.cardFocused)
        if card { button.buttonStyle(.borderless).labelStyle(.iconOnly) } else { button }
    }
}

/// Password: its sheet, the lock filled while one is set.
private struct PasswordButton: View {
    let model: ComposerModel
    let state: ComposerState
    let card: Bool

    var body: some View {
        let button = Button {
            model.openPassword()
        } label: {
            Label("Password", systemImage: state.password ? "lock.fill" : "lock")
        }
        .help(state.passwordTip)
        if card { button.buttonStyle(.borderless).labelStyle(.iconOnly) } else { button }
    }
}

/// Expiration's choices, the one in force marked; its button says it while one is set.
private struct ExpirationMenu: View {
    let model: ComposerModel
    let state: ComposerState
    let card: Bool

    var body: some View {
        let menu = Menu {
            ForEach(state.expiration, id: \.words) { offer in
                if offer.section > 0 { Divider() }
                Toggle(offer.words, isOn: Binding(get: { offer.checked }, set: { _ in model.choose(offer) }))
            }
        } label: {
            Label(state.expiryButton ?? "Expiration", systemImage: "hourglass")
        }
        .help(state.expiryButton ?? "Expiration")
        if card {
            menu.menuStyle(.borderlessButton).menuIndicator(.hidden).labelStyle(.iconOnly).fixedSize()
        } else {
            menu
        }
    }
}

/// The composer's own menu, the core's offers in its groups.
private struct MoreMenu: View {
    let model: ComposerModel
    let state: ComposerState
    let card: Bool

    var body: some View {
        let menu = Menu {
            ForEach(Array(groups(state.menu).enumerated()), id: \.offset) { at, offers in
                if at > 0 { Divider() }
                ForEach(offers, id: \.words) { offer in
                    if ["format", "public-key", "read-receipt"].contains(offer.act) {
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
        if card {
            menu.menuStyle(.borderlessButton).menuIndicator(.hidden).labelStyle(.iconOnly).fixedSize()
        } else {
            menu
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

/// Insert ▸ Free Times…: the core's week as a grid of half hours, busy ones shaded, the past not markable. A click or
/// Space marks a cell, a drag marks (or clears) every cell it passes, the arrows move between cells; Insert puts the core's
/// words at the caret. Every word and every state is the core's (`FreeWeek`).
private struct FreeTimesSheet: View {
    let model: ComposerModel
    let week: FreeWeek
    @State private var marked: [[Bool]] = []
    @State private var painting: Bool?
    @State private var cursor = Place(day: 0, cell: 0)
    @FocusState private var focused: Bool

    private struct Place: Equatable { var day: Int; var cell: Int }

    private let cellHeight: CGFloat = 16
    private let hoursWidth: CGFloat = 52
    private let columnWidth: CGFloat = 56
    private let headHeight: CGFloat = 16

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(week.title).font(.headline)
            Text(week.note).font(.callout).foregroundStyle(.secondary)
            ScrollView {
                HStack(alignment: .top, spacing: 2) {
                    VStack(alignment: .trailing, spacing: 1) {
                        Text("").font(.caption.weight(.semibold)).frame(height: headHeight)
                        ForEach(Array(week.hours.enumerated()), id: \.offset) { _, hour in
                            Text(hour).font(.caption).foregroundStyle(.secondary)
                                .frame(width: hoursWidth, height: cellHeight, alignment: .topTrailing)
                        }
                    }
                    .accessibilityHidden(true)
                    ForEach(Array(week.days.enumerated()), id: \.offset) { day, column in
                        VStack(spacing: 1) {
                            Text(column.heading).font(.caption.weight(.semibold)).frame(height: headHeight)
                            ForEach(Array(column.cells.enumerated()), id: \.offset) { cell, state in
                                cellView(day, cell, state)
                            }
                        }
                        .frame(width: columnWidth)
                    }
                }
                .padding(.vertical, 4)
                .contentShape(Rectangle())
                .gesture(paint)
                .focusable()
                .focused($focused)
                .onKeyPress(.upArrow) { move(0, -1); return .handled }
                .onKeyPress(.downArrow) { move(0, 1); return .handled }
                .onKeyPress(.leftArrow) { move(-1, 0); return .handled }
                .onKeyPress(.rightArrow) { move(1, 0); return .handled }
                .onKeyPress(.space) { toggle(cursor.day, cursor.cell); return .handled }
            }
            .frame(height: 452)
            Text(model.freeWords).font(.callout).foregroundStyle(.secondary).lineLimit(2).frame(minHeight: 34, alignment: .topLeading)
            HStack {
                Spacer()
                Button(week.cancel) { model.freeWeek = nil }.keyboardShortcut(.cancelAction)
                Button(week.accept) { model.insertFree(marked) }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!model.freeAllowed)
            }
        }
        .padding(16)
        .frame(width: 520)
        .onAppear {
            marked = week.days.map { Array(repeating: false, count: $0.cells.count) }
            focused = true
        }
    }

    private func cellView(_ day: Int, _ cell: Int, _ state: FreeCell) -> some View {
        let on = marked.indices.contains(day) && marked[day].indices.contains(cell) && marked[day][cell]
        return Rectangle()
            .fill(on ? Color.accentColor : state.state == "busy" ? Color.primary.opacity(0.18) : state.state == "past" ? Color.clear : Color.primary.opacity(0.05))
            .frame(height: cellHeight)
            .overlay(Rectangle().strokeBorder(cursor == Place(day: day, cell: cell) && focused ? Color.accentColor : Color.clear, lineWidth: 2))
            .help(on ? state.saidMarked : state.said)
            .accessibilityElement()
            .accessibilityLabel(on ? state.saidMarked : state.said)
            .accessibilityAddTraits(.isButton)
            .accessibilityAction { toggle(day, cell) }
    }

    /// A drag marks every cell it passes as its first cell became.
    private var paint: some Gesture {
        DragGesture(minimumDistance: 0, coordinateSpace: .local).onChanged { drag in
            guard let at = place(drag.location) else { return }
            if painting == nil {
                guard week.days[at.day].cells[at.cell].state != "past" else { return }
                painting = !marked[at.day][at.cell]
            }
            cursor = at
            set(at.day, at.cell, painting ?? false)
        }
        .onEnded { _ in painting = nil }
    }

    /// The cell under a point of the grid's own space: the layout's numbers, nothing the core decides.
    private func place(_ point: CGPoint) -> Place? {
        let day = Int(floor((point.x - hoursWidth - 2) / (columnWidth + 2)))
        let cell = Int(floor((point.y - 4 - headHeight - 1) / (cellHeight + 1)))
        guard week.days.indices.contains(day), week.days[day].cells.indices.contains(cell) else { return nil }
        return Place(day: day, cell: cell)
    }

    private func toggle(_ day: Int, _ cell: Int) {
        guard week.days.indices.contains(day), week.days[day].cells.indices.contains(cell) else { return }
        set(day, cell, !marked[day][cell])
    }

    private func set(_ day: Int, _ cell: Int, _ on: Bool) {
        guard week.days[day].cells[cell].state != "past", marked[day][cell] != on else { return }
        marked[day][cell] = on
        model.freeMarked(marked)
    }

    private func move(_ days: Int, _ cells: Int) {
        let day = min(max(cursor.day + days, 0), week.days.count - 1)
        let cell = min(max(cursor.cell + cells, 0), (week.days.first?.cells.count ?? 1) - 1)
        cursor = Place(day: day, cell: cell)
    }
}

// MARK: In a card

/// A composer as a card in the Mail window: the inline reply at the newest end of its conversation, or the draft the
/// pane writes under Drafts. The fields fold to one line ("To Anna Berg") with Pop Out beside them; the bar at the foot
/// holds what a window's toolbar holds. Escape leaves it (the draft kept); Pop Out moves it to a window.
struct InlineReply: View {
    @Bindable var model: ComposerModel

    var body: some View {
        Group {
            if let state = model.state {
                card(state)
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 90)
            }
        }
        .background(FocusWatcher { model.cardFocused = $0 })
    }

    private func card(_ state: ComposerState) -> some View {
        VStack(spacing: 0) {
            CardHead(model: model, state: state)
            Divider()
            if let line = state.expiryLine { InfoLine(symbol: "hourglass", words: line) }
            if let line = state.passwordLine { InfoLine(symbol: "lock.fill", words: line) }
            BodyTextView(text: model.text)
                .frame(height: model.bodyHeight)
                .onAppear { wire(model) }
            if !state.files.isEmpty { Files(model: model, files: state.files) }
            if !state.plain {
                HStack {
                    FormatTools(text: model.text, card: true)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
            }
            Divider()
            Foot(model: model, state: state, card: true)
        }
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.quaternary))
        .composerSheets(model, state)
        .onExitCommand { model.escape() }
        .onChange(of: model.focusing, initial: true) { _, now in
            // A reply begun or asked for again takes the focus; a draft shown in the pane never does.
            guard now > 0 else { return }
            DispatchQueue.main.async { model.text.window?.makeFirstResponder(model.text) }
        }
        .accessibilityElement(children: .contain)
        .accessibilityLabel("Reply")
    }
}

/// The card's fields: folded to one line while the person has not opened them, then the whole header.
private struct CardHead: View {
    @Bindable var model: ComposerModel
    let state: ComposerState

    var body: some View {
        if model.unfolded {
            Head(model: model, state: state)
                .overlay(alignment: .topTrailing) { PopOut(model: model).padding(8) }
        } else {
            HStack(spacing: 8) {
                Button {
                    model.unfolded = true
                } label: {
                    HStack(spacing: 8) {
                        Text("To").foregroundStyle(.secondary)
                        Text(people).lineLimit(1).truncationMode(.tail)
                        Spacer(minLength: 0)
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel("To \(people)")
                .accessibilityHint("Shows the fields")
                PopOut(model: model)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
        }
    }

    private var people: String { model.tokens(.to).map(\.title).joined(separator: ", ") }
}

private struct PopOut: View {
    let model: ComposerModel

    var body: some View {
        Button {
            model.popOut()
        } label: {
            Image(systemName: "arrow.up.forward.square")
        }
        .buttonStyle(.borderless)
        .help("Pop Out")
        .accessibilityLabel("Pop Out")
    }
}

/// Tells whether the focus is in the card: the text or a field of it is the window's first responder. The list is in
/// the same window, and the card's keys (Discard, Send, Attach, Save) must not act while it is the list's turn.
private struct FocusWatcher: NSViewRepresentable {
    let changed: (Bool) -> Void

    func makeNSView(context: Context) -> WatchingView {
        let view = WatchingView()
        view.changed = changed
        return view
    }

    func updateNSView(_ view: WatchingView, context: Context) { view.changed = changed }

    final class WatchingView: NSView {
        var changed: ((Bool) -> Void)?
        private var last = false
        nonisolated(unsafe) private var token: NSObjectProtocol?

        override func viewDidMoveToWindow() {
            if let token { NotificationCenter.default.removeObserver(token) }
            token = nil
            guard let window else { return }
            token = NotificationCenter.default.addObserver(
                forName: NSWindow.didUpdateNotification, object: window, queue: .main
            ) { [weak self] _ in MainActor.assumeIsolated { self?.check() } }
        }

        deinit { if let token { NotificationCenter.default.removeObserver(token) } }

        private func check() {
            guard let window, window.isKeyWindow else { return set(false) }
            var responder = window.firstResponder
            // A field being edited is the window's field editor, which answers for its field.
            if let editor = responder as? NSText, let field = editor.delegate as? NSView { responder = field }
            guard let view = responder as? NSView else { return set(false) }
            let mine = convert(bounds, to: nil)
            let theirs = view.convert(view.bounds, to: nil)
            set(mine.contains(CGPoint(x: theirs.midX, y: theirs.midY)))
        }

        private func set(_ now: Bool) {
            guard now != last else { return }
            last = now
            changed?(now)
        }
    }
}

/// The NSWindow a view is in, for the model to close it when the core says the composer is gone: told when the view
/// is put in its window, which SwiftUI does after it makes the view.
private struct WindowReader: NSViewRepresentable {
    let found: (NSWindow?) -> Void

    func makeNSView(context: Context) -> NSView {
        let view = Reading()
        view.found = found
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        (view as? Reading)?.found = found
        if view.window != nil { found(view.window) }
    }

    private final class Reading: NSView {
        var found: ((NSWindow?) -> Void)?

        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            found?(window)
        }
    }
}
#endif
