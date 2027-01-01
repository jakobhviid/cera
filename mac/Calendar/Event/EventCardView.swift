// An event's card (the popover from its tile or bar) and its inspector (⌥⌘I), as the core makes them
// (cera_core::calendar_pane, from cera_calendar::pane): its groups in their order, each line's words, which can be
// changed and how, the answers and Reply with a Note, the meeting's Join, the time zone (Go To's zone picker), Repeat's
// choices and Custom…, the people with their answers, added and removed, the reminders, the held bar of a change kept
// until the card is left, the Delete icon in the header, and "Up next today" in Day with nothing chosen. A field is sent to the core when it is left or Return is
// pressed; the core says what happened and gives the card again. This file draws; it decides nothing.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct EventCardView: View {
    @Bindable var events = EventModel.shared
    /// The inspector's, which shows every group; the card shows those the core marks for it.
    let inspector: Bool

    var body: some View {
        if let pane = events.pane {
            VStack(alignment: .leading, spacing: 10) {
                if inspector, let heading = events.upNextHeading {
                    Text(heading).font(.caption.weight(.semibold)).foregroundStyle(.secondary).accessibilityAddTraits(.isHeader)
                }
                header(pane)
                if inspector, !pane.scope.isEmpty {
                    Picker(pane.scopeSaid, selection: Binding(get: { events.scope ?? "" }, set: { events.scope = $0 })) {
                        ForEach(pane.scope, id: \.act) { choice in Text(choice.title).tag(choice.act) }
                    }
                    .pickerStyle(.segmented)
                }
                if let why = pane.whyNot {
                    Text(why).font(.caption).foregroundStyle(.secondary)
                }
                if let mark = pane.mark { MarkLine(mark: mark, events: events) }
                if let booked = pane.booked {
                    Label(booked, systemImage: "person.crop.circle.badge.plus").font(.caption).foregroundStyle(.secondary)
                        .accessibilityLabel(booked)
                }
                ForEach(pane.groups.filter { inspector || $0.card }, id: \.group) { group in
                    if group.group != "title" { GroupLine(group: group, events: events) }
                }
                if let held = pane.held { HeldLine(held: held, events: events) }
            }
            .padding(14)
            .frame(width: inspector ? nil : 320, alignment: .leading)
            .frame(maxWidth: inspector ? .infinity : nil, alignment: .leading)
            .accessibilityElement(children: .contain)
            .accessibilityLabel(pane.spoken)
            // An event's card being open holds a restart for an update until it is left; the inspector, a panel kept
            // open beside the grid, does not (ToCore::Editing).
            .editingHoldsRestart(!inspector)
        } else if inspector, events.paneKey == nil {
            // Nothing chosen: the inspector says so in the core's words, never a spinner; in Day on today, the event
            // up next, else "Nothing more today".
            let calendar = CalendarModel.shared
            Text(events.emptyWords ?? CalendarWords.chooseEvent)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity)
                .padding(20)
                .task(id: "\(calendar.view == .day) \(calendar.date)") {
                    events.lookUpNext(on: calendar.view == .day ? calendar.date : nil)
                }
        } else {
            ProgressView().controlSize(.small).padding(20)
        }
    }

    @ViewBuilder
    private func header(_ pane: EventPane) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Circle().fill(calendarColour(pane.colour)).frame(width: 10, height: 10)
            if let title = pane.groups.first(where: { $0.group == "title" }), !title.edit.isEmpty {
                FieldLine(value: title.value, prompt: title.text, font: .headline) { events.edit(.title(text: $0)) }
            } else {
                Text(pane.title).font(.headline).textSelection(.enabled)
            }
            Spacer(minLength: 4)
            if let delete = pane.delete {
                Button { events.act(delete.act) } label: { Image(systemName: "trash") }
                    .buttonStyle(.borderless)
                    .help(delete.title)
                    .accessibilityLabel(delete.title)
            }
            Menu {
                ForEach(Array(pane.menu.enumerated()), id: \.offset) { at, group in
                    if at > 0 { Divider() }
                    ForEach(group, id: \.act) { item in
                        Button(item.title) { events.act(item.act) }.disabled(!item.served)
                    }
                }
            } label: {
                Image(systemName: "ellipsis.circle")
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
        }
    }
}

/// A text field that sends its words when Return is pressed or it is left, and only if they changed.
private struct FieldLine: View {
    let value: String
    let prompt: String
    var font: Font = .body
    var axis: Axis = .horizontal
    let send: (String) -> Void
    @State private var text = ""
    @FocusState private var focused: Bool

