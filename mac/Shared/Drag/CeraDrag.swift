// Drag and drop between Cera's apps and out to others (docs/design/drag-and-drop.md, sections 1, 4, 8 and 11), on the
// core's answers (cera_wire::drag, cera_core::remote::drag): what a drag carries in Cera's own pasteboard type (an
// item's kind, account and key, the core's strings put down and handed back as they are, never read here), the files
// it gives other apps, named by the core and written only when an app asks for them, and what Cera's items mean over
// a target and dropped on it, in the core's words. Nothing here decides.
//
// Out to other apps: a file promise (`NSFilePromiseProvider`) where AppKit draws the drag (Mail's list, Calendar's grid),
// so the file is written straight to where it is dropped, never staged; SwiftUI's lists give an item provider whose
// file is written, when asked, into the app's own private temporary folder (`staging`), emptied at the next drag and at
// quit, as Quick Look's files are (ARCHITECTURE.md, "The Mac"). The sandbox grants the promise's destination and the
// files dropped in.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import SwiftUI
import UniformTypeIdentifiers

extension UTType {
    /// Cera's own type between its apps, declared in each app's Info.plist (`cera_wire::drag::ITEMS_TYPE`).
    static let ceraItems = UTType(exportedAs: "dev.hviid.cera.items")
}

extension NSPasteboard.PasteboardType {
    static let ceraItems = NSPasteboard.PasteboardType(UTType.ceraItems.identifier)
}

/// What a drag begun carries and gives, as the core said it.
struct DragOut {
    let kind: DragKind
    let keys: [String]
    let carried: [String]
    let files: [String]
    let text: String
    let title: String
    let badge: String?
    /// Why it does not go out of Cera (an expiring message, a draft); it still carries Cera's items.
    let refused: String?
}

@MainActor
@Observable
final class CeraDrag {
    static let shared = CeraDrag()

    /// What the target under a drag says it would do, or why not: the window's passing line while the drag hovers.
    private(set) var hint: (words: String, refused: Bool)?

    /// Where Calendar's grid would put the event a drop of contacts makes, while they hover over it: the core's answer,
    /// drawn as a ghost (`start` and `end` as `YYYY-MM-DDTHH:MM`, a day alone when `allDay`).
    private(set) var ghost: (start: String, end: String, allDay: Bool)?

    /// The core's answer for a drag of `keys` beginning now, waited for here since AppKit asks as the drag begins;
    /// none where nothing is to be dragged.
    /// The writers of the drag under way, kept until it ends: a file promise answers only while it lives.
    @ObservationIgnored var writing: [NSPasteboardWriting] = []

    static func out(_ kind: DragKind, keys: [String]) -> DragOut? {
        guard !keys.isEmpty, let client = ClientModel.shared.client else { return nil }
        let filed = client.dragNow(request: .out(kind: kind, keys: keys))
        guard case .out(let carried, let files, let text, let title, let badge, let refused) = filed.answer else { return nil }
        return DragOut(kind: kind, keys: keys, carried: carried, files: files, text: text, title: title, badge: badge,
                       refused: refused)
    }

    /// The pasteboard's writers for `out` in an AppKit drag: a file promise for each file the core named, the first
    /// also carrying the text, each one of Cera's items where there is one; items with Cera's items alone after them.
    static func writers(_ out: DragOut) -> [NSPasteboardWriting] {
        let count = max(out.files.count, out.carried.count, 1)
        return (0..<count).map { index in
            let carried = index < out.carried.count ? out.carried[index] : nil
            let text = index == 0 && !out.text.isEmpty ? out.text : nil
            if index < out.files.count {
                return CeraPromise(out: out, index: index, carried: carried, text: text)
            }
            let item = NSPasteboardItem()
            if let carried { item.setString(carried, forType: .ceraItems) }
            if let text { item.setString(text, forType: .string) }
            return item
        }
    }

