// The calendars' sheets drawn (docs/design/mac.md, 3.3): the core's fields in their order as a grouped form, Cancel and
// the default action at the foot, the banner for what stops the action; an export's or an import's progress with its
// buttons; the questions an import and Delete Calendar… ask. The words, the fields and the choices are the core's
// (cera_core::calendar_sheets); this draws them and sends what the person does.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import SwiftUI

struct CalendarSheetView: View {
    let sheets: CalendarSheets
    let sheet: CalendarSheet
    /// The field that takes the keys: the first text field, so typing a name right after File, New Calendar… goes
    /// into it and not into the Account menu above it (Apple's Layout: focus the first field a person fills in).
    @FocusState private var focus: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Text(sheet.title).font(.headline).padding([.top, .horizontal], 20)
            if !sheet.about.isEmpty {
                Text(sheet.about).font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 20).padding(.top, 6)
            }
            if let banner = sheet.banner {
                Label(banner, systemImage: "exclamationmark.triangle.fill")
                    .font(.callout).foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
                    .padding(.horizontal, 20).padding(.top, 8)
                    .accessibilityAddTraits(.isStaticText)
            }
            Form {
                ForEach(groups(sheet.fields.filter { $0.kind != "delete" }), id: \.first?.key) { group in
                    Section {
                        ForEach(group.filter { $0.kind != "section" }, id: \.key) { field in
                            SheetFieldView(sheets: sheets, field: field, focus: $focus)
                        }
                    } header: {
                        if let head = group.first, head.kind == "section" {
                            Text(head.title)
                        }
                    } footer: {
                        if let head = group.first, head.kind == "section", !head.detail.isEmpty {
                            Text(head.detail).foregroundStyle(.secondary)
                        }
                    }
                }
            }
            .formStyle(.grouped)
            .scrollContentBackground(.hidden)
            .onAppear { focus = sheet.fields.first(where: { $0.kind == "text" && $0.enabled })?.key }
            HStack {
                // A sheet's Delete (a booking page's, the core's field of kind `delete`) at the foot's leading end; it
                // asks first, as the row's menu does.
                if let delete = sheet.fields.first(where: { $0.kind == "delete" }) {
                    Button(delete.title, role: .destructive) { sheets.deleteFromSheet(delete.key) }
                        .disabled(sheets.working)
                }
                Spacer()
                Button(sheet.cancel, role: .cancel) { sheets.close() }
                    .keyboardShortcut(.cancelAction)
                Button(sheet.action) { sheets.act() }
                    .keyboardShortcut(.defaultAction)
                    .disabled(!sheet.ready || sheets.working)
            }
            .padding(20)
        }
        .frame(width: 460, height: height)
    }

    /// Tall enough for its fields without the form scrolling (a sheet keeps the height it opens with), up to what a
    /// small screen holds.
    private var height: CGFloat {
        var rows: CGFloat = 0
        for field in sheet.fields {
            switch field.kind {
            case "section": rows += field.detail.isEmpty ? 40 : 60
            case "colours": rows += 80
            case "reminders": rows += 50 + CGFloat(field.reminders.count) * 36
            case "times": rows += 50 + CGFloat(field.times?.rows.count ?? 0) * 40
            case "switch": rows += field.detail.isEmpty ? 36 : 52
            case "choice": rows += field.detail.isEmpty ? 44 : 64
            default: rows += 44
            }
        }
        let head: CGFloat = 60 + (sheet.about.isEmpty ? 0 : 50) + (sheet.banner == nil ? 0 : 50)
        return min(680, max(300, head + rows + 90))
    }

    /// The fields cut at each section's heading, the heading first in its group.
    private func groups(_ fields: [SheetField]) -> [[SheetField]] {
        var all: [[SheetField]] = [[]]
        for field in fields {
            if field.kind == "section", !(all.last?.isEmpty ?? true) { all.append([]) }
            all[all.count - 1].append(field)
        }
        return all.filter { !$0.isEmpty }
    }
}

private struct SheetFieldView: View {
    let sheets: CalendarSheets
    let field: SheetField
    var focus: FocusState<String?>.Binding
    @State private var typed = ""

