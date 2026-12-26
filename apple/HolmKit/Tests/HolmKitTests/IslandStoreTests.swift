import Foundation
import Testing
@testable import HolmKit

/// Recording spy engine used to test `snapshotSeq` ordering, 120ms search debounce,
/// and `ConfirmSpec` gating deterministically.
actor SpyEngineClient: HolmEngineClient {
    private(set) var executedActions: [(actionId: String, args: [String: HolmValue], formDraft: [String: HolmValue], params: [String: HolmValue])] = []
    private(set) var searchQueriesReceived: [String] = []
    private(set) var snapshotRequests: [(viewId: String, params: [String: HolmValue], state: [String: HolmValue])] = []
    private var nextSeq: UInt64 = 1
    private var delayedQueries: [String: Duration] = [:]
    /// Item118 N1: deterministic failure injection for reload-failure tests.
    var loadSnapshotError: Error?

    func setLoadSnapshotErrorForTest(_ error: Error?) {
        loadSnapshotError = error
    }

    func setDelay(_ duration: Duration, forQuery query: String) {
        delayedQueries[query] = duration
    }

    func listIslands() async throws -> [IslandSummary] {
        [
            IslandSummary(
                islandId: "test_island",
                name: "测试小岛",
                icon: "sparkles",
                accent: "amber",
                headRevId: "rev_1",
                schemaRev: 1,
                recordCount: 1,
                updatedAtMs: 1_700_000_000_000
            ),
        ]
    }

    func loadIslandSnapshot(
        islandId: String,
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena {
        if let loadSnapshotError { throw loadSnapshotError }
        snapshotRequests.append((viewId, params, viewState))
        let query = viewState["search"]?.stringValue
        if let q = query {
            searchQueriesReceived.append(q)
            if let delay = delayedQueries[q] {
                try await Task.sleep(for: delay)
            }
        }
        let seq: UInt64
        if snapshotSeq > 0 {
            seq = snapshotSeq
        } else {
            seq = nextSeq
            nextSeq += 1
        }
        return Self.makeArena(seq: seq, title: "\(viewId):\(query ?? "home")")
    }

    func executeAction(
        islandId: String,
        actionId: String,
        args: [String: HolmValue],
        formDraft: [String: HolmValue],
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ActionOutcome {
        executedActions.append((actionId, args, formDraft, params))
        let seq: UInt64
        if snapshotSeq > 0 {
            seq = snapshotSeq
        } else {
            seq = nextSeq
            nextSeq += 1
        }
        let nav: NavigationEffect? = switch actionId {
        case "push_detail":
            .push(viewId: "detail_view", params: ["record_id": .text("rec_99")])
        case "pop_detail":
            .dismiss
        default:
            nil
        }
        if actionId == "insert_with_concurrent_sync_row" {
            let concurrentRow = FlatResolvedNode(
                irNodeId: "row_item",
                renderId: "row:remote_sync_999",
                kind: .recordRow(
                    RecordRowProps(
                        recordKey: "remote_sync_999",
                        title: "Remote Sync Row"
                    )
                )
            )
            let arena = ResolvedArena(
                snapshotSeq: seq,
                refreshPolicy: .onMutationOnly,
                rootIndex: 0,
                nodes: [
                    FlatResolvedNode(
                        irNodeId: "page",
                        renderId: "page",
                        kind: .page(PageProps(title: "filtered", subtitle: nil)),
                        childrenIndices: [1]
                    ),
                    concurrentRow,
                ]
            )
            return ActionOutcome(
                arena: arena,
                toast: ToastMessage(message: "Saved", tone: .positive),
                mutated: true,
                insertedRecords: [InsertedRecordRef(entityId: "entry", recordId: "exact_inserted_42")]
            )
        }
        if actionId == "delete_action_stub" {
            return ActionOutcome(
                arena: Self.makeArena(seq: seq, title: "after_delete"),
                toast: ToastMessage(message: "Deleted", tone: .neutral),
                mutated: true,
                hadDelete: true
            )
        }
        if actionId == "delete_decision" {
            // Mirrors seeds/decision_journal.json `delete_decision` success feedback.
            return ActionOutcome(
                arena: Self.makeArena(seq: seq, title: "after_delete_decision"),
                toast: ToastMessage(message: "已删除记录", tone: .neutral),
                mutated: true,
                hadDelete: true
            )
        }
        if actionId == "mixed_insert_and_delete" {
            return ActionOutcome(
                arena: Self.makeArena(seq: seq, title: "after_mixed"),
                toast: ToastMessage(message: "Updated", tone: .neutral),
                mutated: true,
                insertedRecords: [InsertedRecordRef(entityId: "entry", recordId: "mixed_1")],
                hadDelete: true
            )
        }
        if actionId == "silent_failure_action" {
            return ActionOutcome(
                succeeded: false,
                arena: nil,
                fieldErrors: [],
                toast: nil,
                mutated: false
            )
        }
        return ActionOutcome(
            arena: Self.makeArena(seq: seq, title: "after_\(actionId)"),
            navigation: nav,
            toast: ToastMessage(message: "done", tone: .positive)
        )
    }

    func getActionConfirm(islandId: String, actionId: String) async throws -> ConfirmSpec? {
        if actionId == "confirmed_submit" {
            return ConfirmSpec(title: "确认提交？", message: "提交后将保存", confirmLabel: "提交", cancelLabel: "取消", isDestructive: false)
        }
        return nil
    }

    func beginShape(islandId: String?, targetIrNodeId: String?, userInstruction: String) async throws -> ShapeStep {
        .failed(message: "unused", diagnostics: [])
    }

    func stepShape(sessionId: String, rawLlmOutput: String) async throws -> ShapeStep {
        .failed(message: "unused", diagnostics: [])
    }

    func commitShape(sessionId: String) async throws -> RevisionInfo {
        RevisionInfo(revId: "rev_2", schemaRev: 2, summary: "ok", createdAtMs: 0, isHead: true)
    }

    func discardShape(sessionId: String) async throws {}

    func listRevisions(islandId: String) async throws -> [RevisionInfo] { [] }

    func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo {
        RevisionInfo(revId: "rev_2", schemaRev: 2, summary: "rb", createdAtMs: 0, isHead: true)
    }

    func exportIslandJson(islandId: String) async throws -> String { "{}" }
    func deleteIsland(islandId: String, nowMs: Int64) async throws { deletedIslandIds.append(islandId) }
    func reorderIslands(orderedIslandIds: [String]) async throws {}
    func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {
        deletedRecords.append((islandId, entityId, recordId))
    }
    func restoreBuiltInSeeds() async throws -> [String] { [] }
    func restoreDeletedRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {}
    func classifyTalkIntent(islandId: String, rawInput: String, lockedMode: TalkMode?) async throws -> TalkIntentResult { TalkIntentResult(mode: lockedMode ?? .log, confidence: .high, score: 1.0, reasonZh: "ok", reasonEn: "ok", locked: lockedMode != nil) }
    func answerLocalDataQuestion(islandId: String, rawQuestion: String, nowMs: Int64, tzOffsetSecs: Int32) async throws -> LocalQaAnswer { LocalQaAnswer(headlineZh: "", headlineEn: "", primaryValue: nil, unit: nil, matchedCount: 0, timeWindowLabel: "", breakdown: [], sourceQuerySummary: "") }
    func getMcpIslandPermission(islandId: String) async throws -> McpIslandPermissionRecord { McpIslandPermissionRecord(islandId: islandId, canRead: true, canWriteData: false, canShapeIsland: false, updatedAt: 0, note: nil) }
    func listMcpIslandPermissions() async throws -> [McpIslandPermissionRecord] { [] }
    func setMcpIslandPermission(islandId: String, canRead: Bool, canWriteData: Bool, canShapeIsland: Bool, updatedAt: Int64, note: String?) async throws -> McpIslandPermissionRecord { McpIslandPermissionRecord(islandId: islandId, canRead: canRead, canWriteData: canWriteData, canShapeIsland: canShapeIsland, updatedAt: updatedAt, note: note) }
    func listMcpAuditLogs(islandId: String?, limit: UInt32) async throws -> [McpAuditLogRecord] { [] }
    func validateThemePackJson(rawJson: String) async throws -> ThemePackValidationResult { ThemePackValidationResult(valid: false, packId: nil, errorDetails: []) }
    func importThemePack(rawJson: String, nowMs: Int64) async throws -> StoredThemePackRecord { throw HolmEngineError.invalidInput("stub") }
    func listThemePacks() async throws -> [StoredThemePackRecord] { [] }
    func deleteThemePack(packId: String) async throws -> Bool { false }
    func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord] { [] }
    func extractDominantColor(rgba32x32: Data, defaultAccentHex: String, einkMode: Bool) async throws -> ExtractedPaletteRecord { ExtractedPaletteRecord(accentHex: defaultAccentHex, foregroundHex: "#FFFFFF", surfaceTintHex: "#F4F6FA", fellBackToDefault: true, grayscaleDegraded: einkMode) }
    var deletedIslandIds: [String] = []
    var deletedRecords: [(String, String, String)] = []

    static func makeArena(seq: UInt64, title: String, policy: RefreshPolicy = .onMutationOnly) -> ResolvedArena {
        ResolvedArena(
            snapshotSeq: seq,
            refreshPolicy: policy,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "page_home",
                    renderId: "page_home",
                    kind: .page(PageProps(title: title))
                ),
            ]
        )
    }
}

