import SwiftUI

/// Single-line offline quick-capture bar reusable across the main island topbar,
/// macOS MenuBarExtra popover, and `⌘K` Command Palette.
///
/// Uses `TextField.onSubmit` so Chinese IME candidate confirmation never triggers accidental saves.
/// All commits emit a 4.0s Undo toast request matching v0.4.0 UX invariant #2.
public struct QuickCaptureBarView: View {
    public let islandId: String
    public let entity: String
    public let islandName: String?
    public let islandSummaries: [IslandSummary]
    public let fieldHints: [QuickCaptureFieldHint]
    public let engine: any QuickCaptureEngineProtocol
    public let aiProvider: OnDeviceLightAiProvider
    public let isEnglish: Bool
    public let compact: Bool
    public let onSave: @MainActor ([String: HolmValue], QuickCaptureUndoToastRequest) async -> Bool
    public let onOpenForm: (([String: HolmValue]) -> Void)?
    public let onSwitchIsland: (@MainActor (String) -> Void)?

    @State private var inputText: String = ""
    @State private var resolution: QuickCaptureResolution?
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
        aiProvider: OnDeviceLightAiProvider = OnDeviceLightAiProvider(),
        isEnglish: Bool = HolmKitL10n.isEnglish(),
        compact: Bool = false,
        onSave: @escaping @MainActor ([String: HolmValue], QuickCaptureUndoToastRequest) async -> Bool,
        onOpenForm: (([String: HolmValue]) -> Void)? = nil,
        onSwitchIsland: (@MainActor (String) -> Void)? = nil
    ) {
        self.islandId = islandId
        self.entity = entity
        self.islandName = islandName
        self.islandSummaries = islandSummaries
        self.fieldHints = fieldHints
        self.engine = engine
        self.aiProvider = aiProvider
        self.isEnglish = isEnglish
        self.compact = compact
        self.onSave = onSave
        self.onOpenForm = onOpenForm
        self.onSwitchIsland = onSwitchIsland
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: compact ? 6 : DesignTokens.Spacing.xs) {
            HStack(spacing: DesignTokens.Spacing.sm) {
                Image(systemName: resolution?.usedOnDeviceAi == true ? "sparkles" : "bolt.fill")
                    .font(compact ? .caption : .subheadline)
                    .foregroundStyle(
                        resolution?.usedOnDeviceAi == true
                            ? Color.accentColor
                            : DesignTokens.toneColor(.positive)
                    )

                TextField(
                    QuickCaptureCopy.placeholder(for: fieldHints, islandName: islandName, isEnglish: isEnglish),
                    text: $inputText
                )
                .textFieldStyle(.plain)
                .font(compact ? .caption : .subheadline)
                .focused($isInputFocused)
                .onSubmit {
                    Task { await commitCurrentDraft() }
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

                if isParsing || isSaving {
                    ProgressView()
                        .controlSize(.small)
                }

                Button {
                    Task { await commitCurrentDraft() }
                } label: {
                    Text(QuickCaptureCopy.saveButton(isEnglish: isEnglish))
                        .font(.caption.weight(.semibold))
                }
                .buttonStyle(.borderedProminent)
                .controlSize(compact ? .mini : .small)
                .disabled(!canSave || isSaving)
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

            if let resolution, !inputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                previewStrip(for: resolution)
            } else if let errorText {
                Text(errorText)
                    .font(.caption2)
                    .foregroundStyle(DesignTokens.toneColor(.critical))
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

    private var canSave: Bool {
        guard let resolution else { return false }
        return resolution.draft.isReadyToSave && (resolution.validation?.valid ?? true)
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
            if let errorText {
                Text(errorText)
                    .font(.caption2)
                    .foregroundStyle(DesignTokens.toneColor(.warning))
                    .lineLimit(2)
            } else if draft.warnings.isEmpty && draft.missingRequired.isEmpty && draft.isLowConfidence {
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
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            resolution = nil
            isParsing = false
            return
        }
        isParsing = true
        debounceTask = Task {
            try? await Task.sleep(for: QuickCaptureConstants.previewDebounceDuration)
            guard !Task.isCancelled else { return }
            await runParse(for: trimmed)
        }
    }

    private func cancelAiParse() {
        aiParseGeneration &+= 1
        aiParseTask?.cancel()
        aiParseTask = nil
        isAiParsing = false
    }

    /// Strictly pure Rust offline parse (0ms, 0 network, 0 tokens).
    /// Never invokes FoundationModels or any configured remote LLM during typing debounce.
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
    private func commitCurrentDraft() async {
        let trimmed = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if resolution == nil {
            await runParse(for: trimmed)
        }
        guard let resolution else { return }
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
        resolution = nil
        errorText = nil
        isParsing = false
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

    private func formatValue(_ value: HolmValue) -> String {
        switch value {
        case .null:
            return ""
        case let .bool(flag):
            return flag ? (isEnglish ? "Yes" : "是") : (isEnglish ? "No" : "否")
        case let .int(num):
            return String(num)
        case let .float(num):
            return String(format: num.rounded() == num ? "%.0f" : "%.1f", num)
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
