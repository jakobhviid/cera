// Mail's search on the Mac (DESIGN.md, "Search"; docs/design/mac.md, "Search"): the search field in Mail's toolbar
// (mac/Mail/Viewer/SearchField.swift) and Go To's message mode from Calendar and Contacts (FindCard.swift), one session
// in the core (cera_core::remote::search, through cera-client's FindCard). The rows, the chips, the line under them,
// the placeholder, what Enter does, the scope and every word are the core's; this model keeps what the core last said,
// the row highlighted and the field's words, sends the words as they change and Enter, and does what only the Mac
// can once the core answered: show the results in Mail's list, open a message in the pane, bring Cera Mail forward.
// Nothing here decides.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import SwiftUI

@MainActor
@Observable
final class FindModel {
    /// Go To's message mode over Calendar's and Contacts' windows. Each Mail window has a field of its own
    /// (`MailModel.find`), a search field of its own in the core too (`ToCore::Find`'s `field`), so what one window
    /// searches, lists and opens stays in it (MV).
    static let shared = FindModel()

    /// The field the menus' Search Messages and Go to the Search Field go to: the front Mail window's in Cera Mail (set
    /// by mac/Mail/Viewer/SearchField.swift), else message mode's.
    static var current: () -> FindModel = { shared }

    /// What the window this field is in does with the search: set by Mail's window for its own field.
    @ObservationIgnored var hooks = MailSearchHooks()

    /// The words in the field, the chips apart.
    private(set) var words = ""
    /// The question as the core last gave it: the chips' tokens and the words they were added for.
    private(set) var query = SearchQuery(words: "", tokens: [])
    private(set) var chips: [SearchChip] = []
    /// The suggestions show under the field (Mail) or in the card (message mode).
    private(set) var suggesting = false
    private(set) var rows: [GoToRow] = []
    /// The words the rows are for, which may be older than the field's while the core answers.
    private(set) var shownFor = ""
    private(set) var line: String?
    private(set) var placeholder = searchWords().placeholder
    /// The highlighted row: the first, "Search Mail for “…”", from the start (rule 7).
    var selected: Int?
    /// Message mode's card shows (Calendar and Contacts).
    private(set) var carded = false
    /// Every result shows in Mail's list, with its words and the scope's switch; none while a place shows.
    private(set) var listing: SearchListing?
    /// Changed each time the field should take the focus (⇧⌘K, ⌥⌘F, the card shown).
    private(set) var focusSerial = 0

    /// The sidebar row the search is in or was started from, and whether it is searched alone (the scope's switch,
    /// which holds for the window's life: All Mailboxes at first).
    private var place: String?
    private var narrow = false
    /// The next suggestions answer an Enter or a chip taken off: the field takes their words.
    private var moving = false
    private var card: FindCard?

    /// The window the field is in: Mail's, or another app's for message mode.
    private var here: String {
        switch ClientModel.shared.tree.kind {
        case .calendar: "calendar"
        case .contacts: "contacts"
        default: "mail"
        }
    }

    private var session: FindCard? {
        if card == nil, let client = ClientModel.shared.client { card = client.find(listener: FindReceiver(model: self)) }
        return card
    }

    var selectedRow: GoToRow? {
        guard let selected, rows.indices.contains(selected) else { return nil }
        return rows[selected]
    }

    // MARK: The keys and the menus

    /// Search Messages (⇧⌘K) and Go to the Search Field (⌥⌘F), from the menus and Go To: in Mail the field takes the
    /// focus; in Calendar and Contacts Search Messages opens message mode. Go To's text, where its card shows, is handed
    /// over (docs/shortcuts.md, "Hand the text to the search field").
    func command(_ name: String) -> Bool {
        guard name == "search-messages" || name == "search-field" else { return false }
        let handed = GoToModel.shared.shown ? GoToModel.shared.text : ""
        if GoToModel.shared.shown { GoToModel.shared.close() }
        if here == "mail" {
            focusSerial += 1
            if !handed.isEmpty { edited(handed) }
        } else if name == "search-messages" {
            openCard(handed)
        } else {
            return false
        }
        return true
    }

    /// Message mode over Calendar's or Contacts' window: the card with its field, every mailbox searched.
    func openCard(_ text: String = "") {
        carded = true
        words = text
        query = SearchQuery(words: text, tokens: [])
        chips = []
        rows = []
        line = nil
        placeholder = searchWords().placeholder
        focusSerial += 1
        suggesting = true
        session?.open(query: query, place: nil, narrow: false, here: here)
    }

    // MARK: The field

    /// The field's words changed by the person: the suggestions open over the place shown, or follow the words.
    func edited(_ text: String) {
        guard text != words else { return }
        words = text
        if suggesting {
            session?.typed(words: text)
        } else {
            open(SearchQuery(words: text, tokens: query.tokens))
        }
    }

    private func open(_ query: SearchQuery) {
        suggesting = true
        if here == "mail" && listing == nil { place = hooks.place?() }
        session?.open(query: query, place: place, narrow: narrow, here: here)
    }

    func move(by step: Int) {
        let enabled = rows.indices.filter { !rows[$0].held }
        guard !enabled.isEmpty else { return }
        guard let selected, let at = enabled.firstIndex(of: selected) else {
            self.selected = step > 0 ? enabled.first : enabled.last
            return
        }
        self.selected = enabled[max(0, min(enabled.count - 1, at + step))]
    }