@Suite("IslandStore Race, Debounce & Confirm Gate Tests")
struct IslandStoreTests {
    @Test("Monotonic snapshotSeq gate drops stale and duplicate out-of-order snapshots")
    @MainActor
    func testSnapshotSeqGateDropsOutOfOrder() {
        let service = HolmEngineService(client: SpyEngineClient())
        let store = IslandStore(engine: service)

        let seq10 = SpyEngineClient.makeArena(seq: 10, title: "第十版")
        let seq8 = SpyEngineClient.makeArena(seq: 8, title: "过期第八版")
        let seq10Dup = SpyEngineClient.makeArena(seq: 10, title: "重复第十版")
        let seq11 = SpyEngineClient.makeArena(seq: 11, title: "第十一版")

        #expect(store.applySnapshotIfNewer(seq10) == true)
        #expect(store.latestSnapshotSeq == 10)

        #expect(store.applySnapshotIfNewer(seq8) == false)
        #expect(store.latestSnapshotSeq == 10)
        if case let .page(props)? = store.arena?.rootNode?.kind {
            #expect(props.title == "第十版")
        } else {
            Issue.record("Expected root page node")
        }

        #expect(store.applySnapshotIfNewer(seq10Dup) == false)
        #expect(store.applySnapshotIfNewer(seq11) == true)
        #expect(store.latestSnapshotSeq == 11)
    }

