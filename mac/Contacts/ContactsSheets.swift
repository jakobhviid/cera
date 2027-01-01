// The sheets of ContactsTransfer.swift: an import's question and progress, the duplicates, a card's code and the groups
// to choose from. Their words are the core's (cera_core::contacts::words); this file draws them.
#if !CERA_CORE
import CeraClientBridge
import SwiftUI

/// The import: the core's question (what was read, what could not be), the account to make them in where there are
/// several, then how far it is, with Stop.
struct ImportSheetView: View {
    @Bindable var contacts: ContactsModel

    var body: some View {
        if let open = contacts.importing {
            VStack(alignment: .leading, spacing: 12) {
                Text(open.question.title).font(.headline)
                ScrollView {
                    Text(open.question.words).frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled)
                }
                .frame(maxHeight: 220)
                if open.accounts.count > 1, !open.running {
                    Picker(contacts.formWord(\.account), selection: Binding(get: { contacts.importing?.account ?? "" },
                                                         set: { contacts.importing?.account = $0 })) {
                        ForEach(open.accounts, id: \.userId) { Text($0.label).tag($0.userId) }
                    }
                }
                if open.running {
                    HStack(spacing: 8) {
                        ProgressView().controlSize(.small)
                        Text(open.progress ?? "").foregroundStyle(.secondary).accessibilityAddTraits(.updatesFrequently)
                    }
                }
                HStack {
                    Spacer()
                    if open.running {
                        Button(open.stopping ? contacts.word(\.stopping) : contacts.word(\.stop)) { contacts.stopImport() }
                            .disabled(open.stopping)
                    } else {
                        Button(open.question.cancel, role: .cancel) { contacts.cancelImport() }
                            .keyboardShortcut(.cancelAction)
                        Button(open.question.confirm) { contacts.startImport() }.keyboardShortcut(.defaultAction)
                    }
                }
            }
            .padding(20)
            .frame(width: 460)
        }
    }
}

/// Look for Duplicates: each set with its name and who it may be, a Merge for it, and Merge All.
struct DuplicatesSheetView: View {
    @Bindable var contacts: ContactsModel

    var body: some View {
        if let open = contacts.duplicates {
            VStack(alignment: .leading, spacing: 12) {
                Text(open.title).font(.headline)
                Text(open.words).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                List(Array(open.sets.enumerated()), id: \.offset) { _, set in
                    HStack {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(set.name)
                            Text(set.others).font(.caption).foregroundStyle(.secondary)
                            if let whose = set.whose { Text(whose).font(.caption).foregroundStyle(.secondary) }
                        }
                        Spacer()
                        Button(contacts.word(\.merge)) { contacts.merge([set.keys], fromSheet: true) }
                    }
                    .accessibilityElement(children: .combine)
                }
                .frame(minHeight: 160)
                HStack {
                    if open.sets.count > 1 {
                        Button(contacts.word(\.mergeAll)) { contacts.merge(open.sets.map(\.keys), fromSheet: true) }
                    }
                    Spacer()
                    Button(contacts.word(\.done)) { contacts.duplicates = nil }.keyboardShortcut(.defaultAction)
                }
            }
            .padding(20)
            .frame(width: 480, height: 420)
            .modifier(ContactsAlerts(contacts: contacts))
        }
    }
}

/// A card as a code, its modules drawn as the core gave them (the quiet edge is among them, light).
struct ShareSheetView: View {
    @Bindable var contacts: ContactsModel

    var body: some View {
        if let open = contacts.sharing {
            VStack(spacing: 12) {
                Text(open.name).font(.headline)
                Canvas { context, size in
                    let side = open.side
                    let cell = min(size.width, size.height) / CGFloat(side)
                    context.fill(Path(CGRect(origin: .zero, size: size)), with: .color(.white))
                    for row in 0..<side {
                        for column in 0..<side where open.dark[row * side + column] {
                            context.fill(Path(CGRect(x: CGFloat(column) * cell, y: CGFloat(row) * cell,
                                                     width: cell + 0.5, height: cell + 0.5)), with: .color(.black))
                        }
                    }
                }
                .frame(width: 260, height: 260)
                .accessibilityLabel(open.label)
                Text(open.caption).font(.callout).multilineTextAlignment(.center).fixedSize(horizontal: false, vertical: true)
                if let note = open.note {
                    Text(note.words).font(.caption).foregroundStyle(.secondary).multilineTextAlignment(.center)
                        .fixedSize(horizontal: false, vertical: true)
                }
                Button(contacts.word(\.done)) { contacts.sharing = nil }.keyboardShortcut(.defaultAction)
            }
            .padding(20)
            .frame(width: 340)
        }
    }
}

/// Add to Group for the contacts selected: the groups they can join, with how many are in each.
struct GroupChoiceSheetView: View {
    @Bindable var contacts: ContactsModel

    var body: some View {
        if let open = contacts.choosingGroup {
            VStack(alignment: .leading, spacing: 12) {
                Text(open.title).font(.headline)
                Text(open.words).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                List(open.groups, id: \.key) { group in
                    Button {
                        contacts.add(open.keys, toGroup: group.key)
                    } label: {
                        HStack {
                            Image(systemName: "person.2").foregroundStyle(colour(group.colour))
                            Text(group.name)
                            Spacer()
                            Text("\(group.members)").foregroundStyle(.secondary).monospacedDigit()
                        }
                    }
                    .buttonStyle(.plain)
                }
                .frame(minHeight: 140)
                HStack {
                    Spacer()
                    Button(contacts.word(\.cancel), role: .cancel) { contacts.choosingGroup = nil }.keyboardShortcut(.cancelAction)
                }
            }
            .padding(20)
            .frame(width: 400, height: 340)
        }
    }

    private func colour(_ hex: String) -> Color {
        guard hex.hasPrefix("#"), let value = UInt32(hex.dropFirst(), radix: 16) else { return .secondary }
        return Color(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255,
                     blue: Double(value & 0xFF) / 255)
    }
}
#endif
