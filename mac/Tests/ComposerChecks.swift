// The composer's text beside its kept blocks (mac/Mail/Composer/KeptText.swift), run by mac/check.py: where a caret
// stands at a kept block's edge, and how a paragraph that joined kept text and the person's is read, so that text typed at
// the footer's edge is never lost from the document.
import AppKit
import Darwin

@main
@MainActor
struct ComposerChecks {
    static var failures = 0

    static func check(_ condition: Bool, _ what: String) {
        if !condition {
            failures += 1
            print("FAILED: \(what)")
        }
    }

    static func kept(_ words: String, _ number: Int) -> NSAttributedString {
        NSAttributedString(string: words, attributes: [.ceraKept: NSNumber(value: number)])
    }

    static func main() {
        // "Hello", a line end, then the footer as the last line of the text.
        let text = NSMutableAttributedString(string: "Hello\n")
        text.append(kept("Sent with Cera", 2))
        let footer = NSRange(location: 6, length: 14)
        check(KeptText.edge(in: text, at: 0) == nil, "the person's own text has no edge")
        check(KeptText.edge(in: text, at: 3) == nil, "nor its middle")
        check(KeptText.edge(in: text, at: 6) == .start, "just before the footer is its start")
        check(KeptText.edge(in: text, at: 10) == nil, "inside the footer typing is refused, it has no edge")
        check(KeptText.edge(in: text, at: 20) == .end, "a click below the text puts the caret at the footer's end: its edge")

        // Typed there as the text view does it, the text joins the footer's paragraph: read back, it is not lost.
        text.append(NSAttributedString(string: " @Anna"))
        let paragraph = NSRange(location: footer.location, length: text.length - footer.location)
        let pieces = KeptText.pieces(in: text, paragraph: paragraph)
        check(pieces.count == 2, "the footer and what was typed after it are two parts, not one")
        check(pieces.first?.kept == 2 && pieces.first?.range == footer, "the footer part is the kept block")
        check(pieces.last?.kept == nil && (text.string as NSString).substring(with: pieces.last!.range) == " @Anna",
              "the typed part is the person's, whole")

        // A paragraph that is all one or the other is one piece.
        check(KeptText.pieces(in: text, paragraph: NSRange(location: 0, length: 5)).count == 1, "a plain paragraph")
        check(KeptText.pieces(in: text, paragraph: footer).count == 1, "a kept paragraph")

        // Typed before the footer, in the footer's paragraph, the same.
        let front = NSMutableAttributedString(string: "Hi ")
        front.append(kept("Sent with Cera", 1))
        let both = KeptText.pieces(in: front, paragraph: NSRange(location: 0, length: front.length))
        check(both.count == 2 && both[0].kept == nil && both[1].kept == 1, "text typed before the footer is the person's")

        // Two kept blocks in a row keep their own numbers.
        let two = NSMutableAttributedString(attributedString: kept("Signature", 1))
        two.append(kept("Footer", 2))
        check(KeptText.pieces(in: two, paragraph: NSRange(location: 0, length: two.length)).map(\.kept) == [1, 2],
              "kept blocks are told apart by their numbers")
        if failures == 0 { print("composer: all checks passed") }
        exit(failures == 0 ? 0 : 1)
    }
}
