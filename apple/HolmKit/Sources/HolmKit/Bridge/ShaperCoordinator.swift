import Foundation
import Observation

/// Identifies an isolated Shaper conversation / generation scope so switching islands
/// or juggling multiple new-island drafts never cancels an in-flight request or discards
/// a staged Ghost preview.
public enum ShaperScopeKey: Hashable, Sendable {
    case newIsland(String)
    case island(String)

    public static func forIsland(_ islandId: String?) -> ShaperScopeKey {
        islandId.map(ShaperScopeKey.island) ?? .newIsland("default")
    }

    public var islandId: String? {
        switch self {
        case .newIsland: return nil
        case let .island(id): return id
        }
    }

    public var newIslandDraftId: String? {
        switch self {
        case let .newIsland(draftId): return draftId
        case .island: return nil
        }
    }

    public var draftPrefix: String {
        switch self {
        case let .newIsland(draftId): return "__create__:\(draftId)"
        case let .island(id): return id
        }
    }
}

/// Observable MainActor coordinator driving Rust's synchronous Step Loop (`beginShape` -> `stepShape`)
/// with Swift `async/await` and native `Task` cancellation (zero cross-FFI callbacks).
@Observable
@MainActor
public final class ShaperCoordinator {
    public enum SidebarStatus: Sendable, Equatable {
        case idle
        case running
        case previewReady
        case attention
    }

    public enum Phase: Sendable, Equatable {
        case idle
        case running(sessionId: String?, attempt: UInt8, stageLabel: String)
        case preview(
            sessionId: String,
            summary: String,
            changeItems: [ChangeSummaryItem],
            previewArena: ResolvedArena
        )
        case unsupported(
            reason: String,
            alternatives: [UnsupportedAlternative]
        )
        case failed(message: String, diagnostics: [DiagnosticError])
        case committed(RevisionInfo)
    }

    private struct PreviewSnapshot: Sendable, Equatable {
        let sessionId: String
        let summary: String
        let changeItems: [ChangeSummaryItem]
        let previewArena: ResolvedArena
        let degradationNote: String?
        let refinementRound: UInt32
        let instructionHistory: [String]
        let lastInstruction: String
    }

    public private(set) var phase: Phase = .idle
    public private(set) var targetIslandId: String?
    public private(set) var targetIrNodeId: String?
    public private(set) var lastInstruction: String = ""
    public private(set) var refinementRound: UInt32 = 0
    public private(set) var instructionHistory: [String] = []
    public private(set) var isDemoMode: Bool = false
    /// Current deterministic 4-stage progress indicator (zero layout shift).
    public private(set) var currentStage: GhostShapeStage = .understandingIntent
    /// Aggregated diff counts for the currently staged preview.
    public private(set) var diffCounts: DiffSummaryCounts = .zero
    /// Optional 1-line gentle explanation when the preview uses an equivalent native primitive.
    public private(set) var degradationNote: String?
    /// Module-level target picked via Point-to-Edit during a New Island (L3) Ghost Preview.
    public private(set) var previewTargetIrNodeId: String?
    /// Human-readable label for `previewTargetIrNodeId` (badge display only; never sent to the model).
    public private(set) var previewTargetDisplayLabel: String?
    /// Per-scope hoisted prompt drafts surviving modal/settings transitions (Journey 1).
    public var promptDrafts: [String: String] = [:]
    /// When `true`, dismissing Model Hub returns automatically to the Shaper with drafts preserved.
    public var returnToShaperAfterSettings: Bool = false
    /// Single-shot toggle to disable Shaper Memory injection for the next request.
    public var injectMemoriesForNextRequest: Bool = true
    /// Loaded Shaper Memories displayed in the secondary `MemoryStatusCapsule` row.
    public private(set) var memories: [ShaperMemoryItem] = []
    /// Naturally discovered offline preference candidates awaiting explicit user confirmation.
    public private(set) var memoryCandidates: [OfflineMemoryCandidate] = []
    /// Locally dismissed candidate slugs so ignored suggestions never bother the user again.
    private let dismissedMemorySlugsKey = "holm.shaper.dismissedMemorySlugs"
    /// Cached redacted suggestion context keyed by `islandId`.
    public private(set) var suggestionContexts: [String: IslandSuggestionContext] = [:]

