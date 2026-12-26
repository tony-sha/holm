#if os(macOS)
import AppKit
import SwiftUI
import XCTest

@testable import HolmKit

/// Item 106 deterministic bitmap evidence for the cross-island links & grants
/// page. Renders the real production `CrossIslandGrantsView` against synthetic
/// in-memory link/grant records (no database, no network, no real user data).
/// PNGs are written to `evidence/item106-cross-island-links/shots/` only when
/// `HOLM_WRITE_ITEM106_SHOTS=1` is set. Capture uses the same borderless
/// offscreen hosted-window `cacheDisplay` path as Item 98 (no global input).
@MainActor
final class Item106CrossIslandLinksScreenshotTests: XCTestCase {

    func testGenerateItem106Shots() async throws {
        guard ProcessInfo.processInfo.environment["HOLM_WRITE_ITEM106_SHOTS"] == "1" else {
            return
        }

        let directory = evidenceDirectory()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)

        let savedLanguage = UserDefaults.standard.string(forKey: AppLanguage.userDefaultsKey)
        defer {
            if let savedLanguage {
                UserDefaults.standard.set(savedLanguage, forKey: AppLanguage.userDefaultsKey)
            } else {
                UserDefaults.standard.removeObject(forKey: AppLanguage.userDefaultsKey)
            }
        }

        let names = [
            "item106_src": "晨间小岛",
            "item106_dst_a": "咖啡账本岛",
            "item106_dst_b": "提醒与同步岛",
        ]

        // MARK: 1. Chinese full page — every kind + all authorization states.
        UserDefaults.standard.set("zh-Hans", forKey: AppLanguage.userDefaultsKey)
        let zhView = CrossIslandGrantsView(
            grants: sampleGrants(),
            islandNames: names,
            onToggleGrant: { _, _ in },
            links: sampleLinks(),
            loadError: nil,
            onSetGrant: { _, _, _, _, _ in },
            onClose: {}
        )
        try await writePNG(
            "item106-01-links-zh.png",
            captureHosted(zhView, width: 580, height: 3200, appearance: .aqua, colorScheme: .light),
            directory: directory
        )

        // MARK: 2. English full page.
        UserDefaults.standard.set("en", forKey: AppLanguage.userDefaultsKey)
        let enView = CrossIslandGrantsView(
            grants: sampleGrants(),
            islandNames: names,
            onToggleGrant: { _, _ in },
            links: sampleLinks(),
            onSetGrant: { _, _, _, _, _ in },
            onClose: {}
        )
        try await writePNG(
            "item106-02-links-en.png",
            captureHosted(enView, width: 580, height: 3200, appearance: .aqua, colorScheme: .light),
            directory: directory
        )

        // MARK: 3. Chinese with a refresh error banner; cached rows stay visible.
        UserDefaults.standard.set("zh-Hans", forKey: AppLanguage.userDefaultsKey)
        let errorView = CrossIslandGrantsView(
            grants: sampleGrants(),
            islandNames: names,
            onToggleGrant: { _, _ in },
            links: sampleLinks(),
            loadError: "无法读取「晨间小岛」的当前版本（数据库已被移除或锁定），以下为上次成功识别的结果。",
            onSetGrant: { _, _, _, _, _ in }
        )
        try await writePNG(
            "item106-03-error-banner-zh.png",
            captureHosted(errorView, width: 580, height: 3200, appearance: .aqua, colorScheme: .light),
            directory: directory
        )

        // MARK: 4. Empty state — no links and no grants, with AI actions.
        let emptyView = CrossIslandGrantsView(
            grants: [],
            islandNames: names,
            onToggleGrant: { _, _ in },
            links: [],
            onAddLinkToCurrentIsland: {},
            onCreateCrossIslandDashboard: {}
        )
        try await writePNG(
            "item106-04-empty-zh.png",
            captureHosted(emptyView, width: 580, height: 560, appearance: .aqua, colorScheme: .light),
            directory: directory
        )

