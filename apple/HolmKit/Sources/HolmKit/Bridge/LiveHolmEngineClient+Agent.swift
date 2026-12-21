import Foundation
import HolmCoreFFI

/// Bridges the v0.5.0 Agent Loop & SmartFormFill FFI methods on `LiveHolmEngineClient`.
///
/// All synchronous Rust / SQLite work executes on `LiveHolmEngineClient`'s cooperative actor
/// executor so callers on `@MainActor` only suspend.
extension LiveHolmEngineClient {
    public func dispatchAgentTool(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String
    ) async throws -> AgentToolOutputModel {
        let ffiCtx = Self.toFfiAgentToolContext(context)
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

    static func toFfiAgentToolContext(_ ctx: AgentToolContextModel) -> FfiAgentToolContext {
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
            platformUsesFilePicker: ctx.platformUsesFilePicker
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
}
