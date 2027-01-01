// The Settings window (docs/design/mac.md, 3.6; mac-process-model.md, decision 6): the pages of the core's catalog
// (cera_core::settings_rows, laid out by cera_core::settings_page) named as GNOME's, drawn as the Mac's tabs, the same
// in every app. Every page, row, title, meaning, choice and order is the core's (View::Settings); this draws a control
// for each kind of control the core says and sends a change by the row's setting name. Nothing here decides: a setting
// Proton keeps says so under its row, and is written to Proton by the core.
#if !CERA_CORE
import CeraClientBridge
import SwiftUI

/// The Settings scene each app declares (⌘, opens it: the core's Settings… item in the app menu).
struct SettingsWindow: Scene {
    let model: ClientModel

    var body: some Scene {
        Settings { SettingsView(model: model) }
    }
}

struct SettingsView: View {
    @Bindable var model: ClientModel

    var body: some View {
        VStack(spacing: 0) {
            if let said = model.said { SaidLine(model: model, words: said) }
            if pages.isEmpty {
                Waiting(words: "").frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                TabView(selection: shown) {
                    ForEach(pages, id: \.head.key) { page in
                        PageForm(model: model, page: page)
                            .tabItem { Label(page.head.title, systemImage: symbol(of: page.head.page)) }
                            .tag(page.head.page)
                    }
                }
            }
        }
        .frame(width: 600, height: 520)
        // Go To's card, for the pickers a row opens (Secondary Time Zone).
        .goToCard(forSettings: true, covered: model.rulesTarget != nil)
        // An account's Mail Rules form (Auto-Reply, Filters, Blocked Senders, Signatures), over the window.
        .sheet(item: $model.rulesTarget) { target in RulesSheet(root: target) }
        .onAppear { model.settingsShown(true) }
        .onDisappear { model.settingsShown(false) }
    }

    private var pages: [SettingsPage] { SettingsPage.pages(of: model.settings) }

    /// The page in front: the one Go To named, else the first.
    private var shown: Binding<String> {
        Binding(
            get: { pages.contains { $0.head.page == model.settingsPage } ? model.settingsPage : (pages.first?.head.page ?? "") },
            set: { model.settingsPage = $0 }
        )
    }

    /// A page's picture in its tab.
    private func symbol(of page: String) -> String {
        switch page {
        case "general": "gearshape"
        case "accounts": "person.crop.circle"
        case "appearance": "paintbrush"
        case "notifications": "bell"
        case "mail": "envelope"
        case "calendar": "calendar"
        case "contacts": "person.2"
        case "privacy": "hand.raised"
        case "agents": "sparkles"
        default: "square.grid.2x2"
        }
    }
}

/// A page: its head, and the rows after it up to the next head, in the core's order.
struct SettingsPage {
    let head: SettingsRow
    let rows: [SettingsRow]

    static func pages(of rows: [SettingsRow]) -> [SettingsPage] {
        var pages: [SettingsPage] = []
        var head: SettingsRow?
        var kept: [SettingsRow] = []
        for row in rows {
            if row.head {
                if let head { pages.append(SettingsPage(head: head, rows: kept)) }
                head = row
                kept = []
            } else {
                kept.append(row)
            }
        }
        if let head { pages.append(SettingsPage(head: head, rows: kept)) }
        return pages
    }

    /// The row of the setting Go To named (and the account it is for), where this page has one.
    func row(for target: SettingsTarget) -> SettingsRow? {
        rows.first { row in
            row.setting == target.setting && (target.account == nil || row.slots.contains { $0.account == target.account })
        } ?? rows.first { $0.setting == target.setting }
    }

    /// The rows by their group, in the order the groups first appear.
    var groups: [(title: String, rows: [SettingsRow])] { SettingsPage.groups(of: rows) }