    /// Return, or a click on a row: the core does the row's one thing, on the rows of the field's words (rule 7).
    func enter(at index: Int? = nil) {
        if !suggesting {
            // The suggestions closed (a click elsewhere): Return lists every result, as a search field's does.
            guard !words.isEmpty || !query.tokens.isEmpty else { return }
            open(SearchQuery(words: words, tokens: query.tokens))
            return enter(at: 0)
        }
        let at = index ?? selected ?? 0
        if rows.indices.contains(at), rows[at].held { return }
        moving = true
        session?.enter(words: words, shownFor: shownFor, at: UInt32(at))
    }

    /// A chip's ×, or Delete at the field's start for the last chip.
    func untoken(at index: Int) {
        guard query.tokens.indices.contains(index) else { return }
        moving = true
        suggesting = true
        session?.untoken(at: UInt32(index))
    }

    /// Delete at the field's start: the last chip taken off; none, nothing.
    func untokenLast() -> Bool {
        guard words.isEmpty, !chips.isEmpty else { return false }
        untoken(at: chips.count - 1)
        return true
    }

    /// A click elsewhere: the suggestions close, what is typed kept.
    func dismiss() {
        guard suggesting else { return }
        suggesting = false
        rows = []
        selected = nil
        session?.close()
    }

    /// Escape: the field emptied, chips too, the search ended and the place given back; message mode's card closed.
    func escape() {
        let wasListing = listing != nil
        clear()
        session?.close()
        if carded {
            carded = false
            return
        }
        if wasListing { hooks.end?(place) }
        hooks.focusList?()
    }

    /// The search ended from elsewhere (a place chosen, Go To's "Go to Inbox"): the field empties, nothing more.
    func ended() {
        guard listing != nil || !words.isEmpty || !chips.isEmpty else { return }
        clear()
        session?.close()
    }

    private func clear() {
        words = ""
        query = SearchQuery(words: "", tokens: [])
        chips = []
        placeholder = searchWords().placeholder
        rows = []
        line = nil
        selected = nil
        suggesting = false
        listing = nil
    }

    // MARK: The scope

    /// The scope's switch, or a sidebar place clicked while results show: one new search, the question kept.
    func scope(place key: String?, narrow: Bool) {
        guard let listing else { return }
        if let key { place = key }
        self.narrow = narrow
        session?.list(query: listing.query, place: place, narrow: narrow)
    }

    /// A search carried here from another window (Go To's search row, message mode's Return, a person's Show Mail).
    func search(_ query: SearchQuery) {
        words = query.words
        self.query = query
        chips = []
        suggesting = false
        if listing == nil { place = hooks.place?() }
        session?.list(query: query, place: place, narrow: narrow)
    }

    // MARK: What the core says

    fileprivate func suggested(_ suggestions: Suggestions) {
        guard suggesting else { return }
        if moving {
            words = suggestions.query.words
            moving = false
        }
        query = suggestions.query
        chips = suggestions.chips
        placeholder = suggestions.placeholder
        line = suggestions.line
        let grown = suggestions.shownFor == shownFor && suggestions.rows.count > rows.count
            && zip(rows, suggestions.rows).allSatisfy { $0.id == $1.id }
        shownFor = suggestions.shownFor
        rows = suggestions.rows
        // Rows appended below never move the highlight (rule 7); new words highlight the first row again.
        if !grown || selected == nil { selected = rows.firstIndex { !$0.held } }
    }

    fileprivate func listed(_ listing: SearchListing) {
        moving = false
        suggesting = false
        rows = []
        selected = nil
        query = listing.query
        words = listing.query.words
        chips = listing.chips
        placeholder = listing.placeholder
        self.listing = listing
        if !listing.narrows { narrow = false }
        hooks.show?(listing)
    }

    fileprivate func opened(_ key: String) {
        moving = false
        suggesting = false
        rows = []
        selected = nil
        hooks.open?(key)
    }

    fileprivate func shown(_ route: Route) {
        moving = false
        let wasCarded = carded
        clear()
        carded = false
        if wasCarded { session?.close() }
        ClientModel.shared.show(.mail, route: route)
    }

    fileprivate func refused(_ words: String) {
        moving = false
        ClientModel.shared.note("Search: \(words)")
        ClientModel.shared.say(words)
    }

    fileprivate func closed() {
        moving = false
    }
}

/// What Mail's window does for its own field's search (set by mac/Mail/Viewer/SearchField.swift): the place it shows,
/// the results shown in its list, a found message opened in its pane, the search ended and the focus given to the list.
struct MailSearchHooks {
    /// The sidebar row the window shows.
    var place: (@MainActor () -> String?)?
    var show: (@MainActor (SearchListing) -> Void)?
    var open: (@MainActor (String) -> Void)?
    /// The search ended, the last place chosen shown.
    var end: (@MainActor (String?) -> Void)?
    var focusList: (@MainActor () -> Void)?
}

/// What cera-client tells one field's search, taken to the main actor in the order it came.
final class FindReceiver: FindListener {
    /// Set once, as the field makes its session.
    nonisolated(unsafe) private weak var model: FindModel?

    init(model: FindModel) { self.model = model }

    func suggested(suggestions: Suggestions) { onMain { [weak model] in model?.suggested(suggestions) } }
    func listing(listing: SearchListing) { onMain { [weak model] in model?.listed(listing) } }
    func opened(key: String) { onMain { [weak model] in model?.opened(key) } }
    func show(route: Route) { onMain { [weak model] in model?.shown(route) } }
    func refused(words: String) { onMain { [weak model] in model?.refused(words) } }
    func closed() { onMain { [weak model] in model?.closed() } }
}
#endif
