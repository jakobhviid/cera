// What an AI agent sees of the Calendar window (mac/Shared/Looking/): the view and the period it shows, how many
// events it lays out, the search typed and the event whose card is open; never an account the agent does not see.
#if !CERA_CORE
import AppKit
import CeraClientBridge

extension Looking {
    @MainActor
    static func sayCalendar() {
        let before = shows
        shows = { window, seen in
            let model = ClientModel.shared
            let said = before(window, seen)
            // Only the app's own window: the rest say what they said.
            guard said["shows"] == "accounts", case .connected? = model.connection else { return said }
            let calendar = CalendarModel.shared
            let account = { (key: String) in String(calendar.eventKey(key).split(separator: "/").first ?? "") }
            let events = calendar.rows.filter { $0.kind == "event" && seen.contains(account($0.key)) }
            var now = ["shows": "calendar", "view": CalendarWords.name(calendar.view), "period": calendar.head?.title ?? ""]
            now["events"] = String(events.count)
            if calendar.searching, !calendar.find.isEmpty { now["find"] = calendar.find }
            if let opened = calendar.openedRow, seen.contains(account(opened.key)) { now["opened"] = opened.title }
            return now
        }
    }
}
#endif
