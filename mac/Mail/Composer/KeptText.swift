// Where a kept block (the quoted original, the signature, Proton's footer) meets the person's own text, in the
// composer's attributed text. A kept block is never edited, and what is typed beside it is the document's: the two must
// never share a paragraph, or the text typed is read back as part of the kept block and lost (a click below the text puts
// the caret at the footer line's end; a mention typed there added no one to To). Pure AppKit text, so mac/check.py can
// check it without the core (mac/Tests/ComposerChecks.swift).
import AppKit

extension NSAttributedString.Key {
    /// A kept block's number in the session (NSNumber), on all its text: never edited.
    static let ceraKept = NSAttributedString.Key("ceraKept")
}

enum KeptText {
    /// Which edge of a kept paragraph a caret is at, where typing there would join the kept paragraph.
    enum Edge: Equatable {
        /// Just after the kept text, at the text's end or before a line end that is not the block's.
        case end
        /// Just before the kept text, after a line end that is not the block's.
        case start
    }

    /// The edge of a kept paragraph the caret at `location` stands at, or none (inside a kept block typing is refused, in
    /// the middle of the person's text there is no edge).
    static func edge(in text: NSAttributedString, at location: Int) -> Edge? {
        let kept = { (at: Int) in
            at >= 0 && at < text.length && text.attribute(.ceraKept, at: at, effectiveRange: nil) != nil
        }
        if kept(location - 1) && !kept(location) { return .end }
        if kept(location) && !kept(location - 1) { return .start }
        return nil
    }

    /// One paragraph's text in the parts that are a kept block (its number) and the parts that are the person's (none), in
    /// order: a paragraph is normally all one or the other, and where typing joined them each part is its own line, so
    /// nothing typed is lost from the document.
    static func pieces(in text: NSAttributedString, paragraph range: NSRange) -> [(range: NSRange, kept: UInt32?)] {
        var found: [(range: NSRange, kept: UInt32?)] = []
        var at = range.location
        while at < NSMaxRange(range) {
            var same = NSRange()
            let value = text.attribute(.ceraKept, at: at, longestEffectiveRange: &same, in: range)
            found.append((same, (value as? NSNumber)?.uint32Value))
            at = NSMaxRange(same)
        }
        return found
    }
}