        // MARK: 5. English dark mode.
        UserDefaults.standard.set("en", forKey: AppLanguage.userDefaultsKey)
        let darkView = CrossIslandGrantsView(
            grants: sampleGrants(),
            islandNames: names,
            onToggleGrant: { _, _ in },
            links: sampleLinks(),
            onSetGrant: { _, _, _, _, _ in }
        )
        try await writePNG(
            "item106-05-links-dark-en.png",
            captureHosted(darkView, width: 580, height: 3200, appearance: .darkAqua, colorScheme: .dark),
            directory: directory
        )

        // MARK: 6. Narrow phone-width canvas — badges and copy wrap.
        UserDefaults.standard.set("zh-Hans", forKey: AppLanguage.userDefaultsKey)
        let narrowView = CrossIslandGrantsView(
            grants: sampleGrants(),
            islandNames: names,
            onToggleGrant: { _, _ in },
            links: sampleLinks(),
            onSetGrant: { _, _, _, _, _ in }
        )
        try await writePNG(
            "item106-06-narrow-zh.png",
            captureHosted(narrowView, width: 390, height: 3400, appearance: .aqua, colorScheme: .light),
            directory: directory
        )

        print("ITEM106_SHOTS_DONE \(directory.path)")
    }

    // MARK: - Synthetic data

    private func sampleLinks() -> [CrossIslandLinkRecord] {
        [
            CrossIslandLinkRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_a",
                kind: .readQuery, targetSubjects: ["coffee", "ledger"], referenceCount: 3
            ),
            CrossIslandLinkRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_a",
                kind: .navigate, targetSubjects: [], referenceCount: 2
            ),
            CrossIslandLinkRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_a",
                kind: .writeRecord, targetSubjects: ["coffee", "milk"], referenceCount: 2
            ),
            CrossIslandLinkRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_a",
                kind: .dispatchAction, targetSubjects: ["ping"], referenceCount: 1
            ),
            CrossIslandLinkRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_b",
                kind: .readQuery, targetSubjects: ["entries"], referenceCount: 1
            ),
            CrossIslandLinkRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_b",
                kind: .navigate, targetSubjects: [], referenceCount: 1
            ),
            CrossIslandLinkRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_b",
                kind: .writeRecord, targetSubjects: ["note"], referenceCount: 1
            ),
            CrossIslandLinkRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_b",
                kind: .dispatchAction, targetSubjects: ["sync"], referenceCount: 2
            ),
        ]
    }

    private func sampleGrants() -> [CrossIslandGrantRecord] {
        [
            CrossIslandGrantRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_a",
                capability: .writeRecord, grantedAtMs: 1_700_000_000_000,
                revokedAtMs: nil, note: "coffee"
            ),
            CrossIslandGrantRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_a",
                capability: .dispatchAction, grantedAtMs: 1_700_000_100_000,
                revokedAtMs: 1_700_000_200_000, note: "ping"
            ),
            CrossIslandGrantRecord(
                sourceIslandId: "item106_src", targetIslandId: "item106_dst_b",
                capability: .dispatchAction, grantedAtMs: 1_700_000_300_000,
                revokedAtMs: nil, note: "sync"
            ),
        ]
    }

    // MARK: - Capture helpers

    private func captureHosted<V: View>(
        _ view: V, width: CGFloat, height: CGFloat,
        appearance: NSAppearance.Name, colorScheme: ColorScheme
    ) async -> Data? {
        let themed = view
            .environment(\.colorScheme, colorScheme)

        let hosting = NSHostingView(rootView: themed)
        hosting.frame = NSRect(x: 0, y: 0, width: width, height: height)
        let window = NSWindow(
            contentRect: NSRect(x: -20_000, y: 0, width: width, height: height),
            styleMask: [.borderless], backing: .buffered, defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.appearance = NSAppearance(named: appearance)
        window.backgroundColor = .windowBackgroundColor
        window.contentView = hosting
        window.ignoresMouseEvents = true
        window.orderFrontRegardless()

        hosting.layoutSubtreeIfNeeded()
        pumpRunLoop(0.35)
        hosting.layoutSubtreeIfNeeded()
        pumpRunLoop(0.15)
        hosting.layoutSubtreeIfNeeded()

        defer { window.orderOut(nil) }

        guard let rep = hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds) else {
            return nil
        }
        hosting.cacheDisplay(in: hosting.bounds, to: rep)
        return trimmedPNG(from: rep, marginPixels: 24)
    }

    /// Crops the flat background below the last rendered content row so each
    /// evidence PNG is tightly framed (the capture canvas is deliberately tall
    /// to avoid clipping the ScrollView content).
    private func trimmedPNG(from rep: NSBitmapImageRep, marginPixels: Int) -> Data? {
        guard let cg = rep.cgImage else {
            return rep.representation(using: .png, properties: [:])
        }
        let width = cg.width
        let height = cg.height
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        guard let context = CGContext(
            data: nil, width: width, height: height,
            bitsPerComponent: 8, bytesPerRow: 0, space: colorSpace,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        ) else {
            return rep.representation(using: .png, properties: [:])
        }
        context.draw(cg, in: CGRect(x: 0, y: 0, width: width, height: height))
        guard let raw = context.data else {
            return rep.representation(using: .png, properties: [:])
        }
        let bytes = raw.bindMemory(to: UInt8.self, capacity: width * height * 4)

        // The context's byte rows are top-to-bottom (row 0 is the image top).
        let bgIndex = (4 * width + 4) * 4
        let br = bytes[bgIndex], bg = bytes[bgIndex + 1], bb = bytes[bgIndex + 2]

        func isBackground(_ x: Int, _ y: Int) -> Bool {
            let index = (y * width + x) * 4
            let r = bytes[index], g = bytes[index + 1], b = bytes[index + 2]
            return abs(Int(r) - Int(br)) <= 6
                && abs(Int(g) - Int(bg)) <= 6
                && abs(Int(b) - Int(bb)) <= 6
        }

        // Find the lowest (largest row index) row containing a non-background
        // pixel. Sampling every other column is plenty for text/cards.
        var bottomMostContentY = 0
        for y in 0..<height {
            var rowHasContent = false
            for x in stride(from: 0, to: width, by: 2) {
                if !isBackground(x, y) {
                    rowHasContent = true
                    break
                }
            }
            if rowHasContent {
                bottomMostContentY = y
            }
        }

        let cropHeight = min(height, bottomMostContentY + marginPixels)
        guard cropHeight < height else {
            return rep.representation(using: .png, properties: [:])
        }
        // CGImage.cropping keeps the top strip for a rect anchored at y=0.
        guard let cropped = cg.cropping(to: CGRect(x: 0, y: 0, width: width, height: cropHeight)),
              let png = NSBitmapImageRep(cgImage: cropped)
                .representation(using: .png, properties: [:]) else {
            return rep.representation(using: .png, properties: [:])
        }
        return png
    }

    private func writePNG(_ name: String, _ data: Data?, directory: URL) async throws {
        guard let data else {
            XCTFail("failed to render \(name)")
            return
        }
        let url = directory.appendingPathComponent(name)
        try data.write(to: url, options: .atomic)
        print("SHOT_WRITTEN \(name) (\(data.count) bytes)")
    }

    private func pumpRunLoop(_ seconds: TimeInterval) {
        let deadline = Date().addingTimeInterval(seconds)
        while Date() < deadline {
            RunLoop.current.run(mode: .default, before: Date().addingTimeInterval(0.02))
        }
    }

    private func evidenceDirectory() -> URL {
        var dir = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
        for _ in 0..<8 {
            if FileManager.default.fileExists(atPath: dir.appendingPathComponent("Package.swift").path) {
                let repoRoot = dir.deletingLastPathComponent()
                return repoRoot.appendingPathComponent("evidence/item106-cross-island-links/shots",
                                                       isDirectory: true)
            }
            dir = dir.deletingLastPathComponent()
        }
        return URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
            .appendingPathComponent("evidence/item106-cross-island-links/shots", isDirectory: true)
    }
}
#endif
