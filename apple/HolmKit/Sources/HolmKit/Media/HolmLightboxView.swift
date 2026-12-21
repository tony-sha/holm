import Foundation
import SwiftUI

#if canImport(UIKit)
import UIKit
#elseif canImport(AppKit)
import AppKit
#endif

/// Single image item displayed in `HolmLightboxView`.
public struct LightboxMediaItem: Identifiable, Sendable, Equatable {
    public let id: String
    public let title: String?
    public let dateLabel: String?
    public let imageData: Data?

    public init(
        id: String,
        title: String? = nil,
        dateLabel: String? = nil,
        imageData: Data?
    ) {
        self.id = id
        self.title = title
        self.dateLabel = dateLabel
        self.imageData = imageData
    }
}

/// Pure, testable zoom/pan clamping math for `HolmLightboxView` (TC-V050-29).
public enum LightboxGestureMath {
    public static let minScale: CGFloat = 1.0
    public static let maxScale: CGFloat = 3.0
    public static let doubleTapZoomScale: CGFloat = 2.5

    public static func clampScale(_ scale: CGFloat) -> CGFloat {
        guard scale.isFinite else { return minScale }
        return min(max(scale, minScale), maxScale)
    }

    /// Clamps pan offset so the zoomed image never flies outside its viewport bounds.
    public static func clampOffset(
        _ offset: CGSize,
        scale: CGFloat,
        containerSize: CGSize
    ) -> CGSize {
        let clampedScale = clampScale(scale)
        guard clampedScale > minScale, containerSize.width > 0, containerSize.height > 0 else {
            return .zero
        }
        let maxX = (containerSize.width * (clampedScale - 1.0)) / 2.0
        let maxY = (containerSize.height * (clampedScale - 1.0)) / 2.0
        let dx = offset.width.isFinite ? min(max(offset.width, -maxX), maxX) : 0
        let dy = offset.height.isFinite ? min(max(offset.height, -maxY), maxY) : 0
        return CGSize(width: dx, height: dy)
    }

    /// Computes next valid index on swipe or arrow navigation.
    public static func stepIndex(_ current: Int, delta: Int, count: Int) -> Int {
        guard count > 0 else { return 0 }
        return min(max(current + delta, 0), count - 1)
    }
}

/// Upgraded v0.5.0 gesture-driven large image viewer with:
/// - Pinch zoom up to `3×` and double-tap zoom toggle
/// - Viewport-clamped pan drag when zoomed
/// - Horizontal swipe & `←`/`→` keyboard image switching
/// - `Esc` dismiss
/// - Soft ambient gradient background extracted locally from the active image
/// - Respects `HolmReducedMotion` and `eink_mono` grayscale degradation
public struct HolmLightboxView: View {
    public let items: [LightboxMediaItem]
    public let defaultAccentHex: String
    public let einkMode: Bool
    public let onDismiss: () -> Void

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var currentIndex: Int
    @State private var scale: CGFloat = 1.0
    @State private var gestureBaseScale: CGFloat = 1.0
    @State private var offset: CGSize = .zero
    @State private var gestureBaseOffset: CGSize = .zero
    @State private var swipeDragX: CGFloat = 0
    @State private var ambientPalette: AmbientPalette?

    public init(
        items: [LightboxMediaItem],
        initialIndex: Int = 0,
        defaultAccentHex: String = AmbientColorExtractor.safeDefaultAccentHex,
        einkMode: Bool = false,
        onDismiss: @escaping () -> Void
    ) {
        self.items = items
        self.defaultAccentHex = defaultAccentHex
        self.einkMode = einkMode
        self.onDismiss = onDismiss
        let clampedStart = items.isEmpty ? 0 : min(max(initialIndex, 0), items.count - 1)
        _currentIndex = State(initialValue: clampedStart)
    }

    private var activeItem: LightboxMediaItem? {
        guard items.indices.contains(currentIndex) else { return nil }
        return items[currentIndex]
    }

