import Foundation
import IOKit
import IOKit.hid
import SquireCore

/// Device sessions for keyboard and mouse (batteries, settings reads, verified writes) on top of IOKitTransport.
/// Every packet comes from `Packet.build`, i.e. only commands on the allowlist in SquireCore (Commands.swift) are
/// ever written: the battery queries, the mouse and keyboard settings reads, and the writes + save, which the app
/// sends only after an explicit Apply. One device session at a time, also across processes (DeviceLock, shared
/// with squire.py). Transport rules (vendor collections only, bounded waits, one fresh IOHIDDevice per request)
/// are in IOKitTransport.
public final class HIDReader {
    private let transport = IOKitTransport()

    public struct Result {
        public var batteries: [Battery]
        public var diagnostics: [String]
    }

    public struct SettingsResult {
        public var settings: MouseSettings
        public var diagnostics: [String]
    }

    public struct KeyboardSettingsResult {
        public var settings: KeyboardSettings
        public var diagnostics: [String]
    }

    public init() {}

    // MARK: batteries

    public func read() -> Result {
        DeviceLock.run {
            var log: [String] = []
            let devices = transport.listDevices(log: &log)
            var found: [String: Battery] = [:]   // by model id
            for target in Target.all {
                if found[target.device]?.percent != nil { continue }   // already have a value (e.g. via Omni)
                // One entry per collection of an interface: a definitive answer from one of them is enough for
                // that interface; "asleep" on one receiver still tries the next (CandidateSearch).
                CandidateSearch.run(transport.candidates(devices, productID: target.productID),
                                    interface: transport.interface) { device in
                    let battery = queryBattery(device, target: target, log: &log)
                    if found[target.device] == nil || (found[target.device]?.percent == nil && battery.percent != nil) {
                        found[target.device] = battery
                    }
                    return battery.status == .ok ? .stop : battery.status == .asleep ? .nextInterface : .next
                }
            }
            return Result(batteries: DeviceModels.bundled.ids.compactMap { found[$0] }, diagnostics: log)
        }
    }

    private func queryBattery(_ device: IOHIDDevice, target: Target, log: inout [String]) -> Battery {
        let sent = request(device, target: target, command: target.command, log: &log)
        if let error = sent.error {
            return Battery(device: target.device, kind: target.kind, name: target.name, connection: target.connection,
                           status: .error, raw: error)
        }
        return ReplyParser.interpret(replies: sent.replies, target: target)
    }

    // MARK: mouse settings (read-only)

    /// Current settings of one mouse model (default: the one in devices.json): battery query plus the read
    /// commands in `SettingsQuery`. Active profile only; never switches profiles.
    public func readMouseSettings(device model: String = MouseCapabilities.bundled.model.id) -> SettingsResult {
        guard let caps = MouseCapabilities.of(model) else {
            return SettingsResult(settings: MouseSettings(status: .notFound), diagnostics: ["\(model): not a mouse model"])
        }
        return DeviceLock.run {
            var log: [String] = []
            let devices = transport.listDevices(log: &log)
            var result = MouseSettings(status: .notFound)
            for target in Target.routes(of: model) {
                let done = CandidateSearch.run(transport.candidates(devices, productID: target.productID),
                                               interface: transport.interface) { device in
                    var settings = MouseSettings(name: target.name, connection: target.connection)
                    let battery = exchange(device, target: target, command: target.command, log: &log)
                    guard battery.status == .ok else {
                        result = settings
                        result.status = Self.settingsStatus(battery.status)
                        return CandidateSearch.step(battery.status)   // asleep: try the next receiver / connection
                    }
                    settings.raw["battery"] = ReplyParser.hex(battery.payload)
                    settings.applyBattery(battery.payload, capabilities: caps)
                    for query in SettingsQuery.allCases {
                        guard let command = query.command(in: caps.model) else { continue }
                        let ex = exchange(device, target: target, command: command, log: &log)
                        guard ex.status == .ok else { settings.raw[query.rawValue] = ex.status.rawValue; continue }
                        settings.raw[query.rawValue] = ReplyParser.hex(ex.payload)
                        settings.apply(query, ex.payload, capabilities: caps)
                    }
                    result = settings
                    return .stop
                }
                if done { return SettingsResult(settings: result, diagnostics: log) }
            }
            return SettingsResult(settings: result, diagnostics: log)
        }
    }

    // MARK: keyboard settings (read-only)

