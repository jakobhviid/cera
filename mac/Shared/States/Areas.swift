// Moving between a window's areas by keyboard (DESIGN.md, "Moving between the areas"; docs/design/mac-revamp.md): Tab
// and Shift+Tab move between the areas, the arrows pick inside one, Return acts; Tab stops only at the areas, never at a
// toolbar's button; an area hidden is skipped; inside a text field, the composer, a form, a popover or a dialog Tab
// keeps its own meaning. A window marks its areas with `.area(_:order:focus:)`; one keyboard watcher per app applies
// AreaOrder's rule to the key window. For FM1 (Mail) and FM2 (Calendar, Contacts) to use in their windows.
#if !CERA_CORE
import AppKit
import SwiftUI

extension View {
    /// Marks this view as one of its window's areas, `order` its place in Tab's round (the sidebar first). `focus` gives
    /// it the focus where the system cannot find a view to take it by itself (a SwiftUI view focused by a `FocusState`);
    /// without it the view under the area's middle that accepts the focus takes it (a list's table, a web view).
    func area(_ name: String, order: Int, focus: (@MainActor () -> Void)? = nil) -> some View {
        background(AreaMark(name: name, order: order, focus: focus))
    }
}

@MainActor
final class Areas {
    static let shared = Areas()

    private final class Weak {
        weak var mark: AreaMarkView?
        init(_ mark: AreaMarkView) { self.mark = mark }
    }

    private var marks: [Weak] = []
    /// The area the focus was last in, by window, for Tab from outside every area.
    private var last: [ObjectIdentifier: String] = [:]
    private var monitor: Any?

    fileprivate func add(_ mark: AreaMarkView) {
        marks.removeAll { $0.mark == nil || $0.mark === mark }
        marks.append(Weak(mark))
        guard monitor == nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            MainActor.assumeIsolated { Areas.shared.tabbed(event) } ? nil : event
        }
    }

    /// The focus into the area named, in `window` (a window opens with the focus in its list).
    func focus(_ name: String, in window: NSWindow?) {
        guard let window, let mark = areas(of: window).first(where: { $0.name == name }) else { return }
        give(mark, in: window)
    }

    /// The window's areas in their order.
    private func areas(of window: NSWindow) -> [AreaMarkView] {
        marks.compactMap(\.mark).filter { $0.window === window }.sorted { $0.order < $1.order }
    }

    /// Tab or Shift+Tab in a window with areas, the focus in one of them or on no text: the next area takes it.
    private func tabbed(_ event: NSEvent) -> Bool {
        guard event.keyCode == 48, let window = event.window, window.isKeyWindow, window.attachedSheet == nil else { return false }
        let held = event.modifierFlags.intersection([.command, .control, .option, .shift])
        guard held.isEmpty || held == .shift else { return false }
        let areas = areas(of: window)
        guard !areas.isEmpty else { return false }
        // Text being typed keeps Tab (a field, the composer, a form's field).
        if let text = window.firstResponder as? NSTextView, text.isEditable || text.isFieldEditor { return false }
        let current = areas.firstIndex { $0.holds(window.firstResponder) }
        let lastIndex = last[ObjectIdentifier(window)].flatMap { name in areas.firstIndex { $0.name == name } }
        guard let next = AreaOrder.next(inSight: areas.map(\.inSight), current: current, last: lastIndex, forward: held.isEmpty) else {
            return true
        }
        give(areas[next], in: window)
        return true
    }

    private func give(_ mark: AreaMarkView, in window: NSWindow) {
        last[ObjectIdentifier(window)] = mark.name
        if let focus = mark.focus {
            focus()
        } else if let target = mark.target() {
            window.makeFirstResponder(target)
        }
    }
}

private struct AreaMark: NSViewRepresentable {
    let name: String
    let order: Int
    let focus: (@MainActor () -> Void)?

    func makeNSView(context: Context) -> AreaMarkView {
        let view = AreaMarkView()
        update(view)
        return view
    }

    func updateNSView(_ view: AreaMarkView, context: Context) { update(view) }

    private func update(_ view: AreaMarkView) {
        view.name = name
        view.order = order
        view.focus = focus
    }
}

/// An area's mark: a view under the area's content, as large as it, that takes no clicks.
final class AreaMarkView: NSView {
    var name = ""
    var order = 0
    var focus: (@MainActor () -> Void)?

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if window != nil { Areas.shared.add(self) }
    }

    /// In sight: in a window, not hidden, and of some size (a sidebar folded away is none).
    var inSight: Bool {
        window != nil && !isHiddenOrHasHiddenAncestor && bounds.width > 1 && bounds.height > 1 && !visibleRect.isEmpty
    }

    /// Its place in the window's coordinates.
    private var place: NSRect { convert(bounds, to: nil) }

    /// Whether the focus is in this area: the view holding it lies inside it.
    func holds(_ responder: NSResponder?) -> Bool {
        guard let view = responder as? NSView, view.window === window else { return false }
        let rect = view.convert(view.bounds, to: nil)
        return place.contains(NSPoint(x: rect.midX, y: rect.midY))
    }

    /// The view that takes the focus for this area: the one under its middle that accepts it, inside it.
    func target() -> NSView? {
        guard let content = window?.contentView else { return nil }
        let middle = NSPoint(x: place.midX, y: place.midY)
        var view = content.hitTest(content.convert(middle, from: nil))
        while let candidate = view {
            if candidate.acceptsFirstResponder, holds(candidate) { return candidate }
            view = candidate.superview
        }
        return nil
    }
}
#endif