    @Test("SearchBar 120ms debounce coalesces rapid typing and only dispatches final query")
    @MainActor
    func testSearchDebounceCoalescing() async throws {
        let spy = SpyEngineClient()
        let service = HolmEngineService(client: spy)
        let store = IslandStore(engine: service, searchDebounceDuration: .milliseconds(120))
        await store.loadIslands()

        // Simulate rapid Chinese Pinyin / text typing within 120ms
        store.scheduleSearchUpdate(stateKey: "search", query: "k")
        try await Task.sleep(for: .milliseconds(25))
        store.scheduleSearchUpdate(stateKey: "search", query: "ka")
        try await Task.sleep(for: .milliseconds(25))
        let finalTask = store.scheduleSearchUpdate(stateKey: "search", query: "咖啡")

        // Before 120ms settles, nothing should have been dispatched yet
        let beforeCount = await spy.searchQueriesReceived.count
        #expect(beforeCount == 0)

        await finalTask.value

        let queries = await spy.searchQueriesReceived
        #expect(queries == ["咖啡"])
        #expect(store.viewState["search"] == .text("咖啡"))
    }

    @Test("Declarative ConfirmSpec blocks executeAction until confirmed and aborts on cancel")
    @MainActor
    func testConfirmGate() async {
        let spy = SpyEngineClient()
        let service = HolmEngineService(client: spy)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        let deleteInvocation = ActionInvocation(
            actionId: "delete_record",
            args: ["record_id": .text("rec_42")],
            confirm: ConfirmSpec(
                title: "确认删除？",
                message: "删除后不可直接撤销",
                confirmLabel: "删除",
                cancelLabel: "取消",
                isDestructive: true
            )
        )

        // Triggering must stage confirmation without calling executeAction
        await store.triggerAction(deleteInvocation)
        #expect(store.pendingConfirmation != nil)
        #expect(await spy.executedActions.isEmpty)

        // Cancelling clears confirmation and never executes
        store.cancelPendingAction()
        #expect(store.pendingConfirmation == nil)
        #expect(await spy.executedActions.isEmpty)

        // Confirming executes the action once
        await store.triggerAction(deleteInvocation)
        #expect(store.pendingConfirmation != nil)
        await store.confirmPendingAction()
        #expect(store.pendingConfirmation == nil)

        let executed = await spy.executedActions
        #expect(executed.count == 1)
        #expect(executed.first?.actionId == "delete_record")
        #expect(executed.first?.args["record_id"] == .text("rec_42"))
    }

