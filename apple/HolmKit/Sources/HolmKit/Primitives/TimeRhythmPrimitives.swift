import SwiftUI

// MARK: - WS-B Time & Rhythm Primitive Models

public struct HeatmapCellModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let dateIso: String
    public let count: UInt32
    public let value: Double
    public let level: UInt8

    public var id: String { dateIso }

    public init(dateIso: String, count: UInt32, value: Double, level: UInt8) {
        self.dateIso = dateIso
        self.count = count
        self.value = value
        self.level = min(level, 4)
    }
}

public enum HeatmapRangeOption: Int, CaseIterable, Identifiable, Sendable {
    case days28 = 28
    case days90 = 90
    case year = 365

    public var id: Int { rawValue }

    public var localizedLabel: String {
        switch self {
        case .days28: return HolmKitL10n.isEnglish() ? "28d" : "28天"
        case .days90: return HolmKitL10n.isEnglish() ? "90d" : "90天"
        case .year: return HolmKitL10n.isEnglish() ? "Year" : "年度"
        }
    }
}

public struct HeatmapGridProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let days: UInt32
    public let scaleMax: Double
    public let tone: SemanticTone
    public let cells: [HeatmapCellModel]

    public init(
        title: String? = nil,
        days: UInt32 = 90,
        scaleMax: Double = 1.0,
        tone: SemanticTone = .accent,
        cells: [HeatmapCellModel]
    ) {
        self.title = title
        self.days = days
        self.scaleMax = scaleMax
        self.tone = tone
        self.cells = cells
    }

    public func visibleCells(for range: HeatmapRangeOption) -> [HeatmapCellModel] {
        guard cells.count > range.rawValue else { return cells }
        return Array(cells.suffix(range.rawValue))
    }
}

public enum HolmTimerMode: String, Sendable, Equatable, Hashable, Codable {
    case countdown
    case stopwatch
}

public struct LiveTimerProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let mode: HolmTimerMode
    public let defaultSeconds: UInt32
    public let presetSeconds: [UInt32]
    public let tone: SemanticTone

    public init(
        title: String? = nil,
        mode: HolmTimerMode = .countdown,
        defaultSeconds: UInt32 = 1_500,
        presetSeconds: [UInt32] = [300, 900, 1_500, 2_700],
        tone: SemanticTone = .accent
    ) {
        self.title = title
        self.mode = mode
        self.defaultSeconds = max(1, min(defaultSeconds, 14_400))
        self.presetSeconds = presetSeconds.filter { (1...14_400).contains($0) }
        self.tone = tone
    }

    public static func formatClock(seconds: Int) -> String {
        let clamped = max(0, seconds)
        let mins = clamped / 60
        let secs = clamped % 60
        return String(format: "%02d:%02d", mins, secs)
    }
}

public struct TimelineEntryModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let recordId: String
    public let dateLabel: String
    public let title: String
    public let subtitle: String?
    public let badge: String?
    public let attachmentId: String?

    public var id: String { recordId }

    public init(
        recordId: String,
        dateLabel: String,
        title: String,
        subtitle: String? = nil,
        badge: String? = nil,
        attachmentId: String? = nil
    ) {
        self.recordId = recordId
        self.dateLabel = dateLabel
        self.title = title
        self.subtitle = subtitle
        self.badge = badge
        self.attachmentId = attachmentId
    }
}

public struct TimelineProps: Sendable, Equatable, Hashable, Codable {
    /// Raw IR block title (often a row-title template/field key). Projected so
    /// the rename dialog prefills the exact current value instead of a generic.
    public let title: String
    public let dateField: String
    public let tone: SemanticTone
    public let entries: [TimelineEntryModel]
    public let emptyTitle: String?

    public init(
        title: String = "",
        dateField: String,
        tone: SemanticTone = .neutral,
        entries: [TimelineEntryModel],
        emptyTitle: String? = nil
    ) {
        self.title = title
        self.dateField = dateField
        self.tone = tone
        self.entries = entries
        self.emptyTitle = emptyTitle
    }
}

// MARK: - HeatmapGrid View

