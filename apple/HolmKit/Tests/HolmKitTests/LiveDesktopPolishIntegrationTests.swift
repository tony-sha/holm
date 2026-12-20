import Foundation
import Testing
@testable import HolmKit

/// Live Swift <-> Rust UniFFI coverage for Direction 1 (desktop polish): `loadMenubarSnapshot`,
/// `desktop_column` mapping, `refine_shape` / `cancel_refine` and `SessionBusy`.
@Suite("Live Desktop Polish UniFFI Integration Tests")
struct LiveDesktopPolishIntegrationTests {
    private static let fixedNowMs: Int64 = 1_800_000_000_000
    private static let tzOffsetSecs: Int32 = 8 * 3600

    private func makeLiveClient() async throws -> LiveHolmEngineClient {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        _ = try await client.installBundledSeedsIfEmpty()
        return client
    }

    @Test("loadMenuBarSnapshot returns compact pill + arena for all bundled seeds via the real engine")
    func testMenuBarSnapshotForBundledSeeds() async throws {
        let client = try await makeLiveClient()
        let service = HolmEngineService(client: client)

        for islandId in ["caffeine_tracker", "daily_ledger", "habit_pulse"] {
            let snapshot = try await service.loadMenuBarSnapshot(
                islandId: islandId,
                nowMs: Self.fixedNowMs,
                tzOffsetSecs: Self.tzOffsetSecs
            )
            #expect(snapshot.islandId == islandId)
            #expect(!snapshot.islandName.isEmpty)
            #expect(!snapshot.sfSymbol.isEmpty)
            #expect(!snapshot.pillText.isEmpty)
            #expect(snapshot.arena.rootNode != nil)
            #expect(snapshot.arena.snapshotSeq > 0)
        }

        // Explicit snapshotSeq is forwarded unchanged to Rust (stale-response guard contract).
        let explicit = try await client.loadMenuBarSnapshot(
            islandId: "daily_ledger",
            viewState: [:],
            snapshotSeq: 4242,
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(explicit.arena.snapshotSeq == 4242)
        #expect(explicit.pillText.hasPrefix("¥"))

        await #expect(throws: HolmEngineError.self) {
            _ = try await client.loadMenuBarSnapshot(
                islandId: "does_not_exist",
                viewState: [:],
                snapshotSeq: 0,
                nowMs: Self.fixedNowMs,
                tzOffsetSecs: Self.tzOffsetSecs
            )
        }
    }

