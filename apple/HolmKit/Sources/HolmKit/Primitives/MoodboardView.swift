import SwiftUI

// MARK: - Models & Pure Coordinate Math

/// Curated translucent washi tape palettes for Polaroid cards on `MoodboardView`.
public enum MoodboardTapeStyle: String, CaseIterable, Sendable, Equatable, Hashable, Codable {
    case mint
    case kraft
    case peach
    case lavender
    case sky

    public var color: Color {
        switch self {
        case .mint: return Color(red: 0.62, green: 0.85, blue: 0.75).opacity(0.72)
        case .kraft: return Color(red: 0.82, green: 0.70, blue: 0.54).opacity(0.78)
        case .peach: return Color(red: 0.96, green: 0.74, blue: 0.64).opacity(0.74)
        case .lavender: return Color(red: 0.76, green: 0.70, blue: 0.90).opacity(0.72)
        case .sky: return Color(red: 0.66, green: 0.82, blue: 0.95).opacity(0.72)
        }
    }
}

/// Single polaroid card pinned onto `MoodboardView`.
public struct MoodboardItemModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let recordId: String
    public let caption: String?
    public let mediaData: Data?
    public let xNorm: Double
    public let yNorm: Double
    public let angleDegrees: Double
    public let stickerId: String?
    public let tapeStyle: MoodboardTapeStyle

    public var id: String { recordId }

    public init(
        recordId: String,
        caption: String? = nil,
        mediaData: Data? = nil,
        xNorm: Double = 0.5,
        yNorm: Double = 0.5,
        angleDegrees: Double = 0.0,
        stickerId: String? = nil,
        tapeStyle: MoodboardTapeStyle? = nil
    ) {
        self.recordId = recordId
        self.caption = caption
        self.mediaData = mediaData
        self.xNorm = MoodboardMath.clampNormalized(xNorm)
        self.yNorm = MoodboardMath.clampNormalized(yNorm)
        self.angleDegrees = MoodboardMath.clampAngle(angleDegrees)
        self.stickerId = stickerId
        if let tapeStyle {
            self.tapeStyle = tapeStyle
        } else {
            let hash = PebblePhysicsEngine.fnv1aHash(recordId)
            let all = MoodboardTapeStyle.allCases
            self.tapeStyle = all[Int(hash % UInt64(all.count))]
        }
    }
}

/// Pure, unit-testable coordinate clamping & layout math for `MoodboardView`.
public enum MoodboardMath {
    public static let maxTiltDegrees: Double = 6.0

    public static func clampNormalized(_ value: Double) -> Double {
        guard value.isFinite else { return 0.5 }
        return min(1.0, max(0.0, value))
    }

    public static func clampAngle(_ degrees: Double) -> Double {
        guard degrees.isFinite else { return 0.0 }
        return min(maxTiltDegrees, max(-maxTiltDegrees, degrees))
    }

    /// Maps normalized `[0.0, 1.0]` coordinates into card center position inside `containerSize`
    /// while keeping cards comfortably inside the corkboard frame.
    public static func resolvedCenter(
        xNorm: Double,
        yNorm: Double,
        containerSize: CGSize,
        cardSize: CGSize
    ) -> CGPoint {
        let nx = clampNormalized(xNorm)
        let ny = clampNormalized(yNorm)
        let padX = min(containerSize.width * 0.45, cardSize.width * 0.5 + 10.0)
        let padY = min(containerSize.height * 0.45, cardSize.height * 0.5 + 12.0)
        let usableW = max(0.0, containerSize.width - padX * 2.0)
        let usableH = max(0.0, containerSize.height - padY * 2.0)
        return CGPoint(x: padX + usableW * nx, y: padY + usableH * ny)
    }

    /// Inverse mapping from a dropped card center point to strictly clamped `[0.0, 1.0]` coordinates.
    public static func normalizedCoordinate(
        from center: CGPoint,
        containerSize: CGSize,
        cardSize: CGSize
    ) -> (x: Double, y: Double) {
        let padX = min(containerSize.width * 0.45, cardSize.width * 0.5 + 10.0)
        let padY = min(containerSize.height * 0.45, cardSize.height * 0.5 + 12.0)
        let usableW = max(1.0, containerSize.width - padX * 2.0)
        let usableH = max(1.0, containerSize.height - padY * 2.0)
        let nx = (Double(center.x) - padX) / usableW
        let ny = (Double(center.y) - padY) / usableH
        return (clampNormalized(nx), clampNormalized(ny))
    }