public struct HolmHeatmapGridView: View {
    public let props: HeatmapGridProps
    public let crossFilter: CrossFilterSpec?
    public let onDayTap: (@MainActor (HeatmapCellModel) -> Void)?
    /// Item 101: exact IR node id / render context for the module-header AI entry.
    public let irNodeId: String?
    public let renderContext: RenderContext?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.holmCrossFilterStore) private var crossFilterStore
    @State private var selectedRange: HeatmapRangeOption
    @State private var selectedDateIso: String?

    public init(
        props: HeatmapGridProps,
        crossFilter: CrossFilterSpec? = nil,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onDayTap: (@MainActor (HeatmapCellModel) -> Void)? = nil
    ) {
        self.props = props
        self.crossFilter = crossFilter
        self.onDayTap = onDayTap
        self.irNodeId = irNodeId
        self.renderContext = renderContext
        let initialRange: HeatmapRangeOption = props.days <= 31 ? .days28 : (props.days <= 100 ? .days90 : .year)
        self._selectedRange = State(initialValue: initialRange)
    }

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let visible = props.visibleCells(for: selectedRange)
        let selectedCell = visible.first(where: { $0.dateIso == selectedDateIso })
        let rowCount = 7
        let columnCount = max(1, (visible.count + rowCount - 1) / rowCount)

        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 8) {
                Text(props.title ?? (isEnglish ? "Activity Heatmap" : "日历热力图"))
                    .font(.system(.headline, design: theme.headingFontDesign))
                    .foregroundStyle(theme.textPrimaryColor)
                    .lineLimit(1)
                    .holmAiHeaderLeadingCluster()
                Spacer()
                HStack(spacing: 8) {
                    if let irNodeId, let renderContext {
                        HolmAiModuleInlineButton(irNodeId: irNodeId, context: renderContext)
                    }
                    Picker(isEnglish ? "Range" : "范围", selection: $selectedRange) {
                        ForEach(HeatmapRangeOption.allCases) { opt in
                            Text(opt.localizedLabel).tag(opt)
                        }
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .fixedSize()
                }
                .holmAiHeaderTrailingCluster()
            }
            .holmAiModifiableHeaderOnly(
                irNodeId: irNodeId,
                context: renderContext,
                showsHoverCapsule: HolmAiModuleHeaderGate.showsHoverCapsule(renderContext)
            )

            ScrollViewReader { proxy in
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(alignment: .top, spacing: 4) {
                        ForEach(0..<columnCount, id: \.self) { col in
                            VStack(spacing: 4) {
                                ForEach(0..<rowCount, id: \.self) { row in
                                    let index = col * rowCount + row
                                    if index < visible.count {
                                        let cell = visible[index]
                                        let isSelected: Bool = {
                                            if case let .source(channel, _)? = crossFilter,
                                               let cfVal = crossFilterStore?.value(for: channel) {
                                                return cfVal == cell.dateIso
                                            }
                                            return cell.dateIso == selectedDateIso
                                        }()
                                        Button {
                                            if selectedDateIso == cell.dateIso {
                                                selectedDateIso = nil
                                            } else {
                                                selectedDateIso = cell.dateIso
                                            }
                                            if case let .source(channel, _)? = crossFilter {
                                                crossFilterStore?.toggle(channel: channel, value: cell.dateIso)
                                            }
                                            onDayTap?(cell)
                                        } label: {
                                            RoundedRectangle(cornerRadius: theme.heatmapCellCornerRadius)
                                                .fill(theme.heatmapLevelColors[Int(min(cell.level, 4))])
                                                .frame(width: 14, height: 14)
                                                .overlay(
                                                    RoundedRectangle(cornerRadius: theme.heatmapCellCornerRadius)
                                                        .strokeBorder(
                                                            isSelected ? theme.textPrimaryColor : theme.borderColor.opacity(theme.isMonochrome ? 1 : 0.45),
                                                            lineWidth: isSelected ? 2 : 0.6
                                                        )
                                                )
                                        }
                                        .buttonStyle(.plain)
                                        .accessibilityLabel("\(cell.dateIso), \(cell.count)")
                                    } else {
                                        Color.clear.frame(width: 14, height: 14)
                                    }
                                }
                            }
                            .id(col)
                        }
                    }
                    .padding(.vertical, 2)
                }
                .defaultScrollAnchor(.trailing)
                .onAppear {
                    proxy.scrollTo(max(0, columnCount - 1), anchor: .trailing)
                }
                .onChange(of: selectedRange) { _, _ in
                    DispatchQueue.main.async {
                        proxy.scrollTo(max(0, columnCount - 1), anchor: .trailing)
                    }
                }
            }

            HStack {
                if let cell = selectedCell {
                    let formattedVal = cell.value.rounded() == cell.value
                        ? String(format: "%.0f", cell.value)
                        : String(format: "%.1f", cell.value)
                    Text(
                        isEnglish
                            ? "\(cell.dateIso) · \(cell.count) entries · \(formattedVal)"
                            : "\(cell.dateIso) · \(cell.count) 条记录 · \(formattedVal)"
                    )
                    .font(.system(.caption, design: theme.bodyFontDesign).monospacedDigit())
                    .foregroundStyle(theme.textSecondaryColor)
                } else {
                    Text(isEnglish ? "Tap any day to inspect" : "点击任意日期查看明细")
                        .font(.system(.caption, design: theme.bodyFontDesign))
                        .foregroundStyle(theme.textTertiaryColor)
                }
                Spacer()
                HStack(spacing: 3) {
                    Text(isEnglish ? "Less" : "少")
                        .font(.caption2)
                        .foregroundStyle(theme.textTertiaryColor)
                    ForEach(0..<5, id: \.self) { lvl in
                        RoundedRectangle(cornerRadius: max(1, theme.heatmapCellCornerRadius * 0.7))
                            .fill(theme.heatmapLevelColors[lvl])
                            .frame(width: 9, height: 9)
                    }
                    Text(isEnglish ? "More" : "多")
                        .font(.caption2)
                        .foregroundStyle(theme.textTertiaryColor)
                }
            }
        }
        .padding(theme.cardPadding)
        .holmThemedCard(theme: theme, radius: theme.radiusMD)
    }
}

