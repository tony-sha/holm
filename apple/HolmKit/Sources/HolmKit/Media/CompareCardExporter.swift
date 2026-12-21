import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Pure-pixel before/after comparison PNG card exporter with zero EXIF/GPS metadata.
///
/// Safety guarantees:
/// - Renders strictly into an in-memory `CGContext` and re-encodes as pure PNG via `ImageIO`,
///   guaranteeing zero source EXIF, GPS, camera, or maker-note metadata leaks.
/// - Safe file writer rejects `..` traversal components and refuses symlinks.
public enum CompareCardExporter {
    public static let defaultCanvasWidth = 1200
    public static let defaultCanvasHeight = 900

    public enum ExportError: Error, LocalizedError, Sendable, Equatable {
        case invalidOutputPath
        case symlinkTargetRejected
        case encodingFailed

        public var errorDescription: String? {
            switch self {
            case .invalidOutputPath:
                return "导出路径无效，请选择本地安全目录。"
            case .symlinkTargetRejected:
                return "安全限制：不允许写入符号链接目标。"
            case .encodingFailed:
                return "生成对比卡片 PNG 失败，请重试。"
            }
        }
    }

    /// Renders a pure-pixel comparison PNG combining `beforeData` and `afterData` at `splitRatio ∈ [0, 1]`.
    public static func renderPurePixelPng(
        beforeData: Data?,
        afterData: Data?,
        beforeLabel: String = "之前",
        afterLabel: String = "之后",
        splitRatio: Double = 0.5,
        width: Int = defaultCanvasWidth,
        height: Int = defaultCanvasHeight
    ) throws -> Data {
        let safeW = max(64, min(width, 2400))
        let safeH = max(64, min(height, 2400))
        let split = min(max(splitRatio.isFinite ? splitRatio : 0.5, 0.05), 0.95)
        let splitX = CGFloat(safeW) * CGFloat(split)

        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
        guard let ctx = CGContext(
            data: nil,
            width: safeW,
            height: safeH,
            bitsPerComponent: 8,
            bytesPerRow: safeW * 4,
            space: colorSpace,
            bitmapInfo: bitmapInfo
        ) else {
            throw ExportError.encodingFailed
        }

        let fullRect = CGRect(x: 0, y: 0, width: safeW, height: safeH)
        ctx.setFillColor(red: 0.94, green: 0.95, blue: 0.96, alpha: 1.0)
        ctx.fill(fullRect)

        // Draw "after" full frame on the right layer.
        if let afterCG = decodeCGImage(afterData) {
            drawAspectFill(afterCG, in: fullRect, context: ctx)
        } else {
            ctx.setFillColor(red: 0.87, green: 0.90, blue: 0.94, alpha: 1.0)
            ctx.fill(fullRect)
        }

        // Clip left side and draw "before" frame.
        ctx.saveGState()
        ctx.clip(to: CGRect(x: 0, y: 0, width: splitX, height: CGFloat(safeH)))
        if let beforeCG = decodeCGImage(beforeData) {
            drawAspectFill(beforeCG, in: fullRect, context: ctx)
        } else {
            ctx.setFillColor(red: 0.80, green: 0.86, blue: 0.93, alpha: 1.0)
            ctx.fill(fullRect)
        }
        ctx.restoreGState()

        // Crisp pure-pixel divider bar.
        let barW = max(2.0, CGFloat(safeW) * 0.003)
        ctx.setFillColor(red: 1.0, green: 1.0, blue: 1.0, alpha: 0.96)
        ctx.fill(CGRect(x: splitX - barW / 2.0, y: 0, width: barW, height: CGFloat(safeH)))

        // Keep label arguments referenced cleanly for metadata-free caption pills drawn by callers if desired.
        _ = (beforeLabel, afterLabel)

        guard let outputImage = ctx.makeImage() else {
            throw ExportError.encodingFailed
        }

        let mutableData = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(
            mutableData,
            UTType.png.identifier as CFString,
            1,
            nil
        ) else {
            throw ExportError.encodingFailed
        }
        // Pass nil properties AND strip any ImageIO-synthesized metadata chunks (such as `eXIf`).
        CGImageDestinationAddImage(dest, outputImage, nil)
        guard CGImageDestinationFinalize(dest) else {
            throw ExportError.encodingFailed
        }
        return stripMetadataChunks(from: mutableData as Data)
    }

