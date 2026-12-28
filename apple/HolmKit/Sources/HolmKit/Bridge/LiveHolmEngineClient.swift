import CryptoKit
import Foundation
import HolmCoreFFI

/// Actor-isolated `HolmEngineClient` backed by the synchronous Rust UniFFI `HolmEngine`.
///
/// All synchronous FFI / SQLite calls execute on this actor's background cooperative executor
/// and never block `@MainActor`.
public actor LiveHolmEngineClient: HolmEngineClient {
    public nonisolated static let starterIslandsSeededMetaKey = "v1_starter_islands_seeded"

    let engine: HolmEngine
    private let nowMsProvider: @Sendable () -> Int64
    private let tzOffsetProvider: @Sendable () -> Int32
    private var nextSnapshotSeq: UInt64 = 1
    private var starterSeedScopeKey: String?
    private var starterIslandsSeededInMemory: Bool = false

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
        self.starterSeedScopeKey = Self.scopeHash(for: dbPath)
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
        self.starterSeedScopeKey = nil
    }

    /// Binds the local-only `v1_starter_islands_seeded` migration marker to the given file-backed DB path.
    public func configureStarterSeedScope(dbPath: String) {
        self.starterSeedScopeKey = Self.scopeHash(for: dbPath)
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

    /// Installs all 3 classic benchmark seeds (`caffeine_tracker`, `daily_ledger`, `habit_pulse`) idempotently.
    /// Permanently preserved at 3 classic seeds for backward compatibility with existing integration tests.
    @discardableResult
    public func installBundledSeedsIfEmpty() throws -> [String] {
        let jsons = try HolmSeedLoader.loadAllSeedJsons()
        return try jsons.map { try installSeedIfEmpty(seedJson: $0) }
    }

    /// Runs at most once per local database: losslessly installs any missing built-in starter islands
    /// (all 9 in canonical order) without overwriting existing islands or records, skips any island
    /// previously deleted by the user, and persists the local-only `v1_starter_islands_seeded` marker
    /// (strictly zero oplog writes for the marker).
    @discardableResult
    public func seedMissingStarterIslandsOnce() async throws -> [String] {
        do {
            let jsons = try HolmSeedLoader.loadStarterSeedJsons()
            let installed = try engine.seedMissingStarterIslandsOnce(seedJsons: jsons)
            markStarterSeedMarkerSet()
            return installed
        } catch {
            throw Self.mapError(error)
        }
    }

    /// Returns whether the local-only `v1_starter_islands_seeded` marker is currently set.
    public func hasSeededStarterIslandsOnce() -> Bool {
        isStarterSeedMarkerSet()
    }

    private func isStarterSeedMarkerSet() -> Bool {
        if starterIslandsSeededInMemory {
            return true
        }
        if let scopeKey = starterSeedScopeKey {
            return UserDefaults.standard.bool(forKey: Self.markerDefaultsKey(scopeKey: scopeKey))
        }
        return false
    }

    private func markStarterSeedMarkerSet() {
        starterIslandsSeededInMemory = true
        if let scopeKey = starterSeedScopeKey {
            UserDefaults.standard.set(true, forKey: Self.markerDefaultsKey(scopeKey: scopeKey))
        }
    }

    private static func scopeHash(for dbPath: String) -> String {
        let canonical = URL(fileURLWithPath: dbPath).standardizedFileURL.path
        let digest = SHA256.hash(data: Data(canonical.utf8))
        return digest.prefix(12).map { String(format: "%02x", $0) }.joined()
    }

    private static func markerDefaultsKey(scopeKey: String) -> String {
        "holm.local.\(starterIslandsSeededMetaKey).\(scopeKey)"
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

    public func reorderIslands(orderedIslandIds: [String]) async throws {
        do {
            try engine.reorderIslands(orderedIslandIds: orderedIslandIds)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func reorderRecords(
        islandId: String,
        entity: String,
        sortField: String,
        orderedRecordIds: [String],
        nowMs: Int64
    ) async throws -> ActionOutcome {
        do {
            let outcome = try engine.reorderRecords(
                islandId: islandId,
                entity: entity,
                sortField: sortField,
                orderedRecordIds: orderedRecordIds,
                nowMs: nowMs
            )
            return Self.mapActionOutcome(outcome)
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
            let jsons = try HolmSeedLoader.loadStarterSeedJsons()
            let restored = try jsons.map { try installSeedIfEmpty(seedJson: $0) }
            markStarterSeedMarkerSet()
            return restored
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - v0.4.0 Quick Capture (WS-E)

    public func parseQuickCapture(
        islandId: String,
        entity: String,
        inputText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureDraft {
        do {
            let draft = try engine.parseQuickCapture(
                islandId: islandId,
                entity: entity,
                inputText: inputText,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return QuickCaptureDraft(
                entity: draft.entity,
                rawInput: draft.rawInput,
                fields: draft.fields.mapValues(Self.fromFfiValue),
                fieldLabels: draft.fieldLabels,
                fieldLabelsEn: draft.fieldLabelsEn,
                matchedTokens: draft.matchedTokens.map {
                    QuickCaptureTokenMatch(
                        field: $0.field,
                        matchedText: $0.matchedText,
                        unitHint: $0.unitHint,
                        confidence: $0.confidence
                    )
                },
                confidence: draft.confidence,
                missingRequired: draft.missingRequired,
                warnings: draft.warnings,
                source: draft.source == .onDeviceAi ? .onDeviceAi : .deterministic,
                latencyUs: draft.latencyUs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func validateQuickCaptureDraft(
        islandId: String,
        entity: String,
        draftFields: [String: HolmValue],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureValidationResult {
        do {
            let res = try engine.validateQuickCaptureDraft(
                islandId: islandId,
                entity: entity,
                draftFields: draftFields.mapValues(Self.toFfiValue),
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return QuickCaptureValidationResult(
                entity: res.entity,
                valid: res.valid,
                sanitizedFields: res.sanitizedFields.mapValues(Self.fromFfiValue),
                fieldErrors: res.fieldErrors,
                missingRequired: res.missingRequired,
                defaultedFields: res.defaultedFields
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func extractOfflineMemoryCandidates(
        islandId: String,
        limit: UInt32,
        tzOffsetSecs: Int32
    ) async throws -> [OfflineMemoryCandidate] {
        do {
            return try engine.extractOfflineMemoryCandidates(
                islandId: islandId,
                limit: limit,
                tzOffsetSecs: tzOffsetSecs
            ).map { item in
                let category: OfflineMemoryCategory
                switch item.category {
                case .styleLayout: category = .styleLayout
                case .unitThreshold: category = .unitThreshold
                case .favoriteInstruction: category = .favoriteInstruction
                }
                return OfflineMemoryCandidate(
                    category: category,
                    keySlug: item.keySlug,
                    contentZh: item.contentZh,
                    contentEn: item.contentEn,
                    reasonZh: item.reasonZh,
                    reasonEn: item.reasonEn,
                    evidenceCount: item.evidenceCount,
                    confidence: item.confidence
                )
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func extractAllOfflineMemoryCandidates(
        limit: UInt32,
        tzOffsetSecs: Int32
    ) async throws -> [OfflineMemoryCandidate] {
        do {
            return try engine.extractAllOfflineMemoryCandidates(
                limit: limit,
                tzOffsetSecs: tzOffsetSecs
            ).map(Self.mapOfflineMemoryCandidate)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func extractMemoryCandidatesFromPrompt(
        prompt: String
    ) async -> [OfflineMemoryCandidate] {
        engine.extractMemoryCandidatesFromPrompt(prompt: prompt)
            .map(Self.mapOfflineMemoryCandidate)
    }

    public func autoMemoryKeySlug(
        category: OfflineMemoryCategory,
        content: String
    ) async -> String {
        let ffiCat: FfiOfflineMemoryCategory
        switch category {
        case .styleLayout: ffiCat = .styleLayout
        case .unitThreshold: ffiCat = .unitThreshold
        case .favoriteInstruction: ffiCat = .favoriteInstruction
        }
        return engine.autoMemoryKeySlug(category: ffiCat, content: content)
    }

    private static func mapOfflineMemoryCandidate(_ item: FfiOfflineMemoryCandidate) -> OfflineMemoryCandidate {
        let category: OfflineMemoryCategory
        switch item.category {
        case .styleLayout: category = .styleLayout
        case .unitThreshold: category = .unitThreshold
        case .favoriteInstruction: category = .favoriteInstruction
        }
        return OfflineMemoryCandidate(
            category: category,
            keySlug: item.keySlug,
            contentZh: item.contentZh,
            contentEn: item.contentEn,
            reasonZh: item.reasonZh,
            reasonEn: item.reasonEn,
            evidenceCount: item.evidenceCount,
            confidence: item.confidence
        )
    }

    // MARK: - v0.4.0 Local Media Attachments (WS-D)

    public func saveMediaAttachment(
        attachmentsRoot: String,
        mainBytes: Data,
        thumbBytes: Data,
        width: UInt32,
        height: UInt32,
        nowMs: Int64
    ) async throws -> MediaAttachmentMeta {
        do {
            let meta = try engine.saveMediaAttachment(
                attachmentsRoot: attachmentsRoot,
                mainBytes: mainBytes,
                thumbBytes: thumbBytes,
                width: width,
                height: height,
                nowMs: nowMs
            )
            return MediaAttachmentMeta(
                attachmentId: meta.attachmentId,
                mimeType: meta.mimeType,
                byteSize: meta.byteSize,
                thumbBytes: meta.thumbBytes,
                width: meta.width,
                height: meta.height,
                relPath: meta.relPath,
                thumbPath: meta.thumbPath,
                createdAt: meta.createdAt
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func readMediaAttachment(
        attachmentsRoot: String,
        attachmentId: String,
        thumb: Bool
    ) async throws -> MediaReadResult? {
        do {
            guard let res = try engine.readMediaAttachment(
                attachmentsRoot: attachmentsRoot,
                attachmentId: attachmentId,
                thumb: thumb
            ) else {
                return nil
            }
            return MediaReadResult(
                attachmentId: res.attachmentId,
                mimeType: res.mimeType,
                isThumb: res.isThumb,
                bytes: res.bytes
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func getMediaAttachmentPath(
        attachmentsRoot: String,
        attachmentId: String,
        thumb: Bool
    ) async throws -> String? {
        do {
            return try engine.getMediaAttachmentPath(
                attachmentsRoot: attachmentsRoot,
                attachmentId: attachmentId,
                thumb: thumb
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func bindMediaAttachment(
        islandId: String,
        entity: String,
        recordId: String,
        fieldName: String,
        attachmentId: String,
        nowMs: Int64
    ) async throws {
        do {
            try engine.bindMediaAttachment(
                islandId: islandId,
                entity: entity,
                recordId: recordId,
                fieldName: fieldName,
                attachmentId: attachmentId,
                nowMs: nowMs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func gcExpiredAttachments(
        attachmentsRoot: String,
        nowMs: Int64,
        graceMs: Int64
    ) async throws -> AttachmentGcSummary {
        do {
            let report = try engine.gcExpiredAttachments(
                attachmentsRoot: attachmentsRoot,
                nowMs: nowMs,
                graceMs: graceMs
            )
            return AttachmentGcSummary(
                removedRefs: report.removedRefs,
                removedMetadata: report.removedMetadata,
                removedFiles: report.removedFiles,
                removedTmpFiles: report.removedTmpFiles,
                skippedPaths: report.skippedPaths
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func getMediaUsage(islandId: String?) async throws -> MediaUsageSummary {
        do {
            let summary = try engine.getMediaUsage(islandId: islandId)
            return MediaUsageSummary(
                totalBytes: summary.totalBytes,
                islandBytes: summary.islandBytes,
                attachmentCount: summary.attachmentCount,
                islandSoftLimitExceeded: summary.islandSoftLimitExceeded,
                globalSoftLimitExceeded: summary.globalSoftLimitExceeded
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - v0.5.0 Phase-0 Frozen Contracts

    public func restoreDeletedRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {
        do {
            try engine.restoreDeletedRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func classifyTalkIntent(islandId: String, rawInput: String, lockedMode: TalkMode?) async throws -> TalkIntentResult {
        do {
            let ffiLocked: FfiTalkMode? = lockedMode.map {
                switch $0 {
                case .log: .log
                case .ask: .ask
                case .shape: .shape
                }
            }
            let r = try engine.classifyTalkIntent(islandId: islandId, rawInput: rawInput, lockedMode: ffiLocked)
            let mode: TalkMode = switch r.mode {
            case .log: .log
            case .ask: .ask
            case .shape: .shape
            }
            let conf: IntentConfidence = switch r.confidence {
            case .high: .high
            case .ambiguous: .ambiguous
            }
            return TalkIntentResult(mode: mode, confidence: conf, score: r.score, reasonZh: r.reasonZh, reasonEn: r.reasonEn, locked: r.locked)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func answerLocalDataQuestion(islandId: String, rawQuestion: String, nowMs: Int64, tzOffsetSecs: Int32) async throws -> LocalQaAnswer {
        do {
            let r = try engine.answerLocalDataQuestion(islandId: islandId, rawQuestion: rawQuestion, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
            return LocalQaAnswer(
                headlineZh: r.headlineZh,
                headlineEn: r.headlineEn,
                primaryValue: r.primaryValue,
                unit: r.unit,
                matchedCount: r.matchedCount,
                timeWindowLabel: r.timeWindowLabel,
                breakdown: r.breakdown.map { QaBreakdownItem(label: $0.label, value: $0.value, count: $0.count) },
                sourceQuerySummary: r.sourceQuerySummary
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func getMcpIslandPermission(islandId: String) async throws -> McpIslandPermissionRecord {
        do {
            let r = try engine.getMcpIslandPermission(islandId: islandId)
            return McpIslandPermissionRecord(islandId: r.islandId, canRead: r.canRead, canWriteData: r.canWriteData, canShapeIsland: r.canShapeIsland, updatedAt: r.updatedAt, note: r.note)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listMcpIslandPermissions() async throws -> [McpIslandPermissionRecord] {
        do {
            return try engine.listMcpIslandPermissions().map {
                McpIslandPermissionRecord(islandId: $0.islandId, canRead: $0.canRead, canWriteData: $0.canWriteData, canShapeIsland: $0.canShapeIsland, updatedAt: $0.updatedAt, note: $0.note)
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func setMcpIslandPermission(islandId: String, canRead: Bool, canWriteData: Bool, canShapeIsland: Bool, updatedAt: Int64, note: String?) async throws -> McpIslandPermissionRecord {
        do {
            let r = try engine.setMcpIslandPermission(islandId: islandId, canRead: canRead, canWriteData: canWriteData, canShapeIsland: canShapeIsland, updatedAt: updatedAt, note: note)
            return McpIslandPermissionRecord(islandId: r.islandId, canRead: r.canRead, canWriteData: r.canWriteData, canShapeIsland: r.canShapeIsland, updatedAt: r.updatedAt, note: r.note)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listMcpAuditLogs(islandId: String?, limit: UInt32) async throws -> [McpAuditLogRecord] {
        do {
            return try engine.listMcpAuditLogs(islandId: islandId, limit: limit).map {
                McpAuditLogRecord(auditId: $0.auditId, tsMs: $0.tsMs, clientName: $0.clientName, toolName: $0.toolName, islandId: $0.islandId, targetId: $0.targetId, actionKind: $0.actionKind, beforeRevId: $0.beforeRevId, afterRevId: $0.afterRevId, status: $0.status, summary: $0.summary, errorCode: $0.errorCode)
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - v1.1.0 Bidirectional MCP Decision Panel & Content Watermark

    public func listPendingMcpPanelRequests(nowMs: Int64) async throws -> [McpPanelRequestRecord] {
        do {
            return try engine.listPendingMcpPanelRequests(nowMs: nowMs).map {
                McpPanelRequestRecord(
                    requestId: $0.requestId,
                    clientName: $0.clientName,
                    panelKind: $0.panelKind,
                    title: $0.title,
                    summary: $0.summary,
                    islandId: $0.islandId,
                    payloadJson: $0.payloadJson,
                    status: $0.status,
                    createdAtMs: $0.createdAtMs,
                    expiresAtMs: $0.expiresAtMs
                )
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func resolveMcpPanelRequest(
        requestId: String,
        status: String,
        responseJson: String?,
        nowMs: Int64
    ) async throws -> Bool {
        do {
            return try engine.resolveMcpPanelRequest(
                requestId: requestId,
                status: status,
                responseJson: responseJson,
                nowMs: nowMs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func dismissAllExpiredMcpPanelRequests(nowMs: Int64) async throws -> UInt32 {
        do {
            return try engine.dismissAllExpiredMcpPanelRequests(nowMs: nowMs)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func getContentChangeWatermark() async throws -> String {
        do {
            return try engine.getContentChangeWatermark()
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listRecentMcpPanelRequests(limit: Int) async throws -> [McpPanelHistoryItem] {
        let clamped = UInt32(max(1, min(200, limit)))
        do {
            return try engine.listRecentMcpPanelRequests(limit: clamped).map {
                McpPanelHistoryItem(
                    id: $0.id,
                    kind: $0.kind,
                    title: $0.title,
                    summary: $0.summary,
                    islandId: $0.islandId,
                    status: $0.status,
                    responseJson: $0.responseJson,
                    createdAtMs: $0.createdAtMs,
                    resolvedAtMs: $0.resolvedAtMs
                )
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func validateThemePackJson(rawJson: String) async throws -> ThemePackValidationResult {
        do {
            let r = try engine.validateThemePackJson(rawJson: rawJson)
            return ThemePackValidationResult(valid: r.valid, packId: r.packId, errorDetails: r.errorDetails)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func importThemePack(rawJson: String, nowMs: Int64) async throws -> StoredThemePackRecord {
        do {
            let r = try engine.importThemePack(rawJson: rawJson, nowMs: nowMs)
            return StoredThemePackRecord(packId: r.packId, name: r.name, nameEn: r.nameEn, author: r.author, packJson: r.packJson, createdAt: r.createdAt, updatedAt: r.updatedAt)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listThemePacks() async throws -> [StoredThemePackRecord] {
        do {
            return try engine.listThemePacks().map {
                StoredThemePackRecord(packId: $0.packId, name: $0.name, nameEn: $0.nameEn, author: $0.author, packJson: $0.packJson, createdAt: $0.createdAt, updatedAt: $0.updatedAt)
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func deleteThemePack(packId: String) async throws -> Bool {
        do {
            return try engine.deleteThemePack(packId: packId)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord] {
        do {
            return try engine.listEvolutionFrames(islandId: islandId).map {
                EvolutionFrameRecord(revId: $0.revId, parentRevId: $0.parentRevId, schemaRev: $0.schemaRev, createdAt: $0.createdAt, summary: $0.summary, changeLines: $0.changeLines, isHead: $0.isHead)
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func extractDominantColor(rgba32x32: Data, defaultAccentHex: String, einkMode: Bool) async throws -> ExtractedPaletteRecord {
        do {
            let r = try engine.extractDominantColor(rgba32x32: rgba32x32, defaultAccentHex: defaultAccentHex, einkMode: einkMode)
            return ExtractedPaletteRecord(accentHex: r.accentHex, foregroundHex: r.foregroundHex, surfaceTintHex: r.surfaceTintHex, fellBackToDefault: r.fellBackToDefault, grayscaleDegraded: r.grayscaleDegraded)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func exportIslandToMarkdownFolder(islandId: String, entity: String, folderPath: String, nowMs: Int64) async throws -> HolmMarkdownSyncReport {
        do {
            let r = try engine.exportIslandToMarkdownFolder(islandId: islandId, entity: entity, folderPath: folderPath, nowMs: nowMs)
            return HolmMarkdownSyncReport(exportedCount: r.exportedCount, importedCount: r.importedCount, updatedCount: r.updatedCount, skippedCount: r.skippedCount, conflictPaths: r.conflictPaths, warnings: r.warnings)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func syncIslandWithMarkdownFolder(islandId: String, entity: String, folderPath: String, policy: HolmMarkdownConflictPolicy, nowMs: Int64) async throws -> HolmMarkdownSyncReport {
        do {
            let ffiPolicy: FfiMarkdownConflictPolicy = switch policy {
            case .preferFile: .preferFile
            case .preferHolm: .preferHolm
            case .skip: .skip
            }
            let r = try engine.syncIslandWithMarkdownFolder(islandId: islandId, entity: entity, folderPath: folderPath, policy: ffiPolicy, nowMs: nowMs)
            return HolmMarkdownSyncReport(exportedCount: r.exportedCount, importedCount: r.importedCount, updatedCount: r.updatedCount, skippedCount: r.skippedCount, conflictPaths: r.conflictPaths, warnings: r.warnings)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func previewDataToIsland(rawBytes: Data, format: HolmDropDataFormat, titleHint: String?, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandDetailedPreview {
        do {
            let ffiFormat: FfiDropDataFormat = Self.mapDropDataFormat(format)
            let r = try engine.previewDataToIslandWithRows(rawBytes: rawBytes, format: ffiFormat, titleHint: titleHint, themeOverride: themeOverride, primitiveOverride: primitiveOverride, islandNameOverride: islandNameOverride, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
            return Self.mapDetailedPreview(r)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func previewMarkdownFolderToIsland(folderPath: String, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandDetailedPreview {
        do {
            let r = try engine.previewMarkdownFolderToIsland(folderPath: folderPath, themeOverride: themeOverride, primitiveOverride: primitiveOverride, islandNameOverride: islandNameOverride, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
            return Self.mapDetailedPreview(r)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func createIslandFromData(rawBytes: Data, format: HolmDropDataFormat, titleHint: String?, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandCommitResult {
        do {
            let r = try engine.createIslandFromData(rawBytes: rawBytes, format: Self.mapDropDataFormat(format), titleHint: titleHint, themeOverride: themeOverride, primitiveOverride: primitiveOverride, islandNameOverride: islandNameOverride, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
            return HolmDataToIslandCommitResult(islandId: r.islandId, islandName: r.islandName, headRevId: r.headRevId, insertedCount: r.insertedCount, warnings: r.warnings)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func createIslandFromMarkdownFolder(folderPath: String, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandCommitResult {
        do {
            let r = try engine.createIslandFromMarkdownFolder(folderPath: folderPath, themeOverride: themeOverride, primitiveOverride: primitiveOverride, islandNameOverride: islandNameOverride, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
            return HolmDataToIslandCommitResult(islandId: r.islandId, islandName: r.islandName, headRevId: r.headRevId, insertedCount: r.insertedCount, warnings: r.warnings)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func applyLayoutTweak(islandId: String, viewId: String, action: DirectLayoutTweakAction, nowMs: Int64, tzOffsetSecs: Int32) async throws -> DirectLayoutTweakOutcome {
        do {
            let tweak: FfiLayoutTweakKind
            switch action {
            case let .moveUp(nodeId):
                tweak = .moveNodeUp(nodeId: nodeId)
            case let .moveDown(nodeId):
                tweak = .moveNodeDown(nodeId: nodeId)
            case let .setPageLayout(layout):
                let mode: FfiDesktopLayoutMode = switch layout {
                case .singleColumn: .singleColumn
                case .twoColumn: .twoColumn
                case .split: .split
                }
                tweak = .setPageLayout(layout: mode)
            case .resetPageLayout:
                tweak = .resetPageLayout
            case let .setNodeColumn(nodeId, column):
                let col: FfiDesktopColumnChoice = switch column {
                case .left: .left
                case .right: .right
                case .full: .full
                }
                tweak = .setNodeColumn(nodeId: nodeId, column: col)
            case let .renameNode(nodeId, newTitle):
                tweak = .renameNode(nodeId: nodeId, newTitle: newTitle)
            case let .removeNode(nodeId):
                tweak = .removeNode(nodeId: nodeId)
            case let .setGridColumns(nodeId, columns):
                tweak = .setGridColumns(nodeId: nodeId, columns: UInt8(clamping: columns))
            case let .setChartType(nodeId, chartType):
                let ct: FfiChartTypeChoice = switch chartType {
                case .bar: .bar
                case .horizontalBar: .horizontalBar
                case .line: .line
                case .area: .area
                case .pie: .pie
                }
                tweak = .setChartType(nodeId: nodeId, chartType: ct)
            }
            let r = try engine.applyLayoutTweak(req: FfiLayoutTweakRequest(islandId: islandId, viewId: viewId, tweak: tweak, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs))
            return DirectLayoutTweakOutcome(
                newRevId: r.revision.revId,
                previousRevId: r.previousRevId,
                summaryZh: r.summaryZh,
                summaryEn: r.summaryEn,
                undoDurationMs: r.undoDurationMs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func forkIslandFromRevision(sourceIslandId: String, targetRevId: String, newIslandName: String?, copyRecords: Bool, nowMs: Int64) async throws -> ForkIslandResultModel {
        do {
            let r = try engine.forkIslandFromRevision(req: FfiForkIslandRequest(sourceIslandId: sourceIslandId, targetRevId: targetRevId, newIslandName: newIslandName, copyRecords: copyRecords, nowMs: nowMs))
            return ForkIslandResultModel(newIslandId: r.newIslandId, newIslandName: r.newIslandName, copiedRecordCount: r.copiedRecordCount)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func exportThemePackJson(packId: String) async throws -> String {
        do {
            return try engine.exportThemePackJson(packId: packId)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func applyThemePackToIsland(islandId: String, packId: String, nowMs: Int64) async throws -> RevisionInfo {
        do {
            let r = try engine.applyThemePackToIsland(islandId: islandId, packId: packId, nowMs: nowMs)
            return Self.mapRevisionInfo(r, isHead: true)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func clearIslandThemePack(islandId: String, nowMs: Int64) async throws -> RevisionInfo {
        do {
            let r = try engine.clearIslandThemePack(islandId: islandId, nowMs: nowMs)
            return Self.mapRevisionInfo(r, isHead: true)
        } catch {
            throw Self.mapError(error)
        }
    }

    private static func mapDropDataFormat(_ format: HolmDropDataFormat) -> FfiDropDataFormat {
        switch format {
        case .auto: .auto
        case .csv: .csv
        case .tsv: .tsv
        case .jsonArray: .jsonArray
        case .markdownFolder: .markdownFolder
        }
    }

    private static func mapDropDataFormatFromFfi(_ format: FfiDropDataFormat) -> HolmDropDataFormat {
        switch format {
        case .auto: .auto
        case .csv: .csv
        case .tsv: .tsv
        case .jsonArray: .jsonArray
        case .markdownFolder: .markdownFolder
        }
    }

    private static func mapDetailedPreview(_ r: FfiDataToIslandDetailedPreview) -> HolmDataToIslandDetailedPreview {
        HolmDataToIslandDetailedPreview(
            detectedFormat: mapDropDataFormatFromFfi(r.detectedFormat),
            suggestedName: r.suggestedName,
            suggestedTheme: r.suggestedTheme,
            suggestedPrimitive: r.suggestedPrimitive,
            rowCount: r.rowCount,
            columnHeaders: r.columnHeaders,
            fields: r.fields.map {
                HolmInferredFieldSummary(
                    fieldName: $0.fieldName,
                    displayLabel: $0.displayLabel,
                    fieldType: String(describing: $0.fieldType),
                    sampleValues: $0.sampleValues
                )
            },
            previewRows: r.previewRows.map {
                HolmDropPreviewRow(rowIndex: $0.rowIndex, displayCells: $0.displayCells)
            },
            draftIrJson: r.draftIrJson,
            warnings: r.warnings
        )
    }

    // MARK: - v0.3.0 Archipelago (WS-B)

    public func listCrossIslandGrants(sourceIslandId: String?) async throws -> [CrossIslandGrantRecord] {
        do {
            return try engine.listCrossIslandGrants(sourceIslandId: sourceIslandId).map(Self.mapGrantRecord)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func setCrossIslandGrant(
        sourceIslandId: String,
        targetIslandId: String,
        capability: CrossIslandCapability,
        enabled: Bool,
        note: String?
    ) async throws {
        let ffiCap: FfiCrossIslandCapability = capability == .writeRecord ? .writeRecord : .dispatchAction
        do {
            try engine.setCrossIslandGrant(
                sourceIslandId: sourceIslandId,
                targetIslandId: targetIslandId,
                capability: ffiCap,
                enabled: enabled,
                note: note
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listIslandSchemaSummary(islandId: String) async throws -> IslandSchemaBrief {
        do {
            let brief = try engine.listIslandSchemaSummary(islandId: islandId)
            return IslandSchemaBrief(
                islandId: brief.islandId,
                name: brief.name,
                entities: brief.entities.map { entity in
                    EntitySchemaBrief(
                        entityId: entity.entityId,
                        fields: entity.fields.map { field in
                            CrossIslandFieldSummary(
                                name: field.name,
                                fieldType: Self.fieldTypeLabel(field.fieldType),
                                required: field.required,
                                hasDefault: field.hasDefault,
                                enumValues: field.enumValues
                            )
                        }
                    )
                },
                actionIds: brief.actionIds,
                viewIds: brief.viewIds,
                crossIslandLinks: brief.crossIslandLinks.map(Self.mapCrossIslandLink)
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    static func mapCrossIslandLink(_ link: FfiCrossIslandLink) -> CrossIslandLinkRecord {
        CrossIslandLinkRecord(
            sourceIslandId: link.sourceIslandId,
            targetIslandId: link.targetIslandId,
            kind: mapCrossIslandLinkKind(link.kind),
            targetSubjects: link.targetSubjects,
            referenceCount: Int(link.referenceCount)
        )
    }

    static func mapCrossIslandLinkKind(_ kind: FfiCrossIslandLinkKind) -> CrossIslandLinkKind {
        switch kind {
        case .readQuery: return .readQuery
        case .navigate: return .navigate
        case .writeRecord: return .writeRecord
        case .dispatchAction: return .dispatchAction
        }
    }

    // MARK: - v0.3.0 Reminders (WS-C)

    public func computeReminderSchedule(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        horizonDays: UInt32
    ) async throws -> [ScheduledReminder] {
        do {
            return try engine.computeReminderSchedule(
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                horizonDays: horizonDays
            ).map { item in
                ScheduledReminder(
                    identifier: item.identifier,
                    dedupKey: item.dedupKey,
                    islandId: item.islandId,
                    reminderId: item.reminderId,
                    title: item.title,
                    body: item.body,
                    targetViewId: item.targetViewId,
                    deepLinkURL: item.deepLinkUrl,
                    fireAtMs: item.fireAtMs,
                    windowBucket: item.windowBucket,
                    deferredByQuietHours: item.deferredByQuietHours,
                    recordId: item.recordId
                )
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func evaluateThresholdReminders(
        islandId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> [TriggeredReminder] {
        do {
            return try engine.evaluateThresholdReminders(
                islandId: islandId,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            ).map { item in
                let op: ThresholdReminderOperator
                switch item.operator {
                case .gt: op = .gt
                case .gte: op = .gte
                case .lt: op = .lt
                case .lte: op = .lte
                }
                return TriggeredReminder(
                    identifier: item.identifier,
                    dedupKey: item.dedupKey,
                    islandId: item.islandId,
                    reminderId: item.reminderId,
                    title: item.title,
                    body: item.body,
                    targetViewId: item.targetViewId,
                    deepLinkURL: item.deepLinkUrl,
                    firedAtMs: item.firedAtMs,
                    deliverAtMs: item.deliverAtMs,
                    windowBucket: item.windowBucket,
                    metricValue: item.metricValue,
                    threshold: item.threshold,
                    operatorKind: op,
                    deferredByQuietHours: item.deferredByQuietHours
                )
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func getReminderPrefs(scopeId: String) async throws -> IslandReminderPrefs {
        do {
            let p = try engine.getReminderPrefs(scopeId: scopeId)
            return IslandReminderPrefs(
                scopeId: p.scopeId,
                enabled: p.enabled,
                quietStartMin: p.quietStartMin,
                quietEndMin: p.quietEndMin,
                updatedAtMs: p.updatedAtMs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func setReminderPrefs(
        scopeId: String,
        enabled: Bool,
        quietStartMin: Int32?,
        quietEndMin: Int32?,
        nowMs: Int64
    ) async throws {
        do {
            try engine.setReminderPrefs(
                scopeId: scopeId,
                enabled: enabled,
                quietStartMin: quietStartMin,
                quietEndMin: quietEndMin,
                nowMs: nowMs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listIslandReminders(islandId: String) async throws -> [ReminderSpecSummary] {
        do {
            return try engine.listIslandReminders(islandId: islandId).map { item in
                ReminderSpecSummary(
                    islandId: item.islandId,
                    reminderId: item.reminderId,
                    title: item.title,
                    body: item.body,
                    targetViewId: item.targetViewId,
                    enabled: item.enabled,
                    ruleKind: item.ruleKind,
                    ruleDetail: item.ruleDetail
                )
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listReminderFireLog(islandId: String, limit: UInt32) async throws -> [ReminderFireLogRecord] {
        do {
            return try engine.listReminderFireLog(islandId: islandId, limit: limit).map { item in
                ReminderFireLogRecord(
                    dedupKey: item.dedupKey,
                    islandId: item.islandId,
                    reminderId: item.reminderId,
                    firedAtMs: item.firedAtMs,
                    windowBucket: item.windowBucket
                )
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func recordReminderFired(
        dedupKey: String,
        islandId: String,
        reminderId: String,
        firedAtMs: Int64,
        windowBucket: String
    ) async throws -> Bool {
        do {
            return try engine.recordReminderFired(
                dedupKey: dedupKey,
                islandId: islandId,
                reminderId: reminderId,
                firedAtMs: firedAtMs,
                windowBucket: windowBucket
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - v0.3.0 Blueprints (WS-E)

    public func listGalleryTemplates() async throws -> [GalleryTemplateInfo] {
        engine.listGalleryTemplates().map { t in
            GalleryTemplateInfo(
                slug: t.slug,
                style: t.style,
                accent: t.accent,
                zhName: t.zhName,
                enName: t.enName
            )
        }
    }

    public func encodeIslandBlueprint(
        islandId: String,
        gallerySlug: String?,
        stripCrossIslandWrites: Bool
    ) async throws -> EncodedBlueprintBundle {
        do {
            let encoded = try engine.encodeIslandBlueprint(
                islandId: islandId,
                gallerySlug: gallerySlug,
                stripCrossIslandWrites: stripCrossIslandWrites
            )
            let tier: BlueprintTier
            switch encoded.tier {
            case .tier1Gallery: tier = .tier1Gallery
            case .tier2CompactQr: tier = .tier2CompactQr
            case .tier3Fallback: tier = .tier3Fallback
            }
            return EncodedBlueprintBundle(
                tier: tier,
                islandId: encoded.islandId,
                islandName: encoded.islandName,
                themeStyle: BlueprintThemeStyle(rawValue: encoded.themeStyle) ?? .native,
                accent: encoded.accent,
                qrPayload: encoded.qrPayload,
                clipboardPayload: encoded.clipboardPayload,
                uriByteLen: encoded.uriByteLen,
                compressedByteLen: encoded.compressedByteLen,
                uncompressedByteLen: encoded.uncompressedByteLen,
                redactedStrings: encoded.redactedStrings,
                strippedCrossIslandWrites: encoded.strippedCrossIslandWrites
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func previewImportBlueprint(
        payload: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BlueprintImportPreviewResult {
        do {
            let locale = HolmKitL10n.isEnglish() ? "en" : "zh-Hans"
            let p = try engine.previewImportBlueprint(
                payload: payload,
                locale: locale,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return BlueprintImportPreviewResult(
                info: BlueprintClonePreviewInfo(
                    originalIslandId: p.originalIslandId,
                    resolvedIslandId: p.resolvedIslandId,
                    renamedDueToConflict: p.renamedDueToConflict,
                    islandName: p.islandName,
                    themeStyle: BlueprintThemeStyle(rawValue: p.themeStyle) ?? .native,
                    entityCount: Int(p.entityCount),
                    viewCount: Int(p.viewCount),
                    reminderCount: Int(p.reminderCount),
                    crossIslandWriteCount: Int(p.crossIslandWriteCount),
                    collidingLocalIslandIds: p.collidingLocalIslandIds,
                    strippedExternalKeys: p.strippedExternalKeys
                ),
                hasCrossIslandRefs: p.hasCrossIslandRefs,
                referencedIslandIds: p.referencedIslandIds,
                diagnostics: p.diagnostics.map(Self.mapDiagnosticError)
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func commitImportBlueprint(
        payload: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> IslandSummary {
        do {
            let locale = HolmKitL10n.isEnglish() ? "en" : "zh-Hans"
            let summary = try engine.commitImportBlueprint(
                payload: payload,
                locale: locale,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapIslandSummary(summary)
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - v0.3.0 Theme Engine (WS-D)

    public func getIslandTheme(islandId: String) async throws -> HolmThemeSpec {
        do {
            return Self.mapThemeSpec(try engine.getIslandTheme(islandId: islandId))
        } catch {
            throw Self.mapError(error)
        }
    }

    public func setIslandTheme(
        islandId: String,
        theme: HolmThemeSpec,
        nowMs: Int64
    ) async throws -> RevisionInfo {
        do {
            let rev = try engine.setIslandTheme(
                islandId: islandId,
                theme: Self.toFfiThemeSpec(theme),
                nowMs: nowMs
            )
            return Self.mapRevisionInfo(rev, isHead: true)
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
        enumValues: [String]?,
        enumLabels: [String: String] = [:]
    ) -> FieldInputType {
        switch fieldType {
        case .text, nil:
            return .text
        case .number:
            return .number
        case .timestamp:
            return .datetime
        case .enum:
            let options = (enumValues ?? []).map { raw in
                let display = enumLabels[raw]?.trimmingCharacters(in: .whitespacesAndNewlines)
                return EnumOption(value: raw, label: (display?.isEmpty == false) ? display! : raw)
            }
            return .enumOptions(options)
        case .bool:
            return .toggle
        }
    }

    static func mapFormPresentation(_ presentation: FfiFormPresentation) -> FormPresentation {
        switch presentation {
        case .compact: return .compact
        case .inlineComposer: return .inlineComposer
        case .naturalDraft: return .naturalDraft
        }
    }

    static func mapFieldInputStyle(_ style: FfiFieldInputStyle) -> FieldInputStyle {
        switch style {
        case .auto: return .auto
        case .text: return .text
        case .multiline: return .multiline
        case .segmented: return .segmented
        case .pills: return .pills
        case .dropdown: return .dropdown
        }
    }

    static func mapFieldInputRole(_ role: FfiFieldInputRole) -> FieldInputRole {
        switch role {
        case .`default`: return .default
        case .title: return .title
        case .body: return .body
        case .meta: return .meta
        }
    }

    static func mapPromptStarterItem(_ item: FfiPromptStarterItem) -> PromptStarterItem {
        PromptStarterItem(
            id: item.id,
            badge: item.badge,
            title: item.title,
            hint: item.hint,
            prefillJson: item.prefillJson,
            targetFormId: item.targetFormId
        )
    }

    static func mapResolvedArena(_ arena: FfiResolvedArena) -> ResolvedArena {
        var mappedNodes = arena.nodes.map(mapFlatNode)
        // Rust stores `List.on_delete_actions` parallel to `children_indices` and puts
        // `EmptyState` inside `children_indices` when `isEmpty == true`. Reconcile both
        // so `HolmListView` and `HolmRecordRowView` work identically to `PreviewMockEngineClient`.
        for (listIndex, ffiNode) in arena.nodes.enumerated() {
            guard case let .list(
                isEmpty,
                onDeleteActions,
                sortable,
                sortEntity,
                sortField,
                rowRecordIds,
                reorderDisabledReason,
                unfilteredTotalCount
            ) = ffiNode.kind else { continue }
            if isEmpty {
                let emptyIdx = ffiNode.childrenIndices.first
                let current = mappedNodes[listIndex]
                mappedNodes[listIndex] = FlatResolvedNode(
                    irNodeId: current.irNodeId,
                    renderId: current.renderId,
                    kind: .list(ListProps(
                        emptyStateIndex: emptyIdx,
                        onDeleteActionId: nil,
                        sortable: sortable,
                        sortEntity: sortEntity,
                        sortField: sortField,
                        rowRecordIds: rowRecordIds,
                        reorderDisabledReason: reorderDisabledReason,
                        unfilteredTotalCount: unfilteredTotalCount
                    )),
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
                    kind: .list(ListProps(
                        emptyStateIndex: nil,
                        onDeleteActionId: firstDeleteActionId,
                        sortable: sortable,
                        sortEntity: sortEntity,
                        sortField: sortField,
                        rowRecordIds: rowRecordIds,
                        reorderDisabledReason: reorderDisabledReason,
                        unfilteredTotalCount: unfilteredTotalCount
                    )),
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
            nodes: mappedNodes,
            theme: arena.theme.map(Self.mapThemeSpec)
        )
    }

    static func mapFlatNode(_ node: FfiFlatResolvedNode) -> FlatResolvedNode {
        let kind: FlatNodeKind
        switch node.kind {
        case let .page(title, subtitle, desktopLayout, toolbarIndices, archetype, layoutExplicit):
            let layoutStr: String? = switch desktopLayout {
            case .singleColumn: "single_column"
            case .twoColumn: "two_column"
            case .split: "split"
            case nil: nil
            }
            let mappedArchetype: PageArchetype? = switch archetype {
            case .heroCockpit: .heroCockpit
            case .editorialMagazine: .editorialMagazine
            case .artifactCard: .artifactCard
            case .journeyPath: .journeyPath
            case .workbenchSplit: .workbenchSplit
            case nil: nil
            }
            kind = .page(PageProps(
                title: title,
                subtitle: subtitle,
                desktopLayout: layoutStr,
                toolbarIndices: toolbarIndices,
                archetype: mappedArchetype,
                layoutExplicit: layoutExplicit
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

        case let .list(
            isEmpty,
            onDeleteActions,
            sortable,
            sortEntity,
            sortField,
            rowRecordIds,
            reorderDisabledReason,
            unfilteredTotalCount
        ):
            kind = .list(ListProps(
                emptyStateIndex: isEmpty ? node.childrenIndices.first : nil,
                onDeleteActionId: onDeleteActions.compactMap { $0?.action }.first,
                sortable: sortable,
                sortEntity: sortEntity,
                sortField: sortField,
                rowRecordIds: rowRecordIds,
                reorderDisabledReason: reorderDisabledReason,
                unfilteredTotalCount: unfilteredTotalCount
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

        case let .emptyState(icon, title, subtitle, action, actionLabel, starterPrompts):
            kind = .emptyState(EmptyStateProps(
                icon: icon,
                title: title,
                message: subtitle ?? "",
                actionLabel: actionLabel,
                action: action.map(mapActionBinding),
                starterPrompts: starterPrompts.map(mapPromptStarterItem)
            ))

        case let .text(content, style, tone):
            kind = .text(TextProps(
                content: content,
                style: style.map(mapTextStyle) ?? .body,
                tone: tone.map(mapTone) ?? .neutral
            ))

        case let .actionChips(customLabel, customFormNodeIndex):
            kind = .actionChips(ActionChipsProps(
                scrollable: true,
                customLabel: customLabel,
                customFormNodeIndex: customFormNodeIndex
            ))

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

        case let .form(
            entity,
            mode,
            recordId,
            submitAction,
            submitLabel,
            initialValues,
            fieldDefaults,
            presentation,
            collapsible,
            triggerLabel,
            aiAssistLabel,
            samplePrompts,
            systemFields
        ):
            kind = .form(FormProps(
                entity: entity,
                mode: mapFormMode(mode),
                recordId: recordId,
                submitActionId: submitAction,
                submitLabel: submitLabel ?? "保存",
                initialValues: fromFfiMap(initialValues),
                fieldDefaults: fromFfiMap(fieldDefaults),
                presentation: mapFormPresentation(presentation),
                collapsible: collapsible,
                triggerLabel: triggerLabel,
                aiAssistLabel: aiAssistLabel,
                samplePrompts: samplePrompts,
                systemFields: systemFields
            ))

        case let .fieldInput(
            field,
            fieldType,
            label,
            placeholder,
            required,
            min,
            max,
            enumValues,
            enumLabels,
            inputStyle,
            role
        ):
            kind = .fieldInput(FieldInputProps(
                field: field,
                label: label,
                placeholder: placeholder,
                fieldType: mapFieldInputType(fieldType, enumValues: enumValues, enumLabels: enumLabels),
                required: required,
                defaultValue: nil,
                min: min,
                max: max,
                enumLabels: enumLabels,
                inputStyle: mapFieldInputStyle(inputStyle),
                role: mapFieldInputRole(role)
            ))

        case let .errorPlaceholder(code, message, suggestedFixPrompt):
            kind = .errorPlaceholder(ErrorPlaceholderProps(
                code: code,
                message: message,
                suggestedFixPrompt: suggestedFixPrompt
            ))

        // Full typed v0.4.0 creative interactive primitive mappings (9 primitives).
        case let .heatmapGrid(title, days, scaleMax, tone, cells, onDayTap):
            kind = .heatmapGrid(
                HeatmapGridProps(
                    title: title,
                    days: days,
                    scaleMax: scaleMax,
                    tone: tone.map(Self.mapTone) ?? .accent,
                    cells: cells.map {
                        HeatmapCellModel(dateIso: $0.dateIso, count: $0.count, value: $0.value, level: $0.level)
                    }
                ),
                onDayTap: onDayTap.map(Self.mapActionBinding)
            )
        case let .liveTimer(title, mode, defaultSeconds, presetSeconds, tone, onComplete):
            kind = .liveTimer(
                LiveTimerProps(
                    title: title,
                    mode: mode == .stopwatch ? .stopwatch : .countdown,
                    defaultSeconds: defaultSeconds,
                    presetSeconds: presetSeconds,
                    tone: tone.map(Self.mapTone) ?? .accent
                ),
                onComplete: onComplete.map(Self.mapActionBinding)
            )
        case let .timeline(dateField, tone, _, entries, title):
            kind = .timeline(
                TimelineProps(
                    title: title,
                    dateField: dateField,
                    tone: tone.map(Self.mapTone) ?? .neutral,
                    entries: entries.map {
                        TimelineEntryModel(
                            recordId: $0.recordId,
                            dateLabel: $0.dateLabel,
                            title: $0.title,
                            subtitle: $0.subtitle,
                            badge: $0.badge,
                            attachmentId: $0.attachmentId
                        )
                    }
                )
            )
        case let .coverShelf(columns, tone, isEmpty, items, title):
            kind = .coverShelf(
                CoverShelfProps(
                    title: title,
                    columns: Int(columns),
                    tone: tone.map(Self.mapTone) ?? .neutral,
                    isEmpty: isEmpty,
                    items: items.map(CoverItemModel.init(ffi:))
                )
            )
        case let .kanbanBoard(groupField, tone, columns, items, onMove):
            kind = .kanbanBoard(
                KanbanBoardProps(
                    groupField: groupField,
                    tone: tone.map(Self.mapTone) ?? .neutral,
                    columns: columns.map(KanbanColumnModel.init(ffi:)),
                    items: items.map(KanbanItemModel.init(ffi:)),
                    onMove: Self.mapActionBinding(onMove)
                )
            )
        case let .quadrantBoard(label, quadrantLabels, tone, points):
            kind = .quadrantBoard(
                QuadrantBoardProps(
                    label: label,
                    quadrantLabels: quadrantLabels,
                    tone: tone.map(Self.mapTone) ?? .neutral,
                    points: points.map(QuadrantPointModel.init(ffi:))
                )
            )
        case let .stampGrid(title, targetCount, currentStreak, longestStreak, stampIcon, tone, cells, onStamp):
            kind = .stampGrid(
                StampGridProps(
                    title: title,
                    targetCount: Int(targetCount),
                    currentStreak: Int(currentStreak),
                    longestStreak: Int(longestStreak),
                    stampIcon: stampIcon,
                    tone: tone.map(Self.mapTone),
                    cells: cells.map {
                        StampGridCellModel(dateIso: $0.dateIso, stamped: $0.stamped, label: $0.label)
                    }
                ),
                onStamp: onStamp.map(Self.mapActionBinding)
            )
        case let .randomPicker(title, buttonLabel, style, tone, candidates, onPick):
            kind = .randomPicker(
                RandomPickerProps(
                    title: title,
                    buttonLabel: buttonLabel,
                    style: style == .blindBox ? .blindBox : .wheel,
                    tone: tone.map(Self.mapTone),
                    candidates: candidates.map {
                        PickerCandidateModel(id: $0.id, label: $0.label, value: $0.value)
                    }
                ),
                onPick: onPick.map(Self.mapActionBinding)
            )
        case let .mediaGallery(columns, _, items, onAdd):
            kind = .mediaGallery(
                MediaGalleryProps(
                    columns: Int(columns),
                    items: items.map {
                        MediaGalleryItemModel(
                            recordId: $0.recordId,
                            attachmentId: $0.attachmentId,
                            caption: $0.caption,
                            dateLabel: $0.dateLabel,
                            hasThumb: $0.hasThumb
                        )
                    }
                ),
                onAdd: onAdd.map(Self.mapActionBinding)
            )
        case let .imagePinboard(title, baseAttachmentId, pins, onPinAdd):
            kind = .imagePinboard(
                ImagePinboardProps(
                    title: title,
                    baseAttachmentId: baseAttachmentId,
                    pins: pins.map(PinboardPinModel.init(ffi:)),
                    onPinAdd: onPinAdd.map(Self.mapActionBinding)
                )
            )
        case let .filmstrip(title, tone, items):
            kind = .filmstrip(
                FilmstripProps(
                    title: title,
                    tone: tone.map(Self.mapTone),
                    items: items.map(FilmstripItemModel.init(ffi:))
                )
            )
        case let .compareSlider(title, beforeLabel, afterLabel, allowExportCard, dualRecordMode, pairs):
            kind = .compareSlider(
                CompareSliderProps(
                    title: title,
                    beforeLabel: beforeLabel,
                    afterLabel: afterLabel,
                    allowExportCard: allowExportCard,
                    dualRecordMode: dualRecordMode,
                    pairs: pairs.map(ComparePairItemModel.init(ffi:))
                )
            )
        case let .tactileDial(field, stateKey, label, value, min, max, step, unit, tone, onChange):
            kind = .tactileDial(
                TactileDialProps(
                    field: field,
                    stateKey: stateKey,
                    label: label,
                    value: value,
                    min: min,
                    max: max,
                    step: step,
                    unit: unit,
                    tone: tone.map(Self.mapTone)
                ),
                onChange: onChange.map(Self.mapActionBinding)
            )
        case let .layoutFrame(frameKind, columns, stateKey, data, tabs, lenses, snap):
            kind = .layoutFrame(
                LayoutFrameProps(
                    frameKind: frameKind,
                    columns: columns,
                    stateKey: stateKey,
                    data: data,
                    snap: snap,
                    tabs: tabs.map { FrameTabSpec(id: $0.id, label: $0.label, icon: $0.icon) },
                    lenses: lenses.map { lens in
                        let mode: ViewLensMode = switch lens.mode {
                        case .kanban: .kanban
                        case .quadrant: .quadrant
                        case .shelf: .shelf
                        case .timeline: .timeline
                        case .list: .list
                        }
                        return ViewLensSpec(
                            id: lens.id,
                            label: lens.label,
                            icon: lens.icon,
                            mode: mode,
                            groupField: lens.groupField,
                            xField: lens.xField,
                            yField: lens.yField,
                            coverField: lens.coverField,
                            dateField: lens.dateField,
                            title: lens.title,
                            subtitle: lens.subtitle,
                            badge: lens.badge
                        )
                    }
                )
            )
        case let .visualPlot(mark, title, yLabel, tone, crossFilterKey, points, bandRanges, referenceLines, annotations, onSelect):
            kind = .visualPlot(
                VisualPlotProps(
                    mark: mark,
                    title: title,
                    yLabel: yLabel,
                    tone: tone.map(Self.mapTone),
                    crossFilterKey: crossFilterKey,
                    points: points.map {
                        ChartPoint(
                            x: $0.xLabel,
                            y: $0.y,
                            label: $0.xLabel
                        )
                    },
                    bandRanges: bandRanges.map {
                        PlotBandRange(low: $0.low, high: $0.high)
                    },
                    referenceLines: referenceLines.map { ref in
                        PlotReferenceLine(
                            value: ref.value,
                            label: ref.label,
                            tone: ref.tone.map(Self.mapTone),
                            dashed: ref.dashed
                        )
                    },
                    annotations: annotations.map { ann in
                        .pointIndex(
                            index: Int(ann.index),
                            label: ann.label,
                            tone: Self.mapTone(ann.tone)
                        )
                    }
                ),
                onSelect: onSelect.map(Self.mapActionBinding)
            )
        case let .pebbleJar(title, jarShape, shakeEnabled, pebbles, overflowCount, onPebbleTap):
            kind = .pebbleJar(
                PebbleJarProps(
                    title: title,
                    jarShape: jarShape,
                    shakeEnabled: shakeEnabled,
                    overflowCount: overflowCount,
                    pebbles: pebbles.map { pebble in
                        SettledPebbleModel(
                            recordId: pebble.recordId,
                            label: pebble.label,
                            x: pebble.x,
                            y: pebble.y,
                            radius: pebble.radius,
                            rotation: pebble.rotation,
                            tone: Self.mapTone(pebble.tone)
                        )
                    }
                ),
                onPebbleTap: onPebbleTap.map(Self.mapActionBinding)
            )
        case let .livingScene(sceneKind, vectorFrame, dioramaState, title, caption, tone):
            let mappedVectorFrame: ResolvedLiveVectorFrameModel? = vectorFrame.map { vf in
                let presetWire = switch vf.preset {
                case .liquidCup: "liquid_cup"
                case .sproutPot: "sprout_pot"
                case .budgetOrb: "budget_orb"
                }
                return ResolvedLiveVectorFrameModel(
                    preset: presetWire,
                    value: vf.value,
                    maxValue: vf.maxValue,
                    ratio: vf.ratio,
                    stage: Int(vf.stage),
                    tone: Self.mapTone(vf.tone)
                )
            }
            let mappedDioramaState: ResolvedDioramaStateModel? = dioramaState.map { ds in
                ResolvedDioramaStateModel(
                    dayPhase: ds.dayPhase,
                    weather: ds.weather,
                    flourishLevel: Int(ds.flourishLevel),
                    beaconLit: ds.beaconLit
                )
            }
            kind = .livingScene(
                LivingSceneProps(
                    sceneKind: sceneKind,
                    title: title,
                    caption: caption,
                    tone: tone.map(Self.mapTone),
                    vectorFrame: mappedVectorFrame,
                    dioramaState: mappedDioramaState
                )
            )
        case let .creativeCanvas(canvasKind, title, baseAttachmentId, onSaveSketch, onMoveItem):
            kind = .creativeCanvas(
                CreativeCanvasProps(
                    canvasKind: canvasKind,
                    title: title,
                    baseAttachmentId: baseAttachmentId
                ),
                onSaveSketch: onSaveSketch.map(Self.mapActionBinding),
                onMoveItem: onMoveItem.map(Self.mapActionBinding)
            )
        case let .codeDiff(title, filePath, language, viewMode, lines, additions, deletions, totalLines, truncated, rawDiff, emptyMessage):
            kind = .codeDiff(
                CodeDiffProps(
                    title: title,
                    filePath: filePath,
                    language: language,
                    viewMode: viewMode,
                    lines: lines.map { line in
                        let mappedKind: DiffLineKind = switch line.kind {
                        case .context: .context
                        case .added: .added
                        case .removed: .removed
                        case .hunkHeader: .hunkHeader
                        case .fileHeader: .fileHeader
                        }
                        return DiffLine(
                            kind: mappedKind,
                            oldLine: line.oldLine,
                            newLine: line.newLine,
                            text: line.text
                        )
                    },
                    additions: additions,
                    deletions: deletions,
                    totalLines: totalLines,
                    truncated: truncated,
                    rawDiff: rawDiff,
                    emptyMessage: emptyMessage
                )
            )
        case let .logStream(title, entries, defaultCollapsed, showLevelFilter, infoCount, warnCount, errorCount, successCount, truncated, rawLog, emptyMessage):
            kind = .logStream(
                LogStreamProps(
                    title: title,
                    entries: entries.map { entry in
                        let mappedLevel: LogLevelKind = switch entry.level {
                        case .debug: .debug
                        case .info: .info
                        case .warn: .warn
                        case .error: .error
                        case .success: .success
                        }
                        return LogStreamEntry(
                            id: entry.id,
                            timestamp: entry.timestamp,
                            level: mappedLevel,
                            group: entry.group,
                            message: entry.message,
                            detail: entry.detail
                        )
                    },
                    defaultCollapsed: defaultCollapsed,
                    showLevelFilter: showLevelFilter,
                    infoCount: infoCount,
                    warnCount: warnCount,
                    errorCount: errorCount,
                    successCount: successCount,
                    truncated: truncated,
                    rawLog: rawLog,
                    emptyMessage: emptyMessage
                )
            )
        case let .jsonTree(title, nodes, initialExpandDepth, searchable, rootSummary, rawJson, parseError, truncated, emptyMessage):
            kind = .jsonTree(
                JsonTreeProps(
                    title: title,
                    nodes: nodes.map { item in
                        let mappedKind: JsonValueKind = switch item.valueKind {
                        case .object: .object
                        case .array: .array
                        case .string: .string
                        case .number: .number
                        case .bool: .bool
                        case .null: .null
                        }
                        return JsonTreeNode(
                            id: item.id,
                            parentId: item.parentId,
                            depth: item.depth,
                            path: item.path,
                            key: item.key,
                            valueKind: mappedKind,
                            valueText: item.valueText,
                            childCount: item.childCount
                        )
                    },
                    initialExpandDepth: initialExpandDepth,
                    searchable: searchable,
                    rootSummary: rootSummary,
                    rawJson: rawJson,
                    parseError: parseError,
                    truncated: truncated,
                    emptyMessage: emptyMessage
                )
            )
        case let .artifactCanvas(title, mode, items, checks, allowPinAnnotations, emptyMessage):
            kind = .artifactCanvas(
                ArtifactCanvasProps(
                    title: title,
                    mode: mode,
                    items: items.map { item in
                        ArtifactCanvasItem(
                            id: item.id,
                            label: item.label,
                            attachmentId: item.attachmentId,
                            localImagePath: item.localImagePath,
                            beforeAttachmentId: item.beforeAttachmentId,
                            beforeLocalImagePath: item.beforeLocalImagePath,
                            beforeLabel: item.beforeLabel,
                            afterLabel: item.afterLabel,
                            caption: item.caption
                        )
                    },
                    checks: checks.map { chk in
                        ArtifactCheckItem(
                            id: chk.id,
                            label: chk.label,
                            status: chk.status,
                            detail: chk.detail
                        )
                    },
                    allowPinAnnotations: allowPinAnnotations,
                    emptyMessage: emptyMessage
                )
            )
        case let .nodeGraph(title, layout, direction, nodes, edges, layerCount, selectable, emptyMessage):
            kind = .nodeGraph(
                NodeGraphProps(
                    title: title,
                    layout: layout,
                    direction: direction,
                    nodes: nodes.map { n in
                        NodeGraphNode(
                            id: n.id,
                            label: n.label,
                            subtitle: n.subtitle,
                            group: n.group,
                            status: n.status,
                            detail: n.detail,
                            badges: n.badges,
                            layer: n.layer,
                            orderInLayer: n.orderInLayer
                        )
                    },
                    edges: edges.map { e in
                        NodeGraphEdge(
                            from: e.from,
                            to: e.to,
                            label: e.label,
                            style: e.style
                        )
                    },
                    layerCount: layerCount,
                    selectable: selectable,
                    emptyMessage: emptyMessage
                )
            )
        case let .intervalTrack(title, mode, totalMs, unitLabel, intervals, emptyMessage):
            kind = .intervalTrack(
                IntervalTrackProps(
                    title: title,
                    mode: mode,
                    totalMs: totalMs,
                    unitLabel: unitLabel,
                    intervals: intervals.map { entry in
                        IntervalTrackEntry(
                            id: entry.id,
                            parentId: entry.parentId,
                            lane: entry.lane,
                            label: entry.label,
                            startMs: entry.startMs,
                            durationMs: entry.durationMs,
                            status: entry.status,
                            metricBadge: entry.metricBadge,
                            detail: entry.detail,
                            depth: entry.depth,
                            hasChildren: entry.hasChildren
                        )
                    },
                    emptyMessage: emptyMessage
                )
            )
        }

        let mappedNodeStyle: NodeStyle? = node.nodeStyle.map { ns in
            let surface: NodeSurface = switch ns.surface {
            case .inherit: .inherit
            case .card: .card
            case .tinted: .tinted
            case .translucent: .translucent
            case .outlined: .outlined
            case .inverted: .inverted
            }
            let emphasis: NodeEmphasis = switch ns.emphasis {
            case .subtle: .subtle
            case .default: .default
            case .elevated: .elevated
            case .hero: .hero
            }
            let shape: NodeShape = switch ns.shape {
            case .themeDefault: .themeDefault
            case .sharp: .sharp
            case .rounded: .rounded
            case .pill: .pill
            case .chamfer: .chamfer
            }
            let span: NodeSpan = switch ns.span {
            case .one: .one
            case .two: .two
            case .full: .full
            }
            let pattern: NodePattern = switch ns.pattern {
            case .none: .none
            case .dots: .dots
            case .grid: .grid
            case .diagonal: .diagonal
            case .paperGrain: .paperGrain
            case .linenWeave: .linenWeave
            case .halftoneSoft: .halftoneSoft
            case .terrazzoSubtle: .terrazzoSubtle
            }
            let motion: NodeMotion = switch ns.motion {
            case .none: .none
            case .spring: .spring
            case .float: .float
            case .pulse: .pulse
            }
            return NodeStyle(
                surface: surface,
                emphasis: emphasis,
                shape: shape,
                span: span,
                rowSpan: ns.rowSpan,
                pattern: pattern,
                motion: motion
            )
        }

        return FlatResolvedNode(
            irNodeId: node.irNodeId,
            renderId: node.renderId,
            kind: kind,
            childrenIndices: node.childrenIndices,
            diffStatus: node.diffStatus.map(mapDiffStatus),
            desktopColumn: node.desktopColumn.map(mapDesktopColumn),
            nodeStyle: mappedNodeStyle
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

        let crossNav: CrossIslandNavigationTarget? = outcome.crossIslandNav.map { nav in
            CrossIslandNavigationTarget(
                targetIslandId: nav.targetIslandId,
                viewId: nav.viewId,
                params: fromFfiMap(nav.params)
            )
        }

        let crossOutcomes: [CrossIslandStepOutcome] = outcome.crossIslandOutcomes.map { step in
            let status: CrossIslandStepStatus
            switch step.status {
            case let .succeeded(insertedRecordId):
                status = .succeeded(insertedRecordId: insertedRecordId)
            case .dryRunValidated:
                status = .dryRunValidated
            case let .grantRequired(cap, fieldNames, actionId, message):
                status = .grantRequired(
                    capability: cap == .writeRecord ? .writeRecord : .dispatchAction,
                    fieldNames: fieldNames,
                    actionId: actionId,
                    message: message
                )
            case let .depthLimitExceeded(depth, maxDepth, message):
                status = .depthLimitExceeded(depth: depth, maxDepth: maxDepth, message: message)
            case let .targetIslandMissing(message):
                status = .targetIslandMissing(message: message)
            case let .targetMissing(message):
                status = .targetMissing(message: message)
            case let .targetSchemaIncompatible(message):
                status = .targetSchemaIncompatible(message: message)
            case let .invalidTarget(message):
                status = .invalidTarget(message: message)
            case let .targetExecutionFailed(message):
                status = .targetExecutionFailed(message: message)
            }
            return CrossIslandStepOutcome(
                op: step.op,
                targetIslandId: step.targetIslandId,
                targetEntityOrAction: step.targetEntityOrAction,
                status: status
            )
        }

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
            hadDelete: outcome.hadDelete,
            crossIslandNav: crossNav,
            crossIslandOutcomes: crossOutcomes
        )
    }

    static func mapGrantRecord(_ row: FfiCrossIslandGrant) -> CrossIslandGrantRecord {
        CrossIslandGrantRecord(
            sourceIslandId: row.sourceIslandId,
            targetIslandId: row.targetIslandId,
            capability: row.capability == .writeRecord ? .writeRecord : .dispatchAction,
            grantedAtMs: row.grantedAtMs,
            revokedAtMs: row.revokedAtMs,
            note: row.note
        )
    }

    static func fieldTypeLabel(_ fieldType: FfiFieldType) -> String {
        switch fieldType {
        case .text: return "text"
        case .number: return "number"
        case .timestamp: return "timestamp"
        case .enum: return "enum"
        case .bool: return "bool"
        }
    }

    static func mapThemeSpec(_ ffi: FfiThemeSpec) -> HolmThemeSpec {
        let style: HolmThemeStyle
        switch ffi.style {
        case .native: style = .native
        case .editorialPaper: style = .editorialPaper
        case .swissBrutal: style = .swissBrutal
        case .cyberTelemetry: style = .cyberTelemetry
        case .bentoGlass: style = .bentoGlass
        case .einkMono: style = .einkMono
        case .washiJournal: style = .washiJournal
        case .retroArcade: style = .retroArcade
        case .filmStudio: style = .filmStudio
        case .botanicalZen: style = .botanicalZen
        case .blueprintArch: style = .blueprintArch
        case .warmClay: style = .warmClay
        }
        let surface: HolmThemeSurface
        switch ffi.surface {
        case .auto: surface = .auto
        case .clean: surface = .clean
        case .textured: surface = .textured
        case .glass: surface = .glass
        case .flat: surface = .flat
        }
        let typography: HolmThemeTypography
        switch ffi.typography {
        case .auto: typography = .auto
        case .sans: typography = .sans
        case .serif: typography = .serif
        case .mono: typography = .mono
        case .rounded: typography = .rounded
        }
        let density: HolmThemeDensity = ffi.density == .compact ? .compact : .comfortable
        let banner: HolmThemeBanner
        switch ffi.banner {
        case .none: banner = .none
        case .horizon: banner = .horizon
        case .grid: banner = .grid
        case .dots: banner = .dots
        case .wash: banner = .wash
        }
        let progressStyle: HolmThemeProgressStyle = switch ffi.progressStyle {
        case .auto: .auto
        case .barRounded: .barRounded
        case .barSharp: .barSharp
        case .segmented: .segmented
        case .ticks: .ticks
        case .inkBrush: .inkBrush
        }
        let dividerStyle: HolmThemeDividerStyle = switch ffi.dividerStyle {
        case .auto: .auto
        case .hairline: .hairline
        case .dashed: .dashed
        case .doubleRule: .doubleRule
        case .dotted: .dotted
        case .spacer: .spacer
        }
        let chartGeometry: HolmThemeChartGeometry = switch ffi.chartGeometry {
        case .auto: .auto
        case .smooth: .smooth
        case .crisp: .crisp
        case .stepped: .stepped
        case .capsule: .capsule
        case .hatched: .hatched
        }
        let elevationModel: HolmThemeElevationModel = switch ffi.elevationModel {
        case .auto: .auto
        case .flat: .flat
        case .softShadow: .softShadow
        case .hardOffset: .hardOffset
        case .frosted: .frosted
        case .recessed: .recessed
        }
        return HolmThemeSpec(
            style: style,
            accent: ffi.accent,
            surface: surface,
            typography: typography,
            density: density,
            banner: banner,
            packPalette: ffi.packPalette.map(Self.mapThemePackPalette),
            progressStyle: progressStyle,
            dividerStyle: dividerStyle,
            chartGeometry: chartGeometry,
            elevationModel: elevationModel,
            customDesign: ffi.customDesign.map(Self.mapCustomThemeDesign)
        )
    }

    static func mapThemePackModePalette(_ p: FfiThemePackModePalette) -> HolmThemePackModePalette {
        HolmThemePackModePalette(
            bgSurface: p.bgSurface,
            bgCard: p.bgCard,
            textPrimary: p.textPrimary,
            textSecondary: p.textSecondary,
            accent: p.accent,
            accentFg: p.accentFg
        )
    }

    static func mapThemePackPalette(_ p: FfiThemePackPalette) -> HolmThemePackPalette {
        HolmThemePackPalette(
            light: mapThemePackModePalette(p.light),
            dark: mapThemePackModePalette(p.dark)
        )
    }

    static func toFfiThemePackModePalette(_ p: HolmThemePackModePalette) -> FfiThemePackModePalette {
        FfiThemePackModePalette(
            bgSurface: p.bgSurface,
            bgCard: p.bgCard,
            textPrimary: p.textPrimary,
            textSecondary: p.textSecondary,
            accent: p.accent,
            accentFg: p.accentFg
        )
    }

    static func toFfiThemePackPalette(_ p: HolmThemePackPalette) -> FfiThemePackPalette {
        FfiThemePackPalette(
            light: toFfiThemePackModePalette(p.light),
            dark: toFfiThemePackModePalette(p.dark)
        )
    }

    static func mapThemeAppearance(_ appearance: FfiThemeAppearance) -> HolmThemeAppearance {
        switch appearance {
        case .system: return .system
        case .light: return .light
        case .dark: return .dark
        }
    }

    static func toFfiThemeAppearance(_ appearance: HolmThemeAppearance) -> FfiThemeAppearance {
        switch appearance {
        case .system: return .system
        case .light: return .light
        case .dark: return .dark
        }
    }

    static func mapCustomThemeDesign(_ d: FfiCustomThemeDesign) -> HolmCustomThemeDesign {
        HolmCustomThemeDesign(
            customThemeName: d.customThemeName,
            appearance: d.appearance.map(Self.mapThemeAppearance),
            canvasBg: d.canvasBg,
            cardBg: d.cardBg,
            inkPrimary: d.inkPrimary,
            inkSecondary: d.inkSecondary,
            accent: d.accent,
            accentFg: d.accentFg,
            accentSecondary: d.accentSecondary,
            borderColor: d.borderColor,
            cardRadius: d.cardRadius,
            borderWidth: d.borderWidth,
            shadowStyle: d.shadowStyle,
            surfacePattern: d.surfacePattern
        )
    }

    static func toFfiCustomThemeDesign(_ d: HolmCustomThemeDesign) -> FfiCustomThemeDesign {
        FfiCustomThemeDesign(
            customThemeName: d.customThemeName,
            appearance: d.appearance.map(Self.toFfiThemeAppearance),
            canvasBg: d.canvasBg,
            cardBg: d.cardBg,
            inkPrimary: d.inkPrimary,
            inkSecondary: d.inkSecondary,
            accent: d.accent,
            accentFg: d.accentFg,
            accentSecondary: d.accentSecondary,
            borderColor: d.borderColor,
            cardRadius: d.cardRadius,
            borderWidth: d.borderWidth,
            shadowStyle: d.shadowStyle,
            surfacePattern: d.surfacePattern
        )
    }

    static func toFfiThemeSpec(_ spec: HolmThemeSpec) -> FfiThemeSpec {
        let style: FfiThemeStyle
        switch spec.style {
        case .native: style = .native
        case .editorialPaper: style = .editorialPaper
        case .swissBrutal: style = .swissBrutal
        case .cyberTelemetry: style = .cyberTelemetry
        case .bentoGlass: style = .bentoGlass
        case .einkMono: style = .einkMono
        case .washiJournal: style = .washiJournal
        case .retroArcade: style = .retroArcade
        case .filmStudio: style = .filmStudio
        case .botanicalZen: style = .botanicalZen
        case .blueprintArch: style = .blueprintArch
        case .warmClay: style = .warmClay
        }
        let surface: FfiThemeSurface
        switch spec.surface {
        case .auto: surface = .auto
        case .clean: surface = .clean
        case .textured: surface = .textured
        case .glass: surface = .glass
        case .flat: surface = .flat
        }
        let typography: FfiThemeTypography
        switch spec.typography {
        case .auto: typography = .auto
        case .sans: typography = .sans
        case .serif: typography = .serif
        case .mono: typography = .mono
        case .rounded: typography = .rounded
        }
        let density: FfiThemeDensity = spec.density == .compact ? .compact : .comfortable
        let banner: FfiThemeBanner
        switch spec.banner {
        case .none: banner = .none
        case .horizon: banner = .horizon
        case .grid: banner = .grid
        case .dots: banner = .dots
        case .wash: banner = .wash
        }
        let progressStyle: FfiThemeProgressStyle = switch spec.progressStyle {
        case .auto: .auto
        case .barRounded: .barRounded
        case .barSharp: .barSharp
        case .segmented: .segmented
        case .ticks: .ticks
        case .inkBrush: .inkBrush
        }
        let dividerStyle: FfiThemeDividerStyle = switch spec.dividerStyle {
        case .auto: .auto
        case .hairline: .hairline
        case .dashed: .dashed
        case .doubleRule: .doubleRule
        case .dotted: .dotted
        case .spacer: .spacer
        }
        let chartGeometry: FfiThemeChartGeometry = switch spec.chartGeometry {
        case .auto: .auto
        case .smooth: .smooth
        case .crisp: .crisp
        case .stepped: .stepped
        case .capsule: .capsule
        case .hatched: .hatched
        }
        let elevationModel: FfiThemeElevationModel = switch spec.elevationModel {
        case .auto: .auto
        case .flat: .flat
        case .softShadow: .softShadow
        case .hardOffset: .hardOffset
        case .frosted: .frosted
        case .recessed: .recessed
        }
        return FfiThemeSpec(
            style: style,
            accent: spec.accent,
            surface: surface,
            typography: typography,
            density: density,
            banner: banner,
            progressStyle: progressStyle,
            dividerStyle: dividerStyle,
            chartGeometry: chartGeometry,
            elevationModel: elevationModel,
            packPalette: spec.packPalette.map(Self.toFfiThemePackPalette),
            customDesign: spec.customDesign.map(Self.toFfiCustomThemeDesign)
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
        case .theme: "主题"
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
