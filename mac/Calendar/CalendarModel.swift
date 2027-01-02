// The Calendar app's model (docs/design/mac.md, 3.3; DESIGN.md, "The Calendar window"): the core's views for its
// window, the sidebar (View::CalendarSidebar), the period shown (View::CalendarPeriod) and Search Events' finds
// (View::CalendarSearch), each opened with a listener of its own, so a row set is known for the view it came from.
// Every word, every layout and every rule is the core's (cera_core::calendar_window, remote::calendar); this model
// keeps the rows, which view and day the person chose, the event whose card is open, and sends the sidebar's checks
// and Go To's facts. Nothing here decides.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import SwiftUI

@MainActor
@Observable
final class CalendarModel {
    static let shared = CalendarModel()

    /// The sidebar's lines, in order, as the core last said them.
    private(set) var sidebar: [CalendarRow] = []
    /// The period's rows, as the core laid them out.
    private(set) var rows: [PeriodRow] = []
    /// Search Events' finds for `find`.
    private(set) var found: [PeriodRow] = []
    /// Day, Week, Month or Year.
    var view: CalendarView = .week {
        didSet {
            guard view != oldValue else { return }
            // Another view shows the period holding the day from its own start: a sideways Week's first day is let go.
            holding = true
            first = nil
            shift = 0
            holding = false
            openPeriod()
        }
    }
    /// Week's first day shown where the person scrolled it sideways (D-0081): none for the week from the week start.
    private(set) var first: String? {
        didSet { if first != oldValue, !holding { openPeriod() } }
    }
    /// A change of the day and the first day together opens the period once.
    private var holding = false
    /// How far Week's days are scrolled sideways, in points, while the person scrolls (positive: earlier days come in
    /// from the leading side); back to none once the core lays out the days from the day scrolled to.
    var shift: CGFloat = 0
    /// The first day the core is asked to lay out after a sideways scroll: the shift goes once its rows come.
    private var shiftingTo: String?
    /// The days laid out on each side of Week's seven, so a sideways scroll has them drawn as it goes.
    static let lead: UInt32 = 7
    /// The day the period holds, `YYYY-MM-DD`; today's until the person moves.
    var date: String = CalendarModel.today() {
        didSet {
            guard date != oldValue else { return }
            following = true
            mini = date
            following = false
            openPeriod()
        }
    }
    /// The month the mini month shows, moved on its own by its arrows.
    var mini: String = CalendarModel.today() {
        didSet { if mini != oldValue, !following { openPeriod() } }
    }
    /// The mini month follows the day shown, opening the period once.
    private var following = false
    /// The time grid's hour, in points, as the grid draws it (for the core's shortest tile).
    var hour: UInt32 = 48 {
        didSet { if hour != oldValue { openPeriod() } }
    }
    /// A zoom of the hours is on its way (the core's answer shows as a new height), and the point down the viewport that
    /// keeps its hour where it is: none for the keys and the menu, which keep the view's centre.
    var zooming = false
    var zoomAnchor: CGFloat?
    /// The room under a Month day's number, in points, where the core lays out its bars and dot rows.
    var monthRoom: UInt32 = 100 {
        didSet { if monthRoom != oldValue, view == .month { openPeriod() } }
    }
    /// What is typed in the search field: the finds take the grid's place while it holds words.
    var find = "" {
        didSet { if find != oldValue { openSearch() } }
    }
    /// The window's sidebar is shown, kept between runs (D-0085, "The next batch").
    var sidebarShown = UserDefaults.standard.object(forKey: "CalendarSidebarShown") as? Bool ?? true {
        didSet { UserDefaults.standard.set(sidebarShown, forKey: "CalendarSidebarShown") }
    }
    /// What the sidebar shows: the calendars, or Invitations (Apple's Inbox, D-0081), kept between runs.
    var sidebarMode: SidebarMode = SidebarMode(rawValue: UserDefaults.standard.string(forKey: "CalendarSidebarMode") ?? "") ?? .calendars {
        didSet { UserDefaults.standard.set(sidebarMode.rawValue, forKey: "CalendarSidebarMode") }
    }

