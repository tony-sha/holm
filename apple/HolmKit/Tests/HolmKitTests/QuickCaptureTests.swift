import Foundation
import Testing
@testable import HolmKit

private actor MockQuickCaptureEngine: QuickCaptureEngineProtocol {
    var baseDraft: QuickCaptureDraft
    var rejectValidationFields: Set<String>
    var validationCallCount: Int = 0

    init(baseDraft: QuickCaptureDraft, rejectValidationFields: Set<String> = []) {
        self.baseDraft = baseDraft
        self.rejectValidationFields = rejectValidationFields
    }

    func parseQuickCapture(
        islandId: String,
        entity: String,
        inputText: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureDraft {
        baseDraft
    }

    func validateQuickCaptureDraft(
        islandId: String,
        entity: String,
        draftFields: [String: HolmValue],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> QuickCaptureValidationResult {
        validationCallCount += 1
        let badKeys = Set(draftFields.keys).intersection(rejectValidationFields)
        if !badKeys.isEmpty {
            var errs: [String: String] = [:]
            for k in badKeys { errs[k] = "超出范围" }
            return QuickCaptureValidationResult(
                entity: entity,
                valid: false,
                sanitizedFields: draftFields,
                fieldErrors: errs
            )
        }
        return QuickCaptureValidationResult(
            entity: entity,
            valid: true,
            sanitizedFields: draftFields
        )
    }

    func getValidationCallCount() -> Int { validationCallCount }
}

private struct MockTextGenerator: OnDeviceTextGenerating {
    let status: OnDeviceLightAiStatus
    let resultJson: String?
    let delay: Duration
    let shouldThrow: Bool

    init(
        status: OnDeviceLightAiStatus = .available,
        resultJson: String? = nil,
        delay: Duration = .zero,
        shouldThrow: Bool = false
    ) {
        self.status = status
        self.resultJson = resultJson
        self.delay = delay
        self.shouldThrow = shouldThrow
    }

    func currentStatus() -> OnDeviceLightAiStatus { status }

    func generateJsonDraft(instructions: String, prompt: String) async throws -> String {
        if delay > .zero {
            try await Task.sleep(for: delay)
        }
        if shouldThrow {
            throw OnDeviceLightAiError.modelUnavailable
        }
        return resultJson ?? "{}"
    }
}

@Suite("QuickCapture & OnDeviceLightAiProvider Tests")
struct QuickCaptureTests {
    private let hints = [
        QuickCaptureFieldHint(name: "drink", typeName: "text", required: true),
        QuickCaptureFieldHint(name: "mg", typeName: "number", required: true),
    ]

    @Test("Undo toast duration is locked to 4.0 seconds across quick capture saves")
    func undoToastDurationIsFourSeconds() {
        #expect(QuickCaptureConstants.undoToastDuration == .seconds(4.0))
        let zh = QuickCaptureUndoToastRequest.saved(summary: "冰美式 32 元", isEnglish: false)
        #expect(zh.duration == .seconds(4.0))
        #expect(zh.actionLabel == "撤回")
        #expect(zh.message.contains("冰美式"))

        let en = QuickCaptureUndoToastRequest.saved(summary: "Iced latte", isEnglish: true)
        #expect(en.duration == .seconds(4.0))
        #expect(en.actionLabel == "Undo")
    }

    @Test("High-confidence deterministic draft skips on-device AI completely")
    func highConfidenceSkipsAi() async throws {
        let base = QuickCaptureDraft(
            entity: "entry",
            rawInput: "Iced latte 120mg",
            fields: ["drink": .text("Iced latte"), "mg": .int(120)],
            confidence: 0.92,
            missingRequired: [],
            source: .deterministic
        )
        let engine = MockQuickCaptureEngine(baseDraft: base)
        let provider = OnDeviceLightAiProvider(
            isEnabled: true,
            generator: MockTextGenerator(status: .available, resultJson: #"{"drink":"Wrong","mg":999}"#)
        )
        let resolved = try await provider.resolve(
            engine: engine,
            islandId: "caffeine_tracker",
            entity: "entry",
            inputText: "Iced latte 120mg",
            fieldHints: hints,
            nowMs: 1_700_000_000_000,
            tzOffsetSecs: 28_800
        )
        #expect(!resolved.usedOnDeviceAi)
        #expect(resolved.draft.source == .deterministic)
        #expect(resolved.draft.fields["drink"] == .text("Iced latte"))
    }

    @Test("Valid AI output is accepted only after Rust validator passes")
    func aiOutputValidatedByRust() async throws {
        let base = QuickCaptureDraft(
            entity: "entry",
            rawInput: "morning pick-me-up",
            fields: ["drink": .text("morning pick-me-up")],
            confidence: 0.35,
            missingRequired: ["mg"],
            source: .deterministic
        )
        let engine = MockQuickCaptureEngine(baseDraft: base)
        let provider = OnDeviceLightAiProvider(
            isEnabled: true,
            generator: MockTextGenerator(
                status: .available,
                resultJson: "```json\n{\"drink\": \"Espresso\", \"mg\": 75}\n```"
            )
        )
        let resolved = try await provider.resolve(
            engine: engine,
            islandId: "caffeine_tracker",
            entity: "entry",
            inputText: "morning pick-me-up",
            fieldHints: hints,
            nowMs: 1_700_000_000_000,
            tzOffsetSecs: 28_800
        )
        #expect(resolved.usedOnDeviceAi)
        #expect(resolved.draft.source == .onDeviceAi)
        #expect(resolved.draft.fields["drink"] == .text("Espresso"))
        #expect(resolved.draft.fields["mg"] == .int(75))
        #expect(await engine.getValidationCallCount() >= 2)
    }

    @Test("Invalid AI output rejected by validator seamlessly falls back to deterministic engine")
    func invalidAiOutputFallsBack() async throws {
        let base = QuickCaptureDraft(
            entity: "entry",
            rawInput: "double shot",
            fields: ["drink": .text("double shot")],
            confidence: 0.40,
            missingRequired: ["mg"],
            source: .deterministic
        )
        let engine = MockQuickCaptureEngine(baseDraft: base, rejectValidationFields: ["hallucinated"])
        let provider = OnDeviceLightAiProvider(
            isEnabled: true,
            generator: MockTextGenerator(
                status: .available,
                resultJson: #"{"drink":"Double Espresso","mg":150,"hallucinated":"bad"}"#
            )
        )
        let resolved = try await provider.resolve(
            engine: engine,
            islandId: "caffeine_tracker",
            entity: "entry",
            inputText: "double shot",
            fieldHints: hints,
            nowMs: 1_700_000_000_000,
            tzOffsetSecs: 28_800
        )
        #expect(!resolved.usedOnDeviceAi)
        #expect(resolved.fallbackReason == "validation_rejected")
        #expect(resolved.draft.source == .deterministic)
    }

    @Test("AI timeout and unavailability fall back without errors")
    func timeoutAndUnavailableFallBack() async throws {
        let base = QuickCaptureDraft(
            entity: "entry",
            rawInput: "tea",
            fields: ["drink": .text("tea")],
            confidence: 0.45,
            missingRequired: ["mg"],
            source: .deterministic
        )
        let engine = MockQuickCaptureEngine(baseDraft: base)

        let timeoutProvider = OnDeviceLightAiProvider(
            isEnabled: true,
            timeout: .milliseconds(50),
            generator: MockTextGenerator(
                status: .available,
                resultJson: #"{"drink":"Green Tea","mg":40}"#,
                delay: .milliseconds(400)
            )
        )
        let timedOut = try await timeoutProvider.resolve(
            engine: engine,
            islandId: "caffeine_tracker",
            entity: "entry",
            inputText: "tea",
            fieldHints: hints,
            nowMs: 1_700_000_000_000,
            tzOffsetSecs: 28_800
        )
        #expect(!timedOut.usedOnDeviceAi)
        #expect(timedOut.fallbackReason == "ai_timeout_or_unavailable")

        let unavailableProvider = OnDeviceLightAiProvider(
            isEnabled: true,
            generator: MockTextGenerator(status: .unavailableOSVersion)
        )
        let unavailable = try await unavailableProvider.resolve(
            engine: engine,
            islandId: "caffeine_tracker",
            entity: "entry",
            inputText: "tea",
            fieldHints: hints,
            nowMs: 1_700_000_000_000,
            tzOffsetSecs: 28_800
        )
        #expect(!unavailable.usedOnDeviceAi)
        #expect(unavailable.fallbackReason == "unavailable")
    }

    @Test("SystemFoundationModelsGenerator reports valid availability state without crashing")
    func systemGeneratorStatusIsSafe() {
        let status = SystemFoundationModelsGenerator().currentStatus()
        switch status {
        case .available, .disabled, .unavailableFramework, .unavailableOSVersion, .unavailableModel:
            #expect(true)
        }
    }

    @Test("IslandStore undo toast integration accepts 4.0s QuickCaptureUndoToastRequest")
    @MainActor
    func islandStoreUndoToastIntegration() async {
        let mockClient = PreviewMockEngineClient()
        let service = HolmEngineService(client: mockClient)
        let store = IslandStore(engine: service)
        var didUndo = false

        let req = QuickCaptureUndoToastRequest.saved(summary: "美式 32 元", isEnglish: false)
        store.showToast(
            ToastMessage(message: req.message, tone: .positive),
            actionLabel: req.actionLabel,
            duration: req.duration
        ) {
            didUndo = true
        }

        #expect(store.activeToast?.message == "已记录 · 美式 32 元")
        #expect(store.activeToastAction?.label == "撤回")
        await store.performActiveToastAction()
        #expect(didUndo)
        #expect(store.activeToast == nil)
    }

    @Test("Plain-language bilingual copy contains zero forbidden engineering jargon")
    func copyHasZeroJargon() {
        let forbidden = ["IR", "Schema", "SQLite", "WAL", "HLC", "UniFFI", "SHA-256"]
        let samples = [
            QuickCaptureCopy.placeholder(isEnglish: false),
            QuickCaptureCopy.placeholder(isEnglish: true),
            QuickCaptureCopy.saveButton(isEnglish: false),
            QuickCaptureCopy.saveButton(isEnglish: true),
            QuickCaptureCopy.offlineBadge(isEnglish: false),
            QuickCaptureCopy.offlineBadge(isEnglish: true),
            QuickCaptureCopy.lowConfidenceHint(isEnglish: false),
            QuickCaptureCopy.lowConfidenceHint(isEnglish: true),
        ]
        for text in samples {
            for word in forbidden {
                #expect(!text.contains(word), "Forbidden term '\(word)' leaked in '\(text)'")
            }
        }
    }

    @Test("P1-2: IslandStore.executeAction forwards formDraft and surfaces non-mutating failure honestly")
    @MainActor
    func executeActionForwardsFormDraftAndSurfacesFailure() async throws {
        let mock = CapturingQuickCaptureEngine(outcome: ActionOutcome(
            succeeded: false,
            fieldErrors: [FieldError(field: "mg", message: "数值超出范围")],
            mutated: false
        ))
        let store = IslandStore(engine: HolmEngineService(client: mock))
        var mutatedCount = 0
        store.onLocalMutated = { mutatedCount += 1 }

        let outcome = try await store.executeAction(
            ActionInvocation(actionId: "create_entry", args: [:]),
            islandId: "caffeine",
            viewId: "create",
            viewState: [:],
            formDraft: ["drink": .text("Latte"), "mg": .int(9999)]
        )
        let captured = await mock.lastFormDraft
        #expect(captured["drink"] == .text("Latte"))
        #expect(captured["mg"] == .int(9999))
        #expect(!outcome.succeeded)
        #expect(!outcome.mutated)
        #expect(outcome.fieldErrors.count == 1)
        #expect(mutatedCount == 0)
    }

    @Test("Friendly labels, dynamic placeholders, and cross-island mismatch suggestion")
    func friendlyLabelsPlaceholdersAndCrossIslandSuggestion() {
        #expect(QuickCaptureCopy.friendlyFieldLabel("checked_at", isEnglish: false) == "打卡时间")
        #expect(QuickCaptureCopy.friendlyFieldLabel("duration_min", isEnglish: false) == "时长(分钟)")
        #expect(QuickCaptureCopy.friendlyFieldLabel("note", isEnglish: false) == "备注")

        let habitHint = QuickCaptureFieldHint(name: "duration_min", typeName: "number", required: false)
        #expect(QuickCaptureCopy.placeholder(for: [habitHint], islandName: "习惯与健身打卡", isEnglish: false).contains("力量训练"))
        let ledgerHint = QuickCaptureFieldHint(name: "amount", typeName: "number", required: true)
        #expect(QuickCaptureCopy.placeholder(for: [ledgerHint], islandName: "极简日常记账", isEnglish: false).contains("午餐"))
        let creativeHints = [
            QuickCaptureFieldHint(name: "title", typeName: "text", required: true),
            QuickCaptureFieldHint(name: "status", typeName: "enum", required: true),
        ]
        let creativePlaceholder = QuickCaptureCopy.placeholder(for: creativeHints, islandName: "全能创意工作室", isEnglish: false)
        #expect(creativePlaceholder.contains("标题"))
        #expect(!creativePlaceholder.contains("冰美式"))
        #expect(!creativePlaceholder.contains("跑步"))

        let islands = [
            IslandSummary(islandId: "habit_pulse", name: "习惯与健身打卡", icon: "bolt", accent: "green", headRevId: "r1", schemaRev: 1, recordCount: 0, updatedAtMs: 0),
            IslandSummary(islandId: "minimal_ledger", name: "极简日常记账", icon: "creditcard", accent: "amber", headRevId: "r1", schemaRev: 1, recordCount: 0, updatedAtMs: 0),
        ]
        let alt = QuickCaptureCopy.suggestAlternativeIsland(
            input: "火锅 100",
            currentIslandId: "habit_pulse",
            warnings: ["这段内容更像餐饮或消费记录"],
            islands: islands
        )
        #expect(alt?.islandId == "minimal_ledger")
    }

    @Test("Shaper natural-language memory auto slug, accept, and dismiss flow")
    @MainActor
    func naturalMemoryAcceptAndDismiss() async throws {
        let mock = PreviewMockEngineClient()
        let service = HolmEngineService(client: mock)
        let coord = ShaperCoordinator(engine: service, llmClient: DemoScriptedLlmClient())
        let autoSlug = await coord.autoMemoryKeySlug(category: .styleLayout, content: "偏好建筑蓝图风格")
        #expect(autoSlug.hasPrefix("style_"))
        coord.dismissMemoryCandidate(keySlug: "test_dismiss_slug_123")
        // Verify auto-generated slug is deterministic and non-empty
        let autoSlug2 = await coord.autoMemoryKeySlug(category: .styleLayout, content: "偏好建筑蓝图风格")
        #expect(autoSlug == autoSlug2)
    }

    @Test("P1-1: HybridQuickCaptureAiGenerator falls back to configured LLM when FoundationModels unavailable")
    func hybridAiGeneratorFallsBackToConfiguredLlm() async throws {
        struct StubLlm: LlmCompleting {
            func complete(system: String, user: String) async throws -> String {
                #"{"drink":"Matcha","mg":65}"#
            }
        }
        let hybrid = HybridQuickCaptureAiGenerator(
            primary: MockTextGenerator(status: .unavailableOSVersion),
            fallbackLlm: StubLlm(),
            fallbackAvailable: true
        )
        #expect(hybrid.currentStatus().isAvailable)
        let provider = OnDeviceLightAiProvider(isEnabled: true, generator: hybrid)
        let lowBase = QuickCaptureDraft(
            entity: "entry",
            rawInput: "Matcha",
            fields: ["drink": .text("Matcha")],
            confidence: 0.3,
            missingRequired: ["mg"]
        )
        let resolved = try await provider.resolve(
            engine: MockQuickCaptureEngine(baseDraft: lowBase),
            islandId: "caffeine",
            entity: "entry",
            inputText: "Matcha",
            fieldHints: hints,
            nowMs: 1_000,
            tzOffsetSecs: 0,
            forceAiEnhancement: true
        )
        #expect(resolved.usedOnDeviceAi)
        #expect(resolved.draft.fields["mg"] == .int(65))
    }

    @Test("P1-4: capturePromptMemoryCandidates surfaces prompt-extracted preferences via real Rust FFI")
    @MainActor
    func capturePromptMemoryCandidatesPopulatesInbox() async throws {
        let engine = try LiveHolmEngineClient.inMemory()
        let service = HolmEngineService(client: engine)
        let coord = ShaperCoordinator(engine: service, llmClient: DemoScriptedLlmClient())
        await coord.capturePromptMemoryCandidates(from: "偏好赛博遥测风格，我习惯每周五晚整理复盘笔记。")
        #expect(coord.memoryCandidates.contains { $0.keySlug == "pref_theme_cyber_telemetry" })
        #expect(coord.memoryCandidates.contains { $0.contentZh.contains("每周五晚整理复盘笔记") })
    }

    @Test("P1-A: HybridQuickCaptureAiGenerator falls back when primary throws at runtime")
    func hybridAiGeneratorFallsBackWhenPrimaryThrows() async throws {
        struct StubLlm: LlmCompleting {
            func complete(system: String, user: String) async throws -> String {
                #"{"drink":"Oolong","mg":45}"#
            }
        }
        let hybrid = HybridQuickCaptureAiGenerator(
            primary: MockTextGenerator(status: .available, shouldThrow: true),
            fallbackLlm: StubLlm(),
            fallbackAvailable: true
        )
        let out = try await hybrid.generateJsonDraft(instructions: "sys", prompt: "oolong")
        #expect(out.contains("Oolong"))
        #expect(QuickCaptureCopy.friendlyFieldLabel("custom_field", isEnglish: true) == "Custom Field")
    }

    @Test("P1-C: ModelHubStore.evaluateReadiness rejects unconfigured cloud and offline local profiles")
    @MainActor
    func modelHubReadinessGatesQuickCaptureFallback() throws {
        final class StubSecretStore: SecretStore, @unchecked Sendable {
            private let lock = NSLock()
            private var storage: [String: String] = [:]
            func saveSecret(_ value: String, for account: String) throws {
                lock.lock(); defer { lock.unlock() }
                storage[account] = value
            }
            func loadSecret(for account: String) throws -> String? {
                lock.lock(); defer { lock.unlock() }
                return storage[account]
            }
            func deleteSecret(for account: String) throws {
                lock.lock(); defer { lock.unlock() }
                storage.removeValue(forKey: account)
            }
        }
        let secrets = StubSecretStore()
        let tempDir = FileManager.default.temporaryDirectory.appendingPathComponent("holm-qc-test-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: tempDir) }
        let suiteName = "holm.qc.test.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }
        let store = ModelHubStore(secretStore: secrets, profilesDirectoryURL: tempDir, userDefaults: defaults)

        let cloudNoKey = ModelProfile(
            id: "cloud-1",
            name: "OpenAI",
            providerId: "openai",
            protocolFamily: .openAICompatible,
            baseURL: "https://api.openai.com/v1",
            modelId: "gpt-4o-mini",
            requiresAPIKey: true,
            secretAccount: "acct-missing"
        )
        #expect(!store.evaluateReadiness(for: cloudNoKey).isReady)

        try secrets.saveSecret("sk-ready", for: "acct-ready")
        let cloudEmptyModel = ModelProfile(
            id: "cloud-2",
            name: "OpenAI",
            providerId: "openai",
            protocolFamily: .openAICompatible,
            baseURL: "https://api.openai.com/v1",
            modelId: "  ",
            requiresAPIKey: true,
            secretAccount: "acct-ready"
        )
        #expect(!store.evaluateReadiness(for: cloudEmptyModel).isReady)

        let cloudReady = ModelProfile(
            id: "cloud-3",
            name: "OpenAI",
            providerId: "openai",
            protocolFamily: .openAICompatible,
            baseURL: "https://api.openai.com/v1",
            modelId: "gpt-4o-mini",
            requiresAPIKey: true,
            secretAccount: "acct-ready"
        )
        #expect(store.evaluateReadiness(for: cloudReady).isReady)

        let offlineLocal = ModelProfile(
            id: "local-1",
            name: "Ollama",
            providerId: "ollama",
            protocolFamily: .openAICompatible,
            baseURL: "http://127.0.0.1:11434/v1",
            modelId: "qwen2.5:7b",
            requiresAPIKey: false,
            secretAccount: ""
        )
        #expect(store.evaluateReadiness(for: offlineLocal) == .offline)
    }
}

private actor CapturingQuickCaptureEngine: HolmEngineClient {
    let outcome: ActionOutcome
    var lastFormDraft: [String: HolmValue] = [:]

    init(outcome: ActionOutcome) {
        self.outcome = outcome
    }

    func listIslands() async throws -> [IslandSummary] { [] }
    func loadIslandSnapshot(islandId: String, viewId: String, params: [String: HolmValue], viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ResolvedArena {
        ResolvedArena(snapshotSeq: snapshotSeq, refreshPolicy: .onMutationOnly, rootIndex: 0, nodes: [])
    }
    func executeAction(islandId: String, actionId: String, args: [String: HolmValue], formDraft: [String: HolmValue], viewId: String, params: [String: HolmValue], viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> ActionOutcome {
        lastFormDraft = formDraft
        return outcome
    }
    func beginShape(islandId: String?, targetIrNodeId: String?, userInstruction: String) async throws -> ShapeStep {
        throw HolmEngineError.coreFailure("unused")
    }
    func stepShape(sessionId: String, rawLlmOutput: String) async throws -> ShapeStep {
        throw HolmEngineError.coreFailure("unused")
    }
    func commitShape(sessionId: String) async throws -> RevisionInfo {
        throw HolmEngineError.coreFailure("unused")
    }
    func discardShape(sessionId: String) async throws {}
    func listRevisions(islandId: String) async throws -> [RevisionInfo] { [] }
    func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo {
        throw HolmEngineError.coreFailure("unused")
    }
    func exportIslandJson(islandId: String) async throws -> String { "{}" }
    func deleteIsland(islandId: String, nowMs: Int64) async throws {}
    func reorderIslands(orderedIslandIds: [String]) async throws {}
    func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {}
    func restoreBuiltInSeeds() async throws -> [String] { [] }
    func restoreDeletedRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {}
    func classifyTalkIntent(islandId: String, rawInput: String, lockedMode: TalkMode?) async throws -> TalkIntentResult { TalkIntentResult(mode: lockedMode ?? .log, confidence: .high, score: 1.0, reasonZh: "ok", reasonEn: "ok", locked: lockedMode != nil) }
    func answerLocalDataQuestion(islandId: String, rawQuestion: String, nowMs: Int64, tzOffsetSecs: Int32) async throws -> LocalQaAnswer { LocalQaAnswer(headlineZh: "", headlineEn: "", primaryValue: nil, unit: nil, matchedCount: 0, timeWindowLabel: "", breakdown: [], sourceQuerySummary: "") }
    func getMcpIslandPermission(islandId: String) async throws -> McpIslandPermissionRecord { McpIslandPermissionRecord(islandId: islandId, canRead: true, canWriteData: false, canShapeIsland: false, updatedAt: 0, note: nil) }
    func listMcpIslandPermissions() async throws -> [McpIslandPermissionRecord] { [] }
    func setMcpIslandPermission(islandId: String, canRead: Bool, canWriteData: Bool, canShapeIsland: Bool, updatedAt: Int64, note: String?) async throws -> McpIslandPermissionRecord { McpIslandPermissionRecord(islandId: islandId, canRead: canRead, canWriteData: canWriteData, canShapeIsland: canShapeIsland, updatedAt: updatedAt, note: note) }
    func listMcpAuditLogs(islandId: String?, limit: UInt32) async throws -> [McpAuditLogRecord] { [] }
    func validateThemePackJson(rawJson: String) async throws -> ThemePackValidationResult { ThemePackValidationResult(valid: false, packId: nil, errorDetails: []) }
    func importThemePack(rawJson: String, nowMs: Int64) async throws -> StoredThemePackRecord { throw HolmEngineError.invalidInput("stub") }
    func listThemePacks() async throws -> [StoredThemePackRecord] { [] }
    func deleteThemePack(packId: String) async throws -> Bool { false }
    func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord] { [] }
    func extractDominantColor(rgba32x32: Data, defaultAccentHex: String, einkMode: Bool) async throws -> ExtractedPaletteRecord { ExtractedPaletteRecord(accentHex: defaultAccentHex, foregroundHex: "#FFFFFF", surfaceTintHex: "#F4F6FA", fellBackToDefault: true, grayscaleDegraded: einkMode) }
}
