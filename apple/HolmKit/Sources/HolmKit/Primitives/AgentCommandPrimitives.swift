import Foundation
import SwiftUI
#if os(macOS)
import AppKit
#elseif canImport(UIKit)
import UIKit
#endif

// MARK: - Design Palette Helpers (Nordic Pine + Warm Porcelain / Dark Forest Slate)

private enum CommandPalette {
    static func surface(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#111513").color : HolmRGB(hex: "#F6F7F2").color
    }

    static func card(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#1A211E").color : Color.white
    }

    static func subtle(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#222B27").color : HolmRGB(hex: "#ECEFE8").color
    }

    static func border(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#2E3A34").color : HolmRGB(hex: "#D9DFD6").color
    }

    static func ink(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#EAF1ED").color : HolmRGB(hex: "#152623").color
    }

    static func inkSecondary(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#9BB0A7").color : HolmRGB(hex: "#4C615C").color
    }

    static func pine(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#4FB89C").color : HolmRGB(hex: "#15584D").color
    }

    static func pineSoft(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#4FB89C").color.opacity(0.16) : HolmRGB(hex: "#15584D").color.opacity(0.10)
    }

    static func positive(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#58C89B").color : HolmRGB(hex: "#1A7A56").color
    }

    static func warning(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#F0B96B").color : HolmRGB(hex: "#B56A0F").color
    }

    static func danger(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#EF7E74").color : HolmRGB(hex: "#C0392B").color
    }

    static func idle(isDark: Bool) -> Color {
        isDark ? HolmRGB(hex: "#73867E").color : HolmRGB(hex: "#84948E").color
    }
}

// MARK: - Strict Safe Local Image Loader for ArtifactCanvas

public enum HolmSafeLocalImageLoader {
    public static let maxImageBytes: Int = 16 * 1024 * 1024
    private static let allowedExtensions: Set<String> = ["png", "jpg", "jpeg", "webp"]

    /// Validates canonical symlink-resolved path and loads image data ONLY when:
    /// - regular file (not directory/FIFO/socket)
    /// - extension in `.png | .jpg | .jpeg | .webp`
    /// - size `<= 16 MiB`
    /// - canonical path strictly inside one of the allowed roots:
    ///   active Holm DB parent dir, `/var/tmp/holm-qa/`, `/private/var/tmp/holm-qa/`,
    ///   `/tmp/holm-*`, `/private/tmp/holm-*`, or `NSTemporaryDirectory()`.
    public static func validatedFileURL(
        for rawPath: String,
        allowedRoots: [URL] = defaultAllowedRoots()
    ) -> URL? {
        let trimmed = rawPath.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, trimmed.utf8.count <= 512, trimmed.hasPrefix("/") else {
            return nil
        }
        guard !trimmed.contains("..") else { return nil }
        let lower = trimmed.lowercased()
        for scheme in ["http://", "https://", "file://", "data:"] {
            if lower.contains(scheme) { return nil }
        }
        let ext = (trimmed as NSString).pathExtension.lowercased()
        guard allowedExtensions.contains(ext) else { return nil }

        let candidate = URL(fileURLWithPath: trimmed).resolvingSymlinksInPath().standardizedFileURL
        let resolvedExt = candidate.pathExtension.lowercased()
        guard allowedExtensions.contains(resolvedExt) else { return nil }

        let resolvedPath = candidate.path
        let fm = FileManager.default
        let isInsideAllowed = allowedRoots.contains { root in
            let rootPath = root.resolvingSymlinksInPath().standardizedFileURL.path
            let prefix = rootPath.hasSuffix("/") ? rootPath : rootPath + "/"
            return resolvedPath.hasPrefix(prefix)
        }
        guard isInsideAllowed else { return nil }

        guard let attrs = try? fm.attributesOfItem(atPath: resolvedPath),
              (attrs[.type] as? FileAttributeType) == .typeRegular,
              let size = attrs[.size] as? NSNumber,
              size.intValue > 0,
              size.intValue <= maxImageBytes else {
            return nil
        }
        return candidate
    }

    public static func defaultAllowedRoots(activeDbParent: URL? = nil) -> [URL] {
        var roots: [URL] = [
            URL(fileURLWithPath: "/var/tmp/holm-qa", isDirectory: true),
            URL(fileURLWithPath: "/private/var/tmp/holm-qa", isDirectory: true),
            FileManager.default.temporaryDirectory,
            URL(fileURLWithPath: NSTemporaryDirectory(), isDirectory: true),
        ]
        if let activeDbParent {
            roots.append(activeDbParent)
        }
        if ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] != nil,
           let envDir = ProcessInfo.processInfo.environment["HOLM_ITEM161_QA_OUT_DIR"],
           !envDir.isEmpty {
            roots.append(URL(fileURLWithPath: envDir, isDirectory: true))
        }
        return roots
    }

    public static func loadData(
        localPath: String?,
        attachmentId: String?,
        attachmentLoader: ((String) -> Data?)? = nil,
        allowedRoots: [URL] = defaultAllowedRoots()
    ) -> Data? {
        if let attachmentId, let attachmentLoader, let data = attachmentLoader(attachmentId),
           data.count <= maxImageBytes {
            return data
        }
        guard let localPath,
              let safeURL = validatedFileURL(for: localPath, allowedRoots: allowedRoots),
              let data = try? Data(contentsOf: safeURL, options: [.mappedIfSafe]),
              data.count <= maxImageBytes else {
            return nil
        }
        return data
    }

    #if os(macOS)
    public static func loadPlatformImage(
        localPath: String?,
        attachmentId: String?,
        allowedRoots: [URL] = defaultAllowedRoots()
    ) -> NSImage? {
        guard let data = loadData(localPath: localPath, attachmentId: attachmentId, allowedRoots: allowedRoots) else {
            return nil
        }
        return NSImage(data: data)
    }
    #elseif canImport(UIKit)
    public static func loadPlatformImage(
        localPath: String?,
        attachmentId: String?,
        allowedRoots: [URL] = defaultAllowedRoots()
    ) -> UIImage? {
        guard let data = loadData(localPath: localPath, attachmentId: attachmentId, allowedRoots: allowedRoots) else {
            return nil
        }
        return UIImage(data: data)
    }
    #endif
}

// MARK: - 1. HolmArtifactCanvasView (`artifact_canvas`)

public struct HolmArtifactCanvasView: View {
    public let props: ArtifactCanvasProps
    public let irNodeId: String?
    public let context: RenderContext?
    public let sectionId: String
    public let annotations: [McpPanelAnnotation]
    public let onAddAnnotation: ((McpPanelAnnotation) -> Void)?
    public let onRemoveAnnotation: ((McpPanelAnnotation) -> Void)?
    public let allowedImageRoots: [URL]
    public let initialCompareRatio: Double
    public let initialActiveIndex: Int
    public let explicitIsEnglish: Bool?

    @Environment(\.colorScheme) private var colorScheme
    @State private var activeIndex: Int
    @State private var compareRatio: Double
    @State private var pendingPin: (x: Double, y: Double, targetId: String)?
    @State private var draftNote: String = ""

