// Cera Calendar's window (docs/design/mac.md, 3.3; DESIGN.md, "The Calendar window", "On the Mac, Apple's Calendar as
// the measure"; D-0081): the sidebar, a glass panel inset from the window's edges on macOS 26, with each account's
// calendars or Invitations and the mini month; the toolbar as Apple's Calendar's (the pair by the window's buttons, the
// calendars and Invitations with its count; New Event alone at the sidebar's edge; Day | Week | Month | Year in the
// centre; search one round button that opens its field); the period's line (the month bold and the year regular,
// ‹ Today › at its end) over the period the core lays out (View::CalendarPeriod) or Search Events' finds
// (View::CalendarSearch). Every word, every row and every place is the core's (cera_core::calendar_window); this file
// draws them. The event's popover, the new event's card and the foot line's Undo are mac/Calendar/Event/'s.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct CalendarWindow: View {
    let model: ClientModel
    @Bindable var calendar = CalendarModel.shared
    @Environment(\.openWindow) private var openWindow
    @Environment(\.dismissWindow) private var dismissWindow
    @Environment(\.openSettings) private var openSettings

    var body: some View {
        Connected(model: model) {
            if let accounts = model.accounts {
                if accounts.isEmpty {
                    SignInView(model: model, own: false).frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    VStack(spacing: 0) {
                        if let said = model.said { SaidLine(model: model, words: said) }
                        if let notice = model.pages["signed-out"] ?? model.pages["notice"] { NoticeLine(page: notice) }
                        CalendarSplit(calendar: calendar)
                            // Over the grid's foot, so the grid does not move under the pointer when it shows.
                            .overlay(alignment: .bottom) {
                                if let said = EventModel.shared.said { EventSaidLine(said: said, events: EventModel.shared) }
                            }
                            // What a drag of Cera's items over the grid would do, or why not.
                            .overlay(alignment: .bottom) { DragHintLine() }
                    }
                }
            } else {
                Waiting(words: "")
            }
        }
        .frame(minWidth: 820, minHeight: 520)
        .onAppear {
            let open = openWindow
            let dismiss = dismissWindow
            model.openWindow = { open(id: $0) }
            model.dismissWindow = { dismiss(id: $0) }
            let settings = openSettings
            model.openSettings = { settings() }
            model.start()
            calendar.start()
            EventPasteboard.install()
            EventMenu.install()
            ZoomKey.install()
            calendar.take(model.place)
        }
        .onChange(of: model.place) { _, route in calendar.take(route) }
    }
}

/// A calendars' sheet as SwiftUI's sheet shows it: one sheet per session, so its fields keep what is typed while the
/// core's answers come.
struct SheetShown: Identifiable {
    let sheet: CalendarSheet
    var id: UInt64 { sheet.session }
}

struct JobShown: Identifiable {
    let job: CalendarJob
    var id: UInt64 { job.session }
}

/// A calendar's colour, as Proton keeps it (`#273EB2`).
func calendarColour(_ hex: String?) -> Color {
    Color(nsColor: calendarNSColour(hex))
}

func calendarNSColour(_ hex: String?) -> NSColor {
    guard let hex, hex.hasPrefix("#"), let value = UInt32(hex.dropFirst(), radix: 16) else { return .secondaryLabelColor }
    return NSColor(srgbRed: CGFloat((value >> 16) & 0xFF) / 255, green: CGFloat((value >> 8) & 0xFF) / 255,
                   blue: CGFloat(value & 0xFF) / 255, alpha: 1)
}

private struct CalendarSplit: View {
    @Bindable var calendar: CalendarModel
    @Bindable var events = EventModel.shared
    @Bindable var sheets = CalendarSheets.shared
    @FocusState private var searchFocused: Bool

    var body: some View {
        withSheets(split)
            // The window's title is the period (the Window menu reads it), drawn in the period's line, not the toolbar.
            .navigationTitle(calendar.head?.steps.first ?? "")
            .toolbar(removing: .title)
            .toolbar { tools }
            .onExitCommand { if calendar.searching { calendar.closeSearch() } }
            // ⌘F and Search Events for “…” open the field and put the cursor in it.
            .onChange(of: calendar.searchFocus) { _, _ in searchFocused = true }
            .onChange(of: searchFocused) { _, focused in
                // The field left empty folds back into its button, as Apple's Calendar's does.
                if !focused, calendar.find.trimmingCharacters(in: .whitespaces).isEmpty { calendar.closeSearch() }
            }
    }

