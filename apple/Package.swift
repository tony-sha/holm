// swift-tools-version: 6.0

import PackageDescription

let package = Package(
    name: "HolmKit",
    defaultLocalization: "en",
    platforms: [
        .iOS(.v18),
        .macOS(.v15),
    ],
    products: [
        .library(
            name: "HolmWidgetShared",
            targets: ["HolmWidgetShared"]
        ),
        .library(
            name: "HolmKit",
            targets: ["HolmKit"]
        ),
        .executable(
            name: "HolmMacApp",
            targets: ["HolmMacApp"]
        ),
        .executable(
            name: "HolmSiteCapture",
            targets: ["HolmSiteCapture"]
        ),
    ],
    targets: [
        .binaryTarget(
            name: "HolmCoreBinary",
            path: "Frameworks/HolmCore.xcframework"
        ),
        .target(
            name: "HolmCoreFFI",
            dependencies: ["HolmCoreBinary"],
            path: "HolmKit/Sources/HolmCoreFFI",
            swiftSettings: [
                .swiftLanguageMode(.v6),
            ]
        ),
        .target(
            name: "HolmWidgetShared",
            dependencies: [],
            path: "HolmWidgetShared/Sources/HolmWidgetShared",
            swiftSettings: [
                .swiftLanguageMode(.v6),
            ]
        ),
        .target(
            name: "HolmKit",
            dependencies: ["HolmCoreFFI", "HolmWidgetShared"],
            path: "HolmKit/Sources/HolmKit",
            resources: [
                .copy("Resources/Seeds"),
                .process("Resources/Localizable.xcstrings"),
            ],
            swiftSettings: [
                .swiftLanguageMode(.v6),
            ]
        ),
        .executableTarget(
            name: "HolmMacApp",
            dependencies: ["HolmKit"],
            path: "HolmApp",
            exclude: ["iOS", "Resources"],
            swiftSettings: [
                .swiftLanguageMode(.v6),
            ]
        ),
        .testTarget(
            name: "HolmWidgetSharedTests",
            dependencies: ["HolmWidgetShared"],
            path: "HolmWidgetShared/Tests/HolmWidgetSharedTests",
            swiftSettings: [
                .swiftLanguageMode(.v6),
            ]
        ),
        .testTarget(
            name: "HolmKitTests",
            dependencies: ["HolmKit", "HolmCoreFFI"],
            path: "HolmKit/Tests/HolmKitTests",
            swiftSettings: [
                .swiftLanguageMode(.v6),
            ]
        ),
        .testTarget(
            name: "HolmMacAppTests",
            dependencies: ["HolmMacApp", "HolmWidgetShared"],
            path: "HolmMacAppTests",
            swiftSettings: [
                .swiftLanguageMode(.v6),
            ]
        ),
        .executableTarget(
            name: "HolmSiteCapture",
            dependencies: ["HolmKit"],
            path: "Tools/HolmSiteCapture",
            swiftSettings: [.swiftLanguageMode(.v6)]
        ),
    ]
)