    /// Clamps a nudged normalized coordinate safely inside `[0.0, 1.0]`.
    public static func nudgedCoordinate(
        xNorm: Double,
        yNorm: Double,
        dx: Double,
        dy: Double
    ) -> (x: Double, y: Double) {
        (clampNormalized(xNorm + dx), clampNormalized(yNorm + dy))
    }
}

// MARK: - MoodboardView

/// Polaroid corkboard collage with slight tilts (`-6°...+6°`), translucent washi tape strips,
/// draggable normalized `[0.0, 1.0]` repositioning, and strict INV-11 clipping so zero edges overflow.
public struct MoodboardView: View {
    public let title: String?
    public let items: [MoodboardItemModel]
    public let aspectRatio: CGFloat
    public let accentColor: Color
    public let irNodeId: String?
    public let renderContext: RenderContext?
    public let onMoveItem: (@MainActor (_ recordId: String, _ xNorm: Double, _ yNorm: Double) -> Void)?
    public let onTapItem: (@MainActor (MoodboardItemModel) -> Void)?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var colorScheme

    @State private var localOverrides: [String: (x: Double, y: Double)] = [:]
    @State private var dragOffsets: [String: CGSize] = [:]

    public init(
        title: String? = nil,
        items: [MoodboardItemModel],
        aspectRatio: CGFloat = 4.0 / 3.0,
        accentColor: Color = .accentColor,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onMoveItem: (@MainActor (_ recordId: String, _ xNorm: Double, _ yNorm: Double) -> Void)? = nil,
        onTapItem: (@MainActor (MoodboardItemModel) -> Void)? = nil
    ) {
        self.title = title
        self.items = items
        self.aspectRatio = max(0.8, min(2.2, aspectRatio))
        self.accentColor = accentColor
        self.irNodeId = irNodeId
        self.renderContext = renderContext
        self.onMoveItem = onMoveItem
        self.onTapItem = onTapItem
    }

