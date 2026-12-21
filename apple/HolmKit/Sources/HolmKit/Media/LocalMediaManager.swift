import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

/// Processed local-only media payload ready to be handed to Rust FFI `save_media_attachment`.
public struct PreparedLocalMedia: Sendable, Equatable {
    public let mainJpegBytes: Data
    public let thumbJpegBytes: Data
    public let width: Int
    public let height: Int

    public init(mainJpegBytes: Data, thumbJpegBytes: Data, width: Int, height: Int) {
        self.mainJpegBytes = mainJpegBytes
        self.thumbJpegBytes = thumbJpegBytes
        self.width = width
        self.height = height
    }
}

/// Processed metadata-free transparent PNG payload paired with a white-background JPEG thumbnail
/// (required by Rust `store_media_attachment_files`, Design v2 P1-3).
public struct PreparedLocalPngMedia: Sendable, Equatable {
    public let mainPngBytes: Data
    public let thumbJpegBytes: Data
    public let width: Int
    public let height: Int

    public init(mainPngBytes: Data, thumbJpegBytes: Data, width: Int, height: Int) {
        self.mainPngBytes = mainPngBytes
        self.thumbJpegBytes = thumbJpegBytes
        self.width = width
        self.height = height
    }
}

/// Errors emitted while validating, resizing, or stripping EXIF from a locally selected image.
public enum LocalMediaError: Error, LocalizedError, Sendable, Equatable {
    case emptyOrTooLarge(actualBytes: Int, maxBytes: Int)
    case unsupportedImageData
    case encodingFailed
    case exceedsCompressedBudget(actualBytes: Int, maxBytes: Int)

    public var errorDescription: String? {
        switch self {
        case let .emptyOrTooLarge(actual, maxBytes):
            let mb = maxBytes / (1024 * 1024)
            return "图片大小（\(actual) 字节）超出 \(mb) MB 上限。"
        case .unsupportedImageData:
            return "不支持该文件格式，请选择 JPEG、PNG、WebP 或 HEIC 图片。"
        case .encodingFailed:
            return "本地压缩图片失败，请换一张图片重试。"
        case let .exceedsCompressedBudget(actual, maxBytes):
            return "压缩后体积（\(actual) 字节）仍超出 \(maxBytes) 字节限制。"
        }
    }
}

/// Pure local EXIF-stripping image compressor and thumbnail generator using `ImageIO`.
///
/// Guarantees:
/// - Rejects empty payloads or raw inputs `> 12 MiB`.
/// - Transcodes HEIC/PNG/WebP/JPEG to clean JPEG with **zero** EXIF/GPS/camera metadata copied.
/// - Resizes main image to long edge `<= 1920 px` and compresses to `<= 1.5 MiB`.
/// - Generates thumbnail with long edge `<= 512 px` and compresses to `<= 120 KiB`.
public enum LocalMediaProcessor {
    public static let maxRawInputBytes: Int = 12 * 1024 * 1024
    public static let maxMainImageBytes: Int = 1_572_864
    public static let maxThumbImageBytes: Int = 122_880
    public static let maxMainLongEdge: Int = 1920
    public static let maxThumbLongEdge: Int = 512
    public static let maxPngThumbLongEdge: Int = 320

