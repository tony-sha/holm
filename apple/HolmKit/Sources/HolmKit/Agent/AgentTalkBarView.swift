import Foundation
import Observation
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

#if os(macOS)
import AppKit
#elseif canImport(UIKit)
import UIKit
#endif

// MARK: - Presentation Style & Models

public enum AgentTalkBarStyle: Sendable, Equatable {
    /// macOS main canvas top bar (`maxWidth: 720pt`).
    case topBar
    /// iOS bottom floating capsule inside the single-hand thumb zone.
    case floatingCapsule
    /// Compact single-line entry used by `⌘⇧K` global overlay, MenuBarExtra, and inside the `✨ 塑岛` drawer.
    case compact
}

public struct AgentFocusTarget: Sendable, Equatable, Identifiable {
    public var id: String { "\(nodeId)#\(recordId ?? "")" }
    public let nodeId: String
    public let recordId: String?
    public let entity: String?
    public let displayLabel: String
    public let mode: SessionEntryMode

    public init(
        nodeId: String,
        recordId: String? = nil,
        entity: String? = nil,
        displayLabel: String,
        mode: SessionEntryMode? = nil
    ) {
        self.nodeId = nodeId
        self.recordId = recordId
        self.entity = entity
        self.displayLabel = displayLabel
        self.mode = mode ?? (recordId != nil ? .recordFocus : .shapeNode)
    }
}

public struct AgentStepItem: Sendable, Equatable, Identifiable {
    public let id: String
    public var toolName: String
    public var phase: AgentToolStepPhase
    /// Semantic primary line for the current phase (never a bare tool name).
    public var label: String
    /// Humanized parameter summary for the expandable detail area.
    public var paramsDetail: String?
    /// Preserved underlying error text; always rendered for failed steps.
    public var errorMessage: String?
    public var argsJson: String?
    /// Whether this step's own detail block is expanded (UI-only state).
    public var detailExpanded: Bool = false

    /// Back-compat: a step is "running" only while its phase is `.running`.
    public var isRunning: Bool { phase == .running }
    /// Back-compat: legacy callers treated non-running as ok/failed via `isOk`.
    public var isOk: Bool { phase == .succeeded }

    public init(id: String, label: String, isRunning: Bool, isOk: Bool = true) {
        self.id = id
        self.toolName = ""
        self.phase = isRunning ? .running : (isOk ? .succeeded : .failed)
        self.label = label
        self.paramsDetail = nil
        self.errorMessage = nil
        self.argsJson = nil
    }

    public init(
        id: String,
        toolName: String,
        phase: AgentToolStepPhase,
        label: String,
        paramsDetail: String? = nil,
        errorMessage: String? = nil,
        argsJson: String? = nil
    ) {
        self.id = id
        self.toolName = toolName
        self.phase = phase
        self.label = label
        self.paramsDetail = paramsDetail
        self.errorMessage = errorMessage
        self.argsJson = argsJson
    }

    /// Full VoiceOver description: state + semantic label + preserved error.
    public func accessibilityLabel(locale: String) -> String {
        let isEn = locale.lowercased().hasPrefix("en")
        let state: String = switch phase {
        case .running: isEn ? "In progress" : "进行中"
        case .succeeded: isEn ? "Completed" : "已完成"
        case .failed: isEn ? "Failed" : "失败"
        case .cancelled: isEn ? "Cancelled" : "已取消"
        }
        var text = "\(state)。\(label)"
        if isEn { text = "\(state). \(label)" }
        if let errorMessage, !errorMessage.isEmpty {
            text += isEn ? ". Error: \(errorMessage)" : "。错误：\(errorMessage)"
        }
        return text
    }
}

public struct AgentConversationBubble: Sendable, Equatable, Identifiable {
    public enum Role: String, Sendable, Equatable {
        case user
        case assistant
        case steering
        case notice
    }

    public let id: String
    public let role: Role
    public let text: String
    public let hasAttachment: Bool
    public let miniWidget: MiniWidgetPayload?
    public let writeAction: AgentWriteActionCard?
    public let createdAtMs: Int64

    public init(
        id: String = UUID().uuidString,
        role: Role,
        text: String,
        hasAttachment: Bool = false,
        miniWidget: MiniWidgetPayload? = nil,
        writeAction: AgentWriteActionCard? = nil,
        createdAtMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) {
        self.id = id
        self.role = role
        self.text = text
        self.hasAttachment = hasAttachment
        self.miniWidget = miniWidget
        self.writeAction = writeAction
        self.createdAtMs = createdAtMs
    }
}

// MARK: - Dynamic Placeholder Helper

public enum AgentTalkPlaceholder {
    /// Full input placeholder resolution (unit-tested).
    ///
    /// Item 129 / R4-F10: the Shaper entry modes (`shapeIsland` / `shapeNode` / `createIsland`) are
    /// checked first so a ledger-style island name can never produce the quick-log placeholder in the
    /// whole-island shaping drawer.
    public static func placeholder(
        isRunning: Bool,
        style: AgentTalkBarStyle,
        entryMode: SessionEntryMode?,
        islandName: String?,
        isEnglish: Bool
    ) -> String {
        if isRunning {
            return isEnglish ? "Add a steering note mid-run…" : "运行中，可继续输入补充或纠偏…"
        }
        switch entryMode {
        case .shapeIsland:
            return isEnglish
                ? "Describe what to change on this island, e.g. “add a monthly chart”…"
                : "描述你想调整的地方，例如「加一个月度图表」…"
        case .shapeNode:
            return isEnglish
                ? "Describe how to adjust the selected block…"
                : "描述你想调整选中这一块的哪里…"
        case .createIsland:
            return isEnglish
                ? "Describe the workspace you want to create, e.g. “a PR diff & approval board”…"
                : "描述你想创建的工作台，例如「PR 差异审阅与放行看板」…"
        case .talkBar, .recordFocus, .none:
            break
        }
        if style == .floatingCapsule || style == .compact {
            let lower = (islandName ?? "").lowercased()
            if lower.contains("咖啡") || lower.contains("coffee") || lower.contains("caffeine") {
                return isEnglish ? "Log a coffee, or ask this week…" : "记一杯咖啡，或问本周摄入…"
            }
            if lower.contains("消费") || lower.contains("账") || lower.contains("expense") || lower.contains("budget") {
                return isEnglish ? "Log an expense, or ask totals…" : "记一笔开销，或问本周花销…"
            }
            if let name = islandName?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty {
                return isEnglish ? "Log to “\(name)” or ask…" : "记一条到「\(name)」，或直接提问…"
            }
            return isEnglish ? "Log a note, or ask anything…" : "记一条，或问点什么…"
        }
        return sample(islandName: islandName, isEnglish: isEnglish)
    }

    /// Generates context-aware natural example placeholders for the current island.
    public static func sample(islandName: String?, isEnglish: Bool) -> String {
        let name = (islandName ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        let lower = name.lowercased()
        if lower.contains("咖啡") || lower.contains("coffee") || lower.contains("caffeine") {
            return isEnglish
                ? "Try: “Iced americano at 3pm” or “Total caffeine this week?”"
                : "试试：“下午喝了杯冰美式” 或 “本周咖啡因超标没”"
        }
        if lower.contains("消费") || lower.contains("账") || lower.contains("expense") || lower.contains("budget") {
            return isEnglish
                ? "Try: “Taxi ¥68 today” or “How much did I spend this week?”"
                : "试试：“今天打车 68 元” 或 “本周花了多少钱”"
        }
        // Personal manual / handbook islands must win over the reading branch:
        // 「个人说明书」contains 书 but is not a reading-log island (Item111 F-COPY-01).
        if lower.contains("说明书") || lower.contains("手册") || lower.contains("指南")
            || lower.contains("manual") || lower.contains("handbook") || lower.contains("guidebook")
        {
            return isEnglish
                ? "Try: “I prefer conclusions before details” or “Add a section about how I work”"
                : "试试：“我喜欢先看结论再看细节” 或 “补一节我习惯的协作方式”"
        }
        if lower.contains("读") || lower.contains("书") || lower.contains("read") || lower.contains("book") {
            return isEnglish
                ? "Try: “Read 40 pages tonight” or “Switch to washi journal theme”"
                : "试试：“今晚读了 40 页” 或 “换成和纸手账主题”"
        }
        if lower.contains("睡") || lower.contains("sleep") || lower.contains("习惯") || lower.contains("habit") {
            return isEnglish
                ? "Try: “Slept 7.5h last night” or “Summarize my last 7 days”"
                : "试试：“昨晚睡了 7.5 小时” 或 “汇总最近 7 天趋势”"
        }
        if lower.contains("创意") || lower.contains("studio") || lower.contains("笔记") || lower.contains("note") {
            return isEnglish
                ? "Try: “Save an idea”, “What did I do across islands?” or “Switch theme”"
                : "试试：“记个灵感”、“最近在所有小岛做了什么” 或 “换个主题”"
        }
        if !name.isEmpty {
            return isEnglish
                ? "Log to “\(name)”, ask across islands, or reshape layout…"
                : "向「\(name)」记一笔、跨岛提问，或直接说想怎么改…"
        }
        return isEnglish
            ? "Capture a note, ask anything, or say how to reshape…"
            : "记一笔、问点什么，或直接说想怎么调整…"
    }
}

// MARK: - Sandbox preview render state (Item 129 / R4-F05)

/// Render status of an agent sandbox preview. The left canvas and the right ✨ 塑岛 drawer both
/// derive their "Apply" enablement from this single state: only `.ready` may be applied.
public enum AgentSandboxPreviewRenderState: Equatable, Sendable {
    case rendering
    case ready
    case failed(message: String)

    public var canApply: Bool {
        if case .ready = self { return true }
        return false
    }

    public var isRendering: Bool {
        if case .rendering = self { return true }
        return false
    }

    public var failureMessage: String? {
        if case let .failed(message) = self { return message }
        return nil
    }

    /// Pure resolution used by the canvas: a rendered arena wins, then a recorded error, else rendering.
    public static func resolve(hasRenderedArena: Bool, renderError: String?) -> AgentSandboxPreviewRenderState {
        if hasRenderedArena { return .ready }
        if let renderError { return .failed(message: renderError) }
        return .rendering
    }

    /// Human-readable failure text that never leaks an empty string.
    public static func failureMessage(from error: Error) -> String {
        let described = (error as? LocalizedError)?.errorDescription ?? error.localizedDescription
        let trimmed = described.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty { return trimmed }
        return HolmKitL10n.isEnglish() ? "Preview could not be rendered." : "预览渲染失败。"
    }
}

// MARK: - Shared Observable Controller (Drives Both Talk Bar & ✨ 塑岛 Drawer)

@Observable
@MainActor
public final class AgentTalkController {
    public let session: HolmAgentSession
    public let engine: any HolmEngineClient

    public var inputText: String = "" {
        didSet {
            if !inputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                inlineGuidanceHint = nil
            }
        }
    }
    public private(set) var inlineGuidanceHint: String?
    public private(set) var isRunning: Bool = false
    public private(set) var currentStatusLabel: String?
    public private(set) var steps: [AgentStepItem] = []
    public var isStepsExpanded: Bool = false
    public private(set) var streamingReply: String = ""
    public private(set) var lastAnswerText: String?
    public var isAnswerExpanded: Bool = false
    /// Whether the long-answer body is in its taller "show full text" mode.
    /// Owned by the controller so the readability regression can drive it
    /// deterministically and so it resets with each answer/collapse.
    public var isAnswerFullTextExpanded: Bool = false
    public private(set) var noticeBanner: String?
    public private(set) var isOfflineNotice: Bool = false
    public private(set) var showContinueButton: Bool = false

