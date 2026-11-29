@testable import SquireCore

// Model ids of the bundled devices.json, as in the Python tests (KB, MS): the identity packets, results and the
// allowlist are keyed by.
let KB = "falchion-rx-lp"
let MS = "keris-ii-origin"

extension Target {
    // Route shortcuts for the tests (the app and SquireHID look routes up by model id).
    static var omniKeyboard: Target { route(KB, .omni)! }
    static var wiredKeyboard: Target { route(KB, .wired)! }
    static var omniMouse: Target { route(MS, .omni)! }
    static var wiredMouse: Target { route(MS, .wired)! }
}
