// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "Squire",
    platforms: [.macOS(.v13)],
    products: [
        .library(name: "SquireCore", targets: ["SquireCore"]),
    ],
    targets: [
        // The settings window's logic, UI-free so it can be tested: what the sidebar lists, the page zones, pending
        // edits, previews, the key layout. No bytes and no devices.json: the Rust core (linked into the app) reads,
        // writes and gives each model's options; the tests take them from tests/golden/ui.json.
        .target(name: "SquireCore"),
        .testTarget(name: "SquireCoreTests", dependencies: ["SquireCore"]),
    ]
)