    public private(set) var pendingBatchProposal: AgentBatchProposal?
    public private(set) var pendingFieldAddition: AgentFieldAdditionProposal?
    // Item102: `internal(set)` lets App-level tests stage a real proposal through
    // `@testable import HolmKit` while external callers remain read-only.
    public internal(set) var activePreviewProposal: AgentPreviewProposal?
    public private(set) var activeMiniWidget: MiniWidgetPayload?
    public private(set) var activeWriteAction: AgentWriteActionCard?
    public private(set) var isUndoingWriteAction: Bool = false
    public private(set) var pendingMemorySuggestion: AgentMemorySuggestion?
    public private(set) var lastInjectedMemories: [InjectedMemoryRef] = []
    public var injectMemories: Bool = true
    public private(set) var lastPinnedPreview: PinMiniWidgetSandboxPreview?
    public private(set) var isPinningMiniWidget: Bool = false
    public private(set) var isPinningToTodaySpace: Bool = false
    public private(set) var livePreviewTheme: HolmThemeSpec?
    public private(set) var focusedTarget: AgentFocusTarget?

    public private(set) var pendingImage: ResizedAgentImage?
    public private(set) var pendingAttachmentId: String?
    private var pendingAttachmentSaveTask: Task<String?, Never>?
    /// Item115 P2 (C-LEAK-01 residual): a save task detached by `submit`
    /// (attachment id not ready yet) used to be dropped from the cancelable
    /// handle set, so a switch/clear could no longer cancel it and its late
    /// completion wrote the id into the shared controller's next context.
    /// Retain the detached handle here so `clearPendingImage()` can cancel it.
    private var detachedAttachmentSaveTask: Task<String?, Never>?
    /// Item115 P1 (C-LEAK-01 follow-up): monotonic generation of the active
    /// composer draft context. Incremented by every `clearComposerDraft()`
    /// (island switch / new chat / abandon). Async media/transcription results
    /// capture the generation at start and only write back when it still
    /// matches, so a late result from island A cannot enter island B's draft.
    public private(set) var draftGeneration: Int = 0
    public private(set) var transcript: [AgentConversationBubble] = []
    public private(set) var activeIslandId: String?
    public private(set) var isApplyingPreview: Bool = false
    public private(set) var isConfirmingBatch: Bool = false
    /// Item 129 / R4-F05: sandbox preview render status keyed by `previewId`.
    public private(set) var sandboxPreviewRenderStates: [String: AgentSandboxPreviewRenderState] = [:]

    public let voiceInput: OnDeviceVoiceInput
    public var attachmentsRootProvider: (@Sendable () -> String?)?
    public var isModelReadyProvider: (@MainActor () -> Bool)?
    public var allowedExportRootsProvider: (@Sendable () -> [String])?

    /// Callbacks wired by `HolmAppModel`.
    public var onOpenShaperDrawer: (@MainActor (AgentPreviewProposal?) -> Void)?
    public var onUndoNotice: (@MainActor (AgentUndoNotice) -> Void)?
    public var onDataMutated: (@MainActor (String?) -> Void)?
    public var onOpenModelSettings: (@MainActor () -> Void)?
    public var onRefreshTheme: (@MainActor (String) -> Void)?
    /// Item102: explicit app callback after a sandbox preview is confirmed. The
    /// app refreshes the island list, selects the committed island, removes the
    /// bound creation draft and closes the Shaper panel for `isCreate == true`.
    public var onAgentSandboxPreviewCommitted:
        (@MainActor (_ previewId: String, _ islandId: String, _ isCreate: Bool) async -> Void)?
    public var onRequestExportDestination: (@MainActor (AgentBatchProposal) -> Void)?
    public var onRequestSyncFolderDestination: (@MainActor (AgentBatchProposal) -> Void)?
    public var onOfflineQuickSave: (@MainActor (_ text: String, _ islandId: String?) async -> Bool)?
    public var onNavigateToRecord: (@MainActor (_ islandId: String, _ recordId: String?) -> Void)?
    public var onPinIslandToTodaySpace: (@MainActor (_ islandId: String) async -> Void)?
    public var onMemoriesChanged: (@MainActor () async -> Void)?

    private var activeStreamTask: Task<Void, Never>?
    private var voiceBaseText: String = ""
    private var voiceSessionToken: UInt64 = 0
    private var lastVoiceNoticeBanner: String?
    private var runEmittedUndoForAddRecord: Bool = false
    private var runEmittedPreviewOrModal: Bool = false
    private var runLatestMiniWidget: MiniWidgetPayload?
    private var runLatestWriteAction: AgentWriteActionCard?
    private var dismissedMemorySlugs: Set<String> = []

    public init(
        session: HolmAgentSession,
        engine: any HolmEngineClient,
        voiceInput: OnDeviceVoiceInput? = nil
    ) {
        self.session = session
        self.engine = engine
        self.voiceInput = voiceInput ?? OnDeviceVoiceInput()
    }

    public var isModelConfigured: Bool {
        isModelReadyProvider?() ?? true
    }

    public var hasPendingAttachment: Bool {
        pendingImage != nil || pendingAttachmentId != nil
    }

    public var hasCollapsedAnswerCapsule: Bool {
        !isAnswerExpanded && (!(lastAnswerText ?? "").isEmpty || activeMiniWidget != nil || activeWriteAction != nil) && !isRunning
    }

    // MARK: - Island & Session Lifecycle

    public func switchIsland(_ islandId: String?) async {
        guard activeIslandId != islandId else { return }
        // Item115 (C-LEAK-01): unsent composer content is scoped to exactly one
        // island context. Leaving a context clears its text/pending media so the
        // draft can never be displayed, sent or attached from the next island.
        // Sent history is untouched and is restored below for the new context.
        clearComposerDraft()
        activeIslandId = islandId
        focusedTarget = nil
        pendingBatchProposal = nil
        pendingFieldAddition = nil
        if activePreviewProposal?.islandId != islandId {
            activePreviewProposal = nil
            livePreviewTheme = nil
        }
        isAnswerExpanded = false
        isAnswerFullTextExpanded = false
        lastAnswerText = nil
        activeMiniWidget = nil
        activeWriteAction = nil
        pendingMemorySuggestion = nil
        runLatestMiniWidget = nil
        runLatestWriteAction = nil
        steps = []
        isStepsExpanded = false
        streamingReply = ""
        noticeBanner = nil
        showContinueButton = false
        await restoreHistory(for: islandId)
    }

    // MARK: - Today Space cross-island context isolation (Item 79)

    /// The island that was active before Today Space was entered. `nil` means the
    /// user had no island context (e.g. a fresh/empty workspace) and restoring
    /// should return to the global (nil) context.
    public private(set) var todaySpaceReturnIslandId: String?
    /// `true` between `enterTodaySpaceContext()` and `leaveTodaySpaceContext()`.
    public private(set) var isTodaySpaceContextActive: Bool = false

    /// Entering Today Space must isolate the next request from the current island:
    /// capture the active island and switch the controller to the global context
    /// (`activeIslandId == nil`). Re-entering while already isolated keeps the
    /// original return target instead of overwriting it with `nil`.
    @discardableResult
    public func enterTodaySpaceContext() async -> String? {
        if !isTodaySpaceContextActive {
            todaySpaceReturnIslandId = activeIslandId
            isTodaySpaceContextActive = true
        }
        await switchIsland(nil)
        return todaySpaceReturnIslandId
    }

    /// Leaving Today Space. If the user picked a concrete island while in Today
    /// Space, that selection has already moved `activeIslandId` off `nil` and wins;
    /// otherwise the captured island is restored. Safe to call multiple times
    /// (sheet `onDismiss` + toggle `onChange` can both fire).
    public func leaveTodaySpaceContext() async {
        guard isTodaySpaceContextActive else { return }
        let returnIslandId = todaySpaceReturnIslandId
        isTodaySpaceContextActive = false
        todaySpaceReturnIslandId = nil
        // A concurrent explicit `selectIsland(_:)` may already have switched to the
        // chosen island; never clobber a non-nil context with the captured one.
        if activeIslandId == nil {
            await switchIsland(returnIslandId)
        }
    }

    public func restoreHistory(for islandId: String?) async {
        let (_, messages) = await session.restoreSession(islandId: islandId)
        var restored: [AgentConversationBubble] = []
        var pendingToolWidget: MiniWidgetPayload?
        var pendingToolWriteAction: AgentWriteActionCard?
        for msg in messages {
            let trimmed = msg.contentText.trimmingCharacters(in: .whitespacesAndNewlines)
            switch msg.role {
            case "tool":
                let toolMeta = AgentUiMeta.decode(from: msg.uiMetaJson)
                if let w = toolMeta?.miniWidget {
                    pendingToolWidget = w
                }
                if let wa = toolMeta?.writeAction {
                    pendingToolWriteAction = wa.asCard()
                }
            case "user":
                pendingToolWidget = nil
                pendingToolWriteAction = nil
                guard !trimmed.isEmpty else { continue }
                let isSteer = msg.uiMetaJson?.contains("\"steering\"") == true
                restored.append(
                    AgentConversationBubble(
                        id: msg.messageId,
                        role: isSteer ? .steering : .user,
                        text: trimmed,
                        hasAttachment: msg.uiMetaJson?.contains("attachmentIds") == true,
                        createdAtMs: msg.createdAt
                    )
                )
            case "assistant":
                let decodedMeta = AgentUiMeta.decode(from: msg.uiMetaJson)
                let attachedWidget = decodedMeta?.miniWidget ?? pendingToolWidget
                let attachedWriteAction = decodedMeta?.writeAction?.asCard() ?? pendingToolWriteAction
                guard !trimmed.isEmpty || attachedWidget != nil || attachedWriteAction != nil else { continue }
                // Skip raw JSON tool protocol echoes so users never see technical payloads.
                if !trimmed.isEmpty && JsonProtocolCodec.looksLikeJsonEnvelope(trimmed) {
                    continue
                }
                pendingToolWidget = nil
                pendingToolWriteAction = nil
                restored.append(
                    AgentConversationBubble(
                        id: msg.messageId,
                        role: .assistant,
                        text: trimmed,
                        miniWidget: attachedWidget,
                        writeAction: attachedWriteAction,
                        createdAtMs: msg.createdAt
                    )
                )
            default:
                continue
            }
        }
        transcript = restored
    }

    public func startNewConversation(for islandId: String?) async {
        resetConversationSurface()
        // Item115 (B-ABANDON-RESIDUE-01): "新对话" must also drop the unsent
        // input text, not only the pending image.
        clearComposerDraft()
        let title = HolmKitL10n.isEnglish() ? "New chat" : "新对话"
        _ = await session.startNewSession(islandId: islandId ?? activeIslandId, title: title)
    }

    // MARK: - Focus Management (Point-to-Edit & Record Focus Integration)

    public func setFocus(
        nodeId: String,
        recordId: String? = nil,
        entity: String? = nil,
        displayLabel: String,
        mode: SessionEntryMode? = nil
    ) {
        focusedTarget = AgentFocusTarget(
            nodeId: nodeId,
            recordId: recordId,
            entity: entity,
            displayLabel: displayLabel,
            mode: mode
        )
    }

    public func clearFocus() {
        focusedTarget = nil
    }

    // MARK: - Write Action Card Actions (View / Undo) & Opt-In Memory Confirmation

    public func viewWriteAction(_ card: AgentWriteActionCard) {
        let targetRecordId = (card.toolName == "delete_record" || card.recordId.isEmpty) ? nil : card.recordId
        onNavigateToRecord?(card.islandId, targetRecordId)
    }

    public func undoWriteAction(_ card: AgentWriteActionCard) async {
        guard !card.isUndone, !isUndoingWriteAction else { return }
        let isEn = HolmKitL10n.isEnglish()
        guard let token = card.undoToken, !token.isEmpty else {
            noticeBanner = isEn
                ? "Changes from an earlier session can be edited or deleted directly in the island."
                : "本次会话之前的改动请直接进入小岛修改或删除。"
            isOfflineNotice = false
            return
        }
        isUndoingWriteAction = true
        defer { isUndoingWriteAction = false }

        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let undone = (try? await engine.undoAgentAction(undoToken: token, nowMs: nowMs)) ?? false
        if undone {
            if var active = activeWriteAction, active.id == card.id {
                active.isUndone = true
                activeWriteAction = active
            }
            transcript = transcript.map { bubble in
                guard var wa = bubble.writeAction, wa.id == card.id else { return bubble }
                wa.isUndone = true
                return AgentConversationBubble(
                    id: bubble.id,
                    role: bubble.role,
                    text: bubble.text,
                    hasAttachment: bubble.hasAttachment,
                    miniWidget: bubble.miniWidget,
                    writeAction: wa,
                    createdAtMs: bubble.createdAtMs
                )
            }
            onDataMutated?(card.islandId)
        } else {
            noticeBanner = isEn
                ? "Changes from an earlier session can be edited or deleted directly in the island."
                : "本次会话之前的改动请直接进入小岛修改或删除。"
            isOfflineNotice = false
        }
    }

