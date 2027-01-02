// The composer's text (docs/design/mac.md, 3.2; ARCHITECTURE.md, "The Mac"): an NSTextView over the core's document
// model, the lines of `cera_core::composer::lines` as the wire carries them (`TextLine`). Each paragraph is a line: a
// paragraph, a list item at a depth with the marker the core counted ("1.", "•") drawn before it, or a kept block (the
// quoted original, the signature) shown as its text and never edited, named by its number in the session. The text
// view keeps the system's features (spelling, substitutions, Writing Tools, Dictation); what crosses back to the core
// is only the lines, never HTML made here.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import SwiftUI

/// The shape of a line, kept on every character of its paragraph; never changed once made.
final class LineShape: NSObject, @unchecked Sendable {
    let kind: String
    let ordered: Bool
    let depth: UInt8
    let quote: UInt8
    let style: String?

    init(kind: String, ordered: Bool = false, depth: UInt8 = 0, quote: UInt8 = 0, style: String? = nil) {
        self.kind = kind
        self.ordered = ordered
        self.depth = depth
        self.quote = quote
        self.style = style
    }

    static let paragraph = LineShape(kind: "paragraph")

    func with(kind: String? = nil, ordered: Bool? = nil, depth: UInt8? = nil) -> LineShape {
        LineShape(kind: kind ?? self.kind, ordered: ordered ?? self.ordered, depth: depth ?? self.depth, quote: quote,
                  style: style)
    }

    override func isEqual(_ object: Any?) -> Bool {
        guard let other = object as? LineShape else { return false }
        return kind == other.kind && ordered == other.ordered && depth == other.depth && quote == other.quote
            && style == other.style
    }

    override var hash: Int { kind.hashValue ^ Int(depth) ^ (Int(quote) << 8) ^ (ordered ? 1 << 16 : 0) }
}

extension NSAttributedString.Key {
    /// The line's shape (LineShape), on every character of its paragraph.
    static let ceraLine = NSAttributedString.Key("ceraLine")
    /// A list item's marker, drawn before it: not the person's text.
    static let ceraMarker = NSAttributedString.Key("ceraMarker")
    /// A picture in the text, by its content ID.
    static let ceraPicture = NSAttributedString.Key("ceraPicture")
}

@MainActor
final class BodyText: NSTextView {
    /// A keystroke changed the text.
    var typed: (@MainActor () -> Void)?
    /// A list changed: its markers are the core's to count again.
    var listsChanged: (@MainActor () -> Void)?
    /// Link… (⌘K), with what is selected.
    var askLink: (@MainActor () -> Void)?
    /// Files or a picture dropped or pasted.
    var dropped: (@MainActor ([URL], Bool) -> Void)?
    /// Cera's items dropped (rows of Cera Mail's list, an event of Cera Calendar's): the drop point is the caret.
    var droppedItems: (@MainActor ([String]) -> Void)?
    /// Escape, with nothing of the composer's own open (a list, a sheet): the model asks the core what it does.
    var escaped: (@MainActor () -> Void)?
    /// The text's height or its width changed: an inline card measures how tall to be.
    var resized: (@MainActor () -> Void)?
    /// The links of the text changed (one made, taken off, or its words changed): the core follows the mentions among
    /// them, putting a person newly mentioned in To (`ComposerRequest.mentions`).
    var linksChanged: (@MainActor () -> Void)?
    /// The list of people under an @mention's "@": the core's rows for what follows it.
    private(set) lazy var mention = MentionController(text: self)
    /// The links the text held at the last change, as words and address, to tell when they changed.
    private var links: [String] = []
    /// The links in a word or a pasted text, from the core (`cera_core::linkify`, Proton's composer's rules): given the
    /// text and a way to hand the answer back.
    var findLinks: (@MainActor (String, @escaping @MainActor ([LinkFound]) -> Void) -> Void)?
    /// A picture of the text not drawn yet, by its content ID: the model reads it from the core (the draft's own copy)
    /// and gives it back through `draw(_:cid:most:)`.
    var needsPicture: (@MainActor (String) -> Void)?
    /// The pictures read, by content ID, scaled to the longest side the core says they show at.
    private var pictures: [String: NSImage] = [:]
    private var asked: Set<String> = []

    static let font = NSFont.systemFont(ofSize: NSFont.systemFontSize + 1)
    static let indent: CGFloat = 26

    init() {
        let storage = NSTextStorage()
        let layout = NSLayoutManager()
        storage.addLayoutManager(layout)
        let container = NSTextContainer(size: NSSize(width: 0, height: CGFloat.greatestFiniteMagnitude))
        container.widthTracksTextView = true
        layout.addTextContainer(container)
        super.init(frame: .zero, textContainer: container)
        isRichText = true
        allowsUndo = true
        isAutomaticSpellingCorrectionEnabled = false
        isContinuousSpellCheckingEnabled = true
        isAutomaticLinkDetectionEnabled = false
        usesFindBar = true
        isVerticallyResizable = true
        autoresizingMask = [.width]
        textContainerInset = NSSize(width: 12, height: 10)
        font = Self.font
        typingAttributes = Self.attributes(.paragraph)
        // A mention is a link to the person, drawn in the accent colour as every link of the text.
        linkTextAttributes = [.foregroundColor: NSColor.controlAccentColor, .underlineStyle: NSUnderlineStyle.single.rawValue]
        setAccessibilityLabel("Message")
    }

