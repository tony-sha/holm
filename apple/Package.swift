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
            name: "HolmKit",
            dependencies: ["HolmCoreFFI"],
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
            name: "HolmKitTests",
            dependencies: ["HolmKit", "HolmCoreFFI"],
            path: "HolmKit/Tests/HolmKitTests",
            swiftSettings: [
                .swiftLanguageMode(.v6),
            ]
        ),
        .testTarget(
            name: "HolmMacAppTests",
            dependencies: ["HolmMacApp"],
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
