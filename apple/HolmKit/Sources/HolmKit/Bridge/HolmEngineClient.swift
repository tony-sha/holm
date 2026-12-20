import Foundation

/// Errors raised by `HolmEngineClient` implementations or `HolmEngineService`.
public enum HolmEngineError: Error, LocalizedError, Sendable, Equatable {
    case islandNotFound(String)
    case viewNotFound(String)
    case actionNotFound(String)
    case revisionNotFound(String)
    case shapeSessionNotFound(String)
    case invalidInput(String)
    case coreFailure(String)

    public var errorDescription: String? {
        switch self {
        case let .islandNotFound(id):
            return "未找到小岛：\(id)"
        case let .viewNotFound(id):
            return "未找到视图：\(id)"
        case let .actionNotFound(id):
            return "未找到动作：\(id)"
        case let .revisionNotFound(id):
            return "未找到历史版本：\(id)"
        case let .shapeSessionNotFound(id):
            return "Shaper 会话已过期或不存在：\(id)"
        case let .invalidInput(detail):
            return "输入参数无效：\(detail)"
        case let .coreFailure(detail):
            return "内核执行失败：\(detail)"
        }
    }
}

/// FFI-aligned engine abstraction allowing seamless swap between `PreviewMockEngineClient`
/// and the UniFFI `HolmCore.xcframework` adapter during integration.
public protocol HolmEngineClient: Sendable {
    func listIslands() async throws -> [IslandSummary]

    func loadIslandSnapshot(
        islandId: String,
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena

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
    ) async throws -> ActionOutcome

    func getActionConfirm(islandId: String, actionId: String) async throws -> ConfirmSpec?