    required init?(coder: NSCoder) { fatalError("not from a nib") }
    override init(frame: NSRect, textContainer: NSTextContainer?) { super.init(frame: frame, textContainer: textContainer) }

    // MARK: Lines in, lines out

    /// Shows `lines`, the core's, as the text, its undo forgotten.
    func show(_ lines: [TextLine], plain: Bool) {
        isRichText = !plain
        let text = NSMutableAttributedString()
        for (at, line) in lines.enumerated() {
            if at > 0 { text.append(NSAttributedString(string: "\n", attributes: separator(after: line, in: text))) }
            text.append(Self.attributed(line))
        }
        if lines.isEmpty { text.append(NSAttributedString(string: "", attributes: Self.attributes(.paragraph))) }
        mention.hide()
        textStorage?.setAttributedString(text)
        links = heldLinks()
        undoManager?.removeAllActions()
        typingAttributes = Self.attributes(.paragraph)
        setSelectedRange(NSRange(location: 0, length: 0))
        drawPictures()
        resized?()
    }

    /// Draws every picture of the text that has been read, and asks for the rest once each.
    func drawPictures() {
        guard let storage = textStorage else { return }
        var changed = false
        storage.enumerateAttribute(.ceraPicture, in: NSRange(location: 0, length: storage.length)) { value, range, _ in
            guard let cid = value as? String else { return }
            if let image = pictures[cid], let attachment = storage.attribute(.attachment, at: range.location, effectiveRange: nil) as? NSTextAttachment, attachment.image !== image {
                attachment.image = image
                attachment.bounds = CGRect(origin: .zero, size: image.size)
                storage.edited(.editedAttributes, range: range, changeInLength: 0)
                changed = true
            } else if pictures[cid] == nil, asked.insert(cid).inserted {
                needsPicture?(cid)
            }
        }
        if changed { resized?() }
    }

    /// A picture the core gave: shown at its size, no side longer than `most` points, never scaled up.
    func draw(_ data: Data, cid: String, most: CGFloat) {
        asked.remove(cid)
        guard let source = NSImage(data: data), source.size.width > 0, source.size.height > 0 else { return }
        let longest = max(source.size.width, source.size.height)
        let scale = longest > most ? most / longest : 1
        source.size = NSSize(width: (source.size.width * scale).rounded(), height: (source.size.height * scale).rounded())
        pictures[cid] = source
        drawPictures()
    }

    private func separator(after line: TextLine, in text: NSAttributedString) -> [NSAttributedString.Key: Any] {
        guard text.length > 0 else { return Self.attributes(.paragraph) }
        var kept = text.attributes(at: text.length - 1, effectiveRange: nil)
        kept[.ceraMarker] = nil
        kept[.ceraPicture] = nil
        kept[.attachment] = nil
        return kept
    }

    static func attributes(_ shape: LineShape) -> [NSAttributedString.Key: Any] {
        let paragraph = NSMutableParagraphStyle()
        let level = CGFloat(shape.quote) * 14 + (shape.kind == "item" ? CGFloat(shape.depth + 1) * indent : 0)
        paragraph.headIndent = level
        paragraph.firstLineHeadIndent = shape.kind == "item" ? level - indent : level
        paragraph.tabStops = [NSTextTab(textAlignment: .natural, location: level)]
        paragraph.paragraphSpacing = 2
        var attributes: [NSAttributedString.Key: Any] = [
            .font: font, .foregroundColor: NSColor.textColor, .paragraphStyle: paragraph, .ceraLine: shape,
        ]
        if shape.quote > 0 { attributes[.foregroundColor] = NSColor.secondaryLabelColor }
        return attributes
    }

    private static func attributed(_ line: TextLine) -> NSAttributedString {
        let shape = LineShape(kind: line.kind, ordered: line.ordered, depth: line.depth, quote: line.quote,
                              style: line.style)
        let base = attributes(shape)
        if line.kind == "kept", let kept = line.kept {
            var attributes = base
            attributes[.ceraKept] = NSNumber(value: kept)
            attributes[.foregroundColor] = NSColor.secondaryLabelColor
            let paragraph = NSMutableParagraphStyle()
            paragraph.headIndent = line.keptKind == "quote" ? 14 : 0
            paragraph.firstLineHeadIndent = paragraph.headIndent
            // Proton's footer is a block of its own, apart from the signature above it and smaller, as Proton's web
            // app sets it (`KeptKind::Footer`): never words of the person's text or their address's signature.
            if line.keptKind == "footer" {
                paragraph.paragraphSpacingBefore = 10
                attributes[.font] = NSFont.systemFont(ofSize: font.pointSize - 2)
            }
            attributes[.paragraphStyle] = paragraph
            return NSAttributedString(string: line.keptText.isEmpty ? " " : line.keptText, attributes: attributes)
        }
        let text = NSMutableAttributedString()
        if line.kind == "item" {
            text.append(marker(line.marker ?? (line.ordered ? "1." : "•"), base))
        }
        for run in line.runs { text.append(attributed(run, base)) }
        if text.length == 0 { text.append(NSAttributedString(string: "", attributes: base)) }
        return text
    }

