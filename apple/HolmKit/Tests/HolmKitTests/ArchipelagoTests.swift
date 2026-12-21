import XCTest
@testable import HolmKit

final class ArchipelagoTests: XCTestCase {
    func testCrossIslandDegradationCodeClassification() {
        XCTAssertTrue(CrossIslandDegradationCode.isCrossIslandDegradation(CrossIslandDegradationCode.targetMissing))
        XCTAssertTrue(CrossIslandDegradationCode.isCrossIslandDegradation(CrossIslandDegradationCode.entityMissing))
        XCTAssertTrue(CrossIslandDegradationCode.isCrossIslandDegradation(CrossIslandDegradationCode.fieldMissing))
        XCTAssertTrue(CrossIslandDegradationCode.isCrossIslandDegradation(CrossIslandDegradationCode.schemaIncompatible))
        XCTAssertFalse(CrossIslandDegradationCode.isCrossIslandDegradation("chart_missing_query"))

        XCTAssertEqual(
            CrossIslandDegradationCode.localizedTitle(for: CrossIslandDegradationCode.targetMissing, isEnglish: true),
            "Source Island Unavailable"
        )
        XCTAssertEqual(
            CrossIslandDegradationCode.localizedTitle(for: CrossIslandDegradationCode.fieldMissing, isEnglish: false),
            "源小岛字段已变更"
        )
    }

    func testGrantRecordActiveStateAndIdentity() {
        let active = CrossIslandGrantRecord(
            sourceIslandId: "caffeine",
            targetIslandId: "ledger",
            capability: .writeRecord,
            grantedAtMs: 1_700_000_000_000,
            revokedAtMs: nil,
            note: "auto bill"
        )
        XCTAssertTrue(active.isActive)
        XCTAssertEqual(active.id, "caffeine->ledger:write_record")

        let revoked = CrossIslandGrantRecord(
            sourceIslandId: "caffeine",
            targetIslandId: "ledger",
            capability: .writeRecord,
            grantedAtMs: 1_700_000_000_000,
            revokedAtMs: 1_700_000_060_000
        )
        XCTAssertFalse(revoked.isActive)
    }

    @MainActor
    func testArchipelagoViewsConstructCleanly() {
        let grant = CrossIslandGrantRecord(
            sourceIslandId: "caffeine",
            targetIslandId: "ledger",
            capability: .dispatchAction,
            grantedAtMs: 1_700_000_000_000
        )
        var toggled: (String, Bool)?
        let managementView = CrossIslandGrantsView(
            grants: [grant],
            islandNames: ["caffeine": "Caffeine", "ledger": "Ledger"],
            filterSourceIslandId: "caffeine",
            onToggleGrant: { g, enabled in toggled = (g.id, enabled) }
        )
        XCTAssertEqual(managementView.grants.count, 1)
        managementView.onToggleGrant(grant, false)
        XCTAssertEqual(toggled?.0, "caffeine->ledger:dispatch_action")
        XCTAssertEqual(toggled?.1, false)

        let req = CrossIslandGrantRequest(
            sourceIslandId: "caffeine",
            sourceIslandName: "Caffeine",
            targetIslandId: "ledger",
            targetIslandName: "Ledger",
            capability: .writeRecord,
            targetEntityOrAction: "expense",
            fieldNames: ["amount", "note"],
            message: "Allow writing expense records?"
        )
        var allowed = false
        let prompt = CrossIslandGrantPromptSheet(
            request: req,
            onAllow: { allowed = true },
            onDeny: { allowed = false }
        )
        prompt.onAllow()
        XCTAssertTrue(allowed)
        prompt.onDeny()
        XCTAssertFalse(allowed)
    }
}
