// The Settings window (docs/design/mac.md, 3.6; docs/design/mac-revamp.md, "Settings"; mac-process-model.md, decision
// 6): laid out as macOS's System Settings (the maintainer, 2027-01-01, D-0050), the core's pages in a sidebar in the
// core's runs and the page beside it, the same in every app. Every page, row, title, meaning, choice, group and order
// is the core's (View::Settings: cera_core::settings_rows, laid out by cera_core::settings_page); this draws a control
// for each kind of control the core says and sends a change by the row's setting name. Nothing here decides: a setting
// Proton keeps says so under its row, and is written to Proton by the core.
#if !CERA_CORE
import CeraClientBridge
import SwiftUI

/// The Settings scene each app declares (⌘, opens it: the core's Settings… item in the app menu). The system dims its
/// minimize and zoom buttons, and it is not resized (HIG, Settings).
struct SettingsWindow: Scene {
    let model: ClientModel

    var body: some Scene {
        Settings { SettingsView(model: model) }
            // The size of its content, SettingsSize's.
            .windowResizability(.contentSize)
    }
}

/// System Settings' size, 715 by 600 points, the same for every page, whose rows scroll (HIG, Settings: the window
/// fits its pane, and nobody needs to make it bigger); and System Settings' toolbar, Back and the page's title in one
/// row, where SwiftUI gives a Settings window the preference toolbar with the title above its items.
private struct SettingsSize: NSViewRepresentable {
    static let width: CGFloat = 715
    static let height: CGFloat = 600

    func makeNSView(context: Context) -> NSView { Hook() }
    func updateNSView(_ view: NSView, context: Context) {}

    final class Hook: NSView {
        override func viewDidMoveToWindow() {
            super.viewDidMoveToWindow()
            guard let window, window.toolbarStyle != .unified else { return }
            window.toolbarStyle = .unified
        }
    }
}

/// A step into a page: an account's own page, and a Mail Rules page of that account over it (System Settings' way of
/// opening a thing in place, with Back in the toolbar).
enum SettingsStep: Hashable {
    case account(String)
    case rules(RulesTarget)
}