    @Test("Item113 E-DELETE-01: confirm survives dismiss-binding cancel via captured pending")
    @MainActor
    func testItem113ConfirmUsesCapturedPendingAfterDismissCancel() async {
        let spy = SpyEngineClient()
        let service = HolmEngineService(client: spy)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        // The edit sheet's delete button resolves `{{params.record_id}}` to the concrete id
        // and stages the declarative confirm on the sheet's source view.
        let invocation = ActionInvocation(
            actionId: "delete_decision",
            args: ["record_id": .text("rec_item113")],
            confirm: ConfirmSpec(
                title: "删除这条选择记录？",
                message: "删除后四象限与时间轴将同步更新。",
                confirmLabel: "删除",
                cancelLabel: "保留",
                isDestructive: true
            )
        )
        await store.triggerAction(
            invocation,
            overrideViewId: "edit_decision",
            overrideParams: ["record_id": .text("rec_item113")]
        )
        let captured = store.pendingConfirmation
        #expect(captured != nil)
        #expect(captured?.sourceViewId == "edit_decision")
        #expect(await spy.executedActions.isEmpty)

        // Tapping the confirm button makes SwiftUI dismiss the dialog. The custom isPresented
        // binding's set(false) forwards to cancelPendingAction() and nils the staged slot BEFORE
        // the button's deferred Task runs.
        store.cancelPendingAction()
        #expect(store.pendingConfirmation == nil)

        // The legacy re-read path is therefore a silent no-op after dismissal (the QA symptom).
        await store.confirmPendingAction()
        #expect(await spy.executedActions.isEmpty)

        // The fixed view captures the `presenting` value and confirms THAT explicitly, so the
        // delete still runs exactly once with the correct record_id and shows feedback.
        await store.confirmPendingAction(captured!)
        let executed = await spy.executedActions
        #expect(executed.count == 1)
        #expect(executed.first?.actionId == "delete_decision")
        #expect(executed.first?.args["record_id"] == .text("rec_item113"))
        #expect(executed.first?.params["record_id"] == .text("rec_item113"))
        #expect(store.activeToast?.message == "已删除记录")
        #expect(store.pendingConfirmation == nil)

        // A duplicate confirm for the same captured request must not double-execute.
        await store.confirmPendingAction(captured!)
        #expect(await spy.executedActions.count == 1)
    }

    @Test("Item113 E-DELETE-01: cancel preserves the staged delete and never executes")
    @MainActor
    func testItem113CancelPreservesRecord() async {
        let spy = SpyEngineClient()
        let service = HolmEngineService(client: spy)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        let invocation = ActionInvocation(
            actionId: "delete_decision",
            args: ["record_id": .text("rec_keep")],
            confirm: ConfirmSpec(
                title: "删除这条选择记录？",
                message: "删除后四象限与时间轴将同步更新。",
                confirmLabel: "删除",
                cancelLabel: "保留",
                isDestructive: true
            )
        )
        await store.triggerAction(invocation, overrideViewId: "edit_decision")
        #expect(store.pendingConfirmation != nil)

        // "保留" / background dismissal cancels: no execution, no toast.
        store.cancelPendingAction()
        #expect(store.pendingConfirmation == nil)
        #expect(await spy.executedActions.isEmpty)
        #expect(store.activeToast == nil)
    }

    @Test("Pre-allocated requestSeq prevents slow earlier response from overwriting faster newer snapshot (P0-4)")
    @MainActor
    func testAsyncOutOfOrderSnapshotViaEngineService() async throws {
        let spy = SpyEngineClient()
        await spy.setDelay(.milliseconds(90), forQuery: "慢请求")
        let service = HolmEngineService(client: spy)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        // Launch slow request 1 first, then fast request 2 before request 1 finishes.
        let slowTask = Task { @MainActor in
            await store.updateState(key: "search", value: .text("慢请求"))
        }
        try await Task.sleep(for: .milliseconds(15))
        await store.updateState(key: "search", value: .text("快请求"))
        await slowTask.value

        if case let .page(props)? = store.arena?.rootNode?.kind {
            #expect(props.title == "home:快请求")
        } else {
            Issue.record("Expected fast newer snapshot to win")
        }
    }

