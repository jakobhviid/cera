// Making and changing events in Cera Calendar (docs/design/mac.md, 3.3; DESIGN.md, "Making and changing events",
// "Telling people, with Undo"): the event selected and its popover, the new event's card, a drag's move,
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

    /// The event selected, as the core last said it: what its popover shows, and what the Event menu's commands act
    /// on while no popover is open.
    private(set) var pane: EventPane?
    /// The event selected (a period row's key, or the occurrence's `account/calendar/event/minute`): a click selects,
    /// a double click, Return, ⌘E or ⌘I opens its popover (DESIGN.md, "The event's popover").
    private(set) var paneKey: String?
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
    /// What the new event's card began from besides the sentence (New Event With…, New Event from Message…), as the
    /// core gave it: sent back with each reading of the card and with Add.
    private var newSeed: NewSeed?
    private var newGeneration = 0
    private var started = false
    /// Invitations, as the core last read them from the store (the sidebar shows them).
    private(set) var invitations: Invitations?
    /// Reply with a Note's count and whether its Send may go, for the note typed now.
    private(set) var noteState: NoteState?
    /// The invitees' busy times as the core last read them, by address in lower case, and whether Proton is being asked:
    /// the popover's Busy Times, asked only once the person opens them (DESIGN.md, "Busy Times").
    private(set) var busyPeople: [String: BusyPerson] = [:]
    private(set) var busyAsking = false
    /// Find a Time's line, made by the core from the times it read (DESIGN.md, "Busy Times"): the time found or why there
    /// is none, with the time it sets. Only for a timed event the person organises whose Busy Times were read.
    private(set) var findTime: FindTime?
    /// Whose busy times the person hid on the grid (Hide Busy Times), by address in lower case: this window's view state,
    /// kept while the same event is open and cleared when the event changes or the new card closes; never saved
    /// (D-0104, 3). The words of the line, and where it is offered (a colour is set), are the core's (`BusyPerson`).
    private(set) var hiddenBusy: Set<String> = []
    /// The same for the people the new event's card names once they are settled, and the people last asked about.
    private(set) var newBusy: [String: BusyPerson] = [:]
    private var newBusyAsked: [String] = []
    /// The busy blocks drawn on the grid in Day and Week while the person invites (DESIGN.md, "Busy Times"; D-0085): the
    /// new event's card's people while it is open, else those of the event whose Busy Times were opened, each block with
    /// its person's colour, as the core placed it.
    var busyBlocks: [(colour: String, block: BusyBlock)] {
        let people = newCard != nil ? newBusy : busyPeople
        return people.values.filter { !hiddenBusy.contains($0.email.lowercased()) }.sorted { $0.email < $1.email }.flatMap { person in
            person.blocks.map { (colour: person.colour ?? "", block: $0) }
        }
    }
    /// A person's page while the popover shows it in place of the event (pressing their row; D-0077): who they are in this
    /// event, their busy times, and the person popover's actions, all as the core says them.
    var personPage: PanePerson?
    /// Repeat's Custom… page while the popover shows it in place of the event.
    var repeatPage: RepeatPage?
    /// The popover's time box opened into its rows (starts, ends, time zone, repeat, reminders).
    var timeOpen = false
    /// The empty time the keyboard chose in the grid, as the core keeps it.
    private(set) var slot: ChosenTime?
    /// Where the move keys have taken an event before the core makes the change.
    private(set) var ghost: EventGhost?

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
            wantNewBusy(card)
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
                CardPopover.close()
                return
            }
            say(words, undo: canUndo, retry: retryable ? { [weak self] in self?.ask(request) } : nil)
            refreshPane()
        case .invitations(let given):
            invitations = given
        case .note(let state):
            noteState = state
        case .busy(let people, let find):
            let byAddress = Dictionary(people.map { ($0.email.lowercased(), $0) }, uniquingKeysWith: { first, _ in first })
            if case .busyNew = request {
                newBusy = byAddress
            } else {
                busyPeople = byAddress
                busyAsking = false
                findTime = find
            }
        case .show(let app, let route):
            // A message or a new one in Mail (Show Invitation, Show Message, Email Attendees…).
            if let kind = Kind(rawValue: app) { ClientModel.shared.show(kind, route: route) }
        case .repeat(let page):
            repeatPage = page
        case .slot(let chosen):
            slot = chosen
        case .nothing, .sheet, .confirm, .job, .file, .share, .copied, .reminder:
            // The calendars' sheets' answers are CalendarSheets', Share Calendar's ShareModel's, a reminder's ReminderModel's.
            break
        }
    }

    /// The request asked again with the events of a series chosen.
    private static func with(scope: String, _ request: CalendarRequest) -> CalendarRequest {
        switch request {
        case .edit(let key, let edit, _): .edit(key: key, edit: edit, scope: scope)
        case .leave(let key, _): .leave(key: key, scope: scope)
        case .drag(let key, let days, let minutes, let endOnly, let copy, _, let startOnly, let to):
            .drag(key: key, days: days, minutes: minutes, endOnly: endOnly, copy: copy, scope: scope, startOnly: startOnly, to: to)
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

    /// What the core says of a change to a reminder (ReminderModel): the same foot line, and Undo as the core says.
    func reminderSaid(_ words: String, undo: Bool) {
        canUndo = undo
        say(words, undo: undo)
    }

    /// What the core says of a change after its answer: told to every Calendar window.
    fileprivate func heard(_ words: String, undo: Bool) {
        canUndo = undo
        // Its Try Again is the person's to do again (the change is not kept once Proton refused it).
        say(words, undo: undo)
        refreshPane()
    }

    // MARK: The event selected and its popover

    /// The event `key` (a period row's key or the occurrence's) selected, its popover's words read from the store;
    /// `then` has them once the core answers (the event's context menu waits for them).
    func open(_ key: String, then: ((EventPane) -> Void)? = nil) {
        // An event chosen: the empty time chosen before is no longer what the keys act on.
        slot = nil
        if let paneKey, paneKey != key { leave(); CardPopover.close() }
        if paneKey != key { scopeChosen = nil; timeOpen = false; repeatPage = nil; personPage = nil; busyPeople = [:]; busyAsking = false; findTime = nil; hiddenBusy = [] }
        paneKey = key
        CalendarModel.shared.opened = key
        if pane.map({ CalendarModel.shared.eventKey(key) != $0.key }) ?? false { pane = nil }
        ask(.pane(key: key)) { answer in
            if case .pane(let shown) = answer { then?(shown) }
        }
    }

    /// The period laid out again: a card whose event it no longer holds (deleted, its Undo's wait begun, moved by a
    /// ring) closes; Undo brings the event back, and a click opens it again.
    func rowsChanged(_ rows: [PeriodRow]) {
        guard let shown = pane?.key else { return }
        let model = CalendarModel.shared
        if !rows.contains(where: { $0.kind == "event" && model.eventKey($0.key) == shown }) {
            pane = nil
            paneKey = nil
            CardPopover.close()
        }
    }

    private func refreshPane() {
        guard let paneKey else { return }
        ask(.pane(key: paneKey))
    }

    /// The popover closed or the event let go: what it kept of an event that repeats or has people goes as one change,
    /// the event staying selected.
    func leave(_ which: String? = nil) {
        guard let key = paneKey, which == nil || which == key else { return }
        repeatPage = nil
        personPage = nil
        ask(.leave(key: key, scope: scopeChosen)) { [weak self] _ in
            if self?.paneKey == key { self?.refreshPane() }
        }
    }

    /// The selection let go (a click on empty time, Escape): what it kept goes first.
    func deselect() {
        guard paneKey != nil else { return }
        CardPopover.close()
        leave()
        paneKey = nil
        pane = nil
        scopeChosen = nil
        timeOpen = false
        CalendarModel.shared.opened = nil
    }

    /// The row `key` is the event selected (the same occurrence, wherever the period draws it).
    func isSelected(_ key: String) -> Bool {
        guard let paneKey else { return false }
        let calendar = CalendarModel.shared
        return key == paneKey || calendar.eventKey(key) == calendar.eventKey(paneKey)
    }

    /// The popover of the event selected, from wherever the period shows it (Return, ⌘E, ⌘I, a double click).
    func showPopover() {
        guard let paneKey else { return }
        CardPopover.show(key: paneKey)
    }

    /// The card closed with its kept changes let go.
    func discard() {
        guard let key = paneKey else { return }
        ask(.discard(key: key)) { [weak self] _ in self?.refreshPane() }
    }

    /// Dismiss on the mark of a change Proton refused: the event unmarked, as Proton keeps it.
    func dismissMark() {
        guard let key = paneKey else { return }
        ask(.dismiss(key: key))
    }

    /// A field of the popover changed, for the events of a series its first control says.
    func edit(_ edit: EventEdit) {
        guard let key = paneKey else { return }
        // A change of the time changes how long a time Find a Time looks for: its line made again from what the core holds
        // (no request to Proton: the times were read).
        let retimed: Bool
        if case .when = edit { retimed = true } else { retimed = false }
        ask(.edit(key: key, edit: edit, scope: scope)) { [weak self] _ in
            guard let self, retimed, !self.busyPeople.isEmpty else { return }
            self.wantBusy()
        }
    }

    /// The popover's first control, which events of a series its changes are for: the person's choice, else the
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
        case "edit", "open-event": showPopover()
        case "show-invitation", "show-message", "email-attendees": ask(.mail(key: key, act: act))
        case "join": join()
        default: ClientModel.shared.note("an event act this build does not do yet: \(act)")
        }
    }

    /// A meeting's link, the meeting line's own, opened where the core's route for Proton Meet links says.
    func join() {
        guard let link = pane?.groups.first(where: { $0.group == "meeting" })?.link else { return }
        ClientModel.shared.openLink(link)
    }

    // MARK: The popover's other pages

    /// The person opened the event's Busy Times (went to its people): the core reads the invitees' busy times for the days
    /// the grid shows, asking Proton only for those it does not keep, and nothing on a plan without busy slots.
    func wantBusy() {
        guard let key = paneKey else { return }
        busyAsking = true
        ask(.busy(key: key, view: CalendarModel.shared.view, date: CalendarModel.shared.date, first: CalendarModel.shared.first))
    }

    /// Hide Busy Times or Show Busy Times on a person's row or page: their dot a ring and their blocks off the grid while hidden.
    func toggleBusy(_ email: String) {
        let key = email.lowercased()
        if hiddenBusy.contains(key) { hiddenBusy.remove(key) } else { hiddenBusy.insert(key) }
    }

    func busyHidden(_ email: String) -> Bool { hiddenBusy.contains(email.lowercased()) }

    /// The new event's card names people that are settled (the core says so): their busy times are asked for once for
    /// those people, never as a word is typed, and nothing when the plan has none.
    private func wantNewBusy(_ card: NewCard) {
        let emails = (card.lines.first { $0.group == "people" }?.people ?? []).map(\.email)
        guard card.peopleSettled, !emails.isEmpty else {
            if !card.peopleSettled && emails.isEmpty { newBusy = [:]; newBusyAsked = [] }
            return
        }
        guard emails != newBusyAsked else { return }
        newBusyAsked = emails
        ask(.busyNew(account: card.seed?.account, people: emails, view: CalendarModel.shared.view, date: CalendarModel.shared.date, first: CalendarModel.shared.first))
    }

    /// Reply with a Note's field typed: its count and whether Send may go with the answer chosen.
    func noteTyped(_ note: String, answer: String?) {
        guard let key = paneKey else { return }
        ask(.note(key: key, note: note, answer: answer))
    }

    /// Reply with a Note's Send: the answer chosen with the note.
    func sendNote(_ note: String, answer: String) {
        guard let key = paneKey else { return }
        noteState = nil
        ask(.answer(key: key, answer: answer, note: note))
    }

    /// Repeat's choice: a preset as the core names it, or Custom…, which opens its page.
    func chooseRepeat(_ choice: String) {
        guard let key = paneKey else { return }
        if choice == "custom" {
            ask(.repeat(key: key, chosen: nil))
        } else {
            edit(.repeat(choice: choice))
        }
    }

    /// The Custom… page changed: the core holds it to what it allows and says it again.
    func repeatChanged(_ chosen: RepeatChosen) {
        guard let key = paneKey else { return }
        ask(.repeat(key: key, chosen: chosen))
    }

    /// The Custom… page's Back: the popover's event again, nothing changed.
    func repeatBack() {
        repeatPage = nil
    }

    /// The Custom… page's Done: its rule for the event.
    func repeatDone() {
        guard let chosen = repeatPage?.chosen else { return }
        repeatPage = nil
        edit(.custom(chosen: chosen))
    }

    /// The time zone line: Go To's zone picker for the start's zone (`start`) or the end's (`end`).
    func chooseZone(_ purpose: String) {
        guard let zone = pane?.groups.first(where: { $0.group == "zone" }) else { return }
        // The picker is Go To's card over the window, which the popover's own window would hide part of.
        GoToModel.shared.openZones(purpose: purpose, current: purpose == "end" ? zone.end : zone.start)
        if GoToModel.shared.shown { CardPopover.cover(true) }
    }

    /// The zone Go To picked, as `<purpose> <zone>`: the event's start or end in it, the clock kept.
    func zonePicked(_ value: String) {
        let parts = value.split(separator: " ", maxSplits: 1).map(String.init)
        guard parts.count == 2 else { return }
        edit(parts[0] == "end" ? .zone(start: "", end: parts[1]) : .zone(start: parts[1], end: ""))
    }

    // MARK: The keyboard's empty time

    /// An arrow (`up`, `down`, `left`, `right`, with Shift `shorter`, `longer`) over the grid with no event open: the
    /// empty time chosen moves as the core steps it.
    func slotKey(_ by: String) {
        let calendar = CalendarModel.shared
        ask(.slot(view: calendar.view, date: calendar.date, chosen: slot, at: nil, by: by))
    }

    /// A click on empty time (`YYYY-MM-DDTHH:MM`, or a day in Month and the all-day row): it is chosen, and the event
    /// selected is let go.
    func slotClicked(_ at: String) {
        deselect()
        let calendar = CalendarModel.shared
        ask(.slot(view: calendar.view, date: calendar.date, chosen: nil, at: at, by: "click"))
    }

    func clearSlot() { slot = nil }

    /// Return on the empty time chosen: the new event's card over it.
    func newEventAtSlot() -> Bool {
        guard let slot else { return false }
        newEvent(Times(allDay: slot.allDay, start: slot.start, end: slot.end))
        return true
    }

    // MARK: New Event With…

    /// New Event With… from Go To, a person popover or Contacts: the new event's card with `address` invited, in the
    /// account `account` they were met in, as the core began it.
    func newEventWith(name: String, address: String, account: String?) {
        ask(.newEventWith(name: name, address: address, account: account)) { [weak self] answer in self?.seeded(answer) }
    }

    /// New Event from Message… from Cera Mail: the new event's card for the message `id` of `account`, as the core began
    /// it from the message (its subject, its people, the line naming it).
    func newEventFromMessage(account: String, id: UInt64) {
        ask(.fromMessage(account: account, message: id)) { [weak self] answer in self?.seeded(answer) }
    }

    /// Contacts dropped on the grid at `at` (`YYYY-MM-DDTHH:MM`, a day `YYYY-MM-DD` in Month): the new event's card the
    /// core began at the time it takes for the drop, with them invited. Nothing is made until its Add.
    func dropped(_ carried: [String], at: String) {
        ask(.dropped(carried: carried, at: at)) { [weak self] answer in self?.seeded(answer) }
    }

    /// Events dropped on the calendar `calendar` of the sidebar (`<account>/<calendar>`) with `modifier` held: moved there,
    /// or copied (⌥, or into another account), as the core decides and says.
    func dropped(_ carried: [String], onto calendar: String, modifier: DragModifier) {
        CardPopover.close()
        ask(.onto(carried: carried, calendar: calendar, modifier: modifier))
    }

    /// A new event's card the core began: shown over the grid at its day, its seed kept for the readings that follow.
    private func seeded(_ answer: CalendarAnswer) {
        guard case .newCard(let card) = answer else { return }
        newTimes = Times(allDay: false, start: "", end: "")
        newSeed = card.seed
        newCard = card
        if !card.date.isEmpty { CalendarModel.shared.date = card.date }
        newText = card.text
        newShown = true
    }

    // MARK: The toolbar's Invitations

    /// The invitations waiting, read from the store (the sidebar's reading keeps them).
    func readInvitations() {
        ask(.invitations)
    }

    /// An answer from the Invitations popover, on the invitation `key`.
    func answerInvitation(_ key: String, answer: String, note: String? = nil) {
        ask(.answer(key: key, answer: answer, note: note)) { [weak self] _ in self?.readInvitations() }
    }

    /// Show Invitation and the popover's other acts on the invitation `key`.
    func invitationAct(_ key: String, act: String) {
        switch act {
        case "accept", "maybe", "decline": answerInvitation(key, answer: act)
        case "show-invitation", "show-message", "email-attendees": ask(.mail(key: key, act: act))
        case "open-event":
            // The day shown, and the event's popover once the period lays it out.
            if let row = invitations?.rows.first(where: { $0.key == key }) { CalendarModel.shared.show(day: row.date, in: nil) }
            CalendarModel.shared.openWhenShown(key)
        default: ClientModel.shared.note("an invitation act this build does not do yet: \(act)")
        }
    }

    /// What the core says of the ghost of an event the move keys move.
    fileprivate func ghosted(_ key: String, _ ghost: EventGhost?) {
        self.ghost = ghost
    }

    /// The popover closes (Delete, Duplicate and Remove close it first, as GNOME's card does).
    private func close() {
        CardPopover.close()
    }

    // MARK: Drags in the grid

    /// A drag of the event `key` by `days` and `minutes` (the core snaps it), its end alone for the bottom edge, its
    /// start alone for the top edge, to the all-day row (`to` "all-day") or to a time (`to` `YYYY-MM-DDTHH:MM`), or
    /// with ⌥ a copy there.
    func drag(_ key: String, days: Int32, minutes: Int32, endOnly: Bool, startOnly: Bool = false, to: String? = nil, copy: Bool) {
        CardPopover.close()
        ask(.drag(key: key, days: days, minutes: minutes, endOnly: endOnly, copy: copy, scope: nil, startOnly: startOnly, to: to))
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

    /// Paste (⌘V with no text field taking it): the event copied, at the empty time the keyboard chose where there is
    /// one, else on the period shown, as the core places it.
    func pasteEvent() {
        let calendar = CalendarModel.shared
        let at = slot.map { $0.start.count == 10 ? $0.start + "T00:00" : $0.start }
        // The empty time is taken by the event pasted there: no longer drawn as chosen.
        slot = nil
        ask(.paste(view: calendar.view, date: calendar.date, slot: at))
    }

    // MARK: The new event

    /// The new event's card over `times` (a drag or a double click on empty time), else over the time the sentence
    /// gives or an hour from the next whole hour (⌘N).
    func newEvent(_ times: Times? = nil) {
        newTimes = times ?? Times(allDay: false, start: "", end: "")
        newSeed = nil
        newText = ""
        newCard = nil; newBusy = [:]; newBusyAsked = []; hiddenBusy = []
        // From the toolbar's New Event where no time was chosen; else the grid shows the card over the time.
        newShown = times == nil
        readNew()
    }

    private func readNew() {
        newGeneration += 1
        let generation = newGeneration
        start()
        guard let client = ClientModel.shared.client else { return }
        let request = CalendarRequest.newCard(
            text: newText, allDay: newTimes.allDay, start: newTimes.start, end: newTimes.end, seed: newSeed)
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
        let request = CalendarRequest.make(
            text: newText, allDay: newTimes.allDay, start: newTimes.start, end: newTimes.end, seed: newSeed)
        newShown = false
        newCard = nil; newBusy = [:]; newBusyAsked = []; hiddenBusy = []
        NewEventPopover.close()
        ask(request)
    }

    /// Escape or a click elsewhere: nothing is made.
    /// The new event's card's Reminder switch: what the core read from the sentence, at the card's time, made a reminder
    /// instead; the card closes with nothing added.
    func newAsReminder() {
        let card = newCard
        let at = card.map(\.starts).flatMap { $0.isEmpty ? nil : $0 } ?? (newTimes.start.isEmpty ? nil : newTimes.start)
        dismissNew()
        ReminderModel.shared.newReminder(title: card?.reminderTitle ?? "", at: at)
    }

    func dismissNew() {
        newShown = false
        newCard = nil
        hiddenBusy = []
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
        case "edit-event": showPopover()
        case "duplicate-event": act("duplicate")
        case "join-meeting": join()
        case "delete-event": if let delete = pane?.delete { act(delete.act) }
        case "event-earlier", "event-later", "event-day-earlier", "event-day-later": nudge(name)
        case "copy-event": _ = copyEvent()
        case "paste-event": pasteEvent()
        case "accept-invitation": act("accept")
        case "maybe-invitation": act("maybe")
        case "decline-invitation": act("decline")
        case "show-invitation": act("show-invitation")
        case "get-info":
            // ⌘I: the event selected's popover, else the calendar chosen's Calendar Settings.
            if paneKey != nil { showPopover() } else { CalendarSheets.shared.open("calendar-settings") }
        default: return false
        }
        return true
    }

    /// The event's menu, as the core made it for the event open, has the act `act` (an answer not given yet).
    private func offers(_ act: String) -> Bool {
        pane?.menu.contains { $0.contains { $0.act == act } } == true
    }

    /// Whether an Event menu item can be chosen now: the event's own commands need an event selected.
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
        case "show-invitation": return (true, offers("show-invitation"))
        case "get-info": return (true, true)
        default: return nil
        }
    }
}

/// What cera-client says of the Calendar app's changes once they end, taken to the main actor.
final class EventsHeard: EventsListener {
    func said(words: String, undo: Bool, retry: Bool) {
        onMain { EventModel.shared.heard(words, undo: undo) }
    }

    func ghost(key: String, ghost: EventGhost?) {
        onMain { EventModel.shared.ghosted(key, ghost) }
    }
}
#endif
