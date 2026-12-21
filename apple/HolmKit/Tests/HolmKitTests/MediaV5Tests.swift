import CoreGraphics
import Foundation
import ImageIO
import UniformTypeIdentifiers
import XCTest

@testable import HolmKit

final class MediaV5Tests: XCTestCase {
    private func makeSolidRGBA(r: UInt8, g: UInt8, b: UInt8, a: UInt8 = 255) -> [UInt8] {
        var buf = [UInt8]()
        buf.reserveCapacity(32 * 32 * 4)
        for _ in 0..<(32 * 32) {
            buf.append(contentsOf: [r, g, b, a])
        }
        return buf
    }

    private func makeTestPngData(r: UInt8, g: UInt8, b: UInt8) throws -> Data {
        let w = 16
        let h = 16
        var pixels = [UInt8]()
        pixels.reserveCapacity(w * h * 4)
        for _ in 0..<(w * h) {
            pixels.append(contentsOf: [r, g, b, 255])
        }
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
        let ctx = try XCTUnwrap(CGContext(
            data: &pixels,
            width: w,
            height: h,
            bitsPerComponent: 8,
            bytesPerRow: w * 4,
            space: colorSpace,
            bitmapInfo: bitmapInfo
        ))
        let img = try XCTUnwrap(ctx.makeImage())
        let out = NSMutableData()
        let dest = try XCTUnwrap(CGImageDestinationCreateWithData(out, UTType.png.identifier as CFString, 1, nil))
        CGImageDestinationAddImage(dest, img, nil)
        XCTAssertTrue(CGImageDestinationFinalize(dest))
        return out as Data
    }

    func testAmbientColorExtractionAndFallbacks() {
        let orange = makeSolidRGBA(r: 232, g: 112, b: 42)
        let extracted = AmbientColorExtractor.extract(rgba32x32: orange, defaultAccentHex: "#3B82F6", einkMode: false)
        XCTAssertFalse(extracted.fellBackToDefault)
        XCTAssertFalse(extracted.grayscaleDegraded)
        let acc = AmbientColorExtractor.parseHexRGB(extracted.accentHex)!
        let fg = AmbientColorExtractor.parseHexRGB(extracted.foregroundHex)!
        XCTAssertGreaterThanOrEqual(AmbientColorExtractor.contrastRatio(acc, fg), 4.5)

        for neutral in [
            makeSolidRGBA(r: 255, g: 255, b: 255),
            makeSolidRGBA(r: 0, g: 0, b: 0),
            makeSolidRGBA(r: 128, g: 128, b: 128),
        ] {
            let fallback = AmbientColorExtractor.extract(rgba32x32: neutral, defaultAccentHex: "#10B981", einkMode: false)
            XCTAssertTrue(fallback.fellBackToDefault)
            XCTAssertEqual(fallback.accentHex, "#10B981")
        }

        let eink = AmbientColorExtractor.extract(rgba32x32: orange, defaultAccentHex: "#3B82F6", einkMode: true)
        XCTAssertTrue(eink.grayscaleDegraded)
        let g = AmbientColorExtractor.parseHexRGB(eink.accentHex)!
        XCTAssertEqual(g.0, g.1)
        XCTAssertEqual(g.1, g.2)
    }

    func testLightboxGestureMathClampsScaleAndOffset() {
        XCTAssertEqual(LightboxGestureMath.clampScale(0.2), 1.0)
        XCTAssertEqual(LightboxGestureMath.clampScale(5.0), 3.0)
        let size = CGSize(width: 400, height: 300)
        XCTAssertEqual(LightboxGestureMath.clampOffset(CGSize(width: 90, height: 90), scale: 1.0, containerSize: size), .zero)
        let clamped = LightboxGestureMath.clampOffset(CGSize(width: 999, height: -999), scale: 3.0, containerSize: size)
        XCTAssertEqual(clamped.width, 400)
        XCTAssertEqual(clamped.height, -300)
        XCTAssertEqual(LightboxGestureMath.stepIndex(0, delta: -1, count: 3), 0)
        XCTAssertEqual(LightboxGestureMath.stepIndex(2, delta: 1, count: 3), 2)
    }