// MARK: - LiveTimer View (Countdown / Stopwatch / Breathing Ring)

public struct HolmLiveTimerView: View {
    public let props: LiveTimerProps
    public let onComplete: (@MainActor (_ elapsedSeconds: Int) -> Void)?
    /// Item 101: exact IR node id / render context for the module-header AI entry.
    public let irNodeId: String?
    public let renderContext: RenderContext?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @State private var targetSeconds: Int
    @State private var elapsedSeconds: Int = 0
    @State private var isRunning: Bool = false
    @State private var tickerTask: Task<Void, Never>?
    @State private var confettiToken: Int = 0

    public init(
        props: LiveTimerProps,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onComplete: (@MainActor (_ elapsedSeconds: Int) -> Void)? = nil
    ) {
        self.props = props
        self.onComplete = onComplete
        self.irNodeId = irNodeId
        self.renderContext = renderContext
        self._targetSeconds = State(initialValue: Int(props.defaultSeconds))
    }

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    private var displayedSeconds: Int {
        props.mode == .countdown ? max(0, targetSeconds - elapsedSeconds) : elapsedSeconds
    }

    private var progressFraction: Double {
        guard targetSeconds > 0 else { return 0 }
        return min(1.0, max(0.0, Double(elapsedSeconds) / Double(targetSeconds)))
    }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let accent = DesignTokens.toneColor(props.tone, theme: theme)

