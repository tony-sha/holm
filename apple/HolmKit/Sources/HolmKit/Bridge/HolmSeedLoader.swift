import Foundation

/// Loads the built-in seed IR JSON payloads bundled in `HolmKit`.
public enum HolmSeedLoader {
    /// The 4 coding-agent starter workspaces installed on fresh launch (`sort_order` 0..3).
    public static let agentStarterSeedNames: [String] = [
        "agent_approvals",
        "eval_cockpit",
        "agent_task_inbox",
        "local_knowledge_cards",
    ]

    /// The default starter islands installed on fresh launch and `restoreBuiltInSeeds()`.
    public static let starterSeedNames: [String] = agentStarterSeedNames

    /// The 6 personal life v1.0 starter islands retained on disk & in the template gallery.
    public static let lifeStarterSeedNames: [String] = [
        "decision_journal",
        "life_lab",
        "temp_rule_lab",
        "weekend_handoff",
        "object_afterlife",
        "user_manual",
    ]

    /// The 3 classic benchmark starter islands retained for backward compatibility with existing tests.
    public static let classicSeedNames: [String] = [
        "caffeine_tracker",
        "daily_ledger",
        "habit_pulse",
    ]

    /// Complete ordered set of all 13 bundled built-in seeds.
    public static let builtInSeedNames: [String] = agentStarterSeedNames + lifeStarterSeedNames + classicSeedNames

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
