import Foundation
import HolmCoreFFI
import SwiftUI

// MARK: - FFI-aligned Immutable Models

/// Flat item model for `HolmCoverShelfView`, mirroring `FfiCoverItem`.
public struct CoverItemModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let recordId: String
    public let title: String
    public let subtitle: String?
    public let coverAttachmentId: String?
    public let coverSeed: String
    public let badge: String?
    public let progress: Double?
    public let onTap: ActionInvocation?

    public var id: String { recordId }

    public init(
        recordId: String,
        title: String,
        subtitle: String? = nil,
        coverAttachmentId: String? = nil,
        coverSeed: String? = nil,
        badge: String? = nil,
        progress: Double? = nil,
        onTap: ActionInvocation? = nil
    ) {
        self.recordId = recordId
        self.title = title
        self.subtitle = subtitle
        self.coverAttachmentId = coverAttachmentId.flatMap { SpaceShowcaseMath.isValidAttachmentId($0) ? $0 : nil }
        self.coverSeed = coverSeed ?? "\(title):\(subtitle ?? "")"
        self.badge = badge
        self.progress = progress.flatMap { $0.isFinite ? min(max($0, 0.0), 1.0) : nil }
        self.onTap = onTap
    }

    public init(ffi: FfiCoverItem) {
        self.init(
            recordId: ffi.recordId,
            title: ffi.title,
            subtitle: ffi.subtitle,
            coverAttachmentId: ffi.coverAttachmentId,
            coverSeed: ffi.coverSeed,
            badge: ffi.badge,
            progress: ffi.progress,
            onTap: ffi.onTap.map(LiveHolmEngineClient.mapActionBinding)
        )
    }
}

/// Flat column header metadata for `HolmKanbanBoardView`, mirroring `FfiKanbanColumnMeta`.
public struct KanbanColumnModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let key: String
    public let label: String
    public let count: Int

    public var id: String { key }

    public init(key: String, label: String, count: Int) {
        self.key = key
        self.label = label
        self.count = max(0, count)
    }

    public init(ffi: FfiKanbanColumnMeta) {
        self.init(key: ffi.key, label: ffi.label, count: Int(ffi.count))
    }
}

/// Flat card item for `HolmKanbanBoardView`, mirroring `FfiKanbanItem`.
public struct KanbanItemModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let columnKey: String
    public let recordId: String
    public let title: String
    public let subtitle: String?
    public let trailing: String?
    public let onTap: ActionInvocation?

    public var id: String { recordId }

    public init(
        columnKey: String,
        recordId: String,
        title: String,
        subtitle: String? = nil,
        trailing: String? = nil,
        onTap: ActionInvocation? = nil
    ) {
        self.columnKey = columnKey
        self.recordId = recordId
        self.title = title
        self.subtitle = subtitle
        self.trailing = trailing
        self.onTap = onTap
    }

    public init(ffi: FfiKanbanItem) {
        self.init(
            columnKey: ffi.columnKey,
            recordId: ffi.recordId,
            title: ffi.title,
            subtitle: ffi.subtitle,
            trailing: ffi.trailing,
            onTap: ffi.onTap.map(LiveHolmEngineClient.mapActionBinding)
        )
    }
}

/// Normalized 2D scatter point for `HolmQuadrantBoardView`, mirroring `FfiQuadrantPoint`.
public struct QuadrantPointModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let recordId: String
    public let label: String
    public let xNorm: Double
    public let yNorm: Double
    public let rawX: Double
    public let rawY: Double
    public let onTap: ActionInvocation?

    public var id: String { recordId }

    public init(
        recordId: String,
        label: String,
        xNorm: Double,
        yNorm: Double,
        rawX: Double,
        rawY: Double,
        onTap: ActionInvocation? = nil
    ) {
        self.recordId = recordId
        self.label = label
        self.xNorm = SpaceShowcaseMath.clampUnit(xNorm)
        self.yNorm = SpaceShowcaseMath.clampUnit(yNorm)
        self.rawX = rawX.isFinite ? rawX : 0.0
        self.rawY = rawY.isFinite ? rawY : 0.0
        self.onTap = onTap
    }

    public init(ffi: FfiQuadrantPoint) {
        self.init(
            recordId: ffi.recordId,
            label: ffi.label,
            xNorm: ffi.xNorm,
            yNorm: ffi.yNorm,
            rawX: ffi.rawX,
            rawY: ffi.rawY,
            onTap: ffi.onTap.map(LiveHolmEngineClient.mapActionBinding)
        )
    }
}

// MARK: - Pure Math & Deterministic Cover Recipes (Unit-Tested)

/// Deterministic cover appearance recipe generated from a record's seed string.
public struct CoverVisualRecipe: Sendable, Equatable {
    public let primaryHex: String
    public let secondaryHex: String
    public let foregroundHex: String
    public let subtitleHex: String
    public let accentBarHex: String
    public let isVinylStyle: Bool
    public let monogram: String
}

/// Pure helpers shared by SwiftUI renderers and unit tests.
public enum SpaceShowcaseMath {
    /// FNV-1a 64-bit hash matching `crates/holm-runtime/src/primitives_space.rs`.
    public static func fnv1aHash(_ input: String) -> UInt64 {
        let offset: UInt64 = 0xcbf2_9ce4_8422_2325
        let prime: UInt64 = 0x0100_0000_01b3
        var hash = offset
        for byte in input.utf8 {
            hash ^= UInt64(byte)
            hash = hash &* prime
        }
        return hash
    }