        VStack(spacing: 14) {
            HStack {
                Text(props.title ?? (isEnglish ? "Focus Timer" : "专注计时"))
                    .font(.system(.headline, design: theme.headingFontDesign))
                    .foregroundStyle(theme.textPrimaryColor)
                    .holmAiHeaderLeadingCluster()
                Spacer()
                HStack(alignment: .center, spacing: 8) {
                    if let irNodeId, let renderContext {
                        HolmAiModuleInlineButton(irNodeId: irNodeId, context: renderContext)
                    }
                    Text(
                        props.mode == .countdown
                            ? (isEnglish ? "Countdown" : "倒计时")
                            : (isEnglish ? "Stopwatch" : "正计时")
                    )
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(theme.accentForegroundColor)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(accent, in: Capsule())
                }
                .holmAiHeaderTrailingCluster()
            }
            .holmAiModifiableHeaderOnly(
                irNodeId: irNodeId,
                context: renderContext,
                showsHoverCapsule: HolmAiModuleHeaderGate.showsHoverCapsule(renderContext)
            )

            ZStack {
                Circle()
                    .stroke(theme.subtleColor, lineWidth: 9)
                Circle()
                    .trim(from: 0, to: props.mode == .countdown ? (1.0 - progressFraction) : progressFraction)
                    .stroke(
                        accent,
                        style: StrokeStyle(
                            lineWidth: 9,
                            lineCap: theme.spec.style == .retroArcade || theme.spec.style == .swissBrutal ? .square : .round
                        )
                    )
                    .rotationEffect(.degrees(-90))
                    .animation(.linear(duration: 0.25), value: elapsedSeconds)

                VStack(spacing: 2) {
                    Text(LiveTimerProps.formatClock(seconds: displayedSeconds))
                        .font(.system(size: 30, weight: .bold, design: .monospaced).monospacedDigit())
                        .foregroundStyle(theme.textPrimaryColor)
                    if isRunning {
                        Text(isEnglish ? "In progress" : "专注中")
                            .font(.caption2)
                            .foregroundStyle(theme.textTertiaryColor)
                    }
                }
            }
            .frame(width: 144, height: 144)
            .overlay {
                HolmConfettiBurstView(
                    triggerToken: confettiToken,
                    tint: accent,
                    message: isEnglish ? "Session complete" : "专注完成"
                )
            }

            if !props.presetSeconds.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(props.presetSeconds, id: \.self) { sec in
                            let selected = Int(sec) == targetSeconds
                            Button {
                                stopTicker()
                                targetSeconds = Int(sec)
                                elapsedSeconds = 0
                            } label: {
                                Text(presetLabel(for: Int(sec)))
                                    .font(.caption.weight(.medium))
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 5)
                                    .background(selected ? accent.opacity(0.18) : theme.subtleColor, in: Capsule())
                                    .overlay(
                                        Capsule()
                                            .strokeBorder(selected ? accent : theme.borderColor, lineWidth: 1)
                                    )
                                    .foregroundStyle(selected ? accent : theme.textPrimaryColor)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }

            HStack(spacing: 10) {
                Button {
                    if isRunning {
                        stopTicker()
                    } else {
                        startTicker()
                    }
                } label: {
                    Label(
                        isRunning ? (isEnglish ? "Pause" : "暂停") : (isEnglish ? "Start" : "开始"),
                        systemImage: isRunning ? "pause.fill" : "play.fill"
                    )
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(theme.accentForegroundColor)
                    .padding(.horizontal, 16)
                    .padding(.vertical, 8)
                    .background(accent, in: RoundedRectangle(cornerRadius: theme.radiusSM))
                }
                .buttonStyle(.plain)

                Button {
                    stopTicker()
                    elapsedSeconds = 0
                } label: {
                    Text(isEnglish ? "Reset" : "重置")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(theme.textPrimaryColor)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(theme.subtleColor, in: RoundedRectangle(cornerRadius: theme.radiusSM))
                }
                .buttonStyle(.plain)

                Button {
                    finishSession()
                } label: {
                    Text(isEnglish ? "Done" : "完成")
                        .font(.subheadline.weight(.medium))
                        .foregroundStyle(theme.textPrimaryColor)
                        .padding(.horizontal, 12)
                        .padding(.vertical, 8)
                        .background(theme.subtleColor, in: RoundedRectangle(cornerRadius: theme.radiusSM))
                }
                .buttonStyle(.plain)
            }
        }
        .padding(theme.cardPadding)
        .holmThemedCard(theme: theme, radius: theme.radiusMD)
        .onDisappear { stopTicker() }
    }

    private func presetLabel(for secs: Int) -> String {
        if secs >= 60 && secs % 60 == 0 {
            let m = secs / 60
            return isEnglish ? "\(m)m" : "\(m) 分钟"
        }
        return isEnglish ? "\(secs)s" : "\(secs) 秒"
    }

    private func startTicker() {
        guard !isRunning else { return }
        isRunning = true
        tickerTask = Task { @MainActor in
            while !Task.isCancelled && isRunning {
                try? await Task.sleep(for: .seconds(1))
                guard !Task.isCancelled && isRunning else { break }
                elapsedSeconds += 1
                if props.mode == .countdown && elapsedSeconds >= targetSeconds {
                    finishSession()
                    break
                }
            }
        }
    }

    private func stopTicker() {
        isRunning = false
        tickerTask?.cancel()
        tickerTask = nil
    }

    private func finishSession() {
        let recorded = props.mode == .countdown && elapsedSeconds == 0 ? targetSeconds : elapsedSeconds
        stopTicker()
        elapsedSeconds = 0
        confettiToken += 1
        onComplete?(max(1, recorded))
    }
}

