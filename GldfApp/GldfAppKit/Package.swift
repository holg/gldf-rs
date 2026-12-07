// swift-tools-version:6.0
// GldfAppKit: the shared screens of gldf-rs (the GLDF editor, the L3D
// editor, …) for the Apple apps. The screens are Rust (`gldf-rs-app`); the
// Swift here only draws their nodes and sends back what the user does, so
// a screen changed in Rust is changed in this app by a rebuild.
// Built by scripts/build-apple.sh; the xcframework and the generated
// bindings are its output.
import PackageDescription

let package = Package(
    name: "GldfAppKit",
    platforms: [.iOS(.v17), .macOS(.v14)],
    products: [
        .library(name: "GldfAppKit", targets: ["GldfAppKit"]),
        .library(name: "GldfAppUI", targets: ["GldfAppUI"]),
    ],
    targets: [
        .binaryTarget(name: "GldfAppFFI", path: "GldfAppFFI.xcframework"),
        // the generated bindings of crates/gldf-rs-app-ffi (Swift 5 code)
        .target(
            name: "GldfAppKit",
            dependencies: ["GldfAppFFI"],
            path: "Sources/GldfAppKit",
            swiftSettings: [.swiftLanguageMode(.v5)],
            linkerSettings: [.linkedFramework("SystemConfiguration"), .linkedLibrary("c++")]
        ),
        // the renderer of shared screens (Rust: gldf_rs_app::ui) in SwiftUI:
        // the same files as eulumdat-rs's CandelabraUI
        .target(
            name: "GldfAppUI",
            dependencies: ["GldfAppKit"],
            path: "Sources/GldfAppUI",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
        // the app in a Mac window: every tool of the catalogue
        .executableTarget(
            name: "GldfAppMac",
            dependencies: ["GldfAppKit", "GldfAppUI"],
            path: "Sources/GldfAppMac",
            swiftSettings: [.swiftLanguageMode(.v5)]
        ),
    ]
)
