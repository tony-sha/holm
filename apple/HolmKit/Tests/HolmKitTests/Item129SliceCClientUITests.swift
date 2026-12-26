import Foundation
import SwiftUI
import Testing
@testable import HolmKit

// Item 129 Slice C: deterministic regressions for R4-F01 (edit reopen prefill), R4-F02/F03 (enum display
// localization), R4-F05 (sandbox preview render state), R4-F09 (stale failed pill) and R4-F10
// (Shaper entry placeholder).

// MARK: - A9 / R4-F01

@Suite("Item129 A9 edit reopen prefill (R4-F01)")
struct Item129EditReopenPrefillTests {
    private let editKey = FormDraftKey(viewId: "edit_decision", formNodeId: "dj_edit_form", recordId: "dec_1")

    @Test("numeric external-sync guard swallows reconcile echoes but never user edits")
    func numericSyncGuardClassifiesEchoes() {
        var guardState = NumericExternalSyncGuard()
        // No pending sync: every change is a user edit.
        let plainEdit = guardState.shouldWriteBack(newText: "7")
        #expect(plainEdit)

        // clearDraft -> reconcileRawText == "" -> rawText = "" is an external echo.
        guardState.begin(syncedText: "")
        let clearEcho = guardState.shouldWriteBack(newText: "")
        #expect(clearEcho == false)
        // The marker is consumed: the next change is a user edit again.
        let afterConsume = guardState.shouldWriteBack(newText: "5")
        #expect(afterConsume)

        // Hydrate sync "3" is an echo, a different resulting text is treated as a user edit.
        guardState.begin(syncedText: "3")
        let hydrateEcho = guardState.shouldWriteBack(newText: "3")
        #expect(hydrateEcho == false)
        guardState.begin(syncedText: "3")
        let differentText = guardState.shouldWriteBack(newText: "30")
        #expect(differentText)
    }

    @MainActor
    @Test("cleared draft + numeric reconcile echo never writes .null back into the store")
    func clearedDraftDoesNotResurrectNullAfterReconcile() {
        let store = FormDraftStore()
        store.hydrateIfNeeded(
            key: editKey,
            initialValues: ["title": .text("旧标题"), "certainty": .int(3), "impact": .int(4)],
            fieldDefaults: [:]
        )
        // Successful submit clears the draft.
        store.clearDraft(for: editKey)

        // Replay what `HolmNumericFieldControl` does: external value became nil -> reconcile to "".
        var guardState = NumericExternalSyncGuard()
        for field in ["certainty", "impact"] {
            let reconciled = NumericDraftFormatter.reconcileRawText(
                externalValue: store.value(for: editKey, field: field),
                currentRawText: "3",
                isFocused: true,
                isInteger: false
            )
            #expect(reconciled == "")
            guardState.begin(syncedText: reconciled ?? "")
            if guardState.shouldWriteBack(newText: "") {
                store.setValue(NumericDraftFormatter.parse("", isInteger: false), for: editKey, field: field)
            }
        }
        #expect(store.draft(for: editKey).isEmpty)
    }

    @MainActor
    @Test("sealed key drops blank write-backs from dismiss/blur and keeps the draft empty")
    func sealedKeyDropsBlankWritebacks() {
        let store = FormDraftStore()
        store.hydrateIfNeeded(
            key: editKey,
            initialValues: ["title": .text("旧标题"), "certainty": .int(3)],
            fieldDefaults: [:]
        )
        store.clearDraft(for: editKey)
        #expect(store.isSealed(editKey))

        // Focused title TextField binding set on blur, numeric `.null` echo, blank defaults.
        store.setValue(.text(""), for: editKey, field: "title")
        store.setValue(.null, for: editKey, field: "certainty")
        store.setDefaultIfMissing(.null, for: editKey, field: "impact")
        #expect(store.draft(for: editKey).isEmpty)
        #expect(store.drafts[editKey] == nil)
    }