    public init(
        props: ArtifactCanvasProps,
        irNodeId: String? = nil,
        context: RenderContext? = nil,
        sectionId: String = "artifact_canvas",
        annotations: [McpPanelAnnotation] = [],
        onAddAnnotation: ((McpPanelAnnotation) -> Void)? = nil,
        onRemoveAnnotation: ((McpPanelAnnotation) -> Void)? = nil,
        allowedImageRoots: [URL] = HolmSafeLocalImageLoader.defaultAllowedRoots(),
        initialCompareRatio: Double = 0.5,
        initialActiveIndex: Int = 0,
        isEnglish: Bool? = nil
    ) {
        self.props = props
        self.irNodeId = irNodeId
        self.context = context
        self.sectionId = sectionId
        self.annotations = annotations
        self.onAddAnnotation = onAddAnnotation
        self.onRemoveAnnotation = onRemoveAnnotation
        self.allowedImageRoots = allowedImageRoots
        self.initialCompareRatio = min(max(0.05, initialCompareRatio), 0.95)
        self.initialActiveIndex = initialActiveIndex
        self.explicitIsEnglish = isEnglish
        self._activeIndex = State(initialValue: initialActiveIndex)
        self._compareRatio = State(initialValue: min(max(0.05, initialCompareRatio), 0.95))
    }

    private var isDark: Bool { colorScheme == .dark }
    private var isEnglish: Bool { explicitIsEnglish ?? HolmKitL10n.isEnglish() }

    private var currentItem: ArtifactCanvasItem? {
        guard !props.items.isEmpty else { return nil }
        let idx = min(max(0, activeIndex), props.items.count - 1)
        return props.items[idx]
    }

