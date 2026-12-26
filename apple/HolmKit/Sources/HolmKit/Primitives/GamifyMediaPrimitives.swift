import SwiftUI

// MARK: - v0.4.0 WS-D Gamification & Local Media Primitive Models

/// Single calendar cell rendered inside `HolmStampGridView`.
public struct StampGridCellModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let dateIso: String
    public let stamped: Bool
    public let label: String

    public var id: String { dateIso }

    public init(dateIso: String, stamped: Bool, label: String) {
        self.dateIso = dateIso
        self.stamped = stamped
        self.label = label
    }
}

/// Pure Swift props mirroring `FlatNodeKind::StampGrid`.
public struct StampGridProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let targetCount: Int
    public let currentStreak: Int
    public let longestStreak: Int
    public let stampIcon: String
    public let tone: SemanticTone?
    public let cells: [StampGridCellModel]

    public init(
        title: String? = nil,
        targetCount: Int = 30,
        currentStreak: Int = 0,
        longestStreak: Int = 0,
        stampIcon: String = "seal.fill",
        tone: SemanticTone? = nil,
        cells: [StampGridCellModel]
    ) {
        self.title = title
        self.targetCount = max(1, min(366, targetCount))
        self.currentStreak = max(0, currentStreak)
        self.longestStreak = max(0, longestStreak)
        self.stampIcon = stampIcon
        self.tone = tone
        self.cells = cells
    }
}

/// Presentation style for `HolmRandomPickerView`.
public enum PickerStyleKind: String, Sendable, Equatable, Hashable, Codable {
    case wheel
    case blindBox = "blind_box"
}

/// Single candidate entry rendered inside `HolmRandomPickerView`.
public struct PickerCandidateModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let id: String
    public let label: String
    public let value: String

    public init(id: String, label: String, value: String) {
        self.id = id
        self.label = label
        self.value = value
    }
}

/// Pure Swift props mirroring `FlatNodeKind::RandomPicker`.
public struct RandomPickerProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let buttonLabel: String
    public let style: PickerStyleKind
    public let tone: SemanticTone?
    public let candidates: [PickerCandidateModel]

    public init(
        title: String? = nil,
        buttonLabel: String = "抽一个",
        style: PickerStyleKind = .wheel,
        tone: SemanticTone? = nil,
        candidates: [PickerCandidateModel]
    ) {
        self.title = title
        self.buttonLabel = buttonLabel
        self.style = style
        self.tone = tone
        self.candidates = Array(candidates.prefix(64))
    }
}

/// Single photo card item rendered inside `HolmMediaGalleryView`.
public struct MediaGalleryItemModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let recordId: String
    public let attachmentId: String?
    public let caption: String?
    public let dateLabel: String?
    public let hasThumb: Bool

    public var id: String { recordId }

    public init(
        recordId: String,
        attachmentId: String?,
        caption: String? = nil,
        dateLabel: String? = nil,
        hasThumb: Bool = false
    ) {
        self.recordId = recordId
        self.attachmentId = attachmentId
        self.caption = caption
        self.dateLabel = dateLabel
        self.hasThumb = hasThumb
    }
}

/// Pure Swift props mirroring `FlatNodeKind::MediaGallery`.
public struct MediaGalleryProps: Sendable, Equatable, Hashable, Codable {
    public let columns: Int
    public let items: [MediaGalleryItemModel]

    public init(columns: Int = 3, items: [MediaGalleryItemModel]) {
        self.columns = max(2, min(4, columns))
        self.items = items
    }
}

// MARK: - v0.5.0 WS-F Shared Celebration Confetti (<= 28 vector pieces, 1.2s, Reduce Motion aware)

/// Lightweight pure-vector confetti burst used by `StampGrid` target completion and `LiveTimer`
/// completion celebrations. Non-blocking (`.allowsHitTesting(false)`) and automatically degrades
/// to a subtle zero-particle opacity fade when `accessibilityReduceMotion` is enabled.
public struct HolmConfettiBurstView: View {
    public let triggerToken: Int
    public let tint: Color
    public let message: String?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var startTime: Date?
    @State private var fadeOpacity: Double = 0

    public static let maxPieces = 28
    public static let durationSeconds: Double = 1.2

    private struct Piece: Sendable {
        let angle: Double
        let speed: Double
        let spin: Double
        let width: Double
        let height: Double
        let colorIndex: Int
        let drift: Double
    }

    private static let pieces: [Piece] = (0..<maxPieces).map { i in
        // Deterministic spread so celebrations never allocate random arrays per frame.
        let frac = Double(i) / Double(maxPieces)
        let angle = -Double.pi * 0.88 + frac * Double.pi * 0.76 + Double((i * 17) % 11) * 0.025
        let speed = 78.0 + Double((i * 37) % 64)
        let spin = (i.isMultiple(of: 2) ? 1.0 : -1.0) * (180.0 + Double((i * 23) % 180))
        let w = i.isMultiple(of: 3) ? 7.0 : 5.5
        let h = i.isMultiple(of: 3) ? 3.5 : 5.5
        let drift = Double((i % 7) - 3) * 14.0
        return Piece(angle: angle, speed: speed, spin: spin, width: w, height: h, colorIndex: i % 5, drift: drift)
    }

