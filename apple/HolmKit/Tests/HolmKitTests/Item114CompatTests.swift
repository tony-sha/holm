import Foundation
import Testing
@testable import HolmKit
import HolmCoreFFI

/// Item114 (AI 建岛表单裸露字段名与记录不可交互/裸布尔) Apple regression tests.
///
/// The Rust `compat_item114` projection turns legacy AI IR into the current
/// contract; these tests pin the Apple side of the chain:
/// 1. the numeric control clears stale raw text when the draft is reset while
///    focused (the post-save "previous fields residual" defect),
/// 2. the Swift FFI->view-model mapper preserves Chinese schema labels,
///    localized bool status strings and the executable row/button bindings,
/// 3. the real UniFFI engine (rebuilt with the projection) serves the canonical
///    desensitized `travel_wishlist` fixture with the same contract.
@Suite("Item114 AI form record compatibility")
struct Item114CompatTests {

    // MARK: - Numeric draft reconciliation (pure)

    @Test("Clearing the draft resets a focused numeric field's raw text")
    func clearedDraftResetsFocusedRawText() {
        // The Item114 residual bug: submit clears the store while the numeric
        // field still has keyboard focus; the old `guard !isFocused` skipped the
        // reset and left "5" on screen.
        let result = NumericDraftFormatter.reconcileRawText(
            externalValue: nil,
            currentRawText: "5",
            isFocused: true,
            isInteger: false
        )
        #expect(result == "")
    }

    @Test("A .null draft value also clears a focused numeric field")
    func nullDraftResetsFocusedRawText() {
        let result = NumericDraftFormatter.reconcileRawText(
            externalValue: .null,
            currentRawText: "3",
            isFocused: true,
            isInteger: true
        )
        #expect(result == "")
    }

    @Test("An already-empty cleared field needs no update")
    func clearedEmptyFieldIsNoOp() {
        let result = NumericDraftFormatter.reconcileRawText(
            externalValue: nil,
            currentRawText: "",
            isFocused: true,
            isInteger: false
        )
        #expect(result == nil)
    }

    @Test("Non-nil external values never clobber focused typing")
    func externalValueIgnoredWhileFocused() {
        let result = NumericDraftFormatter.reconcileRawText(
            externalValue: .int(5),
            currentRawText: "4",
            isFocused: true,
            isInteger: false
        )
        #expect(result == nil)
    }

    @Test("Unfocused external hydration formats and updates changed text")
    func externalValueFormatsWhenUnfocused() {
        let changed = NumericDraftFormatter.reconcileRawText(
            externalValue: .int(5),
            currentRawText: "",
            isFocused: false,
            isInteger: false
        )
        #expect(changed == "5")

        let inSync = NumericDraftFormatter.reconcileRawText(
            externalValue: .int(5),
            currentRawText: "5",
            isFocused: false,
            isInteger: false
        )
        #expect(inSync == nil)
    }

    // MARK: - FFI -> Swift render mapping (projected contract shape)

    @Test("Chinese schema labels and placeholders map into FieldInputProps")
    func chineseLabelsMapIntoFieldInput() {
        let nameNode = FfiFlatResolvedNode(
            irNodeId: "input_name",
            renderId: "input_name",
            desktopColumn: nil,
            kind: .fieldInput(
                field: "name",
                fieldType: .text,
                label: "名称",
                placeholder: "请输入名称",
                required: true,
                min: nil,
                max: nil,
                enumValues: nil,
                enumLabels: [:],
                inputStyle: .auto,
                role: .`default`
            ),
            childrenIndices: [],
            diffStatus: nil,
            nodeStyle: nil
        )
        let mappedName = LiveHolmEngineClient.mapFlatNode(nameNode)
        guard case let .fieldInput(nameProps) = mappedName.kind else {
            Issue.record("expected fieldInput, got \(mappedName.kind)")
            return
        }
        #expect(nameProps.field == "name")
        #expect(nameProps.label == "名称")
        #expect(nameProps.placeholder == "请输入名称")
        #expect(nameProps.required == true)

        let desireNode = FfiFlatResolvedNode(
            irNodeId: "input_desire",
            renderId: "input_desire",
            desktopColumn: nil,
            kind: .fieldInput(
                field: "desire",
                fieldType: .number,
                label: "想去程度（1–5）",
                placeholder: "1–5",
                required: true,
                min: 1,
                max: 5,
                enumValues: nil,
                enumLabels: [:],
                inputStyle: .auto,
                role: .`default`
            ),
            childrenIndices: [],
            diffStatus: nil,
            nodeStyle: nil
        )
        let mappedDesire = LiveHolmEngineClient.mapFlatNode(desireNode)
        guard case let .fieldInput(desireProps) = mappedDesire.kind else {
            Issue.record("expected fieldInput, got \(mappedDesire.kind)")
            return
        }
        #expect(desireProps.label == "想去程度（1–5）")
        #expect(desireProps.placeholder == "1–5")
        #expect(desireProps.min == 1)
        #expect(desireProps.max == 5)
    }

