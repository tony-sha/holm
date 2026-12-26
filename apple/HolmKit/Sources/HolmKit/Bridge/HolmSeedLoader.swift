import Foundation

/// Loads the built-in seed IR JSON payloads bundled in `HolmKit`.
public enum HolmSeedLoader {
    /// The 9 built-in starter islands in canonical default order (`sort_order` 0..8).
    public static let starterSeedNames: [String] = [
        "decision_journal",
        "life_lab",
        "temp_rule_lab",
        "weekend_handoff",
        "object_afterlife",
        "user_manual",
        "caffeine_tracker",
        "daily_ledger",
        "habit_pulse",
    ]

    /// The 3 classic benchmark starter islands retained for backward compatibility with existing tests.
    public static let classicSeedNames: [String] = [
        "caffeine_tracker",
        "daily_ledger",
        "habit_pulse",
    ]

    /// Complete ordered set of all 9 bundled built-in seeds.
    public static let builtInSeedNames: [String] = starterSeedNames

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

    /// Loads all 9 built-in starter seed JSON payloads in canonical order.
    public static func loadStarterSeedJsons() throws -> [String] {
        try starterSeedNames.map { try loadSeedJson(named: $0) }
    }

    /// Loads the 3 classic starter seed JSON payloads (permanently retained for backward compatibility
    /// with `installBundledSeedsIfEmpty()` and existing integration tests).
    public static func loadAllSeedJsons() throws -> [String] {
        try classicSeedNames.map { try loadSeedJson(named: $0) }
    }
}