    /// Current settings of one keyboard model (default: the one in devices.json): battery query plus the read
    /// commands in `KeyboardQuery`. Active profile only; never switches profiles.
    public func readKeyboardSettings(device model: String = KeyboardCapabilities.bundled.model.id) -> KeyboardSettingsResult {
        guard let caps = KeyboardCapabilities.of(model) else {
            return KeyboardSettingsResult(settings: KeyboardSettings(status: .notFound),
                                          diagnostics: ["\(model): not a keyboard model"])
        }
        return DeviceLock.run {
            var log: [String] = []
            let devices = transport.listDevices(log: &log)
            var result = KeyboardSettings(status: .notFound)
            for target in Target.routes(of: model) {
                let done = CandidateSearch.run(transport.candidates(devices, productID: target.productID),
                                               interface: transport.interface) { device in
                    var settings = KeyboardSettings(name: target.name, connection: target.connection)
                    let battery = exchange(device, target: target, command: target.command, log: &log)
                    guard battery.status == .ok else {
                        result = settings
                        result.status = Self.settingsStatus(battery.status)
                        return CandidateSearch.step(battery.status)   // asleep: try the next receiver / connection
                    }
                    settings.raw["battery"] = ReplyParser.hex(battery.payload)
                    settings.applyBattery(battery.payload, capabilities: caps)
                    for query in KeyboardQuery.allCases {
                        guard let command = query.command(in: caps.model) else { continue }
                        let ex = exchange(device, target: target, command: command, log: &log)
                        guard ex.status == .ok else { settings.raw[query.rawValue] = ex.status.rawValue; continue }
                        settings.raw[query.rawValue] = ReplyParser.hex(ex.payload)
                        settings.apply(query, ex.payload, capabilities: caps)
                    }
                    result = settings
                    return .stop
                }
                if done { return KeyboardSettingsResult(settings: result, diagnostics: log) }
            }
            return KeyboardSettingsResult(settings: result, diagnostics: log)
        }
    }

    // MARK: writes (only on an explicit click in the app)

    /// Sets one LED zone, then reads it back. See `write`.
    public func setLED(_ zone: LEDZone, _ led: LEDState, save: Bool,
                       device: String = MouseCapabilities.bundled.model.id) -> (result: WriteResult, diagnostics: [String]) {
        write(.led(zone, led), save: save, device: device)
    }

    /// The one write path: checks the mouse is awake, reads the setting, writes, reads it back, and with `save`
    /// sends 50 03, but only if the read-back matched. Without save the change lives in the mouse's RAM only.
    /// `device` = the mouse model id; every packet passes that model's own allowlist.
    public func write(_ change: SettingChange, save: Bool,
                      device model: String = MouseCapabilities.bundled.model.id) -> (result: WriteResult, diagnostics: [String]) {
        guard let caps = MouseCapabilities.of(model) else {
            return (WriteResult(status: .error, message: "\(model): not a mouse model"), [])
        }
        // Lift-off is built from the 12 06 read below (it keeps the surface); everything else is checked up front.
        var prebuilt: Command? = nil
        if !change.change(in: caps).needsCurrent {
            do { prebuilt = try change.command(caps: caps) } catch {
                return (WriteResult(status: .error, message: "\(error)"), [])
            }
        }
        return DeviceLock.run { [prebuilt] in
            var log: [String] = []
            let devices = transport.listDevices(log: &log)
            var result = WriteResult(status: .notFound)
            for target in Target.routes(of: model) {
                // every `.stop` below ends the write with `result`
                let done = CandidateSearch.run(transport.candidates(devices, productID: target.productID),
                                               interface: transport.interface) { device in
                    let awake = exchange(device, target: target, command: target.command, log: &log)
                    guard awake.status == .ok else {
                        result = WriteResult(status: Self.writeStatus(awake.status), message: "mouse not awake: nothing written")
                        return CandidateSearch.step(awake.status)   // asleep: try the next receiver / connection
                    }
                    result = WriteResult(status: .error)
                    let before = readBack(device, target: target, change: change, caps: caps, log: &log)
                    result.before = Self.led(change, before)
                    let command: Command
                    if let prebuilt {
                        command = prebuilt
                    } else {
                        guard let before else {
                            result.message = "could not read the current value: nothing written"
                            return .stop
                        }
                        do { command = try change.command(current: before, caps: caps) } catch {
                            result.message = "\(error)"
                            return .stop
                        }
                    }
                    let written = exchange(device, target: target, command: command, log: &log)
                    result.sent.append(Self.describe(target: target, command: command, prefix: command.bytes.count + 1))
                    if written.status == .error { result.message = written.raw; return .stop }
                    let after = readBack(device, target: target, change: change, caps: caps, log: &log)
                    result.after = Self.led(change, after)
                    result.readBack = after
                    result.status = after.map { change.matches($0, before: before, caps: caps) } == true ? .ok : .mismatch
                    if result.status == .ok && save {
                        let saved = exchange(device, target: target, command: caps.save, log: &log)
                        result.sent.append(Self.describe(target: target, command: caps.save, prefix: 3))
                        // saved only when the mouse echoes 50 03; ff aa or silence = not confirmed (as squire.py)
                        result.saved = saved.status == .ok
                        if !result.saved {
                            result.message = "written, but the save (50 03) was not confirmed: "
                                + (saved.status == .asleep ? "it answered ff aa" : saved.status == .noResponse ? "no reply" : saved.raw)
                        }
                    }
                    return .stop
                }
                if done { return (result, log) }
            }
            return (result, log)
        }
    }

