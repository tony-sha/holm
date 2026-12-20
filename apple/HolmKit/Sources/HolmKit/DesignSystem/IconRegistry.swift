import Foundation

/// Deterministic whitelist mapping IR semantic icon names to SF Symbols.
public enum IconRegistry {
    private static let mapping: [String: String] = [
        "coffee_cup": "cup.and.saucer.fill",
        "add": "plus",
        "chart": "chart.bar.fill",
        "flame": "flame.fill",
        "wallet": "creditcard.fill",
        "check": "checkmark.circle.fill",
        "trash": "trash",
        "search": "magnifyingglass",
        "calendar": "calendar",
        "edit": "pencil",
        "sparkles": "sparkles",
        "history": "clock.arrow.circlepath",
        "export": "square.and.arrow.up",
        "settings": "gearshape",
        "chevron_left": "chevron.left",
        "chevron_right": "chevron.right",
        "fitness": "figure.run",
        "tag": "tag.fill",
        "filter": "line.3.horizontal.decrease.circle",
        "alert": "exclamationmark.triangle.fill",
        "island": "circle.hexagongrid.fill",
        "book": "book.fill",
        "heart": "heart.fill",
        "moon": "moon.stars.fill",
        "bolt": "bolt.fill",
    ]

    public static func symbolName(for semanticName: String?) -> String {
        guard let semanticName = semanticName?.trimmingCharacters(in: .whitespacesAndNewlines),
              !semanticName.isEmpty else {
            return "square.grid.2x2"
        }
        if let mapped = mapping[semanticName] {
            return mapped
        }
        // Rust Gate 1 whitelists direct SF Symbol names (e.g. "cup.and.saucer.fill", "figure.run").
        return semanticName
    }

    public static var supportedIconNames: [String] {
        mapping.keys.sorted()
    }
}
