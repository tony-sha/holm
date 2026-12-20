import SwiftUI

/// Parsed declarative keyboard shortcut from IR `Button.shortcut` / `IconButton.shortcut`.
public struct ParsedKeyboardShortcut: Equatable, Sendable {
    public let key: KeyEquivalent
    public let modifiers: EventModifiers
    public let displayBadge: String

    public init(key: KeyEquivalent, modifiers: EventModifiers, displayBadge: String) {
        self.key = key
        self.modifiers = modifiers
        self.displayBadge = displayBadge
    }
}

/// Pure, deterministic parser for IR shortcut expressions (e.g. `"cmd+n"`, `"cmd+enter"`, `"n"`).
/// Enforces bare-key anti-hijack rules and blocks macOS system / Holm global reserved shortcuts.
public enum HolmShortcutParser: Sendable {
    private enum CanonicalKey: Hashable {
        case char(Character)
        case enter
        case escape
        case space
        case tab
        case delete
        case up
        case down
        case left
        case right
    }

    private struct ReservedCombination: Hashable {
        let key: CanonicalKey
        let modifiersRaw: Int

        init(_ key: CanonicalKey, _ modifiers: EventModifiers) {
            self.key = key
            self.modifiersRaw = modifiers.rawValue
        }
    }

    private static let allowedPunctuation: Set<Character> = [
        "/", ".", ",", "-", "=", "[", "]", ";", "'", "`", "\\",
    ]

    private static let reservedCombinations: Set<ReservedCombination> = [
        // macOS system reserved shortcuts
        ReservedCombination(.char("q"), .command),
        ReservedCombination(.char("w"), .command),
        ReservedCombination(.char("h"), .command),
        ReservedCombination(.char("m"), .command),
        ReservedCombination(.char("c"), .command),
        ReservedCombination(.char("v"), .command),
        ReservedCombination(.char("x"), .command),
        ReservedCombination(.char("a"), .command),
        ReservedCombination(.char("z"), .command),
        ReservedCombination(.char("z"), [.command, .shift]),
        ReservedCombination(.char(","), .command),
        ReservedCombination(.tab, .command),
        // Holm global reserved shortcuts
        ReservedCombination(.char("k"), .command),
        ReservedCombination(.char("j"), .command),
        ReservedCombination(.char("n"), [.command, .shift]),
        ReservedCombination(.char("t"), [.command, .shift]),
    ]

    public static func parse(_ raw: String?) -> ParsedKeyboardShortcut? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        guard !trimmed.isEmpty else { return nil }

        let tokens = trimmed
            .split(separator: "+", omittingEmptySubsequences: false)
            .map { $0.trimmingCharacters(in: .whitespaces) }

        guard !tokens.isEmpty, tokens.allSatisfy({ !$0.isEmpty }) else {
            return nil
        }

        var modifiers: EventModifiers = []
        var keyToken: String?

        for (index, token) in tokens.enumerated() {
            if let modifier = parseModifier(token) {
                // Reject duplicate modifiers or trailing modifier with no key.
                guard !modifiers.contains(modifier), index < tokens.count - 1 else {
                    return nil
                }
                modifiers.insert(modifier)
            } else {
                // Key token must be the final token.
                guard index == tokens.count - 1, keyToken == nil else {
                    return nil
                }
                keyToken = token
            }
        }

        guard let keyToken else { return nil }

        let canonicalKey: CanonicalKey
        let keyEquivalent: KeyEquivalent
        let keyDisplay: String
        var effectiveModifiers = modifiers

        switch keyToken {
        case "esc", "escape":
            canonicalKey = .escape
            keyEquivalent = .escape
            keyDisplay = "⎋"
        case "enter", "return":
            guard !effectiveModifiers.isEmpty else { return nil }
            canonicalKey = .enter
            keyEquivalent = .return
            keyDisplay = "↵"
        case "space":
            guard !effectiveModifiers.isEmpty else { return nil }
            canonicalKey = .space
            keyEquivalent = .space
            keyDisplay = "Space"
        case "tab":
            guard !effectiveModifiers.isEmpty else { return nil }
            canonicalKey = .tab
            keyEquivalent = .tab
            keyDisplay = "⇥"
        case "delete", "backspace":
            guard !effectiveModifiers.isEmpty else { return nil }
            canonicalKey = .delete
            keyEquivalent = .delete
            keyDisplay = "⌫"
        case "up":
            guard !effectiveModifiers.isEmpty else { return nil }
            canonicalKey = .up
            keyEquivalent = .upArrow
            keyDisplay = "↑"
        case "down":
            guard !effectiveModifiers.isEmpty else { return nil }
            canonicalKey = .down
            keyEquivalent = .downArrow
            keyDisplay = "↓"
        case "left":
            guard !effectiveModifiers.isEmpty else { return nil }
            canonicalKey = .left
            keyEquivalent = .leftArrow
            keyDisplay = "←"
        case "right":
            guard !effectiveModifiers.isEmpty else { return nil }
            canonicalKey = .right
            keyEquivalent = .rightArrow
            keyDisplay = "→"
        default:
            guard keyToken.count == 1, let char = keyToken.first, char.isASCII else {
                return nil
            }
            if (char >= "a" && char <= "z") || (char >= "0" && char <= "9") {
                if effectiveModifiers.isEmpty {
                    effectiveModifiers = .command
                }
                canonicalKey = .char(char)
                keyEquivalent = KeyEquivalent(char)
                keyDisplay = String(char).uppercased()
            } else if allowedPunctuation.contains(char) {
                guard !effectiveModifiers.isEmpty else { return nil }
                canonicalKey = .char(char)
                keyEquivalent = KeyEquivalent(char)
                keyDisplay = String(char)
            } else {
                return nil
            }
        }

        let candidate = ReservedCombination(canonicalKey, effectiveModifiers)
        guard !reservedCombinations.contains(candidate) else {
            return nil
        }

        let badge = formatBadge(modifiers: effectiveModifiers, keyDisplay: keyDisplay)
        return ParsedKeyboardShortcut(
            key: keyEquivalent,
            modifiers: effectiveModifiers,
            displayBadge: badge
        )
    }

    private static func parseModifier(_ token: String) -> EventModifiers? {
        switch token {
        case "cmd", "command":
            return .command
        case "shift":
            return .shift
        case "opt", "option", "alt":
            return .option
        case "ctrl", "control":
            return .control
        default:
            return nil
        }
    }

    private static func formatBadge(modifiers: EventModifiers, keyDisplay: String) -> String {
        var prefix = ""
        if modifiers.contains(.control) { prefix += "⌃" }
        if modifiers.contains(.option) { prefix += "⌥" }
        if modifiers.contains(.command) { prefix += "⌘" }
        if modifiers.contains(.shift) { prefix += "⇧" }
        return prefix + keyDisplay
    }
}