/// System Settings' window (docs/design/mac-revamp.md, "Settings"): the pages in a sidebar, in the core's runs, and the
/// page beside it with its name as the window's title.
struct SettingsView: View {
    @Bindable var model: ClientModel
    @State private var path: [SettingsStep] = []
    @State private var search = SettingsSearch()
    @FocusState private var searchFocused: Bool
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(spacing: 0) {
            if let said = model.said { SaidLine(model: model, words: said) }
            if pages.isEmpty {
                Waiting(words: "").frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                NavigationSplitView {
                    Group {
                        if search.searching {
                            SettingsResults(model: model, search: search)
                        } else {
                            SettingsSidebar(pages: pages, selection: shown)
                        }
                    }
                    // The search field at the sidebar's top, as System Settings' (D-0059); Return opens the result
                    // selected, the first as the results come.
                    .searchable(text: $search.text, placement: .sidebar, prompt: search.words.placeholder)
                    .searchFocused($searchFocused)
                    .onSubmit(of: .search) { search.open(search.selected, model: model) }
                    .navigationSplitViewColumnWidth(215)
                        // System Settings' sidebar is always there: no button hides it.
                        .toolbar(removing: .sidebarToggle)
                } detail: {
                    NavigationStack(path: $path) {
                        if let page = pages.first(where: { $0.head.page == shown.wrappedValue }) {
                            PageForm(model: model, page: page)
                                // Each page its own view, so a page opens at its top, not where the last was scrolled.
                                .id(page.head.page)
                                .navigationTitle(page.head.title)
                                .navigationDestination(for: SettingsStep.self) { step in destination(step, on: page) }
                        }
                    }
                }
            }
        }
        .frame(width: SettingsSize.width, height: SettingsSize.height)
        .background(SettingsSize())
        // Back, as System Settings' and Finder's (⌘[, or the key a Danish keyboard reaches: InputSource); ⌘F, the search
        // field, as System Settings'.
        .background {
            Button("") { if !path.isEmpty { path.removeLast() } }
                .keyboardShortcut(shortcut(InputSource.shared.settingsBack))
                .hidden()
            Button("") { searchFocused = true }
                .keyboardShortcut("f", modifiers: .command)
                .hidden()
        }
        // Go To's card, for the pickers a row opens (Secondary Time Zone).
        .goToCard(forSettings: true, covered: sheetTarget.wrappedValue != nil)
        // A form that edits one thing (a filter, a folder, a copy's question) over the window; a page opens in place.
        .sheet(item: sheetTarget) { target in RulesSheet(root: target) }
        .onChange(of: model.rulesTarget) { _, target in
            guard let target, target.page else { return }
            model.rulesTarget = nil
            let account = SettingsStep.account(target.account)
            path = [account, .rules(target)]
        }
        .onChange(of: model.settingsPage) { _, _ in path = [] }
        .onChange(of: model.settingsTarget, initial: true) { _, target in
            // A row of an account's, named by Go To: that account's page.
            guard let account = target?.account, model.settingsPage == "accounts" else { return }
            path = [.account(account)]
        }
        .onAppear { model.settingsShown(true) }
        .onDisappear {
            model.settingsShown(false)
            search.text = ""
        }
        .environment(\.settingsMotion, !reduceMotion)
    }

    private var pages: [SettingsPage] { SettingsPage.pages(of: model.settings) }

    /// A form that is a page of its own opens in place; the rest are sheets.
    private var sheetTarget: Binding<RulesTarget?> {
        Binding(
            get: { model.rulesTarget.flatMap { $0.page ? nil : $0 } },
            set: { model.rulesTarget = $0 }
        )
    }

    /// The page in front: the one Go To named or the person chose, else the app's own.
    private var shown: Binding<String> {
        Binding(
            get: { pages.contains { $0.head.page == model.settingsPage } ? model.settingsPage : model.ownPage(among: pages.map(\.head.page)) },
            set: { model.settingsPage = $0 }
        )
    }

    @ViewBuilder private func destination(_ step: SettingsStep, on page: SettingsPage) -> some View {
        switch step {
        case .account(let key):
            AccountPage(model: model, key: key, rows: page.rows.filter { $0.key.hasPrefix("account:\(key):") })
        case .rules(let target):
            RulesPage(target: target) { if !path.isEmpty { path.removeLast() } }
        }
    }
}

/// The sidebar: the core's pages in its order, a space between the core's runs of them, each with its tile.
private struct SettingsSidebar: View {
    let pages: [SettingsPage]
    @Binding var selection: String

    var body: some View {
        List(selection: Binding(get: { selection }, set: { if let page = $0 { selection = page } })) {
            ForEach(runs, id: \.first?.head.key) { run in
                Section {
                    ForEach(run, id: \.head.key) { page in
                        Label { Text(page.head.title) } icon: { PageTile(page: page.head.page) }
                            .tag(page.head.page)
                    }
                }
            }
        }
        .listStyle(.sidebar)
    }

    /// The pages in runs, as each page's head names its run.
    private var runs: [[SettingsPage]] {
        var runs: [[SettingsPage]] = []
        for page in pages {
            if let last = runs.last?.last, last.head.group == page.head.group {
                runs[runs.count - 1].append(page)
            } else {
                runs.append([page])
            }
        }
        return runs
    }
}

/// A page's tile, as System Settings draws its pages: a white symbol on a rounded square of the page's colour.
struct PageTile: View {
    let page: String

    var body: some View {
        Image(systemName: look.symbol)
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: 20, height: 20)
            .background(RoundedRectangle(cornerRadius: 5, style: .continuous).fill(look.colour.gradient))
            .accessibilityHidden(true)
    }

    /// A page's symbol and colour, by its key (the Mac's look, as System Settings' pages of the same kind).
    private var look: (symbol: String, colour: Color) {
        switch page {
        case "accounts": ("person.crop.circle.fill", .blue)
        case "general": ("gearshape.fill", .gray)
        case "appearance": ("circle.lefthalf.filled", .black)
        case "notifications": ("bell.badge.fill", .red)
        case "mail": ("envelope.fill", .blue)
        case "calendar": ("calendar", .red)
        case "contacts", "sync": ("arrow.triangle.2.circlepath", .green)
        case "privacy": ("hand.raised.fill", .blue)
        case "shortcuts": ("keyboard.fill", .gray)
        case "agents": ("sparkles", .purple)
        default: ("square.grid.2x2.fill", .gray)
        }
    }
}