    public func acceptMemorySuggestion() async {
        guard let suggestion = pendingMemorySuggestion else { return }
        let isEn = HolmKitL10n.isEnglish()
        let content = suggestion.localizedContent(isEnglish: isEn)
        let slug = await engine.autoMemoryKeySlug(category: suggestion.category, content: content)
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        do {
            _ = try await engine.upsertShaperMemory(
                memoryId: nil,
                category: suggestion.shaperCategory,
                keySlug: slug.isEmpty ? suggestion.keySlug : slug,
                content: content,
                enabled: true,
                nowMs: nowMs
            )
            pendingMemorySuggestion = nil
            noticeBanner = isEn ? "Saved to your habits." : "已记住这个习惯，下次会自动参考。"
            isOfflineNotice = false
            await onMemoriesChanged?()
        } catch {
            noticeBanner = error.localizedDescription
            isOfflineNotice = false
        }
    }

    public func dismissMemorySuggestion() {
        if let slug = pendingMemorySuggestion?.keySlug {
            dismissedMemorySlugs.insert(slug)
        }
        pendingMemorySuggestion = nil
    }

    public func pinIslandToTodaySpace(_ targetIslandId: String) {
        guard !targetIslandId.isEmpty, !isPinningToTodaySpace else { return }
        isPinningToTodaySpace = true
        let isEn = HolmKitL10n.isEnglish()
        Task { @MainActor [weak self] in
            guard let self else { return }
            defer { self.isPinningToTodaySpace = false }
            if let callback = self.onPinIslandToTodaySpace {
                await callback(targetIslandId)
                self.noticeBanner = isEn ? "Pinned to Today Space." : "已置顶到今日空间。"
                self.isOfflineNotice = false
                return
            }
            do {
                let existing = (try? await self.engine.listTodaySpacePins()) ?? []
                let nextOrder = Int64(existing.count)
                _ = try await self.engine.upsertTodaySpacePin(
                    islandId: targetIslandId,
                    sortOrder: nextOrder,
                    tileSpan: "1",
                    showLiveVector: true
                )
                self.noticeBanner = isEn ? "Pinned to Today Space." : "已置顶到今日空间。"
                self.isOfflineNotice = false
                self.onDataMutated?(targetIslandId)
            } catch {
                self.noticeBanner = error.localizedDescription
                self.isOfflineNotice = false
            }
        }
    }

    // MARK: - Answer Card Collapse (Restrained Exit)

    public func collapseAnswerCard() {
        guard isAnswerExpanded else { return }
        isAnswerExpanded = false
        isAnswerFullTextExpanded = false
    }

    public func reopenLastAnswer() {
        guard !(lastAnswerText ?? "").isEmpty || activeMiniWidget != nil || activeWriteAction != nil else { return }
        isAnswerExpanded = true
    }

    public func toggleAnswerFullText() {
        isAnswerFullTextExpanded.toggle()
    }

    /// Stages a Gate 1–4 validated `pin_mini_widget` sandbox preview directly via Rust FFI
    /// and smoothly opens the `✨ 塑岛` drawer/sheet for human confirmation (reversible anytime).
    public func pinMiniWidget(_ payload: MiniWidgetPayload) {
        guard !isPinningMiniWidget else { return }
        isPinningMiniWidget = true

        Task { [weak self] in
            guard let self else { return }
            defer { self.isPinningMiniWidget = false }
            do {
                let preview = try await self.session.preparePinMiniWidgetViaEngine(
                    islandId: payload.targetIslandId,
                    payload: payload,
                    locale: self.currentLocaleTag
                )
                let proposal = preview.asAgentPreviewProposal()
                self.lastPinnedPreview = preview
                self.activePreviewProposal = proposal
                self.noticeBanner = HolmKitL10n.isEnglish()
                    ? "Preview ready — confirm in Shape to pin it."
                    : "预览已准备好，请在「塑岛」里确认应用，可随时撤回。"
                self.isOfflineNotice = false
                self.onOpenShaperDrawer?(proposal)
            } catch {
                self.noticeBanner = error.localizedDescription
                self.isOfflineNotice = false
            }
        }
    }

    public func dismissNotice() {
        noticeBanner = nil
        lastVoiceNoticeBanner = nil
        isOfflineNotice = false
        inlineGuidanceHint = nil
    }

    /// Shows a calm inline hint when the user submits an empty prompt instead of silently ignoring it.
    public func showEmptyInputGuidance(islandName: String?) {
        let isEn = HolmKitL10n.isEnglish()
        let lower = (islandName ?? "").lowercased()
        if lower.contains("账") || lower.contains("ledger") || lower.contains("expense") {
            inlineGuidanceHint = isEn
                ? "Type an expense, question, or tweak (e.g. Lunch 28.5 or How much this month?)"
                : "先输入想记录、询问或调整的内容，例如：午餐 28.5 元，或本月花了多少。"
        } else if lower.contains("咖啡") || lower.contains("coffee") || lower.contains("caffeine") {
            inlineGuidanceHint = isEn
                ? "Type a drink to log or ask a question, e.g. Iced Americano"
                : "请输入饮品或问题，例如：下午喝了杯冰美式"
        } else {
            inlineGuidanceHint = isEn
                ? "Type a note, question, or tweak before sending."
                : "先输入想记录、询问或调整的内容再发送。"
        }
    }

    // MARK: - Pending Local Image (Zero Clipboard Access)

    public func attachImageData(_ rawData: Data) {
        let isEn = HolmKitL10n.isEnglish()
        do {
            let resized = try AgentImageResizer.resize(rawData: rawData, includeVisionDataURL: true)
            pendingImage = resized
            pendingAttachmentId = nil
            pendingAttachmentSaveTask?.cancel()
            pendingAttachmentSaveTask = nil
            // Persist locally right away when an attachments root is available so GC protection kicks in.
            if let root = attachmentsRootProvider?(), !root.isEmpty {
                let prepared = resized.asPreparedLocalMedia
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                // Item115 P2: bind the writeback to the draft generation that
                // owned this pick. The save is a wide async window; a switch /
                // new chat / abandon bumps draftGeneration, and the late id must
                // never land in the new context's shared composer slot.
                let generationAtAttach = draftGeneration
                let task = Task<String?, Never> { @MainActor [weak self] in
                    guard let self else { return nil }
                    if let meta = try? await self.engine.saveMediaAttachment(
                        attachmentsRoot: root,
                        mainBytes: prepared.mainJpegBytes,
                        thumbBytes: prepared.thumbJpegBytes,
                        width: UInt32(prepared.width),
                        height: UInt32(prepared.height),
                        nowMs: nowMs
                    ) {
                        if !Task.isCancelled, self.draftGeneration == generationAtAttach {
                            self.pendingAttachmentId = meta.attachmentId
                        }
                        return meta.attachmentId
                    }
                    return nil
                }
                pendingAttachmentSaveTask = task
            }
        } catch {
            noticeBanner = isEn
                ? "Couldn't read that image. Try a standard photo format."
                : "暂时无法读取这张图片，请换一张常见格式图片试试。"
            isOfflineNotice = false
        }
    }

    public func clearPendingImage() {
        pendingAttachmentSaveTask?.cancel()
        pendingAttachmentSaveTask = nil
        // Item115 P2: cancel a save that submit detached because its id was not
        // ready. Without this handle the late completion could still write the
        // id after the context change (the generation guard is the second line
        // of defense for engine calls that ignore cancellation).
        detachedAttachmentSaveTask?.cancel()
        detachedAttachmentSaveTask = nil
        pendingImage = nil
        pendingAttachmentId = nil
        Task { await session.clearPendingAttachment() }
    }

    /// Item115: clear every unsent composer artifact for the active context —
    /// draft text, voice base text, pending image and attachment reference.
    ///
    /// The product semantics are clear-on-switch / clear-on-reset: an unsent
    /// draft belongs to one island and is never carried into another context.
    /// Sent conversation history is never removed here; it stays recoverable
    /// through session history and history rollback.
    public func clearComposerDraft() {
        draftGeneration += 1
        voiceSessionToken &+= 1
        // Stop any in-flight dictation; its late transcript is additionally
        // dropped by the generation guard in the start callback.
        voiceInput.stopListening(emitFinished: false)
        voiceBaseText = ""
        inputText = ""
        clearPendingImage()
    }

    /// Item115 P1: attach an asynchronously loaded image only when [generation]
    /// captured at pick time is still the active draft generation. Returns
    /// `false` (and discards the image) when the context changed meanwhile.
    @discardableResult
    public func attachImageData(_ rawData: Data, generation: Int) -> Bool {
        guard generation == draftGeneration else { return false }
        attachImageData(rawData)
        return true
    }

    /// Item115: clear the visible run/conversation surface — transcript bubbles,
    /// tool-step/failure summary, banners and transient proposal/card state —
    /// for an explicit abandon/close or "新对话". This is view-state only: sent
    /// messages remain in the session store and are reloaded by
    /// `restoreHistory(for:)` / history rollback, so no history is deleted.
    public func resetConversationSurface() {
        activeStreamTask?.cancel()
        activeStreamTask = nil
        isRunning = false
        currentStatusLabel = nil
        steps = []
        isStepsExpanded = false
        streamingReply = ""
        lastAnswerText = nil
        isAnswerExpanded = false
        isAnswerFullTextExpanded = false
        noticeBanner = nil
        isOfflineNotice = false
        showContinueButton = false
        pendingBatchProposal = nil
        pendingFieldAddition = nil
        activePreviewProposal = nil
        activeMiniWidget = nil
        activeWriteAction = nil
        pendingMemorySuggestion = nil
        runLatestMiniWidget = nil
        runLatestWriteAction = nil
        lastPinnedPreview = nil
        livePreviewTheme = nil
        transcript = []
    }

    /// Item115: full clean context for an explicit 放弃/关闭 of a creation
    /// preview or draft — stale conversation surface plus every unsent composer
    /// artifact. Sent history is preserved in storage.
    public func resetForAbandon() {
        resetConversationSurface()
        clearComposerDraft()
    }

    // MARK: - Voice Input (Cloud Endpoint & On-Device Dictation)

    /// True while voice capture/transcription should block sending the composer draft.
    public var isVoiceBlockingSend: Bool {
        voiceInput.state.isTranscribing
            || voiceInput.state == .requestingPermission
            || (voiceInput.state.isListening
                && (voiceInput.activeSessionMode == .cloudEndpoint || voiceInput.effectiveMode == .cloudEndpoint))
    }

    /// Whether the send action is currently enabled for the composer.
    public var canSend: Bool {
        guard !isVoiceBlockingSend else { return false }
        let hasText = !inputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        return hasText || hasPendingAttachment
    }

    public func toggleVoiceInput() {
        if voiceInput.state.isTranscribing || voiceInput.state == .requestingPermission {
            voiceSessionToken &+= 1
            voiceInput.stopListening(emitFinished: false)
            return
        }
        if voiceInput.state.isListening {
            if voiceInput.activeSessionMode == .cloudEndpoint {
                // Keep voiceSessionToken intact so the async cloud transcription result
                // (or failure banner) is accepted under tokenAtStart.
                voiceInput.stopListening(emitFinished: true)
            } else {
                voiceSessionToken &+= 1
                voiceInput.stopListening(emitFinished: true)
            }
            return
        }
        if let lastVoiceNoticeBanner, noticeBanner == lastVoiceNoticeBanner {
            noticeBanner = nil
        }
        lastVoiceNoticeBanner = nil
        voiceBaseText = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
        let generationAtStart = draftGeneration
        voiceSessionToken &+= 1
        let tokenAtStart = voiceSessionToken
        Task { @MainActor [weak self] in
            guard let self else { return }
            await self.voiceInput.startListening(
                onTranscript: { [weak self] partial in
                    guard let self else { return }
                    // A transcript started under a previous island/generation must
                    // not overwrite the draft after a switch/reset (same cross-
                    // island leak class as the late PhotosPicker image).
                    guard self.draftGeneration == generationAtStart,
                          self.voiceSessionToken == tokenAtStart
                    else { return }
                    if self.voiceBaseText.isEmpty {
                        self.inputText = partial
                    } else {
                        self.inputText = "\(self.voiceBaseText) \(partial)"
                    }
                },
                onUnavailable: { [weak self] reason in
                    guard let self else { return }
                    guard self.draftGeneration == generationAtStart,
                          self.voiceSessionToken == tokenAtStart
                    else { return }
                    self.noticeBanner = reason
                    self.lastVoiceNoticeBanner = reason
                    self.isOfflineNotice = false
                }
            )
        }
    }