    @MainActor
    @Test("same FormDraftKey reopened after save re-hydrates every field from the latest initialValues")
    func reopenAfterSaveHydratesAllFields() {
        let store = FormDraftStore()
        let oldInitial: [String: HolmValue] = [
            "title": .text("旧标题"),
            "certainty": .int(3),
            "impact": .int(4),
            "decided_at": .timestampMs(1_700_000_000_000),
            "status": .text("pending"),
        ]
        store.hydrateIfNeeded(key: editKey, initialValues: oldInitial, fieldDefaults: [:])
        store.setValue(.text("新标题"), for: editKey, field: "title")
        store.setValue(.float(8), for: editKey, field: "certainty")

        // Submit success + every kind of late blank write-back that used to poison the draft.
        store.clearDraft(for: editKey)
        store.setValue(.text(""), for: editKey, field: "title")
        store.setValue(.null, for: editKey, field: "certainty")
        store.setValue(.null, for: editKey, field: "impact")
        store.setValue(.text(""), for: editKey, field: "status")
        HolmFormView.finalizeDraftOnDisappear(
            didSubmitSuccessfully: true,
            formKey: editKey,
            draftStore: store
        )

        // Island switch (selectIsland never touches the draft store) and reopen the same record.
        let newInitial: [String: HolmValue] = [
            "title": .text("新标题"),
            "certainty": .float(8),
            "impact": .int(4),
            "decided_at": .timestampMs(1_700_000_000_000),
            "status": .text("reviewed"),
        ]
        store.hydrateIfNeeded(key: editKey, initialValues: newInitial, fieldDefaults: [:])

        #expect(store.value(for: editKey, field: "title") == .text("新标题"))
        #expect(store.value(for: editKey, field: "certainty") == .float(8))
        #expect(store.value(for: editKey, field: "impact") == .int(4))
        #expect(store.value(for: editKey, field: "decided_at") == .timestampMs(1_700_000_000_000))
        #expect(store.value(for: editKey, field: "status") == .text("reviewed"))
        #expect(store.isSealed(editKey) == false)
    }

    @MainActor
    @Test("unsubmitted user drafts keep their protection across hydrate")
    func unsubmittedDraftProtectionIsPreserved() {
        let store = FormDraftStore()
        store.hydrateIfNeeded(key: editKey, initialValues: ["title": .text("旧标题")], fieldDefaults: [:])
        store.setValue(.text("我正在改"), for: editKey, field: "title")
        // Reopen without submitting: draft wins, newly appearing fields are still backfilled.
        store.hydrateIfNeeded(
            key: editKey,
            initialValues: ["title": .text("服务端新值"), "impact": .int(2)],
            fieldDefaults: [:]
        )
        #expect(store.value(for: editKey, field: "title") == .text("我正在改"))
        #expect(store.value(for: editKey, field: "impact") == .int(2))
        #expect(store.isSealed(editKey) == false)
    }

    @MainActor
    @Test("real user input after a submit unseals the key (inline forms that stay open)")
    func userInputAfterSubmitUnseals() {
        let store = FormDraftStore()
        let createKey = FormDraftKey(viewId: "home", formNodeId: "quick_add", recordId: nil)
        store.hydrateIfNeeded(key: createKey, initialValues: [:], fieldDefaults: ["amount": .null])
        store.setValue(.float(12), for: createKey, field: "amount")
        store.clearDraft(for: createKey)

        store.setValue(.float(5), for: createKey, field: "amount")
        #expect(store.isSealed(createKey) == false)
        // Later blank edits (user clears the field) are real edits and are kept.
        store.setValue(.null, for: createKey, field: "amount")
        #expect(store.value(for: createKey, field: "amount") == .null)
        // Disappearing must not wipe content the user typed after the submit.
        store.setValue(.float(9), for: createKey, field: "amount")
        HolmFormView.finalizeDraftOnDisappear(
            didSubmitSuccessfully: true,
            formKey: createKey,
            draftStore: store
        )
        #expect(store.value(for: createKey, field: "amount") == .float(9))
    }

