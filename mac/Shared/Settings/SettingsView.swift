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
    let model: ClientModel

    var body: some View {
        VStack(spacing: 0) {
            if let said = model.said { SaidLine(model: model, words: said) }
            if pages.isEmpty {
                Waiting(words: "").frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                TabView {
                    ForEach(pages, id: \.head.key) { page in
                        PageForm(model: model, page: page)
                            .tabItem { Label(page.head.title, systemImage: symbol(of: page.head.page)) }
                    }
                }
            }
        }
        .frame(width: 600, height: 520)
        .onAppear { model.settingsShown(true) }
        .onDisappear { model.settingsShown(false) }
    }

    private var pages: [SettingsPage] { SettingsPage.pages(of: model.settings) }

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

    /// The rows by their group, in the order the groups first appear.
    var groups: [(title: String, rows: [SettingsRow])] {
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

    var body: some View {
        if page.head.page == "accounts" {
            AccountsPage(model: model, page: page)
        } else {
            Form {
                ForEach(page.groups, id: \.title) { group in
                    Section(group.title) {
                        ForEach(group.rows, id: \.key) { row in SettingRow(model: model, row: row) }
                    }
                }
            }
            .formStyle(.grouped)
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
            if row.slots.count > 1 {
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
        case .button(let label, let act, _, let words, let destructive, _):
            HStack {
                if let words, act != "copy-command" { Text(words).foregroundStyle(.secondary) }
                Spacer()
                Button(label, role: destructive ? .destructive : nil) { model.press(row, slot) }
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