    /// `out` as one item provider, for SwiftUI's drags: Cera's items (one to a line), the text, and the first file
    /// written into `staging` when an app asks for it.
    static func provider(_ out: DragOut, type: UTType) -> NSItemProvider {
        let provider = NSItemProvider()
        let carried = out.carried.joined(separator: "\n")
        provider.suggestedName = out.title
        if let name = out.files.first {
            let (kind, keys) = (out.kind, out.keys)
            // A type that is data: Finder writes a file only for one (an email message alone is not).
            let filed = UTType(filenameExtension: (name as NSString).pathExtension, conformingTo: .data) ?? type
            // The type adds its extension to the suggested name: the name without it, or it comes twice.
            provider.suggestedName = filed.preferredFilenameExtension == (name as NSString).pathExtension ? (name as NSString).deletingPathExtension : name
            provider.registerFileRepresentation(forTypeIdentifier: filed.identifier, fileOptions: [], visibility: .all) { handler in
                let done = Handed(handler)
                Task { @MainActor in
                    do { done.value(try await staged(kind, keys: keys, index: 0, name: name), false, nil) } catch { done.value(nil, false, error) }
                }
                return nil
            }
        }
        if !out.text.isEmpty {
            let text = out.text
            provider.registerDataRepresentation(forTypeIdentifier: UTType.utf8PlainText.identifier, visibility: .all) { done in
                done(Data(text.utf8), nil)
                return nil
            }
        }
        // Last: an app that takes the first type it can write (Finder on the desktop) takes the file, never Cera's item,
        // which only Cera's own apps ask for by name.
        provider.registerDataRepresentation(forTypeIdentifier: UTType.ceraItems.identifier, visibility: .all) { done in
            done(Data(carried.utf8), nil)
            return nil
        }
        return provider
    }

    /// The file `index` of a drag out, as the core makes it when an app asks.
    static func file(_ kind: DragKind, keys: [String], index: Int) async throws -> Data {
        guard let client = ClientModel.shared.client else { throw DragFailed(words: "Cera's core is not running") }
        let filed = await client.drag(request: .file(kind: kind, keys: keys, index: UInt32(index)))
        switch filed.answer {
        case .file: return filed.file
        case .refused(let words): throw DragFailed(words: words)
        default: throw DragFailed(words: "Nothing was given")
        }
    }

    /// The app's own private folder for a file SwiftUI's drag hands over: emptied at each drag and at quit.
    static var staging: URL {
        FileManager.default.temporaryDirectory.appendingPathComponent("drag", isDirectory: true)
    }

    static func clearStaging() {
        try? FileManager.default.removeItem(at: staging)
    }

    private static func staged(_ kind: DragKind, keys: [String], index: Int, name: String) async throws -> URL {
        let data = try await file(kind, keys: keys, index: index)
        clearStaging()
        let folder = staging.appendingPathComponent(UUID().uuidString, isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true,
                                                attributes: [.posixPermissions: 0o700])
        let url = folder.appendingPathComponent(name)
        try data.write(to: url, options: [.atomic, .completeFileProtection])
        return url
    }

    // MARK: Drops

    /// Cera's items on `pasteboard`, as a drag of Cera's put them there; none for anything else.
    static func carried(on pasteboard: NSPasteboard) -> [String] {
        (pasteboard.pasteboardItems ?? []).flatMap { item -> [String] in
            guard let text = item.string(forType: .ceraItems) ?? item.data(forType: .ceraItems).flatMap({ String(data: $0, encoding: .utf8) })
            else { return [] }
            return text.split(separator: "\n").map(String.init)
        }
    }

    /// Cera's items among SwiftUI's dropped item providers.
    static func carried(in providers: [NSItemProvider]) async -> [String] {
        var found: [String] = []
        for provider in providers where provider.hasItemConformingToTypeIdentifier(UTType.ceraItems.identifier) {
            let text: String? = await withCheckedContinuation { done in
                _ = provider.loadDataRepresentation(forTypeIdentifier: UTType.ceraItems.identifier) { data, _ in
                    done.resume(returning: data.flatMap { String(data: $0, encoding: .utf8) })
                }
            }
            found += (text ?? "").split(separator: "\n").map(String.init)
        }
        // SwiftUI hands a drag that began in AppKit (a table's rows, a file promise) as a provider with no types of its own
        // (seen on the Mail list's drag): the drag's pasteboard has them.
        if found.isEmpty { found = carried(on: NSPasteboard(name: .drag)) }
        return found
    }

    /// The key held now, said as one word for the core to read (docs/design/drag-and-drop.md, rule 2): ⌥ copies, ⌘
    /// moves. Read from the keyboard's state, since neither AppKit nor SwiftUI says it of a drop in a view of SwiftUI's.
    static func modifier() -> DragModifier {
        let held = NSEvent.modifierFlags
        if held.contains(.option) { return .copy }
        if held.contains(.command) { return .move }
        return .plain
    }