    @MainActor
    @Test("finalizeDraftOnDisappear is a no-op unless a submit succeeded")
    func finalizeIsNoOpWithoutSubmit() {
        let store = FormDraftStore()
        store.hydrateIfNeeded(key: editKey, initialValues: ["title": .text("草稿")], fieldDefaults: [:])
        HolmFormView.finalizeDraftOnDisappear(
            didSubmitSuccessfully: false,
            formKey: editKey,
            draftStore: store
        )
        #expect(store.value(for: editKey, field: "title") == .text("草稿"))
    }
}

// MARK: - A10 / R4-F02 + R4-F03

@Suite("Item129 A10 enum display localization (R4-F02/F03)")
struct Item129EnumLocalizationTests {
    private func ledgerArena() -> ResolvedArena {
        ResolvedArena(
            snapshotSeq: 1,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "page",
                    renderId: "r_page",
                    kind: .page(PageProps(title: "极简日常记账", subtitle: nil)),
                    childrenIndices: [1, 2]
                ),
                FlatResolvedNode(
                    irNodeId: "row_transaction",
                    renderId: "r_row",
                    kind: .recordRow(RecordRowProps(
                        recordKey: "tx_1",
                        title: "午饭",
                        subtitle: "餐饮",
                        trailing: "¥28",
                        badge: "expense"
                    ))
                ),
                FlatResolvedNode(
                    irNodeId: "field_kind",
                    renderId: "r_kind",
                    kind: .fieldInput(FieldInputProps(
                        field: "kind",
                        label: "类型",
                        fieldType: .enumOptions([
                            EnumOption(value: "expense", label: "expense"),
                            EnumOption(value: "income", label: "income"),
                        ]),
                        required: true,
                        defaultValue: .text("expense")
                    ))
                ),
            ]
        )
    }

    @Test("daily_ledger zh-Hans arena localizes row badge and Picker labels, values stay canonical")
    func dailyLedgerChineseBadgeAndPicker() throws {
        let localized = SeedLocalizationOverlay.localizedArena(
            ledgerArena(),
            islandId: "daily_ledger",
            language: .zhHans
        )
        guard case let .recordRow(row) = localized.nodes[1].kind else {
            Issue.record("expected record row")
            return
        }
        #expect(row.badge == "支出")
        // Classic seed zh text is untouched.
        #expect(row.title == "午饭")
        #expect(row.subtitle == "餐饮")
        #expect(row.recordKey == "tx_1")

        guard case let .fieldInput(field) = localized.nodes[2].kind,
              case let .enumOptions(options) = field.fieldType else {
            Issue.record("expected enum field input")
            return
        }
        #expect(options.map(\.label) == ["支出", "收入"])
        #expect(options.map(\.value) == ["expense", "income"])
        #expect(field.defaultValue == .text("expense"))
        #expect(field.label == "类型")
        guard case let .page(page) = localized.nodes[0].kind else {
            Issue.record("expected page")
            return
        }
        #expect(page.title == "极简日常记账")
    }

    @Test("AI-created island zh-Hans maps any/medium (and the full generic table) for badge and Picker")
    func aiIslandChineseGenericEnums() {
        let arena = ResolvedArena(
            snapshotSeq: 2,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "row_wish",
                    renderId: "r_row",
                    kind: .recordRow(RecordRowProps(
                        recordKey: "wish_1",
                        title: "京都",
                        subtitle: "日本 · any",
                        badge: "medium"
                    ))
                ),
                FlatResolvedNode(
                    irNodeId: "field_season",
                    renderId: "r_season",
                    kind: .fieldInput(FieldInputProps(
                        field: "season",
                        label: "季节",
                        fieldType: .enumOptions([
                            EnumOption(value: "any", label: "any"),
                            EnumOption(value: "spring", label: "spring"),
                            EnumOption(value: "custom_token", label: "custom_token"),
                        ]),
                        required: false
                    ))
                ),
            ]
        )
        let zh = SeedLocalizationOverlay.localizedArena(arena, islandId: "travel_wishes", language: .zhHans)
        guard case let .recordRow(row) = zh.nodes[0].kind else {
            Issue.record("expected record row")
            return
        }
        #expect(row.badge == "中")
        // Free-form subtitle text is never rewritten for non-built-in islands.
        #expect(row.subtitle == "日本 · any")
        guard case let .fieldInput(field) = zh.nodes[1].kind,
              case let .enumOptions(options) = field.fieldType else {
            Issue.record("expected enum field input")
            return
        }
        #expect(options.map(\.label) == ["全年", "春", "custom_token"])
        #expect(options.map(\.value) == ["any", "spring", "custom_token"])

        // English keeps the arena byte-for-byte.
        let en = SeedLocalizationOverlay.localizedArena(arena, islandId: "travel_wishes", language: .en)
        #expect(en == arena)
    }

    @Test("generic zh enum table covers every contracted token")
    func genericTableIsComplete() {
        let expected: [String: String] = [
            "any": "全年", "all": "全部", "spring": "春", "summer": "夏", "autumn": "秋", "winter": "冬",
            "high": "高", "medium": "中", "low": "低", "expense": "支出", "income": "收入",
            "pending": "待处理", "reviewed": "已复盘", "in_progress": "进行中", "done": "已完成",
            "completed": "已完成", "cancelled": "已取消", "active": "进行中", "archived": "已归档",
            "paused": "已暂停", "todo": "待办", "doing": "进行中", "urgent": "紧急", "normal": "普通",
            "daily": "每日", "weekly": "每周", "monthly": "每月", "yearly": "每年", "yes": "是", "no": "否",
        ]
        for (canonical, label) in expected {
            #expect(
                SeedLocalizationOverlay.localizedEnumDisplayValue(
                    canonical,
                    islandId: "my_ai_island",
                    language: .zhHans
                ) == label
            )
            // English never rewrites AI-island canonical values.
            #expect(
                SeedLocalizationOverlay.localizedEnumDisplayValue(
                    canonical,
                    islandId: "my_ai_island",
                    language: .en
                ) == canonical
            )
        }
        #expect(
            SeedLocalizationOverlay.localizedEnumDisplayValue("whatever", islandId: "my_ai_island", language: .zhHans)
                == "whatever"
        )
    }

    @Test("built-in classic seeds keep their dedicated zh behavior")
    func builtInSeedsUnchanged() {
        // habit_pulse canonical Chinese values and unknown tokens are untouched in zh.
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("力量训练", islandId: "habit_pulse", language: .zhHans) == "力量训练")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("high", islandId: "habit_pulse", language: .zhHans) == "high")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("transfer", islandId: "daily_ledger", language: .zhHans) == "transfer")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("expense", islandId: "daily_ledger", language: .en) == "Expense")
    }
}

