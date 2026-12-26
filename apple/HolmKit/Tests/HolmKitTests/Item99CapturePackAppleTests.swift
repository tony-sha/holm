import Foundation
import SwiftUI
import Testing
@testable import HolmKit

/// Item 99 Stage 2A (Apple Slice, A7–A9) real-engine regression suite backed by
/// `LiveHolmEngineClient` + SQLite covering E2E-1 through E2E-6.
@Suite("Item 99 Capture Pack Apple Tests (A7–A9 / E2E-1..E2E-6)")
struct Item99CapturePackAppleTests {

    // MARK: - Helpers

    @MainActor
    private static func makeStore(seedNames: [String]) async throws -> (LiveHolmEngineClient, IslandStore) {
        let client = try LiveHolmEngineClient.inMemory()
        for name in seedNames {
            let json = try HolmSeedLoader.loadSeedJson(named: name)
            _ = try await client.installSeedIfEmpty(seedJson: json)
        }
        let service = HolmEngineService(client: client)
        let store = IslandStore(engine: service)
        await store.loadIslands(selectFirstIfNeeded: false)
        return (client, store)
    }

    private static func findNode(in arena: ResolvedArena, irNodeId: String) -> FlatResolvedNode? {
        arena.nodes.first { $0.irNodeId == irNodeId }
    }

    private static func fieldInputs(of formNode: FlatResolvedNode, in arena: ResolvedArena) -> [FieldInputProps] {
        arena.children(of: formNode).compactMap { child in
            if case let .fieldInput(props) = child.kind { return props }
            return nil
        }
    }

    // MARK: - E2E-1: QuickActionBar preset + inline custom form (caffeine_tracker & habit_pulse)

    @MainActor
    @Test("E2E-1: QuickActionBar maps custom_label/custom_form, rejects invalid custom input, and commits valid custom entry")
    func e2e1QuickActionBarCustomForm() async throws {
        let (_, store) = try await Self.makeStore(seedNames: ["caffeine_tracker", "habit_pulse"])

        // 1. caffeine_tracker
        await store.selectIsland("caffeine_tracker")
        let cafArena = try #require(store.arena)
        let chipsNode = try #require(Self.findNode(in: cafArena, irNodeId: "quick_chips"))
        guard case let .actionChips(chipsProps) = chipsNode.kind else {
            Issue.record("Expected actionChips for quick_chips")
            return
        }
        #expect(chipsProps.customLabel == "+ 自定义")
        let customIdx = try #require(chipsProps.customFormNodeIndex)
        let customFormNode = try #require(cafArena.node(at: customIdx))
        guard case let .form(customFormProps) = customFormNode.kind else {
            Issue.record("Expected form node at customFormNodeIndex")
            return
        }
        #expect(customFormProps.entity == "entry")
        #expect(customFormProps.submitActionId == "quick_custom_entry")

        // Verify EN overlay translates customLabel without losing customFormNodeIndex.
        let cafArenaEn = SeedLocalizationOverlay.localizedArena(cafArena, islandId: "caffeine_tracker", language: .en)
        let chipsEn = try #require(Self.findNode(in: cafArenaEn, irNodeId: "quick_chips"))
        if case let .actionChips(enProps) = chipsEn.kind {
            #expect(enProps.customLabel == "+ Custom")
            #expect(enProps.customFormNodeIndex == customIdx)
        } else {
            Issue.record("Expected localized actionChips")
        }

        let initialCount = store.islands.first { $0.islandId == "caffeine_tracker" }?.recordCount ?? 0

        // Preset 1-tap chip inserts 1 record.
        let chipChildren = cafArena.children(of: chipsNode)
        let firstChip = try #require(chipChildren.first)
        if case let .chipItem(chipProps) = firstChip.kind {
            await store.triggerAction(chipProps.action)
        } else {
            Issue.record("Expected chipItem child")
        }
        let afterPresetCount = store.islands.first { $0.islandId == "caffeine_tracker" }?.recordCount ?? 0
        #expect(afterPresetCount == initialCount + 1)

        // Invalid custom submit (mg = 0) fails validation and writes 0 records.
        let customKey = FormDraftKey(viewId: "home", formNodeId: customFormNode.irNodeId, recordId: nil)
        store.formDraftStore.setValue(.text("乌龙茶"), for: customKey, field: "drink")
        store.formDraftStore.setValue(.float(0), for: customKey, field: "mg")
        await store.submitForm(form: customFormProps, viewId: "home", formNodeId: customFormNode.irNodeId)
        #expect((store.formDraftStore.fieldErrors[customKey]?.isEmpty ?? true) == false)
        let afterInvalidCount = store.islands.first { $0.islandId == "caffeine_tracker" }?.recordCount ?? 0
        #expect(afterInvalidCount == afterPresetCount)

        // Valid custom submit succeeds, auto-fills taken_at = now(), clears draft, and increments count.
        store.formDraftStore.setValue(.float(60), for: customKey, field: "mg")
        await store.submitForm(form: customFormProps, viewId: "home", formNodeId: customFormNode.irNodeId)
        #expect(store.formDraftStore.draft(for: customKey).isEmpty)
        #expect(store.formDraftStore.fieldErrors[customKey]?.isEmpty ?? true)
        let afterCustomCount = store.islands.first { $0.islandId == "caffeine_tracker" }?.recordCount ?? 0
        #expect(afterCustomCount == afterPresetCount + 1)

        // 2. habit_pulse custom inline form
        await store.selectIsland("habit_pulse")
        let habitArena = try #require(store.arena)
        let habitChips = try #require(Self.findNode(in: habitArena, irNodeId: "habit_selector_chips"))
        guard case let .actionChips(hChipsProps) = habitChips.kind,
              let hCustomIdx = hChipsProps.customFormNodeIndex,
              let hCustomNode = habitArena.node(at: hCustomIdx),
              case let .form(hCustomForm) = hCustomNode.kind
        else {
            Issue.record("Expected habit_pulse custom_form on habit_selector_chips")
            return
        }
        #expect(hChipsProps.customLabel == "+ 自定义")
        #expect(hCustomForm.submitActionId == "quick_custom_checkin")
        let habitBefore = store.islands.first { $0.islandId == "habit_pulse" }?.recordCount ?? 0

        let hKey = FormDraftKey(viewId: "home", formNodeId: hCustomNode.irNodeId, recordId: nil)
        store.formDraftStore.setValue(.text("游泳"), for: hKey, field: "habit")
        store.formDraftStore.setValue(.float(45), for: hKey, field: "duration_min")
        await store.submitForm(form: hCustomForm, viewId: "home", formNodeId: hCustomNode.irNodeId)
        #expect(store.formDraftStore.draft(for: hKey).isEmpty)
        let habitAfter = store.islands.first { $0.islandId == "habit_pulse" }?.recordCount ?? 0
        #expect(habitAfter == habitBefore + 1)
    }