    private static func marker(_ said: String, _ base: [NSAttributedString.Key: Any]) -> NSAttributedString {
        var attributes = base
        attributes[.ceraMarker] = true
        attributes[.foregroundColor] = NSColor.secondaryLabelColor
        return NSAttributedString(string: "\(said)\t", attributes: attributes)
    }

    private static func attributed(_ run: TextRun, _ base: [NSAttributedString.Key: Any]) -> NSAttributedString {
        if run.brk { return NSAttributedString(string: "\u{2028}", attributes: base) }
        var attributes = base
        if let picture = run.picture {
            attributes[.ceraPicture] = picture
            let attachment = NSTextAttachment()
            attachment.image = NSImage(systemSymbolName: "photo", accessibilityDescription: "Picture")
            attributes[.attachment] = attachment
            return NSAttributedString(string: "\u{FFFC}", attributes: attributes)
        }
        var traits: NSFontDescriptor.SymbolicTraits = []
        if run.bold { traits.insert(.bold) }
        if run.italic { traits.insert(.italic) }
        if !traits.isEmpty { attributes[.font] = Self.font(font, with: traits, on: true) }
        if run.underline { attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue }
        if run.strike { attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue }
        if let link = run.link { attributes[.link] = link }
        return NSAttributedString(string: run.text, attributes: attributes)
    }

    /// The text as the core's lines. Every character of the person's text comes back, wherever it was typed: a paragraph
    /// that holds both a kept block's text and the person's (typing that joined them) is read as the two, in order.
    func lines() -> [TextLine] {
        guard let storage = textStorage else { return [] }
        let string = storage.string as NSString
        var lines: [TextLine] = []
        var lastKept: UInt32?
        string.enumerateSubstrings(in: NSRange(location: 0, length: string.length), options: [.byParagraphs]) {
            _, range, _, _ in
            let pieces: [(range: NSRange, kept: UInt32?)] = range.length > 0 ? KeptText.pieces(in: storage, paragraph: range) : [(range: range, kept: nil)]
            for piece in pieces {
                if let kept = piece.kept {
                    // A kept block of several paragraphs is one line.
                    if lastKept != kept {
                        lines.append(TextLine(kind: "kept", ordered: false, depth: 0, quote: 0, style: nil, kept: kept,
                                              keptKind: nil, keptText: "", runs: [], marker: nil))
                    }
                    lastKept = kept
                    continue
                }
                lastKept = nil
                let shape = (piece.range.length > 0
                    ? storage.attribute(.ceraLine, at: piece.range.location, effectiveRange: nil) : nil) as? LineShape
                    ?? self.shape(atParagraph: piece.range.location)
                lines.append(TextLine(kind: shape.kind == "kept" ? "paragraph" : shape.kind, ordered: shape.ordered,
                                      depth: shape.depth, quote: shape.quote, style: shape.style, kept: nil,
                                      keptKind: nil, keptText: "", runs: Self.runs(storage, piece.range), marker: nil))
            }
        }
        return lines
    }

    private func shape(atParagraph location: Int) -> LineShape {
        guard let storage = textStorage, storage.length > 0 else { return .paragraph }
        let at = min(location, storage.length - 1)
        return storage.attribute(.ceraLine, at: at, effectiveRange: nil) as? LineShape ?? .paragraph
    }

    private static func runs(_ storage: NSTextStorage, _ range: NSRange) -> [TextRun] {
        var runs: [TextRun] = []
        storage.enumerateAttributes(in: range) { attributes, part, _ in
            if attributes[.ceraMarker] != nil { return }
            if let picture = attributes[.ceraPicture] as? String {
                runs.append(TextRun(text: "", bold: false, italic: false, underline: false, strike: false, link: nil,
                                    brk: false, picture: picture))
                return
            }
            let font = attributes[.font] as? NSFont ?? Self.font
            let traits = font.fontDescriptor.symbolicTraits
            let link: String? = switch attributes[.link] {
            case let url as URL: url.absoluteString
            case let string as String: string
            default: nil
            }
            let run = { (text: String) in
                TextRun(text: text, bold: traits.contains(.bold), italic: traits.contains(.italic),
                        underline: (attributes[.underlineStyle] as? Int ?? 0) != 0,
                        strike: (attributes[.strikethroughStyle] as? Int ?? 0) != 0, link: link, brk: false,
                        picture: nil)
            }
            let text = (storage.string as NSString).substring(with: part)
            for (at, piece) in text.components(separatedBy: "\u{2028}").enumerated() {
                if at > 0 {
                    runs.append(TextRun(text: "", bold: false, italic: false, underline: false, strike: false,
                                        link: nil, brk: true, picture: nil))
                }
                if !piece.isEmpty { runs.append(run(piece)) }
            }
        }
        return runs
    }

    // MARK: Markers

