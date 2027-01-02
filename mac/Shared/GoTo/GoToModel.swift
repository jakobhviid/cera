// Go To on the Mac (DESIGN.md, "Go To and the keyboard", "What Go To is for, and its rules"; docs/design/mac.md,
// "Go To"): the card on ⌘K over each app's window, one list across Mail, Calendar and Contacts. The rows, their
// order, their words, the ranking, what is learned and what Enter does are the core's (cera_core::remote, Go To,
// through cera-client's GoToCard); this model keeps what the core last listed and the row highlighted, sends the text
// as it changes and Enter, and does what only the Mac can once Enter was done: bring another app forward, yielding
// its activation to it, copy, open a link. Nothing here decides.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import SwiftUI

@MainActor
@Observable
final class GoToModel {
    static let shared = GoToModel()

    /// This app was opened by the key of Go To from anywhere (MacPlatform.openForGoTo): it opens with no window, the card
    /// alone, and the windows come when Return leads into one. The core leaves a marker in the App Group's container, a
    /// few seconds old at most, because Launch Services passes this app no argument to read.
    static let startedForGoTo: Bool = {
        guard let folder = Tree.current.groupContainer else { return false }
        let marker = folder.appendingPathComponent("go-to-only-\(Tree.current.kind.rawValue)")
        defer { try? FileManager.default.removeItem(at: marker) }
        guard let made = (try? marker.resourceValues(forKeys: [.contentModificationDateKey]))?.contentModificationDate else { return false }
        return Date().timeIntervalSince(made) < 15
    }()

    /// Whether the card shows.
    private(set) var shown = false
    /// The card was opened by a Settings row, so the Settings window shows it (`goToCard(forSettings:)`).
    private(set) var overSettings = false
    /// The card shows in its own panel (Go To from anywhere: nothing of Cera's in front), not over a window.
    private(set) var outside = false
    /// The level the card shows, as the core last listed it; none until its first rows.
    private(set) var head: GoToHead?
    /// Its rows, for `shownFor`.
    private(set) var rows: [GoToRow] = []
    /// The text the rows are for, which may be older than the field's while the core answers.
    private(set) var shownFor = ""
    /// The text in the field.
    private(set) var text = ""
    /// The highlighted row: the first that can be done, moved by the arrows.
    var selected: Int?
    /// Changed each time the card shows, so the field takes the focus every time.
    private(set) var focusSerial = 0

    /// Set by a window that covers something while the card shows (the Calendar's event popover, for the zone picker):
    /// told when the card is gone again.
    static var cardHidden: (@MainActor () -> Void)?

    private var card: GoToCard?
    /// What the Contacts window shows and has selected, set by that app's model: the core decides from it which of the
    /// window's commands apply (cera_core::remote, Go To over the Contacts window).
    static var contactsFacts: (@MainActor () -> ContactsFacts)?
    /// What the Calendar window shows, set by that app's model, and its acts Go To names (`show-date`,
    /// `search-events`, `calendar-settings`, `event`, `zone`).
    static var calendarFacts: (@MainActor () -> CalendarFacts)?
    static var calendarAct: (@MainActor (String, String) -> Bool)?
    /// The Mail window's list, its number on the wire, set by that app's model: the core reads the list's selection
    /// from it, for the commands on the selection, Move to… and Label As… (cera_core::remote, Go To over the Mail
    /// window). None before the list is open.
    static var mailView: (@MainActor () -> UInt64?)?
    /// Each conversation's own window and the row it shows (`goToCard(viewer:)`), for Go To over it.
    static var viewerKeys: [ObjectIdentifier: String] = [:]
    /// The window and the view that had the focus before the card showed, given it back when it closes.
    private weak var window: NSWindow?
    private weak var responder: NSResponder?
    /// The next rows listed are of a level opened by Enter or shown again by Escape: the field takes their text.
    private var moving = false
    /// Closes sent whose answer has not come: what comes before it is the closed card's, never the one shown since.
    private var closing = 0

    var selectedRow: GoToRow? {
        guard let selected, rows.indices.contains(selected) else { return nil }
        return rows[selected]
    }

    /// ⌘K: shows the card over this app's window, or closes it where it shows (Spotlight's way).
    func toggle() {
        if shown { close() } else { open() }
    }

    /// ⇧⌘T and Go to Date…: Go To in its date mode over the Calendar window.
    func openDates() {
        open(text: "", dates: true)
    }

    func open(text: String = "", dates: Bool = false) {
        guard prepare(text: text) else { return }
        if here == "contacts", let facts = Self.contactsFacts?() {
            card?.openContacts(text: text, facts: facts)
        } else if here == "calendar", let facts = Self.calendarFacts?() {
            card?.openCalendar(text: text, facts: facts, dates: dates)
        } else if here == "mail", !overViewer, let view = Self.mailView?() {
            card?.openMail(text: text, view: view, dayFirst: Self.dayFirst)
        } else if here == "mail", overViewer, let window, let key = Self.viewerKeys[ObjectIdentifier(window)] {
            // A conversation's own window: its message stands for the selection, read in a list that shows it.
            card?.openViewer(text: text, view: 0, key: key, dayFirst: Self.dayFirst)
        } else {
            card?.open(here: here, text: text)
        }
    }

