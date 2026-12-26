#if os(macOS)
import AppKit
import Foundation
import Synchronization
import SwiftUI
import Testing
@testable import HolmKit

private final class ShaperLayoutSecretStore: SecretStore, Sendable {
    private let values = Mutex<[String: String]>([:])

    func saveSecret(_ value: String, for account: String) throws {
        values.withLock { $0[account] = value }
    }

    func loadSecret(for account: String) throws -> String? {
        values.withLock { $0[account] }
    }

    func deleteSecret(for account: String) throws {
        values.withLock { _ = $0.removeValue(forKey: account) }
    }
}

private struct ShaperLayoutDiscovery: LocalDiscoveryProviding {
    func discoverAll() async -> LocalDiscoverySnapshot { .empty }
}

private struct ShaperLayoutSigning: SigningStatusProvider {
    func currentSigningMode() -> CodeSigningMode { .adHocOrUnsigned }
}

@Suite("Shaper Inspector narrow-width layout", .serialized)
struct ShaperInspectorLayoutTests {
    private struct Fixture {
        let store: ModelHubStore
        let directory: URL
        let defaults: UserDefaults
        let suiteName: String
    }

    @MainActor
    private func makeFixture(
        modelDisplayName: String = "DeepSeek V4.1 Flash 1214"
    ) throws -> Fixture {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm-shaper-layout-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let suiteName = "app.holm.shaper-layout.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suiteName))
        defaults.removePersistentDomain(forName: suiteName)

        let store = ModelHubStore(
            secretStore: ShaperLayoutSecretStore(),
            discoveryService: ShaperLayoutDiscovery(),
            profilesDirectoryURL: directory,
            userDefaults: defaults,
            signingStatusProvider: ShaperLayoutSigning()
        )
        let capability = ModelReasoningCapability(
            support: .explicitLevels,
            availableLevels: ["low", "medium", "high"],
            defaultLevel: "medium",
            parameterStyle: .openAiReasoningEffort
        )
        let modelId = "auto/deepseek-v4.1-flash-1214"
        let service = LocalServiceDiscovery(
            providerId: "local_gateway",
            displayName: "Local Gateway",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:3425/v1",
            models: [
                DiscoveredModelRaw(
                    rawId: modelId,
                    displayHint: modelDisplayName,
                    reasoningCapability: capability
                ),
            ],
            latencyMs: 8
        )
        _ = try store.importLocalServiceAsProfile(service, preferredModelId: modelId)
        store.setActiveReasoningEffort("high")
        return Fixture(
            store: store,
            directory: directory,
            defaults: defaults,
            suiteName: suiteName
        )
    }

    @MainActor
    private func cleanup(_ fixture: Fixture) {
        fixture.defaults.removePersistentDomain(forName: fixture.suiteName)
        try? FileManager.default.removeItem(at: fixture.directory)
    }

    @MainActor
    private func controlRow(store: ModelHubStore) -> some View {
        ShaperScopeControlRow(
            badge: ShaperScopeBadge(
                islandId: nil,
                targetIrNodeId: nil,
                targetDisplayLabel: nil
            ),
            modelHub: store,
            reasoningAccessory: AnyView(ReasoningEffortPill(store: store, compact: true)),
            onOpenModelSettings: {}
        )
        .environment(\.colorScheme, .light)
        .tint(.blue)
    }

