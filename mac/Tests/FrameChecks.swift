// The frame's checks (mac/check.py): where each process finds the others in the tree, the socket's addresses at the
// lengths section 6 names, a real socket on a long path, a message across it, and the peer requirement's text.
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
            let client = try LineSocket.connect(path: path)
            let served = try LineSocket.accept(on: listener)
            var hello = Message(type: "hello")
            hello.kind = .contacts
            hello.text = "across \(path.utf8.count) bytes"
            try client.send(hello)
            let received = served.receive()
            check(received?.kind == .contacts && received?.text == hello.text, "a message crosses a long path")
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

        check(PeerCheck.requirement(team: "T", identifiers: ["a", "b"])
              == "anchor apple generic and certificate leaf[subject.OU] = \"T\" and (identifier \"a\" or identifier \"b\")",
              "the requirement's text")

        if failures > 0 { exit(1) }
        print("frame: all passed")
    }
}