    private var split: some View {
        NavigationSplitView(columnVisibility: Binding(
            get: { calendar.sidebarShown ? .all : .detailOnly },
            set: { calendar.sidebarShown = $0 != .detailOnly })
        ) {
            sidebar
        } detail: {
            detail
        }
    }

    private var sidebar: some View {
        Group {
            switch calendar.sidebarMode {
            case .calendars: CalendarSidebar(calendar: calendar)
            case .invitations: InvitationsSidebar(events: events)
            }
        }
        .navigationSplitViewColumnWidth(min: 210, ideal: 250, max: 320)
        // The pair by the window's buttons shows and hides the sidebar, in place of the system's button (which SwiftUI
        // puts in the sidebar's column, so it is taken away there).
        .toolbar(removing: .sidebarToggle)
        // The pair in the sidebar's part of the toolbar, by the window's buttons.
        .toolbar { ToolbarItem { SidebarPair(calendar: calendar) } }
    }

    private var detail: some View {
        VStack(spacing: 0) {
            if let note = calendar.note {
                // The core's notice over the period, as a row of the window's bar (FM3's notice).
                ListNotice(kind: nil, words: note.title)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 4)
                    .background(.bar)
                    .accessibilityLabel(note.spoken)
            }
            PeriodLine(calendar: calendar)
            period
        }
        // The period (or the finds) is the window's first area for Tab, the sidebar its second.
        .area("period", order: 0)
    }

    @ViewBuilder private var period: some View {
        if calendar.searching, !calendar.find.trimmingCharacters(in: .whitespaces).isEmpty {
            SearchFinds(calendar: calendar)
        } else {
            switch calendar.view {
            case .day, .week: DaysView(calendar: calendar)
            case .month: MonthView(calendar: calendar)
            case .year: YearView(calendar: calendar)
            }
        }
    }

    @ToolbarContentBuilder private var tools: some ToolbarContent {
        // The sidebar hidden, its pair stays by the window's buttons.
        if !calendar.sidebarShown {
            ToolbarItem(placement: .navigation) { SidebarPair(calendar: calendar) }
        }
        // New Event alone at the sidebar's edge.
        ToolbarItem(placement: .navigation) {
            // New Event, its menu New Reminder (D-0082), as Apple's Calendar's + has both.
            Menu {
                Button(CalendarWords.newEvent) { events.newEvent() }
                Button(CalendarWords.newReminder) { ReminderModel.shared.newReminder() }
            } label: {
                Image(systemName: "plus")
            } primaryAction: {
                events.newEvent()
            }
                .help(CalendarWords.newEvent)
                .accessibilityLabel(CalendarWords.newEvent)
                .popover(isPresented: Binding(get: { events.newShown }, set: { if !$0 { events.dismissNew() } })) { NewEventCard() }
        }
        ToolbarItem(placement: .principal) {
            Picker("", selection: $calendar.view) {
                ForEach([CalendarView.day, .week, .month, .year], id: \.self) { view in
                    Text(CalendarWords.name(view)).tag(view)
                }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .controlSize(.large)
            .fixedSize()
            // A drag held over a segment opens that view (Day, Week, Month, Year), the segments sharing the width.
            .springLoaded(in: 4) { index in
                let views: [CalendarView] = [.day, .week, .month, .year]
                calendar.view = views[index]
            }
        }
        // Search one round button that opens its field, as Apple's Calendar's (SwiftUI's searchable field has no such
        // form on macOS).
        ToolbarItem(placement: .primaryAction) {
            if calendar.searching {
                TextField(CalendarWords.searchPrompt, text: $calendar.find)
                    .textFieldStyle(.roundedBorder)
                    .frame(width: 240)
                    .focused($searchFocused)
                    .onAppear { searchFocused = true }
                    .accessibilityAddTraits(.isSearchField)
            } else {
                Button { calendar.openSearchField() } label: { Image(systemName: "magnifyingglass") }
                    .help(CalendarWords.searchPrompt)
                    .accessibilityLabel(CalendarWords.searchPrompt)
            }
        }
    }

    /// The window's alert and sheets over the split.
    private func withSheets(_ content: some View) -> some View {
        content
            // The core's question before a change to a series: an alert, its choices as its buttons, Cancel last.
            .alert(events.question?.heading ?? "", isPresented: Binding(get: { events.question != nil }, set: { if !$0, let question = events.question { events.answer(question, with: nil) } }),
                   presenting: events.question) { question in
                ForEach(Array(question.choices.enumerated()), id: \.offset) { _, choice in
                    Button(choice.title) { events.answer(question, with: choice) }
                }
                Button(CalendarWords.cancel, role: .cancel) { events.answer(question, with: nil) }
            }
            .sheet(item: Binding(get: { ShareModel.shared.sheet.map(ShareShown.init) }, set: { if $0 == nil { ShareModel.shared.close() } })) { shown in
                ShareSheetView(share: ShareModel.shared, sheet: shown.sheet)
            }
            // The calendars' sheets (mac/Calendar/Sheets/): a sheet's own question shows over it, Delete Calendar…'s over
            // the window.
            .sheet(item: Binding(get: { sheets.sheet.map(SheetShown.init) }, set: { if $0 == nil { sheets.close() } })) { shown in
                CalendarSheetView(sheets: sheets, sheet: shown.sheet)
                    .sheet(item: $sheets.confirm) { confirming in CalendarConfirmView(sheets: sheets, confirming: confirming) }
            }
            .sheet(item: Binding(get: { sheets.job.map(JobShown.init) }, set: { if $0 == nil { sheets.endJob() } })) { shown in
                CalendarJobView(sheets: sheets, job: shown.job)
            }
            .sheet(item: Binding(get: { sheets.sheet == nil ? sheets.confirm : nil }, set: { sheets.confirm = $0 })) { confirming in
                CalendarConfirmView(sheets: sheets, confirming: confirming)
            }
    }
}