    /// The rows in runs of one group, in the order given: a form whose groups come and go (a filter's conditions, then
    /// its actions, then its Save) keeps its order.
    static func sections(of rows: [SettingsRow]) -> [(id: Int, title: String, rows: [SettingsRow])] {
        var sections: [(id: Int, title: String, rows: [SettingsRow])] = []
        for row in rows {
            if let last = sections.last, last.title == row.group {
                sections[sections.count - 1].rows.append(row)
            } else {
                sections.append((sections.count, row.group, [row]))
            }
        }
        return sections
    }

    static func groups(of rows: [SettingsRow]) -> [(title: String, rows: [SettingsRow])] {
        var groups: [(title: String, rows: [SettingsRow])] = []
        for row in rows {
            if let at = groups.firstIndex(where: { $0.title == row.group }) {
                groups[at].rows.append(row)
            } else {
                groups.append((row.group, [row]))
            }
        }
        return groups
    }
}

private struct PageForm: View {
    let model: ClientModel
    let page: SettingsPage

    @ViewBuilder private var content: some View {
        if page.head.page == "accounts" {
            AccountsPage(model: model, page: page)
        } else {
            Form {
                ForEach(page.groups, id: \.title) { group in
                    Section(group.title) {
                        ForEach(group.rows, id: \.key) { row in SettingRow(model: model, row: row).id(row.key) }
                    }
                }
            }
            .formStyle(.grouped)
        }
    }

    var body: some View {
        ScrollViewReader { proxy in
            content
                .onChange(of: model.settingsTarget, initial: true) { _, target in
                    guard let target, page.head.page == model.settingsPage else { return }
                    if let row = page.row(for: target) { withAnimation { proxy.scrollTo(row.key, anchor: .top) } }
                    model.settingsTarget = nil
                }
        }
    }
}

/// One setting: its control (or one for each account, where Proton keeps it for each), the line saying what it changes,
/// and, where Proton keeps it, that.
struct SettingRow: View {
    let model: ClientModel
    let row: SettingsRow

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            if row.slots.count == 2, case .switch = row.slots[0].control, case .menu = row.slots[1].control {
                // A thing of a list: its switch and its menu on one line.
                HStack {
                    SlotControl(model: model, row: row, slot: row.slots[0], title: row.title)
                    SlotControl(model: model, row: row, slot: row.slots[1], title: "")
                }
            } else if row.slots.count > 1 {
                HStack {
                    Text(row.title)
                    if let mark = row.mark { SettingMark(words: mark) }
                }
                ForEach(Array(row.slots.enumerated()), id: \.offset) { _, slot in
                    SlotControl(model: model, row: row, slot: slot, title: slot.label ?? "")
                }
            } else if let slot = row.slots.first {
                SlotControl(model: model, row: row, slot: slot, title: row.title)
            }
            if !row.meaning.isEmpty {
                Text(row.meaning).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            if let proton = row.proton {
                Label(proton, systemImage: "lock.shield").font(.caption).foregroundStyle(.secondary)
            }
        }
        .padding(.vertical, 2)
    }
}

/// The core's mark beside a setting's title ("Beta"), as a small capsule.
struct SettingMark: View {
    let words: String

    var body: some View {
        Text(words)
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 6)
            .padding(.vertical, 1)
            .foregroundStyle(.tint)
            .background(Capsule().strokeBorder(.tint, lineWidth: 1))
            .accessibilityLabel(words)
    }
}

/// The control the core says, and nothing it does not.
private struct SlotControl: View {
    @Environment(\.rulesActions) private var rules
    let model: ClientModel
    let row: SettingsRow
    let slot: Slot
    let title: String

