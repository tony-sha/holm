import Foundation

/// Loads the three built-in benchmark seed IR JSON payloads bundled in `HolmKit`.
public enum HolmSeedLoader {
    public static let builtInSeedNames: [String] = [
        "caffeine_tracker",
        "daily_ledger",
        "habit_pulse",
    ]

    private final class BundleToken {}

    /// Resolves the `HolmKit_HolmKit.bundle` resource bundle safely in both SwiftPM (`swift test`)
    /// and packaged macOS/iOS `.app` bundles (`Contents/Resources/HolmKit_HolmKit.bundle`), avoiding
    /// SwiftPM's default `Bundle.module` `fatalError` when `.app` is relocated away from `.build/`.
    internal static var resourceBundle: Bundle {
        let bundleName = "HolmKit_HolmKit.bundle"
        let candidates: [URL?] = [
            Bundle.main.resourceURL?.appendingPathComponent(bundleName),
            Bundle.main.bundleURL.appendingPathComponent(bundleName),
            Bundle(for: BundleToken.self).resourceURL?.appendingPathComponent(bundleName),
            Bundle(for: BundleToken.self).bundleURL.appendingPathComponent(bundleName),
        ]

        for case let candidateURL? in candidates {
            if let bundle = Bundle(url: candidateURL) {
                return bundle
            }
        }

        return Bundle.module
    }

    public static func loadSeedJson(named name: String) throws -> String {
        let bundle = resourceBundle
        guard let url = bundle.url(
            forResource: name,
            withExtension: "json",
            subdirectory: "Seeds"
        ) ?? bundle.url(forResource: name, withExtension: "json") else {
            throw HolmEngineError.invalidInput(
                HolmKitL10n.format(
                    "seed.error.missing",
                    defaultValue: "Missing built-in seed resource: %@.json",
                    name
                )
            )
        }
        return try String(contentsOf: url, encoding: .utf8)
    }

    public static func loadAllSeedJsons() throws -> [String] {
        try builtInSeedNames.map { try loadSeedJson(named: $0) }
    }
}