    private var itemPins: [McpPanelAnnotation] {
        guard let item = currentItem else { return [] }
        return annotations.filter { $0.sectionId == sectionId && $0.targetType == "point" && $0.targetId == item.id }
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let irNodeId, let context {
                HolmAiModuleHeaderBar(
                    title: props.title ?? (isEnglish ? "Visual Verification" : "视觉核验画布"),
                    irNodeId: irNodeId,
                    context: context
                )
            } else {
                headerRow
            }

            if props.items.count > 1 {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(Array(props.items.enumerated()), id: \.element.id) { idx, item in
                            Button {
                                activeIndex = idx
                                pendingPin = nil
                            } label: {
                                Text(item.label)
                                    .font(.caption.weight(idx == activeIndex ? .semibold : .medium))
                                    .foregroundStyle(idx == activeIndex ? Color.white : CommandPalette.ink(isDark: isDark))
                                    .padding(.horizontal, 10)
                                    .padding(.vertical, 5)
                                    .background(
                                        idx == activeIndex
                                            ? CommandPalette.pine(isDark: isDark)
                                            : CommandPalette.subtle(isDark: isDark),
                                        in: Capsule()
                                    )
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }

            if let item = currentItem {
                canvasStage(for: item)

                if let caption = item.caption, !caption.isEmpty {
                    Text(caption)
                        .font(.caption)
                        .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                }
            } else {
                Text(props.emptyMessage ?? (isEnglish ? "No visual artifacts" : "暂无视觉产物"))
                    .font(.callout)
                    .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                    .frame(maxWidth: .infinity, minHeight: 80)
                    .background(CommandPalette.subtle(isDark: isDark), in: RoundedRectangle(cornerRadius: 10))
            }

            if let pending = pendingPin, onAddAnnotation != nil {
                pinComposer(pending: pending)
            }

            if !itemPins.isEmpty {
                pinChipsRow
            }

            if !props.checks.isEmpty {
                checksRow
            }
        }
        .padding(14)
        .background(CommandPalette.card(isDark: isDark), in: RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(CommandPalette.border(isDark: isDark), lineWidth: 1)
        )
    }

    private var headerRow: some View {
        HStack(spacing: 8) {
            Text(props.title ?? (isEnglish ? "Visual Verification" : "视觉核验画布"))
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(CommandPalette.ink(isDark: isDark))
            Text(modeBadgeLabel)
                .font(.caption2.weight(.semibold))
                .foregroundStyle(CommandPalette.pine(isDark: isDark))
                .padding(.horizontal, 7)
                .padding(.vertical, 2)
                .background(CommandPalette.pineSoft(isDark: isDark), in: Capsule())
            Spacer()
            if props.allowPinAnnotations && onAddAnnotation != nil {
                Text(isEnglish ? "Click image to pin" : "点击画面添加标注")
                    .font(.caption2)
                    .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
            }
        }
    }

    private var modeBadgeLabel: String {
        switch props.mode.lowercased() {
        case "compare": return isEnglish ? "Compare" : "对比"
        case "gallery": return isEnglish ? "Gallery" : "画廊"
        default: return isEnglish ? "Preview" : "预览"
        }
    }

    @ViewBuilder
    private func canvasStage(for item: ArtifactCanvasItem) -> some View {
        let afterImage = HolmSafeLocalImageLoader.loadPlatformImage(
            localPath: item.localImagePath,
            attachmentId: item.attachmentId,
            allowedRoots: allowedImageRoots
        )
        let beforeImage = HolmSafeLocalImageLoader.loadPlatformImage(
            localPath: item.beforeLocalImagePath,
            attachmentId: item.beforeAttachmentId,
            allowedRoots: allowedImageRoots
        )
        let isCompare = props.mode.lowercased() == "compare" && beforeImage != nil && afterImage != nil

        ZStack {
            RoundedRectangle(cornerRadius: 10)
                .fill(CommandPalette.subtle(isDark: isDark))

            if let after = afterImage {
                GeometryReader { geo in
                    let imgSize = platformImageSize(after)
                    let fitRect = aspectFitRect(content: imgSize, in: geo.size)

                    ZStack(alignment: .topLeading) {
                        if isCompare, let before = beforeImage {
                            // Right side shows After (full layer); left clipped side reveals Before.
                            imageView(after)
                                .frame(width: fitRect.width, height: fitRect.height)
                                .position(x: fitRect.midX, y: fitRect.midY)

                            imageView(before)
                                .frame(width: fitRect.width, height: fitRect.height)
                                .mask(alignment: .leading) {
                                    Rectangle()
                                        .frame(width: fitRect.width * compareRatio, height: fitRect.height)
                                }
                                .position(x: fitRect.midX, y: fitRect.midY)

                            let dividerX = fitRect.minX + fitRect.width * compareRatio
                            Rectangle()
                                .fill(Color.white.opacity(0.95))
                                .frame(width: 2, height: fitRect.height)
                                .shadow(color: .black.opacity(0.35), radius: 2)
                                .position(x: dividerX, y: fitRect.midY)

                            Circle()
                                .fill(CommandPalette.pine(isDark: isDark))
                                .frame(width: 22, height: 22)
                                .overlay(
                                    Image(systemName: "arrow.left.and.right")
                                        .font(.system(size: 10, weight: .bold))
                                        .foregroundStyle(.white)
                                )
                                .shadow(color: .black.opacity(0.25), radius: 3, y: 1)
                                .position(x: dividerX, y: fitRect.midY)
                                .gesture(
                                    DragGesture(minimumDistance: 0)
                                        .onChanged { value in
                                            let ratio = (value.location.x - fitRect.minX) / max(1, fitRect.width)
                                            compareRatio = min(max(0.05, ratio), 0.95)
                                        }
                                )

                            HStack {
                                Text(item.beforeLabel ?? (isEnglish ? "Before" : "修改前"))
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(.white)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(.black.opacity(0.55), in: Capsule())
                                Spacer()
                                Text(item.afterLabel ?? (isEnglish ? "After" : "修改后"))
                                    .font(.caption2.weight(.semibold))
                                    .foregroundStyle(.white)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 2)
                                    .background(.black.opacity(0.55), in: Capsule())
                            }
                            .padding(.horizontal, 8)
                            .frame(width: fitRect.width)
                            .position(x: fitRect.midX, y: fitRect.minY + 18)
                        } else {
                            imageView(after)
                                .frame(width: fitRect.width, height: fitRect.height)
                                .position(x: fitRect.midX, y: fitRect.midY)
                        }

                        // Pin overlay inside exact aspect-fit image rect
                        ForEach(Array(itemPins.enumerated()), id: \.element.id) { idx, pin in
                            let px = fitRect.minX + fitRect.width * (pin.x ?? 0.5)
                            let py = fitRect.minY + fitRect.height * (pin.y ?? 0.5)
                            pinMarker(number: idx + 1)
                                .position(x: px, y: py)
                        }

                        if let pending = pendingPin, pending.targetId == item.id {
                            let px = fitRect.minX + fitRect.width * pending.x
                            let py = fitRect.minY + fitRect.height * pending.y
                            pinMarker(number: itemPins.count + 1, isPending: true)
                                .position(x: px, y: py)
                        }
                    }
                    .contentShape(Rectangle())
                    .gesture(
                        SpatialTapGesture()
                            .onEnded { event in
                                guard props.allowPinAnnotations, onAddAnnotation != nil else { return }
                                guard fitRect.contains(event.location) else { return }
                                let nx = Double((event.location.x - fitRect.minX) / max(1, fitRect.width))
                                let ny = Double((event.location.y - fitRect.minY) / max(1, fitRect.height))
                                pendingPin = (
                                    x: min(max(0.0, nx), 1.0),
                                    y: min(max(0.0, ny), 1.0),
                                    targetId: item.id
                                )
                                draftNote = ""
                            }
                    )
                }
                .frame(height: 240)
                .clipShape(RoundedRectangle(cornerRadius: 10))
            } else {
                VStack(spacing: 6) {
                    Image(systemName: "photo.badge.exclamationmark")
                        .font(.title3)
                        .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                    Text(isEnglish ? "Local image unavailable or outside allowed folder" : "本地图片不可用或超出允许目录")
                        .font(.caption)
                        .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                }
                .frame(maxWidth: .infinity, minHeight: 140)
            }
        }
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(CommandPalette.border(isDark: isDark), lineWidth: 1)
        )
    }

    private func pinMarker(number: Int, isPending: Bool = false) -> some View {
        ZStack {
            Circle()
                .fill(isPending ? CommandPalette.warning(isDark: isDark) : CommandPalette.pine(isDark: isDark))
                .frame(width: 22, height: 22)
                .shadow(color: .black.opacity(0.28), radius: 3, y: 1)
            Circle()
                .strokeBorder(Color.white, lineWidth: 2)
                .frame(width: 22, height: 22)
            Text("\(number)")
                .font(.system(size: 11, weight: .bold).monospacedDigit())
                .foregroundStyle(.white)
        }
    }

    private func pinComposer(pending: (x: Double, y: Double, targetId: String)) -> some View {
        HStack(spacing: 8) {
            Text(String(format: "#%d (%.0f%%, %.0f%%)", itemPins.count + 1, pending.x * 100, pending.y * 100))
                .font(.caption2.weight(.semibold).monospacedDigit())
                .foregroundStyle(CommandPalette.pine(isDark: isDark))
            TextField(isEnglish ? "Add pin note..." : "输入标注说明…", text: $draftNote)
                .textFieldStyle(.roundedBorder)
                .font(.caption)
                .onSubmit { commitPendingPin(pending) }
            Button(isEnglish ? "Pin" : "保存") {
                commitPendingPin(pending)
            }
            .buttonStyle(.borderedProminent)
            .tint(CommandPalette.pine(isDark: isDark))
            .controlSize(.small)
            Button(isEnglish ? "Cancel" : "取消") {
                pendingPin = nil
                draftNote = ""
            }
            .buttonStyle(.plain)
            .font(.caption)
            .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
        }
        .padding(8)
        .background(CommandPalette.subtle(isDark: isDark), in: RoundedRectangle(cornerRadius: 8))
    }

    private func commitPendingPin(_ pending: (x: Double, y: Double, targetId: String)) {
        let note = String(draftNote.trimmingCharacters(in: .whitespacesAndNewlines).prefix(300))
        guard !note.isEmpty else { return }
        onAddAnnotation?(
            McpPanelAnnotation(
                sectionId: sectionId,
                targetType: "point",
                targetId: pending.targetId,
                x: pending.x,
                y: pending.y,
                note: note
            )
        )
        pendingPin = nil
        draftNote = ""
    }

    private var pinChipsRow: some View {
        VStack(alignment: .leading, spacing: 5) {
            ForEach(Array(itemPins.enumerated()), id: \.element.id) { idx, pin in
                HStack(spacing: 6) {
                    Text("\(idx + 1)")
                        .font(.system(size: 10, weight: .bold).monospacedDigit())
                        .foregroundStyle(.white)
                        .frame(width: 17, height: 17)
                        .background(CommandPalette.pine(isDark: isDark), in: Circle())
                    Text(String(format: "%.0f%%, %.0f%%", (pin.x ?? 0) * 100, (pin.y ?? 0) * 100))
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                    Text(pin.note)
                        .font(.caption)
                        .foregroundStyle(CommandPalette.ink(isDark: isDark))
                        .lineLimit(2)
                    Spacer()
                    if let onRemoveAnnotation {
                        Button {
                            onRemoveAnnotation(pin)
                        } label: {
                            Image(systemName: "xmark.circle.fill")
                                .font(.caption)
                                .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 8)
                .padding(.vertical, 5)
                .background(CommandPalette.subtle(isDark: isDark), in: RoundedRectangle(cornerRadius: 8))
            }
        }
    }

    private var checksRow: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(props.checks) { chk in
                    let (icon, color) = checkPresentation(chk.status)
                    HStack(spacing: 4) {
                        Image(systemName: icon)
                            .font(.system(size: 10, weight: .semibold))
                        Text(chk.label)
                            .font(.caption2.weight(.medium))
                        if let detail = chk.detail, !detail.isEmpty {
                            Text(detail)
                                .font(.caption2.monospacedDigit())
                                .opacity(0.8)
                        }
                    }
                    .foregroundStyle(color)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(color.opacity(0.12), in: Capsule())
                }
            }
        }
    }

    private func checkPresentation(_ status: String) -> (String, Color) {
        switch status.lowercased() {
        case "pass": return ("checkmark.circle.fill", CommandPalette.positive(isDark: isDark))
        case "warn": return ("exclamationmark.triangle.fill", CommandPalette.warning(isDark: isDark))
        case "fail": return ("xmark.octagon.fill", CommandPalette.danger(isDark: isDark))
        default: return ("clock.fill", CommandPalette.idle(isDark: isDark))
        }
    }

    private func aspectFitRect(content: CGSize, in container: CGSize) -> CGRect {
        guard content.width > 0, content.height > 0, container.width > 0, container.height > 0 else {
            return CGRect(origin: .zero, size: container)
        }
        let scale = min(container.width / content.width, container.height / content.height)
        let w = content.width * scale
        let h = content.height * scale
        return CGRect(x: (container.width - w) / 2, y: (container.height - h) / 2, width: w, height: h)
    }

    #if os(macOS)
    private func platformImageSize(_ img: NSImage) -> CGSize { img.size }
    private func imageView(_ img: NSImage) -> some View {
        Image(nsImage: img).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
    }
    #elseif canImport(UIKit)
    private func platformImageSize(_ img: UIImage) -> CGSize { img.size }
    private func imageView(_ img: UIImage) -> some View {
        Image(uiImage: img).resizable().interpolation(.high).aspectRatio(contentMode: .fit)
    }
    #endif
}