// MARK: - A11 / R4-F05

@Suite("Item129 A11 sandbox preview render state (R4-F05)")
struct Item129PreviewRenderStateTests {
    @Test("only .ready may apply; rendering and failed are physically disabled")
    func canApplyMatrix() {
        #expect(AgentSandboxPreviewRenderState.rendering.canApply == false)
        #expect(AgentSandboxPreviewRenderState.failed(message: "unknown function 'date'").canApply == false)
        #expect(AgentSandboxPreviewRenderState.ready.canApply)
        #expect(AgentSandboxPreviewRenderState.rendering.isRendering)
        #expect(AgentSandboxPreviewRenderState.failed(message: "x").isRendering == false)
        #expect(AgentSandboxPreviewRenderState.failed(message: "boom").failureMessage == "boom")
        #expect(AgentSandboxPreviewRenderState.ready.failureMessage == nil)
    }

    @Test("resolve prefers a rendered arena, then a recorded error, else rendering")
    func resolveOrder() {
        #expect(AgentSandboxPreviewRenderState.resolve(hasRenderedArena: true, renderError: nil) == .ready)
        #expect(AgentSandboxPreviewRenderState.resolve(hasRenderedArena: false, renderError: nil) == .rendering)
        #expect(
            AgentSandboxPreviewRenderState.resolve(hasRenderedArena: false, renderError: "bad")
                == .failed(message: "bad")
        )
    }

    @Test("failure message never leaks an empty string")
    func failureMessageNonEmpty() {
        struct Silent: Error {}
        #expect(!AgentSandboxPreviewRenderState.failureMessage(from: Silent()).isEmpty)
        let described = AgentSandboxPreviewRenderState.failureMessage(
            from: HolmEngineError.coreFailure("expression error in query filter: unknown function 'date'")
        )
        #expect(described.contains("unknown function 'date'"))
    }

    @MainActor
    @Test("controller gates Apply by the active preview's render state")
    func controllerGatesApply() async {
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: MockAgentTransport())
        let controller = AgentTalkController(session: session, engine: engine)
        #expect(controller.canApplyActivePreview == false)

        controller.activePreviewProposal = AgentPreviewProposal(
            previewId: "p129-1",
            toolName: "create_island",
            kind: .createIsland,
            islandId: nil,
            summary: "今日总览",
            payloadJson: "{}"
        )
        // Unknown => rendering => disabled.
        #expect(controller.activePreviewRenderState == .rendering)
        #expect(controller.canApplyActivePreview == false)

        controller.setSandboxPreviewRenderState(.rendering, for: "p129-1")
        #expect(controller.canApplyActivePreview == false)

        controller.setSandboxPreviewRenderState(.failed(message: "unknown function 'date'"), for: "p129-1")
        #expect(controller.canApplyActivePreview == false)
        #expect(controller.activePreviewRenderState.failureMessage == "unknown function 'date'")

        // A state recorded for another preview never enables this one.
        controller.setSandboxPreviewRenderState(.ready, for: "other-preview")
        #expect(controller.canApplyActivePreview == false)

        controller.setSandboxPreviewRenderState(.ready, for: "p129-1")
        #expect(controller.canApplyActivePreview)

        controller.discardActivePreview()
        #expect(controller.sandboxPreviewRenderStates["p129-1"] == nil)
        #expect(controller.canApplyActivePreview == false)
    }

    @MainActor
    @Test("drawer-side validation records a failure and keeps Apply disabled")
    func validationRecordsFailure() async {
        // `ScriptedToolEngine` has no sandbox renderer, so the render throws deterministically.
        let engine = ScriptedToolEngine()
        let session = HolmAgentSession(engine: engine, transport: MockAgentTransport())
        let controller = AgentTalkController(session: session, engine: engine)
        controller.activePreviewProposal = AgentPreviewProposal(
            previewId: "p129-2",
            toolName: "create_island",
            kind: .createIsland,
            islandId: nil,
            summary: "x",
            payloadJson: "{}"
        )
        await controller.validateActiveSandboxPreviewIfNeeded(nowMs: 0, tzOffsetSecs: 0)
        #expect(controller.activePreviewRenderState.failureMessage?.isEmpty == false)
        #expect(controller.canApplyActivePreview == false)

        // A state reported by the canvas is never overwritten by the fallback validation.
        controller.setSandboxPreviewRenderState(.ready, for: "p129-2")
        await controller.validateActiveSandboxPreviewIfNeeded(nowMs: 0, tzOffsetSecs: 0)
        #expect(controller.canApplyActivePreview)
    }
}

