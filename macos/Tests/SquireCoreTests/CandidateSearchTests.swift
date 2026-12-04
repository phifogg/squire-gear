import Testing
@testable import SquireCore

/// Two Omni receivers of the same product: IOKit lists their collections interleaved (three each, one per vendor
/// page). The spare one answers ff aa (nothing paired) and must not hide the receiver that holds the device.
@Suite struct CandidateSearchTests {
    /// One IOKit entry: the receiver (USB location) it belongs to and what a query on it answers.
    private struct Entry: Equatable {
        var location: Int
        var page: Int
        var answer: Exchange.Status
    }

    private let spare = 0x2121330, main = 0x2121340

    /// Listing order seen on the owner's Mac with both receivers plugged in (2026-12-04).
    private func interleaved(spareFirst: Bool) -> [Entry] {
        let (a, b) = spareFirst ? (spare, main) : (main, spare)
        return [0xff02, 0xff00, 0xff01].flatMap { page in
            [Entry(location: a, page: page, answer: a == spare ? .asleep : .ok),
             Entry(location: b, page: page, answer: b == spare ? .asleep : .ok)]
        }
    }

    /// The entries a search visits, in order.
    private func visited(_ entries: [Entry]) -> (stopped: Bool, visited: [Entry]) {
        var seen: [Entry] = []
        let stopped = CandidateSearch.run(entries, interface: { $0.location }) { entry in
            seen.append(entry)
            return CandidateSearch.step(entry.answer)
        }
        return (stopped, seen)
    }

    @Test func groupsByInterfaceInOrderOfFirstAppearance() {
        let groups = CandidateSearch.grouped(interleaved(spareFirst: true), by: { $0.location })
        #expect(groups.map { $0.map(\.location) } == [[spare, spare, spare], [main, main, main]])
        #expect(groups[0].map(\.page) == [0xff02, 0xff00, 0xff01])
    }

    @Test func asleepOnTheSpareReceiverTriesTheOther() {
        let r = visited(interleaved(spareFirst: true))
        #expect(r.stopped)
        // one query on the spare receiver (asleep ends it), then the first collection of the main one answers
        #expect(r.visited.map(\.location) == [spare, main])
    }

    @Test func mainReceiverFirstStopsAtOnce() {
        let r = visited(interleaved(spareFirst: false))
        #expect(r.stopped)
        #expect(r.visited.map(\.location) == [main])
    }

    @Test func asleepEverywhereAsksEachReceiverOnce() {
        let entries = interleaved(spareFirst: true).map { Entry(location: $0.location, page: $0.page, answer: .asleep) }
        let r = visited(entries)
        #expect(!r.stopped)
        #expect(r.visited.map(\.location) == [spare, main])
    }

    @Test func noReplyTriesTheNextCollection() {
        // one receiver: no reply on ff02, a reply on ff00 (same as before the change)
        let entries = [Entry(location: main, page: 0xff02, answer: .noResponse),
                       Entry(location: main, page: 0xff00, answer: .ok),
                       Entry(location: main, page: 0xff01, answer: .ok)]
        let r = visited(entries)
        #expect(r.stopped)
        #expect(r.visited.map(\.page) == [0xff02, 0xff00])
    }

    @Test func steps() {
        #expect(CandidateSearch.step(.ok) == .stop)
        #expect(CandidateSearch.step(.asleep) == .nextInterface)
        #expect(CandidateSearch.step(.noResponse) == .next)
        #expect(CandidateSearch.step(.error) == .next)
    }
}