    /// What Cera's items `carried` would do dropped on `onto` with `modifier` held, in the core's words, shown as the
    /// passing line; the operation AppKit shows on the pointer: a copy where ⌥ is held or the target copies (`copies`), else
    /// a move.
    func over(_ carried: [String], onto: DropOnto, modifier: DragModifier = CeraDrag.modifier(), copies: Bool = true) -> NSDragOperation {
        guard !carried.isEmpty, let client = ClientModel.shared.client else { return [] }
        let filed = client.dragNow(request: .over(carried: carried, onto: onto, modifier: modifier))
        var (words, refused) = ("", true)
        switch filed.answer {
        case .over(let said, let no):
            (words, refused) = (said, no)
            ghost = nil
        case .ghost(let said, let start, let end, let allDay):
            (words, refused) = (said, false)
            ghost = (start, end, allDay)
        default:
            hint = nil
            ghost = nil
            return []
        }
        if hint?.words != words || hint?.refused != refused {
            NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested,
                                 userInfo: [.announcement: words, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
        }
        hint = (words, refused)
        return refused ? [] : Self.operation(modifier, copies: copies)
    }

    /// What the pointer shows for an accepted drop.
    static func operation(_ modifier: DragModifier, copies: Bool) -> NSDragOperation {
        copies || modifier == .copy ? .copy : .move
    }

    /// Files from other apps, `names` their file names, hovering over `onto` in Calendar or Contacts: what the core says
    /// they would do, or why not, as the passing line.
    func files(_ names: [String], onto: FilesOnto) -> NSDragOperation {
        guard !names.isEmpty, let client = ClientModel.shared.client else { return [] }
        let filed = client.dragNow(request: .files(names: names, onto: onto))
        guard case .over(let words, let refused) = filed.answer else {
            hint = nil
            return []
        }
        if hint?.words != words || hint?.refused != refused {
            NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested,
                                 userInfo: [.announcement: words, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
        }
        hint = (words, refused)
        return refused ? [] : .copy
    }

    /// The names of the files on `pasteboard`.
    static func fileNames(on pasteboard: NSPasteboard) -> [String] {
        (pasteboard.readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []).map(\.lastPathComponent)
    }

    /// The names of the files among SwiftUI's dropped item providers, as they hover (a provider's suggested name).
    static func fileNames(in providers: [NSItemProvider]) async -> [String] {
        var names: [String] = []
        for provider in providers where provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier) {
            let url: URL? = await withCheckedContinuation { done in
                _ = provider.loadObject(ofClass: NSURL.self) { object, _ in done.resume(returning: (object as? NSURL) as URL?) }
            }
            if let url { names.append(url.lastPathComponent) }
        }
        return names
    }

    /// The drag left the target, or ended.
    func left() {
        hint = nil
        ghost = nil
        hovering = nil
        loading?.cancel()
    }

    // MARK: Hovering in SwiftUI's drops

    /// What hovers over a SwiftUI target: Cera's items as loaded once the drag entered it, and the modifier they were
    /// last asked with, so the core is asked again only when the target or the key held changes.
    @ObservationIgnored private var hovering: (carried: [String], modifier: DragModifier)?
    @ObservationIgnored private var loading: Task<Void, Never>?

    /// A drag entered a SwiftUI target: the items loaded, then the core asked what a drop there would do.
    func enter(_ providers: [NSItemProvider], onto: DropOnto, copies: Bool, accepts: @escaping (Bool) -> Void = { _ in }) {
        loading?.cancel()
        hovering = nil
        accepting = accepts
        loading = Task { @MainActor in
            let carried = await Self.carried(in: providers)
            guard !Task.isCancelled, !carried.isEmpty else { return }
            let modifier = Self.modifier()
            hovering = (carried, modifier)
            accepts(!over(carried, onto: onto, modifier: modifier, copies: copies).isEmpty)
        }
    }

    @ObservationIgnored private var accepting: ((Bool) -> Void)?

    /// The drag moved over the target: asked again where the key held has changed.
    func updated(onto: DropOnto, copies: Bool) {
        guard let held = hovering, Self.modifier() != held.modifier else { return }
        let modifier = Self.modifier()
        hovering = (held.carried, modifier)
        accepting?(!over(held.carried, onto: onto, modifier: modifier, copies: copies).isEmpty)
    }

    /// What SwiftUI's drop proposal is while the core's answer is awaited or known.
    func proposal(copies: Bool) -> DropProposal {
        if hint?.refused == true { return DropProposal(operation: .forbidden) }
        return DropProposal(operation: Self.modifier() == .copy || copies ? .copy : .move)
    }

    /// Cera's items `carried` dropped on `onto` with `modifier` held: the core's answer, a file's bytes with it.
    func drop(_ carried: [String], onto: DropOnto, modifier: DragModifier = CeraDrag.modifier()) async -> DragFiled? {
        hint = nil
        guard let client = ClientModel.shared.client else { return nil }
        let filed = await client.drag(request: .drop(carried: carried, onto: onto, modifier: modifier))
        if case .refused(let words) = filed.answer {
            hint = (words, true)
            return nil
        }
        return filed
    }
}

/// A drag's image for SwiftUI's drags (the system's own stack draws AppKit's): the first item's name in a small card and
/// the count beside it where there are more, as the core words them (`DragOut.title`, `DragOut.badge`).
struct DragCard: View {
    let title: String
    let badge: String?

