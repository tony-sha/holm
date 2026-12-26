import Foundation

/// Display-only presenter for immutable revision summaries and timestamps.
///
/// Stored summaries may be machine-oriented (`agent_loop`, `init`,
/// `Rollback to 01J... (切换为双列布局)`, `更新主题为 cyber_telemetry`).
/// This mapper only produces localized, human-facing copy for the timeline; it
/// never rewrites stored history or migrates the database. Unknown raw tokens
/// collapse to a safe generic label so ids, ULIDs and English engineering
/// jargon never reach the user interface.
public enum RevisionHistoryCopy {
    /// Coarse classification of a stored `created_at` value.
    public enum TimestampKind: Equatable, Sendable {
        /// Zero / negative / otherwise non-positive values: seed or legacy rows
        /// that have no meaningful wall-clock time (rendered as a built-in label).
        case builtIn
        /// A plausible positive epoch-millisecond timestamp.
        case valid
    }

    public static func timestampKind(createdAtMs: Int64) -> TimestampKind {
        createdAtMs > 0 ? .valid : .builtIn
    }

    /// Safe label for a non-positive / invalid timestamp (never a 1970 date).
    public static func builtInTimestampLabel(isEnglish: Bool) -> String {
        isEnglish ? "Built-in version" : "内置版本"
    }

    /// Human-facing timestamp text. Zero/invalid epochs resolve to a safe
    /// built-in label instead of `1970-01-01`.
    public static func timestampText(createdAtMs: Int64, isEnglish: Bool) -> String {
        guard timestampKind(createdAtMs: createdAtMs) == .valid else {
            return builtInTimestampLabel(isEnglish: isEnglish)
        }
        return Date(timeIntervalSince1970: Double(createdAtMs) / 1000.0)
            .formatted(date: .abbreviated, time: .shortened)
    }

    /// Generic fallback for empty or unrecognized engineering summaries.
    public static func genericSummary(isEnglish: Bool) -> String {
        isEnglish ? "Version update" : "版本更新"
    }

    /// Localized rollback action label for a schema revision number.
    public static func rollbackActionLabel(schemaRev: Int64, isEnglish: Bool) -> String {
        isEnglish ? "Roll back to v\(schemaRev)" : "回滚至 v\(schemaRev)"
    }

    /// Accessibility label for a row's rollback button, built from mapped copy
    /// so raw summaries / ULIDs are never announced.
    public static func rollbackAccessibilityLabel(summary: String?, schemaRev: Int64, isEnglish: Bool) -> String {
        let mapped = self.summary(summary, isEnglish: isEnglish)
        if isEnglish {
            return "Roll back to version \(schemaRev): \(mapped)"
        }
        return "回滚到版本 v\(schemaRev)：\(mapped)"
    }

    /// Maps a stored `revisions.summary` value to localized user-facing copy.
    public static func summary(_ raw: String?, isEnglish: Bool) -> String {
        let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        guard !trimmed.isEmpty else { return genericSummary(isEnglish: isEnglish) }

        // 1. Rollback producer: "Rollback to <ULID> (<original summary>)".
        //    Never expose the ULID or the nested raw summary.
        if isRollbackSummary(trimmed) {
            return isEnglish ? "Rolled back to an earlier version" : "已回滚至历史版本"
        }

        // 2. Raw source tags used directly as initial revision summaries.
        switch trimmed.lowercased() {
        case "agent_loop":
            return isEnglish ? "Created by the assistant" : "AI 助手创建"
        case "init":
            return isEnglish ? "Initial version" : "初始版本"
        case "seed":
            return isEnglish ? "Starter version" : "内置种子版本"
        default:
            break
        }

        // 3. Explicit theme-change sentence carrying a raw style id.
        if let themeSentence = themeChangeSentence(trimmed, isEnglish: isEnglish) {
            return themeSentence
        }

        // 4. Localize any known snake_case theme ids embedded in natural copy.
        let localized = localizeKnownThemeTokens(in: trimmed, isEnglish: isEnglish)

        // 5. Pure engineering identifier / bare ULID with no natural copy.
        if isRawEngineeringText(localized) {
            return genericSummary(isEnglish: isEnglish)
        }

        return localized
    }

    // MARK: - Private

    private static let rollbackPrefix = "rollback to "

    private static func isRollbackSummary(_ text: String) -> Bool {
        text.lowercased().hasPrefix(rollbackPrefix)
    }

    /// Matches `更新主题为 <style_id>` / `Updated theme to <style_id>`.
    /// A typed regex literal gives a strongly typed capture tuple
    /// (`output.1`); a runtime `Regex(string)` would yield `AnyRegexOutput`.
    private static func themeChangeSentence(_ text: String, isEnglish: Bool) -> String? {
        let themeSentenceRegex = #/^(?:更新主题为|切换主题为|Updated theme to|Switched theme to)\s*([A-Za-z0-9_]+)\s*[。.]?$/#
        guard let match = text.wholeMatch(of: themeSentenceRegex) else {
            return nil
        }
        let token = String(match.output.1)
        if let style = HolmThemeStyle(rawValue: token) {
            let name = isEnglish ? style.englishName : style.chineseName
            return isEnglish ? "Switched theme to “\(name)”" : "更新主题为「\(name)」"
        }
        // Unknown style id: do not leak the raw token.
        return isEnglish ? "Theme updated" : "更新主题"
    }

    /// Replaces known `snake_case` theme ids anywhere in natural copy with the
    /// localized display name. The bare `native` id is only replaced inside the
    /// explicit theme sentence (handled above) to avoid hitting English prose.
    private static func localizeKnownThemeTokens(in text: String, isEnglish: Bool) -> String {
        var result = text
        for style in HolmThemeStyle.allCases where style.rawValue.contains("_") {
            let name = isEnglish ? style.englishName : style.chineseName
            result = result.replacingOccurrences(
                of: style.rawValue,
                with: name,
                options: [.regularExpression]
            )
        }
        return result
    }

    /// True when `text` is dominated by machine tokens (ULIDs / snake_case ids)
    /// and contains no CJK natural-language characters.
    private static func isRawEngineeringText(_ text: String) -> Bool {
        if containsCJK(text) { return false }

        // A Crockford-base32 ULID (26 chars) with no readable sentence.
        if let ulidRegex = try? Regex(#"[0-9A-HJKMNP-TV-Z]{26}"#),
           text.firstMatch(of: ulidRegex) != nil {
            return true
        }

        // A single snake_case identifier (e.g. `set_page_layout`, `agent_loop`).
        if let snakeRegex = try? Regex(#"^[A-Za-z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)+$"#),
           text.wholeMatch(of: snakeRegex) != nil {
            return true
        }

        // Parenthesized / punctuated identifier such as `foo_bar (v2)`.
        let stripped = text.trimmingCharacters(in: CharacterSet(charactersIn: "()[]{}（）【】 \t\r\n。.,;:"))
        if let snakeRegex = try? Regex(#"^[A-Za-z][A-Za-z0-9]*(?:_[A-Za-z0-9]+)+(?:\s*[vV]?\d+)?$"#),
           stripped.wholeMatch(of: snakeRegex) != nil {
            return true
        }

        return false
    }

    private static func containsCJK(_ text: String) -> Bool {
        for scalar in text.unicodeScalars {
            if (0x4E00...0x9FFF).contains(scalar.value)
                || (0x3400...0x4DBF).contains(scalar.value) {
                return true
            }
        }
        return false
    }
}
