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
    public let displayLabel: String

    public init(nodeId: String, recordId: String? = nil, displayLabel: String) {
        self.nodeId = nodeId
        self.recordId = recordId
        self.displayLabel = displayLabel
    }
}

public struct AgentStepItem: Sendable, Equatable, Identifiable {
    public let id: String
    public let label: String
    public let isRunning: Bool
    public let isOk: Bool

    public init(id: String, label: String, isRunning: Bool, isOk: Bool = true) {
        self.id = id
        self.label = label
        self.isRunning = isRunning
        self.isOk = isOk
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
    public let createdAtMs: Int64

    public init(
        id: String = UUID().uuidString,
        role: Role,
        text: String,
        hasAttachment: Bool = false,
        miniWidget: MiniWidgetPayload? = nil,
        createdAtMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) {
        self.id = id
        self.role = role
        self.text = text
        self.hasAttachment = hasAttachment
        self.miniWidget = miniWidget
        self.createdAtMs = createdAtMs
    }
}

// MARK: - Dynamic Placeholder Helper

public enum AgentTalkPlaceholder {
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

// MARK: - Shared Observable Controller (Drives Both Talk Bar & ✨ 塑岛 Drawer)

@Observable
@MainActor
public final class AgentTalkController {
    public let session: HolmAgentSession
    public let engine: any HolmEngineClient

    public var inputText: String = ""
    public private(set) var isRunning: Bool = false
    public private(set) var currentStatusLabel: String?
    public private(set) var steps: [AgentStepItem] = []
    public var isStepsExpanded: Bool = false
    public private(set) var streamingReply: String = ""
    public private(set) var lastAnswerText: String?
    public var isAnswerExpanded: Bool = false
    public private(set) var noticeBanner: String?
    public private(set) var isOfflineNotice: Bool = false
    public private(set) var showContinueButton: Bool = false

    public private(set) var pendingBatchProposal: AgentBatchProposal?
    public private(set) var pendingFieldAddition: AgentFieldAdditionProposal?
    public private(set) var activePreviewProposal: AgentPreviewProposal?
    public private(set) var activeMiniWidget: MiniWidgetPayload?
    public private(set) var lastPinnedPreview: PinMiniWidgetSandboxPreview?
    public private(set) var isPinningMiniWidget: Bool = false
    public private(set) var livePreviewTheme: HolmThemeSpec?
    public private(set) var focusedTarget: AgentFocusTarget?

    public private(set) var pendingImage: ResizedAgentImage?
    public private(set) var pendingAttachmentId: String?
    private var pendingAttachmentSaveTask: Task<String?, Never>?
    public private(set) var transcript: [AgentConversationBubble] = []
    public private(set) var activeIslandId: String?
    public private(set) var isApplyingPreview: Bool = false
    public private(set) var isConfirmingBatch: Bool = false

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
    public var onRequestExportDestination: (@MainActor (AgentBatchProposal) -> Void)?
    public var onRequestSyncFolderDestination: (@MainActor (AgentBatchProposal) -> Void)?
    public var onOfflineQuickSave: (@MainActor (_ text: String, _ islandId: String?) async -> Bool)?

    private var activeStreamTask: Task<Void, Never>?
    private var voiceBaseText: String = ""
    private var runEmittedUndoForAddRecord: Bool = false
    private var runEmittedPreviewOrModal: Bool = false
    private var runLatestMiniWidget: MiniWidgetPayload?

    public init(
        session: HolmAgentSession,
        engine: any HolmEngineClient,
        voiceInput: OnDeviceVoiceInput? = nil
    ) {
        self.session = session
        self.engine = engine
        let isEn = HolmKitL10n.isEnglish()
        self.voiceInput = voiceInput ?? OnDeviceVoiceInput(
            locale: Locale(identifier: isEn ? "en-US" : "zh-CN")
        )
    }

    public var isModelConfigured: Bool {
        isModelReadyProvider?() ?? true
    }

