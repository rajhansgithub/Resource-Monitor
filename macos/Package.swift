// swift-tools-version:5.9
// Resource Monitor for macOS: a native AppKit menu bar app, by Emulsion Labs.
// Build: `swift build -c release --arch arm64 --arch x86_64`, then scripts/bundle.sh.
import PackageDescription

let package = Package(
    name: "ResourceMonitor",
    platforms: [.macOS(.v13)],
    products: [
        .executable(name: "ResourceMonitor", targets: ["ResourceMonitor"]),
    ],
    targets: [
        // Private Darwin / IOKit declarations Swift cannot import on its own
        // (SMC structs, IOHIDEventSystem, IOReport). Headers only plus tiny C helpers.
        .target(
            name: "CDarwin",
            path: "Sources/CDarwin",
            linkerSettings: [.linkedFramework("IOKit"), .linkedFramework("CoreFoundation")]
        ),
        // Pure logic: settings, metrics, formatting, histories, usage store, alerts.
        // No AppKit, unit-tested.
        .target(name: "RMCore", path: "Sources/RMCore"),
        // Every reading of the machine. Darwin, mach, IOKit, no AppKit.
        .target(
            name: "RMSensors",
            dependencies: ["CDarwin"],
            path: "Sources/RMSensors",
            linkerSettings: [
                .linkedFramework("IOKit"),
                .linkedFramework("CoreFoundation"),
                .linkedFramework("SystemConfiguration"),
                // Add-on modules: microphones in use, cameras in use, AirPods and Beats nearby.
                .linkedFramework("CoreAudio"),
                .linkedFramework("CoreMediaIO"),
                .linkedFramework("CoreBluetooth"),
            ]
        ),
        .executableTarget(
            name: "ResourceMonitor",
            dependencies: ["RMCore", "RMSensors"],
            path: "Sources/ResourceMonitor",
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("Metal"),
                .linkedFramework("QuartzCore"),
                .linkedFramework("ServiceManagement"),
                .linkedFramework("UserNotifications"),
                .linkedFramework("WebKit"),
            ]
        ),
        .testTarget(name: "RMCoreTests", dependencies: ["RMCore"], path: "Tests/RMCoreTests"),
        .testTarget(name: "RMSensorsTests", dependencies: ["RMSensors"], path: "Tests/RMSensorsTests"),
    ]
)
