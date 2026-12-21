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

    /// Validates whether `id` is strictly a 64-character lowercase hex SHA-256 attachment ID.
    public static func isValidAttachmentId(_ id: String) -> Bool {
        guard id.utf8.count == 64 else { return false }
        return id.utf8.allSatisfy { ($0 >= 48 && $0 <= 57) || ($0 >= 97 && $0 <= 102) }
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
