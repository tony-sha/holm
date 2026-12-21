import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers

///EXIF-free, size-bounded image bundle prepared for local storage and optional multimodal chat.
public struct ResizedAgentImage: Sendable, Equatable {
    public let mainJpegData: Data
    public let thumbJpegData: Data
    public let width: Int
    public let height: Int
    public let visionDataURL: String?

    public init(
        mainJpegData: Data,
        thumbJpegData: Data,
        width: Int,
        height: Int,
        visionDataURL: String?
    ) {
        self.mainJpegData = mainJpegData
        self.thumbJpegData = thumbJpegData
        self.width = width
        self.height = height
        self.visionDataURL = visionDataURL
    }

    /// Converts the clean EXIF-free bytes into `PreparedLocalMedia` for `saveMediaAttachment`.
    public var asPreparedLocalMedia: PreparedLocalMedia {
        PreparedLocalMedia(
            mainJpegBytes: mainJpegData,
            thumbJpegBytes: thumbJpegData,
            width: width,
            height: height
        )
    }
}

public enum AgentImageResizerError: Error, LocalizedError, Sendable, Equatable {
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
            return "暂时无法读取这张图片，请换一张常见格式图片试试。"
        case .encodingFailed:
            return "图片整理失败，请换一张图片重试。"
        case let .exceedsCompressedBudget(actual, maxBytes):
            return "压缩后图片（\(actual) 字节）仍超出 \(maxBytes) 字节限制。"
        }
    }
}

/// Pure local `ImageIO` resizer and EXIF/GPS stripper for chat & smart-form images (Design v3 P2-4).
///
/// Hard guarantees:
/// - Main image long edge `<= 1280 px`, JPEG `<= 1_572_864` bytes (1.5 MiB).
/// - Thumbnail long edge `<= 512 px`, JPEG `<= 122_880` bytes (120 KiB).
/// - Completely strips EXIF / GPS / TIFF / IPTC / camera metadata (bakes orientation into pixels).
public enum AgentImageResizer {
    public static let maxRawInputBytes: Int = 12 * 1024 * 1024
    public static let maxMainLongEdge: Int = 1280
    public static let maxThumbLongEdge: Int = 512
    public static let maxMainImageBytes: Int = 1_572_864
    public static let maxThumbImageBytes: Int = 122_880

    public static func resize(
        rawData: Data,
        includeVisionDataURL: Bool = true
    ) throws -> ResizedAgentImage {
        guard !rawData.isEmpty, rawData.count <= maxRawInputBytes else {
            throw AgentImageResizerError.emptyOrTooLarge(
                actualBytes: rawData.count,
                maxBytes: maxRawInputBytes
            )
        }
        guard let source = CGImageSourceCreateWithData(rawData as CFData, nil),
              CGImageSourceGetCount(source) > 0
        else {
            throw AgentImageResizerError.unsupportedImageData
        }

        let (mainImage, mainBytes) = try encodeWithinBudget(
            source: source,
            edgeSteps: [maxMainLongEdge, 1024, 768, 512],
            qualitySteps: [0.82, 0.70, 0.56, 0.42, 0.30],
            maxBytes: maxMainImageBytes
        )
        let (_, thumbBytes) = try encodeWithinBudget(
            source: source,
            edgeSteps: [maxThumbLongEdge, 384, 256],
            qualitySteps: [0.74, 0.60, 0.46, 0.32],
            maxBytes: maxThumbImageBytes
        )

        let dataURL: String? = includeVisionDataURL
            ? "data:image/jpeg;base64,\(mainBytes.base64EncodedString())"
            : nil

        return ResizedAgentImage(
            mainJpegData: mainBytes,
            thumbJpegData: thumbBytes,
            width: mainImage.width,
            height: mainImage.height,
            visionDataURL: dataURL
        )
    }

