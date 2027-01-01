// A drag out begun by AppKit from a SwiftUI view (docs/design/drag-and-drop.md, sections 1 and 8): an `NSDraggingSource` with
// `NSPasteboardItem`s, as the Mail list's table drags, never SwiftUI's `onDrag` (whose item provider AppKit turns into a
// file promise receiver on a drop in the same process, and asserts in `NSFilePromiseReceiver.m:300`). What the drag
// carries, gives and says is the core's (`CeraDrag.out`); this only begins it where the pointer has been dragged.
#if !CERA_CORE
import AppKit
import SwiftUI

extension View {
    /// Begins a drag of what `begin` says (the core's answer for the drag, none where nothing is dragged) once the pointer
    /// has moved a few points from a press on this view. Presses, clicks and menus go on to the view as they were: the
    /// view is watched, not covered.
    func dragSource(_ begin: @escaping @MainActor () -> DragOut?) -> some View {
        overlay(DragSource(begin: begin))
    }
}

private struct DragSource: NSViewRepresentable {
    let begin: @MainActor () -> DragOut?

    func makeNSView(context: Context) -> DragSourceView {
        let view = DragSourceView()
        view.begin = begin
        return view
    }

    func updateNSView(_ view: DragSourceView, context: Context) {
        view.begin = begin
    }
}

/// A view that covers what it watches and takes no event: a local monitor sees the press inside it and the drag that
/// follows, and the drag session begins from the first such drag. Dragging is a few points of pointer travel, as the
/// system's own views' is.
final class DragSourceView: NSView, NSDraggingSource {
    var begin: (@MainActor () -> DragOut?)?
    nonisolated(unsafe) private var monitor: Any?
    private var pressed: NSPoint?
    private var dragging = false

    override func hitTest(_ point: NSPoint) -> NSView? { nil }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
        guard window != nil else { return }
        monitor = NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .leftMouseDragged, .leftMouseUp]) { [weak self] event in
            MainActor.assumeIsolated { self?.watch(event) }
            return event
        }
    }

    deinit {
        if let monitor { NSEvent.removeMonitor(monitor) }
    }

    private func watch(_ event: NSEvent) {
        guard event.window === window else { return }
        switch event.type {
        case .leftMouseDown:
            let point = convert(event.locationInWindow, from: nil)
            pressed = bounds.contains(point) && !isHiddenOrHasHiddenAncestor ? event.locationInWindow : nil
            dragging = false
        case .leftMouseDragged:
            guard let pressed, !dragging else { return }
            let here = event.locationInWindow
            guard hypot(here.x - pressed.x, here.y - pressed.y) >= 4 else { return }
            dragging = true
            start(with: event, from: pressed)
        default:
            pressed = nil
            dragging = false
        }
    }

    @MainActor
    private func start(with event: NSEvent, from origin: NSPoint) {
        guard let out = begin?() else { return }
        // Kept until the next drag or the quit: an app the files were dropped on may ask for them after the drag ends.
        let writers = CeraDrag.writers(out)
        CeraDrag.shared.writing = writers
        let image = Self.image(out)
        let at = convert(origin, from: nil)
        let items = writers.map { writer -> NSDraggingItem in
            let item = NSDraggingItem(pasteboardWriter: writer)
            item.setDraggingFrame(NSRect(x: at.x - image.size.width / 2, y: at.y - image.size.height / 2,
                                         width: image.size.width, height: image.size.height), contents: image)
            return item
        }
        beginDraggingSession(with: items, event: event, source: self)
    }

    /// The drag's image: the first item's name in a capsule, and the count beside it where there are more (`DragOut.title`,
    /// `DragOut.badge`, as the core words them).
    private static func image(_ out: DragOut) -> NSImage {
        let text = out.badge.map { "\(out.title)  \($0)" } ?? out.title
        let attributes: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: 12), .foregroundColor: NSColor.labelColor]
        let size = (text as NSString).size(withAttributes: attributes)
        let box = NSSize(width: ceil(size.width) + 20, height: ceil(size.height) + 8)
        return NSImage(size: box, flipped: false) { rect in
            NSColor.controlAccentColor.withAlphaComponent(0.25).setFill()
            NSBezierPath(roundedRect: rect, xRadius: rect.height / 2, yRadius: rect.height / 2).fill()
            (text as NSString).draw(at: NSPoint(x: 10, y: 4), withAttributes: attributes)
            return true
        }
    }

    func draggingSession(_ session: NSDraggingSession, sourceOperationMaskFor context: NSDraggingContext) -> NSDragOperation {
        context == .withinApplication ? [.copy, .move] : .copy
    }

    func draggingSession(_ session: NSDraggingSession, endedAt screenPoint: NSPoint, operation: NSDragOperation) {
        pressed = nil
        dragging = false
    }
}
#endif
