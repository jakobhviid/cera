// An @mention in the composer's text (DESIGN.md, "The composer", An @mention; `cera_core::mentions`): "@" and a letter
// at a word's start open a list of people under the "@", Go To's rules (DESIGN.md, "What Go To is for, and its rules"):
// the first row highlighted, ↑ ↓ (⇞ ⇟) move, Return or a click takes the highlighted row, Escape closes the list and
// the "@" stays text. No checkbox, no Apply, no modifier on Return. Every rule is the core's: when the list opens is
// `mentionTyping` (read in the app, since a key press cannot wait for the core process), the rows and what each writes
// are the core's answer (`ComposerRequest.mention`), what Backspace takes back is the core's too (`ComposerRequest.backspace`,
// answered when the key is pressed), and whom To follows
// is the core's (`ComposerRequest.mentions`). This file only draws the list and edits the text view.
//
// The list is a panel of its own under the "@" that never takes the focus (the text keeps the caret throughout), a
// child of the composer's window.
#if CERA_MAIL
import AppKit
import CeraClientBridge
import Observation
import SwiftUI

/// What the list shows, and which row is highlighted.
@MainActor
@Observable
final class MentionListModel {
    var rows: [MentionRow] = []
    var highlighted = 0
    /// A row taken by a click.
    @ObservationIgnored var take: ((Int) -> Void)?
}

/// The list's panel: a panel no one can make key, so the text view keeps the focus while it shows.
private final class MentionPanel: NSPanel {
    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }
}

/// A text view's @mention list: follows the caret, asks the core for the rows, and writes the mention taken.
@MainActor
final class MentionController {
    private unowned let text: BodyText
    private let model = MentionListModel()
    private var panel: MentionPanel?
    /// The core's rows for what follows an "@" (the query), handed to `done` when they come: set by the composer's model.
    var rows: ((String, @escaping ([MentionRow]) -> Void) -> Void)?
    /// What the core says Backspace leaves of the linked words (their address), in UTF-16 units: none where the run is
    /// no mention (`ComposerRequest.backspace`). Set by the composer's model.
    var kept: ((String, String, @escaping (UInt32?) -> Void) -> Void)?
    /// A Backspace waiting for the core's answer, and the ones pressed since (held down, the key repeats).
    private var backspacing: (string: String, caret: Int)?
    private var backspaces = 0

    /// The "@" (its place in the text) and the query the list on show is for.
    private var shown: (at: Int, query: String)?
    /// The "@" whose list Escape closed: it stays text until the person begins another.
    private var dismissed: Int?
    /// Counted up with each ask, so an answer to an older text is not shown.
    private var asked = 0
    private var queued = false

    init(text: BodyText) {
        self.text = text
        model.take = { [weak self] row in self?.take(row: row) }
    }

    var isOpen: Bool { panel?.isVisible == true }

    // MARK: Following the text

    /// The text or the caret changed: the list is looked at once the edit has landed.
    func changed() {
        guard !queued else { return }
        queued = true
        DispatchQueue.main.async { [weak self] in
            guard let self else { return }
            self.queued = false
            self.follow()
        }
    }

    /// The mention being typed at the caret, if one is: where its "@" is and what follows it. Only in a rich draft,
    /// with nothing selected and no text being composed, and never in a link (a mention made) or a kept block.
    private func typed() -> (at: Int, query: String, caret: Int)? {
        guard text.isRichText, !text.hasMarkedText(), text.selectedRange().length == 0, let storage = text.textStorage,
              rows != nil else { return nil }
        let caret = text.selectedRange().location
        let string = storage.string as NSString
        guard caret <= string.length else { return nil }
        var start = string.paragraphRange(for: NSRange(location: caret, length: 0)).location
        // A list item's marker is drawn before its text: it is not the person's text.
        if start < caret, storage.attribute(.ceraMarker, at: start, effectiveRange: nil) != nil {
            var marked = NSRange()
            storage.attribute(.ceraMarker, at: start, effectiveRange: &marked)
            start = min(NSMaxRange(marked), caret)
        }
        let before = string.substring(with: NSRange(location: start, length: caret - start))
        guard before.contains("@"), let typing = mentionTyping(before: before) else { return nil }
        let at = start + Int(typing.at)
        var guarded = false
        storage.enumerateAttributes(in: NSRange(location: at, length: caret - at)) { attributes, _, stop in
            if attributes[.link] != nil || attributes[.ceraKept] != nil {
                guarded = true
                stop.pointee = true
            }
        }
        if guarded { return nil }
        // A caret inside a kept block is never a mention.
        if caret > 0, storage.attribute(.ceraKept, at: caret - 1, effectiveRange: nil) != nil { return nil }
        return (at, typing.query, caret)
    }