    /// The markers the core counted, one for each line, put before each item.
    func mark(_ markers: [String?]) {
        guard let storage = textStorage else { return }
        let string = storage.string as NSString
        var paragraphs: [NSRange] = []
        var lastKept: NSNumber?
        string.enumerateSubstrings(in: NSRange(location: 0, length: string.length), options: [.byParagraphs]) {
            _, range, _, _ in
            let kept = range.length > 0 ? storage.attribute(.ceraKept, at: range.location, effectiveRange: nil)
                as? NSNumber : nil
            if let kept, kept == lastKept { return }
            lastKept = kept
            paragraphs.append(range)
        }
        guard paragraphs.count == markers.count else { return }
        // From the end, so the ranges before stay where they were.
        for (range, said) in zip(paragraphs, markers).reversed() {
            let shape = shape(atParagraph: range.location)
            let marked = markerRange(in: range)
            guard shape.kind == "item", let said else {
                if marked.length > 0 { replaceMarker(marked, with: NSAttributedString()) }
                continue
            }
            if string.substring(with: marked) != "\(said)\t" {
                replaceMarker(marked, with: Self.marker(said, Self.attributes(shape)))
            }
        }
    }

    /// The marker at the start of the paragraph `range`, or an empty range there.
    private func markerRange(in range: NSRange) -> NSRange {
        guard let storage = textStorage, range.length > 0, range.location < storage.length else {
            return NSRange(location: range.location, length: 0)
        }
        var marked = NSRange()
        guard storage.attribute(.ceraMarker, at: range.location, effectiveRange: &marked) != nil else {
            return NSRange(location: range.location, length: 0)
        }
        return NSIntersectionRange(marked, range)
    }

    /// A marker put in or taken out as an edit of its own, so undo knows its length.
    private var marking = false

    private func replaceMarker(_ range: NSRange, with marker: NSAttributedString) {
        guard let storage = textStorage else { return }
        marking = true
        defer { marking = false }
        let selected = selectedRange()
        guard shouldChangeText(in: range, replacementString: marker.string) else { return }
        storage.replaceCharacters(in: range, with: marker)
        super.didChangeText()
        let moved = marker.length - range.length
        if selected.location >= NSMaxRange(range) {
            setSelectedRange(NSRange(location: max(0, selected.location + moved), length: selected.length))
        }
    }

    // MARK: Editing

    /// Kept blocks and markers are never edited: a change inside one, or one joining a paragraph to one, is refused;
    /// typing at a kept block's edge is not.
    override func shouldChangeText(in range: NSRange, replacementString: String?) -> Bool {
        guard !marking, let storage = textStorage, storage.length > 0 else {
            return super.shouldChangeText(in: range, replacementString: replacementString)
        }
        let string = storage.string as NSString
        let kept = { (at: Int) in at >= 0 && at < storage.length && storage.attribute(.ceraKept, at: at, effectiveRange: nil) != nil }
        if range.length > 0 {
            var touches = false
            storage.enumerateAttribute(.ceraKept, in: NSIntersectionRange(range, NSRange(location: 0, length: storage.length))) {
                value, _, stop in
                if value != nil {
                    touches = true
                    stop.pointee = true
                }
            }
            let joins = kept(NSMaxRange(range)) && string.substring(with: range).hasSuffix("\n")
            if touches || joins {
                NSSound.beep()
                return false
            }
            if storage.attribute(.ceraMarker, at: range.location, effectiveRange: nil) != nil,
               (replacementString ?? "").isEmpty, replacementString != nil {
                // ⌫ over an item's marker: the item becomes a paragraph.
                endList(at: range.location)
                return false
            }
        } else if kept(range.location - 1) && kept(range.location) {
            NSSound.beep()
            return false
        }
        let allowed = super.shouldChangeText(in: range, replacementString: replacementString)
        if allowed { linkBefore(typing: replacementString, at: range) }
        return allowed
    }

    // MARK: Typing beside a kept block

    /// Text typed, pasted or composed with the caret at a kept block's edge (a click below the text puts it at the footer
    /// line's end) goes in a paragraph of its own, never the kept block's, where it would be lost from the document. The
    /// line end the text needs is put in first (the same event, so the same step of Undo); whether it was.
    private func openKeptEdge(replacing replacement: NSRange, with words: String) -> Bool {
        guard !marking, !hasMarkedText(), let storage = textStorage else { return false }
        let range = replacement.location == NSNotFound ? selectedRange() : replacement
        guard range.length == 0, range.location <= storage.length,
              let edge = KeptText.edge(in: storage, at: range.location) else { return false }
        // Not the kept block's small type and indents.
        typingAttributes = Self.attributes(.paragraph)
        switch edge {
        case .end where !words.hasPrefix("\n"):
            super.insertText("\n", replacementRange: range)
        case .start where !words.hasSuffix("\n"):
            super.insertText("\n", replacementRange: range)
            setSelectedRange(range)
        default:
            return false
        }
        typingAttributes = Self.attributes(.paragraph)
        return true
    }

    override func insertText(_ string: Any, replacementRange: NSRange) {
        let words = (string as? NSAttributedString)?.string ?? string as? String ?? ""
        let opened = openKeptEdge(replacing: replacementRange, with: words)
        super.insertText(string, replacementRange: opened ? selectedRange() : replacementRange)
    }