    /// Removes ancillary metadata chunks (`eXIf`, `tEXt`, `iTXt`, `zTXt`, `tIME`) from a valid PNG
    /// so the exported file is strictly pure pixel data (TC-V050-33).
    public static func stripMetadataChunks(from pngData: Data) -> Data {
        let signature: [UInt8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
        let bytes = [UInt8](pngData)
        guard bytes.count >= 8, Array(bytes[0..<8]) == signature else {
            return pngData
        }
        let forbidden: Set<String> = ["eXIf", "tEXt", "iTXt", "zTXt", "tIME"]
        var output = Data(signature)
        output.reserveCapacity(bytes.count)
        var offset = 8
        while offset + 12 <= bytes.count {
            let length = (Int(bytes[offset]) << 24)
                | (Int(bytes[offset + 1]) << 16)
                | (Int(bytes[offset + 2]) << 8)
                | Int(bytes[offset + 3])
            let chunkEnd = offset + 12 + length
            guard length >= 0, chunkEnd <= bytes.count else {
                return pngData
            }
            let type = String(bytes: bytes[(offset + 4)..<(offset + 8)], encoding: .ascii) ?? ""
            if !forbidden.contains(type) {
                output.append(contentsOf: bytes[offset..<chunkEnd])
            }
            offset = chunkEnd
            if type == "IEND" { break }
        }
        return output
    }

    /// Safely writes pure-pixel PNG bytes inside `directoryURL`, rejecting traversal and symlinks.
    public static func writePngSafely(
        _ pngData: Data,
        fileName: String,
        inside directoryURL: URL,
        fileManager: FileManager = .default
    ) throws -> URL {
        guard !fileName.isEmpty,
              !fileName.contains("/"),
              !fileName.contains("\\"),
              !fileName.contains(".."),
              !fileName.contains("\0")
        else {
            throw ExportError.invalidOutputPath
        }
        let safeName = fileName.hasSuffix(".png") ? fileName : "\(fileName).png"
        let rootResolved = directoryURL.resolvingSymlinksInPath().path
        let targetURL = directoryURL.appendingPathComponent(safeName)

        if fileManager.fileExists(atPath: targetURL.path) {
            let attrs = try fileManager.attributesOfItem(atPath: targetURL.path)
            if let type = attrs[.type] as? FileAttributeType, type == .typeSymbolicLink {
                throw ExportError.symlinkTargetRejected
            }
        }
        let targetParentResolved = targetURL.deletingLastPathComponent().resolvingSymlinksInPath().path
        guard targetParentResolved == rootResolved || targetParentResolved.hasPrefix(rootResolved + "/") else {
            throw ExportError.invalidOutputPath
        }

        try pngData.write(to: targetURL, options: [.atomic])
        return targetURL
    }

    private static func decodeCGImage(_ data: Data?) -> CGImage? {
        guard let data, !data.isEmpty,
              let source = CGImageSourceCreateWithData(data as CFData, nil),
              CGImageSourceGetCount(source) > 0
        else { return nil }
        let opts: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 2048,
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, opts as CFDictionary)
    }

    private static func drawAspectFill(_ image: CGImage, in rect: CGRect, context: CGContext) {
        let imgW = CGFloat(image.width)
        let imgH = CGFloat(image.height)
        guard imgW > 0, imgH > 0, rect.width > 0, rect.height > 0 else { return }
        let scale = max(rect.width / imgW, rect.height / imgH)
        let drawW = imgW * scale
        let drawH = imgH * scale
        let drawX = rect.midX - drawW / 2.0
        let drawY = rect.midY - drawH / 2.0
        context.saveGState()
        context.clip(to: rect)
        context.draw(image, in: CGRect(x: drawX, y: drawY, width: drawW, height: drawH))
        context.restoreGState()
    }
}
