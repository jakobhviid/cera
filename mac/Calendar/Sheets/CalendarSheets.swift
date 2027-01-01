// The calendars' sheets in Cera Calendar (docs/design/mac.md, 3.3; DESIGN.md, "Calendars, Proton's extras", "Get Info /
// Calendar Settings", "Import and export, a basic"): New Calendar…, Subscribe to Calendar…, Add Holidays…, a
// calendar's Settings, Import…, Export… and Delete Calendar…. Each is a form the core holds (remote::calendar_sheet,
// cera_core::calendar_sheets): this model shows the sheet the core last gave, sends each change and the action, moves
// the files through the open and save panels, and asks after an export or an import while its sheet shows. Every word,
// every field, every check and whether the action may be pressed are the core's.
#if !CERA_CORE
import AppKit
import CeraClientBridge
import Observation
import SwiftUI
import UniformTypeIdentifiers

@MainActor
@Observable
final class CalendarSheets {
    static let shared = CalendarSheets()

    /// The sheet open, as the core last gave it.
    var sheet: CalendarSheet?
    /// The booking page Edit Booking Page… is open on (`<account>/<page>`), for its Delete.
    private var editingPage: String?
    /// The action's request is on its way.
    private(set) var working = false
    /// A question before the action goes on (an import's, Delete Calendar…'s).
    var confirm: Confirming?
    /// An export or an import, on its way or ended.
    var job: CalendarJob?
    /// How many of the sheet's questions were answered yes.
    private var asked: UInt32 = 0

    struct Confirming: Identifiable {
        let id = UUID()
        let question: Question
        let details: [String]
        let yes: () -> Void
    }

    private func ask(_ request: CalendarRequest, tail: Data = Data(), then: @escaping (CalendarAnswer, Data) -> Void) {
        guard let client = ClientModel.shared.client else { return }
        Task {
            let filed = await client.calendarFile(request: request, tail: tail)
            then(filed.answer, filed.file)
        }
    }

    /// What the core answered a sheet's request: the sheet again, done, a question, a job, or why not.
    private func told(_ answer: CalendarAnswer, again: (() -> Void)? = nil) {
        working = false
        switch answer {
        case .sheet(let given):
            sheet = given
        case .done(let said, _, _, _):
            sheet = nil
            asked = 0
            if !said.isEmpty { EventModel.shared.say(said, undo: false) }
        case .confirm(let question, let link, let said, let details):
            confirm = Confirming(question: question, details: details) { [weak self] in
                if let link, let url = URL(string: link) {
                    if NSWorkspace.shared.open(url), let said { EventModel.shared.say(said, undo: false) }
                    return
                }
                // A holiday calendar or a booking page is taken off here (no password): the core asked once, and does it on
                // the yes.
                if let again {
                    again()
                    return
                }
                self?.act(asked: (self?.asked ?? 0) + 1)
            }
        case .job(let given):
            sheet = nil
            asked = 0
            job = given
            follow(given.session)
        case .refused(let words, _):
            EventModel.shared.say(words, undo: false)
        default:
            break
        }
    }

    // MARK: The sheets

    /// Opens the sheet `name` (`new-calendar`, `subscribe-calendar`, `add-holidays`, `calendar-settings`, `import`) for
    /// `calendar`, or the one chosen in the sidebar; `text` an address to subscribe to.
    func open(_ name: String, calendar: String? = nil, text: String? = nil, then: (() -> Void)? = nil) {
        guard sheet == nil, job == nil else { return }
        editingPage = name == "edit-booking-page" ? calendar : nil
        asked = 0
        let request = CalendarRequest.sheet(sheet: name, calendar: calendar ?? CalendarModel.shared.chosenCalendar, text: text,
                                            languages: Locale.preferredLanguages)
        ask(request) { [self] answer, _ in
            told(answer)
            then?()
        }
    }

    func set(_ field: String, _ value: String) {
        guard let session = sheet?.session else { return }
        ask(.sheetEdit(session: session, edit: .set(field: field, value: value))) { [self] answer, _ in
            if case .sheet = answer { told(answer) }
        }
    }

    func addReminder(_ field: String) {
        guard let session = sheet?.session else { return }
        ask(.sheetEdit(session: session, edit: .addReminder(field: field))) { [self] answer, _ in told(answer) }
    }

    func removeReminder(_ field: String, at: Int) {
        guard let session = sheet?.session else { return }
        ask(.sheetEdit(session: session, edit: .removeReminder(field: field, at: UInt32(at)))) { [self] answer, _ in told(answer) }
    }

    func setReminder(_ field: String, at: Int, value: String, email: Bool) {
        guard let session = sheet?.session else { return }
        ask(.sheetEdit(session: session, edit: .setReminder(field: field, at: UInt32(at), value: value, email: email))) { [self] answer, _ in told(answer) }
    }

    /// The action (Create, Subscribe, Add, Save, Import), with the questions already answered yes.
    func act(asked: UInt32 = 0) {
        guard let session = sheet?.session, !working else { return }
        self.asked = asked
        working = true
        ask(.sheetDo(session: session, asked: asked)) { [self] answer, _ in told(answer) }
    }