// MARK: - 2. HolmNodeGraphView (`node_graph`)

public struct HolmNodeGraphView: View {
    public let props: NodeGraphProps
    public let irNodeId: String?
    public let context: RenderContext?
    public let sectionId: String
    public let selectedNodeIds: Set<String>
    public let annotations: [McpPanelAnnotation]
    public let onToggleNodeSelection: ((String) -> Void)?
    public let onAddAnnotation: ((McpPanelAnnotation) -> Void)?
    public let initialInspectedNodeId: String?
    public let explicitIsEnglish: Bool?

    @Environment(\.colorScheme) private var colorScheme
    @State private var inspectedNodeId: String?
    @State private var nodeNoteDraft: String = ""

    public init(
        props: NodeGraphProps,
        irNodeId: String? = nil,
        context: RenderContext? = nil,
        sectionId: String = "node_graph",
        selectedNodeIds: Set<String> = [],
        annotations: [McpPanelAnnotation] = [],
        onToggleNodeSelection: ((String) -> Void)? = nil,
        onAddAnnotation: ((McpPanelAnnotation) -> Void)? = nil,
        initialInspectedNodeId: String? = nil,
        isEnglish: Bool? = nil
    ) {
        self.props = props
        self.irNodeId = irNodeId
        self.context = context
        self.sectionId = sectionId
        self.selectedNodeIds = selectedNodeIds
        self.annotations = annotations
        self.onToggleNodeSelection = onToggleNodeSelection
        self.onAddAnnotation = onAddAnnotation
        self.initialInspectedNodeId = initialInspectedNodeId
        self.explicitIsEnglish = isEnglish
        self._inspectedNodeId = State(initialValue: initialInspectedNodeId)
    }

    private var isDark: Bool { colorScheme == .dark }
    private var isEnglish: Bool { explicitIsEnglish ?? HolmKitL10n.isEnglish() }
    private var isTB: Bool { props.direction.lowercased() == "tb" }

    private var layoutInfo: (positions: [String: CGRect], canvasSize: CGSize) {
        let nodeW: CGFloat = 152
        let nodeH: CGFloat = 62
        let gapX: CGFloat = isTB ? 24 : 52
        let gapY: CGFloat = isTB ? 48 : 34
        let pad: CGFloat = 16
        let maxOrder = max(1, (props.nodes.map(\.orderInLayer).max() ?? 0) + 1)
        let layers = max(1, props.layerCount)
        let cols = isTB ? maxOrder : layers
        let rows = isTB ? layers : maxOrder
        let width = pad * 2 + CGFloat(cols) * nodeW + CGFloat(cols - 1) * gapX
        let height = pad * 2 + CGFloat(rows) * nodeH + CGFloat(rows - 1) * gapY
        var map: [String: CGRect] = [:]
        for n in props.nodes {
            let c = isTB ? n.orderInLayer : n.layer
            let r = isTB ? n.layer : n.orderInLayer
            let x = pad + CGFloat(c) * (nodeW + gapX)
            let y = pad + CGFloat(r) * (nodeH + gapY)
            map[n.id] = CGRect(x: x, y: y, width: nodeW, height: nodeH)
        }
        return (map, CGSize(width: max(320, width), height: max(120, height)))
    }

