import Foundation
import Testing
@testable import HolmKit

private actor LiveStubLlmClient: LlmCompleting {
    private var responses: [String]
    private(set) var receivedUserPrompts: [String] = []

    init(responses: [String]) {
        self.responses = responses
    }

    func complete(system: String, user: String) async throws -> String {
        receivedUserPrompts.append(user)
        if responses.isEmpty {
            return "{}"
        }
        return responses.removeFirst()
    }
}

@Suite("Live Swift <-> Rust UniFFI End-to-End Integration Tests")
struct LiveEngineIntegrationTests {
    private static let fixedNowMs: Int64 = 1_800_000_000_000
    private static let tzOffsetSecs: Int32 = 8 * 3600

    private func makeLiveClient() async throws -> LiveHolmEngineClient {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        let installed = try await client.installBundledSeedsIfEmpty()
        #expect(installed == ["caffeine_tracker", "daily_ledger", "habit_pulse"])
        // Idempotent re-install should succeed without duplicating islands.
        let reinstalled = try await client.installBundledSeedsIfEmpty()
        #expect(reinstalled == ["caffeine_tracker", "daily_ledger", "habit_pulse"])
        return client
    }

    @Test("Installs 3 real seeds and verifies flat Arena, RefreshPolicy, and renderId vs irNodeId")
    func testSeedsLoadArenasAndRefreshPolicies() async throws {
        let client = try await makeLiveClient()
        let service = HolmEngineService(client: client)

        let islands = try await service.listIslands()
        #expect(islands.count == 3)
        let ids = Set(islands.map(\.islandId))
        #expect(ids == ["caffeine_tracker", "daily_ledger", "habit_pulse"])

        let caffeineArena = try await service.loadIslandSnapshot(
            islandId: "caffeine_tracker",
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(caffeineArena.refreshPolicy == .onMinuteTick)
        guard case let .page(caffeinePage)? = caffeineArena.rootNode?.kind else {
            Issue.record("Expected root Page node for caffeine_tracker")
            return
        }
        #expect(caffeinePage.title == "咖啡因雷达")
        #expect(!caffeinePage.toolbarIndices.isEmpty)
        #expect(caffeineArena.nodes.contains { node in
            if case let .list(listProps) = node.kind {
                return listProps.emptyStateIndex != nil
            }
            return false
        })

