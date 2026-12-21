import Foundation
import Testing
@testable import HolmKit

/// Regression suite proving Stage 4 P0 fix: all v0.6.0 routine, Today Space, and pin_mini_widget
/// methods are dynamically dispatched through `any HolmEngineClient` rather than statically routed
/// to empty extension default stubs.
@Suite("v0.6.0 dynamic dispatch over any HolmEngineClient & cover patch contract")
struct V060ProtocolDispatchTests {
    @Test("LiveHolmEngineClient dynamically dispatches routines, Today Space, and pin_mini_widget via existential")
    func dynamicDispatchViaExistential() async throws {
        let live = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { 1_797_818_400_000 },
            tzOffsetProvider: { 28_800 }
        )
        _ = try await live.installBundledSeedsIfEmpty()
        let client: any HolmEngineClient = live
        let islandId = "caffeine_tracker"

        let routine = try await client.upsertAgentRoutine(
            UpsertAgentRoutineInput(
                routineId: "r_dispatch_test",
                islandId: islandId,
                title: "晨间简报",
                promptText: "查看今日咖啡因",
                triggerKind: "schedule",
                triggerJson: #"{"hour":9,"minute":0}"#,
                cooldownBucket: "day",
                enabled: true
            )
        )
        #expect(routine.routineId == "r_dispatch_test")
        #expect(routine.readOnly)

        let routines = try await client.listAgentRoutines(islandId: islandId, enabledOnly: true)
        #expect(routines.count == 1)
        #expect(routines[0].routineId == "r_dispatch_test")

        let toggled = try await client.setAgentRoutineEnabled(routineId: "r_dispatch_test", enabled: false)
        #expect(toggled)
        let enabledAfter = try await client.listAgentRoutines(islandId: islandId, enabledOnly: true)
        #expect(enabledAfter.isEmpty)

        let pin = try await client.upsertTodaySpacePin(
            islandId: islandId,
            sortOrder: 0,
            tileSpan: "2",
            showLiveVector: true
        )
        #expect(pin.islandId == islandId)
        #expect(pin.tileSpan == "2")
        #expect(pin.showLiveVector)

        let pins = try await client.listTodaySpacePins()
        #expect(pins.count == 1)
        #expect(pins[0].islandId == islandId)

        let readonlyOut = try await client.dispatchReadonlyRoutineToolCall(
            context: AgentToolContextModel(
                activeIslandId: islandId,
                focusedNodeId: nil,
                focusedRecordId: nil,
                attachedImageRef: nil,
                allowedExportRoots: [],
                sessionId: nil,
                nowMs: 1_797_818_400_000,
                tzOffsetSecs: 28_800,
                locale: "zh-Hans",
                runMutationCount: 0,
                platformUsesFilePicker: true
            ),
            toolName: "add_record",
            argsJson: "{}"
        )
        #expect(!readonlyOut.ok)
        #expect(readonlyOut.errorCode == "routine_tool_forbidden")

        let payloadJson = """
        {
          "widget_kind": "metric_card",
          "target_island_id": "\(islandId)",
          "title": "今日余量",
          "preview_node": {"id": "pin_p", "type": "metric_card", "label": "余量", "value": "400"},
          "pin_node": {"id": "pin_h", "type": "metric_card", "label": "余量", "value": "400"}
        }
        """
        let pinOut = try await client.preparePinMiniWidget(
            islandId: islandId,
            payloadJson: payloadJson,
            nowMs: 1_797_818_400_000,
            tzOffsetSecs: 28_800
        )
        #expect(pinOut.ok)
        #expect(pinOut.previewId != nil)

        #expect(try await client.removeTodaySpacePin(islandId: islandId))
        #expect(try await client.listTodaySpacePins().isEmpty)
        #expect(try await client.deleteAgentRoutine(routineId: "r_dispatch_test"))
    }

    @Test("Cover attachment patch emits canonical meta.update contract")
    func coverAttachmentMetaUpdateContract() throws {
        let validId = String(repeating: "a", count: 64)
        let raw = try #require(LocalVisualGenerator.makeCoverAttachmentMetaPatchJson(attachmentId: validId))
        let obj = try #require(
            JSONSerialization.jsonObject(with: Data(raw.utf8)) as? [String: Any]
        )
        #expect(obj["op"] as? String == "meta.update")
        let patch = try #require(obj["patch"] as? [String: Any])
        #expect(patch["cover_attachment_id"] as? String == validId)
        #expect(obj["field"] == nil)
        #expect(obj["value"] == nil)
    }

    @Test("fromAggregateResult visual_plot payload with nil suggestedQueryId carries data/x/y and deserializes in Rust FFI")
    func visualPlotPayloadDeserializesWithoutSuggestedQuery() async throws {
        let aggJson = """
        {"metric":"caffeine_mg","buckets":[{"key":"Mon","value":120},{"key":"Tue","value":180}]}
        """
        let payload = try #require(
            MiniWidgetPayload.fromAggregateResult(
                islandId: "caffeine_tracker",
                payloadJson: aggJson,
                title: "本周趋势"
            )
        )
        #expect(payload.widgetKind == .visualPlot)
        #expect(payload.suggestedQueryId == nil)
        let previewObj = try #require(
            JSONSerialization.jsonObject(with: Data(payload.previewNodeJson.utf8)) as? [String: Any]
        )
        #expect(previewObj["data"] as? String == "queries.summary")
        #expect(previewObj["x"] as? String == "key")
        #expect(previewObj["y"] as? String == "value")

        let encoded = try #require(payload.canonicalJson())
        let live = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { 1_797_818_400_000 },
            tzOffsetProvider: { 28_800 }
        )
        _ = try await live.installBundledSeedsIfEmpty()
        // Deserialization must succeed (not fail with InvalidInput missing data/x/y).
        do {
            _ = try await live.preparePinMiniWidget(
                islandId: "caffeine_tracker",
                payloadJson: encoded,
                nowMs: 1_797_818_400_000,
                tzOffsetSecs: 28_800
            )
        } catch let HolmEngineError.invalidInput(msg) {
            Issue.record("visual_plot payload failed Rust deserialization: \(msg)")
        } catch {
            // Gate validation failure for missing queries.summary is expected when suggestedQueryId == nil.
        }
    }
}
