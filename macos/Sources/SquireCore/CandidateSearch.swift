/// How a session walks the HID entries of one route. macOS lists one entry per vendor collection, so one receiver
/// shows up three times (ff00..ff02), and two receivers of the same product (e.g. the Omni that came with the mouse
/// next to the one in use) show up interleaved. "Asleep" (ff aa, no real reply) holds for one physical interface
/// only: another receiver of the same product may hold the device. Same rule as squirelib/session.py, which moves
/// on to the next hidraw node after an asleep answer.
public enum CandidateSearch {
    /// What to do after one entry.
    public enum Step: Equatable {
        /// Done (a reply, or a write that ran): look no further.
        case stop
        /// Definitive for this interface (asleep): skip its other collections, try the next interface.
        case nextInterface
        /// Nothing definitive (no reply, error): try the next entry.
        case next
    }

    /// Entries grouped per physical interface (same key), interfaces in order of first appearance, entries in their
    /// listed order.
    public static func grouped<T, K: Hashable>(_ items: [T], by key: (T) -> K) -> [[T]] {
        var order: [K] = []
        var groups: [K: [T]] = [:]
        for item in items {
            let k = key(item)
            if groups[k] == nil { order.append(k) }
            groups[k, default: []].append(item)
        }
        return order.map { groups[$0]! }
    }

    /// Visits `items` interface by interface until `visit` returns `.stop`. Returns whether it stopped.
    @discardableResult
    public static func run<T, K: Hashable>(_ items: [T], interface key: (T) -> K, _ visit: (T) -> Step) -> Bool {
        for group in grouped(items, by: key) {
            entries: for item in group {
                switch visit(item) {
                case .stop: return true
                case .nextInterface: break entries
                case .next: continue
                }
            }
        }
        return false
    }

    /// The step for a status: a reply stops, asleep ends the interface, anything else tries the next entry.
    public static func step(_ status: Exchange.Status) -> Step {
        switch status {
        case .ok: return .stop
        case .asleep: return .nextInterface
        case .noResponse, .error: return .next
        }
    }
}