    public init(triggerToken: Int, tint: Color = .accentColor, message: String? = nil) {
        self.triggerToken = triggerToken
        self.tint = tint
        self.message = message
    }

    private func paletteColor(index: Int) -> Color {
        switch index {
        case 0: return tint
        case 1: return .orange
        case 2: return .green
        case 3: return .yellow
        default: return .pink
        }
    }

    public var body: some View {
        ZStack {
            if reduceMotion {
                // INV-11: Graceful zero-particle opacity fade when Reduce Motion is enabled.
                if fadeOpacity > 0.01, let message, !message.isEmpty {
                    Text(message)
                        .font(.caption.weight(.semibold))
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                        .background(Capsule().fill(tint.opacity(0.16)))
                        .overlay(Capsule().strokeBorder(tint.opacity(0.5), lineWidth: 1))
                        .foregroundStyle(tint)
                        .opacity(fadeOpacity)
                }
            } else if let startTime {
                TimelineView(.animation) { timeline in
                    let elapsed = timeline.date.timeIntervalSince(startTime)
                    let t = min(1.0, max(0.0, elapsed / Self.durationSeconds))
                    if elapsed < Self.durationSeconds {
                        Canvas { context, size in
                            let origin = CGPoint(x: size.width * 0.5, y: size.height * 0.42)
                            let alpha = 1.0 - pow(t, 1.8)
                            for piece in Self.pieces {
                                let vx = cos(piece.angle) * piece.speed
                                let vy = sin(piece.angle) * piece.speed
                                let gravity = 195.0
                                let x = origin.x + vx * elapsed + piece.drift * t
                                let y = origin.y + vy * elapsed + 0.5 * gravity * elapsed * elapsed
                                let rotation = Angle.degrees(piece.spin * elapsed)

                                var drawCtx = context
                                drawCtx.opacity = alpha
                                drawCtx.translateBy(x: x, y: y)
                                drawCtx.rotate(by: rotation)
                                let rect = CGRect(
                                    x: -piece.width * 0.5,
                                    y: -piece.height * 0.5,
                                    width: piece.width,
                                    height: piece.height
                                )
                                drawCtx.fill(
                                    RoundedRectangle(cornerRadius: 1).path(in: rect),
                                    with: .color(paletteColor(index: piece.colorIndex))
                                )
                            }
                        }
                    }
                }
            }
        }
        .allowsHitTesting(false)
        .onChange(of: triggerToken) { _, newValue in
            guard newValue > 0 else { return }
            if reduceMotion {
                withAnimation(.easeOut(duration: 0.18)) {
                    fadeOpacity = 1.0
                }
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(900))
                    withAnimation(.easeOut(duration: 0.25)) {
                        fadeOpacity = 0.0
                    }
                }
            } else {
                startTime = Date()
                Task { @MainActor in
                    try? await Task.sleep(for: .milliseconds(1_250))
                    if let current = startTime, Date().timeIntervalSince(current) >= Self.durationSeconds {
                        startTime = nil
                    }
                }
            }
        }
    }
}

// MARK: - StampGrid View

