// The frame's checks (mac/check.py): where each process finds the others in the tree, the socket's addresses at the
// lengths section 6 names, a real socket on a long path, a frame across it, the wire's hello as cera-wire's own tests
// have it, and the peer requirement's text.
import Darwin
import Foundation

@main
@MainActor
struct FrameChecks {
    static var failures = 0

    static func check(_ condition: Bool, _ what: String) {
        if !condition {
            failures += 1
            print("FAILED: \(what)")
        }
    }

    static func main() {
        let root = URL(fileURLWithPath: "/Applications/Cera Mail.app")
        let calendar = Tree(kind: .calendar, identity: "dev.hviid.Cera", nameSuffix: "",
                            bundleURL: root.appendingPathComponent("Contents/Applications/Cera Calendar.app"))
        check(calendar.root.path == root.path, "a nested app finds the tree")
        let core = Tree(kind: .core, identity: "dev.hviid.Cera.Dev", nameSuffix: " Dev",
                        bundleURL: URL(fileURLWithPath: "/Applications/Cera Mail Dev.app/Contents/Helpers/Cera.app"))
        check(core.root.path == "/Applications/Cera Mail Dev.app", "the core finds the tree")
        check(core.bundleURL(of: .contacts).path
              == "/Applications/Cera Mail Dev.app/Contents/Applications/Cera Contacts.app", "Contacts' place")
        check(core.bundleURL(of: .core).path == "/Applications/Cera Mail Dev.app/Contents/Helpers/Cera.app",
              "the core's place")
        check(core.identifier(of: .core) == "dev.hviid.Cera.Dev.Core", "the core's identifier")
        check(core.identifier(of: .mail) == "dev.hviid.Cera.Dev", "Mail's identifier")
        let mail = Tree(kind: .mail, identity: "dev.hviid.Cera", nameSuffix: "", bundleURL: root)
        check(mail.bundleURL(of: .calendar).path == "/Applications/Cera Mail.app/Contents/Applications/Cera Calendar.app",
              "Mail finds Calendar")
        check(Tree.isTransient(URL(fileURLWithPath: "/private/var/folders/x/AppTranslocation/ABC/d/Cera Mail.app")),
              "a translocated tree goes away")
        check(!Tree.isTransient(URL(fileURLWithPath: "/Applications")), "Applications stays")
        check(Tree.inApplications(root), "a tree in Applications")
        check(Tree.inApplications(URL(fileURLWithPath: "/Applications/Mail/Cera Mail.app")), "a tree in a folder in Applications")
        for elsewhere in ["/Users/a/Applications/Cera Mail.app", "/Users/a/Downloads/Cera Mail.app", "/Applications"] {
            check(!Tree.inApplications(URL(fileURLWithPath: elsewhere)), "\(elsewhere) is not in Applications")
        }

        for length in [1, 103, 104, 200, 252] {
            let path = "/" + String(repeating: "a", count: length - 1)
            let address = try? unixAddress(path)
            check(address?.count == length + 3 && address?[0] == UInt8(length + 3), "an address for \(length) bytes")
        }
        check((try? unixAddress("/" + String(repeating: "a", count: 252))) == nil, "253 bytes is refused")

        // A real socket at 140 bytes, past sockaddr_un's 104, with a message across it.
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("cera-frame-checks")
        let deep = folder.path + "/" + String(repeating: "d", count: max(1, 140 - folder.path.utf8.count - 8))
        try? FileManager.default.createDirectory(atPath: deep, withIntermediateDirectories: true)
        let path = deep + "/s.sock"
        do {
            let listener = try listenUnix(path: path)
            let client = try UnixSocket.connect(path: path)
            let served = try UnixSocket.accept(on: listener)
            let hello = Hello(
                protocolNumber: Wire.protocolNumber, app: .contacts, version: "0.0.0", build: nil,
                tree: "across \(path.utf8.count) bytes")
            try client.send(hello, tail: Data([0, 1, 2]))
            let frame = served.receiveFrame()
            let received = frame?.message(Hello.self)
            check(received?.app == .contacts && received?.tree == hello.tree && frame?.tail == Data([0, 1, 2]),
                  "a frame crosses a long path")
            try served.write(Data("a line\n".utf8))
            check(client.readLine() == Data("a line".utf8), "a line crosses")
            check(served.peerProcess == getpid(), "the peer's process")
            check((try? listenUnix(path: path)) == nil, "a live socket is not taken over")
            client.close()
            served.close()
            close(listener)
            check((try? listenUnix(path: path)) != nil, "a socket left behind is taken over")
        } catch {
            check(false, "a socket on a long path: \(error)")
        }
        try? FileManager.default.removeItem(at: folder)

        wireChecks()

        check(PeerCheck.requirement(team: "T", identifiers: ["a", "b"])
              == "anchor apple generic and certificate leaf[subject.OU] = \"T\" and (identifier \"a\" or identifier \"b\")",
              "the requirement's text")

        if failures > 0 { exit(1) }
        print("frame: all passed")
    }

