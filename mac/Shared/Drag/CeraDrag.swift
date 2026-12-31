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
        provider.registerDataRepresentation(forTypeIdentifier: UTType.ceraItems.identifier, visibility: .all) { done in
            done(Data(carried.utf8), nil)
            return nil
        }
        if let name = out.files.first {
            provider.suggestedName = name
            let (kind, keys) = (out.kind, out.keys)
            provider.registerFileRepresentation(forTypeIdentifier: type.identifier, fileOptions: [], visibility: .all) { handler in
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
        return found
    }

    /// What Cera's items `carried` would do dropped on `onto`, in the core's words, shown as the passing line; the
    /// operation AppKit shows on the pointer.
    func over(_ carried: [String], onto: DropOnto) -> NSDragOperation {
        guard !carried.isEmpty, let client = ClientModel.shared.client else { return [] }
        let filed = client.dragNow(request: .over(carried: carried, onto: onto))
        guard case .over(let words, let refused) = filed.answer else {
            hint = nil
            return []
        }
        hint = (words, refused)
        NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested,
                             userInfo: [.announcement: words, .priority: NSAccessibilityPriorityLevel.medium.rawValue])
        return refused ? [] : .copy
    }

    /// The drag left the target, or ended.
    func left() {
        hint = nil
    }

    /// Cera's items `carried` dropped on `onto`: the core's answer, a file's bytes with it.
    func drop(_ carried: [String], onto: DropOnto) async -> DragFiled? {
        hint = nil
        guard let client = ClientModel.shared.client else { return nil }
        let filed = await client.drag(request: .drop(carried: carried, onto: onto))
        if case .refused(let words) = filed.answer {
            hint = (words, true)
            return nil
        }
        return filed
    }
}

/// A completion handler AppKit gives, handed to the main actor that calls it once.
private struct Handed<T>: @unchecked Sendable {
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
        let type = UTType(filenameExtension: (out.files[index] as NSString).pathExtension) ?? .data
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
            do {
                let data = try await CeraDrag.file(kind, keys: keys, index: index)
                try data.write(to: url, options: .atomic)
                done.value(nil)
            } catch {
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
