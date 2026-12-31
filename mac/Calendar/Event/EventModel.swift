// Making and changing events in Cera Calendar (docs/design/mac.md, 3.3; DESIGN.md, "Making and changing events",
// "Telling people, with Undo"): the card and the inspector of the event open, the new event's card, a drag's move,
// resize and copy, the series question, the answers, Delete, Duplicate, Join and Undo. Each goes to the core as a
// CalendarRequest (remote::calendar_edit), which reads and changes the event as GNOME's window does and gives back the
// card, the words to say and whether Undo has something; this model keeps what the core last said and sends what the
// person did. Nothing here decides: every word, every rule and every order is the core's.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import SwiftUI

@MainActor
@Observable
final class EventModel {
    static let shared = EventModel()

    /// The card or inspector of the event open, as the core last said it.
    private(set) var pane: EventPane?
    /// The occurrence the card is open on (`account/calendar/event/minute`), or the row that opened it.
    private(set) var paneKey: String?
    /// The inspector beside the grid (⌥⌘I), on the event open, else the last one opened; hidden, the event is left
    /// unless its card is open.
    var inspectorShown = false {
        didSet {
            guard inspectorShown != oldValue else { return }
            if inspectorShown, paneKey == nil, let lastKey { open(lastKey) }
            // The inspector takes the card's place.
            if inspectorShown { CardPopover.close() }
            if !inspectorShown, !CardPopover.isShown { leave() }
        }
    }
    /// The event last opened, which the inspector shows when it opens with none open.
    private var lastKey: String?
    /// The core's question before a change (which events of a series): its heading, its choices, and the request
    /// that asks again with the one chosen.
    var question: Question?
    /// The foot line: what the core said of the last change, with Undo or Try Again where it offers them.
    private(set) var said: Said?
    /// Undo has something to take back (the core's last word on it).
    private(set) var canUndo = false
    /// The new event's card, as the core reads the sentence typed so far.
    private(set) var newCard: NewCard?
    /// The sentence typed in the new event's card.
    var newText = "" {
        didSet { if newText != oldValue { readNew() } }
    }
    /// The new event's card is open, over the time chosen (`newTimes`) or from the toolbar.
    var newShown = false
    private var newTimes = Times(allDay: false, start: "", end: "")
    private var newGeneration = 0
    private var started = false

    struct Times: Equatable {
        let allDay: Bool
        let start: String
        let end: String
    }

    struct Question: Identifiable {
        let id = UUID()
        let heading: String
        let choices: [PaneAct]
        let again: (String) -> CalendarRequest
    }

    struct Said: Identifiable {
        let id = UUID()
        let words: String
        let undo: Bool
        let retry: (() -> Void)?
    }

    /// Listens for what the core says of a change once it has ended (a change told to people, refused after its wait).
    func start() {
        guard !started, let client = ClientModel.shared.client else { return }
        started = true
        client.listenEvents(listener: EventsHeard())
    }

    // MARK: Asking the core

    private func ask(_ request: CalendarRequest, then: @escaping (CalendarAnswer) -> Void = { _ in }) {
        start()
        guard let client = ClientModel.shared.client else { return }
        Task {
            let answer = await client.calendar(request: request)
            self.told(answer, for: request)
            then(answer)
        }
    }

    private func told(_ answer: CalendarAnswer, for request: CalendarRequest) {
        switch answer {
        case .pane(let pane):
            self.pane = pane
        case .newCard(let card):
            newCard = card
        case .done(let words, let undo, _, _):
            canUndo = undo
            say(words, undo: undo)
            refreshPane()
        case .held(let held):
            pane?.held = held
        case .ask(let heading, let choices):
            question = Question(heading: heading, choices: choices) { scope in Self.with(scope: scope, request) }
        case .refused(let words, let retryable):
            if case .pane = request {
                // The event is no longer shown (deleted, moved to another time): its card closes, nothing said.
                pane = nil
                paneKey = nil
                lastKey = nil
                CardPopover.close()
                return
            }
            say(words, undo: canUndo, retry: retryable ? { [weak self] in self?.ask(request) } : nil)
            refreshPane()
        case .nothing, .sheet, .confirm, .job, .file:
            // The calendars' sheets' answers are CalendarSheets'.
            break
        }
    }

    /// The request asked again with the events of a series chosen.
    private static func with(scope: String, _ request: CalendarRequest) -> CalendarRequest {
        switch request {
        case .edit(let key, let edit, _): .edit(key: key, edit: edit, scope: scope)
        case .leave(let key, _): .leave(key: key, scope: scope)
        case .drag(let key, let days, let minutes, let endOnly, let copy, _): .drag(key: key, days: days, minutes: minutes, endOnly: endOnly, copy: copy, scope: scope)
        case .nudge(let key, let by, _): .nudge(key: key, by: by, scope: scope)
        case .delete(let key, _): .delete(key: key, scope: scope)
        default: request
        }
    }

