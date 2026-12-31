// Share Calendar… in Cera Calendar (DESIGN.md, "Calendars, Proton's extras"): People (Proton users invited to see all
// a calendar's events or to edit them) and Links (an address anyone can subscribe to), as one sheet the core holds in a
// session (remote::calendar_share, cera_core::calendar_share): this model shows the sheet the core last gave and sends
// each change; on a free plan the sheet is the core's upgrade notice. Every word, row, field and refusal is the core's,
// as GNOME's dialog draws them (linux/cera/src/calendar/share.rs).
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import SwiftUI

@MainActor
@Observable
final class ShareModel {
    static let shared = ShareModel()

    /// The sheet open, as the core last gave it.
    var sheet: ShareSheet?
    /// What the core said of the last change, under the sections.
    private(set) var said: String?

    private func ask(_ request: CalendarRequest) {
        guard let client = ClientModel.shared.client else { return }
        Task {
            let answer = await client.calendar(request: request)
            switch answer {
            case .share(let given, let said, let copy):
                sheet = given
                self.said = said
                if let copy, !copy.isEmpty { Self.copy(copy) }
            case .refused(let words, _):
                EventModel.shared.say(words, undo: false)
            default:
                break
            }
        }
    }

    static func copy(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
    }

    /// Share Calendar… for `calendar` (`account/calendar`), from its row's menu.
    func open(_ calendar: String) {
        guard sheet == nil else { return }
        said = nil
        ask(.share(calendar: calendar))
    }

    func edit(_ edit: ShareEdit) {
        guard let session = sheet?.session else { return }
        ask(.shareEdit(session: session, edit: edit))
    }

    /// The link's address copied here, with the core's words for it.
    func copyLink(_ link: String) {
        Self.copy(link)
        said = sheet?.copied
    }

    func close() {
        guard let session = sheet?.session else { return }
        sheet = nil
        said = nil
        guard let client = ClientModel.shared.client else { return }
        Task { _ = await client.calendar(request: .shareClose(session: session)) }
    }
}

struct ShareShown: Identifiable {
    let sheet: ShareSheet
    var id: UInt64 { sheet.session }
}

struct ShareSheetView: View {
    let share: ShareModel
    let sheet: ShareSheet

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(sheet.title).font(.headline)
            if let upgrade = sheet.upgrade {
                Text(upgrade).fixedSize(horizontal: false, vertical: true)
                HStack {
                    Spacer()
                    Button(sheet.close) { share.close() }.keyboardShortcut(.cancelAction)
                    Button(sheet.openInBrowser) {
                        if let url = URL(string: sheet.link) { NSWorkspace.shared.open(url) }
                        share.close()
                    }
                    .keyboardShortcut(.defaultAction)
                }
            } else {
                if let banner = sheet.banner {
                    Text(banner).font(.callout).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
                }
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        ForEach(sheet.sections, id: \.key) { section in
                            ShareSectionView(share: share, section: section)
                        }
                    }
                }
                HStack {
                    Text(share.said ?? "").font(.callout).foregroundStyle(.secondary)
                    Spacer()
                    Button(sheet.close) { share.close() }.keyboardShortcut(.cancelAction)
                }
            }
        }
        .padding(18)
        .frame(width: 500)
        .frame(minHeight: sheet.upgrade == nil ? 460 : nil)
    }
}

/// People or Links: the section's words, its rows, its fields and its action.
private struct ShareSectionView: View {
    let share: ShareModel
    let section: ShareSection
    /// What is typed and chosen in the section's fields, sent with its action.
    @State private var typed: [String: String] = [:]
    @State private var labelling: ShareRow?
    @State private var label = ""
    @State private var deleting: ShareRow?

