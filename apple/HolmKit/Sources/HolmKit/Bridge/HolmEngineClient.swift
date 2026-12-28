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
/// Committed revision metadata returned when confirming an agent sandbox preview (P1-5).
public struct AgentSandboxCommitResult: Sendable, Equatable {
    public let islandId: String
    public let revId: String
    public let schemaRev: Int64
    public let summary: String
    public let isCreate: Bool

    public init(
        islandId: String,
        revId: String,
        schemaRev: Int64,
        summary: String,
        isCreate: Bool
    ) {
        self.islandId = islandId
        self.revId = revId
        self.schemaRev = schemaRev
        self.summary = summary
        self.isCreate = isCreate
    }
}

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

    func reorderIslands(orderedIslandIds: [String]) async throws

    /// Atomically reorders every non-deleted record of `entity` by writing `1..=N` to `sortField`.
    func reorderRecords(
        islandId: String,
        entity: String,
        sortField: String,
        orderedRecordIds: [String],
        nowMs: Int64
    ) async throws -> ActionOutcome

    func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws

    func restoreBuiltInSeeds() async throws -> [String]

    /// One-time lossless migration that installs missing built-in starter islands (9 total)
    /// while skipping existing islands and previously deleted tombstones, then records local-only
    /// `v1_starter_islands_seeded` (zero oplog writes for the marker).
    func seedMissingStarterIslandsOnce() async throws -> [String]

    /// Evaluates due one-shot / scheduled routines locally and returns newly generated runs.
    func evaluateDueRoutines(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        locale: String
    ) async throws -> [AgentRoutineRunModel]

    // MARK: - v0.3.0 Archipelago (WS-B) — declared in protocol body for dynamic dispatch

    func listCrossIslandGrants(sourceIslandId: String?) async throws -> [CrossIslandGrantRecord]

    func setCrossIslandGrant(
        sourceIslandId: String,
        targetIslandId: String,
        capability: CrossIslandCapability,
        enabled: Bool,
        note: String?
    ) async throws

    func listIslandSchemaSummary(islandId: String) async throws -> IslandSchemaBrief

    // MARK: - v0.3.0 Reminders (WS-C) — declared in protocol body for dynamic dispatch

    func computeReminderSchedule(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        horizonDays: UInt32
    ) async throws -> [ScheduledReminder]

    func evaluateThresholdReminders(
        islandId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> [TriggeredReminder]

    func getReminderPrefs(scopeId: String) async throws -> IslandReminderPrefs

    func setReminderPrefs(
        scopeId: String,
        enabled: Bool,
        quietStartMin: Int32?,
        quietEndMin: Int32?,
        nowMs: Int64
    ) async throws

    func listIslandReminders(islandId: String) async throws -> [ReminderSpecSummary]

    func listReminderFireLog(islandId: String, limit: UInt32) async throws -> [ReminderFireLogRecord]

    func recordReminderFired(
        dedupKey: String,
        islandId: String,
        reminderId: String,
        firedAtMs: Int64,
        windowBucket: String
    ) async throws -> Bool

    // MARK: - v0.3.0 Blueprints (WS-E) — declared in protocol body for dynamic dispatch

    func listGalleryTemplates() async throws -> [GalleryTemplateInfo]

    func encodeIslandBlueprint(
        islandId: String,
        gallerySlug: String?,
        stripCrossIslandWrites: Bool
    ) async throws -> EncodedBlueprintBundle

    func previewImportBlueprint(
        payload: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BlueprintImportPreviewResult

    func commitImportBlueprint(
        payload: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> IslandSummary

    // MARK: - v0.3.0 Theme Engine (WS-D) — declared in protocol body for dynamic dispatch

    func getIslandTheme(islandId: String) async throws -> HolmThemeSpec

    func setIslandTheme(
        islandId: String,
        theme: HolmThemeSpec,
        nowMs: Int64
    ) async throws -> RevisionInfo

    // MARK: - v0.4.0 Quick Capture (WS-E) — declared in protocol body for dynamic dispatch

    func parseQuickCapture(
        islandId: String,
        entity: String,
        inputText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureDraft

    func validateQuickCaptureDraft(
        islandId: String,
        entity: String,
        draftFields: [String: HolmValue],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureValidationResult

    func extractOfflineMemoryCandidates(
        islandId: String,
        limit: UInt32,
        tzOffsetSecs: Int32
    ) async throws -> [OfflineMemoryCandidate]

    func extractAllOfflineMemoryCandidates(
        limit: UInt32,
        tzOffsetSecs: Int32
    ) async throws -> [OfflineMemoryCandidate]

    func extractMemoryCandidatesFromPrompt(
        prompt: String
    ) async -> [OfflineMemoryCandidate]

    func autoMemoryKeySlug(
        category: OfflineMemoryCategory,
        content: String
    ) async -> String

    // MARK: - v0.4.0 Local Media Attachments (WS-D) — declared in protocol body for dynamic dispatch

    func saveMediaAttachment(
        attachmentsRoot: String,
        mainBytes: Data,
        thumbBytes: Data,
        width: UInt32,
        height: UInt32,
        nowMs: Int64
    ) async throws -> MediaAttachmentMeta

    func readMediaAttachment(
        attachmentsRoot: String,
        attachmentId: String,
        thumb: Bool
    ) async throws -> MediaReadResult?

    func getMediaAttachmentPath(
        attachmentsRoot: String,
        attachmentId: String,
        thumb: Bool
    ) async throws -> String?

    func bindMediaAttachment(
        islandId: String,
        entity: String,
        recordId: String,
        fieldName: String,
        attachmentId: String,
        nowMs: Int64
    ) async throws

    func gcExpiredAttachments(
        attachmentsRoot: String,
        nowMs: Int64,
        graceMs: Int64
    ) async throws -> AttachmentGcSummary

    func getMediaUsage(islandId: String?) async throws -> MediaUsageSummary

    // MARK: - v0.5.0 Phase-0 Frozen Contracts (WS-A..WS-F) — declared in protocol body for dynamic dispatch

    func restoreDeletedRecord(
        islandId: String,
        entityId: String,
        recordId: String,
        nowMs: Int64
    ) async throws

    func classifyTalkIntent(
        islandId: String,
        rawInput: String,
        lockedMode: TalkMode?
    ) async throws -> TalkIntentResult

    func answerLocalDataQuestion(
        islandId: String,
        rawQuestion: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> LocalQaAnswer

    func getMcpIslandPermission(islandId: String) async throws -> McpIslandPermissionRecord

    func listMcpIslandPermissions() async throws -> [McpIslandPermissionRecord]

    func setMcpIslandPermission(
        islandId: String,
        canRead: Bool,
        canWriteData: Bool,
        canShapeIsland: Bool,
        updatedAt: Int64,
        note: String?
    ) async throws -> McpIslandPermissionRecord

    func listMcpAuditLogs(
        islandId: String?,
        limit: UInt32
    ) async throws -> [McpAuditLogRecord]

    func validateThemePackJson(rawJson: String) async throws -> ThemePackValidationResult

    func importThemePack(rawJson: String, nowMs: Int64) async throws -> StoredThemePackRecord

    func listThemePacks() async throws -> [StoredThemePackRecord]

    func deleteThemePack(packId: String) async throws -> Bool

    func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord]

    func extractDominantColor(
        rgba32x32: Data,
        defaultAccentHex: String,
        einkMode: Bool
    ) async throws -> ExtractedPaletteRecord

    // MARK: - v0.5.0 Stage-2 Integrated Engine Methods (WS-B/C/D)

    func exportIslandToMarkdownFolder(
        islandId: String,
        entity: String,
        folderPath: String,
        nowMs: Int64
    ) async throws -> HolmMarkdownSyncReport

    func syncIslandWithMarkdownFolder(
        islandId: String,
        entity: String,
        folderPath: String,
        policy: HolmMarkdownConflictPolicy,
        nowMs: Int64
    ) async throws -> HolmMarkdownSyncReport

    func previewDataToIsland(
        rawBytes: Data,
        format: HolmDropDataFormat,
        titleHint: String?,
        themeOverride: String?,
        primitiveOverride: String?,
        islandNameOverride: String?,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> HolmDataToIslandDetailedPreview

    func previewMarkdownFolderToIsland(
        folderPath: String,
        themeOverride: String?,
        primitiveOverride: String?,
        islandNameOverride: String?,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> HolmDataToIslandDetailedPreview

    func createIslandFromData(
        rawBytes: Data,
        format: HolmDropDataFormat,
        titleHint: String?,
        themeOverride: String?,
        primitiveOverride: String?,
        islandNameOverride: String?,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> HolmDataToIslandCommitResult

    func createIslandFromMarkdownFolder(
        folderPath: String,
        themeOverride: String?,
        primitiveOverride: String?,
        islandNameOverride: String?,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> HolmDataToIslandCommitResult

    func applyLayoutTweak(
        islandId: String,
        viewId: String,
        action: DirectLayoutTweakAction,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> DirectLayoutTweakOutcome

    func forkIslandFromRevision(
        sourceIslandId: String,
        targetRevId: String,
        newIslandName: String?,
        copyRecords: Bool,
        nowMs: Int64
    ) async throws -> ForkIslandResultModel

    func exportThemePackJson(packId: String) async throws -> String

    func applyThemePackToIsland(
        islandId: String,
        packId: String,
        nowMs: Int64
    ) async throws -> RevisionInfo

    func clearIslandThemePack(
        islandId: String,
        nowMs: Int64
    ) async throws -> RevisionInfo

    // MARK: - v1.0.0 Agent Entry Context & Sandbox Preview (default implementations in extension; 7 test stubs untouched)

    func buildSessionEntryContext(request: SessionEntryRequestModel) async throws -> SessionEntryContextPayload

    func renderAgentSandboxPreview(
        previewId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena

    // MARK: - v0.5.0 Agent Loop Phase-0 Contracts (default implementations in extension; 6 test stubs untouched)

    func dispatchAgentTool(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String
    ) async throws -> AgentToolOutputModel

    func undoAgentAction(undoToken: String, nowMs: Int64) async throws -> Bool

    func confirmAgentBatchMutation(previewId: String, nowMs: Int64) async throws -> String

    func confirmAgentSandboxPreview(previewId: String, nowMs: Int64) async throws -> AgentSandboxCommitResult

    func discardAgentSandboxPreview(previewId: String) async throws -> Bool

    func confirmAgentExportHtml(
        previewId: String,
        targetPath: String,
        allowedRoots: [String],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> String

    func confirmAgentSyncMarkdown(
        previewId: String,
        targetFolder: String,
        allowedRoots: [String],
        nowMs: Int64
    ) async throws -> String

    func createAgentSession(
        islandId: String?,
        title: String,
        nowMs: Int64
    ) async throws -> AgentSessionModel

    func getActiveAgentSession(islandId: String?) async throws -> AgentSessionModel?

    func listAgentSessions(islandId: String?, limit: UInt32) async throws -> [AgentSessionModel]

    func deleteAgentSession(sessionId: String) async throws -> Bool

    func appendAgentMessage(
        sessionId: String,
        role: String,
        contentText: String,
        toolCallsJson: String?,
        toolCallId: String?,
        toolName: String?,
        uiMetaJson: String?,
        nowMs: Int64
    ) async throws -> AgentMessageModel

    func listAgentMessages(sessionId: String) async throws -> [AgentMessageModel]

    func listAgentTodos(
        statusFilter: String?,
        islandId: String?,
        limit: UInt32
    ) async throws -> [AgentTodoModel]

    func createAgentTodo(
        title: String,
        note: String?,
        islandId: String?,
        dueAtMs: Int64?,
        nowMs: Int64
    ) async throws -> AgentTodoModel

    func updateAgentTodoStatus(
        todoId: String,
        status: String,
        nowMs: Int64
    ) async throws -> Bool

    func buildSmartFormPromptContext(
        islandId: String,
        entity: String,
        mode: SmartFormModeModel,
        userInput: String,
        currentValuesJson: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> String

    func validateAndMergeSmartFormFill(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawModelJson: String
    ) async throws -> SmartFormFillResultModel

    func extractSmartFormOffline(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> SmartFormFillResultModel

    // MARK: - v0.6.0 Routines, Today Space & Pin Mini-Widget (explicit requirements for dynamic dispatch over `any HolmEngineClient`)

    func listAgentRoutines(islandId: String?, enabledOnly: Bool) async throws -> [AgentRoutineModel]

    func upsertAgentRoutine(_ input: UpsertAgentRoutineInput) async throws -> AgentRoutineModel

    func setAgentRoutineEnabled(routineId: String, enabled: Bool) async throws -> Bool

    func deleteAgentRoutine(routineId: String) async throws -> Bool

    func listAgentRoutineRuns(status: String?, limit: UInt32) async throws -> [AgentRoutineRunModel]

    func updateAgentRoutineRunStatus(runId: String, status: String) async throws -> Bool

    func listTodaySpacePins() async throws -> [TodaySpacePinModel]

    func upsertTodaySpacePin(
        islandId: String,
        sortOrder: Int64,
        tileSpan: String,
        showLiveVector: Bool
    ) async throws -> TodaySpacePinModel

    func removeTodaySpacePin(islandId: String) async throws -> Bool

    func dispatchReadonlyRoutineToolCall(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String
    ) async throws -> AgentToolOutputModel

    func preparePinMiniWidget(
        islandId: String,
        payloadJson: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> AgentToolOutputModel

    // MARK: - v1.1.0 Bidirectional MCP Decision Panel & Content Watermark (explicit requirements for dynamic dispatch over `any HolmEngineClient`)

    func listPendingMcpPanelRequests(nowMs: Int64) async throws -> [McpPanelRequestRecord]

    func resolveMcpPanelRequest(
        requestId: String,
        status: String,
        responseJson: String?,
        nowMs: Int64
    ) async throws -> Bool

    func dismissAllExpiredMcpPanelRequests(nowMs: Int64) async throws -> UInt32

    func getContentChangeWatermark() async throws -> String

    func listRecentMcpPanelRequests(limit: Int) async throws -> [McpPanelHistoryItem]
}

// MARK: - v0.5.0 Agent Loop Phase-0 Mirror Models

public enum AgentToolProfileModel: String, Sendable, Equatable, Codable {
    case full
    case core
}

public enum AgentToolSideEffectModel: String, Sendable, Equatable, Codable {
    case read
    case writeUndoable
    case sandboxPreview
    case batchConfirm
}

public struct AgentToolContextModel: Sendable, Equatable, Codable {
    public let activeIslandId: String?
    public let focusedNodeId: String?
    public let focusedRecordId: String?
    public let attachedImageRef: String?
    public let allowedExportRoots: [String]
    public let sessionId: String?
    public let nowMs: Int64
    public let tzOffsetSecs: Int32
    public let locale: String
    public let runMutationCount: UInt32
    public let platformUsesFilePicker: Bool

    public init(
        activeIslandId: String? = nil,
        focusedNodeId: String? = nil,
        focusedRecordId: String? = nil,
        attachedImageRef: String? = nil,
        allowedExportRoots: [String] = [],
        sessionId: String? = nil,
        nowMs: Int64,
        tzOffsetSecs: Int32,
        locale: String = "zh-Hans",
        runMutationCount: UInt32 = 0,
        platformUsesFilePicker: Bool = false
    ) {
        self.activeIslandId = activeIslandId
        self.focusedNodeId = focusedNodeId
        self.focusedRecordId = focusedRecordId
        self.attachedImageRef = attachedImageRef
        self.allowedExportRoots = allowedExportRoots
        self.sessionId = sessionId
        self.nowMs = nowMs
        self.tzOffsetSecs = tzOffsetSecs
        self.locale = locale
        self.runMutationCount = runMutationCount
        self.platformUsesFilePicker = platformUsesFilePicker
    }
}

public struct AgentToolOutputModel: Sendable, Equatable, Codable {
    public let ok: Bool
    public let toolName: String
    public let sideEffect: AgentToolSideEffectModel
    public let payloadJson: String
    public let undoToken: String?
    public let previewId: String?
    public let errorCode: String?

    public init(
        ok: Bool,
        toolName: String,
        sideEffect: AgentToolSideEffectModel,
        payloadJson: String,
        undoToken: String? = nil,
        previewId: String? = nil,
        errorCode: String? = nil
    ) {
        self.ok = ok
        self.toolName = toolName
        self.sideEffect = sideEffect
        self.payloadJson = payloadJson
        self.undoToken = undoToken
        self.previewId = previewId
        self.errorCode = errorCode
    }
}

public struct AgentSessionModel: Sendable, Equatable, Identifiable, Codable {
    public let sessionId: String
    public let islandId: String?
    public let title: String
    public let compactSummary: String?
    public let isActive: Bool
    public let createdAt: Int64
    public let updatedAt: Int64

    public var id: String { sessionId }

    public init(
        sessionId: String,
        islandId: String?,
        title: String,
        compactSummary: String?,
        isActive: Bool,
        createdAt: Int64,
        updatedAt: Int64
    ) {
        self.sessionId = sessionId
        self.islandId = islandId
        self.title = title
        self.compactSummary = compactSummary
        self.isActive = isActive
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }
}

public struct AgentMessageModel: Sendable, Equatable, Identifiable, Codable {
    public let messageId: String
    public let sessionId: String
    public let seq: Int64
    public let role: String
    public let contentText: String
    public let toolCallsJson: String?
    public let toolCallId: String?
    public let toolName: String?
    public let uiMetaJson: String?
    public let isCompacted: Bool
    public let createdAt: Int64

    public var id: String { messageId }

    public init(
        messageId: String,
        sessionId: String,
        seq: Int64,
        role: String,
        contentText: String,
        toolCallsJson: String?,
        toolCallId: String?,
        toolName: String?,
        uiMetaJson: String?,
        isCompacted: Bool,
        createdAt: Int64
    ) {
        self.messageId = messageId
        self.sessionId = sessionId
        self.seq = seq
        self.role = role
        self.contentText = contentText
        self.toolCallsJson = toolCallsJson
        self.toolCallId = toolCallId
        self.toolName = toolName
        self.uiMetaJson = uiMetaJson
        self.isCompacted = isCompacted
        self.createdAt = createdAt
    }
}

public struct AgentTodoModel: Sendable, Equatable, Identifiable, Codable {
    public let todoId: String
    public let title: String
    public let note: String?
    public let islandId: String?
    public let dueAtMs: Int64?
    public let status: String
    public let createdAt: Int64
    public let updatedAt: Int64
    public let completedAt: Int64?

    public var id: String { todoId }

    public init(
        todoId: String,
        title: String,
        note: String?,
        islandId: String?,
        dueAtMs: Int64?,
        status: String,
        createdAt: Int64,
        updatedAt: Int64,
        completedAt: Int64?
    ) {
        self.todoId = todoId
        self.title = title
        self.note = note
        self.islandId = islandId
        self.dueAtMs = dueAtMs
        self.status = status
        self.createdAt = createdAt
        self.updatedAt = updatedAt
        self.completedAt = completedAt
    }
}

public enum SmartFormModeModel: String, Sendable, Equatable, Codable {
    case fromText
    case completeEmpty
    case fromImage
}

public struct SmartFormFillResultModel: Sendable, Equatable, Codable {
    public let resultJson: String
    public let diagnostics: [String]
    public let isOfflineFallback: Bool

    public init(resultJson: String, diagnostics: [String], isOfflineFallback: Bool) {
        self.resultJson = resultJson
        self.diagnostics = diagnostics
        self.isOfflineFallback = isOfflineFallback
    }
}

// MARK: - v0.5.0 Phase-0 Flat Mirror Models

public enum TalkMode: String, Sendable, Equatable, Hashable, Codable {
    case log
    case ask
    case shape
}

public enum IntentConfidence: String, Sendable, Equatable, Hashable, Codable {
    case high
    case ambiguous
}

public struct TalkIntentResult: Sendable, Equatable, Codable {
    public let mode: TalkMode
    public let confidence: IntentConfidence
    public let score: Double
    public let reasonZh: String
    public let reasonEn: String
    public let locked: Bool

    public init(mode: TalkMode, confidence: IntentConfidence, score: Double, reasonZh: String, reasonEn: String, locked: Bool) {
        self.mode = mode
        self.confidence = confidence
        self.score = score
        self.reasonZh = reasonZh
        self.reasonEn = reasonEn
        self.locked = locked
    }
}

public struct QaBreakdownItem: Sendable, Equatable, Codable {
    public let label: String
    public let value: Double
    public let count: UInt32

    public init(label: String, value: Double, count: UInt32) {
        self.label = label
        self.value = value
        self.count = count
    }
}

public struct LocalQaAnswer: Sendable, Equatable, Codable {
    public let headlineZh: String
    public let headlineEn: String
    public let primaryValue: Double?
    public let unit: String?
    public let matchedCount: UInt32
    public let timeWindowLabel: String
    public let breakdown: [QaBreakdownItem]
    public let sourceQuerySummary: String

    public init(headlineZh: String, headlineEn: String, primaryValue: Double?, unit: String?, matchedCount: UInt32, timeWindowLabel: String, breakdown: [QaBreakdownItem], sourceQuerySummary: String) {
        self.headlineZh = headlineZh
        self.headlineEn = headlineEn
        self.primaryValue = primaryValue
        self.unit = unit
        self.matchedCount = matchedCount
        self.timeWindowLabel = timeWindowLabel
        self.breakdown = breakdown
        self.sourceQuerySummary = sourceQuerySummary
    }
}

public struct McpIslandPermissionRecord: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { islandId }
    public let islandId: String
    public let canRead: Bool
    public let canWriteData: Bool
    public let canShapeIsland: Bool
    public let updatedAt: Int64
    public let note: String?

    public init(islandId: String, canRead: Bool, canWriteData: Bool, canShapeIsland: Bool, updatedAt: Int64, note: String?) {
        self.islandId = islandId
        self.canRead = canRead
        self.canWriteData = canWriteData
        self.canShapeIsland = canShapeIsland
        self.updatedAt = updatedAt
        self.note = note
    }
}

public struct McpAuditLogRecord: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { auditId }
    public let auditId: String
    public let tsMs: Int64
    public let clientName: String
    public let toolName: String
    public let islandId: String?
    public let targetId: String?
    public let actionKind: String
    public let beforeRevId: String?
    public let afterRevId: String?
    public let status: String
    public let summary: String
    public let errorCode: String?

    public init(auditId: String, tsMs: Int64, clientName: String, toolName: String, islandId: String?, targetId: String?, actionKind: String, beforeRevId: String?, afterRevId: String?, status: String, summary: String, errorCode: String?) {
        self.auditId = auditId
        self.tsMs = tsMs
        self.clientName = clientName
        self.toolName = toolName
        self.islandId = islandId
        self.targetId = targetId
        self.actionKind = actionKind
        self.beforeRevId = beforeRevId
        self.afterRevId = afterRevId
        self.status = status
        self.summary = summary
        self.errorCode = errorCode
    }
}

public struct McpPanelRequestRecord: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { requestId }
    public let requestId: String
    public let clientName: String
    public let panelKind: String
    public let title: String
    public let summary: String
    public let islandId: String?
    public let payloadJson: String
    public let status: String
    public let createdAtMs: Int64
    public let expiresAtMs: Int64

    public init(
        requestId: String,
        clientName: String,
        panelKind: String,
        title: String,
        summary: String,
        islandId: String?,
        payloadJson: String,
        status: String,
        createdAtMs: Int64,
        expiresAtMs: Int64
    ) {
        self.requestId = requestId
        self.clientName = clientName
        self.panelKind = panelKind
        self.title = title
        self.summary = summary
        self.islandId = islandId
        self.payloadJson = payloadJson
        self.status = status
        self.createdAtMs = createdAtMs
        self.expiresAtMs = expiresAtMs
    }
}

public struct McpPanelHistoryItem: Sendable, Equatable, Hashable, Codable, Identifiable {
    public let id: String
    public let kind: String
    public let title: String
    public let summary: String
    public let islandId: String?
    public let status: String
    public let responseJson: String?
    public let createdAtMs: Int64
    public let resolvedAtMs: Int64?

    public init(
        id: String,
        kind: String,
        title: String,
        summary: String,
        islandId: String?,
        status: String,
        responseJson: String?,
        createdAtMs: Int64,
        resolvedAtMs: Int64?
    ) {
        self.id = id
        self.kind = kind
        self.title = title
        self.summary = summary
        self.islandId = islandId
        self.status = status
        self.responseJson = responseJson
        self.createdAtMs = createdAtMs
        self.resolvedAtMs = resolvedAtMs
    }
}

public struct StoredThemePackRecord: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { packId }
    public let packId: String
    public let name: String
    public let nameEn: String
    public let author: String
    public let packJson: String
    public let createdAt: Int64
    public let updatedAt: Int64

    public init(packId: String, name: String, nameEn: String, author: String, packJson: String, createdAt: Int64, updatedAt: Int64) {
        self.packId = packId
        self.name = name
        self.nameEn = nameEn
        self.author = author
        self.packJson = packJson
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }
}

public struct ThemePackValidationResult: Sendable, Equatable, Codable {
    public let valid: Bool
    public let packId: String?
    public let errorDetails: [String]

    public init(valid: Bool, packId: String?, errorDetails: [String]) {
        self.valid = valid
        self.packId = packId
        self.errorDetails = errorDetails
    }
}

public struct EvolutionFrameRecord: Sendable, Equatable, Hashable, Codable, Identifiable {
    public var id: String { revId }
    public let revId: String
    public let parentRevId: String?
    public let schemaRev: Int64
    public let createdAt: Int64
    public let summary: String
    public let changeLines: [String]
    public let isHead: Bool

    public init(revId: String, parentRevId: String?, schemaRev: Int64, createdAt: Int64, summary: String, changeLines: [String], isHead: Bool) {
        self.revId = revId
        self.parentRevId = parentRevId
        self.schemaRev = schemaRev
        self.createdAt = createdAt
        self.summary = summary
        self.changeLines = changeLines
        self.isHead = isHead
    }
}

public struct ExtractedPaletteRecord: Sendable, Equatable, Hashable, Codable {
    public let accentHex: String
    public let foregroundHex: String
    public let surfaceTintHex: String
    public let fellBackToDefault: Bool
    public let grayscaleDegraded: Bool

    public init(accentHex: String, foregroundHex: String, surfaceTintHex: String, fellBackToDefault: Bool, grayscaleDegraded: Bool) {
        self.accentHex = accentHex
        self.foregroundHex = foregroundHex
        self.surfaceTintHex = surfaceTintHex
        self.fellBackToDefault = fellBackToDefault
        self.grayscaleDegraded = grayscaleDegraded
    }
}

public enum HolmMarkdownConflictPolicy: String, Sendable, Equatable, Codable, CaseIterable {
    case preferFile
    case preferHolm
    case skip
}

public struct HolmMarkdownSyncReport: Sendable, Equatable, Codable {
    public let exportedCount: UInt32
    public let importedCount: UInt32
    public let updatedCount: UInt32
    public let skippedCount: UInt32
    public let conflictPaths: [String]
    public let warnings: [String]

    public init(exportedCount: UInt32, importedCount: UInt32, updatedCount: UInt32, skippedCount: UInt32, conflictPaths: [String], warnings: [String]) {
        self.exportedCount = exportedCount
        self.importedCount = importedCount
        self.updatedCount = updatedCount
        self.skippedCount = skippedCount
        self.conflictPaths = conflictPaths
        self.warnings = warnings
    }
}

public enum HolmDropDataFormat: String, Sendable, Equatable, Codable, CaseIterable {
    case auto
    case csv
    case tsv
    case jsonArray
    case markdownFolder
}

public struct HolmInferredFieldSummary: Sendable, Equatable, Codable {
    public let fieldName: String
    public let displayLabel: String
    public let fieldType: String
    public let sampleValues: [String]

    public init(fieldName: String, displayLabel: String, fieldType: String, sampleValues: [String]) {
        self.fieldName = fieldName
        self.displayLabel = displayLabel
        self.fieldType = fieldType
        self.sampleValues = sampleValues
    }
}

public struct HolmDropPreviewRow: Sendable, Equatable, Codable {
    public let rowIndex: UInt32
    public let displayCells: [String: String]

    public init(rowIndex: UInt32, displayCells: [String: String]) {
        self.rowIndex = rowIndex
        self.displayCells = displayCells
    }
}

public struct HolmDataToIslandDetailedPreview: Sendable, Equatable, Codable {
    public let detectedFormat: HolmDropDataFormat
    public let suggestedName: String
    public let suggestedTheme: String
    public let suggestedPrimitive: String
    public let rowCount: UInt32
    public let columnHeaders: [String]
    public let fields: [HolmInferredFieldSummary]
    public let previewRows: [HolmDropPreviewRow]
    public let draftIrJson: String
    public let warnings: [String]

    public init(
        detectedFormat: HolmDropDataFormat,
        suggestedName: String,
        suggestedTheme: String,
        suggestedPrimitive: String,
        rowCount: UInt32,
        columnHeaders: [String],
        fields: [HolmInferredFieldSummary],
        previewRows: [HolmDropPreviewRow],
        draftIrJson: String,
        warnings: [String]
    ) {
        self.detectedFormat = detectedFormat
        self.suggestedName = suggestedName
        self.suggestedTheme = suggestedTheme
        self.suggestedPrimitive = suggestedPrimitive
        self.rowCount = rowCount
        self.columnHeaders = columnHeaders
        self.fields = fields
        self.previewRows = previewRows
        self.draftIrJson = draftIrJson
        self.warnings = warnings
    }
}

public struct HolmDataToIslandCommitResult: Sendable, Equatable, Codable {
    public let islandId: String
    public let islandName: String
    public let headRevId: String
    public let insertedCount: UInt32
    public let warnings: [String]

    public init(islandId: String, islandName: String, headRevId: String, insertedCount: UInt32, warnings: [String]) {
        self.islandId = islandId
        self.islandName = islandName
        self.headRevId = headRevId
        self.insertedCount = insertedCount
        self.warnings = warnings
    }
}

/// Flat Swift metadata model mirroring `FfiMediaAttachmentMeta`.
public struct MediaAttachmentMeta: Sendable, Equatable, Hashable, Codable {
    public let attachmentId: String
    public let mimeType: String
    public let byteSize: Int64
    public let thumbBytes: Int64
    public let width: Int64
    public let height: Int64
    public let relPath: String
    public let thumbPath: String
    public let createdAt: Int64

    public init(
        attachmentId: String,
        mimeType: String,
        byteSize: Int64,
        thumbBytes: Int64,
        width: Int64,
        height: Int64,
        relPath: String,
        thumbPath: String,
        createdAt: Int64
    ) {
        self.attachmentId = attachmentId
        self.mimeType = mimeType
        self.byteSize = byteSize
        self.thumbBytes = thumbBytes
        self.width = width
        self.height = height
        self.relPath = relPath
        self.thumbPath = thumbPath
        self.createdAt = createdAt
    }
}

/// Flat Swift payload mirroring `FfiMediaReadResult`.
public struct MediaReadResult: Sendable, Equatable, Hashable {
    public let attachmentId: String
    public let mimeType: String
    public let isThumb: Bool
    public let bytes: Data

    public init(attachmentId: String, mimeType: String, isThumb: Bool, bytes: Data) {
        self.attachmentId = attachmentId
        self.mimeType = mimeType
        self.isThumb = isThumb
        self.bytes = bytes
    }
}

/// Flat Swift report mirroring `FfiAttachmentGcReport`.
public struct AttachmentGcSummary: Sendable, Equatable, Hashable, Codable {
    public let removedRefs: UInt64
    public let removedMetadata: UInt64
    public let removedFiles: UInt64
    public let removedTmpFiles: UInt64
    public let skippedPaths: [String]

    public init(
        removedRefs: UInt64,
        removedMetadata: UInt64,
        removedFiles: UInt64,
        removedTmpFiles: UInt64,
        skippedPaths: [String]
    ) {
        self.removedRefs = removedRefs
        self.removedMetadata = removedMetadata
        self.removedFiles = removedFiles
        self.removedTmpFiles = removedTmpFiles
        self.skippedPaths = skippedPaths
    }
}

/// Flat Swift usage summary mirroring `FfiMediaUsageSummary`.
public struct MediaUsageSummary: Sendable, Equatable, Hashable, Codable {
    public let totalBytes: Int64
    public let islandBytes: Int64
    public let attachmentCount: Int64
    public let islandSoftLimitExceeded: Bool
    public let globalSoftLimitExceeded: Bool

    public init(
        totalBytes: Int64,
        islandBytes: Int64,
        attachmentCount: Int64,
        islandSoftLimitExceeded: Bool,
        globalSoftLimitExceeded: Bool
    ) {
        self.totalBytes = totalBytes
        self.islandBytes = islandBytes
        self.attachmentCount = attachmentCount
        self.islandSoftLimitExceeded = islandSoftLimitExceeded
        self.globalSoftLimitExceeded = globalSoftLimitExceeded
    }
}

public extension HolmEngineClient {
    /// Builds a structured Turn-1 `SessionEntryContextPayload` without breaking any of the 7
    /// `HolmEngineClient` test stubs. Dynamically dispatches to `HolmSessionEntryContextProviding`
    /// when conformed (Stage 2 FFI), otherwise synthesizes a deterministic local envelope from
    /// existing `HolmEngineClient` read methods (`listIslands`, `listIslandSchemaSummary`,
    /// `listShaperMemories`).
    func buildSessionEntryContext(request: SessionEntryRequestModel) async throws -> SessionEntryContextPayload {
        if let provider = self as? any HolmSessionEntryContextProviding {
            return try await provider.buildSessionEntryContext(request: request)
        }
        return await Self.buildLocalFallbackEntryContext(engine: self, request: request)
    }

    /// Renders a staged agent sandbox preview into a live `ResolvedArena` canvas.
    /// Dynamically dispatches to `HolmSessionEntryContextProviding` once Stage 2 FFI is wired.
    func renderAgentSandboxPreview(
        previewId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena {
        if let provider = self as? any HolmSessionEntryContextProviding {
            return try await provider.renderAgentSandboxPreview(
                previewId: previewId,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
        }
        throw HolmEngineError.coreFailure("render_agent_sandbox_preview_requires_stage2_ffi")
    }

    private static func buildLocalFallbackEntryContext(
        engine: any HolmEngineClient,
        request: SessionEntryRequestModel
    ) async -> SessionEntryContextPayload {
        let islands = (try? await engine.listIslands()) ?? []
        let activeIsland = request.activeIslandId.flatMap { id in
            islands.first(where: { $0.islandId == id })
        }

        var lines: [String] = []
        if request.mode == .talkBar && request.activeIslandId == nil {
            lines.append("[entry_mode=talk_bar, scope=today_space]")
            if !islands.isEmpty {
                let catalog = islands.prefix(12).map { item in
                    "\(item.islandId)(\(item.name), records=\(item.recordCount))"
                }.joined(separator: "; ")
                lines.append("islands: \(catalog)")
            }
        } else {
            lines.append("[entry_mode=\(request.mode.rawValue)]")
            if let islandId = request.activeIslandId, !islandId.isEmpty {
                if let name = activeIsland?.name, !name.isEmpty {
                    lines.append("active_island: \(islandId) (\(name))")
                } else {
                    lines.append("active_island: \(islandId)")
                }
                if let brief = try? await engine.listIslandSchemaSummary(islandId: islandId),
                   !brief.entities.isEmpty
                {
                    let entitySummary = brief.entities.prefix(6).map { ent in
                        let fields = ent.fields.prefix(10).map { f in
                            f.required ? "\(f.name):\(f.fieldType)*" : "\(f.name):\(f.fieldType)"
                        }.joined(separator: ",")
                        return "\(ent.entityId){\(fields)}"
                    }.joined(separator: "; ")
                    lines.append("schema: \(entitySummary)")
                }
            }
        }

        if let nodeId = request.focusedNodeId, !nodeId.isEmpty {
            let labelPart = request.focusedDisplayLabel.map { " (\($0))" } ?? ""
            lines.append("focused_node_id: \(nodeId)\(labelPart)")
        }
        if let recordId = request.focusedRecordId, !recordId.isEmpty {
            let entityPart = request.focusedEntity.map { " entity=\($0)" } ?? ""
            let labelPart = request.focusedDisplayLabel.map { " label=\($0)" } ?? ""
            lines.append("focused_record_id: \(recordId)\(entityPart)\(labelPart)")
        }

        switch request.mode {
        case .createIsland:
            lines.append("guidance: Design a focused new island with a complete create Form for required fields and clean empty states; avoid cluttering empty charts.")
        case .shapeIsland:
            lines.append("guidance: Reshape current island directly using patch_island / set_theme / apply_layout_tweak without redundant discovery calls.")
        case .shapeNode:
            lines.append("guidance: Modify only the focused block and preserve unrelated sections.")
        case .recordFocus:
            lines.append("guidance: Operate strictly on the focused record (update_record / delete_record / propose_batch_mutation).")
        case .talkBar:
            break
        }

        var injected: [InjectedMemoryRef] = []
        if request.includeMemories {
            let activeMemories = ((try? await engine.listShaperMemories(includeDisabled: false)) ?? [])
                .filter(\.enabled)
            var usedBudget = 0
            for mem in activeMemories {
                let cost = max(1, mem.content.count)
                if usedBudget + cost > 260 && !injected.isEmpty { break }
                usedBudget += cost
                injected.append(
                    InjectedMemoryRef(
                        memoryId: mem.memoryId,
                        category: mem.category.rawValue,
                        content: mem.content
                    )
                )
            }
            if !injected.isEmpty {
                let memBlock = injected.map { "- [\($0.category)] \($0.content)" }.joined(separator: "\n")
                lines.append("user_preferences:\n\(memBlock)")
            }
        }

        let envelope = lines.joined(separator: "\n")
        let estTokens = UInt32(max(1, envelope.utf8.count / 3))
        return SessionEntryContextPayload(
            mode: request.mode,
            contextEnvelope: envelope,
            allowedToolNames: request.mode.allowedToolNames(for: .full),
            injectedMemories: injected,
            activeIslandName: activeIsland?.name,
            estimatedTokens: estTokens
        )
    }

    func seedMissingStarterIslandsOnce() async throws -> [String] {
        []
    }

    func evaluateDueRoutines(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        locale: String
    ) async throws -> [AgentRoutineRunModel] {
        []
    }

    func listAgentRoutines(islandId: String? = nil, enabledOnly: Bool = false) async throws -> [AgentRoutineModel] {
        []
    }

    func upsertAgentRoutine(_ input: UpsertAgentRoutineInput) async throws -> AgentRoutineModel {
        throw HolmEngineError.coreFailure("routines_not_supported")
    }

    func setAgentRoutineEnabled(routineId: String, enabled: Bool) async throws -> Bool {
        false
    }

    func deleteAgentRoutine(routineId: String) async throws -> Bool {
        false
    }

    func listAgentRoutineRuns(status: String? = nil, limit: UInt32 = 50) async throws -> [AgentRoutineRunModel] {
        []
    }

    func updateAgentRoutineRunStatus(runId: String, status: String) async throws -> Bool {
        false
    }

    func listTodaySpacePins() async throws -> [TodaySpacePinModel] {
        []
    }

    func upsertTodaySpacePin(
        islandId: String,
        sortOrder: Int64,
        tileSpan: String,
        showLiveVector: Bool
    ) async throws -> TodaySpacePinModel {
        throw HolmEngineError.coreFailure("today_space_not_supported")
    }

    func removeTodaySpacePin(islandId: String) async throws -> Bool {
        false
    }

    func dispatchReadonlyRoutineToolCall(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String
    ) async throws -> AgentToolOutputModel {
        AgentToolOutputModel(
            ok: false,
            toolName: toolName,
            sideEffect: .read,
            payloadJson: "{}",
            undoToken: nil,
            previewId: nil,
            errorCode: "routines_readonly_not_supported"
        )
    }

    func preparePinMiniWidget(
        islandId: String,
        payloadJson: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> AgentToolOutputModel {
        AgentToolOutputModel(
            ok: false,
            toolName: "pin_mini_widget",
            sideEffect: .sandboxPreview,
            payloadJson: "{}",
            undoToken: nil,
            previewId: nil,
            errorCode: "pin_mini_widget_not_supported"
        )
    }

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

    // MARK: - v0.3.0 Defaults (stubs only; protocol body guarantees dynamic dispatch)

    func listCrossIslandGrants(sourceIslandId: String?) async throws -> [CrossIslandGrantRecord] { [] }

    func setCrossIslandGrant(
        sourceIslandId: String,
        targetIslandId: String,
        capability: CrossIslandCapability,
        enabled: Bool,
        note: String?
    ) async throws {
        throw HolmEngineError.coreFailure("当前引擎暂不支持跨岛权限管理")
    }

    func listIslandSchemaSummary(islandId: String) async throws -> IslandSchemaBrief {
        throw HolmEngineError.coreFailure("当前引擎暂不支持读取小岛结构摘要")
    }

    func computeReminderSchedule(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        horizonDays: UInt32
    ) async throws -> [ScheduledReminder] { [] }

    func evaluateThresholdReminders(
        islandId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> [TriggeredReminder] { [] }

    func getReminderPrefs(scopeId: String) async throws -> IslandReminderPrefs {
        IslandReminderPrefs(scopeId: scopeId, enabled: true)
    }

    func setReminderPrefs(
        scopeId: String,
        enabled: Bool,
        quietStartMin: Int32?,
        quietEndMin: Int32?,
        nowMs: Int64
    ) async throws {
        throw HolmEngineError.coreFailure("当前引擎暂不支持保存提醒偏好")
    }

    func listIslandReminders(islandId: String) async throws -> [ReminderSpecSummary] { [] }

    func listReminderFireLog(islandId: String, limit: UInt32) async throws -> [ReminderFireLogRecord] { [] }

    func recordReminderFired(
        dedupKey: String,
        islandId: String,
        reminderId: String,
        firedAtMs: Int64,
        windowBucket: String
    ) async throws -> Bool { false }

    func listGalleryTemplates() async throws -> [GalleryTemplateInfo] { [] }

    func encodeIslandBlueprint(
        islandId: String,
        gallerySlug: String?,
        stripCrossIslandWrites: Bool
    ) async throws -> EncodedBlueprintBundle {
        throw HolmEngineError.coreFailure("当前引擎暂不支持蓝图编码")
    }

    func previewImportBlueprint(
        payload: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BlueprintImportPreviewResult {
        throw HolmEngineError.coreFailure("当前引擎暂不支持蓝图解析")
    }

    func commitImportBlueprint(
        payload: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> IslandSummary {
        throw HolmEngineError.coreFailure("当前引擎暂不支持蓝图克隆")
    }

    func getIslandTheme(islandId: String) async throws -> HolmThemeSpec { .default }

    func setIslandTheme(
        islandId: String,
        theme: HolmThemeSpec,
        nowMs: Int64
    ) async throws -> RevisionInfo {
        throw HolmEngineError.coreFailure("当前引擎暂不支持主题持久化")
    }

    // MARK: - v0.4.0 Defaults (stubs only; protocol body guarantees dynamic dispatch)

    func parseQuickCapture(
        islandId: String,
        entity: String,
        inputText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureDraft {
        throw HolmEngineError.coreFailure("当前引擎暂不支持离线快记解析")
    }

    func validateQuickCaptureDraft(
        islandId: String,
        entity: String,
        draftFields: [String: HolmValue],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureValidationResult {
        throw HolmEngineError.coreFailure("当前引擎暂不支持离线快记校验")
    }

    func extractOfflineMemoryCandidates(
        islandId: String,
        limit: UInt32,
        tzOffsetSecs: Int32
    ) async throws -> [OfflineMemoryCandidate] {
        []
    }

    func extractAllOfflineMemoryCandidates(
        limit: UInt32,
        tzOffsetSecs: Int32
    ) async throws -> [OfflineMemoryCandidate] {
        []
    }

    func extractMemoryCandidatesFromPrompt(
        prompt: String
    ) async -> [OfflineMemoryCandidate] {
        []
    }

    func autoMemoryKeySlug(
        category: OfflineMemoryCategory,
        content: String
    ) async -> String {
        let prefix: String
        switch category {
        case .styleLayout: prefix = "style"
        case .unitThreshold: prefix = "unit"
        case .favoriteInstruction: prefix = "pref"
        }
        let hash = SpaceShowcaseMath.fnv1aHash(content.trimmingCharacters(in: .whitespacesAndNewlines).lowercased())
        return String(format: "%@_%012llx", prefix, hash & 0xFFFF_FFFF_FFFF)
    }

    func saveMediaAttachment(
        attachmentsRoot: String,
        mainBytes: Data,
        thumbBytes: Data,
        width: UInt32,
        height: UInt32,
        nowMs: Int64
    ) async throws -> MediaAttachmentMeta {
        throw HolmEngineError.coreFailure("当前引擎暂不支持本地媒体保存")
    }

    func readMediaAttachment(
        attachmentsRoot: String,
        attachmentId: String,
        thumb: Bool
    ) async throws -> MediaReadResult? {
        nil
    }

    func getMediaAttachmentPath(
        attachmentsRoot: String,
        attachmentId: String,
        thumb: Bool
    ) async throws -> String? {
        nil
    }

    func bindMediaAttachment(
        islandId: String,
        entity: String,
        recordId: String,
        fieldName: String,
        attachmentId: String,
        nowMs: Int64
    ) async throws {
        throw HolmEngineError.coreFailure("当前引擎暂不支持本地媒体绑定")
    }

    func gcExpiredAttachments(
        attachmentsRoot: String,
        nowMs: Int64,
        graceMs: Int64
    ) async throws -> AttachmentGcSummary {
        AttachmentGcSummary(removedRefs: 0, removedMetadata: 0, removedFiles: 0, removedTmpFiles: 0, skippedPaths: [])
    }

    func getMediaUsage(islandId: String?) async throws -> MediaUsageSummary {
        MediaUsageSummary(
            totalBytes: 0,
            islandBytes: 0,
            attachmentCount: 0,
            islandSoftLimitExceeded: false,
            globalSoftLimitExceeded: false
        )
    }

    func exportIslandToMarkdownFolder(islandId: String, entity: String, folderPath: String, nowMs: Int64) async throws -> HolmMarkdownSyncReport {
        throw HolmEngineError.coreFailure("当前引擎暂不支持 Markdown 导出")
    }

    func syncIslandWithMarkdownFolder(islandId: String, entity: String, folderPath: String, policy: HolmMarkdownConflictPolicy, nowMs: Int64) async throws -> HolmMarkdownSyncReport {
        throw HolmEngineError.coreFailure("当前引擎暂不支持 Markdown 同步")
    }

    func previewDataToIsland(rawBytes: Data, format: HolmDropDataFormat, titleHint: String?, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandDetailedPreview {
        throw HolmEngineError.coreFailure("当前引擎暂不支持数据成岛预览")
    }

    func previewMarkdownFolderToIsland(folderPath: String, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandDetailedPreview {
        throw HolmEngineError.coreFailure("当前引擎暂不支持 Markdown 文件夹成岛预览")
    }

    func createIslandFromData(rawBytes: Data, format: HolmDropDataFormat, titleHint: String?, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandCommitResult {
        throw HolmEngineError.coreFailure("当前引擎暂不支持从数据创建小岛")
    }

    func createIslandFromMarkdownFolder(folderPath: String, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandCommitResult {
        throw HolmEngineError.coreFailure("当前引擎暂不支持从 Markdown 文件夹创建小岛")
    }

    func applyLayoutTweak(islandId: String, viewId: String, action: DirectLayoutTweakAction, nowMs: Int64, tzOffsetSecs: Int32) async throws -> DirectLayoutTweakOutcome {
        throw HolmEngineError.coreFailure("当前引擎暂不支持调整布局")
    }

    func forkIslandFromRevision(sourceIslandId: String, targetRevId: String, newIslandName: String?, copyRecords: Bool, nowMs: Int64) async throws -> ForkIslandResultModel {
        throw HolmEngineError.coreFailure("当前引擎暂不支持分叉为新岛")
    }

    func exportThemePackJson(packId: String) async throws -> String {
        throw HolmEngineError.coreFailure("当前引擎暂不支持导出主题包")
    }

    func applyThemePackToIsland(islandId: String, packId: String, nowMs: Int64) async throws -> RevisionInfo {
        throw HolmEngineError.coreFailure("当前引擎暂不支持应用主题包")
    }

    func clearIslandThemePack(islandId: String, nowMs: Int64) async throws -> RevisionInfo {
        throw HolmEngineError.coreFailure("当前引擎暂不支持清除主题包")
    }

    // MARK: - v0.5.0 Agent Loop Phase-0 Default Implementations

    func dispatchAgentTool(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String
    ) async throws -> AgentToolOutputModel {
        throw HolmEngineError.coreFailure("当前引擎暂不支持智能对话工具执行")
    }

    func undoAgentAction(undoToken: String, nowMs: Int64) async throws -> Bool { false }

    func confirmAgentBatchMutation(previewId: String, nowMs: Int64) async throws -> String {
        throw HolmEngineError.coreFailure("当前引擎暂不支持批量确认提交")
    }

    func confirmAgentSandboxPreview(previewId: String, nowMs: Int64) async throws -> AgentSandboxCommitResult {
        throw HolmEngineError.coreFailure("当前引擎暂不支持预览确认提交")
    }

    func discardAgentSandboxPreview(previewId: String) async throws -> Bool { false }

    func confirmAgentExportHtml(
        previewId: String,
        targetPath: String,
        allowedRoots: [String],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> String {
        throw HolmEngineError.coreFailure("当前引擎暂不支持导出确认")
    }

    func confirmAgentSyncMarkdown(
        previewId: String,
        targetFolder: String,
        allowedRoots: [String],
        nowMs: Int64
    ) async throws -> String {
        throw HolmEngineError.coreFailure("当前引擎暂不支持同步确认")
    }

    func createAgentSession(
        islandId: String?,
        title: String,
        nowMs: Int64
    ) async throws -> AgentSessionModel {
        throw HolmEngineError.coreFailure("当前引擎暂不支持会话存储")
    }

    func getActiveAgentSession(islandId: String?) async throws -> AgentSessionModel? { nil }

    func listAgentSessions(islandId: String?, limit: UInt32) async throws -> [AgentSessionModel] { [] }

    func deleteAgentSession(sessionId: String) async throws -> Bool { false }

    func appendAgentMessage(
        sessionId: String,
        role: String,
        contentText: String,
        toolCallsJson: String?,
        toolCallId: String?,
        toolName: String?,
        uiMetaJson: String?,
        nowMs: Int64
    ) async throws -> AgentMessageModel {
        throw HolmEngineError.coreFailure("当前引擎暂不支持消息存储")
    }

    func listAgentMessages(sessionId: String) async throws -> [AgentMessageModel] { [] }

    func listAgentTodos(
        statusFilter: String?,
        islandId: String?,
        limit: UInt32
    ) async throws -> [AgentTodoModel] { [] }

    func createAgentTodo(
        title: String,
        note: String?,
        islandId: String?,
        dueAtMs: Int64?,
        nowMs: Int64
    ) async throws -> AgentTodoModel {
        throw HolmEngineError.coreFailure("当前引擎暂不支持待办存储")
    }

    func updateAgentTodoStatus(
        todoId: String,
        status: String,
        nowMs: Int64
    ) async throws -> Bool { false }

    func buildSmartFormPromptContext(
        islandId: String,
        entity: String,
        mode: SmartFormModeModel,
        userInput: String,
        currentValuesJson: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> String {
        throw HolmEngineError.coreFailure("当前引擎暂不支持智能填表")
    }

    func validateAndMergeSmartFormFill(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawModelJson: String
    ) async throws -> SmartFormFillResultModel {
        throw HolmEngineError.coreFailure("当前引擎暂不支持智能填表校验")
    }

    func extractSmartFormOffline(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> SmartFormFillResultModel {
        throw HolmEngineError.coreFailure("当前引擎暂不支持离线智能填表")
    }

    func reorderRecords(
        islandId: String,
        entity: String,
        sortField: String,
        orderedRecordIds: [String],
        nowMs: Int64
    ) async throws -> ActionOutcome {
        throw HolmEngineError.coreFailure("当前引擎暂不支持列表排序")
    }

    // MARK: - v1.1.0 Bidirectional MCP Decision Panel Defaults (stubs only; protocol body guarantees dynamic dispatch)

    func listPendingMcpPanelRequests(nowMs: Int64) async throws -> [McpPanelRequestRecord] { [] }

    func resolveMcpPanelRequest(
        requestId: String,
        status: String,
        responseJson: String?,
        nowMs: Int64
    ) async throws -> Bool { false }

    func dismissAllExpiredMcpPanelRequests(nowMs: Int64) async throws -> UInt32 { 0 }

    func getContentChangeWatermark() async throws -> String { "" }

    func listRecentMcpPanelRequests(limit: Int) async throws -> [McpPanelHistoryItem] { [] }
}

/// Actor wrapper around `HolmEngineClient` guaranteeing serialized request sequence allocation
/// prior to `await` so late responses never overtake newer requests across the bridge boundary.
public actor HolmEngineService: ReminderEngineProtocol, CrossIslandGrantManaging, QuickCaptureEngineProtocol {
    public nonisolated let client: any HolmEngineClient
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

    public func reorderIslands(orderedIslandIds: [String]) async throws {
        try await client.reorderIslands(orderedIslandIds: orderedIslandIds)
    }

    public func reorderRecords(
        islandId: String,
        entity: String,
        sortField: String,
        orderedRecordIds: [String],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws -> ActionOutcome {
        try await client.reorderRecords(
            islandId: islandId,
            entity: entity,
            sortField: sortField,
            orderedRecordIds: orderedRecordIds,
            nowMs: nowMs
        )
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

    @discardableResult
    public func seedMissingStarterIslandsOnce() async throws -> [String] {
        try await client.seedMissingStarterIslandsOnce()
    }

    @discardableResult
    public func evaluateDueRoutines(
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT()),
        locale: String = HolmKitL10n.isEnglish() ? "en" : "zh-Hans"
    ) async throws -> [AgentRoutineRunModel] {
        try await client.evaluateDueRoutines(
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs,
            locale: locale
        )
    }

    // MARK: - v0.3.0 Archipelago (WS-B)

    public func listCrossIslandGrants(sourceIslandId: String? = nil) async throws -> [CrossIslandGrantRecord] {
        try await client.listCrossIslandGrants(sourceIslandId: sourceIslandId)
    }

    public func setCrossIslandGrant(
        sourceIslandId: String,
        targetIslandId: String,
        capability: CrossIslandCapability,
        enabled: Bool,
        note: String? = nil
    ) async throws {
        try await client.setCrossIslandGrant(
            sourceIslandId: sourceIslandId,
            targetIslandId: targetIslandId,
            capability: capability,
            enabled: enabled,
            note: note
        )
    }

    public func listIslandSchemaSummary(islandId: String) async throws -> IslandSchemaBrief {
        try await client.listIslandSchemaSummary(islandId: islandId)
    }

    // MARK: - v0.3.0 Reminders (WS-C)

    public func computeReminderSchedule(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        horizonDays: UInt32
    ) async throws -> [ScheduledReminder] {
        try await client.computeReminderSchedule(
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs,
            horizonDays: horizonDays
        )
    }

    public func evaluateThresholdReminders(
        islandId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> [TriggeredReminder] {
        try await client.evaluateThresholdReminders(
            islandId: islandId,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func getReminderPrefs(scopeId: String) async throws -> IslandReminderPrefs {
        try await client.getReminderPrefs(scopeId: scopeId)
    }

    public func setReminderPrefs(
        scopeId: String,
        enabled: Bool,
        quietStartMin: Int32?,
        quietEndMin: Int32?,
        nowMs: Int64
    ) async throws {
        try await client.setReminderPrefs(
            scopeId: scopeId,
            enabled: enabled,
            quietStartMin: quietStartMin,
            quietEndMin: quietEndMin,
            nowMs: nowMs
        )
    }

    public func listIslandReminders(islandId: String) async throws -> [ReminderSpecSummary] {
        try await client.listIslandReminders(islandId: islandId)
    }

    public func listReminderFireLog(islandId: String, limit: UInt32) async throws -> [ReminderFireLogRecord] {
        try await client.listReminderFireLog(islandId: islandId, limit: limit)
    }

    public func recordReminderFired(
        dedupKey: String,
        islandId: String,
        reminderId: String,
        firedAtMs: Int64,
        windowBucket: String
    ) async throws -> Bool {
        try await client.recordReminderFired(
            dedupKey: dedupKey,
            islandId: islandId,
            reminderId: reminderId,
            firedAtMs: firedAtMs,
            windowBucket: windowBucket
        )
    }

    // MARK: - v0.3.0 Blueprints (WS-E)

    public func listGalleryTemplates() async throws -> [GalleryTemplateInfo] {
        try await client.listGalleryTemplates()
    }

    public func encodeIslandBlueprint(
        islandId: String,
        gallerySlug: String? = nil,
        stripCrossIslandWrites: Bool = true
    ) async throws -> EncodedBlueprintBundle {
        try await client.encodeIslandBlueprint(
            islandId: islandId,
            gallerySlug: gallerySlug,
            stripCrossIslandWrites: stripCrossIslandWrites
        )
    }

    public func previewImportBlueprint(
        payload: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> BlueprintImportPreviewResult {
        try await client.previewImportBlueprint(
            payload: payload,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func commitImportBlueprint(
        payload: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> IslandSummary {
        try await client.commitImportBlueprint(
            payload: payload,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    // MARK: - v0.3.0 Theme Engine (WS-D)

    public func getIslandTheme(islandId: String) async throws -> HolmThemeSpec {
        try await client.getIslandTheme(islandId: islandId)
    }

    public func setIslandTheme(
        islandId: String,
        theme: HolmThemeSpec,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws -> RevisionInfo {
        try await client.setIslandTheme(islandId: islandId, theme: theme, nowMs: nowMs)
    }

    // MARK: - v0.4.0 Quick Capture (WS-E)

    public func parseQuickCapture(
        islandId: String,
        entity: String,
        inputText: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> QuickCaptureDraft {
        try await client.parseQuickCapture(
            islandId: islandId,
            entity: entity,
            inputText: inputText,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func validateQuickCaptureDraft(
        islandId: String,
        entity: String,
        draftFields: [String: HolmValue],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> QuickCaptureValidationResult {
        try await client.validateQuickCaptureDraft(
            islandId: islandId,
            entity: entity,
            draftFields: draftFields,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func extractOfflineMemoryCandidates(
        islandId: String,
        limit: UInt32 = 5,
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> [OfflineMemoryCandidate] {
        try await client.extractOfflineMemoryCandidates(
            islandId: islandId,
            limit: limit,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func extractAllOfflineMemoryCandidates(
        limit: UInt32 = 6,
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async throws -> [OfflineMemoryCandidate] {
        try await client.extractAllOfflineMemoryCandidates(
            limit: limit,
            tzOffsetSecs: tzOffsetSecs
        )
    }

    public func extractMemoryCandidatesFromPrompt(
        prompt: String
    ) async -> [OfflineMemoryCandidate] {
        await client.extractMemoryCandidatesFromPrompt(prompt: prompt)
    }

    public func autoMemoryKeySlug(
        category: OfflineMemoryCategory,
        content: String
    ) async -> String {
        await client.autoMemoryKeySlug(category: category, content: content)
    }

    // MARK: - v0.4.0 Local Media Attachments (WS-D)

    public func saveMediaAttachment(
        attachmentsRoot: String,
        mainBytes: Data,
        thumbBytes: Data,
        width: UInt32,
        height: UInt32,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws -> MediaAttachmentMeta {
        try await client.saveMediaAttachment(
            attachmentsRoot: attachmentsRoot,
            mainBytes: mainBytes,
            thumbBytes: thumbBytes,
            width: width,
            height: height,
            nowMs: nowMs
        )
    }

    public func readMediaAttachment(
        attachmentsRoot: String,
        attachmentId: String,
        thumb: Bool
    ) async throws -> MediaReadResult? {
        try await client.readMediaAttachment(
            attachmentsRoot: attachmentsRoot,
            attachmentId: attachmentId,
            thumb: thumb
        )
    }

    public func getMediaAttachmentPath(
        attachmentsRoot: String,
        attachmentId: String,
        thumb: Bool
    ) async throws -> String? {
        try await client.getMediaAttachmentPath(
            attachmentsRoot: attachmentsRoot,
            attachmentId: attachmentId,
            thumb: thumb
        )
    }

    public func bindMediaAttachment(
        islandId: String,
        entity: String,
        recordId: String,
        fieldName: String,
        attachmentId: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws {
        try await client.bindMediaAttachment(
            islandId: islandId,
            entity: entity,
            recordId: recordId,
            fieldName: fieldName,
            attachmentId: attachmentId,
            nowMs: nowMs
        )
    }

    public func gcExpiredAttachments(
        attachmentsRoot: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        graceMs: Int64
    ) async throws -> AttachmentGcSummary {
        try await client.gcExpiredAttachments(
            attachmentsRoot: attachmentsRoot,
            nowMs: nowMs,
            graceMs: graceMs
        )
    }

    public func getMediaUsage(islandId: String? = nil) async throws -> MediaUsageSummary {
        try await client.getMediaUsage(islandId: islandId)
    }

    public func restoreDeletedRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {
        try await client.restoreDeletedRecord(islandId: islandId, entityId: entityId, recordId: recordId, nowMs: nowMs)
    }

    public func classifyTalkIntent(islandId: String, rawInput: String, lockedMode: TalkMode?) async throws -> TalkIntentResult {
        try await client.classifyTalkIntent(islandId: islandId, rawInput: rawInput, lockedMode: lockedMode)
    }

    public func answerLocalDataQuestion(islandId: String, rawQuestion: String, nowMs: Int64, tzOffsetSecs: Int32) async throws -> LocalQaAnswer {
        try await client.answerLocalDataQuestion(islandId: islandId, rawQuestion: rawQuestion, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    public func getMcpIslandPermission(islandId: String) async throws -> McpIslandPermissionRecord {
        try await client.getMcpIslandPermission(islandId: islandId)
    }

    public func listMcpIslandPermissions() async throws -> [McpIslandPermissionRecord] {
        try await client.listMcpIslandPermissions()
    }

    public func setMcpIslandPermission(islandId: String, canRead: Bool, canWriteData: Bool, canShapeIsland: Bool, updatedAt: Int64, note: String?) async throws -> McpIslandPermissionRecord {
        try await client.setMcpIslandPermission(islandId: islandId, canRead: canRead, canWriteData: canWriteData, canShapeIsland: canShapeIsland, updatedAt: updatedAt, note: note)
    }

    public func listMcpAuditLogs(islandId: String? = nil, limit: UInt32 = 200) async throws -> [McpAuditLogRecord] {
        try await client.listMcpAuditLogs(islandId: islandId, limit: limit)
    }

    public func validateThemePackJson(rawJson: String) async throws -> ThemePackValidationResult {
        try await client.validateThemePackJson(rawJson: rawJson)
    }

    public func importThemePack(rawJson: String, nowMs: Int64) async throws -> StoredThemePackRecord {
        try await client.importThemePack(rawJson: rawJson, nowMs: nowMs)
    }

    public func listThemePacks() async throws -> [StoredThemePackRecord] {
        try await client.listThemePacks()
    }

    public func deleteThemePack(packId: String) async throws -> Bool {
        try await client.deleteThemePack(packId: packId)
    }

    public func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord] {
        try await client.listEvolutionFrames(islandId: islandId)
    }

    public func extractDominantColor(rgba32x32: Data, defaultAccentHex: String, einkMode: Bool) async throws -> ExtractedPaletteRecord {
        try await client.extractDominantColor(rgba32x32: rgba32x32, defaultAccentHex: defaultAccentHex, einkMode: einkMode)
    }

    public func exportIslandToMarkdownFolder(islandId: String, entity: String, folderPath: String, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> HolmMarkdownSyncReport {
        try await client.exportIslandToMarkdownFolder(islandId: islandId, entity: entity, folderPath: folderPath, nowMs: nowMs)
    }

    public func syncIslandWithMarkdownFolder(islandId: String, entity: String, folderPath: String, policy: HolmMarkdownConflictPolicy, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> HolmMarkdownSyncReport {
        try await client.syncIslandWithMarkdownFolder(islandId: islandId, entity: entity, folderPath: folderPath, policy: policy, nowMs: nowMs)
    }

    public func previewDataToIsland(rawBytes: Data, format: HolmDropDataFormat, titleHint: String?, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000), tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())) async throws -> HolmDataToIslandDetailedPreview {
        try await client.previewDataToIsland(rawBytes: rawBytes, format: format, titleHint: titleHint, themeOverride: themeOverride, primitiveOverride: primitiveOverride, islandNameOverride: islandNameOverride, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    public func previewMarkdownFolderToIsland(folderPath: String, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000), tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())) async throws -> HolmDataToIslandDetailedPreview {
        try await client.previewMarkdownFolderToIsland(folderPath: folderPath, themeOverride: themeOverride, primitiveOverride: primitiveOverride, islandNameOverride: islandNameOverride, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    public func createIslandFromData(rawBytes: Data, format: HolmDropDataFormat, titleHint: String?, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000), tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())) async throws -> HolmDataToIslandCommitResult {
        try await client.createIslandFromData(rawBytes: rawBytes, format: format, titleHint: titleHint, themeOverride: themeOverride, primitiveOverride: primitiveOverride, islandNameOverride: islandNameOverride, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    public func createIslandFromMarkdownFolder(folderPath: String, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000), tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())) async throws -> HolmDataToIslandCommitResult {
        try await client.createIslandFromMarkdownFolder(folderPath: folderPath, themeOverride: themeOverride, primitiveOverride: primitiveOverride, islandNameOverride: islandNameOverride, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    public func applyLayoutTweak(islandId: String, viewId: String, action: DirectLayoutTweakAction, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000), tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())) async throws -> DirectLayoutTweakOutcome {
        try await client.applyLayoutTweak(islandId: islandId, viewId: viewId, action: action, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    public func forkIslandFromRevision(sourceIslandId: String, targetRevId: String, newIslandName: String?, copyRecords: Bool, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> ForkIslandResultModel {
        try await client.forkIslandFromRevision(sourceIslandId: sourceIslandId, targetRevId: targetRevId, newIslandName: newIslandName, copyRecords: copyRecords, nowMs: nowMs)
    }

    public func exportThemePackJson(packId: String) async throws -> String {
        try await client.exportThemePackJson(packId: packId)
    }

    public func applyThemePackToIsland(islandId: String, packId: String, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> RevisionInfo {
        try await client.applyThemePackToIsland(islandId: islandId, packId: packId, nowMs: nowMs)
    }

    public func clearIslandThemePack(islandId: String, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> RevisionInfo {
        try await client.clearIslandThemePack(islandId: islandId, nowMs: nowMs)
    }

    // MARK: - v1.0.0 Agent Entry Context & Sandbox Preview Forwarding

    public func buildSessionEntryContext(request: SessionEntryRequestModel) async throws -> SessionEntryContextPayload {
        try await client.buildSessionEntryContext(request: request)
    }

    public func renderAgentSandboxPreview(previewId: String, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ResolvedArena {
        try await client.renderAgentSandboxPreview(previewId: previewId, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    public func listTodaySpacePins() async throws -> [TodaySpacePinModel] {
        try await client.listTodaySpacePins()
    }

    public func upsertTodaySpacePin(
        islandId: String,
        sortOrder: Int64,
        tileSpan: String,
        showLiveVector: Bool
    ) async throws -> TodaySpacePinModel {
        try await client.upsertTodaySpacePin(
            islandId: islandId,
            sortOrder: sortOrder,
            tileSpan: tileSpan,
            showLiveVector: showLiveVector
        )
    }

    public func removeTodaySpacePin(islandId: String) async throws -> Bool {
        try await client.removeTodaySpacePin(islandId: islandId)
    }

    // MARK: - v0.5.0 Agent Loop Phase-0 Forwarding

    public func dispatchAgentTool(context: AgentToolContextModel, toolName: String, argsJson: String) async throws -> AgentToolOutputModel {
        try await client.dispatchAgentTool(context: context, toolName: toolName, argsJson: argsJson)
    }

    public func undoAgentAction(undoToken: String, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> Bool {
        try await client.undoAgentAction(undoToken: undoToken, nowMs: nowMs)
    }

    public func confirmAgentBatchMutation(previewId: String, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> String {
        try await client.confirmAgentBatchMutation(previewId: previewId, nowMs: nowMs)
    }

    public func confirmAgentSandboxPreview(previewId: String, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> AgentSandboxCommitResult {
        try await client.confirmAgentSandboxPreview(previewId: previewId, nowMs: nowMs)
    }

    public func discardAgentSandboxPreview(previewId: String) async throws -> Bool {
        try await client.discardAgentSandboxPreview(previewId: previewId)
    }

    public func confirmAgentExportHtml(previewId: String, targetPath: String, allowedRoots: [String], nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000), tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())) async throws -> String {
        try await client.confirmAgentExportHtml(previewId: previewId, targetPath: targetPath, allowedRoots: allowedRoots, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    public func confirmAgentSyncMarkdown(previewId: String, targetFolder: String, allowedRoots: [String], nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> String {
        try await client.confirmAgentSyncMarkdown(previewId: previewId, targetFolder: targetFolder, allowedRoots: allowedRoots, nowMs: nowMs)
    }

    public func createAgentSession(islandId: String?, title: String, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> AgentSessionModel {
        try await client.createAgentSession(islandId: islandId, title: title, nowMs: nowMs)
    }

    public func getActiveAgentSession(islandId: String?) async throws -> AgentSessionModel? {
        try await client.getActiveAgentSession(islandId: islandId)
    }

    public func listAgentSessions(islandId: String?, limit: UInt32 = 20) async throws -> [AgentSessionModel] {
        try await client.listAgentSessions(islandId: islandId, limit: limit)
    }

    public func deleteAgentSession(sessionId: String) async throws -> Bool {
        try await client.deleteAgentSession(sessionId: sessionId)
    }

    public func appendAgentMessage(sessionId: String, role: String, contentText: String, toolCallsJson: String? = nil, toolCallId: String? = nil, toolName: String? = nil, uiMetaJson: String? = nil, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> AgentMessageModel {
        try await client.appendAgentMessage(sessionId: sessionId, role: role, contentText: contentText, toolCallsJson: toolCallsJson, toolCallId: toolCallId, toolName: toolName, uiMetaJson: uiMetaJson, nowMs: nowMs)
    }

    public func listAgentMessages(sessionId: String) async throws -> [AgentMessageModel] {
        try await client.listAgentMessages(sessionId: sessionId)
    }

    public func listAgentTodos(statusFilter: String? = nil, islandId: String? = nil, limit: UInt32 = 30) async throws -> [AgentTodoModel] {
        try await client.listAgentTodos(statusFilter: statusFilter, islandId: islandId, limit: limit)
    }

    public func createAgentTodo(title: String, note: String? = nil, islandId: String? = nil, dueAtMs: Int64? = nil, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> AgentTodoModel {
        try await client.createAgentTodo(title: title, note: note, islandId: islandId, dueAtMs: dueAtMs, nowMs: nowMs)
    }

    public func updateAgentTodoStatus(todoId: String, status: String, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)) async throws -> Bool {
        try await client.updateAgentTodoStatus(todoId: todoId, status: status, nowMs: nowMs)
    }

    public func buildSmartFormPromptContext(islandId: String, entity: String, mode: SmartFormModeModel, userInput: String, currentValuesJson: String, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000), tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())) async throws -> String {
        try await client.buildSmartFormPromptContext(islandId: islandId, entity: entity, mode: mode, userInput: userInput, currentValuesJson: currentValuesJson, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    public func validateAndMergeSmartFormFill(islandId: String, entity: String, currentValuesJson: String, rawModelJson: String) async throws -> SmartFormFillResultModel {
        try await client.validateAndMergeSmartFormFill(islandId: islandId, entity: entity, currentValuesJson: currentValuesJson, rawModelJson: rawModelJson)
    }

    public func extractSmartFormOffline(islandId: String, entity: String, currentValuesJson: String, rawText: String, nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000), tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())) async throws -> SmartFormFillResultModel {
        try await client.extractSmartFormOffline(islandId: islandId, entity: entity, currentValuesJson: currentValuesJson, rawText: rawText, nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
    }

    // MARK: - v1.1.0 Bidirectional MCP Decision Panel Forwarding

    public func listPendingMcpPanelRequests(
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws -> [McpPanelRequestRecord] {
        try await client.listPendingMcpPanelRequests(nowMs: nowMs)
    }

    public func resolveMcpPanelRequest(
        requestId: String,
        status: String,
        responseJson: String? = nil,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws -> Bool {
        try await client.resolveMcpPanelRequest(
            requestId: requestId,
            status: status,
            responseJson: responseJson,
            nowMs: nowMs
        )
    }

    public func dismissAllExpiredMcpPanelRequests(
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async throws -> UInt32 {
        try await client.dismissAllExpiredMcpPanelRequests(nowMs: nowMs)
    }

    public func getContentChangeWatermark() async throws -> String {
        try await client.getContentChangeWatermark()
    }

    public func listRecentMcpPanelRequests(limit: Int = 100) async throws -> [McpPanelHistoryItem] {
        try await client.listRecentMcpPanelRequests(limit: limit)
    }

    private func allocateRequestSeq() -> UInt64 {
        let seq = nextRequestSeq
        nextRequestSeq += 1
        return seq
    }
}
