import SwiftUI

/// Cross-platform Apple HIG / macOS Design Tokens shared across `HolmKit` primitives.
public enum DesignTokens {
    public enum Spacing {
        public static let xs: CGFloat = 4
        public static let sm: CGFloat = 8
        public static let md: CGFloat = 12
        public static let lg: CGFloat = 16
        public static let xl: CGFloat = 24
    }

    public enum Radius {
        public static let sm: CGFloat = 8
        public static let md: CGFloat = 12
        public static let lg: CGFloat = 16
        public static let pill: CGFloat = 999
    }

    public static var cardBackground: Color {
        #if os(macOS)
        return Color(nsColor: .controlBackgroundColor)
        #else
        return Color(uiColor: .secondarySystemGroupedBackground)
        #endif
    }

    public static var surfaceBackground: Color {
        #if os(macOS)
        return Color(nsColor: .windowBackgroundColor)
        #else
        return Color(uiColor: .systemGroupedBackground)
        #endif
    }

    public static var subtleBorder: Color {
        Color.primary.opacity(0.08)
    }

    public static func toneColor(_ tone: SemanticTone, accent: Color = .accentColor) -> Color {
        switch tone {
        case .neutral:
            return .primary
        case .accent:
            return accent
        case .positive:
            return .green
        case .warning:
            return .orange
        case .critical:
            return .red
        }
    }

    public static func accentColor(named name: String) -> Color {
        switch name.lowercased() {
        case "amber", "orange":
            return .orange
        case "emerald", "green":
            return .green
        case "indigo":
            return .indigo
        case "rose", "red":
            return .red
        case "sky", "blue":
            return .blue
        case "purple":
            return .purple
        case "teal":
            return .teal
        case "cyan":
            return .cyan
        case "mint":
            return .mint
        case "yellow":
            return .yellow
        case "pink":
            return .pink
        case "brown":
            return .brown
        case "gray":
            return .gray
        case "neutral":
            return .primary
        default:
            return .accentColor
        }
    }

    public static func font(for style: TextStyleKind) -> Font {
        switch style {
        case .title:
            return .title2.weight(.semibold)
        case .headline:
            return .headline
        case .subheadline:
            return .subheadline
        case .body:
            return .body
        case .caption:
            return .caption
        case .footnote:
            return .footnote
        case .mono:
            return .system(.body, design: .monospaced)
        }
    }
}
