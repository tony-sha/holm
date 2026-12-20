import Foundation
import Observation

/// Observable MainActor coordinator driving Rust's synchronous Step Loop (`beginShape` -> `stepShape`)
/// with Swift `async/await` and native `Task` cancellation (zero cross-FFI callbacks).
@Observable
@MainActor
public final class ShaperCoordinator {
    public enum Phase: Sendable, Equatable {
        case idle
        case running(sessionId: String?, attempt: UInt8, stageLabel: String)
        case preview(
            sessionId: String,
            summary: String,
            changeItems: [ChangeSummaryItem],
            previewArena: ResolvedArena
        )
        case failed(message: String, diagnostics: [DiagnosticError])
        case committed(RevisionInfo)
    }

    private struct PreviewSnapshot: Sendable, Equatable {
        let sessionId: String
        let summary: String
        let changeItems: [ChangeSummaryItem]
        let previewArena: ResolvedArena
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

    /// Invoked after a Shaper preview is committed as a new revision (a local write that sync must push).
    public var onCommitted: (@MainActor () -> Void)?

    private let engine: HolmEngineService
    private let llmClient: any LlmCompleting
    private var activeTask: Task<Void, Never>?
    private var activeSessionId: String?
    private var stashedPreviewBeforeRefine: PreviewSnapshot?
    private var activeDemoDelay: Duration = .milliseconds(350)

    public init(engine: HolmEngineService, llmClient: any LlmCompleting) {
        self.engine = engine
        self.llmClient = llmClient
    }

    public var isRunning: Bool {
        if case .running = phase { return true }
        return false
    }

    public var isPreviewReady: Bool {
        if case .preview = phase { return true }
        return false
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
            refinementRound: refinementRound,
            instructionHistory: instructionHistory,
            lastInstruction: lastInstruction
        )

        let effectiveTarget = targetIrNodeId ?? self.targetIrNodeId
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
                targetIrNodeId: targetIrNodeId,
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
        phase = .preview(
            sessionId: stashed.sessionId,
            summary: stashed.summary,
            changeItems: stashed.changeItems,
            previewArena: stashed.previewArena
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
        isDemoMode = false
        phase = .committed(rev)
        onCommitted?()
        return rev
    }

    /// Discards any pending preview or cancels an in-flight LLM step loop.
    /// During an in-flight follow-up refinement, cancels only the refinement and restores the previous preview.
    public func discardOrCancel() async {
        if isRunning, stashedPreviewBeforeRefine != nil {
            let runningTask = activeTask
            cancelRunningTask()
            await runningTask?.value
            if stashedPreviewBeforeRefine != nil {
                restorePreviousPreview()
            }
            return
        }

        cancelRunningTask()
        let sessionToDiscard = activeSessionId ?? stashedPreviewBeforeRefine?.sessionId
        activeSessionId = nil
        stashedPreviewBeforeRefine = nil
        refinementRound = 0
        instructionHistory = []
        isDemoMode = false
        if let sessionToDiscard {
            try? await engine.discardShape(sessionId: sessionToDiscard)
        } else if case let .preview(sessionId, _, _, _) = phase {
            try? await engine.discardShape(sessionId: sessionId)
        }
        phase = .idle
    }

    public func resetToIdle() {
        cancelRunningTask()
        activeSessionId = nil
        stashedPreviewBeforeRefine = nil
        refinementRound = 0
        instructionHistory = []
        isDemoMode = false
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
            var step = try await engine.beginShape(
                islandId: islandId,
                targetIrNodeId: targetIrNodeId,
                userInstruction: instruction
            )

            while case let .needLlm(sessionId, attempt, stageLabel, systemPrompt, userPrompt) = step {
                try Task.checkCancellation()
                activeSessionId = sessionId
                phase = .running(sessionId: sessionId, attempt: attempt, stageLabel: stageLabel)

                let rawOutput = try await sessionClient.complete(system: systemPrompt, user: userPrompt)
                try Task.checkCancellation()

                step = try await engine.stepShape(sessionId: sessionId, rawLlmOutput: rawOutput)
            }

            try Task.checkCancellation()
            switch step {
            case .needLlm:
                break
            case let .readyForPreview(sessionId, summary, changeItems, previewArena):
                activeSessionId = sessionId
                refinementRound = 0
                instructionHistory = [instruction]
                stashedPreviewBeforeRefine = nil
                phase = .preview(
                    sessionId: sessionId,
                    summary: summary,
                    changeItems: changeItems,
                    previewArena: previewArena
                )
            case let .failed(message, diagnostics):
                activeSessionId = nil
                isDemoMode = false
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
                phase = .running(sessionId: stepSessionId, attempt: attempt, stageLabel: stageLabel)

                let rawOutput = try await sessionClient.complete(system: systemPrompt, user: userPrompt)
                try Task.checkCancellation()

                step = try await engine.stepShape(sessionId: stepSessionId, rawLlmOutput: rawOutput)
            }

            try Task.checkCancellation()
            switch step {
            case .needLlm:
                break
            case let .readyForPreview(newSessionId, summary, changeItems, previewArena):
                activeSessionId = newSessionId
                refinementRound += 1
                instructionHistory.append(instruction)
                stashedPreviewBeforeRefine = nil
                phase = .preview(
                    sessionId: newSessionId,
                    summary: summary,
                    changeItems: changeItems,
                    previewArena: previewArena
                )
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