    func testPinboardMathAndRecordIdPrecedence() {
        XCTAssertEqual(MediaV5Math.classifyPinEdge(xNorm: 0.05), .flipRight)
        XCTAssertEqual(MediaV5Math.classifyPinEdge(xNorm: 0.50), .centered)
        XCTAssertEqual(MediaV5Math.classifyPinEdge(xNorm: 0.95), .flipLeft)
        XCTAssertEqual(
            MediaV5Math.resolveRecordId(from: ["_id": "01ULID", "record_id": "legacy", "id": "bad"]),
            "01ULID"
        )
        XCTAssertEqual(
            MediaV5Math.resolveRecordId(from: ["record_id": "legacy", "id": "bad"]),
            "legacy"
        )
        XCTAssertEqual(
            MediaV5Math.resolveRecordId(from: ["id": "fallback"]),
            "fallback"
        )
    }

    func testCompareCardExporterProducesPurePixelPngWithoutExifOrGps() throws {
        let before = try makeTestPngData(r: 220, g: 120, b: 60)
        let after = try makeTestPngData(r: 50, g: 160, b: 120)
        let exported = try CompareCardExporter.renderPurePixelPng(
            beforeData: before,
            afterData: after,
            splitRatio: 0.5,
            width: 240,
            height: 180
        )
        // PNG magic bytes: 89 50 4E 47 0D 0A 1A 0A
        XCTAssertGreaterThan(exported.count, 8)
        XCTAssertEqual(Array(exported.prefix(8)), [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A])

        // Verify raw PNG chunks contain zero EXIF/text metadata chunks.
        let chunkTypes = Self.parsePngChunkTypes(exported)
        XCTAssertTrue(chunkTypes.contains("IHDR"))
        XCTAssertTrue(chunkTypes.contains("IDAT"))
        XCTAssertTrue(chunkTypes.contains("IEND"))
        for forbidden in ["eXIf", "tEXt", "iTXt", "zTXt"] {
            XCTAssertFalse(chunkTypes.contains(forbidden), "Unexpected metadata chunk: \(forbidden)")
        }

        let src = try XCTUnwrap(CGImageSourceCreateWithData(exported as CFData, nil))
        let props = CGImageSourceCopyPropertiesAtIndex(src, 0, nil) as? [CFString: Any]
        XCTAssertNil(props?[kCGImagePropertyGPSDictionary])
        if let exif = props?[kCGImagePropertyExifDictionary] as? [CFString: Any] {
            let allowedKeys: Set<String> = [
                kCGImagePropertyExifPixelXDimension as String,
                kCGImagePropertyExifPixelYDimension as String,
            ]
            for key in exif.keys {
                XCTAssertTrue(allowedKeys.contains(key as String), "Unexpected EXIF tag: \(key)")
            }
        }

        // Reject traversal path
        let tmpDir = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }
        XCTAssertThrowsError(try CompareCardExporter.writePngSafely(exported, fileName: "../evil.png", inside: tmpDir))
    }

    private static func parsePngChunkTypes(_ data: Data) -> [String] {
        let bytes = [UInt8](data)
        var result: [String] = []
        var offset = 8 // skip PNG signature
        while offset + 8 <= bytes.count {
            let length = (Int(bytes[offset]) << 24)
                | (Int(bytes[offset + 1]) << 16)
                | (Int(bytes[offset + 2]) << 8)
                | Int(bytes[offset + 3])
            if let type = String(bytes: bytes[(offset + 4)..<(offset + 8)], encoding: .ascii) {
                result.append(type)
                if type == "IEND" { break }
            }
            offset += 12 + length
        }
        return result
    }
}
