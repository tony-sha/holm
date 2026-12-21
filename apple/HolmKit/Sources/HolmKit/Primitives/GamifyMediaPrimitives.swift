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

// MARK: - StampGrid View

/// Tactile stamp-wall check-in grid with current & longest streak badges.
public struct HolmStampGridView: View {
    public let props: StampGridProps
    public let accentColor: Color
    public let isPreviewMode: Bool
    public let onStamp: ((StampGridCellModel) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @State private var recentlyStampedDate: String?

    public init(
        props: StampGridProps,
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        onStamp: ((StampGridCellModel) -> Void)? = nil
    ) {
        self.props = props
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.onStamp = onStamp
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private var stampedCount: Int {
        props.cells.filter(\.stamped).count
    }

    private var effectiveTint: Color {
        DesignTokens.toneColor(props.tone ?? .accent, accent: accentColor)
    }

    private let columns = [GridItem(.adaptive(minimum: 48, maximum: 68), spacing: 8)]

    public var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(alignment: .center, spacing: 8) {
                Text(props.title ?? (HolmKitL10n.isEnglish() ? "Stamp Wall" : "印章打卡墙"))
                    .font(.headline)
                    .foregroundStyle(.primary)
                Spacer()
                HStack(spacing: 6) {
                    streakBadge(
                        text: HolmKitL10n.isEnglish()
                            ? "Streak \(props.currentStreak)d"
                            : "连击 \(props.currentStreak) 天",
                        tint: .green
                    )
                    streakBadge(
                        text: "\(stampedCount)/\(props.targetCount)",
                        tint: effectiveTint
                    )
                }
            }

            if props.longestStreak > 0 {
                Text(
                    HolmKitL10n.isEnglish()
                        ? "Best streak: \(props.longestStreak) days · Tap an empty tile to stamp"
                        : "最长连续 \(props.longestStreak) 天 · 点击空白格立即盖章"
                )
                .font(.caption)
                .foregroundStyle(.secondary)
            }

            LazyVGrid(columns: columns, spacing: 8) {
                ForEach(props.cells) { cell in
                    stampCellButton(cell)
                }
            }
        }
        .padding(14)
        .holmThemedCard(theme: theme)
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

    private func stampCellButton(_ cell: StampGridCellModel) -> some View {
        let isJustStamped = recentlyStampedDate == cell.dateIso
        return Button {
            guard !isPreviewMode, !cell.stamped else { return }
            withAnimation(.spring(response: 0.28, dampingFraction: 0.55)) {
                recentlyStampedDate = cell.dateIso
            }
            onStamp?(cell)
        } label: {
            VStack(spacing: 2) {
                if cell.stamped || isJustStamped {
                    Image(systemName: props.stampIcon)
                        .font(.system(size: 13, weight: .semibold))
                        .symbolRenderingMode(.hierarchical)
                        .foregroundStyle(effectiveTint)
                        .rotationEffect(.degrees(isJustStamped ? -8 : 0))
                        .scaleEffect(isJustStamped ? 1.15 : 1.0)
                } else {
                    Image(systemName: "plus")
                        .font(.system(size: 10, weight: .medium))
                        .foregroundStyle(.tertiary)
                }
                Text(cell.label)
                    .font(.system(size: 9, weight: .medium, design: .monospaced))
                    .foregroundStyle(cell.stamped ? effectiveTint : .secondary)
                    .lineLimit(1)
                    .minimumScaleFactor(0.8)
            }
            .padding(.vertical, 6)
            .padding(.horizontal, 2)
            .frame(maxWidth: .infinity, minHeight: 46)
            .background(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(cell.stamped ? effectiveTint.opacity(0.14) : Color.primary.opacity(0.02))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .strokeBorder(
                        cell.stamped ? effectiveTint.opacity(0.6) : Color.primary.opacity(0.14),
                        style: StrokeStyle(lineWidth: cell.stamped ? 1.4 : 1, dash: cell.stamped ? [] : [4, 3])
                    )
            )
        }
        .buttonStyle(.plain)
        .accessibilityLabel(
            cell.stamped
                ? (HolmKitL10n.isEnglish() ? "\(cell.dateIso) stamped" : "\(cell.dateIso) 已盖章")
                : (HolmKitL10n.isEnglish() ? "Stamp \(cell.dateIso)" : "给 \(cell.dateIso) 盖章")
        )
    }
}

// MARK: - RandomPicker View

/// Playful wheel or blind-box randomizer with crisp reveal animation and optional `onPick` action.
public struct HolmRandomPickerView: View {
    public let props: RandomPickerProps
    public let accentColor: Color
    public let isPreviewMode: Bool
    public let onPick: ((PickerCandidateModel) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @State private var isSpinning = false
    @State private var selectedCandidate: PickerCandidateModel?
    @State private var spinStep = 0
    @State private var spinTask: Task<Void, Never>?

    public init(
        props: RandomPickerProps,
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        onPick: ((PickerCandidateModel) -> Void)? = nil
    ) {
        self.props = props
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.onPick = onPick
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private var effectiveTint: Color {
        DesignTokens.toneColor(props.tone ?? .accent, accent: accentColor)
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
                Spacer()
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

            ZStack {
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(effectiveTint.opacity(selectedCandidate != nil ? 0.14 : 0.06))
                    .overlay(
                        RoundedRectangle(cornerRadius: 14, style: .continuous)
                            .strokeBorder(effectiveTint.opacity(selectedCandidate != nil ? 0.55 : 0.18), lineWidth: 1.2)
                    )
                HStack(spacing: 10) {
                    Image(systemName: props.style == .blindBox ? "shippingbox.fill" : "sparkles")
                        .font(.title3)
                        .foregroundStyle(effectiveTint)
                        .rotationEffect(.degrees(isSpinning ? 16 : 0))
                    Text(previewHighlightLabel)
                        .font(.title3.weight(.semibold))
                        .foregroundStyle(.primary)
                        .lineLimit(2)
                        .multilineTextAlignment(.center)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 20)
            }
            .animation(.spring(response: 0.25, dampingFraction: 0.72), value: selectedCandidate)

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
                    .foregroundStyle(.white)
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

    private func triggerDraw() {
        guard !isPreviewMode, !isSpinning, !props.candidates.isEmpty else { return }
        let finalChoice = props.candidates.randomElement()!
        isSpinning = true
        spinTask?.cancel()
        spinTask = Task { @MainActor in
            for tick in 0..<8 {
                if Task.isCancelled { return }
                spinStep = tick
                try? await Task.sleep(for: .milliseconds(55 + tick * 18))
            }
            withAnimation(.spring(response: 0.34, dampingFraction: 0.68)) {
                selectedCandidate = finalChoice
                isSpinning = false
            }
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
        onAddPhoto: (() -> Void)? = nil
    ) {
        self.props = props
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.thumbnailLoader = thumbnailLoader
        self.fullImageLoader = fullImageLoader
        self.onTapItem = onTapItem
        self.onAddPhoto = onAddPhoto
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private var gridColumns: [GridItem] {
        Array(repeating: GridItem(.flexible(), spacing: 10), count: props.columns)
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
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