    // MARK: - E2E-2: PromptStarter 0-data vs filtered empty state + InlineComposer prefill & overwrite protection

    @MainActor
    @Test("E2E-2: PromptStarter shows only on 0-data empty state, prefills InlineComposer without clobbering handwritten body, and hides on filtered empty state")
    func e2e2PromptStarterAndInlineComposerPrefill() async throws {
        let (client, store) = try await Self.makeStore(seedNames: ["user_manual", "weekend_handoff"])
        await store.selectIsland("user_manual")

        // Delete any initial seeded chapters so manual_chapter truly has 0 records.
        if let initialArena = store.arena,
           let listNode = Self.findNode(in: initialArena, irNodeId: "um_list_chapters"),
           case let .list(listProps) = listNode.kind {
            for recordId in listProps.rowRecordIds {
                try await client.deleteRecord(
                    islandId: "user_manual",
                    entityId: "manual_chapter",
                    recordId: recordId,
                    nowMs: 1_700_000_000_000
                )
            }
            await store.reloadCurrentIsland()
        }

        let emptyArena = try #require(store.arena)
        let emptyListNode = try #require(Self.findNode(in: emptyArena, irNodeId: "um_list_chapters"))
        guard case let .list(emptyListProps) = emptyListNode.kind else {
            Issue.record("Expected list node for um_list_chapters")
            return
        }
        #expect(emptyListProps.sortable == true)
        #expect(emptyListProps.sortEntity == "manual_chapter")
        #expect(emptyListProps.sortField == "order_idx")
        #expect(emptyListProps.unfilteredTotalCount == 0)

        let emptyIdx = try #require(emptyListProps.emptyStateIndex)
        let emptyStateNode = try #require(emptyArena.node(at: emptyIdx))
        guard case let .emptyState(emptyProps) = emptyStateNode.kind else {
            Issue.record("Expected emptyState node")
            return
        }
        #expect(emptyProps.starterPrompts.count == 6)
        #expect(HolmStarterPromptPolicy.shouldShow(
            starterPrompts: emptyProps.starterPrompts,
            parentUnfilteredTotalCount: emptyListProps.unfilteredTotalCount
        ) == true)

        // Verify 3-card pagination & rotation.
        let page0 = HolmStarterPromptPolicy.visibleSlice(from: emptyProps.starterPrompts, pageIndex: 0)
        let page1 = HolmStarterPromptPolicy.visibleSlice(from: emptyProps.starterPrompts, pageIndex: 1)
        #expect(page0.count == 3)
        #expect(page1.count == 3)
        #expect(page0[0].id != page1[0].id)
        #expect(HolmStarterPromptPolicy.nextPageIndex(current: 0, totalCount: 6) == 1)
        #expect(HolmStarterPromptPolicy.nextPageIndex(current: 1, totalCount: 6) == 0)

        // Verify InlineComposer exists on home with collapsible=true and NO system field order_idx.
        let composerNode = try #require(Self.findNode(in: emptyArena, irNodeId: "inline_chapter_composer"))
        guard case let .form(composerProps) = composerNode.kind else {
            Issue.record("Expected inline_chapter_composer form")
            return
        }
        #expect(composerProps.presentation == .inlineComposer)
        #expect(composerProps.collapsible == true)
        #expect(composerProps.triggerLabel == "+ 写新章节")
        #expect(composerProps.systemFields.contains("order_idx"))
        let composerFields = Self.fieldInputs(of: composerNode, in: emptyArena)
        #expect(composerFields.contains(where: { $0.field == "order_idx" }) == false)

        // Tap first starter card -> coordinator dispatch -> prefill InlineComposer.
        let card0 = page0[0]
        #expect(card0.targetFormId == "inline_chapter_composer")
        let coordinator = HolmFormPrefillCoordinator()
        let nonce = coordinator.dispatch(
            targetFormId: try #require(card0.targetFormId),
            prefillValues: card0.parsedPrefillValues(),
            promptTitle: card0.title
        )
        #expect(coordinator.pendingRequest?.nonce == nonce)

        let composerKey = FormDraftKey(viewId: "home", formNodeId: composerNode.irNodeId, recordId: nil)
        let composerChildren = emptyArena.children(of: composerNode)
        let focusTarget = HolmFormPrefillPolicy.applyPrefill(
            prefillValues: card0.parsedPrefillValues(),
            children: composerChildren,
            formKey: composerKey,
            draftStore: store.formDraftStore,
            systemFields: Set(composerProps.systemFields)
        )
        coordinator.consume(nonce: nonce)
        #expect(coordinator.pendingRequest == nil)
        #expect(focusTarget == "body")
        #expect(store.formDraftStore.value(for: composerKey, field: "title")?.stringValue == card0.title)
        #expect(store.formDraftStore.value(for: composerKey, field: "chapter")?.stringValue == "rhythm")

        // Overwrite protection: user types body, tapping card 1 MUST NOT overwrite handwritten body or title.
        store.formDraftStore.setValue(.text("上午九点后是我最适合写深度文档的时间"), for: composerKey, field: "body")
        let card1 = page0[1]
        HolmFormPrefillPolicy.applyPrefill(
            prefillValues: card1.parsedPrefillValues(),
            children: composerChildren,
            formKey: composerKey,
            draftStore: store.formDraftStore,
            systemFields: Set(composerProps.systemFields)
        )
        #expect(store.formDraftStore.value(for: composerKey, field: "body")?.stringValue == "上午九点后是我最适合写深度文档的时间")
        #expect(store.formDraftStore.value(for: composerKey, field: "title")?.stringValue == card0.title)

        // Set audience to "partner", submit composer -> order_idx auto-fills to 1!
        store.formDraftStore.setValue(.text("partner"), for: composerKey, field: "audience")
        await store.submitForm(form: composerProps, viewId: "home", formNodeId: composerNode.irNodeId)
        #expect(store.formDraftStore.draft(for: composerKey).isEmpty)

        let afterCreateArena = try #require(store.arena)
        let populatedListNode = try #require(Self.findNode(in: afterCreateArena, irNodeId: "um_list_chapters"))
        if case let .list(popListProps) = populatedListNode.kind {
            #expect(popListProps.unfilteredTotalCount == 1)
            #expect(popListProps.rowRecordIds.count == 1)
        } else {
            Issue.record("Expected populated list")
        }

        // Filtered empty state: switch audience_view to "self" (our single chapter is "partner").
        // List is empty under filter, but unfilteredTotalCount == 1 -> PromptStarter MUST stay hidden!
        await store.updateState(key: "audience_view", value: .text("self"))
        let filteredArena = try #require(store.arena)
        let filteredListNode = try #require(Self.findNode(in: filteredArena, irNodeId: "um_list_chapters"))
        if case let .list(fListProps) = filteredListNode.kind {
            #expect(fListProps.unfilteredTotalCount == 1)
            #expect(fListProps.reorderDisabledReason == "filtered")
            #expect(HolmStarterPromptPolicy.shouldShow(
                starterPrompts: emptyProps.starterPrompts,
                parentUnfilteredTotalCount: fListProps.unfilteredTotalCount
            ) == false)
        } else {
            Issue.record("Expected filtered list node")
        }

        // Verify weekend_handoff also has inline composer + 3 starter prompts.
        await store.selectIsland("weekend_handoff")
        let whArena = try #require(store.arena)
        let whComposer = try #require(Self.findNode(in: whArena, irNodeId: "handoff_inline_composer"))
        if case let .form(whProps) = whComposer.kind {
            #expect(whProps.presentation == .inlineComposer)
            #expect(whProps.collapsible == true)
            #expect(whProps.systemFields.contains("updated_at"))
            #expect(Self.fieldInputs(of: whComposer, in: whArena).contains(where: { $0.field == "updated_at" }) == false)
        } else {
            Issue.record("Expected weekend_handoff inline composer")
        }
    }

    // MARK: - E2E-3: InlineComposer empty-title 14-char fallback + offline AI title/category + error fallback

    @MainActor
    @Test("E2E-3: InlineComposer derives 14-char fallback title, runs offline AI title/category without clobbering body, and resolves cross-form error field_ids")
    func e2e3InlineComposerFallbackAndOfflineAiAssist() async throws {
        let (_, store) = try await Self.makeStore(seedNames: ["user_manual"])
        await store.selectIsland("user_manual")
        let arena = try #require(store.arena)
        let composerNode = try #require(Self.findNode(in: arena, irNodeId: "inline_chapter_composer"))
        guard case let .form(composerProps) = composerNode.kind else {
            Issue.record("Expected inline_chapter_composer")
            return
        }
        let children = arena.children(of: composerNode)
        let composerKey = FormDraftKey(viewId: "home", formNodeId: composerNode.irNodeId, recordId: nil)

        // 1. Both title & body empty -> blocked locally.
        store.formDraftStore.clearDraft(for: composerKey)
        let emptyErrors = HolmInlineComposerPolicy.prepareSubmission(
            children: children,
            formKey: composerKey,
            draftStore: store.formDraftStore,
            isEnglish: false
        )
        #expect(emptyErrors.count == 1)

        // 2. Offline AI "帮我起标题与分类" passing bodyText via real Rust extractSmartFormOffline.
        let sampleBody = "讨论方案时我希望对方先发文字背景，方便同步想法再决定是否开会"
        store.formDraftStore.setValue(.text(sampleBody), for: composerKey, field: "body", nodeId: "um_ic_body")
        let smartState = SmartFormState()
        smartState.markFieldManuallyEdited("body")
        let context = RenderContext(arena: arena, store: store, viewId: "home")
        let output = await smartState.executeSmartFill(
            form: composerProps,
            formKey: composerKey,
            children: children,
            context: context,
            handler: nil,
            promptOverride: sampleBody,
            onlyEmptyFields: true,
            reduceMotion: true
        )
        #expect(output.isOfflineFallback == true)
        #expect(SmartFormState.highlightDurationMs == 1200)
        // Body must remain completely intact!
        #expect(store.formDraftStore.value(for: composerKey, field: "body")?.stringValue == sampleBody)
        // Title should be auto-suggested (<= 14 chars) and chapter classified to communication/focus/rhythm.
        let suggestedTitle = store.formDraftStore.value(for: composerKey, field: "title")?.stringValue ?? ""
        #expect(!suggestedTitle.isEmpty)
        #expect(suggestedTitle.count <= 14)
        let suggestedChapter = store.formDraftStore.value(for: composerKey, field: "chapter")?.stringValue
        #expect(suggestedChapter == "communication")

        // 3. Empty title + non-empty body direct submit -> auto-derives 14-char title & persists!
        store.formDraftStore.clearDraft(for: composerKey)
        let body2 = "每天早上七点起床后需要半小时安静咖啡时间再开始看消息"
        store.formDraftStore.setValue(.text(body2), for: composerKey, field: "body", nodeId: "um_ic_body")
        let prepErrors = HolmInlineComposerPolicy.prepareSubmission(
            children: children,
            formKey: composerKey,
            draftStore: store.formDraftStore,
            isEnglish: false
        )
        #expect(prepErrors.isEmpty)
        let derivedTitle = store.formDraftStore.value(for: composerKey, field: "title")?.stringValue
        #expect(derivedTitle == String(body2.prefix(14)))
        let beforeCount = store.islands.first { $0.islandId == "user_manual" }?.recordCount ?? 0
        await store.submitForm(form: composerProps, viewId: "home", formNodeId: composerNode.irNodeId)
        #expect(store.formDraftStore.draft(for: composerKey).isEmpty)
        let afterCount = store.islands.first { $0.islandId == "user_manual" }?.recordCount ?? 0
        #expect(afterCount == beforeCount + 1)

        // 4. Cross-form field_id error fallback: sheet action returns `um_ch_title` (not `um_ic_title`).
        let resolved = HolmFormErrorResolver.resolve(
            rawErrors: [
                "um_ch_title": "请填写章节标题",
                "unknown_sheet_slot": "表单级兜底错误",
            ],
            children: children
        )
        #expect(resolved.byField["title"] == "请填写章节标题")
        #expect(resolved.combinedBannerText == "表单级兜底错误")
    }

    // MARK: - E2E-4: sortable drag-and-drop reorder + filter/search gating + edit preserves order_idx

    @MainActor
    @Test("E2E-4: sortable list reorders atomically, rejects invalid subsets, hides under filters, and edit never clobbers order_idx")
    func e2e4SortableReorderAndEditPreservesOrderIdx() async throws {
        let (client, store) = try await Self.makeStore(seedNames: ["user_manual"])
        await store.selectIsland("user_manual")

        // Start from a clean 0-chapter state, then insert 3 chapters A, B, C.
        if let initialArena = store.arena,
           let listNode = Self.findNode(in: initialArena, irNodeId: "um_list_chapters"),
           case let .list(lp) = listNode.kind {
            for rid in lp.rowRecordIds {
                try await client.deleteRecord(islandId: "user_manual", entityId: "manual_chapter", recordId: rid, nowMs: 1_700_000_000_000)
            }
            await store.reloadCurrentIsland()
        }

        let baseArena = try #require(store.arena)
        let composerNode = try #require(Self.findNode(in: baseArena, irNodeId: "inline_chapter_composer"))
        guard case let .form(composerProps) = composerNode.kind else {
            Issue.record("Expected inline_chapter_composer")
            return
        }
        let composerKey = FormDraftKey(viewId: "home", formNodeId: composerNode.irNodeId, recordId: nil)
        for (title, body) in [("章节 A", "正文 A"), ("章节 B", "正文 B"), ("章节 C", "正文 C")] {
            store.formDraftStore.setValue(.text(title), for: composerKey, field: "title")
            store.formDraftStore.setValue(.text(body), for: composerKey, field: "body")
            store.formDraftStore.setValue(.text("rhythm"), for: composerKey, field: "chapter")
            store.formDraftStore.setValue(.text("both"), for: composerKey, field: "audience")
            await store.submitForm(form: composerProps, viewId: "home", formNodeId: composerNode.irNodeId)
        }

        let arenaBefore = try #require(store.arena)
        let listNodeBefore = try #require(Self.findNode(in: arenaBefore, irNodeId: "um_list_chapters"))
        guard case let .list(listPropsBefore) = listNodeBefore.kind else {
            Issue.record("Expected list node")
            return
        }
        #expect(listPropsBefore.rowRecordIds.count == 3)
        let idA = listPropsBefore.rowRecordIds[0]
        let idB = listPropsBefore.rowRecordIds[1]
        let idC = listPropsBefore.rowRecordIds[2]

        // Enablement gate passes when unfiltered & no cross-filter/search.
        #expect(HolmListReorderPolicy.canReorder(
            props: listPropsBefore,
            renderedRowCount: 3,
            unfilteredChildCount: 3,
            blocksBusinessInteraction: false,
            hasActiveCrossFilter: false,
            hasActiveSearch: false
        ) == true)

        // Gate disables under cross-filter, search, or client-filtered row count mismatch.
        #expect(HolmListReorderPolicy.canReorder(
            props: listPropsBefore,
            renderedRowCount: 3,
            unfilteredChildCount: 3,
            blocksBusinessInteraction: false,
            hasActiveCrossFilter: true,
            hasActiveSearch: false
        ) == false)
        #expect(HolmListReorderPolicy.canReorder(
            props: listPropsBefore,
            renderedRowCount: 3,
            unfilteredChildCount: 3,
            blocksBusinessInteraction: false,
            hasActiveCrossFilter: false,
            hasActiveSearch: true
        ) == false)

        // Move C to top: [C, A, B] via policy + real atomic reorderRecords FFI.
        let movedOrder = try #require(HolmListReorderPolicy.moving(recordId: idC, toPositionOf: idA, in: [idA, idB, idC]))
        #expect(movedOrder == [idC, idA, idB])
        let reorderOk = await store.reorderRecords(
            entity: "manual_chapter",
            sortField: "order_idx",
            orderedRecordIds: movedOrder
        )
        #expect(reorderOk == true)

        let arenaAfterReorder = try #require(store.arena)
        let listNodeAfter = try #require(Self.findNode(in: arenaAfterReorder, irNodeId: "um_list_chapters"))
        if case let .list(lpAfter) = listNodeAfter.kind {
            #expect(lpAfter.rowRecordIds == [idC, idA, idB])
        } else {
            Issue.record("Expected list after reorder")
        }

        // Invalid partial/duplicate reorder fails cleanly with 0 mutation.
        let badOk = await store.reorderRecords(
            entity: "manual_chapter",
            sortField: "order_idx",
            orderedRecordIds: [idC, idA]
        )
        #expect(badOk == false)
        #expect(store.activeToast?.tone == .critical)

        // Edit chapter C (now at index 0 / order_idx == 1) and verify system field stripping preserves [C, A, B]!
        await store.loadSheetView(RouteDestination(viewId: "edit_chapter", params: ["record_id": .text(idC)]))
        let editArena = try #require(store.sheetArena)
        let editFormNode = try #require(editArena.nodes.first {
            if case .form = $0.kind { return true }
            return false
        })
        guard case let .form(editFormProps) = editFormNode.kind else {
            Issue.record("Expected edit_chapter form")
            return
        }
        #expect(editFormProps.systemFields.contains("order_idx"))
        #expect(Self.fieldInputs(of: editFormNode, in: editArena).contains(where: { $0.field == "order_idx" }) == false)

        let editKey = FormDraftKey(viewId: "edit_chapter", formNodeId: editFormNode.irNodeId, recordId: editFormProps.recordId)
        store.formDraftStore.hydrateIfNeeded(key: editKey, initialValues: editFormProps.initialValues, fieldDefaults: editFormProps.fieldDefaults)
        // Even if a stale order_idx crept into the draft, submitForm MUST strip `form.systemFields`!
        store.formDraftStore.setValue(.float(99), for: editKey, field: "order_idx")
        store.formDraftStore.setValue(.text("章节 C（已更新）"), for: editKey, field: "title")
        let sanitized = IslandStore.sanitizedFormDraft(
            store.formDraftStore.draft(for: editKey),
            systemFields: Set(editFormProps.systemFields)
        )
        #expect(sanitized["order_idx"] == nil)

        await store.submitForm(form: editFormProps, viewId: "edit_chapter", formNodeId: editFormNode.irNodeId)
        await store.reloadCurrentIsland()

        let arenaAfterEdit = try #require(store.arena)
        let listAfterEdit = try #require(Self.findNode(in: arenaAfterEdit, irNodeId: "um_list_chapters"))
        if case let .list(lpEdit) = listAfterEdit.kind {
            #expect(lpEdit.rowRecordIds == [idC, idA, idB])
        } else {
            Issue.record("Expected list after edit")
        }

        // Switching audience_view filter sets reorderDisabledReason == "filtered" and disables reorder.
        await store.updateState(key: "audience_view", value: .text("partner"))
        let filteredArena = try #require(store.arena)
        if let filteredList = Self.findNode(in: filteredArena, irNodeId: "um_list_chapters"),
           case let .list(flp) = filteredList.kind {
            #expect(flp.reorderDisabledReason == "filtered")
            #expect(HolmListReorderPolicy.canReorder(
                props: flp,
                renderedRowCount: flp.rowRecordIds.count,
                unfilteredChildCount: flp.rowRecordIds.count,
                blocksBusinessInteraction: false,
                hasActiveCrossFilter: false,
                hasActiveSearch: false
            ) == false)
        } else {
            Issue.record("Expected filtered list")
        }
    }

    // MARK: - E2E-5: NaturalDraftCard offline parse -> discard (0 writes) vs tweak & confirm commit

    @MainActor
    @Test("E2E-5: NaturalDraftCard parses sample prompt offline with zero pre-commit write, supports discard, and commits tweaked amount")
    func e2e5NaturalDraftCardOfflineParseAndCommit() async throws {
        let (_, store) = try await Self.makeStore(seedNames: ["daily_ledger", "object_afterlife"])
        await store.selectIsland("daily_ledger")

        let ledgerArena = try #require(store.arena)
        let ndNode = try #require(Self.findNode(in: ledgerArena, irNodeId: "ledger_natural_draft"))
        guard case let .form(ndProps) = ndNode.kind else {
            Issue.record("Expected ledger_natural_draft form")
            return
        }
        #expect(ndProps.presentation == .naturalDraft)
        #expect(ndProps.samplePrompts == ["午饭 38 餐饮", "咖啡 28", "地铁 6 交通"])
        #expect(ndProps.submitActionId == "quick_natural_tx")

        let beforeCount = store.islands.first { $0.islandId == "daily_ledger" }?.recordCount ?? 0
        let ndKey = FormDraftKey(viewId: "home", formNodeId: ndNode.irNodeId, recordId: nil)
        let ndChildren = ledgerArena.children(of: ndNode)
        let smartState = SmartFormState()
        let context = RenderContext(arena: ledgerArena, store: store, viewId: "home")

        // 1. Tap sample chip "地铁 6 交通" -> real Rust extractSmartFormOffline -> zero DB writes!
        store.formDraftStore.hydrateIfNeeded(key: ndKey, initialValues: ndProps.initialValues, fieldDefaults: ndProps.fieldDefaults)
        let parsed = await smartState.executeSmartFill(
            form: ndProps,
            formKey: ndKey,
            children: ndChildren,
            context: context,
            handler: nil,
            promptOverride: "地铁 6 交通",
            onlyEmptyFields: false,
            ignoreExistingProtectedFields: true,
            reduceMotion: true
        )
        #expect(parsed.isOfflineFallback == true)
        #expect(store.formDraftStore.value(for: ndKey, field: "amount")?.doubleValue == 6.0)
        #expect(store.formDraftStore.value(for: ndKey, field: "category")?.stringValue == "交通")
        let afterParseCount = store.islands.first { $0.islandId == "daily_ledger" }?.recordCount ?? 0
        #expect(afterParseCount == beforeCount)

        // 2. Discard -> zero DB writes and draft cleared.
        store.formDraftStore.clearDraft(for: ndKey)
        smartState.resetAfterSubmit()
        #expect(store.formDraftStore.draft(for: ndKey).isEmpty)
        let afterDiscardCount = store.islands.first { $0.islandId == "daily_ledger" }?.recordCount ?? 0
        #expect(afterDiscardCount == beforeCount)

        // 3. Re-parse, tweak amount 6 -> 8, confirm -> commits to SQLite!
        store.formDraftStore.hydrateIfNeeded(key: ndKey, initialValues: ndProps.initialValues, fieldDefaults: ndProps.fieldDefaults)
        _ = await smartState.executeSmartFill(
            form: ndProps,
            formKey: ndKey,
            children: ndChildren,
            context: context,
            handler: nil,
            promptOverride: "地铁 6 交通",
            onlyEmptyFields: false,
            ignoreExistingProtectedFields: true,
            reduceMotion: true
        )
        store.formDraftStore.setValue(.float(8), for: ndKey, field: "amount")
        await store.submitForm(form: ndProps, viewId: "home", formNodeId: ndNode.irNodeId)
        #expect(store.formDraftStore.draft(for: ndKey).isEmpty)
        let afterCommitCount = store.islands.first { $0.islandId == "daily_ledger" }?.recordCount ?? 0
        #expect(afterCommitCount == beforeCount + 1)

        // Verify object_afterlife also projects care_natural_draft.
        await store.selectIsland("object_afterlife")
        let oaArena = try #require(store.arena)
        let careNode = try #require(Self.findNode(in: oaArena, irNodeId: "care_natural_draft"))
        if case let .form(careProps) = careNode.kind {
            #expect(careProps.presentation == .naturalDraft)
            #expect(careProps.samplePrompts == ["相机清洁镜头", "背包涂蜡保养"])
        } else {
            Issue.record("Expected care_natural_draft")
        }
    }

    // MARK: - E2E-6: CompactForm on-demand complete-empty, enum Auto rules, EN/ZH enum_labels & user_manual.audience

    @MainActor
    @Test("E2E-6: CompactForm on-demand complete-empty gating, Auto enum styles, multiline, and EN/ZH enum_labels priority")
    func e2e6CompactFormControlsAndBilingualEnumPriority() async throws {
        // 1. On-demand "✨ 补全剩余空项" visibility: all empty -> false, partial -> true, all filled -> false.
        let draftStore = FormDraftStore()
        let smartState = SmartFormState()
        let formKey = FormDraftKey(viewId: "create_tx", formNodeId: "tx_form", recordId: nil)
        let children: [FlatResolvedNode] = [
            FlatResolvedNode(
                irNodeId: "f_title",
                renderId: "r_title",
                kind: .fieldInput(FieldInputProps(field: "title", label: "项目名称", fieldType: .text, required: true))
            ),
            FlatResolvedNode(
                irNodeId: "f_amount",
                renderId: "r_amount",
                kind: .fieldInput(FieldInputProps(field: "amount", label: "金额", fieldType: .number, required: true))
            ),
            FlatResolvedNode(
                irNodeId: "f_kind",
                renderId: "r_kind",
                kind: .fieldInput(FieldInputProps(
                    field: "kind",
                    label: "类型",
                    fieldType: .enumOptions([
                        EnumOption(value: "expense", label: "支出"),
                        EnumOption(value: "income", label: "收入"),
                    ]),
                    required: true
                ))
            ),
        ]
        // Backfill implicit default for enum `kind` (not user-edited yet).
        HolmFormView.backfillUntouchedControlDefaults(children: children, formKey: formKey, draftStore: draftStore)
        #expect(smartState.shouldShowCompleteEmpty(children: children, formKey: formKey, draftStore: draftStore) == false)

        // User fills 1 visible field -> appears!
        draftStore.setValue(.text("午饭"), for: formKey, field: "title")
        smartState.markFieldManuallyEdited("title")
        #expect(smartState.shouldShowCompleteEmpty(children: children, formKey: formKey, draftStore: draftStore) == true)

        // User fills remaining visible fields -> disappears!
        draftStore.setValue(.float(38), for: formKey, field: "amount")
        smartState.markFieldManuallyEdited("amount")
        draftStore.setValue(.text("expense"), for: formKey, field: "kind")
        smartState.markFieldManuallyEdited("kind")
        #expect(smartState.shouldShowCompleteEmpty(children: children, formKey: formKey, draftStore: draftStore) == false)

        // 2. Auto enum style rules (2-3 -> segmented, 4-7 -> pills, 8+ -> dropdown) & multiline rule.
        func makeEnumField(_ count: Int, style: FieldInputStyle = .auto) -> FieldInputProps {
            let opts = (1...count).map { EnumOption(value: "v\($0)", label: "L\($0)") }
            return FieldInputProps(field: "e", label: "E", fieldType: .enumOptions(opts), inputStyle: style)
        }
        #expect(makeEnumField(2).effectiveEnumStyle == .segmented)
        #expect(makeEnumField(3).effectiveEnumStyle == .segmented)
        #expect(makeEnumField(4).effectiveEnumStyle == .pills)
        #expect(makeEnumField(7).effectiveEnumStyle == .pills)
        #expect(makeEnumField(8).effectiveEnumStyle == .dropdown)
        #expect(makeEnumField(3, style: .dropdown).effectiveEnumStyle == .dropdown)
        #expect(makeEnumField(2, style: .pills).effectiveEnumStyle == .pills)

        let bodyText = FieldInputProps(field: "body", label: "正文", fieldType: .text, role: .body)
        let multiText = FieldInputProps(field: "note", label: "备注", fieldType: .text, inputStyle: .multiline)
        let plainText = FieldInputProps(field: "title", label: "标题", fieldType: .text)
        #expect(bodyText.isMultilineText == true)
        #expect(multiText.isMultilineText == true)
        #expect(plainText.isMultilineText == false)

        // 3. Real engine EN/ZH enum_labels priority on user_manual (including audience both/self/partner) & daily_ledger.
        let (_, store) = try await Self.makeStore(seedNames: ["user_manual", "daily_ledger", "weekend_handoff"])
        await store.selectIsland("user_manual")
        let umRaw = try #require(store.arena)

        // ZH mode: prefers FFI enumLabels (0 raw English keys).
        let umZh = SeedLocalizationOverlay.localizedArena(umRaw, islandId: "user_manual", language: .zhHans)
        let umComposerZh = try #require(Self.findNode(in: umZh, irNodeId: "inline_chapter_composer"))
        let zhFields = Self.fieldInputs(of: umComposerZh, in: umZh)
        let chapterZh = try #require(zhFields.first { $0.field == "chapter" })
        let audienceZh = try #require(zhFields.first { $0.field == "audience" })
        if case let .enumOptions(chOpts) = chapterZh.fieldType {
            #expect(chOpts.map(\.label) == ["作息与精力", "沟通方式", "专注与工作", "恢复与充电"])
        } else {
            Issue.record("Expected enum options for chapter")
        }
        if case let .enumOptions(audOpts) = audienceZh.fieldType {
            #expect(audOpts.map(\.value) == ["both", "self", "partner"])
            #expect(audOpts.map(\.label) == ["全部可见", "仅自己", "给协作者"])
        } else {
            Issue.record("Expected enum options for audience")
        }

        // EN mode: SeedLocalizationOverlay overrides Chinese JSON enum_labels + translates trigger/ai_assist/starter_prompts.
        let umEn = SeedLocalizationOverlay.localizedArena(umRaw, islandId: "user_manual", language: .en)
        let umComposerEn = try #require(Self.findNode(in: umEn, irNodeId: "inline_chapter_composer"))
        if case let .form(enForm) = umComposerEn.kind {
            #expect(enForm.triggerLabel == "+ New Chapter")
            #expect(enForm.aiAssistLabel == "Suggest Title & Category")
        } else {
            Issue.record("Expected EN inline_chapter_composer")
        }
        let enFields = Self.fieldInputs(of: umComposerEn, in: umEn)
        let chapterEn = try #require(enFields.first { $0.field == "chapter" })
        let audienceEn = try #require(enFields.first { $0.field == "audience" })
        if case let .enumOptions(chOptsEn) = chapterEn.fieldType {
            #expect(chOptsEn.map(\.label) == ["Daily Rhythm", "Communication", "Deep Focus", "Recharge"])
        }
        if case let .enumOptions(audOptsEn) = audienceEn.fieldType {
            #expect(audOptsEn.map(\.value) == ["both", "self", "partner"])
            #expect(audOptsEn.map(\.label) == ["Everyone", "Only Me", "Collaborators"])
        }

        // Non-seed AI island preserves FFI enumLabels verbatim in both ZH and EN.
        let customAiArena = ResolvedArena(
            snapshotSeq: 1,
            refreshPolicy: .onMutationOnly,
            rootIndex: 0,
            nodes: [
                FlatResolvedNode(
                    irNodeId: "ai_field",
                    renderId: "r_ai_field",
                    kind: .fieldInput(FieldInputProps(
                        field: "roast",
                        label: "烘焙度",
                        fieldType: .enumOptions([
                            EnumOption(value: "light", label: "浅烘"),
                            EnumOption(value: "dark", label: "深烘"),
                        ]),
                        enumLabels: ["light": "浅烘", "dark": "深烘"]
                    ))
                ),
            ]
        )
        let aiZh = SeedLocalizationOverlay.localizedArena(customAiArena, islandId: "coffee_beans_custom", language: .zhHans)
        if case let .fieldInput(fp) = aiZh.nodes[0].kind, case let .enumOptions(opts) = fp.fieldType {
            #expect(opts.map(\.label) == ["浅烘", "深烘"])
        } else {
            Issue.record("Expected custom AI island enumLabels in ZH")
        }

        // daily_ledger EN translates sample_prompts.
        await store.selectIsland("daily_ledger")
        let dlRaw = try #require(store.arena)
        let dlEn = SeedLocalizationOverlay.localizedArena(dlRaw, islandId: "daily_ledger", language: .en)
        if let ndEn = Self.findNode(in: dlEn, irNodeId: "ledger_natural_draft"),
           case let .form(ndEnProps) = ndEn.kind {
            #expect(ndEnProps.samplePrompts == ["Lunch 38 Dining", "Coffee 28", "Subway 6 Transport"])
        } else {
            Issue.record("Expected EN ledger_natural_draft")
        }

        // weekend_handoff create & edit never expose updated_at and succeed cleanly.
        await store.selectIsland("weekend_handoff")
        let whArena = try #require(store.arena)
        let whComposer = try #require(Self.findNode(in: whArena, irNodeId: "handoff_inline_composer"))
        if case let .form(whProps) = whComposer.kind {
            let whKey = FormDraftKey(viewId: "home", formNodeId: whComposer.irNodeId, recordId: nil)
            store.formDraftStore.setValue(.text("核对阳台窗锁"), for: whKey, field: "title")
            store.formDraftStore.setValue(.text("today"), for: whKey, field: "bucket")
            store.formDraftStore.setValue(.text("must"), for: whKey, field: "priority")
            let beforeWh = store.islands.first { $0.islandId == "weekend_handoff" }?.recordCount ?? 0
            await store.submitForm(form: whProps, viewId: "home", formNodeId: whComposer.irNodeId)
            #expect(store.formDraftStore.draft(for: whKey).isEmpty)
            let afterWh = store.islands.first { $0.islandId == "weekend_handoff" }?.recordCount ?? 0
            #expect(afterWh == beforeWh + 1)
        } else {
            Issue.record("Expected handoff_inline_composer")
        }
    }

    @MainActor
    @Test("V1–V3 Visual QA regressions: pure SwiftUI drag handle, user_manual full EN localization, concise NaturalDraft placeholder")
    func visualQaFixesV1ToV3() async throws {
        // V1: Pure SwiftUI 6-dot drag handle instantiates cleanly in normal and hovered states (zero SF Symbol dependency).
        _ = HolmDragHandleIcon(isHovered: false)
        _ = HolmDragHandleIcon(isHovered: true)

        // V3: Shortened NaturalDraftCard default placeholders prevent narrow-rail clipping.
        #expect(HolmNaturalDraftCopy.defaultPlaceholder(isEnglish: false) == "一句话快记，回车解析…")
        #expect(HolmNaturalDraftCopy.defaultPlaceholder(isEnglish: true) == "Type a quick note…")

        // V2: user_manual EN localization covers resolved JSON enum_labels + full page chrome + metric units.
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("作息与精力", islandId: "user_manual", language: .en) == "Daily Rhythm")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("沟通方式", islandId: "user_manual", language: .en) == "Communication")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("专注与工作", islandId: "user_manual", language: .en) == "Deep Focus")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("恢复与充电", islandId: "user_manual", language: .en) == "Recharge")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("全部", islandId: "user_manual", language: .en) == "All")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("给自己", islandId: "user_manual", language: .en) == "Just Me")
        #expect(SeedLocalizationOverlay.localizedEnumDisplayValue("给合作者", islandId: "user_manual", language: .en) == "Collaborators")
        #expect(SeedLocalizationOverlay.mapText("3 章", islandId: "user_manual", language: .en) == "3 ch")
        #expect(SeedLocalizationOverlay.mapText("0 条", islandId: "user_manual", language: .en) == "0 items")
        #expect(SeedLocalizationOverlay.mapText("作息节奏、沟通边界与充电方式 · 默认静音，按需打开", islandId: "user_manual", language: .en) == "Energy rhythm, boundaries & recharge · Quiet by default")
        #expect(SeedLocalizationOverlay.mapText("说明书章节", islandId: "user_manual", language: .en) == "Manual Chapters")
        #expect(SeedLocalizationOverlay.mapText("与我协作与相处", islandId: "user_manual", language: .en) == "Working With Me")
        #expect(SeedLocalizationOverlay.mapText("自然偏好记忆收件箱", islandId: "user_manual", language: .en) == "Preference Memory Inbox")
        #expect(SeedLocalizationOverlay.mapText("收件箱很安静", islandId: "user_manual", language: .en) == "Inbox is quiet")
        #expect(SeedLocalizationOverlay.mapText("添一条偏好", islandId: "user_manual", language: .en) == "Add Preference")
    }
}