    // MARK: - Submit / Steering / Stop / Continue

    public func submit(
        islandId: String?,
        explicitPrompt: String? = nil,
        openDrawerIfNeeded: Bool = false,
        entryMode: SessionEntryMode? = nil
    ) {
        voiceSessionToken &+= 1
        if voiceInput.state.isActive {
            // Never upload discarded cloud audio on submit; only on-device streaming emits finished.
            let shouldEmitFinished = voiceInput.activeSessionMode == .onDevice && voiceInput.state.isListening
            voiceInput.stopListening(emitFinished: shouldEmitFinished)
        }
        let raw = (explicitPrompt ?? inputText).trimmingCharacters(in: .whitespacesAndNewlines)
        let imageToSend = pendingImage
        let attachmentIdToSend = pendingAttachmentId
        guard !raw.isEmpty || imageToSend != nil else {
            showEmptyInputGuidance(islandName: nil)
            return
        }
        inlineGuidanceHint = nil

        let promptText = raw.isEmpty
            ? (HolmKitL10n.isEnglish() ? "Please read this image and log or organize it." : "帮我看看这张图并记下来或整理一下。")
            : raw

        let targetIslandId = islandId ?? activeIslandId
        let resolvedEntryMode: SessionEntryMode = entryMode ?? focusedTarget?.mode ?? .talkBar

        // Clear input immediately for snappy UX.
        if explicitPrompt == nil {
            inputText = ""
        }

        // Live steering while a run is already in progress.
        if isRunning {
            transcript.append(AgentConversationBubble(role: .steering, text: promptText))
            currentStatusLabel = HolmKitL10n.isEnglish()
                ? "Got it — adjusting next step…"
                : "已收到补充，下一步会一并考虑…"
            Task {
                await session.steer(text: promptText)
            }
            return
        }

        activeIslandId = targetIslandId

        // Offline / unconfigured smooth degradation (zero red boxes).
        if !isModelConfigured {
            isOfflineNotice = true
            noticeBanner = AgentStatusCopy.offlineFallbackNotice(locale: currentLocaleTag)
            Task { @MainActor [weak self] in
                guard let self else { return }
                if let saved = await self.onOfflineQuickSave?(promptText, targetIslandId), saved {
                    self.noticeBanner = nil
                    self.isOfflineNotice = false
                    return
                }
                self.runStream(
                    userText: promptText,
                    islandId: targetIslandId,
                    image: imageToSend,
                    attachmentId: attachmentIdToSend,
                    openDrawerIfNeeded: openDrawerIfNeeded,
                    entryMode: resolvedEntryMode
                )
            }
            return
        }

        let inFlightSaveTask = (attachmentIdToSend == nil) ? pendingAttachmentSaveTask : nil
        pendingAttachmentSaveTask = nil
        // Item115 P2: keep the detached task cancellable by a subsequent
        // switch/clear instead of leaking an untracked late writeback.
        detachedAttachmentSaveTask = inFlightSaveTask
        pendingImage = nil
        pendingAttachmentId = nil
        if openDrawerIfNeeded {
            onOpenShaperDrawer?(activePreviewProposal)
        }
        if let inFlightSaveTask {
            isRunning = true
            Task { @MainActor [weak self] in
                let savedId = await inFlightSaveTask.value
                guard let self else { return }
                self.runStream(
                    userText: promptText,
                    islandId: targetIslandId,
                    image: imageToSend,
                    attachmentId: savedId,
                    openDrawerIfNeeded: openDrawerIfNeeded,
                    entryMode: resolvedEntryMode
                )
            }
        } else {
            runStream(
                userText: promptText,
                islandId: targetIslandId,
                image: imageToSend,
                attachmentId: attachmentIdToSend,
                openDrawerIfNeeded: openDrawerIfNeeded,
                entryMode: resolvedEntryMode
            )
        }
    }

    public func stop() {
        activeStreamTask?.cancel()
        activeStreamTask = nil
        isRunning = false
        currentStatusLabel = nil
        // The cancelled stream may never deliver `.agentEnd(.cancelled)` because the
        // consuming Task is torn down, so resolve in-flight steps immediately.
        finalizeRunningSteps(for: .cancelled)
        showContinueButton = false
        Task {
            await session.stop()
        }
    }

    /// Resolves any tool step left in `.running` when the run reaches a terminal state.
    private func finalizeRunningSteps(for reason: AgentEndReason) {
        guard steps.contains(where: { $0.phase == .running }) else { return }
        let targetPhase: AgentToolStepPhase = switch reason {
        case .cancelled:
            .cancelled
        case .error, .stalled:
            .failed
        default:
            // maxTurns / offline fallback / completed: tool calls are awaited before
            // agentEnd; a leftover spinner means the stream was cut, so treat it as
            // cancelled rather than leaving an indefinite spinner.
            .cancelled
        }
        for idx in steps.indices where steps[idx].phase == .running {
            let step = steps[idx]
            let copy = AgentToolSemantics.copy(
                for: AgentToolSemanticSnapshot(
                    toolName: step.toolName,
                    phase: targetPhase,
                    locale: currentLocaleTag,
                    argsJson: step.argsJson
                )
            )
            steps[idx].phase = targetPhase
            steps[idx].label = copy.main
            if steps[idx].paramsDetail == nil {
                steps[idx].paramsDetail = copy.paramsDetail
            }
        }
    }

    /// Aggregate state for the collapsed process summary.
    ///
    /// Item 129 / R4-F09: a failed step only turns the capsule red when the turn never recovered.
    /// Once the run is idle and the latest terminal step succeeded (or a preview / write action was
    /// produced successfully), earlier self-healed failures stay visible in the step list but no
    /// longer raise a red "failed" capsule.
    public var processState: AgentToolStepPhase {
        Self.resolveProcessState(
            steps: steps,
            isRunning: isRunning,
            hasSuccessfulOutcome: activePreviewProposal != nil || activeWriteAction != nil
        )
    }

    /// Primary collapsed-summary text: the active action while running, otherwise the
    /// last step's semantic outcome (specific copy, never a bare "已完成").
    public var processSummaryText: String? {
        Self.resolveProcessSummaryText(
            steps: steps,
            isRunning: isRunning,
            hasSuccessfulOutcome: activePreviewProposal != nil || activeWriteAction != nil
        )
    }

    /// Pure aggregate used by `processState` (unit-tested).
    nonisolated public static func resolveProcessState(
        steps: [AgentStepItem],
        isRunning: Bool,
        hasSuccessfulOutcome: Bool
    ) -> AgentToolStepPhase {
        if steps.contains(where: { $0.phase == .running }) || isRunning {
            return .running
        }
        if steps.contains(where: { $0.phase == .failed }) {
            let latestTerminal = steps.last(where: { $0.phase != .running })
            let recovered = latestTerminal?.phase == .succeeded || hasSuccessfulOutcome
            if !recovered {
                return .failed
            }
        }
        if steps.contains(where: { $0.phase == .cancelled }) {
            return .cancelled
        }
        return .succeeded
    }

    /// Pure summary text used by `processSummaryText` (unit-tested).
    nonisolated public static func resolveProcessSummaryText(
        steps: [AgentStepItem],
        isRunning: Bool,
        hasSuccessfulOutcome: Bool
    ) -> String? {
        if let running = steps.last(where: { $0.phase == .running }) {
            return running.label
        }
        switch resolveProcessState(steps: steps, isRunning: isRunning, hasSuccessfulOutcome: hasSuccessfulOutcome) {
        case .failed:
            return steps.last(where: { $0.phase == .failed })?.label
        case .cancelled:
            return steps.last(where: { $0.phase == .cancelled })?.label
        case .succeeded:
            if let latestTerminal = steps.last(where: { $0.phase != .running }),
               latestTerminal.phase == .succeeded {
                return latestTerminal.label
            }
            if let succeeded = steps.last(where: { $0.phase == .succeeded }) {
                return succeeded.label
            }
            return steps.last?.label
        case .running:
            return steps.last?.label
        }
    }

    public var processAccessibilityLabel: String {
        let isEn = HolmKitL10n.isEnglish()
        let count = steps.count
        let stateText: String = switch processState {
        case .running: isEn ? "Processing" : "处理中"
        case .succeeded: isEn ? "Completed \(count) steps" : "已完成 \(count) 个步骤"
        case .failed: isEn ? "\(steps.filter { $0.phase == .failed }.count) step(s) failed" : "\(steps.filter { $0.phase == .failed }.count) 个步骤失败"
        case .cancelled: isEn ? "Cancelled" : "已取消"
        }
        let detail = processSummaryText.map { "：\($0)" } ?? ""
        var label = stateText + detail
        // Surface the last failure's underlying message to VoiceOver even when
        // the step list is collapsed; the visual error stays in the expanded row.
        if let failed = steps.last(where: { $0.phase == .failed }),
           let error = failed.errorMessage, !error.isEmpty {
            label += isEn ? ". Error: \(error)" : "。错误：\(error)"
        }
        return label
    }

    public func continueAfterTurnLimit(islandId: String?) {
        showContinueButton = false
        let prompt = HolmKitL10n.isEnglish() ? "Please continue." : "请继续刚才的步骤。"
        Task { @MainActor [weak self] in
            guard let self else { return }
            await self.session.continueFromTurnLimit()
            self.runStream(
                userText: prompt,
                islandId: islandId ?? self.activeIslandId,
                image: nil,
                attachmentId: nil,
                openDrawerIfNeeded: false
            )
        }
    }

    // MARK: - Controlled Proposals (Batch Confirmation, Field Addition, Preview Apply/Discard)

    public func confirmPendingBatch(targetPathOverride: String? = nil) async {
        guard let proposal = pendingBatchProposal, !isConfirmingBatch else { return }
        let isEn = HolmKitL10n.isEnglish()

        #if os(iOS)
        if targetPathOverride == nil {
            if proposal.kind == .exportHtml {
                onRequestExportDestination?(proposal)
                return
            }
            if proposal.kind == .syncMarkdown {
                onRequestSyncFolderDestination?(proposal)
                return
            }
        }
        #endif

        isConfirmingBatch = true
        defer { isConfirmingBatch = false }

        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tzOffset = Int32(TimeZone.current.secondsFromGMT())
        let allowedRoots = allowedExportRootsProvider?() ?? []

        do {
            switch proposal.kind {
            case .batchMutation:
                _ = try await engine.confirmAgentBatchMutation(
                    previewId: proposal.previewId,
                    nowMs: nowMs
                )
                pendingBatchProposal = nil
                onDataMutated?(activeIslandId)
                noticeBanner = isEn
                    ? "Applied \(proposal.itemCount) changes."
                    : "已为你完成 \(proposal.itemCount) 项改动。"
                isOfflineNotice = false

            case .exportHtml:
                guard let path = targetPathOverride, !path.isEmpty else {
                    onRequestExportDestination?(proposal)
                    return
                }
                _ = try await engine.confirmAgentExportHtml(
                    previewId: proposal.previewId,
                    targetPath: path,
                    allowedRoots: allowedRoots,
                    nowMs: nowMs,
                    tzOffsetSecs: tzOffset
                )
                pendingBatchProposal = nil
                noticeBanner = isEn ? "Webpage exported." : "离线网页已导出。"
                isOfflineNotice = false

            case .syncMarkdown:
                guard let folder = targetPathOverride, !folder.isEmpty else {
                    onRequestSyncFolderDestination?(proposal)
                    return
                }
                _ = try await engine.confirmAgentSyncMarkdown(
                    previewId: proposal.previewId,
                    targetFolder: folder,
                    allowedRoots: allowedRoots,
                    nowMs: nowMs
                )
                pendingBatchProposal = nil
                onDataMutated?(activeIslandId)
                noticeBanner = isEn ? "Markdown folder synced." : "笔记目录已同步完成。"
                isOfflineNotice = false
            }
        } catch {
            noticeBanner = error.localizedDescription
            isOfflineNotice = false
        }
    }

