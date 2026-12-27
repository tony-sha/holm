import Foundation
import SwiftUI
#if os(macOS)
import AppKit
#elseif canImport(UIKit)
import UIKit
#endif

// MARK: - Clipboard Helper

enum HolmDevClipboard {
    static func copy(_ text: String) {
        #if os(macOS)
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(text, forType: .string)
        #elseif canImport(UIKit)
        UIPasteboard.general.string = text
        #endif
    }
}

// MARK: - Lightweight Single-Pass Syntax Highlighter

public enum CodeSyntaxHighlighter {
    private static let keywordSets: [String: Set<String>] = [
        "rust": [
            "pub", "fn", "let", "mut", "const", "struct", "enum", "impl", "trait", "for", "in",
            "if", "else", "match", "return", "use", "mod", "where", "async", "await", "type",
            "ref", "self", "Self", "true", "false", "Some", "None", "Ok", "Err",
        ],
        "swift": [
            "public", "private", "internal", "fileprivate", "struct", "class", "enum", "actor",
            "protocol", "extension", "func", "let", "var", "if", "else", "guard", "switch",
            "case", "default", "return", "for", "in", "while", "async", "await", "throws",
            "throw", "try", "catch", "import", "some", "any", "true", "false", "nil", "self",
        ],
        "typescript": [
            "export", "import", "from", "const", "let", "var", "function", "return", "if", "else",
            "switch", "case", "interface", "type", "class", "extends", "implements", "async",
            "await", "new", "true", "false", "null", "undefined", "readonly",
        ],
        "javascript": [
            "export", "import", "from", "const", "let", "var", "function", "return", "if", "else",
            "switch", "case", "class", "extends", "async", "await", "new", "true", "false",
            "null", "undefined",
        ],
        "python": [
            "def", "class", "return", "if", "elif", "else", "for", "in", "while", "import",
            "from", "as", "with", "try", "except", "finally", "raise", "async", "await",
            "True", "False", "None", "and", "or", "not", "pass", "yield",
        ],
        "sql": [
            "SELECT", "FROM", "WHERE", "INSERT", "INTO", "VALUES", "UPDATE", "SET", "DELETE",
            "CREATE", "TABLE", "INDEX", "ALTER", "ADD", "COLUMN", "JOIN", "LEFT", "INNER",
            "ON", "GROUP", "BY", "ORDER", "LIMIT", "AND", "OR", "NOT", "NULL", "AS",
        ],
        "bash": [
            "if", "then", "else", "fi", "for", "do", "done", "case", "esac", "in", "function",
            "export", "local", "return", "exit", "set", "echo",
        ],
    ]

    public static func highlight(
        _ line: String,
        language: String,
        isDark: Bool
    ) -> AttributedString {
        var result = AttributedString(line)
        let lang = language.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let baseColor = isDark
            ? HolmRGB(hex: "#E6EFEA").color
            : HolmRGB(hex: "#172E2B").color
        result.foregroundColor = baseColor

        guard lang != "plain", !line.isEmpty else {
            return result
        }

        let keywordColor = isDark
            ? HolmRGB(hex: "#7AD9BE").color
            : HolmRGB(hex: "#15584D").color
        let stringColor = isDark
            ? HolmRGB(hex: "#F2C57C").color
            : HolmRGB(hex: "#9A4A10").color
        let commentColor = isDark
            ? HolmRGB(hex: "#7E948C").color
            : HolmRGB(hex: "#6B7C76").color
        let numberColor = isDark
            ? HolmRGB(hex: "#93C5FD").color
            : HolmRGB(hex: "#1D4E89").color
        let typeColor = isDark
            ? HolmRGB(hex: "#C4B5FD").color
            : HolmRGB(hex: "#5B3B8C").color

        let keywords = keywordSets[lang] ?? []
        let chars = Array(line.unicodeScalars)
        let n = chars.count
        var i = 0

        func scalarRange(_ startIdx: Int, _ endIdx: Int) -> Range<AttributedString.Index>? {
            guard startIdx < endIdx, startIdx >= 0, endIdx <= n else { return nil }
            let sIdx = line.unicodeScalars.index(line.unicodeScalars.startIndex, offsetBy: startIdx)
            let eIdx = line.unicodeScalars.index(line.unicodeScalars.startIndex, offsetBy: endIdx)
            guard let aStart = AttributedString.Index(sIdx, within: result),
                  let aEnd = AttributedString.Index(eIdx, within: result) else {
                return nil
            }
            return aStart..<aEnd
        }

        while i < n {
            let c = chars[i]
            // Line comments (//, #, --)
            let isSlashComment = (c == "/" && i + 1 < n && chars[i + 1] == "/")
            let isHashComment = (c == "#" && ["python", "bash", "yaml", "toml"].contains(lang))
            let isSqlComment = (c == "-" && i + 1 < n && chars[i + 1] == "-" && lang == "sql")
            if isSlashComment || isHashComment || isSqlComment {
                if let range = scalarRange(i, n) {
                    result[range].foregroundColor = commentColor
                }
                break
            }

            // String literals
            if c == "\"" || c == "'" {
                let quote = c
                let start = i
                i += 1
                while i < n {
                    if chars[i] == "\\" && i + 1 < n {
                        i += 2
                        continue
                    }
                    if chars[i] == quote {
                        i += 1
                        break
                    }
                    i += 1
                }
                if let range = scalarRange(start, i) {
                    result[range].foregroundColor = stringColor
                }
                continue
            }

            // Numbers
            if CharacterSet.decimalDigits.contains(c) {
                let start = i
                while i < n && (CharacterSet.alphanumerics.contains(chars[i]) || chars[i] == "." || chars[i] == "_") {
                    i += 1
                }
                if let range = scalarRange(start, i) {
                    result[range].foregroundColor = numberColor
                }
                continue
            }

            // Identifiers / Keywords / Types
            if CharacterSet.letters.contains(c) || c == "_" {
                let start = i
                while i < n && (CharacterSet.alphanumerics.contains(chars[i]) || chars[i] == "_") {
                    i += 1
                }
                let token = String(String.UnicodeScalarView(chars[start..<i]))
                if keywords.contains(token) || (lang == "sql" && keywords.contains(token.uppercased())) {
                    if let range = scalarRange(start, i) {
                        result[range].foregroundColor = keywordColor
                    }
                } else if let first = token.unicodeScalars.first,
                          CharacterSet.uppercaseLetters.contains(first),
                          token.count >= 2,
                          token.unicodeScalars.contains(where: { CharacterSet.lowercaseLetters.contains($0) }) {
                    if let range = scalarRange(start, i) {
                        result[range].foregroundColor = typeColor
                    }
                }
                continue
            }

            i += 1
        }
        return result
    }
}