    /// Strict validator matching the v0.4.0 contract: pure 64-char lowercase hex SHA-256 only.
    public static func isValidAttachmentId(_ raw: String) -> Bool {
        guard raw.count == 64 else { return false }
        return raw.utf8.allSatisfy { byte in
            (byte >= 48 && byte <= 57) || (byte >= 97 && byte <= 102)
        }
    }

    /// Clamps grid column count to `2...5`.
    public static func clampShelfColumns(_ columns: Int) -> Int {
        min(max(columns, 2), 5)
    }

    /// Clamps a coordinate to `[0.0, 1.0]`, collapsing `NaN`/`±Inf` safely to `0.5`.
    public static func clampUnit(_ value: Double) -> Double {
        guard value.isFinite else { return 0.5 }
        return min(max(value, 0.0), 1.0)
    }

    /// Builds a deterministic cover recipe for any title/subtitle/seed and active theme.
    public static func coverRecipe(
        title: String,
        seed: String,
        theme: HolmResolvedTheme
    ) -> CoverVisualRecipe {
        let hash = fnv1aHash(seed)
        let lowerSeed = seed.lowercased()
        let isVinyl = ((hash >> 8) & 3) == 0
            || lowerSeed.contains("vinyl")
            || title.contains("黑胶")
            || title.contains("专辑")
        let firstChar = title.trimmingCharacters(in: .whitespacesAndNewlines)
            .first
            .map { String($0).uppercased() } ?? "H"

        if theme.isMonochrome {
            return CoverVisualRecipe(
                primaryHex: theme.cardHex,
                secondaryHex: theme.subtleHex,
                foregroundHex: theme.textPrimaryHex,
                subtitleHex: theme.textSecondaryHex,
                accentBarHex: theme.textPrimaryHex,
                isVinylStyle: isVinyl,
                monogram: firstChar
            )
        }

        let palettes: [(String, String, String, String, String)] = [
            ("#1F2D3D", "#34495E", "#F7F4EE", "#D0DBE5", "#E29578"),
            ("#3D2525", "#603535", "#FBF5EE", "#E2CCC4", "#E9C46A"),
            ("#22362D", "#335244", "#F3F7F2", "#C5D9CC", "#D4A373"),
            ("#2B2640", "#413A61", "#F4F2FA", "#D3CDE6", "#8ECAE6"),
            ("#3C3024", "#5C4A38", "#FAF4EB", "#DFD2C0", "#E07A5F"),
            ("#19323C", "#295161", "#F2F8FA", "#C4DBE3", "#F2CC8F"),
            ("#3A2736", "#583C52", "#FAF2F7", "#DFCDD9", "#A3C9A8"),
            ("#2F3328", "#474F3B", "#F6F7F1", "#D3D8C7", "#D99B66"),
        ]
        let chosen = palettes[Int(hash % UInt64(palettes.count))]
        return CoverVisualRecipe(
            primaryHex: chosen.0,
            secondaryHex: chosen.1,
            foregroundHex: chosen.2,
            subtitleHex: chosen.3,
            accentBarHex: chosen.4,
            isVinylStyle: isVinyl,
            monogram: firstChar
        )
    }

    /// Groups flat Kanban items by `columnKey` preserving declared column order and catching
    /// any unexpected keys without dropping records.
    public static func groupKanbanItems(
        columns: [KanbanColumnModel],
        items: [KanbanItemModel]
    ) -> [(column: KanbanColumnModel, items: [KanbanItemModel])] {
        var bucket: [String: [KanbanItemModel]] = [:]
        var extraOrder: [String] = []
        let declaredKeys = Set(columns.map(\.key))
        for item in items {
            bucket[item.columnKey, default: []].append(item)
            if !declaredKeys.contains(item.columnKey) && !extraOrder.contains(item.columnKey) {
                extraOrder.append(item.columnKey)
            }
        }
        var result: [(KanbanColumnModel, [KanbanItemModel])] = columns.map { col in
            let list = bucket[col.key] ?? []
            let syncedCol = KanbanColumnModel(key: col.key, label: col.label, count: max(col.count, list.count))
            return (syncedCol, list)
        }
        for key in extraOrder {
            let list = bucket[key] ?? []
            result.append((KanbanColumnModel(key: key, label: key, count: list.count), list))
        }
        return result
    }

    /// Builds an `ActionInvocation` moving `recordId` to `targetGroup`.
    /// When `groupField` is provided (e.g. `"status"`), it explicitly overwrites any empty or
    /// placeholder `args[groupField]` so update actions never fail enum validation.
    public static func makeKanbanMoveInvocation(
        base: ActionInvocation,
        recordId: String,
        targetGroup: String,
        groupField: String? = nil
    ) -> ActionInvocation {
        var merged = base.args
        merged["record_id"] = .text(recordId)
        merged["target_group"] = .text(targetGroup)
        merged["to_group"] = .text(targetGroup)
        if let field = groupField?.trimmingCharacters(in: .whitespacesAndNewlines), !field.isEmpty {
            merged[field] = .text(targetGroup)
        }
        return ActionInvocation(actionId: base.actionId, args: merged, confirm: base.confirm)
    }

    /// Projects a normalized `[0, 1]` point into view coordinates inside `size` with safe padding.
    public static func projectQuadrantPoint(
        xNorm: Double,
        yNorm: Double,
        in size: CGSize,
        padding: CGFloat = 22
    ) -> CGPoint {
        let safeW = max(size.width - padding * 2, 1)
        let safeH = max(size.height - padding * 2, 1)
        let xn = clampUnit(xNorm)
        let yn = clampUnit(yNorm)
        return CGPoint(
            x: padding + CGFloat(xn) * safeW,
            y: padding + CGFloat(1.0 - yn) * safeH
        )
    }