    /// The key set in Settings was pressed with no window of Cera's in front: the same Go To, alone in a panel over
    /// whatever is there, its list of nothing in view (cera_core::one_list, `Here::Outside`).
    func openOutside() {
        guard prepare(text: "", presenting: false) else {
            ClientModel.shared.note("Go To from anywhere: no connection yet")
            return
        }
        outside = true
        ClientModel.shared.note("Go To from anywhere: the card opens alone")
        card?.open(here: "outside", text: "")
        GoToPanel.shared.show(model: self)
    }

    /// The panel lost the key: closed as a click outside the card closes it.
    func closeOutside() {
        if outside { close() }
    }

    /// A Settings row's time zone (Secondary Time Zone): the zone picker over the Settings window, the zone chosen
    /// written to the setting (`SettingsZone`). The Settings window is the one in front, so no app window is brought up.
    func openZones(setting: String, account: String?, current: String?) {
        guard prepare(text: "", presenting: false) else { return }
        overSettings = true
        card?.openZones(text: "", purpose: SettingsZone.purpose(setting: setting, account: account), current: current)
    }

    /// The event popover's time zone: Go To's zone picker for the event's `purpose` (`start`, `end`), its `current` zone
    /// first; the zone picked comes back as the act `zone`.
    func openZones(purpose: String, current: String?) {
        guard prepare(text: "") else { return }
        card?.openZones(text: "", purpose: purpose, current: current)
    }

    /// A row's Move to, Label As or Snooze (`command`: `move-to`, `label-as`, `snooze`), from its hover button, a menu
    /// or the viewer's toolbar: the core's picker alone, on the rows `rows` of the list `view` (none from a viewer
    /// window), named in its title when they are not the list's selection.
    func openPicker(_ command: String, rows: [String], view: UInt64?) {
        guard prepare(text: "") else { return }
        card?.openPicker(command: command, rows: rows, view: view, dayFirst: Self.dayFirst)
    }

    /// The person popover's Events "›" (PersonModel): the card shows the level it opened, the person's actions behind it
    /// in the core's session, so Escape goes back to those.
    func adopt(_ level: GoToHead, rows: [GoToRow]) {
        guard prepare(text: "") else { return }
        listed(level, text: "", rows: rows)
    }

    /// A window of the app already in front (not Settings, not a sheet) keeps the card: presenting would bring the
    /// app's first window forward, and with several Mail windows the card would go to that one, not the one asked in.
    private static var keyWindowKeepsCard: Bool {
        guard NSApp.isActive, let window = NSApp.keyWindow, window.isVisible, !window.isSheet else { return false }
        return !(window.identifier?.rawValue.localizedCaseInsensitiveContains("settings") ?? false)
    }

    /// The card shown empty over the key window, the focus kept to give back.
    private func prepare(text: String, presenting: Bool = true) -> Bool {
        guard let client = ClientModel.shared.client else { return false }
        if card == nil { card = client.goTo(listener: GoToReceiver()) }
        if presenting, !Self.keyWindowKeepsCard { ClientModel.shared.present() }
        window = NSApp.keyWindow
        responder = NSApp.keyWindow?.firstResponder
        overSettings = false
        outside = false
        head = nil
        rows = []
        self.text = text
        shownFor = text
        selected = nil
        moving = false
        shown = true
        focusSerial += 1
        return true
    }

    /// The field's text changed by the person.
    func edited(_ text: String) {
        guard text != self.text else { return }
        self.text = text
        card?.typed(text: text)
    }

    func move(by step: Int) {
        let enabled = rows.indices.filter { !rows[$0].held }
        guard !enabled.isEmpty else { return }
        guard let selected, let at = enabled.firstIndex(of: selected) else {
            self.selected = step > 0 ? enabled.first : enabled.last
            return
        }
        self.selected = enabled[max(0, min(enabled.count - 1, at + step))]
    }

    /// Return, or a click on a row: the core does the row's one thing, on the rows of the field's text (rule 7).
    func enter(at index: Int? = nil) {
        let at = index ?? selected ?? 0
        if rows.indices.contains(at), rows[at].held { return }
        moving = true
        card?.enter(at: UInt32(at), shownFor: shownFor)
    }

    /// Escape: back a level, closed at the top.
    func escape() {
        moving = true
        card?.back()
    }

    /// Delete in the empty field goes back a level, as Escape does; at the top it does nothing.
    func deleteAtStart() -> Bool {
        guard shown, text.isEmpty, let head, head.depth > 0 else { return false }
        escape()
        return true
    }

    /// Closed without Enter: ⌘K again, a click outside the card.
    func close() {
        guard shown else { return }
        closing += 1
        card?.close()
        hide()
    }

    // MARK: What the core says