// MARK: - A12 / R4-F09 + R4-F10

@Suite("Item129 A12 process pill + shaper placeholder (R4-F09/F10)")
struct Item129ProcessAndPlaceholderTests {
    private func step(_ id: String, tool: String = "create_island", _ phase: AgentToolStepPhase, label: String) -> AgentStepItem {
        AgentStepItem(id: id, toolName: tool, phase: phase, label: label, errorMessage: phase == .failed ? "err" : nil)
    }

    @Test("self-healed failure no longer paints the capsule red")
    func recoveredRunIsNotFailed() {
        let steps = [
            step("1", .failed, label: "创建「学习打卡」失败"),
            step("2", .succeeded, label: "已创建「学习打卡」"),
        ]
        #expect(AgentTalkController.resolveProcessState(steps: steps, isRunning: false, hasSuccessfulOutcome: false) == .succeeded)
        #expect(
            AgentTalkController.resolveProcessSummaryText(steps: steps, isRunning: false, hasSuccessfulOutcome: false)
                == "已创建「学习打卡」"
        )
    }

    @Test("unrecovered failure still shows the failed state and its label")
    func unrecoveredFailureStaysRed() {
        let steps = [
            step("1", tool: "get_ir_guide", .succeeded, label: "已查看指南"),
            step("2", .failed, label: "创建「学习打卡」失败"),
        ]
        #expect(AgentTalkController.resolveProcessState(steps: steps, isRunning: false, hasSuccessfulOutcome: false) == .failed)
        #expect(
            AgentTalkController.resolveProcessSummaryText(steps: steps, isRunning: false, hasSuccessfulOutcome: false)
                == "创建「学习打卡」失败"
        )
    }

    @Test("a produced preview / write action counts as recovery; running always wins")
    func previewOutcomeAndRunning() {
        let failedLast = [step("1", .failed, label: "改动核对未通过")]
        #expect(AgentTalkController.resolveProcessState(steps: failedLast, isRunning: false, hasSuccessfulOutcome: true) == .succeeded)
        #expect(AgentTalkController.resolveProcessState(steps: failedLast, isRunning: true, hasSuccessfulOutcome: true) == .running)
        let running = [step("1", .failed, label: "失败"), step("2", .running, label: "正在重试…")]
        #expect(AgentTalkController.resolveProcessState(steps: running, isRunning: false, hasSuccessfulOutcome: false) == .running)
        #expect(
            AgentTalkController.resolveProcessSummaryText(steps: running, isRunning: false, hasSuccessfulOutcome: false)
                == "正在重试…"
        )
        let cancelled = [step("1", .cancelled, label: "已取消")]
        #expect(AgentTalkController.resolveProcessState(steps: cancelled, isRunning: false, hasSuccessfulOutcome: false) == .cancelled)
    }

    @Test("shape / create entry modes never show the quick-log expense placeholder")
    func shapeEntryModesBypassLedgerPlaceholder() {
        for mode in [SessionEntryMode.shapeIsland, .shapeNode, .createIsland] {
            for name in ["极简日常记账", "Expense Budget", "咖啡因记录", nil] {
                let zh = AgentTalkPlaceholder.placeholder(
                    isRunning: false, style: .compact, entryMode: mode, islandName: name, isEnglish: false
                )
                let en = AgentTalkPlaceholder.placeholder(
                    isRunning: false, style: .compact, entryMode: mode, islandName: name, isEnglish: true
                )
                #expect(!zh.contains("记一笔开销"))
                #expect(!zh.contains("记一杯咖啡"))
                #expect(!en.contains("Log an expense"))
                #expect(!en.contains("Log a coffee"))
                #expect(!zh.isEmpty && !en.isEmpty)
            }
        }
        let shapeZh = AgentTalkPlaceholder.placeholder(
            isRunning: false, style: .compact, entryMode: .shapeIsland, islandName: "极简日常记账", isEnglish: false
        )
        let createZh = AgentTalkPlaceholder.placeholder(
            isRunning: false, style: .compact, entryMode: .createIsland, islandName: nil, isEnglish: false
        )
        #expect(shapeZh != createZh)
    }

    @Test("quick-log placeholders are unchanged for the plain talk bar and steering still wins")
    func talkBarPlaceholdersUnchanged() {
        #expect(
            AgentTalkPlaceholder.placeholder(
                isRunning: false, style: .compact, entryMode: .talkBar, islandName: "极简日常记账", isEnglish: false
            ) == "记一笔开销，或问本周花销…"
        )
        #expect(
            AgentTalkPlaceholder.placeholder(
                isRunning: false, style: .compact, entryMode: nil, islandName: "极简日常记账", isEnglish: false
            ) == "记一笔开销，或问本周花销…"
        )
        #expect(
            AgentTalkPlaceholder.placeholder(
                isRunning: true, style: .compact, entryMode: .shapeIsland, islandName: "极简日常记账", isEnglish: true
            ) == "Add a steering note mid-run…"
        )
    }
}

