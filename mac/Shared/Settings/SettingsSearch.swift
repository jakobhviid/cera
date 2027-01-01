// Settings' search field (docs/design/mac-revamp.md, "Settings"; DESIGN.md, "Settings and Preferences"; D-0059): the
// field at the sidebar's top, as System Settings has it. What it finds, in which order, and where each result goes are
// the core's (View::SettingsSearch, `cera_core::settings_rows::find`, the filter GNOME's Preferences draws too); this
// sends the words typed and draws the results in the sidebar's place. Nothing here decides.
#if !CERA_CORE
import CeraClientBridge
import Observation
import SwiftUI

/// The words typed and what the core found for them.
@MainActor @Observable
final class SettingsSearch {
    /// The field's words; empty shows the pages.
    var text = "" {
        didSet { if text != oldValue { ask() } }
    }
    private(set) var found: [SettingsFound] = []
    /// The result Return opens: the first as the results come, else the one the person moved to.
    var selected: String?
    /// The core has answered the words typed (so No Results is not said before it has).
    private(set) var answered = false

    private var view: OpenView?
    private var generation = 0

    var searching: Bool { !text.trimmingCharacters(in: .whitespaces).isEmpty }
    var words: SettingsSearchWords { settingsSearchWords(typed: text) }

    private func ask() {
        view?.close()
        view = nil
        generation += 1
        answered = false
        guard searching else {
            found = []
            selected = nil
            return
        }
        view = ClientModel.shared.open(.settingsSearch(find: text), listener: SettingsSearchListener(search: self, generation: generation))
    }

    func told(_ rows: [SettingsFound], generation: Int) {
        guard generation == self.generation else { return }
        found = rows
        answered = true
        if !rows.contains(where: { $0.key == selected }) { selected = rows.first?.key }
    }

    /// The result chosen: its page shown, its setting brought into view, as Go To's result opens it.
    func open(_ key: String?, model: ClientModel) {
        guard let result = found.first(where: { $0.key == key }) else { return }
        selected = result.key
        model.showSetting(at: result.target)
    }

    func close() {
        view?.close()
        view = nil
    }
}

final class SettingsSearchListener: ViewListener, @unchecked Sendable {
    private weak var search: SettingsSearch?
    private let generation: Int

    init(search: SettingsSearch, generation: Int) {
        self.search = search
        self.generation = generation
    }

    func rows(rows: ViewRows) {
        guard case .settingsSearch(let found) = rows else { return }
        let generation = self.generation
        onMain { [weak search] in search?.told(found, generation: generation) }
    }

    func selected(selection: Selection) {}
    func follow(key: String, select: Bool) {}
}

/// The results in the sidebar's place: each its page's tile, its title and where it is under it, the one Return opens
/// selected; No Results where nothing matches.
struct SettingsResults: View {
    let model: ClientModel
    @Bindable var search: SettingsSearch

    var body: some View {
        if search.found.isEmpty {
            if search.answered {
                EmptyState(title: search.words.noResults, symbol: "magnifyingglass", words: search.words.noResultsWords)
            } else {
                Color.clear
            }
        } else {
            List(selection: Binding(get: { search.selected }, set: { search.open($0, model: model) })) {
                ForEach(search.found, id: \.key) { result in
                    Label {
                        VStack(alignment: .leading, spacing: 1) {
                            Text(result.title).lineLimit(1)
                            if !result.place.isEmpty {
                                Text(result.place).font(.subheadline).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                            }
                        }
                    } icon: {
                        PageTile(page: result.page)
                    }
                    .tag(result.key)
                    .help(result.place.isEmpty ? result.title : "\(result.title), \(result.place)")
                    .accessibilityElement(children: .combine)
                }
            }
            .listStyle(.sidebar)
        }
    }
}
#endif