    @Test("Push navigation loads destination arena and dismiss pops stack; submitForm enforces confirm gate")
    @MainActor
    func testPushNavigationAndSubmitFormConfirm() async {
        let spy = SpyEngineClient()
        let service = HolmEngineService(client: spy)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        // Push navigation (P1-4)
        await store.triggerAction(ActionInvocation(actionId: "push_detail"))
        #expect(store.navigationPath.count == 1)
        let pushed = store.navigationPath.first
        #expect(pushed?.viewId == "detail_view")
        if let pushed, case let .page(props)? = store.arena(for: pushed)?.rootNode?.kind {
            #expect(props.title.hasPrefix("detail_view:"))
        } else {
            Issue.record("Expected pushed destination arena to be loaded")
        }

        // Dismiss pops pushed destination
        await store.triggerAction(ActionInvocation(actionId: "pop_detail"), overrideViewId: "detail_view")
        #expect(store.navigationPath.isEmpty)

        // submitForm checks declarative confirm gate (P2-4)
        let formProps = FormProps(entity: "entry", mode: .create, submitActionId: "confirmed_submit")
        await store.submitForm(form: formProps, viewId: "create_sheet", formNodeId: "form_1")
        #expect(store.pendingConfirmation?.sourceViewId == "create_sheet")
        #expect(await spy.executedActions.contains { $0.actionId == "confirmed_submit" } == false)

        await store.confirmPendingAction()
        #expect(store.pendingConfirmation == nil)
        #expect(await spy.executedActions.contains { $0.actionId == "confirmed_submit" } == true)
    }

    @Test("NumericDraftFormatter preserves zero and avoids rewriting user input to x.0 (P0-3)")
    func testNumericDraftFormatter() {
        #expect(NumericDraftFormatter.format(.float(0.0), isInteger: false) == "0")
        #expect(NumericDraftFormatter.format(.float(1.0), isInteger: false) == "1")
        #expect(NumericDraftFormatter.format(.float(1.5), isInteger: false) == "1.5")
        #expect(NumericDraftFormatter.format(.int(42), isInteger: true) == "42")
        #expect(NumericDraftFormatter.format(.null, isInteger: false) == "")

        #expect(NumericDraftFormatter.parse("0", isInteger: false) == .float(0.0))
        #expect(NumericDraftFormatter.parse("1", isInteger: false) == .float(1.0))
        #expect(NumericDraftFormatter.parse("0.", isInteger: false) == .float(0.0))
        #expect(NumericDraftFormatter.parse("", isInteger: false) == .null)
        #expect(NumericDraftFormatter.parse("12", isInteger: true) == .int(12))
    }

    @Test("Quick-log action exposes 4-second Undo toast that deletes the newly created record")
    @MainActor
    func testQuickLogUndoToast() async throws {
        let engine = try LiveHolmEngineClient.inMemory()
        _ = try await engine.installBundledSeedsIfEmpty()
        let service = HolmEngineService(client: engine)
        let store = IslandStore(engine: service)
        await store.loadIslands()
        await store.selectIsland("caffeine_tracker")
        let initialCount = store.currentIslandSummary?.recordCount ?? 0

        await store.triggerAction(
            ActionInvocation(
                actionId: "quick_add",
                args: [
                    "drink": .text("浓缩咖啡"),
                    "mg": .int(65),
                    "size_ml": .int(30),
                ]
            )
        )
        #expect(store.currentIslandSummary?.recordCount == initialCount + 1)
        #expect(store.activeToastAction != nil)
        #expect(store.activeToastAction?.label == "Undo" || store.activeToastAction?.label == "撤回")

        await store.performActiveToastAction()
        #expect(store.currentIslandSummary?.recordCount == initialCount)
        #expect(store.activeToastAction == nil)
    }