extension EnvironmentValues {
    /// Whether a scroll to the row Go To named may animate (Reduce Motion off).
    @Entry var settingsMotion = true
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
    func row(for target: SettingsTarget) -> SettingsRow? { SettingsPage.row(for: target, in: rows) }

    static func row(for target: SettingsTarget, in rows: [SettingsRow]) -> SettingsRow? {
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
                        ForEach(group.rows, id: \.key) { row in SettingRow(model: model, row: row) }
                    }
                }
            }
            .formStyle(.grouped)
        }
    }

    var body: some View {
        content.scrolledToTarget(model: model, page: page.head.page, rows: page.rows)
    }
}

extension View {
    /// The row Go To named brought into view once, where this page holds it (animated unless Reduce Motion is on).
    func scrolledToTarget(model: ClientModel, page: String, rows: [SettingsRow]) -> some View {
        modifier(ScrolledToTarget(model: model, page: page, rows: rows))
    }
}

private struct ScrolledToTarget: ViewModifier {
    let model: ClientModel
    let page: String
    let rows: [SettingsRow]
    @Environment(\.settingsMotion) private var motion

    func body(content: Content) -> some View {
        ScrollViewReader { proxy in
            content.onChange(of: model.settingsTarget, initial: true) { _, target in
                guard let target, page == model.settingsPage,
                      let row = SettingsPage.row(for: target, in: rows) else { return }
                if motion {
                    withAnimation { proxy.scrollTo(row.key, anchor: .top) }
                } else {
                    proxy.scrollTo(row.key, anchor: .top)
                }
                model.settingsTarget = nil
            }
        }
    }
}

/// What a row says at its leading end, as System Settings' rows: the title (and the core's mark), the line saying what
/// it changes under it, and Proton's line where the setting is Proton's.
struct RowLabel: View {
    let title: String
    var mark: String?
    var meaning: String = ""
    var proton: String?
    var words: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            if !title.isEmpty {
                HStack(spacing: 6) {
                    Text(title)
                    if let mark { SettingMark(words: mark) }
                    if let words { Text(words).foregroundStyle(.secondary) }
                }
            }
            if !meaning.isEmpty {
                Text(meaning).font(.subheadline).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            if let proton {
                Label(proton, systemImage: "lock.shield").font(.subheadline).foregroundStyle(.secondary)
            }
        }
    }
}

extension RowLabel {
    init(row: SettingsRow, title: String? = nil) {
        self.init(title: title ?? row.title, mark: row.mark, meaning: row.meaning, proton: row.proton)
    }
}

/// One setting as System Settings draws one: its words at the leading end and its control at the trailing end; where
/// Proton keeps it for each account, a row with its words and then one row per account, indented, each with the
/// account's label and its control.
struct SettingRow: View {
    let model: ClientModel
    let row: SettingsRow