/// Tactile slow-ritual stamp-wall check-in grid featuring:
/// - 0.45s press-and-hold slow ritual: paper indents, ink deepens (0.22 -> 1.0), early release fades back with 0 writes
/// - Stamp impact rebound (`1.18 -> 0.96 -> 1.0`) + ink-bloom micro-halo + 6 light vector sparks
/// - Post-stamp feeling quick-note strip linked to a calm beacon indicator
/// - VoiceOver single-activation `.accessibilityAction` + `HolmSensoryEngine` + `HolmReducedMotion`
public struct HolmStampGridView: View {
    public let props: StampGridProps
    public let accentColor: Color
    public let isPreviewMode: Bool
    public let irNodeId: String?
    public let renderContext: RenderContext?
    public let onStamp: ((StampGridCellModel) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State private var recentlyStampedDates: Set<String> = []
    @State private var chargingDate: String?
    @State private var chargeProgress: CGFloat = 0
    @State private var chargeTask: Task<Void, Never>?
    @State private var impactDate: String?
    @State private var impactScale: CGFloat = 1.0
    @State private var haloProgress: CGFloat = 0
    @State private var celebrationToken = 0
    @State private var showHoldHint: Bool = false
    @State private var latestStampedDateForNote: String?
    @State private var selectedFeelingNote: String?

    public static let holdChargeDurationSeconds: Double = 0.45

    public init(
        props: StampGridProps,
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onStamp: ((StampGridCellModel) -> Void)? = nil
    ) {
        self.props = props
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.irNodeId = irNodeId
        self.renderContext = renderContext
        self.onStamp = onStamp
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private var stampedCount: Int {
        props.cells.reduce(0) { count, cell in
            count + ((cell.stamped || recentlyStampedDates.contains(cell.dateIso)) ? 1 : 0)
        }
    }

    private var effectiveTint: Color {
        theme.isMonochrome ? theme.textPrimaryColor : DesignTokens.toneColor(props.tone ?? .accent, accent: accentColor)
    }

    private let columns = [GridItem(.adaptive(minimum: 48, maximum: 68), spacing: 8)]

    public var body: some View {
        ZStack {
            VStack(alignment: .leading, spacing: 12) {
                HStack(alignment: .center, spacing: 8) {
                    Text(props.title ?? (HolmKitL10n.isEnglish() ? "Stamp Wall" : "印章打卡墙"))
                        .font(.headline)
                        .foregroundStyle(.primary)
                        .holmAiHeaderLeadingCluster()
                    Spacer()
                    HStack(spacing: 6) {
                        streakBadge(
                            text: HolmKitL10n.isEnglish()
                                ? "Streak \(props.currentStreak)d"
                                : "连击 \(props.currentStreak) 天",
                            tint: theme.isMonochrome ? theme.textPrimaryColor : .green
                        )
                        streakBadge(
                            text: "\(stampedCount)/\(props.targetCount)",
                            tint: effectiveTint
                        )
                    }
                    .holmAiHeaderTrailingCluster()
                }
                .contentShape(Rectangle())
                .holmAiModifiableHeaderOnly(irNodeId: irNodeId, context: renderContext)

                if props.longestStreak > 0 || showHoldHint {
                    Text(
                        showHoldHint
                            ? (HolmKitL10n.isEnglish()
                                ? "Hold gently for a moment to press the stamp — release early to cancel"
                                : "按住片刻让油墨渗入纸面再松手，提前松手不落印")
                            : (HolmKitL10n.isEnglish()
                                ? "Best streak: \(props.longestStreak) days · Press & hold to stamp"
                                : "最长连续 \(props.longestStreak) 天 · 按住蓄力落印")
                    )
                    .font(.caption)
                    .foregroundStyle(showHoldHint ? effectiveTint : .secondary)
                }

                LazyVGrid(columns: columns, spacing: 8) {
                    ForEach(props.cells) { cell in
                        stampCell(cell)
                    }
                }

                if latestStampedDateForNote != nil {
                    feelingQuickNoteStrip
                }
            }
            .padding(14)
            .holmThemedCard(theme: theme)

            HolmConfettiBurstView(
                triggerToken: celebrationToken,
                tint: effectiveTint,
                message: HolmKitL10n.isEnglish() ? "Goal reached!" : "达成打卡目标"
            )
        }
        .onDisappear {
            chargeTask?.cancel()
            chargeTask = nil
        }
    }

    private func streakBadge(text: String, tint: Color) -> some View {
        Text(text)
            .font(.caption.weight(.semibold))
            .monospacedDigit()
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(Capsule().fill(tint.opacity(0.14)))
            .foregroundStyle(tint)
    }

    private var feelingQuickNoteStrip: some View {
        let isEnglish = HolmKitL10n.isEnglish()
        let choices: [(id: String, label: String)] = [
            ("smooth", isEnglish ? "Felt smooth" : "很顺手"),
            ("friction", isEnglish ? "Some friction" : "有点摩擦"),
            ("adjust", isEnglish ? "Needs a tweak" : "想微调一下"),
        ]
        return HStack(spacing: 8) {
            Image(systemName: selectedFeelingNote != nil ? "lightbulb.max.fill" : "lightbulb")
                .font(.caption)
                .foregroundStyle(selectedFeelingNote != nil ? effectiveTint : theme.textSecondaryColor)
            Text(
                selectedFeelingNote == nil
                    ? (isEnglish ? "How did today feel?" : "今天感受如何？")
                    : (isEnglish ? "Beacon lit · noted" : "灯塔已亮 · 已记下感受")
            )
            .font(.caption2.weight(.medium))
            .foregroundStyle(theme.textSecondaryColor)
            Spacer(minLength: 4)
            ForEach(choices, id: \.id) { choice in
                let isSelected = selectedFeelingNote == choice.id
                Button {
                    HolmReducedMotion.perform(.easeOut(duration: 0.16), reduceMotion: reduceMotion) {
                        selectedFeelingNote = choice.id
                    }
                    HolmSensoryEngine.shared.play(.tick)
                } label: {
                    Text(choice.label)
                        .font(.caption2.weight(isSelected ? .semibold : .regular))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(
                            isSelected ? effectiveTint : theme.subtleColor,
                            in: Capsule()
                        )
                        .foregroundStyle(isSelected ? theme.accentForegroundColor : theme.textPrimaryColor)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(theme.subtleColor.opacity(0.8), in: RoundedRectangle(cornerRadius: theme.radiusSM))
        .overlay(
            RoundedRectangle(cornerRadius: theme.radiusSM)
                .strokeBorder(effectiveTint.opacity(selectedFeelingNote != nil ? 0.55 : 0.22), lineWidth: 1)
        )
    }

    private func stampCell(_ cell: StampGridCellModel) -> some View {
        let isStamped = cell.stamped || recentlyStampedDates.contains(cell.dateIso)
        let isCharging = chargingDate == cell.dateIso
        let isImpacting = impactDate == cell.dateIso
        let inkAlpha: Double = isStamped ? 0.18 : (isCharging ? (0.04 + 0.18 * Double(chargeProgress)) : 0.02)
        let pressScale: CGFloat = (isCharging && !reduceMotion) ? (1.0 - 0.025 * chargeProgress) : 1.0
        let pressOffset: CGFloat = (isCharging && !reduceMotion) ? (1.5 * chargeProgress) : 0.0
        let inkOpacity: Double = isStamped ? 1.0 : (isCharging ? (0.22 + 0.78 * Double(chargeProgress)) : 0.0)

        return ZStack {
            RoundedRectangle(cornerRadius: themeSpec.style == .swissBrutal ? 2 : 10, style: .continuous)
                .fill(isStamped || isCharging ? effectiveTint.opacity(inkAlpha) : theme.subtleColor.opacity(0.55))
                .overlay(
                    RoundedRectangle(cornerRadius: themeSpec.style == .swissBrutal ? 2 : 10, style: .continuous)
                        .strokeBorder(
                            isStamped
                                ? effectiveTint.opacity(0.75)
                                : (isCharging ? effectiveTint.opacity(0.35 + 0.65 * Double(chargeProgress)) : theme.borderColor.opacity(0.55)),
                            style: StrokeStyle(
                                lineWidth: isStamped || isCharging ? 1.6 : 1,
                                dash: (isStamped || isCharging) ? [] : [4, 3]
                            )
                        )
                )

            // Hold charge ring (0.45s slow ritual) — hidden under Reduce Motion.
            if isCharging && !reduceMotion {
                Circle()
                    .trim(from: 0, to: chargeProgress)
                    .stroke(effectiveTint.opacity(inkOpacity), style: StrokeStyle(lineWidth: 2.5, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                    .padding(4)
                    .allowsHitTesting(false)
            }

            // Ink-bloom halo & 6 light sparks on impact — hidden under Reduce Motion.
            if isImpacting && !reduceMotion {
                stampImpactSparks(progress: haloProgress)
                    .allowsHitTesting(false)
            }

            // Centered icon + date label with zero clipping (INV-11).
            VStack(spacing: 2) {
                if isStamped {
                    Image(systemName: props.stampIcon)
                        .font(.system(size: 13, weight: .semibold))
                        .symbolRenderingMode(.hierarchical)
                        .foregroundStyle(effectiveTint)
                        .rotationEffect(.degrees(isImpacting && !reduceMotion ? -8 : 0))
                        .scaleEffect(isImpacting && !reduceMotion ? impactScale : 1.0)
                } else if isCharging {
                    Image(systemName: props.stampIcon)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(effectiveTint.opacity(inkOpacity))
                        .scaleEffect(reduceMotion ? 1.0 : (0.85 + 0.15 * chargeProgress))
                } else {
                    Image(systemName: "plus")
                        .font(.system(size: 10, weight: .medium))
                        .foregroundStyle(theme.textTertiaryColor)
                }
                Text(cell.label)
                    .font(.system(size: 9, weight: .medium, design: .monospaced))
                    .foregroundStyle(isStamped ? effectiveTint : theme.textSecondaryColor)
                    .lineLimit(1)
                    .minimumScaleFactor(0.78)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity)
            }
            .padding(.vertical, 6)
            .padding(.horizontal, 2)
        }
        .scaleEffect(pressScale)
        .offset(x: pressOffset, y: pressOffset)
        .frame(maxWidth: .infinity, minHeight: 48)
        .contentShape(Rectangle())
        .simultaneousGesture(
            DragGesture(minimumDistance: 0)
                .onChanged { value in
                    guard !isPreviewMode, !isStamped else { return }
                    if HolmGestureIsolationPolicy.shouldCancelStampCharge(translation: value.translation) {
                        cancelCharge(for: cell.dateIso, showEarlyReleaseHint: false)
                        return
                    }
                    if chargingDate != cell.dateIso {
                        beginSlowRitualCharge(for: cell)
                    }
                }
                .onEnded { _ in
                    guard !isPreviewMode, !isStamped else { return }
                    if chargingDate == cell.dateIso {
                        if reduceMotion {
                            cancelCharge(for: cell.dateIso, showEarlyReleaseHint: false)
                            commitStamp(cell)
                        } else {
                            // Released before 0.45s completed -> fade ink back, 0 writes!
                            cancelCharge(for: cell.dateIso, showEarlyReleaseHint: true)
                        }
                    }
                }
        )
        .accessibilityElement(children: .ignore)
        .accessibilityAddTraits(.isButton)
        .accessibilityLabel(
            isStamped
                ? (HolmKitL10n.isEnglish() ? "\(cell.dateIso) stamped" : "\(cell.dateIso) 已盖章")
                : (HolmKitL10n.isEnglish() ? "Stamp \(cell.dateIso)" : "给 \(cell.dateIso) 盖章")
        )
        .accessibilityHint(
            isStamped
                ? (HolmKitL10n.isEnglish() ? "Already stamped" : "已完成盖章")
                : (HolmKitL10n.isEnglish() ? "Press and hold to stamp, or double tap with VoiceOver" : "按住不放盖章，旁白用户可直接轻点落印")
        )
        .accessibilityAction {
            guard !isPreviewMode, !isStamped else { return }
            commitStamp(cell)
        }
    }

    private func stampImpactSparks(progress: CGFloat) -> some View {
        Canvas { context, size in
            let center = CGPoint(x: size.width * 0.5, y: size.height * 0.44)
            let fade = max(0.0, Double(1.0 - progress))

            // Expanding ink-bloom micro-halo.
            let haloRadius = 8.0 + Double(progress) * 20.0
            let haloRect = CGRect(
                x: center.x - haloRadius,
                y: center.y - haloRadius,
                width: haloRadius * 2,
                height: haloRadius * 2
            )
            context.opacity = fade * 0.36
            context.stroke(Circle().path(in: haloRect), with: .color(effectiveTint), lineWidth: 2.0)

            // 6 subtle radial sparks.
            context.opacity = fade * 0.85
            for i in 0..<6 {
                let angle = Double(i) * (2.0 * Double.pi / 6.0) + 0.3
                let r1 = 10.0 + Double(progress) * 14.0
                let r2 = r1 + 4.5 * fade
                var spark = Path()
                spark.move(to: CGPoint(x: center.x + cos(angle) * r1, y: center.y + sin(angle) * r1))
                spark.addLine(to: CGPoint(x: center.x + cos(angle) * r2, y: center.y + sin(angle) * r2))
                context.stroke(spark, with: .color(effectiveTint), style: StrokeStyle(lineWidth: 1.6, lineCap: .round))
            }
        }
    }

    private func beginSlowRitualCharge(for cell: StampGridCellModel) {
        let dateIso = cell.dateIso
        chargingDate = dateIso
        chargeProgress = 0
        showHoldHint = false
        guard !reduceMotion else { return }
        HolmSensoryEngine.shared.play(.tick)
        HolmReducedMotion.perform(.linear(duration: Self.holdChargeDurationSeconds), reduceMotion: reduceMotion) {
            chargeProgress = 1.0
        }
        chargeTask?.cancel()
        chargeTask = Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(210))
            if Task.isCancelled || chargingDate != dateIso { return }
            HolmSensoryEngine.shared.play(.tick)
            try? await Task.sleep(for: .milliseconds(240))
            if Task.isCancelled || chargingDate != dateIso { return }
            chargingDate = nil
            chargeProgress = 0
            commitStamp(cell)
        }
    }

    private func cancelCharge(for dateIso: String, showEarlyReleaseHint: Bool) {
        chargeTask?.cancel()
        chargeTask = nil
        guard chargingDate == dateIso else { return }
        HolmReducedMotion.perform(.easeOut(duration: 0.22), reduceMotion: reduceMotion) {
            chargeProgress = 0
            chargingDate = nil
        }
        if showEarlyReleaseHint {
            showHoldHint = true
        }
    }

    private func commitStamp(_ cell: StampGridCellModel) {
        let wasUnderTarget = stampedCount < props.targetCount
        recentlyStampedDates.insert(cell.dateIso)
        impactDate = cell.dateIso
        latestStampedDateForNote = cell.dateIso
        selectedFeelingNote = nil
        showHoldHint = false
        HolmSensoryEngine.shared.play(.stamp)

        if reduceMotion {
            impactScale = 1.0
            haloProgress = 0
        } else {
            // Slow-ritual rebound sequence: 1.18 -> 0.96 -> 1.0
            impactScale = 1.18
            haloProgress = 0
            HolmReducedMotion.perform(.easeOut(duration: 0.42), reduceMotion: reduceMotion) {
                haloProgress = 1.0
            }
            HolmReducedMotion.perform(.easeOut(duration: 0.10), reduceMotion: reduceMotion) {
                impactScale = 0.96
            }
            Task { @MainActor in
                try? await Task.sleep(for: .milliseconds(105))
                HolmReducedMotion.perform(.spring(response: 0.22, dampingFraction: 0.62), reduceMotion: reduceMotion) {
                    impactScale = 1.0
                }
                try? await Task.sleep(for: .milliseconds(340))
                if impactDate == cell.dateIso {
                    impactDate = nil
                    haloProgress = 0
                }
            }
        }

        onStamp?(cell)

        if wasUnderTarget && stampedCount >= props.targetCount {
            celebrationToken += 1
            HolmSensoryEngine.shared.play(.chime)
        }
    }
}

// MARK: - RandomPicker View

/// Playful wheel or blind-box randomizer with crisp Y-axis 3D card flip for `blind_box` mode,
/// sensory cues, and full `HolmReducedMotion` degradation.
public struct HolmRandomPickerView: View {
    public let props: RandomPickerProps
    public let accentColor: Color
    public let isPreviewMode: Bool
    public let onPick: ((PickerCandidateModel) -> Void)?
    /// Item 101: exact IR node id / render context for the module-header AI entry.
    public let irNodeId: String?
    public let renderContext: RenderContext?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    @State private var isSpinning = false
    @State private var selectedCandidate: PickerCandidateModel?
    @State private var spinStep = 0
    @State private var spinTask: Task<Void, Never>?
    @State private var flipAngle: Double = 0
    @State private var showRevealedFace = false

    public init(
        props: RandomPickerProps,
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        onPick: ((PickerCandidateModel) -> Void)? = nil,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil
    ) {
        self.props = props
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.onPick = onPick
        self.irNodeId = irNodeId
        self.renderContext = renderContext
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private var effectiveTint: Color {
        theme.isMonochrome ? theme.textPrimaryColor : DesignTokens.toneColor(props.tone ?? .accent, accent: accentColor)
    }

    private var previewHighlightLabel: String {
        guard !props.candidates.isEmpty else {
            return HolmKitL10n.isEnglish() ? "Add candidates first" : "先添加候选选项"
        }
        if isSpinning {
            return props.candidates[spinStep % props.candidates.count].label
        }
        return selectedCandidate?.label
            ?? (HolmKitL10n.isEnglish() ? "Ready to draw" : "点击下方开始抽取")
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(props.title ?? (HolmKitL10n.isEnglish() ? "Lucky Picker" : "随机抽签"))
                        .font(.headline)
                    Text(
                        HolmKitL10n.isEnglish()
                            ? "\(props.candidates.count) options"
                            : "共 \(props.candidates.count) 个候选"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                }
                .holmAiHeaderLeadingCluster()
                Spacer()
                HStack(alignment: .center, spacing: 8) {
                    if let irNodeId, let renderContext {
                        HolmAiModuleInlineButton(irNodeId: irNodeId, context: renderContext)
                    }
                    Text(
                        props.style == .blindBox
                            ? (HolmKitL10n.isEnglish() ? "Blind Box" : "盲盒")
                            : (HolmKitL10n.isEnglish() ? "Wheel" : "转盘")
                    )
                    .font(.caption.weight(.semibold))
                    .padding(.horizontal, 9)
                    .padding(.vertical, 4)
                    .background(Capsule().fill(effectiveTint.opacity(0.14)))
                    .foregroundStyle(effectiveTint)
                }
                .holmAiHeaderTrailingCluster()
            }
            .holmAiModifiableHeaderOnly(
                irNodeId: irNodeId,
                context: renderContext,
                showsHoverCapsule: HolmAiModuleHeaderGate.showsHoverCapsule(renderContext)
            )

            if props.style == .blindBox {
                blindBoxStage
            } else {
                wheelStage
            }

            HStack(spacing: 10) {
                Button {
                    triggerDraw()
                } label: {
                    Label(
                        isSpinning
                            ? (HolmKitL10n.isEnglish() ? "Picking..." : "抽取中…")
                            : props.buttonLabel,
                        systemImage: props.style == .blindBox ? "dice.fill" : "arrow.triangle.2.circlepath"
                    )
                    .font(.subheadline.weight(.semibold))
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 10)
                    .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(effectiveTint))
                    .foregroundStyle(theme.isMonochrome ? theme.surfaceColor : .white)
                }
                .buttonStyle(.plain)
                .disabled(isPreviewMode || isSpinning || props.candidates.isEmpty)

                if let picked = selectedCandidate, onPick != nil {
                    Button {
                        guard !isPreviewMode else { return }
                        onPick?(picked)
                    } label: {
                        Text(HolmKitL10n.isEnglish() ? "Save" : "记录")
                            .font(.subheadline.weight(.semibold))
                            .padding(.horizontal, 16)
                            .padding(.vertical, 10)
                            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(effectiveTint.opacity(0.14)))
                            .foregroundStyle(effectiveTint)
                    }
                    .buttonStyle(.plain)
                    .disabled(isPreviewMode)
                }
            }
        }
        .padding(14)
        .holmThemedCard(theme: theme)
        .onDisappear {
            spinTask?.cancel()
            spinTask = nil
        }
    }

