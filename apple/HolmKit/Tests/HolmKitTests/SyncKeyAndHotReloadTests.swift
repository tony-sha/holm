import CoreGraphics
import Foundation
import ImageIO
import Testing
import UniformTypeIdentifiers
@testable import HolmKit

// MARK: - Hot-reload spy target

@MainActor
private final class SpyHotReloadTarget: SyncHotReloadTarget {
    var currentIslandId: String? = "caffeine_tracker"
    var isUserInteracting: Bool = false
    private(set) var listRefreshCalls = 0
    private(set) var islandRefreshCalls: [Bool] = []

    func refreshIslandListFromSync() async {
        listRefreshCalls += 1
    }

    func refreshCurrentIslandFromSync(schemaUpdated: Bool) async {
        islandRefreshCalls.append(schemaUpdated)
    }
}

// MARK: - Key Codec, QR Pairing & Hot-Reload Tests

@Suite("Sync Key Codec, QR & Hot-Reload Tests (T-SW-HOT-01)")
struct SyncKeyAndHotReloadTests {
    @Test("Base32 recovery code is 71 chars, enforces CRC-16/CCITT-FALSE, and roundtrips pairing URI")
    func testRecoveryCodeAndPairingURIRoundtrip() throws {
        let masterKey = Data((0..<32).map { UInt8(($0 * 7 + 13) & 0xFF) })
        let code = SyncKeyCodec.recoveryCode(for: masterKey)

        // HLMK1- (6) + 11 groups of 5 chars (55) + 10 hyphens = 71 chars (§2.2.1 / P2-1)
        #expect(code.count == 71)
        #expect(code.hasPrefix("HLMK1-"))
        #expect(SyncKeyCodec.masterKey(fromRecoveryCode: code) == masterKey)
        #expect(SyncKeyCodec.masterKey(fromRecoveryCode: code.lowercased()) == masterKey)

        // Flip 1 character in payload/CRC AND in final padding character -> must reject immediately
        for offset in [10, code.count - 1] {
            var chars = Array(code)
            if chars[offset] == "-" { continue }
            chars[offset] = chars[offset] == "A" ? "B" : "A"
            let corrupted = String(chars)
            #expect(SyncKeyCodec.masterKey(fromRecoveryCode: corrupted) == nil)
        }

        // Pairing URI roundtrip
        let uri = SyncKeyCodec.pairingURI(for: masterKey)
        #expect(uri.hasPrefix("holm://pair/v1?k="))
        #expect(SyncKeyCodec.masterKey(fromPairingURI: uri) == masterKey)

        let service = MockSyncKeyService(fixedKey: masterKey)
        let fromCode = try service.importKeyMaterial(code)
        let fromURI = try service.importKeyMaterial(uri)
        #expect(fromCode.masterKey == masterKey)
        #expect(fromURI.masterKey == masterKey)
        #expect(fromCode.keyFingerprintHex == fromURI.keyFingerprintHex)
    }

    @Test("QR generation and CIDetector image decoding roundtrip pairing URI")
    func testQRGenerateAndDecodeRoundtrip() throws {
        let masterKey = Data(repeating: 0x5A, count: 32)
        let uri = SyncKeyCodec.pairingURI(for: masterKey)

        let cgImage = try #require(SyncPairingQrImageView.makeQRCodeCGImage(from: uri))
        let mutableData = NSMutableData()
        let dest = try #require(
            CGImageDestinationCreateWithData(mutableData, UTType.png.identifier as CFString, 1, nil)
        )
        CGImageDestinationAddImage(dest, cgImage, nil)
        #expect(CGImageDestinationFinalize(dest))