    public var hasPendingAttachment: Bool {
        pendingImage != nil || pendingAttachmentId != nil
    }

    public var hasCollapsedAnswerCapsule: Bool {
        !isAnswerExpanded && (!(lastAnswerText ?? "").isEmpty || activeMiniWidget != nil) && !isRunning
    }

    // MARK: - Island & Session Lifecycle

    public func switchIsland(_ islandId: String?) async {
        guard activeIslandId != islandId else { return }
        activeIslandId = islandId
        focusedTarget = nil
        pendingBatchProposal = nil
        pendingFieldAddition = nil
        if activePreviewProposal?.islandId != islandId {
            activePreviewProposal = nil
            livePreviewTheme = nil
        }
        isAnswerExpanded = false
        lastAnswerText = nil
        activeMiniWidget = nil
        runLatestMiniWidget = nil
        steps = []
        isStepsExpanded = false
        streamingReply = ""
        noticeBanner = nil
        showContinueButton = false
        await restoreHistory(for: islandId)
    }

    public func restoreHistory(for islandId: String?) async {
        let (_, messages) = await session.restoreSession(islandId: islandId)
        var restored: [AgentConversationBubble] = []
        var pendingToolWidget: MiniWidgetPayload?
        for msg in messages {
            let trimmed = msg.contentText.trimmingCharacters(in: .whitespacesAndNewlines)
            switch msg.role {
            case "tool":
                if let w = AgentUiMeta.decode(from: msg.uiMetaJson)?.miniWidget {
                    pendingToolWidget = w
                }
            case "user":
                pendingToolWidget = nil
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
                guard !trimmed.isEmpty else { continue }
                // Skip raw JSON tool protocol echoes so users never see technical payloads.
                if JsonProtocolCodec.looksLikeJsonEnvelope(trimmed) {
                    continue
                }
                let decodedMeta = AgentUiMeta.decode(from: msg.uiMetaJson)
                let attachedWidget = decodedMeta?.miniWidget ?? pendingToolWidget
                pendingToolWidget = nil
                restored.append(
                    AgentConversationBubble(
                        id: msg.messageId,
                        role: .assistant,
                        text: trimmed,
                        miniWidget: attachedWidget,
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
        activeStreamTask?.cancel()
        activeStreamTask = nil
        isRunning = false
        currentStatusLabel = nil
        steps = []
        isStepsExpanded = false
        streamingReply = ""
        lastAnswerText = nil
        isAnswerExpanded = false
        noticeBanner = nil
        isOfflineNotice = false
        showContinueButton = false
        pendingBatchProposal = nil
        pendingFieldAddition = nil
        activePreviewProposal = nil
        activeMiniWidget = nil
        runLatestMiniWidget = nil
        lastPinnedPreview = nil
        livePreviewTheme = nil
        transcript = []
        clearPendingImage()
        let title = HolmKitL10n.isEnglish() ? "New chat" : "新对话"
        _ = await session.startNewSession(islandId: islandId ?? activeIslandId, title: title)
    }

    // MARK: - Focus Management (Point-to-Edit Zero-Noise Integration)

    public func setFocus(nodeId: String, recordId: String? = nil, displayLabel: String) {
        focusedTarget = AgentFocusTarget(
            nodeId: nodeId,
            recordId: recordId,
            displayLabel: displayLabel
        )
    }

    public func clearFocus() {
        focusedTarget = nil
    }

    // MARK: - Answer Card Collapse (Restrained Exit)

    public func collapseAnswerCard() {
        guard isAnswerExpanded else { return }
        isAnswerExpanded = false
    }

    public func reopenLastAnswer() {
        guard !(lastAnswerText ?? "").isEmpty || activeMiniWidget != nil else { return }
        isAnswerExpanded = true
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
        isOfflineNotice = false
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
                        if !Task.isCancelled {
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
        pendingImage = nil
        pendingAttachmentId = nil
        Task { await session.clearPendingAttachment() }
    }

    // MARK: - On-Device Voice Dictation

    public func toggleVoiceInput() {
        if voiceInput.state.isListening {
            voiceInput.stopListening(emitFinished: true)
            return
        }
        voiceBaseText = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
        Task { @MainActor [weak self] in
            guard let self else { return }
            await self.voiceInput.startListening { [weak self] partial in
                guard let self else { return }
                if self.voiceBaseText.isEmpty {
                    self.inputText = partial
                } else {
                    self.inputText = "\(self.voiceBaseText) \(partial)"
                }
            }
            if case let .unavailable(reason) = self.voiceInput.state {
                self.noticeBanner = reason
                self.isOfflineNotice = false
            }
        }
    }

    // MARK: - Submit / Steering / Stop / Continue

    public func submit(
        islandId: String?,
        explicitPrompt: String? = nil,
        openDrawerIfNeeded: Bool = false
    ) {
        if voiceInput.state.isListening {
            voiceInput.stopListening(emitFinished: true)
        }
        let raw = (explicitPrompt ?? inputText).trimmingCharacters(in: .whitespacesAndNewlines)
        let imageToSend = pendingImage
        let attachmentIdToSend = pendingAttachmentId
        guard !raw.isEmpty || imageToSend != nil else { return }

        let promptText = raw.isEmpty
            ? (HolmKitL10n.isEnglish() ? "Please read this image and log or organize it." : "帮我看看这张图并记下来或整理一下。")
            : raw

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

        let targetIslandId = islandId ?? activeIslandId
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
                    openDrawerIfNeeded: openDrawerIfNeeded
                )
            }
            return
        }

        let inFlightSaveTask = (attachmentIdToSend == nil) ? pendingAttachmentSaveTask : nil
        pendingAttachmentSaveTask = nil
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
                    openDrawerIfNeeded: openDrawerIfNeeded
                )
            }
        } else {
            runStream(
                userText: promptText,
                islandId: targetIslandId,
                image: imageToSend,
                attachmentId: attachmentIdToSend,
                openDrawerIfNeeded: openDrawerIfNeeded
            )
        }
    }