    enum SidebarMode: String {
        case calendars, invitations
    }

    /// The toolbar's pair by the window's buttons: a press shows the sidebar with what it names, or hides the sidebar
    /// where it shows that already, as Apple's Calendar's pair does.
    func toggleSidebar(_ mode: SidebarMode) {
        if sidebarShown, sidebarMode == mode {
            sidebarShown = false
        } else {
            sidebarMode = mode
            sidebarShown = true
        }
        if mode == .invitations, sidebarShown { EventModel.shared.readInvitations() }
    }
    /// The search field is shown (⌘F, Search Events for “…”).
    var searching = false
    /// The event selected, by its row's key (EventModel keeps it).
    var opened: String?
    /// The calendar last chosen in the sidebar (its check or its menu), whose account a new calendar goes to.
    private(set) var chosenCalendar: String?
    /// An event to open once the period shows it (a route, a find chosen): its account, calendar and event.
    private var toOpen: String?
    /// Changed to take the focus to the search field.
    private(set) var searchFocus = 0

    private var sidebarView: OpenView?
    private var periodView: OpenView?
    private var searchView: OpenView?
    private var periodGeneration = 0
    private var searchGeneration = 0
    private var started = false

    var head: PeriodRow? { rows.first { $0.kind == "head" } }
    var note: PeriodRow? { rows.first { $0.kind == "note" } }
    var miniMonth: PeriodRow? { rows.first { $0.kind == "mini" } }
    /// Up Next's head (its title, count, and its words when nothing more is today), while the person shows it (D-0072).
    var upNext: PeriodRow? { rows.first { $0.kind == "up-next" } }
    /// Today's events still to come, in Up Next's order.
    var upNextEvents: [PeriodRow] { rows.filter { $0.kind == "up-next-event" } }
    var hours: PeriodRow? { rows.first { $0.kind == "hours" } }

    /// The event whose card is open, while the period still lays it out.
    var openedRow: PeriodRow? {
        guard let opened else { return nil }
        return rows.first { $0.key == opened } ?? found.first { $0.key == opened }
    }

    static func today() -> String {
        let parts = Calendar.current.dateComponents([.year, .month, .day], from: Date())
        return String(format: "%04d-%02d-%02d", parts.year ?? 2026, parts.month ?? 1, parts.day ?? 1)
    }

    /// Starts the views once the connection is the core's: the sidebar and the period.
    func start() {
        guard !started else { return }
        started = true
        ClientModel.shared.windowCommand = { [weak self] command in
            self?.menuCommand(command) == true || EventModel.shared.menuCommand(command)
        }
        MenuServing.stands = { item in CalendarModel.shared.stands(item) ?? EventModel.shared.stands(item) }
        MenuServing.title = { item in CalendarModel.shared.title(item) }
        EventModel.shared.start()
        GoToModel.cardHidden = { CardPopover.cover(false) }
        GoToModel.calendarFacts = { CalendarModel.shared.facts }
        GoToModel.calendarAct = { act, value in CalendarModel.shared.goToAct(act, value) }
        sidebarView = ClientModel.shared.open(.calendarSidebar, listener: CalendarListener(kind: .sidebar, generation: 0))
        openPeriod()
    }

    func restart() {
        started = false
        for open in [sidebarView, periodView, searchView] { open?.close() }
        sidebarView = nil
        periodView = nil
        searchView = nil
        start()
        openSearch()
    }

    private func openPeriod() {
        guard started else { return }
        periodGeneration += 1
        // The view before is closed once the next is open, so the reading the two share is kept between them.
        let before = periodView
        periodView = ClientModel.shared.open(
            .calendarPeriod(view: view, date: date, mini: mini, hour: hour,
                            month: MonthRoom(room: monthRoom, bar: UInt32(MonthView.bar), dot: UInt32(MonthView.dot)),
                            font: Self.tileFont, first: first, lead: view == .week ? Self.lead : 0),
            listener: CalendarListener(kind: .period, generation: periodGeneration))
        before?.close()
    }