/// The period's line over the grid, as Apple's Calendar draws it (D-0081): the core's title in its parts, large, the month
/// bold and the year regular, at the leading end, and ‹ Today › at the trailing end, Today never dimmed.
private struct PeriodLine: View {
    let calendar: CalendarModel

    /// The head's parts, strong and regular in turn (`PeriodRow::parts`); the title's first step where there are none.
    private var title: AttributedString {
        let parts = calendar.head?.parts ?? []
        guard !parts.isEmpty else { return AttributedString(calendar.head?.steps.first ?? "") }
        var title = AttributedString()
        for (at, part) in parts.enumerated() {
            var piece = AttributedString(part)
            piece.font = .system(size: 28, weight: at.isMultiple(of: 2) ? .bold : .regular)
            title += piece
        }
        return title
    }

    var body: some View {
        HStack(alignment: .center) {
            Text(title)
                .font(.system(size: 28))
                .lineLimit(1)
                .accessibilityAddTraits(.isHeader)
                .accessibilityLabel(calendar.head?.spoken ?? "")
            Spacer(minLength: 8)
            HStack(spacing: 6) {
                Button { calendar.step(false) } label: { Image(systemName: "chevron.left") }
                    .buttonBorderShape(.circle)
                    .help(CalendarWords.previous)
                    .accessibilityLabel(CalendarWords.previous)
                    .springLoaded { calendar.step(false) }
                Button(CalendarWords.today) { _ = calendar.menuCommand("today") }
                    .buttonBorderShape(.capsule)
                Button { calendar.step(true) } label: { Image(systemName: "chevron.right") }
                    .buttonBorderShape(.circle)
                    .help(CalendarWords.next)
                    .accessibilityLabel(CalendarWords.next)
                    .springLoaded { calendar.step(true) }
            }
            .buttonStyle(.glass)
            .fixedSize()
        }
        .padding(.horizontal, 18)
        .padding(.top, 8)
        .padding(.bottom, 6)
    }
}

/// Zoom In's ⌃⌘+ on a keyboard where + needs Shift (a US one, whose = key carries it): ⌃⌘= zooms in too, as GNOME takes
/// Ctrl+equal beside Ctrl+plus (docs/shortcuts.md). A keyboard with + unshifted (a Danish one) gives + itself.
@MainActor
enum ZoomKey {
    private static var monitor: Any?

