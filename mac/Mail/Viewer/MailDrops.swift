// Mail's rows dropped on a row of the sidebar (docs/design/drag-and-drop.md, section 2), as GNOME's sidebar takes them
// (linux/cera/src/drag.rs): a folder or Inbox, Archive, Spam or Trash moves them, a label adds itself, Starred stars
// them, ⌥ and ⌘ read at the drop. What a drop means, every refusal's words and the doing are the core's
// (`cera_core::drag::answer`, `cera_core::remote::drag`): this outlines the row while the core says a drop does something,
// shows its words in the window's passing line, and hands the drop over. Proton is asked what Move to… asks.
#if CERA_MAIL
import CeraClientBridge
import SwiftUI

/// A sidebar row as a target for Mail's rows.
struct RowsDrop: ViewModifier {
    let key: String
    let actions: PlaceActions
    @State private var targeted = false

    func body(content: Content) -> some View {
        content
            .background {
                if targeted { RoundedRectangle(cornerRadius: 5).stroke(Color.accentColor, lineWidth: 2).padding(-2) }
            }
            .onDrop(of: [.ceraItems], delegate: CeraItemsDrop(onto: .place(key: key), targeted: $targeted) { carried, modifier in
                Task { @MainActor in
                    guard let filed = await CeraDrag.shared.drop(carried, onto: .place(key: key), modifier: modifier),
                          case .dropped(let then) = filed.answer, case .done(let said) = then else { return }
                    actions.said(dropped: said)
                    NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested,
                                         userInfo: [.announcement: said, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
                }
            })
    }
}
#endif