    /// Returns 4 quadrant labels ordered `[Q1 TopRight, Q2 TopLeft, Q3 BottomLeft, Q4 BottomRight]`.
    public static func resolvedQuadrantLabels(_ custom: [String], isEnglish: Bool) -> [String] {
        if custom.count == 4 && custom.allSatisfy({ !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }) {
            return custom
        }
        return isEnglish
            ? ["Q1 High+", "Q2 High-", "Q3 Low-", "Q4 Low+"]
            : ["高能·愉悦", "高能·紧绷", "低能·平静", "低能·低落"]
    }
}

// MARK: - Deterministic Generated Cover Art

/// High-craft typographic book or vinyl cover rendered when no local attachment image exists.
public struct HolmGeneratedCoverView: View {
    public let title: String
    public let subtitle: String?
    public let seed: String
    public let theme: HolmResolvedTheme

    public init(title: String, subtitle: String?, seed: String, theme: HolmResolvedTheme) {
        self.title = title
        self.subtitle = subtitle
        self.seed = seed
        self.theme = theme
    }

    public var body: some View {
        let recipe = SpaceShowcaseMath.coverRecipe(title: title, seed: seed, theme: theme)
        let primary = HolmRGB(hex: recipe.primaryHex).color
        let secondary = HolmRGB(hex: recipe.secondaryHex).color
        let fg = HolmRGB(hex: recipe.foregroundHex).color
        let subFg = HolmRGB(hex: recipe.subtitleHex).color
        let bar = HolmRGB(hex: recipe.accentBarHex).color

        ZStack(alignment: .bottomLeading) {
            LinearGradient(
                colors: [primary, secondary],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )

            if recipe.isVinylStyle {
                // Vinyl record silhouette peeking out inside the sleeve
                GeometryReader { geo in
                    let diameter = min(geo.size.width, geo.size.height) * 0.72
                    ZStack {
                        Circle()
                            .fill(Color.black.opacity(theme.isMonochrome ? 0.12 : 0.36))
                            .frame(width: diameter, height: diameter)
                            .overlay(Circle().strokeBorder(subFg.opacity(0.28), lineWidth: 1))
                        Circle()
                            .strokeBorder(subFg.opacity(0.18), lineWidth: 1)
                            .frame(width: diameter * 0.76, height: diameter * 0.76)
                        Circle()
                            .strokeBorder(subFg.opacity(0.18), lineWidth: 1)
                            .frame(width: diameter * 0.52, height: diameter * 0.52)
                        Circle()
                            .fill(bar.opacity(0.92))
                            .frame(width: diameter * 0.28, height: diameter * 0.28)
                        Circle()
                            .fill(primary)
                            .frame(width: diameter * 0.06, height: diameter * 0.06)
                    }
                    .position(x: geo.size.width * 0.66, y: geo.size.height * 0.42)
                }
            } else {
                // Subtle embossed editorial book frame + oversized watermark monogram
                RoundedRectangle(cornerRadius: 3)
                    .strokeBorder(fg.opacity(0.20), lineWidth: 1)
                    .padding(10)

                HStack {
                    Spacer()
                    VStack {
                        Text(recipe.monogram)
                            .font(.system(size: 52, weight: .bold, design: theme.headingFontDesign))
                            .foregroundStyle(fg.opacity(0.12))
                            .padding(.top, 14)
                            .padding(.trailing, 14)
                        Spacer()
                    }
                }
            }

            // Left book spine sheen
            HStack(spacing: 0) {
                LinearGradient(
                    colors: [
                        Color.white.opacity(theme.isMonochrome ? 0.0 : 0.22),
                        Color.white.opacity(0.03),
                        Color.black.opacity(theme.isMonochrome ? 0.12 : 0.24),
                    ],
                    startPoint: .leading,
                    endPoint: .trailing
                )
                .frame(width: 10)
                Rectangle()
                    .fill(Color.black.opacity(0.20))
                    .frame(width: 1)
                Spacer()
            }

            VStack(alignment: .leading, spacing: 4) {
                Capsule()
                    .fill(bar)
                    .frame(width: 24, height: 3)
                Text(title)
                    .font(.system(.subheadline, design: theme.headingFontDesign, weight: .bold))
                    .foregroundStyle(fg)
                    .lineLimit(2)
                    .minimumScaleFactor(0.85)
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.system(.caption2, design: theme.bodyFontDesign))
                        .foregroundStyle(subFg)
                        .lineLimit(1)
                }
            }
            .padding(.leading, 18)
            .padding(.trailing, 10)
            .padding(.bottom, 12)
        }
        .accessibilityHidden(true)
    }
}

// MARK: - 1. CoverShelf