    func listed(_ level: GoToHead, text listedFor: String, rows: [GoToRow]) {
        guard shown, closing == 0 else {
            ClientModel.shared.note("Go To: rows for a card not shown (shown \(shown), closing \(closing))")
            return
        }
        // A level opened, or the one below shown again, comes with its own text; rows for an older text keep the
        // field as the person has it.
        if moving {
            text = listedFor
            moving = false
        }
        head = level
        shownFor = listedFor
        self.rows = rows
        selected = rows.firstIndex { !$0.held }
    }

    func done(_ then: GoToDone?) {
        guard closing == 0 else { return }
        let wasOutside = outside
        hide()
        guard let then else { return }
        // Go To from anywhere leads into an app: that app comes forward for it (the panel never held the activation),
        // unless the row only copies, opens a link or says something.
        if wasOutside, Self.opensWindow(then) { NSApp.activate() }
        switch then {
        case .show(let app, let route, let needs):
            ClientModel.shared.show(Self.kind(app), route: route, needs: needs)
        case .act(let act, let value, let said):
            perform(act, value)
            if let said { AccessibilityNotification.Announcement(said).post() }
        }
    }

    /// What Enter did leads into one of this app's windows (a place, Settings, a composer, a date): so the app comes forward.
    private static func opensWindow(_ then: GoToDone) -> Bool {
        switch then {
        case .show: true
        case .act(let act, _, _): !["copy", "open-link", "said"].contains(act)
        }
    }

    func closed() {
        if closing > 0 {
            closing -= 1
            return
        }
        hide()
    }

    func refused(_ words: String) {
        ClientModel.shared.note("Go To: \(words)")
        if closing == 0 { hide() }
    }

    // MARK: The Mac's part

    private var here: String {
        switch ClientModel.shared.tree.kind {
        case .calendar: "calendar"
        case .contacts: "contacts"
        default: "mail"
        }
    }

    /// The card shows over a conversation's own window (Open in New Window), which has no selection of the list's: its
    /// message stands for one.
    private var overViewer: Bool {
        window?.identifier?.rawValue.hasPrefix("conversation") == true
    }

    /// The locale writes numeric dates day first, for a time typed in Snooze's picker (as the Calendar window reads
    /// one).
    private static var dayFirst: Bool {
        let format = DateFormatter.dateFormat(fromTemplate: "dMy", options: 0, locale: .current) ?? "d/M/y"
        guard let day = format.firstIndex(of: "d"), let month = format.firstIndex(of: "M") else { return true }
        return day < month
    }

    private static func kind(_ app: AppKind) -> Kind {
        switch app {
        case .calendar: .calendar
        case .contacts: .contacts
        default: .mail
        }
    }

    /// The acts Go To's rows name (cera_core::remote, Go To): `copy`, `open-link`, `command`, `said`, `settings`, and
    /// the Calendar window's `show-date`, `search-events`, `calendar-settings`, `event` (an act on the event in view)
    /// and `zone` (the zone picked for the event's start or end).
    private func perform(_ act: String, _ value: String) {
        switch act {
        case "copy":
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(value, forType: .string)
        case "open-link":
            // Join Meeting among them: where a meeting's link goes is the core's route.
            ClientModel.shared.openLink(value)
        case "command":
            // One of the window's own commands, as its menu does it; Search Messages and the field, the search's.
            if FindModel.current().command(value) { break }
            if ClientModel.shared.windowCommand?(value) != true {
                ClientModel.shared.note("Go To: a command this window does not do: \(value)")
            }
        case "zone" where value.hasPrefix(SettingsZone.purposePrefix):
            // The zone picked for a setting of the Settings window (Secondary Time Zone): written as its row says.
            SettingsZone.picked(value)
        case "show-date", "search-events", "calendar-settings", "event", "zone":
            if Self.calendarAct?(act, value) != true {
                ClientModel.shared.note("Go To: an act this window does not do: \(act)")
            }
        case "said":
            // Done in the core (a move, a label, a snooze): its words are said, nothing more to do here.
            break
        case "settings":
            ClientModel.shared.note("Go To: settings \(value)")
            ClientModel.shared.showSettings(at: value)
        default:
            ClientModel.shared.note("an act of Go To's this build does not know: \(act)")
        }
    }

    private func hide() {
        guard shown else { return }
        shown = false
        Self.cardHidden?()
        if outside {
            outside = false
            GoToPanel.shared.hide()
        }
        head = nil
        rows = []
        selected = nil
        moving = false
        if let window, let responder, window.isVisible { window.makeFirstResponder(responder) }
        window = nil
        responder = nil
    }
}

/// What cera-client tells Go To's model, taken to the main actor in the order it came.
final class GoToReceiver: GoToListener {
    func listed(level: GoToHead, text: String, rows: [GoToRow]) {
        onMain { GoToModel.shared.listed(level, text: text, rows: rows) }
    }

    func done(then: GoToDone?) { onMain { GoToModel.shared.done(then) } }
    func closed() { onMain { GoToModel.shared.closed() } }
    func refused(words: String) { onMain { GoToModel.shared.refused(words) } }
}
#endif