    /// Keyboard writes, same as squire.write_verified for the keyboard: checks the keyboard is awake, reads the value,
    /// sends every chunk in order (each must be echoed, a gradient is three), reads it back once, and with `save`
    /// sends 50 55, but only if the read-back matched. Unsaved changes are lost when the keyboard is switched off.
    /// `device` = the keyboard model id; every packet passes that model's own allowlist.
    public func writeKeyboard(_ change: KeyboardChange, save: Bool, device model: String = KeyboardCapabilities.bundled.model.id)
        -> (result: KeyboardWriteResult, diagnostics: [String]) {
        guard let caps = KeyboardCapabilities.of(model) else {
            return (KeyboardWriteResult(status: .error, message: "\(model): not a keyboard model"), [])
        }
        let commands: [Command]
        do { commands = try change.commands(caps: caps) } catch {
            return (KeyboardWriteResult(status: .error, message: "\(error)"), [])
        }
        return DeviceLock.run {
            var log: [String] = []
            let devices = transport.listDevices(log: &log)
            var result = KeyboardWriteResult(status: .notFound)
            for target in Target.routes(of: model) {
                // every `.stop` below ends the write with `result`
                let done = CandidateSearch.run(transport.candidates(devices, productID: target.productID),
                                               interface: transport.interface) { device in
                    var sentBefore: [String] = []
                    // a multi-chunk write refused on a chunk (ff aa only) is repeated once in full (as squire.py)
                    attempts: for attempt in 1...2 {
                        let awake = exchange(device, target: target, command: target.command, log: &log)
                        guard awake.status == .ok else {
                            result = KeyboardWriteResult(status: Self.writeStatus(awake.status),
                                                         message: "keyboard not awake: nothing written")
                            result.sent = sentBefore
                            return CandidateSearch.step(awake.status)   // asleep: try the next receiver / connection
                        }
                        result = KeyboardWriteResult(status: .error)
                        result.sent = sentBefore
                        result.before = readKeyboard(device, target: target, query: change.readBack, caps: caps, log: &log)
                        for command in commands {
                            let written = exchange(device, target: target, command: command, log: &log)
                            result.sent.append(Self.describe(target: target, command: command, prefix: command.bytes.count + 1))
                            // several chunks, or a command that is acknowledged: each must be answered before the next
                            if written.status == .error || ((commands.count > 1 || command.reply != nil) && written.status != .ok) {
                                let repeats = SquireProtocol.repeatsRefusedChunk(written.status, chunks: commands.count,
                                                                                 acknowledged: command.reply != nil)
                                if repeats && attempt == 1 {
                                    sentBefore = result.sent
                                    log.append("[\(target.connection.rawValue)] chunk refused (ff aa): repeating the write once")
                                    Thread.sleep(forTimeInterval: Double(SquireProtocol.chunkRepeatPauseMs) / 1000)
                                    continue attempts
                                }
                                let what = written.status == .asleep ? "refused (ff aa)" : written.status.rawValue
                                result.message = written.status == .error ? written.raw
                                    : "chunk \(ReplyParser.hex(Array(command.bytes.prefix(4)))): \(what)"
                                        + (repeats ? ", also after one repeat" : "") + "; nothing saved"
                                return .stop
                            }
                        }
                        result.after = readKeyboard(device, target: target, query: change.readBack, caps: caps, log: &log)
                        result.status = result.after.map { change.matches($0, before: result.before, caps: caps) } == true
                            ? .ok : .mismatch
                        if result.status == .ok && save && change.isSaved {
                            let saved = exchange(device, target: target, command: caps.save, log: &log)
                            result.sent.append(Self.describe(target: target, command: caps.save, prefix: 3))
                            // saved only when the keyboard echoes 50 55 (as squire.py)
                            result.saved = saved.status == .ok
                            if !result.saved {
                                result.message = "written, but the save (50 55) was not confirmed: "
                                    + (saved.status == .asleep ? "it answered ff aa" : saved.status == .noResponse ? "no reply" : saved.raw)
                            }
                        }
                        return .stop
                    }
                    return .next   // not reached: every attempt ends with a return or repeats once
                }
                if done { return (result, log) }
            }
            return (result, log)
        }
    }

