// Mail's scope bar over search results (DESIGN.md, "Search": "a switch over the results, Mail's scope bar"): All
// Mailboxes or the place searched, named as the subtitle names it; the choice holds for the window's life. A click is
// one new search, the question and its tokens kept. None where a Folder or Label token names the place. The words, the
// tooltips and which is chosen are the core's (`SearchListing::bar`).
#if CERA_MAIL
import CeraClientBridge
import SwiftUI

struct SearchScopeBar: View {
    let bar: ScopeBar
    /// The window's own search field.
    let model: FindModel

    var body: some View {
        HStack {
            Picker(bar.label, selection: Binding(get: { bar.narrow }, set: { choose($0) })) {
                Text(bar.all).help(bar.allTip).tag(false)
                if !bar.place.isEmpty { Text(bar.place).help(bar.placeTip).tag(true) }
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .fixedSize()
            .accessibilityLabel(bar.label)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
    }

    private func choose(_ narrow: Bool) {
        guard narrow != bar.narrow else { return }
        model.scope(place: bar.placeKey.isEmpty ? nil : bar.placeKey, narrow: narrow)
    }
}
#endif
