import Foundation

/// Pure native Pi-style infinite tool loop controller for Holm v0.5.0 (`HolmAgentCore`).
///
/// Design invariants:
/// - Zero Node.js, zero `pi --mode rpc`, zero hard 6-turn ceiling (`maxTurns = 30` safety valve, extendable by +15).
/// - Supports live `steer(text:)` injection before the next turn and instant `stop()` cancellation.
/// - Stall circuit breaker pauses safely after 3 identical consecutive `(toolName, errorFingerprint)` failures.
/// - 60% context-window zero-cost local compaction preserving `tool_calls` <-> `tool` pairing.
/// - Dual protocol: native OpenAI/Anthropic/Gemini `tool_calls` SSE + automatic JSON Protocol fallback
///   with side-effect replay protection.
/// - Graceful degradation for text-only models rejecting images (keeps local pending attachment)
///   and offline/unconfigured mode (no red-box errors).
/// - Persists sessions & messages to SQLite v7 with zero raw bytes or base64 in `ui_meta_json`.
public actor HolmAgentSession {
    public static let defaultMaxTurns: Int = 30
    public static let defaultExtendTurns: Int = 15
    public static let defaultStallThreshold: Int = 3

    private let engine: any HolmEngineClient
    private let transport: any AgentTransporting
    private let maxTurns: Int
    private let stallThreshold: Int
    private let keepRecentMessages: Int
    private let nowMsProvider: @Sendable () -> Int64
    private let tzOffsetProvider: @Sendable () -> Int32

    private var activeSession: AgentSessionModel?
    private var conversation: [AgentChatMessage] = []
    private var steeringQueue: [String] = []
    private var activeRunTask: Task<Void, Never>?
    private var activeRunId: UUID?
    private var stopRequested: Bool = false
    private var turnLimit: Int
    private var pendingAttachmentId: String?

    public init(
        engine: any HolmEngineClient,
        transport: any AgentTransporting,
        maxTurns: Int = HolmAgentSession.defaultMaxTurns,
        stallThreshold: Int = HolmAgentSession.defaultStallThreshold,
        keepRecentMessages: Int = AgentContextCompactor.defaultKeepRecentCount,
        nowMsProvider: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) },
        tzOffsetProvider: @escaping @Sendable () -> Int32 = { Int32(TimeZone.current.secondsFromGMT()) }
    ) {
        self.engine = engine
        self.transport = transport
        self.maxTurns = max(1, maxTurns)
        self.turnLimit = max(1, maxTurns)
        self.stallThreshold = max(1, stallThreshold)
        self.keepRecentMessages = max(2, keepRecentMessages)
        self.nowMsProvider = nowMsProvider
        self.tzOffsetProvider = tzOffsetProvider
    }

    // MARK: - Observable State Snapshots

    public var currentSessionId: String? { activeSession?.sessionId }
    public var currentIslandId: String? { activeSession?.islandId }
    public var isRunning: Bool { activeRunTask != nil }
    public var activePendingAttachmentId: String? { pendingAttachmentId }
    public var messageHistory: [AgentChatMessage] { conversation }

    // MARK: - Session Persistence (SQLite v7)

    @discardableResult
    public func startNewSession(
        islandId: String?,
        title: String = "新对话"
    ) async -> AgentSessionModel? {
        stop()
        conversation = []
        steeringQueue = []
        pendingAttachmentId = nil
        turnLimit = maxTurns
        let created = try? await engine.createAgentSession(
            islandId: islandId,
            title: title,
            nowMs: nowMsProvider()
        )
        activeSession = created
        return created
    }

    /// Restores the active session and message history for the given island (or global `nil`).
    @discardableResult
    public func restoreSession(islandId: String?) async -> (session: AgentSessionModel?, messages: [AgentMessageModel]) {
        guard let session = try? await engine.getActiveAgentSession(islandId: islandId) else {
            activeSession = nil
            conversation = []
            return (nil, [])
        }
        activeSession = session
        let rows = (try? await engine.listAgentMessages(sessionId: session.sessionId)) ?? []
        conversation = rows.compactMap(Self.chatMessage(from:))
        return (session, rows)
    }

    // MARK: - Steering, Stop & Turn Limit Extension

    /// Queues a live steering message injected seamlessly before the next turn begins.
    public func steer(text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        steeringQueue.append(trimmed)
    }

    /// Immediately cancels any in-flight HTTP/SSE request while preserving already-completed results.
    public func stop() {
        stopRequested = true
        activeRunId = nil
        activeRunTask?.cancel()
        activeRunTask = nil
    }

    /// Extends the `maxTurns` safety valve (default +15 turns) when paused at the turn limit.
    public func continueFromTurnLimit(extraTurns: Int = HolmAgentSession.defaultExtendTurns) {
        turnLimit += max(1, extraTurns)
    }

    /// Clears the pending local attachment reference after binding or user dismissal.
    public func clearPendingAttachment() {
        pendingAttachmentId = nil
    }

    /// Validates and stages an inline mini-widget pin preview directly through Rust FFI
    /// `prepare_pin_mini_widget` (Gate 1–4 + `dry_run_preview`), returning the real `previewId`
    /// ready for `confirm_agent_sandbox_preview`. Zero silent writes.
    public func preparePinMiniWidgetViaEngine(
        islandId: String,
        payload: MiniWidgetPayload,
        locale: String = "zh-Hans"
    ) async throws -> PinMiniWidgetSandboxPreview {
        let trimmedIsland = islandId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedIsland.isEmpty, payload.isSafe() else {
            throw MiniWidgetPinError.unsafePayload
        }
        guard payload.targetIslandId == trimmedIsland else {
            throw MiniWidgetPinError.islandMismatch(
                expected: payload.targetIslandId,
                actual: trimmedIsland
            )
        }
        guard let payloadJson = payload.canonicalJson() else {
            throw MiniWidgetPinError.encodingFailed
        }
        let output = try await engine.preparePinMiniWidget(
            islandId: trimmedIsland,
            payloadJson: payloadJson,
            nowMs: nowMsProvider(),
            tzOffsetSecs: tzOffsetProvider()
        )
        guard output.ok, let previewId = output.previewId, !previewId.isEmpty else {
            throw HolmEngineError.coreFailure(
                output.errorCode ?? "pin_mini_widget_rejected"
            )
        }
        let summary = locale.lowercased().hasPrefix("en")
            ? "Pin \"\(payload.title)\" to home"
            : "钉到首页：\(payload.title)"
        return PinMiniWidgetSandboxPreview(
            previewId: previewId,
            islandId: trimmedIsland,
            summary: summary,
            patchBundleJson: output.payloadJson,
            operationNames: payload.suggestedQueryId != nil ? ["query.upsert", "ui.insert_node"] : ["ui.insert_node"]
        )
    }

    /// Builds a deterministic `PatchOp::UiInsertNode` sandbox preview to pin an inline mini-widget
    /// onto an island's home view. Zero silent writes — human confirmation applies it in `✨ 塑岛`.
    public nonisolated func preparePinMiniWidget(
        islandId: String,
        payload: MiniWidgetPayload,
        locale: String = "zh-Hans"
    ) throws -> PinMiniWidgetSandboxPreview {
        try MiniWidgetPinBuilder.preparePinMiniWidget(
            islandId: islandId,
            payload: payload,
            locale: locale
        )
    }

    // MARK: - Main Event Stream Execution

    public func run(
        userText: String,
        context: AgentRunContext,
        attachedImage: ResizedAgentImage? = nil,
        pendingAttachmentId: String? = nil
    ) -> AsyncStream<AgentEvent> {
        let (stream, continuation) = AsyncStream<AgentEvent>.makeStream()
        let runId = UUID()
        activeRunId = runId
        stopRequested = false

        if let pendingAttachmentId, LocalMediaProcessor.isValidAttachmentId(pendingAttachmentId) {
            self.pendingAttachmentId = pendingAttachmentId
        }

        let previousTask = activeRunTask
        previousTask?.cancel()

        let task = Task { [weak self] in
            await self?.executeLoop(
                runId: runId,
                userText: userText,
                context: context,
                attachedImage: attachedImage,
                continuation: continuation
            )
            continuation.finish()
        }
        activeRunTask = task
        return stream
    }

    /// Convenience helper for callers/tests wanting the full ordered event array.
    public func runAndCollect(
        userText: String,
        context: AgentRunContext,
        attachedImage: ResizedAgentImage? = nil,
        pendingAttachmentId: String? = nil
    ) async -> [AgentEvent] {
        var events: [AgentEvent] = []
        for await event in run(
            userText: userText,
            context: context,
            attachedImage: attachedImage,
            pendingAttachmentId: pendingAttachmentId
        ) {
            events.append(event)
        }
        return events
    }

    // MARK: - SmartFormFill Orchestration (Design v3 §3.6 & P2-8)

    /// Builds minimal form context, calls the configured model (with optional image resize + EXIF strip),
    /// validates via Rust `validateAndMergeSmartFormFill`, and runs at most 1 self-heal retry if
    /// Rust returns non-empty `diagnostics`. Gracefully falls back offline when unconfigured/unreachable.
    public func smartFillForm(
        islandId: String,
        entity: String,
        mode: SmartFormModeModel,
        prompt: String,
        currentValuesJson: String,
        imageData: Data? = nil,
        onlyEmptyFields: Bool = false
    ) async -> SmartFormFillOutput {
        let effectiveMode: SmartFormModeModel = onlyEmptyFields ? .completeEmpty : mode
        let nowMs = nowMsProvider()
        let tzOffset = tzOffsetProvider()

        var resizedImage: ResizedAgentImage?
        if let imageData, !imageData.isEmpty {
            resizedImage = try? AgentImageResizer.resize(rawData: imageData, includeVisionDataURL: true)
        }

        guard transport.isConfigured else {
            return await runOfflineSmartFormFallback(
                islandId: islandId,
                entity: entity,
                currentValuesJson: currentValuesJson,
                rawText: prompt,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset
            )
        }

        let contextJson: String
        do {
            contextJson = try await engine.buildSmartFormPromptContext(
                islandId: islandId,
                entity: entity,
                mode: effectiveMode,
                userInput: prompt,
                currentValuesJson: currentValuesJson,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset
            )
        } catch {
            return await runOfflineSmartFormFallback(
                islandId: islandId,
                entity: entity,
                currentValuesJson: currentValuesJson,
                rawText: prompt,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset
            )
        }

        let systemPrompt = """
        You are a concise form-filling helper. Return ONLY valid JSON matching:
        {"fields":{...},"estimated":[...],"notes":{...},"quick_adjustments":[{"field":"...","label":"...","value":...}]}
        Never overwrite non-empty current_values. Mark inferred or common-sense values in "estimated" with brief reasons in "notes".
        """

        var strippedImagesNotice: String?
        let includeImage = transport.supportsVision && (resizedImage?.visionDataURL != nil)
        if resizedImage != nil && !transport.supportsVision {
            strippedImagesNotice = AgentStatusCopy.textOnlyImageFallbackNotice()
        }

        let initialResponse: String
        do {
            initialResponse = try await requestSmartFormJson(
                systemPrompt: systemPrompt,
                userPrompt: contextJson,
                imageDataUrl: includeImage ? resizedImage?.visionDataURL : nil,
                strippedImagesNotice: &strippedImagesNotice
            )
        } catch {
            return await runOfflineSmartFormFallback(
                islandId: islandId,
                entity: entity,
                currentValuesJson: currentValuesJson,
                rawText: prompt,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset,
                strippedImagesNotice: strippedImagesNotice
            )
        }

        let cleanedFirst = Self.extractJsonText(from: initialResponse)
        var validated: SmartFormFillResultModel
        do {
            validated = try await engine.validateAndMergeSmartFormFill(
                islandId: islandId,
                entity: entity,
                currentValuesJson: currentValuesJson,
                rawModelJson: cleanedFirst
            )
        } catch {
            return await runOfflineSmartFormFallback(
                islandId: islandId,
                entity: entity,
                currentValuesJson: currentValuesJson,
                rawText: prompt,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset,
                strippedImagesNotice: strippedImagesNotice
            )
        }

        // Design v3 P2-8: At most 1 directed self-heal retry when Rust returns diagnostics.
        if !validated.diagnostics.isEmpty {
            let healPrompt = """
            \(contextJson)

            Previous output had validation issues:
            \(validated.diagnostics.joined(separator: "\n"))
            Please return corrected JSON ONLY, keeping valid fields and fixing or omitting invalid ones.
            """
            if let retryRaw = try? await requestSmartFormJson(
                systemPrompt: systemPrompt,
                userPrompt: healPrompt,
                imageDataUrl: nil,
                strippedImagesNotice: &strippedImagesNotice
            ) {
                let cleanedRetry = Self.extractJsonText(from: retryRaw)
                if let retried = try? await engine.validateAndMergeSmartFormFill(
                    islandId: islandId,
                    entity: entity,
                    currentValuesJson: currentValuesJson,
                    rawModelJson: cleanedRetry
                ) {
                    validated = retried
                }
            }
        }

        return SmartFormFillOutput.decode(
            from: validated,
            strippedImagesNotice: strippedImagesNotice
        )
    }

    /// Ergonomic overload accepting `[String: HolmValue]` for WS-3 `SmartFormFillBar`.
    public func smartFillForm(
        islandId: String,
        formViewId: String,
        prompt: String,
        currentValues: [String: HolmValue],
        imageData: Data? = nil,
        onlyEmptyFields: Bool = false
    ) async -> SmartFormFillOutput {
        let mode: SmartFormModeModel = onlyEmptyFields
            ? .completeEmpty
            : (imageData != nil ? .fromImage : .fromText)
        let currentJson = SmartFormFillOutput.encodeValuesJson(currentValues)
        return await smartFillForm(
            islandId: islandId,
            entity: formViewId,
            mode: mode,
            prompt: prompt,
            currentValuesJson: currentJson,
            imageData: imageData,
            onlyEmptyFields: onlyEmptyFields
        )
    }

    // MARK: - Loop Implementation

    private func executeLoop(
        runId: UUID,
        userText: String,
        context: AgentRunContext,
        attachedImage: ResizedAgentImage?,
        continuation: AsyncStream<AgentEvent>.Continuation
    ) async {
        defer {
            // Only clear shared run handles if this task still owns the active run (P1-8).
            if activeRunId == runId {
                activeRunId = nil
                activeRunTask = nil
                stopRequested = false
            }
        }

        // Offline / unconfigured smooth degradation (zero red-box errors).
        guard transport.isConfigured else {
            let notice = AgentStatusCopy.offlineFallbackNotice(locale: context.locale)
            continuation.yield(.notice(humanMessage: notice))
            let fallbackText = await handleOfflineTalk(userText: userText, islandId: context.activeIslandId, locale: context.locale)
            continuation.yield(.agentEnd(reason: .offlineFallback(message: notice), finalText: fallbackText))
            return
        }

        let session = await ensureActiveSession(islandId: context.activeIslandId, firstPrompt: userText)
        let sessionId = session?.sessionId ?? "ephemeral_\(UUID().uuidString.prefix(8))"
        continuation.yield(.agentStart(sessionId: sessionId, turnBudget: turnLimit))

        var useJsonProtocol = context.forceJsonProtocol || transport.forceJsonProtocol
        var stripImages = !transport.supportsVision || !context.supportsVision
        var didEmitImageStripNotice = false

        let rawImageDataUrl = attachedImage?.visionDataURL
        let messageImageUrl: String?
        if rawImageDataUrl != nil && stripImages {
            messageImageUrl = nil
            didEmitImageStripNotice = true
            continuation.yield(.notice(humanMessage: AgentStatusCopy.textOnlyImageFallbackNotice(locale: context.locale)))
        } else {
            messageImageUrl = rawImageDataUrl
        }

        let userMeta = AgentUiMeta(
            attachmentIds: pendingAttachmentId.map { [$0] },
            focusedNodeId: context.focusedNodeId,
            focusedRecordId: context.focusedRecordId
        ).sanitizedJson()

        let userMessage = AgentChatMessage(
            role: .user,
            contentText: userText,
            imageDataUrl: messageImageUrl
        )
        conversation.append(userMessage)
        await persistMessage(
            sessionId: session?.sessionId,
            role: "user",
            contentText: userText,
            uiMetaJson: userMeta
        )

        var stallDetector = StallDetector(threshold: stallThreshold)
        var runMutationCount: UInt32 = 0
        var turn = 0
        var jsonFormatRetriesThisTurn = 0
        var executedWriteSignaturesThisTurn = Set<String>()
        var executedWriteNamesThisTurn: [String] = []
        var baseSystemPrompt = transport.systemPrompt()

        if let focusSummary = Self.formatFocusHint(context: context) {
            baseSystemPrompt += "\n\n\(focusSummary)"
        }

        while turn < turnLimit {
            if Task.isCancelled || stopRequested {
                continuation.yield(.agentEnd(reason: .cancelled, finalText: ""))
                return
            }

            // Inject any queued steering instructions seamlessly before the next turn.
            if !steeringQueue.isEmpty {
                let pendingSteers = steeringQueue
                steeringQueue.removeAll()
                for steerText in pendingSteers {
                    let steerMsg = AgentChatMessage(role: .user, contentText: steerText)
                    conversation.append(steerMsg)
                    await persistMessage(
                        sessionId: session?.sessionId,
                        role: "user",
                        contentText: steerText,
                        uiMetaJson: AgentUiMeta(kind: "steering").sanitizedJson()
                    )
                }
            }

            // Build prompt + tools list for native vs JSON Protocol mode.
            let effectiveSystemPrompt: String
            let toolsJson: String?
            if useJsonProtocol {
                let menu = transport.compactToolsMenu(profile: context.toolProfile)
                effectiveSystemPrompt = """
                \(baseSystemPrompt)

                ## JSON Tool Protocol
                Respond with ONLY one JSON object per turn:
                - Single call: {"action":"tool_call","tool":"<name>","args":{...}}
                - Multiple calls (max 5): {"action":"tool_calls","calls":[{"id":"...","tool":"<name>","args":{...}}]}
                - Final reply: {"action":"final","reply":"..."}

                Available tools:
                \(menu)
                """
                toolsJson = nil
            } else {
                effectiveSystemPrompt = baseSystemPrompt
                toolsJson = transport.toolSchemasJson(profile: context.toolProfile)
            }

            // 60% context-window zero-cost local compaction.
            let compacted = AgentContextCompactor.compact(
                systemPrompt: effectiveSystemPrompt,
                messages: conversation,
                contextWindowTokens: context.contextWindowTokens,
                keepRecentCount: keepRecentMessages
            )
            if compacted.didCompact {
                conversation = compacted.messages
                continuation.yield(
                    .compactionApplied(
                        savedTokens: compacted.savedTokens,
                        humanNotice: AgentStatusCopy.compactionNotice(locale: context.locale)
                    )
                )
            }

            let requestMessages = stripImages ? conversation.map { $0.withoutImage() } : conversation
            let reqParams = AgentChatRequestParams(
                systemPrompt: effectiveSystemPrompt,
                messages: requestMessages,
                toolsJson: toolsJson,
                stream: context.stream,
                temperature: context.temperature
            )

            continuation.yield(.turnStart(turnIndex: turn))

            let response: AgentChatResponse
            do {
                response = try await transport.send(request: reqParams) { delta in
                    if !delta.isEmpty {
                        continuation.yield(.textDelta(delta))
                    }
                }
            } catch let error as AgentTransportError {
                if error.isCancelled || Task.isCancelled || stopRequested {
                    continuation.yield(.agentEnd(reason: .cancelled, finalText: ""))
                    return
                }
                if !stripImages,
                   requestMessages.contains(where: { $0.imageDataUrl != nil }),
                   transport.shouldStripImagesOnError(httpStatus: error.httpStatus, rawBody: error.rawBody)
                {
                    stripImages = true
                    conversation = conversation.map { $0.withoutImage() }
                    if !didEmitImageStripNotice {
                        didEmitImageStripNotice = true
                        continuation.yield(.notice(humanMessage: AgentStatusCopy.textOnlyImageFallbackNotice(locale: context.locale)))
                    }
                    continue
                }
                if !useJsonProtocol,
                   transport.shouldFallbackToJsonProtocol(httpStatus: error.httpStatus, rawBody: error.rawBody)
                {
                    useJsonProtocol = true
                    continue
                }
                continuation.yield(.agentEnd(reason: .error(message: error.mapped.message), finalText: ""))
                return
            } catch is CancellationError {
                continuation.yield(.agentEnd(reason: .cancelled, finalText: ""))
                return
            } catch {
                if Task.isCancelled || stopRequested {
                    continuation.yield(.agentEnd(reason: .cancelled, finalText: ""))
                    return
                }
                continuation.yield(.agentEnd(reason: .error(message: error.localizedDescription), finalText: ""))
                return
            }

            if Task.isCancelled || stopRequested {
                continuation.yield(.agentEnd(reason: .cancelled, finalText: ""))
                return
            }

            // Detect HTTP 200 empty tool_calls containing a JSON Protocol envelope.
            if !useJsonProtocol,
               response.toolCalls.isEmpty,
               JsonProtocolCodec.looksLikeJsonEnvelope(response.text)
            {
                useJsonProtocol = true
            }

            // Parse tool calls or terminal reply.
            let toolCalls: [AgentToolCall]
            let assistantDisplayText: String

            if useJsonProtocol && response.toolCalls.isEmpty {
                switch JsonProtocolCodec.parse(response.text) {
                case let .final(reply):
                    conversation.append(AgentChatMessage(role: .assistant, contentText: reply))
                    await persistMessage(sessionId: session?.sessionId, role: "assistant", contentText: reply)
                    continuation.yield(.turnEnd(turnIndex: turn, toolCallCount: 0))
                    continuation.yield(.agentEnd(reason: .completed, finalText: reply))
                    return

                case let .plainText(text):
                    conversation.append(AgentChatMessage(role: .assistant, contentText: text))
                    await persistMessage(sessionId: session?.sessionId, role: "assistant", contentText: text)
                    continuation.yield(.turnEnd(turnIndex: turn, toolCallCount: 0))
                    continuation.yield(.agentEnd(reason: .completed, finalText: text))
                    return

                case let .toolCalls(calls):
                    toolCalls = Array(calls.prefix(JsonProtocolCodec.maxCallsPerTurn))
                    assistantDisplayText = response.text
                    jsonFormatRetriesThisTurn = 0

                case let .invalid(reason):
                    let stalled = stallDetector.recordFailure(
                        toolName: "__json_protocol__",
                        errorCode: "FORMAT_ERROR",
                        payloadJson: reason
                    )
                    if stalled {
                        let msg = AgentStatusCopy.stalledMessage(locale: context.locale)
                        continuation.yield(.turnEnd(turnIndex: turn, toolCallCount: 0))
                        continuation.yield(.agentEnd(reason: .stalled(message: msg), finalText: msg))
                        return
                    }
                    if jsonFormatRetriesThisTurn < 1 {
                        jsonFormatRetriesThisTurn += 1
                        conversation.append(AgentChatMessage(role: .assistant, contentText: response.text))
                        let correction = JsonProtocolCodec.correctionPrompt(
                            reason: reason,
                            executedWriteCalls: executedWriteNamesThisTurn
                        )
                        conversation.append(AgentChatMessage(role: .user, contentText: correction))
                        continuation.yield(.turnEnd(turnIndex: turn, toolCallCount: 0))
                        turn += 1
                        continue
                    } else {
                        let msg = AgentStatusCopy.stalledMessage(locale: context.locale)
                        continuation.yield(.turnEnd(turnIndex: turn, toolCallCount: 0))
                        continuation.yield(.agentEnd(reason: .error(message: msg), finalText: msg))
                        return
                    }
                }
            } else {
                toolCalls = response.toolCalls
                assistantDisplayText = response.text
            }

            if toolCalls.isEmpty {
                conversation.append(AgentChatMessage(role: .assistant, contentText: assistantDisplayText))
                await persistMessage(sessionId: session?.sessionId, role: "assistant", contentText: assistantDisplayText)
                continuation.yield(.turnEnd(turnIndex: turn, toolCallCount: 0))
                continuation.yield(.agentEnd(reason: .completed, finalText: assistantDisplayText))
                return
            }

            let assistantMsg = AgentChatMessage(
                role: .assistant,
                contentText: assistantDisplayText,
                toolCalls: useJsonProtocol ? [] : toolCalls
            )
            conversation.append(assistantMsg)
            let encodedCalls = useJsonProtocol ? nil : Self.encodeToolCallsJson(toolCalls)
            await persistMessage(
                sessionId: session?.sessionId,
                role: "assistant",
                contentText: assistantDisplayText,
                toolCallsJson: encodedCalls
            )

            // Execute tool calls sequentially with replay guard, human status copy, and stall breaker.
            var stalledOut = false
            for call in toolCalls {
                if Task.isCancelled || stopRequested {
                    continuation.yield(.agentEnd(reason: .cancelled, finalText: ""))
                    return
                }

                let sig = JsonProtocolCodec.callSignature(toolName: call.name, argsJson: call.argsJson)
                if executedWriteSignaturesThisTurn.contains(sig) {
                    let skipPayload = "{\"ok\":true,\"skipped_duplicate\":true,\"message\":\"already executed in this turn\"}"
                    let skipMsg = useJsonProtocol
                        ? AgentChatMessage(
                            role: .user,
                            contentText: JsonProtocolCodec.formatToolResult(
                                callId: call.id,
                                toolName: call.name,
                                ok: true,
                                payloadJson: skipPayload
                            )
                        )
                        : AgentChatMessage(
                            role: .tool,
                            contentText: skipPayload,
                            toolCallId: call.id,
                            toolName: call.name
                        )
                    conversation.append(skipMsg)
                    continue
                }

                let statusLabel = AgentStatusCopy.humanStatusLabel(for: call.name, locale: context.locale)
                continuation.yield(.toolStart(callId: call.id, toolName: call.name, humanStatusLabel: statusLabel))

                let toolCtx = AgentToolContextModel(
                    activeIslandId: context.activeIslandId,
                    focusedNodeId: context.focusedNodeId,
                    focusedRecordId: context.focusedRecordId,
                    attachedImageRef: pendingAttachmentId,
                    allowedExportRoots: context.allowedExportRoots,
                    sessionId: session?.sessionId,
                    nowMs: nowMsProvider(),
                    tzOffsetSecs: tzOffsetProvider(),
                    locale: context.locale,
                    runMutationCount: runMutationCount,
                    platformUsesFilePicker: context.platformUsesFilePicker
                )

                let output: AgentToolOutputModel
                do {
                    output = try await engine.dispatchAgentTool(
                        context: toolCtx,
                        toolName: call.name,
                        argsJson: call.argsJson
                    )
                } catch {
                    output = AgentToolOutputModel(
                        ok: false,
                        toolName: call.name,
                        sideEffect: .read,
                        payloadJson: "{\"error\":\"\(Self.escapeJson(error.localizedDescription))\"}",
                        errorCode: "TOOL_ERROR"
                    )
                }

                if output.ok && output.sideEffect == .writeUndoable {
                    runMutationCount += 1
                    executedWriteSignaturesThisTurn.insert(sig)
                    executedWriteNamesThisTurn.append(call.name)
                }

                let routedFromOtherIsland = Self.parseBoolField("routed_from_other_island", in: output.payloadJson) ?? false
                let routedIslandId = Self.parseStringField("island_id", in: output.payloadJson)
                let completionLabel = AgentStatusCopy.humanCompletionLabel(
                    for: call.name,
                    ok: output.ok,
                    routedFromOtherIsland: routedFromOtherIsland,
                    locale: context.locale
                )

                // Emit rich UI events before toolEnd so UI transitions feel immediate.
                if output.errorCode == "SCHEMA_CHOICE_REQUIRED" {
                    let unknownFields = Self.parseStringArrayField("unknown_fields", in: output.payloadJson)
                    let entity = Self.parseStringField("entity", in: output.payloadJson)
                    let summary = context.locale.lowercased().hasPrefix("en")
                        ? "Want to add a new field for this?"
                        : "要不要顺手新增这个字段？"
                    continuation.yield(
                        .fieldAdditionProposalReady(
                            AgentFieldAdditionProposal(
                                islandId: routedIslandId ?? context.activeIslandId,
                                entity: entity,
                                unknownFields: unknownFields,
                                originalArgsJson: call.argsJson,
                                summary: summary,
                                payloadJson: output.payloadJson
                            )
                        )
                    )
                }

                if let previewId = output.previewId, output.ok {
                    let summary = Self.parseStringField("summary", in: output.payloadJson) ?? completionLabel
                    if output.sideEffect == .sandboxPreview {
                        continuation.yield(
                            .previewReady(
                                AgentPreviewProposal(
                                    previewId: previewId,
                                    toolName: call.name,
                                    kind: Self.previewKind(for: call.name),
                                    islandId: routedIslandId ?? context.activeIslandId,
                                    summary: summary,
                                    payloadJson: output.payloadJson
                                )
                            )
                        )
                    } else if output.sideEffect == .batchConfirm {
                        let count = Self.parseIntField("item_count", in: output.payloadJson) ?? 0
                        continuation.yield(
                            .batchProposalReady(
                                AgentBatchProposal(
                                    previewId: previewId,
                                    kind: Self.batchKind(for: call.name),
                                    summary: summary,
                                    itemCount: count,
                                    payloadJson: output.payloadJson
                                )
                            )
                        )
                    }
                }

                if let undoToken = output.undoToken, output.ok {
                    let expiresSecs: TimeInterval = (call.name == "add_record") ? 4.0 : 5.0
                    continuation.yield(
                        .undoAvailable(
                            AgentUndoNotice(
                                undoToken: undoToken,
                                label: completionLabel,
                                islandId: routedIslandId ?? context.activeIslandId,
                                routedFromOtherIsland: routedFromOtherIsland,
                                expiresAfterSecs: expiresSecs
                            )
                        )
                    )
                }

                continuation.yield(
                    .toolEnd(
                        callId: call.id,
                        toolName: call.name,
                        ok: output.ok,
                        humanLabel: completionLabel,
                        errorCode: output.errorCode
                    )
                )

                // Feed outcome to stall circuit breaker.
                if output.ok {
                    stallDetector.recordSuccess()
                } else if stallDetector.recordFailure(
                    toolName: call.name,
                    errorCode: output.errorCode,
                    payloadJson: output.payloadJson
                ) {
                    stalledOut = true
                }

                let miniWidget = Self.extractMiniWidget(
                    toolName: call.name,
                    output: output,
                    targetIslandId: routedIslandId ?? context.activeIslandId,
                    locale: context.locale
                )
                if let miniWidget {
                    continuation.yield(.miniWidgetReady(miniWidget))
                }

                // Append tool result in active wire format & persist safely.
                let uiMeta = AgentUiMeta(
                    attachmentIds: pendingAttachmentId.map { [$0] },
                    previewId: output.previewId,
                    undoToken: output.undoToken,
                    routedIslandId: routedFromOtherIsland ? routedIslandId : nil,
                    miniWidget: miniWidget
                ).sanitizedJson()

                if useJsonProtocol {
                    let formatted = JsonProtocolCodec.formatToolResult(
                        callId: call.id,
                        toolName: call.name,
                        ok: output.ok,
                        payloadJson: output.payloadJson
                    )
                    conversation.append(AgentChatMessage(role: .user, contentText: formatted))
                    await persistMessage(
                        sessionId: session?.sessionId,
                        role: "tool",
                        contentText: output.payloadJson,
                        toolCallId: call.id,
                        toolName: call.name,
                        uiMetaJson: uiMeta
                    )
                } else {
                    conversation.append(
                        AgentChatMessage(
                            role: .tool,
                            contentText: output.payloadJson,
                            toolCallId: call.id,
                            toolName: call.name
                        )
                    )
                    await persistMessage(
                        sessionId: session?.sessionId,
                        role: "tool",
                        contentText: output.payloadJson,
                        toolCallId: call.id,
                        toolName: call.name,
                        uiMetaJson: uiMeta
                    )
                }

                if stalledOut {
                    let msg = AgentStatusCopy.stalledMessage(locale: context.locale)
                    continuation.yield(.turnEnd(turnIndex: turn, toolCallCount: toolCalls.count))
                    continuation.yield(.agentEnd(reason: .stalled(message: msg), finalText: msg))
                    return
                }
            }

            // Reset turn-scoped replay tracker before starting the next turn.
            executedWriteSignaturesThisTurn.removeAll()
            executedWriteNamesThisTurn.removeAll()
            jsonFormatRetriesThisTurn = 0

            continuation.yield(.turnEnd(turnIndex: turn, toolCallCount: toolCalls.count))
            turn += 1
        }

        let maxMsg = AgentStatusCopy.maxTurnsMessage(locale: context.locale)
        continuation.yield(.agentEnd(reason: .maxTurnsReached(turns: turn, message: maxMsg), finalText: maxMsg))
    }

    // MARK: - Smart Form Helpers

    private func requestSmartFormJson(
        systemPrompt: String,
        userPrompt: String,
        imageDataUrl: String?,
        strippedImagesNotice: inout String?
    ) async throws -> String {
        let params = AgentChatRequestParams(
            systemPrompt: systemPrompt,
            messages: [
                AgentChatMessage(role: .user, contentText: userPrompt, imageDataUrl: imageDataUrl),
            ],
            toolsJson: nil,
            stream: false,
            temperature: 0.1
        )
        do {
            let resp = try await transport.send(request: params) { _ in }
            return resp.text
        } catch let error as AgentTransportError {
            if imageDataUrl != nil,
               transport.shouldStripImagesOnError(httpStatus: error.httpStatus, rawBody: error.rawBody)
            {
                strippedImagesNotice = AgentStatusCopy.textOnlyImageFallbackNotice()
                let textOnlyParams = AgentChatRequestParams(
                    systemPrompt: systemPrompt,
                    messages: [AgentChatMessage(role: .user, contentText: userPrompt, imageDataUrl: nil)],
                    toolsJson: nil,
                    stream: false,
                    temperature: 0.1
                )
                let resp = try await transport.send(request: textOnlyParams) { _ in }
                return resp.text
            }
            throw error
        }
    }

    private func runOfflineSmartFormFallback(
        islandId: String,
        entity: String,
        currentValuesJson: String,
        rawText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32,
        strippedImagesNotice: String? = nil
    ) async -> SmartFormFillOutput {
        do {
            let offline = try await engine.extractSmartFormOffline(
                islandId: islandId,
                entity: entity,
                currentValuesJson: currentValuesJson,
                rawText: rawText,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            return SmartFormFillOutput.decode(from: offline, strippedImagesNotice: strippedImagesNotice)
        } catch {
            return SmartFormFillOutput(
                diagnostics: [error.localizedDescription],
                isOfflineFallback: true,
                strippedImagesNotice: strippedImagesNotice
            )
        }
    }

    // MARK: - Offline Talk Fallback

    private func handleOfflineTalk(userText: String, islandId: String?, locale: String) async -> String {
        guard let islandId else {
            return AgentStatusCopy.offlineFallbackNotice(locale: locale)
        }
        if let qa = try? await engine.answerLocalDataQuestion(
            islandId: islandId,
            rawQuestion: userText,
            nowMs: nowMsProvider(),
            tzOffsetSecs: tzOffsetProvider()
        ), qa.matchedCount > 0 {
            return locale.lowercased().hasPrefix("en") ? qa.headlineEn : qa.headlineZh
        }
        return AgentStatusCopy.offlineFallbackNotice(locale: locale)
    }

    // MARK: - Persistence & JSON Helpers

    private func ensureActiveSession(islandId: String?, firstPrompt: String) async -> AgentSessionModel? {
        if let current = activeSession, current.islandId == islandId {
            return current
        }
        if let existing = try? await engine.getActiveAgentSession(islandId: islandId) {
            activeSession = existing
            return existing
        }
        let title = String(firstPrompt.trimmingCharacters(in: .whitespacesAndNewlines).prefix(24))
        let created = try? await engine.createAgentSession(
            islandId: islandId,
            title: title.isEmpty ? "新对话" : title,
            nowMs: nowMsProvider()
        )
        activeSession = created
        return created
    }

    private func persistMessage(
        sessionId: String?,
        role: String,
        contentText: String,
        toolCallsJson: String? = nil,
        toolCallId: String? = nil,
        toolName: String? = nil,
        uiMetaJson: String? = nil
    ) async {
        guard let sessionId else { return }
        // Guard against oversized payloads or accidental base64/data-URL leaks into persisted ui_meta_json.
        let safeMeta: String?
        if let uiMetaJson,
           uiMetaJson.utf8.count < MiniWidgetPayload.maxUiMetaBytes,
           !uiMetaJson.lowercased().contains("data:image"),
           !uiMetaJson.lowercased().contains("base64,")
        {
            safeMeta = uiMetaJson
        } else {
            safeMeta = nil
        }
        _ = try? await engine.appendAgentMessage(
            sessionId: sessionId,
            role: role,
            contentText: contentText,
            toolCallsJson: toolCallsJson,
            toolCallId: toolCallId,
            toolName: toolName,
            uiMetaJson: safeMeta,
            nowMs: nowMsProvider()
        )
    }

    private static func chatMessage(from row: AgentMessageModel) -> AgentChatMessage? {
        let role: AgentMessageRole = switch row.role {
        case "system": .system
        case "user": .user
        case "assistant": .assistant
        case "tool": .tool
        default: .user
        }
        var calls: [AgentToolCall] = []
        if let raw = row.toolCallsJson,
           let data = raw.data(using: .utf8),
           let decoded = try? JSONDecoder().decode([AgentToolCall].self, from: data)
        {
            calls = decoded
        }
        return AgentChatMessage(
            role: role,
            contentText: row.contentText,
            toolCalls: calls,
            toolCallId: row.toolCallId,
            toolName: row.toolName,
            imageDataUrl: nil
        )
    }

    private static func encodeToolCallsJson(_ calls: [AgentToolCall]) -> String? {
        guard !calls.isEmpty,
              let data = try? JSONEncoder().encode(calls),
              let str = String(data: data, encoding: .utf8)
        else {
            return nil
        }
        return str
    }

    private static func formatFocusHint(context: AgentRunContext) -> String? {
        var parts: [String] = []
        if let islandId = context.activeIslandId, !islandId.isEmpty {
            parts.append("active_island_id=\(islandId)")
        }
        if let nodeId = context.focusedNodeId, !nodeId.isEmpty {
            parts.append("focused_node_id=\(nodeId)")
        }
        if let recordId = context.focusedRecordId, !recordId.isEmpty {
            parts.append("focused_record_id=\(recordId)")
        }
        guard !parts.isEmpty else { return nil }
        return "Current UI focus: \(parts.joined(separator: ", "))."
    }

    private static func previewKind(for toolName: String) -> AgentPreviewKind {
        switch toolName {
        case "set_theme": .theme
        case "apply_layout_tweak": .layout
        case "create_island": .createIsland
        case "preview_rollback": .rollback
        default: .patch
        }
    }

    private static func batchKind(for toolName: String) -> AgentBatchKind {
        switch toolName {
        case "export_html": .exportHtml
        case "sync_markdown": .syncMarkdown
        default: .batchMutation
        }
    }

    private static func extractMiniWidget(
        toolName: String,
        output: AgentToolOutputModel,
        targetIslandId: String?,
        locale: String
    ) -> MiniWidgetPayload? {
        guard output.ok else { return nil }
        if let dict = parseJsonDict(output.payloadJson),
           let rawWidget = dict["mini_widget"] as? [String: Any],
           let data = try? JSONSerialization.data(withJSONObject: rawWidget),
           let str = String(data: data, encoding: .utf8),
           let decoded = MiniWidgetPayload.decodeSafe(from: str)
        {
            return decoded
        }
        if toolName == "aggregate_records", let targetIslandId, !targetIslandId.isEmpty {
            return MiniWidgetPayload.fromAggregateResult(
                islandId: targetIslandId,
                payloadJson: output.payloadJson,
                locale: locale
            )
        }
        return nil
    }

    private static func parseJsonDict(_ json: String) -> [String: Any]? {
        guard let data = json.data(using: .utf8),
              let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any]
        else {
            return nil
        }
        return obj
    }

    private static func parseStringField(_ key: String, in json: String) -> String? {
        parseJsonDict(json)?[key] as? String
    }

    private static func parseBoolField(_ key: String, in json: String) -> Bool? {
        parseJsonDict(json)?[key] as? Bool
    }

    private static func parseIntField(_ key: String, in json: String) -> Int? {
        parseJsonDict(json)?[key] as? Int
    }

    private static func parseStringArrayField(_ key: String, in json: String) -> [String] {
        (parseJsonDict(json)?[key] as? [String]) ?? []
    }

    private static func extractJsonText(from raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if let start = trimmed.range(of: "```json") {
            let after = trimmed[start.upperBound...]
            if let end = after.range(of: "```") {
                return after[..<end.lowerBound].trimmingCharacters(in: .whitespacesAndNewlines)
            }
        }
        if let first = trimmed.firstIndex(of: "{"),
           let last = trimmed.lastIndex(of: "}"),
           first <= last
        {
            return String(trimmed[first...last])
        }
        return trimmed
    }

    private static func escapeJson(_ raw: String) -> String {
        raw
            .replacingOccurrences(of: "\\", with: "\\\\")
            .replacingOccurrences(of: "\"", with: "\\\"")
            .replacingOccurrences(of: "\n", with: " ")
    }
}