    /// Reads/writes hoisted prompt text for a given Shaper scope key without losing drafts across modals.
    public func draftText(for scopeKey: String, initialPrompt: String = "") -> String {
        if let existing = promptDrafts[scopeKey] {
            return existing
        }
        return initialPrompt
    }

    public func setDraftText(_ text: String, for scopeKey: String) {
        promptDrafts[scopeKey] = text
    }

    public func clearDraftText(for scopeKey: String) {
        promptDrafts.removeValue(forKey: scopeKey)
    }

    public func refreshMemories() async {
        if let items = try? await engine.listShaperMemories(includeDisabled: true) {
            memories = items
        }
        await refreshMemoryCandidates()
    }

    public func refreshMemoryCandidates(extraPrompt: String? = nil) async {
        let existingSlugs = Set(memories.map(\.keySlug))
        let dismissed = dismissedMemorySlugs()
        var merged: [OfflineMemoryCandidate] = []
        if let prompt = extraPrompt, !prompt.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            merged.append(contentsOf: await engine.extractMemoryCandidatesFromPrompt(prompt: prompt))
        }
        if !lastInstruction.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            merged.append(contentsOf: await engine.extractMemoryCandidatesFromPrompt(prompt: lastInstruction))
        }
        if let scanned = try? await engine.extractAllOfflineMemoryCandidates(limit: 8) {
            merged.append(contentsOf: scanned)
        }
        // Preserve already-discovered prompt candidates not yet saved/dismissed.
        merged.append(contentsOf: memoryCandidates)
        var seen = Set<String>()
        memoryCandidates = merged.filter { cand in
            !existingSlugs.contains(cand.keySlug)
                && !dismissed.contains(cand.keySlug)
                && seen.insert(cand.keySlug).inserted
        }
    }

    public func acceptMemoryCandidate(_ candidate: OfflineMemoryCandidate, isEnglish: Bool = false) async throws {
        let cat: ShaperMemoryCategory
        switch candidate.category {
        case .styleLayout: cat = .styleLayout
        case .unitThreshold: cat = .unitThreshold
        case .favoriteInstruction: cat = .favoriteInstruction
        }
        let content = candidate.localizedContent(isEnglish: isEnglish)
        try await upsertMemory(
            category: cat,
            keySlug: candidate.keySlug,
            content: content,
            enabled: true
        )
        memoryCandidates.removeAll { $0.keySlug == candidate.keySlug }
    }

    public func dismissMemoryCandidate(keySlug: String) {
        var set = dismissedMemorySlugs()
        set.insert(keySlug)
        UserDefaults.standard.set(Array(set), forKey: dismissedMemorySlugsKey)
        memoryCandidates.removeAll { $0.keySlug == keySlug }
    }

    public func autoMemoryKeySlug(category: ShaperMemoryCategory, content: String) async -> String {
        let offlineCat: OfflineMemoryCategory
        switch category {
        case .styleLayout: offlineCat = .styleLayout
        case .unitThreshold: offlineCat = .unitThreshold
        case .favoriteInstruction: offlineCat = .favoriteInstruction
        }
        return await engine.autoMemoryKeySlug(category: offlineCat, content: content)
    }

    public func capturePromptMemoryCandidates(from prompt: String) async {
        await refreshMemoryCandidates(extraPrompt: prompt)
    }

    private func dismissedMemorySlugs() -> Set<String> {
        let saved = UserDefaults.standard.stringArray(forKey: dismissedMemorySlugsKey) ?? []
        return Set(saved)
    }

    public func upsertMemory(
        memoryId: String? = nil,
        category: ShaperMemoryCategory,
        keySlug: String,
        content: String,
        enabled: Bool = true
    ) async throws {
        _ = try await engine.upsertShaperMemory(
            memoryId: memoryId,
            category: category,
            keySlug: keySlug,
            content: content,
            enabled: enabled
        )
        await refreshMemories()
        onCommitted?()
    }

    public func toggleMemoryEnabled(memoryId: String, enabled: Bool) async {
        guard let item = memories.first(where: { $0.memoryId == memoryId }) else { return }
        _ = try? await engine.upsertShaperMemory(
            memoryId: item.memoryId,
            category: item.category,
            keySlug: item.keySlug,
            content: item.content,
            enabled: enabled
        )
        await refreshMemories()
        onCommitted?()
    }

    public func deleteMemory(memoryId: String) async {
        try? await engine.deleteShaperMemory(memoryId: memoryId)
        await refreshMemories()
        onCommitted?()
    }

    public func loadSuggestionContext(for islandId: String) async {
        if let ctx = try? await engine.getIslandSuggestionContext(islandId: islandId) {
            suggestionContexts[islandId] = ctx
        }
    }

    /// Invoked after a Shaper preview is committed as a new revision (a local write that sync must push).
    public var onCommitted: (@MainActor () -> Void)?

    private let engine: HolmEngineService
    private let llmClient: any LlmCompleting
    public let defaultDraftPrefix: String
    private var activeTask: Task<Void, Never>?
    private var activeSessionId: String?
    private var stashedPreviewBeforeRefine: PreviewSnapshot?
    private var activeDemoDelay: Duration = .milliseconds(350)

    public init(
        engine: HolmEngineService,
        llmClient: any LlmCompleting,
        defaultDraftPrefix: String = "__create__"
    ) {
        self.engine = engine
        self.llmClient = llmClient
        self.defaultDraftPrefix = defaultDraftPrefix
    }

    public var isRunning: Bool {
        if case .running = phase { return true }
        return false
    }

    public var isPreviewReady: Bool {
        if case .preview = phase { return true }
        return false
    }

    public var isNewIslandPreviewReady: Bool {
        isPreviewReady && targetIslandId == nil
    }

    public var sidebarStatus: SidebarStatus {
        switch phase {
        case .idle, .committed:
            return .idle
        case .running:
            return .running
        case .preview:
            return .previewReady
        case .failed, .unsupported:
            return .attention
        }
    }

    public var hasActiveSession: Bool {
        sidebarStatus != .idle
    }

    /// Selects or clears a target IR node inside the currently staged preview for follow-up refinement.
    public func setPreviewTarget(irNodeId: String?, displayLabel: String? = nil) {
        guard isPreviewReady, let irNodeId, !irNodeId.isEmpty else {
            previewTargetIrNodeId = nil
            previewTargetDisplayLabel = nil
            return
        }
        previewTargetIrNodeId = irNodeId
        previewTargetDisplayLabel = displayLabel
    }

    public func clearPreviewTarget() {
        previewTargetIrNodeId = nil
        previewTargetDisplayLabel = nil
    }

    public var canRestorePreviousPreview: Bool {
        stashedPreviewBeforeRefine != nil
    }

    public var previewArena: ResolvedArena? {
        if case let .preview(_, _, _, arena) = phase {
            return arena
        }
        return nil
    }

    /// Starts an asynchronous Step Loop for either L1/L2 modification (`islandId != nil`)
    /// or L3 island creation (`islandId == nil`). Returns the task for deterministic testing.
    @discardableResult
    public func startShaping(
        islandId: String?,
        targetIrNodeId: String?,
        instruction: String
    ) -> Task<Void, Never> {
        startStepLoop(
            islandId: islandId,
            targetIrNodeId: targetIrNodeId,
            instruction: instruction,
            demoClient: nil
        )
    }

    /// Starts the 0-Key Interactive Demo through the real `beginShape -> stepShape` pipeline.
    @discardableResult
    public func startDemoShaping(
        islandId: String = "caffeine_tracker",
        instruction: String = "开启 250mg 低咖啡因控制模式，并添加浓缩咖啡快捷打卡",
        simulatedDelay: Duration = .milliseconds(350)
    ) -> Task<Void, Never> {
        activeDemoDelay = simulatedDelay
        let demoClient = DemoScriptedLlmClient(simulatedDelay: simulatedDelay, roundHint: 0)
        return startStepLoop(
            islandId: islandId,
            targetIrNodeId: nil,
            instruction: instruction,
            demoClient: demoClient
        )
    }

    /// Issues a follow-up refinement on the current staged preview while preserving the prior
    /// preview snapshot so cancellation or failure never discards earlier progress.
    @discardableResult
    public func refineShaping(
        instruction: String,
        targetIrNodeId: String? = nil
    ) -> Task<Void, Never> {
        let trimmed = instruction.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty,
              case let .preview(sessionId, summary, changeItems, previewArena) = phase else {
            return Task { @MainActor in }
        }

        cancelRunningTask()

        stashedPreviewBeforeRefine = PreviewSnapshot(
            sessionId: sessionId,
            summary: summary,
            changeItems: changeItems,
            previewArena: previewArena,
            degradationNote: degradationNote,
            refinementRound: refinementRound,
            instructionHistory: instructionHistory,
            lastInstruction: lastInstruction
        )

        let effectiveTarget: String? = isNewIslandPreviewReady
            ? (targetIrNodeId ?? previewTargetIrNodeId)
            : (targetIrNodeId ?? previewTargetIrNodeId ?? self.targetIrNodeId)
        self.targetIrNodeId = effectiveTarget
        self.lastInstruction = trimmed
        self.activeSessionId = sessionId
        self.phase = .running(sessionId: sessionId, attempt: 1, stageLabel: "正在基于预览追加微调")

        let nextRound = refinementRound + 1
        let demoClient: (any LlmCompleting)? = isDemoMode
            ? DemoScriptedLlmClient(simulatedDelay: activeDemoDelay, roundHint: nextRound)
            : nil

        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            await self.runRefineLoop(
                sessionId: sessionId,
                instruction: trimmed,
                targetIrNodeId: effectiveTarget,
                demoClient: demoClient
            )
        }
        self.activeTask = task
        return task
    }

    /// Restores the stashed preview snapshot after a failed or cancelled follow-up refinement.
    public func restorePreviousPreview() {
        guard let stashed = stashedPreviewBeforeRefine else { return }
        stashedPreviewBeforeRefine = nil
        activeSessionId = stashed.sessionId
        refinementRound = stashed.refinementRound
        instructionHistory = stashed.instructionHistory
        lastInstruction = stashed.lastInstruction
        degradationNote = stashed.degradationNote
        phase = .preview(
            sessionId: stashed.sessionId,
            summary: stashed.summary,
            changeItems: stashed.changeItems,
            previewArena: stashed.previewArena
        )
    }

    /// Populates the prompt draft with a suggested alternative and immediately starts shaping.
    @discardableResult
    public func applyUnsupportedAlternative(
        _ alternative: UnsupportedAlternative,
        scopeKey: String,
        islandId: String?,
        targetIrNodeId: String?
    ) -> Task<Void, Never> {
        let prompt = alternative.prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !prompt.isEmpty else { return Task { @MainActor in } }
        setDraftText(prompt, for: scopeKey)
        if stashedPreviewBeforeRefine != nil {
            restorePreviousPreview()
            return refineShaping(instruction: prompt, targetIrNodeId: targetIrNodeId)
        }
        return startShaping(
            islandId: islandId,
            targetIrNodeId: targetIrNodeId,
            instruction: prompt
        )
    }

    /// Commits the staged preview revision to storage and notifies the caller.
    @discardableResult
    public func applyPreview() async throws -> RevisionInfo {
        guard case let .preview(sessionId, _, _, _) = phase else {
            throw HolmEngineError.shapeSessionNotFound("no-active-preview")
        }
        let rev = try await engine.commitShape(sessionId: sessionId)
        activeSessionId = nil
        stashedPreviewBeforeRefine = nil
        refinementRound = 0
        instructionHistory = []
        degradationNote = nil
        isDemoMode = false
        clearPreviewTarget()
        phase = .committed(rev)
        onCommitted?()
        return rev
    }

    /// Discards any pending preview or cancels an in-flight LLM step loop while preserving the
    /// user's prompt draft so they can tweak a phrase and regenerate without retyping.
    /// During an in-flight follow-up refinement, cancels only the refinement and restores the previous preview,
    /// unless `forceFullDiscard` is `true` (used when closing a draft slot or deleting its island).
    public func discardOrCancel(forceFullDiscard: Bool = false) async {
        if !forceFullDiscard, isRunning, stashedPreviewBeforeRefine != nil {
            let runningTask = activeTask
            cancelRunningTask()
            await runningTask?.value
            if stashedPreviewBeforeRefine != nil {
                restorePreviousPreview()
            }
            return
        }

        // Preserve the last submitted prompt draft for this scope before resetting preview state.
        let preservedInstruction = instructionHistory.first ?? lastInstruction
        let scopeKey = "\(targetIslandId ?? defaultDraftPrefix)#\(targetIrNodeId ?? "__root__")"
        if !preservedInstruction.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
           (promptDrafts[scopeKey]?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true) {
            promptDrafts[scopeKey] = preservedInstruction
        }

        let runningTask = activeTask
        cancelRunningTask()
        let sessionToDiscard = activeSessionId ?? stashedPreviewBeforeRefine?.sessionId
        activeSessionId = nil
        stashedPreviewBeforeRefine = nil
        refinementRound = 0
        instructionHistory = []
        degradationNote = nil
        isDemoMode = false
        injectMemoriesForNextRequest = true
        clearPreviewTarget()
        // Wait for any cancelled in-flight task to exit so it cannot overwrite `activeSessionId`
        // after `discardOrCancel` starts, then discard both captured and late-arriving sessions.
        await runningTask?.value
        let lateSessionId = activeSessionId
        activeSessionId = nil
        if let sessionToDiscard {
            try? await engine.discardShape(sessionId: sessionToDiscard)
        } else if case let .preview(sessionId, _, _, _) = phase {
            try? await engine.discardShape(sessionId: sessionId)
        }
        if let lateSessionId, lateSessionId != sessionToDiscard {
            try? await engine.discardShape(sessionId: lateSessionId)
        }
        phase = .idle
    }

    public func resetToIdle() {
        cancelRunningTask()
        activeSessionId = nil
        stashedPreviewBeforeRefine = nil
        refinementRound = 0
        instructionHistory = []
        degradationNote = nil
        isDemoMode = false
        injectMemoriesForNextRequest = true
        clearPreviewTarget()
        phase = .idle
    }

    private func startStepLoop(
        islandId: String?,
        targetIrNodeId: String?,
        instruction: String,
        demoClient: (any LlmCompleting)?
    ) -> Task<Void, Never> {
        cancelRunningTask()
        let staleSessionId = activeSessionId ?? stashedPreviewBeforeRefine?.sessionId
        activeSessionId = nil
        stashedPreviewBeforeRefine = nil
        refinementRound = 0
        instructionHistory = []
        isDemoMode = demoClient != nil

        self.targetIslandId = islandId
        self.targetIrNodeId = targetIrNodeId
        self.lastInstruction = instruction
        self.currentStage = .understandingIntent
        self.diffCounts = .zero
        self.degradationNote = nil
        clearPreviewTarget()
        self.phase = .running(sessionId: nil, attempt: 1, stageLabel: "正在准备精简上下文")

        let task = Task { @MainActor [weak self] in
            guard let self else { return }
            if let staleSessionId {
                try? await self.engine.discardShape(sessionId: staleSessionId)
            }
            await self.runStepLoop(
                islandId: islandId,
                targetIrNodeId: targetIrNodeId,
                instruction: instruction,
                demoClient: demoClient
            )
        }
        self.activeTask = task
        return task
    }

    private func cancelRunningTask() {
        activeTask?.cancel()
        activeTask = nil
    }

    private func runStepLoop(
        islandId: String?,
        targetIrNodeId: String?,
        instruction: String,
        demoClient: (any LlmCompleting)?
    ) async {
        let sessionClient: any LlmCompleting = if let demoClient {
            demoClient
        } else {
            (llmClient as? any LlmSessionProviding)?.makeSessionClient() ?? llmClient.makeSessionClient()
        }
        do {
            try Task.checkCancellation()
            let injectMemories = injectMemoriesForNextRequest
            // Single-shot toggle: immediately restore default ON after consuming it for this request.
            injectMemoriesForNextRequest = true
            var step = try await engine.beginShape(
                islandId: islandId,
                targetIrNodeId: targetIrNodeId,
                userInstruction: instruction,
                injectMemories: injectMemories
            )

            while case let .needLlm(sessionId, attempt, stageLabel, systemPrompt, userPrompt) = step {
                try Task.checkCancellation()
                activeSessionId = sessionId
                currentStage = .generatingStructure
                phase = .running(sessionId: sessionId, attempt: attempt, stageLabel: stageLabel)

                let rawOutput = try await completeWithSingleTimeoutRetry(
                    client: sessionClient,
                    system: systemPrompt,
                    user: userPrompt
                )
                try Task.checkCancellation()

                currentStage = .validatingGates
                step = try await engine.stepShape(sessionId: sessionId, rawLlmOutput: rawOutput)
            }

            try Task.checkCancellation()
            switch step {
            case .needLlm:
                break
            case let .readyForPreview(sessionId, summary, changeItems, counts, previewArena, note):
                activeSessionId = sessionId
                refinementRound = 0
                instructionHistory = [instruction]
                stashedPreviewBeforeRefine = nil
                diffCounts = counts
                degradationNote = note
                currentStage = .renderingPreview
                phase = .preview(
                    sessionId: sessionId,
                    summary: summary,
                    changeItems: changeItems,
                    previewArena: previewArena
                )
            case let .unsupportedCapability(reason, alternatives):
                activeSessionId = nil
                isDemoMode = false
                degradationNote = nil
                phase = .unsupported(reason: reason, alternatives: alternatives)
            case let .failed(message, diagnostics):
                activeSessionId = nil
                isDemoMode = false
                degradationNote = nil
                phase = .failed(message: message, diagnostics: diagnostics)
            }
        } catch is CancellationError {
            if let sessionId = activeSessionId {
                activeSessionId = nil
                try? await engine.discardShape(sessionId: sessionId)
            }
            isDemoMode = false
            phase = .idle
        } catch {
            if let sessionId = activeSessionId {
                activeSessionId = nil
                try? await engine.discardShape(sessionId: sessionId)
            }
            isDemoMode = false
            phase = .failed(message: error.localizedDescription, diagnostics: [])
        }
        activeTask = nil
    }

    private func completeWithSingleTimeoutRetry(
        client: any LlmCompleting,
        system: String,
        user: String
    ) async throws -> String {
        do {
            return try await client.complete(system: system, user: user)
        } catch is CancellationError {
            throw CancellationError()
        } catch {
            guard Self.isTransientTimeoutError(error) else {
                throw error
            }
            try Task.checkCancellation()
            return try await client.complete(system: system, user: user)
        }
    }

    private static func isTransientTimeoutError(_ error: Error) -> Bool {
        if let urlError = error as? URLError, urlError.code == .timedOut {
            return true
        }
        let nsError = error as NSError
        if nsError.domain == NSURLErrorDomain && nsError.code == URLError.timedOut.rawValue {
            return true
        }
        if let hubError = error as? LlmHubError, hubError.mapped.category == .timeout {
            return true
        }
        return false
    }

    private func runRefineLoop(
        sessionId: String,
        instruction: String,
        targetIrNodeId: String?,
        demoClient: (any LlmCompleting)?
    ) async {
        let sessionClient: any LlmCompleting = if let demoClient {
            demoClient
        } else {
            (llmClient as? any LlmSessionProviding)?.makeSessionClient() ?? llmClient.makeSessionClient()
        }
        do {
            try Task.checkCancellation()
            var step = try await engine.refineShape(
                sessionId: sessionId,
                followUpInstruction: instruction,
                targetIrNodeId: targetIrNodeId
            )

            while case let .needLlm(stepSessionId, attempt, stageLabel, systemPrompt, userPrompt) = step {
                try Task.checkCancellation()
                activeSessionId = stepSessionId
                currentStage = .generatingStructure
                phase = .running(sessionId: stepSessionId, attempt: attempt, stageLabel: stageLabel)

                let rawOutput = try await completeWithSingleTimeoutRetry(
                    client: sessionClient,
                    system: systemPrompt,
                    user: userPrompt
                )
                try Task.checkCancellation()

                currentStage = .validatingGates
                step = try await engine.stepShape(sessionId: stepSessionId, rawLlmOutput: rawOutput)
            }

            try Task.checkCancellation()
            switch step {
            case .needLlm:
                break
            case let .readyForPreview(newSessionId, summary, changeItems, counts, previewArena, note):
                activeSessionId = newSessionId
                refinementRound += 1
                instructionHistory.append(instruction)
                stashedPreviewBeforeRefine = nil
                diffCounts = counts
                degradationNote = note
                currentStage = .renderingPreview
                clearPreviewTarget()
                if self.targetIslandId == nil {
                    self.targetIrNodeId = nil
                }
                phase = .preview(
                    sessionId: newSessionId,
                    summary: summary,
                    changeItems: changeItems,
                    previewArena: previewArena
                )
            case let .unsupportedCapability(reason, alternatives):
                activeSessionId = stashedPreviewBeforeRefine?.sessionId
                phase = .unsupported(reason: reason, alternatives: alternatives)
            case let .failed(message, diagnostics):
                activeSessionId = stashedPreviewBeforeRefine?.sessionId
                phase = .failed(message: message, diagnostics: diagnostics)
            }
        } catch is CancellationError {
            try? await engine.cancelRefine(sessionId: sessionId)
            restorePreviousPreview()
        } catch {
            try? await engine.cancelRefine(sessionId: sessionId)
            activeSessionId = stashedPreviewBeforeRefine?.sessionId
            phase = .failed(message: error.localizedDescription, diagnostics: [])
        }
        activeTask = nil
    }
}