    static func install() {
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let held = event.modifierFlags.intersection([.command, .control, .option, .shift])
            guard held == [.command, .control], event.charactersIgnoringModifiers == "=" else { return event }
            return MainActor.assumeIsolated { CalendarModel.shared.menuCommand("zoom-in") } ? nil : event
        }
    }
}

/// The words of the window's own controls, as the core says them (cera_core::calendar_window::control_words).
@MainActor
enum CalendarWords {
    private static func word(_ at: Int) -> String {
        let words = CalendarModel.shared.rows.first { $0.kind == "words" }?.labels ?? []
        return words.indices.contains(at) ? words[at] : ""
    }

    static func name(_ view: CalendarView) -> String {
        switch view {
        case .day: word(0)
        case .week: word(1)
        case .month: word(2)
        case .year: word(3)
        }
    }

    static var previous: String { word(4) }
    static var next: String { word(5) }
    static var today: String { word(6) }
    static var searchPrompt: String { word(7) }
    static var previousMonth: String { word(8) }
    static var nextMonth: String { word(9) }
    static var undo: String { word(10) }
    static var tryAgain: String { word(11) }
    static var cancel: String { word(12) }
    static var newEvent: String { word(13) }
    static var starts: String { word(14) }
    static var ends: String { word(15) }
    static var allDay: String { word(16) }
    static var calendars: String { word(17) }
    static var event: String { word(18) }
    static var reminder: String { word(19) }
    static var newReminder: String { word(20) }
}

// MARK: The sidebar

/// A context menu's items as shown: those served, with no separator first, last or twice.
func shownItems(_ items: [CalendarAct]) -> [CalendarAct] {
    var shown: [CalendarAct] = []
    for item in items where item.act == "separator" || item.served {
        if item.act == "separator", shown.last.map({ $0.act == "separator" }) ?? true { continue }
        shown.append(item)
    }
    if shown.last?.act == "separator" { shown.removeLast() }
    return shown
}

private struct CalendarSidebar: View {
    @Bindable var calendar: CalendarModel

    /// The lines under each group's header: one level, the accounts' or the kinds' (the core's rows).
    private var sections: [(header: CalendarRow?, lines: [CalendarRow])] {
        var found: [(header: CalendarRow?, lines: [CalendarRow])] = []
        for line in calendar.sidebar {
            if line.kind == "account" || line.kind == "heading" {
                found.append((line, []))
            } else {
                if found.isEmpty { found.append((nil, [])) }
                found[found.count - 1].lines.append(line)
            }
        }
        return found
    }

    var body: some View {
        VStack(spacing: 0) {
            List(selection: Binding(get: { calendar.chosenCalendar }, set: { calendar.choose(calendar: $0) })) {
                ForEach(Array(sections.enumerated()), id: \.offset) { _, section in
                    if let header = section.header {
                        Section {
                            lines(section.lines)
                        } header: {
                            Text(header.name).accessibilityAddTraits(.isHeader).accessibilityLabel(header.spoken)
                        }
                    } else {
                        lines(section.lines)
                    }
                }
            }
            .listStyle(.sidebar)
            .area("sidebar", order: 1)
            if let head = calendar.upNext {
                // Up Next above the mini month, where D-0072 puts it, while the person shows it.
                Divider().padding(.horizontal, 12)
                UpNext(calendar: calendar, head: head, events: calendar.upNextEvents).padding(.horizontal, 10).padding(.vertical, 8)
            }
            if let mini = calendar.miniMonth {
                // A divider above the mini month, as Apple's sidebar has.
                Divider().padding(.horizontal, 12)
                MiniMonth(calendar: calendar, mini: mini).padding(.horizontal, 10).padding(.vertical, 10)
            }
        }
    }

    @ViewBuilder
    private func lines(_ lines: [CalendarRow]) -> some View {
        ForEach(lines, id: \.key) { line in
            switch line.kind {
            case "calendar":
                CalendarLine(calendar: calendar, line: line).tag(line.calendar)
            case "reminders":
                // This computer's Scheduled Reminders (D-0082), untagged: it is no calendar a new one goes to.
                ReminderLine(calendar: calendar, line: line)
            case "booking-heading":
                BookingHeading(calendar: calendar, line: line)
            case "booking":
                BookingLine(calendar: calendar, line: line)
            case "invitations":
                // The toolbar's pair draws it.
                EmptyView()
            default:
                Text(line.name).font(.caption).foregroundStyle(.secondary)
            }
        }
    }
}