// MARK: - 1. HolmCodeDiffView

public struct HolmCodeDiffView: View {
    public let props: CodeDiffProps
    public let irNodeId: String?
    public let context: RenderContext?

    @State private var activeMode: String
    @State private var didCopy: Bool = false
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(
        props: CodeDiffProps,
        irNodeId: String? = nil,
        context: RenderContext? = nil
    ) {
        self.props = props
        self.irNodeId = irNodeId
        self.context = context
        _activeMode = State(initialValue: props.viewMode == "split" ? "split" : "unified")
    }

    public var body: some View {
        let isDark = colorScheme == .dark
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: isDark)
        let cardRadius = max(8, theme.radiusMD)
        let cardBg = isDark ? HolmRGB(hex: "#151C19").color : DesignTokens.Brand.cardSurface
        let headerBg = isDark ? HolmRGB(hex: "#1B2420").color : HolmRGB(hex: "#F1F5F0").color
        let borderCol = isDark ? HolmRGB(hex: "#293430").color : DesignTokens.Brand.hairlineBorder

        VStack(alignment: .leading, spacing: 0) {
            // Header
            HStack(spacing: 8) {
                Image(systemName: "doc.text.magnifyingglass")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(DesignTokens.Brand.pineAccent)

                VStack(alignment: .leading, spacing: 1) {
                    Text(headerTitle)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(DesignTokens.Brand.inkPrimary)
                        .lineLimit(1)
                    if let fp = props.filePath, !fp.isEmpty, fp != headerTitle {
                        Text(fp)
                            .font(.system(.caption2, design: .monospaced))
                            .foregroundStyle(DesignTokens.Brand.inkSecondary)
                            .lineLimit(1)
                    }
                }

                if !props.language.isEmpty && props.language != "plain" {
                    Text(props.language.uppercased())
                        .font(.system(size: 10, weight: .semibold, design: .monospaced))
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(DesignTokens.Brand.pineMist, in: Capsule())
                }

                Spacer(minLength: 6)

                HStack(spacing: 4) {
                    Text("+\(props.additions)")
                        .font(.system(.caption2, design: .monospaced, weight: .semibold))
                        .foregroundStyle(isDark ? HolmRGB(hex: "#6EE7B7").color : HolmRGB(hex: "#0F6B4E").color)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(
                            (isDark ? HolmRGB(hex: "#113327") : HolmRGB(hex: "#E1F4EC")).color,
                            in: Capsule()
                        )
                    Text("-\(props.deletions)")
                        .font(.system(.caption2, design: .monospaced, weight: .semibold))
                        .foregroundStyle(isDark ? HolmRGB(hex: "#FCA5A5").color : HolmRGB(hex: "#B42318").color)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(
                            (isDark ? HolmRGB(hex: "#38181A") : HolmRGB(hex: "#FDECEC")).color,
                            in: Capsule()
                        )
                }

                if !props.lines.isEmpty {
                    modeToggle(isDark: isDark)
                }

                if !props.rawDiff.isEmpty {
                    copyButton(text: props.rawDiff, label: HolmKitL10n.pick(en: "Copy", zhHans: "复制"))
                }

                if let irNodeId, let context {
                    HolmAiModuleInlineButton(irNodeId: irNodeId, context: context)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .background(headerBg)

            Divider().overlay(borderCol)

            // Body
            if props.lines.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: "doc.plaintext")
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                    Text(props.emptyMessage ?? HolmKitL10n.pick(en: "No diff lines available", zhHans: "暂无代码变更差异"))
                        .font(.caption)
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(14)
            } else if activeMode == "split" {
                splitDiffBody(isDark: isDark)
            } else {
                unifiedDiffBody(isDark: isDark)
            }

            if props.truncated {
                Divider().overlay(borderCol)
                Text(
                    HolmKitL10n.pick(
                        en: "Showing \(props.lines.count) of \(props.totalLines) lines",
                        zhHans: "仅显示前 \(props.lines.count) / \(props.totalLines) 行"
                    )
                )
                .font(.caption2)
                .foregroundStyle(DesignTokens.Brand.inkSecondary)
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
            }
        }
        .background(cardBg, in: RoundedRectangle(cornerRadius: cardRadius))
        .clipShape(RoundedRectangle(cornerRadius: cardRadius))
        .overlay(
            RoundedRectangle(cornerRadius: cardRadius)
                .strokeBorder(borderCol, lineWidth: 1)
        )
    }

    private var headerTitle: String {
        if let title = props.title?.trimmingCharacters(in: .whitespacesAndNewlines), !title.isEmpty {
            return title
        }
        if let fp = props.filePath?.trimmingCharacters(in: .whitespacesAndNewlines), !fp.isEmpty {
            return fp
        }
        return HolmKitL10n.pick(en: "Code Diff", zhHans: "代码差异")
    }

    private func modeToggle(isDark: Bool) -> some View {
        HStack(spacing: 2) {
            modePill("unified", label: HolmKitL10n.pick(en: "Unified", zhHans: "合并"), isDark: isDark)
            modePill("split", label: HolmKitL10n.pick(en: "Split", zhHans: "分栏"), isDark: isDark)
        }
        .padding(2)
        .background(
            (isDark ? HolmRGB(hex: "#111513") : HolmRGB(hex: "#E5ECE6")).color,
            in: RoundedRectangle(cornerRadius: 6)
        )
    }

    private func modePill(_ mode: String, label: String, isDark: Bool) -> some View {
        let selected = activeMode == mode
        return Button {
            activeMode = mode
        } label: {
            Text(label)
                .font(.caption2.weight(selected ? .semibold : .medium))
                .foregroundStyle(selected ? DesignTokens.Brand.pineForeground : DesignTokens.Brand.inkSecondary)
                .padding(.horizontal, 7)
                .padding(.vertical, 3)
                .background(
                    selected ? DesignTokens.Brand.pineAccent : Color.clear,
                    in: RoundedRectangle(cornerRadius: 5)
                )
        }
        .buttonStyle(.plain)
    }

    private func copyButton(text: String, label: String) -> some View {
        Button {
            HolmDevClipboard.copy(text)
            didCopy = true
            Task { @MainActor in
                try? await Task.sleep(for: .seconds(1.4))
                didCopy = false
            }
        } label: {
            HStack(spacing: 3) {
                Image(systemName: didCopy ? "checkmark" : "doc.on.doc")
                    .font(.caption2.weight(.semibold))
                Text(didCopy ? HolmKitL10n.pick(en: "Copied", zhHans: "已复制") : label)
                    .font(.caption2.weight(.medium))
            }
            .foregroundStyle(didCopy ? DesignTokens.Brand.pineAccent : DesignTokens.Brand.inkSecondary)
            .padding(.horizontal, 7)
            .padding(.vertical, 3)
            .background(DesignTokens.Brand.pineMist.opacity(0.65), in: RoundedRectangle(cornerRadius: 5))
        }
        .buttonStyle(.plain)
    }

    private func unifiedDiffBody(isDark: Bool) -> some View {
        let rows = VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(props.lines.enumerated()), id: \.offset) { _, line in
                unifiedDiffRow(line, isDark: isDark)
            }
        }
        return ViewThatFits(in: .horizontal) {
            rows
                .frame(maxWidth: .infinity, alignment: .leading)
            ScrollView(.horizontal, showsIndicators: false) {
                rows
                    .frame(minWidth: 360, alignment: .leading)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func unifiedDiffRow(_ line: DiffLine, isDark: Bool) -> some View {
        let bg = diffRowBackground(line.kind, isDark: isDark)
        let gutterFg = isDark ? HolmRGB(hex: "#6F857D").color : HolmRGB(hex: "#7A8C85").color
        let sign = diffSign(line.kind)
        let signColor = diffSignColor(line.kind, isDark: isDark)

        return HStack(alignment: .top, spacing: 0) {
            if line.kind == .hunkHeader || line.kind == .fileHeader {
                Text(line.text)
                    .font(.system(size: 11.5, weight: .medium, design: .monospaced))
                    .foregroundStyle(isDark ? HolmRGB(hex: "#7AD9BE").color : DesignTokens.Brand.pineAccent)
                    .padding(.horizontal, 12)
                    .padding(.vertical, 4)
                    .frame(maxWidth: .infinity, alignment: .leading)
            } else {
                Text(line.oldLine.map(String.init) ?? "")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(gutterFg)
                    .frame(width: 34, alignment: .trailing)
                    .padding(.trailing, 4)
                Text(line.newLine.map(String.init) ?? "")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(gutterFg)
                    .frame(width: 34, alignment: .trailing)
                    .padding(.trailing, 8)
                Text(sign)
                    .font(.system(size: 12, weight: .bold, design: .monospaced))
                    .foregroundStyle(signColor)
                    .frame(width: 16, alignment: .center)
                    .padding(.trailing, 4)
                Text(CodeSyntaxHighlighter.highlight(line.text, language: props.language, isDark: isDark))
                    .font(.system(size: 12, design: .monospaced))
                    .fixedSize(horizontal: true, vertical: false)
                    .padding(.trailing, 12)
            }
        }
        .padding(.vertical, 2)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(bg)
    }

    public enum SplitDiffSide: Sendable, Equatable {
        case left
        case right
    }

    public nonisolated static func splitLineNumber(for line: DiffLine, side: SplitDiffSide) -> UInt32? {
        switch side {
        case .left:
            return line.kind == .added ? nil : line.oldLine
        case .right:
            return line.kind == .removed ? nil : line.newLine
        }
    }

    private func splitDiffBody(isDark: Bool) -> some View {
        let pairs = buildSplitPairs(props.lines)
        return VStack(alignment: .leading, spacing: 0) {
            ForEach(Array(pairs.enumerated()), id: \.offset) { _, pair in
                HStack(alignment: .top, spacing: 0) {
                    splitCell(pair.left, side: .left, isDark: isDark)
                    Divider()
                    splitCell(pair.right, side: .right, isDark: isDark)
                }
            }
        }
    }

    private func splitCell(_ line: DiffLine?, side: SplitDiffSide, isDark: Bool) -> some View {
        let bg = line.map { diffRowBackground($0.kind, isDark: isDark) } ?? Color.clear
        let gutterFg = isDark ? HolmRGB(hex: "#6F857D").color : HolmRGB(hex: "#7A8C85").color
        return HStack(alignment: .top, spacing: 4) {
            if let line {
                let lineNum = Self.splitLineNumber(for: line, side: side)
                Text(lineNum.map(String.init) ?? "")
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(gutterFg)
                    .frame(width: 28, alignment: .trailing)
                Text(CodeSyntaxHighlighter.highlight(line.text, language: props.language, isDark: isDark))
                    .font(.system(size: 11.5, design: .monospaced))
                    .lineLimit(1)
                    .truncationMode(.tail)
            } else {
                Text(" ")
                    .font(.system(size: 11.5, design: .monospaced))
            }
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 2)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(bg)
    }

    private func buildSplitPairs(_ lines: [DiffLine]) -> [(left: DiffLine?, right: DiffLine?)] {
        var out: [(DiffLine?, DiffLine?)] = []
        var pendingRemoved: [DiffLine] = []
        var pendingAdded: [DiffLine] = []

        func flush() {
            let count = max(pendingRemoved.count, pendingAdded.count)
            for idx in 0..<count {
                let l = idx < pendingRemoved.count ? pendingRemoved[idx] : nil
                let r = idx < pendingAdded.count ? pendingAdded[idx] : nil
                out.append((l, r))
            }
            pendingRemoved.removeAll()
            pendingAdded.removeAll()
        }

        for line in lines {
            switch line.kind {
            case .removed:
                pendingRemoved.append(line)
            case .added:
                pendingAdded.append(line)
            case .context:
                flush()
                out.append((line, line))
            case .hunkHeader, .fileHeader:
                flush()
                out.append((line, line))
            }
        }
        flush()
        return out
    }

    private func diffSign(_ kind: DiffLineKind) -> String {
        switch kind {
        case .added: return "+"
        case .removed: return "-"
        case .context, .hunkHeader, .fileHeader: return " "
        }
    }

    private func diffSignColor(_ kind: DiffLineKind, isDark: Bool) -> Color {
        switch kind {
        case .added:
            return isDark ? HolmRGB(hex: "#4FB89C").color : HolmRGB(hex: "#15584D").color
        case .removed:
            return isDark ? HolmRGB(hex: "#F87171").color : HolmRGB(hex: "#C62E24").color
        default:
            return DesignTokens.Brand.inkSecondary
        }
    }

    private func diffRowBackground(_ kind: DiffLineKind, isDark: Bool) -> Color {
        switch kind {
        case .added:
            return isDark ? HolmRGB(hex: "#122B22").color : HolmRGB(hex: "#EAF6EE").color
        case .removed:
            return isDark ? HolmRGB(hex: "#2E1718").color : HolmRGB(hex: "#FDEEEE").color
        case .hunkHeader, .fileHeader:
            return isDark ? HolmRGB(hex: "#182924").color : HolmRGB(hex: "#E8F0E9").color
        case .context:
            return Color.clear
        }
    }
}

// MARK: - 2. HolmLogStreamView

public struct HolmLogStreamView: View {
    public let props: LogStreamProps
    public let irNodeId: String?
    public let context: RenderContext?

    @State private var selectedLevel: LogLevelKind? = nil
    @State private var collapsedGroups: Set<String>
    @State private var expandedEntryIds: Set<String> = []
    @State private var didCopy: Bool = false
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(
        props: LogStreamProps,
        irNodeId: String? = nil,
        context: RenderContext? = nil
    ) {
        self.props = props
        self.irNodeId = irNodeId
        self.context = context
        if props.defaultCollapsed {
            let allGroups = Set(props.entries.compactMap { $0.group })
            _collapsedGroups = State(initialValue: allGroups)
        } else {
            _collapsedGroups = State(initialValue: [])
        }
    }

    private var filteredEntries: [LogStreamEntry] {
        guard let selectedLevel else { return props.entries }
        if selectedLevel == .info {
            return props.entries.filter { $0.level == .info || $0.level == .debug || $0.level == .success }
        }
        return props.entries.filter { $0.level == selectedLevel }
    }

    private var allGroupNames: [String] {
        var seen = Set<String>()
        var ordered: [String] = []
        for entry in filteredEntries {
            if let g = entry.group, !g.isEmpty, seen.insert(g).inserted {
                ordered.append(g)
            }
        }
        return ordered
    }

    public var body: some View {
        let isDark = colorScheme == .dark
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: isDark)
        let cardRadius = max(8, theme.radiusMD)
        let cardBg = isDark ? HolmRGB(hex: "#151C19").color : DesignTokens.Brand.cardSurface
        let headerBg = isDark ? HolmRGB(hex: "#1B2420").color : HolmRGB(hex: "#F1F5F0").color
        let borderCol = isDark ? HolmRGB(hex: "#293430").color : DesignTokens.Brand.hairlineBorder

        VStack(alignment: .leading, spacing: 0) {
            // Header
            HStack(spacing: 8) {
                Image(systemName: "terminal")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(DesignTokens.Brand.pineAccent)

                Text(props.title?.isEmpty == false ? props.title! : HolmKitL10n.pick(en: "Log Stream", zhHans: "日志流"))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(DesignTokens.Brand.inkPrimary)
                    .lineLimit(1)

                Spacer(minLength: 6)

                if !allGroupNames.isEmpty {
                    let allCollapsed = allGroupNames.allSatisfy { collapsedGroups.contains($0) }
                    Button {
                        if allCollapsed {
                            collapsedGroups.removeAll()
                        } else {
                            collapsedGroups = Set(allGroupNames)
                        }
                    } label: {
                        Text(
                            allCollapsed
                                ? HolmKitL10n.pick(en: "Expand All", zhHans: "全部展开")
                                : HolmKitL10n.pick(en: "Collapse", zhHans: "收起分组")
                        )
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(DesignTokens.Brand.pineMist.opacity(0.65), in: RoundedRectangle(cornerRadius: 5))
                    }
                    .buttonStyle(.plain)
                }

                if !props.rawLog.isEmpty {
                    Button {
                        HolmDevClipboard.copy(props.rawLog)
                        didCopy = true
                        Task { @MainActor in
                            try? await Task.sleep(for: .seconds(1.4))
                            didCopy = false
                        }
                    } label: {
                        HStack(spacing: 3) {
                            Image(systemName: didCopy ? "checkmark" : "doc.on.doc")
                                .font(.caption2.weight(.semibold))
                            Text(didCopy ? HolmKitL10n.pick(en: "Copied", zhHans: "已复制") : HolmKitL10n.pick(en: "Copy", zhHans: "复制"))
                                .font(.caption2.weight(.medium))
                        }
                        .foregroundStyle(didCopy ? DesignTokens.Brand.pineAccent : DesignTokens.Brand.inkSecondary)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(DesignTokens.Brand.pineMist.opacity(0.65), in: RoundedRectangle(cornerRadius: 5))
                    }
                    .buttonStyle(.plain)
                }

                if let irNodeId, let context {
                    HolmAiModuleInlineButton(irNodeId: irNodeId, context: context)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .background(headerBg)

            if props.showLevelFilter && !props.entries.isEmpty {
                Divider().overlay(borderCol.opacity(0.7))
                HStack(spacing: 6) {
                    levelFilterPill(
                        nil,
                        label: HolmKitL10n.pick(en: "All", zhHans: "全部"),
                        count: props.entries.count,
                        tint: DesignTokens.Brand.pineAccent,
                        isDark: isDark
                    )
                    levelFilterPill(
                        .info,
                        label: HolmKitL10n.pick(en: "Info", zhHans: "常规"),
                        count: Int(props.infoCount + props.successCount),
                        tint: DesignTokens.Brand.pineAccent,
                        isDark: isDark
                    )
                    levelFilterPill(
                        .warn,
                        label: HolmKitL10n.pick(en: "Warn", zhHans: "告警"),
                        count: Int(props.warnCount),
                        tint: isDark ? HolmRGB(hex: "#FBBF24").color : HolmRGB(hex: "#B45309").color,
                        isDark: isDark
                    )
                    levelFilterPill(
                        .error,
                        label: HolmKitL10n.pick(en: "Error", zhHans: "错误"),
                        count: Int(props.errorCount),
                        tint: isDark ? HolmRGB(hex: "#F87171").color : HolmRGB(hex: "#C62E24").color,
                        isDark: isDark
                    )
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(headerBg.opacity(0.55))
            }

            Divider().overlay(borderCol)

            if filteredEntries.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: "text.alignleft")
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                    Text(props.emptyMessage ?? HolmKitL10n.pick(en: "No log entries", zhHans: "暂无运行日志"))
                        .font(.caption)
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(14)
            } else {
                VStack(alignment: .leading, spacing: 0) {
                    ForEach(Array(groupedSections.enumerated()), id: \.offset) { idx, section in
                        if idx > 0 {
                            Divider().overlay(borderCol.opacity(0.6))
                        }
                        if let groupName = section.group {
                            logGroupBlock(groupName: groupName, entries: section.entries, isDark: isDark)
                        } else {
                            ForEach(section.entries) { entry in
                                logEntryRow(entry, isDark: isDark)
                            }
                        }
                    }
                }
                .padding(.vertical, 4)
            }
        }
        .background(cardBg, in: RoundedRectangle(cornerRadius: cardRadius))
        .clipShape(RoundedRectangle(cornerRadius: cardRadius))
        .overlay(
            RoundedRectangle(cornerRadius: cardRadius)
                .strokeBorder(borderCol, lineWidth: 1)
        )
    }

    private struct LogGroupSection {
        let group: String?
        let entries: [LogStreamEntry]
    }

    private var groupedSections: [LogGroupSection] {
        var sections: [LogGroupSection] = []
        for entry in filteredEntries {
            let key = entry.group?.trimmingCharacters(in: .whitespacesAndNewlines)
            let normalized = (key?.isEmpty == false) ? key : nil
            if let last = sections.last, last.group == normalized {
                sections[sections.count - 1] = LogGroupSection(group: normalized, entries: last.entries + [entry])
            } else {
                sections.append(LogGroupSection(group: normalized, entries: [entry]))
            }
        }
        return sections
    }

    private func logGroupBlock(groupName: String, entries: [LogStreamEntry], isDark: Bool) -> some View {
        let isCollapsed = collapsedGroups.contains(groupName)
        return VStack(alignment: .leading, spacing: 0) {
            Button {
                if isCollapsed {
                    collapsedGroups.remove(groupName)
                } else {
                    collapsedGroups.insert(groupName)
                }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: isCollapsed ? "chevron.right" : "chevron.down")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(DesignTokens.Brand.pineAccent)
                        .frame(width: 12)
                    Text(groupName)
                        .font(.system(.caption, design: .monospaced, weight: .semibold))
                        .foregroundStyle(DesignTokens.Brand.inkPrimary)
                    Text("\(entries.count)")
                        .font(.system(size: 10, weight: .semibold, design: .monospaced))
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(DesignTokens.Brand.pineMist, in: Capsule())
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background((isDark ? HolmRGB(hex: "#182420") : HolmRGB(hex: "#F4F7F3")).color)
            }
            .buttonStyle(.plain)

            if !isCollapsed {
                ForEach(entries) { entry in
                    logEntryRow(entry, isDark: isDark)
                }
            }
        }
    }

    private func logEntryRow(_ entry: LogStreamEntry, isDark: Bool) -> some View {
        let hasDetail = !(entry.detail?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true)
        let isExpanded = expandedEntryIds.contains(entry.id)
        let badge = levelBadgeInfo(entry.level, isDark: isDark)

        return VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .firstTextBaseline, spacing: 7) {
                if let ts = entry.timestamp, !ts.isEmpty {
                    Text(ts)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                }

                Text(badge.label)
                    .font(.system(size: 10, weight: .bold, design: .monospaced))
                    .foregroundStyle(badge.fg)
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1.5)
                    .background(badge.bg, in: RoundedRectangle(cornerRadius: 4))

                Text(entry.message)
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundStyle(DesignTokens.Brand.inkPrimary)
                    .fixedSize(horizontal: false, vertical: true)

                Spacer(minLength: 4)

                if hasDetail {
                    Button {
                        if isExpanded {
                            expandedEntryIds.remove(entry.id)
                        } else {
                            expandedEntryIds.insert(entry.id)
                        }
                    } label: {
                        Image(systemName: isExpanded ? "chevron.up" : "chevron.down")
                            .font(.caption2)
                            .foregroundStyle(DesignTokens.Brand.inkSecondary)
                            .padding(4)
                    }
                    .buttonStyle(.plain)
                }
            }

            if isExpanded, let detail = entry.detail {
                Text(detail)
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(DesignTokens.Brand.inkSecondary)
                    .padding(8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(
                        (isDark ? HolmRGB(hex: "#111715") : HolmRGB(hex: "#F6F7F2")).color,
                        in: RoundedRectangle(cornerRadius: 6)
                    )
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
    }

    private func levelFilterPill(
        _ level: LogLevelKind?,
        label: String,
        count: Int,
        tint: Color,
        isDark: Bool
    ) -> some View {
        let selected = selectedLevel == level
        return Button {
            selectedLevel = level
        } label: {
            HStack(spacing: 4) {
                Text(label)
                Text("\(count)")
                    .monospacedDigit()
                    .opacity(0.85)
            }
            .font(.caption2.weight(selected ? .semibold : .medium))
            .foregroundStyle(selected ? (isDark ? HolmRGB(hex: "#0B1A16").color : Color.white) : DesignTokens.Brand.inkSecondary)
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(
                selected ? tint : (isDark ? HolmRGB(hex: "#19221F").color : Color.white),
                in: Capsule()
            )
            .overlay(
                Capsule().strokeBorder(selected ? tint : DesignTokens.Brand.hairlineBorder, lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
    }

    private func levelBadgeInfo(_ level: LogLevelKind, isDark: Bool) -> (label: String, fg: Color, bg: Color) {
        switch level {
        case .success:
            return (
                "OK",
                isDark ? HolmRGB(hex: "#6EE7B7").color : HolmRGB(hex: "#0F6B4E").color,
                isDark ? HolmRGB(hex: "#113327").color : HolmRGB(hex: "#E1F4EC").color
            )
        case .info:
            return (
                "INFO",
                isDark ? HolmRGB(hex: "#7AD9BE").color : DesignTokens.Brand.pineAccent,
                DesignTokens.Brand.pineMist
            )
        case .warn:
            return (
                "WARN",
                isDark ? HolmRGB(hex: "#FCD34D").color : HolmRGB(hex: "#9A5B06").color,
                isDark ? HolmRGB(hex: "#362811").color : HolmRGB(hex: "#FEF3DC").color
            )
        case .error:
            return (
                "ERR",
                isDark ? HolmRGB(hex: "#FCA5A5").color : HolmRGB(hex: "#B42318").color,
                isDark ? HolmRGB(hex: "#38181A").color : HolmRGB(hex: "#FDECEC").color
            )
        case .debug:
            return (
                "DBG",
                DesignTokens.Brand.inkSecondary,
                isDark ? HolmRGB(hex: "#212A27").color : HolmRGB(hex: "#ECEFE9").color
            )
        }
    }
}

// MARK: - 3. HolmJsonTreeView

public struct HolmJsonTreeView: View {
    public let props: JsonTreeProps
    public let irNodeId: String?
    public let context: RenderContext?

    @State private var expandedIds: Set<UInt32>
    @State private var searchQuery: String = ""
    @State private var didCopy: Bool = false
    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(
        props: JsonTreeProps,
        irNodeId: String? = nil,
        context: RenderContext? = nil
    ) {
        self.props = props
        self.irNodeId = irNodeId
        self.context = context
        let initiallyExpanded = Set(
            props.nodes
                .filter { $0.childCount > 0 && $0.depth < props.initialExpandDepth }
                .map(\.id)
        )
        _expandedIds = State(initialValue: initiallyExpanded)
    }

    private var visibleNodes: [JsonTreeNode] {
        let trimmed = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if !trimmed.isEmpty {
            return props.nodes.filter { node in
                (node.key?.lowercased().contains(trimmed) ?? false)
                    || node.valueText.lowercased().contains(trimmed)
                    || node.path.lowercased().contains(trimmed)
            }
        }
        let parentMap: [UInt32: UInt32?] = Dictionary(uniqueKeysWithValues: props.nodes.map { ($0.id, $0.parentId) })
        return props.nodes.filter { node in
            var cur = node.parentId
            while let pid = cur {
                if !expandedIds.contains(pid) { return false }
                cur = parentMap[pid] ?? nil
            }
            return true
        }
    }

    private var expandableIds: [UInt32] {
        props.nodes.filter { $0.childCount > 0 }.map(\.id)
    }

    public var body: some View {
        let isDark = colorScheme == .dark
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: isDark)
        let cardRadius = max(8, theme.radiusMD)
        let cardBg = isDark ? HolmRGB(hex: "#151C19").color : DesignTokens.Brand.cardSurface
        let headerBg = isDark ? HolmRGB(hex: "#1B2420").color : HolmRGB(hex: "#F1F5F0").color
        let borderCol = isDark ? HolmRGB(hex: "#293430").color : DesignTokens.Brand.hairlineBorder

        VStack(alignment: .leading, spacing: 0) {
            // Header
            HStack(spacing: 8) {
                Image(systemName: "curlybraces")
                    .font(.caption.weight(.semibold))
                    .foregroundStyle(DesignTokens.Brand.pineAccent)

                Text(props.title?.isEmpty == false ? props.title! : HolmKitL10n.pick(en: "JSON Tree", zhHans: "结构化树"))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(DesignTokens.Brand.inkPrimary)
                    .lineLimit(1)

                if !props.rootSummary.isEmpty {
                    Text(props.rootSummary)
                        .font(.system(size: 10.5, weight: .semibold, design: .monospaced))
                        .foregroundStyle(DesignTokens.Brand.pineAccent)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(DesignTokens.Brand.pineMist, in: Capsule())
                }

                Spacer(minLength: 6)

                if !expandableIds.isEmpty {
                    let allOpen = expandableIds.allSatisfy { expandedIds.contains($0) }
                    Button {
                        if allOpen {
                            expandedIds.removeAll()
                        } else {
                            expandedIds = Set(expandableIds)
                        }
                    } label: {
                        Text(
                            allOpen
                                ? HolmKitL10n.pick(en: "Collapse", zhHans: "收起")
                                : HolmKitL10n.pick(en: "Expand All", zhHans: "展开")
                        )
                        .font(.caption2.weight(.medium))
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(DesignTokens.Brand.pineMist.opacity(0.65), in: RoundedRectangle(cornerRadius: 5))
                    }
                    .buttonStyle(.plain)
                }

                if !props.rawJson.isEmpty {
                    Button {
                        HolmDevClipboard.copy(props.rawJson)
                        didCopy = true
                        Task { @MainActor in
                            try? await Task.sleep(for: .seconds(1.4))
                            didCopy = false
                        }
                    } label: {
                        HStack(spacing: 3) {
                            Image(systemName: didCopy ? "checkmark" : "doc.on.doc")
                                .font(.caption2.weight(.semibold))
                            Text(didCopy ? HolmKitL10n.pick(en: "Copied", zhHans: "已复制") : HolmKitL10n.pick(en: "Copy JSON", zhHans: "复制 JSON"))
                                .font(.caption2.weight(.medium))
                        }
                        .foregroundStyle(didCopy ? DesignTokens.Brand.pineAccent : DesignTokens.Brand.inkSecondary)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(DesignTokens.Brand.pineMist.opacity(0.65), in: RoundedRectangle(cornerRadius: 5))
                    }
                    .buttonStyle(.plain)
                }

                if let irNodeId, let context {
                    HolmAiModuleInlineButton(irNodeId: irNodeId, context: context)
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .background(headerBg)

            if props.searchable && !props.nodes.isEmpty {
                Divider().overlay(borderCol.opacity(0.7))
                HStack(spacing: 6) {
                    Image(systemName: "magnifyingglass")
                        .font(.caption2)
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                    TextField(
                        HolmKitL10n.pick(en: "Filter keys or values…", zhHans: "筛选字段名或数值…"),
                        text: $searchQuery
                    )
                    .textFieldStyle(.plain)
                    .font(.system(.caption, design: .monospaced))
                    if !searchQuery.isEmpty {
                        Button {
                            searchQuery = ""
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .font(.caption2)
                                .foregroundStyle(DesignTokens.Brand.inkSecondary)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(headerBg.opacity(0.45))
            }

            Divider().overlay(borderCol)

            if let err = props.parseError, !err.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: "exclamationmark.triangle.fill")
                        .foregroundStyle(.orange)
                    Text(err)
                        .font(.system(.caption, design: .monospaced))
                        .foregroundStyle(DesignTokens.Brand.inkPrimary)
                }
                .padding(12)
            } else if visibleNodes.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: "curlybraces")
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                    Text(props.emptyMessage ?? HolmKitL10n.pick(en: "No structured JSON payload", zhHans: "暂无结构化数据"))
                        .font(.caption)
                        .foregroundStyle(DesignTokens.Brand.inkSecondary)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(14)
            } else {
                VStack(alignment: .leading, spacing: 2) {
                    ForEach(visibleNodes) { node in
                        jsonNodeRow(node, isDark: isDark)
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
            }
        }
        .background(cardBg, in: RoundedRectangle(cornerRadius: cardRadius))
        .clipShape(RoundedRectangle(cornerRadius: cardRadius))
        .overlay(
            RoundedRectangle(cornerRadius: cardRadius)
                .strokeBorder(borderCol, lineWidth: 1)
        )
    }

    private func jsonNodeRow(_ node: JsonTreeNode, isDark: Bool) -> some View {
        let isContainer = node.childCount > 0
        let isExpanded = expandedIds.contains(node.id)
        let indent = CGFloat(min(node.depth, 8)) * 14

        return HStack(alignment: .firstTextBaseline, spacing: 5) {
            if isContainer {
                Button {
                    if isExpanded {
                        expandedIds.remove(node.id)
                    } else {
                        expandedIds.insert(node.id)
                    }
                } label: {
                    Image(systemName: isExpanded ? "chevron.down" : "chevron.right")
                        .font(.system(size: 9.5, weight: .semibold))
                        .foregroundStyle(DesignTokens.Brand.pineAccent)
                        .frame(width: 14, height: 14)
                }
                .buttonStyle(.plain)
            } else {
                Spacer().frame(width: 14)
            }

            if let key = node.key {
                Text("\"\(key)\"")
                    .font(.system(size: 12, weight: .semibold, design: .monospaced))
                    .foregroundStyle(isDark ? HolmRGB(hex: "#9CD9C5").color : HolmRGB(hex: "#15584D").color)
                Text(":")
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundStyle(DesignTokens.Brand.inkSecondary)
            } else if node.depth == 0 {
                Text("$")
                    .font(.system(size: 12, weight: .semibold, design: .monospaced))
                    .foregroundStyle(DesignTokens.Brand.inkSecondary)
            }

            Text(node.valueText)
                .font(.system(size: 12, design: .monospaced))
                .foregroundStyle(jsonValueColor(node.valueKind, isDark: isDark))
                .lineLimit(2)

            Spacer(minLength: 4)
        }
        .padding(.leading, indent)
        .padding(.vertical, 2)
        .contentShape(Rectangle())
        .onTapGesture {
            guard isContainer else { return }
            if isExpanded {
                expandedIds.remove(node.id)
            } else {
                expandedIds.insert(node.id)
            }
        }
        .contextMenu {
            Button {
                HolmDevClipboard.copy(node.path)
            } label: {
                Label(HolmKitL10n.pick(en: "Copy Path", zhHans: "复制路径"), systemImage: "point.topleft.down.curvedto.point.bottomright.up")
            }
            Button {
                HolmDevClipboard.copy(node.valueText)
            } label: {
                Label(HolmKitL10n.pick(en: "Copy Value", zhHans: "复制数值"), systemImage: "doc.on.doc")
            }
        }
    }

    private func jsonValueColor(_ kind: JsonValueKind, isDark: Bool) -> Color {
        switch kind {
        case .string:
            return isDark ? HolmRGB(hex: "#F2C57C").color : HolmRGB(hex: "#9A4A10").color
        case .number:
            return isDark ? HolmRGB(hex: "#93C5FD").color : HolmRGB(hex: "#1D4E89").color
        case .bool:
            return isDark ? HolmRGB(hex: "#C4B5FD").color : HolmRGB(hex: "#5B3B8C").color
        case .null:
            return DesignTokens.Brand.inkSecondary
        case .object, .array:
            return DesignTokens.Brand.inkSecondary
        }
    }
}

// MARK: - Lightweight Swift Parsers for Floating MCP Decision Panel Sections

public enum DevPrimitivePayloadParser {
    public static func parseCodeDiff(
        title: String?,
        filePath: String?,
        language: String?,
        diffText: String?,
        beforeText: String?,
        afterText: String?,
        maxLines: Int = 120
    ) -> CodeDiffProps {
        let lang = language?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? "plain"
        if let raw = diffText, !raw.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return parseUnifiedDiff(raw, title: title, filePath: filePath, language: lang, maxLines: maxLines)
        }
        let beforeLines = (beforeText ?? "").split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        let afterLines = (afterText ?? "").split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        var lines: [DiffLine] = []
        var additions: UInt32 = 0
        var deletions: UInt32 = 0
        var rawParts: [String] = []
        let count = max(beforeLines.count, afterLines.count)
        for idx in 0..<count {
            let b = idx < beforeLines.count ? beforeLines[idx] : nil
            let a = idx < afterLines.count ? afterLines[idx] : nil
            if b == a, let same = b {
                lines.append(DiffLine(kind: .context, oldLine: UInt32(idx + 1), newLine: UInt32(idx + 1), text: same))
                rawParts.append(" \(same)")
            } else {
                if let b {
                    deletions += 1
                    lines.append(DiffLine(kind: .removed, oldLine: UInt32(idx + 1), newLine: nil, text: b))
                    rawParts.append("-\(b)")
                }
                if let a {
                    additions += 1
                    lines.append(DiffLine(kind: .added, oldLine: nil, newLine: UInt32(idx + 1), text: a))
                    rawParts.append("+\(a)")
                }
            }
        }
        let truncated = lines.count > maxLines
        return CodeDiffProps(
            title: title,
            filePath: filePath,
            language: lang.isEmpty ? "plain" : lang,
            viewMode: "unified",
            lines: Array(lines.prefix(maxLines)),
            additions: additions,
            deletions: deletions,
            totalLines: UInt32(lines.count),
            truncated: truncated,
            rawDiff: rawParts.joined(separator: "\n")
        )
    }

    private static func parseUnifiedDiff(
        _ raw: String,
        title: String?,
        filePath: String?,
        language: String,
        maxLines: Int
    ) -> CodeDiffProps {
        var lines: [DiffLine] = []
        var oldNum: UInt32 = 1
        var newNum: UInt32 = 1
        var additions: UInt32 = 0
        var deletions: UInt32 = 0
        var totalLines: UInt32 = 0

        for rawLine in raw.split(separator: "\n", omittingEmptySubsequences: false) {
            let s = String(rawLine)
            totalLines += 1
            let item: DiffLine
            if s.hasPrefix("--- ") || s.hasPrefix("+++ ") {
                item = DiffLine(kind: .fileHeader, oldLine: nil, newLine: nil, text: s)
            } else if s.hasPrefix("@@") {
                if let (o, n) = parseHunkStarts(s) {
                    oldNum = o
                    newNum = n
                }
                item = DiffLine(kind: .hunkHeader, oldLine: nil, newLine: nil, text: s)
            } else if s.hasPrefix("+") {
                additions += 1
                item = DiffLine(kind: .added, oldLine: nil, newLine: newNum, text: String(s.dropFirst()))
                newNum += 1
            } else if s.hasPrefix("-") {
                deletions += 1
                item = DiffLine(kind: .removed, oldLine: oldNum, newLine: nil, text: String(s.dropFirst()))
                oldNum += 1
            } else {
                let text = s.hasPrefix(" ") ? String(s.dropFirst()) : s
                item = DiffLine(kind: .context, oldLine: oldNum, newLine: newNum, text: text)
                oldNum += 1
                newNum += 1
            }
            if lines.count < maxLines {
                lines.append(item)
            }
        }
        return CodeDiffProps(
            title: title,
            filePath: filePath,
            language: language.isEmpty ? "plain" : language,
            viewMode: "unified",
            lines: lines,
            additions: additions,
            deletions: deletions,
            totalLines: totalLines,
            truncated: Int(totalLines) > lines.count,
            rawDiff: raw
        )
    }

    private static func parseHunkStarts(_ header: String) -> (UInt32, UInt32)? {
        let parts = header.split(separator: " ")
        var oldStart: UInt32?
        var newStart: UInt32?
        for part in parts {
            if part.hasPrefix("-") {
                let numStr = part.dropFirst().split(separator: ",").first ?? ""
                oldStart = UInt32(numStr)
            } else if part.hasPrefix("+") {
                let numStr = part.dropFirst().split(separator: ",").first ?? ""
                newStart = UInt32(numStr)
            }
        }
        if let o = oldStart, let n = newStart { return (o, n) }
        return nil
    }

    public static func parseLogStream(
        title: String?,
        entries: [McpPanelLogEntry],
        rawLog: String?,
        defaultCollapsed: Bool = false
    ) -> LogStreamProps {
        var resolved: [LogStreamEntry] = []
        if !entries.isEmpty {
            for (idx, item) in entries.enumerated() {
                resolved.append(
                    LogStreamEntry(
                        id: "log_\(idx)",
                        timestamp: item.timestamp,
                        level: mapLogLevel(item.level),
                        group: item.group,
                        message: item.message,
                        detail: item.detail
                    )
                )
            }
        } else if let raw = rawLog {
            var activeGroup: String?
            for (idx, rawLine) in raw.split(separator: "\n", omittingEmptySubsequences: false).enumerated() {
                let line = String(rawLine).trimmingCharacters(in: .whitespaces)
                if line.isEmpty { continue }
                if line.hasPrefix("::group::") {
                    activeGroup = String(line.dropFirst("::group::".count)).trimmingCharacters(in: .whitespaces)
                    continue
                }
                if line == "::endgroup::" {
                    activeGroup = nil
                    continue
                }
                var rest = line
                var ts: String?
                let parts = rest.split(separator: " ", maxSplits: 1)
                if parts.count == 2, parts[0].contains(":"), parts[0].first?.isNumber == true {
                    ts = String(parts[0])
                    rest = String(parts[1]).trimmingCharacters(in: .whitespaces)
                }
                var level: LogLevelKind = .info
                for (prefix, lvl) in [
                    ("[ERROR]", LogLevelKind.error),
                    ("[WARN]", LogLevelKind.warn),
                    ("[OK]", LogLevelKind.success),
                    ("[PASS]", LogLevelKind.success),
                    ("[INFO]", LogLevelKind.info),
                    ("[DEBUG]", LogLevelKind.debug),
                ] {
                    if rest.uppercased().hasPrefix(prefix) {
                        level = lvl
                        rest = String(rest.dropFirst(prefix.count)).trimmingCharacters(in: .whitespaces)
                        break
                    }
                }
                resolved.append(
                    LogStreamEntry(
                        id: "raw_\(idx)",
                        timestamp: ts,
                        level: level,
                        group: activeGroup,
                        message: rest
                    )
                )
            }
        }
        var infoCount: UInt32 = 0
        var warnCount: UInt32 = 0
        var errorCount: UInt32 = 0
        var successCount: UInt32 = 0
        for e in resolved {
            switch e.level {
            case .info, .debug: infoCount += 1
            case .warn: warnCount += 1
            case .error: errorCount += 1
            case .success: successCount += 1
            }
        }
        return LogStreamProps(
            title: title,
            entries: resolved,
            defaultCollapsed: defaultCollapsed,
            showLevelFilter: true,
            infoCount: infoCount,
            warnCount: warnCount,
            errorCount: errorCount,
            successCount: successCount,
            truncated: false,
            rawLog: rawLog ?? resolved.map(\.message).joined(separator: "\n")
        )
    }

    private static func mapLogLevel(_ raw: String?) -> LogLevelKind {
        switch raw?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
        case "error", "err", "fatal", "fail": return .error
        case "warn", "warning": return .warn
        case "ok", "pass", "passed", "success": return .success
        case "debug", "trace": return .debug
        default: return .info
        }
    }

    public static func parseJsonTree(
        title: String?,
        jsonText: String,
        initialExpandDepth: UInt32 = 2
    ) -> JsonTreeProps {
        guard let data = jsonText.data(using: .utf8),
              let parsed = try? JSONSerialization.jsonObject(with: data, options: [.fragmentsAllowed]) else {
            return JsonTreeProps(
                title: title,
                nodes: [],
                initialExpandDepth: initialExpandDepth,
                searchable: true,
                rootSummary: "",
                rawJson: jsonText,
                parseError: HolmKitL10n.pick(en: "Invalid JSON payload", zhHans: "JSON 解析失败")
            )
        }
        var nodes: [JsonTreeNode] = []
        func visit(_ val: Any, parentId: UInt32?, depth: UInt32, path: String, key: String?) {
            guard nodes.count < 200, depth <= 10 else { return }
            let id = UInt32(nodes.count)
            if let dict = val as? [String: Any] {
                nodes.append(JsonTreeNode(id: id, parentId: parentId, depth: depth, path: path, key: key, valueKind: .object, valueText: "{\(dict.count)}", childCount: UInt32(dict.count)))
                for k in dict.keys.sorted() {
                    if let child = dict[k] {
                        visit(child, parentId: id, depth: depth + 1, path: "\(path).\(k)", key: k)
                    }
                }
            } else if let arr = val as? [Any] {
                nodes.append(JsonTreeNode(id: id, parentId: parentId, depth: depth, path: path, key: key, valueKind: .array, valueText: "[\(arr.count)]", childCount: UInt32(arr.count)))
                for (idx, child) in arr.enumerated() {
                    visit(child, parentId: id, depth: depth + 1, path: "\(path)[\(idx)]", key: "[\(idx)]")
                }
            } else if let s = val as? String {
                nodes.append(JsonTreeNode(id: id, parentId: parentId, depth: depth, path: path, key: key, valueKind: .string, valueText: "\"\(s)\"", childCount: 0))
            } else if let num = val as? NSNumber {
                if CFGetTypeID(num) == CFBooleanGetTypeID() {
                    nodes.append(JsonTreeNode(id: id, parentId: parentId, depth: depth, path: path, key: key, valueKind: .bool, valueText: num.boolValue ? "true" : "false", childCount: 0))
                } else {
                    nodes.append(JsonTreeNode(id: id, parentId: parentId, depth: depth, path: path, key: key, valueKind: .number, valueText: num.stringValue, childCount: 0))
                }
            } else {
                nodes.append(JsonTreeNode(id: id, parentId: parentId, depth: depth, path: path, key: key, valueKind: .null, valueText: "null", childCount: 0))
            }
        }
        visit(parsed, parentId: nil, depth: 0, path: "$", key: nil)
        let summary = nodes.first?.valueText ?? ""
        return JsonTreeProps(
            title: title,
            nodes: nodes,
            initialExpandDepth: initialExpandDepth,
            searchable: true,
            rootSummary: summary,
            rawJson: jsonText
        )
    }
}