    private var inspectedNode: NodeGraphNode? {
        guard let id = inspectedNodeId else { return nil }
        return props.nodes.first { $0.id == id }
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let irNodeId, let context {
                HolmAiModuleHeaderBar(
                    title: props.title ?? (isEnglish ? "Topology" : "结构拓扑图"),
                    irNodeId: irNodeId,
                    context: context
                )
            } else {
                HStack {
                    Text(props.title ?? (isEnglish ? "Topology" : "结构拓扑图"))
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(CommandPalette.ink(isDark: isDark))
                    Text("\(props.layout.uppercased()) · \(props.direction.uppercased())")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(CommandPalette.pine(isDark: isDark))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(CommandPalette.pineSoft(isDark: isDark), in: Capsule())
                    Spacer()
                    Text(isEnglish ? "\(props.nodes.count) nodes" : "\(props.nodes.count) 节点")
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                }
            }

            if props.nodes.isEmpty {
                Text(props.emptyMessage ?? (isEnglish ? "No graph nodes" : "暂无拓扑节点"))
                    .font(.callout)
                    .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
            } else {
                let info = layoutInfo
                let graphContent = graphCanvasContent(info: info)
                ViewThatFits(in: .horizontal) {
                    graphContent
                    ScrollView([.horizontal], showsIndicators: false) {
                        graphContent
                    }
                }

                if let node = inspectedNode {
                    nodeInspector(node)
                }
            }
        }
        .padding(14)
        .background(CommandPalette.card(isDark: isDark), in: RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(CommandPalette.border(isDark: isDark), lineWidth: 1)
        )
    }

    private func edgeEndpoints(from: CGRect, to: CGRect, sameLayer: Bool) -> (start: CGPoint, end: CGPoint, vertical: Bool) {
        if sameLayer {
            if isTB {
                let goingRight = to.midX >= from.midX
                return (
                    CGPoint(x: goingRight ? from.maxX : from.minX, y: from.midY),
                    CGPoint(x: goingRight ? to.minX : to.maxX, y: to.midY),
                    false
                )
            } else {
                let goingDown = to.midY >= from.midY
                return (
                    CGPoint(x: from.midX, y: goingDown ? from.maxY : from.minY),
                    CGPoint(x: to.midX, y: goingDown ? to.minY : to.maxY),
                    true
                )
            }
        }
        return (
            isTB ? CGPoint(x: from.midX, y: from.maxY) : CGPoint(x: from.maxX, y: from.midY),
            isTB ? CGPoint(x: to.midX, y: to.minY) : CGPoint(x: to.minX, y: to.midY),
            isTB
        )
    }

    private func graphCanvasContent(info: (positions: [String: CGRect], canvasSize: CGSize)) -> some View {
        let layerById = Dictionary(uniqueKeysWithValues: props.nodes.map { ($0.id, $0.layer) })
        return ZStack(alignment: .topLeading) {
                        // Subtle dot grid + cubic Bézier edges + arrowheads + labels
                        Canvas { ctx, size in
                            let edgeColor = CommandPalette.inkSecondary(isDark: isDark).opacity(0.65)
                            for e in props.edges {
                                guard let fromRect = info.positions[e.from],
                                      let toRect = info.positions[e.to] else { continue }
                                let sameLayer = layerById[e.from] != nil && layerById[e.from] == layerById[e.to]
                                let ep = edgeEndpoints(from: fromRect, to: toRect, sameLayer: sameLayer)
                                let start = ep.start
                                let end = ep.end
                                var path = Path()
                                path.move(to: start)
                                if ep.vertical {
                                    let my = (start.y + end.y) / 2
                                    path.addCurve(to: end, control1: CGPoint(x: start.x, y: my), control2: CGPoint(x: end.x, y: my))
                                } else {
                                    let mx = (start.x + end.x) / 2
                                    path.addCurve(to: end, control1: CGPoint(x: mx, y: start.y), control2: CGPoint(x: mx, y: end.y))
                                }
                                let style = e.style.lowercased() == "dashed"
                                    ? StrokeStyle(lineWidth: 1.4, dash: [5, 4])
                                    : StrokeStyle(lineWidth: 1.4)
                                ctx.stroke(path, with: .color(edgeColor), style: style)

                                // Arrowhead
                                var arrow = Path()
                                let sz: CGFloat = 5
                                if ep.vertical {
                                    let dir: CGFloat = end.y >= start.y ? 1 : -1
                                    arrow.move(to: end)
                                    arrow.addLine(to: CGPoint(x: end.x - sz, y: end.y - dir * sz * 1.4))
                                    arrow.addLine(to: CGPoint(x: end.x + sz, y: end.y - dir * sz * 1.4))
                                } else {
                                    let dir: CGFloat = end.x >= start.x ? 1 : -1
                                    arrow.move(to: end)
                                    arrow.addLine(to: CGPoint(x: end.x - dir * sz * 1.4, y: end.y - sz))
                                    arrow.addLine(to: CGPoint(x: end.x - dir * sz * 1.4, y: end.y + sz))
                                }
                                arrow.closeSubpath()
                                ctx.fill(arrow, with: .color(edgeColor))
                            }
                        }
                        .frame(width: info.canvasSize.width, height: info.canvasSize.height)

                        ForEach(props.edges.indices, id: \.self) { idx in
                            let e = props.edges[idx]
                            if let lbl = e.label, !lbl.isEmpty,
                               let f = info.positions[e.from], let t = info.positions[e.to] {
                                let sameLayer = layerById[e.from] != nil && layerById[e.from] == layerById[e.to]
                                let ep = edgeEndpoints(from: f, to: t, sameLayer: sameLayer)
                                let mid = CGPoint(x: (ep.start.x + ep.end.x) / 2, y: (ep.start.y + ep.end.y) / 2)
                                Text(lbl)
                                    .font(.system(size: 9.5, weight: .medium))
                                    .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                                    .padding(.horizontal, 5)
                                    .padding(.vertical, 1)
                                    .background(CommandPalette.subtle(isDark: isDark), in: Capsule())
                                    .position(mid)
                            }
                        }

                        ForEach(props.nodes) { node in
                            if let rect = info.positions[node.id] {
                                nodeCard(node)
                                    .frame(width: rect.width, height: rect.height)
                                    .position(x: rect.midX, y: rect.midY)
                            }
                        }
        }
        .frame(width: info.canvasSize.width, height: info.canvasSize.height)
        .frame(maxWidth: .infinity, alignment: .center)
        .background(CommandPalette.subtle(isDark: isDark).opacity(0.65), in: RoundedRectangle(cornerRadius: 10))
    }

    private func nodeCard(_ node: NodeGraphNode) -> some View {
        let isSelected = selectedNodeIds.contains(node.id)
        let isInspected = inspectedNodeId == node.id
        let statusColor = nodeStatusColor(node.status)
        let noteCount = annotations.filter { $0.sectionId == sectionId && $0.targetType == "node" && $0.targetId == node.id }.count

        return Button {
            inspectedNodeId = (inspectedNodeId == node.id) ? nil : node.id
            nodeNoteDraft = ""
        } label: {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 5) {
                    Circle()
                        .fill(statusColor)
                        .frame(width: 7, height: 7)
                    Text(node.label)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(CommandPalette.ink(isDark: isDark))
                        .lineLimit(1)
                    Spacer(minLength: 2)
                    if noteCount > 0 {
                        Text("\(noteCount)")
                            .font(.system(size: 9, weight: .bold).monospacedDigit())
                            .foregroundStyle(.white)
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1)
                            .background(CommandPalette.pine(isDark: isDark), in: Capsule())
                    }
                }
                if let sub = node.subtitle, !sub.isEmpty {
                    Text(sub)
                        .font(.system(size: 10))
                        .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                        .lineLimit(1)
                }
                if !node.badges.isEmpty {
                    HStack(spacing: 3) {
                        ForEach(node.badges.prefix(2), id: \.self) { badge in
                            Text(badge)
                                .font(.system(size: 9, weight: .medium))
                                .foregroundStyle(CommandPalette.pine(isDark: isDark))
                                .padding(.horizontal, 4)
                                .padding(.vertical, 1)
                                .background(CommandPalette.pineSoft(isDark: isDark), in: RoundedRectangle(cornerRadius: 4))
                                .lineLimit(1)
                        }
                    }
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
            .background(
                isSelected ? CommandPalette.pineSoft(isDark: isDark) : CommandPalette.card(isDark: isDark),
                in: RoundedRectangle(cornerRadius: 9)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 9)
                    .strokeBorder(
                        (isSelected || isInspected) ? CommandPalette.pine(isDark: isDark) : CommandPalette.border(isDark: isDark),
                        lineWidth: (isSelected || isInspected) ? 1.8 : 1
                    )
            )
        }
        .buttonStyle(.plain)
    }

    private func nodeInspector(_ node: NodeGraphNode) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Circle().fill(nodeStatusColor(node.status)).frame(width: 8, height: 8)
                Text(node.label).font(.caption.weight(.semibold)).foregroundStyle(CommandPalette.ink(isDark: isDark))
                if let grp = node.group {
                    Text(grp).font(.caption2).foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                }
                Spacer()
                if props.selectable, let onToggleNodeSelection {
                    let selected = selectedNodeIds.contains(node.id)
                    Button {
                        onToggleNodeSelection(node.id)
                    } label: {
                        Label(
                            selected ? (isEnglish ? "Selected" : "已选中") : (isEnglish ? "Select" : "选中"),
                            systemImage: selected ? "checkmark.circle.fill" : "circle"
                        )
                        .font(.caption2.weight(.semibold))
                    }
                    .buttonStyle(.bordered)
                    .tint(CommandPalette.pine(isDark: isDark))
                    .controlSize(.mini)
                }
            }
            if let detail = node.detail, !detail.isEmpty {
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
            }
            if let onAddAnnotation {
                HStack(spacing: 6) {
                    TextField(isEnglish ? "Add note on this node..." : "添加节点备注…", text: $nodeNoteDraft)
                        .textFieldStyle(.roundedBorder)
                        .font(.caption)
                    Button(isEnglish ? "Note" : "记录") {
                        let note = String(nodeNoteDraft.trimmingCharacters(in: .whitespacesAndNewlines).prefix(300))
                        guard !note.isEmpty else { return }
                        onAddAnnotation(
                            McpPanelAnnotation(
                                sectionId: sectionId,
                                targetType: "node",
                                targetId: node.id,
                                x: nil,
                                y: nil,
                                note: note
                            )
                        )
                        nodeNoteDraft = ""
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(CommandPalette.pine(isDark: isDark))
                    .controlSize(.small)
                }
            }
        }
        .padding(10)
        .background(CommandPalette.subtle(isDark: isDark), in: RoundedRectangle(cornerRadius: 8))
    }

    private func nodeStatusColor(_ status: String) -> Color {
        switch status.lowercased() {
        case "healthy": return CommandPalette.positive(isDark: isDark)
        case "active": return CommandPalette.pine(isDark: isDark)
        case "warn": return CommandPalette.warning(isDark: isDark)
        case "error": return CommandPalette.danger(isDark: isDark)
        default: return CommandPalette.idle(isDark: isDark)
        }
    }
}

// MARK: - 3. HolmIntervalTrackView (`interval_track`)

public struct HolmIntervalTrackView: View {
    public let props: IntervalTrackProps
    public let irNodeId: String?
    public let context: RenderContext?
    public let sectionId: String
    public let annotations: [McpPanelAnnotation]
    public let onAddAnnotation: ((McpPanelAnnotation) -> Void)?
    public let initialInspectedSpanId: String?
    public let explicitIsEnglish: Bool?

