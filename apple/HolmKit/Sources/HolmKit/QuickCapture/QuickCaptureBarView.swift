import SwiftUI

/// Unified Talk-to-Your-Island entry bar (`[ 记 | 问 | 塑 ]`) reusable across the main island
/// topbar, macOS MenuBarExtra popover, and `⌘K` Command Palette.
///
/// Design invariants (v0.5.0 §1):
/// - Auto-classifies input via offline Rust `classifyTalkIntent` (<0.5ms, 0 tokens, 0 network).
/// - Manually clicking `记` / `问` / `塑` locks that mode until cleared or toggled again.
/// - Question/stat words strictly block direct DB writes; ambiguous inputs (`score < 0.62`)
///   surface dual-choice capsules `[ 作为记录保存 ]` / `[ 仅查询统计 ]`.
/// - Uses `TextField.onSubmit` so Chinese IME candidate confirmation never triggers submission.
/// - Log commits emit a 4.0s Undo toast request.
public struct QuickCaptureBarView: View {
    public let islandId: String
    public let entity: String
    public let islandName: String?
    public let islandSummaries: [IslandSummary]
    public let fieldHints: [QuickCaptureFieldHint]
    public let engine: any QuickCaptureEngineProtocol
    public let talkEngine: (any TalkEngineProtocol)?
    public let aiProvider: OnDeviceLightAiProvider
    public let isEnglish: Bool
    public let compact: Bool
    public let onSave: @MainActor ([String: HolmValue], QuickCaptureUndoToastRequest) async -> Bool
    public let onOpenForm: (([String: HolmValue]) -> Void)?
    public let onSwitchIsland: (@MainActor (String) -> Void)?
    public let onShape: (@MainActor (String) -> Void)?
    public let onPolishAnswer: (@MainActor (TalkPolishPayload) async -> String?)?

    @State private var inputText: String = ""
    @State private var lockedMode: TalkMode?
    @State private var intentResult: TalkIntentResult?
    @State private var showAmbiguousChoices: Bool = false
    @State private var resolution: QuickCaptureResolution?
    @State private var qaAnswer: LocalQaAnswer?
    @State private var polishedHeadline: String?
    @State private var isQuerying: Bool = false
    @State private var isPolishing: Bool = false
    @State private var isParsing: Bool = false
    @State private var isAiParsing: Bool = false
    @State private var isSaving: Bool = false
    @State private var errorText: String?
    @State private var debounceTask: Task<Void, Never>?
    @State private var aiParseTask: Task<Void, Never>?
    @State private var aiParseGeneration: UInt64 = 0
    @FocusState private var isInputFocused: Bool

    public init(
        islandId: String,
        entity: String,
        islandName: String? = nil,
        islandSummaries: [IslandSummary] = [],
        fieldHints: [QuickCaptureFieldHint] = [],
        engine: any QuickCaptureEngineProtocol,
        talkEngine: (any TalkEngineProtocol)? = nil,
        aiProvider: OnDeviceLightAiProvider = OnDeviceLightAiProvider(),
        isEnglish: Bool = HolmKitL10n.isEnglish(),
        compact: Bool = false,
        onSave: @escaping @MainActor ([String: HolmValue], QuickCaptureUndoToastRequest) async -> Bool,
        onOpenForm: (([String: HolmValue]) -> Void)? = nil,
        onSwitchIsland: (@MainActor (String) -> Void)? = nil,
        onShape: (@MainActor (String) -> Void)? = nil,
        onPolishAnswer: (@MainActor (TalkPolishPayload) async -> String?)? = nil
    ) {
        self.islandId = islandId
        self.entity = entity
        self.islandName = islandName
        self.islandSummaries = islandSummaries
        self.fieldHints = fieldHints
        self.engine = engine
        self.talkEngine = talkEngine
        self.aiProvider = aiProvider
        self.isEnglish = isEnglish
        self.compact = compact
        self.onSave = onSave
        self.onOpenForm = onOpenForm
        self.onSwitchIsland = onSwitchIsland
        self.onShape = onShape
        self.onPolishAnswer = onPolishAnswer
    }