    func loadMenuBarSnapshot(
        islandId: String,
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> MenuBarSnapshot

    func beginShape(
        islandId: String?,
        targetIrNodeId: String?,
        userInstruction: String
    ) async throws -> ShapeStep

    func beginShape(
        islandId: String?,
        targetIrNodeId: String?,
        userInstruction: String,
        injectMemories: Bool
    ) async throws -> ShapeStep

    func listShaperMemories(includeDisabled: Bool) async throws -> [ShaperMemoryItem]

    func upsertShaperMemory(
        memoryId: String?,
        category: ShaperMemoryCategory,
        keySlug: String,
        content: String,
        enabled: Bool,
        nowMs: Int64
    ) async throws -> ShaperMemoryItem

    func deleteShaperMemory(memoryId: String, nowMs: Int64) async throws

    func getIslandSuggestionContext(islandId: String) async throws -> IslandSuggestionContext?

    func exportIslandHtml(
        islandId: String,
        mode: HtmlExportMode,
        locale: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> HtmlExportResult

    func exportIslandPackageJson(islandId: String) async throws -> String

    func previewImportIslandFile(
        fileContent: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> IslandImportPreview

    func commitImportIslandFile(
        fileContent: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> IslandSummary

    func parseBatchRecords(
        islandId: String,
        entity: String,
        rawInput: String,
        format: BatchInputFormat,
        columnOverrides: [String: String],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BatchParseResult

    func parseBatchRecordsBytes(
        islandId: String,
        entity: String,
        rawBytes: Data,
        format: BatchInputFormat,
        columnOverrides: [String: String],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BatchParseResult

    func buildBatchExtractPrompt(islandId: String, entity: String, rawText: String) async throws -> String

    func parseBatchExtractResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BatchParseResult

    func buildSmartColumnMappingPrompt(
        islandId: String,
        entity: String,
        rawInput: String,
        format: BatchInputFormat
    ) async throws -> String

    func parseSmartColumnMappingResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String
    ) async throws -> [String: String]

    func buildRepairRowsPrompt(
        islandId: String,
        entity: String,
        errorRowsJson: String
    ) async throws -> String

    func parseRepairRowsResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> [BatchImportRowPreview]

    func commitBatchRecords(
        islandId: String,
        entity: String,
        approvedRowsJson: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> UInt64

    func refineShape(
        sessionId: String,
        followUpInstruction: String,
        targetIrNodeId: String?
    ) async throws -> ShapeStep

    func stepShape(
        sessionId: String,
        rawLlmOutput: String
    ) async throws -> ShapeStep

    func commitShape(sessionId: String) async throws -> RevisionInfo

    func discardShape(sessionId: String) async throws

    func cancelRefine(sessionId: String) async throws

    func listRevisions(islandId: String) async throws -> [RevisionInfo]

    func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo

    func exportIslandJson(islandId: String) async throws -> String

    func deleteIsland(islandId: String, nowMs: Int64) async throws

    func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws

    func restoreBuiltInSeeds() async throws -> [String]
}

public extension HolmEngineClient {
    func getActionConfirm(islandId: String, actionId: String) async throws -> ConfirmSpec? {
        nil
    }

    func loadMenuBarSnapshot(
        islandId: String,
        viewState: [String: HolmValue],
        snapshotSeq: UInt64,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> MenuBarSnapshot {
        let islands = try await listIslands()
        let summary = islands.first { $0.islandId == islandId }
        let arena = try await loadIslandSnapshot(
            islandId: islandId,
            viewId: "home",
            params: [:],
            viewState: viewState,
            snapshotSeq: snapshotSeq,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
        let firstMetric = arena.nodes.compactMap { node -> String? in
            if case let .metricCard(props) = node.kind {
                return props.value
            }
            return nil
        }.first
        let rawPill = firstMetric ?? summary?.name ?? islandId
        let compactPill = rawPill.replacingOccurrences(of: " ", with: "")
        let truncatedPill = compactPill.count > 18 ? String(compactPill.prefix(18)) : compactPill
        return MenuBarSnapshot(
            islandId: islandId,
            islandName: summary?.name ?? islandId,
            accent: summary?.accent ?? "accent",
            sfSymbol: IconRegistry.symbolName(for: summary?.icon),
            pillIcon: nil,
            pillText: truncatedPill,
            arena: arena
        )
    }

    func refineShape(
        sessionId: String,
        followUpInstruction: String,
        targetIrNodeId: String?
    ) async throws -> ShapeStep {
        throw HolmEngineError.coreFailure("当前引擎暂不支持多轮追问")
    }

    func cancelRefine(sessionId: String) async throws {
        // Default no-op preserves existing pending preview when a client lacks refine support.
    }

    func beginShape(
        islandId: String?,
        targetIrNodeId: String?,
        userInstruction: String,
        injectMemories: Bool
    ) async throws -> ShapeStep {
        try await beginShape(
            islandId: islandId,
            targetIrNodeId: targetIrNodeId,
            userInstruction: userInstruction
        )
    }

    // MARK: - v0.2.0 Shaper Memory & Context

    func listShaperMemories(includeDisabled: Bool) async throws -> [ShaperMemoryItem] { [] }

    func upsertShaperMemory(
        memoryId: String?,
        category: ShaperMemoryCategory,
        keySlug: String,
        content: String,
        enabled: Bool,
        nowMs: Int64
    ) async throws -> ShaperMemoryItem {
        throw HolmEngineError.coreFailure("当前引擎暂不支持偏好记忆写入")
    }

    func deleteShaperMemory(memoryId: String, nowMs: Int64) async throws {
        throw HolmEngineError.coreFailure("当前引擎暂不支持偏好记忆删除")
    }

    func getIslandSuggestionContext(islandId: String) async throws -> IslandSuggestionContext? {
        nil
    }

    // MARK: - v0.2.0 Offline HTML & Package Import/Export

    func exportIslandHtml(
        islandId: String,
        mode: HtmlExportMode,
        locale: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> HtmlExportResult {
        throw HolmEngineError.coreFailure("当前引擎暂不支持离线 HTML 导出")
    }

    func exportIslandPackageJson(islandId: String) async throws -> String {
        throw HolmEngineError.coreFailure("当前引擎暂不支持 .holm.json 模板包导出")
    }

    func previewImportIslandFile(
        fileContent: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> IslandImportPreview {
        throw HolmEngineError.coreFailure("当前引擎暂不支持导入小岛文件")
    }

    func commitImportIslandFile(
        fileContent: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> IslandSummary {
        throw HolmEngineError.coreFailure("当前引擎暂不支持导入小岛文件")
    }

    // MARK: - v0.2.0 Batch Record Import

    func parseBatchRecords(
        islandId: String,
        entity: String,
        rawInput: String,
        format: BatchInputFormat,
        columnOverrides: [String: String],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BatchParseResult {
        throw HolmEngineError.coreFailure("当前引擎暂不支持批量导入解析")
    }

    func parseBatchRecordsBytes(
        islandId: String,
        entity: String,
        rawBytes: Data,
        format: BatchInputFormat,
        columnOverrides: [String: String],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BatchParseResult {
        guard let text = String(data: rawBytes, encoding: .utf8) else {
            throw HolmEngineError.invalidInput("检测到非 UTF-8 编码文件，请在表格软件中另存为 CSV UTF-8 后重试")
        }
        return try await parseBatchRecords(
            islandId: islandId,
            entity: entity,
            rawInput: text,
            format: format,
            columnOverrides: columnOverrides,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    func buildBatchExtractPrompt(islandId: String, entity: String, rawText: String) async throws -> String {
        throw HolmEngineError.coreFailure("当前引擎暂不支持 AI 拆解导入")
    }

    func parseBatchExtractResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BatchParseResult {
        throw HolmEngineError.coreFailure("当前引擎暂不支持 AI 拆解导入")
    }

    func buildSmartColumnMappingPrompt(
        islandId: String,
        entity: String,
        rawInput: String,
        format: BatchInputFormat
    ) async throws -> String {
        throw HolmEngineError.coreFailure("当前引擎暂不支持智能列映射")
    }

    func parseSmartColumnMappingResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String
    ) async throws -> [String: String] {
        throw HolmEngineError.coreFailure("当前引擎暂不支持智能列映射")
    }

    func buildRepairRowsPrompt(islandId: String, entity: String, errorRowsJson: String) async throws -> String {
        throw HolmEngineError.coreFailure("当前引擎暂不支持 AI 修复异常行")
    }

    func parseRepairRowsResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> [BatchImportRowPreview] {
        throw HolmEngineError.coreFailure("当前引擎暂不支持 AI 修复异常行")
    }

    func commitBatchRecords(
        islandId: String,
        entity: String,
        approvedRowsJson: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> UInt64 {
        throw HolmEngineError.coreFailure("当前引擎暂不支持批量导入写入")
    }
}

/// Actor wrapper around `HolmEngineClient` guaranteeing serialized request sequence allocation
/// prior to `await` so late responses never overtake newer requests across the bridge boundary.
public actor HolmEngineService {
    private let client: any HolmEngineClient
    private var nextRequestSeq: UInt64 = 1

    public init(client: any HolmEngineClient) {
        self.client = client
    }

    public func listIslands() async throws -> [IslandSummary] {
        try await client.listIslands()
    }

    public func loadIslandSnapshot(
        islandId: String,
        viewId: String,
        params: [String: HolmValue] = [:],
        viewState: [String: HolmValue] = [:],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> ResolvedArena {
        let requestSeq = allocateRequestSeq()
        return try await client.loadIslandSnapshot(
            islandId: islandId,
            viewId: viewId,
            params: params,
            viewState: viewState,
            snapshotSeq: requestSeq,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func executeAction(
        islandId: String,
        actionId: String,
        args: [String: HolmValue] = [:],
        formDraft: [String: HolmValue] = [:],
        viewId: String,
        params: [String: HolmValue] = [:],
        viewState: [String: HolmValue] = [:],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> ActionOutcome {
        let requestSeq = allocateRequestSeq()
        return try await client.executeAction(
            islandId: islandId,
            actionId: actionId,
            args: args,
            formDraft: formDraft,
            viewId: viewId,
            params: params,
            viewState: viewState,
            snapshotSeq: requestSeq,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func getActionConfirm(islandId: String, actionId: String) async throws -> ConfirmSpec? {
        try await client.getActionConfirm(islandId: islandId, actionId: actionId)
    }

    public func loadMenuBarSnapshot(
        islandId: String,
        viewState: [String: HolmValue] = [:],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> MenuBarSnapshot {
        let requestSeq = allocateRequestSeq()
        return try await client.loadMenuBarSnapshot(
            islandId: islandId,
            viewState: viewState,
            snapshotSeq: requestSeq,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func beginShape(
        islandId: String?,
        targetIrNodeId: String?,
        userInstruction: String,
        injectMemories: Bool = true
    ) async throws -> ShapeStep {
        try await client.beginShape(
            islandId: islandId,
            targetIrNodeId: targetIrNodeId,
            userInstruction: userInstruction,
            injectMemories: injectMemories
        )
    }

    public func listShaperMemories(includeDisabled: Bool = true) async throws -> [ShaperMemoryItem] {
        try await client.listShaperMemories(includeDisabled: includeDisabled)
    }

    public func upsertShaperMemory(
        memoryId: String? = nil,
        category: ShaperMemoryCategory,
        keySlug: String,
        content: String,
        enabled: Bool = true,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws -> ShaperMemoryItem {
        try await client.upsertShaperMemory(
            memoryId: memoryId,
            category: category,
            keySlug: keySlug,
            content: content,
            enabled: enabled,
            nowMs: nowMs
        )
    }

    public func deleteShaperMemory(
        memoryId: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws {
        try await client.deleteShaperMemory(memoryId: memoryId, nowMs: nowMs)
    }

    public func getIslandSuggestionContext(islandId: String) async throws -> IslandSuggestionContext? {
        try await client.getIslandSuggestionContext(islandId: islandId)
    }

    public func exportIslandHtml(
        islandId: String,
        mode: HtmlExportMode,
        locale: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> HtmlExportResult {
        try await client.exportIslandHtml(
            islandId: islandId,
            mode: mode,
            locale: locale,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func exportIslandPackageJson(islandId: String) async throws -> String {
        try await client.exportIslandPackageJson(islandId: islandId)
    }

    public func previewImportIslandFile(
        fileContent: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> IslandImportPreview {
        try await client.previewImportIslandFile(
            fileContent: fileContent,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func commitImportIslandFile(
        fileContent: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> IslandSummary {
        try await client.commitImportIslandFile(
            fileContent: fileContent,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func parseBatchRecords(
        islandId: String,
        entity: String,
        rawInput: String,
        format: BatchInputFormat = .auto,
        columnOverrides: [String: String] = [:],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> BatchParseResult {
        try await client.parseBatchRecords(
            islandId: islandId,
            entity: entity,
            rawInput: rawInput,
            format: format,
            columnOverrides: columnOverrides,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func parseBatchRecordsBytes(
        islandId: String,
        entity: String,
        rawBytes: Data,
        format: BatchInputFormat = .auto,
        columnOverrides: [String: String] = [:],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> BatchParseResult {
        try await client.parseBatchRecordsBytes(
            islandId: islandId,
            entity: entity,
            rawBytes: rawBytes,
            format: format,
            columnOverrides: columnOverrides,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func buildBatchExtractPrompt(islandId: String, entity: String, rawText: String) async throws -> String {
        try await client.buildBatchExtractPrompt(islandId: islandId, entity: entity, rawText: rawText)
    }

    public func parseBatchExtractResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> BatchParseResult {
        try await client.parseBatchExtractResponse(
            islandId: islandId,
            entity: entity,
            llmRawResponse: llmRawResponse,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func buildSmartColumnMappingPrompt(
        islandId: String,
        entity: String,
        rawInput: String,
        format: BatchInputFormat = .auto
    ) async throws -> String {
        try await client.buildSmartColumnMappingPrompt(
            islandId: islandId,
            entity: entity,
            rawInput: rawInput,
            format: format
        )
    }

    public func parseSmartColumnMappingResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String
    ) async throws -> [String: String] {
        try await client.parseSmartColumnMappingResponse(
            islandId: islandId,
            entity: entity,
            llmRawResponse: llmRawResponse
        )
    }

    public func buildRepairRowsPrompt(
        islandId: String,
        entity: String,
        errorRowsJson: String
    ) async throws -> String {
        try await client.buildRepairRowsPrompt(
            islandId: islandId,
            entity: entity,
            errorRowsJson: errorRowsJson
        )
    }

    public func parseRepairRowsResponse(
        islandId: String,
        entity: String,
        llmRawResponse: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> [BatchImportRowPreview] {
        try await client.parseRepairRowsResponse(
            islandId: islandId,
            entity: entity,
            llmRawResponse: llmRawResponse,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func commitBatchRecords(
        islandId: String,
        entity: String,
        approvedRowsJson: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> UInt64 {
        try await client.commitBatchRecords(
            islandId: islandId,
            entity: entity,
            approvedRowsJson: approvedRowsJson,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func refineShape(
        sessionId: String,
        followUpInstruction: String,
        targetIrNodeId: String?
    ) async throws -> ShapeStep {
        try await client.refineShape(
            sessionId: sessionId,
            followUpInstruction: followUpInstruction,
            targetIrNodeId: targetIrNodeId
        )
    }

    public func stepShape(
        sessionId: String,
        rawLlmOutput: String
    ) async throws -> ShapeStep {
        try await client.stepShape(sessionId: sessionId, rawLlmOutput: rawLlmOutput)
    }

    public func commitShape(sessionId: String) async throws -> RevisionInfo {
        try await client.commitShape(sessionId: sessionId)
    }

    public func discardShape(sessionId: String) async throws {
        try await client.discardShape(sessionId: sessionId)
    }

    public func cancelRefine(sessionId: String) async throws {
        try await client.cancelRefine(sessionId: sessionId)
    }

    public func listRevisions(islandId: String) async throws -> [RevisionInfo] {
        try await client.listRevisions(islandId: islandId)
    }

    public func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo {
        try await client.rollbackToRevision(islandId: islandId, revId: revId)
    }

    public func exportIslandJson(islandId: String) async throws -> String {
        try await client.exportIslandJson(islandId: islandId)
    }

    public func deleteIsland(
        islandId: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws {
        try await client.deleteIsland(islandId: islandId, nowMs: nowMs)
    }

    public func deleteRecord(
        islandId: String,
        entityId: String,
        recordId: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws {
        try await client.deleteRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs)
    }

    @discardableResult
    public func restoreBuiltInSeeds() async throws -> [String] {
        try await client.restoreBuiltInSeeds()
    }

    private func allocateRequestSeq() -> UInt64 {
        let seq = nextRequestSeq
        nextRequestSeq += 1
        return seq
    }
}