    /// Shows the list for the mention being typed, or hides it: rows only while some match, and never again for an "@"
    /// whose list Escape closed.
    private func follow() {
        guard let now = typed() else {
            dismissed = nil
            hide()
            return
        }
        if dismissed == now.at {
            hide()
            return
        }
        if isOpen, let shown, shown.at == now.at, shown.query == now.query { return }
        ask(at: now.at, query: now.query) { [weak self] rows in
            guard let self else { return }
            if rows.isEmpty { self.hide() } else { self.show(rows, at: now.at, query: now.query) }
        }
    }

    private func ask(at: Int, query: String, then: @escaping ([MentionRow]) -> Void) {
        guard let rows else { return }
        asked += 1
        let mine = asked
        rows(query) { [weak self] found in
            // The text moved on meanwhile: its own ask answers.
            guard let self, mine == self.asked else { return }
            then(found)
        }
    }

    private func show(_ rows: [MentionRow], at: Int, query: String) {
        let opening = !isOpen
        model.rows = rows
        model.highlighted = 0
        shown = (at, query)
        guard let window = text.window else { return }
        let panel = self.panel ?? makePanel()
        self.panel = panel
        place(panel, at: at, in: window)
        if opening {
            window.addChildWindow(panel, ordered: .above)
            panel.orderFront(nil)
            // VoiceOver hears that people are offered, and the first of them.
            NSAccessibility.post(element: text, notification: .announcementRequested, userInfo: [
                .announcement: "\(rows.count) \(rows.count == 1 ? "person" : "people"), \(rows[0].spoken)",
                .priority: NSAccessibilityPriorityLevel.low.rawValue,
            ])
        }
    }