        let decoded = SyncQrImageDecoder.decodeFirstQRCode(from: mutableData as Data)
        #expect(decoded == uri)
        #expect(SyncKeyCodec.masterKey(fromPairingURI: decoded ?? "") == masterKey)
    }

    @Test("SyncSettingsView pre-validation & TimeMachine diagnostic summary formatting")
    @MainActor
    func testImportPreValidationAndDiagnosticFormatting() {
        let masterKey = Data(repeating: 0x22, count: 32)
        let goodCode = SyncKeyCodec.recoveryCode(for: masterKey)
        #expect(SyncSettingsView.previewImportStatus(goodCode)?.isValid == true)
        #expect(SyncSettingsView.previewImportStatus(SyncKeyCodec.pairingURI(for: masterKey))?.isValid == true)
        #expect(SyncSettingsView.previewImportStatus("HLMK1-BAD")?.isValid == false)
        #expect(SyncSettingsView.previewImportStatus("one two three")?.isValid == false)
        #expect(SyncSettingsView.previewImportStatus("a b c d e f g h i j k l")?.isValid == true)

        let diagJson = #"[{"gate":"Gate 3","path":"$.fields[0]","errorCode":"ENUM_INCOMPATIBLE","message":"旧记录仍引用已删除选项"}]"#
        let formatted = TimeMachineSyncBranchesSection.formatDiagnosticSummary(diagJson)
        #expect(formatted?.contains("Gate 3/ENUM_INCOMPATIBLE") == true)
        #expect(formatted?.contains("旧记录仍引用已删除选项") == true)
    }

    @Test("T-SW-HOT-01: new remote island refreshes list; active interaction defers reload until flush")
    @MainActor
    func testHotReloadListRefreshAndInteractionDeferral() async {
        let target = SpyHotReloadTarget()
        let adapter = IslandSyncHotReloadAdapter(target: target)

        // 1. Remote sync adds a brand-new 4th island (does NOT affect currentIslandId).
        // List MUST still refresh so the new island appears in Hub immediately (P1-7).
        await adapter.applySyncReport(
            SyncApplyReport(
                appliedOpsCount: 1,
                affectedIslandIds: ["island_4"],
                newIslandIds: ["island_4"]
            )
        )
        #expect(target.listRefreshCalls == 1)
        #expect(target.islandRefreshCalls.isEmpty)
        #expect(!adapter.pendingSyncRefresh)

        // 2. Remote change affects currentIslandId while user is gesturing / typing.
        target.isUserInteracting = true
        await adapter.applySyncReport(
            SyncApplyReport(
                appliedOpsCount: 2,
                affectedIslandIds: ["caffeine_tracker"],
                schemaUpdatedIslandIds: ["caffeine_tracker"]
            )
        )
        #expect(target.listRefreshCalls == 2)
        #expect(target.islandRefreshCalls.isEmpty)
        #expect(adapter.pendingSyncRefresh)
        #expect(adapter.pendingSchemaUpdated)

        // Flushing while still interacting stays deferred.
        await adapter.flushPendingRefreshIfIdle()
        #expect(target.islandRefreshCalls.isEmpty)
        #expect(adapter.pendingSyncRefresh)

        // 3. Interaction ends -> flushPendingRefreshIfIdle executes deferred schema reload.
        target.isUserInteracting = false
        await adapter.flushPendingRefreshIfIdle()
        #expect(!adapter.pendingSyncRefresh)
        #expect(target.islandRefreshCalls == [true])
    }

    @Test("T-SW-HOT-01: IslandStore + FormDraftStore hot-reload preserves unsaved form drafts")
    @MainActor
    func testIslandStoreHotReloadPreservesFormDrafts() async {
        let engine = HolmEngineService(client: PreviewMockEngineClient())
        let store = IslandStore(engine: engine)
        await store.loadIslands()
        #expect(store.currentIslandId == "caffeine_tracker")

        let draftKey = FormDraftKey(viewId: "add_intake", formNodeId: "intake_form")
        store.formDraftStore.hydrateIfNeeded(
            key: draftKey,
            initialValues: [:],
            fieldDefaults: ["drink": .text(""), "mg": .int(100)]
        )
        store.formDraftStore.setValue(.text("手冲埃塞"), for: draftKey, field: "drink")

        await store.loadSheetView(RouteDestination(viewId: "add_intake"))
        #expect(store.sheetArena != nil)

        // User starts typing -> interaction holds refresh
        store.setInputFocused(true)
        let adapter = IslandSyncHotReloadAdapter(target: store)
        await adapter.applySyncReport(
            SyncApplyReport(
                appliedOpsCount: 1,
                affectedIslandIds: ["caffeine_tracker"],
                schemaUpdatedIslandIds: ["caffeine_tracker"]
            )
        )
        #expect(adapter.pendingSyncRefresh)

        // User finishes typing -> flush runs reloadCurrentIsland + sheetArena while draft stays intact
        store.setInputFocused(false)
        await adapter.flushPendingRefreshIfIdle()
        #expect(!adapter.pendingSyncRefresh)
        #expect(store.formDraftStore.value(for: draftKey, field: "drink") == .text("手冲埃塞"))
        #expect(store.sheetArena != nil)
    }
}
