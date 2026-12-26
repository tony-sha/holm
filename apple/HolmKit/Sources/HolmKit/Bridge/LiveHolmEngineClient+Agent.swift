import Foundation
import HolmCoreFFI

/// Bridges the v0.5.0 Agent Loop & SmartFormFill FFI methods on `LiveHolmEngineClient`.
///
/// All synchronous Rust / SQLite work executes on `LiveHolmEngineClient`'s cooperative actor
/// executor so callers on `@MainActor` only suspend.
extension LiveHolmEngineClient: HolmSessionEntryContextProviding, HolmAgentTurnContextAwareDispatching {
    public func buildSessionEntryContext(request: SessionEntryRequestModel) async throws -> SessionEntryContextPayload {
        let ffiRequest = FfiSessionEntryRequest(
            mode: Self.toFfiSessionEntryMode(request.mode),
            activeIslandId: request.activeIslandId,
            focusedNodeId: request.focusedNodeId,
            focusedRecordId: request.focusedRecordId,
            focusedEntity: request.focusedEntity,
            focusedDisplayLabel: request.focusedDisplayLabel,
            includeMemories: request.includeMemories,
            locale: request.locale,
            nowMs: request.nowMs,
            tzOffsetSecs: request.tzOffsetSecs
        )
        do {
            return Self.mapSessionEntryContext(try engine.buildSessionEntryContext(req: ffiRequest))
        } catch {
            throw Self.mapError(error)
        }
    }