    private var backgroundGradient: LinearGradient {
        let palette = ambientPalette
        if einkMode {
            let tint = palette?.surfaceTintColor ?? Color(.sRGB, white: 0.94, opacity: 1)
            return LinearGradient(
                colors: [tint, Color(.sRGB, white: 0.88, opacity: 1)],
                startPoint: .topLeading,
                endPoint: .bottomTrailing
            )
        }
        let accent = palette?.accentColor ?? AmbientColorExtractor.color(fromHex: defaultAccentHex) ?? .black
        return LinearGradient(
            colors: [accent.opacity(0.42), Color.black.opacity(0.92)],
            startPoint: .topLeading,
            endPoint: .bottomTrailing
        )
    }

    public var body: some View {
        NavigationStack {
            GeometryReader { proxy in
                ZStack {
                    backgroundGradient
                        .ignoresSafeArea()
                        .animation(
                            HolmReducedMotion.gentleAnimation(.easeInOut(duration: 0.28), reduceMotion: reduceMotion),
                            value: currentIndex
                        )

                    if let item = activeItem,
                       let data = item.imageData,
                       let image = decodeSwiftUIImage(data) {
                        image
                            .resizable()
                            .aspectRatio(contentMode: .fit)
                            .frame(width: proxy.size.width, height: proxy.size.height)
                            .scaleEffect(scale)
                            .offset(
                                x: offset.width + (scale <= 1.01 ? swipeDragX : 0),
                                y: offset.height
                            )
                            .clipped()
                            .contentShape(Rectangle())
                            .gesture(makeCombinedGesture(containerSize: proxy.size))
                            .onTapGesture(count: 2) {
                                toggleDoubleTapZoom(containerSize: proxy.size)
                            }
                            .accessibilityLabel(item.title ?? (HolmKitL10n.isEnglish() ? "Photo" : "照片"))
                    } else {
                        missingImagePlaceholder
                    }

                    if items.count > 1 {
                        navigationOverlay
                    }
                }
            }
            .navigationTitle(navigationTitleText)
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(HolmKitL10n.isEnglish() ? "Close" : "关闭", action: onDismiss)
                        .keyboardShortcut(.escape, modifiers: [])
                }
                if scale > 1.01 {
                    ToolbarItem(placement: .primaryAction) {
                        Button("\(Int((scale * 100).rounded()))%") {
                            resetTransform()
                        }
                        .monospacedDigit()
                    }
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 280, minHeight: 280)
        #endif
        .focusable()
        .onKeyPress(.escape) {
            onDismiss()
            return .handled
        }
        .onKeyPress(.leftArrow) {
            goToPrevious()
            return .handled
        }
        .onKeyPress(.rightArrow) {
            goToNext()
            return .handled
        }
        .onAppear { refreshAmbientColor() }
        .onChange(of: currentIndex) { _, _ in
            resetTransform()
            refreshAmbientColor()
        }
    }

    private var navigationTitleText: String {
        guard let item = activeItem else {
            return HolmKitL10n.isEnglish() ? "Photo" : "查看照片"
        }
        let base = item.title?.trimmingCharacters(in: .whitespacesAndNewlines)
        let title = (base?.isEmpty == false) ? base! : (HolmKitL10n.isEnglish() ? "Photo" : "查看照片")
        if items.count > 1 {
            return "\(title) (\(currentIndex + 1)/\(items.count))"
        }
        return title
    }

    private var missingImagePlaceholder: some View {
        VStack(spacing: 10) {
            Image(systemName: "photo")
                .font(.largeTitle)
                .foregroundStyle(einkMode ? Color.primary.opacity(0.6) : .white.opacity(0.65))
            Text(HolmKitL10n.isEnglish() ? "Stored on original device only" : "仅保存在原设备")
                .font(.subheadline)
                .foregroundStyle(einkMode ? Color.primary.opacity(0.75) : .white.opacity(0.8))
        }
    }