    var body: some View {
        switch slot.control {
        case .switch(let on, let words):
            Toggle(isOn: Binding(get: { on }, set: { model.change(row.setting, account: slot.account, to: .switch($0)) })) {
                HStack {
                    Text(title)
                    if let mark = row.mark, row.slots.count == 1 { SettingMark(words: mark) }
                    if let words { Text(words).foregroundStyle(.secondary) }
                }
            }
        case .choice(let options, let selected):
            Picker(title, selection: Binding(get: { selected }, set: { model.change(row.setting, account: slot.account, to: .choice($0)) })) {
                ForEach(options, id: \.key) { option in Text(option.title).tag(option.key) }
            }
        case .stepper(let value, let min, let max, let step, let unit):
            Stepper(value: Binding(get: { value }, set: { model.change(row.setting, account: slot.account, to: .number($0)) }),
                    in: min...max, step: Int(step)) {
                Text("\(title): \(value) \(unit)")
            }
        case .text(let value, let placeholder):
            NameField(title: title, value: value, placeholder: placeholder) {
                model.change(row.setting, account: slot.account, to: .text($0))
            }
        case .button(let label, let act, _, let words, let destructive, let asks):
            HStack {
                // The row's own title where it says more than the button does (an address, Filters).
                if !title.isEmpty, title != label, title + "…" != label { Text(title) }
                if let words, act != "copy-command", act != "copy-secret" { Text(words).foregroundStyle(.secondary) }
                Spacer()
                Button(label, role: destructive ? .destructive : nil) { pressed(act, asks) }
            }
            if let words, act == "copy-command" {
                Text(words).font(.caption.monospaced()).foregroundStyle(.secondary).textSelection(.enabled)
            }
        case .note(let words):
            HStack {
                Text(title)
                Spacer()
                Text(words).foregroundStyle(.secondary)
            }
        case .zone(let zone, let words, let change):
            HStack {
                Text(title)
                Spacer()
                Text(words).foregroundStyle(.secondary)
                Button(change) { GoToModel.shared.openZones(setting: row.setting, account: slot.account, current: zone) }
            }
        case .hotkey(let key, let words):
            HotkeyField(title: title, key: key, words: words) {
                model.change(row.setting, account: slot.account, to: .text($0))
            }
        case .area(let value, let placeholder, let mono):
            VStack(alignment: .leading, spacing: 4) {
                if !title.isEmpty { Text(title) }
                TextArea(value: value, placeholder: placeholder, mono: mono) {
                    model.change(row.setting, account: slot.account, to: .text($0))
                }
            }
        case .date(let value):
            DatePicker(title, selection: Binding(
                get: { DayText.date(value) ?? Date() },
                set: { model.change(row.setting, account: slot.account, to: .text(DayText.text($0))) }
            ), displayedComponents: .date)
        case .menu(let menuTitle, let items):
            HStack {
                if !title.isEmpty { Text(title) }
                Spacer()
                Menu(menuTitle) {
                    ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                        Button(item.title, role: item.destructive ? .destructive : nil) { pick(item) }
                            .disabled(!item.enabled)
                        if item.separator { Divider() }
                    }
                }
                .fixedSize()
            }
        case .pictures(let options, let selected):
            VStack(alignment: .leading, spacing: 6) {
                Text(title)
                HStack(spacing: 14) {
                    ForEach(options, id: \.key) { option in
                        PictureButton(option: option, chosen: option.key == selected) {
                            model.change(row.setting, account: slot.account, to: .choice(option.key))
                        }
                    }
                }
            }
        }
    }
}

extension SlotControl {
    /// A button pressed: in a Mail Rules form Save and the rows that open another form are the form's, the rest the core's.
    fileprivate func pressed(_ act: String?, _ asks: Question?) {
        if let rules, let act {
            if act == "save" {
                // An answer that asks first (Delete Folder…) is asked before it is sent.
                if let asks, !model.confirm(asks, noDefault: true) { return }
                rules.save(row.setting, slot.account)
                return
            }
            if act.hasPrefix("open:") { rules.open(act); return }
        }
        model.press(row, slot)
    }

