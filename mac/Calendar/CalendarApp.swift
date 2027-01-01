// Cera Calendar: its window (mac/Calendar/: the sidebar, the period and Search Events), the sign-in window, and the
// menus and the Dock menu the core makes (mac/Shared/Client/Menus.swift). A `Window` scene has no File menu of its
// own, so the core's is a menu of its own, as Contacts' is.
import SwiftUI

@main
struct CalendarApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    private let model = ClientModel.shared

    init() {
        ClientModel.shared.start()
        Looking.sayCalendar()
        IntentCheck.launch()
        // Where the window is, for the next opening (the view and the day).
        KeptPlace.shared.follow { .calendar(view: CalendarModel.shared.view, date: CalendarModel.shared.date) }
        // `.ics` files opened with Cera Calendar: Import… on the first, which asks the calendar before anything is
        // added; a `webcal:` link: Subscribe to Calendar… with its address, Proton asked nothing until Subscribe.
        Outside.shared.handler = { urls in
            ClientModel.shared.present()
            if let file = urls.first(where: \.isFileURL) {
                CalendarSheets.shared.importOpened(file)
            } else if let link = urls.first(where: { ["webcal", "webcals"].contains($0.scheme?.lowercased() ?? "") }) {
                CalendarSheets.shared.open("subscribe-calendar", text: link.absoluteString)
            }
        }
    }

    var body: some Scene {
        SwiftUI.Window(Tree.current.name(of: .calendar), id: "main") { CalendarWindow(model: model).goToCard() }
            .defaultLaunchBehavior(GoToModel.startedForGoTo ? .suppressed : .automatic)
            .restorationBehavior(GoToModel.startedForGoTo ? .disabled : .automatic)
            .commands {
                CoreMenus(model: model)
                CoreMenu(model: model, key: "file")
                CoreMenu(model: model, key: "event")
                CommandGroup(replacing: .undoRedo) {
                    Button(CalendarWords.undo) { EventModel.shared.undo() }
                        .keyboardShortcut("z")
                        .disabled(!EventModel.shared.canUndo)
                }
            }
        SignInWindow(model: model)
        KeyboardShortcutsWindow(model: model)
        SettingsWindow(model: model)
    }
}
