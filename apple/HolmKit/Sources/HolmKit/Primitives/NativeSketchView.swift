import CoreGraphics
import Foundation
import ImageIO
import SwiftUI

// MARK: - Models & Curated Palette

/// Curated 6-ink palette and 3 brush weights for `NativeSketchView`.
public enum SketchPalette {
    public struct InkSwatch: Identifiable, Sendable, Equatable, Hashable {
        public let id: String
        public let red: Double
        public let green: Double
        public let blue: Double

        public var color: Color {
            Color(red: red, green: green, blue: blue)
        }

        public var cgColor: CGColor {
            CGColor(srgbRed: red, green: green, blue: blue, alpha: 1.0)
        }
    }

    public static let inks: [InkSwatch] = [
        InkSwatch(id: "ink_charcoal", red: 0.14, green: 0.15, blue: 0.18),
        InkSwatch(id: "ink_crimson", red: 0.80, green: 0.24, blue: 0.26),
        InkSwatch(id: "ink_cobalt", red: 0.18, green: 0.42, blue: 0.82),
        InkSwatch(id: "ink_forest", red: 0.20, green: 0.56, blue: 0.36),
        InkSwatch(id: "ink_ochre", red: 0.84, green: 0.52, blue: 0.16),
        InkSwatch(id: "ink_plum", red: 0.52, green: 0.30, blue: 0.68),
    ]

    public static let brushWidths: [CGFloat] = [2.5, 5.5, 10.5]

    public static func swatch(forId id: String) -> InkSwatch {
        inks.first(where: { $0.id == id }) ?? inks[0]
    }

    public static func inkDisplayName(id: String, isEnglish: Bool) -> String {
        switch id {
        case "ink_charcoal": return isEnglish ? "Charcoal" : "炭黑"
        case "ink_crimson": return isEnglish ? "Crimson" : "绯红"
        case "ink_cobalt": return isEnglish ? "Cobalt" : "钴蓝"
        case "ink_forest": return isEnglish ? "Forest" : "松绿"
        case "ink_ochre": return isEnglish ? "Ochre" : "赭黄"
        case "ink_plum": return isEnglish ? "Plum" : "梅紫"
        default: return isEnglish ? "Ink" : "墨色"
        }
    }

    public static func brushWidthDisplayName(width: CGFloat, isEnglish: Bool) -> String {
        if width <= 3.5 {
            return isEnglish ? "Fine" : "细"
        } else if width <= 7.5 {
            return isEnglish ? "Medium" : "中"
        } else {
            return isEnglish ? "Thick" : "粗"
        }
    }
}

/// Normalized freehand stroke stored inside `NativeSketchView`.
/// Points are normalized to `[0.0, 1.0]` relative to the sketch canvas bounds.
public struct SketchStroke: Identifiable, Sendable, Equatable {
    public let id: UUID
    public var points: [CGPoint]
    public let inkId: String
    public let lineWidth: CGFloat
    public let isEraser: Bool

    public init(
        id: UUID = UUID(),
        points: [CGPoint],
        inkId: String = "ink_charcoal",
        lineWidth: CGFloat = 5.5,
        isEraser: Bool = false
    ) {
        self.id = id
        self.points = points
        self.inkId = inkId
        self.lineWidth = max(1.0, min(28.0, lineWidth))
        self.isEraser = isEraser
    }
}

/// Clean exported sketch bundle guaranteed to have zero PNG metadata chunks and a white-backed JPEG thumbnail.
public struct NativeSketchExport: Sendable, Equatable {
    public let pngData: Data
    public let thumbJpegData: Data
    public let width: Int
    public let height: Int

    public init(pngData: Data, thumbJpegData: Data, width: Int, height: Int) {
        self.pngData = pngData
        self.thumbJpegData = thumbJpegData
        self.width = width
        self.height = height
    }

    public var asPreparedPngMedia: PreparedLocalPngMedia {
        PreparedLocalPngMedia(
            mainPngBytes: pngData,
            thumbJpegBytes: thumbJpegData,
            width: width,
            height: height
        )
    }
}

// MARK: - Headless Offscreen Rasterizer & Metadata-Free PNG Exporter

