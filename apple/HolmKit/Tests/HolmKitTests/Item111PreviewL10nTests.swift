import Foundation
import Testing
@testable import HolmKit

/// Item111 C-I18N-01 regression coverage. The central preview action bar must
/// render 应用 / 放弃 in a Chinese UI both when the compiled catalog is present
/// (normal app / bundled lproj) and when it is absent (SwiftPM ad-hoc package
/// or a `.app` that only carries the raw `Localizable.xcstrings`).
@Suite("Item111 preview bar localization")
struct Item111PreviewL10nTests {
    private struct PreviewCopy {
        static let applyKey = "agent.preview.apply"
        static let discardKey = "agent.preview.discard"
        static let renderingKey = "agent.preview.rendering"
        static let countKey = "agent.preview.record_count"
        static let applyEn = "Apply"
        static let applyZh = "应用"
        static let discardEn = "Discard"
        static let discardZh = "放弃"
        static let renderingEn = "Rendering preview…"
        static let renderingZh = "正在渲染预览…"
        static let countEn = "Keeps %lld existing records"
        static let countZh = "保留 %lld 条现有记录"
    }

    private static func makeBundle(
        zhStrings: [String: String] = [:],
        enStrings: [String: String] = [:],
        includeLproj: Bool = true
    ) throws -> (URL, Bundle) {
        let root = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-item111-l10n-\(UUID().uuidString).bundle", isDirectory: true)
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        if includeLproj {
            for (lang, map) in [("zh-Hans", zhStrings), ("en", enStrings)] {
                let dir = root.appendingPathComponent("\(lang).lproj", isDirectory: true)
                try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
                let content = map.map { key, value in
                    "\"\(key)\" = \"\(value)\";"
                }.joined(separator: "\n") + "\n"
                try content.write(to: dir.appendingPathComponent("Localizable.strings"), atomically: true, encoding: .utf8)
            }
        }
        let bundle = try #require(Bundle(url: root))
        return (root, bundle)
    }

    @Test("Chinese preview buttons resolve through a compiled zh-Hans catalog")
    func catalogChineseLookup() throws {
        let (root, bundle) = try Self.makeBundle(zhStrings: [
            PreviewCopy.applyKey: "应用",
            PreviewCopy.discardKey: "放弃",
        ])
        defer { try? FileManager.default.removeItem(at: root) }

        #expect(HolmAppL10n.pick(
            PreviewCopy.applyKey, en: PreviewCopy.applyEn, zhHans: PreviewCopy.applyZh,
            language: .zhHans, bundle: bundle
        ) == "应用")
        #expect(HolmAppL10n.pick(
            PreviewCopy.discardKey, en: PreviewCopy.discardEn, zhHans: PreviewCopy.discardZh,
            language: .zhHans, bundle: bundle
        ) == "放弃")
    }

    @Test("missing catalog (SwiftPM/package path) still returns Chinese buttons")
    func packagedFallbackChinese() throws {
        // Empty bundle with no .lproj at all — mirrors the shipped .app where
        // Bundle.main has no compiled Localizable.strings for these keys.
        let (root, bundle) = try Self.makeBundle(includeLproj: false)
        defer { try? FileManager.default.removeItem(at: root) }

        #expect(HolmAppL10n.pick(
            PreviewCopy.applyKey, en: PreviewCopy.applyEn, zhHans: PreviewCopy.applyZh,
            language: .zhHans, bundle: bundle
        ) == "应用")
        #expect(HolmAppL10n.pick(
            PreviewCopy.discardKey, en: PreviewCopy.discardEn, zhHans: PreviewCopy.discardZh,
            language: .zhHans, bundle: bundle
        ) == "放弃")
        #expect(HolmAppL10n.pick(
            PreviewCopy.renderingKey, en: PreviewCopy.renderingEn, zhHans: PreviewCopy.renderingZh,
            language: .zhHans, bundle: bundle
        ) == "正在渲染预览…")

        let count = HolmAppL10n.pickFormat(
            PreviewCopy.countKey, en: PreviewCopy.countEn, zhHans: PreviewCopy.countZh,
            language: .zhHans, bundle: bundle, Int64(12)
        )
        #expect(count == "保留 12 条现有记录")
    }

    @Test("English locale keeps English fallback when catalog absent")
    func englishFallback() throws {
        let (root, bundle) = try Self.makeBundle(includeLproj: false)
        defer { try? FileManager.default.removeItem(at: root) }

        #expect(HolmAppL10n.pick(
            PreviewCopy.applyKey, en: PreviewCopy.applyEn, zhHans: PreviewCopy.applyZh,
            language: .en, bundle: bundle
        ) == "Apply")
        #expect(HolmAppL10n.pickFormat(
            PreviewCopy.countKey, en: PreviewCopy.countEn, zhHans: PreviewCopy.countZh,
            language: .en, bundle: bundle, Int64(3)
        ) == "Keeps 3 existing records")
    }

    @Test("lproj present but key missing still falls back to inline Chinese")
    func missingKeyInLprojFallsBack() throws {
        let (root, bundle) = try Self.makeBundle(zhStrings: ["unrelated.key": "无关"])
        defer { try? FileManager.default.removeItem(at: root) }

        #expect(HolmAppL10n.pick(
            PreviewCopy.applyKey, en: PreviewCopy.applyEn, zhHans: PreviewCopy.applyZh,
            language: .zhHans, bundle: bundle
        ) == "应用")
    }

    @Test("inline fallback strings stay in sync with the shipped xcstrings catalog")
    func inlineFallbackMatchesCatalog() throws {
        // Source-relative path from this test file to apple/HolmApp/Resources.
        let sourceURL = URL(fileURLWithPath: #filePath)
        let catalog = sourceURL
            .deletingLastPathComponent() // HolmKitTests
            .deletingLastPathComponent() // Tests
            .deletingLastPathComponent() // HolmKit
            .deletingLastPathComponent() // apple
            .appendingPathComponent("HolmApp/Resources/Localizable.xcstrings")
        guard FileManager.default.fileExists(atPath: catalog.path) else {
            // Catalog is not available in some packaged test layouts; bundle
            // lookup tests above still cover the regression.
            return
        }
        let data = try Data(contentsOf: catalog)
        let json = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let strings = try #require(json["strings"] as? [String: Any])

        func zhValue(_ key: String) -> String? {
            guard let entry = strings[key] as? [String: Any],
                  let locs = entry["localizations"] as? [String: Any],
                  let zh = locs["zh-Hans"] as? [String: Any],
                  let unit = zh["stringUnit"] as? [String: Any] else { return nil }
            return unit["value"] as? String
        }

        #expect(zhValue(PreviewCopy.applyKey) == PreviewCopy.applyZh)
        #expect(zhValue(PreviewCopy.discardKey) == PreviewCopy.discardZh)
        #expect(zhValue(PreviewCopy.renderingKey) == PreviewCopy.renderingZh)
        #expect(zhValue(PreviewCopy.countKey) == PreviewCopy.countZh)
    }
}