    @Environment(\.colorScheme) private var colorScheme
    @State private var collapsedParentIds: Set<String> = []
    @State private var inspectedSpanId: String?
    @State private var spanNoteDraft: String = ""

    public init(
        props: IntervalTrackProps,
        irNodeId: String? = nil,
        context: RenderContext? = nil,
        sectionId: String = "interval_track",
        annotations: [McpPanelAnnotation] = [],
        onAddAnnotation: ((McpPanelAnnotation) -> Void)? = nil,
        initialInspectedSpanId: String? = nil,
        isEnglish: Bool? = nil
    ) {
        self.props = props
        self.irNodeId = irNodeId
        self.context = context
        self.sectionId = sectionId
        self.annotations = annotations
        self.onAddAnnotation = onAddAnnotation
        self.initialInspectedSpanId = initialInspectedSpanId
        self.explicitIsEnglish = isEnglish
        self._inspectedSpanId = State(initialValue: initialInspectedSpanId)
    }

    private var isDark: Bool { colorScheme == .dark }
    private var isEnglish: Bool { explicitIsEnglish ?? HolmKitL10n.isEnglish() }
    private var unit: String { props.unitLabel ?? "ms" }

    private var visibleEntries: [IntervalTrackEntry] {
        let byId = Dictionary(uniqueKeysWithValues: props.intervals.map { ($0.id, $0) })
        return props.intervals.filter { entry in
            var cur = entry.parentId
            var steps = 0
            while let pid = cur, steps < 12 {
                if collapsedParentIds.contains(pid) { return false }
                cur = byId[pid]?.parentId
                steps += 1
            }
            return true
        }
    }

    private var inspectedEntry: IntervalTrackEntry? {
        guard let id = inspectedSpanId else { return nil }
        return props.intervals.first { $0.id == id }
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let irNodeId, let context {
                HolmAiModuleHeaderBar(
                    title: props.title ?? (isEnglish ? "Timeline Track" : "时间泳道轨"),
                    irNodeId: irNodeId,
                    context: context
                )
            } else {
                HStack {
                    Text(props.title ?? (isEnglish ? "Timeline Track" : "时间泳道轨"))
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(CommandPalette.ink(isDark: isDark))
                    Text("\(props.mode.capitalized) · \(props.totalMs)\(unit)")
                        .font(.caption2.weight(.semibold).monospacedDigit())
                        .foregroundStyle(CommandPalette.pine(isDark: isDark))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(CommandPalette.pineSoft(isDark: isDark), in: Capsule())
                    Spacer()
                }
            }

            if props.intervals.isEmpty {
                Text(props.emptyMessage ?? (isEnglish ? "No intervals" : "暂无时间跨度"))
                    .font(.callout)
                    .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
            } else {
                // Ruler ticks
                HStack {
                    Spacer().frame(width: 158)
                    HStack {
                        Text("0\(unit)")
                        Spacer()
                        Text("\(props.totalMs / 2)\(unit)")
                        Spacer()
                        Text("\(props.totalMs)\(unit)")
                    }
                    .font(.system(size: 10).monospacedDigit())
                    .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                    Spacer().frame(width: 64)
                }

                VStack(spacing: 4) {
                    ForEach(visibleEntries) { entry in
                        spanRow(entry)
                    }
                }

                if let entry = inspectedEntry {
                    spanInspector(entry)
                }
            }
        }
        .padding(14)
        .background(CommandPalette.card(isDark: isDark), in: RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(CommandPalette.border(isDark: isDark), lineWidth: 1)
        )
    }

    private func spanRow(_ entry: IntervalTrackEntry) -> some View {
        let denom = Double(max(1, props.totalMs))
        let startFrac = min(max(0, Double(entry.startMs) / denom), 0.99)
        let widthFrac = min(max(0.015, Double(entry.durationMs) / denom), 1.0 - startFrac)
        let barColor = spanStatusColor(entry.status)
        let isInspected = inspectedSpanId == entry.id

        return HStack(spacing: 8) {
            HStack(spacing: 4) {
                if entry.hasChildren {
                    Button {
                        if collapsedParentIds.contains(entry.id) {
                            collapsedParentIds.remove(entry.id)
                        } else {
                            collapsedParentIds.insert(entry.id)
                        }
                    } label: {
                        Image(systemName: collapsedParentIds.contains(entry.id) ? "chevron.right" : "chevron.down")
                            .font(.system(size: 9, weight: .bold))
                            .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                            .frame(width: 14)
                    }
                    .buttonStyle(.plain)
                } else {
                    Spacer().frame(width: 14)
                }
                Text(entry.label)
                    .font(.caption.weight(entry.depth == 0 ? .semibold : .regular))
                    .foregroundStyle(CommandPalette.ink(isDark: isDark))
                    .lineLimit(1)
            }
            .padding(.leading, CGFloat(min(entry.depth, 4)) * 12)
            .frame(width: 150, alignment: .leading)

            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    RoundedRectangle(cornerRadius: 4)
                        .fill(CommandPalette.subtle(isDark: isDark))
                    // Subtle vertical gridlines at 25/50/75%
                    ForEach([0.25, 0.5, 0.75], id: \.self) { frac in
                        Rectangle()
                            .fill(CommandPalette.border(isDark: isDark).opacity(0.6))
                            .frame(width: 1)
                            .offset(x: geo.size.width * frac)
                    }
                    RoundedRectangle(cornerRadius: 3.5)
                        .fill(barColor)
                        .frame(width: max(4, geo.size.width * widthFrac), height: 12)
                        .offset(x: geo.size.width * startFrac)
                }
            }
            .frame(height: 18)

            Text(entry.metricBadge ?? "\(entry.durationMs)\(unit)")
                .font(.caption2.weight(.medium).monospacedDigit())
                .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                .frame(width: 56, alignment: .trailing)
        }
        .padding(.horizontal, 6)
        .padding(.vertical, 4)
        .background(
            isInspected ? CommandPalette.pineSoft(isDark: isDark) : Color.clear,
            in: RoundedRectangle(cornerRadius: 6)
        )
        .contentShape(Rectangle())
        .onTapGesture {
            inspectedSpanId = (inspectedSpanId == entry.id) ? nil : entry.id
            spanNoteDraft = ""
        }
    }

    private func spanInspector(_ entry: IntervalTrackEntry) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Circle().fill(spanStatusColor(entry.status)).frame(width: 7, height: 7)
                Text(entry.label).font(.caption.weight(.semibold)).foregroundStyle(CommandPalette.ink(isDark: isDark))
                Spacer()
                Text("+\(entry.startMs)\(unit) · \(entry.durationMs)\(unit)")
                    .font(.caption2.monospacedDigit())
                    .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
            }
            if let detail = entry.detail, !detail.isEmpty {
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
            }
            if let onAddAnnotation {
                HStack(spacing: 6) {
                    TextField(isEnglish ? "Flag or note this span..." : "标记或备注此耗时…", text: $spanNoteDraft)
                        .textFieldStyle(.roundedBorder)
                        .font(.caption)
                    Button(isEnglish ? "Flag" : "标记") {
                        let note = String(spanNoteDraft.trimmingCharacters(in: .whitespacesAndNewlines).prefix(300))
                        guard !note.isEmpty else { return }
                        onAddAnnotation(
                            McpPanelAnnotation(
                                sectionId: sectionId,
                                targetType: "span",
                                targetId: entry.id,
                                x: nil,
                                y: nil,
                                note: note
                            )
                        )
                        spanNoteDraft = ""
                    }
                    .buttonStyle(.borderedProminent)
                    .tint(CommandPalette.pine(isDark: isDark))
                    .controlSize(.small)
                }
            }
        }
        .padding(10)
        .background(CommandPalette.subtle(isDark: isDark), in: RoundedRectangle(cornerRadius: 8))
    }

    private func spanStatusColor(_ status: String) -> Color {
        switch status.lowercased() {
        case "warn": return CommandPalette.warning(isDark: isDark)
        case "error": return CommandPalette.danger(isDark: isDark)
        case "running": return CommandPalette.positive(isDark: isDark)
        default: return CommandPalette.pine(isDark: isDark)
        }
    }
}