/// Renders `SketchStroke` arrays into a transparent RGBA `CGImage`, strips all `eXIf`/`tEXt`/`iTXt`/`zTXt`
/// PNG chunks, and emits a paired white-background JPEG thumbnail (`<= 120 KiB`).
public enum NativeSketchExporter {
    public static func renderAndExport(
        strokes: [SketchStroke],
        pixelWidth: Int = 960,
        pixelHeight: Int = 720,
        backgroundImageData: Data? = nil
    ) throws -> NativeSketchExport {
        let w = max(64, min(LocalMediaProcessor.maxMainLongEdge, pixelWidth))
        let h = max(64, min(LocalMediaProcessor.maxMainLongEdge, pixelHeight))

        let colorSpace = CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(
            data: nil,
            width: w,
            height: h,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            throw LocalMediaError.encodingFailed
        }

        let rect = CGRect(x: 0, y: 0, width: w, height: h)
        ctx.clear(rect)

        if let backgroundImageData,
           let source = CGImageSourceCreateWithData(backgroundImageData as CFData, nil),
           let bgImage = CGImageSourceCreateImageAtIndex(source, 0, nil) {
            ctx.draw(bgImage, in: rect)
        }

        // Flip to top-left origin matching SwiftUI normalized coordinates.
        ctx.translateBy(x: 0, y: CGFloat(h))
        ctx.scaleBy(x: 1, y: -1)
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)

        let scaleFactor = CGFloat(min(w, h)) / 320.0

        for stroke in strokes where !stroke.points.isEmpty {
            let scaledWidth = stroke.lineWidth * max(1.0, scaleFactor)
            ctx.setLineWidth(scaledWidth)
            if stroke.isEraser {
                ctx.setBlendMode(.clear)
                ctx.setStrokeColor(CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 1))
            } else {
                ctx.setBlendMode(.normal)
                ctx.setStrokeColor(SketchPalette.swatch(forId: stroke.inkId).cgColor)
            }

            if stroke.points.count == 1 {
                let p = stroke.points[0]
                let cx = p.x * CGFloat(w)
                let cy = p.y * CGFloat(h)
                let r = scaledWidth * 0.5
                let dotRect = CGRect(x: cx - r, y: cy - r, width: r * 2, height: r * 2)
                if stroke.isEraser {
                    ctx.setFillColor(CGColor(srgbRed: 0, green: 0, blue: 0, alpha: 1))
                } else {
                    ctx.setFillColor(SketchPalette.swatch(forId: stroke.inkId).cgColor)
                }
                ctx.fillEllipse(in: dotRect)
            } else {
                ctx.beginPath()
                let first = CGPoint(x: stroke.points[0].x * CGFloat(w), y: stroke.points[0].y * CGFloat(h))
                ctx.move(to: first)
                for idx in 1..<stroke.points.count {
                    let prev = CGPoint(x: stroke.points[idx - 1].x * CGFloat(w), y: stroke.points[idx - 1].y * CGFloat(h))
                    let curr = CGPoint(x: stroke.points[idx].x * CGFloat(w), y: stroke.points[idx].y * CGFloat(h))
                    let mid = CGPoint(x: (prev.x + curr.x) * 0.5, y: (prev.y + curr.y) * 0.5)
                    ctx.addQuadCurve(to: mid, control: prev)
                }
                if let lastPt = stroke.points.last {
                    ctx.addLine(to: CGPoint(x: lastPt.x * CGFloat(w), y: lastPt.y * CGFloat(h)))
                }
                ctx.strokePath()
            }
        }

        guard let rendered = ctx.makeImage() else {
            throw LocalMediaError.encodingFailed
        }
        let prepared = try LocalMediaProcessor.prepareTransparentPng(cgImage: rendered)
        return NativeSketchExport(
            pngData: prepared.mainPngBytes,
            thumbJpegData: prepared.thumbJpegBytes,
            width: prepared.width,
            height: prepared.height
        )
    }
}

// MARK: - NativeSketchView

/// Lightweight pure SwiftUI `Canvas` sketch & photo annotation pad.
/// Supports 6 ink colors, 3 brush thicknesses, eraser, undo, clear, and metadata-free transparent PNG export
/// paired with a white-background JPEG thumbnail (`<= 120 KiB`).
public struct NativeSketchView: View {
    public let title: String?
    public let baseImageData: Data?
    public let aspectRatio: CGFloat
    public let accentColor: Color
    public let irNodeId: String?
    public let renderContext: RenderContext?
    public let onSave: (@MainActor (NativeSketchExport) -> Void)?

    @Environment(\.colorScheme) private var colorScheme

