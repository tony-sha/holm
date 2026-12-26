import Foundation

/// User-selectable application language override.
///
/// Stored in `UserDefaults` under `holm.app.language_override`. Note that OS-managed
/// permission prompts (`InfoPlist.xcstrings`) follow the system or per-app iOS Settings
/// language and do not observe this in-app override.
public enum AppLanguage: String, CaseIterable, Sendable, Identifiable, Codable {
    case system
    case en
    case zhHans = "zh-Hans"

    public static let userDefaultsKey = "holm.app.language_override"

    public var id: String { rawValue }

    /// Effective `Locale` suitable for SwiftUI `.environment(\.locale, ...)`.
    public var effectiveLocale: Locale {
        switch self {
        case .system:
            return Locale.autoupdatingCurrent
        case .en:
            return Locale(identifier: "en")
        case .zhHans:
            return Locale(identifier: "zh-Hans")
        }
    }

    /// Resolves this preference to one of Holm's supported localization codes (`"en"` or `"zh-Hans"`).
    public func resolvedCode(preferredLanguages: [String] = Locale.preferredLanguages) -> String {
        switch self {
        case .en:
            return "en"
        case .zhHans:
            return "zh-Hans"
        case .system:
            return Self.resolveSystemCode(preferredLanguages: preferredLanguages)
        }
    }

    public func isEnglish(preferredLanguages: [String] = Locale.preferredLanguages) -> Bool {
        resolvedCode(preferredLanguages: preferredLanguages) == "en"
    }

    public func isSimplifiedChinese(preferredLanguages: [String] = Locale.preferredLanguages) -> Bool {
        resolvedCode(preferredLanguages: preferredLanguages) == "zh-Hans"
    }

    /// Self-describing display label for language pickers.
    public var displayName: String {
        switch self {
        case .system:
            return HolmKitL10n.string(
                "settings.language.system",
                defaultValue: "System"
            )
        case .en:
            return "English"
        case .zhHans:
            return "简体中文"
        }
    }

    public static func loadOverride(from defaults: UserDefaults = .standard) -> AppLanguage {
        guard let raw = defaults.string(forKey: userDefaultsKey),
              let parsed = AppLanguage(rawValue: raw) else {
            return .system
        }
        return parsed
    }

    public func saveOverride(to defaults: UserDefaults = .standard) {
        if self == .system {
            defaults.removeObject(forKey: Self.userDefaultsKey)
        } else {
            defaults.set(rawValue, forKey: Self.userDefaultsKey)
        }
    }

    public static func resolveSystemCode(preferredLanguages: [String] = Locale.preferredLanguages) -> String {
        for tag in preferredLanguages {
            let normalized = tag.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            if normalized.isEmpty { continue }
            if normalized == "zh"
                || normalized.hasPrefix("zh-hans")
                || normalized.hasPrefix("zh_hans")
                || normalized.hasPrefix("zh-cn")
                || normalized.hasPrefix("zh_cn")
                || normalized.hasPrefix("zh-sg")
                || normalized.hasPrefix("zh_sg") {
                return "zh-Hans"
            }
            if normalized.hasPrefix("en") {
                return "en"
            }
        }
        return "en"
    }
}

/// Safe localization lookup for `HolmKit` String Catalog resources.
///
/// Reuses `HolmSeedLoader.resourceBundle` multi-candidate resolution so relocated `.app`
/// bundles never trigger SwiftPM's default `Bundle.module` `fatalError`. When a compiled
/// `.lproj` table is absent (for example before String Catalog processing is enabled),
/// lookups gracefully fall back to `defaultValue` (or `key`).
public enum HolmKitL10n {
    private static let missingSentinel = "\u{0000}__holm_l10n_missing__\u{0000}"

    /// Current persisted language override.
    public static func currentLanguage(defaults: UserDefaults = .standard) -> AppLanguage {
        AppLanguage.loadOverride(from: defaults)
    }