    var body: some View {
        if row.slots.count == 2, case .switch = row.slots[0].control, case .menu = row.slots[1].control {
            // A thing of a list: its switch and its menu on one line.
            HStack {
                SlotControl(model: model, row: row, slot: row.slots[0], label: RowLabel(row: row))
                SlotControl(model: model, row: row, slot: row.slots[1], label: RowLabel(title: ""))
                    .fixedSize()
            }
            .id(row.key)
        } else if row.slots.count > 1 {
            RowLabel(row: row).id(row.key)
            ForEach(Array(row.slots.enumerated()), id: \.offset) { _, slot in
                SlotControl(model: model, row: row, slot: slot, label: RowLabel(title: slot.label ?? ""))
                    .padding(.leading, 18)
            }
        } else if let slot = row.slots.first {
            SlotControl(model: model, row: row, slot: slot, label: RowLabel(row: row)).id(row.key)
        } else {
            RowLabel(row: row).id(row.key)
        }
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

/// The control the core says, and nothing it does not, at the row's trailing end.
private struct SlotControl: View {
    @Environment(\.rulesActions) private var rules
    let model: ClientModel
    let row: SettingsRow
    let slot: Slot
    let label: RowLabel

    /// What VoiceOver names the control by: the setting, and the account where the row has one per account (the
    /// control's own label is then the account alone).
    private var spoken: String {
        guard let account = slot.label, !account.isEmpty else { return row.title }
        return "\(row.title), \(account)"
    }

    var body: some View {
        switch slot.control {
        case .switch(let on, let words):
            Toggle(isOn: Binding(get: { on }, set: { model.change(row.setting, account: slot.account, to: .switch($0)) })) {
                RowLabel(title: label.title, mark: label.mark, meaning: label.meaning, proton: label.proton, words: words)
            }
            .toggleStyle(.switch)
            .accessibilityLabel(spoken)
        case .choice(let options, let selected):
            Picker(selection: Binding(get: { selected }, set: { model.change(row.setting, account: slot.account, to: .choice($0)) })) {
                ForEach(options, id: \.key) { option in Text(option.title).tag(option.key) }
            } label: {
                label
            }
            .accessibilityLabel(spoken)
        case .stepper(let value, let min, let max, let step, let unit):
            LabeledContent {
                HStack(spacing: 6) {
                    Text("\(value) \(unit)").monospacedDigit().foregroundStyle(.secondary)
                    Stepper("", value: Binding(get: { value }, set: { model.change(row.setting, account: slot.account, to: .number($0)) }),
                            in: min...max, step: Int(step))
                        .labelsHidden()
                        .accessibilityLabel(spoken)
                }
            } label: {
                label
            }
        case .text(let value, let placeholder):
            LabeledContent {
                NameField(value: value, placeholder: placeholder) {
                    model.change(row.setting, account: slot.account, to: .text($0))
                }
                .frame(maxWidth: 260)
            } label: {
                label
            }
        case .button(let title, let act, _, let words, let destructive, let asks):
            ButtonRow(label: label, button: title, act: act, words: words, destructive: destructive) { pressed(act, asks) }
        case .note(let words):
            LabeledContent {
                Text(words).foregroundStyle(.secondary).textSelection(.enabled)
            } label: {
                label
            }
        case .zone(let zone, let words, let change):
            LabeledContent {
                HStack {
                    Text(words).foregroundStyle(.secondary)
                    Button(change) { GoToModel.shared.openZones(setting: row.setting, account: slot.account, current: zone) }
                }
            } label: {
                label
            }
        case .hotkey(let key, let words):
            HotkeyField(key: key, words: words, set: { model.change(row.setting, account: slot.account, to: .text($0)) }) {
                label
            }
        case .area(let value, let placeholder, let mono):
            VStack(alignment: .leading, spacing: 6) {
                label
                TextArea(value: value, placeholder: placeholder, mono: mono) {
                    model.change(row.setting, account: slot.account, to: .text($0))
                }
            }
        case .date(let value):
            DatePicker(selection: Binding(
                get: { DayText.date(value) ?? Date() },
                set: { model.change(row.setting, account: slot.account, to: .text(DayText.text($0))) }
            ), displayedComponents: .date) {
                label
            }
        case .menu(let menuTitle, let items):
            LabeledContent {
                Menu(menuTitle) {
                    ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                        Button(item.title, role: item.destructive ? .destructive : nil) { pick(item) }
                            .disabled(!item.enabled)
                        if item.separator { Divider() }
                    }
                }
                .fixedSize()
            } label: {
                label
            }
        case .drawing(let main, let followers, let arrow, let arrowShown):
            AccountsDrawing(main: main, followers: followers, arrow: arrow, arrowShown: arrowShown)
        case .pictures(let options, let selected):
            VStack(alignment: .leading, spacing: 8) {
                label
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

/// The accounts as boxes with the arrow between them (Sync, Between Your Accounts), as GNOME's Preferences draw them: the
/// main account, the arrow and its words, each follower. Every word is the core's; this only lays them out.
private struct AccountsDrawing: View {
    let main: AccountBox
    let followers: [AccountBox]
    let arrow: String
    let arrowShown: Bool

    var body: some View {
        HStack(spacing: 18) {
            card(main, isMain: true)
            VStack(spacing: 2) {
                Text(arrow).font(.caption).foregroundStyle(.secondary).multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
                if arrowShown {
                    Image(systemName: "arrow.right").font(.title2).foregroundStyle(.secondary)
                }
            }
            .frame(maxWidth: 120)
            VStack(spacing: 6) {
                ForEach(Array(followers.enumerated()), id: \.offset) { _, follower in card(follower, isMain: false) }
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 6)
        .accessibilityElement(children: .combine)
        .accessibilityLabel(([main] + followers).map { "\($0.name), \($0.detail)" }.joined(separator: "; ") + ". " + arrow)
    }

    private func card(_ account: AccountBox, isMain: Bool) -> some View {
        VStack(spacing: 2) {
            HStack(spacing: 6) {
                Text(account.name).font(.headline).foregroundStyle(isMain ? AnyShapeStyle(.tint) : AnyShapeStyle(.primary)).lineLimit(1)
                if let tag = account.tag { Text(tag).font(.caption.weight(.semibold)).foregroundStyle(.tint) }
            }
            Text(account.detail).font(.caption).foregroundStyle(.secondary).multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(maxWidth: 200)
        .background(RoundedRectangle(cornerRadius: 10).fill(.quaternary.opacity(0.5)))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(.quaternary))
    }
}

/// A row with a button: a page the row opens in place (a Mail Rules page, System Settings' drill-down) is the whole row
/// with a chevron; any other button stands at the trailing end, the row's words at the leading end (only the line of
/// meaning where the title says what the button says), and a command to copy under them.
private struct ButtonRow: View {
    let label: RowLabel
    let button: String
    let act: String?
    let words: String?
    let destructive: Bool
    let press: () -> Void

    var body: some View {
        if act?.hasPrefix("open:rules:") == true {
            Button(action: press) {
                HStack {
                    label
                    Spacer()
                    Image(systemName: "chevron.right").font(.footnote.weight(.semibold)).foregroundStyle(.tertiary)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint(button)
        } else {
            VStack(alignment: .leading, spacing: 4) {
                LabeledContent {
                    HStack {
                        if let words, !copies { Text(words).foregroundStyle(.secondary) }
                        Button(button, role: destructive ? .destructive : nil, action: press)
                            .fixedSize()
                    }
                } label: {
                    sameWords ? RowLabel(title: "", meaning: label.meaning, proton: label.proton) : label
                }
                if let words, act == "copy-command" {
                    Text(words).font(.caption.monospaced()).foregroundStyle(.secondary).textSelection(.enabled)
                }
            }
        }
    }

    /// The row's title says no more than its button.
    private var sameWords: Bool { label.title.isEmpty || label.title == button || label.title + "…" == button }

    /// A command or a secret the button copies: never drawn beside it (a password never at all).
    private var copies: Bool { act == "copy-command" || act == "copy-secret" }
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

/// Several lines typed: kept a moment after the typing stops and when the field is left, so the form's Save is there
/// (the core shows it once it has the text) without the person having to leave the field first.
private struct TextArea: View {
    let value: String
    let placeholder: String
    let mono: Bool
    let commit: (String) -> Void
    @State private var draft: String
    @State private var pause: Task<Void, Never>?
    @FocusState private var focused: Bool

    init(value: String, placeholder: String, mono: Bool, commit: @escaping (String) -> Void) {
        self.value = value
        self.placeholder = placeholder
        self.mono = mono
        self.commit = commit
        _draft = State(initialValue: value)
    }

    private func send() {
        pause?.cancel()
        guard draft != value else { return }
        commit(draft)
    }

    /// The text as it is after the typing has rested half a second.
    private func rest() {
        pause?.cancel()
        pause = Task { @MainActor in
            try? await Task.sleep(nanoseconds: 500_000_000)
            if !Task.isCancelled { send() }
        }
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
            .onChange(of: draft) { _, _ in if focused { rest() } }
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
    let value: String
    let placeholder: String
    let commit: (String) -> Void
    @State private var draft: String
    @FocusState private var focused: Bool

    init(value: String, placeholder: String, commit: @escaping (String) -> Void) {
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
        TextField("", text: $draft, prompt: Text(placeholder))
            .labelsHidden()
            .multilineTextAlignment(.trailing)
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