        let ledgerArena = try await service.loadIslandSnapshot(
            islandId: "daily_ledger",
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        // daily_ledger uses in_month / format_month which depend on the current calendar day boundary.
        #expect(ledgerArena.refreshPolicy == .onDayBoundary)

        let habitArena = try await service.loadIslandSnapshot(
            islandId: "habit_pulse",
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(habitArena.refreshPolicy == .onDayBoundary)
    }

    @Test("Executes actions across all 3 seeds, validates fieldErrors, and verifies formula updates")
    func testActionsAcrossAllThreeSeedsAndValidation() async throws {
        let client = try await makeLiveClient()
        let service = HolmEngineService(client: client)

        // 1. Caffeine: validate failure returns fieldErrors; valid creation + quick_add updates metrics & distinct renderIds.
        let confirmSpec = try await client.getActionConfirm(islandId: "caffeine_tracker", actionId: "delete_entry")
        #expect(confirmSpec?.isDestructive == true)

        let invalidOutcome = try await service.executeAction(
            islandId: "caffeine_tracker",
            actionId: "create_entry",
            formDraft: [
                "drink": .text(""),
                "mg": .float(150.0),
                "taken_at": .timestampMs(Self.fixedNowMs),
            ],
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(invalidOutcome.succeeded == false)
        #expect(invalidOutcome.mutated == false)
        #expect(invalidOutcome.fieldErrors.contains { $0.field == "create_input_drink" })

        let createOutcome = try await service.executeAction(
            islandId: "caffeine_tracker",
            actionId: "create_entry",
            formDraft: [
                "drink": .text("手冲瑰夏"),
                "mg": .float(120.0),
                "size_ml": .float(250.0),
                "taken_at": .timestampMs(Self.fixedNowMs),
                "note": .text("浅烘"),
            ],
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(createOutcome.succeeded == true)
        #expect(createOutcome.mutated == true)

        // P1-1 regression: listIslands() returns live SQLite active recordCount (1 for caffeine_tracker).
        let postInsertIslands = try await service.listIslands()
        #expect(postInsertIslands.first { $0.islandId == "caffeine_tracker" }?.recordCount == 1)
        #expect(postInsertIslands.first { $0.islandId == "daily_ledger" }?.recordCount == 0)

        let quickAddOutcome = try await service.executeAction(
            islandId: "caffeine_tracker",
            actionId: "quick_add",
            args: [
                "drink": .text("浓缩咖啡"),
                "mg": .text("65"),
                "size_ml": .text("30"),
            ],
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(quickAddOutcome.succeeded == true)

        let caffeineSnap2 = try await service.loadIslandSnapshot(
            islandId: "caffeine_tracker",
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let rowNodes = caffeineSnap2.arenaNodes(withIrNodeId: "row_today_entry")
        #expect(rowNodes.count == 2)
        #expect(Set(rowNodes.map(\.renderId)).count == 2)
        #expect(rowNodes.allSatisfy { $0.renderId.hasPrefix("row_today_entry#") })
        for row in rowNodes {
            if case let .recordRow(props) = row.kind {
                #expect(props.onDeleteAction?.actionId == "delete_entry")
                #expect(props.onDeleteAction?.confirm?.isDestructive == true)
            } else {
                Issue.record("Expected RecordRow node")
            }
        }
        let totalCard = caffeineSnap2.nodes.first { $0.irNodeId == "card_today_total" }
        if case let .metricCard(cardProps)? = totalCard?.kind {
            #expect(cardProps.value == "185 mg")
        } else {
            Issue.record("Expected card_today_total metricCard")
        }

        // 2. Daily ledger: create expense records, check category share progress & search filter.
        let tx1 = try await service.executeAction(
            islandId: "daily_ledger",
            actionId: "create_tx",
            formDraft: [
                "title": .text("精品午餐"),
                "amount": .float(60.0),
                "kind": .text("expense"),
                "category": .text("餐饮"),
                "spent_at": .timestampMs(Self.fixedNowMs),
            ],
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(tx1.succeeded == true)

        let tx2 = try await service.executeAction(
            islandId: "daily_ledger",
            actionId: "create_tx",
            formDraft: [
                "title": .text("地铁通勤"),
                "amount": .float(40.0),
                "kind": .text("expense"),
                "category": .text("交通"),
                "spent_at": .timestampMs(Self.fixedNowMs),
            ],
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(tx2.succeeded == true)

        let ledgerSnap = try await service.loadIslandSnapshot(
            islandId: "daily_ledger",
            viewId: "home",
            viewState: ["search": .text("午餐")],
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        let filteredRows = ledgerSnap.arenaNodes(withIrNodeId: "row_transaction")
        #expect(filteredRows.count == 1)
        if case let .recordRow(txRow)? = filteredRows.first?.kind {
            #expect(txRow.title == "精品午餐")
        }
        let breakdownRows = ledgerSnap.arenaNodes(withIrNodeId: "row_category_share")
        #expect(breakdownRows.count == 2)
        if case let .recordRow(topCategory)? = breakdownRows.first?.kind {
            #expect(topCategory.title == "餐饮")
            #expect(abs((topCategory.progress ?? 0) - 0.6) < 0.01)
        }

        // 3. Habit pulse: branch toggle_today_checkin creates then removes today's checkin.
        let toggleOn = try await service.executeAction(
            islandId: "habit_pulse",
            actionId: "toggle_today_checkin",
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(toggleOn.succeeded == true)
        let streakAfterOn = toggleOn.arena?.nodes.first { $0.irNodeId == "card_streak" }
        if case let .metricCard(props)? = streakAfterOn?.kind {
            #expect(props.value == "1 天")
        } else {
            Issue.record("Expected card_streak metricCard after toggle on")
        }

        let toggleOff = try await service.executeAction(
            islandId: "habit_pulse",
            actionId: "toggle_today_checkin",
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(toggleOff.succeeded == true)
        let streakAfterOff = toggleOff.arena?.nodes.first { $0.irNodeId == "card_streak" }
        if case let .metricCard(props)? = streakAfterOff?.kind {
            #expect(props.value == "0 天")
        } else {
            Issue.record("Expected card_streak metricCard after toggle off")
        }
    }

    @Test("ShaperCoordinator self-heals via real Rust engine, previews real data, commits, rolls back, and exports JSON")
    @MainActor
    func testRealShaperStepLoopTimeMachineAndExport() async throws {
        let client = try await makeLiveClient()
        let service = HolmEngineService(client: client)

        // Insert a real caffeine record first (must NEVER leak to LLM prompt and NEVER be lost on rollback).
        let createOutcome = try await service.executeAction(
            islandId: "caffeine_tracker",
            actionId: "create_entry",
            formDraft: [
                "drink": .text("SECRET_PII_LATTE_99"),
                "mg": .float(115.0),
                "size_ml": .float(320.0),
                "taken_at": .timestampMs(Self.fixedNowMs),
                "note": .text("SECRET_NOTE_ALPHA"),
            ],
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(createOutcome.succeeded == true)

        // Attempt 1 intentionally tries invalid `children` props_patch; Attempt 2 heals with schema.add_field + ui.update_node.
        let invalidPatch = """
        {"kind":"patch","summary":"bad","ops":[{"op":"ui.update_node","view_id":"home","node_id":"card_active_mg","props_patch":{"children":[]}}]}
        """
        let validPatch = """
        {"kind":"patch","summary":"新增冰饮标记并高亮当前体内残留卡片","ops":[{"op":"schema.add_field","entity":"entry","field":"is_iced","spec":{"field_type":"bool","required":true,"default":false}},{"op":"ui.update_node","view_id":"home","node_id":"card_active_mg","props_patch":{"tone":"warning"}}]}
        """
        let llm = LiveStubLlmClient(responses: [invalidPatch, validPatch])
        let coordinator = ShaperCoordinator(engine: service, llmClient: llm)

        let task = coordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "card_active_mg",
            instruction: "新增冰饮字段并把体内残留卡片改为警告色调"
        )
        await task.value

        let prompts = await llm.receivedUserPrompts
        #expect(prompts.count == 2)
        // Privacy by design: real SQLite records must never appear in prompts.
        #expect(prompts.allSatisfy { !$0.contains("SECRET_PII_LATTE_99") && !$0.contains("SECRET_NOTE_ALPHA") })
        // Second prompt should carry redacted diagnostic feedback for self-healing.
        #expect(prompts[1].contains("children") || prompts[1].contains("Gate"))

        guard case let .preview(_, summary, changes, previewArena) = coordinator.phase else {
            Issue.record("Expected preview phase, got \(coordinator.phase)")
            return
        }
        #expect(summary == "新增冰饮标记并高亮当前体内残留卡片")
        #expect(!changes.isEmpty)

        // Preview arena must render the real SQLite record and mark `card_active_mg` as modified.
        let previewCard = previewArena.nodes.first { $0.irNodeId == "card_active_mg" }
        #expect(previewCard?.diffStatus == .modified)
        if case let .metricCard(props)? = previewCard?.kind {
            #expect(props.tone == .warning)
        } else {
            Issue.record("Expected MetricCard in previewArena")
        }
        #expect(previewArena.nodes.contains { node in
            if case let .recordRow(row) = node.kind {
                return row.title == "SECRET_PII_LATTE_99"
            }
            return false
        })

        let committedRev = try await coordinator.applyPreview()
        #expect(committedRev.schemaRev == 2)
        #expect(committedRev.islandId == "caffeine_tracker")

        // Time Machine: list revisions and rollback to v1 without losing records.
        let revisionsBeforeRollback = try await service.listRevisions(islandId: "caffeine_tracker")
        #expect(revisionsBeforeRollback.count == 2)
        #expect(revisionsBeforeRollback.first?.isHead == true)
        #expect(revisionsBeforeRollback.first?.schemaRev == 2)
        let v1Rev = try #require(revisionsBeforeRollback.last)
        #expect(v1Rev.schemaRev == 1)
        #expect(v1Rev.isHead == false)

        let rolledBackRev = try await service.rollbackToRevision(islandId: "caffeine_tracker", revId: v1Rev.revId)
        #expect(rolledBackRev.schemaRev == 3)
        #expect(rolledBackRev.isHead == true)

        let revisionsAfterRollback = try await service.listRevisions(islandId: "caffeine_tracker")
        #expect(revisionsAfterRollback.count == 3)

        let reloadedAfterRollback = try await service.loadIslandSnapshot(
            islandId: "caffeine_tracker",
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(reloadedAfterRollback.nodes.contains { node in
            if case let .recordRow(row) = node.kind {
                return row.title == "SECRET_PII_LATTE_99"
            }
            return false
        })

        // Escape-hatch JSON export preserves all 3 revisions and the real record.
        let exportedJson = try await service.exportIslandJson(islandId: "caffeine_tracker")
        let data = try #require(exportedJson.data(using: .utf8))
        let jsonObj = try #require(try JSONSerialization.jsonObject(with: data) as? [String: Any])
        let exportedRevs = try #require(jsonObj["revisions"] as? [[String: Any]])
        let exportedRecords = try #require(jsonObj["records"] as? [[String: Any]])
        #expect(exportedRevs.count == 3)
        #expect(exportedRecords.count == 1)
    }

    @Test("File-backed SQLite persistence, IslandStore sheet form flow, and L3 island creation")
    @MainActor
    func testFilePersistenceIslandStoreSheetFormAndL3Create() async throws {
        let tmpDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_live_it_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tmpDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmpDir) }
        let dbPath = tmpDir.appendingPathComponent("holm.sqlite").path

        let liveNowMs = Int64(Date().timeIntervalSince1970 * 1000)

        do {
            let client = try LiveHolmEngineClient(
                dbPath: dbPath,
                nowMsProvider: { liveNowMs },
                tzOffsetProvider: { Self.tzOffsetSecs }
            )
            _ = try await client.installBundledSeedsIfEmpty()
            let service = HolmEngineService(client: client)
            let store = IslandStore(engine: service)
            await store.loadIslands()
            await store.selectIsland("caffeine_tracker")
            #expect(store.currentViewId == "home")

            // Open create_entry sheet via action
            await store.triggerAction(ActionInvocation(actionId: "open_create"))
            #expect(store.presentedSheet?.viewId == "create_entry")
            #expect(store.sheetArena != nil)

            // Submit invalid form draft -> stays on sheet with fieldErrors
            let formProps = FormProps(
                entity: "entry",
                mode: .create,
                submitActionId: "create_entry"
            )
            let formKey = FormDraftKey(viewId: "create_entry", formNodeId: "form_create_entry")
            store.formDraftStore.setValue(.text(""), for: formKey, field: "drink")
            store.formDraftStore.setValue(.float(100), for: formKey, field: "mg")
            await store.submitForm(form: formProps, viewId: "create_entry", formNodeId: "form_create_entry")
            #expect(store.presentedSheet != nil)
            #expect(store.formDraftStore.errorMessage(for: formKey, field: "create_input_drink") != nil)

            // Fix draft and submit -> dismisses sheet and reloads home arena (not overwriting home with sheet!)
            store.formDraftStore.setValue(.text("冷萃咖啡"), for: formKey, field: "drink", nodeId: "create_input_drink")
            #expect(store.formDraftStore.errorMessage(for: formKey, field: "create_input_drink") == nil)
            store.formDraftStore.setValue(.timestampMs(liveNowMs), for: formKey, field: "taken_at")
            await store.submitForm(form: formProps, viewId: "create_entry", formNodeId: "form_create_entry")

            #expect(store.presentedSheet == nil)
            #expect(store.currentViewId == "home")
            if case let .page(homePage)? = store.arena?.rootNode?.kind {
                #expect(homePage.title == "咖啡因雷达")
            } else {
                Issue.record("Expected home Page arena after dismissing create sheet")
            }
            #expect(store.arena?.nodes.contains { node in
                if case let .recordRow(row) = node.kind {
                    return row.title == "冷萃咖啡"
                }
                return false
            } == true)

            // L3 CreateIsland via ShaperCoordinator
            let createIslandJson = """
            {
              "kind": "create_island",
              "ir_version": "0.5",
              "meta": {
                "island_id": "reading_log",
                "name": "读书笔记",
                "description": "记录阅读书目与页数",
                "icon": "book.fill",
                "accent": "teal",
                "capabilities": ["local_storage"]
              },
              "schema": {
                "entities": {
                  "book": {
                    "label": "书目",
                    "fields": {
                      "title": { "field_type": "text", "required": true },
                      "pages": { "field_type": "number", "required": false, "default": 0 }
                    }
                  }
                }
              },
              "state": {},
              "queries": {
                "all_books": { "entity": "book", "limit": 20 }
              },
              "views": {
                "home": {
                  "id": "home_page",
                  "type": "page",
                  "title": "读书笔记",
                  "children": [
                    {
                      "id": "sec_books",
                      "type": "section",
                      "title": "书架",
                      "children": [
                        {
                          "id": "list_books",
                          "type": "list",
                          "data": "queries.all_books",
                          "item_template": {
                            "id": "row_book",
                            "type": "record_row",
                            "title": "{{item.title}}",
                            "trailing": "{{item.pages}} 页"
                          },
                          "empty_state": {
                            "id": "empty_books",
                            "type": "empty_state",
                            "title": "暂无书籍",
                            "subtitle": "添加你的第一本书"
                          }
                        }
                      ]
                    }
                  ]
                }
              },
              "actions": {}
            }
            """
            let llm = LiveStubLlmClient(responses: [createIslandJson])
            let coordinator = ShaperCoordinator(engine: service, llmClient: llm)
            let task = coordinator.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "做一个读书笔记岛")
            await task.value
            let newRev = try await coordinator.applyPreview()
            #expect(newRev.islandId == "reading_log")
            #expect(newRev.schemaRev == 1)
        }

        // Reopen SQLite file and confirm both the record and the 4th island persisted on disk.
        let reopened = try LiveHolmEngineClient(
            dbPath: dbPath,
            nowMsProvider: { liveNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )
        let persistedIslands = try await reopened.listIslands()
        #expect(persistedIslands.count == 4)
        #expect(persistedIslands.contains { $0.islandId == "reading_log" })

        let persistedCaffeine = try await reopened.loadIslandSnapshot(
            islandId: "caffeine_tracker",
            viewId: "home",
            params: [:],
            viewState: [:],
            nowMs: liveNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(persistedCaffeine.nodes.contains { node in
            if case let .recordRow(row) = node.kind {
                return row.title == "冷萃咖啡"
            }
            return false
        })
    }

    @Test("Exhausts 6 Shaper self-heal retries into .failed and rejects incompatible rollback via Gate 3 (P1-6)")
    @MainActor
    func testLiveFailurePathsMaxRetriesAndGate3RollbackRejection() async throws {
        let client = try await makeLiveClient()
        let service = HolmEngineService(client: client)

        // 1. Exhaust all 6 LLM attempts on real Rust Shaper Step Loop -> .failed with diagnostics
        let badPatch = """
        {"kind":"patch","summary":"bad","ops":[{"op":"ui.update_node","view_id":"home","node_id":"card_active_mg","props_patch":{"children":[]}}]}
        """
        let failingLlm = LiveStubLlmClient(responses: Array(repeating: badPatch, count: 6))
        let failingCoordinator = ShaperCoordinator(engine: service, llmClient: failingLlm)

        let failTask = failingCoordinator.startShaping(
            islandId: "caffeine_tracker",
            targetIrNodeId: "card_active_mg",
            instruction: "测试超出重试上限"
        )
        await failTask.value

        guard case let .failed(failMsg, diagnostics) = failingCoordinator.phase else {
            Issue.record("Expected .failed phase after 6 bad attempts, got \(failingCoordinator.phase)")
            return
        }
        #expect(!failMsg.isEmpty)
        #expect(!diagnostics.isEmpty)

        // 2. Non-existent rollback returns HolmEngineError.revisionNotFound
        await #expect(throws: HolmEngineError.self) {
            _ = try await service.rollbackToRevision(islandId: "caffeine_tracker", revId: "non_existent_rev")
        }

        // 3. Create L3 island at v1 whose query has `10 / ratio > 0` (passes when table is empty),
        //    patch v2 to safe `ratio >= 0`, insert `ratio = 0`, then rollback to v1 -> Gate 3 rejects!
        let v1CreateJson = """
        {
          "kind": "create_island",
          "ir_version": "0.5",
          "meta": {
            "island_id": "division_guard",
            "name": "除零回滚拦截测试",
            "icon": "bolt.fill",
            "accent": "amber",
            "capabilities": ["local_storage"]
          },
          "schema": {
            "entities": {
              "sample": {
                "label": "样本",
                "fields": {
                  "ratio": { "field_type": "number", "required": true }
                }
              }
            }
          },
          "state": {},
          "queries": {
            "safe_items": {
              "entity": "sample",
              "filter": "10 / ratio > 0",
              "limit": 20
            }
          },
          "views": {
            "home": {
              "id": "home_page",
              "type": "page",
              "title": "样本",
              "children": [
                {
                  "id": "sec_main",
                  "type": "section",
                  "title": "列表",
                  "children": [
                    {
                      "id": "btn_add_sample",
                      "type": "button",
                      "label": "添加样本",
                      "action": {
                        "action": "add_sample",
                        "params": { "ratio": "1" }
                      }
                    },
                    {
                      "id": "list_samples",
                      "type": "list",
                      "data": "queries.safe_items",
                      "item_template": {
                        "id": "row_sample",
                        "type": "record_row",
                        "title": "{{item.ratio}}"
                      },
                      "empty_state": {
                        "id": "empty_samples",
                        "type": "empty_state",
                        "title": "暂无样本",
                        "subtitle": "空"
                      }
                    }
                  ]
                }
              ]
            }
          },
          "actions": {
            "add_sample": {
              "steps": [
                {
                  "op": "insert_record",
                  "entity": "sample",
                  "data": { "ratio": "args.ratio" }
                }
              ]
            }
          }
        }
        """
        let v2PatchJson = """
        {
          "kind": "patch",
          "summary": "修复查询允许 ratio 为 0",
          "ops": [
            {
              "op": "query.upsert",
              "query_id": "safe_items",
              "spec": { "entity": "sample", "filter": "ratio >= 0", "limit": 20 }
            }
          ]
        }
        """
        let l3Llm = LiveStubLlmClient(responses: [v1CreateJson])
        let l3Coord = ShaperCoordinator(engine: service, llmClient: l3Llm)
        let t1 = l3Coord.startShaping(islandId: nil, targetIrNodeId: nil, instruction: "创建测试岛")
        await t1.value
        guard case .preview = l3Coord.phase else {
            Issue.record("Expected l3Coord preview, got \(l3Coord.phase)")
            return
        }
        let v1Rev = try await l3Coord.applyPreview()
        #expect(v1Rev.schemaRev == 1)

        let patchLlm = LiveStubLlmClient(responses: [v2PatchJson])
        let patchCoord = ShaperCoordinator(engine: service, llmClient: patchLlm)
        let t2 = patchCoord.startShaping(islandId: "division_guard", targetIrNodeId: nil, instruction: "允许 0")
        await t2.value
        guard case .preview = patchCoord.phase else {
            Issue.record("Expected patchCoord preview, got \(patchCoord.phase)")
            return
        }
        _ = try await patchCoord.applyPreview()

        let insertZero = try await service.executeAction(
            islandId: "division_guard",
            actionId: "add_sample",
            args: ["ratio": .float(0.0)],
            viewId: "home",
            nowMs: Self.fixedNowMs,
            tzOffsetSecs: Self.tzOffsetSecs
        )
        #expect(insertZero.succeeded == true)

        do {
            _ = try await service.rollbackToRevision(islandId: "division_guard", revId: v1Rev.revId)
            Issue.record("Expected Gate 3 to reject rollback to v1 when ratio=0 record triggers division by zero")
        } catch let HolmEngineError.coreFailure(msg) {
            #expect(msg.contains("Gate 3"))
        }
    }

    @Test("Fresh cold start seeds all 4 coding-agent starter islands once in canonical order")
    func testFreshColdStartSeedsFourStarterIslandsOnce() async throws {
        let client = try LiveHolmEngineClient.inMemory(
            nowMsProvider: { Self.fixedNowMs },
            tzOffsetProvider: { Self.tzOffsetSecs }
        )

        let installed = try await client.seedMissingStarterIslandsOnce()
        #expect(installed == HolmSeedLoader.starterSeedNames)
        #expect(installed.count == 4)
        #expect(await client.hasSeededStarterIslandsOnce() == true)

        let islands = try await client.listIslands()
        #expect(islands.map(\.islandId) == HolmSeedLoader.starterSeedNames)

        // Second call is strictly a no-op.
        let secondRun = try await client.seedMissingStarterIslandsOnce()
        #expect(secondRun.isEmpty)
    }

    @Test("Legacy 3-island DB upgrades losslessly once, skips tombstones, and never resurrects deleted islands")
    func testLegacyUpgradeOneTimeLosslessAndNoResurrection() async throws {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("holm_ws2_migration_\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tempDir) }
        let dbPath = tempDir.appendingPathComponent("legacy.sqlite").path

        // 1. Construct a legacy DB with 3 classic islands + 1 real user record + 1 deleted pre-upgrade tombstone (`agent_task_inbox`).
        do {
            let legacy = try LiveHolmEngineClient(
                dbPath: dbPath,
                nowMsProvider: { Self.fixedNowMs },
                tzOffsetProvider: { Self.tzOffsetSecs }
            )
            let classics = try await legacy.installBundledSeedsIfEmpty()
            #expect(classics == ["caffeine_tracker", "daily_ledger", "habit_pulse"])

            let addOutcome = try await legacy.executeAction(
                islandId: "caffeine_tracker",
                actionId: "create_entry",
                args: [:],
                formDraft: [
                    "drink": .text("老用户手冲"),
                    "mg": .float(135.0),
                    "size_ml": .float(240.0),
                    "taken_at": .timestampMs(Self.fixedNowMs),
                ],
                viewId: "home",
                params: [:],
                viewState: [:],
                snapshotSeq: 1,
                nowMs: Self.fixedNowMs,
                tzOffsetSecs: Self.tzOffsetSecs
            )
            #expect(addOutcome.succeeded == true)

            // Install and explicitly delete `agent_task_inbox` before upgrade.
            _ = try await legacy.installSeedIfEmpty(seedJson: try HolmSeedLoader.loadSeedJson(named: "agent_task_inbox"))
            try await legacy.deleteIsland(islandId: "agent_task_inbox", nowMs: Self.fixedNowMs + 100)
            #expect(await legacy.hasSeededStarterIslandsOnce() == false)
        }

        // 2. Reopen upgraded app: lossless one-time migration adds 3 missing coding-agent islands, keeps user record, skips tombstoned `agent_task_inbox`.
        do {
            let upgraded = try LiveHolmEngineClient(
                dbPath: dbPath,
                nowMsProvider: { Self.fixedNowMs + 200 },
                tzOffsetProvider: { Self.tzOffsetSecs }
            )
            let newlyAdded = try await upgraded.seedMissingStarterIslandsOnce()
            #expect(newlyAdded.count == 3)
            #expect(!newlyAdded.contains("agent_task_inbox"))
            #expect(!newlyAdded.contains("caffeine_tracker"))

            let islands = try await upgraded.listIslands()
            #expect(islands.count == 6)
            #expect(islands.first(where: { $0.islandId == "caffeine_tracker" })?.recordCount == 1)
            #expect(!islands.contains(where: { $0.islandId == "agent_task_inbox" }))

            // User deletes `eval_cockpit` after upgrade.
            try await upgraded.deleteIsland(islandId: "eval_cockpit", nowMs: Self.fixedNowMs + 300)
            #expect(try await upgraded.listIslands().count == 5)
        }

        // 3. Reopen again (simulating next app launch): deleted `eval_cockpit` and `agent_task_inbox` NEVER resurrect.
        do {
            let relaunched = try LiveHolmEngineClient(
                dbPath: dbPath,
                nowMsProvider: { Self.fixedNowMs + 400 },
                tzOffsetProvider: { Self.tzOffsetSecs }
            )
            let addedOnRelaunch = try await relaunched.seedMissingStarterIslandsOnce()
            #expect(addedOnRelaunch.isEmpty)
            let islands = try await relaunched.listIslands()
            #expect(islands.count == 5)
            #expect(!islands.contains(where: { $0.islandId == "eval_cockpit" }))
            #expect(!islands.contains(where: { $0.islandId == "agent_task_inbox" }))

            // Delete all remaining islands to enter 0-island empty state -> relaunch still stays at 0.
            for island in islands {
                try await relaunched.deleteIsland(islandId: island.islandId, nowMs: Self.fixedNowMs + 500)
            }
            #expect(try await relaunched.listIslands().isEmpty)
            #expect(try await relaunched.seedMissingStarterIslandsOnce().isEmpty)
            #expect(try await relaunched.listIslands().isEmpty)

            // Explicit user restore brings back all 4 coding-agent starter islands.
            let restored = try await relaunched.restoreBuiltInSeeds()
            #expect(restored.count == 4)
            #expect(try await relaunched.listIslands().count == 4)
        }
    }
}

private extension ResolvedArena {
    func arenaNodes(withIrNodeId id: String) -> [FlatResolvedNode] {
        nodes.filter { $0.irNodeId == id }
    }
}