    private var activeTalkEngine: (any TalkEngineProtocol)? {
        talkEngine ?? (engine as? any TalkEngineProtocol)
    }

    private var effectiveMode: TalkMode {
        if let lockedMode { return lockedMode }
        return intentResult?.mode ?? .log
    }

    private var canSubmit: Bool {
        let trimmed = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, !isSaving, !isQuerying else { return false }
        if showAmbiguousChoices {
            return true
        }
        switch effectiveMode {
        case .log:
            if let intentResult, TalkIntentGuards.shouldShowAmbiguousChoices(result: intentResult) {
                return true
            }
            guard let resolution else { return false }
            return resolution.draft.isReadyToSave && (resolution.validation?.valid ?? true)
        case .ask:
            return activeTalkEngine != nil
        case .shape:
            return onShape != nil
        }
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: compact ? 6 : DesignTokens.Spacing.xs) {
            HStack(spacing: DesignTokens.Spacing.sm) {
                intentChipStrip

                TextField(
                    TalkCopy.placeholder(
                        lockedMode: lockedMode,
                        fieldHints: fieldHints,
                        islandName: islandName,
                        isEnglish: isEnglish
                    ),
                    text: $inputText
                )
                .textFieldStyle(.plain)
                .font(compact ? .caption : .subheadline)
                .focused($isInputFocused)
                .onSubmit {
                    Task { await handleSubmit() }
                }

                if !inputText.isEmpty {
                    Button {
                        clearInput()
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.caption)
                            .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(isEnglish ? "Clear input" : "清空输入")
                }

                if isParsing || isSaving || isQuerying {
                    ProgressView()
                        .controlSize(.small)
                }

                Button {
                    Task { await handleSubmit() }
                } label: {
                    Text(TalkCopy.submitTitle(mode: effectiveMode, isEnglish: isEnglish))
                        .font(.caption.weight(.semibold))
                }
                .buttonStyle(.borderedProminent)
                .controlSize(compact ? .mini : .small)
                .disabled(!canSubmit)
            }
            .padding(.horizontal, compact ? DesignTokens.Spacing.sm : DesignTokens.Spacing.md)
            .padding(.vertical, compact ? 6 : DesignTokens.Spacing.sm)
            .background(
                DesignTokens.cardBackground,
                in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
            )
            .overlay(
                RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                    .strokeBorder(
                        isInputFocused ? Color.accentColor.opacity(0.6) : DesignTokens.subtleBorder,
                        lineWidth: 1
                    )
            )

            let trimmed = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmed.isEmpty {
                if showAmbiguousChoices || isCurrentlyAmbiguous {
                    ambiguousChoiceStrip(for: trimmed)
                } else if let qaAnswer {
                    qaAnswerCard(for: qaAnswer)
                } else if effectiveMode == .shape {
                    shapeHintStrip(for: trimmed)
                } else if effectiveMode == .ask {
                    askHintStrip
                } else if let resolution {
                    previewStrip(for: resolution)
                }
            }

            if let errorText {
                Text(errorText)
                    .font(.caption2)
                    .foregroundStyle(DesignTokens.toneColor(.warning))
                    .lineLimit(2)
            }
        }
        .onChange(of: inputText) { _, newValue in
            schedulePreviewParse(for: newValue)
        }
        .onDisappear {
            debounceTask?.cancel()
            cancelAiParse()
        }
    }

    private var isCurrentlyAmbiguous: Bool {
        guard lockedMode == nil, let intentResult else { return false }
        return TalkIntentGuards.shouldShowAmbiguousChoices(result: intentResult)
    }

    private var intentChipStrip: some View {
        HStack(spacing: 2) {
            ForEach([TalkMode.log, TalkMode.ask, TalkMode.shape], id: \.self) { mode in
                let isSelected = effectiveMode == mode
                let isLocked = lockedMode == mode
                Button {
                    toggleModeLock(mode)
                } label: {
                    HStack(spacing: 2) {
                        Text(TalkCopy.chipTitle(mode, isEnglish: isEnglish))
                            .font(.caption2.weight(isSelected ? .semibold : .regular))
                        if isLocked {
                            Image(systemName: "lock.fill")
                                .font(.system(size: 8))
                        }
                    }
                    .padding(.horizontal, compact ? 5 : 7)
                    .padding(.vertical, 3)
                    .background(
                        isSelected ? chipTint(mode).opacity(isLocked ? 0.24 : 0.14) : Color.clear,
                        in: Capsule()
                    )
                    .foregroundStyle(isSelected ? chipTint(mode) : .secondary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(
                    isLocked
                        ? TalkCopy.lockedBadge(mode: mode, isEnglish: isEnglish)
                        : TalkCopy.chipTitle(mode, isEnglish: isEnglish)
                )
            }
        }
        .padding(2)
        .background(DesignTokens.subtleBorder.opacity(0.6), in: Capsule())
    }

    private func chipTint(_ mode: TalkMode) -> Color {
        switch mode {
        case .log: return DesignTokens.toneColor(.positive)
        case .ask: return .accentColor
        case .shape: return DesignTokens.toneColor(.warning)
        }
    }

    private func toggleModeLock(_ mode: TalkMode) {
        lockedMode = TalkIntentGuards.toggledLock(current: lockedMode, tapped: mode)
        showAmbiguousChoices = false
        qaAnswer = nil
        polishedHeadline = nil
        errorText = nil
        let trimmed = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
            Task { await runClassifyAndParse(for: trimmed) }
        }
    }

    @ViewBuilder
    private func ambiguousChoiceStrip(for text: String) -> some View {
        HStack(spacing: 8) {
            Text(
                isEnglish
                    ? ((intentResult.map { $0.reasonEn }.flatMap { $0.localizedCaseInsensitiveContains("confidence") ? nil : $0 }) ?? "Not sure whether to log or ask — choose one (nothing saved yet):")
                    : ((intentResult.map { $0.reasonZh }.flatMap { $0.contains("置信度") ? nil : $0 }) ?? "不确定是记一笔还是提问，请选择（不会自动写入）：")
            )
            .font(.caption2)
            .foregroundStyle(.secondary)
            .lineLimit(1)

            Spacer(minLength: 4)

            Button {
                showAmbiguousChoices = false
                lockedMode = .log
                Task { await commitLogDraft(for: text) }
            } label: {
                Text(TalkCopy.saveAsRecordChoice(isEnglish: isEnglish))
                    .font(.caption2.weight(.semibold))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(DesignTokens.toneColor(.positive).opacity(0.14), in: Capsule())
                    .foregroundStyle(DesignTokens.toneColor(.positive))
            }
            .buttonStyle(.plain)

            Button {
                showAmbiguousChoices = false
                lockedMode = .ask
                Task { await runLocalQa(for: text) }
            } label: {
                Text(TalkCopy.queryOnlyChoice(isEnglish: isEnglish))
                    .font(.caption2.weight(.semibold))
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(Color.accentColor.opacity(0.14), in: Capsule())
                    .foregroundStyle(Color.accentColor)
            }
            .buttonStyle(.plain)
        }
    }

    @ViewBuilder
    private var askHintStrip: some View {
        HStack(spacing: 6) {
            Label(TalkCopy.localOnlyBadge(isEnglish: isEnglish), systemImage: "lock.shield")
                .font(.caption2.weight(.semibold))
                .foregroundStyle(Color.accentColor)
            Text(
                isEnglish
                    ? "Press Return to run a private local summary (never saves a record)."
                    : "按回车在本机安全统计，不会写入记录。"
            )
            .font(.caption2)
            .foregroundStyle(.secondary)
            .lineLimit(1)
        }
    }

    @ViewBuilder
    private func shapeHintStrip(for text: String) -> some View {
        HStack(spacing: 8) {
            Label(
                TalkCopy.instantPreviewBadge(isEnglish: isEnglish),
                systemImage: "bolt.fill"
            )
            .font(.caption2.weight(.semibold))
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(DesignTokens.toneColor(.warning).opacity(0.16), in: Capsule())
            .foregroundStyle(DesignTokens.toneColor(.warning))

            Text(
                isEnglish
                    ? (intentResult?.reasonEn ?? "Opens live preview without editing saved data.")
                    : (intentResult?.reasonZh ?? "仅打开实时预览，不会直接修改现有内容。")
            )
            .font(.caption2)
            .foregroundStyle(.secondary)
            .lineLimit(1)

            Spacer(minLength: 4)

            if let onShape {
                Button {
                    onShape(text)
                } label: {
                    Text(isEnglish ? "Open Preview" : "打开预览")
                        .font(.caption2.weight(.semibold))
                }
                .buttonStyle(.plain)
                .foregroundStyle(Color.accentColor)
            }
        }
    }

    @ViewBuilder
    private func qaAnswerCard(for answer: LocalQaAnswer) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Label(TalkCopy.localOnlyBadge(isEnglish: isEnglish), systemImage: "lock.shield")
                    .font(.caption2.weight(.semibold))
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Color.accentColor.opacity(0.14), in: Capsule())
                    .foregroundStyle(Color.accentColor)

                Text(answer.timeWindowLabel)
                    .font(.caption2)
                    .foregroundStyle(.secondary)

                Spacer(minLength: 4)

                if onPolishAnswer != nil || aiProvider.status.isAvailable {
                    Button {
                        Task { await polishAnswer(answer) }
                    } label: {
                        HStack(spacing: 3) {
                            Image(systemName: "sparkles")
                            Text(
                                isPolishing
                                    ? (isEnglish ? "Polishing…" : "润色中…")
                                    : TalkCopy.polishAnswerButton(isEnglish: isEnglish)
                            )
                        }
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 2)
                        .background(Color.accentColor.opacity(0.12), in: Capsule())
                        .foregroundStyle(Color.accentColor)
                    }
                    .buttonStyle(.plain)
                    .disabled(isPolishing)
                }
            }

            Text(polishedHeadline ?? (isEnglish ? answer.headlineEn : answer.headlineZh))
                .font(.caption.weight(.semibold))
                .foregroundStyle(.primary)

            if !answer.breakdown.isEmpty {
                let maxVal = answer.breakdown.map { max($0.value, 0) }.max() ?? 1
                VStack(alignment: .leading, spacing: 3) {
                    ForEach(Array(answer.breakdown.prefix(5).enumerated()), id: \.offset) { _, item in
                        HStack(spacing: 6) {
                            Text(item.label)
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                            GeometryReader { proxy in
                                let ratio = maxVal > 0 ? min(max(item.value / maxVal, 0), 1) : 0
                                RoundedRectangle(cornerRadius: 3)
                                    .fill(Color.accentColor.opacity(0.35))
                                    .frame(width: max(4, proxy.size.width * ratio), height: 6)
                                    .frame(maxHeight: .infinity, alignment: .center)
                            }
                            .frame(height: 10)
                            Text(formatNumber(item.value) + (answer.unit.map { " \($0)" } ?? ""))
                                .font(.caption2.monospacedDigit())
                                .foregroundStyle(.primary)
                        }
                    }
                }
            }
        }
        .padding(DesignTokens.Spacing.sm)
        .background(DesignTokens.subtleBorder.opacity(0.45), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
    }

    @ViewBuilder
    private func previewStrip(for resolution: QuickCaptureResolution) -> some View {
        let draft = resolution.draft
        VStack(alignment: .leading, spacing: 4) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 6) {
                    Text(draft.source.badgeTitle(isEnglish: isEnglish))
                        .font(.caption2.weight(.semibold))
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(
                            (draft.source == .onDeviceAi ? Color.accentColor : DesignTokens.toneColor(.positive))
                                .opacity(0.14),
                            in: Capsule()
                        )
                        .foregroundStyle(
                            draft.source == .onDeviceAi ? Color.accentColor : DesignTokens.toneColor(.positive)
                        )

                    ForEach(sortedFieldPairs(draft.fields), id: \.key) { pair in
                        Text("\(displayFieldLabel(pair.key, draft: draft)): \(formatValue(pair.value))")
                            .font(.caption2)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(DesignTokens.subtleBorder, in: Capsule())
                            .foregroundStyle(.primary)
                    }

                    if draft.isLowConfidence || !draft.missingRequired.isEmpty {
                        if aiProvider.status.isAvailable {
                            Button {
                                startAiEnhance()
                            } label: {
                                Label(
                                    isEnglish ? "AI Parse" : "AI 语义解析",
                                    systemImage: "sparkles"
                                )
                                .font(.caption2.weight(.semibold))
                                .padding(.horizontal, 7)
                                .padding(.vertical, 2)
                                .background(Color.accentColor.opacity(0.14), in: Capsule())
                                .foregroundStyle(Color.accentColor)
                            }
                            .buttonStyle(.plain)
                            .disabled(isAiParsing)
                        }
                    }

                    if let alt = QuickCaptureCopy.suggestAlternativeIsland(
                        input: inputText,
                        currentIslandId: islandId,
                        warnings: draft.warnings,
                        islands: islandSummaries
                    ), let onSwitchIsland, draft.isLowConfidence || !draft.warnings.isEmpty {
                        Button {
                            onSwitchIsland(alt.islandId)
                        } label: {
                            Text(
                                isEnglish
                                    ? "Log to \"\(alt.name)\" →"
                                    : "改记到『\(alt.name)』→"
                            )
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(DesignTokens.toneColor(.warning).opacity(0.16), in: Capsule())
                            .foregroundStyle(DesignTokens.toneColor(.warning))
                        }
                        .buttonStyle(.plain)
                    }

                    if !draft.missingRequired.isEmpty {
                        let friendlyMissing = draft.missingRequired.map { displayFieldLabel($0, draft: draft) }
                        Text(QuickCaptureCopy.missingHint(fields: friendlyMissing, isEnglish: isEnglish))
                            .font(.caption2.weight(.medium))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(DesignTokens.toneColor(.warning).opacity(0.16), in: Capsule())
                            .foregroundStyle(DesignTokens.toneColor(.warning))
                    } else if draft.isLowConfidence, let onOpenForm {
                        Button(QuickCaptureCopy.editFullForm(isEnglish: isEnglish)) {
                            onOpenForm(draft.fields)
                        }
                        .font(.caption2.weight(.medium))
                        .buttonStyle(.plain)
                        .foregroundStyle(Color.accentColor)
                    }
                }
            }

            if let firstWarning = draft.warnings.first {
                Text(firstWarning)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
            if errorText == nil && draft.warnings.isEmpty && draft.missingRequired.isEmpty && draft.isLowConfidence {
                Text(
                    aiProvider.status.isAvailable
                        ? QuickCaptureCopy.lowConfidenceHint(isEnglish: isEnglish)
                        : (isEnglish
                            ? "No AI model configured — using offline parsing"
                            : "未配置模型，当前使用纯离线解析")
                )
                .font(.caption2)
                .foregroundStyle(DesignTokens.toneColor(.warning))
            }
        }
    }

    private func schedulePreviewParse(for text: String) {
        debounceTask?.cancel()
        cancelAiParse()
        errorText = nil
        qaAnswer = nil
        polishedHeadline = nil
        showAmbiguousChoices = false
        // Clear stale draft and intent immediately before debounce sleep so fast edits never reuse old LOG state (P1-2).
        resolution = nil
        intentResult = nil
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            lockedMode = nil
            isParsing = false
            return
        }
        isParsing = true
        debounceTask = Task {
            try? await Task.sleep(for: QuickCaptureConstants.previewDebounceDuration)
            guard !Task.isCancelled else { return }
            await runClassifyAndParse(for: trimmed)
        }
    }

    @MainActor
    private func runClassifyAndParse(for text: String) async {
        if let activeTalkEngine {
            do {
                let classified = try await activeTalkEngine.classifyTalkIntent(
                    islandId: islandId,
                    rawInput: text,
                    lockedMode: lockedMode
                )
                guard !Task.isCancelled, inputText.trimmingCharacters(in: .whitespacesAndNewlines) == text else {
                    return
                }
                intentResult = classified
                if classified.mode != .log || TalkIntentGuards.shouldShowAmbiguousChoices(result: classified) {
                    resolution = nil
                    isParsing = false
                    return
                }
            } catch {
                guard !Task.isCancelled, inputText.trimmingCharacters(in: .whitespacesAndNewlines) == text else {
                    return
                }
                // Fail closed: never fall back to LOG auto-save when intent classification fails (P1-2).
                resolution = nil
                intentResult = nil
                showAmbiguousChoices = true
                errorText = isEnglish
                    ? "Could not confirm your intent right now — nothing was saved. Please pick Log or Ask."
                    : "暂时无法识别意图，已安全暂停写入，请手动选择「记一笔」或「仅统计查询」。"
                isParsing = false
                return
            }
        }
        await runParse(for: text)
    }

    @MainActor
    private func handleSubmit() async {
        let trimmed = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }

        // Clear stale draft & intent before async re-classify so old LOG intent is never reused (Review-P1-1 / P1-2).
        intentResult = nil
        var activeMode = lockedMode ?? .log
        if let activeTalkEngine {
            do {
                let latest = try await activeTalkEngine.classifyTalkIntent(
                    islandId: islandId,
                    rawInput: trimmed,
                    lockedMode: lockedMode
                )
                guard inputText.trimmingCharacters(in: .whitespacesAndNewlines) == trimmed else {
                    return
                }
                intentResult = latest
                if TalkIntentGuards.shouldShowAmbiguousChoices(result: latest) {
                    resolution = nil
                    showAmbiguousChoices = true
                    return
                }
                activeMode = lockedMode ?? latest.mode
            } catch {
                guard inputText.trimmingCharacters(in: .whitespacesAndNewlines) == trimmed else {
                    return
                }
                // Fail closed: never default to LOG on classifier error (P1-2).
                resolution = nil
                intentResult = nil
                showAmbiguousChoices = true
                errorText = isEnglish
                    ? "Could not confirm your intent right now — nothing was saved. Please pick Log or Ask."
                    : "暂时无法识别意图，已安全暂停写入，请手动选择「记一笔」或「仅统计查询」。"
                return
            }
        }

        switch activeMode {
        case .ask:
            resolution = nil
            await runLocalQa(for: trimmed)
        case .shape:
            onShape?(trimmed)
        case .log:
            if let intentResult, TalkIntentGuards.blocksDirectWrite(result: intentResult) {
                resolution = nil
                showAmbiguousChoices = true
                return
            }
            await commitLogDraft(for: trimmed)
        }
    }

    @MainActor
    private func runLocalQa(for question: String) async {
        guard let activeTalkEngine else {
            errorText = isEnglish
                ? "Local summary is unavailable right now."
                : "当前暂无法执行本机统计查询。"
            return
        }
        isQuerying = true
        polishedHeadline = nil
        errorText = nil
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tzOffset = Int32(TimeZone.current.secondsFromGMT())
        do {
            let answer = try await activeTalkEngine.answerLocalDataQuestion(
                islandId: islandId,
                rawQuestion: question,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset
            )
            if inputText.trimmingCharacters(in: .whitespacesAndNewlines) == question {
                qaAnswer = answer
            }
        } catch {
            errorText = error.localizedDescription
        }
        isQuerying = false
    }

    @MainActor
    private func polishAnswer(_ answer: LocalQaAnswer) async {
        isPolishing = true
        defer { isPolishing = false }
        let sanitized = TalkPolishPayload.sanitized(from: answer, isEnglish: isEnglish)
        if let onPolishAnswer {
            if let polished = await onPolishAnswer(sanitized), !polished.isEmpty {
                polishedHeadline = polished
            }
            return
        }
        if let polished = await aiProvider.polishLocalQaAnswer(answer: answer, isEnglish: isEnglish) {
            polishedHeadline = polished
        }
    }

    private func cancelAiParse() {
        aiParseGeneration &+= 1
        aiParseTask?.cancel()
        aiParseTask = nil
        isAiParsing = false
    }

    /// Strictly pure Rust offline parse (0ms, 0 network, 0 tokens).
    @MainActor
    private func runParse(for text: String) async {
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tzOffset = Int32(TimeZone.current.secondsFromGMT())
        do {
            let parsed = try await engine.parseQuickCapture(
                islandId: islandId,
                entity: entity,
                inputText: text,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset
            )
            let validation = try? await engine.validateQuickCaptureDraft(
                islandId: islandId,
                entity: entity,
                draftFields: parsed.fields,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset
            )
            if !Task.isCancelled && inputText.trimmingCharacters(in: .whitespacesAndNewlines) == text {
                resolution = QuickCaptureResolution(
                    draft: parsed,
                    validation: validation,
                    usedOnDeviceAi: false,
                    fallbackReason: nil
                )
                isParsing = false
            }
        } catch {
            if !Task.isCancelled && inputText.trimmingCharacters(in: .whitespacesAndNewlines) == text {
                errorText = error.localizedDescription
                isParsing = false
            }
        }
    }

    @MainActor
    private func startAiEnhance() {
        let trimmed = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        cancelAiParse()
        let generation = aiParseGeneration
        let targetIslandId = islandId
        isAiParsing = true
        aiParseTask = Task {
            await runAiEnhance(for: trimmed, targetIslandId: targetIslandId, generation: generation)
        }
    }

    @MainActor
    private func runAiEnhance(for trimmed: String, targetIslandId: String, generation: UInt64) async {
        defer {
            if generation == aiParseGeneration {
                isAiParsing = false
                aiParseTask = nil
            }
        }
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tzOffset = Int32(TimeZone.current.secondsFromGMT())
        do {
            let enhanced = try await aiProvider.resolve(
                engine: engine,
                islandId: targetIslandId,
                entity: entity,
                inputText: trimmed,
                fieldHints: fieldHints,
                nowMs: nowMs,
                tzOffsetSecs: tzOffset,
                forceAiEnhancement: true
            )
            guard !Task.isCancelled,
                  generation == aiParseGeneration,
                  islandId == targetIslandId,
                  inputText.trimmingCharacters(in: .whitespacesAndNewlines) == trimmed else {
                return
            }
            resolution = enhanced
            if !enhanced.usedOnDeviceAi, let reason = enhanced.fallbackReason {
                switch reason {
                case "unavailable", "disabled":
                    errorText = isEnglish
                        ? "No AI model configured — using offline parsing"
                        : "未配置模型，当前使用纯离线解析"
                case "validation_rejected":
                    errorText = isEnglish
                        ? "AI draft did not match this island's fields — kept offline result"
                        : "模型结果未通过字段校验，已保留离线解析结果"
                case "ai_timeout_or_unavailable", "ai_error", "invalid_ai_json":
                    errorText = isEnglish
                        ? "AI parsing failed — kept offline result"
                        : "AI 解析未成功，已保留离线解析结果"
                default:
                    break
                }
            } else {
                errorText = nil
            }
        } catch {
            guard !Task.isCancelled,
                  generation == aiParseGeneration,
                  islandId == targetIslandId,
                  inputText.trimmingCharacters(in: .whitespacesAndNewlines) == trimmed else {
                return
            }
            errorText = error.localizedDescription
        }
    }

    @MainActor
    private func commitLogDraft(for trimmed: String) async {
        if resolution?.draft.rawInput.trimmingCharacters(in: .whitespacesAndNewlines) != trimmed {
            resolution = nil
            await runParse(for: trimmed)
        }
        guard let resolution,
              TalkIntentGuards.canCommitLogDraft(
                  draftRawInput: resolution.draft.rawInput,
                  submittedText: trimmed,
                  latestIntent: intentResult
              ) else {
            return
        }
        guard resolution.draft.isReadyToSave else {
            onOpenForm?(resolution.draft.fields)
            return
        }
        let payload = resolution.validation?.sanitizedFields ?? resolution.draft.fields
        guard resolution.validation?.valid ?? true else {
            onOpenForm?(payload)
            return
        }

        isSaving = true
        let toastRequest = QuickCaptureUndoToastRequest.saved(
            summary: trimmed,
            isEnglish: isEnglish
        )
        let saved = await onSave(payload, toastRequest)
        isSaving = false
        if saved {
            clearInput()
        } else {
            errorText = isEnglish
                ? "Could not save right now. Your note was kept so you can try again or edit in the form."
                : "暂时未能保存，已保留你的输入，可重试或点“去表单细改”。"
        }
    }

    private func clearInput() {
        debounceTask?.cancel()
        cancelAiParse()
        inputText = ""
        lockedMode = nil
        intentResult = nil
        showAmbiguousChoices = false
        qaAnswer = nil
        polishedHeadline = nil
        resolution = nil
        errorText = nil
        isParsing = false
        isQuerying = false
    }

    private func sortedFieldPairs(_ fields: [String: HolmValue]) -> [(key: String, value: HolmValue)] {
        fields
            .filter { pair in
                switch pair.value {
                case .null:
                    return false
                case let .text(s):
                    return !s.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                default:
                    return true
                }
            }
            .sorted { $0.key < $1.key }
            .map { (key: $0.key, value: $0.value) }
    }

    private func displayFieldLabel(_ key: String, draft: QuickCaptureDraft) -> String {
        let localizedMap = isEnglish ? draft.fieldLabelsEn : draft.fieldLabels
        if let rustLabel = localizedMap[key], !rustLabel.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return rustLabel
        }
        if let hintLabel = fieldHints.first(where: { $0.name == key })?.displayLabel,
           !hintLabel.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return hintLabel
        }
        return QuickCaptureCopy.friendlyFieldLabel(key, isEnglish: isEnglish)
    }

    private func formatNumber(_ value: Double) -> String {
        guard value.isFinite else { return "0" }
        return String(format: value.rounded() == value ? "%.0f" : "%.1f", value)
    }

    private func formatValue(_ value: HolmValue) -> String {
        switch value {
        case .null:
            return ""
        case let .bool(flag):
            return flag ? (isEnglish ? "Yes" : "是") : (isEnglish ? "No" : "否")
        case let .int(num):
            return String(num)
        case let .float(num):
            return formatNumber(num)
        case let .text(text):
            return text
        case let .timestampMs(ms):
            let date = Date(timeIntervalSince1970: Double(ms) / 1000.0)
            let formatter = DateFormatter()
            formatter.dateFormat = "MM-dd HH:mm"
            return formatter.string(from: date)
        }
    }
}
