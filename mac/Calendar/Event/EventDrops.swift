// Contacts dropped on the event's Add People (docs/design/drag-and-drop.md, section 4), as GNOME's event pane takes them
// (linux/cera/src/calendar/people.rs): they are invited as the addresses typed there are (`EventEdit::AddPeople`), which
// holds an event that repeats or has people until the card leaves it, or makes the change at once. Whether they may be
// invited (only the organiser invites; not one already invited; one with no address) and the words while they hover are
// the core's (`cera_core::remote::drag`): this outlines the field and hands the drop over.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

/// Add People as a target for contacts.
struct PeopleDrop: ViewModifier {
    let events: EventModel
    @State private var targeted = false

    func body(content: Content) -> some View {
        content
            .overlay { if targeted { RoundedRectangle(cornerRadius: 5).stroke(Color.accentColor, lineWidth: 2) } }
            .onDrop(of: [.ceraItems], delegate: CeraItemsDrop(onto: .addPeople(key: events.paneKey ?? ""), copies: true, targeted: $targeted) { carried, modifier in
                Task { @MainActor in
                    guard let key = events.paneKey,
                          let filed = await CeraDrag.shared.drop(carried, onto: .addPeople(key: key), modifier: modifier),
                          case .dropped(let then) = filed.answer, case .people(let text) = then else { return }
                    events.edit(.addPeople(text: text))
                }
            })
    }
}
#endif