    /// The height of a line of a tile's title and of its time as the grid draws them (`TimeGridView.draw`), in tenths of a
    /// point, for the core to count the lines each tile holds.
    static let tileFont: TileFont = {
        let layout = NSLayoutManager()
        let line = { (font: NSFont) in UInt32((layout.defaultLineHeight(for: font) * 10).rounded()) }
        return TileFont(title: line(tileTitleFont), time: line(tileLineFont))
    }()

    /// A tile's title and its lines (place, time), as Apple's Calendar's Week draws them, measured beside it (D-0144):
    /// 12 points semibold and 12 regular.
    static let tileTitleFont = NSFont.systemFont(ofSize: 12, weight: .semibold)
    static let tileLineFont = NSFont.systemFont(ofSize: 12)

    private func openSearch() {
        searchView?.close()
        searchView = nil
        searchGeneration += 1
        guard started, !find.trimmingCharacters(in: .whitespaces).isEmpty else {
            found = []
            return
        }
        searchView = ClientModel.shared.open(.calendarSearch(find: find), listener: CalendarListener(kind: .search, generation: searchGeneration))
    }

    /// What the window shows, for Go To's commands over it and how a date typed reads there.
    var facts: CalendarFacts {
        CalendarFacts(view: view, date: date, sidebar: sidebarShown, dayFirst: Self.dayFirst, selected: EventModel.shared.paneKey)
    }

    /// The locale writes numeric dates day first.
    static var dayFirst: Bool {
        let format = DateFormatter.dateFormat(fromTemplate: "dMy", options: 0, locale: .current) ?? "d/M/y"
        let day = format.firstIndex(of: "d")
        let month = format.firstIndex(of: "M")
        guard let day, let month else { return true }
        return day < month
    }

    /// What the core carried to this window (`ClientModel.place`): an event shown in its period with its card open,
    /// tomorrow in Day. Taken, so it is not done twice; any other route is not this window's yet.
    func take(_ route: Route?) {
        guard let route else { return }
        switch route {
        case .event(let account, let calendar, let event, let start, _):
            let day = Date(timeIntervalSince1970: TimeInterval(start))
            go(Self.iso(day), first: nil)
            toOpen = "\(account)/\(calendar)/\(event)/"
            openIfShown()
        case .showDay(let shownView, let day):
            // Where the window was left (the core's `CalendarPlace::opening`: the view kept, on today unless it was left
            // less than an hour ago).
            view = shownView
            go(day, first: nil)
        case .tomorrow:
            view = .day
            go(Self.iso(Calendar.current.date(byAdding: .day, value: 1, to: Date()) ?? Date()), first: nil)
        case .invitations:
            go(Self.today(), first: nil)
            sidebarMode = .invitations
            sidebarShown = true
            EventModel.shared.readInvitations()
        case .newEventWith(let name, let address, let account):
            EventModel.shared.newEventWith(name: name, address: address, account: account)
        case .newEventFromMessage(let account, let id):
            EventModel.shared.newEventFromMessage(account: account, id: id)
        default: return
        }
        ClientModel.shared.place = nil
    }

    static func iso(_ day: Date) -> String {
        let parts = Calendar.current.dateComponents([.year, .month, .day], from: day)
        return String(format: "%04d-%02d-%02d", parts.year ?? 2026, parts.month ?? 1, parts.day ?? 1)
    }

    /// The event a route or a find asked for, once the period lays it out: selected, its popover open beside it.
    private func openIfShown() {
        guard let toOpen else { return }
        // The occurrence asked for where the period shows it, else the event's first (a key with no minute, or a
        // minute the event no longer has).
        let event = toOpen.hasSuffix("/") ? toOpen : toOpen.split(separator: "/").dropLast().joined(separator: "/") + "/"
        let events = rows.filter { $0.kind == "event" }
        if let row = events.first(where: { eventKey($0.key) == toOpen }) ?? events.first(where: { eventKey($0.key).hasPrefix(event) }) {
            self.toOpen = nil
            EventModel.shared.open(row.key)
            CardPopover.show(key: row.key)
        }
    }

