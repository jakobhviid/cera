// The new event's card (DESIGN.md, "A new event"; docs/design/mac.md, 3.3, Quick Event): one sentence typed, read by
// the core as it is typed (cera_calendar::quick, cera_calendar::new_card) into the lines the card shows under it (when,
// repeat, people, reminders, calendar, the Meet line, place); its default button names what Return does ("Add",
// "Add and Invite 2"). Escape or a click elsewhere adds nothing. This file draws the core's card.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct NewEventCard: View {
    @Bindable var events = EventModel.shared
    /// In the inspector, moved there by More…; in a popover, More… moves it.
    var inInspector = false
    @FocusState private var focused: Bool

    var body: some View {
        let card = events.newCard
        VStack(alignment: .leading, spacing: 10) {
            TextField(card?.hint ?? "", text: $events.newText)
                .textFieldStyle(.roundedBorder)
                .font(.title3)
                .focused($focused)
                .accessibilityLabel(card?.titleSaid ?? "")
                .onSubmit { events.make() }
            if let card {
                if let refused = card.refused {
                    Text(refused).font(.callout).foregroundStyle(.secondary)
                }
                if !card.title.isEmpty {
                    Text(card.title).font(.headline)
                }
                ForEach(Array(card.lines.enumerated()), id: \.offset) { _, line in
                    NewLine(line: line)
                }
                HStack {
                    if !inInspector { Button(CalendarWords.more) { events.moreNew() } }
                    Spacer()
                    Button(card.button) { events.make() }
                        .keyboardShortcut(.defaultAction)
                        .disabled(card.refused != nil)
                        .accessibilityLabel(card.buttonSaid.isEmpty ? card.button : card.buttonSaid)
                }
            }
        }
        .padding(14)
        .frame(width: inInspector ? nil : 340, alignment: .leading)
        .frame(maxWidth: inInspector ? .infinity : nil, alignment: .leading)
        .onAppear { focused = true }
        .onExitCommand { events.dismissNew() }
        .editingHoldsRestart()
    }
}

private struct NewLine: View {
    let line: PaneGroup

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: symbol).foregroundStyle(.secondary).frame(width: 16)
            VStack(alignment: .leading, spacing: 1) {
                if !line.text.isEmpty { Text(line.text).font(.callout) }
                ForEach(line.people, id: \.email) { person in
                    Text(person.second.isEmpty ? person.name : "\(person.name) · \(person.second)").font(.callout)
                }
                if let under = line.under, !under.isEmpty { Text(under).font(.caption).foregroundStyle(.secondary) }
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel(line.spoken.isEmpty ? [line.heading, line.text, line.under ?? ""].filter { !$0.isEmpty }.joined(separator: ", ") : line.spoken)
    }

    /// The line's symbol, by the core's group.
    private var symbol: String {
        switch line.group {
        case "when": "clock"
        case "repeat": "repeat"
        case "people": "person.2"
        case "reminders": "bell"
        case "calendar": "calendar"
        case "meet": "video"
        case "place": "mappin.and.ellipse"
        default: "circle"
        }
    }
}

/// The new event's card as a popover from a place in the grid (a drag or a double click over empty time).
@MainActor
enum NewEventPopover {
    private static var shown: NSPopover?
    private static let closing = Closing()

    static func show(from view: NSView, at rect: NSRect) {
        shown?.close()
        let popover = NSPopover()
        popover.behavior = .transient
        popover.delegate = closing
        popover.contentViewController = NSHostingController(rootView: NewEventCard())
        popover.show(relativeTo: rect, of: view, preferredEdge: .maxX)
        shown = popover
    }

    static func close() {
        shown?.close()
        shown = nil
    }

    private final class Closing: NSObject, NSPopoverDelegate {
        func popoverDidClose(_ notification: Notification) {
            MainActor.assumeIsolated {
                NewEventPopover.shown = nil
                if EventModel.shared.newShown { EventModel.shared.dismissNew() }
            }
        }
    }
}
#endif