    var body: some View {
        switch field.kind {
        case "text":
            TextField(field.title, text: $typed)
                .focused(focus, equals: field.key)
                .disabled(!field.enabled)
                .onAppear { typed = field.value }
                .onChange(of: typed) { _, now in
                    if now != field.value { sheets.set(field.key, now) }
                }
                .onSubmit { sheets.act() }
        case "choice":
            Picker(field.title, selection: Binding(get: { field.value }, set: { sheets.set(field.key, $0) })) {
                ForEach(field.choices, id: \.value) { choice in Text(choice.words).tag(choice.value) }
            }
            .disabled(!field.enabled)
            if !field.detail.isEmpty {
                Text(field.detail).font(.caption).foregroundStyle(.secondary)
            }
        case "switch":
            Toggle(isOn: Binding(get: { field.value == "true" }, set: { sheets.set(field.key, $0 ? "true" : "false") })) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(field.title)
                    if !field.detail.isEmpty { Text(field.detail).font(.caption).foregroundStyle(.secondary) }
                }
            }
            .disabled(!field.enabled)
        case "times":
            if let times = field.times { WeeklyTimes(sheets: sheets, field: field, times: times) }
        case "colours":
            Colours(sheets: sheets, field: field)
        case "info":
            LabeledContent(field.title) { Text(field.value).textSelection(.enabled) }
        case "reminders":
            Reminders(sheets: sheets, field: field)
        case "file":
            HStack {
                Button(field.title) { sheets.chooseFile() }
                Text(field.value.isEmpty ? field.detail : field.value)
                    .foregroundStyle(field.value.isEmpty ? .secondary : .primary)
                    .lineLimit(1).truncationMode(.middle)
            }
        default:
            EmptyView()
        }
    }
}

/// Proton's colours as dots, the chosen one ringed.
private struct Colours: View {
    let sheets: CalendarSheets
    let field: SheetField

    var body: some View {
        let columns = Array(repeating: GridItem(.fixed(22), spacing: 6), count: 10)
        LazyVGrid(columns: columns, alignment: .leading, spacing: 6) {
            ForEach(field.choices, id: \.value) { choice in
                let chosen = choice.value.caseInsensitiveCompare(field.value) == .orderedSame
                Button { sheets.set(field.key, choice.value) } label: {
                    Circle().fill(calendarColour(choice.value)).frame(width: 18, height: 18)
                        .overlay { if chosen { Circle().stroke(Color.primary, lineWidth: 2).frame(width: 22, height: 22) } }
                }
                .buttonStyle(.plain)
                .help(choice.value)
                .accessibilityLabel(choice.words)
                .accessibilityAddTraits(chosen ? .isSelected : [])
            }
        }
        .disabled(!field.enabled)
        .accessibilityElement(children: .contain)
        .accessibilityLabel(field.title)
    }
}

/// The reminders' rows, each its time and kind and a remove button, and Add Notification.
private struct Reminders: View {
    let sheets: CalendarSheets
    let field: SheetField

    var body: some View {
        ForEach(Array(field.reminders.enumerated()), id: \.offset) { at, row in
            HStack {
                Picker(row.said, selection: Binding(get: { row.value }, set: { sheets.setReminder(field.key, at: at, value: $0, email: row.email) })) {
                    ForEach(row.choices, id: \.value) { choice in Text(choice.words).tag(choice.value) }
                }
                .labelsHidden()
                Picker(row.said, selection: Binding(get: { row.email ? 1 : 0 }, set: { sheets.setReminder(field.key, at: at, value: row.value, email: $0 == 1) })) {
                    ForEach(Array(field.kinds.enumerated()), id: \.offset) { index, kind in Text(kind.words).tag(index) }
                }
                .labelsHidden()
                .fixedSize()
                Button { sheets.removeReminder(field.key, at: at) } label: { Image(systemName: "minus.circle") }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(field.remove)
                    .help(field.remove)
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(row.said)
        }
        Button { sheets.addReminder(field.key) } label: { Label(field.add, systemImage: "plus") }
            .buttonStyle(.borderless)
    }
}

/// A booking page's weekly times: each a day and the quarters of an hour it runs from and to, with a remove button,
/// and Add Time. The choices and the words are the core's (cera_core::booking_form).
private struct WeeklyTimes: View {
    let sheets: CalendarSheets
    let field: SheetField
    let times: SheetTimes