// MARK: - 4. HolmChoiceCardsView (`choice_cards` Panel Section)

public struct HolmChoiceCardsView: View {
    public let title: String?
    public let spec: McpPanelChoiceCardsSpec
    public let selectedIds: Set<String>
    public let customText: String
    public let onToggleOption: (String) -> Void
    public let onCustomTextChanged: ((String) -> Void)?
    public let explicitIsEnglish: Bool?

    @Environment(\.colorScheme) private var colorScheme

    public init(
        title: String? = nil,
        spec: McpPanelChoiceCardsSpec,
        selectedIds: Set<String>,
        customText: String = "",
        onToggleOption: @escaping (String) -> Void,
        onCustomTextChanged: ((String) -> Void)? = nil,
        isEnglish: Bool? = nil
    ) {
        self.title = title
        self.spec = spec
        self.selectedIds = selectedIds
        self.customText = customText
        self.onToggleOption = onToggleOption
        self.onCustomTextChanged = onCustomTextChanged
        self.explicitIsEnglish = isEnglish
    }

    private var isDark: Bool { colorScheme == .dark }
    private var isEnglish: Bool { explicitIsEnglish ?? HolmKitL10n.isEnglish() }
    private var isMulti: Bool { spec.selectionMode?.lowercased() == "multi" }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text(title ?? (isEnglish ? "Options" : "方案选择"))
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(CommandPalette.ink(isDark: isDark))
                Text(isMulti ? (isEnglish ? "Multi-select" : "可多选") : (isEnglish ? "Single choice" : "单选"))
                    .font(.caption2.weight(.semibold))
                    .foregroundStyle(CommandPalette.pine(isDark: isDark))
                    .padding(.horizontal, 7)
                    .padding(.vertical, 2)
                    .background(CommandPalette.pineSoft(isDark: isDark), in: Capsule())
                Spacer()
            }

            if spec.options.count == 2 {
                HStack(alignment: .top, spacing: 10) {
                    ForEach(spec.options) { opt in
                        optionCard(opt)
                            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
            } else {
                let columns = spec.options.count >= 2
                    ? [GridItem(.adaptive(minimum: 220), spacing: 10, alignment: .top)]
                    : [GridItem(.flexible())]

                LazyVGrid(columns: columns, alignment: .leading, spacing: 10) {
                    ForEach(spec.options) { opt in
                        optionCard(opt)
                    }
                }
            }

            if spec.allowCustom {
                customIdeaCard
            }
        }
        .padding(14)
        .background(CommandPalette.card(isDark: isDark), in: RoundedRectangle(cornerRadius: 12))
        .overlay(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(CommandPalette.border(isDark: isDark), lineWidth: 1)
        )
    }

    private var customIdeaCard: some View {
        let customId = McpPanelChoiceCardsSpec.customOptionId
        let selected = selectedIds.contains(customId)
        let label = (spec.customLabel?.trimmingCharacters(in: .whitespacesAndNewlines)).flatMap { $0.isEmpty ? nil : $0 }
            ?? (isEnglish ? "Other / My own idea" : "其他 / 我的想法")
        let placeholder = (spec.customPlaceholder?.trimmingCharacters(in: .whitespacesAndNewlines)).flatMap { $0.isEmpty ? nil : $0 }
            ?? (isEnglish ? "Share your own idea, custom constraints, or alternative..." : "输入你自己的想法、补充约束或替代方案…")

        return VStack(alignment: .leading, spacing: 8) {
            Button {
                onToggleOption(customId)
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: selected ? (isMulti ? "checkmark.square.fill" : "largecircle.fill.circle") : (isMulti ? "square" : "circle"))
                        .font(.subheadline)
                        .foregroundStyle(selected ? CommandPalette.pine(isDark: isDark) : CommandPalette.inkSecondary(isDark: isDark))
                    Text(label)
                        .font(.callout.weight(.semibold))
                        .foregroundStyle(CommandPalette.ink(isDark: isDark))
                    Spacer(minLength: 4)
                    Text(isEnglish ? "Custom" : "自定义")
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(selected ? CommandPalette.pine(isDark: isDark) : CommandPalette.inkSecondary(isDark: isDark))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(
                            selected ? CommandPalette.pineSoft(isDark: isDark) : CommandPalette.subtle(isDark: isDark),
                            in: Capsule()
                        )
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            TextField(
                placeholder,
                text: Binding(
                    get: { customText },
                    set: { newValue in onCustomTextChanged?(newValue) }
                )
            )
            .textFieldStyle(.roundedBorder)
            .font(.caption)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(
            selected ? CommandPalette.pineSoft(isDark: isDark) : CommandPalette.subtle(isDark: isDark).opacity(0.5),
            in: RoundedRectangle(cornerRadius: 10)
        )
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(
                    selected ? CommandPalette.pine(isDark: isDark) : CommandPalette.border(isDark: isDark),
                    lineWidth: selected ? 2 : 1
                )
        )
    }

    public nonisolated static let maxSwatches = 6

    /// Normalizes a strict ASCII `#RGB` or `#RRGGBB` string into uppercase `#RRGGBB`.
    public nonisolated static func normalizeHexSwatch(_ raw: String) -> String? {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard trimmed.hasPrefix("#") else { return nil }
        let hex = trimmed.dropFirst()
        guard hex.allSatisfy(\.isASCII), hex.allSatisfy(\.isHexDigit) else { return nil }
        if hex.count == 3 {
            let expanded = hex.map { "\($0)\($0)" }.joined().uppercased()
            return "#\(expanded)"
        }
        if hex.count == 6 {
            return "#\(hex.uppercased())"
        }
        return nil
    }

    /// Resolves palette swatches for a choice card option:
    /// 1. If `option.swatches` is non-empty, normalizes valid `#RGB`/`#RRGGBB` values in order (dedup, cap 6).
    /// 2. Otherwise scans `summary`, `pros`, `cons`, and `metrics.value` for bounded `#RRGGBB` tokens (dedup, cap 6).
    public nonisolated static func resolvedSwatches(for option: McpPanelChoiceCardOption) -> [String] {
        var result: [String] = []
        var seen: Set<String> = []
        if !option.swatches.isEmpty {
            for raw in option.swatches {
                guard let normalized = normalizeHexSwatch(raw), seen.insert(normalized).inserted else {
                    continue
                }
                result.append(normalized)
                if result.count == maxSwatches { break }
            }
            return result
        }

        let corpus = [option.summary ?? ""] + option.pros + option.cons + option.metrics.map(\.value)
        for text in corpus {
            let bytes = Array(text.utf8)
            var idx = 0
            while idx + 6 < bytes.count {
                if bytes[idx] == UInt8(ascii: "#") {
                    let afterStart = idx + 7
                    let validHex = (1...6).allSatisfy { isAsciiHexByte(bytes[idx + $0]) }
                    let validBoundary = afterStart >= bytes.count || !isAsciiHexByte(bytes[afterStart])
                    if validHex && validBoundary {
                        let hexString = String(bytes: bytes[idx..<afterStart], encoding: .ascii)!.uppercased()
                        if seen.insert(hexString).inserted {
                            result.append(hexString)
                            if result.count == maxSwatches { return result }
                        }
                        idx = afterStart
                        continue
                    }
                }
                idx += 1
            }
        }
        return result
    }

    private nonisolated static func isAsciiHexByte(_ byte: UInt8) -> Bool {
        (byte >= UInt8(ascii: "0") && byte <= UInt8(ascii: "9"))
            || (byte >= UInt8(ascii: "a") && byte <= UInt8(ascii: "f"))
            || (byte >= UInt8(ascii: "A") && byte <= UInt8(ascii: "F"))
    }

    private func optionCard(_ opt: McpPanelChoiceCardOption) -> some View {
        let selected = selectedIds.contains(opt.id)
        let swatches = Self.resolvedSwatches(for: opt)

        return Button {
            onToggleOption(opt.id)
        } label: {
            VStack(alignment: .leading, spacing: 7) {
                HStack(spacing: 6) {
                    Image(systemName: selected ? (isMulti ? "checkmark.square.fill" : "largecircle.fill.circle") : (isMulti ? "square" : "circle"))
                        .font(.subheadline)
                        .foregroundStyle(selected ? CommandPalette.pine(isDark: isDark) : CommandPalette.inkSecondary(isDark: isDark))
                    Text(opt.title)
                        .font(.callout.weight(.semibold))
                        .foregroundStyle(CommandPalette.ink(isDark: isDark))
                        .lineLimit(2)
                    Spacer(minLength: 4)
                    if opt.recommended {
                        Text(isEnglish ? "Recommended" : "推荐")
                            .font(.system(size: 10, weight: .bold))
                            .foregroundStyle(.white)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(CommandPalette.pine(isDark: isDark), in: Capsule())
                    } else if let badge = opt.badge, !badge.isEmpty {
                        Text(badge)
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(CommandPalette.subtle(isDark: isDark), in: Capsule())
                    }
                }

                if !swatches.isEmpty {
                    swatchStrip(swatches)
                }

                if let summary = opt.summary, !summary.isEmpty {
                    Text(summary)
                        .font(.caption)
                        .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                        .fixedSize(horizontal: false, vertical: true)
                }

                HStack(spacing: 6) {
                    if let risk = opt.risk, !risk.isEmpty {
                        let rc = riskColor(risk)
                        Text(isEnglish ? "Risk: \(risk)" : "风险：\(risk)")
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(rc)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(rc.opacity(0.12), in: Capsule())
                    }
                    if let rev = opt.reversible {
                        let color = rev ? CommandPalette.positive(isDark: isDark) : CommandPalette.warning(isDark: isDark)
                        Text(rev ? (isEnglish ? "Reversible" : "可回滚") : (isEnglish ? "One-way" : "不可逆"))
                            .font(.system(size: 10, weight: .semibold))
                            .foregroundStyle(color)
                            .padding(.horizontal, 6)
                            .padding(.vertical, 2)
                            .background(color.opacity(0.12), in: Capsule())
                    }
                }

                if !opt.pros.isEmpty {
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(opt.pros, id: \.self) { pro in
                            HStack(alignment: .top, spacing: 4) {
                                Text("+").font(.caption2.bold()).foregroundStyle(CommandPalette.positive(isDark: isDark))
                                Text(pro).font(.caption2).foregroundStyle(CommandPalette.ink(isDark: isDark))
                            }
                        }
                    }
                }

                if !opt.cons.isEmpty {
                    VStack(alignment: .leading, spacing: 2) {
                        ForEach(opt.cons, id: \.self) { con in
                            HStack(alignment: .top, spacing: 4) {
                                Text("−").font(.caption2.bold()).foregroundStyle(CommandPalette.danger(isDark: isDark))
                                Text(con).font(.caption2).foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                            }
                        }
                    }
                }

                if !opt.metrics.isEmpty {
                    Divider().opacity(0.5)
                    HStack(spacing: 6) {
                        ForEach(opt.metrics.prefix(3), id: \.label) { m in
                            let toneColor = metricToneColor(m.tone)
                            VStack(alignment: .leading, spacing: 1) {
                                Text(m.label)
                                    .font(.system(size: 9.5))
                                    .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                                Text(m.value)
                                    .font(.caption.weight(.semibold).monospacedDigit())
                                    .foregroundStyle(toneColor)
                            }
                            .padding(.horizontal, 7)
                            .padding(.vertical, 4)
                            .background(metricToneBackground(m.tone), in: RoundedRectangle(cornerRadius: 6, style: .continuous))
                            .overlay(
                                RoundedRectangle(cornerRadius: 6, style: .continuous)
                                    .strokeBorder(toneColor.opacity(0.18), lineWidth: 0.5)
                            )
                        }
                    }
                }
            }
            .padding(12)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(
                selected ? CommandPalette.pineSoft(isDark: isDark) : CommandPalette.subtle(isDark: isDark).opacity(0.5),
                in: RoundedRectangle(cornerRadius: 10)
            )
            .overlay(
                RoundedRectangle(cornerRadius: 10)
                    .strokeBorder(
                        selected ? CommandPalette.pine(isDark: isDark) : CommandPalette.border(isDark: isDark),
                        lineWidth: selected ? 2 : 1
                    )
            )
        }
        .buttonStyle(.plain)
    }

    private func swatchStrip(_ swatches: [String]) -> some View {
        let showHexLabels = swatches.count <= 3
        return HStack(spacing: 6) {
            ForEach(swatches, id: \.self) { hex in
                HStack(spacing: 4) {
                    RoundedRectangle(cornerRadius: 4, style: .continuous)
                        .fill(HolmRGB(hex: hex).color)
                        .frame(width: 22, height: 16)
                        .overlay(
                            RoundedRectangle(cornerRadius: 4, style: .continuous)
                                .strokeBorder(Color.primary.opacity(0.14), lineWidth: 0.5)
                        )
                    if showHexLabels {
                        Text(hex)
                            .font(.system(size: 9.5, weight: .medium, design: .monospaced))
                            .foregroundStyle(CommandPalette.inkSecondary(isDark: isDark))
                            .lineLimit(1)
                    }
                }
                .help(hex)
                .accessibilityLabel(hex)
            }
        }
        .accessibilityElement(children: .contain)
    }

    private func riskColor(_ risk: String) -> Color {
        switch risk.lowercased() {
        case "low": return CommandPalette.positive(isDark: isDark)
        case "high", "critical": return CommandPalette.danger(isDark: isDark)
        default: return CommandPalette.warning(isDark: isDark)
        }
    }

    private func metricToneColor(_ tone: String?) -> Color {
        switch tone?.lowercased() {
        case "positive": return CommandPalette.positive(isDark: isDark)
        case "warning": return CommandPalette.warning(isDark: isDark)
        case "danger", "destructive": return CommandPalette.danger(isDark: isDark)
        default: return CommandPalette.ink(isDark: isDark)
        }
    }

    private func metricToneBackground(_ tone: String?) -> Color {
        switch tone?.lowercased() {
        case "positive": return CommandPalette.positive(isDark: isDark).opacity(0.10)
        case "warning": return CommandPalette.warning(isDark: isDark).opacity(0.10)
        case "danger", "destructive": return CommandPalette.danger(isDark: isDark).opacity(0.10)
        default: return CommandPalette.subtle(isDark: isDark)
        }
    }
}