    @State private var strokes: [SketchStroke] = []
    @State private var activeStroke: SketchStroke?
    @State private var selectedInkId: String = SketchPalette.inks[0].id
    @State private var selectedWidth: CGFloat = SketchPalette.brushWidths[1]
    @State private var isEraser: Bool = false
    @State private var statusNotice: String?

    public init(
        title: String? = nil,
        baseImageData: Data? = nil,
        aspectRatio: CGFloat = 4.0 / 3.0,
        accentColor: Color = .accentColor,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onSave: (@MainActor (NativeSketchExport) -> Void)? = nil
    ) {
        self.title = title
        self.baseImageData = baseImageData
        self.aspectRatio = max(0.8, min(2.2, aspectRatio))
        self.accentColor = accentColor
        self.irNodeId = irNodeId
        self.renderContext = renderContext
        self.onSave = onSave
    }

    public init(
        props: CreativeCanvasProps,
        baseImageData: Data? = nil,
        accentColor: Color = .accentColor,
        irNodeId: String? = nil,
        renderContext: RenderContext? = nil,
        onSave: (@MainActor (NativeSketchExport) -> Void)? = nil
    ) {
        self.init(
            title: props.title,
            baseImageData: baseImageData,
            accentColor: accentColor,
            irNodeId: irNodeId,
            renderContext: renderContext,
            onSave: onSave
        )
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let title, !title.isEmpty {
                HStack {
                    Text(title)
                        .font(.subheadline.weight(.semibold))
                        .lineLimit(1)
                        .holmAiHeaderLeadingCluster()
                    Spacer()
                    if let statusNotice {
                        Text(statusNotice)
                            .font(.caption2.weight(.medium))
                            .foregroundStyle(.secondary)
                            .holmAiHeaderTrailingCluster()
                    }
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
                        let canvasSize = proxy.size
                        ZStack {
                            paperBackground
                            Canvas { context, size in
                                context.drawLayer { layer in
                                    for stroke in strokes {
                                        draw(stroke: stroke, in: &layer, size: size)
                                    }
                                    if let activeStroke {
                                        draw(stroke: activeStroke, in: &layer, size: size)
                                    }
                                }
                            }
                            .gesture(
                                DragGesture(minimumDistance: 0)
                                    .onChanged { value in
                                        let norm = normalize(point: value.location, in: canvasSize)
                                        if activeStroke == nil {
                                            activeStroke = SketchStroke(
                                                points: [norm],
                                                inkId: selectedInkId,
                                                lineWidth: selectedWidth,
                                                isEraser: isEraser
                                            )
                                        } else {
                                            activeStroke?.points.append(norm)
                                        }
                                    }
                                    .onEnded { _ in
                                        if let finished = activeStroke {
                                            strokes.append(finished)
                                        }
                                        activeStroke = nil
                                        statusNotice = nil
                                    }
                            )
                        }
                    }
                }
                .clipped()
                .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                        .strokeBorder(Color.secondary.opacity(0.22), lineWidth: 1)
                )
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(title ?? (HolmKitL10n.isEnglish() ? "Sketch canvas" : "涂鸦画布"))
                .accessibilityValue(canvasAccessibilityValue)
                .accessibilityHint(
                    HolmKitL10n.isEnglish()
                        ? "Drag on the canvas to draw, or use the toolbar below to pick color, brush size, undo, or save"
                        : "在画布上拖动即可绘制，使用下方工具栏切换颜色、粗细、撤销或保存"
                )