    /// An Up Next event chosen: selected with its card open where the period shows it, today shown first where it does
    /// not (Up Next lists today's events only).
    func open(upNext row: PeriodRow) {
        toOpen = eventKey(row.key)
        openIfShown()
        if toOpen != nil { go(Self.today(), first: nil) }
    }

    /// The event `key` (an occurrence's `account/calendar/event/minute`) opened once the period shows it.
    func openWhenShown(_ key: String) {
        toOpen = key
        openIfShown()
    }

    /// An event row's occurrence key (`account/calendar/event/minute`), after the area and place the period gives it.
    func eventKey(_ key: String) -> String {
        guard key.hasPrefix("e:") else { return key }
        // e:grid:<day>:<key>, e:all-day:<day>:<key>, e:month:<week>:<day>:<key>, e:dot:<week>:<day>:<key>
        let parts = key.split(separator: ":", omittingEmptySubsequences: false)
        let skip = parts.count > 1 && (parts[1] == "month" || parts[1] == "dot") ? 4 : 3
        return parts.dropFirst(skip).joined(separator: ":")
    }

    // MARK: What the core says

    fileprivate func told(_ rows: ViewRows, kind: CalendarListener.Kind, generation: Int) {
        switch (kind, rows) {
        case (.sidebar, .calendarSidebar(let rows)):
            sidebar = rows
        case (.period, .calendarPeriod(let rows)) where generation == periodGeneration:
            // The days from the day scrolled to are laid out: the scroll's shift is what they now show.
            if let shiftingTo, rows.first(where: { $0.kind == "head" })?.date == shiftingTo {
                self.shiftingTo = nil
                shift = 0
            }
            self.rows = rows
            openIfShown()
            EventModel.shared.rowsChanged(rows)
            ReminderModel.shared.rowsChanged(rows)
            if let opened, !rows.contains(where: { $0.key == opened }), !found.contains(where: { $0.key == opened }) {
                // The same event under its new place (moved by a ring), else the card closes.
                let key = eventKey(opened)
                self.opened = rows.first { $0.kind == "event" && eventKey($0.key) == key }?.key
            }
        case (.search, .calendarSearch(let rows)) where generation == searchGeneration:
            found = rows
        default: break
        }
    }

    // MARK: What the person does

    /// A command of the core's over a calendar (`calendar-show`, `calendar-hide`, `calendar-only`), its words said
    /// where Proton refuses it.
    func calendarCommand(_ name: String, calendar: String? = nil, account: String? = nil) {
        guard let client = ClientModel.shared.client else { return }
        let command = Command(name: name, account: account, ids: [], threads: false, place: nil, rows: calendar.map { [$0] } ?? [], view: nil, to: nil)
        Task {
            switch await client.command(command: command) {
            case .done: break
            case .refused(let words), .lost(let words): ClientModel.shared.say(words)
            }
        }
    }

    /// A calendar's row chosen in the sidebar (highlighted, as Apple's sidebar does): the account a new calendar goes to.
    func choose(calendar key: String?) {
        chosenCalendar = key
    }

    /// A calendar's check in the sidebar.
    func toggle(_ row: CalendarRow) {
        guard let calendar = row.calendar else { return }
        chosenCalendar = calendar
        // ⌥⌘-click shows only this calendar, as Calendar.app's does; the act is the one the row's own menu offers.
        if NSEvent.modifierFlags.isSuperset(of: [.option, .command]), row.menu.contains(where: { $0.act == "calendar-only" && $0.served }) {
            calendarCommand("calendar-only", calendar: calendar)
            return
        }
        calendarCommand(row.shown ? "calendar-hide" : "calendar-show", calendar: calendar)
    }