    public func dismissPendingBatch() {
        pendingBatchProposal = nil
    }

    public func chooseSaveUnknownFieldsToNote() {
        guard let proposal = pendingFieldAddition else { return }
        pendingFieldAddition = nil
        let isEn = HolmKitL10n.isEnglish()
        let fields = proposal.unknownFields.joined(separator: isEn ? ", " : "、")
        let followUp = isEn
            ? "Save those extra details (\(fields)) into the note field directly."
            : "把这些额外信息（\(fields)）先记入备注字段里。"
        submit(islandId: proposal.islandId ?? activeIslandId, explicitPrompt: followUp)
    }

    public func chooseAddNewFieldsAndSave() {
        guard let proposal = pendingFieldAddition else { return }
        pendingFieldAddition = nil
        let isEn = HolmKitL10n.isEnglish()
        let fields = proposal.unknownFields.joined(separator: isEn ? ", " : "、")
        let followUp = isEn
            ? "Please add these new fields (\(fields)) to the island structure, preview the change first, and then save the record."
            : "帮我顺手新增字段（\(fields)）并先展示预览，确认后再保存这条记录。"
        onOpenShaperDrawer?(nil)
        submit(islandId: proposal.islandId ?? activeIslandId, explicitPrompt: followUp, openDrawerIfNeeded: true)
    }

    public func dismissPendingFieldAddition() {
        pendingFieldAddition = nil
    }

    public func applyActivePreview(legacyApply: (() async throws -> Void)? = nil) async {
        guard !isApplyingPreview else { return }
        isApplyingPreview = true
        defer { isApplyingPreview = false }
        var targetIslandId = activePreviewProposal?.islandId ?? activeIslandId

        do {
            if let proposal = activePreviewProposal {
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                // Item102: a sandbox proposal is committed ONLY through the engine
                // sandbox confirm path. The native Shaper coordinator apply must
                // never run first (it could double-write or mis-target the island),
                // and confirm errors must surface instead of being swallowed.
                let committed = try await engine.confirmAgentSandboxPreview(
                    previewId: proposal.previewId,
                    nowMs: nowMs
                )
                targetIslandId = committed.islandId
                sandboxPreviewRenderStates[proposal.previewId] = nil
                activePreviewProposal = nil
                livePreviewTheme = nil
                if let targetIslandId {
                    onRefreshTheme?(targetIslandId)
                }
                await onAgentSandboxPreviewCommitted?(
                    proposal.previewId,
                    committed.islandId,
                    committed.isCreate
                )
                onDataMutated?(targetIslandId)
                noticeBanner = HolmKitL10n.isEnglish() ? "Changes applied." : "已应用新调整。"
                isOfflineNotice = false
            } else if let legacyApply {
                try await legacyApply()
                if let targetIslandId {
                    onRefreshTheme?(targetIslandId)
                }
            }
        } catch {
            noticeBanner = error.localizedDescription
            isOfflineNotice = false
        }
    }

    /// Render state of the active sandbox preview. Unknown (not yet reported) is `.rendering`, so
    /// "Apply" stays disabled until a render actually succeeded.
    public var activePreviewRenderState: AgentSandboxPreviewRenderState {
        guard let proposal = activePreviewProposal else { return .rendering }
        return sandboxPreviewRenderStates[proposal.previewId] ?? .rendering
    }

    /// Whether the "Apply" button may be enabled for the active preview.
    public var canApplyActivePreview: Bool {
        activePreviewProposal != nil && activePreviewRenderState.canApply && !isApplyingPreview
    }

    public func setSandboxPreviewRenderState(_ state: AgentSandboxPreviewRenderState, for previewId: String) {
        sandboxPreviewRenderStates[previewId] = state
    }

    /// Validates the active sandbox preview by rendering it once when no surface has reported a state
    /// yet (e.g. the canvas is gated away from this island), so the drawer never enables "Apply" on an
    /// unrendered proposal nor stays disabled forever.
    public func validateActiveSandboxPreviewIfNeeded(nowMs: Int64? = nil, tzOffsetSecs: Int32? = nil) async {
        guard let proposal = activePreviewProposal,
              sandboxPreviewRenderStates[proposal.previewId] == nil else { return }
        sandboxPreviewRenderStates[proposal.previewId] = .rendering
        do {
            _ = try await engine.renderAgentSandboxPreview(
                previewId: proposal.previewId,
                nowMs: nowMs ?? Int64(Date().timeIntervalSince1970 * 1000),
                tzOffsetSecs: tzOffsetSecs ?? Int32(TimeZone.current.secondsFromGMT())
            )
            if sandboxPreviewRenderStates[proposal.previewId] == .rendering {
                sandboxPreviewRenderStates[proposal.previewId] = .ready
            }
        } catch {
            if sandboxPreviewRenderStates[proposal.previewId] == .rendering {
                sandboxPreviewRenderStates[proposal.previewId] =
                    .failed(message: AgentSandboxPreviewRenderState.failureMessage(from: error))
            }
        }
    }

    public func discardActivePreview() {
        let previewId = activePreviewProposal?.previewId
        if let previewId { sandboxPreviewRenderStates[previewId] = nil }
        activePreviewProposal = nil
        if let previewId {
            Task { _ = try? await self.engine.discardAgentSandboxPreview(previewId: previewId) }
        }
        // Item115 (B-ABANDON-RESIDUE-01): abandoning a preview returns the panel
        // to a clean next-input context — stale bubbles/failure steps/banner and
        // the unsent draft/media all go. Sent history stays in storage.
        resetForAbandon()
    }

    // MARK: - Internal Stream Execution

    var currentLocaleTag: String {
        HolmKitL10n.isEnglish() ? "en" : "zh-Hans"
    }

    private func runStream(
        userText: String,
        islandId: String?,
        image: ResizedAgentImage?,
        attachmentId: String?,
        openDrawerIfNeeded: Bool,
        entryMode: SessionEntryMode = .talkBar
    ) {
        activeStreamTask?.cancel()
        isRunning = true
        isOfflineNotice = false
        showContinueButton = false
        noticeBanner = nil
        steps = []
        isStepsExpanded = false
        streamingReply = ""
        currentStatusLabel = AgentStatusCopy.readingContextLabel(locale: currentLocaleTag)
        runEmittedUndoForAddRecord = false
        runEmittedPreviewOrModal = openDrawerIfNeeded
        runLatestMiniWidget = nil
        runLatestWriteAction = nil
        pendingMemorySuggestion = nil

        transcript.append(
            AgentConversationBubble(
                role: .user,
                text: userText,
                hasAttachment: image != nil || attachmentId != nil
            )
        )

        let context = AgentRunContext(
            activeIslandId: islandId,
            focusedNodeId: focusedTarget?.nodeId,
            focusedRecordId: focusedTarget?.recordId,
            focusedEntity: focusedTarget?.entity,
            focusedDisplayLabel: focusedTarget?.displayLabel,
            entryMode: entryMode,
            injectMemories: injectMemories,
            allowedExportRoots: allowedExportRootsProvider?() ?? [],
            locale: currentLocaleTag,
            supportsVision: true
        )

        let streamTask = Task { @MainActor [weak self] in
            guard let self else { return }
            let eventStream = await self.session.run(
                userText: userText,
                context: context,
                attachedImage: image,
                pendingAttachmentId: attachmentId
            )

            for await event in eventStream {
                if Task.isCancelled { break }
                self.handleEvent(event)
            }

            if self.isRunning {
                self.isRunning = false
                self.currentStatusLabel = nil
                self.finalizeRunningSteps(for: .error(message: "stream ended"))
            }
            self.activeStreamTask = nil
        }
        activeStreamTask = streamTask
    }

    private func handleEvent(_ event: AgentEvent) {
        switch event {
        case .agentStart:
            break

        case .turnStart:
            break

        case let .textDelta(delta):
            streamingReply += delta

        case let .toolStart(callId, toolName, humanStatusLabel, argsJson):
            currentStatusLabel = humanStatusLabel
            let startCopy = AgentToolSemantics.copy(
                for: AgentToolSemanticSnapshot(
                    toolName: toolName,
                    phase: .running,
                    locale: currentLocaleTag,
                    argsJson: argsJson
                )
            )
            steps.append(
                AgentStepItem(
                    id: callId,
                    toolName: toolName,
                    phase: .running,
                    label: humanStatusLabel,
                    paramsDetail: startCopy.paramsDetail,
                    argsJson: argsJson
                )
            )

        case let .toolEnd(callId, toolName, ok, humanLabel, errorCode, errorMessage):
            let phase: AgentToolStepPhase = ok ? .succeeded : .failed
            if let idx = steps.firstIndex(where: { $0.id == callId }) {
                var updated = steps[idx]
                updated.toolName = toolName
                updated.phase = phase
                updated.label = humanLabel
                updated.errorMessage = errorMessage
                if updated.paramsDetail == nil {
                    updated.paramsDetail = AgentToolSemantics.copy(
                        for: AgentToolSemanticSnapshot(
                            toolName: toolName,
                            phase: phase,
                            locale: currentLocaleTag,
                            argsJson: updated.argsJson,
                            errorCode: errorCode,
                            errorMessage: errorMessage
                        )
                    ).paramsDetail
                }
                steps[idx] = updated
            } else {
                steps.append(
                    AgentStepItem(
                        id: callId,
                        toolName: toolName,
                        phase: phase,
                        label: humanLabel,
                        errorMessage: errorMessage
                    )
                )
            }
            currentStatusLabel = humanLabel

        case let .previewReady(proposal):
            runEmittedPreviewOrModal = true
            activePreviewProposal = proposal
            if proposal.kind == .theme, let theme = Self.decodeThemeSpec(from: proposal.payloadJson) {
                livePreviewTheme = theme
            }
            // Design v3 UE #2: Automatically slide open the ✨ 塑岛 drawer seamlessly.
            onOpenShaperDrawer?(proposal)

        case let .undoAvailable(notice):
            if notice.expiresAfterSecs <= 4.1 {
                runEmittedUndoForAddRecord = true
            }
            onUndoNotice?(notice)
            onDataMutated?(notice.islandId ?? activeIslandId)

        case let .writeActionReady(card):
            runLatestWriteAction = card
            activeWriteAction = card

        case let .memorySuggestionReady(suggestion):
            if !dismissedMemorySlugs.contains(suggestion.keySlug) {
                pendingMemorySuggestion = suggestion
            }

        case let .memoriesInjected(refs):
            lastInjectedMemories = refs

        case let .batchProposalReady(proposal):
            runEmittedPreviewOrModal = true
            pendingBatchProposal = proposal

        case let .fieldAdditionProposalReady(proposal):
            runEmittedPreviewOrModal = true
            pendingFieldAddition = proposal

        case let .miniWidgetReady(widget):
            runLatestMiniWidget = widget
            activeMiniWidget = widget
            isAnswerExpanded = true

        case let .compactionApplied(_, humanNotice):
            noticeBanner = humanNotice
            isOfflineNotice = false

        case let .notice(humanMessage):
            noticeBanner = humanMessage
            if humanMessage.contains("离线快捷模式") || humanMessage.lowercased().contains("offline quick mode") {
                isOfflineNotice = true
            }

        case .turnEnd:
            break

        case let .agentEnd(reason, finalText):
            isRunning = false
            currentStatusLabel = nil
            finalizeRunningSteps(for: reason)
            let cleanFinal = finalText.trimmingCharacters(in: .whitespacesAndNewlines)
            let displayFinal = cleanFinal.isEmpty
                ? streamingReply.trimmingCharacters(in: .whitespacesAndNewlines)
                : cleanFinal
            streamingReply = ""

            switch reason {
            case .completed:
                let widgetForTurn = runLatestMiniWidget
                let writeActionForTurn = runLatestWriteAction
                runLatestMiniWidget = nil
                runLatestWriteAction = nil
                if !displayFinal.isEmpty || widgetForTurn != nil || writeActionForTurn != nil {
                    transcript.append(
                        AgentConversationBubble(
                            role: .assistant,
                            text: displayFinal,
                            miniWidget: widgetForTurn,
                            writeAction: writeActionForTurn
                        )
                    )
                }
                if let writeActionForTurn {
                    activeWriteAction = writeActionForTurn
                }
                // Design v2 §2.3.2: Keep a compact inline write-action card ("查看 / 撤销") visible
                // even after 4s Toast dismissal, without taking up large canvas height.
                if let writeActionForTurn, !runEmittedPreviewOrModal {
                    lastAnswerText = displayFinal.isEmpty ? writeActionForTurn.summaryLabel : displayFinal
                    if let widgetForTurn {
                        activeMiniWidget = widgetForTurn
                    }
                    isAnswerExpanded = true
                    isAnswerFullTextExpanded = false
                } else if runEmittedUndoForAddRecord && !runEmittedPreviewOrModal && widgetForTurn == nil {
                    isAnswerExpanded = false
                    lastAnswerText = nil
                    activeMiniWidget = nil
                } else if (!displayFinal.isEmpty || widgetForTurn != nil) && !runEmittedPreviewOrModal {
                    lastAnswerText = displayFinal.isEmpty ? nil : displayFinal
                    if let widgetForTurn {
                        activeMiniWidget = widgetForTurn
                    }
                    isAnswerExpanded = true
                    isAnswerFullTextExpanded = false
                }

            case .cancelled:
                break

            case let .stalled(message):
                noticeBanner = message
                isOfflineNotice = false

            case let .maxTurnsReached(_, message):
                noticeBanner = message
                isOfflineNotice = false
                showContinueButton = true

            case let .offlineFallback(message):
                isOfflineNotice = true
                noticeBanner = message
                if !displayFinal.isEmpty && displayFinal != message {
                    lastAnswerText = displayFinal
                    isAnswerExpanded = true
                    isAnswerFullTextExpanded = false
                }

            case let .error(message):
                noticeBanner = message
                isOfflineNotice = false
            }
        }
    }