    private func makePanel() -> MentionPanel {
        let panel = MentionPanel(contentRect: NSRect(x: 0, y: 0, width: 320, height: 100),
                                 styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        panel.isOpaque = false
        panel.backgroundColor = .clear
        panel.hasShadow = true
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false
        panel.contentView = NSHostingView(rootView: MentionListView(model: model))
        // VoiceOver names a panel nothing says anything of "system dialog"; this is the list of people an "@" offers.
        panel.setAccessibilityLabel("People")
        panel.setAccessibilitySubrole(.floatingWindow)
        return panel
    }

    /// Under the "@", or above it where the screen has no room below.
    private func place(_ panel: MentionPanel, at: Int, in window: NSWindow) {
        // Each row is as tall as its picture makes it, so the list's height is known before SwiftUI has laid it out.
        let size = NSSize(width: 320, height: CGFloat(model.rows.count) * MentionListView.rowHeight + 8)
        var origin = NSPoint.zero
        var actual = NSRange()
        let line = text.firstRect(forCharacterRange: NSRange(location: at, length: 0), actualRange: &actual)
        origin = NSPoint(x: line.minX, y: line.minY - size.height - 2)
        let screen = window.screen?.visibleFrame ?? .zero
        if origin.y < screen.minY { origin.y = line.maxY + 2 }
        origin.x = max(screen.minX, min(origin.x, screen.maxX - size.width))
        panel.setFrame(NSRect(origin: origin, size: size), display: true)
    }

    func hide() {
        shown = nil
        asked += 1
        guard let panel, panel.isVisible else { return }
        panel.parent?.removeChildWindow(panel)
        panel.orderOut(nil)
    }

    // MARK: Keys

    /// A key while the list shows: ↑ ↓ ⇞ ⇟ move, Return takes the highlighted row, Escape closes the list. Whether the
    /// key was taken.
    func key(_ event: NSEvent) -> Bool {
        guard isOpen, !text.hasMarkedText(),
              event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty else { return false }
        switch event.keyCode {
        case 125: move(1)
        case 126: move(-1)
        case 121: move(5)
        case 116: move(-5)
        case 36, 76: takeHighlighted()
        case 53: dismiss()
        default: return false
        }
        return true
    }

    private func move(_ by: Int) {
        guard !model.rows.isEmpty else { return }
        model.highlighted = max(0, min(model.rows.count - 1, model.highlighted + by))
        NSAccessibility.post(element: text, notification: .announcementRequested, userInfo: [
            .announcement: model.rows[model.highlighted].spoken,
            .priority: NSAccessibilityPriorityLevel.low.rawValue,
        ])
    }

    /// Escape: the list closes and this "@" stays text; a new "@" opens the list again.
    func dismiss() {
        dismissed = shown?.at
        hide()
    }

    // MARK: Taking a row

    /// Return: the rows are brought up to the text first (Go To's rule 7), so it takes what the list shows for what is
    /// typed now, never for what was typed before.
    private func takeHighlighted() {
        guard let now = typed() else { return hide() }
        if let shown, shown.at == now.at, shown.query == now.query, model.highlighted < model.rows.count {
            write(model.rows[model.highlighted], at: now.at, caret: now.caret)
            return
        }
        // The list has not caught up with the text: the rows for the text as it is now, the first taken, as a list that
        // had just been shown would be.
        ask(at: now.at, query: now.query) { [weak self] rows in
            guard let self, let first = rows.first, let again = self.typed(), again.at == now.at, again.query == now.query else {
                self?.hide()
                return
            }
            self.write(first, at: now.at, caret: again.caret)
        }
    }

    private func take(row: Int) {
        guard let now = typed(), row < model.rows.count else { return hide() }
        write(model.rows[row], at: now.at, caret: now.caret)
    }

    /// Writes the mention over the "@" and what follows it, linked to the person, and a space after it unless a space or
    /// a mark that ends a phrase follows (the core's rule); the caret after it. One step of Undo.
    private func write(_ row: MentionRow, at: Int, caret: Int) {
        hide()
        dismissed = nil
        guard let storage = text.textStorage, caret >= at, caret <= storage.length else { return }
        let string = storage.string as NSString
        let next = caret < string.length ? string.substring(with: string.rangeOfComposedCharacterSequence(at: caret)) : ""
        let spaced = mentionSpaceFollows(next: next)
        var plain = text.typingAttributes
        plain[.link] = nil
        plain[.ceraKept] = nil
        plain[.ceraMarker] = nil
        plain[.ceraPicture] = nil
        plain[.attachment] = nil
        var linked = plain
        linked[.link] = row.link
        let written = NSMutableAttributedString(string: row.text, attributes: linked)
        if spaced { written.append(NSAttributedString(string: " ", attributes: plain)) }
        let range = NSRange(location: at, length: caret - at)
        guard text.shouldChangeText(in: range, replacementString: written.string) else { return }
        storage.replaceCharacters(in: range, with: written)
        // After the space, or right after an existing space; before a mark that ends a phrase, right after the name.
        let after = at + (row.text as NSString).length + (spaced || next == " " ? 1 : 0)
        text.setSelectedRange(NSRange(location: after, length: 0))
        text.typingAttributes = plain
        text.didChangeText()
        text.undoManager?.setActionName("Mention")
    }

    // MARK: Backspace

    /// Backspace at the end of a link's run asks the core what it leaves (`ComposerRequest.backspace`: a mention goes
    /// one word at a time, any other link is the text's own), and acts when the answer comes; whether the key was
    /// taken. The text or the caret moved meanwhile: the key is dropped, as the text is no longer the one it was for.
    func backspace() -> Bool {
        guard text.isRichText, !text.hasMarkedText(), text.selectedRange().length == 0, let storage = text.textStorage,
              kept != nil else { return false }
        if backspacing != nil {
            backspaces += 1
            return true
        }
        let caret = text.selectedRange().location
        guard caret > 0, caret <= storage.length else { return false }
        var run = NSRange()
        let value = storage.attribute(.link, at: caret - 1, longestEffectiveRange: &run,
                                      in: NSRange(location: 0, length: storage.length))
        let link: String? = switch value {
        case let url as URL: url.absoluteString
        case let string as String: string
        default: nil
        }
        // Only the end of a linked run is asked about; every other Backspace is the text's own, at once.
        guard let link, NSMaxRange(run) == caret, let kept else { return false }
        backspacing = (storage.string, caret)
        backspaces = 0
        kept((storage.string as NSString).substring(with: run), link) { [weak self] units in
            self?.backspaced(units, run: run)
        }
        return true
    }

    private func backspaced(_ units: UInt32?, run: NSRange) {
        guard let waited = backspacing else { return }
        backspacing = nil
        let more = backspaces
        backspaces = 0
        guard let storage = text.textStorage, storage.string == waited.string,
              text.selectedRange() == NSRange(location: waited.caret, length: 0) else { return }
        if let units {
            let cut = NSRange(location: run.location + Int(units), length: waited.caret - run.location - Int(units))
            if cut.length > 0, text.shouldChangeText(in: cut, replacementString: "") {
                storage.deleteCharacters(in: cut)
                text.setSelectedRange(NSRange(location: cut.location, length: 0))
                text.didChangeText()
                text.undoManager?.setActionName("Delete")
            }
        } else {
            text.plainBackspace()
        }
        for _ in 0..<more { text.deleteBackward(nil) }
    }
}

/// The list: a person's row as every list of people draws it (the picture's initials, the name over the address, the
/// note and the kind dim at its end), the highlighted row in the accent colour.
struct MentionListView: View {
    let model: MentionListModel
    static let rowHeight: CGFloat = 34