    /// An item of a menu chosen: asked about first where the core says so.
    fileprivate func pick(_ item: MenuAct) {
        if let asks = item.asks, !model.confirm(asks, noDefault: true) { return }
        if let act = item.act, act.hasPrefix("open:"), let rules {
            rules.open(act)
        } else if !item.setting.isEmpty {
            model.change(item.setting, account: nil, to: .press)
        }
    }
}

/// Several lines typed: kept when the field is left, as a name is.
private struct TextArea: View {
    let value: String
    let placeholder: String
    let mono: Bool
    let commit: (String) -> Void
    @State private var draft: String
    @FocusState private var focused: Bool

    init(value: String, placeholder: String, mono: Bool, commit: @escaping (String) -> Void) {
        self.value = value
        self.placeholder = placeholder
        self.mono = mono
        self.commit = commit
        _draft = State(initialValue: value)
    }

    private func send() {
        guard draft != value else { return }
        commit(draft)
    }

    var body: some View {
        TextEditor(text: $draft)
            .font(mono ? .body.monospaced() : .body)
            .focused($focused)
            .frame(minHeight: 110)
            .overlay(alignment: .topLeading) {
                if draft.isEmpty {
                    Text(placeholder).foregroundStyle(.tertiary).padding(.top, 8).padding(.leading, 5).allowsHitTesting(false)
                }
            }
            .onChange(of: focused) { _, now in if !now { send() } }
            .onDisappear { send() }
            .onChange(of: value) { _, now in if !focused { draft = now } }
    }
}

/// A day as the core says it (`YYYY-MM-DD`) and as a date the picker takes.
private enum DayText {
    private static let format: DateFormatter = {
        let format = DateFormatter()
        format.locale = Locale(identifier: "en_US_POSIX")
        format.dateFormat = "yyyy-MM-dd"
        return format
    }()

    static func date(_ text: String) -> Date? { format.date(from: text) }
    static func text(_ date: Date) -> String { format.string(from: date) }
}

/// One picture of a choice among pictures (App Icon's grounds): the app's own asset the core names, outlined in the
/// accent colour while it is the one chosen.
private struct PictureButton: View {
    let option: ChoicePicture
    let chosen: Bool
    let choose: () -> Void

    var body: some View {
        Button(action: choose) {
            VStack(spacing: 4) {
                Image(Tree.current.nameSuffix.isEmpty ? option.image : option.devImage)
                    .resizable()
                    .interpolation(.high)
                    .frame(width: 56, height: 56)
                    .padding(4)
                    .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(chosen ? Color.accentColor : .clear, lineWidth: 2))
                Text(option.title).font(.caption)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(option.title)
        .accessibilityAddTraits(chosen ? [.isSelected] : [])
    }
}

/// A name typed: kept when Return is pressed or the field is left, as the core takes it.
private struct NameField: View {
    let title: String
    let value: String
    let placeholder: String
    let commit: (String) -> Void
    @State private var draft: String
    @FocusState private var focused: Bool

    init(title: String, value: String, placeholder: String, commit: @escaping (String) -> Void) {
        self.title = title
        self.value = value
        self.placeholder = placeholder
        self.commit = commit
        _draft = State(initialValue: value)
    }

    /// The name as typed, once, where it differs from what the core has.
    private func send() {
        guard draft != value else { return }
        commit(draft)
    }

    var body: some View {
        TextField(title, text: $draft, prompt: Text(placeholder))
            .focused($focused)
            .onSubmit { send() }
            .onChange(of: focused) { _, now in if !now { send() } }
            .onDisappear { send() }
            .onChange(of: value) { _, now in if !focused { draft = now } }
    }
}

/// What the core said once, over the window until dismissed.
struct SaidLine: View {
    let model: ClientModel
    let words: String

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle").foregroundStyle(.secondary)
            Text(words).frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
            Button("Dismiss") { model.said = nil }.controlSize(.small)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(.bar)
        .accessibilityElement(children: .combine)
    }
}
#endif