    var body: some View {
        TextField(prompt, text: $text, axis: axis)
            .textFieldStyle(.plain)
            .font(font)
            .focused($focused)
            .onAppear { text = value }
            .onChange(of: value) { _, now in if !focused { text = now } }
            .onSubmit(commit)
            .onChange(of: focused) { _, now in if !now { commit() } }
            .onDisappear(perform: commit)
    }

    private func commit() {
        if text != value { send(text) }
    }
}

/// One of the card's groups: its heading, its words and what can be done there, as the core says.
private struct GroupLine: View {
    let group: PaneGroup
    let events: EventModel

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            if !group.heading.isEmpty {
                Text(group.heading).font(.caption.weight(.semibold)).foregroundStyle(.secondary).accessibilityAddTraits(.isHeader)
            }
            content
            if let under = group.under, !under.isEmpty {
                if group.edit == "zone" {
                    Button(under) { events.chooseZone("end") }.buttonStyle(.link).font(.caption)
                } else {
                    Text(under).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                }
            }
            if let note = group.note {
                NoteLine(note: note, answer: group.choices.first(where: \.on)?.act, events: events)
            }
        }
        .accessibilityElement(children: .contain)
    }

    @ViewBuilder
    private var content: some View {
        switch (group.group, group.edit) {
        case (_, "answer"):
            Text(group.text).font(.callout)
            HStack(spacing: 6) {
                ForEach(group.choices, id: \.act) { choice in
                    Button(choice.title) { events.act(choice.act) }
                        .buttonStyle(.bordered)
                        .tint(choice.on ? .accentColor : nil)
                        .accessibilityAddTraits(choice.on ? .isSelected : [])
                }
            }
        case (_, "when"):
            WhenLine(group: group, events: events)
        case ("place", "text"):
            FieldLine(value: group.value, prompt: group.value.isEmpty ? group.text : "") { events.edit(.place(text: $0)) }
        case (_, "notes"):
            FieldLine(value: group.value, prompt: group.value.isEmpty ? group.text : "", axis: .vertical) { events.edit(.notes(text: $0)) }
                .lineLimit(1...8)
        case (_, "calendar"):
            Picker("", selection: Binding(get: { group.value }, set: { events.edit(.calendar(calendar: $0)) })) {
                ForEach(group.choices, id: \.act) { choice in
                    Label { Text(choice.title) } icon: { Image(systemName: "circle.fill").foregroundStyle(calendarColour(choice.colour)) }
                        .tag(choice.act)
                }
            }
            .labelsHidden()
            .accessibilityLabel(group.spoken)
        case ("meeting", _):
            HStack {
                Text(group.text).font(.callout)
                Spacer()
                if !group.join.isEmpty {
                    if group.prominent {
                        Button(group.join) { events.join() }.buttonStyle(.borderedProminent)
                    } else {
                        Button(group.join) { events.join() }.buttonStyle(.bordered)
                    }
                }
            }
        case ("people", _):
            if !group.text.isEmpty { Text(group.text).font(.callout) }
            ForEach(group.people, id: \.email) { person in
                PersonLine(person: person, event: events.paneKey, remove: person.removable ? group.remove : nil) { events.edit(.removePerson(email: person.email)) }
            }
            if !group.add.isEmpty {
                AddField(prompt: group.add) { events.edit(.addPeople(text: $0)) }
                    // Contacts dropped here are invited as the addresses typed are (mac/Calendar/Event/EventDrops.swift).
                    .modifier(PeopleDrop(events: events))
            }
        case (_, "zone"):
            // The zone the event starts in, and where it ends in another, each opening Go To's zone picker.
            Button(group.text) { events.chooseZone("start") }
                .buttonStyle(.link)
                .accessibilityLabel(group.spoken.isEmpty ? "\(group.heading), \(group.text)" : group.spoken)
        case (_, "repeat"):
            Menu(group.text) {
                ForEach(group.choices, id: \.act) { choice in
                    Toggle(choice.title, isOn: Binding(get: { choice.on }, set: { _ in events.chooseRepeat(choice.act) }))
                }
            }
            .fixedSize()
            .accessibilityLabel(group.spoken.isEmpty ? group.text : group.spoken)
        case (_, "reminders"):
            EventReminders(group: group, events: events)
        default:
            if !group.text.isEmpty {
                Text(group.text).font(.callout).textSelection(.enabled).fixedSize(horizontal: false, vertical: true)
                    .accessibilityLabel(group.spoken.isEmpty ? group.text : group.spoken)
            }
        }
    }
}

