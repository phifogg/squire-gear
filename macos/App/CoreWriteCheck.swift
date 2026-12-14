import Foundation
import SquireCore

/// `--write-check [--run]` (phase 6, docs/rust-core.md): every kind of settings write once through the Rust core,
/// whatever the switch says. Each change is followed by a write restoring the value read before; neither is saved.
/// One save per device rewrites a value the device already has, the keyboard's before any lighting write (its
/// save stores everything in RAM, unsaved lighting included). Lighting runs only when Squire remembers the
/// profile's lighting (the keyboard cannot report its colour), so it can be put back.
/// Without `--run` it prints the sequence with the packets the Rust core plans now (reads only) and writes nothing.
enum CoreWriteCheck {
    private enum Write {
        case mouse(SettingChange)
        case keyboard(KeyboardChange)
    }

    private struct Step {
        let device: String
        let write: Write
        let save: Bool
        let note: String
    }

    static func run(send: Bool) {
        print(send ? "Write check through the Rust \(coreVersion()) core: sending"
                   : "Write check through the Rust \(coreVersion()) core: plan only, nothing is written")
        var steps: [Step] = []
        for model in DeviceModels.bundled.devices {
            switch model.batteryKind {
            case .keyboard: steps += keyboardSteps(model.id)
            case .mouse: steps += mouseSteps(model.id)
            case nil: break
            }
        }
        var failed = 0
        for (n, step) in steps.enumerated() {
            let head = "\(n + 1). \(step.device): \(step.note)\(step.save ? " + save" : "")"
            guard send else {
                let edit: Edit
                switch step.write {
                case .mouse(let c): edit = Edit(c)
                case .keyboard(let c): edit = Edit(c)
                }
                switch CoreSwitch.rustPlan(step.device, edit) {
                case .success(let packets):
                    print(head)
                    packets.forEach { print("     \($0)") }
                case .failure(let error):
                    failed += 1
                    print("\(head)\n     refused: \(error)")
                }
                continue
            }
            let (status, saved, sent, message): (String, Bool, [String], String)
            switch step.write {
            case .mouse(let c):
                let r = CoreSwitch.rustWriteMouse(c, save: step.save, device: step.device)
                (status, saved, sent, message) = (r.status.rawValue, r.saved, r.sent, r.message)
            case .keyboard(let c):
                let r = CoreSwitch.rustWriteKeyboard(c, save: step.save, device: step.device)
                (status, saved, sent, message) = (r.status.rawValue, r.saved, r.sent, r.message)
            }
            let good = status == "ok" && saved == step.save
            if !good { failed += 1 }
            print("\(head)\n     \(good ? "ok" : "FAILED"): \(status)\(step.save ? (saved ? ", saved" : ", NOT saved") : "")"
                  + (message.isEmpty ? "" : " (\(message))"))
            sent.forEach { print("     > \($0)") }
        }
        print(send ? "\(steps.count) writes, \(failed) not ok" : "\(steps.count) writes planned, \(failed) refused; run with --run to send them")
    }

    /// A change and the write restoring `back`, both unsaved.
    private static func pair<T>(_ device: String, _ wrap: (T) -> Write, _ change: T, _ back: T, _ note: String) -> [Step] {
        [Step(device: device, write: wrap(change), save: false, note: note),
         Step(device: device, write: wrap(back), save: false, note: "restore")]
    }