    /// Inspects raw JPEG/PNG bytes and returns `true` if sensitive EXIF, GPS, TIFF, or IPTC metadata
    /// is present (ignoring ImageIO's synthesized geometric `{Exif}` pixel dimension keys).
    public static func containsSensitiveMetadata(in imageData: Data) -> Bool {
        guard let source = CGImageSourceCreateWithData(imageData as CFData, nil),
              let props = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any]
        else {
            return false
        }
        let benignExifKeys: Set<String> = [
            kCGImagePropertyExifPixelXDimension as String,
            kCGImagePropertyExifPixelYDimension as String,
            kCGImagePropertyExifColorSpace as String,
        ]
        if let exif = props[kCGImagePropertyExifDictionary] as? [CFString: Any] {
            if exif.keys.contains(where: { !benignExifKeys.contains($0 as String) }) {
                return true
            }
        }
        if let gps = props[kCGImagePropertyGPSDictionary] as? [String: Any], !gps.isEmpty {
            return true
        }
        if let iptc = props[kCGImagePropertyIPTCDictionary] as? [String: Any], !iptc.isEmpty {
            return true
        }
        if let tiff = props[kCGImagePropertyTIFFDictionary] as? [String: Any] {
            let benignTiffKeys: Set<String> = [kCGImagePropertyTIFFOrientation as String]
            if tiff.keys.contains(where: { !benignTiffKeys.contains($0) }) {
                return true
            }
        }
        return false
    }

    /// Returns `true` if `data` is a PNG containing `eXIf`, `tEXt`, `iTXt`, or `zTXt` metadata chunks.
    public static func containsPngMetadataChunks(in data: Data) -> Bool {
        LocalMediaProcessor.containsForbiddenPngMetadata(in: data)
    }

    /// Re-encodes transparent PNG bytes without `eXIf`/`tEXt`/`iTXt`/`zTXt` metadata chunks and emits
    /// a paired white-background JPEG thumbnail (`<= 320px`, `<= 120 KiB`).
    public static func stripPngMetadataAndResize(
        rawData: Data,
        maxLongEdge: Int = maxMainLongEdge
    ) throws -> PreparedLocalPngMedia {
        try LocalMediaProcessor.prepareTransparentPng(rawData: rawData, maxLongEdge: maxLongEdge)
    }

    /// Unified safe cover image import helper: strips ALL EXIF/GPS/TIFF/IPTC metadata and bounds
    /// dimensions and byte sizes without emitting an unnecessary multimodal base64 data URL.
    public static func prepareCoverImage(rawData: Data) throws -> ResizedAgentImage {
        try resize(rawData: rawData, includeVisionDataURL: false)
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

    private static func encodeWithinBudget(
        source: CGImageSource,
        edgeSteps: [Int],
        qualitySteps: [CGFloat],
        maxBytes: Int
    ) throws -> (CGImage, Data) {
        var lastLength = maxBytes + 1
        for edge in edgeSteps {
            guard let image = makeOrientedThumbnail(source: source, maxPixelSize: edge) else {
                throw AgentImageResizerError.unsupportedImageData
            }
            for quality in qualitySteps {
                let output = NSMutableData()
                guard let destination = CGImageDestinationCreateWithData(
                    output,
                    UTType.jpeg.identifier as CFString,
                    1,
                    nil
                ) else {
                    throw AgentImageResizerError.encodingFailed
                }
                // Deliberately write ONLY compression quality and NO source metadata dictionaries,
                // guaranteeing EXIF, GPS, TIFF, IPTC, and camera serials are completely stripped.
                let props: [CFString: Any] = [
                    kCGImageDestinationLossyCompressionQuality: quality,
                ]
                CGImageDestinationAddImage(destination, image, props as CFDictionary)
                guard CGImageDestinationFinalize(destination) else {
                    throw AgentImageResizerError.encodingFailed
                }
                lastLength = output.length
                if output.length <= maxBytes {
                    return (image, output as Data)
                }
            }
        }
        throw AgentImageResizerError.exceedsCompressedBudget(actualBytes: lastLength, maxBytes: maxBytes)
    }
}