    public init(
        props: CreativeCanvasProps,
        items: [MoodboardItemModel] = [],
        accentColor: Color = .accentColor,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onMoveItem: (@MainActor (_ recordId: String, _ xNorm: Double, _ yNorm: Double) -> Void)? = nil,
        onTapItem: (@MainActor (MoodboardItemModel) -> Void)? = nil
    ) {
        self.init(
            title: props.title,
            items: items,
            accentColor: accentColor,
            irNodeId: irNodeId,
            renderContext: renderContext,
            onMoveItem: onMoveItem,
            onTapItem: onTapItem
        )
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let title, !title.isEmpty {
                HStack {
                    Text(title)
                        .font(.subheadline.weight(.semibold))
                        .lineLimit(1)
                        .holmAiHeaderLeadingCluster()
                    Spacer()
                    Text(HolmKitL10n.isEnglish() ? "Drag to arrange" : "拖动可微调")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .holmAiHeaderTrailingCluster()
                }
                .contentShape(Rectangle())
                .holmAiModifiableHeaderOnly(irNodeId: irNodeId, context: renderContext)
            }

            // Strict INV-11 box: Color.clear.aspectRatio().overlay().clipped().clipShape()
            Color.clear
                .frame(maxWidth: .infinity)
                .aspectRatio(aspectRatio, contentMode: .fit)
                .overlay {
                    GeometryReader { proxy in
                        let containerSize = proxy.size
                        let cardW = max(84.0, min(142.0, containerSize.width * 0.28))
                        let cardH = cardW * 1.18
                        let cardSize = CGSize(width: cardW, height: cardH)

                        ZStack {
                            corkboardBackground

                            if items.isEmpty {
                                VStack(spacing: 4) {
                                    Image(systemName: "photo.on.rectangle.angled")
                                        .font(.title3)
                                        .foregroundStyle(.secondary)
                                    Text(HolmKitL10n.isEnglish() ? "No cards pinned yet" : "软木板还是空的")
                                        .font(.caption.weight(.medium))
                                        .foregroundStyle(.secondary)
                                }
                            } else {
                                ForEach(items) { item in
                                    let coords = localOverrides[item.recordId] ?? (item.xNorm, item.yNorm)
                                    let basePos = MoodboardMath.resolvedCenter(
                                        xNorm: coords.0,
                                        yNorm: coords.1,
                                        containerSize: containerSize,
                                        cardSize: cardSize
                                    )
                                    let drag = dragOffsets[item.recordId] ?? .zero
                                    let liveCenter = CGPoint(x: basePos.x + drag.width, y: basePos.y + drag.height)
                                    let isDragging = dragOffsets[item.recordId] != nil

                                    polaroidCard(item: item, cardSize: cardSize, isDragging: isDragging)
                                        .position(liveCenter)
                                        .zIndex(isDragging ? 10 : 1)
                                        .focusable()
                                        .onKeyPress(.return) {
                                            onTapItem?(item)
                                            return .handled
                                        }
                                        .onKeyPress(.space) {
                                            onTapItem?(item)
                                            return .handled
                                        }
                                        .gesture(
                                            DragGesture(minimumDistance: 3)
                                                .onChanged { value in
                                                    dragOffsets[item.recordId] = value.translation
                                                }
                                                .onEnded { value in
                                                    let rawDrop = CGPoint(
                                                        x: basePos.x + value.translation.width,
                                                        y: basePos.y + value.translation.height
                                                    )
                                                    let clamped = MoodboardMath.normalizedCoordinate(
                                                        from: rawDrop,
                                                        containerSize: containerSize,
                                                        cardSize: cardSize
                                                    )
                                                    applyMove(itemId: item.recordId, target: clamped)
                                                }
                                        )
                                        .onTapGesture {
                                            onTapItem?(item)
                                        }
                                        .accessibilityValue(positionDescription(coords))
                                        .accessibilityHint(
                                            HolmKitL10n.isEnglish()
                                                ? "Double tap to open, or use rotor actions to move card"
                                                : "轻点打开，或使用辅助操作微调卡片位置"
                                        )
                                        .accessibilityAddTraits(.isButton)
                                        .accessibilityAction(named: Text(HolmKitL10n.isEnglish() ? "Move left" : "向左微调")) {
                                            nudgeItem(item.recordId, from: coords, dx: -0.1, dy: 0)
                                        }
                                        .accessibilityAction(named: Text(HolmKitL10n.isEnglish() ? "Move right" : "向右微调")) {
                                            nudgeItem(item.recordId, from: coords, dx: 0.1, dy: 0)
                                        }
                                        .accessibilityAction(named: Text(HolmKitL10n.isEnglish() ? "Move up" : "向上微调")) {
                                            nudgeItem(item.recordId, from: coords, dx: 0, dy: -0.1)
                                        }
                                        .accessibilityAction(named: Text(HolmKitL10n.isEnglish() ? "Move down" : "向下微调")) {
                                            nudgeItem(item.recordId, from: coords, dx: 0, dy: 0.1)
                                        }
                                        .accessibilityAction(named: Text(HolmKitL10n.isEnglish() ? "Move to top" : "置顶居中")) {
                                            applyMove(itemId: item.recordId, target: (0.5, 0.08))
                                        }
                                }
                            }
                        }
                    }
                }
                .clipped()
                .clipShape(RoundedRectangle(cornerRadius: 16, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 16, style: .continuous)
                        .strokeBorder(Color(red: 0.56, green: 0.42, blue: 0.28).opacity(0.32), lineWidth: 1.5)
                )
        }
        .onChange(of: items) { _, nextItems in
            let validIds = Set(nextItems.map(\.recordId))
            localOverrides = localOverrides.filter { validIds.contains($0.key) }
        }
    }

    private func nudgeItem(_ recordId: String, from coords: (x: Double, y: Double), dx: Double, dy: Double) {
        let clamped = MoodboardMath.nudgedCoordinate(xNorm: coords.x, yNorm: coords.y, dx: dx, dy: dy)
        applyMove(itemId: recordId, target: clamped)
    }

    private func applyMove(itemId: String, target: (x: Double, y: Double)) {
        HolmReducedMotion.perform(.spring(response: 0.28, dampingFraction: 0.8), reduceMotion: reduceMotion) {
            dragOffsets.removeValue(forKey: itemId)
            localOverrides[itemId] = target
        }
        HolmSensoryEngine.shared.play(.tick)
        onMoveItem?(itemId, target.x, target.y)
    }

    private func positionDescription(_ coords: (x: Double, y: Double)) -> String {
        let px = Int((coords.x * 100.0).rounded())
        let py = Int((coords.y * 100.0).rounded())
        return HolmKitL10n.isEnglish()
            ? "Horizontal \(px) percent, vertical \(py) percent"
            : "横向 \(px)%，纵向 \(py)%"
    }

    private var corkboardBackground: some View {
        ZStack {
            LinearGradient(
                colors: colorScheme == .dark
                    ? [Color(red: 0.28, green: 0.22, blue: 0.17), Color(red: 0.22, green: 0.17, blue: 0.13)]
                    : [Color(red: 0.88, green: 0.78, blue: 0.65), Color(red: 0.81, green: 0.70, blue: 0.56)],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
            // Subtle pure-code cork grain dots (zero external assets).
            Canvas { context, size in
                let step: CGFloat = 14
                var row = 0
                var y: CGFloat = 6
                while y < size.height {
                    var x: CGFloat = row.isMultiple(of: 2) ? 6 : 13
                    while x < size.width {
                        let dot = Path(ellipseIn: CGRect(x: x, y: y, width: 1.8, height: 1.8))
                        context.fill(
                            dot,
                            with: .color(colorScheme == .dark ? Color.black.opacity(0.18) : Color(red: 0.52, green: 0.36, blue: 0.20).opacity(0.16))
                        )
                        x += step
                    }
                    y += step
                    row += 1
                }
            }
        }
    }

    private func polaroidCard(item: MoodboardItemModel, cardSize: CGSize, isDragging: Bool) -> some View {
        let photoW = cardSize.width - 14
        let photoH = cardSize.height - 32

        return ZStack(alignment: .top) {
            VStack(spacing: 4) {
                ZStack {
                    if let data = item.mediaData, let img = LocalMediaCache.decodeImage(from: data) {
                        Color.clear
                            .frame(width: photoW, height: photoH)
                            .overlay {
                                img.resizable().scaledToFill()
                            }
                            .clipped()
                    } else {
                        RoundedRectangle(cornerRadius: 2)
                            .fill(accentColor.opacity(0.16))
                            .frame(width: photoW, height: photoH)
                            .overlay {
                                Image(systemName: "sparkles")
                                    .font(.callout)
                                    .foregroundStyle(accentColor.opacity(0.75))
                            }
                    }

                    if let stickerId = item.stickerId, !stickerId.isEmpty {
                        stickerBadge(for: stickerId)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
                            .padding(4)
                    }
                }
                .clipShape(RoundedRectangle(cornerRadius: 2))

                Text(item.caption ?? "")
                    .font(.system(size: 10, weight: .medium, design: .serif))
                    .foregroundStyle(Color(red: 0.24, green: 0.20, blue: 0.16))
                    .lineLimit(1)
                    .frame(width: photoW, height: 16)
            }
            .padding(.horizontal, 7)
            .padding(.top, 7)
            .padding(.bottom, 5)
            .frame(width: cardSize.width, height: cardSize.height)
            .background(Color(red: 0.99, green: 0.98, blue: 0.95))
            .clipShape(RoundedRectangle(cornerRadius: 3))
            .shadow(
                color: .black.opacity(isDragging ? 0.28 : 0.16),
                radius: isDragging ? 9 : 4,
                x: 0,
                y: isDragging ? 5 : 2
            )

            // Translucent washi tape strip pinned across top edge.
            RoundedRectangle(cornerRadius: 1.5)
                .fill(item.tapeStyle.color)
                .frame(width: cardSize.width * 0.44, height: 12)
                .rotationEffect(.degrees(item.angleDegrees > 0 ? -4 : 4))
                .offset(y: -5)
        }
        .scaleEffect(isDragging ? 1.04 : 1.0)
        .rotationEffect(.degrees(item.angleDegrees))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(item.caption ?? (HolmKitL10n.isEnglish() ? "Pinned card" : "拼贴卡片"))
    }

    @ViewBuilder
    private func stickerBadge(for stickerId: String) -> some View {
        let icon: String = switch stickerId {
        case "sticker_star_spark": "star.fill"
        case "sticker_heart_doodle": "heart.fill"
        case "sticker_leaf_pressed": "leaf.fill"
        case "sticker_moon_crescent": "moon.fill"
        case "sticker_sun_sketch": "sun.max.fill"
        case "sticker_coffee_bean": "cup.and.saucer.fill"
        case "sticker_book_mini": "book.fill"
        case "sticker_cat_paw": "pawprint.fill"
        case "sticker_seal_wax": "seal.fill"
        default: "pin.fill"
        }
        Image(systemName: icon)
            .font(.system(size: 10, weight: .bold))
            .foregroundStyle(.white)
            .padding(4)
            .background(Circle().fill(accentColor.opacity(0.9)))
    }
}