    @MainActor
    private func measure<V: View>(
        _ view: V,
        width: CGFloat? = nil,
        snapshotName: String
    ) -> CGSize {
        let root: AnyView
        if let width {
            root = AnyView(view.frame(width: width, alignment: .leading))
        } else {
            root = AnyView(view)
        }
        let hosting = NSHostingView(rootView: root)
        let fittingSize = hosting.fittingSize
        let measuredWidth = width ?? fittingSize.width
        let measuredHeight = ceil(fittingSize.height)
        hosting.frame = NSRect(x: 0, y: 0, width: measuredWidth, height: measuredHeight)

        let window = NSWindow(
            contentRect: hosting.frame,
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        window.isReleasedWhenClosed = false
        window.animationBehavior = .none
        window.contentView = hosting
        window.orderFrontRegardless()
        hosting.layoutSubtreeIfNeeded()
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        hosting.layoutSubtreeIfNeeded()

        if let snapshotDir = ProcessInfo.processInfo.environment["HOLM_LAYOUT_SNAPSHOT_DIR"],
           let representation = hosting.bitmapImageRepForCachingDisplay(in: hosting.bounds) {
            hosting.cacheDisplay(in: hosting.bounds, to: representation)
            let directoryURL = URL(fileURLWithPath: snapshotDir, isDirectory: true)
            try? FileManager.default.createDirectory(at: directoryURL, withIntermediateDirectories: true)
            let fileURL = directoryURL.appendingPathComponent("\(snapshotName).png")
            if let data = representation.representation(using: .png, properties: [:]) {
                try? data.write(to: fileURL)
            }
        }
        window.orderOut(nil)
        return CGSize(width: measuredWidth, height: measuredHeight)
    }

    @Test("Scope badge stays single-line and the control row adapts across inspector widths")
    @MainActor
    func testShaperInspectorNarrowWidthLayout() throws {
        let fixture = try makeFixture()
        defer { cleanup(fixture) }
        let store = fixture.store
        let active = try #require(store.activeProfile)
        #expect(store.displayModelName(for: active) == "DeepSeek V4.1 Flash 1214")
        #expect(store.activeReasoningCapability()?.isConfigurable == true)

        let badge = ShaperScopeBadge(
            islandId: nil,
            targetIrNodeId: nil,
            targetDisplayLabel: nil
        )
        .environment(\.colorScheme, .light)
        .tint(.blue)
        let badgeSize = measure(badge, snapshotName: "badge")
        let row268 = measure(controlRow(store: store), width: 268, snapshotName: "row-268")
        let row296 = measure(controlRow(store: store), width: 296, snapshotName: "row-296")
        let row308 = measure(controlRow(store: store), width: 308, snapshotName: "row-308")
        let row408 = measure(controlRow(store: store), width: 408, snapshotName: "row-408")
        if ProcessInfo.processInfo.environment["HOLM_LAYOUT_SNAPSHOT_DIR"] != nil {
            print("SHAPER_LAYOUT badge=\(badgeSize) row268=\(row268) row296=\(row296) row308=\(row308) row408=\(row408)")
        }

        #expect(badgeSize.height <= 30)
        #expect(badgeSize.width >= 70)
        // A wrapped badge makes the row taller than one badge plus one compact control line.
        // The upper bound catches both the old vertical wrapping and an overflowing wide layout.
        for narrowRow in [row268, row296, row308] {
            #expect(narrowRow.height >= badgeSize.height + 16)
            #expect(narrowRow.height <= badgeSize.height + 30)
        }
        #expect(row408.height <= 32)
        #expect(row408.height < row268.height - 10)
    }

    @Test("Long model title keeps the stacked row within its narrow height budget")
    @MainActor
    func testLongModelTitleTruncatesInsideStackedLayout() throws {
        let fixture = try makeFixture(
            modelDisplayName: "DeepSeek V4.1 Flash 1214 Extended Reasoning Preview"
        )
        defer { cleanup(fixture) }
        let store = fixture.store
        let active = try #require(store.activeProfile)
        #expect(store.displayModelName(for: active) == "DeepSeek V4.1 Flash 1214 Extended Reasoning Preview")

        let badge = ShaperScopeBadge(
            islandId: nil,
            targetIrNodeId: nil,
            targetDisplayLabel: nil
        )
        .environment(\.colorScheme, .light)
        .tint(.blue)
        let badgeSize = measure(badge, snapshotName: "badge-long")
        let row268 = measure(controlRow(store: store), width: 268, snapshotName: "row-268-long")
        #expect(row268.height >= badgeSize.height + 16)
        #expect(row268.height <= badgeSize.height + 30)
    }
}
#endif