    override func setMarkedText(_ string: Any, selectedRange: NSRange, replacementRange: NSRange) {
        let words = (string as? NSAttributedString)?.string ?? string as? String ?? ""
        _ = openKeptEdge(replacing: replacementRange, with: words)
        super.setMarkedText(string, selectedRange: selectedRange, replacementRange: replacementRange)
    }

    // MARK: Addresses made links as they are written

    /// A space or a line's end about to be typed finishes the word before it as a link where it is an address, as in
    /// Proton's composer (GNOME's `link_written`): the finding is the core's, the answer put on the text as it stands.
    private func linkBefore(typing replacement: String?, at range: NSRange) {
        guard isRichText, range.length == 0, let typed = replacement, typed.utf16.count == 1,
              let letter = typed.unicodeScalars.first,
              CharacterSet.whitespacesAndNewlines.contains(letter) || typed == "\u{2028}" else { return }
        link(wordBefore: range.location)
    }

    private func link(wordBefore end: Int) {
        guard let storage = textStorage, end <= storage.length else { return }
        let string = storage.string as NSString
        var start = end
        while start > 0 {
            let letter = string.character(at: start - 1)
            if CharacterSet.whitespacesAndNewlines.contains(UnicodeScalar(letter) ?? " ") || letter == 0x2028 || letter == 0xFFFC { break }
            start -= 1
        }
        if end > start { link(range: NSRange(location: start, length: end - start)) }
    }

    /// The core finds the links of the text in `range`; each is put on the text as it still stands, never over a link
    /// or a kept block.
    private func link(range: NSRange) {
        guard let storage = textStorage, NSMaxRange(range) <= storage.length else { return }
        let word = (storage.string as NSString).substring(with: range)
        findLinks?(word) { [weak self] found in
            guard let self, let storage = self.textStorage, NSMaxRange(range) <= storage.length,
                  (storage.string as NSString).substring(with: range) == word else { return }
            var made = false
            for one in found {
                let place = NSRange(location: range.location + Int(one.start), length: Int(one.end - one.start))
                var guarded = false
                storage.enumerateAttributes(in: place) { attributes, _, stop in
                    if attributes[.link] != nil || attributes[.ceraKept] != nil {
                        guarded = true
                        stop.pointee = true
                    }
                }
                if guarded { continue }
                // Through the text view's change protocol, so the link is an edit Undo takes back (⌘Z removes the link, a
                // second the text), not an attribute put on the storage behind the undo manager's back.
                if self.shouldChangeText(in: place, replacementString: nil) {
                    storage.beginEditing()
                    storage.addAttribute(.link, value: one.href, range: place)
                    storage.endEditing()
                    self.didChangeText()
                    made = true
                }
            }
            if made { self.undoManager?.setActionName("Add Link") }
        }
    }

    override func didChangeText() {
        super.didChangeText()
        resized?()
        typed?()
        if hasItems { listsChanged?() }
        let now = heldLinks()
        if now != links {
            links = now
            linksChanged?()
        }
        mention.changed()
    }

    /// The links the text holds, each as its words and address (a kept block's never), in order.
    private func heldLinks() -> [String] {
        guard isRichText, let storage = textStorage else { return [] }
        var held: [String] = []
        storage.enumerateAttribute(.link, in: NSRange(location: 0, length: storage.length)) { value, range, _ in
            guard let value, storage.attribute(.ceraKept, at: range.location, effectiveRange: nil) == nil else { return }
            held.append("\(value)\n\((storage.string as NSString).substring(with: range))")
        }
        return held
    }

    override func resignFirstResponder() -> Bool {
        mention.hide()
        return super.resignFirstResponder()
    }

    /// Backspace at the end of an @mention takes its last word (the core's rule, asked when the key is pressed);
    /// anywhere else it is the text's own.
    override func deleteBackward(_ sender: Any?) {
        if mention.backspace() { return }
        super.deleteBackward(sender)
    }

    /// Backspace as the text view does it, for a link's end the core said is no mention.
    func plainBackspace() { super.deleteBackward(nil) }

    private var hasItems: Bool {
        var found = false
        textStorage?.enumerateAttribute(.ceraLine, in: NSRange(location: 0, length: textStorage?.length ?? 0)) {
            value, _, stop in
            if (value as? LineShape)?.kind == "item" {
                found = true
                stop.pointee = true
            }
        }
        return found
    }

    /// What is typed next has the shape of the line it is typed in, never a kept block's or a marker's.
    override func setSelectedRanges(_ ranges: [NSValue], affinity: NSSelectionAffinity, stillSelecting: Bool) {
        super.setSelectedRanges(ranges, affinity: affinity, stillSelecting: stillSelecting)
        mention.changed()
        var typing = typingAttributes
        if typing[.ceraKept] != nil || typing[.ceraMarker] != nil || typing[.ceraPicture] != nil {
            typing[.ceraKept] = nil
            typing[.ceraMarker] = nil
            typing[.ceraPicture] = nil
            typing[.attachment] = nil
            typing[.foregroundColor] = NSColor.textColor
            typingAttributes = typing
        }
    }