/// The time an event takes: its words, and pickers for the start and end where it can change (all day as days).
private struct WhenLine: View {
    let group: PaneGroup
    let events: EventModel

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(group.text).font(.callout)
            HStack(spacing: 6) {
                DatePicker("", selection: binding(\.start), displayedComponents: group.allDay ? [.date] : [.date, .hourAndMinute])
                    .labelsHidden()
                Text("–").foregroundStyle(.secondary)
                DatePicker("", selection: binding(\.end), displayedComponents: group.allDay ? [.date] : [.date, .hourAndMinute])
                    .labelsHidden()
            }
        }
    }

    private func binding(_ side: KeyPath<PaneGroup, String>) -> Binding<Date> {
        Binding(
            get: { EventTimes.date(group[keyPath: side], allDay: group.allDay) ?? Date() },
            set: { chosen in
                var start = group.start, end = group.end
                let text = EventTimes.text(chosen, allDay: group.allDay)
                if side == \PaneGroup.start {
                    // The start moved: the end keeps the event's length, as a drag does.
                    if let was = EventTimes.date(start, allDay: group.allDay), let ended = EventTimes.date(end, allDay: group.allDay) {
                        end = EventTimes.text(chosen.addingTimeInterval(ended.timeIntervalSince(was)), allDay: group.allDay)
                    }
                    start = text
                } else {
                    end = text
                }
                events.edit(.when(allDay: group.allDay, start: start, end: end))
            })
    }
}

/// The wire's times (`YYYY-MM-DDTHH:MM`, `YYYY-MM-DD` for all day) as dates on this Mac and back.
enum EventTimes {
    private static func formatter(_ allDay: Bool) -> DateFormatter {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: "en_US_POSIX")
        formatter.timeZone = .current
        formatter.dateFormat = allDay ? "yyyy-MM-dd" : "yyyy-MM-dd'T'HH:mm"
        return formatter
    }

    static func date(_ text: String, allDay: Bool) -> Date? { formatter(allDay).date(from: String(text.prefix(allDay ? 10 : 16))) }
    static func text(_ date: Date, allDay: Bool) -> String { formatter(allDay).string(from: date) }
}

/// A person on the event: their name, their part, their answer's mark, and where the person may, Remove.
private struct PersonLine: View {
    let person: PanePerson
    /// The event they are on (its occurrence's key): their popover's account is its.
    var event: String?
    /// The remove button's words, where this person can be removed.
    var remove: String?
    var removed: () -> Void = {}

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: mark).foregroundStyle(.secondary).frame(width: 14)
            // Their name opens their person popover (mac/Shared/Person/).
            PersonName(name: person.name, address: person.email, event: event) {
                VStack(alignment: .leading, spacing: 0) {
                    Text(person.name).font(.callout)
                    if !person.second.isEmpty { Text(person.second).font(.caption).foregroundStyle(.secondary) }
                }
            }
            if let remove {
                Spacer(minLength: 4)
                Button(action: removed) { Image(systemName: "minus.circle") }
                    .buttonStyle(.borderless)
                    .help(remove)
                    .accessibilityLabel("\(remove) \(person.name)")
            }
        }
        .accessibilityElement(children: .contain)
    }

    private var mark: String {
        switch person.mark {
        case "organiser": "person.crop.circle"
        case "going": "checkmark.circle"
        case "maybe": "questionmark.circle"
        case "not-going": "xmark.circle"
        default: "circle.dotted"
        }
    }
}

/// A field that sends what is typed on Return and empties for the next (Add People's addresses).
private struct AddField: View {
    let prompt: String
    let send: (String) -> Void
    @State private var text = ""

    var body: some View {
        TextField(prompt, text: $text)
            .textFieldStyle(.roundedBorder)
            .onSubmit {
                let typed = text.trimmingCharacters(in: .whitespaces)
                guard !typed.isEmpty else { return }
                send(typed)
                text = ""
            }
    }
}

/// The event's own reminders: each its time and kind and a remove button, Add Reminder, and Use the Calendar's where
/// it has its own (the core's rows, as the calendar's Settings draws them).
private struct EventReminders: View {
    let group: PaneGroup
    let events: EventModel

