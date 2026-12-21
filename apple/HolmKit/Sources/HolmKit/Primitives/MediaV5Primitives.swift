import Foundation
import HolmCoreFFI
import SwiftUI

#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

// MARK: - Pure Helpers & Models (v0.5.0 WS-E)

/// Edge proximity classification for inward bubble flipping (`ImagePinboard`, INV-11).
public enum PinEdgePlacement: Sendable, Equatable {
    case flipRight // x < 0.15 -> anchor callout leading edge inside
    case centered
    case flipLeft  // x > 0.85 -> anchor callout trailing edge inside
}

/// Pure, unit-testable math and lookup helpers for WS-E media primitives.
public enum MediaV5Math {
    public static let edgeLeftThreshold: Double = 0.15
    public static let edgeRightThreshold: Double = 0.85

    public static func clampUnit(_ value: Double) -> Double {
        guard value.isFinite else { return 0.5 }
        return min(max(value, 0.0), 1.0)
    }

    public static func classifyPinEdge(xNorm: Double) -> PinEdgePlacement {
        let x = clampUnit(xNorm)
        if x < edgeLeftThreshold { return .flipRight }
        if x > edgeRightThreshold { return .flipLeft }
        return .centered
    }

    /// Strict INV-11 primary key resolver: `_id` -> `record_id` -> `id`.
    public static func resolveRecordId(from fields: [String: String], fallback: String = "") -> String {
        for key in ["_id", "record_id", "id"] {
            if let value = fields[key]?.trimmingCharacters(in: .whitespacesAndNewlines), !value.isEmpty {
                return value
            }
        }
        return fallback
    }

    public static func clampSplitRatio(_ ratio: Double) -> Double {
        guard ratio.isFinite else { return 0.5 }
        return min(max(ratio, 0.05), 0.95)
    }

    /// Resolves the selectable attachment ID for a `ComparePairItemModel` in dual-record mode.
    public static func dualRecordAttachmentId(_ item: ComparePairItemModel) -> String? {
        item.afterAttachmentId ?? item.beforeAttachmentId
    }
}

/// Single spatial pin rendered inside `HolmImagePinboardView`.
public struct PinboardPinModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let recordId: String
    public let label: String
    public let note: String?
    public let xNorm: Double
    public let yNorm: Double
    public let tone: SemanticTone?
    public let onTap: ActionInvocation?

    public var id: String { recordId }

    public init(
        recordId: String,
        label: String,
        note: String? = nil,
        xNorm: Double,
        yNorm: Double,
        tone: SemanticTone? = nil,
        onTap: ActionInvocation? = nil
    ) {
        self.recordId = recordId
        self.label = label
        self.note = note?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == true ? nil : note
        self.xNorm = MediaV5Math.clampUnit(xNorm)
        self.yNorm = MediaV5Math.clampUnit(yNorm)
        self.tone = tone
        self.onTap = onTap
    }

    public init(ffi: FfiPinboardPin) {
        self.init(
            recordId: ffi.recordId,
            label: ffi.label,
            note: ffi.note,
            xNorm: ffi.xNorm,
            yNorm: ffi.yNorm,
            tone: ffi.tone.map(LiveHolmEngineClient.mapTone),
            onTap: ffi.onTap.map(LiveHolmEngineClient.mapActionBinding)
        )
    }
}

/// Pure props mirroring `FlatNodeKind::ImagePinboard`.
public struct ImagePinboardProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let baseAttachmentId: String?
    public let pins: [PinboardPinModel]
    public let onPinAdd: ActionInvocation?

    public init(
        title: String? = nil,
        baseAttachmentId: String? = nil,
        pins: [PinboardPinModel],
        onPinAdd: ActionInvocation? = nil
    ) {
        self.title = title
        self.baseAttachmentId = baseAttachmentId
        self.pins = pins
        self.onPinAdd = onPinAdd
    }
}

/// Single frame rendered inside `HolmFilmstripView`.
public struct FilmstripItemModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let recordId: String
    public let attachmentId: String?
    public let dateLabel: String
    public let caption: String?
    public let hasThumb: Bool
    public let onTap: ActionInvocation?

    public var id: String { recordId }

    public init(
        recordId: String,
        attachmentId: String?,
        dateLabel: String,
        caption: String? = nil,
        hasThumb: Bool = false,
        onTap: ActionInvocation? = nil
    ) {
        self.recordId = recordId
        self.attachmentId = attachmentId
        self.dateLabel = dateLabel
        self.caption = caption?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty == true ? nil : caption
        self.hasThumb = hasThumb
        self.onTap = onTap
    }

    public init(ffi: FfiFilmstripItem) {
        self.init(
            recordId: ffi.recordId,
            attachmentId: ffi.attachmentId,
            dateLabel: ffi.dateLabel,
            caption: ffi.caption,
            hasThumb: ffi.hasThumb,
            onTap: ffi.onTap.map(LiveHolmEngineClient.mapActionBinding)
        )
    }
}

