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
    private let webSearchClient: (any AgentWebSearching)?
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
    // Item115 P2: island that owns the sticky pending-attachment slot. A valid
    // submit on island A (including the detached save waiter) re-populates the
    // shared slot after a switch to B; a later nil-id run on B must not inherit
    // A's id. Same-island stickiness (turn-limit continuation / follow-ups) is
    // preserved.
    private var pendingAttachmentIslandId: String?

    public init(
        engine: any HolmEngineClient,
        transport: any AgentTransporting,
        webSearchClient: (any AgentWebSearching)? = nil,
        maxTurns: Int = HolmAgentSession.defaultMaxTurns,
        stallThreshold: Int = HolmAgentSession.defaultStallThreshold,
        keepRecentMessages: Int = AgentContextCompactor.defaultKeepRecentCount,
        nowMsProvider: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) },
        tzOffsetProvider: @escaping @Sendable () -> Int32 = { Int32(TimeZone.current.secondsFromGMT()) }
    ) {
        self.engine = engine
        self.transport = transport
        self.webSearchClient = webSearchClient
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
        pendingAttachmentIslandId = nil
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
        pendingAttachmentIslandId = nil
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
            pendingAttachmentIslandId = context.activeIslandId
        } else if pendingAttachmentIslandId != context.activeIslandId {
            // This run carries no explicit attachment and belongs to a different
            // island than the one that left the sticky slot behind. Drop it so
            // B's persisted uiMeta / tool context cannot reference A's image.
            self.pendingAttachmentId = nil
            pendingAttachmentIslandId = nil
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
        let trimmedPrompt = prompt.trimmingCharacters(in: .whitespacesAndNewlines)

        // Guard empty input cleanly with inline guidance rather than silent failure or guessing.
        if trimmedPrompt.isEmpty && (imageData == nil || imageData?.isEmpty == true) && !onlyEmptyFields {
            let isEn = HolmKitL10n.isEnglish()
            let hint = isEn
                ? "Type a brief note first (e.g. P0 Verify release checksums or P95 64ms pass)."
                : "先输入一句想记录的内容，例如：P0 核验发版校验和，或 压测 64ms 通过。"
            return SmartFormFillOutput(
                diagnostics: [hint],
                isOfflineFallback: !transport.isConfigured
            )
        }

        // Strict daily_ledger amount guard: never guess a default amount for non-numeric input like "abc".
        let requiresLedgerAmountCheck = Self.isLedgerAmountGuardApplicable(
            islandId: islandId,
            entity: entity,
            prompt: trimmedPrompt,
            currentValuesJson: currentValuesJson,
            hasImage: imageData != nil && !(imageData?.isEmpty ?? true)
        )
        if requiresLedgerAmountCheck && !Self.containsPositiveNumericLiteral(trimmedPrompt) {
            let isEn = HolmKitL10n.isEnglish()
            let hint = isEn
                ? "Enter a valid amount, e.g. 28.5"
                : "请输入有效数字金额，例如 28.5"
            return SmartFormFillOutput(
                diagnostics: [hint],
                isOfflineFallback: !transport.isConfigured
            )
        }

        var resizedImage: ResizedAgentImage?
        if let imageData, !imageData.isEmpty {
            resizedImage = try? AgentImageResizer.resize(rawData: imageData, includeVisionDataURL: true)
        }

        guard transport.isConfigured else {
            let offlineResult = await runOfflineSmartFormFallback(
                islandId: islandId,
                entity: entity,
                currentValuesJson: currentValuesJson,
                rawText: prompt,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset
            )
            return Self.sanitizingLedgerSmartFormOutput(
                offlineResult,
                islandId: islandId,
                entity: entity,
                prompt: trimmedPrompt,
                currentValuesJson: currentValuesJson
            )
        }

        var contextJson: String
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
            let offlineResult = await runOfflineSmartFormFallback(
                islandId: islandId,
                entity: entity,
                currentValuesJson: currentValuesJson,
                rawText: prompt,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset
            )
            return Self.sanitizingLedgerSmartFormOutput(
                offlineResult,
                islandId: islandId,
                entity: entity,
                prompt: trimmedPrompt,
                currentValuesJson: currentValuesJson
            )
        }

        // Optional privacy-first web search enrichment for SmartFormFill (drinks/nutrition/FX rates).
        var searchReferenceDomains: [String] = []
        if let webSearchClient,
           webSearchClient.isEnabled,
           let searchQuery = AgentWebSearchClient.smartFormSearchQuery(
               islandId: islandId,
               entity: entity,
               prompt: trimmedPrompt
           )
        {
            let searchResp = await webSearchClient.search(query: searchQuery, maxResults: 3)
            if searchResp.ok && !searchResp.results.isEmpty {
                searchReferenceDomains = Array(Set(searchResp.results.compactMap(\.sourceDomain))).sorted()
                let snippetLines = searchResp.results.map { item in
                    let domain = item.sourceDomain.map { " [\($0)]" } ?? ""
                    return "- \(item.title)\(domain): \(item.snippet)"
                }.joined(separator: "\n")
                contextJson += "\n\nPublic web reference snippets (use only as estimates, mark in \"estimated\" with source domain in \"notes\", never auto-submit):\n\(snippetLines)"
            }
        }

        let systemPrompt = """
        You are a concise form-filling helper. Return ONLY valid JSON matching:
        {"fields":{...},"estimated":[...],"notes":{...},"quick_adjustments":[{"field":"...","label":"...","value":...}]}
        Never overwrite non-empty current_values. Never guess or fabricate a required numeric amount when missing or non-numeric (like "abc") — omit it instead. Mark inferred or web-referenced values in "estimated" with brief reasons and source domain in "notes".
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

        var decoded = SmartFormFillOutput.decode(
            from: validated,
            strippedImagesNotice: strippedImagesNotice
        )
        if !searchReferenceDomains.isEmpty && !decoded.estimatedFieldNames.isEmpty {
            let domainTag = searchReferenceDomains.prefix(2).joined(separator: ", ")
            var notes = decoded.estimationNotes
            for field in decoded.estimatedFieldNames {
                let existing = notes[field]?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
                if existing.isEmpty {
                    notes[field] = "参考来源：\(domainTag)"
                } else if !existing.contains(domainTag) {
                    notes[field] = "\(existing)（参考：\(domainTag)）"
                }
            }
            decoded = SmartFormFillOutput(
                fields: decoded.fields,
                sources: decoded.sources,
                estimationNotes: notes,
                quickAdjustments: decoded.quickAdjustments,
                diagnostics: decoded.diagnostics,
                isOfflineFallback: decoded.isOfflineFallback,
                strippedImagesNotice: decoded.strippedImagesNotice
            )
        }
        return Self.sanitizingLedgerSmartFormOutput(
            decoded,
            islandId: islandId,
            entity: entity,
            prompt: trimmedPrompt,
            currentValuesJson: currentValuesJson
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

        // Turn-1 first-class SessionEntryContext (Design v2 §2.2): injected into system prompt only,
        // never polluting user message content in SQLite.
        let entryRequest = SessionEntryRequestModel(
            mode: context.entryMode,
            activeIslandId: context.activeIslandId,
            focusedNodeId: context.focusedNodeId,
            focusedRecordId: context.focusedRecordId,
            focusedEntity: context.focusedEntity,
            focusedDisplayLabel: context.focusedDisplayLabel,
            includeMemories: context.injectMemories,
            locale: context.locale,
            nowMs: nowMsProvider(),
            tzOffsetSecs: tzOffsetProvider()
        )
        let entryContext = try? await engine.buildSessionEntryContext(request: entryRequest)
        if let entryContext {
            continuation.yield(.memoriesInjected(entryContext.injectedMemories))
        }
        let activeIslandName = entryContext?.activeIslandName
        let userTurnHasImage = attachedImage != nil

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
        var latestWriteActionForRun: AgentWriteActionCard?
        var latestMiniWidgetForRun: MiniWidgetPayload?
        var baseSystemPrompt = transport.systemPrompt()
        if !baseSystemPrompt.contains("绝不猜测默认值") {
            baseSystemPrompt += "\n10. 金额等必填数字缺失或非数字时绝不猜测默认值，先向用户确认。"
        }
        let isWebSearchEnabled = (webSearchClient?.isEnabled ?? false) && context.entryMode.allowsWebSearch
        let useNativeWebSearch = isWebSearchEnabled && (webSearchClient?.preferModelNativeSearch ?? false)
        if isWebSearchEnabled && !baseSystemPrompt.contains("web_search") {
            baseSystemPrompt += "\n11. 若已提供 web_search 且遇实时汇率、饮品营养等外部事实，仅传简短脱敏词查询。"
        }
        if !baseSystemPrompt.contains("首轮直接复用") {
            baseSystemPrompt += "\n12. 上下文已含入口模式、结构或聚焦快照时首轮直接复用，勿重复探查；局部调整仅改聚焦范围。"
        }

        if let envelope = entryContext?.contextEnvelope,
           !envelope.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        {
            baseSystemPrompt += "\n\n\(envelope)"
        } else if let focusSummary = Self.formatFocusHint(context: context) {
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

            // Build prompt + mode-narrowed tools list for native vs JSON Protocol mode.
            let effectiveSystemPrompt: String
            let toolsJson: String?
            let injectClientWebSearch = isWebSearchEnabled && !useNativeWebSearch
            if useJsonProtocol {
                let narrowedMenu = transport.compactToolsMenu(
                    profile: context.toolProfile,
                    mode: context.entryMode
                )
                let menu = injectClientWebSearch
                    ? AgentWebSearchSchema.injectCompactMenu(into: narrowedMenu)
                    : narrowedMenu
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
                let narrowedSchemas = transport.toolSchemasJson(
                    profile: context.toolProfile,
                    mode: context.entryMode
                )
                toolsJson = injectClientWebSearch
                    ? AgentWebSearchSchema.injectToolSchema(into: narrowedSchemas)
                    : narrowedSchemas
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
                temperature: context.temperature,
                enableNativeWebSearch: useNativeWebSearch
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
                    let finalUiMeta = AgentUiMeta.mergingJson(
                        existing: nil,
                        writeAction: latestWriteActionForRun?.persistedMeta,
                        miniWidget: latestMiniWidgetForRun
                    )
                    conversation.append(AgentChatMessage(role: .assistant, contentText: reply))
                    await persistMessage(
                        sessionId: session?.sessionId,
                        role: "assistant",
                        contentText: reply,
                        uiMetaJson: finalUiMeta
                    )
                    await emitOptInMemoryCandidateIfAny(userText: userText, continuation: continuation)
                    continuation.yield(.turnEnd(turnIndex: turn, toolCallCount: 0))
                    continuation.yield(.agentEnd(reason: .completed, finalText: reply))
                    return

                case let .plainText(text):
                    let finalUiMeta = AgentUiMeta.mergingJson(
                        existing: nil,
                        writeAction: latestWriteActionForRun?.persistedMeta,
                        miniWidget: latestMiniWidgetForRun
                    )
                    conversation.append(AgentChatMessage(role: .assistant, contentText: text))
                    await persistMessage(
                        sessionId: session?.sessionId,
                        role: "assistant",
                        contentText: text,
                        uiMetaJson: finalUiMeta
                    )
                    await emitOptInMemoryCandidateIfAny(userText: userText, continuation: continuation)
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
                let finalUiMeta = AgentUiMeta.mergingJson(
                    existing: nil,
                    writeAction: latestWriteActionForRun?.persistedMeta,
                    miniWidget: latestMiniWidgetForRun
                )
                conversation.append(AgentChatMessage(role: .assistant, contentText: assistantDisplayText))
                await persistMessage(
                    sessionId: session?.sessionId,
                    role: "assistant",
                    contentText: assistantDisplayText,
                    uiMetaJson: finalUiMeta
                )
                await emitOptInMemoryCandidateIfAny(userText: userText, continuation: continuation)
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

                let startCopy = AgentToolSemantics.copy(
                    for: AgentToolSemanticSnapshot(
                        toolName: call.name,
                        phase: .running,
                        locale: context.locale,
                        argsJson: call.argsJson,
                        activeIslandId: context.activeIslandId,
                        activeIslandName: activeIslandName
                    )
                )
                continuation.yield(
                    .toolStart(
                        callId: call.id,
                        toolName: call.name,
                        humanStatusLabel: startCopy.main,
                        argsJson: call.argsJson
                    )
                )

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
                if call.name == AgentWebSearchSchema.toolName {
                    output = await executeClientWebSearchTool(argsJson: call.argsJson)
                } else if let rejected = Self.validateLedgerToolAmountIfNeeded(
                    toolName: call.name,
                    argsJson: call.argsJson,
                    activeIslandId: context.activeIslandId,
                    userTurnText: userText,
                    userTurnHasImage: userTurnHasImage
                ) {
                    output = rejected
                } else {
                    do {
                        if let turnAware = engine as? any HolmAgentTurnContextAwareDispatching {
                            output = try await turnAware.dispatchAgentTool(
                                context: toolCtx,
                                toolName: call.name,
                                argsJson: call.argsJson,
                                userTurnText: userText,
                                userTurnHasImage: userTurnHasImage
                            )
                        } else {
                            output = try await engine.dispatchAgentTool(
                                context: toolCtx,
                                toolName: call.name,
                                argsJson: call.argsJson
                            )
                        }
                    } catch {
                        output = AgentToolOutputModel(
                            ok: false,
                            toolName: call.name,
                            sideEffect: .read,
                            payloadJson: "{\"error\":\"\(Self.escapeJson(error.localizedDescription))\"}",
                            errorCode: "TOOL_ERROR"
                        )
                    }
                }

                if output.ok && output.sideEffect == .writeUndoable {
                    runMutationCount += 1
                    executedWriteSignaturesThisTurn.insert(sig)
                    executedWriteNamesThisTurn.append(call.name)
                }

                let routedFromOtherIsland = Self.parseBoolField("routed_from_other_island", in: output.payloadJson) ?? false
                let routedIslandId = Self.parseStringField("island_id", in: output.payloadJson)
                let toolErrorMessage: String? = output.ok
                    ? nil
                    : (Self.parseStringField("error", in: output.payloadJson)
                        ?? Self.parseStringField("message", in: output.payloadJson))
                let completionCopy = AgentToolSemantics.copy(
                    for: AgentToolSemanticSnapshot(
                        toolName: call.name,
                        phase: output.ok ? .succeeded : .failed,
                        locale: context.locale,
                        argsJson: call.argsJson,
                        resultJson: output.payloadJson,
                        activeIslandId: context.activeIslandId,
                        activeIslandName: activeIslandName,
                        errorCode: output.errorCode,
                        errorMessage: toolErrorMessage,
                        routedFromOtherIsland: routedFromOtherIsland
                    )
                )
                let completionLabel = completionCopy.main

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
                        let changeLines = AgentPreviewProposal.extractChangeLines(from: output.payloadJson)
                        let preservedCount = AgentPreviewProposal.extractPreservedRecordCount(from: output.payloadJson)
                        continuation.yield(
                            .previewReady(
                                AgentPreviewProposal(
                                    previewId: previewId,
                                    toolName: call.name,
                                    kind: Self.previewKind(for: call.name),
                                    islandId: routedIslandId ?? context.activeIslandId,
                                    summary: summary,
                                    payloadJson: output.payloadJson,
                                    changeLines: changeLines,
                                    preservedRecordCount: preservedCount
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

                var writeActionForTool: AgentWriteActionCard?
                if output.ok && (call.name == "add_record" || call.name == "update_record" || call.name == "delete_record") {
                    let targetIsland = routedIslandId ?? context.activeIslandId ?? ""
                    let recordId = Self.parseStringField("record_id", in: output.payloadJson) ?? ""
                    let entity = Self.parseStringField("entity", in: output.payloadJson) ?? ""
                    let resolvedIslandName = Self.parseStringField("island_name", in: output.payloadJson)
                        ?? (targetIsland == context.activeIslandId ? activeIslandName : nil)
                        ?? targetIsland
                    let isEn = context.locale.lowercased().hasPrefix("en")
                    let cardSummary: String = switch call.name {
                    case "add_record":
                        isEn
                            ? "Saved to \"\(resolvedIslandName)\""
                            : "已记入「\(resolvedIslandName)」"
                    case "update_record":
                        isEn ? "Updated record" : "已更新记录"
                    default:
                        isEn ? "Removed record" : "已移除记录"
                    }
                    if !targetIsland.isEmpty {
                        let card = AgentWriteActionCard(
                            toolName: call.name,
                            islandId: targetIsland,
                            islandName: resolvedIslandName,
                            entity: entity,
                            recordId: recordId,
                            summaryLabel: cardSummary,
                            undoToken: output.undoToken,
                            isUndone: false
                        )
                        writeActionForTool = card
                        latestWriteActionForRun = card
                        continuation.yield(.writeActionReady(card))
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
                        errorCode: output.errorCode,
                        errorMessage: toolErrorMessage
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
                    latestMiniWidgetForRun = miniWidget
                    continuation.yield(.miniWidgetReady(miniWidget))
                }

                // Append tool result in active wire format & persist safely (never persisting undoToken in write_action).
                let baseUiMeta = AgentUiMeta(
                    attachmentIds: pendingAttachmentId.map { [$0] },
                    previewId: output.previewId,
                    undoToken: nil,
                    routedIslandId: routedFromOtherIsland ? routedIslandId : nil,
                    miniWidget: miniWidget,
                    writeAction: writeActionForTool?.persistedMeta
                ).sanitizedJson()
                let uiMeta = AgentUiMeta.mergingJson(
                    existing: baseUiMeta,
                    writeAction: writeActionForTool?.persistedMeta,
                    miniWidget: miniWidget
                ) ?? baseUiMeta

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

    // MARK: - Client-Side Web Search & Strict Ledger Validation Helpers

    private func executeClientWebSearchTool(argsJson: String) async -> AgentToolOutputModel {
        let dict = Self.parseJsonDict(argsJson) ?? [:]
        let rawQuery = (dict["query"] as? String) ?? ""
        let maxResults = (dict["max_results"] as? Int) ?? AgentWebSearchClient.defaultMaxResults

        guard let webSearchClient, webSearchClient.isEnabled else {
            let disabled = AgentWebSearchResponse(
                ok: false,
                offline: true,
                query: AgentWebSearchSanitizer.sanitize(rawQuery),
                provider: "disabled",
                results: [],
                message: AgentWebSearchClient.disabledMessageZh
            )
            return AgentToolOutputModel(
                ok: true,
                toolName: AgentWebSearchSchema.toolName,
                sideEffect: .read,
                payloadJson: disabled.encodedJson(),
                errorCode: nil
            )
        }

        let response = await webSearchClient.search(query: rawQuery, maxResults: maxResults)
        // Return `ok: true` for offline graceful degradation so the LLM smoothly falls back without red-box errors.
        let toolOk = response.ok || response.offline
        return AgentToolOutputModel(
            ok: toolOk,
            toolName: AgentWebSearchSchema.toolName,
            sideEffect: .read,
            payloadJson: response.encodedJson(),
            errorCode: toolOk ? nil : "WEB_SEARCH_EMPTY"
        )
    }

    /// Rejects non-numeric / missing / non-positive `amount` AND fabricated amounts not grounded
    /// in the user's turn text on `daily_ledger` mutations before hitting SQLite (Design v2 §2.3.1).
    static func validateLedgerToolAmountIfNeeded(
        toolName: String,
        argsJson: String,
        activeIslandId: String?,
        userTurnText: String? = nil,
        userTurnHasImage: Bool = false
    ) -> AgentToolOutputModel? {
        guard toolName == "add_record" || toolName == "update_record",
              let args = parseJsonDict(argsJson)
        else {
            return nil
        }
        let targetIsland = (args["island_id"] as? String) ?? activeIslandId
        let entity = (args["entity"] as? String) ?? ""
        guard targetIsland == "daily_ledger" || entity == "transaction" else {
            return nil
        }
        let data = (args["data"] as? [String: Any]) ?? (args["fields"] as? [String: Any]) ?? [:]
        let rawAmount = data["amount"]
        // Rule 1 & Rule 2 skip update_record when amount is not being modified (zero false positives on note/category edits).
        if toolName == "update_record" && rawAmount == nil {
            return nil
        }
        guard let amountValue = parseValidPositiveAmount(rawAmount), amountValue > 0 else {
            return AgentToolOutputModel(
                ok: false,
                toolName: toolName,
                sideEffect: .read,
                payloadJson: #"{"ok":false,"code":"INVALID_AMOUNT","error":"金额必须是大于 0 的有效数字，请先向用户确认具体金额，绝不要猜测默认值。","field":"amount"}"#,
                errorCode: "INVALID_AMOUNT"
            )
        }
        // Rule 2: anti-hallucination check when turn has no image and explicit userTurnText is present.
        if !userTurnHasImage,
           let turnText = userTurnText,
           !turnText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
           !HolmAmountTextGuard.containsPositiveAmountLiteral(turnText)
        {
            return AgentToolOutputModel(
                ok: false,
                toolName: toolName,
                sideEffect: .read,
                payloadJson: #"{"ok":false,"code":"AMOUNT_NOT_PROVIDED_IN_USER_INPUT","field":"amount","error":"用户本轮消息中未提供具体金额数字，禁止猜测或虚构金额。请用友好自然的语气向用户确认实际金额后再记录。"}"#,
                errorCode: "AMOUNT_NOT_PROVIDED_IN_USER_INPUT"
            )
        }
        return nil
    }

    /// Runs pure-local, read-only memory candidate extraction after a completed run and emits at
    /// most one novel suggestion for explicit user opt-in (zero silent writes, Design v2 §2.5.1).
    private func emitOptInMemoryCandidateIfAny(
        userText: String,
        continuation: AsyncStream<AgentEvent>.Continuation
    ) async {
        let trimmed = userText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        let candidates = await engine.extractMemoryCandidatesFromPrompt(prompt: trimmed)
        guard !candidates.isEmpty else { return }
        let existingSlugs = Set(
            ((try? await engine.listShaperMemories(includeDisabled: true)) ?? []).map(\.keySlug)
        )
        if let novel = candidates.first(where: { !existingSlugs.contains($0.keySlug) }) {
            continuation.yield(.memorySuggestionReady(AgentMemorySuggestion(candidate: novel)))
        }
    }

    static func parseValidPositiveAmount(_ raw: Any?) -> Double? {
        guard let raw, !(raw is NSNull) else { return nil }
        if let num = raw as? NSNumber {
            if CFGetTypeID(num) == CFBooleanGetTypeID() { return nil }
            let val = num.doubleValue
            return (val.isFinite && val > 0) ? val : nil
        }
        if let str = raw as? String {
            let trimmed = str.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty, let val = Double(trimmed), val.isFinite, val > 0 else {
                return nil
            }
            return val
        }
        return nil
    }

    private static func isLedgerAmountGuardApplicable(
        islandId: String,
        entity: String,
        prompt: String,
        currentValuesJson: String,
        hasImage: Bool
    ) -> Bool {
        guard islandId == "daily_ledger" || entity == "transaction" else { return false }
        guard !hasImage, !prompt.isEmpty else { return false }
        if let current = parseJsonDict(currentValuesJson),
           parseValidPositiveAmount(current["amount"]) != nil
        {
            return false
        }
        return true
    }

    static func containsPositiveNumericLiteral(_ text: String) -> Bool {
        HolmAmountTextGuard.containsPositiveAmountLiteral(text)
    }

    private static func sanitizingLedgerSmartFormOutput(
        _ output: SmartFormFillOutput,
        islandId: String,
        entity: String,
        prompt: String,
        currentValuesJson: String
    ) -> SmartFormFillOutput {
        guard islandId == "daily_ledger" || entity == "transaction" else {
            return output
        }
        var fields = output.fields
        var sources = output.sources
        var diagnostics = output.diagnostics
        let currentHasAmount = parseJsonDict(currentValuesJson).flatMap { parseValidPositiveAmount($0["amount"]) } != nil

        if let amountVal = fields["amount"] {
            let numericVal: Double? = switch amountVal {
            case let .float(d): d
            case let .int(i): Double(i)
            case let .text(s): Double(s.trimmingCharacters(in: .whitespacesAndNewlines))
            default: nil
            }
            let invalid = (numericVal == nil || !(numericVal?.isFinite ?? false) || (numericVal ?? 0) <= 0)
            let fabricatedWithoutDigit = !currentHasAmount && !containsPositiveNumericLiteral(prompt)
            if invalid || fabricatedWithoutDigit {
                fields.removeValue(forKey: "amount")
                sources.removeValue(forKey: "amount")
                let hint = HolmKitL10n.isEnglish()
                    ? "Enter a valid amount, e.g. 28.5"
                    : "请输入有效数字金额，例如 28.5"
                if !diagnostics.contains(hint) {
                    diagnostics.append(hint)
                }
            }
        }
        return SmartFormFillOutput(
            fields: fields,
            sources: sources,
            estimationNotes: output.estimationNotes,
            quickAdjustments: output.quickAdjustments,
            diagnostics: diagnostics,
            isOfflineFallback: output.isOfflineFallback,
            strippedImagesNotice: output.strippedImagesNotice
        )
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
            temperature: 0.1,
            inheritReasoning: false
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
                    temperature: 0.1,
                    inheritReasoning: false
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