    /// An item of a calendar's menu, by the core's act; those not served are dimmed.
    func act(_ act: String, _ row: CalendarRow) {
        let sheets = CalendarSheets.shared
        // A booking page's row (its key `<account>/<page>`) or its heading (New Booking Page…): not a calendar chosen.
        switch act {
        case "new-booking-page":
            sheets.open("new-booking-page", calendar: row.account.map { "\($0)/" } ?? chosenCalendar)
            return
        case "edit-booking-page":
            if let page = row.calendar { sheets.open("edit-booking-page", calendar: page) }
            return
        case "copy-booking-link", "delete-booking-page":
            if let page = row.calendar { sheets.booking(page, act: act) }
            return
        default: break
        }
        guard let key = row.calendar else { return }
        chosenCalendar = key
        switch act {
        case "calendar-only": calendarCommand("calendar-only", calendar: key)
        case "calendar-settings": sheets.open("calendar-settings", calendar: key)
        case "calendar-import": sheets.open("import", calendar: key)
        case "calendar-export": sheets.export(key)
        case "calendar-delete": sheets.deleteCalendar(key)
        case "calendar-share": ShareModel.shared.open(key)
        default: ClientModel.shared.note("a calendar act this build does not do yet: \(act)")
        }
    }

    /// The head's steps: the period before or after, as the core says where each goes; a Week scrolled sideways steps
    /// seven days from its first day shown, and stays sideways.
    func step(_ forward: Bool) {
        guard let head, head.labels.count >= 2 else { return }
        let to = forward ? head.labels[1] : head.labels[0]
        go(to, first: head.states.contains("sideways") ? to : nil)
    }

    /// The day `to` shown, Week from `first` where it is scrolled sideways: the period opened once.
    func go(_ to: String, first newFirst: String?) {
        let opens = date == to && first != newFirst
        holding = true
        first = newFirst
        shift = 0
        shiftingTo = nil
        holding = false
        if opens { openPeriod() } else { date = to }
    }

    /// Week scrolled sideways by `days` whole days (negative: back): the seven from the day the scroll ended on, the
    /// core's own day rows saying which it is (the first shown is the head's `row`th laid out).
    func scrolled(byDays days: Int) {
        guard view == .week, days != 0, let head else { return }
        let laid = rows.filter { $0.kind == "day" }.sorted { $0.day < $1.day }
        let at = Int(head.row) + days
        guard laid.indices.contains(at), let to = laid[at].date else { return }
        holding = true
        first = to
        holding = false
        shiftingTo = to
        if date != to { date = to } else { openPeriod() }
    }

    /// Whether Week may scroll sideways: seven days a week (five are paged, as GNOME's).
    var scrollsSideways: Bool { view == .week && head?.day == 7 }

    /// The mini month's arrows: its month alone.
    func stepMini(_ forward: Bool) {
        guard let steps = miniMonth?.steps, steps.count >= 2 else { return }
        mini = forward ? steps[1] : steps[0]
    }

    /// A day shown: in Day from Year and Month's day numbers, else in the view shown (a Week from its week start).
    func show(day: String, in shown: CalendarView? = nil) {
        if let shown { view = shown }
        go(day, first: nil)
    }

    static func parse(_ text: String) -> Date? {
        let parts = text.split(separator: "-").compactMap { Int($0) }
        guard parts.count == 3 else { return nil }
        return Calendar.current.date(from: DateComponents(year: parts[0], month: parts[1], day: parts[2], hour: 12))
    }

    func openSearchField(with text: String? = nil) {
        searching = true
        if let text { find = text }
        searchFocus += 1
    }

    func closeSearch() {
        find = ""
        searching = false
    }

    /// A find chosen: its day shown and its card open there.
    func choose(found row: PeriodRow) {
        guard row.kind == "event" else { return }
        toOpen = row.key
        if let day = row.date { go(day, first: nil) }
        closeSearch()
        openIfShown()
    }