    func answer(_ question: Question, with choice: PaneAct?) {
        self.question = nil
        guard let choice else { return }
        ask(question.again(choice.act))
    }

    func say(_ words: String, undo: Bool, retry: (() -> Void)? = nil) {
        guard !words.isEmpty else { return }
        let said = Said(words: words, undo: undo, retry: retry)
        self.said = said
        // The foot line stays a while, as GNOME's toast does, then goes unless something newer took its place.
        Task {
            try? await Task.sleep(for: .seconds(10))
            if self.said?.id == said.id { self.said = nil }
        }
    }

    func dismissSaid() { said = nil }

    /// What the core says of a change after its answer: told to every Calendar window.
    fileprivate func heard(_ words: String, undo: Bool) {
        canUndo = undo
        // Its Try Again is the person's to do again (the change is not kept once Proton refused it).
        say(words, undo: undo)
        refreshPane()
    }

    // MARK: The card and the inspector

    /// The card of the event `key` (a period row's key or the occurrence's), read from the store.
    func open(_ key: String) {
        if let paneKey, paneKey != key { leave() }
        if paneKey != key { scopeChosen = nil }
        paneKey = key
        lastKey = key
        if pane.map({ CalendarModel.shared.eventKey(key) != $0.key }) ?? false { pane = nil }
        ask(.pane(key: key))
    }

    /// The period laid out again: a card whose event it no longer holds (deleted, its Undo's wait begun, moved by a
    /// ring) closes; Undo brings the event back, and a click opens it again.
    func rowsChanged(_ rows: [PeriodRow]) {
        guard let shown = pane?.key else { return }
        let model = CalendarModel.shared
        if !rows.contains(where: { $0.kind == "event" && model.eventKey($0.key) == shown }) {
            pane = nil
            paneKey = nil
            lastKey = nil
            CardPopover.close()
        }
    }

    private func refreshPane() {
        guard let paneKey else { return }
        ask(.pane(key: paneKey))
    }

    /// The card or inspector left: what it kept of an event that repeats or has people goes as one change.
    func leave(_ which: String? = nil) {
        guard let key = paneKey, which == nil || which == key else { return }
        ask(.leave(key: key, scope: scopeChosen)) { [weak self] _ in
            // The inspector stays on the event; the card alone lets it go.
            if self?.inspectorShown == true { self?.refreshPane() }
        }
        guard !inspectorShown else { return }
        paneKey = nil
        pane = nil
        scopeChosen = nil
    }

    /// The card closed with its kept changes let go.
    func discard() {
        guard let key = paneKey else { return }
        ask(.discard(key: key)) { [weak self] _ in self?.refreshPane() }
    }

    /// A field of the card changed, in the inspector for the events of a series its first control says.
    func edit(_ edit: EventEdit) {
        guard let key = paneKey else { return }
        ask(.edit(key: key, edit: edit, scope: scope))
    }

    /// The inspector's first control, which events of a series its changes are for: the person's choice, else the
    /// core's.
    var scope: String? {
        get { scopeChosen ?? pane?.scope.first(where: \.on)?.act }
        set { scopeChosen = newValue }
    }
    private var scopeChosen: String?

    /// The held line's Send: the changes kept go now.
    func sendHeld() {
        guard let key = paneKey else { return }
        ask(.leave(key: key, scope: scope)) { [weak self] _ in self?.refreshPane() }
    }

    /// A button of the card or an entry of its menu, by the core's act.
    func act(_ act: String) {
        guard let key = paneKey else { return }
        switch act {
        case "accept", "maybe", "decline": ask(.answer(key: key, answer: act, note: nil))
        case "delete", "delete-asking": close(); ask(.delete(key: key, scope: nil))
        case "remove", "remove-cancelled": close(); ask(.remove(key: key))
        case "duplicate": close(); ask(.duplicate(key: key))
        case "copy": ask(.copy(key: key))
        case "edit": inspectorShown = true
        case "open-event": break
        case "join": join()
        default: ClientModel.shared.note("an event act this build does not do yet: \(act)")
        }
    }

    /// A meeting's link, the meeting line's own, opened where the core's route for Proton Meet links says.
    func join() {
        guard let link = pane?.groups.first(where: { $0.group == "meeting" })?.link else { return }
        ClientModel.shared.openLink(link)
    }

    /// The card's popover closes (Delete, Duplicate and Remove close it first, as GNOME's card does).
    private func close() {
        CardPopover.close()
    }

    // MARK: Drags in the grid

    /// A drag of the event `key` by `days` and `minutes` (the core snaps it), its end alone for the bottom edge, or
    /// with ⌥ a copy there.
    func drag(_ key: String, days: Int32, minutes: Int32, endOnly: Bool, copy: Bool) {
        CardPopover.close()
        ask(.drag(key: key, days: days, minutes: minutes, endOnly: endOnly, copy: copy, scope: nil))
    }