/// Pure props mirroring `FlatNodeKind::Filmstrip`.
public struct FilmstripProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let tone: SemanticTone?
    public let items: [FilmstripItemModel]

    public init(title: String? = nil, tone: SemanticTone? = nil, items: [FilmstripItemModel]) {
        self.title = title
        self.tone = tone
        self.items = items
    }
}

/// Single before/after comparison pair or selectable record entry.
public struct ComparePairItemModel: Identifiable, Sendable, Equatable, Hashable, Codable {
    public let recordId: String
    public let beforeAttachmentId: String?
    public let afterAttachmentId: String?
    public let dateLabel: String?
    public let title: String?

    public var id: String { recordId }

    public init(
        recordId: String,
        beforeAttachmentId: String? = nil,
        afterAttachmentId: String? = nil,
        dateLabel: String? = nil,
        title: String? = nil
    ) {
        self.recordId = recordId
        self.beforeAttachmentId = beforeAttachmentId
        self.afterAttachmentId = afterAttachmentId
        self.dateLabel = dateLabel
        self.title = title
    }

    public init(ffi: FfiComparePairItem) {
        self.init(
            recordId: ffi.recordId,
            beforeAttachmentId: ffi.beforeAttachmentId,
            afterAttachmentId: ffi.afterAttachmentId,
            dateLabel: ffi.dateLabel,
            title: ffi.title
        )
    }
}

/// Pure props mirroring `FlatNodeKind::CompareSlider`.
public struct CompareSliderProps: Sendable, Equatable, Hashable, Codable {
    public let title: String?
    public let beforeLabel: String?
    public let afterLabel: String?
    public let allowExportCard: Bool
    public let dualRecordMode: Bool
    public let pairs: [ComparePairItemModel]

    public init(
        title: String? = nil,
        beforeLabel: String? = nil,
        afterLabel: String? = nil,
        allowExportCard: Bool = false,
        dualRecordMode: Bool = false,
        pairs: [ComparePairItemModel]
    ) {
        self.title = title
        self.beforeLabel = beforeLabel
        self.afterLabel = afterLabel
        self.allowExportCard = allowExportCard
        self.dualRecordMode = dualRecordMode
        self.pairs = pairs
    }
}

// MARK: - Shared INV-11 Safe Image Box

private func decodePlatformImage(_ data: Data?) -> Image? {
    guard let data, !data.isEmpty else { return nil }
    #if canImport(UIKit)
    guard let ui = UIImage(data: data) else { return nil }
    return Image(uiImage: ui)
    #elseif canImport(AppKit)
    guard let ns = NSImage(data: data) else { return nil }
    return Image(nsImage: ns)
    #else
    return nil
    #endif
}

private var missingDeviceOnlyLabel: String {
    HolmKitL10n.isEnglish() ? "Stored on original device only" : "仅保存在原设备"
}

// MARK: - ImagePinboard View