    /// Returns `true` when the active language resolves to English (`en`).
    public static func isEnglish(
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> Bool {
        let effective = language ?? currentLanguage(defaults: defaults)
        return effective.isEnglish(preferredLanguages: preferredLanguages)
    }

    /// Safe `HolmKit` resource bundle shared with `HolmSeedLoader`.
    public static var resourceBundle: Bundle {
        HolmSeedLoader.resourceBundle
    }

    /// Resolves a localization-specific `.lproj` bundle inside `root` without throwing or trapping.
    public static func resolveLocalizedBundle(
        root: Bundle,
        language: AppLanguage,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> Bundle {
        let code = language.resolvedCode(preferredLanguages: preferredLanguages)
        let candidateNames: [String]
        if code == "zh-Hans" {
            candidateNames = ["zh-Hans", "zh_Hans", "zh-CN", "zh", "Base", "en"]
        } else {
            candidateNames = ["en", "Base"]
        }

        for name in candidateNames {
            if let path = root.path(forResource: name, ofType: "lproj"),
               let lproj = Bundle(path: path) {
                return lproj
            }
        }
        return root
    }

    /// Looks up a localized string from `HolmKit`'s catalog.
    public static func string(
        _ key: String,
        defaultValue: String? = nil,
        table: String = "Localizable",
        language: AppLanguage? = nil,
        bundle: Bundle? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> String {
        let effectiveLanguage = language ?? currentLanguage(defaults: defaults)
        let rootBundle = bundle ?? resourceBundle
        let localizedBundle = resolveLocalizedBundle(
            root: rootBundle,
            language: effectiveLanguage,
            preferredLanguages: preferredLanguages
        )
        let resolved = localizedBundle.localizedString(
            forKey: key,
            value: missingSentinel,
            table: table
        )
        if resolved != missingSentinel {
            return resolved
        }
        if let defaultValue {
            return defaultValue
        }
        return key
    }

    /// Looks up a format string from `HolmKit`'s catalog and formats it with the effective locale.
    public static func format(
        _ key: String,
        defaultValue: String? = nil,
        table: String = "Localizable",
        language: AppLanguage? = nil,
        bundle: Bundle? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages,
        _ arguments: CVarArg...
    ) -> String {
        let effectiveLanguage = language ?? currentLanguage(defaults: defaults)
        let template = string(
            key,
            defaultValue: defaultValue,
            table: table,
            language: effectiveLanguage,
            bundle: bundle,
            defaults: defaults,
            preferredLanguages: preferredLanguages
        )
        let locale = Locale(identifier: effectiveLanguage.resolvedCode(preferredLanguages: preferredLanguages))
        return String(format: template, locale: locale, arguments: arguments)
    }

    /// Convenience helper selecting between inline English and Simplified Chinese copy.
    /// Useful as a fallback when catalog resources are absent (e.g. SwiftPM `HolmMacApp` builds).
    public static func pick(
        en: String,
        zhHans: String,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> String {
        isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages) ? en : zhHans
    }
}

/// Safe localization lookup for `HolmApp` String Catalog resources.
///
/// In SwiftPM (`swift build --product HolmMacApp`), `apple/HolmApp/Resources` is excluded from
/// the target bundle, so `Bundle.main` does not contain compiled `Localizable.strings`. This helper
/// gracefully falls back to the caller-supplied English `defaultValue` instead of leaking raw keys.
public enum HolmAppL10n {
    private static let missingSentinel = "\u{0000}__holm_app_l10n_missing__\u{0000}"

    public static func string(
        _ key: String,
        defaultValue: String,
        table: String = "Localizable",
        language: AppLanguage? = nil,
        bundle: Bundle? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> String {
        let effectiveLanguage = language ?? HolmKitL10n.currentLanguage(defaults: defaults)
        let rootBundle = bundle ?? Bundle.main
        let localizedBundle = HolmKitL10n.resolveLocalizedBundle(
            root: rootBundle,
            language: effectiveLanguage,
            preferredLanguages: preferredLanguages
        )
        let resolved = localizedBundle.localizedString(
            forKey: key,
            value: missingSentinel,
            table: table
        )
        if resolved != missingSentinel {
            return resolved
        }
        return defaultValue
    }

    public static func format(
        _ key: String,
        defaultValue: String,
        table: String = "Localizable",
        language: AppLanguage? = nil,
        bundle: Bundle? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages,
        _ arguments: CVarArg...
    ) -> String {
        let effectiveLanguage = language ?? HolmKitL10n.currentLanguage(defaults: defaults)
        let template = string(
            key,
            defaultValue: defaultValue,
            table: table,
            language: effectiveLanguage,
            bundle: bundle,
            defaults: defaults,
            preferredLanguages: preferredLanguages
        )
        let locale = Locale(identifier: effectiveLanguage.resolvedCode(preferredLanguages: preferredLanguages))
        return String(format: template, locale: locale, arguments: arguments)
    }

    /// Catalog-first bilingual lookup for HolmApp strings.
    ///
    /// Unlike `string(_:defaultValue:)` (whose fallback is English-only), this
    /// returns inline Simplified Chinese copy when the compiled catalog is
    /// absent or lacks the key. That guarantees Chinese UI labels in the
    /// SwiftPM ad-hoc package and in packaged `.app` builds whose
    /// `Localizable.xcstrings` was not compiled/copied (Item111 C-I18N-01).
    public static func pick(
        _ key: String,
        en: String,
        zhHans: String,
        table: String = "Localizable",
        language: AppLanguage? = nil,
        bundle: Bundle? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> String {
        let effectiveLanguage = language ?? HolmKitL10n.currentLanguage(defaults: defaults)
        let rootBundle = bundle ?? Bundle.main
        let localizedBundle = HolmKitL10n.resolveLocalizedBundle(
            root: rootBundle,
            language: effectiveLanguage,
            preferredLanguages: preferredLanguages
        )
        let resolved = localizedBundle.localizedString(
            forKey: key,
            value: missingSentinel,
            table: table
        )
        if resolved != missingSentinel {
            return resolved
        }
        return HolmKitL10n.pick(
            en: en,
            zhHans: zhHans,
            language: effectiveLanguage,
            defaults: defaults,
            preferredLanguages: preferredLanguages
        )
    }

    /// Catalog-first bilingual format lookup (see `pick(_:en:zhHans:)`).
    public static func pickFormat(
        _ key: String,
        en: String,
        zhHans: String,
        table: String = "Localizable",
        language: AppLanguage? = nil,
        bundle: Bundle? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages,
        _ arguments: CVarArg...
    ) -> String {
        let effectiveLanguage = language ?? HolmKitL10n.currentLanguage(defaults: defaults)
        let template = pick(
            key,
            en: en,
            zhHans: zhHans,
            table: table,
            language: effectiveLanguage,
            bundle: bundle,
            defaults: defaults,
            preferredLanguages: preferredLanguages
        )
        let locale = Locale(identifier: effectiveLanguage.resolvedCode(preferredLanguages: preferredLanguages))
        return String(format: template, locale: locale, arguments: arguments)
    }
}
