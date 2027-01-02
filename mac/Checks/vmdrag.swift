// A real pointer and key, for the macOS test VMs: what `cliclick` does not send. A drag needs a real mouse-down, a
// run of leftMouseDragged events in steps and a mouse-up, or AppKit starts no drag session (W22P7: synthetic drags
// from Mail's sidebar and list only followed the selection and left Customize Toolbar's sheet stuck). The events are
// posted to the session's HID tap, as a person's would be; positions are points, as `cliclick` takes them
// (`cliclick p` says where the pointer is). Never osascript. Compiled on the VM when needed, never installed there:
//
//   mac/Checks/vmdrag.sh FROM_X,FROM_Y TO_X,TO_Y [options]      the script copies, compiles and runs it on VM 1 or 2
//   vmdrag drag X1,Y1 X2,Y2 [--steps 30] [--delay 8] [--settle 400] [--hold 250] [--mods cmd,shift,alt,ctrl]
//   vmdrag click X,Y [--count 1|2] [--mods ...] [--right]
//   vmdrag down X,Y [--mods ...]      vmdrag to X,Y [--steps 20]      vmdrag up X,Y [--mods ...]
//                                     the same drag in parts, a look (screencapture) between them: `to` drags the
//                                     held button from where the pointer is to the point, in steps, without releasing
//   vmdrag move X,Y                   the pointer alone, no button
//   vmdrag key CODE [--mods ...]      a key by its virtual code: Return 36, Escape 53, Tab 48, Space 49, arrows 123 to 126
//   vmdrag scroll X,Y DY [--dx DX]    the wheel over a point, DY lines (negative scrolls down), and with --dx the sideways
//                                     wheel DX lines (negative scrolls right), as a trackpad's sideways swipe sends
//   vmdrag pos                        where the pointer is
//
// `drag`: the pointer moves to the start, the button goes down, waits --hold ms (a drag from a table row or a
// sidebar item wants the press held a moment), moves in --steps equal steps with --delay (8) ms between them (the first move
// past the drag threshold starts the session), waits --settle ms over the target (a drop target highlights after a
// moment), then the button goes up. A modifier in --mods is held through all of it: it is on every event and is also
// pressed and released as its own key, so an app reading the modifier state sees it.
import AppKit
import CoreGraphics
import Foundation

func fail(_ words: String) -> Never {
    FileHandle.standardError.write((words + "\n").data(using: .utf8)!)
    exit(2)
}

func point(_ text: String) -> CGPoint {
    let parts = text.split(separator: ",")
    guard parts.count == 2, let x = Double(parts[0]), let y = Double(parts[1]) else { fail("not a point: \(text)") }
    return CGPoint(x: x, y: y)
}

let modifierKeys: [(String, CGKeyCode, CGEventFlags)] = [
    ("cmd", 55, .maskCommand), ("shift", 56, .maskShift), ("alt", 58, .maskAlternate), ("ctrl", 59, .maskControl),
]

func flags(_ names: [String]) -> CGEventFlags {
    var result: CGEventFlags = []
    for name in names {
        guard let found = modifierKeys.first(where: { $0.0 == name }) else { fail("not a modifier: \(name)") }
        result.insert(found.2)
    }
    return result
}

let source = CGEventSource(stateID: .hidSystemState)
func pause(_ milliseconds: Int) { usleep(UInt32(milliseconds) * 1000) }

// Where the last event went, so a dragged event carries the movement as a real one does (AppKit and SwiftUI's drag
// gestures read `deltaX`, `deltaY`, the timestamp and the pressure of what they are given).
var last = CGEvent(source: nil)?.location ?? .zero

func post(_ type: CGEventType, _ at: CGPoint, _ mods: CGEventFlags, button: CGMouseButton = .left, count: Int = 1) {
    guard let event = CGEvent(mouseEventSource: source, mouseType: type, mouseCursorPosition: at, mouseButton: button)
    else { fail("no event") }
    event.flags = mods
    event.timestamp = CGEventTimestamp(clock_gettime_nsec_np(CLOCK_UPTIME_RAW))
    event.setIntegerValueField(.mouseEventClickState, value: Int64(count))
    event.setIntegerValueField(.mouseEventDeltaX, value: Int64((at.x - last.x).rounded()))
    event.setIntegerValueField(.mouseEventDeltaY, value: Int64((at.y - last.y).rounded()))
    switch type {
    case .leftMouseDown, .leftMouseDragged, .rightMouseDown: event.setDoubleValueField(.mouseEventPressure, value: 1)
    default: break
    }
    last = at
    event.post(tap: .cghidEventTap)
}