    static func decodeThemeSpec(from payloadJson: String) -> HolmThemeSpec? {
        guard let data = payloadJson.data(using: .utf8),
              let json = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let patch = json["theme_patch"] as? [String: Any],
              let patchData = try? JSONSerialization.data(withJSONObject: patch)
        else {
            return nil
        }
        return try? JSONDecoder().decode(HolmThemeSpec.self, from: patchData)
    }
}

// MARK: - Semantic Spinner

/// A pure-SwiftUI indeterminate progress spinner.
///
/// `ProgressView` is AppKit-backed on macOS and rasterizes as a broken placeholder under
/// headless `ImageRenderer` snapshots; this shape renders identically in the live app and in
/// deterministic bitmap evidence while animating continuously. Motion is disabled (static arc)
/// when the user has Reduce Motion enabled.
struct SemanticProgressSpinner: View {
    var size: CGFloat = 12
    var lineWidth: CGFloat = 1.6
    var tint: Color = .accentColor

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var rotation: Double = 0

    var body: some View {
        ZStack {
            Circle()
                .stroke(tint.opacity(0.18), lineWidth: lineWidth)
            Circle()
                .trim(from: 0.12, to: 0.92)
                .stroke(tint, style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))
                .rotationEffect(.degrees(rotation))
        }
        .frame(width: size, height: size)
        .onAppear {
            guard !reduceMotion else { return }
            withAnimation(.linear(duration: 0.85).repeatForever(autoreverses: false)) {
                rotation = 360
            }
        }
        .accessibilityHidden(true)
    }
}

// MARK: - Unified Talk Bar View (Zero Technical Jargon)

public struct AgentTalkBarView: View {
    @Bindable public var controller: AgentTalkController
    public let islandId: String?
    public let islandName: String?
    public let accentColor: Color
    public let style: AgentTalkBarStyle
    public let entryMode: SessionEntryMode?
    public var onSubmitted: (() -> Void)?
    /// Step ids whose per-step detail (parameters / raw tool name) starts expanded.
    /// Defaults to empty for normal use; useful for previews and visual snapshots.
    public var initiallyExpandedStepIDs: Set<String>
    /// Optional Shaper memory coordinator powering the peer `MemoryStatusCapsule` row.
    /// When `nil` (compact quick-talk bars, previews, unit tests) the row is hidden and
    /// all existing call sites keep their previous behavior.
    public let memoryCoordinator: ShaperCoordinator?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var colorScheme
    @FocusState private var isInputFocused: Bool
    @State private var selectedPhotoItem: PhotosPickerItem?
    @State private var isDropTargeted: Bool = false
    @State private var expandedStepIDs: Set<String>