    private var wheelStage: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(effectiveTint.opacity(selectedCandidate != nil ? 0.14 : 0.06))
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .strokeBorder(effectiveTint.opacity(selectedCandidate != nil ? 0.55 : 0.18), lineWidth: 1.2)
                )
            HStack(spacing: 10) {
                Image(systemName: "sparkles")
                    .font(.title3)
                    .foregroundStyle(effectiveTint)
                    .rotationEffect(.degrees(isSpinning && !reduceMotion ? 18 : 0))
                Text(previewHighlightLabel)
                    .font(.title3.weight(.semibold))
                    .foregroundStyle(.primary)
                    .lineLimit(2)
                    .multilineTextAlignment(.center)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 20)
        }
        .holmMotionAnimation(.spring(response: 0.25, dampingFraction: 0.72), value: selectedCandidate)
    }

    /// Y-axis 3D card flip for `blind_box` mode; degrades cleanly to opacity fade under Reduce Motion.
    private var blindBoxStage: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 14, style: .continuous)
                .fill(
                    showRevealedFace
                        ? effectiveTint.opacity(0.15)
                        : effectiveTint.opacity(0.08)
                )
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .strokeBorder(
                            effectiveTint.opacity(showRevealedFace ? 0.62 : 0.26),
                            style: StrokeStyle(
                                lineWidth: showRevealedFace ? 1.5 : 1.2,
                                dash: showRevealedFace ? [] : [6, 4]
                            )
                        )
                )

            if showRevealedFace, let selected = selectedCandidate {
                VStack(spacing: 6) {
                    Image(systemName: "sparkles")
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(effectiveTint)
                    Text(selected.label)
                        .font(.title3.weight(.bold))
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                        .multilineTextAlignment(.center)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 20)
                // Mirror text back upright when rotated 180°.
                .scaleEffect(x: reduceMotion ? 1 : -1, y: 1)
            } else {
                HStack(spacing: 10) {
                    Image(systemName: "shippingbox.fill")
                        .font(.title2)
                        .foregroundStyle(effectiveTint)
                    Text(
                        props.candidates.isEmpty
                            ? (HolmKitL10n.isEnglish() ? "Add candidates first" : "先添加候选选项")
                            : (isSpinning
                                ? (HolmKitL10n.isEnglish() ? "Opening..." : "翻牌揭晓中…")
                                : (HolmKitL10n.isEnglish() ? "Tap to flip blind box" : "点击下方翻开盲盒"))
                    )
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(theme.textSecondaryColor)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 22)
            }
        }
        .rotation3DEffect(
            .degrees(reduceMotion ? 0 : flipAngle),
            axis: (x: 0, y: 1, z: 0),
            perspective: 0.45
        )
        .transition(.opacity)
    }

    private func triggerDraw() {
        guard !isPreviewMode, !isSpinning, !props.candidates.isEmpty else { return }
        let finalChoice = props.candidates.randomElement()!
        isSpinning = true
        spinTask?.cancel()

        if props.style == .blindBox {
            HolmSensoryEngine.shared.play(.flip)
            if reduceMotion {
                spinTask = Task { @MainActor in
                    withAnimation(.easeOut(duration: 0.16)) {
                        selectedCandidate = finalChoice
                        showRevealedFace = true
                        isSpinning = false
                    }
                    HolmSensoryEngine.shared.play(.chime)
                }
                return
            }

            // Reset to sealed face before flipping if already showing a previous result.
            spinTask = Task { @MainActor in
                if showRevealedFace {
                    withAnimation(.easeIn(duration: 0.14)) {
                        flipAngle = 90
                    }
                    try? await Task.sleep(for: .milliseconds(145))
                    if Task.isCancelled { return }
                    showRevealedFace = false
                    flipAngle = 0
                }

                // Anticipation half-flip -> swap content at 90° -> spring settle at 180°.
                withAnimation(.easeIn(duration: 0.22)) {
                    flipAngle = 90
                }
                try? await Task.sleep(for: .milliseconds(225))
                if Task.isCancelled { return }

                selectedCandidate = finalChoice
                showRevealedFace = true
                withAnimation(.spring(response: 0.38, dampingFraction: 0.72)) {
                    flipAngle = 180
                    isSpinning = false
                }
                HolmSensoryEngine.shared.play(.chime)
            }
            return
        }

        // Standard wheel tick-down sequence.
        spinTask = Task { @MainActor in
            if reduceMotion {
                withAnimation(.easeOut(duration: 0.15)) {
                    selectedCandidate = finalChoice
                    isSpinning = false
                }
                HolmSensoryEngine.shared.play(.chime)
                return
            }
            for tick in 0..<8 {
                if Task.isCancelled { return }
                spinStep = tick
                HolmSensoryEngine.shared.play(.tick)
                try? await Task.sleep(for: .milliseconds(55 + tick * 18))
            }
            withAnimation(.spring(response: 0.34, dampingFraction: 0.68)) {
                selectedCandidate = finalChoice
                isSpinning = false
            }
            HolmSensoryEngine.shared.play(.chime)
        }
    }
}

