import Foundation
import HolmCoreFFI

/// Actor-isolated `HolmEngineClient` backed by the synchronous Rust UniFFI `HolmEngine`.
///
/// All synchronous FFI / SQLite calls execute on this actor's background cooperative executor
/// and never block `@MainActor`.
public actor LiveHolmEngineClient: HolmEngineClient {
    let engine: HolmEngine
    private let nowMsProvider: @Sendable () -> Int64
    private let tzOffsetProvider: @Sendable () -> Int32
    private var nextSnapshotSeq: UInt64 = 1

    /// Opens or creates a file-backed SQLite WAL database at `dbPath`.
    public init(
        dbPath: String,
        nowMsProvider: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) },
        tzOffsetProvider: @escaping @Sendable () -> Int32 = { Int32(TimeZone.current.secondsFromGMT()) }
    ) throws {
        do {
            self.engine = try HolmEngine.open(dbPath: dbPath)
        } catch {
            throw Self.mapError(error)
        }
        self.nowMsProvider = nowMsProvider
        self.tzOffsetProvider = tzOffsetProvider
    }

    /// Wraps an already-open UniFFI engine (used by the sync-aware `deviceId` initialisers).
    init(
        engine: HolmEngine,
        nowMsProvider: @escaping @Sendable () -> Int64,
        tzOffsetProvider: @escaping @Sendable () -> Int32
    ) {
        self.engine = engine
        self.nowMsProvider = nowMsProvider
        self.tzOffsetProvider = tzOffsetProvider
    }

    /// Opens an isolated in-memory SQLite database (ideal for tests and previews).
    public init(
        inMemory: Bool = true,
        nowMsProvider: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) },
        tzOffsetProvider: @escaping @Sendable () -> Int32 = { Int32(TimeZone.current.secondsFromGMT()) }
    ) throws {
        guard inMemory else {
            throw HolmEngineError.invalidInput("File-backed LiveHolmEngineClient requires dbPath")
        }
        do {
            self.engine = try HolmEngine.openInMemory()
        } catch {
            throw Self.mapError(error)
        }
        self.nowMsProvider = nowMsProvider
        self.tzOffsetProvider = tzOffsetProvider
    }

    public static func inMemory(
        nowMsProvider: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) },
        tzOffsetProvider: @escaping @Sendable () -> Int32 = { Int32(TimeZone.current.secondsFromGMT()) }
    ) throws -> LiveHolmEngineClient {
        try LiveHolmEngineClient(
            inMemory: true,
            nowMsProvider: nowMsProvider,
            tzOffsetProvider: tzOffsetProvider
        )
    }

    /// Installs a single validated seed IR JSON if its `meta.island_id` is not yet stored.
    @discardableResult
    public func installSeedIfEmpty(seedJson: String) throws -> String {
        do {
            return try engine.installSeedIfEmpty(seedJson: seedJson)
        } catch {
            throw Self.mapError(error)
        }
    }

    /// Installs all 3 bundled benchmark seeds (`caffeine_tracker`, `daily_ledger`, `habit_pulse`) idempotently.
    @discardableResult
    public func installBundledSeedsIfEmpty() throws -> [String] {
        let jsons = try HolmSeedLoader.loadAllSeedJsons()
        return try jsons.map { try installSeedIfEmpty(seedJson: $0) }
    }

    public func getActionConfirm(islandId: String, actionId: String) async throws -> ConfirmSpec? {
        do {
            return try engine.getActionConfirm(islandId: islandId, actionId: actionId).map(Self.mapConfirmSpec)
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - HolmEngineClient

    public func listIslands() async throws -> [IslandSummary] {
        do {
            return try engine.listIslands().map(Self.mapIslandSummary)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func loadIslandSnapshot(
        islandId: String,
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64 = 0,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena {
        let seq = snapshotSeq > 0 ? snapshotSeq : allocateSnapshotSeq()
        do {
            let snapshot = try engine.loadIslandSnapshot(
                islandId: islandId,
                viewId: viewId,
                viewState: Self.toFfiMap(viewState),
                routeParams: Self.toFfiMap(params),
                snapshotSeq: seq,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapResolvedArena(snapshot.arena)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func executeAction(
        islandId: String,
        actionId: String,
        args: [String: HolmValue],
        formDraft: [String: HolmValue],
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64 = 0,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ActionOutcome {
        let seq = snapshotSeq > 0 ? snapshotSeq : allocateSnapshotSeq()
        let request = FfiActionRequest(
            islandId: islandId,
            actionId: actionId,
            activeViewId: viewId,
            args: Self.toFfiMap(args),
            formDraft: Self.toFfiMap(formDraft),
            viewState: Self.toFfiMap(viewState),
            routeParams: Self.toFfiMap(params),
            snapshotSeq: seq,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
        do {
            let outcome = try engine.executeAction(req: request)
            return Self.mapActionOutcome(outcome)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func beginShape(
        islandId: String?,
        targetIrNodeId: String?,
        userInstruction: String
    ) async throws -> ShapeStep {
        try await beginShape(
            islandId: islandId,
            targetIrNodeId: targetIrNodeId,
            userInstruction: userInstruction,
            injectMemories: true
        )
    }

    public func beginShape(
        islandId: String?,
        targetIrNodeId: String?,
        userInstruction: String,
        injectMemories: Bool
    ) async throws -> ShapeStep {
        let mode: FfiShapeMode = if let islandId {
            .patchIsland(islandId: islandId, selectedIrNodeId: targetIrNodeId)
        } else {
            .createIsland
        }
        let req = FfiShapeRequest(
            mode: mode,
            instruction: userInstruction,
            injectMemories: injectMemories
        )
        do {
            let step = try engine.beginShape(req: req)
            return Self.mapShapeStep(step)
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - v0.2.0 Shaper Memory & Context

    public func listShaperMemories(includeDisabled: Bool) async throws -> [ShaperMemoryItem] {
        do {
            return try engine.listShaperMemories(includeDisabled: includeDisabled).map { row in
                ShaperMemoryItem(
                    memoryId: row.memoryId,
                    category: Self.mapMemoryCategory(row.category),
                    keySlug: row.keySlug,
                    content: row.content,
                    enabled: row.enabled,
                    createdAtMs: row.createdAtMs,
                    updatedAtMs: row.updatedAtMs
                )
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func upsertShaperMemory(
        memoryId: String?,
        category: ShaperMemoryCategory,
        keySlug: String,
        content: String,
        enabled: Bool,
        nowMs: Int64
    ) async throws -> ShaperMemoryItem {
        do {
            let row = try engine.upsertShaperMemory(
                memoryId: memoryId,
                category: Self.toFfiMemoryCategory(category),
                keySlug: keySlug,
                content: content,
                enabled: enabled,
                nowMs: nowMs
            )
            return ShaperMemoryItem(
                memoryId: row.memoryId,
                category: Self.mapMemoryCategory(row.category),
                keySlug: row.keySlug,
                content: row.content,
                enabled: row.enabled,
                createdAtMs: row.createdAtMs,
                updatedAtMs: row.updatedAtMs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func deleteShaperMemory(memoryId: String, nowMs: Int64) async throws {
        do {
            try engine.deleteShaperMemory(memoryId: memoryId, nowMs: nowMs)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func getIslandSuggestionContext(islandId: String) async throws -> IslandSuggestionContext? {
        do {
            let ctx = try engine.getIslandSuggestionContext(islandId: islandId)
            return IslandSuggestionContext(
                islandId: ctx.islandId,
                entityCount: Int(ctx.entityCount),
                recordBucket: RecordCountBucket(rawValue: ctx.recordBucket) ?? .empty,
                hasTimestampField: ctx.hasTimestampField,
                hasNumberField: ctx.hasNumberField,
                hasEnumField: ctx.hasEnumField,
                hasChart: ctx.hasChart,
                hasSearchBar: ctx.hasSearchBar,
                hasSegmentedControl: ctx.hasSegmentedControl,
                hasProgressBar: ctx.hasProgressBar
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - v0.2.0 Offline HTML & Package Import/Export

    public func exportIslandHtml(
        islandId: String,
        mode: HtmlExportMode,
        locale: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> HtmlExportResult {
        do {
            let ffiMode: FfiHtmlExportMode = (mode == .fullArchive) ? .fullArchive : .templateSynthetic
            let res = try engine.exportIslandHtml(
                islandId: islandId,
                mode: ffiMode,
                locale: locale,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return HtmlExportResult(
                suggestedFileName: res.suggestedFileName,
                htmlContent: res.htmlContent,
                mode: res.mode == .fullArchive ? .fullArchive : .templateSynthetic,
                byteLen: res.byteLen,
                includedRecordCount: res.includedRecordCount
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func exportIslandPackageJson(islandId: String) async throws -> String {
        do {
            return try engine.exportIslandPackageJson(islandId: islandId)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func previewImportIslandFile(
        fileContent: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> IslandImportPreview {
        do {
            let preview = try engine.previewImportIslandFile(
                fileContent: fileContent,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return IslandImportPreview(
                originalIslandId: preview.originalIslandId,
                resolvedIslandId: preview.resolvedIslandId,
                renamedDueToConflict: preview.renamedDueToConflict,
                islandName: preview.islandName,
                entityCount: preview.entityCount,
                viewCount: preview.viewCount,
                diagnostics: preview.diagnostics.map(Self.mapDiagnosticError)
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func commitImportIslandFile(
        fileContent: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> IslandSummary {
        do {
            let summary = try engine.commitImportIslandFile(
                fileContent: fileContent,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapIslandSummary(summary)
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - v0.2.0 Batch Record Import

    public func parseBatchRecords(
        islandId: String,
        entity: String,
        rawInput: String,
        format: BatchInputFormat,
        columnOverrides: [String: String],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BatchParseResult {
        do {
            let res = try engine.parseBatchRecords(
                islandId: islandId,
                entity: entity,
                rawInput: rawInput,
                format: Self.toFfiBatchFormat(format),
                columnOverrides: columnOverrides,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapBatchParseResult(res)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func parseBatchRecordsBytes(
        islandId: String,
        entity: String,
        rawBytes: Data,
        format: BatchInputFormat,
        columnOverrides: [String: String],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BatchParseResult {
        do {
            let res = try engine.parseBatchRecordsBytes(
                islandId: islandId,
                entity: entity,
                rawBytes: rawBytes,
                format: Self.toFfiBatchFormat(format),
                columnOverrides: columnOverrides,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapBatchParseResult(res)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func buildBatchExtractPrompt(islandId: String, entity: String, rawText: String) async throws -> String {
        do {
            return try engine.buildBatchExtractPrompt(islandId: islandId, entity: entity, rawText: rawText)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func parseBatchExtractResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BatchParseResult {
        do {
            let res = try engine.parseBatchExtractResponse(
                islandId: islandId,
                entity: entity,
                llmRawResponse: llmRawResponse,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapBatchParseResult(res)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func buildSmartColumnMappingPrompt(
        islandId: String,
        entity: String,
        rawInput: String,
        format: BatchInputFormat
    ) async throws -> String {
        do {
            return try engine.buildSmartColumnMappingPrompt(
                islandId: islandId,
                entity: entity,
                rawInput: rawInput,
                format: Self.toFfiBatchFormat(format)
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func parseSmartColumnMappingResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String
    ) async throws -> [String: String] {
        do {
            return try engine.parseSmartColumnMappingResponse(
                islandId: islandId,
                entity: entity,
                llmRawResponse: llmRawResponse
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func buildRepairRowsPrompt(
        islandId: String,
        entity: String,
        errorRowsJson: String
    ) async throws -> String {
        do {
            return try engine.buildRepairRowsPrompt(
                islandId: islandId,
                entity: entity,
                errorRowsJson: errorRowsJson
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func parseRepairRowsResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> [BatchImportRowPreview] {
        do {
            let rows = try engine.parseRepairRowsResponse(
                islandId: islandId,
                entity: entity,
                llmRawResponse: llmRawResponse,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return rows.map(Self.mapBatchRowPreview)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func commitBatchRecords(
        islandId: String,
        entity: String,
        approvedRowsJson: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> UInt64 {
        do {
            return try engine.commitBatchRecords(
                islandId: islandId,
                entity: entity,
                approvedRowsJson: approvedRowsJson,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func loadMenuBarSnapshot(
        islandId: String,
        viewState: [String: HolmValue],
        snapshotSeq: UInt64 = 0,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> MenuBarSnapshot {
        let seq = snapshotSeq > 0 ? snapshotSeq : allocateSnapshotSeq()
        do {
            let snapshot = try engine.loadMenubarSnapshot(
                islandId: islandId,
                viewState: Self.toFfiMap(viewState),
                snapshotSeq: seq,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapMenuBarSnapshot(snapshot)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func refineShape(
        sessionId: String,
        followUpInstruction: String,
        targetIrNodeId: String?
    ) async throws -> ShapeStep {
        do {
            let step = try engine.refineShape(
                sessionId: sessionId,
                followUpInstruction: followUpInstruction,
                selectedIrNodeId: targetIrNodeId
            )
            return Self.mapShapeStep(step)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func cancelRefine(sessionId: String) async throws {
        engine.cancelRefine(sessionId: sessionId)
    }

    public func stepShape(sessionId: String, rawLlmOutput: String) async throws -> ShapeStep {
        do {
            let step = try engine.stepShape(
                sessionId: sessionId,
                rawLlmOutput: rawLlmOutput,
                nowMs: nowMsProvider(),
                tzOffsetSecs: tzOffsetProvider()
            )
            return Self.mapShapeStep(step)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func commitShape(sessionId: String) async throws -> RevisionInfo {
        do {
            let rev = try engine.commitShape(sessionId: sessionId, nowMs: nowMsProvider())
            return Self.mapRevisionInfo(rev, isHead: true)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func discardShape(sessionId: String) async throws {
        engine.discardShape(sessionId: sessionId)
    }

    public func listRevisions(islandId: String) async throws -> [RevisionInfo] {
        do {
            let headRevId = try engine.listIslands()
                .first(where: { $0.islandId == islandId })?
                .headRevId
            let rows = try engine.listRevisions(islandId: islandId)
            return rows.enumerated().map { idx, rev in
                let isHead = headRevId.map { $0 == rev.revId } ?? (idx == 0)
                return Self.mapRevisionInfo(rev, isHead: isHead)
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo {
        do {
            let rev = try engine.rollbackToRevision(
                islandId: islandId,
                targetRevId: revId,
                nowMs: nowMsProvider(),
                tzOffsetSecs: tzOffsetProvider()
            )
            return Self.mapRevisionInfo(rev, isHead: true)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func exportIslandJson(islandId: String) async throws -> String {
        do {
            return try engine.exportIslandJson(islandId: islandId)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func deleteIsland(islandId: String, nowMs: Int64) async throws {
        do {
            try engine.deleteIsland(islandId: islandId, nowMs: nowMs)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {
        do {
            try engine.deleteRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func restoreBuiltInSeeds() async throws -> [String] {
        do {
            return try installBundledSeedsIfEmpty()
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - Private Helpers

    private func allocateSnapshotSeq() -> UInt64 {
        let seq = nextSnapshotSeq
        nextSnapshotSeq += 1
        return seq
    }

    // MARK: - Bidirectional FFI Type Mapping

    static func toFfiValue(_ value: HolmValue) -> FfiHolmValue {
        switch value {
        case .null:
            return .null
        case let .bool(v):
            return .bool(value: v)
        case let .int(v):
            return .int(value: v)
        case let .float(v):
            return .float(value: v)
        case let .text(v):
            return .text(value: v)
        case let .timestampMs(v):
            return .timestampMs(value: v)
        }
    }

    static func fromFfiValue(_ value: FfiHolmValue) -> HolmValue {
        switch value {
        case .null:
            return .null
        case let .bool(v):
            return .bool(v)
        case let .int(v):
            return .int(v)
        case let .float(v):
            return .float(v)
        case let .text(v):
            return .text(v)
        case let .timestampMs(v):
            return .timestampMs(v)
        }
    }

    static func toFfiMap(_ map: [String: HolmValue]) -> [String: FfiHolmValue] {
        map.mapValues(toFfiValue)
    }

    static func fromFfiMap(_ map: [String: FfiHolmValue]) -> [String: HolmValue] {
        map.mapValues(fromFfiValue)
    }

    static func mapRefreshPolicy(_ policy: FfiRefreshPolicy) -> RefreshPolicy {
        switch policy {
        case .onMinuteTick: return .onMinuteTick
        case .onDayBoundary: return .onDayBoundary
        case .onMutationOnly: return .onMutationOnly
        }
    }

    static func mapTone(_ tone: FfiTone) -> SemanticTone {
        switch tone {
        case .neutral: return .neutral
        case .accent: return .accent
        case .positive: return .positive
        case .warning: return .warning
        case .danger: return .critical
        }
    }

    static func mapStackAlignment(_ align: FfiStackAlignment) -> StackAlignment {
        switch align {
        case .leading: return .leading
        case .center: return .center
        case .trailing: return .trailing
        case .top: return .top
        case .bottom: return .bottom
        }
    }

    static func mapTextStyle(_ style: FfiTextStyle) -> TextStyleKind {
        switch style {
        case .headline: return .headline
        case .subheadline: return .subheadline
        case .body: return .body
        case .caption: return .caption
        case .monospace: return .mono
        }
    }

    static func mapButtonStyle(_ style: FfiButtonStyle) -> ButtonVariant {
        switch style {
        case .primary: return .primary
        case .secondary: return .secondary
        case .destructive: return .destructive
        case .plain: return .ghost
        }
    }

    static func mapChartType(_ chartType: FfiChartType) -> ChartType {
        switch chartType {
        case .bar: return .bar
        case .line: return .line
        case .area: return .area
        case .pie: return .pie
        case .horizontalBar: return .horizontalBar
        }
    }

    static func mapFormMode(_ mode: FfiFormMode) -> FormMode {
        switch mode {
        case .create: return .create
        case .edit: return .edit
        }
    }

    static func mapHapticStyle(_ style: FfiHapticStyle) -> HapticStyle {
        switch style {
        case .light: return .light
        case .medium: return .medium
        case .heavy: return .heavy
        case .success: return .success
        case .warning: return .warning
        case .error: return .error
        }
    }

    static func mapDiffStatus(_ status: FfiDiffStatus) -> DiffStatus {
        switch status {
        case .added: return .added
        case .modified: return .modified
        case .moved: return .moved
        case .removed: return .removed
        }
    }

    static func mapConfirmSpec(_ spec: FfiConfirmSpec) -> ConfirmSpec {
        ConfirmSpec(
            title: spec.title,
            message: spec.message ?? "",
            confirmLabel: spec.confirmLabel ?? "确认",
            cancelLabel: spec.cancelLabel ?? "取消",
            isDestructive: spec.destructive
        )
    }

    static func mapActionBinding(_ binding: FfiActionBinding) -> ActionInvocation {
        ActionInvocation(
            actionId: binding.action,
            args: fromFfiMap(binding.params),
            confirm: binding.confirm.map(mapConfirmSpec)
        )
    }

    static func mapFieldInputType(
        _ fieldType: FfiFieldType?,
        enumValues: [String]?
    ) -> FieldInputType {
        switch fieldType {
        case .text, nil:
            return .text
        case .number:
            return .number
        case .timestamp:
            return .datetime
        case .enum:
            let options = (enumValues ?? []).map { EnumOption(value: $0, label: $0) }
            return .enumOptions(options)
        case .bool:
            return .toggle
        }
    }

    static func mapResolvedArena(_ arena: FfiResolvedArena) -> ResolvedArena {
        var mappedNodes = arena.nodes.map(mapFlatNode)
        // Rust stores `List.on_delete_actions` parallel to `children_indices` and puts
        // `EmptyState` inside `children_indices` when `isEmpty == true`. Reconcile both
        // so `HolmListView` and `HolmRecordRowView` work identically to `PreviewMockEngineClient`.
        for (listIndex, ffiNode) in arena.nodes.enumerated() {
            guard case let .list(isEmpty, onDeleteActions) = ffiNode.kind else { continue }
            if isEmpty {
                let emptyIdx = ffiNode.childrenIndices.first
                let current = mappedNodes[listIndex]
                mappedNodes[listIndex] = FlatResolvedNode(
                    irNodeId: current.irNodeId,
                    renderId: current.renderId,
                    kind: .list(ListProps(emptyStateIndex: emptyIdx, onDeleteActionId: nil)),
                    childrenIndices: [],
                    diffStatus: current.diffStatus,
                    desktopColumn: current.desktopColumn
                )
            } else {
                let firstDeleteActionId = onDeleteActions.compactMap { $0?.action }.first
                let currentList = mappedNodes[listIndex]
                mappedNodes[listIndex] = FlatResolvedNode(
                    irNodeId: currentList.irNodeId,
                    renderId: currentList.renderId,
                    kind: .list(ListProps(emptyStateIndex: nil, onDeleteActionId: firstDeleteActionId)),
                    childrenIndices: currentList.childrenIndices,
                    diffStatus: currentList.diffStatus,
                    desktopColumn: currentList.desktopColumn
                )

                for (rowOffset, childIndex) in ffiNode.childrenIndices.enumerated() {
                    let idx = Int(childIndex)
                    guard mappedNodes.indices.contains(idx),
                          onDeleteActions.indices.contains(rowOffset),
                          let deleteBinding = onDeleteActions[rowOffset] else { continue }
                    let rowNode = mappedNodes[idx]
                    if case let .recordRow(rowProps) = rowNode.kind {
                        let updatedProps = RecordRowProps(
                            recordKey: rowProps.recordKey,
                            title: rowProps.title,
                            subtitle: rowProps.subtitle,
                            trailing: rowProps.trailing,
                            badge: rowProps.badge,
                            badgeTone: rowProps.badgeTone,
                            progress: rowProps.progress,
                            icon: rowProps.icon,
                            onTapAction: rowProps.onTapAction,
                            onDeleteAction: mapActionBinding(deleteBinding)
                        )
                        mappedNodes[idx] = FlatResolvedNode(
                            irNodeId: rowNode.irNodeId,
                            renderId: rowNode.renderId,
                            kind: .recordRow(updatedProps),
                            childrenIndices: rowNode.childrenIndices,
                            diffStatus: rowNode.diffStatus,
                            desktopColumn: rowNode.desktopColumn
                        )
                    }
                }
            }
        }

        return ResolvedArena(
            snapshotSeq: arena.snapshotSeq,
            refreshPolicy: mapRefreshPolicy(arena.refreshPolicy),
            rootIndex: arena.rootIndex,
            nodes: mappedNodes
        )
    }

    static func mapFlatNode(_ node: FfiFlatResolvedNode) -> FlatResolvedNode {
        let kind: FlatNodeKind
        switch node.kind {
        case let .page(title, subtitle, desktopLayout, toolbarIndices):
            let layoutStr: String? = switch desktopLayout {
            case .singleColumn: "single_column"
            case .twoColumn: "two_column"
            case .split: "split"
            case nil: nil
            }
            kind = .page(PageProps(
                title: title,
                subtitle: subtitle,
                desktopLayout: layoutStr,
                toolbarIndices: toolbarIndices
            ))

        case let .section(title, subtitle):
            kind = .section(SectionProps(title: title, subtitle: subtitle))

        case let .vStack(spacing, alignment):
            kind = .vStack(StackProps(
                spacing: spacing.map(Double.init),
                alignment: alignment.map(mapStackAlignment) ?? .leading
            ))

        case let .hStack(spacing, alignment):
            kind = .hStack(StackProps(
                spacing: spacing.map(Double.init),
                alignment: alignment.map(mapStackAlignment) ?? .center
            ))

        case let .metricGrid(columns):
            kind = .metricGrid(MetricGridProps(columns: Int(columns ?? 2)))

        case let .metricCard(label, value, subtitle, tone):
            kind = .metricCard(MetricCardProps(
                label: label,
                value: value,
                subtitle: subtitle,
                icon: nil,
                tone: tone.map(mapTone) ?? .neutral
            ))

        case let .chart(chartType, title, yLabel, thresholdLine, tone, points):
            let mappedPoints = points.map { pt in
                ChartPoint(
                    x: pt.xLabel,
                    y: pt.y,
                    label: fromFfiValue(pt.x).stringValue
                )
            }
            let threshold = thresholdLine.map { line in
                ChartThreshold(
                    value: line.value,
                    label: line.label,
                    tone: line.tone.map(mapTone) ?? .warning
                )
            }
            kind = .chart(ChartProps(
                chartType: mapChartType(chartType),
                title: title,
                xLabel: nil,
                yLabel: yLabel,
                points: mappedPoints,
                thresholdLine: threshold,
                tone: tone.map(mapTone) ?? .accent
            ))

        case let .list(isEmpty, onDeleteActions):
            kind = .list(ListProps(
                emptyStateIndex: isEmpty ? node.childrenIndices.first : nil,
                onDeleteActionId: onDeleteActions.compactMap { $0?.action }.first
            ))

        case let .recordRow(title, subtitle, trailing, badge, tone, progress, onTap):
            let recordKey = Self.extractRowKey(from: node.renderId)
            kind = .recordRow(RecordRowProps(
                recordKey: recordKey,
                title: title,
                subtitle: subtitle,
                trailing: trailing,
                badge: badge,
                badgeTone: tone.map(mapTone),
                progress: progress,
                icon: nil,
                onTapAction: onTap.map(mapActionBinding),
                onDeleteAction: nil
            ))

        case let .emptyState(icon, title, subtitle, action, actionLabel):
            kind = .emptyState(EmptyStateProps(
                icon: icon,
                title: title,
                message: subtitle ?? "",
                actionLabel: actionLabel,
                action: action.map(mapActionBinding)
            ))

        case let .text(content, style, tone):
            kind = .text(TextProps(
                content: content,
                style: style.map(mapTextStyle) ?? .body,
                tone: tone.map(mapTone) ?? .neutral
            ))

        case .actionChips:
            kind = .actionChips(ActionChipsProps(scrollable: true))

        case let .chipItem(label, icon, active, tone, action):
            kind = .chipItem(ChipItemProps(
                label: label,
                icon: icon,
                selected: active,
                tone: tone.map(mapTone) ?? .accent,
                action: mapActionBinding(action)
            ))

        case let .button(label, icon, style, shortcut, disabled, action):
            kind = .button(ButtonProps(
                label: label,
                icon: icon,
                variant: style.map(mapButtonStyle) ?? .primary,
                shortcut: shortcut,
                disabled: disabled,
                action: mapActionBinding(action)
            ))

        case let .iconButton(icon, label, shortcut, disabled, action):
            kind = .iconButton(IconButtonProps(
                icon: icon,
                accessibilityLabel: label,
                shortcut: shortcut,
                disabled: disabled,
                tone: .accent,
                action: mapActionBinding(action)
            ))

        case let .searchBar(stateKey, placeholder, currentValue):
            kind = .searchBar(SearchBarProps(
                stateKey: stateKey,
                placeholder: placeholder ?? "搜索...",
                currentValue: currentValue
            ))

        case let .progressBar(label, current, target, ratio, subtitle, showPercentage, tone):
            kind = .progressBar(ProgressBarProps(
                label: label,
                current: current,
                target: target,
                ratio: ratio,
                subtitle: subtitle,
                showPercentage: showPercentage,
                tone: tone.map(mapTone) ?? .accent
            ))

        case let .segmentedControl(stateKey, label, currentValue, options):
            kind = .segmentedControl(SegmentedControlProps(
                stateKey: stateKey,
                label: label,
                currentValue: currentValue,
                options: options.map { SegmentedOption(value: $0.value, label: $0.label, icon: $0.icon) }
            ))

        case let .form(entity, mode, recordId, submitAction, submitLabel, initialValues, fieldDefaults):
            kind = .form(FormProps(
                entity: entity,
                mode: mapFormMode(mode),
                recordId: recordId,
                submitActionId: submitAction,
                submitLabel: submitLabel ?? "保存",
                initialValues: fromFfiMap(initialValues),
                fieldDefaults: fromFfiMap(fieldDefaults)
            ))

        case let .fieldInput(field, fieldType, label, placeholder, required, min, max, enumValues):
            kind = .fieldInput(FieldInputProps(
                field: field,
                label: label,
                placeholder: placeholder,
                fieldType: mapFieldInputType(fieldType, enumValues: enumValues),
                required: required,
                defaultValue: nil,
                min: min,
                max: max
            ))

        case let .errorPlaceholder(code, message, suggestedFixPrompt):
            kind = .errorPlaceholder(ErrorPlaceholderProps(
                code: code,
                message: message,
                suggestedFixPrompt: suggestedFixPrompt
            ))
        }

        return FlatResolvedNode(
            irNodeId: node.irNodeId,
            renderId: node.renderId,
            kind: kind,
            childrenIndices: node.childrenIndices,
            diffStatus: node.diffStatus.map(mapDiffStatus),
            desktopColumn: node.desktopColumn.map(mapDesktopColumn)
        )
    }

    static func mapDesktopColumn(_ column: FfiDesktopColumn) -> DesktopColumn {
        switch column {
        case .left: .left
        case .right: .right
        case .full: .full
        }
    }

    static func mapMenuBarSnapshot(_ snapshot: FfiMenuBarSnapshot) -> MenuBarSnapshot {
        MenuBarSnapshot(
            islandId: snapshot.islandId,
            islandName: snapshot.islandName,
            accent: snapshot.accent,
            sfSymbol: snapshot.sfSymbol,
            pillIcon: snapshot.pillIcon,
            pillText: snapshot.pillText,
            arena: mapResolvedArena(snapshot.arena)
        )
    }

    static func mapActionOutcome(_ outcome: FfiActionOutcome) -> ActionOutcome {
        let fieldErrors = outcome.fieldErrors
            .sorted { $0.key < $1.key }
            .map { FieldError(field: $0.key, message: $0.value) }

        let navigation: NavigationEffect? = outcome.navigation.first.map { nav in
            switch nav {
            case let .navigate(viewId, presentation, params):
                switch presentation {
                case .push:
                    return .push(viewId: viewId, params: fromFfiMap(params))
                case .sheet:
                    return .sheet(viewId: viewId, params: fromFfiMap(params))
                }
            case .dismiss:
                return .dismiss
            }
        }

        let toast = outcome.toasts.first.map { t in
            ToastMessage(message: t.message, tone: t.tone.map(mapTone) ?? .neutral)
        }

        let haptic = outcome.haptics.first.map(mapHapticStyle)

        return ActionOutcome(
            succeeded: outcome.succeeded,
            arena: outcome.resolvedArena.map(mapResolvedArena),
            fieldErrors: fieldErrors,
            navigation: navigation,
            toast: toast,
            haptic: haptic,
            viewState: fromFfiMap(outcome.newState),
            mutated: outcome.mutated,
            insertedRecords: outcome.insertedRecords.map {
                InsertedRecordRef(entityId: $0.entityId, recordId: $0.recordId)
            },
            hadDelete: outcome.hadDelete
        )
    }

    static func mapShapeStep(_ step: FfiShapeStep) -> ShapeStep {
        switch step {
        case let .needLlm(sessionId, attempt, stageLabel, systemPrompt, userPrompt):
            return .needLlm(
                sessionId: sessionId,
                attempt: attempt,
                stageLabel: stageLabel,
                systemPrompt: systemPrompt,
                userPrompt: userPrompt
            )

        case let .readyForPreview(sessionId, summary, changeItems, diffCounts, previewArena, degradationNote):
            let mappedItems = changeItems.enumerated().map { idx, item in
                mapChangeSummaryItem(item, index: idx)
            }
            return .readyForPreview(
                sessionId: sessionId,
                summary: summary,
                changeItems: mappedItems,
                diffCounts: DiffSummaryCounts(
                    added: diffCounts.added,
                    modified: diffCounts.modified,
                    moved: diffCounts.moved,
                    removed: diffCounts.removed,
                    schemaChanged: diffCounts.schemaChanged
                ),
                previewArena: mapResolvedArena(previewArena),
                degradationNote: degradationNote
            )

        case let .unsupportedCapability(reason, alternatives):
            return .unsupportedCapability(
                reason: reason,
                alternatives: alternatives.map {
                    UnsupportedAlternative(label: $0.label, prompt: $0.prompt)
                }
            )

        case let .failed(message, diagnostics):
            return .failed(
                message: message,
                diagnostics: diagnostics.map(mapDiagnosticError)
            )
        }
    }

    static func mapChangeSummaryItem(_ item: FfiChangeSummaryItem, index: Int) -> ChangeSummaryItem {
        let kind: ChangeKind = if item.scope == .schema {
            .schemaChanged
        } else {
            switch item.kind {
            case .added: .added
            case .modified, .moved: .modified
            case .removed: .removed
            }
        }

        let scopeLabel: String = switch item.scope {
        case .meta: "元信息"
        case .schema: "Schema"
        case .state: "状态"
        case .query: "查询"
        case .action: "动作"
        case .view: "视图"
        }

        return ChangeSummaryItem(
            id: "\(scopeLabel):\(item.targetId):\(index)",
            kind: kind,
            title: "[\(scopeLabel)] \(item.targetId)",
            detail: item.description,
            targetIrNodeId: item.scope == .view ? item.targetId : nil
        )
    }

    static func mapDiagnosticError(_ diag: FfiDiagnosticError) -> DiagnosticError {
        let detail = if diag.expected.isEmpty && diag.actual.isEmpty {
            diag.hint
        } else {
            "\(diag.hint)（预期：\(diag.expected)，实际：\(diag.actual)）"
        }
        return DiagnosticError(
            gate: "Gate\(diag.gate)",
            path: diag.path,
            entity: nil,
            fieldName: nil,
            fieldType: nil,
            errorCode: diag.code,
            message: detail
        )
    }

    static func mapMemoryCategory(_ category: FfiMemoryCategory) -> ShaperMemoryCategory {
        switch category {
        case .styleLayout: .styleLayout
        case .unitThreshold: .unitThreshold
        case .favoriteInstruction: .favoriteInstruction
        }
    }

    static func toFfiMemoryCategory(_ category: ShaperMemoryCategory) -> FfiMemoryCategory {
        switch category {
        case .styleLayout: .styleLayout
        case .unitThreshold: .unitThreshold
        case .favoriteInstruction: .favoriteInstruction
        }
    }

    static func toFfiBatchFormat(_ format: BatchInputFormat) -> FfiBatchInputFormat {
        switch format {
        case .auto: .auto
        case .csv: .csv
        case .tsv: .tsv
        case .jsonArray: .jsonArray
        }
    }

    static func mapBatchFormat(_ format: FfiBatchInputFormat) -> BatchInputFormat {
        switch format {
        case .auto: .auto
        case .csv: .csv
        case .tsv: .tsv
        case .jsonArray: .jsonArray
        }
    }

    static func mapBatchRowPreview(_ row: FfiImportRowPreview) -> BatchImportRowPreview {
        BatchImportRowPreview(
            rowIndex: row.rowIndex,
            valid: row.valid,
            fields: row.fields,
            fieldErrors: row.fieldErrors,
            defaultedFields: row.defaultedFields
        )
    }

    static func mapBatchParseResult(_ result: FfiBatchParseResult) -> BatchParseResult {
        BatchParseResult(
            detectedFormat: mapBatchFormat(result.detectedFormat),
            entity: result.entity,
            sourceColumns: result.sourceColumns,
            columnMappings: result.columnMappings,
            rows: result.rows.map(mapBatchRowPreview)
        )
    }

    static func mapIslandSummary(_ summary: FfiIslandSummary) -> IslandSummary {
        IslandSummary(
            islandId: summary.islandId,
            name: summary.name,
            icon: summary.icon,
            accent: summary.accent,
            headRevId: summary.headRevId,
            schemaRev: summary.schemaRev,
            recordCount: Int(summary.recordCount),
            updatedAtMs: summary.updatedAt,
            description: summary.description
        )
    }

    static func mapRevisionInfo(_ rev: FfiRevisionInfo, isHead: Bool) -> RevisionInfo {
        RevisionInfo(
            revId: rev.revId,
            islandId: rev.islandId,
            parentRevId: rev.parentRevId,
            schemaRev: rev.schemaRev,
            summary: rev.summary,
            createdAtMs: rev.createdAt,
            isHead: isHead
        )
    }

    static func mapError(_ error: Error) -> HolmEngineError {
        if let engineError = error as? HolmEngineError {
            return engineError
        }
        guard let ffiError = error as? HolmFfiError else {
            return .coreFailure(error.localizedDescription)
        }
        switch ffiError {
        case let .NotFound(message):
            if message.contains("revision") {
                return .revisionNotFound(message)
            }
            if message.contains("session") {
                return .shapeSessionNotFound(message)
            }
            if message.contains("view") {
                return .viewNotFound(message)
            }
            if message.contains("action") {
                return .actionNotFound(message)
            }
            if message.contains("island") {
                return .islandNotFound(message)
            }
            return .coreFailure(message)
        case let .InvalidInput(message):
            return .invalidInput(message)
        case let .Bridge(message):
            // `BridgeError::SessionBusy` surfaces as a Bridge error; keep the `SessionBusy:` prefix
            // so callers can distinguish it from other core failures (same contract as the mock).
            if message.contains("already has an operation in flight") {
                return .coreFailure("SessionBusy: \(message)")
            }
            return .coreFailure(message)
        case let .ValidationFailed(message),
             let .Storage(message),
             let .Runtime(message),
             let .Sync(message):
            return .coreFailure(message)
        }
    }

    private static func extractRowKey(from renderId: String) -> String {
        if let hashIndex = renderId.firstIndex(of: "#") {
            let nextIndex = renderId.index(after: hashIndex)
            return String(renderId[nextIndex...])
        }
        return renderId
    }
}