    func close() {
        if let session = sheet?.session {
            ask(.sheetClose(session: session)) { _, _ in }
        }
        sheet = nil
        working = false
        asked = 0
    }

    // MARK: Import's file

    func chooseFile() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [UTType(filenameExtension: "ics"), UTType("public.calendar-event")].compactMap { $0 }
        panel.allowsMultipleSelection = false
        panel.canChooseDirectories = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        file(url)
    }

    /// The file chosen, or opened from outside, read by the core for the calendar chosen.
    func file(_ url: URL) {
        guard let session = sheet?.session else { return }
        let name = url.lastPathComponent
        var tail = Data()
        var file = ImportFile(name: name, length: 0, unreadable: nil)
        do {
            let size = UInt64(try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0)
            if size > longestImportFile() {
                file = ImportFile(name: name, length: size, unreadable: nil)
            } else {
                tail = try Data(contentsOf: url)
                file = ImportFile(name: name, length: UInt64(tail.count), unreadable: nil)
            }
        } catch {
            file = ImportFile(name: name, length: 0, unreadable: error.localizedDescription)
        }
        ask(.sheetFile(session: session, file: file), tail: tail) { [self] answer, _ in told(answer) }
    }

    /// Import… on the file `url` (opened with Cera Calendar, or dropped on the grid or a calendar's row, `into` that
    /// calendar, `<account>/<calendar>`, chosen in the sheet).
    func importOpened(_ url: URL, into calendar: String? = nil) {
        open("import", calendar: calendar) { [self] in
            if sheet != nil { file(url) }
        }
    }

    // MARK: Delete, export, jobs

    func deleteCalendar(_ key: String, confirmed: Bool = false) {
        ask(.deleteCalendar(calendar: key, confirmed: confirmed)) { [self] answer, _ in
            told(answer) { [self] in deleteCalendar(key, confirmed: true) }
        }
    }

    // MARK: Booking pages

    /// A sheet's Delete (`delete-booking-page` in Edit Booking Page…): the sheet closes, and the page's Delete asks
    /// first, as its row's menu does.
    func deleteFromSheet(_ act: String) {
        guard let page = editingPage else { return }
        close()
        booking(page, act: act)
    }

    /// An act of a booking page's row (`copy-booking-link`, `delete-booking-page`): the link goes on the pasteboard
    /// as the core words it; a delete asks first, and goes on once answered yes.
    func booking(_ key: String, act: String, confirmed: Bool = false) {
        ask(.booking(key: key, act: act, confirmed: confirmed)) { [self] answer, _ in
            if case .copied(let text, let said) = answer {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
                EventModel.shared.say(said, undo: false)
                return
            }
            told(answer) { [self] in booking(key, act: act, confirmed: true) }
        }
    }

    func addTime(_ field: String) {
        guard let session = sheet?.session else { return }
        ask(.sheetEdit(session: session, edit: .addTime(field: field))) { [self] answer, _ in told(answer) }
    }

    func removeTime(_ field: String, at: Int) {
        guard let session = sheet?.session else { return }
        ask(.sheetEdit(session: session, edit: .removeTime(field: field, at: UInt32(at)))) { [self] answer, _ in told(answer) }
    }

    func setTime(_ field: String, at: Int, day: String, from: String, to: String) {
        guard let session = sheet?.session else { return }
        ask(.sheetEdit(session: session, edit: .setTime(field: field, at: UInt32(at), day: day, from: from, to: to))) { [self] answer, _ in told(answer) }
    }

    func export(_ key: String) {
        guard job == nil else { return }
        ask(.export(calendar: key)) { [self] answer, _ in told(answer) }
    }

    /// Asks after the job four times a second while its sheet shows, as GNOME's dialog looks.
    private func follow(_ session: UInt64) {
        Task {
            while let shown = job, shown.session == session, shown.running {
                try? await Task.sleep(for: .milliseconds(250))
                guard let client = ClientModel.shared.client else { return }
                let answer = await client.calendar(request: .job(session: session))
                guard job?.session == session else { return }
                if case .job(let now) = answer {
                    job = now
                    if !now.running, let said = now.said { EventModel.shared.say(said, undo: false) }
                } else {
                    job = nil
                }
            }
        }
    }

    /// Save ICS File…: the save panel named as the core names the file, then the file written.
    func saveFile() {
        guard let shown = job, !shown.file.isEmpty else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = shown.file
        panel.allowedContentTypes = [UTType(filenameExtension: "ics")].compactMap { $0 }
        guard panel.runModal() == .OK, let url = panel.url else { return }
        ask(.jobFile(session: shown.session)) { answer, file in
            guard case .file(_, let said) = answer else { return }
            do {
                try file.write(to: url, options: .atomic)
                EventModel.shared.say(said, undo: false)
            } catch {
                EventModel.shared.say(error.localizedDescription, undo: false)
            }
        }
    }

    /// Cancel or Close: a job on its way stops, nothing more asked of Proton.
    func endJob() {
        if let session = job?.session {
            ask(.jobStop(session: session)) { _, _ in }
        }
        job = nil
    }
}
#endif