/// Tactile book / vinyl / film cover shelf grid with local image support and deterministic
/// typographic fallback covers linked to all 12 `HolmThemeStyle` presets.
public struct HolmCoverShelfView: View {
    public let columns: Int
    public let tone: SemanticTone
    public let items: [CoverItemModel]
    public let context: RenderContext?
    /// Item 101: optional module title sourced from `CoverShelfProps.title`.
    public let title: String?
    /// Item 101: exact IR node id for the module-header AI entry.
    public let irNodeId: String?
    public let coverImageProvider: (@Sendable (String) -> Image?)?
    public let onSelectItem: (@MainActor (CoverItemModel) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme

    public init(
        columns: Int = 3,
        tone: SemanticTone = .accent,
        items: [CoverItemModel],
        context: RenderContext? = nil,
        title: String? = nil,
        irNodeId: String? = nil,
        coverImageProvider: (@Sendable (String) -> Image?)? = nil,
        onSelectItem: (@MainActor (CoverItemModel) -> Void)? = nil
    ) {
        self.columns = SpaceShowcaseMath.clampShelfColumns(columns)
        self.tone = tone
        self.items = items
        self.context = context
        self.title = title
        self.irNodeId = irNodeId
        self.coverImageProvider = coverImageProvider
        self.onSelectItem = onSelectItem
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let isEnglish = HolmKitL10n.isEnglish()
        let headerTitle = title?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            // Item 101: compact module header above the grid/empty card; never wraps covers.
            if !headerTitle.isEmpty
                || HolmAiModuleHeaderGate.showsInlineButton(context)
                || HolmAiModuleHeaderGate.showsHoverCapsule(context) {
                HolmAiModuleHeaderBar(
                    title: headerTitle.isEmpty ? nil : headerTitle,
                    irNodeId: irNodeId,
                    context: context
                )
            }

            if items.isEmpty {
                VStack(spacing: DesignTokens.Spacing.sm) {
                    Image(systemName: "books.vertical")
                        .font(.title2)
                        .foregroundStyle(theme.textTertiaryColor)
                    Text(isEnglish ? "No covers yet" : "书架还没有封面")
                        .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .medium))
                        .foregroundStyle(theme.textSecondaryColor)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 28)
                .holmThemedCard(theme: theme, radius: theme.radiusMD)
            } else {
                #if os(iOS)
                let colCount = min(SpaceShowcaseMath.clampShelfColumns(columns), 3)
                #else
                let colCount = SpaceShowcaseMath.clampShelfColumns(columns)
                #endif
                let gridColumns = Array(repeating: GridItem(.flexible(), spacing: DesignTokens.Spacing.md), count: colCount)

                LazyVGrid(columns: gridColumns, spacing: DesignTokens.Spacing.md) {
                    ForEach(items) { item in
                        coverCard(item: item, theme: theme)
                    }
                }
            }
        }
    }

    @ViewBuilder
    private func coverCard(item: CoverItemModel, theme: HolmResolvedTheme) -> some View {
        let shape = RoundedRectangle(cornerRadius: theme.radiusMD)
        let resolvedImage: Image? = item.coverAttachmentId.flatMap { coverImageProvider?($0) }

        Button {
            guard !(context?.blocksBusinessInteraction ?? false) else { return }
            if let onSelectItem {
                onSelectItem(item)
            } else if let tap = item.onTap, let context {
                Task { await context.triggerAction(tap) }
            }
        } label: {
            VStack(alignment: .leading, spacing: 6) {
                ZStack(alignment: .topTrailing) {
                    Color.clear
                        .frame(maxWidth: .infinity)
                        .aspectRatio(3.0 / 4.0, contentMode: .fit)
                        .overlay {
                            if let resolvedImage {
                                resolvedImage
                                    .resizable()
                                    .scaledToFill()
                            } else {
                                HolmGeneratedCoverView(
                                    title: item.title,
                                    subtitle: item.subtitle,
                                    seed: item.coverSeed,
                                    theme: theme
                                )
                            }
                        }
                        .clipped()
                        .clipShape(shape)

                    if let badge = item.badge, !badge.isEmpty {
                        Text(badge)
                            .font(.system(.caption2, design: theme.bodyFontDesign, weight: .semibold).monospacedDigit())
                            .foregroundStyle(theme.textPrimaryColor)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 3)
                            .background(theme.cardColor.opacity(0.92), in: Capsule())
                            .overlay(Capsule().strokeBorder(theme.borderColor, lineWidth: 0.8))
                            .padding(7)
                    }

                    if let progress = item.progress {
                        VStack {
                            Spacer()
                            GeometryReader { geo in
                                ZStack(alignment: .leading) {
                                    Rectangle()
                                        .fill(Color.black.opacity(0.24))
                                    Rectangle()
                                        .fill(theme.accentColor)
                                        .frame(width: geo.size.width * CGFloat(SpaceShowcaseMath.clampUnit(progress)))
                                }
                            }
                            .frame(height: 4)
                        }
                        .clipShape(shape)
                    }
                }
                .overlay(shape.strokeBorder(theme.borderColor, lineWidth: theme.borderWidth))
                .background {
                    if theme.hardShadowOffset > 0 {
                        shape
                            .fill(theme.borderColor)
                            .offset(x: theme.hardShadowOffset, y: theme.hardShadowOffset)
                    }
                }
                .shadow(
                    color: theme.hardShadowOffset > 0
                        ? .clear
                        : (theme.glowShadowRadius > 0 ? theme.accentColor.opacity(0.20) : Color.black.opacity(theme.isDark ? 0.28 : 0.08)),
                    radius: theme.glowShadowRadius > 0 ? theme.glowShadowRadius : 6,
                    x: 0,
                    y: 3
                )

                Text(item.title)
                    .font(.system(.callout, design: theme.headingFontDesign, weight: .semibold))
                    .foregroundStyle(theme.textPrimaryColor)
                    .lineLimit(1)

                if let subtitle = item.subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.system(.caption, design: theme.bodyFontDesign))
                        .foregroundStyle(theme.textSecondaryColor)
                        .lineLimit(1)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .clipped()
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .frame(maxWidth: .infinity)
        .clipped()
        .accessibilityElement(children: .combine)
        .accessibilityHint(HolmKitL10n.isEnglish() ? "Open details" : "点击查看或编辑详情")
    }
}