// MARK: - F3 / F4: R5-F01 record row `on_tap` exposes a native button (AXButton / AXPress)

// A headless `NSHostingView` exposes an empty accessibility tree (see Item106 tests), so the branch
// structure is asserted through the pure decision helpers and the wrapper's rendered branch.

@Suite("Item129 F3/F4 record row on_tap native button (R5-F01)")
struct Item129RecordRowTapTests {
    private func props(onTap: Bool, onDelete: Bool = false) -> RecordRowProps {
        RecordRowProps(
            recordKey: "wish_1",
            title: "京都",
            subtitle: "日本",
            trailing: "¥8000",
            badge: "中",
            onTapAction: onTap ? ActionInvocation(actionId: "edit_wish", args: ["record_id": .text("wish_1")]) : nil,
            onDeleteAction: onDelete ? ActionInvocation(actionId: "delete_wish", args: ["record_id": .text("wish_1")]) : nil
        )
    }

    @Test("on_tap row is a native button; row without on_tap stays static")
    func tapStyleBranches() {
        #expect(HolmRecordRowView.tapStyle(for: props(onTap: true)) == .nativeButton)
        #expect(HolmRecordRowView.tapStyle(for: props(onTap: true, onDelete: true)) == .nativeButton)
        #expect(HolmRecordRowView.tapStyle(for: props(onTap: false)) == .staticRow)
        #expect(HolmRecordRowView.tapStyle(for: props(onTap: false, onDelete: true)) == .staticRow)
    }

