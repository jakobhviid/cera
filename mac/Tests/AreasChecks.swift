// The areas' order (mac/Shared/States/AreaOrder.swift; DESIGN.md, "Moving between the areas"), run by mac/check.py.
import Darwin

@main
@MainActor
struct AreasChecks {
    static var failures = 0

    static func check(_ condition: Bool, _ what: String) {
        if !condition {
            failures += 1
            print("FAILED: \(what)")
        }
    }

    static func main() {
        let all = [true, true, true] // Mail: sidebar, list, message
        check(AreaOrder.next(inSight: all, current: 0, last: nil, forward: true) == 1, "Tab from the sidebar goes to the list")
        check(AreaOrder.next(inSight: all, current: 1, last: nil, forward: true) == 2, "Tab from the list goes to the message")
        check(AreaOrder.next(inSight: all, current: 2, last: nil, forward: true) == 0, "round again from the message")
        check(AreaOrder.next(inSight: all, current: 0, last: nil, forward: false) == 2, "Shift+Tab goes the other way")
        let folded = [false, true, true] // the sidebar hidden
        check(AreaOrder.next(inSight: folded, current: 2, last: nil, forward: true) == 1, "a hidden area is skipped")
        check(AreaOrder.next(inSight: folded, current: 1, last: nil, forward: false) == 2, "skipped going back too")
        let alone = [false, true, false] // no message open, the sidebar hidden
        check(AreaOrder.next(inSight: alone, current: 1, last: nil, forward: true) == nil, "with no other area in sight the focus stays")
        check(AreaOrder.next(inSight: all, current: nil, last: 1, forward: true) == 2, "from a toolbar's button to the area after the one last in")
        check(AreaOrder.next(inSight: alone, current: nil, last: 1, forward: true) == 1, "from a button back to the only area in sight")
        check(AreaOrder.next(inSight: all, current: nil, last: nil, forward: true) == 0, "with none before, the first area")
        check(AreaOrder.next(inSight: all, current: nil, last: nil, forward: false) == 2, "with none before, going back, the last")
        check(AreaOrder.next(inSight: [], current: nil, last: nil, forward: true) == nil, "no areas, nothing")
        print(failures == 0 ? "areas: all checks passed" : "areas: \(failures) failed")
        if failures > 0 { exit(1) }
    }
}
