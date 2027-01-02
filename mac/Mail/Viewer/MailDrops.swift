// Mail's rows dropped on a row of the sidebar (docs/design/drag-and-drop.md, section 2), as GNOME's sidebar takes them
// (linux/cera/src/drag.rs): a folder or Inbox, Archive, Spam or Trash moves them, a label adds itself, Starred stars
// them, ⌥ and ⌘ read at the drop. What a drop means, every refusal's words and the doing are the core's
// (`cera_core::drag::answer`, `cera_core::remote::drag`): this outlines the row while the core says a drop does something,
// shows its words in the window's passing line, and hands the drop over. Proton is asked what Move to… asks.
#if CERA_MAIL
import CeraClientBridge
import SwiftUI

/// A pinned row's second kind of drop: a place dragged onto it goes above it (the upper half) or below it (the lower
/// half), and a pinned row dragged the same way is reordered; where, and whether, the core's (`Favorites::place_at`).
struct PinnedAt {
    let index: Int
    let then: @MainActor (String, Int) -> Void
}

/// A sidebar row as a target for Mail's rows, and, for a pinned row, for a place dragged within Pinned. One `onDrop` takes
/// both kinds: two on one row, one for each type, left the place drops unanswered (found with a real drag, W23P2: the
/// row's Mail-rows drop took the place, refused it and pinned nothing).
struct RowsDrop: ViewModifier {
    let key: String
    let actions: PlaceActions
    /// What a drag held over the row does after the system's spring-loading delay: a closed folder or section opens.
    var spring: (() -> Void)? = nil
    /// Set on a pinned row.
    var pinned: PinnedAt? = nil
    @State private var targeted = false
    @State private var springing = Spring()
    @State private var edge: Edge?
    @State private var height: CGFloat = 32

    func body(content: Content) -> some View {
        content
            .background {
                if targeted { RoundedRectangle(cornerRadius: 5).stroke(Color.accentColor, lineWidth: 2).padding(-2) }
            }
            .background(GeometryReader { proxy in Color.clear.onAppear { height = proxy.size.height } })
            .overlay(alignment: edge == .top ? .top : .bottom) {
                if edge != nil { Rectangle().fill(Color.accentColor).frame(height: 2) }
            }
            .onChange(of: targeted) { _, now in
                // Held while the core says a drop here would do something; let go as the drag leaves or drops.
                if now, let spring { springing.hold(key) { spring() } } else { springing.release() }
            }
            .onDrop(of: pinned == nil ? [.ceraItems] : [.ceraItems, PlaceDrag.type], delegate: RowDrop(
                items: CeraItemsDrop(onto: .place(key: key), targeted: $targeted) { carried, modifier in
                    Task { @MainActor in
                        guard let filed = await CeraDrag.shared.drop(carried, onto: .place(key: key), modifier: modifier),
                              case .dropped(let then) = filed.answer, case .done(let said) = then else { return }
                        actions.said(dropped: said)
                        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested,
                                             userInfo: [.announcement: said, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
                    }
                },
                pinned: pinned, height: height, edge: $edge))
    }

    private struct RowDrop: DropDelegate {
        let items: CeraItemsDrop
        let pinned: PinnedAt?
        let height: CGFloat
        @Binding var edge: Edge?

        /// A place (a folder, a label, a pinned row) is carried, not Mail's rows.
        private func place(_ info: DropInfo) -> Bool { pinned != nil && info.hasItemsConforming(to: [PlaceDrag.type]) }

        func validateDrop(info: DropInfo) -> Bool { place(info) || items.validateDrop(info: info) }

        func dropEntered(info: DropInfo) {
            if place(info) { edge = info.location.y < height / 2 ? .top : .bottom } else { items.dropEntered(info: info) }
        }

        func dropUpdated(info: DropInfo) -> DropProposal? {
            guard place(info) else { return items.dropUpdated(info: info) }
            edge = info.location.y < height / 2 ? .top : .bottom
            return DropProposal(operation: .move)
        }

        func dropExited(info: DropInfo) {
            if place(info) { edge = nil } else { items.dropExited(info: info) }
        }

        func performDrop(info: DropInfo) -> Bool {
            guard place(info), let pinned else { return items.performDrop(info: info) }
            let at = info.location.y < height / 2 ? pinned.index : pinned.index + 1
            edge = nil
            let then = pinned.then
            PlaceDrag.first(info.itemProviders(for: [PlaceDrag.type])) { key in then(key, at) }
            return true
        }
    }
}
#endif