    var body: some View {
        ForEach(Array(times.rows.enumerated()), id: \.offset) { at, row in
            HStack {
                Picker(times.day, selection: Binding(get: { row.day }, set: { sheets.setTime(field.key, at: at, day: $0, from: row.from, to: row.to) })) {
                    ForEach(times.days, id: \.value) { choice in Text(choice.words).tag(choice.value) }
                }
                .labelsHidden()
                .accessibilityLabel(times.day)
                Picker(times.from, selection: Binding(get: { row.from }, set: { sheets.setTime(field.key, at: at, day: row.day, from: $0, to: row.to) })) {
                    ForEach(times.starts, id: \.value) { choice in Text(choice.words).tag(choice.value) }
                }
                .labelsHidden()
                .accessibilityLabel(times.from)
                Text(times.to).foregroundStyle(.secondary)
                Picker(times.to, selection: Binding(get: { row.to }, set: { sheets.setTime(field.key, at: at, day: row.day, from: row.from, to: $0) })) {
                    ForEach(times.ends, id: \.value) { choice in Text(choice.words).tag(choice.value) }
                }
                .labelsHidden()
                .accessibilityLabel(times.to)
                Button { sheets.removeTime(field.key, at: at) } label: { Image(systemName: "minus.circle") }
                    .buttonStyle(.borderless)
                    .accessibilityLabel(times.remove)
                    .help(times.remove)
            }
            .accessibilityElement(children: .contain)
            .accessibilityLabel(row.said)
        }
        Button { sheets.addTime(field.key) } label: { Label(times.add, systemImage: "plus") }
            .buttonStyle(.borderless)
    }
}

/// An export or an import: its words, its bar, the lines under it and its buttons.
struct CalendarJobView: View {
    let sheets: CalendarSheets
    let job: CalendarJob

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(job.title).font(.headline)
            Text(job.words).fixedSize(horizontal: false, vertical: true).textSelection(.enabled)
            if job.running {
                if job.total > 0 {
                    ProgressView(value: Double(job.done), total: Double(job.total))
                } else {
                    ProgressView().progressViewStyle(.linear)
                }
            }
            if !job.lines.isEmpty {
                ScrollView {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(Array(job.lines.enumerated()), id: \.offset) { _, line in
                            Text(line).font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 160)
            }
            HStack {
                Spacer()
                Button(job.close, role: .cancel) { sheets.endJob() }
                    .keyboardShortcut(.cancelAction)
                if !job.save.isEmpty {
                    Button(job.save) { sheets.saveFile() }
                        .keyboardShortcut(.defaultAction)
                        .disabled(job.file.isEmpty)
                }
            }
        }
        .padding(20)
        .frame(width: 440)
    }
}

/// The core's question before an import goes on or Proton's page opens: its words, the details under a disclosure, and
/// its buttons, the cancel the default.
struct CalendarConfirmView: View {
    let sheets: CalendarSheets
    let confirming: CalendarSheets.Confirming

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text(confirming.question.title).font(.headline)
            Text(confirming.question.words).fixedSize(horizontal: false, vertical: true)
            if let first = confirming.details.first {
                DisclosureGroup(first) {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 4) {
                            ForEach(Array(confirming.details.dropFirst().enumerated()), id: \.offset) { _, line in
                                Text(line).font(.callout).foregroundStyle(.secondary).textSelection(.enabled)
                            }
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    .frame(maxHeight: 160)
                }
            }
            HStack {
                Spacer()
                Button(confirming.question.cancel, role: .cancel) { sheets.confirm = nil }
                    .keyboardShortcut(.defaultAction)
                if !confirming.question.confirm.isEmpty {
                    Button(confirming.question.confirm, role: confirming.question.destructive ? .destructive : nil) {
                        sheets.confirm = nil
                        confirming.yes()
                    }
                }
            }
        }
        .padding(20)
        .frame(width: 440)
    }
}
#endif
