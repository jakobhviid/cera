// The event's popover (DESIGN.md, "The event's popover"; D-0040), as the core makes it (cera_core::calendar_pane, from
// cera_calendar::pane): Calendar.app's column of rounded boxes in the core's order, each a part of the event: the
// title, the answers and Reply with a Note, the time (opening into starts, ends, time zone, Repeat and reminders), the
// meeting's Join and the place, the calendar, the invitees added and removed, the notes; a change made offline at the
// top, a change kept until the popover closes and the event's Delete at the foot. Repeat's Custom… opens in the
// popover in the event's place. A field is sent to the core when it is left or Return is pressed; the core says what
// happened and gives the popover again. This file draws; it decides nothing.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct EventCardView: View {
    @Bindable var events = EventModel.shared

    var body: some View {
        Group {
            if let page = events.repeatPage {
                RepeatPageView(page: page, events: events)
            } else if let person = events.personPage, let pane = events.pane, let group = pane.groups.first(where: { $0.group == "people" }) {
                PersonPageView(person: person, group: group, events: events)
            } else if let pane = events.pane {
                EventBoxes(pane: pane, events: events)
            } else {
                ProgressView().controlSize(.small).padding(20).frame(maxWidth: .infinity)
            }
        }
        .frame(width: 340)
        // The popover being open holds a restart for an update until it closes (ToCore::Editing).
        .editingHoldsRestart()
    }
}

/// The popover's boxes: the core's groups in their order, the time's and the meeting's parts each drawn as one box.
private struct EventBoxes: View {
    let pane: EventPane
    let events: EventModel

    /// The parts of the time box, and of the meeting's.
    private static let time: Set<String> = ["when", "zone", "repeat", "reminders"]
    private static let meeting: Set<String> = ["meeting", "place"]

    private enum Part: Identifiable {
        case title(PaneGroup)
        case time([PaneGroup])
        case meeting([PaneGroup])
        case one(PaneGroup)

        var id: String {
            switch self {
            case .title: "title"
            case .time: "time"
            case .meeting: "meeting"
            case .one(let group): group.group
            }
        }
    }

