// Spotlight's index, written by the core process alone (docs/design/mac.md, "Spotlight"; cera-bridge's `Spotlight`):
// what the core says of the kinds the person turned on in Settings, Privacy and Security (Show in Spotlight), one
// domain of Core Spotlight each, so a kind turned off is removed whole by its domain. The index lives outside Cera's
// encrypted store, which is why nothing goes into it unasked: names, titles, days and senders, never a message's text
// (`cera_core::remote::spotlight`). The words and what a click opens are the core's; this makes the items and keeps
// the writes in order. A click on a result is `CoreDelegate.application(_:continue:)`.
import CeraCoreBridge
import CoreSpotlight
import Foundation
import OSLog
import UniformTypeIdentifiers

final class SpotlightIndex: Spotlight, @unchecked Sendable {
    private let log: Logger
    private let domainPrefix: String
    private let writes: AsyncStream<Write>.Continuation

    private enum Write {
        case replace(IndexKind, [Indexed])
        case remove(IndexKind)
    }

    init(tree: Tree) {
        log = tree.log
        domainPrefix = "\(tree.identifier(of: .core)).spotlight."
        let (stream, continuation) = AsyncStream<Write>.makeStream()
        writes = continuation
        let writer = Writer(log: tree.log, domainPrefix: domainPrefix)
        // One writer, in the order the core said things: a kind turned off and on again ends as it was last said.
        Task.detached { for await write in stream { await writer.do(write) } }
    }

    func replace(kind: IndexKind, items: [Indexed]) { writes.yield(.replace(kind, items)) }
    func remove(kind: IndexKind) { writes.yield(.remove(kind)) }

    private actor Writer {
        let log: Logger
        let domainPrefix: String
        let index = CSSearchableIndex.default()
        /// What this run wrote of each kind, to take out what the next writing no longer holds. Unknown for a kind
        /// before this run wrote it: the first writing of a kind clears its domain.
        var written: [String: Set<String>] = [:]

        init(log: Logger, domainPrefix: String) {
            self.log = log
            self.domainPrefix = domainPrefix
        }

        func domain(_ kind: IndexKind) -> String {
            switch kind {
            case .contact: domainPrefix + "contact"
            case .event: domainPrefix + "event"
            case .message: domainPrefix + "message"
            }
        }

        func `do`(_ write: Write) async {
            switch write {
            case .remove(let kind):
                let domain = domain(kind)
                do {
                    try await index.deleteSearchableItems(withDomainIdentifiers: [domain])
                    written[domain] = []
                    log.notice("Spotlight: \(domain, privacy: .public) removed")
                } catch {
                    log.error("Spotlight: \(domain, privacy: .public) not removed: \(error.localizedDescription, privacy: .public)")
                }
            case .replace(let kind, let items):
                await replace(kind, items)
            }
        }

        private func replace(_ kind: IndexKind, _ items: [Indexed]) async {
            let domain = domain(kind)
            do {
                if written[domain] == nil { try await index.deleteSearchableItems(withDomainIdentifiers: [domain]) }
                let made = items.map { item(kind, $0, domain: domain) }
                for start in stride(from: 0, to: made.count, by: 500) {
                    try await index.indexSearchableItems(Array(made[start..<min(start + 500, made.count)]))
                }
                let now = Set(items.map(\.id))
                let gone = (written[domain] ?? []).subtracting(now)
                if !gone.isEmpty { try await index.deleteSearchableItems(withIdentifiers: Array(gone)) }
                written[domain] = now
                log.notice("Spotlight: \(domain, privacy: .public) holds \(now.count) items")
            } catch {
                log.error("Spotlight: \(domain, privacy: .public) not written: \(error.localizedDescription, privacy: .public)")
            }
        }

        private func item(_ kind: IndexKind, _ item: Indexed, domain: String) -> CSSearchableItem {
            let type: UTType = switch kind {
            case .contact: .contact
            case .event: .calendarEvent
            case .message: .emailMessage
            }
            let attributes = CSSearchableItemAttributeSet(contentType: type)
            attributes.title = item.title
            attributes.displayName = item.title
            attributes.contentDescription = item.detail
            if let at = item.at {
                let date = Date(timeIntervalSince1970: TimeInterval(at))
                switch kind {
                case .event:
                    attributes.startDate = date
                    attributes.allDay = NSNumber(value: item.allDay)
                case .message: attributes.contentCreationDate = date
                case .contact: break
                }
            }
            let searchable = CSSearchableItem(uniqueIdentifier: item.id, domainIdentifier: domain, attributeSet: attributes)
            searchable.expirationDate = .distantFuture
            return searchable
        }
    }
}