/// Normalized `[0, 1]` spatial annotation board with edge-aware bubble flipping (INV-11).
public struct HolmImagePinboardView: View {
    public let props: ImagePinboardProps
    public let accentColor: Color
    public let isPreviewMode: Bool
    public let imageLoader: ((String) -> Data?)?
    public let onPinTap: ((PinboardPinModel) -> Void)?
    public let onPinAdd: ((Double, Double) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var selectedPinId: String?

    public init(
        props: ImagePinboardProps,
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        imageLoader: ((String) -> Data?)? = nil,
        onPinTap: ((PinboardPinModel) -> Void)? = nil,
        onPinAdd: ((Double, Double) -> Void)? = nil
    ) {
        self.props = props
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.imageLoader = imageLoader
        self.onPinTap = onPinTap
        self.onPinAdd = onPinAdd
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    public var body: some View {
        let baseData = props.baseAttachmentId.flatMap { imageLoader?($0) }
        let baseImage = decodePlatformImage(baseData)
        let corner = RoundedRectangle(cornerRadius: theme.radiusMD, style: .continuous)

        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(props.title ?? (HolmKitL10n.isEnglish() ? "Pinboard" : "图钉标注板"))
                    .font(.headline)
                    .foregroundStyle(.primary)
                Spacer()
                Text(HolmKitL10n.isEnglish() ? "\(props.pins.count) pins" : "\(props.pins.count) 个标记")
                    .font(.caption)
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }

            // INV-11 hard contract: Color.clear.frame(maxWidth: .infinity).aspectRatio().overlay().clipped().clipShape()
            Color.clear
                .frame(maxWidth: .infinity)
                .aspectRatio(4 / 3, contentMode: .fit)
                .overlay {
                    if let baseImage {
                        baseImage
                            .resizable()
                            .scaledToFill()
                    } else {
                        ZStack {
                            Color.primary.opacity(0.05)
                            VStack(spacing: 6) {
                                Image(systemName: "photo")
                                    .font(.title2)
                                    .foregroundStyle(.secondary)
                                Text(missingDeviceOnlyLabel)
                                    .font(.caption)
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
                .overlay {
                    GeometryReader { geo in
                        ZStack(alignment: .topLeading) {
                            Color.clear
                                .contentShape(Rectangle())
                                .onTapGesture { location in
                                    guard !isPreviewMode, geo.size.width > 0, geo.size.height > 0 else { return }
                                    if selectedPinId != nil {
                                        selectedPinId = nil
                                        return
                                    }
                                    let xNorm = MediaV5Math.clampUnit(Double(location.x / geo.size.width))
                                    let yNorm = MediaV5Math.clampUnit(Double(location.y / geo.size.height))
                                    onPinAdd?(xNorm, yNorm)
                                }

                            ForEach(Array(props.pins.enumerated()), id: \.element.id) { idx, pin in
                                pinMarker(pin: pin, index: idx, size: geo.size)
                            }
                        }
                    }
                }
                .clipped()
                .clipShape(corner)
                .overlay(corner.strokeBorder(Color.primary.opacity(0.12), lineWidth: 1))
        }
        .padding(14)
        .holmThemedCard(theme: theme)
    }

    @ViewBuilder
    private func pinMarker(pin: PinboardPinModel, index: Int, size: CGSize) -> some View {
        let px = size.width * CGFloat(pin.xNorm)
        let py = size.height * CGFloat(pin.yNorm)
        let edge = MediaV5Math.classifyPinEdge(xNorm: pin.xNorm)
        let isSelected = selectedPinId == pin.recordId
        let tint = DesignTokens.toneColor(pin.tone ?? .accent, accent: accentColor)

        ZStack {
            Button {
                guard !isPreviewMode else { return }
                HolmReducedMotion.perform(.easeOut(duration: 0.16), reduceMotion: reduceMotion) {
                    selectedPinId = isSelected ? nil : pin.recordId
                }
                onPinTap?(pin)
            } label: {
                Text("\(index + 1)")
                    .font(.system(size: 11, weight: .bold))
                    .monospacedDigit()
                    .foregroundStyle(.white)
                    .frame(width: 24, height: 24)
                    .background(Circle().fill(tint))
                    .overlay(Circle().strokeBorder(.white, lineWidth: 2))
                    .shadow(color: .black.opacity(0.22), radius: 3, y: 1)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(pin.label)
            .position(x: px, y: py)

            if isSelected {
                pinCalloutBubble(pin: pin)
                    .position(
                        x: bubbleX(pinX: px, containerWidth: size.width, edge: edge),
                        y: max(28, py - 34)
                    )
            }
        }
    }

    private func bubbleX(pinX: CGFloat, containerWidth: CGFloat, edge: PinEdgePlacement) -> CGFloat {
        let halfBubble: CGFloat = 72
        let raw: CGFloat
        switch edge {
        case .flipRight:
            raw = pinX + halfBubble - 12
        case .flipLeft:
            raw = pinX - halfBubble + 12
        case .centered:
            raw = pinX
        }
        guard containerWidth > halfBubble * 2 else { return containerWidth / 2 }
        return min(max(raw, halfBubble + 6), containerWidth - halfBubble - 6)
    }

    private func pinCalloutBubble(pin: PinboardPinModel) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(pin.label)
                .font(.caption.weight(.semibold))
                .foregroundStyle(.primary)
                .lineLimit(1)
            if let note = pin.note, !note.isEmpty {
                Text(note)
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
                    .lineLimit(2)
            }
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 5)
        .frame(maxWidth: 152, alignment: .leading)
        .background(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .fill(.regularMaterial)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 8, style: .continuous)
                .strokeBorder(Color.primary.opacity(0.14), lineWidth: 1)
        )
        .shadow(color: .black.opacity(0.12), radius: 5, y: 2)
    }
}

// MARK: - Filmstrip View

/// Date-sorted horizontal photo filmstrip with smooth scrolling and `onTap` navigation.
public struct HolmFilmstripView: View {
    public let props: FilmstripProps
    public let accentColor: Color
    public let isPreviewMode: Bool
    public let thumbnailLoader: ((String) -> Data?)?
    public let fullImageLoader: ((String) -> Data?)?
    public let onTapItem: ((FilmstripItemModel) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @State private var activeLightboxIndex: Int?

    public init(
        props: FilmstripProps,
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        thumbnailLoader: ((String) -> Data?)? = nil,
        fullImageLoader: ((String) -> Data?)? = nil,
        onTapItem: ((FilmstripItemModel) -> Void)? = nil
    ) {
        self.props = props
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.thumbnailLoader = thumbnailLoader
        self.fullImageLoader = fullImageLoader
        self.onTapItem = onTapItem
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private struct LightboxToken: Identifiable {
        let id: Int
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(props.title ?? (HolmKitL10n.isEnglish() ? "Filmstrip" : "时间胶片"))
                    .font(.headline)
                    .foregroundStyle(.primary)
                Spacer()
                Text(HolmKitL10n.isEnglish() ? "\(props.items.count) frames" : "\(props.items.count) 帧")
                    .font(.caption)
                    .monospacedDigit()
                    .foregroundStyle(.secondary)
            }

            if props.items.isEmpty {
                VStack(spacing: 6) {
                    Image(systemName: "film")
                        .font(.title2)
                        .foregroundStyle(.secondary)
                    Text(HolmKitL10n.isEnglish() ? "No timeline photos yet" : "暂无时间胶片照片")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity)
                .padding(.vertical, 20)
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    LazyHStack(spacing: 10) {
                        ForEach(Array(props.items.enumerated()), id: \.element.id) { idx, item in
                            filmstripCard(item, index: idx)
                        }
                    }
                    .padding(.vertical, 2)
                }
            }
        }
        .padding(14)
        .holmThemedCard(theme: theme)
        .sheet(item: Binding(
            get: { activeLightboxIndex.map(LightboxToken.init) },
            set: { activeLightboxIndex = $0?.id }
        )) { token in
            let lbItems = props.items.map { item in
                let data = item.attachmentId.flatMap { fullImageLoader?($0) ?? thumbnailLoader?($0) }
                return LightboxMediaItem(id: item.recordId, title: item.caption, dateLabel: item.dateLabel, imageData: data)
            }
            HolmLightboxView(
                items: lbItems,
                initialIndex: token.id,
                einkMode: themeSpec.style == .einkMono,
                onDismiss: { activeLightboxIndex = nil }
            )
        }
    }

    private func filmstripCard(_ item: FilmstripItemModel, index: Int) -> some View {
        let thumbData = item.attachmentId.flatMap { thumbnailLoader?($0) }
        let thumbImage = decodePlatformImage(thumbData)
        let cardCorner = RoundedRectangle(cornerRadius: theme.radiusSM, style: .continuous)

        return Button {
            guard !isPreviewMode else { return }
            if let onTapItem {
                onTapItem(item)
            } else {
                activeLightboxIndex = index
            }
        } label: {
            VStack(alignment: .leading, spacing: 0) {
                // INV-11 hard contract
                Color.clear
                    .frame(maxWidth: .infinity)
                    .aspectRatio(4 / 3, contentMode: .fit)
                    .overlay {
                        if let thumbImage {
                            thumbImage
                                .resizable()
                                .scaledToFill()
                        } else {
                            ZStack {
                                Color.primary.opacity(0.05)
                                VStack(spacing: 4) {
                                    Image(systemName: "photo")
                                        .font(.body)
                                        .foregroundStyle(.secondary)
                                    Text(missingDeviceOnlyLabel)
                                        .font(.system(size: 9))
                                        .foregroundStyle(.secondary)
                                        .multilineTextAlignment(.center)
                                        .padding(.horizontal, 4)
                                }
                            }
                        }
                    }
                    .clipped()
                    .clipShape(cardCorner)

                VStack(alignment: .leading, spacing: 2) {
                    if !item.dateLabel.isEmpty {
                        Text(item.dateLabel)
                            .font(.system(size: 10, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    if let caption = item.caption, !caption.isEmpty {
                        Text(caption)
                            .font(.caption.weight(.medium))
                            .foregroundStyle(.primary)
                            .lineLimit(1)
                    }
                }
                .padding(.top, 6)
            }
            .frame(width: 156, alignment: .leading)
        }
        .buttonStyle(.plain)
    }
}

// MARK: - CompareSlider View

/// Before/after comparison slider supporting both single-record pair mode and dual-record self-pick mode,
/// plus pure-pixel metadata-free PNG card export.
public struct HolmCompareSliderView: View {
    public let props: CompareSliderProps
    public let accentColor: Color
    public let isPreviewMode: Bool
    public let imageLoader: ((String) -> Data?)?
    public let onExportPng: ((Data) -> Void)?

    @Environment(\.holmThemeSpec) private var themeSpec
    @Environment(\.colorScheme) private var colorScheme
    @State private var splitRatio: Double = 0.5
    @State private var beforeIndex: Int = 0
    @State private var afterIndex: Int = 0
    @State private var exportStatusText: String?

    public init(
        props: CompareSliderProps,
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        imageLoader: ((String) -> Data?)? = nil,
        onExportPng: ((Data) -> Void)? = nil
    ) {
        self.props = props
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.imageLoader = imageLoader
        self.onExportPng = onExportPng
        _afterIndex = State(initialValue: max(0, props.pairs.count - 1))
    }

    private var theme: HolmResolvedTheme {
        DesignTokens.resolveTheme(themeSpec, isDark: colorScheme == .dark)
    }

    private var activeBeforeId: String? {
        guard !props.pairs.isEmpty else { return nil }
        let idx = min(max(beforeIndex, 0), props.pairs.count - 1)
        if props.dualRecordMode {
            return MediaV5Math.dualRecordAttachmentId(props.pairs[idx])
        }
        return props.pairs[idx].beforeAttachmentId
    }

    private var activeAfterId: String? {
        guard !props.pairs.isEmpty else { return nil }
        let idx = min(max(afterIndex, 0), props.pairs.count - 1)
        if props.dualRecordMode {
            return MediaV5Math.dualRecordAttachmentId(props.pairs[idx])
        }
        return props.pairs[idx].afterAttachmentId
    }

    public var body: some View {
        let beforeData = activeBeforeId.flatMap { imageLoader?($0) }
        let afterData = activeAfterId.flatMap { imageLoader?($0) }
        let beforeLabel = props.beforeLabel ?? (HolmKitL10n.isEnglish() ? "Before" : "之前")
        let afterLabel = props.afterLabel ?? (HolmKitL10n.isEnglish() ? "After" : "之后")
        let corner = RoundedRectangle(cornerRadius: theme.radiusMD, style: .continuous)

        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(props.title ?? (HolmKitL10n.isEnglish() ? "Before & After" : "前后对比"))
                    .font(.headline)
                    .foregroundStyle(.primary)
                Spacer()
                if props.allowExportCard && !isPreviewMode {
                    Button {
                        exportComparisonPng(
                            beforeData: beforeData,
                            afterData: afterData,
                            beforeLabel: beforeLabel,
                            afterLabel: afterLabel
                        )
                    } label: {
                        Label(
                            HolmKitL10n.isEnglish() ? "Export PNG" : "导出对比图",
                            systemImage: "square.and.arrow.up"
                        )
                        .font(.caption.weight(.medium))
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                }
            }

            if props.dualRecordMode && props.pairs.count >= 2 {
                HStack(spacing: 10) {
                    pairPicker(label: beforeLabel, selection: $beforeIndex)
                    pairPicker(label: afterLabel, selection: $afterIndex)
                }
            }

            // INV-11 hard contract: Color.clear.frame(maxWidth: .infinity).aspectRatio().overlay().clipped().clipShape()
            Color.clear
                .frame(maxWidth: .infinity)
                .aspectRatio(4 / 3, contentMode: .fit)
                .overlay {
                    compareLayer(data: afterData, fallbackTitle: afterLabel)
                }
                .overlay {
                    GeometryReader { geo in
                        let splitX = geo.size.width * CGFloat(splitRatio)
                        ZStack(alignment: .topLeading) {
                            compareLayer(data: beforeData, fallbackTitle: beforeLabel)
                                .mask(alignment: .leading) {
                                    Rectangle().frame(width: max(0, splitX))
                                }

                            Rectangle()
                                .fill(.white.opacity(0.95))
                                .frame(width: 2)
                                .shadow(color: .black.opacity(0.25), radius: 2)
                                .position(x: splitX, y: geo.size.height / 2)

                            Circle()
                                .fill(.white)
                                .frame(width: 30, height: 30)
                                .overlay {
                                    Image(systemName: "arrow.left.and.right")
                                        .font(.system(size: 11, weight: .bold))
                                        .foregroundStyle(.black.opacity(0.85))
                                }
                                .shadow(color: .black.opacity(0.25), radius: 4, y: 1)
                                .position(x: splitX, y: geo.size.height / 2)
                        }
                        .contentShape(Rectangle())
                        .gesture(
                            DragGesture(minimumDistance: 0)
                                .onChanged { value in
                                    guard geo.size.width > 0 else { return }
                                    splitRatio = MediaV5Math.clampSplitRatio(Double(value.location.x / geo.size.width))
                                }
                        )
                    }
                }
                .clipped()
                .overlay(alignment: .top) {
                    // Place corner badges on the outer unclipped container so right-side labels never clip (Visual-P1-2).
                    GeometryReader { badgeGeo in
                        let maxPillW = max(48, badgeGeo.size.width * 0.44)
                        HStack(alignment: .top, spacing: 8) {
                            pillTag(beforeLabel)
                                .frame(maxWidth: maxPillW, alignment: .leading)
                            Spacer(minLength: 8)
                            pillTag(afterLabel)
                                .frame(maxWidth: maxPillW, alignment: .trailing)
                        }
                        .padding(10)
                    }
                    .allowsHitTesting(false)
                }
                .clipShape(corner)
                .overlay(corner.strokeBorder(Color.primary.opacity(0.12), lineWidth: 1))
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(props.title ?? (HolmKitL10n.isEnglish() ? "Before and after slider" : "前后对比滑块"))
                .accessibilityValue("\(Int((splitRatio * 100).rounded()))%")
                .accessibilityAdjustableAction { direction in
                    switch direction {
                    case .increment: splitRatio = MediaV5Math.clampSplitRatio(splitRatio + 0.05)
                    case .decrement: splitRatio = MediaV5Math.clampSplitRatio(splitRatio - 0.05)
                    @unknown default: break
                    }
                }

            if let exportStatusText {
                Text(exportStatusText)
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
        .padding(14)
        .holmThemedCard(theme: theme)
    }

    private func compareLayer(data: Data?, fallbackTitle: String) -> some View {
        Group {
            if let image = decodePlatformImage(data) {
                image
                    .resizable()
                    .scaledToFill()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ZStack {
                    Color.primary.opacity(0.06)
                    VStack(spacing: 6) {
                        Image(systemName: "photo")
                            .font(.title3)
                            .foregroundStyle(.secondary)
                        Text(missingDeviceOnlyLabel)
                            .font(.caption)
                            .foregroundStyle(.secondary)
                        Text(fallbackTitle)
                            .font(.system(size: 10, weight: .medium))
                            .foregroundStyle(.tertiary)
                    }
                }
            }
        }
    }

    private func pillTag(_ text: String) -> some View {
        Text(text)
            .font(.system(size: 11, weight: .semibold))
            .foregroundStyle(.white)
            .lineLimit(1)
            .truncationMode(.tail)
            .padding(.horizontal, 8)
            .padding(.vertical, 3)
            .background(Capsule().fill(Color.black.opacity(0.62)))
    }

    private func pairPicker(label: String, selection: Binding<Int>) -> some View {
        HStack(spacing: 4) {
            Text(label)
                .font(.caption)
                .foregroundStyle(.secondary)
            Picker(label, selection: selection) {
                ForEach(Array(props.pairs.enumerated()), id: \.offset) { idx, item in
                    let title = item.dateLabel ?? item.title ?? "#\(idx + 1)"
                    Text(title).tag(idx)
                }
            }
            .labelsHidden()
            .controlSize(.small)
        }
    }

    private func exportComparisonPng(
        beforeData: Data?,
        afterData: Data?,
        beforeLabel: String,
        afterLabel: String
    ) {
        do {
            let png = try CompareCardExporter.renderPurePixelPng(
                beforeData: beforeData,
                afterData: afterData,
                beforeLabel: beforeLabel,
                afterLabel: afterLabel,
                splitRatio: splitRatio
            )
            onExportPng?(png)
            exportStatusText = HolmKitL10n.isEnglish()
                ? "Exported pure-pixel PNG (zero location/camera metadata)."
                : "已生成纯像素对比 PNG（不含位置与相机元数据）。"
        } catch {
            exportStatusText = error.localizedDescription
        }
    }
}