private struct CalendarLine: View {
    let calendar: CalendarModel
    let line: CalendarRow
    @State private var targeted = false

    var body: some View {
        HStack(spacing: 8) {
            Toggle(isOn: Binding(get: { line.shown }, set: { _ in calendar.toggle(line) })) {
                Text(line.name).lineLimit(1)
            }
            .toggleStyle(.checkbox)
            .tint(calendarColour(line.colour))
            Spacer(minLength: 0)
            // A shared calendar's person and a subscribed one's waves at the row's end, as Apple's sidebar has them.
            switch line.mark {
            case "shared": Image(systemName: "person.crop.circle").foregroundStyle(.secondary)
            case "subscribed": Image(systemName: "dot.radiowaves.right").foregroundStyle(.secondary)
            default: EmptyView()
            }
        }
        .padding(.vertical, 3)
        .background {
            if targeted { RoundedRectangle(cornerRadius: 5).stroke(Color.accentColor, lineWidth: 2).padding(-2) }
        }
        // An event dropped here moves to this calendar, ⌥ copies it (the core decides and words it); an `.ics` file is
        // imported into it, Import… asking first.
        .onDrop(of: [.ceraItems, .fileURL], delegate: CalendarRowDrop(items: CeraItemsDrop(onto: .calendar(calendar: line.calendar ?? ""), targeted: $targeted) { carried, modifier in
            if let target = line.calendar { EventModel.shared.dropped(carried, onto: target, modifier: modifier) }
        }, calendar: line.calendar, targeted: $targeted))
        .accessibilityElement(children: .combine)
        .accessibilityLabel(line.spoken)
        .accessibilityAddTraits(.isToggle)
        .accessibilityAction { calendar.toggle(line) }
        // Only what applies: a context menu hides what the Event and File menus dim (Context menus).
        .contextMenu {
            ForEach(Array(shownItems(line.menu).enumerated()), id: \.offset) { _, item in
                if item.act == "separator" {
                    Divider()
                } else {
                    Button(item.title) { calendar.act(item.act, line) }
                }
            }
        }
    }
}

/// A drop on a calendar's row: Cera's events as `CeraItemsDrop` takes them, else `.ics` files, imported into the calendar
/// (what the core says of them shows while they hover).
private struct CalendarRowDrop: DropDelegate {
    let items: CeraItemsDrop
    let calendar: String?
    @Binding var targeted: Bool

    private func carriesItems(_ info: DropInfo) -> Bool { info.hasItemsConforming(to: [.ceraItems]) }

    func validateDrop(info: DropInfo) -> Bool { carriesItems(info) || (calendar != nil && info.hasItemsConforming(to: [.fileURL])) }

    func dropEntered(info: DropInfo) {
        if carriesItems(info) { return items.dropEntered(info: info) }
        let files = info.itemProviders(for: [.fileURL])
        let targeted = $targeted
        Task { @MainActor in
            let operation = CeraDrag.shared.files(await CeraDrag.fileNames(in: files), onto: .calendar)
            targeted.wrappedValue = !operation.isEmpty
        }
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        if carriesItems(info) { return items.dropUpdated(info: info) }
        return DropProposal(operation: CeraDrag.shared.hint?.refused == false ? .copy : .forbidden)
    }

    func dropExited(info: DropInfo) {
        if carriesItems(info) { return items.dropExited(info: info) }
        targeted = false
        CeraDrag.shared.left()
    }

    func performDrop(info: DropInfo) -> Bool {
        if carriesItems(info) { return items.performDrop(info: info) }
        targeted = false
        let refused = CeraDrag.shared.hint?.refused != false
        CeraDrag.shared.left()
        guard !refused, let calendar, let file = info.itemProviders(for: [.fileURL]).first else { return false }
        _ = file.loadObject(ofClass: NSURL.self) { object, _ in
            guard let url = (object as? NSURL) as URL? else { return }
            Task { @MainActor in CalendarSheets.shared.importOpened(url, into: calendar) }
        }
        return true
    }
}

/// The booking pages' heading under an account's calendars, with New Booking Page… where the account may make one.
private struct BookingHeading: View {
    let calendar: CalendarModel
    let line: CalendarRow