    var body: some View {
        ForEach(Array(group.reminders.enumerated()), id: \.offset) { at, row in
            HStack {
                Picker(row.said, selection: Binding(get: { row.value }, set: { events.edit(.setReminder(at: UInt32(at), value: $0, email: row.email)) })) {
                    ForEach(row.choices, id: \.value) { choice in Text(choice.words).tag(choice.value) }
                }
                .labelsHidden()
                Picker(row.said, selection: Binding(get: { row.email ? 1 : 0 }, set: { events.edit(.setReminder(at: UInt32(at), value: row.value, email: $0 == 1)) })) {
                    ForEach(Array(group.kinds.enumerated()), id: \.offset) { index, kind in Text(kind.words).tag(index) }
                }
                .labelsHidden()
                .fixedSize()
                Button { events.edit(.removeReminder(at: UInt32(at))) } label: { Image(systemName: "minus.circle") }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(group.remove)
                    .help(group.remove)
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(row.said)
        }
        if group.reminders.isEmpty, !group.text.isEmpty {
            Text(group.text).font(.callout)
        }
        HStack {
            Button { events.edit(.addReminder) } label: { Label(group.add, systemImage: "plus") }
                .buttonStyle(.borderless)
            if !group.reset.isEmpty {
                Button(group.reset) { events.edit(.calendarReminders) }.buttonStyle(.borderless)
            }
        }
    }
}

/// Reply with a Note under an invitation's answers: the field, its count, and Send with the answer chosen, ready as
/// the core says.
private struct NoteLine: View {
    let note: NoteField
    let answer: String?
    let events: EventModel
    @State private var text = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(note.title).font(.caption.weight(.semibold)).foregroundStyle(.secondary)
            TextField(note.placeholder, text: $text, axis: .vertical)
                .textFieldStyle(.roundedBorder)
                .lineLimit(1...4)
                .onChange(of: text) { _, now in
                    if now.count > Int(note.limit) { text = String(now.prefix(Int(note.limit))) }
                    events.noteTyped(text, answer: answer)
                }
            HStack {
                Text(events.noteState?.count ?? "").font(.caption).foregroundStyle(.secondary)
                Spacer()
                Button(note.send) {
                    guard let answer else { return }
                    events.sendNote(text, answer: answer)
                }
                .disabled(answer == nil || events.noteState?.ready != true)
            }
        }
        .onAppear {
            text = note.given
            events.noteTyped(text, answer: answer)
        }
        .accessibilityElement(children: .contain)
    }
}

/// A change kept until the card is left (an event that repeats or tells people): what it is, who will be told, and its
/// two buttons.
private struct HeldLine: View {
    let held: HeldBar
    let events: EventModel

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(held.words).font(.callout.weight(.medium))
            if !held.under.isEmpty { Text(held.under).font(.caption).foregroundStyle(.secondary) }
            HStack {
                Button(held.discard) { events.discard() }
                Button(held.send) { events.sendHeld() }.buttonStyle(.borderedProminent)
            }
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill(Color.accentColor.opacity(0.08)))
        .accessibilityElement(children: .contain)
    }
}

/// What a change made offline has come to: waiting, on its way, or refused by Proton, with Dismiss for the refusal (the
/// core's words and button, cera_core::calendar_pane::mark_of).
private struct MarkLine: View {
    let mark: PaneMark
    let events: EventModel

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: mark.kind == "refused" ? "exclamationmark.triangle" : "clock")
                .foregroundStyle(mark.kind == "refused" ? Color.orange : Color.secondary)
                .accessibilityHidden(true)
            Text(mark.words).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            if !mark.dismiss.isEmpty {
                Spacer(minLength: 4)
                Button(mark.dismiss) { events.dismissMark() }
                    .controlSize(.small)
                    .accessibilityLabel(mark.dismissSpoken)
            }
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 6).fill((mark.kind == "refused" ? Color.orange : Color.secondary).opacity(0.1)))
        .accessibilityElement(children: .contain)
    }
}

/// The core's question before a change to a series: which events, or Cancel, its choices one under another as a
/// macOS alert with three buttons has them.
struct SeriesQuestion: View {
    let question: EventModel.Question
    let events: EventModel

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(question.heading).font(.headline).fixedSize(horizontal: false, vertical: true)
            ForEach(Array(question.choices.enumerated()), id: \.offset) { at, choice in
                let button = Button { events.answer(question, with: choice) } label: { Text(choice.title).frame(maxWidth: .infinity) }
                if at == 0 { button.keyboardShortcut(.defaultAction) } else { button }
            }
            Button(role: .cancel) { events.answer(question, with: nil) } label: { Text(CalendarWords.cancel).frame(maxWidth: .infinity) }
                .keyboardShortcut(.cancelAction)
        }
        .controlSize(.large)
        .padding(18)
        .frame(width: 300)
    }
}

/// The foot line of the Calendar window: what the core said of the last change, its Undo and Try Again.
struct EventSaidLine: View {
    let said: EventModel.Said
    let events: EventModel

    var body: some View {
        HStack(spacing: 8) {
            Text(said.words).frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
            if let retry = said.retry { Button(CalendarWords.tryAgain) { retry() }.controlSize(.small) }
            if said.undo { Button(CalendarWords.undo) { events.undo() }.controlSize(.small) }
            Button { events.dismissSaid() } label: { Image(systemName: "xmark") }.buttonStyle(.borderless).controlSize(.small)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(.bar)
        .accessibilityElement(children: .contain)
    }
}
#endif