    /// The wire as cera-wire's tests have it (hello.rs, messages.rs, frame.rs): the same JSON values, both ways.
    static func wireChecks() {
        func json(_ data: Data?) -> NSDictionary? {
            data.flatMap { try? JSONSerialization.jsonObject(with: $0) as? NSDictionary }
        }
        func same<T: Encodable>(_ value: T, _ expected: String, _ what: String) {
            check(json(try? JSONEncoder().encode(value)) == json(Data(expected.utf8)), what)
        }
        let hello = Hello(
            protocolNumber: 1, app: .mail, version: "0.1.0", build: "202612261800", tree: "/Applications/Cera Mail.app")
        same(hello, #"{"protocol": 1, "app": "mail", "version": "0.1.0", "build": "202612261800", "tree": "/Applications/Cera Mail.app"}"#,
             "hello reads as its fixed shape")
        same(Hello(protocolNumber: 1, app: .calendar, version: "0.0.0", build: nil, tree: nil),
             #"{"protocol": 1, "app": "calendar", "version": "0.0.0", "build": null, "tree": null}"#,
             "a hello of one's own build says null")
        same(HelloAnswer.welcome(version: "0.1.0", build: "202612261800"),
             #"{"answer": "welcome", "protocol": 3, "version": "0.1.0", "build": "202612261800"}"#, "welcome")
        let later = #"{"protocol": 9, "app": "calendar", "version": "2.0.0", "build": null, "tree": null, "more": true}"#
        let read = try? JSONDecoder().decode(Hello.self, from: Data(later.utf8))
        check(read?.protocolNumber == 9 && read?.app == .calendar, "a hello with more than it knows still reads")
        let refused = #"{"answer": "refused", "why": "other-tree", "words": "Another copy of Cera is running from Downloads. Quit Cera there first.", "protocol": 1, "version": "0.1.0", "build": null, "tree": "/Users/a/Downloads/Cera Mail.app"}"#
        let answer = try? JSONDecoder().decode(HelloAnswer.self, from: Data(refused.utf8))
        check(answer?.answer == "refused" && answer?.why == "other-tree" && answer?.build == nil, "a refusal reads")
        same(ToCore.route(.present, to: .calendar), #"{"type": "route", "to": "calendar", "route": {"route": "present"}}"#,
             "a route")
        same(ToCore.command("mark-read", ask: 7), #"{"type": "command", "ask": 7, "command": {"name": "mark-read"}}"#,
             "a command")
        let routed = try? JSONDecoder().decode(FromCore.self, from: Data(#"{"type":"routed","route":{"route":"present"}}"#.utf8))
        check(routed?.type == "routed" && routed?.route?.route == "present", "routed reads")
        let done = try? JSONDecoder().decode(FromCore.self, from: Data(#"{"type":"answer","ask":1,"outcome":{"result":"done","changed":[2]}}"#.utf8))
        check(done?.ask == 1 && done?.outcome?.result == "done" && done?.outcome?.changed == [2], "an answer reads")
        // messages.rs, the_frames_messages_have_these_shapes.
        let holding = #"{"type": "holding", "page": {"title": "The Keychain Is Locked", "words": "W", "offers": [{"title": "Try Again", "command": "try-again"}, {"title": "Remove Account…", "command": "remove-kept-accounts", "destructive": true}, {"title": "Copy Troubleshooting Information"}]}}"#
        let page = (try? JSONDecoder().decode(FromCore.self, from: Data(holding.utf8)))?.holding
        check(page?.title == "The Keychain Is Locked" && page?.offers.map(\.command) == ["try-again", "remove-kept-accounts", nil]
              && page?.offers[1].destructive == true, "the core's page reads")
        let begun = try? JSONDecoder().decode(FromCore.self, from: Data(#"{"type": "sign-in-page", "ask": 3, "page": "https://account.proton.me/desktop/login", "code": "ABCD2345"}"#.utf8))
        check(begun?.ask == 3 && begun?.address == "https://account.proton.me/desktop/login" && begun?.code == "ABCD2345",
              "a sign-in's page reads")
        let ended = try? JSONDecoder().decode(FromCore.self, from: Data(#"{"type": "sign-in-ended", "ask": 3, "end": {"end": "signed-in", "account": "u1"}}"#.utf8))
        check(ended?.end?.end == "signed-in" && ended?.end?.account == "u1", "a sign-in's end reads")
        let quit = try? JSONDecoder().decode(FromCore.self, from: Data(#"{"type": "routed", "route": {"route": "quit"}}"#.utf8))
        check(quit?.route?.route == "quit", "Quit Cera's route reads")
        same(ToCore.signIn(ask: 3), #"{"type": "sign-in", "ask": 3}"#, "a sign-in")
        same(ToCore.cancelSignIn(ask: 3), #"{"type": "cancel-sign-in", "ask": 3}"#, "a sign-in cancelled")
        // messages.rs, an_agents_look_and_the_apps_answers_have_these_shapes.
        let looked = try? JSONDecoder().decode(
            FromCore.self, from: Data(#"{"type": "look", "ask": 5, "look": {"look": "windows", "seen": ["u1"]}}"#.utf8))
        check(looked?.type == "look" && looked?.ask == 5 && looked?.look?.look == "windows" && looked?.look?.seen == ["u1"],
              "a look at the windows reads")
        let picture = try? JSONDecoder().decode(
            FromCore.self, from: Data(#"{"type": "look", "ask": 6, "look": {"look": "picture", "window": "mail"}}"#.utf8))
        check(picture?.look?.look == "picture" && picture?.look?.window == "mail", "a look for a picture reads")
        same(LookAnswer(type: "shown", ask: 5, windows: [WireWindow(window: "mail", width: 900, height: 600, front: true, shows: [:])]),
             #"{"type": "shown", "ask": 5, "windows": [{"window": "mail", "width": 900, "height": 600, "front": true, "shows": {}}]}"#,
             "the windows said")
        same(LookAnswer(type: "drawn", ask: 6, drawn: WireDrawn(drawn: "picture", window: "mail", width: 900, height: 600)),
             #"{"type": "drawn", "ask": 6, "drawn": {"drawn": "picture", "window": "mail", "width": 900, "height": 600}}"#,
             "a window drawn")
        same(LookAnswer(type: "drawn", ask: 7, drawn: WireDrawn(drawn: "nothing", words: "None.")),
             #"{"type": "drawn", "ask": 7, "drawn": {"drawn": "nothing", "words": "None."}}"#, "no window drawn")
        // frame.rs: [head length u32 BE][tail length u32 BE][head][tail].
        let frame = Wire.frame(head: Data("{}".utf8), tail: Data([9]))
        check([UInt8](frame) == [0, 0, 0, 2, 0, 0, 0, 1, 0x7B, 0x7D, 9], "a frame's bytes")
        check(Wire.lengths(Data([0, 1, 0, 0, 0xFF, 0, 0, 1])) == (65536, 0xFF00_0001), "a frame's lengths")
    }
}