    var body: some View {
        HStack {
            Text(line.name).font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            Spacer(minLength: 0)
            if let new = line.menu.first(where: { $0.act == "new-booking-page" }) {
                Button { calendar.act(new.act, line) } label: { Image(systemName: "plus") }
                    .buttonStyle(.borderless)
                    .help(new.title)
                    .accessibilityLabel(new.title)
            }
        }
        .padding(.top, 4)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(line.spoken)
        .accessibilityAddTraits(.isHeader)
    }
}

/// A booking page: its calendar's colour, its name, a mark where its signatures do not hold; a click copies its link
/// (as GNOME's row does), the menu edits or deletes it.
private struct BookingLine: View {
    let calendar: CalendarModel
    let line: CalendarRow

    var body: some View {
        let copy = line.menu.first { $0.act == "copy-booking-link" }
        HStack(spacing: 6) {
            Circle().fill(calendarColour(line.colour)).frame(width: 9, height: 9)
            Text(line.name).lineLimit(1)
            Spacer(minLength: 0)
            if line.mark == "unverified" {
                Image(systemName: "exclamationmark.triangle").foregroundStyle(.orange).font(.caption)
            }
        }
        .contentShape(Rectangle())
        .onTapGesture { if let copy { calendar.act(copy.act, line) } }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(line.spoken)
        .accessibilityAddTraits(.isButton)
        .accessibilityAction { if let copy { calendar.act(copy.act, line) } }
        .help(copy?.title ?? "")
        .contextMenu {
            ForEach(Array(shownItems(line.menu).enumerated()), id: \.offset) { _, item in
                if item.act == "separator" {
                    Divider()
                } else {
                    Button(item.title) { calendar.act(item.act, line) }
                }
            }
        }
    }
}

/// The mini month, as Apple's sidebar has it (D-0081): its month centred between its arrows, the weekdays' letters, the
/// weeks' numbers in a column with a thin rule after it where week numbers show, 42 days as wide as the sidebar, today
/// red and the day shown in Day ringed; no dots and no band. Its arrows move it alone; a click shows the day.
/// Up Next: today's events still to come, as the core lists and words them (`calendar_up_next`), each opening its event
/// and a meeting's Join under it, prominent from shortly before it starts.
private struct UpNext: View {
    let calendar: CalendarModel
    let head: PeriodRow
    let events: [PeriodRow]

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline) {
                Text(head.title).font(.subheadline.weight(.semibold)).foregroundStyle(.secondary).accessibilityAddTraits(.isHeader)
                Spacer(minLength: 0)
                if head.count > 0 { Text(verbatim: "\(head.count)").font(.subheadline).foregroundStyle(.secondary).accessibilityHidden(true) }
            }
            .accessibilityElement(children: .combine)
            .accessibilityLabel(head.spoken)
            if let nothing = head.detail {
                Text(nothing).font(.callout).foregroundStyle(.secondary).accessibilityHidden(true)
            }
            // A long day scrolls within its room, the mini month staying in view.
            ScrollView {
                VStack(alignment: .leading, spacing: 8) {
                    ForEach(events, id: \.key) { row in UpNextLine(calendar: calendar, row: row) }
                }
            }
            .frame(maxHeight: events.count > 3 ? 190 : nil)
            .fixedSize(horizontal: false, vertical: events.count <= 3)
        }
    }
}

private struct UpNextLine: View {
    let calendar: CalendarModel
    let row: PeriodRow

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button { calendar.open(upNext: row) } label: {
                HStack(alignment: .top, spacing: 7) {
                    RoundedRectangle(cornerRadius: 1.5).fill(calendarColour(row.colour)).frame(width: 3)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(row.title).font(.callout.weight(.medium)).lineLimit(1)
                        if let when = row.detail { Text(when).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
                        if let place = row.lines.first { Text(place).font(.caption).foregroundStyle(.secondary).lineLimit(1) }
                    }
                    Spacer(minLength: 0)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityLabel(row.spoken)
            if let join = row.join {
                joinButton(join).controlSize(.small).padding(.leading, 10)
            }
        }
    }