    @Test("refineShape / cancelRefine / SessionBusy / desktopColumn round-trip through the real engine")
    func testRefineCancelBusyAndDesktopColumn() async throws {
        let client = try await makeLiveClient()
        let service = HolmEngineService(client: client)
        let revisionsBefore = try await service.listRevisions(islandId: "caffeine_tracker")

        let step0 = try await service.beginShape(
            islandId: "caffeine_tracker",
            targetIrNodeId: "sec_quick_add",
            userInstruction: "把快捷打卡区设为通栏"
        )
        guard case let .needLlm(sessionId, attempt, _, _, _) = step0 else {
            Issue.record("Expected needLlm, got \(step0)")
            return
        }
        #expect(attempt == 1)

        // Refining while round 0 is still in flight must surface SessionBusy.
        do {
            _ = try await service.refineShape(
                sessionId: sessionId,
                followUpInstruction: "过早追问",
                targetIrNodeId: nil
            )
            Issue.record("Expected SessionBusy while round 0 is in flight")
        } catch let HolmEngineError.coreFailure(message) {
            #expect(message.hasPrefix("SessionBusy:"))
        }

        let round0 = """
        {"kind":"patch","summary":"快捷打卡通栏","ops":[{"op":"ui.update_node","view_id":"home","node_id":"sec_quick_add","props_patch":{"column":"full"}}]}
        """
        let preview0 = try await service.stepShape(sessionId: sessionId, rawLlmOutput: round0)
        guard case let .readyForPreview(_, _, _, _, previewArena0, _) = preview0 else {
            Issue.record("Expected readyForPreview, got \(preview0)")
            return
        }
        #expect(previewArena0.arenaNodes(withIrNodeId: "sec_quick_add").first?.desktopColumn == .full)

        // Round 1 starts and is cancelled: the round-0 preview must remain committable.
        let refine1 = try await service.refineShape(
            sessionId: sessionId,
            followUpInstruction: "改为右栏",
            targetIrNodeId: "sec_quick_add"
        )
        guard case let .needLlm(_, refineAttempt, _, _, _) = refine1 else {
            Issue.record("Expected needLlm for refine round, got \(refine1)")
            return
        }
        #expect(refineAttempt == 1)
        try await service.cancelRefine(sessionId: sessionId)

        // Round 2: refine again and complete it; commit must produce exactly one new revision.
        _ = try await service.refineShape(
            sessionId: sessionId,
            followUpInstruction: "改为右栏",
            targetIrNodeId: "sec_quick_add"
        )
        let round2 = """
        {"kind":"patch","summary":"快捷打卡改右栏","ops":[{"op":"ui.update_node","view_id":"home","node_id":"sec_quick_add","props_patch":{"column":"right"}}]}
        """
        let preview2 = try await service.stepShape(sessionId: sessionId, rawLlmOutput: round2)
        guard case let .readyForPreview(_, _, _, _, previewArena2, _) = preview2 else {
            Issue.record("Expected readyForPreview for refine round, got \(preview2)")
            return
        }
        #expect(previewArena2.arenaNodes(withIrNodeId: "sec_quick_add").first?.desktopColumn == .right)

        let committed = try await service.commitShape(sessionId: sessionId)
        let revisionsAfter = try await service.listRevisions(islandId: "caffeine_tracker")
        #expect(revisionsAfter.count == revisionsBefore.count + 1)
        #expect(revisionsAfter.first?.revId == committed.revId)

        let committedArena = try await service.loadIslandSnapshot(
            islandId: "caffeine_tracker",
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(committedArena.arenaNodes(withIrNodeId: "sec_quick_add").first?.desktopColumn == .right)
    }

    @Test("Refine rounds reuse the 6-attempt self-heal budget and keep the prior preview on exhaustion")
    func testRefineSelfHealBudgetPreservesPreview() async throws {
        let client = try await makeLiveClient()
        let service = HolmEngineService(client: client)

        let step0 = try await service.beginShape(
            islandId: "caffeine_tracker",
            targetIrNodeId: "sec_quick_add",
            userInstruction: "设为通栏"
        )
        guard case let .needLlm(sessionId, _, _, _, _) = step0 else {
            Issue.record("Expected needLlm, got \(step0)")
            return
        }
        let round0 = """
        {"kind":"patch","summary":"通栏","ops":[{"op":"ui.update_node","view_id":"home","node_id":"sec_quick_add","props_patch":{"column":"full"}}]}
        """
        _ = try await service.stepShape(sessionId: sessionId, rawLlmOutput: round0)

        _ = try await service.refineShape(
            sessionId: sessionId,
            followUpInstruction: "故意失败的追问",
            targetIrNodeId: nil
        )
        for expectedAttempt in 2...6 {
            let distinctFailure = """
            {"kind":"patch","summary":"合成失败","ops":[{"op":"ui.remove_node","view_id":"home","node_id":"missing_\(expectedAttempt)"}]}
            """
            let step = try await service.stepShape(sessionId: sessionId, rawLlmOutput: distinctFailure)
            guard case let .needLlm(_, attempt, _, _, _) = step else {
                Issue.record("Expected needLlm for attempt \(expectedAttempt), got \(step)")
                return
            }
            #expect(Int(attempt) == expectedAttempt)
        }
        let final = try await service.stepShape(sessionId: sessionId, rawLlmOutput: "not json")
        guard case .failed = final else {
            Issue.record("Expected failed after 6 attempts, got \(final)")
            return
        }

        // Round-0 preview survives the failed refine round and is still committable.
        let committed = try await service.commitShape(sessionId: sessionId)
        #expect(!committed.revId.isEmpty)
    }
}

private extension ResolvedArena {
    func arenaNodes(withIrNodeId id: String) -> [FlatResolvedNode] {
        nodes.filter { $0.irNodeId == id }
    }
}