    public func stop() {
        activeStreamTask?.cancel()
        activeStreamTask = nil
        isRunning = false
        currentStatusLabel = nil
        showContinueButton = false
        Task {
            await session.stop()
        }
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
                if let legacyApply {
                    try? await legacyApply()
                }
                let committed = try await engine.confirmAgentSandboxPreview(
                    previewId: proposal.previewId,
                    nowMs: nowMs
                )
                targetIslandId = committed.islandId
                activePreviewProposal = nil
                livePreviewTheme = nil
                if let targetIslandId {
                    onRefreshTheme?(targetIslandId)
                }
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

    public func discardActivePreview() {
        let previewId = activePreviewProposal?.previewId
        activePreviewProposal = nil
        if let previewId {
            Task { _ = try? await self.engine.discardAgentSandboxPreview(previewId: previewId) }
        }
        livePreviewTheme = nil
    }

    // MARK: - Internal Stream Execution

    private var currentLocaleTag: String {
        HolmKitL10n.isEnglish() ? "en" : "zh-Hans"
    }

    private func runStream(
        userText: String,
        islandId: String?,
        image: ResizedAgentImage?,
        attachmentId: String?,
        openDrawerIfNeeded: Bool
    ) {
        activeStreamTask?.cancel()
        isRunning = true
        isOfflineNotice = false
        showContinueButton = false
        noticeBanner = nil
        steps = []
        isStepsExpanded = false
        streamingReply = ""
        currentStatusLabel = HolmKitL10n.isEnglish() ? "Thinking…" : "正在理解你的意思…"
        runEmittedUndoForAddRecord = false
        runEmittedPreviewOrModal = openDrawerIfNeeded
        runLatestMiniWidget = nil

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

        case let .toolStart(callId, _, humanStatusLabel):
            currentStatusLabel = humanStatusLabel
            steps.append(AgentStepItem(id: callId, label: humanStatusLabel, isRunning: true, isOk: true))

        case let .toolEnd(callId, _, ok, humanLabel, _):
            if let idx = steps.firstIndex(where: { $0.id == callId }) {
                steps[idx] = AgentStepItem(id: callId, label: humanLabel, isRunning: false, isOk: ok)
            } else {
                steps.append(AgentStepItem(id: callId, label: humanLabel, isRunning: false, isOk: ok))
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
            let cleanFinal = finalText.trimmingCharacters(in: .whitespacesAndNewlines)
            let displayFinal = cleanFinal.isEmpty
                ? streamingReply.trimmingCharacters(in: .whitespacesAndNewlines)
                : cleanFinal
            streamingReply = ""

            switch reason {
            case .completed:
                let widgetForTurn = runLatestMiniWidget
                runLatestMiniWidget = nil
                if !displayFinal.isEmpty || widgetForTurn != nil {
                    transcript.append(
                        AgentConversationBubble(
                            role: .assistant,
                            text: displayFinal,
                            miniWidget: widgetForTurn
                        )
                    )
                }
                // Design v3 UE #4: Pure record capture clears input and stays out of canvas height (only 4s Toast).
                if runEmittedUndoForAddRecord && !runEmittedPreviewOrModal && widgetForTurn == nil {
                    isAnswerExpanded = false
                    lastAnswerText = nil
                    activeMiniWidget = nil
                } else if (!displayFinal.isEmpty || widgetForTurn != nil) && !runEmittedPreviewOrModal {
                    lastAnswerText = displayFinal.isEmpty ? nil : displayFinal
                    if let widgetForTurn {
                        activeMiniWidget = widgetForTurn
                    }
                    isAnswerExpanded = true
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

// MARK: - Unified Talk Bar View (Zero Technical Jargon)

public struct AgentTalkBarView: View {
    @Bindable public var controller: AgentTalkController
    public let islandId: String?
    public let islandName: String?
    public let accentColor: Color
    public let style: AgentTalkBarStyle
    public var onSubmitted: (() -> Void)?

    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var colorScheme
    @FocusState private var isInputFocused: Bool
    @State private var selectedPhotoItem: PhotosPickerItem?
    @State private var isDropTargeted: Bool = false

    public init(
        controller: AgentTalkController,
        islandId: String?,
        islandName: String?,
        accentColor: Color = .accentColor,
        style: AgentTalkBarStyle = .topBar,
        onSubmitted: (() -> Void)? = nil
    ) {
        self.controller = controller
        self.islandId = islandId
        self.islandName = islandName
        self.accentColor = accentColor
        self.style = style
        self.onSubmitted = onSubmitted
    }

    private var isEnglish: Bool {
        HolmKitL10n.isEnglish()
    }

    private var placeholderText: String {
        if controller.isRunning {
            return isEnglish ? "Add a steering note mid-run…" : "运行中，可继续输入补充或纠偏…"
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
        return AgentTalkPlaceholder.sample(islandName: islandName, isEnglish: isEnglish)
    }

    private var canSend: Bool {
        let hasText = !controller.inputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        return hasText || controller.hasPendingAttachment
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

            if controller.isRunning, let status = controller.currentStatusLabel {
                progressCapsule(status: status)
                    .transition(.opacity)
            }

            if let notice = controller.noticeBanner {
                gentleNoticeRow(notice)
                    .transition(.opacity)
            }

            if let batch = controller.pendingBatchProposal {
                batchConfirmationCard(batch)
            }

            if let fieldProp = controller.pendingFieldAddition {
                fieldAdditionChoiceCard(fieldProp)
            }

            if style == .topBar {
                floatingUpperCards
            }
        }
        .frame(maxWidth: style == .topBar ? 720 : .infinity, alignment: .center)
        .holmMotionAnimation(.easeOut(duration: 0.18), value: controller.isRunning)
        .holmMotionAnimation(.easeOut(duration: 0.18), value: controller.isAnswerExpanded)
        .holmMotionAnimation(.easeOut(duration: 0.16), value: controller.focusedTarget?.id)
        .onChange(of: selectedPhotoItem) { _, newItem in
            guard let newItem else { return }
            Task { @MainActor in
                defer { selectedPhotoItem = nil }
                if let data = try? await newItem.loadTransferable(type: Data.self) {
                    controller.attachImageData(data)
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
            answerCard(answer, miniWidget: controller.activeMiniWidget)
                .transition(.opacity.combined(with: .move(edge: style == .floatingCapsule ? .bottom : .top)))
        } else if controller.isAnswerExpanded, let widget = controller.activeMiniWidget {
            answerCard("", miniWidget: widget)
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
                    triggerSubmit()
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
        let listening = controller.voiceInput.state.isListening
        return Button {
            controller.toggleVoiceInput()
        } label: {
            Image(systemName: listening ? "waveform.circle.fill" : "mic")
                .font(.callout)
                .foregroundStyle(listening ? Color.red : Color.secondary)
                .frame(width: 26, height: 26)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(listening ? (isEnglish ? "Stop dictation" : "结束听写") : (isEnglish ? "Voice input" : "端侧语音输入"))
        .help(isEnglish ? "On-device voice input (no audio uploaded)" : "端侧语音输入（不上传录音）")
    }

    private func progressCapsule(status: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            Button {
                HolmReducedMotion.perform(.easeOut(duration: 0.16), reduceMotion: reduceMotion) {
                    controller.isStepsExpanded.toggle()
                }
            } label: {
                HStack(spacing: 6) {
                    ProgressView()
                        .controlSize(.mini)
                    Text(status)
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                    if !controller.steps.isEmpty {
                        Image(systemName: controller.isStepsExpanded ? "chevron.up" : "chevron.down")
                            .font(.system(size: 9, weight: .semibold))
                            .foregroundStyle(.tertiary)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 5)
                .background(DesignTokens.cardBackground.opacity(0.92), in: Capsule())
                .overlay(Capsule().strokeBorder(DesignTokens.subtleBorder, lineWidth: 1))
            }
            .buttonStyle(.plain)

            if controller.isStepsExpanded && !controller.steps.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(controller.steps) { step in
                        HStack(spacing: 6) {
                            if step.isRunning {
                                ProgressView()
                                    .controlSize(.mini)
                            } else {
                                Image(systemName: step.isOk ? "checkmark.circle.fill" : "exclamationmark.circle")
                                    .font(.caption2)
                                    .foregroundStyle(step.isOk ? .green : .orange)
                            }
                            Text(step.label)
                                .font(.caption2)
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                    }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: 10))
                .overlay(RoundedRectangle(cornerRadius: 10).strokeBorder(DesignTokens.subtleBorder, lineWidth: 1))
            }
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

    private func answerCard(_ answer: String, miniWidget: MiniWidgetPayload? = nil) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            HStack(alignment: .top, spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "sparkles")
                    .font(.caption)
                    .foregroundStyle(accentColor)
                    .padding(.top, 2)

                if !answer.isEmpty {
                    Text(answer)
                        .font(.callout)
                        .foregroundStyle(.primary)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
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

            if let miniWidget {
                MiniWidgetBubbleView(
                    payload: miniWidget,
                    accentColor: accentColor,
                    isPinning: controller.isPinningMiniWidget,
                    onPin: { payload in
                        controller.pinMiniWidget(payload)
                    }
                )
            }
        }
        .padding(DesignTokens.Spacing.md)
        .background(DesignTokens.cardBackground, in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(DesignTokens.subtleBorder, lineWidth: 1)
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

    private func triggerSubmit() {
        guard canSend || controller.isRunning else { return }
        controller.submit(islandId: islandId)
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