    override func keyDown(with event: NSEvent) {
        let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        // A list of people under an @mention takes its keys first (↑ ↓ ⇞ ⇟, Return, Escape).
        if mention.key(event) { return }
        switch (event.keyCode, flags) {
        case (53, []) where escaped != nil && !hasMarkedText(): escaped?()  // Escape: the core says what it does
        case (36, .shift): insertLineBreak(nil)  // ⇧Return: a line break within the paragraph
        case (48, []) where currentShape.kind == "item": deeper(1)  // Tab in an item
        case (48, .shift) where currentShape.kind == "item": deeper(-1)
        case (36, []) where currentShape.kind == "item" && currentLineIsEmpty: endList(at: selectedRange().location)
        default: super.keyDown(with: event)
        }
    }

    override func cancelOperation(_ sender: Any?) {
        if mention.isOpen {
            mention.dismiss()
        } else if let escaped {
            escaped()
        } else {
            super.cancelOperation(sender)
        }
    }

    override func setFrameSize(_ newSize: NSSize) {
        let before = frame.width
        super.setFrameSize(newSize)
        if before != newSize.width { DispatchQueue.main.async { [weak self] in self?.resized?() } }
    }

    /// How tall the text is as laid out now, with its insets.
    var contentHeight: CGFloat {
        guard let layoutManager, let textContainer else { return 0 }
        layoutManager.ensureLayout(for: textContainer)
        return ceil(layoutManager.usedRect(for: textContainer).height + textContainerInset.height * 2)
    }

    override func insertTab(_ sender: Any?) {
        // Tab outside an item moves on, as in a form.
        window?.selectNextKeyView(sender)
    }

    override func insertBacktab(_ sender: Any?) { window?.selectPreviousKeyView(sender) }

    private var currentShape: LineShape {
        guard let storage = textStorage, storage.length > 0 else { return .paragraph }
        let at = min(selectedRange().location, storage.length - 1)
        let range = (storage.string as NSString).paragraphRange(for: NSRange(location: at, length: 0))
        return shape(atParagraph: range.location)
    }

    private var currentLineIsEmpty: Bool {
        guard let storage = textStorage else { return true }
        let range = (storage.string as NSString).paragraphRange(for: selectedRange())
        var empty = true
        storage.enumerateAttributes(in: range) { attributes, part, stop in
            let text = (storage.string as NSString).substring(with: part).trimmingCharacters(in: .newlines)
            if attributes[.ceraMarker] == nil, !text.isEmpty {
                empty = false
                stop.pointee = true
            }
        }
        return empty
    }

    /// The paragraphs selected, each given `change` of its shape: their look as one edit, then each marker put in or
    /// taken out as its own.
    private func reshape(_ change: @escaping (LineShape) -> LineShape) {
        guard let storage = textStorage else { return }
        let string = storage.string as NSString
        let range = string.paragraphRange(for: selectedRange())
        var paragraphs: [(range: NSRange, was: LineShape, now: LineShape)] = []
        string.enumerateSubstrings(in: range, options: [.byParagraphs, .substringNotRequired]) { _, paragraph, enclosing, _ in
            let was = self.shape(atParagraph: paragraph.location)
            paragraphs.append((enclosing.length > 0 ? enclosing : paragraph, was, change(was)))
        }
        if range.length > 0 {
            guard shouldChangeText(in: range, replacementString: nil) else { return }
            storage.beginEditing()
            for paragraph in paragraphs where paragraph.range.length > 0 {
                for (key, value) in Self.attributes(paragraph.now) where key != .font && key != .foregroundColor {
                    storage.addAttribute(key, value: value, range: paragraph.range)
                }
            }
            storage.endEditing()
            super.didChangeText()
        }
        for paragraph in paragraphs.reversed() {
            if paragraph.now.kind != "item", paragraph.was.kind == "item" {
                let marked = markerRange(in: paragraph.range)
                if marked.length > 0 { replaceMarker(marked, with: NSAttributedString()) }
            } else if paragraph.now.kind == "item", paragraph.was.kind != "item" {
                replaceMarker(NSRange(location: paragraph.range.location, length: 0),
                              with: Self.marker(paragraph.now.ordered ? "1." : "•", Self.attributes(paragraph.now)))
            }
        }
        typingAttributes = Self.attributes(currentShape)
        didChangeText()
    }

    func list(ordered: Bool) {
        let shape = currentShape
        if shape.kind == "item", shape.ordered == ordered {
            reshape { $0.with(kind: "paragraph", depth: 0) }
        } else {
            reshape { $0.with(kind: "item", ordered: ordered) }
        }
    }

    /// Indent or Outdent (Tab, ⇧Tab) on the selected items: the depth is the core's (`composerIndented`: never more than
    /// one past the item above, an item at depth 0 leaving its list).
    func deeper(_ by: Int) {
        guard let storage = textStorage, storage.length > 0 else { return }
        let first = (storage.string as NSString).paragraphRange(for: selectedRange())
        var above: UInt8?
        if first.location > 0 {
            let before = shape(atParagraph: (storage.string as NSString).paragraphRange(for: NSRange(location: first.location - 1, length: 0)).location)
            if before.kind == "item" { above = before.depth }
        }
        reshape { shape in
            guard shape.kind == "item" else { return shape }
            guard let depth = composerIndented(depth: shape.depth, deeper: by > 0, above: above) else {
                return shape.with(kind: "paragraph", depth: 0)
            }
            return shape.with(depth: depth)
        }
    }