    private func value(_ field: SheetField) -> String { typed[field.key] ?? field.value }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(section.title).font(.title3.weight(.semibold)).accessibilityAddTraits(.isHeader)
            Text(section.about).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            ForEach(section.rows, id: \.key) { row in rowView(row) }
            ForEach(section.fields, id: \.key) { field in fieldView(field) }
            if !section.action.isEmpty {
                HStack {
                    Spacer()
                    Button(section.action) { act() }
                        .disabled(section.key == "people" && value(field("emails")).trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
        }
        .sheet(item: $labelling) { row in
            if let ask = row.label {
                VStack(alignment: .leading, spacing: 10) {
                    Text(ask.title).font(.headline)
                    Text(ask.about).font(.callout).foregroundStyle(.secondary)
                    TextField(ask.placeholder, text: $label).textFieldStyle(.roundedBorder)
                    HStack {
                        Spacer()
                        Button(ask.cancel) { labelling = nil }.keyboardShortcut(.cancelAction)
                        Button(ask.save) {
                            share.edit(.label(link: row.key, label: label))
                            labelling = nil
                        }
                        .keyboardShortcut(.defaultAction)
                    }
                }
                .padding(18)
                .frame(width: 360)
            }
        }
        .alert(deleting?.confirm?.title ?? "", isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), presenting: deleting) { row in
            Button(row.confirm?.confirm ?? "", role: .destructive) { share.edit(.deleteLink(link: row.key)) }
            Button(row.confirm?.cancel ?? "", role: .cancel) {}
        } message: { row in
            Text(row.confirm?.words ?? "")
        }
    }

    private func field(_ key: String) -> SheetField {
        section.fields.first { $0.key == key } ?? SheetField(key: key, kind: "", title: "", detail: "", value: "", enabled: false, limit: 0, choices: [],
                                                                search: false, reminders: [], kinds: [], add: "", remove: "", times: nil)
    }

    private func act() {
        switch section.key {
        case "people":
            share.edit(.invite(emails: value(field("emails")), access: value(field("access"))))
            typed["emails"] = ""
        case "links":
            share.edit(.makeLink(access: value(field("link-access")), label: value(field("label"))))
            typed["label"] = ""
        default:
            break
        }
    }

    @ViewBuilder
    private func rowView(_ row: ShareRow) -> some View {
        HStack(alignment: .firstTextBaseline) {
            VStack(alignment: .leading, spacing: 1) {
                Text(row.title).lineLimit(1).truncationMode(.middle)
                if !row.under.isEmpty { Text(row.under).font(.caption).foregroundStyle(.secondary) }
            }
            Spacer(minLength: 6)
            if !row.choices.isEmpty {
                Picker(row.choicesSaid, selection: Binding(get: { row.value }, set: { share.edit(.access(person: row.key, access: $0)) })) {
                    ForEach(row.choices, id: \.value) { choice in Text(choice.words).tag(choice.value) }
                }
                .labelsHidden()
                .fixedSize()
                .accessibilityLabel(row.choicesSaid)
            }
            ForEach(row.acts, id: \.act) { act in
                Button(act.title) { perform(act.act, row) }.disabled(!act.served)
            }
        }
        .accessibilityElement(children: .contain)
    }

    private func perform(_ act: String, _ row: ShareRow) {
        switch act {
        case "remove": share.edit(.stop(person: row.key))
        case "copy": share.copyLink(row.link)
        case "label":
            label = row.label?.value ?? ""
            labelling = row
        case "delete": deleting = row
        default: ClientModel.shared.note("a share act this build does not do yet: \(act)")
        }
    }

    @ViewBuilder
    private func fieldView(_ field: SheetField) -> some View {
        switch field.kind {
        case "text":
            TextField(field.title, text: Binding(get: { value(field) }, set: { typed[field.key] = $0 }))
                .textFieldStyle(.roundedBorder)
                .onSubmit { if field.key == "emails" { act() } }
        case "choice":
            Picker(field.title, selection: Binding(get: { value(field) }, set: { now in
                typed[field.key] = now
                // A new link's access says what it means under it: the core says it again.
                if field.key == "link-access" { share.edit(.linkAccess(access: now)) }
            })) {
                ForEach(field.choices, id: \.value) { choice in Text(choice.words).tag(choice.value) }
            }
            if !field.detail.isEmpty {
                Text(field.detail).font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
        case "info":
            Text(field.value).font(.callout).foregroundStyle(.secondary)
        default:
            EmptyView()
        }
    }
}

extension ShareRow: @retroactive Identifiable {
    public var id: String { key }
}
#endif
