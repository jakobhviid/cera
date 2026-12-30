// Cera Calendar, empty for now: its window says hello from the core (mac/Shared/Frame/).
import SwiftUI

@main
struct CalendarApp: App {
    init() { Connection.shared.start() }

    var body: some Scene {
        Window(Tree.current.name(of: .calendar), id: "main") {
            FrameWindow(connection: Connection.shared) { EmptyView() }
        }
        .commands { FrameCommands(connection: Connection.shared) }
    }
}