    @ViewBuilder
    private func joinButton(_ join: PeriodJoin) -> some View {
        let button = Button(join.title) { ClientModel.shared.openLink(join.link) }
        if join.prominent { button.buttonStyle(.borderedProminent) } else { button.buttonStyle(.bordered) }
    }
}

private struct MiniMonth: View {
    let calendar: CalendarModel
    let mini: PeriodRow

    private var numbers: Bool { !mini.secondary.isEmpty }

    var body: some View {
        VStack(spacing: 6) {
            HStack {
                Button { calendar.stepMini(false) } label: { Image(systemName: "chevron.left") }.buttonStyle(.borderless)
                    .accessibilityLabel(CalendarWords.previousMonth)
                    .springLoaded { calendar.stepMini(false) }
                Spacer()
                Text(mini.title).font(.callout.weight(.semibold))
                Spacer()
                Button { calendar.stepMini(true) } label: { Image(systemName: "chevron.right") }.buttonStyle(.borderless)
                    .accessibilityLabel(CalendarWords.nextMonth)
                    .springLoaded { calendar.stepMini(true) }
            }
            Grid(horizontalSpacing: 0, verticalSpacing: 4) {
                GridRow {
                    if numbers { Color.clear.frame(width: 24, height: 1) }
                    ForEach(Array(mini.labels.enumerated()), id: \.offset) { _, label in
                        Text(label).font(.caption.weight(.medium)).foregroundStyle(.secondary).frame(maxWidth: .infinity)
                    }
                }
                ForEach(0..<(mini.cells.count / 7), id: \.self) { week in
                    GridRow {
                        if numbers {
                            Text(mini.secondary[safe: week] ?? "").font(.caption.monospacedDigit()).foregroundStyle(.tertiary)
                                .frame(width: 24)
                                .overlay(alignment: .trailing) { Rectangle().fill(Color(nsColor: .separatorColor)).frame(width: 0.5).padding(.vertical, -2) }
                        }
                        ForEach(mini.cells[(week * 7)..<min(week * 7 + 7, mini.cells.count)], id: \.date) { cell in
                            Button { calendar.show(day: cell.date) } label: { MiniDay(cell: cell) }
                                .buttonStyle(.plain)
                                .accessibilityLabel(cell.spoken)
                                // A drag held over a day shows it, and goes on there.
                                .springLoaded { calendar.show(day: cell.date) }
                        }
                    }
                }
            }
        }
    }
}

private struct MiniDay: View {
    let cell: DayCell

    var body: some View {
        let today = cell.states.contains("today")
        let other = cell.states.contains("other-month")
        Text(cell.number)
            .font(.callout.monospacedDigit().weight(other ? .regular : .medium))
            .foregroundStyle(today ? Color.white : (other ? Color.secondary : Color.primary))
            .frame(width: 24, height: 22)
            .background {
                if today { Circle().fill(Color.red) } else if cell.states.contains("ring") { Circle().fill(Color.secondary.opacity(0.25)) }
            }
            .frame(maxWidth: .infinity)
            .contentShape(Rectangle())
    }
}

// MARK: Search Events' finds

private struct SearchFinds: View {
    let calendar: CalendarModel

    var body: some View {
        let rows = calendar.found
        if rows.count <= 1, let note = rows.first, note.kind == "note" {
            EmptyState(title: note.title, symbol: "magnifyingglass", words: note.detail)
        } else {
            List {
                ForEach(rows, id: \.key) { row in
                    switch row.kind {
                    case "section": Text(row.title).font(.title3.weight(.semibold)).padding(.top, 8).accessibilityAddTraits(.isHeader)
                    case "day":
                        Text(row.title).font(.headline).foregroundStyle(row.states.contains("today") ? Color.red : Color.primary)
                            .accessibilityAddTraits(.isHeader)
                    case "event":
                        // A find chosen: its day shown, the event selected with its popover open there.
                        Button { calendar.choose(found: row) } label: {
                            HStack(spacing: 8) {
                                Circle().fill(calendarColour(row.colour)).frame(width: 8, height: 8)
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(row.title)
                                    if let detail = row.detail { Text(detail).font(.caption).foregroundStyle(.secondary) }
                                }
                            }
                        }
                        .buttonStyle(.plain)
                        .accessibilityLabel(row.spoken)
                    default:
                        Text(row.title).font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
        }
    }
}
#endif