    /// Quote More or Less (⌘', ⌥⌘') on the selected lines; the level is the core's (`composerQuoted`).
    func quote(more: Bool) {
        reshape { shape in
            guard shape.kind != "kept" else { return shape }
            return LineShape(kind: shape.kind, ordered: shape.ordered, depth: shape.depth,
                             quote: composerQuoted(quote: shape.quote, more: more), style: shape.style)
        }
    }

    private func endList(at location: Int) {
        setSelectedRange(NSRange(location: location, length: 0))
        reshape { $0.with(kind: "paragraph", depth: 0) }
    }

    /// Bold or Italic (a font's trait), Underline or Strikethrough (a line's style): on the selection, off where its
    /// first character has it, or for what is typed next.
    func toggleTrait(_ trait: NSFontDescriptor.SymbolicTraits) {
        let range = selectedRange()
        guard let storage = textStorage, range.length > 0 else {
            let font = typingAttributes[.font] as? NSFont ?? Self.font
            let on = font.fontDescriptor.symbolicTraits.contains(trait)
            typingAttributes[.font] = Self.font(font, with: trait, on: !on)
            return
        }
        let first = storage.attribute(.font, at: range.location, effectiveRange: nil) as? NSFont ?? Self.font
        let on = first.fontDescriptor.symbolicTraits.contains(trait)
        guard shouldChangeText(in: range, replacementString: nil) else { return }
        storage.beginEditing()
        storage.enumerateAttribute(.font, in: range) { value, part, _ in
            let font = value as? NSFont ?? Self.font
            storage.addAttribute(.font, value: Self.font(font, with: trait, on: !on), range: part)
        }
        storage.endEditing()
        didChangeText()
    }

    /// `font` with `traits` put on or taken off, through its descriptor (NSFontManager's conversion leaves the system
    /// font as it was).
    static func font(_ font: NSFont, with traits: NSFontDescriptor.SymbolicTraits, on: Bool) -> NSFont {
        var now = font.fontDescriptor.symbolicTraits
        if on { now.formUnion(traits) } else { now.subtract(traits) }
        return NSFont(descriptor: font.fontDescriptor.withSymbolicTraits(now), size: font.pointSize) ?? font
    }

    func toggle(_ style: NSAttributedString.Key) {
        let range = selectedRange()
        guard let storage = textStorage, range.length > 0 else {
            typingAttributes[style] = (typingAttributes[style] as? Int ?? 0) == 0 ? NSUnderlineStyle.single.rawValue : nil
            return
        }
        let on = (storage.attribute(style, at: range.location, effectiveRange: nil) as? Int ?? 0) != 0
        guard shouldChangeText(in: range, replacementString: nil) else { return }
        if on {
            storage.removeAttribute(style, range: range)
        } else {
            storage.addAttribute(style, value: NSUnderlineStyle.single.rawValue, range: range)
        }
        didChangeText()
    }

    override func underline(_ sender: Any?) { toggle(.underlineStyle) }

    /// Remove Formatting (⇧⌘Y): the selection's marks taken off, its lines kept.
    func plainSelection() {
        let range = selectedRange()
        guard range.length > 0, let storage = textStorage, shouldChangeText(in: range, replacementString: nil)
        else { return }
        storage.addAttribute(.font, value: Self.font, range: range)
        for key in [NSAttributedString.Key.underlineStyle, .strikethroughStyle, .link] {
            storage.removeAttribute(key, range: range)
        }
        didChangeText()
    }

    /// The address the core made of a link typed, on the selection (or inserted as its own text).
    func link(_ address: String) {
        let range = selectedRange()
        guard let storage = textStorage else { return }
        if range.length == 0 {
            var attributes = typingAttributes
            attributes[.link] = address
            insertText(NSAttributedString(string: address, attributes: attributes), replacementRange: range)
            return
        }
        guard shouldChangeText(in: range, replacementString: nil) else { return }
        storage.addAttribute(.link, value: address, range: range)
        didChangeText()
    }

    /// Runs the core gave to insert at the caret (a picture put in the text).
    func insert(_ runs: [TextRun], spaced: Bool = false) {
        let text = NSMutableAttributedString()
        // After a word, a space first, so what goes in does not run into it.
        if spaced, let after = selectedRange().location > 0 ? (string as NSString).substring(with: NSRange(location: selectedRange().location - 1, length: 1)) : nil,
           after.rangeOfCharacter(from: .whitespacesAndNewlines) == nil {
            text.append(NSAttributedString(string: " ", attributes: Self.attributes(currentShape)))
        }
        for run in runs { text.append(Self.attributed(run, Self.attributes(currentShape))) }
        insertText(text, replacementRange: selectedRange())
        drawPictures()
    }

    // MARK: Drops and pastes