func modifiers(_ names: [String], down: Bool) {
    var held: CGEventFlags = []
    let wanted = names.compactMap { name in modifierKeys.first(where: { $0.0 == name }) }
    for key in down ? wanted : wanted.reversed() {
        if down { held.insert(key.2) } else { held.remove(key.2) }
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: key.1, keyDown: down) else { continue }
        event.type = .flagsChanged
        event.flags = down ? held : []
        event.post(tap: .cghidEventTap)
        pause(30)
    }
}

var arguments = Array(CommandLine.arguments.dropFirst())
guard let command = arguments.first else { fail("usage: vmdrag drag|click|down|move|up|key|scroll|pos ...") }
arguments.removeFirst()

func option(_ name: String, _ fallback: Int) -> Int {
    guard let at = arguments.firstIndex(of: "--\(name)"), at + 1 < arguments.count, let value = Int(arguments[at + 1])
    else { return fallback }
    return value
}
func mods() -> [String] {
    guard let at = arguments.firstIndex(of: "--mods"), at + 1 < arguments.count else { return [] }
    return arguments[at + 1].split(separator: ",").map(String.init)
}
let valued: Set<String> = ["--mods", "--steps", "--hold", "--settle", "--count", "--delay", "--dx"]
let plain: [String] = {
    var values: [String] = []
    var skip = false
    for argument in arguments {
        if skip { skip = false; continue }
        if valued.contains(argument) { skip = true; continue }
        if argument == "--right" { continue }
        values.append(argument)
    }
    return values
}()
func positional(_ index: Int) -> String {
    guard index < plain.count else { fail("missing argument \(index + 1)") }
    return plain[index]
}

let names = mods()
let held = flags(names)

switch command {
case "pos":
    let at = CGEvent(source: nil)?.location ?? .zero
    print("\(Int(at.x)),\(Int(at.y))")
case "move":
    post(.mouseMoved, point(positional(0)), held)
case "down":
    let at = point(positional(0))
    post(.mouseMoved, at, held); pause(60)
    modifiers(names, down: true)
    post(.leftMouseDown, at, held)
case "to":
    let target = point(positional(0))
    let start = CGEvent(source: nil)?.location ?? target
    let steps = max(2, option("steps", 20))
    for step in 1...steps {
        let t = Double(step) / Double(steps)
        post(.leftMouseDragged, CGPoint(x: start.x + (target.x - start.x) * t, y: start.y + (target.y - start.y) * t), held)
        pause(8)
    }
case "up":
    post(.leftMouseUp, point(positional(0)), held)
    modifiers(names, down: false)
case "click":
    let at = point(positional(0))
    let right = arguments.contains("--right")
    let count = option("count", 1)
    post(.mouseMoved, at, held); pause(80)
    modifiers(names, down: true)
    for n in 1...count {
        post(right ? .rightMouseDown : .leftMouseDown, at, held, button: right ? .right : .left, count: n)
        pause(40)
        post(right ? .rightMouseUp : .leftMouseUp, at, held, button: right ? .right : .left, count: n)
        pause(60)
    }
    modifiers(names, down: false)
case "drag":
    let from = point(positional(0)), to = point(positional(1))
    let steps = max(2, option("steps", 30))
    post(.mouseMoved, from, held); pause(120)
    modifiers(names, down: true)
    post(.leftMouseDown, from, held)
    pause(option("hold", 250))
    for step in 1...steps {
        let t = Double(step) / Double(steps)
        post(.leftMouseDragged, CGPoint(x: from.x + (to.x - from.x) * t, y: from.y + (to.y - from.y) * t), held)
        pause(option("delay", 8))
    }
    pause(option("settle", 400))
    post(.leftMouseUp, to, held)
    pause(60)
    modifiers(names, down: false)
case "key":
    guard let code = UInt16(positional(0)) else { fail("a key is its virtual code") }
    modifiers(names, down: true)
    for down in [true, false] {
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: CGKeyCode(code), keyDown: down)
        else { fail("no event") }
        event.flags = held
        event.post(tap: .cghidEventTap)
        pause(30)
    }
    modifiers(names, down: false)
case "scroll":
    let at = point(positional(0))
    post(.mouseMoved, at, held); pause(80)
    guard let lines = Int32(positional(1)),
          let event = CGEvent(scrollWheelEvent2Source: source, units: .line, wheelCount: 2, wheel1: lines, wheel2: Int32(option("dx", 0)), wheel3: 0)
    else { fail("a scroll is a point and a number of lines") }
    event.post(tap: .cghidEventTap)
default:
    fail("unknown command \(command)")
}