            toolbar
        }
        .padding(14)
        .background(
            RoundedRectangle(cornerRadius: 18, style: .continuous)
                .fill(colorScheme == .dark ? Color.white.opacity(0.06) : Color.black.opacity(0.03))
        )
    }

    private var paperBackground: some View {
        ZStack {
            if let baseImageData, let img = LocalMediaCache.decodeImage(from: baseImageData) {
                Color.clear
                    .overlay {
                        img.resizable().scaledToFill()
                    }
                    .clipped()
            } else {
                colorScheme == .dark ? Color(red: 0.16, green: 0.16, blue: 0.18) : Color.white
                // Subtle drafting dot grid when no photo backdrop is set.
                Canvas { context, size in
                    let step: CGFloat = 18
                    var y: CGFloat = 9
                    while y < size.height {
                        var x: CGFloat = 9
                        while x < size.width {
                            let dot = Path(ellipseIn: CGRect(x: x, y: y, width: 1.4, height: 1.4))
                            context.fill(dot, with: .color(Color.secondary.opacity(0.16)))
                            x += step
                        }
                        y += step
                    }
                }
            }
        }
    }

    private var toolbar: some View {
        HStack(spacing: 10) {
            // 6 ink swatches.
            HStack(spacing: 6) {
                ForEach(SketchPalette.inks) { swatch in
                    let isSelected = !isEraser && selectedInkId == swatch.id
                    let inkName = SketchPalette.inkDisplayName(id: swatch.id, isEnglish: HolmKitL10n.isEnglish())
                    Button {
                        selectedInkId = swatch.id
                        isEraser = false
                    } label: {
                        Circle()
                            .fill(swatch.color)
                            .frame(width: 20, height: 20)
                            .overlay(
                                Circle()
                                    .strokeBorder(
                                        isSelected ? Color.primary : Color.clear,
                                        lineWidth: 2
                                    )
                                    .padding(-2)
                            )
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(HolmKitL10n.isEnglish() ? "Ink color: \(inkName)" : "笔刷颜色：\(inkName)")
                    .accessibilityValue(
                        isSelected
                            ? (HolmKitL10n.isEnglish() ? "Selected" : "已选中")
                            : (HolmKitL10n.isEnglish() ? "Not selected" : "未选中")
                    )
                    .accessibilityHint(HolmKitL10n.isEnglish() ? "Switches drawing ink to \(inkName)" : "将画笔切换为\(inkName)")
                    .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                }
            }

            Divider().frame(height: 18)

            // 3 brush widths.
            HStack(spacing: 6) {
                ForEach(SketchPalette.brushWidths, id: \.self) { width in
                    let isSelected = selectedWidth == width
                    let sizeName = SketchPalette.brushWidthDisplayName(width: width, isEnglish: HolmKitL10n.isEnglish())
                    Button {
                        selectedWidth = width
                    } label: {
                        Circle()
                            .fill(isSelected ? Color.primary : Color.secondary.opacity(0.45))
                            .frame(width: max(6, width + 2), height: max(6, width + 2))
                            .frame(width: 18, height: 18)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(HolmKitL10n.isEnglish() ? "Brush size: \(sizeName)" : "笔刷粗细：\(sizeName)")
                    .accessibilityValue(
                        isSelected
                            ? (HolmKitL10n.isEnglish() ? "Selected" : "已选中")
                            : (HolmKitL10n.isEnglish() ? "Not selected" : "未选中")
                    )
                    .accessibilityHint(HolmKitL10n.isEnglish() ? "Sets stroke thickness to \(sizeName)" : "将笔迹粗细设为\(sizeName)")
                    .accessibilityAddTraits(isSelected ? [.isSelected] : [])
                }
            }

            Spacer(minLength: 4)

            // Eraser, undo, clear, save.
            Button {
                isEraser.toggle()
            } label: {
                Image(systemName: "eraser")
                    .font(.caption.weight(.semibold))
                    .padding(6)
                    .background(Circle().fill(isEraser ? accentColor.opacity(0.22) : Color.secondary.opacity(0.12)))
                    .foregroundStyle(isEraser ? accentColor : .primary)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(HolmKitL10n.isEnglish() ? "Eraser" : "橡皮擦")
            .accessibilityValue(
                isEraser
                    ? (HolmKitL10n.isEnglish() ? "On" : "已开启")
                    : (HolmKitL10n.isEnglish() ? "Off" : "未开启")
            )
            .accessibilityHint(HolmKitL10n.isEnglish() ? "Toggles eraser mode" : "切换橡皮擦模式")
            .accessibilityAddTraits(isEraser ? [.isSelected] : [])

            Button {
                if !strokes.isEmpty {
                    strokes.removeLast()
                }
            } label: {
                Image(systemName: "arrow.uturn.backward")
                    .font(.caption.weight(.semibold))
                    .padding(6)
                    .background(Circle().fill(Color.secondary.opacity(0.12)))
            }
            .buttonStyle(.plain)
            .disabled(strokes.isEmpty)
            .accessibilityLabel(HolmKitL10n.isEnglish() ? "Undo" : "撤销")
            .accessibilityHint(HolmKitL10n.isEnglish() ? "Removes the most recent stroke" : "撤回上一笔绘制")

            Button {
                strokes.removeAll()
                activeStroke = nil
                statusNotice = nil
            } label: {
                Image(systemName: "trash")
                    .font(.caption.weight(.semibold))
                    .padding(6)
                    .background(Circle().fill(Color.secondary.opacity(0.12)))
            }
            .buttonStyle(.plain)
            .disabled(strokes.isEmpty)
            .accessibilityLabel(HolmKitL10n.isEnglish() ? "Clear" : "清空")
            .accessibilityHint(HolmKitL10n.isEnglish() ? "Erases all strokes from the canvas" : "清空画布上的全部笔迹")

            Button {
                saveSketch()
            } label: {
                Text(HolmKitL10n.isEnglish() ? "Save" : "保存")
                    .font(.caption.weight(.semibold))
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .background(Capsule().fill(accentColor))
                    .foregroundStyle(.white)
            }
            .buttonStyle(.plain)
            .disabled(strokes.isEmpty && baseImageData == nil)
            .accessibilityLabel(HolmKitL10n.isEnglish() ? "Save sketch" : "保存涂鸦")
            .accessibilityHint(HolmKitL10n.isEnglish() ? "Saves the current drawing cleanly" : "保存当前画布内容")
        }
    }

    private var canvasAccessibilityValue: String {
        let isEn = HolmKitL10n.isEnglish()
        let count = strokes.count
        let toolText: String
        if isEraser {
            toolText = isEn ? "eraser active" : "当前为橡皮擦"
        } else {
            let ink = SketchPalette.inkDisplayName(id: selectedInkId, isEnglish: isEn)
            let size = SketchPalette.brushWidthDisplayName(width: selectedWidth, isEnglish: isEn)
            toolText = isEn ? "\(ink) ink, \(size) brush" : "\(ink)笔刷，\(size)号"
        }
        return isEn
            ? "\(count) stroke\(count == 1 ? "" : "s"), \(toolText)"
            : "共 \(count) 笔，\(toolText)"
    }

    private func draw(stroke: SketchStroke, in context: inout GraphicsContext, size: CGSize) {
        guard !stroke.points.isEmpty else { return }
        if stroke.points.count == 1 {
            let p = stroke.points[0]
            let r = stroke.lineWidth * 0.5
            let dot = Path(ellipseIn: CGRect(x: p.x * size.width - r, y: p.y * size.height - r, width: r * 2, height: r * 2))
            if stroke.isEraser {
                context.blendMode = .destinationOut
                context.fill(dot, with: .color(.black))
                context.blendMode = .normal
            } else {
                context.fill(dot, with: .color(SketchPalette.swatch(forId: stroke.inkId).color))
            }
            return
        }

        var path = Path()
        let first = CGPoint(x: stroke.points[0].x * size.width, y: stroke.points[0].y * size.height)
        path.move(to: first)
        for idx in 1..<stroke.points.count {
            let prev = CGPoint(x: stroke.points[idx - 1].x * size.width, y: stroke.points[idx - 1].y * size.height)
            let curr = CGPoint(x: stroke.points[idx].x * size.width, y: stroke.points[idx].y * size.height)
            let mid = CGPoint(x: (prev.x + curr.x) * 0.5, y: (prev.y + curr.y) * 0.5)
            path.addQuadCurve(to: mid, control: prev)
        }
        if let last = stroke.points.last {
            path.addLine(to: CGPoint(x: last.x * size.width, y: last.y * size.height))
        }

        let style = StrokeStyle(lineWidth: stroke.lineWidth, lineCap: .round, lineJoin: .round)
        if stroke.isEraser {
            context.blendMode = .destinationOut
            context.stroke(path, with: .color(.black), style: style)
            context.blendMode = .normal
        } else {
            context.stroke(path, with: .color(SketchPalette.swatch(forId: stroke.inkId).color), style: style)
        }
    }

    private func normalize(point: CGPoint, in size: CGSize) -> CGPoint {
        let nx = size.width > 0 ? min(1.0, max(0.0, point.x / size.width)) : 0.5
        let ny = size.height > 0 ? min(1.0, max(0.0, point.y / size.height)) : 0.5
        return CGPoint(x: nx, y: ny)
    }

    private func saveSketch() {
        do {
            let h = max(320, Int((960.0 / aspectRatio).rounded()))
            let exported = try NativeSketchExporter.renderAndExport(
                strokes: strokes,
                pixelWidth: 960,
                pixelHeight: h,
                backgroundImageData: baseImageData
            )
            HolmSensoryEngine.shared.play(.stamp)
            statusNotice = HolmKitL10n.isEnglish() ? "Saved" : "已保存"
            onSave?(exported)
        } catch {
            statusNotice = HolmKitL10n.isEnglish() ? "Save failed" : "保存失败"
        }
    }
}