    var body: some View {
        HStack(spacing: 6) {
            Text(title).lineLimit(1)
            if let badge {
                Text(badge)
                    .font(.caption.weight(.bold))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 1)
                    .background(Color.red, in: Capsule())
                    .foregroundStyle(.white)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8))
    }
}

/// A target in SwiftUI for Cera's items: outlined while they hover where the core says a drop would do something, its words
/// in the window's passing line, the key held (⌥, ⌘) read again as it changes, and what is dropped handed on with the key
/// held at the drop. What a drop means is the core's.
struct CeraItemsDrop: DropDelegate {
    let onto: DropOnto
    /// A plain drop copies (a composer, a contact's invitation) rather than moves (a place, a calendar).
    var copies = false
    @Binding var targeted: Bool
    let dropped: @MainActor ([String], DragModifier) -> Void

    func validateDrop(info: DropInfo) -> Bool { info.hasItemsConforming(to: [.ceraItems]) }

    func dropEntered(info: DropInfo) {
        // Outlined only once the core says a drop here does something, never while it refuses.
        let targeted = $targeted
        CeraDrag.shared.enter(info.itemProviders(for: [.ceraItems]), onto: onto, copies: copies) { targeted.wrappedValue = $0 }
    }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        CeraDrag.shared.updated(onto: onto, copies: copies)
        return CeraDrag.shared.proposal(copies: copies)
    }

    func dropExited(info: DropInfo) {
        targeted = false
        CeraDrag.shared.left()
    }

    func performDrop(info: DropInfo) -> Bool {
        targeted = false
        let modifier = CeraDrag.modifier()
        let providers = info.itemProviders(for: [.ceraItems])
        let hint = CeraDrag.shared.hint
        CeraDrag.shared.left()
        if hint?.refused == true { return false }
        let dropped = dropped
        Task { @MainActor in
            let carried = await CeraDrag.carried(in: providers)
            if !carried.isEmpty { dropped(carried, modifier) }
        }
        return true
    }
}

/// Spring-loading (docs/design/drag-and-drop.md, rule 4): a drag held over a control for the system's spring-loading
/// delay does the control's act, and again each delay it stays, so the drag goes on there (Calendar's ‹ ›, its view
/// control, a day of the mini month). It takes no drop.
@MainActor
final class Spring {
    private var task: Task<Void, Never>?
    private var held: AnyHashable?

    /// The system's delay (`com.apple.springing.delay`, Finder's and the Dock's), half a second where none is set.
    static var delay: Duration {
        let set = UserDefaults.standard.double(forKey: "com.apple.springing.delay")
        return .milliseconds(Int((set > 0 ? set : 0.5) * 1000))
    }

    /// Holds over `key`: the act comes after the delay, and each delay the drag stays; a different key starts again.
    func hold(_ key: AnyHashable, _ act: @escaping @MainActor () -> Void) {
        guard held != key else { return }
        release()
        held = key
        task = Task { @MainActor in
            while !Task.isCancelled {
                try? await Task.sleep(for: Self.delay)
                guard !Task.isCancelled else { return }
                act()
            }
        }
    }

    func release() {
        task?.cancel()
        task = nil
        held = nil
    }
}

private struct SpringDrop: DropDelegate {
    let spring: Spring
    let size: CGSize
    /// The act for the pointer at a point of a control `size` large, by what it is over (a segment, a day); none where
    /// nothing.
    let at: (CGPoint, CGSize) -> (key: AnyHashable, act: @MainActor () -> Void)?

    func validateDrop(info: DropInfo) -> Bool { info.hasItemsConforming(to: [.ceraItems, .fileURL]) }

    func dropUpdated(info: DropInfo) -> DropProposal? {
        if let spot = at(info.location, size) { spring.hold(spot.key, spot.act) } else { spring.release() }
        return DropProposal(operation: .cancel)
    }