    // MARK: The move keys, Copy and Paste

    /// The event a burst of move keys is on: the key it had when the burst began, which the core keeps the burst by.
    private var nudging: String?

    /// A move key (⌃⌥ and an arrow, the Event menu's) on the event open: the core keeps a burst and makes it one change
    /// once the keys rest, answering the presses before the last with nothing.
    func nudge(_ command: String) {
        guard let key = nudging ?? paneKey else { return }
        nudging = key
        ask(.nudge(key: key, by: command, scope: nil)) { [weak self] answer in
            if case .nothing = answer { return }
            self?.nudging = nil
        }
    }

    /// Copy (⌘C with no text field taking it): the event open, kept by the core for Paste.
    func copyEvent() -> Bool {
        guard let key = paneKey else { return false }
        ask(.copy(key: key))
        return true
    }

    /// Paste (⌘V with no text field taking it): the event copied, on the period shown, as the core places it.
    func pasteEvent() {
        let calendar = CalendarModel.shared
        ask(.paste(view: calendar.view, date: calendar.date, slot: nil))
    }

    // MARK: The new event

    /// The new event's card over `times` (a drag or a double click on empty time), else over the time the sentence
    /// gives or an hour from the next whole hour (⌘N).
    func newEvent(_ times: Times? = nil) {
        newTimes = times ?? Times(allDay: false, start: "", end: "")
        newText = ""
        newCard = nil
        // From the toolbar's New Event where no time was chosen; else the grid shows the card over the time.
        newShown = times == nil
        readNew()
    }

    private func readNew() {
        newGeneration += 1
        let generation = newGeneration
        start()
        guard let client = ClientModel.shared.client else { return }
        let request = CalendarRequest.newCard(text: newText, allDay: newTimes.allDay, start: newTimes.start, end: newTimes.end)
        Task {
            let answer = await client.calendar(request: request)
            guard generation == self.newGeneration else { return }
            switch answer {
            case .newCard(let card): self.newCard = card
            case .refused(let words, _): self.newCard?.refused = words
            default: break
            }
        }
    }

    /// The card's default button (Return): the event made as the card shows it.
    func make() {
        guard newCard?.refused == nil else { return }
        let request = CalendarRequest.make(text: newText, allDay: newTimes.allDay, start: newTimes.start, end: newTimes.end)
        newShown = false
        newCard = nil
        NewEventPopover.close()
        ask(request)
    }

    /// Escape or a click elsewhere: nothing is made.
    func dismissNew() {
        newShown = false
        newCard = nil
        NewEventPopover.close()
    }

    // MARK: Undo and the menus

    func undo() {
        ask(.undo)
    }

    /// The Event menu's and Go To's commands on the event open (cera_core::mac_menus::CALENDAR_IN_THE_MENUS).
    func menuCommand(_ name: String) -> Bool {
        switch name {
        case "new-event": newEvent()
        case "undo": undo()
        case "pane": inspectorShown.toggle()
        case "edit-event": if paneKey != nil { inspectorShown = true }
        case "duplicate-event": act("duplicate")
        case "join-meeting": join()
        case "delete-event": if let delete = pane?.delete { act(delete.act) }
        case "event-earlier", "event-later", "event-day-earlier", "event-day-later": nudge(name)
        case "copy-event": _ = copyEvent()
        case "paste-event": pasteEvent()
        case "accept-invitation": act("accept")
        case "maybe-invitation": act("maybe")
        case "decline-invitation": act("decline")
        default: return false
        }
        return true
    }

    /// The event's menu, as the core made it for the event open, has the act `act` (an answer not given yet).
    private func offers(_ act: String) -> Bool {
        pane?.menu.contains { $0.contains { $0.act == act } } == true
    }

    /// Whether an Event menu item can be chosen now: the event's own commands need an event open.
    func stands(_ item: MenuItem) -> (shown: Bool, enabled: Bool)? {
        guard let command = item.command else { return nil }
        switch command {
        case "edit-event", "duplicate-event": return (true, pane?.canChange == true)
        case "delete-event": return (true, pane?.delete != nil)
        case "join-meeting": return (true, pane?.groups.contains { $0.group == "meeting" && !$0.join.isEmpty } == true)
        case "event-earlier", "event-later", "event-day-earlier", "event-day-later": return (true, nudging != nil || pane?.canChange == true)
        case "accept-invitation": return (true, offers("accept"))
        case "maybe-invitation": return (true, offers("maybe"))
        case "decline-invitation": return (true, offers("decline"))
        default: return nil
        }
    }
}

/// What cera-client says of the Calendar app's changes once they end, taken to the main actor.
final class EventsHeard: EventsListener {
    func said(words: String, undo: Bool, retry: Bool) {
        onMain { EventModel.shared.heard(words, undo: undo) }
    }
}
#endif