    /// One keyboard read: the battery query 12 01 (query nil) or a settings read; nil if it failed.
    private func readKeyboard(_ device: IOHIDDevice, target: Target, query: KeyboardQuery?,
                              caps: KeyboardCapabilities, log: inout [String]) -> KeyboardSettings? {
        var k = KeyboardSettings(connection: target.connection)
        guard let command = query.map({ $0.command(in: caps.model) }) ?? target.command else { return nil }
        let ex = exchange(device, target: target, command: command, log: &log)
        guard ex.status == .ok else { return nil }
        if let query {
            k.apply(query, ex.payload, capabilities: caps)
            k.raw[query.rawValue] = ReplyParser.hex(ex.payload)
        } else {
            k.applyBattery(ex.payload, capabilities: caps)
            k.raw["battery"] = ReplyParser.hex(ex.payload)
        }
        return k
    }

    /// Reads the value `change` touches; nil if the read failed.
    private func readBack(_ device: IOHIDDevice, target: Target, change: SettingChange, caps: MouseCapabilities,
                          log: inout [String]) -> MouseSettings? {
        var s = MouseSettings(connection: target.connection)
        for name in change.change(in: caps).reads {
            let query = SettingsQuery(rawValue: name)   // nil = the battery read
            guard let command = query.map({ $0.command(in: caps.model) }) ?? target.command else { return nil }
            let ex = exchange(device, target: target, command: command, log: &log)
            guard ex.status == .ok else { return nil }
            if let query { s.apply(query, ex.payload, capabilities: caps) } else { s.applyBattery(ex.payload, capabilities: caps) }
        }
        return s
    }

    private static func led(_ change: SettingChange, _ s: MouseSettings?) -> LEDState? {
        if case .led(let zone, _) = change { return s?.leds[zone] }
        return nil
    }

    // MARK: protocol

    private func exchange(_ device: IOHIDDevice, target: Target, command: Command, log: inout [String]) -> Exchange {
        let sent = request(device, target: target, command: command, log: &log)
        if let error = sent.error { return Exchange(status: .error, raw: error) }
        return ReplyParser.exchange(replies: sent.replies, echo: command.expectedReply, reportID: target.reportID)
    }

    /// One command on a fresh device object. Built first: a command that is not on the allowlist never gets as
    /// far as opening the device. The wait ends at the first reply that echoes the command.
    private func request(_ listed: IOHIDDevice, target: Target, command: Command,
                         log: inout [String]) -> (replies: [[UInt8]], error: String?) {
        let packets: [[UInt8]]
        do {
            packets = try target.reportLengths.map { try Packet.build(device: target.device, reportID: target.reportID, command: command, length: $0) }
        } catch {
            log.append("[\(target.connection.rawValue)] refused: \(error)")
            return ([], "refused: \(error)")
        }
        let echo = Array(command.bytes.prefix(command.echoLength))
        // An `ff aa` alone does not end the wait: a valid reply may follow.
        return transport.request(listed, reportID: target.reportID, packets: packets,
                                 timeoutMs: SquireProtocol.readTimeoutMs, label: target.connection.rawValue,
                                 logBytes: command.isWrite ? 13 : 5,
                                 done: { replies in replies.contains { ReplyParser.echoIndex(in: $0, query: echo) != nil } },
                                 log: &log)
    }

    // MARK: helpers

    private static func settingsStatus(_ status: Exchange.Status) -> MouseSettings.Status {
        switch status {
        case .ok: return .ok
        case .asleep: return .asleep
        case .noResponse: return .noResponse
        case .error: return .error
        }
    }

    private static func writeStatus(_ status: Exchange.Status) -> WriteResult.Status {
        switch status {
        case .ok: return .ok
        case .asleep: return .asleep
        case .noResponse: return .noResponse
        case .error: return .error
        }
    }

    private static func describe(target: Target, command: Command, prefix: Int) -> String {
        guard let packet = try? Packet.build(device: target.device, reportID: target.reportID, command: command,
                                             length: target.reportLengths[0]) else { return "refused" }
        return ReplyParser.hex(Array(packet.prefix(prefix)))
    }
}