// MARK: - HolmTimelineView (Named to avoid WidgetKit.Timeline / SwiftUI.TimelineView collision)

public struct HolmTimelineView: View {
    public let props: TimelineProps
    public let thumbnailLoader: ((String) -> Data?)?
    public let fullImageLoader: ((String) -> Data?)?
    public let onTap: (@MainActor (TimelineEntryModel) -> Void)?
    /// Item 101: exact IR node id / render context for the new compact module header.
    public let irNodeId: String?
    public let renderContext: RenderContext?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @State private var previewEntry: TimelineEntryModel?

    public init(
        props: TimelineProps,
        thumbnailLoader: ((String) -> Data?)? = nil,
        fullImageLoader: ((String) -> Data?)? = nil,
        onTap: (@MainActor (TimelineEntryModel) -> Void)? = nil,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil
    ) {
        self.props = props
        self.thumbnailLoader = thumbnailLoader
        self.fullImageLoader = fullImageLoader
        self.onTap = onTap
        self.irNodeId = irNodeId
        self.renderContext = renderContext
    }

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    public var body: some View {
        let theme = DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
        let accent = DesignTokens.toneColor(props.tone, theme: theme)
        let squareNode = themeSpec.style == .swissBrutal || themeSpec.style == .retroArcade || themeSpec.style == .blueprintArch

        VStack(alignment: .leading, spacing: 0) {
            // Item 101: timeline previously rendered no title/header at all. Add a compact
            // sibling header row (never wrapping the entry buttons below).
            let headerTitle = props.title.trimmingCharacters(in: .whitespacesAndNewlines)
            if !headerTitle.isEmpty
                || HolmAiModuleHeaderGate.showsInlineButton(renderContext)
                || HolmAiModuleHeaderGate.showsHoverCapsule(renderContext) {
                HolmAiModuleHeaderBar(
                    title: headerTitle.isEmpty ? nil : headerTitle,
                    irNodeId: irNodeId,
                    context: renderContext
                )
                .padding(.bottom, 8)
            }
            if props.entries.isEmpty {
                VStack(spacing: 6) {
                    Image(systemName: "clock")
                        .font(.title3)
                        .foregroundStyle(theme.textTertiaryColor)
                    Text(props.emptyTitle ?? (isEnglish ? "No timeline entries yet" : "暂无时间轴记录"))
                        .font(.system(.subheadline, design: theme.bodyFontDesign))
                        .foregroundStyle(theme.textSecondaryColor)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 24)
            } else {
                ForEach(Array(props.entries.enumerated()), id: \.element.id) { index, entry in
                    HStack(alignment: .top, spacing: 12) {
                        VStack(spacing: 0) {
                            Rectangle()
                                .fill(index == 0 ? Color.clear : theme.gridLineColor)
                                .frame(width: 2, height: 12)
                            Group {
                                if squareNode {
                                    Rectangle()
                                        .fill(accent)
                                        .frame(width: 10, height: 10)
                                } else {
                                    Circle()
                                        .fill(accent)
                                        .frame(width: 10, height: 10)
                                }
                            }
                            .overlay(
                                Group {
                                    if squareNode {
                                        Rectangle().stroke(theme.cardColor, lineWidth: 1.5)
                                    } else {
                                        Circle().stroke(theme.cardColor, lineWidth: 1.5)
                                    }
                                }
                            )
                            Rectangle()
                                .fill(index == props.entries.count - 1 ? Color.clear : theme.gridLineColor)
                                .frame(width: 2)
                                .frame(maxHeight: .infinity)
                        }
                        .frame(width: 14)

                        Button {
                            onTap?(entry)
                        } label: {
                            VStack(alignment: .leading, spacing: 4) {
                                HStack(spacing: 8) {
                                    Text(entry.dateLabel)
                                        .font(.system(.caption, design: .monospaced).monospacedDigit())
                                        .foregroundStyle(
                                            themeSpec.style == .filmStudio
                                                ? HolmRGB(hex: colorScheme == .dark ? "#E6B472" : "#7F5318").color
                                                : theme.textTertiaryColor
                                        )
                                    if let badge = entry.badge, !badge.isEmpty {
                                        Text(badge)
                                            .font(.caption2.weight(.semibold))
                                            .foregroundStyle(theme.accentForegroundColor)
                                            .padding(.horizontal, 6)
                                            .padding(.vertical, 2)
                                            .background(theme.accentColor, in: RoundedRectangle(cornerRadius: theme.usesTapeBadges ? 2 : 999))
                                    }
                                    Spacer()
                                }
                                Text(entry.title)
                                    .font(.system(.subheadline, design: theme.headingFontDesign, weight: .semibold))
                                    .foregroundStyle(theme.textPrimaryColor)
                                    .multilineTextAlignment(.leading)
                                if let sub = entry.subtitle, !sub.isEmpty {
                                    Text(sub)
                                        .font(.system(.caption, design: theme.bodyFontDesign))
                                        .foregroundStyle(theme.textSecondaryColor)
                                        .multilineTextAlignment(.leading)
                                }
                                if let attachmentId = entry.attachmentId {
                                    if let data = thumbnailLoader?(attachmentId),
                                       let image = LocalMediaCache.decodeImage(from: data) {
                                        Color.clear
                                            .frame(height: 112)
                                            .frame(maxWidth: 180)
                                            .overlay {
                                                image
                                                    .resizable()
                                                    .scaledToFill()
                                            }
                                            .clipped()
                                            .clipShape(RoundedRectangle(cornerRadius: theme.radiusSM))
                                            .onTapGesture {
                                                previewEntry = entry
                                            }
                                    } else {
                                        Label(
                                            isEnglish ? "Photo stored on original device" : "此照片仅保存在原设备",
                                            systemImage: "photo"
                                        )
                                        .font(.caption2)
                                        .foregroundStyle(theme.textTertiaryColor)
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 6)
                                        .background(theme.cardColor, in: RoundedRectangle(cornerRadius: theme.radiusSM))
                                    }
                                }
                            }
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(10)
                            .background(theme.subtleColor, in: RoundedRectangle(cornerRadius: theme.radiusMD))
                            .overlay(
                                RoundedRectangle(cornerRadius: theme.radiusMD)
                                    .strokeBorder(theme.borderColor, lineWidth: max(0.7, theme.borderWidth * 0.7))
                            )
                        }
                        .buttonStyle(.plain)
                        .padding(.bottom, index == props.entries.count - 1 ? 0 : 10)
                    }
                }
            }
        }
        .padding(theme.cardPadding)
        .holmThemedCard(theme: theme, radius: theme.radiusMD)
        .sheet(item: $previewEntry) { entry in
            let data = entry.attachmentId.flatMap { id in
                fullImageLoader?(id) ?? thumbnailLoader?(id)
            }
            HolmMediaLightboxView(
                title: entry.title,
                dateLabel: entry.dateLabel,
                imageData: data,
                onDismiss: { previewEntry = nil }
            )
        }
    }
}