    private var navigationOverlay: some View {
        HStack {
            if currentIndex > 0 {
                Button {
                    goToPrevious()
                } label: {
                    Image(systemName: "chevron.left.circle.fill")
                        .font(.title)
                        .foregroundStyle(einkMode ? Color.primary : .white.opacity(0.85))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(HolmKitL10n.isEnglish() ? "Previous photo" : "上一张")
                .padding(.leading, 12)
            }
            Spacer()
            if currentIndex + 1 < items.count {
                Button {
                    goToNext()
                } label: {
                    Image(systemName: "chevron.right.circle.fill")
                        .font(.title)
                        .foregroundStyle(einkMode ? Color.primary : .white.opacity(0.85))
                }
                .buttonStyle(.plain)
                .accessibilityLabel(HolmKitL10n.isEnglish() ? "Next photo" : "下一张")
                .padding(.trailing, 12)
            }
        }
    }

    private func makeCombinedGesture(containerSize: CGSize) -> some Gesture {
        let magnify = MagnifyGesture()
            .onChanged { value in
                let nextScale = LightboxGestureMath.clampScale(gestureBaseScale * value.magnification)
                scale = nextScale
                offset = LightboxGestureMath.clampOffset(offset, scale: nextScale, containerSize: containerSize)
            }
            .onEnded { _ in
                gestureBaseScale = scale
                if scale <= 1.01 {
                    resetTransform()
                } else {
                    offset = LightboxGestureMath.clampOffset(offset, scale: scale, containerSize: containerSize)
                    gestureBaseOffset = offset
                }
            }

        let drag = DragGesture(minimumDistance: 6)
            .onChanged { value in
                if scale > 1.01 {
                    let proposed = CGSize(
                        width: gestureBaseOffset.width + value.translation.width,
                        height: gestureBaseOffset.height + value.translation.height
                    )
                    offset = LightboxGestureMath.clampOffset(proposed, scale: scale, containerSize: containerSize)
                } else {
                    swipeDragX = value.translation.width
                }
            }
            .onEnded { value in
                if scale > 1.01 {
                    offset = LightboxGestureMath.clampOffset(offset, scale: scale, containerSize: containerSize)
                    gestureBaseOffset = offset
                } else {
                    let threshold: CGFloat = 64
                    if value.translation.width < -threshold {
                        goToNext()
                    } else if value.translation.width > threshold {
                        goToPrevious()
                    }
                    HolmReducedMotion.perform(.easeOut(duration: 0.18), reduceMotion: reduceMotion) {
                        swipeDragX = 0
                    }
                }
            }

        return SimultaneousGesture(magnify, drag)
    }

    private func toggleDoubleTapZoom(containerSize: CGSize) {
        HolmReducedMotion.perform(.spring(response: 0.28, dampingFraction: 0.82), reduceMotion: reduceMotion) {
            if scale > 1.1 {
                scale = 1.0
                gestureBaseScale = 1.0
                offset = .zero
                gestureBaseOffset = .zero
            } else {
                scale = LightboxGestureMath.doubleTapZoomScale
                gestureBaseScale = scale
                offset = LightboxGestureMath.clampOffset(offset, scale: scale, containerSize: containerSize)
                gestureBaseOffset = offset
            }
        }
    }

    private func resetTransform() {
        HolmReducedMotion.perform(.easeOut(duration: 0.18), reduceMotion: reduceMotion) {
            scale = 1.0
            gestureBaseScale = 1.0
            offset = .zero
            gestureBaseOffset = .zero
            swipeDragX = 0
        }
    }

    private func goToPrevious() {
        let next = LightboxGestureMath.stepIndex(currentIndex, delta: -1, count: items.count)
        guard next != currentIndex else { return }
        HolmReducedMotion.perform(.easeInOut(duration: 0.2), reduceMotion: reduceMotion) {
            currentIndex = next
        }
    }

    private func goToNext() {
        let next = LightboxGestureMath.stepIndex(currentIndex, delta: 1, count: items.count)
        guard next != currentIndex else { return }
        HolmReducedMotion.perform(.easeInOut(duration: 0.2), reduceMotion: reduceMotion) {
            currentIndex = next
        }
    }

    private func refreshAmbientColor() {
        guard let data = activeItem?.imageData, !data.isEmpty else {
            ambientPalette = AmbientColorExtractor.extract(
                rgba32x32: [],
                defaultAccentHex: defaultAccentHex,
                einkMode: einkMode
            )
            return
        }
        ambientPalette = AmbientColorExtractor.extract(
            fromImageData: data,
            defaultAccentHex: defaultAccentHex,
            einkMode: einkMode
        )
    }

    private func decodeSwiftUIImage(_ data: Data) -> Image? {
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
}
