// An event's card (the popover from its tile or bar) and its inspector (⌥⌘I), as the core makes them
// (cera_core::calendar_pane, from cera_calendar::pane): its groups in their order, each line's words, which can be
// changed and how, the answers, the meeting's Join, the people with their answers, the held bar of a change kept until
// the card is left, and the Delete icon in the header. A field is sent to the core when it is left or Return is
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
            // Nothing chosen: the inspector says so in the core's words, never a spinner.
            Text(CalendarWords.chooseEvent)
                .foregroundStyle(.secondary)
                .frame(maxWidth: .infinity)
                .padding(20)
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
                Text(under).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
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
            ForEach(group.people, id: \.email) { person in PersonLine(person: person) }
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

/// A person on the event: their name, their part, and their answer's mark.
private struct PersonLine: View {
    let person: PanePerson

    var body: some View {
        HStack(spacing: 6) {
            Image(systemName: mark).foregroundStyle(.secondary).frame(width: 14)
            VStack(alignment: .leading, spacing: 0) {
                Text(person.name).font(.callout)
                if !person.second.isEmpty { Text(person.second).font(.caption).foregroundStyle(.secondary) }
            }
        }
        .accessibilityElement(children: .combine)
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
