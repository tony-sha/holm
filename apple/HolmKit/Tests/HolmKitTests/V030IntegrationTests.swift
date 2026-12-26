import Foundation
import Testing
@testable import HolmKit

/// Integration regression tests verifying that every v0.3.0 method on `HolmEngineService`
/// dynamically dispatches through `any HolmEngineClient` to `LiveHolmEngineClient` (never
/// falling back to protocol extension defaults).
@Suite("v0.3.0 HolmEngineService Dynamic Dispatch Integration")
struct V030IntegrationTests {
    @Test("Archipelago grants and schema summary dispatch through HolmEngineService")
    func archipelagoGrantsAndSchemaRoundtrip() async throws {
        let live = try LiveHolmEngineClient.inMemory()
        let ids = try await live.installBundledSeedsIfEmpty()
        #expect(ids.count >= 2)
        let service = HolmEngineService(client: live)

        let src = ids[0]
        let dst = ids[1]

        let initial = try await service.listCrossIslandGrants(sourceIslandId: src)
        #expect(initial.isEmpty)

        try await service.setCrossIslandGrant(
            sourceIslandId: src,
            targetIslandId: dst,
            capability: .writeRecord,
            enabled: true,
            note: "integration test"
        )
        let granted = try await service.listCrossIslandGrants(sourceIslandId: src)
        #expect(granted.count == 1)
        #expect(granted[0].isActive)
        #expect(granted[0].targetIslandId == dst)

        try await service.setCrossIslandGrant(
            sourceIslandId: src,
            targetIslandId: dst,
            capability: .writeRecord,
            enabled: false
        )
        let revoked = try await service.listCrossIslandGrants(sourceIslandId: src)
        #expect(revoked.count == 1)
        #expect(!revoked[0].isActive)

        let brief = try await service.listIslandSchemaSummary(islandId: dst)
        #expect(brief.islandId == dst)
        #expect(!brief.entities.isEmpty)
        #expect(!brief.actionIds.isEmpty)
    }

    @Test("Reminders prefs, schedule, and fire-log deduplication dispatch through HolmEngineService")
    func remindersRoundtripThroughService() async throws {
        let live = try LiveHolmEngineClient.inMemory()
        let ids = try await live.installBundledSeedsIfEmpty()
        let islandId = ids[0]
        let service = HolmEngineService(client: live)

        let defaultPrefs = try await service.getReminderPrefs(scopeId: ReminderConstants.globalScopeId)
        #expect(defaultPrefs.enabled)

        let nowMs: Int64 = 1_797_818_400_000
        try await service.setReminderPrefs(
            scopeId: ReminderConstants.globalScopeId,
            enabled: false,
            quietStartMin: 22 * 60,
            quietEndMin: 7 * 60,
            nowMs: nowMs
        )
        let updated = try await service.getReminderPrefs(scopeId: ReminderConstants.globalScopeId)
        #expect(!updated.enabled)
        #expect(updated.quietStartMin == Int32(22 * 60))

        let first = try await service.recordReminderFired(
            dedupKey: "k_test_1",
            islandId: islandId,
            reminderId: "rem_1",
            firedAtMs: nowMs,
            windowBucket: "2026-12-21"
        )
        let dup = try await service.recordReminderFired(
            dedupKey: "k_test_1",
            islandId: islandId,
            reminderId: "rem_1",
            firedAtMs: nowMs,
            windowBucket: "2026-12-21"
        )
        #expect(first)
        #expect(!dup)

        let logs = try await service.listReminderFireLog(islandId: islandId, limit: 10)
        #expect(logs.count == 1)

        let sched = try await service.computeReminderSchedule(
            nowMs: nowMs,
            tzOffsetSecs: 8 * 3600,
            horizonDays: 3
        )
        #expect(sched.isEmpty)
    }

    @Test("Theme persistence creates a new revision and rejects non-curated accents")
    func themePersistenceThroughService() async throws {
        let live = try LiveHolmEngineClient.inMemory()
        let ids = try await live.installBundledSeedsIfEmpty()
        let islandId = ids[0]
        let service = HolmEngineService(client: live)

        let initial = try await service.getIslandTheme(islandId: islandId)
        #expect(initial.style == .warmClay)

        let desired = HolmThemeSpec(
            style: .cyberTelemetry,
            accent: "cyan",
            surface: .flat,
            typography: .mono,
            density: .compact,
            banner: .grid
        )
        let rev = try await service.setIslandTheme(
            islandId: islandId,
            theme: desired,
            nowMs: 1_797_818_400_000
        )
        #expect(rev.schemaRev == 1)

        let loaded = try await service.getIslandTheme(islandId: islandId)
        #expect(loaded == desired)

        // Switching to E-Ink Mono automatically clears chromatic accent.
        let eink = HolmThemeSpec(
            style: .einkMono,
            accent: "amber",
            surface: .flat,
            typography: .mono,
            density: .comfortable,
            banner: .dots
        )
        _ = try await service.setIslandTheme(
            islandId: islandId,
            theme: eink,
            nowMs: 1_797_818_401_000
        )
        let loadedEink = try await service.getIslandTheme(islandId: islandId)
        #expect(loadedEink.style == .einkMono)
        #expect(loadedEink.accent == nil)
    }

    @Test("Blueprint gallery templates, encode, preview, and commit dispatch through HolmEngineService")
    func blueprintRoundtripThroughService() async throws {
        let live = try LiveHolmEngineClient.inMemory()
        let ids = try await live.installBundledSeedsIfEmpty()
        let islandId = ids[0]
        let service = HolmEngineService(client: live)

        let templates = try await service.listGalleryTemplates()
        #expect(templates.count >= 10)

        let encoded = try await service.encodeIslandBlueprint(
            islandId: islandId,
            gallerySlug: "caffeine_rhythm",
            stripCrossIslandWrites: true
        )
        #expect(encoded.tier == .tier1Gallery)
        #expect(encoded.qrPayload != nil)

        let preview = try await service.previewImportBlueprint(payload: encoded.clipboardPayload)
        #expect(preview.isValid)
        #expect(preview.info.originalIslandId == "caffeine_rhythm")

        let cloned = try await service.commitImportBlueprint(payload: encoded.clipboardPayload)
        #expect(cloned.islandId == "caffeine_rhythm")

        // Importing the same blueprint again triggers conflict auto-rename.
        let secondPreview = try await service.previewImportBlueprint(payload: encoded.clipboardPayload)
        #expect(secondPreview.isValid)
        #expect(secondPreview.info.renamedDueToConflict)
    }
}