    private var parts: [Part] {
        var parts: [Part] = []
        var time: [PaneGroup] = [], meeting: [PaneGroup] = []
        for group in pane.groups {
            if group.group == "title" {
                parts.append(.title(group))
            } else if Self.time.contains(group.group) {
                if time.isEmpty { parts.append(.time([])) }
                time.append(group)
            } else if Self.meeting.contains(group.group) {
                if meeting.isEmpty { parts.append(.meeting([])) }
                meeting.append(group)
            } else {
                parts.append(.one(group))
            }
        }
        return parts.map { part in
            switch part {
            case .time: .time(time)
            case .meeting: .meeting(meeting)
            default: part
            }
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let mark = pane.mark { MarkLine(mark: mark, events: events) }
            if !pane.scope.isEmpty {
                // Which events of the series a change is for, where Calendar.app keeps its Event | Reminder switch.
                Picker(pane.scopeSaid, selection: Binding(get: { events.scope ?? "" }, set: { events.scope = $0 })) {
                    ForEach(pane.scope, id: \.act) { choice in Text(choice.title).tag(choice.act) }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .accessibilityLabel(pane.scopeSaid)
                .frame(maxWidth: .infinity)
            }
            if !pane.groups.contains(where: { $0.group == "title" }) {
                EventBox(colour: pane.colour) { Text(pane.title).font(.title3.weight(.semibold)).textSelection(.enabled) }
            }
            ForEach(parts) { part in
                switch part {
                case .title(let group):
                    EventBox(colour: pane.colour) {
                        if !group.edit.isEmpty {
                            FieldLine(value: group.value, prompt: group.text, font: .title3.weight(.semibold)) { events.edit(.title(text: $0)) }
                        } else {
                            Text(pane.title).font(.title3.weight(.semibold)).textSelection(.enabled)
                        }
                    }
                case .time(let groups):
                    TimeBox(groups: groups, lines: pane.timeLines, colour: pane.colour, events: events)
                case .meeting(let groups):
                    EventBox {
                        ForEach(Array(groups.enumerated()), id: \.element.group) { at, group in
                            if at > 0 { Divider() }
                            GroupLine(group: group, events: events)
                        }
                    }
                case .one(let group):
                    EventBox { GroupLine(group: group, events: events) }
                }
            }
            if let why = pane.whyNot {
                Text(why).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            if let booked = pane.booked {
                Label(booked, systemImage: "person.crop.circle.badge.plus").font(.caption).foregroundStyle(.secondary)
                    .accessibilityLabel(booked)
            }
            if let held = pane.held { HeldLine(held: held, events: events) }
            if let delete = pane.delete {
                // The event's Delete (or Remove from Calendar) at the foot's leading end, in words, as Calendar.app's.
                Button(delete.title, role: .destructive) { events.act(delete.act) }
                    .controlSize(.small)
                    .accessibilityLabel(delete.title)
            }
        }
        .padding(12)
        .fixedSize(horizontal: false, vertical: true)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(pane.spoken)
    }
}

/// One of the popover's rounded boxes, with the calendar's colour as a bar along its leading edge where given.
private struct EventBox<Content: View>: View {
    var colour: String?
    @ViewBuilder let content: Content

    var body: some View {
        HStack(alignment: .top, spacing: 8) {
            if let colour {
                RoundedRectangle(cornerRadius: 2).fill(calendarColour(colour)).frame(width: 4).accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: 6) { content }
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(8)
        .background(RoundedRectangle(cornerRadius: 8).fill(Color.primary.opacity(0.05)))
        .accessibilityElement(children: .contain)
    }
}

/// The time box: the day in bold and the core's line under it, then what is set or can be added; where any of it can
/// change, a click opens it into labelled rows: starts, ends, time zone, Repeat, reminders.
private struct TimeBox: View {
    let groups: [PaneGroup]
    let lines: [String]
    let colour: String?
    @Bindable var events: EventModel

    private func group(_ name: String) -> PaneGroup? { groups.first { $0.group == name } }
    private var changes: Bool { groups.contains { !$0.edit.isEmpty } }

    var body: some View {
        EventBox(colour: colour) {
            if events.timeOpen, changes {
                rows
            } else {
                closed
            }
        }
    }

    private var closed: some View {
        VStack(alignment: .leading, spacing: 2) {
            if let when = group("when") {
                Text(when.text).font(.callout.weight(.semibold))
                if let under = when.under, !under.isEmpty { Text(under).font(.callout) }
            }
            ForEach(lines, id: \.self) { line in
                Text(line).font(.caption).foregroundStyle(.secondary)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
        .onTapGesture { if changes { events.timeOpen = true } }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(changes ? .isButton : [])
        .accessibilityAction { if changes { events.timeOpen = true } }
    }

    private var rows: some View {
        Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 8, verticalSpacing: 6) {
            if let when = group("when") {
                if when.edit == "when" {
                    GridRow {
                        label(CalendarWords.starts)
                        WhenPicker(group: when, side: \.start, events: events)
                    }
                    GridRow {
                        label(CalendarWords.ends)
                        WhenPicker(group: when, side: \.end, events: events)
                    }
                } else {
                    GridRow {
                        Color.clear.gridCellUnsizedAxes([.horizontal, .vertical])
                        VStack(alignment: .leading) {
                            Text(when.text).font(.callout.weight(.semibold))
                            if let under = when.under { Text(under).font(.callout) }
                        }
                    }
                }
            }
            ForEach(groups.filter { $0.group != "when" && !$0.edit.isEmpty }, id: \.group) { group in
                GridRow(alignment: .firstTextBaseline) {
                    label(group.heading)
                    VStack(alignment: .leading, spacing: 3) { GroupLine(group: group, events: events, headed: false) }
                }
            }
        }
    }

    private func label(_ words: String) -> some View {
        Text(words).font(.callout).foregroundStyle(.secondary).gridColumnAlignment(.trailing)
    }
}

/// The start or the end of an event that can change, as a date picker (the date alone for all day).
private struct WhenPicker: View {
    let group: PaneGroup
    let side: KeyPath<PaneGroup, String>
    let events: EventModel

    var body: some View {
        DatePicker("", selection: binding, displayedComponents: group.allDay ? [.date] : [.date, .hourAndMinute])
            .labelsHidden()
            .accessibilityLabel(side == \PaneGroup.start ? CalendarWords.starts : CalendarWords.ends)
    }

    private var binding: Binding<Date> {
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

/// One of the popover's groups: its heading, its words and what can be done there, as the core says.
private struct GroupLine: View {
    let group: PaneGroup
    let events: EventModel
    /// Its heading over it (the time box's rows put it beside, as a label).
    var headed = true

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            if headed, !group.heading.isEmpty {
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
            // Accept, Maybe and Decline as one segmented row, the answer given chosen.
            Picker(group.text, selection: Binding(get: { group.choices.first(where: \.on)?.act ?? "" }, set: { events.act($0) })) {
                ForEach(group.choices, id: \.act) { choice in Text(choice.title).tag(choice.act) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .accessibilityLabel(group.spoken.isEmpty ? group.text : group.spoken)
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
            .fixedSize()
            .accessibilityLabel(group.spoken)
        case ("meeting", _):
            HStack {
                // The service's small mark beside its name (`cera_calendar::links::MARKS`): GNOME's own drawings, in
                // mac/Calendar/Meetings.xcassets as template images, so they take the text's colour.
                if !group.mark.isEmpty {
                    Image(group.mark).renderingMode(.template).foregroundStyle(.secondary).accessibilityHidden(true)
                }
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
                PersonLine(person: person, remove: person.removable ? group.remove : nil, busy: events.busyPeople[person.email.lowercased()],
                           hidden: events.busyHidden(person.email), opens: { events.personPage = person },
                           removed: { events.edit(.removePerson(email: person.email)) }, toggled: { events.toggleBusy(person.email) })
            }
            // Where the plan may have busy slots: the invitees' busy times, asked for once opened.
            if let busy = group.busy { BusyTimesList(events: events, offer: busy, people: group.people) }
            // Find a Time, once the busy times are read: the earliest time all are free, which pressing sets.
            if group.busy != nil, let find = events.findTime { FindTimeLine(find: find) { events.edit(.when(allDay: false, start: find.start, end: find.end)) } }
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

/// A person on the event: their name, their part, their answer's mark, a dot in their colour where their busy times are
/// drawn, and where the person may, Remove. Pressing the row opens their page in the popover (D-0077).
private struct PersonLine: View {
    let person: PanePerson
    /// The remove button's words, where this person can be removed.
    var remove: String?
    /// What their busy times say of them, once read: the dot's colour, and the words after their answer.
    var busy: BusyPerson?
    /// Their busy times are hidden on the grid: the dot is a ring (D-0104, 3).
    var hidden = false
    var opens: () -> Void = {}
    var removed: () -> Void = {}
    var toggled: () -> Void = {}

    var body: some View {
        HStack(spacing: 6) {
            Button(action: opens) {
                HStack(spacing: 6) {
                    Image(systemName: mark).foregroundStyle(.secondary).frame(width: 14)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(person.name).font(.callout)
                        let under = [person.second, busy?.afterAnswer ?? ""].filter { !$0.isEmpty }.joined(separator: " · ")
                        if !under.isEmpty { Text(under).font(.caption).foregroundStyle(.secondary) }
                    }
                    Spacer(minLength: 4)
                    if let colour = busy?.colour {
                        BusyDot(colour: colour, hidden: hidden)
                    }
                    Image(systemName: "chevron.right").font(.caption2).foregroundStyle(.tertiary).accessibilityHidden(true)
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityElement(children: .combine)
            // Hide or Show Busy Times, in the core's words, where their times are drawn (a colour is set).
            .contextMenu {
                if let busy, busy.colour != nil {
                    Button(hidden ? busy.show : busy.hide, action: toggled)
                }
            }
            if let remove {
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

/// A person's page in the event's popover (D-0077), in the event's place as Repeat's is: a back button, the person's card
/// (the person popover's, from the core), then what they are in this event (their answer, Optional), their busy times in
/// words where shown, the person popover's actions, and last Remove from Event for the organiser. Every word is the core's.
private struct PersonPageView: View {
    let person: PanePerson
    let group: PaneGroup
    let events: EventModel
    @State private var anchor = UUID()

    var body: some View {
        let model = PersonModel.shared
        VStack(alignment: .leading, spacing: 10) {
            Button { events.personPage = nil } label: {
                Label(group.heading, systemImage: "chevron.left")
            }
            .buttonStyle(.link)
            .keyboardShortcut(.cancelAction)
            if let card = model.head?.card {
                PersonCardView(card: card)
            } else {
                ProgressView().controlSize(.small).frame(maxWidth: .infinity)
            }
            if let words = group.page {
                VStack(alignment: .leading, spacing: 4) {
                    Text(words.inEvent).font(.headline).accessibilityAddTraits(.isHeader)
                    Text(person.answer).font(.callout)
                    if person.optional { Text(words.optional).font(.caption).foregroundStyle(.secondary) }
                    if let busy = group.busy {
                        Text(busy.heading).font(.subheadline).padding(.top, 4)
                        if let lines = events.busyPeople[person.email.lowercased()]?.lines, !lines.isEmpty {
                            ForEach(lines, id: \.self) { line in Text(line).font(.caption).foregroundStyle(.secondary) }
                            // Where their times are drawn (a colour is set): the line that hides them on the grid, or shows them again.
                            if let said = events.busyPeople[person.email.lowercased()], said.colour != nil {
                                let hidden = events.busyHidden(person.email)
                                Button { events.toggleBusy(person.email) } label: {
                                    Label(hidden ? said.show : said.hide, systemImage: hidden ? "eye" : "eye.slash")
                                }
                                .buttonStyle(.link)
                                .font(.caption)
                            }
                        } else if events.busyAsking {
                            HStack(spacing: 6) {
                                ProgressView().controlSize(.small)
                                Text(busy.asking).font(.caption).foregroundStyle(.secondary)
                            }
                        }
                    }
                }
                .padding(10)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 8).fill(.quaternary.opacity(0.5)))
                .accessibilityElement(children: .contain)
            }
            if !model.rows.isEmpty {
                VStack(spacing: 2) {
                    ForEach(Array(model.rows.enumerated()), id: \.offset) { index, row in
                        GoToRowView(row: row, chosen: false, bare: true)
                            .contentShape(Rectangle())
                            .onTapGesture { model.enter(at: index) }
                            .accessibilityAction { model.enter(at: index) }
                    }
                }
                .accessibilityElement(children: .contain)
            }
            if person.removable, let words = group.page {
                Button(role: .destructive) {
                    events.edit(.removePerson(email: person.email))
                    events.personPage = nil
                } label: { Text(words.remove).frame(maxWidth: .infinity) }
                .buttonStyle(.bordered)
            }
        }
        .onAppear {
            // Their card and actions are asked once the page shows, and their busy times with them where the plan has them.
            model.open(anchor, name: person.name, address: person.email, account: nil, event: events.paneKey)
            if group.busy != nil, events.busyPeople.isEmpty { events.wantBusy() }
        }
        .onDisappear { model.dismissed(anchor) }
    }
}

/// A person's colour dot where their busy times are drawn; a ring while the person hid them.
struct BusyDot: View {
    let colour: String
    let hidden: Bool

    var body: some View {
        Group {
            if hidden {
                Circle().stroke(calendarColour(colour), lineWidth: 1.5)
            } else {
                Circle().fill(calendarColour(colour))
            }
        }
        .frame(width: 8, height: 8)
        .accessibilityHidden(true)
    }
}

/// The invitees' busy times (DESIGN.md, "Busy Times"): a line that opens to each invitee's busy times in words, where
/// the plan has busy slots. Opening it is the person going to the event's people, when the core asks Proton (once for
/// the people and days it does not keep); nothing is asked before, and the core says every word.
private struct BusyTimesList: View {
    var events: EventModel
    let offer: BusyOffer
    let people: [PanePerson]
    @State private var open = false

    var body: some View {
        DisclosureGroup(offer.heading, isExpanded: $open) {
            if events.busyAsking && events.busyPeople.isEmpty {
                HStack(spacing: 6) {
                    ProgressView().controlSize(.small)
                    Text(offer.asking).font(.caption).foregroundStyle(.secondary)
                }
            }
            ForEach(people.filter { $0.mark != "organiser" }, id: \.email) { person in
                if let lines = events.busyPeople[person.email.lowercased()]?.lines, !lines.isEmpty {
                    VStack(alignment: .leading, spacing: 1) {
                        Text(person.name).font(.caption)
                        ForEach(lines, id: \.self) { line in
                            Text(line).font(.caption).foregroundStyle(.secondary)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .accessibilityElement(children: .combine)
                }
            }
        }
        .font(.callout)
        .onChange(of: open) { _, now in if now { events.wantBusy() } }
    }
}

/// Find a Time (DESIGN.md, "Busy Times"): the core's line, its title and under it the time it found (or why there is none),
/// which pressing puts the event at. Dimmed where no time was found: there is nothing for it to do.
private struct FindTimeLine: View {
    let find: FindTime
    let set: () -> Void

    var body: some View {
        Button(action: set) {
            VStack(alignment: .leading, spacing: 1) {
                Text(find.title).font(.callout)
                Text(find.said).font(.caption).foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(find.start.isEmpty)
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(find.title), \(find.said)")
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
            // Both menus at their own width, side by side where they fit, else the kind under the time.
            ViewThatFits(in: .horizontal) {
                HStack { amount(at, row); kind(at, row); remove(at) }
                VStack(alignment: .leading, spacing: 4) {
                    amount(at, row)
                    HStack { kind(at, row); remove(at) }
                }
            }
            .padding(.bottom, 3)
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

    private func amount(_ at: Int, _ row: SheetReminder) -> some View {
        Picker(row.said, selection: Binding(get: { row.value }, set: { events.edit(.setReminder(at: UInt32(at), value: $0, email: row.email)) })) {
            ForEach(row.choices, id: \.value) { choice in Text(choice.words).tag(choice.value) }
        }
        .labelsHidden()
        .fixedSize()
    }

    private func kind(_ at: Int, _ row: SheetReminder) -> some View {
        Picker(row.said, selection: Binding(get: { row.email ? 1 : 0 }, set: { events.edit(.setReminder(at: UInt32(at), value: row.value, email: $0 == 1)) })) {
            ForEach(Array(group.kinds.enumerated()), id: \.offset) { index, kind in Text(kind.words).tag(index) }
        }
        .labelsHidden()
        .fixedSize()
    }

    private func remove(_ at: Int) -> some View {
        Button { events.edit(.removeReminder(at: UInt32(at))) } label: { Image(systemName: "minus.circle") }
            .buttonStyle(.borderless)
            .accessibilityLabel(group.remove)
            .help(group.remove)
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

/// A change kept until the popover closes (an event that repeats or tells people): what it is, who will be told, and its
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