    /// The person's picture as every list draws it, the core's choice (the contact's photo, else what the lists drew for
    /// the address), else the initials in a circle.
    @ViewBuilder private func picture(of row: MentionRow, highlighted on: Bool) -> some View {
        if let base64 = row.picture, let data = Data(base64Encoded: base64), let image = NSImage(data: data) {
            Image(nsImage: image).resizable().scaledToFill().frame(width: 26, height: 26)
                .background(Color(nsColor: .controlBackgroundColor))
                .clipShape(Circle())
                .overlay(Circle().strokeBorder(on ? Color.white.opacity(0.85) : Color.clear, lineWidth: 1.5))
                .accessibilityHidden(true)
        } else {
            Text(row.initials ?? "")
                .font(.caption.weight(.semibold))
                .frame(width: 26, height: 26)
                .foregroundStyle(on ? Color.accentColor : .white)
                .background(Circle().fill(on ? Color.white : Color.accentColor))
                .accessibilityHidden(true)
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(model.rows.enumerated()), id: \.offset) { at, row in
                let on = at == model.highlighted
                HStack(spacing: 8) {
                    picture(of: row, highlighted: on)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(row.title).lineLimit(1)
                        if let detail = row.detail {
                            Text(detail).font(.caption).lineLimit(1)
                                .foregroundStyle(on ? .white.opacity(0.85) : .secondary)
                        }
                    }
                    Spacer(minLength: 8)
                    if let note = row.note {
                        Text(note).font(.caption).foregroundStyle(on ? .white.opacity(0.85) : .secondary)
                    }
                    Text(row.kind).font(.caption).foregroundStyle(on ? .white.opacity(0.85) : .secondary)
                }
                .foregroundStyle(on ? .white : .primary)
                .padding(.horizontal, 8)
                .frame(maxWidth: .infinity, minHeight: Self.rowHeight, maxHeight: Self.rowHeight, alignment: .leading)
                .background(on ? Color.accentColor : .clear, in: RoundedRectangle(cornerRadius: 5))
                .contentShape(Rectangle())
                .onTapGesture { model.take?(at) }
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(row.spoken)
                .accessibilityAddTraits(on ? [.isButton, .isSelected] : .isButton)
            }
        }
        .padding(4)
        .frame(width: 320)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.quaternary))
        .accessibilityElement(children: .contain)
        .accessibilityLabel("People")
    }
}
#endif