// MARK: - 2. KanbanBoard

/// Grouped swimlane Kanban board supporting one-tap status transitions and native macOS/iOS
/// drag-and-drop that dispatches `onMove(record_id, target_group)` to persist immediately.
public struct HolmKanbanBoardView: View {
    public let columns: [KanbanColumnModel]
    public let items: [KanbanItemModel]
    public let tone: SemanticTone
    public let onMove: ActionInvocation
    public let groupField: String?
    public let context: RenderContext?
    /// Item 101: exact IR node id for the compact board-header AI entry.
    public let irNodeId: String?
    public let onMoveItem: (@MainActor (_ recordId: String, _ targetGroup: String) -> Void)?
    public let onSelectItem: (@MainActor (KanbanItemModel) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @State private var targetedColumnKey: String?

    public init(
        columns: [KanbanColumnModel],
        items: [KanbanItemModel],
        tone: SemanticTone = .accent,
        onMove: ActionInvocation,
        groupField: String? = nil,
        context: RenderContext? = nil,
        irNodeId: String? = nil,
        onMoveItem: (@MainActor (_ recordId: String, _ targetGroup: String) -> Void)? = nil,
        onSelectItem: (@MainActor (KanbanItemModel) -> Void)? = nil
    ) {
        self.columns = columns
        self.items = items
        self.tone = tone
        self.onMove = onMove
        self.groupField = groupField
        self.context = context
        self.irNodeId = irNodeId
        self.onMoveItem = onMoveItem
        self.onSelectItem = onSelectItem
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let grouped = SpaceShowcaseMath.groupKanbanItems(columns: columns, items: items)
        let isEnglish = HolmKitL10n.isEnglish()

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            // Item 101: entry-only header row above the horizontal lane scroller. The
            // ScrollView/lanes are never wrapped by the AI modifier (A7).
            if HolmAiModuleHeaderGate.showsInlineButton(context)
                || HolmAiModuleHeaderGate.showsHoverCapsule(context) {
                HolmAiModuleHeaderBar(title: nil, irNodeId: irNodeId, context: context)
            }

            if grouped.isEmpty {
                VStack(spacing: DesignTokens.Spacing.sm) {
                    Image(systemName: "rectangle.split.3x1")
                        .font(.title2)
                        .foregroundStyle(theme.textTertiaryColor)
                    Text(isEnglish ? "No board columns yet" : "看板暂时为空")
                        .font(.system(.subheadline, design: theme.bodyFontDesign, weight: .medium))
                        .foregroundStyle(theme.textSecondaryColor)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 28)
                .holmThemedCard(theme: theme, radius: theme.radiusMD)
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(alignment: .top, spacing: DesignTokens.Spacing.md) {
                        ForEach(Array(grouped.enumerated()), id: \.element.column.key) { colIndex, entry in
                            laneView(
                                column: entry.column,
                                laneItems: entry.items,
                                columnIndex: colIndex,
                                allColumns: grouped.map(\.column),
                                theme: theme,
                                isEnglish: isEnglish
                            )
                        }
                    }
                    .padding(.vertical, 2)
                }
            }
        }
    }

    private func laneView(
        column: KanbanColumnModel,
        laneItems: [KanbanItemModel],
        columnIndex: Int,
        allColumns: [KanbanColumnModel],
        theme: HolmResolvedTheme,
        isEnglish: Bool
    ) -> some View {
        let isDropTarget = targetedColumnKey == column.key
        let laneShape = RoundedRectangle(cornerRadius: theme.radiusMD)

        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack {
                Text(column.label)
                    .font(.system(.subheadline, design: theme.headingFontDesign, weight: .semibold))
                    .foregroundStyle(theme.textPrimaryColor)
                    .lineLimit(1)
                Spacer()
                Text("\(laneItems.count)")
                    .font(.system(.caption2, design: theme.bodyFontDesign, weight: .bold).monospacedDigit())
                    .foregroundStyle(theme.accentColor)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 2)
                    .background(theme.accentColor.opacity(0.14), in: Capsule())
            }

            if laneItems.isEmpty {
                Text(isEnglish ? "Drop or move items here" : "拖拽或移入条目")
                    .font(.system(.caption, design: theme.bodyFontDesign))
                    .foregroundStyle(theme.textTertiaryColor)
                    .frame(maxWidth: .infinity, minHeight: 56)
                    .overlay(
                        RoundedRectangle(cornerRadius: theme.radiusSM)
                            .strokeBorder(theme.gridLineColor, style: StrokeStyle(lineWidth: 1, dash: [4, 3]))
                    )
            } else {
                ForEach(laneItems) { item in
                    kanbanCard(
                        item: item,
                        columnIndex: columnIndex,
                        allColumns: allColumns,
                        theme: theme,
                        isEnglish: isEnglish
                    )
                }
            }
        }
        .padding(DesignTokens.Spacing.md)
        .frame(width: 248, alignment: .topLeading)
        .background(theme.subtleColor.opacity(theme.usesGlassBackdrop ? 0.72 : 1.0), in: laneShape)
        .overlay(
            laneShape.strokeBorder(
                isDropTarget ? theme.accentColor : theme.borderColor,
                lineWidth: isDropTarget ? max(2, theme.borderWidth) : theme.borderWidth
            )
        )
        .dropDestination(for: String.self) { droppedIds, _ in
            guard !(context?.blocksBusinessInteraction ?? false),
                  let recordId = droppedIds.first,
                  !recordId.isEmpty else {
                return false
            }
            if let existing = items.first(where: { $0.recordId == recordId }), existing.columnKey == column.key {
                return false
            }
            triggerMove(recordId: recordId, targetGroup: column.key)
            return true
        } isTargeted: { hovering in
            targetedColumnKey = hovering ? column.key : (targetedColumnKey == column.key ? nil : targetedColumnKey)
        }
    }

    private func kanbanCard(
        item: KanbanItemModel,
        columnIndex: Int,
        allColumns: [KanbanColumnModel],
        theme: HolmResolvedTheme,
        isEnglish: Bool
    ) -> some View {
        let prevColumn = columnIndex > 0 ? allColumns[columnIndex - 1] : nil
        let nextColumn = columnIndex + 1 < allColumns.count ? allColumns[columnIndex + 1] : nil

        return VStack(alignment: .leading, spacing: 6) {
            Button {
                guard !(context?.blocksBusinessInteraction ?? false) else { return }
                if let onSelectItem {
                    onSelectItem(item)
                } else if let tap = item.onTap, let context {
                    Task { await context.triggerAction(tap) }
                }
            } label: {
                VStack(alignment: .leading, spacing: 3) {
                    Text(item.title)
                        .font(.system(.callout, design: theme.bodyFontDesign, weight: .semibold))
                        .foregroundStyle(theme.textPrimaryColor)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)

                    if let subtitle = item.subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.system(.caption, design: theme.bodyFontDesign))
                            .foregroundStyle(theme.textSecondaryColor)
                            .lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            HStack(spacing: 6) {
                if let trailing = item.trailing, !trailing.isEmpty {
                    Text(trailing)
                        .font(.system(.caption2, design: theme.bodyFontDesign, weight: .medium).monospacedDigit())
                        .foregroundStyle(theme.textTertiaryColor)
                }

                Spacer()

                if let prevColumn {
                    Button {
                        triggerMove(recordId: item.recordId, targetGroup: prevColumn.key)
                    } label: {
                        Image(systemName: "chevron.left")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(theme.textSecondaryColor)
                            .frame(width: 24, height: 22)
                            .background(theme.subtleColor, in: RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(isEnglish ? "Move to \(prevColumn.label)" : "移至\(prevColumn.label)")
                }

                if let nextColumn {
                    Button {
                        triggerMove(recordId: item.recordId, targetGroup: nextColumn.key)
                    } label: {
                        Image(systemName: "chevron.right")
                            .font(.caption2.weight(.semibold))
                            .foregroundStyle(theme.accentForegroundColor)
                            .frame(width: 24, height: 22)
                            .background(theme.accentColor, in: RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(isEnglish ? "Move to \(nextColumn.label)" : "移至\(nextColumn.label)")
                }

                if allColumns.count > 2 {
                    Menu {
                        ForEach(allColumns.filter { $0.key != item.columnKey }) { target in
                            Button(isEnglish ? "Move to \(target.label)" : "移至「\(target.label)」") {
                                triggerMove(recordId: item.recordId, targetGroup: target.key)
                            }
                        }
                    } label: {
                        Image(systemName: "ellipsis")
                            .font(.caption2)
                            .foregroundStyle(theme.textTertiaryColor)
                            .frame(width: 22, height: 22)
                    }
                    .menuStyle(.borderlessButton)
                }
            }
        }
        .padding(10)
        .holmThemedCard(theme: theme, radius: theme.radiusSM)
        .draggable(item.recordId)
    }

    private func triggerMove(recordId: String, targetGroup: String) {
        guard !(context?.blocksBusinessInteraction ?? false) else { return }
        if let onMoveItem {
            onMoveItem(recordId, targetGroup)
        } else if let context {
            let invocation = SpaceShowcaseMath.makeKanbanMoveInvocation(
                base: onMove,
                recordId: recordId,
                targetGroup: targetGroup,
                groupField: groupField
            )
            Task { await context.triggerAction(invocation) }
        }
    }
}

// MARK: - 3. QuadrantBoard

/// 2D coordinate scatter board plotting normalized `[0.0, 1.0]` points across four labeled
/// quadrants with theme-linked geometry and tap-to-inspect bubbles.
public struct HolmQuadrantBoardView: View {
    public let label: String
    public let quadrantLabels: [String]
    public let tone: SemanticTone
    public let points: [QuadrantPointModel]
    public let context: RenderContext?
    /// Item 101: exact IR node id for the module-header AI entry.
    public let irNodeId: String?
    public let crossFilter: CrossFilterSpec?
    public let onSelectPoint: (@MainActor (QuadrantPointModel) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.holmCrossFilterStore) private var crossFilterStore
    @State private var inspectedPoint: QuadrantPointModel?
    @State private var selectedQuadrantIndex: Int?

    public init(
        label: String,
        quadrantLabels: [String] = [],
        tone: SemanticTone = .accent,
        points: [QuadrantPointModel],
        context: RenderContext? = nil,
        irNodeId: String? = nil,
        crossFilter: CrossFilterSpec? = nil,
        onSelectPoint: (@MainActor (QuadrantPointModel) -> Void)? = nil
    ) {
        self.label = label
        self.quadrantLabels = quadrantLabels
        self.tone = tone
        self.points = points
        self.context = context
        self.irNodeId = irNodeId
        self.crossFilter = crossFilter
        self.onSelectPoint = onSelectPoint
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let isEnglish = HolmKitL10n.isEnglish()
        let labels = SpaceShowcaseMath.resolvedQuadrantLabels(quadrantLabels, isEnglish: isEnglish)
        let accent = DesignTokens.toneColor(tone, theme: theme)
        let showGrid = theme.usesTelemetryGrid || themeSpec.style == .blueprintArch
        let showRadar = themeSpec.style == .cyberTelemetry

        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack {
                Text(label.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? (isEnglish ? "Quadrant" : "四象限") : label)
                    .font(.system(.subheadline, design: theme.headingFontDesign, weight: .semibold))
                    .foregroundStyle(theme.textPrimaryColor)
                    .holmAiHeaderLeadingCluster()
                Spacer()
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    if let irNodeId, let context {
                        HolmAiModuleInlineButton(irNodeId: irNodeId, context: context)
                    }
                    Text(isEnglish ? "\(points.count) pts" : "\(points.count) 个点")
                        .font(.system(.caption, design: theme.bodyFontDesign).monospacedDigit())
                        .foregroundStyle(theme.textTertiaryColor)
                }
                .holmAiHeaderTrailingCluster()
            }
            .holmAiModifiableHeaderOnly(
                irNodeId: irNodeId,
                context: context,
                showsHoverCapsule: HolmAiModuleHeaderGate.showsHoverCapsule(context)
            )

            GeometryReader { geo in
                let size = geo.size
                let midX = size.width / 2
                let midY = size.height / 2

                ZStack {
                    // Background quadrants
                    Canvas { canvas, canvasSize in
                        let hw = canvasSize.width / 2
                        let hh = canvasSize.height / 2

                        if !theme.isMonochrome {
                            canvas.fill(
                                Path(CGRect(x: hw, y: 0, width: hw, height: hh)),
                                with: .color(accent.opacity(0.08))
                            )
                            canvas.fill(
                                Path(CGRect(x: 0, y: 0, width: hw, height: hh)),
                                with: .color(Color.orange.opacity(0.06))
                            )
                            canvas.fill(
                                Path(CGRect(x: hw, y: hh, width: hw, height: hh)),
                                with: .color(Color.green.opacity(0.06))
                            )
                        }

                        if showGrid {
                            var grid = Path()
                            for step in 1..<4 {
                                let gx = canvasSize.width * CGFloat(step) / 4
                                let gy = canvasSize.height * CGFloat(step) / 4
                                grid.move(to: CGPoint(x: gx, y: 0))
                                grid.addLine(to: CGPoint(x: gx, y: canvasSize.height))
                                grid.move(to: CGPoint(x: 0, y: gy))
                                grid.addLine(to: CGPoint(x: canvasSize.width, y: gy))
                            }
                            canvas.stroke(grid, with: .color(theme.gridLineColor), lineWidth: 0.7)
                        }

                        if showRadar {
                            let maxR = min(hw, hh)
                            for ratio in [0.45, 0.82] {
                                let r = maxR * CGFloat(ratio)
                                let rect = CGRect(x: hw - r, y: hh - r, width: r * 2, height: r * 2)
                                canvas.stroke(
                                    Path(ellipseIn: rect),
                                    with: .color(theme.gridLineColor),
                                    style: StrokeStyle(lineWidth: 0.8, dash: [3, 4])
                                )
                            }
                        }

                        var cross = Path()
                        cross.move(to: CGPoint(x: hw, y: 0))
                        cross.addLine(to: CGPoint(x: hw, y: canvasSize.height))
                        cross.move(to: CGPoint(x: 0, y: hh))
                        cross.addLine(to: CGPoint(x: canvasSize.width, y: hh))
                        canvas.stroke(
                            cross,
                            with: .color(theme.textTertiaryColor.opacity(0.65)),
                            style: StrokeStyle(lineWidth: themeSpec.style == .swissBrutal ? 2 : 1, dash: [4, 4])
                        )
                    }

                    // Four corner quadrant labels: [Q1 top-right, Q2 top-left, Q3 bottom-left, Q4 bottom-right]
                    VStack {
                        HStack {
                            quadrantCornerButton(index: 1, text: labels[1], theme: theme)
                            Spacer()
                            quadrantCornerButton(index: 0, text: labels[0], theme: theme)
                        }
                        Spacer()
                        HStack {
                            quadrantCornerButton(index: 2, text: labels[2], theme: theme)
                            Spacer()
                            quadrantCornerButton(index: 3, text: labels[3], theme: theme)
                        }
                    }
                    .padding(10)

                    if points.isEmpty {
                        Text(isEnglish ? "No points yet" : "暂无坐标数据")
                            .font(.system(.caption, design: theme.bodyFontDesign))
                            .foregroundStyle(theme.textTertiaryColor)
                            .position(x: midX, y: midY)
                    } else {
                        let activeFilterVal: String? = {
                            if case let .source(channel, _)? = crossFilter {
                                return crossFilterStore?.value(for: channel)
                            }
                            return nil
                        }()
                        ForEach(points) { pt in
                            let xn = SpaceShowcaseMath.clampUnit(pt.xNorm)
                            let yn = SpaceShowcaseMath.clampUnit(pt.yNorm)
                            let qIdx = (xn >= 0.5 ? (yn >= 0.5 ? 0 : 3) : (yn >= 0.5 ? 1 : 2))
                            let pos = CGPoint(
                                x: size.width * CGFloat(0.10 + xn * 0.80),
                                y: size.height * CGFloat(0.14 + (1.0 - yn) * 0.72)
                            )
                            let shortLabel = pt.label.count > 9
                                ? String(pt.label.prefix(9)) + "…"
                                : pt.label
                            let alignRight = xn > 0.65
                            let alignLeft = xn < 0.35
                            let placeAbove = yn < 0.22
                            let isPointSelected = inspectedPoint?.id == pt.id || activeFilterVal == pt.label
                            let isDimmed = (selectedQuadrantIndex != nil && selectedQuadrantIndex != qIdx)
                                || (activeFilterVal != nil && activeFilterVal != pt.label)
                            Button {
                                guard !(context?.blocksBusinessInteraction ?? false) else { return }
                                inspectedPoint = (inspectedPoint?.id == pt.id) ? nil : pt
                                selectedQuadrantIndex = nil
                                HolmSensoryEngine.shared.play(.tick)
                                if case let .source(channel, _)? = crossFilter {
                                    crossFilterStore?.toggle(channel: channel, value: pt.label)
                                } else {
                                    crossFilterStore?.toggle(channel: "quadrant_selection", value: pt.label)
                                }
                                if let onSelectPoint {
                                    onSelectPoint(pt)
                                } else if let tap = pt.onTap, let context {
                                    Task { await context.triggerAction(tap) }
                                }
                            } label: {
                                ZStack {
                                    if isPointSelected {
                                        Circle()
                                            .strokeBorder(accent.opacity(0.45), lineWidth: 2)
                                            .frame(width: 24, height: 24)
                                    }
                                    Circle()
                                        .fill(theme.isMonochrome ? theme.cardColor : accent)
                                        .frame(width: isPointSelected ? 16 : 14, height: isPointSelected ? 16 : 14)
                                        .overlay(
                                            Circle().strokeBorder(
                                                theme.isMonochrome ? theme.textPrimaryColor : theme.cardColor,
                                                lineWidth: 2
                                            )
                                        )
                                    Text(shortLabel)
                                        .font(.system(size: 10, weight: isPointSelected ? .bold : .medium, design: theme.bodyFontDesign))
                                        .foregroundStyle(theme.textPrimaryColor)
                                        .lineLimit(1)
                                        .fixedSize()
                                        .padding(.horizontal, 5)
                                        .padding(.vertical, 1)
                                        .background(theme.cardColor.opacity(0.92), in: Capsule())
                                        .offset(
                                            x: alignRight ? -46 : (alignLeft ? 46 : 0),
                                            y: placeAbove ? -18 : 16
                                        )
                                }
                                .opacity(isDimmed ? 0.35 : 1.0)
                                .frame(width: 36, height: 36)
                                .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .position(pos)
                            .accessibilityLabel("\(pt.label), \(String(format: "%.1f, %.1f", pt.rawX, pt.rawY))")
                            .accessibilityValue(isPointSelected ? (isEnglish ? "Selected" : "已选中") : (isEnglish ? "Not selected" : "未选中"))
                            .accessibilityHint(isEnglish ? "Double tap to inspect and filter related records" : "轻点查看并联动筛选对应记录")
                            .accessibilityAddTraits(isPointSelected ? [.isSelected] : [])
                        }
                        if let inspected = inspectedPoint {
                            HStack(spacing: 6) {
                                Text(inspected.label)
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(theme.textPrimaryColor)
                                    .lineLimit(1)
                                Text(String(format: "(%.1f, %.1f)", inspected.rawX, inspected.rawY))
                                    .font(.system(.caption2, design: .monospaced))
                                    .foregroundStyle(theme.textSecondaryColor)
                                Button {
                                    inspectedPoint = nil
                                } label: {
                                    Image(systemName: "xmark.circle.fill")
                                        .font(.caption2)
                                        .foregroundStyle(theme.textTertiaryColor)
                                }
                                .buttonStyle(.plain)
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(theme.cardColor.opacity(0.96), in: Capsule())
                            .overlay(Capsule().strokeBorder(theme.borderColor, lineWidth: 1))
                            .position(x: midX, y: 24)
                        }
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: theme.radiusSM))
                .overlay(
                    RoundedRectangle(cornerRadius: theme.radiusSM)
                        .strokeBorder(theme.borderColor, lineWidth: theme.borderWidth)
                )
            }
            .frame(height: 280)
        }
        .padding(theme.cardPadding)
        .holmThemedCard(theme: theme, radius: theme.radiusMD)
    }

    private func quadrantCornerButton(index: Int, text: String, theme: HolmResolvedTheme) -> some View {
        let isSelected = selectedQuadrantIndex == index
        return Button {
            guard !(context?.blocksBusinessInteraction ?? false) else { return }
            selectedQuadrantIndex = isSelected ? nil : index
            inspectedPoint = nil
            HolmSensoryEngine.shared.play(.tick)
            if case let .source(channel, _)? = crossFilter {
                if let firstInQuad = points.first(where: { pt in
                    let xn = SpaceShowcaseMath.clampUnit(pt.xNorm)
                    let yn = SpaceShowcaseMath.clampUnit(pt.yNorm)
                    let qIdx = (xn >= 0.5 ? (yn >= 0.5 ? 0 : 3) : (yn >= 0.5 ? 1 : 2))
                    return qIdx == index
                }) {
                    if isSelected {
                        crossFilterStore?.clear(channel: channel)
                    } else {
                        crossFilterStore?.toggle(channel: channel, value: firstInQuad.label)
                    }
                } else {
                    crossFilterStore?.clear(channel: channel)
                }
            }
        } label: {
            Text(text)
                .font(.system(.caption2, design: theme.bodyFontDesign, weight: isSelected ? .bold : .semibold))
                .foregroundStyle(isSelected ? theme.accentForegroundColor : theme.textSecondaryColor)
                .padding(.horizontal, 6)
                .padding(.vertical, 3)
                .background(isSelected ? theme.accentColor : Color.clear, in: Capsule())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(text)
        .accessibilityAddTraits(isSelected ? [.isSelected] : [])
    }
}