    @Test("Undo toast uses exact inserted record ID even when arena contains concurrent remote rows")
    @MainActor
    func testUndoUsesExactEngineRefNotArenaDiff() async {
        let spy = SpyEngineClient()
        let service = HolmEngineService(client: spy)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        // Concurrent remote row appears in returned arena while exact_inserted_42 is absent (limit/filter).
        await store.triggerAction(ActionInvocation(actionId: "insert_with_concurrent_sync_row"))
        #expect(store.activeToastAction != nil)
        await store.performActiveToastAction()

        let deleted = await spy.deletedRecords
        #expect(deleted.count == 1)
        #expect(deleted[0].0 == "test_island")
        #expect(deleted[0].1 == "entry")
        #expect(deleted[0].2 == "exact_inserted_42")

        // Delete actions and mixed insert+delete actions must never offer Undo.
        await store.triggerAction(ActionInvocation(actionId: "delete_action_stub"))
        #expect(store.activeToastAction == nil)

        await store.triggerAction(ActionInvocation(actionId: "mixed_insert_and_delete"))
        #expect(store.activeToastAction == nil)
    }

    @Test("Silent failed form action surfaces errorMessage, _form field error, and critical toast")
    @MainActor
    func testSilentActionFailureBecomesVisibleErrorAndFormError() async {
        let spy = SpyEngineClient()
        let service = HolmEngineService(client: spy)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        let formProps = FormProps(
            entity: "entry",
            mode: .create,
            recordId: nil,
            submitActionId: "silent_failure_action",
            submitLabel: "保存",
            initialValues: [:],
            fieldDefaults: [:]
        )
        let formKey = FormDraftKey(viewId: "create_sheet", formNodeId: "form_1")
        await store.submitForm(form: formProps, viewId: "create_sheet", formNodeId: "form_1")

        #expect(store.errorMessage != nil && !(store.errorMessage?.isEmpty ?? true))
        let formError = store.formDraftStore.errorMessage(for: formKey, field: "_form")
        #expect(formError != nil && !(formError?.isEmpty ?? true))
        #expect(store.activeToast?.tone == .critical)

        store.dismissErrorMessage()
        #expect(store.errorMessage == nil)
    }

    @Test("Successful action clears any prior errorMessage banner")
    @MainActor
    func testSuccessfulActionClearsPreviousErrorMessage() async {
        let spy = SpyEngineClient()
        let service = HolmEngineService(client: spy)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        await store.triggerAction(ActionInvocation(actionId: "silent_failure_action"))
        #expect(store.errorMessage != nil)

        await store.triggerAction(ActionInvocation(actionId: "normal_ok_action"))
        #expect(store.errorMessage == nil)
    }

    @Test("Edit form submit forwards record_id across args, params, and draft _id without overwriting explicit _id")
    @MainActor
    func testEditFormSubmitForwardsRecordIdAcrossArgsParamsAndDraft() async {
        let spy = SpyEngineClient()
        let service = HolmEngineService(client: spy)
        let store = IslandStore(engine: service)
        await store.loadIslands()

        let formProps = FormProps(
            entity: "entry",
            mode: .edit,
            recordId: "rec_edit_42",
            submitActionId: "save_edit",
            submitLabel: "保存",
            initialValues: [:],
            fieldDefaults: [:]
        )
        let formKey = FormDraftKey(viewId: "edit_sheet", formNodeId: "edit_form", recordId: "rec_edit_42")
        store.formDraftStore.setValue(.text("Updated"), for: formKey, field: "title")
        await store.submitForm(form: formProps, viewId: "edit_sheet", formNodeId: "edit_form")

        let first = await spy.executedActions.last
        #expect(first?.args["record_id"] == .text("rec_edit_42"))
        #expect(first?.params["record_id"] == .text("rec_edit_42"))
        #expect(first?.formDraft["_id"] == .text("rec_edit_42"))
        #expect(first?.formDraft["title"] == .text("Updated"))

        // Explicit `_id` in draft must not be overwritten.
        store.formDraftStore.setValue(.text("explicit_override"), for: formKey, field: "_id")
        await store.submitForm(form: formProps, viewId: "edit_sheet", formNodeId: "edit_form")
        let second = await spy.executedActions.last
        #expect(second?.formDraft["_id"] == .text("explicit_override"))
        #expect(second?.args["record_id"] == .text("rec_edit_42"))
        #expect(second?.params["record_id"] == .text("rec_edit_42"))
    }
}