    /// The types a drop may bring: the text view's own, files and Cera's items. NSTextView registers these again itself
    /// whenever it changes (`updateDragTypeRegistration`), so a `registerForDraggedTypes` of ours would be lost.
    override var acceptableDragTypes: [NSPasteboard.PasteboardType] {
        super.acceptableDragTypes + [.fileURL, .ceraItems]
    }

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        let carried = CeraDrag.carried(on: sender.draggingPasteboard)
        guard !carried.isEmpty else { return super.draggingEntered(sender) }
        return CeraDrag.shared.over(carried, onto: .composer)
    }

    override func draggingUpdated(_ sender: NSDraggingInfo) -> NSDragOperation {
        guard !CeraDrag.carried(on: sender.draggingPasteboard).isEmpty else { return super.draggingUpdated(sender) }
        return CeraDrag.shared.hint?.refused == false ? .copy : []
    }

    override func draggingExited(_ sender: NSDraggingInfo?) {
        CeraDrag.shared.left()
        super.draggingExited(sender)
    }

    /// NSTextView's own turns down what it cannot read as text; Cera's items are the core's to take.
    override func prepareForDragOperation(_ sender: NSDraggingInfo) -> Bool {
        CeraDrag.carried(on: sender.draggingPasteboard).isEmpty ? super.prepareForDragOperation(sender) : true
    }

    override func draggingEnded(_ sender: NSDraggingInfo) {
        CeraDrag.shared.left()
        super.draggingEnded(sender)
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let carried = CeraDrag.carried(on: sender.draggingPasteboard)
        if !carried.isEmpty {
            CeraDrag.shared.left()
            let at = characterIndexForInsertion(at: convert(sender.draggingLocation, from: nil))
            setSelectedRange(NSRange(location: min(at, (string as NSString).length), length: 0))
            droppedItems?(carried)
            return true
        }
        let urls = sender.draggingPasteboard.readObjects(forClasses: [NSURL.self],
                                                         options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        guard !urls.isEmpty else { return super.performDragOperation(sender) }
        dropped?(urls, urls.count == 1 && Self.isPicture(urls[0]))
        return true
    }

    /// What Paste may read: files too, which the menu would otherwise grey out for a pasteboard holding only a file.
    override var readablePasteboardTypes: [NSPasteboard.PasteboardType] { super.readablePasteboardTypes + [.fileURL, .png, .tiff] }

    /// Paste is on while the pasteboard holds files or a picture, which the text view alone would not count.
    private var pasteboardHasFilesOrPicture: Bool {
        let board = NSPasteboard.general
        return board.canReadObject(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true])
            || board.availableType(from: [.png, .tiff]) != nil
    }

    override func validateUserInterfaceItem(_ item: any NSValidatedUserInterfaceItem) -> Bool {
        if item.action == #selector(NSText.paste(_:)), isEditable, pasteboardHasFilesOrPicture { return true }
        return super.validateUserInterfaceItem(item)
    }

    override func validateMenuItem(_ item: NSMenuItem) -> Bool {
        if item.action == #selector(NSText.paste(_:)), isEditable, pasteboardHasFilesOrPicture { return true }
        return super.validateMenuItem(item)
    }

    override func paste(_ sender: Any?) {
        let urls = NSPasteboard.general.readObjects(forClasses: [NSURL.self],
                                                    options: [.urlReadingFileURLsOnly: true]) as? [URL] ?? []
        guard urls.isEmpty else {
            dropped?(urls, urls.count == 1 && Self.isPicture(urls[0]))
            return
        }
        // A picture copied as an image (a screenshot): a file of its own, which goes in as a dropped picture does, named
        // as GNOME names it; in plain text, which has no pictures, a file.
        let board = NSPasteboard.general
        if board.string(forType: .string) == nil, let image = NSImage(pasteboard: board),
           let tiff = image.tiffRepresentation, let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:]) {
            let stamp = DateFormatter()
            stamp.dateFormat = "yyyy-MM-dd HH.mm.ss"
            let folder = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
            let file = folder.appendingPathComponent("Pasted picture \(stamp.string(from: Date())).png")
            if (try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)) != nil,
               (try? png.write(to: file)) != nil {
                // The model reads the bytes at once, so the file can go.
                dropped?([file], isRichText)
                try? FileManager.default.removeItem(at: folder)
            }
            return
        }
        // Text pasted takes the line's look; another app's formatting stays out (⌥⇧⌘V's, made the paste's).
        _ = openKeptEdge(replacing: selectedRange(), with: board.string(forType: .string) ?? "")
        let length = textStorage?.length ?? 0
        let at = selectedRange()
        pasteAsPlainText(sender)
        // Each address in the text pasted becomes a link, as in Proton's composer.
        let added = (textStorage?.length ?? 0) - length + at.length
        if isRichText, added > 1 { link(range: NSRange(location: at.location, length: added)) }
    }

    private static func isPicture(_ url: URL) -> Bool {
        ["png", "jpg", "jpeg", "gif", "heic", "webp"].contains(url.pathExtension.lowercased())
    }
}

/// The text view in SwiftUI, in its scroll view; the view itself is the model's, so the text outlives a redraw.
struct BodyTextView: NSViewRepresentable {
    let text: BodyText

    func makeNSView(context: Context) -> NSScrollView {
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.drawsBackground = false
        scroll.documentView = text
        text.minSize = NSSize(width: 0, height: 0)
        text.maxSize = NSSize(width: CGFloat.greatestFiniteMagnitude, height: CGFloat.greatestFiniteMagnitude)
        text.drawsBackground = false
        return scroll
    }

    func updateNSView(_ view: NSScrollView, context: Context) {}
}
#endif