    @Test("press triggers the on_tap action only when business interaction is not blocked")
    func tapTriggerPath() {
        let tappable = props(onTap: true)
        let action = HolmRecordRowView.tapAction(for: tappable, blocksBusinessInteraction: false)
        #expect(action?.actionId == "edit_wish")
        #expect(action?.args["record_id"] == .text("wish_1"))
        // Ghost preview / Point-to-Edit selection mode swallow the press.
        #expect(HolmRecordRowView.tapAction(for: tappable, blocksBusinessInteraction: true) == nil)
        // Static rows never trigger anything.
        #expect(HolmRecordRowView.tapAction(for: props(onTap: false), blocksBusinessInteraction: false) == nil)
    }

    @MainActor
    private func renderedBranch<C: View>(_ wrapper: HolmRecordRowTapWrapper<C>) -> String {
        // `body` is a `_ConditionalContent`; its reflected storage names the active branch.
        let storage = Mirror(reflecting: wrapper.body).children.first
        return storage.map { Mirror(reflecting: $0.value).children.first?.label ?? "" } ?? ""
    }

    @MainActor
    @Test("wrapper renders a Button for on_tap rows and plain content otherwise")
    func wrapperRendersButtonOnlyWithTap() {
        var fired = 0
        let buttonRow = HolmRecordRowTapWrapper(isButton: true, action: { fired += 1 }) { Text("x") }
        let staticRow = HolmRecordRowTapWrapper(isButton: false, action: { fired += 1 }) { Text("x") }
        #expect(renderedBranch(buttonRow) == "trueContent")
        #expect(renderedBranch(staticRow) == "falseContent")
        buttonRow.action()
        #expect(fired == 1)
    }
}
