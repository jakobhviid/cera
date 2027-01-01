// Repeat's Custom… page in Cera Calendar (DESIGN.md, "The event's pane"): every how many days, weeks, months or years,
// on which days of the week, on which day of the month, and when it ends, as the core holds the page
// (CalendarRequest::Repeat, cera_core::calendar_repeat, GNOME's repeat page): each change goes to the core, which keeps it
// to what the page allows and says the rule in words; Done gives the event that rule, Cancel goes back to the event. It
// shows in the event's popover, in the event's place (never a sheet over it: DESIGN.md, "The event's popover"). Every
// word is the core's.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct RepeatPageView: View {
    let page: RepeatPage
    let events: EventModel

    private func change(_ edit: (inout RepeatChosen) -> Void) {
        var chosen = page.chosen
        edit(&chosen)
        events.repeatChanged(chosen)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(page.title).font(.headline).accessibilityAddTraits(.isHeader)
            HStack(spacing: 6) {
                Text(page.every)
                TextField("", value: Binding(get: { Int(page.chosen.interval) }, set: { typed in
                    change { $0.interval = UInt32(max(1, min(typed, Int(page.intervalMax)))) }
                }), format: .number)
                .frame(width: 56)
                .textFieldStyle(.roundedBorder)
                .accessibilityLabel(page.every)
                Stepper("", value: Binding(get: { Int(page.chosen.interval) }, set: { stepped in change { $0.interval = UInt32(stepped) } }),
                        in: 1...max(1, Int(page.intervalMax)))
                    .labelsHidden()
                Picker(page.every, selection: Binding(get: { page.chosen.frequency }, set: { chosen in change { $0.frequency = chosen } })) {
                    ForEach(page.frequencies, id: \.value) { choice in Text(choice.words).tag(choice.value) }
                }
                .labelsHidden()
                .fixedSize()
            }
            if !page.days.isEmpty {
                HStack(spacing: 4) {
                    ForEach(page.days, id: \.value) { day in
                        Toggle(day.short, isOn: Binding(get: { day.on }, set: { on in
                            change { chosen in
                                if on { chosen.days.append(day.value) } else { chosen.days.removeAll { $0 == day.value } }
                            }
                        }))
                        .toggleStyle(.button)
                        .disabled(day.locked)
                        .help(day.name)
                        .accessibilityLabel(day.said)
                    }
                }
                .accessibilityElement(children: .contain)
                .accessibilityLabel(page.daysSaid)
            }
            if !page.monthly.isEmpty {
                Picker(page.monthlyTitle, selection: Binding(get: { page.chosen.monthly }, set: { chosen in change { $0.monthly = chosen } })) {
                    ForEach(page.monthly, id: \.value) { choice in Text(choice.words).tag(choice.value) }
                }
            }
            Picker(page.endsTitle, selection: Binding(get: { page.chosen.ends }, set: { chosen in change { $0.ends = chosen } })) {
                ForEach(page.ends, id: \.value) { choice in Text(choice.words).tag(choice.value) }
            }
            .pickerStyle(.segmented)
            if page.chosen.ends == "after" {
                HStack(spacing: 6) {
                    TextField("", value: Binding(get: { Int(page.chosen.count) }, set: { typed in
                        change { $0.count = UInt32(max(1, min(typed, Int(page.countMax)))) }
                    }), format: .number)
                    .frame(width: 56)
                    .textFieldStyle(.roundedBorder)
                    .accessibilityLabel(page.timesTitle)
                    Stepper("", value: Binding(get: { Int(page.chosen.count) }, set: { stepped in change { $0.count = UInt32(stepped) } }),
                            in: 1...max(1, Int(page.countMax)))
                        .labelsHidden()
                    Text(page.timesTitle)
                }
            }
            if page.chosen.ends == "on" {
                DatePicker(page.untilTitle, selection: Binding(
                    get: { EventTimes.date(page.chosen.until, allDay: true) ?? Date() },
                    set: { chosen in change { $0.until = EventTimes.text(chosen, allDay: true) } }),
                    displayedComponents: [.date])
            }
            Text(page.words).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            HStack {
                Button(page.cancel) { events.repeatBack() }.keyboardShortcut(.cancelAction)
                Spacer()
                Button(page.done) { events.repeatDone() }.keyboardShortcut(.defaultAction)
            }
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
#endif
