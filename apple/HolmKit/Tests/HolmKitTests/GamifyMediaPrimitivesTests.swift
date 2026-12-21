import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers
import XCTest
@testable import HolmKit

final class GamifyMediaPrimitivesTests: XCTestCase {
    private func makeTestPngData(width: Int, height: Int) throws -> Data {
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        guard let ctx = CGContext(
            data: nil,
            width: width,
            height: height,
            bitsPerComponent: 8,
            bytesPerRow: width * 4,
            space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            throw LocalMediaError.encodingFailed
        }
        ctx.setFillColor(CGColor(red: 0.2, green: 0.55, blue: 0.45, alpha: 1.0))
        ctx.fill(CGRect(x: 0, y: 0, width: width, height: height))
        guard let cgImage = ctx.makeImage() else {
            throw LocalMediaError.encodingFailed
        }
        let out = NSMutableData()
        guard let dest = CGImageDestinationCreateWithData(out, UTType.png.identifier as CFString, 1, nil) else {
            throw LocalMediaError.encodingFailed
        }
        CGImageDestinationAddImage(dest, cgImage, nil)
        XCTAssertTrue(CGImageDestinationFinalize(dest))
        return out as Data
    }

    func testLocalMediaProcessorResizesStripsExifAndRespectsBudgets() throws {
        let raw = try makeTestPngData(width: 2400, height: 1200)
        let prepared = try LocalMediaProcessor.prepareImage(rawData: raw)

        XCTAssertLessThanOrEqual(prepared.width, LocalMediaProcessor.maxMainLongEdge)
        XCTAssertLessThanOrEqual(prepared.height, LocalMediaProcessor.maxMainLongEdge)
        XCTAssertLessThanOrEqual(prepared.mainJpegBytes.count, LocalMediaProcessor.maxMainImageBytes)
        XCTAssertLessThanOrEqual(prepared.thumbJpegBytes.count, LocalMediaProcessor.maxThumbImageBytes)
        XCTAssertGreaterThan(prepared.mainJpegBytes.count, 3)
        XCTAssertEqual(Array(prepared.mainJpegBytes.prefix(3)), [0xFF, 0xD8, 0xFF])
        XCTAssertEqual(Array(prepared.thumbJpegBytes.prefix(3)), [0xFF, 0xD8, 0xFF])

        // Confirm GPS and all identifying EXIF/TIFF metadata are stripped (only structural pixel/color keys remain).
        if let src = CGImageSourceCreateWithData(prepared.mainJpegBytes as CFData, nil),
           let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any] {
            XCTAssertNil(props[kCGImagePropertyGPSDictionary])
            XCTAssertNil(props[kCGImagePropertyTIFFDictionary])
            if let exif = props[kCGImagePropertyExifDictionary] as? [CFString: Any] {
                let allowedStructural: Set<CFString> = [
                    kCGImagePropertyExifColorSpace,
                    kCGImagePropertyExifPixelXDimension,
                    kCGImagePropertyExifPixelYDimension,
                ]
                for key in exif.keys {
                    XCTAssertTrue(allowedStructural.contains(key), "Unexpected EXIF metadata leaked: \(key)")
                }
            }
        }
    }

    func testLocalMediaProcessorRejectsInvalidAndEmptyPayloads() {
        XCTAssertThrowsError(try LocalMediaProcessor.prepareImage(rawData: Data()))
        XCTAssertThrowsError(try LocalMediaProcessor.prepareImage(rawData: Data("<svg></svg>".utf8)))
        XCTAssertFalse(LocalMediaProcessor.isValidAttachmentId("not-hex"))
        XCTAssertFalse(LocalMediaProcessor.isValidAttachmentId(String(repeating: "A", count: 64)))
        XCTAssertTrue(LocalMediaProcessor.isValidAttachmentId(String(repeating: "a", count: 64)))
    }

    func testGamifyModelsClampBounds() {
        let stampProps = StampGridProps(targetCount: 999, cells: [])
        XCTAssertEqual(stampProps.targetCount, 366)

        let many = (0..<80).map { PickerCandidateModel(id: "\($0)", label: "Opt \($0)", value: "\($0)") }
        let pickerProps = RandomPickerProps(candidates: many)
        XCTAssertEqual(pickerProps.candidates.count, 64)

        let galleryProps = MediaGalleryProps(columns: 9, items: [])
        XCTAssertEqual(galleryProps.columns, 4)
    }

    func testLocalMediaCacheLoadsThumbnailAndFullImageAndRejectsSymlinks() throws {
        let baseDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_media_cache_test_\(UUID().uuidString)")
        let shardDir = baseDir.appendingPathComponent("attachments/ab", isDirectory: true)
        try FileManager.default.createDirectory(at: shardDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: baseDir) }

        let id = "ab" + String(repeating: "c", count: 62)
        let pngData = try makeTestPngData(width: 64, height: 48)
        let thumbURL = shardDir.appendingPathComponent("\(id).thumb.jpg")
        let fullURL = shardDir.appendingPathComponent("\(id).png")
        try pngData.write(to: thumbURL)
        try pngData.write(to: fullURL)

        let cache = LocalMediaCache(baseDirectoryURL: baseDir)
        XCTAssertEqual(cache.loadThumbnailData(attachmentId: id), pngData)
        XCTAssertEqual(cache.loadFullImageData(attachmentId: id), pngData)
        XCTAssertNotNil(cache.loadThumbnailImage(attachmentId: id))
        XCTAssertNil(cache.loadThumbnailData(attachmentId: "../escape"))

        // Symlink pointing outside root must be rejected.
        let outsideFile = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_outside_\(UUID().uuidString).jpg")
        try pngData.write(to: outsideFile)
        defer { try? FileManager.default.removeItem(at: outsideFile) }
        let symId = "ab" + String(repeating: "d", count: 62)
        try FileManager.default.createSymbolicLink(
            at: shardDir.appendingPathComponent("\(symId).thumb.jpg"),
            withDestinationURL: outsideFile
        )
        XCTAssertNil(cache.loadThumbnailData(attachmentId: symId))
    }
}