    /// The Calendar's commands the menus and Go To serve (cera_core::mac_menus::CALENDAR_IN_THE_MENUS).
    func menuCommand(_ name: String) -> Bool {
        switch name {
        case "view-day": view = .day
        case "view-week": view = .week
        case "view-month": view = .month
        case "view-year": view = .year
        case "today": go(head?.labels.last ?? Self.today(), first: nil)
        case "next": step(true)
        case "previous": step(false)
        case "sidebar": toggleSidebar(.calendars)
        case "show-all-calendars": calendarCommand("show-all-calendars")
        case "find-events": openSearchField()
        case "go-to-date": GoToModel.shared.openDates()
        case "new-calendar", "subscribe-calendar", "add-holidays": CalendarSheets.shared.open(name)
        case "import-events": CalendarSheets.shared.open("import")
        case "zoom-in", "zoom-out", "zoom-reset": zoom(name)
        case "show-up-next": calendarCommand("show-up-next")
        // Go To's New Reminder and Show or Hide Reminders (D-0082): the + menu's item and the sidebar row's other state.
        case "new-reminder": ReminderModel.shared.newReminder()
        case "show-reminders": calendarCommand("show-reminders")
        case "refresh": calendarCommand("refresh")
        default: return false
        }
        return true
    }

    // MARK: The zoom of the hours

    /// The View menu's commands titled by the window's state, in the order the core words them in the head's `lines`
    /// (`calendar_window::MENU_COMMANDS`): the three zoom commands, then Show or Hide Up Next.
    private static let menuCommands = ["zoom-in", "zoom-out", "zoom-reset", "show-up-next"]

    /// What the core says such an item does now ("Zoom In to 10 Hours", "Hide Up Next"), empty where it would do nothing.
    private func menuWords(_ command: String?) -> String? {
        guard let command, let at = Self.menuCommands.firstIndex(of: command) else { return nil }
        let lines = head?.lines ?? []
        return lines.indices.contains(at) ? lines[at] : ""
    }

    /// A zoom item of the View menu is dimmed where the core says it would do nothing (Month and Year have no hours).
    func stands(_ item: MenuItem) -> (shown: Bool, enabled: Bool)? {
        menuWords(item.command).map { (true, !$0.isEmpty) }
    }

    /// The item's title as the core words it for the hours shown and whether Up Next shows.
    func title(_ item: MenuItem) -> String? {
        menuWords(item.command).flatMap { $0.isEmpty ? nil : $0 }
    }

    /// A zoom command sent to the core (kept on this computer, shown at once), the hour under `anchor` (points down the
    /// viewport) staying where it is, the view's centre where none.
    func zoom(_ command: String, anchor: CGFloat? = nil) {
        zooming = true
        zoomAnchor = anchor
        calendarCommand(command)
        // A step that does nothing changes no height: the wait for one ends.
        Task {
            try? await Task.sleep(for: .seconds(1))
            zooming = false
            zoomAnchor = nil
        }
    }

    /// Go To's acts over this window: a day shown, Search Events with the words typed.
    func goToAct(_ act: String, _ value: String) -> Bool {
        switch act {
        case "show-date":
            let parts = value.split(separator: " ")
            guard let day = parts.first else { return false }
            show(day: String(day), in: parts.count > 1 ? .week : nil)
        case "search-events":
            openSearchField(with: value)
        case "calendar-settings":
            CalendarSheets.shared.open("calendar-settings", calendar: value)
        case "event":
            EventModel.shared.act(value)
        case "zone":
            EventModel.shared.zonePicked(value)
        default: return false
        }
        return true
    }
}

/// What cera-client tells the model for one view, taken to the main actor in the order it came.
final class CalendarListener: ViewListener {
    enum Kind { case sidebar, period, search }

    let kind: Kind
    let generation: Int

    init(kind: Kind, generation: Int) {
        self.kind = kind
        self.generation = generation
    }

    func rows(rows: ViewRows) {
        let (kind, generation) = (self.kind, self.generation)
        onMain { CalendarModel.shared.told(rows, kind: kind, generation: generation) }
    }

    /// A mailbox's (Cera Mail's list): none here.
    func selected(selection: Selection) {}
    func follow(key: String, select: Bool) {}
}
#endif