    private static func keyboardSteps(_ id: String) -> [Step] {
        let k = CoreSwitch.rustKeyboardSettings(id)
        guard k.status == .ok, let warning = k.lowWarning else {
            print("\(id): \(k.status.rawValue), skipped")
            return []
        }
        let wrap = { (c: KeyboardChange) in Write.keyboard(c) }
        var steps = [Step(device: id, write: .keyboard(.warning(warning)), save: true,
                          note: "warning \(warning) % (unchanged)")]
        let sleep = k.sleepMinutes
        steps += pair(id, wrap, KeyboardChange.sleep(sleep == 5 ? 3 : 5), .sleep(sleep), "sleep")
        steps += pair(id, wrap, KeyboardChange.warning(warning == 20 ? 30 : 20), .warning(warning), "warning")
        guard let light = KeyboardLightMemory.remembered(profile: k.profile, effect: k.lightMode) else {
            print("\(id): no remembered lighting for profile \(k.profile.map(String.init) ?? "?") "
                  + "(\(k.lightMode ?? "?")): lighting and per-key colours skipped")
            return steps
        }
        let keys = Dictionary(uniqueKeysWithValues: KeyboardCapabilities.of(id)?.perKey.keys.sorted().prefix(20)
            .map { ($0, "#ff8800") } ?? [])
        for (change, note) in [
            (KeyboardChange.light(KeyboardLight(effect: "static", brightness: 80, color: "#ff0000")), "lighting static"),
            (.light(KeyboardLight(effect: "rainbow", brightness: 100, color: nil, speed: "normal", gradient: "sunset",
                                  direction: "up", thickness: "strong")), "lighting rainbow (three chunks)"),
            (.light(KeyboardLight(effect: "quicksand", brightness: 100, color: nil, speed: "normal", gradient: "sunset",
                                  direction: "down", mode: "scale")), "lighting quicksand (two chunks)"),
            (.keys(keys), "per-key colours (\(keys.count) keys)"),
        ] {
            steps.append(Step(device: id, write: .keyboard(change), save: false, note: note))
        }
        steps.append(Step(device: id, write: .keyboard(.light(light)), save: false,
                          note: "restore profile \(k.profile ?? 0)'s \(light.effect)"))
        return steps
    }

    private static func mouseSteps(_ id: String) -> [Step] {
        let m = CoreSwitch.rustMouseSettings(id)
        guard m.status == .ok, let warning = m.lowWarning else {
            print("\(id): \(m.status.rawValue), skipped")
            return []
        }
        let wrap = { (c: SettingChange) in Write.mouse(c) }
        let power = PowerSetting(offMinutes: m.powerOffMinutes, lowWarning: warning)
        var steps = [Step(device: id, write: .mouse(.power(power)), save: true, note: "power (unchanged)")]
        if let led = m.leds[.logo], LEDMode.writable.contains(led.mode) {
            let colour = led.color == RGB(0, 0xff, 0) ? RGB(0xff, 0, 0) : RGB(0, 0xff, 0)
            steps += pair(id, wrap, SettingChange.led(.logo, LEDState(mode: .static, brightness: 50, color: colour)),
                          .led(.logo, led), "LED logo")
        }
        steps += pair(id, wrap, SettingChange.power(PowerSetting(offMinutes: m.powerOffMinutes == 5 ? 10 : 5,
                                                                 lowWarning: warning)), .power(power), "power-off")
        if let on = m.angleSnapping {
            steps += pair(id, wrap, SettingChange.angleSnapping(!on), .angleSnapping(on), "angle snapping")
        }
        if let degrees = m.angleTuning {
            steps += pair(id, wrap, SettingChange.angleTuning(degrees == 0 ? 5 : 0), .angleTuning(degrees), "angle tuning")
        }
        if let hz = m.pollingHz {
            steps += pair(id, wrap, SettingChange.polling(hz == 1000 ? 500 : 1000), .polling(hz), "polling")
        }
        if let xy = m.dpiXY.first, xy[0] == xy[1], let colour = m.dpiColors.first {
            let other = xy[0] + 50 <= 42000 ? xy[0] + 50 : xy[0] - 50
            steps += pair(id, wrap, SettingChange.dpi(stage: 1, DPIStage(dpi: other, color: colour)),
                          .dpi(stage: 1, DPIStage(dpi: xy[0], color: colour)), "DPI stage 1")
        }
        if let active = m.dpiStage, let count = m.dpiStageCount {
            steps += pair(id, wrap, SettingChange.activeStage(active == 1 ? 2 : 1), .activeStage(active), "active stage")
            let other = count < 4 ? count + 1 : (active <= 3 ? 3 : nil)
            if let other {
                steps += pair(id, wrap, SettingChange.stageCount(other), .stageCount(count), "stage count")
            }
        }
        if let liftoff = m.liftoff {
            steps += pair(id, wrap, SettingChange.liftoff(liftoff == "low" ? "high" : "low"), .liftoff(liftoff), "lift-off")
        }
        if let surface = m.surfaceID {
            steps += pair(id, wrap, SettingChange.surface(surface == 0x01 ? 0x0b : 0x01), .surface(surface), "surface")
        }
        return steps
    }
}