    public func renderAgentSandboxPreview(
        previewId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena {
        do {
            let arena = try engine.renderAgentSandboxPreview(
                previewId: previewId,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapResolvedArena(arena)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func dispatchAgentTool(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String
    ) async throws -> AgentToolOutputModel {
        try await dispatchAgentTool(
            context: context,
            toolName: toolName,
            argsJson: argsJson,
            userTurnText: nil,
            userTurnHasImage: false
        )
    }

    public func dispatchAgentTool(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String,
        userTurnText: String?,
        userTurnHasImage: Bool
    ) async throws -> AgentToolOutputModel {
        let ffiCtx = Self.toFfiAgentToolContext(
            context,
            userTurnText: userTurnText,
            userTurnHasImage: userTurnHasImage
        )
        do {
            let output = try engine.dispatchAgentTool(
                ctx: ffiCtx,
                toolName: toolName,
                argsJson: argsJson
            )
            return Self.mapAgentToolOutput(output)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func undoAgentAction(undoToken: String, nowMs: Int64) async throws -> Bool {
        do {
            return try engine.undoAgentAction(undoToken: undoToken, nowMs: nowMs)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func confirmAgentBatchMutation(previewId: String, nowMs: Int64) async throws -> String {
        do {
            return try engine.confirmAgentBatchMutation(previewId: previewId, nowMs: nowMs)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func confirmAgentSandboxPreview(
        previewId: String,
        nowMs: Int64
    ) async throws -> AgentSandboxCommitResult {
        do {
            let res = try engine.confirmAgentSandboxPreview(previewId: previewId, nowMs: nowMs)
            return AgentSandboxCommitResult(
                islandId: res.islandId,
                revId: res.revId,
                schemaRev: res.schemaRev,
                summary: res.summary,
                isCreate: res.isCreate
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func discardAgentSandboxPreview(previewId: String) async throws -> Bool {
        do {
            return try engine.discardAgentSandboxPreview(previewId: previewId)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func confirmAgentExportHtml(
        previewId: String,
        targetPath: String,
        allowedRoots: [String],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> String {
        do {
            return try engine.confirmAgentExportHtml(
                previewId: previewId,
                targetPath: targetPath,
                allowedRoots: allowedRoots,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func confirmAgentSyncMarkdown(
        previewId: String,
        targetFolder: String,
        allowedRoots: [String],
        nowMs: Int64
    ) async throws -> String {
        do {
            return try engine.confirmAgentSyncMarkdown(
                previewId: previewId,
                targetFolder: targetFolder,
                allowedRoots: allowedRoots,
                nowMs: nowMs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func createAgentSession(
        islandId: String?,
        title: String,
        nowMs: Int64
    ) async throws -> AgentSessionModel {
        do {
            let session = try engine.createAgentSession(
                islandId: islandId,
                title: title,
                nowMs: nowMs
            )
            return Self.mapAgentSession(session)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func getActiveAgentSession(islandId: String?) async throws -> AgentSessionModel? {
        do {
            return try engine.getActiveAgentSession(islandId: islandId).map(Self.mapAgentSession)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listAgentSessions(islandId: String?, limit: UInt32) async throws -> [AgentSessionModel] {
        do {
            return try engine.listAgentSessions(islandId: islandId, limit: limit).map(Self.mapAgentSession)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func deleteAgentSession(sessionId: String) async throws -> Bool {
        do {
            return try engine.deleteAgentSession(sessionId: sessionId)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func appendAgentMessage(
        sessionId: String,
        role: String,
        contentText: String,
        toolCallsJson: String?,
        toolCallId: String?,
        toolName: String?,
        uiMetaJson: String?,
        nowMs: Int64
    ) async throws -> AgentMessageModel {
        do {
            let msg = try engine.appendAgentMessage(
                sessionId: sessionId,
                role: role,
                contentText: contentText,
                toolCallsJson: toolCallsJson,
                toolCallId: toolCallId,
                toolName: toolName,
                uiMetaJson: uiMetaJson,
                nowMs: nowMs
            )
            return Self.mapAgentMessage(msg)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listAgentMessages(sessionId: String) async throws -> [AgentMessageModel] {
        do {
            return try engine.listAgentMessages(sessionId: sessionId).map(Self.mapAgentMessage)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listAgentTodos(
        statusFilter: String?,
        islandId: String?,
        limit: UInt32
    ) async throws -> [AgentTodoModel] {
        do {
            return try engine.listAgentTodos(
                statusFilter: statusFilter,
                islandId: islandId,
                limit: limit
            ).map(Self.mapAgentTodo)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func createAgentTodo(
        title: String,
        note: String?,
        islandId: String?,
        dueAtMs: Int64?,
        nowMs: Int64
    ) async throws -> AgentTodoModel {
        do {
            let todo = try engine.createAgentTodo(
                title: title,
                note: note,
                islandId: islandId,
                dueAtMs: dueAtMs,
                nowMs: nowMs
            )
            return Self.mapAgentTodo(todo)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func updateAgentTodoStatus(
        todoId: String,
        status: String,
        nowMs: Int64
    ) async throws -> Bool {
        do {
            return try engine.updateAgentTodoStatus(
                todoId: todoId,
                status: status,
                nowMs: nowMs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func buildSmartFormPromptContext(
        islandId: String,
        entity: String,
        mode: SmartFormModeModel,
        userInput: String,
        currentValuesJson: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> String {
        do {
            return try engine.buildSmartFormPromptContext(
                islandId: islandId,
                entity: entity,
                mode: Self.toFfiSmartFormMode(mode),
                userInput: userInput,
                currentValuesJson: currentValuesJson,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func validateAndMergeSmartFormFill(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawModelJson: String
    ) async throws -> SmartFormFillResultModel {
        do {
            let res = try engine.validateAndMergeSmartFormFill(
                islandId: islandId,
                entity: entity,
                currentValuesJson: currentValuesJson,
                rawModelJson: rawModelJson
            )
            return Self.mapSmartFormFillResult(res)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func extractSmartFormOffline(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> SmartFormFillResultModel {
        do {
            let res = try engine.extractSmartFormOffline(
                islandId: islandId,
                entity: entity,
                currentValuesJson: currentValuesJson,
                rawText: rawText,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapSmartFormFillResult(res)
        } catch {
            throw Self.mapError(error)
        }
    }

    // MARK: - FFI <-> Swift Agent DTO Mapping

    static func toFfiAgentToolContext(
        _ ctx: AgentToolContextModel,
        userTurnText: String? = nil,
        userTurnHasImage: Bool = false
    ) -> FfiAgentToolContext {
        FfiAgentToolContext(
            activeIslandId: ctx.activeIslandId,
            focusedNodeId: ctx.focusedNodeId,
            focusedRecordId: ctx.focusedRecordId,
            attachedImageRef: ctx.attachedImageRef,
            allowedExportRoots: ctx.allowedExportRoots,
            sessionId: ctx.sessionId,
            nowMs: ctx.nowMs,
            tzOffsetSecs: ctx.tzOffsetSecs,
            locale: ctx.locale,
            runMutationCount: ctx.runMutationCount,
            platformUsesFilePicker: ctx.platformUsesFilePicker,
            userTurnText: userTurnText,
            userTurnHasImage: userTurnHasImage
        )
    }

    static func toFfiSessionEntryMode(_ mode: SessionEntryMode) -> FfiSessionEntryMode {
        switch mode {
        case .talkBar: return .talkBar
        case .createIsland: return .createIsland
        case .shapeIsland: return .shapeIsland
        case .shapeNode: return .shapeNode
        case .recordFocus: return .recordFocus
        }
    }

    static func fromFfiSessionEntryMode(_ mode: FfiSessionEntryMode) -> SessionEntryMode {
        switch mode {
        case .talkBar: return .talkBar
        case .createIsland: return .createIsland
        case .shapeIsland: return .shapeIsland
        case .shapeNode: return .shapeNode
        case .recordFocus: return .recordFocus
        }
    }

    static func mapSessionEntryContext(_ ctx: FfiSessionEntryContext) -> SessionEntryContextPayload {
        SessionEntryContextPayload(
            mode: fromFfiSessionEntryMode(ctx.mode),
            contextEnvelope: ctx.contextEnvelope,
            allowedToolNames: ctx.allowedToolNames,
            injectedMemories: ctx.injectedMemories.map { mem in
                InjectedMemoryRef(memoryId: mem.memoryId, category: mem.category, content: mem.content)
            },
            activeIslandName: ctx.activeIslandName,
            estimatedTokens: ctx.estimatedTokens
        )
    }

    static func mapAgentToolSideEffect(_ value: FfiAgentToolSideEffect) -> AgentToolSideEffectModel {
        switch value {
        case .read: .read
        case .writeUndoable: .writeUndoable
        case .sandboxPreview: .sandboxPreview
        case .batchConfirm: .batchConfirm
        }
    }

    static func mapAgentToolOutput(_ out: FfiAgentToolOutput) -> AgentToolOutputModel {
        AgentToolOutputModel(
            ok: out.ok,
            toolName: out.toolName,
            sideEffect: mapAgentToolSideEffect(out.sideEffect),
            payloadJson: out.payloadJson,
            undoToken: out.undoToken,
            previewId: out.previewId,
            errorCode: out.errorCode
        )
    }

    static func mapAgentSession(_ s: FfiAgentSession) -> AgentSessionModel {
        AgentSessionModel(
            sessionId: s.sessionId,
            islandId: s.islandId,
            title: s.title,
            compactSummary: s.compactSummary,
            isActive: s.isActive,
            createdAt: s.createdAt,
            updatedAt: s.updatedAt
        )
    }

    static func mapAgentMessage(_ m: FfiAgentMessage) -> AgentMessageModel {
        AgentMessageModel(
            messageId: m.messageId,
            sessionId: m.sessionId,
            seq: m.seq,
            role: m.role,
            contentText: m.contentText,
            toolCallsJson: m.toolCallsJson,
            toolCallId: m.toolCallId,
            toolName: m.toolName,
            uiMetaJson: m.uiMetaJson,
            isCompacted: m.isCompacted,
            createdAt: m.createdAt
        )
    }

    static func mapAgentTodo(_ t: FfiAgentTodo) -> AgentTodoModel {
        AgentTodoModel(
            todoId: t.todoId,
            title: t.title,
            note: t.note,
            islandId: t.islandId,
            dueAtMs: t.dueAtMs,
            status: t.status,
            createdAt: t.createdAt,
            updatedAt: t.updatedAt,
            completedAt: t.completedAt
        )
    }

    static func toFfiSmartFormMode(_ mode: SmartFormModeModel) -> FfiSmartFormMode {
        switch mode {
        case .fromText: .fromText
        case .completeEmpty: .completeEmpty
        case .fromImage: .fromImage
        }
    }

    static func mapSmartFormFillResult(_ res: FfiSmartFormFillResult) -> SmartFormFillResultModel {
        SmartFormFillResultModel(
            resultJson: res.resultJson,
            diagnostics: res.diagnostics,
            isOfflineFallback: res.isOfflineFallback
        )
    }

    public func listAgentRoutines(
        islandId: String? = nil,
        enabledOnly: Bool = false
    ) async throws -> [AgentRoutineModel] {
        do {
            return try engine.listAgentRoutines(islandId: islandId, enabledOnly: enabledOnly).map {
                AgentRoutineModel(
                    routineId: $0.routineId,
                    islandId: $0.islandId,
                    title: $0.title,
                    promptText: $0.promptText,
                    triggerKind: $0.triggerKind,
                    triggerJson: $0.triggerJson,
                    cooldownBucket: $0.cooldownBucket,
                    lastFiredKey: $0.lastFiredKey,
                    enabled: $0.enabled,
                    readOnly: $0.readOnly,
                    createdAt: $0.createdAt,
                    updatedAt: $0.updatedAt
                )
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func upsertAgentRoutine(_ input: UpsertAgentRoutineInput) async throws -> AgentRoutineModel {
        do {
            let row = try engine.upsertAgentRoutine(
                input: FfiUpsertAgentRoutineInput(
                    routineId: input.routineId,
                    islandId: input.islandId,
                    title: input.title,
                    promptText: input.promptText,
                    triggerKind: input.triggerKind,
                    triggerJson: input.triggerJson,
                    cooldownBucket: input.cooldownBucket,
                    enabled: input.enabled
                )
            )
            return AgentRoutineModel(
                routineId: row.routineId,
                islandId: row.islandId,
                title: row.title,
                promptText: row.promptText,
                triggerKind: row.triggerKind,
                triggerJson: row.triggerJson,
                cooldownBucket: row.cooldownBucket,
                lastFiredKey: row.lastFiredKey,
                enabled: row.enabled,
                readOnly: row.readOnly,
                createdAt: row.createdAt,
                updatedAt: row.updatedAt
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func setAgentRoutineEnabled(routineId: String, enabled: Bool) async throws -> Bool {
        do {
            return try engine.setAgentRoutineEnabled(routineId: routineId, enabled: enabled)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func deleteAgentRoutine(routineId: String) async throws -> Bool {
        do {
            return try engine.deleteAgentRoutine(routineId: routineId)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func listAgentRoutineRuns(
        status: String? = nil,
        limit: UInt32 = 50
    ) async throws -> [AgentRoutineRunModel] {
        do {
            return try engine.listAgentRoutineRuns(status: status, limit: limit).map(Self.mapRoutineRun)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func updateAgentRoutineRunStatus(runId: String, status: String) async throws -> Bool {
        do {
            return try engine.updateAgentRoutineRunStatus(runId: runId, status: status)
        } catch {
            throw Self.mapError(error)
        }
    }

    /// Evaluates due one-shot routines (including `decision_journal` follow-up check-ins) locally
    /// via the Rust core with strict read-only record checks and `once` / `once:s<n>` deduplication.
    public func evaluateDueRoutines(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        locale: String
    ) async throws -> [AgentRoutineRunModel] {
        do {
            return try engine.evaluateDueRoutines(
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                locale: locale
            ).map(Self.mapRoutineRun)
        } catch {
            throw Self.mapError(error)
        }
    }

    private static func mapRoutineRun(_ row: FfiAgentRoutineRun) -> AgentRoutineRunModel {
        AgentRoutineRunModel(
            runId: row.runId,
            routineId: row.routineId,
            islandId: row.islandId,
            dedupKey: row.dedupKey,
            status: row.status,
            title: row.title,
            summaryMarkdown: row.summaryMarkdown,
            widgetJson: row.widgetJson,
            engineMode: row.engineMode,
            createdAt: row.createdAt
        )
    }

    public func listTodaySpacePins() async throws -> [TodaySpacePinModel] {
        do {
            return try engine.listTodaySpacePins().map {
                TodaySpacePinModel(
                    islandId: $0.islandId,
                    sortOrder: $0.sortOrder,
                    tileSpan: $0.tileSpan,
                    showLiveVector: $0.showLiveVector,
                    pinnedAt: $0.pinnedAt
                )
            }
        } catch {
            throw Self.mapError(error)
        }
    }

    public func upsertTodaySpacePin(
        islandId: String,
        sortOrder: Int64,
        tileSpan: String,
        showLiveVector: Bool
    ) async throws -> TodaySpacePinModel {
        do {
            let row = try engine.upsertTodaySpacePin(
                islandId: islandId,
                sortOrder: sortOrder,
                tileSpan: tileSpan,
                showLiveVector: showLiveVector
            )
            return TodaySpacePinModel(
                islandId: row.islandId,
                sortOrder: row.sortOrder,
                tileSpan: row.tileSpan,
                showLiveVector: row.showLiveVector,
                pinnedAt: row.pinnedAt
            )
        } catch {
            throw Self.mapError(error)
        }
    }

    public func removeTodaySpacePin(islandId: String) async throws -> Bool {
        do {
            return try engine.removeTodaySpacePin(islandId: islandId)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func dispatchReadonlyRoutineToolCall(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String
    ) async throws -> AgentToolOutputModel {
        let ffiCtx = Self.toFfiAgentToolContext(context)
        do {
            let output = try engine.dispatchReadonlyRoutineToolCall(
                ctx: ffiCtx,
                toolName: toolName,
                argsJson: argsJson
            )
            return Self.mapAgentToolOutput(output)
        } catch {
            throw Self.mapError(error)
        }
    }

    public func preparePinMiniWidget(
        islandId: String,
        payloadJson: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> AgentToolOutputModel {
        do {
            let output = try engine.preparePinMiniWidget(
                islandId: islandId,
                payloadJson: payloadJson,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return Self.mapAgentToolOutput(output)
        } catch {
            throw Self.mapError(error)
        }
    }
}
