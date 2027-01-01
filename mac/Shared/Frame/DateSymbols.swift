// The month and weekday names the core writes the Calendar's dates with on the Mac (`cera_calendar::view::DateNames`,
// given by the core process, mac/Core/MacPlatform.swift), and the one source of them for the Dock tile plug-in
// (mac/DockTile/), which has no connection to the core: the weekday over Cera Calendar's icon with the app not running
// is the running app's word for it, from the same names.
import Foundation

enum DateSymbols {
    /// The date formatter of the person's first language, not `Locale.current`: Cera's bundle is English alone, and the
    /// current locale resolves to the languages the bundle has, so a Danish Mac would be given English names.
    static func formatter() -> DateFormatter {
        let formatter = DateFormatter()
        formatter.locale = Locale.preferredLanguages.first.map { Locale(identifier: $0) } ?? .current
        return formatter
    }

    /// Foundation's weekdays start on Sunday; the core's on Monday.
    static func mondayFirst(_ names: [String]) -> [String] { Array(names.dropFirst()) + names.prefix(1) }

    /// The short weekday names, Monday first, as the core is given them.
    static func shortWeekdays() -> [String] { mondayFirst(formatter().shortWeekdaySymbols ?? []) }

    /// Today's short weekday name, as the core names it for the Dock tile (`cera_core::remote::frame`'s date row):
    /// `names[weekday]`, Monday first, in the system calendar's day.
    static func shortWeekday(of date: Date, calendar: Calendar = .current) -> String {
        let names = shortWeekdays()
        // Foundation's weekday is 1 for Sunday; the core's index 0 for Monday.
        let monday = (calendar.component(.weekday, from: date) + 5) % 7
        return names.indices.contains(monday) ? names[monday] : ""
    }
}