    func dropExited(info: DropInfo) { spring.release() }

    func performDrop(info: DropInfo) -> Bool {
        spring.release()
        return false
    }
}

extension View {
    /// Springs `act` while a drag is held over this control.
    func springLoaded(_ act: @escaping @MainActor () -> Void) -> some View {
        modifier(SpringLoaded(at: { _, _ in (key: 0 as AnyHashable, act: act) }))
    }

    /// Springs the act of the segment under the pointer, of `count` of equal width (the view control's).
    func springLoaded(in count: Int, _ act: @escaping @MainActor (Int) -> Void) -> some View {
        modifier(SpringLoaded(at: { point, size in
            guard size.width > 0 else { return nil }
            let index = max(0, min(count - 1, Int(point.x / size.width * CGFloat(count))))
            return (key: index as AnyHashable, act: { act(index) })
        }))
    }
}

private struct SpringLoaded: ViewModifier {
    let at: (CGPoint, CGSize) -> (key: AnyHashable, act: @MainActor () -> Void)?
    @State private var spring = Spring()
    @State private var size = CGSize.zero

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGSize.self, of: { $0.size }) { size = $0 }
            .onDrop(of: [.ceraItems, .fileURL], delegate: SpringDrop(spring: spring, size: size, at: at))
    }
}

/// A completion handler AppKit gives, handed to the main actor that calls it once.
struct Handed<T>: @unchecked Sendable {
    let value: T
    init(_ value: T) { self.value = value }
}

/// A file the core would not give, in its words.
struct DragFailed: LocalizedError {
    let words: String
    var errorDescription: String? { words }
}

/// One file of a drag out as a file promise, written where it is dropped when the receiving app asks; it carries one of
/// Cera's items and the text too, where it has them.
final class CeraPromise: NSFilePromiseProvider, NSFilePromiseProviderDelegate {
    private let kind: DragKind
    private let keys: [String]
    private let index: Int
    private let name: String
    private let carried: String?
    private let text: String?

    @MainActor
    init(out: DragOut, index: Int, carried: String?, text: String?) {
        kind = out.kind
        keys = out.keys
        self.index = index
        name = out.files[index]
        self.carried = carried
        self.text = text
        super.init()
        let type = UTType(filenameExtension: (out.files[index] as NSString).pathExtension, conformingTo: .data) ?? .data
        fileType = type.identifier
        delegate = self
    }

    override func writableTypes(for pasteboard: NSPasteboard) -> [NSPasteboard.PasteboardType] {
        var types = super.writableTypes(for: pasteboard)
        if carried != nil { types.append(.ceraItems) }
        if text != nil { types.append(.string) }
        return types
    }

    override func pasteboardPropertyList(forType type: NSPasteboard.PasteboardType) -> Any? {
        switch type {
        // Data, never a String: a String property list for a type of one's own reaches the pasteboard serialised.
        case .ceraItems: carried.map { Data($0.utf8) }
        case .string: text
        default: super.pasteboardPropertyList(forType: type)
        }
    }

    func filePromiseProvider(_ provider: NSFilePromiseProvider, fileNameForType fileType: String) -> String { name }

    func filePromiseProvider(_ provider: NSFilePromiseProvider, writePromiseTo url: URL,
                             completionHandler: @escaping (Error?) -> Void) {
        let (kind, keys, index) = (kind, keys, index)
        let done = Handed(completionHandler)
        Task { @MainActor in
            ClientModel.shared.note("drag: a file is asked for, \(url.lastPathComponent)")
            do {
                let data = try await CeraDrag.file(kind, keys: keys, index: index)
                try data.write(to: url, options: .atomic)
                ClientModel.shared.note("drag: a file written, \(data.count) bytes")
                done.value(nil)
            } catch {
                ClientModel.shared.note("drag: the file could not be given: \(error.localizedDescription)")
                done.value(error)
            }
        }
    }
}

/// The passing line a window shows while Cera's items hover over a target in it: what the drop would do, or why not.
struct DragHintLine: View {
    private var drag = CeraDrag.shared

    var body: some View {
        if let hint = drag.hint {
            Label(hint.words, systemImage: hint.refused ? "nosign" : "arrow.down.doc")
                .font(.callout)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(.regularMaterial, in: Capsule())
                .foregroundStyle(hint.refused ? AnyShapeStyle(.red) : AnyShapeStyle(.primary))
                .padding(8)
                .allowsHitTesting(false)
                .transition(.opacity)
        }
    }
}
#endif