// MARK: - MediaGallery View

/// Responsive local-only photo journal grid with graceful calm placeholders when images are
/// stored only on another device.
public struct HolmMediaGalleryView: View {
    public let props: MediaGalleryProps
    public let accentColor: Color
    public let isPreviewMode: Bool
    public let thumbnailLoader: ((String) -> Data?)?
    public let fullImageLoader: ((String) -> Data?)?
    public let onTapItem: ((MediaGalleryItemModel) -> Void)?
    public let onAddPhoto: (() -> Void)?
    /// Item 101: exact IR node id / render context for the compact module header.
    public let irNodeId: String?
    public let renderContext: RenderContext?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @State private var lightboxItem: MediaGalleryItemModel?

    public init(
        props: MediaGalleryProps,
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        thumbnailLoader: ((String) -> Data?)? = nil,
        fullImageLoader: ((String) -> Data?)? = nil,
        onTapItem: ((MediaGalleryItemModel) -> Void)? = nil,
        onAddPhoto: (() -> Void)? = nil,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil
    ) {
        self.props = props
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.thumbnailLoader = thumbnailLoader
        self.fullImageLoader = fullImageLoader
        self.onTapItem = onTapItem
        self.onAddPhoto = onAddPhoto
        self.irNodeId = irNodeId
        self.renderContext = renderContext
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private var gridColumns: [GridItem] {
        Array(repeating: GridItem(.flexible(), spacing: 10), count: props.columns)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            // Item 101: entry-only compact header above the gallery grid/empty state.
            if HolmAiModuleHeaderGate.showsInlineButton(renderContext)
                || HolmAiModuleHeaderGate.showsHoverCapsule(renderContext) {
                HolmAiModuleHeaderBar(title: nil, irNodeId: irNodeId, context: renderContext)
            }
            if props.items.isEmpty {
                VStack(spacing: 8) {
                    Image(systemName: "photo.on.rectangle.angled")
                        .font(.title2)
                        .foregroundStyle(.secondary)
                    Text(HolmKitL10n.isEnglish() ? "No photos yet" : "还没有本地照片")
                        .font(.subheadline.weight(.medium))
                    Text(
                        HolmKitL10n.isEnglish()
                            ? "Photos stay privately on this device."
                            : "照片仅保存在当前设备，不会上传云端。"
                    )
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    if let onAddPhoto, !isPreviewMode {
                        Button(
                            HolmKitL10n.isEnglish() ? "Add Photo" : "添加照片",
                            action: onAddPhoto
                        )
                        .buttonStyle(.borderedProminent)
                        .tint(accentColor)
                        .controlSize(.small)
                    }
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 24)
            } else {
                LazyVGrid(columns: gridColumns, spacing: 10) {
                    ForEach(props.items) { item in
                        galleryCard(item)
                    }
                }
            }
        }
        .sheet(item: $lightboxItem) { item in
            let data = item.attachmentId.flatMap { id in
                fullImageLoader?(id) ?? thumbnailLoader?(id)
            }
            HolmMediaLightboxView(
                title: item.caption,
                dateLabel: item.dateLabel,
                imageData: data,
                onDismiss: { lightboxItem = nil }
            )
        }
    }