    private static let pngSignature: [UInt8] = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]
    private static let forbiddenPngChunkTypes: Set<String> = ["eXIf", "tEXt", "iTXt", "zTXt"]

    /// Validates whether `id` is strictly a 64-character lowercase hex SHA-256 attachment ID.
    public static func isValidAttachmentId(_ id: String) -> Bool {
        guard id.utf8.count == 64 else { return false }
        return id.utf8.allSatisfy { ($0 >= 48 && $0 <= 57) || ($0 >= 97 && $0 <= 102) }
    }

    /// Unified safe cover image import helper: strips ALL EXIF/GPS/TIFF/IPTC metadata and produces
    /// clean JPEG main + thumbnail bytes within attachment budgets.
    public static func prepareCoverImage(rawData: Data) throws -> PreparedLocalMedia {
        try prepareImage(rawData: rawData)
    }

    /// Encodes a `CGImage` cover (e.g., from ImagePlayground or procedural generator) into
    /// EXIF-free JPEG main + thumbnail bytes within attachment budgets.
    public static func prepareCoverImage(cgImage: CGImage) throws -> PreparedLocalMedia {
        let mainImage = downscaleImageIfNeeded(cgImage, maxLongEdge: maxMainLongEdge, opaqueWhiteBackground: true)
        let thumbImage = downscaleImageIfNeeded(cgImage, maxLongEdge: maxThumbLongEdge, opaqueWhiteBackground: true)
        guard let mainImage, let thumbImage else {
            throw LocalMediaError.encodingFailed
        }
        let mainBytes = try encodeJpegWithinBudget(
            image: mainImage,
            maxBytes: maxMainImageBytes,
            qualitySteps: [0.84, 0.72, 0.60, 0.48, 0.36]
        )
        let thumbBytes = try encodeJpegWithinBudget(
            image: thumbImage,
            maxBytes: maxThumbImageBytes,
            qualitySteps: [0.76, 0.62, 0.48, 0.36]
        )
        return PreparedLocalMedia(
            mainJpegBytes: mainBytes,
            thumbJpegBytes: thumbBytes,
            width: mainImage.width,
            height: mainImage.height
        )
    }

    /// Re-encodes raw PNG bytes into a clean transparent PNG guaranteed to have **zero**
    /// `eXIf`, `tEXt`, `iTXt`, or `zTXt` metadata chunks, preserving alpha channel.
    public static func stripPngMetadata(from rawPngData: Data) throws -> Data {
        guard !rawPngData.isEmpty, rawPngData.count <= maxRawInputBytes else {
            throw LocalMediaError.emptyOrTooLarge(actualBytes: rawPngData.count, maxBytes: maxRawInputBytes)
        }
        guard hasPngSignature(rawPngData) else {
            throw LocalMediaError.unsupportedImageData
        }
        // Validate decodability with ImageIO first, then drop forbidden metadata chunks cleanly.
        guard let source = CGImageSourceCreateWithData(rawPngData as CFData, nil),
              CGImageSourceGetCount(source) > 0,
              let cgImage = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else {
            throw LocalMediaError.unsupportedImageData
        }
        let reencoded = try encodeCleanPng(image: cgImage)
        let sanitized = removeForbiddenPngChunks(from: reencoded)
        guard !sanitized.isEmpty, sanitized.count <= maxMainImageBytes else {
            throw LocalMediaError.exceedsCompressedBudget(actualBytes: sanitized.count, maxBytes: maxMainImageBytes)
        }
        return sanitized
    }

    /// Prepares a metadata-free transparent PNG (`<= 1.5 MiB`, 0 `eXIf`/`tEXt`/`iTXt`/`zTXt`)
    /// paired with a white-background JPEG thumbnail (`<= 320px`, `<= 120 KiB`) from raw image data.
    public static func prepareTransparentPng(
        rawData: Data,
        maxLongEdge: Int = maxMainLongEdge
    ) throws -> PreparedLocalPngMedia {
        guard !rawData.isEmpty, rawData.count <= maxRawInputBytes else {
            throw LocalMediaError.emptyOrTooLarge(actualBytes: rawData.count, maxBytes: maxRawInputBytes)
        }
        guard let source = CGImageSourceCreateWithData(rawData as CFData, nil),
              CGImageSourceGetCount(source) > 0,
              let decoded = CGImageSourceCreateImageAtIndex(source, 0, nil)
        else {
            throw LocalMediaError.unsupportedImageData
        }
        return try prepareTransparentPng(cgImage: decoded, maxLongEdge: maxLongEdge)
    }

    /// Prepares a metadata-free transparent PNG (`<= 1.5 MiB`, 0 `eXIf`/`tEXt`/`iTXt`/`zTXt`)
    /// paired with a white-background JPEG thumbnail (`<= 320px`, `<= 120 KiB`) directly from a `CGImage`.
    public static func prepareTransparentPng(
        cgImage: CGImage,
        maxLongEdge: Int = maxMainLongEdge
    ) throws -> PreparedLocalPngMedia {
        let clampedEdge = max(64, min(maxMainLongEdge, maxLongEdge))
        let edgeSteps = Array(Set([clampedEdge, min(clampedEdge, 1280), min(clampedEdge, 960), min(clampedEdge, 640)])).sorted(by: >)

        var chosenImage: CGImage?
        var chosenPng: Data?
        var lastByteCount = 0

        for edge in edgeSteps {
            guard let scaled = downscaleImageIfNeeded(cgImage, maxLongEdge: edge, opaqueWhiteBackground: false) else {
                throw LocalMediaError.encodingFailed
            }
            let rawPng = try encodeCleanPng(image: scaled)
            let stripped = removeForbiddenPngChunks(from: rawPng)
            lastByteCount = stripped.count
            if !stripped.isEmpty && stripped.count <= maxMainImageBytes {
                chosenImage = scaled
                chosenPng = stripped
                break
            }
        }

        guard let mainImage = chosenImage, let mainPngBytes = chosenPng else {
            throw LocalMediaError.exceedsCompressedBudget(actualBytes: lastByteCount, maxBytes: maxMainImageBytes)
        }

        let thumbJpegBytes = try makeWhiteBackgroundThumbnailJpeg(
            from: mainImage,
            maxLongEdge: maxPngThumbLongEdge,
            maxBytes: maxThumbImageBytes
        )

        return PreparedLocalPngMedia(
            mainPngBytes: mainPngBytes,
            thumbJpegBytes: thumbJpegBytes,
            width: mainImage.width,
            height: mainImage.height
        )
    }

    /// Composites a (potentially transparent) `CGImage` onto a solid white background and encodes a
    /// clean EXIF-free JPEG thumbnail bounded by `maxLongEdge` and `maxBytes`.
    public static func makeWhiteBackgroundThumbnailJpeg(
        from image: CGImage,
        maxLongEdge: Int = maxPngThumbLongEdge,
        maxBytes: Int = maxThumbImageBytes
    ) throws -> Data {
        let thumbEdge = max(32, min(maxThumbLongEdge, maxLongEdge))
        let edgeSteps = Array(Set([thumbEdge, min(thumbEdge, 256), min(thumbEdge, 192)])).sorted(by: >)
        var lastLength = maxBytes + 1

        for edge in edgeSteps {
            guard let flattened = downscaleImageIfNeeded(image, maxLongEdge: edge, opaqueWhiteBackground: true) else {
                throw LocalMediaError.encodingFailed
            }
            for quality in [CGFloat(0.82), 0.70, 0.56, 0.42, 0.30] {
                let output = NSMutableData()
                guard let destination = CGImageDestinationCreateWithData(
                    output,
                    UTType.jpeg.identifier as CFString,
                    1,
                    nil
                ) else {
                    throw LocalMediaError.encodingFailed
                }
                let props: [CFString: Any] = [
                    kCGImageDestinationLossyCompressionQuality: quality,
                ]
                CGImageDestinationAddImage(destination, flattened, props as CFDictionary)
                guard CGImageDestinationFinalize(destination) else {
                    throw LocalMediaError.encodingFailed
                }
                lastLength = output.length
                if output.length <= maxBytes {
                    return output as Data
                }
            }
        }
        throw LocalMediaError.exceedsCompressedBudget(actualBytes: lastLength, maxBytes: maxBytes)
    }

    /// Returns `true` when `data` starts with the 8-byte PNG signature.
    public static func hasPngSignature(_ data: Data) -> Bool {
        guard data.count >= pngSignature.count else { return false }
        return Array(data.prefix(pngSignature.count)) == pngSignature
    }

    /// Parses PNG chunk headers and returns their 4-byte ASCII chunk type codes.
    public static func pngChunkTypes(in data: Data) -> [String] {
        guard hasPngSignature(data) else { return [] }
        let bytes = [UInt8](data)
        var offset = pngSignature.count
        var types: [String] = []
        while offset + 8 <= bytes.count {
            let length = (UInt64(bytes[offset]) << 24)
                | (UInt64(bytes[offset + 1]) << 16)
                | (UInt64(bytes[offset + 2]) << 8)
                | UInt64(bytes[offset + 3])
            let remaining = UInt64(bytes.count - offset)
            guard remaining >= 12,
                  length <= remaining - 12,
                  let typeStr = String(bytes: bytes[(offset + 4)..<(offset + 8)], encoding: .ascii)
            else {
                break
            }
            types.append(typeStr)
            if typeStr == "IEND" { break }
            offset += 12 + Int(length)
        }
        return types
    }

    /// Returns `true` if the PNG contains any forbidden metadata chunk (`eXIf`, `tEXt`, `iTXt`, `zTXt`).
    public static func containsForbiddenPngMetadata(in data: Data) -> Bool {
        pngChunkTypes(in: data).contains { forbiddenPngChunkTypes.contains($0) }
    }

    private static func removeForbiddenPngChunks(from data: Data) -> Data {
        guard hasPngSignature(data) else { return data }
        let bytes = [UInt8](data)
        var output = Data(pngSignature)
        var offset = pngSignature.count
        while offset + 8 <= bytes.count {
            let length = (UInt64(bytes[offset]) << 24)
                | (UInt64(bytes[offset + 1]) << 16)
                | (UInt64(bytes[offset + 2]) << 8)
                | UInt64(bytes[offset + 3])
            let remaining = UInt64(bytes.count - offset)
            guard remaining >= 12,
                  length <= remaining - 12,
                  let typeStr = String(bytes: bytes[(offset + 4)..<(offset + 8)], encoding: .ascii)
            else {
                break
            }
            let chunkSize = 12 + Int(length)
            if !forbiddenPngChunkTypes.contains(typeStr) {
                output.append(contentsOf: bytes[offset..<(offset + chunkSize)])
            }
            if typeStr == "IEND" { break }
            offset += chunkSize
        }
        return output
    }

    private static func encodeCleanPng(image: CGImage) throws -> Data {
        let output = NSMutableData()
        guard let destination = CGImageDestinationCreateWithData(
            output,
            UTType.png.identifier as CFString,
            1,
            nil
        ) else {
            throw LocalMediaError.encodingFailed
        }
        // Pass nil properties so zero EXIF/tEXt/iTXt/zTXt metadata dictionaries are copied.
        CGImageDestinationAddImage(destination, image, nil)
        guard CGImageDestinationFinalize(destination) else {
            throw LocalMediaError.encodingFailed
        }
        return output as Data
    }

    private static func downscaleImageIfNeeded(
        _ image: CGImage,
        maxLongEdge: Int,
        opaqueWhiteBackground: Bool
    ) -> CGImage? {
        let srcW = max(1, image.width)
        let srcH = max(1, image.height)
        let longEdge = max(srcW, srcH)
        let scale = longEdge > maxLongEdge ? Double(maxLongEdge) / Double(longEdge) : 1.0
        let dstW = max(1, Int((Double(srcW) * scale).rounded()))
        let dstH = max(1, Int((Double(srcH) * scale).rounded()))

        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let bitmapInfo: UInt32 = opaqueWhiteBackground
            ? CGImageAlphaInfo.noneSkipLast.rawValue
            : CGImageAlphaInfo.premultipliedLast.rawValue
        guard let ctx = CGContext(
            data: nil,
            width: dstW,
            height: dstH,
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: colorSpace,
            bitmapInfo: bitmapInfo
        ) else {
            return nil
        }

        let rect = CGRect(x: 0, y: 0, width: dstW, height: dstH)
        if opaqueWhiteBackground {
            ctx.setFillColor(red: 1.0, green: 1.0, blue: 1.0, alpha: 1.0)
            ctx.fill(rect)
        } else {
            ctx.clear(rect)
        }
        ctx.interpolationQuality = .high
        ctx.draw(image, in: rect)
        return ctx.makeImage()
    }

    /// Downscales and re-encodes raw image bytes into EXIF-free main + thumbnail JPEGs.
    public static func prepareImage(rawData: Data) throws -> PreparedLocalMedia {
        guard !rawData.isEmpty, rawData.count <= maxRawInputBytes else {
            throw LocalMediaError.emptyOrTooLarge(actualBytes: rawData.count, maxBytes: maxRawInputBytes)
        }
        guard let source = CGImageSourceCreateWithData(rawData as CFData, nil),
              CGImageSourceGetCount(source) > 0
        else {
            throw LocalMediaError.unsupportedImageData
        }

        guard let mainImage = makeOrientedThumbnail(source: source, maxPixelSize: maxMainLongEdge),
              let thumbImage = makeOrientedThumbnail(source: source, maxPixelSize: maxThumbLongEdge)
        else {
            throw LocalMediaError.unsupportedImageData
        }

        let mainBytes = try encodeJpegWithinBudget(
            image: mainImage,
            maxBytes: maxMainImageBytes,
            qualitySteps: [0.84, 0.72, 0.60, 0.48, 0.36]
        )
        let thumbBytes = try encodeJpegWithinBudget(
            image: thumbImage,
            maxBytes: maxThumbImageBytes,
            qualitySteps: [0.76, 0.62, 0.48, 0.36]
        )

        return PreparedLocalMedia(
            mainJpegBytes: mainBytes,
            thumbJpegBytes: thumbBytes,
            width: mainImage.width,
            height: mainImage.height
        )
    }

    private static func makeOrientedThumbnail(source: CGImageSource, maxPixelSize: Int) -> CGImage? {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true,
            kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceShouldCacheImmediately: true,
            kCGImageSourceThumbnailMaxPixelSize: maxPixelSize,
        ]
        return CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
    }

    private static func encodeJpegWithinBudget(
        image: CGImage,
        maxBytes: Int,
        qualitySteps: [CGFloat]
    ) throws -> Data {
        for quality in qualitySteps {
            let output = NSMutableData()
            guard let destination = CGImageDestinationCreateWithData(
                output,
                UTType.jpeg.identifier as CFString,
                1,
                nil
            ) else {
                throw LocalMediaError.encodingFailed
            }
            // Deliberately pass only compression quality so zero EXIF/GPS metadata is copied.
            let props: [CFString: Any] = [
                kCGImageDestinationLossyCompressionQuality: quality,
            ]
            CGImageDestinationAddImage(destination, image, props as CFDictionary)
            guard CGImageDestinationFinalize(destination) else {
                throw LocalMediaError.encodingFailed
            }
            if output.length <= maxBytes {
                return output as Data
            }
        }
        throw LocalMediaError.exceedsCompressedBudget(actualBytes: maxBytes + 1, maxBytes: maxBytes)
    }
}