    public init(
        controller: AgentTalkController,
        islandId: String?,
        islandName: String?,
        accentColor: Color = .accentColor,
        style: AgentTalkBarStyle = .topBar,
        entryMode: SessionEntryMode? = nil,
        onSubmitted: (() -> Void)? = nil,
        initiallyExpandedStepIDs: Set<String> = [],
        memoryCoordinator: ShaperCoordinator? = nil
    ) {
        self.controller = controller
        self.islandId = islandId
        self.islandName = islandName
        self.accentColor = accentColor
        self.style = style
        self.entryMode = entryMode
        self.onSubmitted = onSubmitted
        self.initiallyExpandedStepIDs = initiallyExpandedStepIDs
        self.memoryCoordinator = memoryCoordinator
        _expandedStepIDs = State(initialValue: initiallyExpandedStepIDs)
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    private var placeholderText: String {
        AgentTalkPlaceholder.placeholder(
            isRunning: controller.isRunning,
            style: style,
            entryMode: entryMode,
            islandName: islandName,
            isEnglish: isEnglish
        )
    }

    private var canSend: Bool {
        controller.canSend
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.xs) {
            if style != .compact {
                // Collapsed Q&A capsule or live answer card sits smoothly above floating capsule on iOS,
                // or below the input bar on macOS.
                if style == .floatingCapsule {
                    floatingUpperCards
                }
            }

            if let focused = controller.focusedTarget {
                focusCapsule(focused)
                    .transition(.opacity.combined(with: .move(edge: .top)))
            }

            inputShell

            memoryStatusRow

            if !controller.steps.isEmpty || (controller.isRunning && controller.currentStatusLabel != nil) {
                processCard
                    .transition(.opacity.combined(with: .move(edge: .bottom)))
            }

            if let notice = controller.noticeBanner {
                gentleNoticeRow(notice)
                    .transition(.opacity)
            } else if let guidance = controller.inlineGuidanceHint {
                gentleNoticeRow(guidance)
                    .transition(.opacity)
            }

            if let batch = controller.pendingBatchProposal {
                batchConfirmationCard(batch)
            }

            if let fieldProp = controller.pendingFieldAddition {
                fieldAdditionChoiceCard(fieldProp)
            }

            if let suggestion = controller.pendingMemorySuggestion {
                memorySuggestionChip(suggestion)
                    .transition(.opacity.combined(with: .move(edge: .top)))
            }

            if style == .topBar {
                floatingUpperCards
            }
        }
        .frame(maxWidth: style == .topBar ? 720 : .infinity, alignment: .center)
        .holmMotionAnimation(.easeOut(duration: 0.18), value: controller.isRunning)
        .holmMotionAnimation(.easeOut(duration: 0.18), value: controller.isAnswerExpanded)
        .holmMotionAnimation(.easeOut(duration: 0.16), value: controller.focusedTarget?.id)
        .holmMotionAnimation(.easeOut(duration: 0.16), value: controller.pendingMemorySuggestion?.id)
        #if os(iOS)
        .onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillHideNotification)) { _ in
            // A9: sync FocusState when keyboard hides externally while strictly preserving `controller.inputText`.
            if isInputFocused {
                isInputFocused = false
            }
        }
        #endif
        .onChange(of: selectedPhotoItem) { _, newItem in
            guard let newItem else { return }
            // Capture the generation at pick time, before the async transfer;
            // a slow load that resolves after a switch/reset is rejected.
            let generationAtPick = controller.draftGeneration
            Task { @MainActor in
                defer { selectedPhotoItem = nil }
                if let data = try? await newItem.loadTransferable(type: Data.self) {
                    controller.attachImageData(data, generation: generationAtPick)
                }
            }
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard let url = urls.first else { return false }
            let ext = url.pathExtension.lowercased()
            guard ["png", "jpg", "jpeg", "heic", "webp", "gif"].contains(ext) else { return false }
            let access = url.startAccessingSecurityScopedResource()
            defer { if access { url.stopAccessingSecurityScopedResource() } }
            guard let data = try? Data(contentsOf: url) else { return false }
            controller.attachImageData(data)
            return true
        } isTargeted: { targeted in
            isDropTargeted = targeted
        }
    }

    // MARK: - Subviews

    @ViewBuilder
    private var floatingUpperCards: some View {
        if controller.isAnswerExpanded,
           let answer = controller.lastAnswerText, !answer.isEmpty
        {
            answerCard(
                answer,
                miniWidget: controller.activeMiniWidget,
                writeAction: controller.activeWriteAction
            )
            .transition(.opacity.combined(with: .move(edge: style == .floatingCapsule ? .bottom : .top)))
        } else if controller.isAnswerExpanded,
                  (controller.activeMiniWidget != nil || controller.activeWriteAction != nil)
        {
            answerCard(
                "",
                miniWidget: controller.activeMiniWidget,
                writeAction: controller.activeWriteAction
            )
            .transition(.opacity.combined(with: .move(edge: style == .floatingCapsule ? .bottom : .top)))
        } else if controller.hasCollapsedAnswerCapsule {
            Button {
                HolmReducedMotion.perform(.easeOut(duration: 0.18), reduceMotion: reduceMotion) {
                    controller.reopenLastAnswer()
                }
            } label: {
                HStack(spacing: 5) {
                    Image(systemName: "bubble.left.and.text.bubble.right")
                        .font(.caption2)
                    Text(isEnglish ? "Last answer" : "上次问答")
                        .font(.caption2.weight(.medium))
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
                .background(DesignTokens.cardBackground.opacity(0.92), in: Capsule())
                .overlay(
                    Capsule()
                        .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
                )
                .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
        }
    }

    private func focusCapsule(_ target: AgentFocusTarget) -> some View {
        HStack(spacing: 6) {
            Text("🎯")
                .font(.caption2)
            Text(
                isEnglish
                    ? "Focused: \(target.displayLabel)"
                    : "已聚焦：\(target.displayLabel)"
            )
            .font(.caption2.weight(.medium))
            .lineLimit(1)
            Button {
                controller.clearFocus()
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .font(.caption2)
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(isEnglish ? "Clear focus" : "取消聚焦")
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 4)
        .background(accentColor.opacity(0.12), in: Capsule())
        .foregroundStyle(accentColor)
    }

    /// Item 80: transparent Shaper-memory status row peer to the Shaper overlay.
    /// Shows exactly which habits were injected into the latest request and opens the
    /// built-in management drawer (per-memory enable/disable, delete, injected badges).
    @ViewBuilder
    private var memoryStatusRow: some View {
        if let coordinator = memoryCoordinator {
            MemoryStatusCapsule(
                memories: coordinator.memories,
                candidates: coordinator.memoryCandidates,
                // `controller.injectMemories` is the gate actually sent in AgentRunContext,
                // so the capsule must reflect it even if another surface reset the coordinator flag.
                injectMemoriesForRequest: controller.injectMemories,
                lastInjectedCount: controller.lastInjectedMemories.count,
                injectedMemoryIds: Set(controller.lastInjectedMemories.map(\.memoryId)),
                language: isEnglish ? .en : .zhHans,
                onToggleInjectForRequest: { enabled in
                    coordinator.injectMemoriesForNextRequest = enabled
                    controller.injectMemories = enabled
                },
                onToggleMemoryEnabled: { memoryId, enabled in
                    Task { @MainActor in
                        await coordinator.toggleMemoryEnabled(memoryId: memoryId, enabled: enabled)
                    }
                },
                onDeleteMemory: { memoryId in
                    Task { @MainActor in
                        await coordinator.deleteMemory(memoryId: memoryId)
                    }
                },
                onAcceptCandidate: { candidate in
                    Task { @MainActor in
                        try? await coordinator.acceptMemoryCandidate(candidate, isEnglish: isEnglish)
                    }
                },
                onDismissCandidate: { slug in
                    coordinator.dismissMemoryCandidate(keySlug: slug)
                }
            )
            .task {
                // Lazy load so the management drawer is populated on first open.
                await coordinator.refreshMemories()
            }
            .transition(.opacity.combined(with: .move(edge: .bottom)))
        }
    }

    private var inputShell: some View {
        let isPill = (style == .floatingCapsule)
        let shape = RoundedRectangle(cornerRadius: isPill ? 24 : 12, style: .continuous)

        return HStack(spacing: DesignTokens.Spacing.xs) {
            if !controller.isModelConfigured {
                Button {
                    controller.onOpenModelSettings?()
                } label: {
                    Text(isEnglish ? "Offline" : "离线快捷模式")
                        .font(.caption2.weight(.medium))
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(Color.secondary.opacity(0.12), in: Capsule())
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .help(isEnglish ? "Tap to connect a model" : "点击前往连接模型")
            }

            if controller.pendingImage != nil {
                pendingImageThumbnail
            }

            TextField(placeholderText, text: $controller.inputText)
                .textFieldStyle(.plain)
                .font(style == .compact ? .callout : .body)
                .focused($isInputFocused)
                .onSubmit {
                    handleInputReturnKey()
                }

            if style != .compact {
                imageAttachButton
            }

            voiceButton

            if controller.isRunning {
                Button {
                    controller.stop()
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "stop.fill")
                            .font(.caption2)
                        Text(isEnglish ? "Stop" : "停止")
                            .font(.caption.weight(.semibold))
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(Color.red.opacity(0.14), in: Capsule())
                    .foregroundStyle(.red)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(isEnglish ? "Stop" : "停止")
            } else {
                Button {
                    triggerSubmit()
                } label: {
                    Image(systemName: "arrow.up.circle.fill")
                        .font(style == .compact ? .title3 : .title2)
                        .foregroundStyle(canSend ? accentColor : Color.secondary.opacity(0.35))
                }
                .buttonStyle(.plain)
                .disabled(!canSend)
                .accessibilityLabel(isEnglish ? "Send" : "发送")
            }
        }
        .padding(.horizontal, isPill ? 14 : 12)
        .padding(.vertical, style == .compact ? 7 : (isPill ? 10 : 9))
        .background {
            if isPill {
                shape.fill(.ultraThinMaterial)
                    .shadow(
                        color: Color.black.opacity(colorScheme == .dark ? 0.40 : 0.12),
                        radius: 14,
                        x: 0,
                        y: 6
                    )
            } else {
                shape.fill(DesignTokens.cardBackground)
            }
        }
        .overlay {
            shape.strokeBorder(
                isDropTargeted ? accentColor : (isInputFocused ? accentColor.opacity(0.55) : DesignTokens.subtleBorder),
                lineWidth: isDropTargeted ? 1.8 : 1
            )
        }
    }

    @ViewBuilder
    private var pendingImageThumbnail: some View {
        ZStack(alignment: .topTrailing) {
            if let data = controller.pendingImage?.thumbJpegData, let image = platformImage(from: data) {
                image
                    .resizable()
                    .scaledToFill()
                    .frame(width: 28, height: 28)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
            } else {
                RoundedRectangle(cornerRadius: 6)
                    .fill(accentColor.opacity(0.16))
                    .frame(width: 28, height: 28)
                    .overlay(Image(systemName: "photo").font(.caption2).foregroundStyle(accentColor))
            }

            Button {
                controller.clearPendingImage()
            } label: {
                Image(systemName: "xmark.circle.fill")
                    .font(.system(size: 11))
                    .foregroundStyle(.white, .black.opacity(0.65))
            }
            .buttonStyle(.plain)
            .offset(x: 4, y: -4)
        }
    }

    private var imageAttachButton: some View {
        PhotosPicker(selection: $selectedPhotoItem, matching: .images, photoLibrary: .shared()) {
            Image(systemName: "photo.badge.plus")
                .font(.callout)
                .foregroundStyle(.secondary)
                .frame(width: 26, height: 26)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(isEnglish ? "Attach image" : "附加图片")
        .help(isEnglish ? "Attach a photo (auto-resized locally, metadata stripped)" : "附加图片（本地压缩并去除位置信息）")
    }

    private var voiceButton: some View {
        let voiceState = controller.voiceInput.state
        let isCloudEffective = controller.voiceInput.effectiveMode == .cloudEndpoint
        let isCloudActive = controller.voiceInput.activeSessionMode == .cloudEndpoint
        let elapsedSeconds = controller.voiceInput.recordingElapsedSeconds

        let accessibilityLabelText: String
        let helpText: String
        switch voiceState {
        case .transcribing:
            accessibilityLabelText = isEnglish ? "Cancel transcription" : "取消转写"
            helpText = isEnglish ? "Transcribing… Click to cancel" : "正在转写…点击取消"
        case .requestingPermission:
            accessibilityLabelText = isEnglish ? "Cancel voice input" : "取消语音输入"
            helpText = isEnglish ? "Waiting for permission… Click to cancel" : "等待权限确认…点击取消"
        case .listening:
            if isCloudActive {
                accessibilityLabelText = isEnglish ? "Stop recording and transcribe" : "停止录音并转写"
                helpText = isEnglish ? "Stop recording and transcribe" : "点击停止录音并转写"
            } else {
                accessibilityLabelText = isEnglish ? "Stop dictation" : "结束听写"
                helpText = isEnglish ? "Stop on-device dictation" : "点击结束端侧听写"
            }
        case .idle, .finished, .unavailable:
            if isCloudEffective {
                accessibilityLabelText = isEnglish ? "Voice input" : "语音输入"
                helpText = isEnglish
                    ? "Voice input (transcribed by your configured AI endpoint)"
                    : "语音输入（由你配置的 AI 模型端点转写）"
            } else {
                accessibilityLabelText = isEnglish ? "On-device voice input" : "端侧语音输入"
                helpText = isEnglish
                    ? "On-device voice input (processed on your device)"
                    : "端侧语音输入（仅在设备本地处理）"
            }
        }

        return Button {
            controller.toggleVoiceInput()
        } label: {
            switch voiceState {
            case .transcribing:
                SemanticProgressSpinner(size: 14, tint: accentColor)
                    .frame(width: 26, height: 26)
            case .requestingPermission:
                SemanticProgressSpinner(size: 14, tint: .secondary)
                    .frame(width: 26, height: 26)
            case .listening:
                if isCloudActive {
                    HStack(spacing: 3) {
                        Image(systemName: "stop.circle.fill")
                            .font(.callout)
                        Text(Self.formatVoiceDuration(elapsedSeconds))
                            .font(.caption2.monospacedDigit().weight(.medium))
                            .lineLimit(1)
                    }
                    .foregroundStyle(Color.red)
                    .padding(.horizontal, style == .compact ? 5 : 6)
                    .padding(.vertical, 3)
                    .background(Color.red.opacity(0.12), in: Capsule())
                    .fixedSize()
                } else {
                    Image(systemName: "waveform.circle.fill")
                        .font(.callout)
                        .foregroundStyle(Color.red)
                        .frame(width: 26, height: 26)
                }
            case .idle, .finished, .unavailable:
                Image(systemName: "mic")
                    .font(.callout)
                    .foregroundStyle(Color.secondary)
                    .frame(width: 26, height: 26)
            }
        }
        .buttonStyle(.plain)
        .accessibilityLabel(accessibilityLabelText)
        .help(helpText)
    }

    private static func formatVoiceDuration(_ totalSeconds: Int) -> String {
        let clamped = max(0, totalSeconds)
        let minutes = clamped / 60
        let seconds = clamped % 60
        return String(format: "%d:%02d", minutes, seconds)
    }

    // MARK: - Semantic Process Card

    /// The semantic process/progress card. Internal so deterministic bitmap snapshots can
    /// render the card in isolation; production UI uses it inside `body`.
    @ViewBuilder
    var processCard: some View {
        VStack(alignment: .leading, spacing: 6) {
            processHeader

            if controller.isStepsExpanded && !controller.steps.isEmpty {
                processStepsList
                    .transition(.opacity.combined(with: .move(edge: .top)))
            }
        }
    }

    @ViewBuilder
    private var processHeader: some View {
        if controller.steps.isEmpty {
            // Pre-tool phase: reading page context / steering acknowledgment.
            HStack(spacing: 6) {
                SemanticProgressSpinner(size: 12)
                Text(controller.currentStatusLabel ?? (isEnglish ? "Working…" : "正在处理…"))
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 5)
            .background(DesignTokens.cardBackground.opacity(0.92), in: Capsule())
            .overlay(Capsule().strokeBorder(DesignTokens.subtleBorder, lineWidth: 1))
            .accessibilityElement(children: .combine)
            .accessibilityLabel(controller.currentStatusLabel ?? (isEnglish ? "Working" : "处理中"))
        } else {
            Button {
                HolmReducedMotion.perform(.easeOut(duration: 0.16), reduceMotion: reduceMotion) {
                    controller.isStepsExpanded.toggle()
                }
            } label: {
                HStack(spacing: 7) {
                    processStateIcon(controller.processState)
                    Text(controller.processSummaryText ?? "")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(processHeaderColor)
                        .lineLimit(1)
                        .truncationMode(.tail)
                    if controller.steps.count > 1 {
                        Text("\(controller.steps.count)")
                            .font(.system(size: 9, weight: .bold, design: .rounded))
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1.5)
                            .background(Capsule().fill(Color.secondary.opacity(0.12)))
                    }
                    Spacer(minLength: 0)
                    Image(systemName: controller.isStepsExpanded ? "chevron.up" : "chevron.down")
                        .font(.system(size: 9, weight: .semibold))
                        .foregroundStyle(.tertiary)
                }
                .padding(.horizontal, 11)
                .padding(.vertical, 6)
                .background(DesignTokens.cardBackground.opacity(0.92), in: Capsule())
                .overlay(Capsule().strokeBorder(DesignTokens.subtleBorder, lineWidth: 1))
            }
            .buttonStyle(.plain)
            .accessibilityLabel(controller.processAccessibilityLabel)
            .accessibilityHint(
                controller.isStepsExpanded
                    ? (isEnglish ? "Hide step details" : "收起步骤详情")
                    : (isEnglish ? "Show step details" : "展开步骤详情")
            )
        }
    }

    @ViewBuilder
    private var processStepsList: some View {
        VStack(alignment: .leading, spacing: 3) {
            ForEach(controller.steps) { step in
                processStepRow(step)
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(DesignTokens.subtleBorder, lineWidth: 1))
    }

    @ViewBuilder
    private func processStepRow(_ step: AgentStepItem) -> some View {
        let detailExpanded = expandedStepIDs.contains(step.id)
        let hasDetail = step.paramsDetail != nil || step.errorMessage != nil || !step.toolName.isEmpty
        VStack(alignment: .leading, spacing: 3) {
            HStack(alignment: .top, spacing: 6) {
                processStateIcon(step.phase)
                    .padding(.top, 1)
                if hasDetail {
                    Button {
                        withAnimation(.easeOut(duration: 0.15)) {
                            if detailExpanded { expandedStepIDs.remove(step.id) } else { expandedStepIDs.insert(step.id) }
                        }
                    } label: {
                        HStack(alignment: .top, spacing: 4) {
                            Text(step.label)
                                .font(.caption2)
                                .foregroundStyle(step.phase == .failed ? Color.red : .secondary)
                                .lineLimit(detailExpanded ? nil : 1)
                                .multilineTextAlignment(.leading)
                            Spacer(minLength: 0)
                            Image(systemName: detailExpanded ? "chevron.up" : "chevron.right")
                                .font(.system(size: 8, weight: .semibold))
                                .foregroundStyle(.tertiary)
                                .padding(.top, 3)
                        }
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(step.accessibilityLabel(locale: controller.currentLocaleTag))
                    .accessibilityHint(detailExpanded
                        ? (isEnglish ? "Hide details" : "收起细节")
                        : (isEnglish ? "Show details" : "展开细节"))
                } else {
                    Text(step.label)
                        .font(.caption2)
                        .foregroundStyle(step.phase == .failed ? Color.red : .secondary)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .accessibilityLabel(step.accessibilityLabel(locale: controller.currentLocaleTag))
                }
            }

            // Error text is always visible for failed steps so it can never be lost.
            if step.phase == .failed, let error = step.errorMessage, !error.isEmpty {
                Text(error)
                    .font(.caption2)
                    .foregroundStyle(Color.red.opacity(0.85))
                    .lineLimit(detailExpanded ? nil : 2)
                    .multilineTextAlignment(.leading)
                    .padding(.leading, 22)
                    .accessibilityLabel((isEnglish ? "Error details: " : "错误详情：") + error)
            }

            if detailExpanded {
                VStack(alignment: .leading, spacing: 2) {
                    if let params = step.paramsDetail, !params.isEmpty {
                        Text(params)
                            .font(.system(size: 10))
                            .foregroundStyle(.tertiary)
                            .multilineTextAlignment(.leading)
                    }
                    if let error = step.errorMessage, !error.isEmpty, step.phase != .failed {
                        Text(error)
                            .font(.system(size: 10))
                            .foregroundStyle(Color.red.opacity(0.85))
                            .multilineTextAlignment(.leading)
                    }
                    if !step.toolName.isEmpty {
                        Text(step.toolName)
                            .font(.system(size: 9, design: .monospaced))
                            .foregroundStyle(.quaternary)
                            .textSelection(.enabled)
                    }
                }
                .padding(.leading, 22)
                .padding(.top, 1)
            }
        }
        .padding(.vertical, 2)
    }

    @ViewBuilder
    private func processStateIcon(_ phase: AgentToolStepPhase) -> some View {
        switch phase {
        case .running:
            SemanticProgressSpinner(size: 12)
                .accessibilityHidden(true)
        case .succeeded:
            Image(systemName: "checkmark.circle.fill")
                .font(.caption2)
                .foregroundStyle(.green)
                .accessibilityHidden(true)
        case .failed:
            Image(systemName: "exclamationmark.circle.fill")
                .font(.caption2)
                .foregroundStyle(.red)
                .accessibilityHidden(true)
        case .cancelled:
            Image(systemName: "minus.circle.fill")
                .font(.caption2)
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
        }
    }

    private var processHeaderColor: Color {
        switch controller.processState {
        case .failed: return .red
        case .cancelled: return .secondary
        case .running: return .secondary
        case .succeeded: return .secondary
        }
    }

    private func gentleNoticeRow(_ message: String) -> some View {
        HStack(spacing: DesignTokens.Spacing.xs) {
            Image(systemName: controller.isOfflineNotice ? "wifi.slash" : "info.circle")
                .font(.caption)
                .foregroundStyle(.secondary)
            Text(message)
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(2)
            Spacer(minLength: 4)

            if controller.showContinueButton {
                Button(isEnglish ? "Continue" : "继续") {
                    controller.continueAfterTurnLimit(islandId: islandId)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.mini)
            } else if controller.isOfflineNotice, let openSettings = controller.onOpenModelSettings {
                Button(isEnglish ? "Choose model" : "去选模型") {
                    openSettings()
                }
                .buttonStyle(.bordered)
                .controlSize(.mini)
            }

            Button {
                controller.dismissNotice()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 9, weight: .semibold))
                    .foregroundStyle(.tertiary)
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(DesignTokens.cardBackground.opacity(0.95), in: RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(DesignTokens.subtleBorder, lineWidth: 1))
    }

    private func answerCard(
        _ answer: String,
        miniWidget: MiniWidgetPayload? = nil,
        writeAction: AgentWriteActionCard? = nil
    ) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
                Image(systemName: writeAction != nil ? "checkmark.circle.fill" : "sparkles")
                    .font(.caption)
                    .foregroundStyle(writeAction != nil ? Color.green : accentColor)
                    .padding(.top, 2)

                if !answer.isEmpty {
                    // Bounded internal scroll + optional expand/collapse, with
                    // line-preserving Markdown (**bold**). See AgentAnswerBody
                    // for why this must not be a vertically fixedSize Text.
                    AgentAnswerBody(
                        answer: answer,
                        isEnglish: isEnglish,
                        accent: accentColor,
                        expanded: controller.isAnswerFullTextExpanded,
                        onToggleExpand: { controller.toggleAnswerFullText() }
                    )
                } else if let writeAction {
                    Text(writeAction.summaryLabel)
                        .font(.callout)
                        .foregroundStyle(.primary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                } else {
                    Text(isEnglish ? "Quick view from your records" : "根据记录生成的即时视图")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }

                Button {
                    HolmReducedMotion.perform(.easeOut(duration: 0.16), reduceMotion: reduceMotion) {
                        controller.collapseAnswerCard()
                    }
                } label: {
                    Image(systemName: "xmark")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.secondary)
                        .padding(4)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(isEnglish ? "Collapse answer" : "收起问答")
            }

            if let writeAction {
                writeActionInlineRow(writeAction)
            }

            if let miniWidget {
                MiniWidgetBubbleView(
                    payload: miniWidget,
                    accentColor: accentColor,
                    isPinning: controller.isPinningMiniWidget,
                    onPin: { payload in
                        controller.pinMiniWidget(payload)
                    }
                )

                if islandId == nil && !miniWidget.targetIslandId.isEmpty {
                    Button {
                        controller.pinIslandToTodaySpace(miniWidget.targetIslandId)
                    } label: {
                        HStack(spacing: 4) {
                            if controller.isPinningToTodaySpace {
                                ProgressView().controlSize(.mini)
                            } else {
                                Image(systemName: "square.grid.2x2")
                                    .font(.caption2)
                            }
                            Text(isEnglish ? "Pin island to Today" : "置顶到今日空间")
                                .font(.caption2.weight(.semibold))
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .background(accentColor.opacity(0.10), in: Capsule())
                        .foregroundStyle(accentColor)
                    }
                    .buttonStyle(.plain)
                    .disabled(controller.isPinningToTodaySpace)
                }
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private func writeActionInlineRow(_ card: AgentWriteActionCard) -> some View {
        HStack(spacing: DesignTokens.Spacing.xs) {
            Text(card.summaryLabel)
                .font(.caption)
                .foregroundStyle(.secondary)
                .lineLimit(1)

            Spacer(minLength: 4)

            if controller.onNavigateToRecord != nil {
                Button(isEnglish ? "View" : "查看") {
                    controller.viewWriteAction(card)
                }
                .buttonStyle(.bordered)
                .controlSize(.mini)
            }

            if card.isUndone {
                Text(isEnglish ? "Undone" : "已撤销")
                    .font(.caption2.weight(.medium))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(Color.secondary.opacity(0.12), in: Capsule())
            } else {
                Button(isEnglish ? "Undo" : "撤销") {
                    Task { await controller.undoWriteAction(card) }
                }
                .buttonStyle(.bordered)
                .controlSize(.mini)
                .disabled(controller.isUndoingWriteAction)
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 6)
        .background(DesignTokens.surfaceBackground.opacity(0.75), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
        )
    }

    private func memorySuggestionChip(_ suggestion: AgentMemorySuggestion) -> some View {
        HStack(spacing: DesignTokens.Spacing.xs) {
            Image(systemName: "sparkles")
                .font(.caption2)
                .foregroundStyle(accentColor)
            Text(
                isEnglish
                    ? "Remember this habit? “\(suggestion.localizedContent(isEnglish: true))”"
                    : "记住这个习惯？「\(suggestion.localizedContent(isEnglish: false))」"
            )
            .font(.caption)
            .foregroundStyle(.primary)
            .lineLimit(2)

            Spacer(minLength: 4)

            Button(isEnglish ? "Remember" : "记住") {
                Task { await controller.acceptMemorySuggestion() }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.mini)

            Button(isEnglish ? "Ignore" : "忽略") {
                controller.dismissMemorySuggestion()
            }
            .buttonStyle(.plain)
            .font(.caption2)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(accentColor.opacity(0.08), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.sm))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.sm)
                .strokeBorder(accentColor.opacity(0.24), lineWidth: 1)
        )
    }

    private func batchConfirmationCard(_ proposal: AgentBatchProposal) -> some View {
        let title: String = switch proposal.kind {
        case .batchMutation:
            isEnglish ? "Review \(proposal.itemCount) changes" : "请确认这 \(proposal.itemCount) 项改动"
        case .exportHtml:
            isEnglish ? "Export offline webpage" : "确认导出离线网页"
        case .syncMarkdown:
            isEnglish ? "Sync Markdown folder" : "确认同步笔记目录"
        }

        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(spacing: 6) {
                Image(systemName: "checklist")
                    .foregroundStyle(accentColor)
                Text(title)
                    .font(.subheadline.weight(.semibold))
                Spacer()
            }

            if !proposal.summary.isEmpty {
                Text(proposal.summary)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .fixedSize(horizontal: false, vertical: true)
            }

            HStack(spacing: DesignTokens.Spacing.sm) {
                Button {
                    Task { await controller.confirmPendingBatch() }
                } label: {
                    if controller.isConfirmingBatch {
                        ProgressView().controlSize(.small)
                    } else {
                        Text(isEnglish ? "Confirm" : "确认执行")
                    }
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .disabled(controller.isConfirmingBatch)

                Button(isEnglish ? "Not now" : "暂不") {
                    controller.dismissPendingBatch()
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                .disabled(controller.isConfirmingBatch)
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(accentColor.opacity(0.32), lineWidth: 1)
        )
    }

    private func fieldAdditionChoiceCard(_ proposal: AgentFieldAdditionProposal) -> some View {
        let fieldsLabel = proposal.unknownFields.joined(separator: isEnglish ? ", " : "、")
        return VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            Text(
                isEnglish
                    ? "Found new detail: \(fieldsLabel)"
                    : "这条记录里有还没建好的信息：\(fieldsLabel)"
            )
            .font(.subheadline.weight(.semibold))

            HStack(spacing: DesignTokens.Spacing.sm) {
                Button(isEnglish ? "Save to note" : "先记入备注") {
                    controller.chooseSaveUnknownFieldsToNote()
                }
                .buttonStyle(.bordered)
                .controlSize(.small)

                Button(isEnglish ? "Add field & save" : "顺手新增字段并保存") {
                    controller.chooseAddNewFieldsAndSave()
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)

                Spacer(minLength: 0)

                Button {
                    controller.dismissPendingFieldAddition()
                } label: {
                    Image(systemName: "xmark")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(accentColor.opacity(0.28), lineWidth: 1)
        )
    }

    // MARK: - Helpers

    private func handleInputReturnKey() {
        let voiceState = controller.voiceInput.state
        if voiceState.isTranscribing || voiceState == .requestingPermission {
            return
        }
        if voiceState.isListening && controller.voiceInput.activeSessionMode == .cloudEndpoint {
            controller.toggleVoiceInput()
            return
        }
        triggerSubmit()
    }

    private func triggerSubmit() {
        guard canSend || (controller.isRunning && !controller.isVoiceBlockingSend) else {
            if !controller.isVoiceBlockingSend {
                controller.showEmptyInputGuidance(islandName: islandName)
            }
            return
        }
        controller.submit(islandId: islandId, entryMode: entryMode)
        onSubmitted?()
    }

    private func platformImage(from data: Data) -> Image? {
        #if os(macOS)
        guard let nsImage = NSImage(data: data) else { return nil }
        return Image(nsImage: nsImage)
        #elseif canImport(UIKit)
        guard let uiImage = UIImage(data: data) else { return nil }
        return Image(uiImage: uiImage)
        #else
        return nil
        #endif
    }
}