    private func galleryCard(_ item: MediaGalleryItemModel) -> some View {
        let thumbData: Data? = item.attachmentId.flatMap { thumbnailLoader?($0) }
        return Button {
            guard !isPreviewMode else { return }
            if item.attachmentId != nil && (fullImageLoader != nil || thumbnailLoader != nil) {
                lightboxItem = item
            } else {
                onTapItem?(item)
            }
        } label: {
            VStack(alignment: .leading, spacing: 0) {
                Color.primary.opacity(0.05)
                    .frame(maxWidth: .infinity)
                    .aspectRatio(4 / 3, contentMode: .fit)
                    .overlay {
                        if let data = thumbData, let image = platformImage(from: data) {
                            image
                                .resizable()
                                .scaledToFill()
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                        } else {
                            VStack(spacing: 4) {
                                Image(systemName: "photo")
                                    .font(.body)
                                    .foregroundStyle(.secondary)
                                Text(
                                    item.attachmentId == nil
                                        ? (HolmKitL10n.isEnglish() ? "No photo" : "暂无图片")
                                        : (HolmKitL10n.isEnglish() ? "Device only" : "仅原设备可见")
                                )
                                .font(.system(size: 10))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .minimumScaleFactor(0.85)
                            }
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                            .padding(6)
                        }
                    }
                    .clipped()

                if item.caption != nil || item.dateLabel != nil {
                    VStack(alignment: .leading, spacing: 2) {
                        if let caption = item.caption, !caption.isEmpty {
                            Text(caption)
                                .font(.caption.weight(.medium))
                                .foregroundStyle(.primary)
                                .lineLimit(1)
                        }
                        if let date = item.dateLabel, !date.isEmpty {
                            Text(date)
                                .font(.system(size: 10, design: .monospaced))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                    .padding(7)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .holmThemedCard(theme: theme)
            .clipped()
            .clipShape(RoundedRectangle(cornerRadius: theme.radiusMD, style: .continuous))
        }
        .buttonStyle(.plain)
        .frame(maxWidth: .infinity)
        .clipped()
    }

    private func platformImage(from data: Data) -> Image? {
        #if canImport(UIKit)
        guard let uiImage = UIImage(data: data) else { return nil }
        return Image(uiImage: uiImage)
        #elseif canImport(AppKit)
        guard let nsImage = NSImage(data: data) else { return nil }
        return Image(nsImage: nsImage)
        #else
        return nil
        #endif
    }
}