    @Test("Record row keeps localized bool status and maps tap-to-edit binding")
    func recordRowKeepsLocalizedStatusAndTapBinding() {
        let rowBinding = FfiActionBinding(
            action: "it114_open_edit_destination",
            params: ["record_id": .text(value: "01MAHYJBZSG0YQBDZD05T5KMP5")],
            confirm: nil
        )
        let rowNode = FfiFlatResolvedNode(
            irNodeId: "list_row",
            renderId: "list_row_0",
            desktopColumn: nil,
            kind: .recordRow(
                title: "京都岚山",
                subtitle: "日本京都 · 想去程度 5/5 · 未打卡",
                trailing: nil,
                badge: nil,
                tone: nil,
                progress: nil,
                onTap: rowBinding
            ),
            childrenIndices: [],
            diffStatus: nil,
            nodeStyle: nil
        )
        let mapped = LiveHolmEngineClient.mapFlatNode(rowNode)
        guard case let .recordRow(props) = mapped.kind else {
            Issue.record("expected recordRow, got \(mapped.kind)")
            return
        }
        #expect(props.title == "京都岚山")
        #expect(props.subtitle == "日本京都 · 想去程度 5/5 · 未打卡")
        #expect(props.subtitle?.contains("false") == false)
        #expect(props.subtitle?.contains("true") == false)
        #expect(props.onTapAction?.actionId == "it114_open_edit_destination")
        #expect(
            props.onTapAction?.args["record_id"] == .text("01MAHYJBZSG0YQBDZD05T5KMP5")
        )
    }

    @Test("Check-in and delete icon buttons map executable actions with real id")
    func iconButtonsMapExecutableActions() {
        let checkIn = FfiFlatResolvedNode(
            irNodeId: "it114_btn_destination_check_in_0",
            renderId: "it114_btn_destination_check_in_0",
            desktopColumn: nil,
            kind: .iconButton(
                icon: "checkmark.circle",
                label: "打卡",
                shortcut: nil,
                disabled: false,
                action: FfiActionBinding(
                    action: "check_in",
                    params: ["id": .text(value: "01MAHYJBZSG0YQBDZD05T5KMP5")],
                    confirm: nil
                )
            ),
            childrenIndices: [],
            diffStatus: nil,
            nodeStyle: nil
        )
        guard case let .iconButton(checkProps) = LiveHolmEngineClient.mapFlatNode(checkIn).kind else {
            Issue.record("expected iconButton for check-in")
            return
        }
        #expect(checkProps.accessibilityLabel == "打卡")
        #expect(checkProps.icon == "checkmark.circle")
        #expect(checkProps.action.actionId == "check_in")
        #expect(checkProps.action.args["id"] == .text("01MAHYJBZSG0YQBDZD05T5KMP5"))

        let deleteConfirm = FfiConfirmSpec(
            title: "确认删除旅行愿望？",
            message: "删除后该记录将无法恢复。",
            confirmLabel: "删除",
            cancelLabel: "取消",
            destructive: true
        )
        let delete = FfiFlatResolvedNode(
            irNodeId: "it114_delete_btn_destination",
            renderId: "it114_delete_btn_destination",
            desktopColumn: nil,
            kind: .iconButton(
                icon: "trash",
                label: "删除",
                shortcut: nil,
                disabled: false,
                action: FfiActionBinding(
                    action: "it114_delete_destination",
                    params: ["record_id": .text(value: "01MAHYJBZSG0YQBDZD05T5KMP5")],
                    confirm: deleteConfirm
                )
            ),
            childrenIndices: [],
            diffStatus: nil,
            nodeStyle: nil
        )
        guard case let .iconButton(deleteProps) = LiveHolmEngineClient.mapFlatNode(delete).kind else {
            Issue.record("expected iconButton for delete")
            return
        }
        #expect(deleteProps.action.actionId == "it114_delete_destination")
        #expect(deleteProps.action.args["record_id"] == .text("01MAHYJBZSG0YQBDZD05T5KMP5"))
        #expect(deleteProps.action.confirm?.isDestructive == true)
    }

    @Test("Empty-state CTA maps the synthesized create action and Chinese label")
    func emptyStateMapsCreateCta() {
        let node = FfiFlatResolvedNode(
            irNodeId: "list_empty",
            renderId: "list_empty",
            desktopColumn: nil,
            kind: .emptyState(
                icon: nil,
                title: "还没有旅行愿望",
                subtitle: "添加一个你想去的地方吧。",
                action: FfiActionBinding(
                    action: "it114_open_create_destination",
                    params: [:],
                    confirm: nil
                ),
                actionLabel: "添加旅行愿望",
                starterPrompts: []
            ),
            childrenIndices: [],
            diffStatus: nil,
            nodeStyle: nil
        )
        guard case let .emptyState(props) = LiveHolmEngineClient.mapFlatNode(node).kind else {
            Issue.record("expected emptyState")
            return
        }
        #expect(props.title == "还没有旅行愿望")
        #expect(props.actionLabel == "添加旅行愿望")
        #expect(props.action?.actionId == "it114_open_create_destination")
    }

    // MARK: - Live UniFFI engine against the canonical desensitized fixture

    @Test("Live engine projects travel fixture into Chinese Apple arena")
    func liveEngineProjectsTravelFixture() throws {
        let fixtureURL = try Self.canonicalFixtureURL()
        let ir = try String(contentsOf: fixtureURL, encoding: .utf8)

        let engine = try HolmEngine.openInMemory()
        let islandId = try engine.installSeedIfEmpty(seedJson: ir)
        #expect(islandId == "travel_wishlist")

        let add = try engine.loadIslandSnapshot(
            islandId: islandId,
            viewId: "add",
            viewState: [:],
            routeParams: [:],
            snapshotSeq: 1,
            nowMs: 1_797_480_000_000,
            tzOffsetSecs: 8 * 3600
        )
        let nameNode = add.arena.nodes.first { $0.irNodeId == "input_name" }
        guard case let .fieldInput(_, _, label, placeholder, _, _, _, _, _, _, _) = nameNode?.kind else {
            Issue.record("missing projected input_name fieldInput")
            return
        }
        #expect(label == "名称")
        #expect(placeholder == "请输入名称")

        let draft: [String: FfiHolmValue] = [
            "name": .text(value: "京都岚山"),
            "location": .text(value: "日本京都"),
            "desire": .int(value: 5),
        ]
        let inserted = try engine.executeAction(req: FfiActionRequest(
            islandId: islandId,
            actionId: "add_destination",
            activeViewId: "add",
            args: [:],
            formDraft: draft,
            viewState: [:],
            routeParams: [:],
            snapshotSeq: 2,
            nowMs: 1_797_480_000_000,
            tzOffsetSecs: 8 * 3600
        ))
        #expect(inserted.succeeded)
        #expect(inserted.toasts.contains { $0.message.contains("已添加旅行愿望") })
        // Requirement 4: save must close the create form so fields cannot linger.
        let createDismissed = inserted.navigation.contains { nav in
            if case .dismiss = nav { return true }
            return false
        }
        #expect(createDismissed)

        let home = try engine.loadIslandSnapshot(
            islandId: islandId,
            viewId: "home",
            viewState: [:],
            routeParams: [:],
            snapshotSeq: 3,
            nowMs: 1_797_480_000_000,
            tzOffsetSecs: 8 * 3600
        )
        let row = home.arena.nodes.compactMap { node -> (String, String?, FfiActionBinding?)? in
            guard case let .recordRow(_, subtitle, _, _, _, _, onTap) = node.kind else { return nil }
            return (node.irNodeId, subtitle, onTap)
        }.first
        guard let (rowId, subtitle, onTap) = row else {
            Issue.record("missing projected record row")
            return
        }
        #expect(rowId == "list_row")
        #expect(subtitle == "日本京都 · 想去程度 5/5 · 未打卡")
        let recordId = onTap?.params["record_id"]
        guard case let .text(value: realId)? = recordId else {
            Issue.record("row tap must carry text record_id")
            return
        }
        #expect(realId.hasPrefix("01"))

        let confirm = try engine.getActionConfirm(
            islandId: islandId,
            actionId: "it114_delete_destination"
        )
        #expect(confirm?.destructive == true)
    }

    @Test("Live engine stacks record row above its own action row (P1 parity)")
    func liveEngineStacksRecordRowAboveActionRow() throws {
        // Item114 P1 (B-CARD-01): the compat projection must NOT place the
        // record row and both icon buttons in one HStack (that starves the
        // subtitle column on 360dp Android). The contract is a VStack cluster
        // [RecordRow, HStack(checkIn, delete)]; Apple's own renderer wraps the
        // subtitle, but the shape is shared and pinned here for parity.
        let fixtureURL = try Self.canonicalFixtureURL()
        let ir = try String(contentsOf: fixtureURL, encoding: .utf8)

        let engine = try HolmEngine.openInMemory()
        let islandId = try engine.installSeedIfEmpty(seedJson: ir)
        let draft: [String: FfiHolmValue] = [
            "name": .text(value: "京都岚山"),
            "location": .text(value: "日本京都"),
            "desire": .int(value: 5),
        ]
        let inserted = try engine.executeAction(req: FfiActionRequest(
            islandId: islandId,
            actionId: "add_destination",
            activeViewId: "add",
            args: [:],
            formDraft: draft,
            viewState: [:],
            routeParams: [:],
            snapshotSeq: 2,
            nowMs: 1_797_480_000_000,
            tzOffsetSecs: 8 * 3600
        ))
        #expect(inserted.succeeded)
        let home = try engine.loadIslandSnapshot(
            islandId: islandId,
            viewId: "home",
            viewState: [:],
            routeParams: [:],
            snapshotSeq: 3,
            nowMs: 1_797_480_000_000,
            tzOffsetSecs: 8 * 3600
        )
        let nodes = home.arena.nodes

        let cluster = nodes.first { candidate in
            guard case .vStack = candidate.kind, candidate.childrenIndices.count == 2 else {
                return false
            }
            if case .recordRow = nodes[Int(candidate.childrenIndices[0])].kind {
                return true
            }
            return false
        }
        guard let cluster else {
            Issue.record("missing it114 VStack cluster wrapping record row + actions")
            return
        }
        #expect(cluster.irNodeId.hasPrefix("it114_cluster_"))
        guard case let .vStack(clusterSpacing, _) = cluster.kind else {
            Issue.record("cluster must be a vStack")
            return
        }
        #expect(clusterSpacing == 8)

        let rowIndex = Int(cluster.childrenIndices[0])
        let actionsIndex = Int(cluster.childrenIndices[1])
        guard case .recordRow = nodes[rowIndex].kind else {
            Issue.record("cluster child 0 must be the record row")
            return
        }
        let actionsNode = nodes[actionsIndex]
        #expect(actionsNode.irNodeId.hasPrefix("it114_actions_"))
        guard case let .hStack(actionsSpacing, _) = actionsNode.kind else {
            Issue.record("cluster child 1 must be the action hStack")
            return
        }
        #expect(actionsSpacing == 8)
        #expect(actionsNode.childrenIndices.count == 2)

        let actionKinds = actionsNode.childrenIndices.map { nodes[Int($0)].kind }
        guard actionKinds.count == 2 else { return }
        guard case .iconButton(icon: let firstIcon, _, _, _, _) = actionKinds[0] else {
            Issue.record("action 0 must be the check-in icon button")
            return
        }
        guard case .iconButton(icon: let secondIcon, _, _, _, _) = actionKinds[1] else {
            Issue.record("action 1 must be the delete icon button")
            return
        }
        #expect(firstIcon == "checkmark.circle")
        #expect(secondIcon == "trash")
    }

    // MARK: - Fixture location

    /// Resolves `crates/holm-runtime/tests/fixtures/item114_travel_wishlist.json`
    /// from this source file (`<root>/apple/HolmKit/Tests/HolmKitTests/...`).
    private static func canonicalFixtureURL() throws -> URL {
        var url = URL(fileURLWithPath: #filePath)
        for _ in 0..<5 {
            url = url.deletingLastPathComponent()
        }
        let fixture = url.appendingPathComponent(
            "crates/holm-runtime/tests/fixtures/item114_travel_wishlist.json"
        )
        guard FileManager.default.fileExists(atPath: fixture.path) else {
            throw NSError(
                domain: "Item114CompatTests",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "missing fixture at \(fixture.path)"]
            )
        }
        return fixture
    }
}

