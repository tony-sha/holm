import HolmKit
import SwiftUI
import UniformTypeIdentifiers
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Pure deterministic plain-text card formatter for shareable islands (`weekend_handoff`, `object_afterlife`, `user_manual`).
/// Strips any internal identifiers or 64-hex hashes; zero clipboard reads.
public enum IslandPlainTextCardFormatter {
    public static func format(
        islandId: String,
        islandName: String,
        arena: ResolvedArena,
        isEnglish: Bool
    ) -> String {
        let localized = SeedLocalizationOverlay.localizedArena(
            arena,
            islandId: islandId,
            language: isEnglish ? .en : .zhHans
        )
        var lines: [String] = []
        lines.append(islandName)
        lines.append(String(repeating: "—", count: min(24, max(8, islandName.count * 2))))

        for node in localized.nodes {
            switch node.kind {
            case let .page(p):
                if let sub = p.subtitle?.trimmingCharacters(in: .whitespacesAndNewlines), !sub.isEmpty {
                    lines.append(sub)
                    lines.append("")
                }
            case let .section(s):
                if let title = s.title?.trimmingCharacters(in: .whitespacesAndNewlines), !title.isEmpty {
                    lines.append("")
                    lines.append("【\(title)】")
                }
            case let .kanbanBoard(kb):
                let grouped = SpaceShowcaseMath.groupKanbanItems(columns: kb.columns, items: kb.items)
                for entry in grouped where !entry.items.isEmpty {
                    lines.append("")
                    lines.append("[\(entry.column.label)]")
                    for item in entry.items {
                        let details = [item.subtitle, item.trailing]
                            .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
                            .filter { !$0.isEmpty && !isHex64($0) }
                        if details.isEmpty {
                            lines.append("• \(item.title)")
                        } else {
                            lines.append("• \(item.title)（\(details.joined(separator: " · "))）")
                        }
                    }
                }
            case let .coverShelf(cs):
                for item in cs.items {
                    let details = [item.badge, item.subtitle]
                        .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
                        .filter { !$0.isEmpty && !isHex64($0) }
                    if details.isEmpty {
                        lines.append("• \(item.title)")
                    } else {
                        lines.append("• \(item.title) — \(details.joined(separator: " · "))")
                    }
                }
            case let .recordRow(row):
                let isTaboo = row.badgeTone == .critical
                    || row.badge == "禁忌"
                    || row.badge?.lowercased() == "avoid"
                    || row.badge?.lowercased() == "taboo"
                let prefix = isTaboo ? "⚠ " : "• "
                let extras = [row.badge, row.subtitle, row.trailing]
                    .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
                    .filter { !$0.isEmpty && !isHex64($0) }
                if extras.isEmpty {
                    lines.append("\(prefix)\(row.title)")
                } else {
                    lines.append("\(prefix)\(row.title)：\(extras.joined(separator: " · "))")
                }
            case let .timeline(tl):
                for entry in tl.entries {
                    let extras = [entry.dateLabel, entry.badge, entry.subtitle]
                        .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
                        .filter { !$0.isEmpty && !isHex64($0) }
                    lines.append("• \(entry.title)" + (extras.isEmpty ? "" : "（\(extras.joined(separator: " · "))）"))
                }
            default:
                continue
            }
        }

        // Collapse excessive consecutive blank lines cleanly.
        var cleaned: [String] = []
        for line in lines {
            if line.isEmpty && cleaned.last?.isEmpty == true { continue }
            cleaned.append(line)
        }
        return cleaned.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private static func isHex64(_ value: String) -> Bool {
        guard value.count == 64 else { return false }
        return value.utf8.allSatisfy { ($0 >= 48 && $0 <= 57) || ($0 >= 97 && $0 <= 102) }
    }
}

/// Renders the currently selected island's live Arena (or Shadow-DB Ghost Preview Arena when active),
/// along with Push/Sheet navigation for sub-views and Escape-Hatch JSON Export / Time Machine sheets.
public struct IslandDetailContainer: View {
    @Bindable public var appModel: HolmAppModel
    @State private var isHoldComparingOriginal: Bool = false
    @State private var isCompareLocked: Bool = false
    @State private var agentPreviewArena: ResolvedArena?
    @State private var agentPreviewId: String?
    /// Item 129 / R4-F05: last sandbox preview render failure (never swallowed silently) and the
    /// `previewId` it belongs to.
    @State private var agentPreviewRenderError: String?
    @State private var agentPreviewRenderErrorId: String?

    /// iOS modal exclusion: a form `.sheet` and the Shaper `.sheet` must never be on screen together.
    /// The request is parked here until the form sheet's `onDismiss` fires, then the Shaper opens.
    @State private var pendingShaperLaunch: PendingShaperLaunch?
    @State private var quickCaptureTarget: (entity: String, hints: [QuickCaptureFieldHint])?

    private struct PendingShaperLaunch: Equatable {
        let irNodeId: String
        let suggestedPrompt: String
        let displayLabel: String?
    }

    public init(appModel: HolmAppModel) {
        self.appModel = appModel
    }

    private var isGhostPreviewActive: Bool {
        if case .preview = appModel.shaper.phase { return true }
        return false
    }

    private var isNewIslandPreviewInteractive: Bool {
        appModel.isShaperPreviewVisible
            && appModel.shaper.targetIslandId == nil
            && !isHoldComparingOriginal
            && !isCompareLocked
    }

    private var shouldBlockPreviewPointToEdit: Bool {
        isGhostPreviewActive && !isNewIslandPreviewInteractive
    }

    /// Container that currently receives Point-to-Edit gestures: preview home > sheet > pushed page > main page.
    private var topmostViewId: String {
        if isNewIslandPreviewInteractive {
            return "home"
        }
        return appModel.store.presentedSheet?.viewId
            ?? appModel.store.navigationPath.last?.viewId
            ?? appModel.store.currentViewId
    }

    private var openViewIds: Set<String> {
        var ids: Set<String> = [appModel.store.currentViewId]
        for destination in appModel.store.navigationPath {
            ids.insert(destination.viewId)
        }
        if let sheet = appModel.store.presentedSheet {
            ids.insert(sheet.viewId)
        }
        return ids
    }

    private struct EditFormAssistInfo {
        let nodeId: String
        let recordId: String
        let entity: String
        let displayLabel: String
    }

    private var activeAgentPreview: AgentPreviewProposal? {
        // Item102: the gate now lives on HolmAppModel so App-level deterministic
        // tests can exercise the exact same decision the canvas uses.
        appModel.gatedCanvasAgentPreview(appModel.agentController.activePreviewProposal)
    }

    private var activeGhostPreviewArena: ResolvedArena? {
        guard let proposal = activeAgentPreview,
              agentPreviewId == proposal.previewId else {
            return nil
        }
        return agentPreviewArena
    }

    /// Render status of the active sandbox preview as seen by the canvas. Shared with the right-hand
    /// ✨ 塑岛 drawer through `AgentTalkController` so both "Apply" buttons agree.
    private var agentPreviewRenderState: AgentSandboxPreviewRenderState {
        guard let proposal = activeAgentPreview else { return .rendering }
        let error = agentPreviewRenderErrorId == proposal.previewId ? agentPreviewRenderError : nil
        return AgentSandboxPreviewRenderState.resolve(
            hasRenderedArena: activeGhostPreviewArena != nil,
            renderError: error
        )
    }

    /// Item102: deterministic projection of the `detailContent` branch order,
    /// used by App-level tests that cannot host the SwiftUI tree headlessly.
    enum MainCanvasBranch: Equatable {
        case nativeShaperPreview
        case agentCreateIslandPreview
        case blankNewIslandDraft
        case islandArena
        case loading
        case emptyIslands
        case noSelection
    }

    var mainCanvasBranch: MainCanvasBranch {
        if appModel.isShaperPreviewVisible,
           case .preview = appModel.shaper.phase {
            return .nativeShaperPreview
        }
        if appModel.activeCreateIslandCanvasPreview != nil {
            return .agentCreateIslandPreview
        }
        if appModel.activeBlankNewIslandDraftId != nil {
            return .blankNewIslandDraft
        }
        if appModel.store.arena != nil {
            return .islandArena
        }
        if appModel.store.isLoading {
            return .loading
        }
        if appModel.store.islands.isEmpty {
            return .emptyIslands
        }
        return .noSelection
    }

    private var arenaAiModifyHandler: (@MainActor (String, String?) -> Void)? {
        guard activeGhostPreviewArena == nil, appModel.showsBuiltInAIChrome else { return nil }
        return { irNodeId, suggestedPrompt in
            requestAiModify(irNodeId: irNodeId, suggestedPrompt: suggestedPrompt)
        }
    }

    private var arenaFocusRecordHandler: (@MainActor (String, String, String?) -> Void)? {
        guard activeGhostPreviewArena == nil else { return nil }
        return { irNodeId, recordId, displayLabel in
            focusRecord(irNodeId: irNodeId, recordId: recordId, displayLabel: displayLabel)
        }
    }

    private var arenaOpenBatchImportHandler: (@MainActor () -> Void)? {
        guard activeGhostPreviewArena == nil else { return nil }
        return {
            Task { await appModel.openBatchImport() }
        }
    }

    @MainActor
    @discardableResult
    func loadAgentPreviewIfNeeded() async -> ResolvedArena? {
        guard let proposal = activeAgentPreview else {
            agentPreviewArena = nil
            agentPreviewId = nil
            agentPreviewRenderError = nil
            agentPreviewRenderErrorId = nil
            return nil
        }
        if agentPreviewId == proposal.previewId, let existing = agentPreviewArena { return existing }
        agentPreviewArena = nil
        agentPreviewId = nil
        agentPreviewRenderError = nil
        agentPreviewRenderErrorId = nil
        appModel.agentController.setSandboxPreviewRenderState(.rendering, for: proposal.previewId)
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tzOffsetSecs = Int32(TimeZone.current.secondsFromGMT())
        do {
            let rendered = try await appModel.engineService.renderAgentSandboxPreview(
                previewId: proposal.previewId,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs
            )
            guard activeAgentPreview?.previewId == proposal.previewId else { return nil }
            agentPreviewArena = rendered
            agentPreviewId = proposal.previewId
            appModel.agentController.setSandboxPreviewRenderState(.ready, for: proposal.previewId)
            return rendered
        } catch {
            guard activeAgentPreview?.previewId == proposal.previewId else { return nil }
            // Item 129 / R4-F05: surface the failure instead of spinning forever, and keep every
            // "Apply" entry point disabled for this preview.
            let message = AgentSandboxPreviewRenderState.failureMessage(from: error)
            agentPreviewArena = nil
            agentPreviewId = nil
            agentPreviewRenderError = message
            agentPreviewRenderErrorId = proposal.previewId
            appModel.agentController.setSandboxPreviewRenderState(
                .failed(message: message),
                for: proposal.previewId
            )
            return nil
        }
    }

    @ViewBuilder
    private func agentPreviewErrorCard(message: String) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.Spacing.sm) {
            Label(
                HolmAppL10n.pick(
                    "agent.preview.render_failed",
                    en: "Preview failed to render",
                    zhHans: "预览渲染失败"
                ),
                systemImage: "exclamationmark.triangle.fill"
            )
            .font(.subheadline.weight(.semibold))
            .foregroundStyle(.red)
            Text(message)
                .font(.caption)
                .foregroundStyle(.red)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
            Text(
                HolmAppL10n.pick(
                    "agent.preview.render_failed_hint",
                    en: "This draft cannot be applied. Retry rendering, or discard it and ask the assistant to fix the draft.",
                    zhHans: "这份草稿无法应用。可以重试渲染，或放弃后让助手修正草稿。"
                )
            )
            .font(.caption2)
            .foregroundStyle(.secondary)
            .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: DesignTokens.Spacing.sm) {
                Button(HolmAppL10n.pick("agent.preview.retry", en: "Retry", zhHans: "重试")) {
                    Task {
                        agentPreviewRenderError = nil
                        agentPreviewRenderErrorId = nil
                        await loadAgentPreviewIfNeeded()
                    }
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
                Button(HolmAppL10n.pick("agent.preview.discard", en: "Discard", zhHans: "放弃")) {
                    appModel.agentController.discardActivePreview()
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(DesignTokens.Spacing.md)
        .background(Color.red.opacity(0.08), in: RoundedRectangle(cornerRadius: DesignTokens.Radius.md))
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.md)
                .strokeBorder(Color.red.opacity(0.35), lineWidth: 1)
        )
        .padding(DesignTokens.Spacing.md)
    }

    private func entityHint(for irNodeId: String) -> String? {
        var arenas: [ResolvedArena] = []
        if let arena = appModel.store.arena { arenas.append(arena) }
        if let sheetArena = appModel.store.sheetArena { arenas.append(sheetArena) }
        for destination in appModel.store.navigationPath {
            if let pushed = appModel.store.arena(for: destination) {
                arenas.append(pushed)
            }
        }
        for arena in arenas {
            for node in arena.nodes {
                if node.irNodeId == irNodeId, case let .form(form) = node.kind {
                    return form.entity
                }
            }
        }
        return nil
    }

    /// Context-menu entry from a record row: focus the exact record and enter `record_focus` mode.
    private func focusRecord(irNodeId: String, recordId: String, displayLabel: String?) {
        let trimmedId = recordId.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmedId.isEmpty else { return }
        let trimmedLabel = displayLabel?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        let label = trimmedLabel.isEmpty
            ? HolmAppL10n.string("agent.record.fallback_label", defaultValue: "Record")
            : trimmedLabel
        appModel.agentController.setFocus(
            nodeId: irNodeId,
            recordId: trimmedId,
            entity: entityHint(for: irNodeId),
            displayLabel: label,
            mode: .recordFocus
        )
    }

    private func editFormAssistInfo(
        in arena: ResolvedArena,
        fallbackParams: [String: HolmValue]
    ) -> EditFormAssistInfo? {
        for node in arena.nodes {
            guard case let .form(form) = node.kind, form.mode == .edit else { continue }
            let resolvedId = (form.recordId ?? fallbackParams["record_id"]?.stringValue ?? "")
                .trimmingCharacters(in: .whitespacesAndNewlines)
            guard !resolvedId.isEmpty else { continue }
            let title = ["title", "name", "note", "summary"]
                .lazy
                .compactMap { form.initialValues[$0]?.stringValue }
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .first { !$0.isEmpty }
            let label = title ?? HolmAppL10n.string("agent.record.fallback_label", defaultValue: "Record")
            return EditFormAssistInfo(
                nodeId: node.irNodeId,
                recordId: resolvedId,
                entity: form.entity,
                displayLabel: label
            )
        }
        return nil
    }

    private func requestRecordAiAssist(_ info: EditFormAssistInfo) {
        appModel.agentController.setFocus(
            nodeId: info.nodeId,
            recordId: info.recordId,
            entity: info.entity,
            displayLabel: info.displayLabel,
            mode: .recordFocus
        )
        if appModel.store.presentedSheet != nil {
            pendingShaperLaunch = PendingShaperLaunch(
                irNodeId: info.nodeId,
                suggestedPrompt: "",
                displayLabel: info.displayLabel
            )
            appModel.store.dismissSheet()
            return
        }
        Task {
            await appModel.openShaperForCurrentIsland(
                targetIrNodeId: info.nodeId,
                suggestedPrompt: "",
                targetDisplayLabel: info.displayLabel
            )
        }
    }

    @ViewBuilder
    private func editFormAssistBar(info: EditFormAssistInfo) -> some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            Spacer(minLength: 0)
            Button {
                requestRecordAiAssist(info)
            } label: {
                Label(
                    HolmAppL10n.string("agent.record_assist", defaultValue: "AI assist"),
                    systemImage: "sparkles"
                )
                .font(.caption.weight(.semibold))
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityHint(
                HolmAppL10n.string(
                    "agent.record_assist_hint",
                    defaultValue: "Ask AI about this record"
                )
            )
        }
        .padding(.horizontal, DesignTokens.Spacing.md)
        .padding(.vertical, 6)
        .background(DesignTokens.cardBackground)
    }

    @ViewBuilder
    private func agentPreviewHeaderBar(proposal: AgentPreviewProposal, renderState: AgentSandboxPreviewRenderState) -> some View {
        let isRendering = renderState.isRendering
        let isFailed = renderState.failureMessage != nil
        HStack(spacing: DesignTokens.Spacing.sm) {
            if isRendering {
                ProgressView()
                    .controlSize(.small)
            } else if isFailed {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
            } else {
                Image(systemName: "sparkles")
                    .foregroundStyle(Color.accentColor)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(
                    isRendering
                        ? HolmAppL10n.pick(
                            "agent.preview.rendering",
                            en: "Rendering preview…",
                            zhHans: "正在渲染预览…"
                        )
                        : isFailed
                        ? HolmAppL10n.pick(
                            "agent.preview.render_failed",
                            en: "Preview failed to render",
                            zhHans: "预览渲染失败"
                        )
                        : proposal.summary
                )
                .font(.caption.weight(.semibold))
                .lineLimit(1)
                if proposal.preservedRecordCount > 0 {
                    Text(
                        HolmAppL10n.pickFormat(
                            "agent.preview.record_count",
                            en: "Keeps %lld existing records",
                            zhHans: "保留 %lld 条现有记录",
                            Int64(proposal.preservedRecordCount)
                        )
                    )
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                }
            }
            Spacer(minLength: DesignTokens.Spacing.sm)
            Button(HolmAppL10n.pick(
                "agent.preview.discard",
                en: "Discard",
                zhHans: "放弃"
            )) {
                appModel.agentController.discardActivePreview()
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            Button(HolmAppL10n.pick(
                "agent.preview.apply",
                en: "Apply",
                zhHans: "应用"
            )) {
                Task { await appModel.agentController.applyActivePreview() }
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.small)
            .disabled(!renderState.canApply || appModel.agentController.isApplyingPreview)
        }
        .padding(.horizontal, DesignTokens.Spacing.md)
        .padding(.vertical, DesignTokens.Spacing.xs)
        .background(DesignTokens.cardBackground)
        .overlay(alignment: .bottom) { Divider() }
    }

    /// Shared "AI 修改" entry used by section buttons, context menus, error placeholders and the
    /// Point-to-Edit breadcrumb. The selection was already persisted by `commitForShaper`.
    private func requestAiModify(irNodeId: String, suggestedPrompt: String?) {
        let displayLabel = appModel.pointToEdit.currentSelection?.displayLabel
            ?? (appModel.appLanguage.isEnglish() ? "Selected block" : "已选区块")
        appModel.agentController.setFocus(nodeId: irNodeId, displayLabel: displayLabel)
        if isNewIslandPreviewInteractive {
            appModel.pointToEdit.exitSelectionMode(clearSelection: true)
            appModel.shaper.setPreviewTarget(irNodeId: irNodeId, displayLabel: displayLabel)
            appModel.isShaperPresented = true
            return
        }
        if appModel.store.presentedSheet != nil {
            pendingShaperLaunch = PendingShaperLaunch(
                irNodeId: irNodeId,
                suggestedPrompt: suggestedPrompt ?? "",
                displayLabel: displayLabel
            )
            appModel.store.dismissSheet()
            return
        }
        Task {
            await appModel.openShaperForCurrentIsland(
                targetIrNodeId: irNodeId,
                suggestedPrompt: suggestedPrompt ?? "",
                targetDisplayLabel: displayLabel
            )
        }
    }

    private func launchPendingShaperIfNeeded() {
        guard let pending = pendingShaperLaunch else { return }
        pendingShaperLaunch = nil
        Task {
            await appModel.openShaperForCurrentIsland(
                targetIrNodeId: pending.irNodeId,
                suggestedPrompt: pending.suggestedPrompt,
                targetDisplayLabel: pending.displayLabel
            )
        }
    }

    private var accentColor: Color {
        if let accent = appModel.store.currentIslandSummary?.accent {
            return DesignTokens.accentColor(named: accent)
        }
        return .accentColor
    }

    private var effectiveDisplayTheme: HolmThemeSpec {
        let previewTheme: HolmThemeSpec?
        let isComparingOriginal: Bool
        if appModel.isShaperPreviewVisible,
           case let .preview(_, _, _, previewArena) = appModel.shaper.phase {
            previewTheme = previewArena.theme
            let canCompareOriginal = (appModel.shaper.targetIslandId != nil && appModel.store.arena != nil)
            isComparingOriginal = canCompareOriginal && (isHoldComparingOriginal || isCompareLocked)
        } else if let liveTheme = appModel.agentController.livePreviewTheme {
            previewTheme = liveTheme
            isComparingOriginal = false
        } else {
            previewTheme = nil
            isComparingOriginal = false
        }
        return HolmThemePreviewPolicy.resolveDisplayTheme(
            activeTheme: appModel.activeThemeSpec,
            previewTheme: previewTheme,
            isPreviewVisible: appModel.isShaperPreviewVisible || appModel.agentController.livePreviewTheme != nil,
            isComparingOriginal: isComparingOriginal
        )
    }

    private var isOverlayShortcutSuppressed: Bool {
        SyncShortcutSuppressionPolicy.shouldSuppressOverlayShortcuts(
            isShaperPreviewReady: appModel.shaper.isPreviewReady,
            isFormSheetPresented: appModel.store.presentedSheet != nil,
            isConfirmationPresented: appModel.store.pendingConfirmation != nil,
            isCommandPalettePresented: appModel.isCommandPalettePresented,
            isModelSettingsPresented: appModel.isSettingsPresented,
            isTimeMachinePresented: appModel.isTimeMachinePresented,
            isJsonExportPresented: appModel.isShareExportPresented,
            isShaperPresented: appModel.isShaperPresented,
            isSyncOverlayPresented: appModel.isPointToEditModalBlocked
        )
    }

    private var isBaseShortcutSuppressed: Bool {
        SyncShortcutSuppressionPolicy.shouldSuppressBaseShortcuts(
            isOverlaySuppressed: isOverlayShortcutSuppressed,
            hasPushedDestination: !appModel.store.navigationPath.isEmpty
        )
    }

    private var isFormSheetShortcutSuppressed: Bool {
        SyncShortcutSuppressionPolicy.shouldSuppressFormSheetShortcuts(
            isConfirmationPresented: appModel.store.pendingConfirmation != nil,
            isCommandPalettePresented: appModel.isCommandPalettePresented,
            isModelSettingsPresented: appModel.isSettingsPresented,
            isTimeMachinePresented: appModel.isTimeMachinePresented,
            isJsonExportPresented: appModel.isShareExportPresented,
            isSyncOverlayPresented: appModel.isPointToEditModalBlocked
        )
    }

    private var navigationPathBinding: Binding<[RouteDestination]> {
        Binding(
            get: { appModel.store.navigationPath },
            set: { appModel.store.navigationPath = $0 }
        )
    }

    private var pushedDestinationBinding: Binding<RouteDestination?> {
        Binding(
            get: { appModel.store.navigationPath.last },
            set: { newValue in
                if newValue == nil, !appModel.store.navigationPath.isEmpty {
                    appModel.store.navigationPath.removeLast()
                }
            }
        )
    }

    public var body: some View {
        #if os(macOS)
        NavigationStack(path: navigationPathBinding) {
            detailContent
                .navigationDestination(for: RouteDestination.self) { destination in
                    pushedDestinationView(destination)
                }
        }
        #else
        detailContent
            .navigationDestination(item: pushedDestinationBinding) { destination in
                pushedDestinationView(destination)
            }
        #endif
    }

    private var detailContent: some View {
        VStack(spacing: 0) {
            if let syncCoordinator = appModel.syncCoordinator {
                SyncAlertBannerView(
                    coordinator: syncCoordinator,
                    islandId: appModel.store.currentIslandId,
                    onOpenTimeMachine: { appModel.isTimeMachinePresented = true },
                    onOpenSyncSettings: { appModel.openSyncSettings() }
                )
            }

            storeErrorBanner

            if appModel.isShaperPreviewVisible,
               case let .preview(_, summary, changeItems, previewArena) = appModel.shaper.phase {
                let canCompareOriginal = (appModel.shaper.targetIslandId != nil && appModel.store.arena != nil)
                let isComparingOriginal = canCompareOriginal && (isHoldComparingOriginal || isCompareLocked)
                let displayedArena = isComparingOriginal ? (appModel.store.arena ?? previewArena) : previewArena

                let hasChart = previewArena.nodes.contains { node in
                    if case .chart = node.kind { return true }
                    return false
                }

                VStack(spacing: 0) {
                    previewComparisonHeaderBar(
                        isComparingOriginal: isComparingOriginal,
                        schemaRev: appModel.store.currentIslandSummary?.schemaRev
                    )

                    Divider()

                    let previewAiModifyHandler: (@MainActor (String, String?) -> Void)? = {
                        if isNewIslandPreviewInteractive {
                            return { irNodeId, suggestedPrompt in
                                requestAiModify(irNodeId: irNodeId, suggestedPrompt: suggestedPrompt)
                            }
                        }
                        return nil
                    }()
                    ArenaRootView(
                        arena: displayedArena,
                        store: appModel.store,
                        viewId: "home",
                        accentColor: accentColor,
                        isPreviewMode: true,
                        allowPointToEditInPreview: isNewIslandPreviewInteractive,
                        isShortcutSuppressed: !isNewIslandPreviewInteractive,
                        onRequestAiModify: previewAiModifyHandler,
                        pointToEdit: isNewIslandPreviewInteractive ? appModel.pointToEdit : nil
                    )
                    .clipped()
                }

                VStack(spacing: 0) {
                    Divider().overlay(DesignTokens.Brand.hairlineBorder)
                    GhostPreviewBanner(
                        summary: summary,
                        changeItems: changeItems,
                        canCompareOriginal: canCompareOriginal,
                        isCompareLocked: isCompareLocked,
                        refinementRound: appModel.shaper.refinementRound,
                        hasChart: hasChart,
                        degradationNote: appModel.shaper.degradationNote,
                        onQuickRefine: { instruction in
                            appModel.shaper.refineShaping(
                                instruction: instruction,
                                targetIrNodeId: appModel.shaper.targetIrNodeId
                            )
                        },
                        onHoldComparingChanged: { holding in
                            isHoldComparingOriginal = holding
                        },
                        onToggleCompareLock: {
                            isCompareLocked.toggle()
                        },
                        onApply: {
                            Task {
                                do {
                                    try await appModel.applyShaperPreview()
                                } catch {
                                    appModel.store.activeToast = ToastMessage(
                                        message: error.localizedDescription,
                                        tone: .critical
                                    )
                                }
                            }
                        },
                        onDiscard: {
                            Task {
                                isHoldComparingOriginal = false
                                isCompareLocked = false
                                appModel.pointToEdit.exitSelectionMode(clearSelection: true)
                                appModel.pointToEdit.releaseCommitted()
                                await appModel.shaper.discardOrCancel()
                            }
                        }
                    )
                }
                .background(DesignTokens.Brand.porcelainCanvas)
            } else if let createPreview = appModel.activeCreateIslandCanvasPreview {
                // Item102: an agent `create_island` sandbox preview owns the main
                // canvas under the bound new-island draft scope. This branch must
                // precede the blank-draft page and the previous island's Arena so
                // the ready preview is never hidden behind either. The rendered
                // arena is the engine's sandbox preview, never `store.arena`.
                let ghostArena = activeGhostPreviewArena
                VStack(spacing: 0) {
                    agentPreviewHeaderBar(proposal: createPreview, renderState: agentPreviewRenderState)
                    Divider()
                    if let ghostArena {
                        ArenaRootView(
                            arena: ghostArena,
                            store: appModel.store,
                            viewId: "home",
                            accentColor: accentColor,
                            isPreviewMode: true,
                            isShortcutSuppressed: true
                        )
                    } else if let failure = agentPreviewRenderState.failureMessage {
                        // Item 129 / R4-F05: stop the endless spinner; show the real error.
                        ScrollView {
                            agentPreviewErrorCard(message: failure)
                        }
                        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                    } else {
                        ProgressView()
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
            } else if appModel.activeBlankNewIslandDraftId != nil {
                // The store stays bound to the previous island while a creation draft is
                // focused (zero-loss switch invariant), so render an explicit blank draft
                // page here instead of falling through to the previous island's Arena.
                NewIslandDraftCanvasView(appModel: appModel)
            } else if let arena = appModel.store.arena {
                let ghostArena = activeGhostPreviewArena
                let displayedArena = ghostArena ?? arena
                let isShowingAgentGhost = ghostArena != nil
                let activePreviewProposal = activeAgentPreview
                let currentIslandName = appModel.store.currentIslandSummary.map {
                    SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name
                }
                if let activePreviewProposal {
                    agentPreviewHeaderBar(
                        proposal: activePreviewProposal,
                        renderState: agentPreviewRenderState
                    )
                    if !isShowingAgentGhost, let failure = agentPreviewRenderState.failureMessage {
                        agentPreviewErrorCard(message: failure)
                    }
                }
                #if os(macOS)
                if appModel.showsMcpQuickstartCard {
                    McpQuickstartWelcomeCard(
                        isEnglish: appModel.appLanguage.isEnglish(),
                        lastDemoStatus: appModel.lastLocalDemoStatus,
                        lastDemoResponseJson: appModel.lastLocalDemoResponseJson,
                        onTryLivePanel: {
                            appModel.launchLocalDemoPanel()
                        },
                        onDismiss: {
                            appModel.mcpQuickstartDismissed = true
                        }
                    )
                    .padding(.horizontal, DesignTokens.Spacing.md)
                    .padding(.top, DesignTokens.Spacing.sm)
                    .padding(.bottom, DesignTokens.Spacing.xs)
                }
                // Item103: the right Shaper inspector hosts its own TalkBar on the
                // same controller; hide the canvas bar while it is presented so
                // only one input set is visible.
                if CanvasTalkBarVisibilityPolicy.shouldShowIslandCanvasBar(
                    isShaperPreviewVisible: appModel.isShaperPreviewVisible,
                    isShaperPresented: appModel.isShaperPresented,
                    isBuiltInAIEnabled: appModel.showsBuiltInAIChrome
                ) {
                    HStack {
                        Spacer(minLength: 0)
                        AgentTalkBarView(
                            controller: appModel.agentController,
                            islandId: appModel.store.currentIslandId,
                            islandName: currentIslandName,
                            accentColor: accentColor,
                            style: .topBar,
                            memoryCoordinator: appModel.store.currentIslandId.map {
                                appModel.coordinator(for: .island($0))
                            }
                        )
                        Spacer(minLength: 0)
                    }
                    .padding(.horizontal, DesignTokens.Spacing.md)
                    .padding(.vertical, DesignTokens.Spacing.sm)
                }
                #endif
                if let islandId = appModel.store.currentIslandId,
                   appModel.layoutEditorState.isEditing,
                   !appModel.isShaperPreviewVisible {
                    DirectLayoutToolbarBar(
                        state: appModel.layoutEditorState,
                        islandId: islandId,
                        viewId: appModel.store.currentViewId,
                        engine: IslandDirectLayoutAdapter(appModel: appModel)
                    )
                    .padding(.horizontal, DesignTokens.Spacing.md)
                    .padding(.bottom, DesignTokens.Spacing.xs)
                }
                if let islandId = appModel.store.currentIslandId,
                   (islandId == "weekend_handoff" || islandId == "object_afterlife"),
                   !appModel.isShaperPreviewVisible {
                    shareableIslandQuickOutletsBar(
                        islandId: islandId,
                        islandName: currentIslandName ?? islandId,
                        arena: arena
                    )
                    .padding(.horizontal, DesignTokens.Spacing.md)
                    .padding(.vertical, 6)
                }
                if !isShowingAgentGhost,
                   let assist = editFormAssistInfo(
                       in: displayedArena,
                       fallbackParams: appModel.store.routeParams
                   ) {
                    editFormAssistBar(info: assist)
                    Divider()
                }
                ArenaRootView(
                    arena: displayedArena,
                    store: appModel.store,
                    viewId: appModel.store.currentViewId,
                    accentColor: accentColor,
                    isPreviewMode: isShowingAgentGhost,
                    isShortcutSuppressed: isBaseShortcutSuppressed || isShowingAgentGhost,
                    onRequestAiModify: arenaAiModifyHandler,
                    onFocusRecord: arenaFocusRecordHandler,
                    onOpenBatchImport: arenaOpenBatchImportHandler,
                    pointToEdit: isShowingAgentGhost ? nil : appModel.pointToEdit,
                    // Item 95: scope carries the layout editor + engine into the
                    // flat renderer. Agent ghost previews intentionally get no
                    // scope (zero layout chrome); the shaper preview uses a
                    // separate unscoped ArenaRootView above.
                    layoutScope: isShowingAgentGhost ? nil : appModel.store.currentIslandId.map { islandId in
                        DirectLayoutEditingScope(
                            state: appModel.layoutEditorState,
                            islandId: islandId,
                            viewId: appModel.store.currentViewId,
                            engine: IslandDirectLayoutAdapter(appModel: appModel)
                        )
                    }
                )
                .simultaneousGesture(
                    TapGesture().onEnded {
                        if appModel.agentController.isAnswerExpanded {
                            appModel.agentController.collapseAnswerCard()
                        }
                    }
                )
                #if os(iOS)
                .safeAreaInset(edge: .bottom, spacing: 0) {
                    // Item103: same duplicate-bar gate as the macOS canvas bar;
                    // the Shaper sheet's own input stays visible.
                    if CanvasTalkBarVisibilityPolicy.shouldShowIslandCanvasBar(
                        isShaperPreviewVisible: appModel.isShaperPreviewVisible,
                        isShaperPresented: appModel.isShaperPresented
                    ) {
                        AgentTalkBarView(
                            controller: appModel.agentController,
                            islandId: appModel.store.currentIslandId,
                            islandName: currentIslandName,
                            accentColor: accentColor,
                            style: .floatingCapsule,
                            memoryCoordinator: appModel.store.currentIslandId.map {
                                appModel.coordinator(for: .island($0))
                            }
                        )
                        .padding(.horizontal, DesignTokens.Spacing.md)
                        .padding(.top, DesignTokens.Spacing.xs)
                        .padding(.bottom, DesignTokens.Spacing.sm)
                    }
                }
                #endif
                .task(id: appModel.store.currentIslandId) {
                    if let islandId = appModel.store.currentIslandId {
                        quickCaptureTarget = await appModel.quickCaptureTarget(for: islandId)
                    } else {
                        quickCaptureTarget = nil
                    }
                }
            } else if appModel.store.isLoading {
                ProgressView(appModel.appLanguage.isEnglish() ? "Loading island..." : "正在加载小岛...")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if appModel.store.islands.isEmpty {
                ContentUnavailableView {
                    Label(
                        appModel.appLanguage.isEnglish() ? "No Islands Yet" : "还没有小岛",
                        systemImage: "circle.hexagongrid"
                    )
                } description: {
                    Text(
                        appModel.appLanguage.isEnglish()
                            ? "Create a custom island with your own words, or restore the starter islands."
                            : "说一句话新建一座专属小岛，或一键恢复初始小岛。"
                    )
                } actions: {
                    HStack(spacing: DesignTokens.Spacing.sm) {
                        Button {
                            Task { await appModel.openShaperForNewIsland() }
                        } label: {
                            Label(
                                appModel.appLanguage.isEnglish() ? "New Island" : "新建小岛",
                                systemImage: "sparkles"
                            )
                        }
                        .buttonStyle(.borderedProminent)

                        Button {
                            Task { await appModel.restoreBuiltInSeeds() }
                        } label: {
                            Text(
                                appModel.appLanguage.isEnglish()
                                    ? "Restore Starter Islands"
                                    : "恢复初始小岛"
                            )
                        }
                        .buttonStyle(.bordered)
                        .disabled(appModel.isRestoringSeeds)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ContentUnavailableView(
                    appModel.appLanguage.isEnglish() ? "Select or Create an Island" : "选择或创建一个小岛",
                    systemImage: "circle.hexagongrid",
                    description: Text(
                        appModel.appLanguage.isEnglish()
                            ? "Pick a built-in starter island from the sidebar, or create a new one."
                            : "从列表选择一个内置小岛，或新建一座。"
                    )
                )
            }
        }
        #if os(iOS)
        .scrollDismissesKeyboard(.immediately)
        #endif
        .holmDismissKeyboardOnOutsideTap()
        .task(id: appModel.agentController.activePreviewProposal?.previewId) {
            await loadAgentPreviewIfNeeded()
        }
        .onChange(of: shouldBlockPreviewPointToEdit, initial: true) { _, isBlocked in
            appModel.pointToEdit.setPreviewBlocked(isBlocked)
        }
        .onChange(of: appModel.store.currentIslandId) { _, newId in
            agentPreviewArena = nil
            agentPreviewId = nil
            agentPreviewRenderError = nil
            agentPreviewRenderErrorId = nil
            appModel.pointToEdit.exitSelectionMode(clearSelection: true)
            appModel.pointToEdit.releaseCommitted()
            if let newId {
                Task { await appModel.refreshActiveTheme(for: newId) }
            } else {
                appModel.activeThemeSpec = .default
            }
            // Item 95: reset the editor's page-mode selector to the new island's
            // persisted `desktop_layout` (default single column when absent).
            syncDirectLayoutPageMode()
        }
        // Item 95: entering layout edit always re-reads the authoritative page
        // layout, and every real arena reload (including post-tweak refresh)
        // re-syncs the picker. Ghost/shaper arenas are never read here because
        // this observes `store.arena`, not the displayed ghost arena.
        .onChange(of: appModel.layoutEditorState.isEditing) { _, isEditing in
            if isEditing {
                syncDirectLayoutPageMode()
            }
        }
        .onChange(of: appModel.store.arena?.snapshotSeq) { _, _ in
            syncDirectLayoutPageMode()
        }
        .onAppear {
            syncDirectLayoutPageMode()
        }
        .holmTheme(effectiveDisplayTheme)
        .holmSmartFormFill(appModel.makeSmartFormFillHandler())
        .onChange(of: appModel.isPointToEditModalBlocked, initial: true) { _, isBlocked in
            appModel.pointToEdit.setModalBlocked(isBlocked)
        }
        .onChange(of: topmostViewId, initial: true) { _, viewId in
            appModel.pointToEdit.setTopmostViewId(viewId)
        }
        .onChange(of: openViewIds) { _, ids in
            appModel.pointToEdit.prune(keeping: ids)
        }
        .onChange(of: appModel.isShaperPresented) { _, presented in
            if !presented {
                appModel.pointToEdit.releaseCommitted()
                appModel.pointToEdit.prune(keeping: openViewIds)
            }
        }
        .syncHotReloadObserver(store: appModel.store, adapter: appModel.syncHotReloadAdapter)
        .onChange(of: appModel.shaper.isPreviewReady) { _, isPreview in
            if !isPreview {
                isHoldComparingOriginal = false
                isCompareLocked = false
            }
        }
        .sheet(
            item: Binding(
                get: { appModel.store.presentedSheet },
                set: { if $0 == nil { appModel.store.dismissSheet() } }
            ),
            onDismiss: {
                launchPendingShaperIfNeeded()
            }
        ) { destination in
            NavigationStack {
                VStack(spacing: 0) {
                    storeErrorBanner
                    Group {
                        if let sheetArena = appModel.store.sheetArena {
                            if let assist = editFormAssistInfo(
                                in: sheetArena,
                                fallbackParams: destination.params
                            ) {
                                editFormAssistBar(info: assist)
                                Divider()
                            }
                            ArenaRootView(
                                arena: sheetArena,
                                store: appModel.store,
                                viewId: destination.viewId,
                                accentColor: accentColor,
                                isShortcutSuppressed: isFormSheetShortcutSuppressed,
                                onRequestAiModify: { irNodeId, suggestedPrompt in
                                    requestAiModify(irNodeId: irNodeId, suggestedPrompt: suggestedPrompt)
                                },
                                onFocusRecord: { irNodeId, recordId, displayLabel in
                                    focusRecord(irNodeId: irNodeId, recordId: recordId, displayLabel: displayLabel)
                                },
                                pointToEdit: appModel.pointToEdit
                            )
                            .holmSmartFormFill(appModel.makeSmartFormFillHandler())
                        } else {
                            ProgressView("加载表单...")
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                        }
                    }
                }
                #if os(iOS)
                .scrollDismissesKeyboard(.immediately)
                #endif
                .holmDismissKeyboardOnOutsideTap()
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(appModel.appLanguage.isEnglish() ? "Cancel" : "取消") {
                            appModel.store.dismissSheet()
                        }
                        .holmCancelEscapeShortcut(isEnabled: !isFormSheetShortcutSuppressed)
                    }
                }
            }
            #if os(macOS)
            .frame(minWidth: 420, idealWidth: 480, minHeight: 540, idealHeight: 580)
            #endif
        }
        .sheet(isPresented: $appModel.isTimeMachinePresented) {
            TimeMachineView(
                store: appModel.store,
                syncCoordinator: appModel.syncCoordinator,
                onForkedIsland: { newIslandId in
                    await appModel.store.refreshIslandsSummaryOnly()
                    await appModel.selectIsland(newIslandId)
                }
            ) {
                appModel.isTimeMachinePresented = false
            }
            #if os(macOS)
            .frame(minWidth: 500, idealWidth: 540, minHeight: 220, maxHeight: 520)
            #endif
        }
        .sheet(isPresented: $appModel.isShareExportPresented) {
            if let islandId = appModel.store.currentIslandId {
                let displayName = appModel.store.currentIslandSummary
                    .map { SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name }
                    ?? islandId
                let plainCardText = appModel.store.arena.map {
                    IslandPlainTextCardFormatter.format(
                        islandId: islandId,
                        islandName: displayName,
                        arena: $0,
                        isEnglish: appModel.appLanguage.isEnglish()
                    )
                }
                IslandShareExportSheet(
                    islandName: displayName,
                    islandId: islandId,
                    preferredLocaleTag: appModel.appLanguage.resolvedCode(),
                    initialFormat: appModel.shareExportInitialFormat,
                    openPosterInitially: appModel.shareExportOpenPosterInitially,
                    blueprintData: appModel.currentIslandBlueprintData,
                    plainTextCard: plainCardText,
                    handlers: appModel.makeShareExportHandlers(for: islandId)
                ) {
                    appModel.isShareExportPresented = false
                    appModel.shareExportInitialFormat = .defaultFormat
                    appModel.shareExportOpenPosterInitially = false
                }
                #if os(macOS)
                .frame(minWidth: 540, minHeight: 460)
                #endif
            }
        }
        .sheet(isPresented: $appModel.isThemeStudioPresented) {
            let displayName = appModel.store.currentIslandSummary
                .map { SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name }
                ?? (appModel.store.currentIslandId ?? "Holm")
            ThemeStudioView(
                islandName: displayName,
                initialTheme: appModel.activeThemeSpec,
                onOpenThemePacks: {
                    appModel.isThemeStudioPresented = false
                    appModel.isThemePacksPresented = true
                },
                onSave: { spec in
                    try await appModel.saveActiveTheme(spec)
                }
            )
        }
        .modifier(V050SheetsModifier(
            appModel: appModel,
            dataToIslandCallbacks: makeDataToIslandCallbacks(),
            markdownEntity: quickCaptureTarget?.entity ?? "entries",
            makeMarkdownCallbacks: { id, entity in makeMarkdownSyncCallbacks(islandId: id, entity: entity) }
        ))
        .sheet(isPresented: $appModel.isRemindersPresented) {
            let currentId = appModel.store.currentIslandId
            let displayName = appModel.store.currentIslandSummary
                .map { SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name }
            ReminderSettingsView(
                engine: appModel.engineService,
                scheduler: appModel.reminderScheduler,
                islandId: currentId,
                islandName: displayName,
                language: appModel.appLanguage
            ) {
                appModel.isRemindersPresented = false
            }
        }
        .sheet(isPresented: $appModel.isCrossIslandGrantsPresented) {
            crossIslandGrantsSheet
        }
        .sheet(item: $appModel.pendingCrossIslandGrantRequest) { request in
            CrossIslandGrantPromptSheet(
                request: request,
                onAllow: {
                    Task { await appModel.allowPendingCrossIslandGrant() }
                },
                onDeny: {
                    appModel.pendingCrossIslandGrantRequest = nil
                }
            )
        }
        .alert(
            appModel.appLanguage.isEnglish()
                ? "Save to Preference Memory?"
                : "确认写入偏好记忆？",
            isPresented: Binding(
                get: { appModel.pendingUserManualMemoryConfirmation != nil },
                set: { presented in
                    if !presented {
                        appModel.dismissPendingUserManualMemory()
                    }
                }
            ),
            presenting: appModel.pendingUserManualMemoryConfirmation
        ) { _ in
            Button(appModel.appLanguage.isEnglish() ? "Cancel" : "暂不写入", role: .cancel) {
                appModel.dismissPendingUserManualMemory()
            }
            Button(appModel.appLanguage.isEnglish() ? "Save Preference" : "确认写入偏好记忆") {
                Task { await appModel.confirmPendingUserManualMemory() }
            }
        } message: { pending in
            Text(
                appModel.appLanguage.isEnglish()
                    ? "Save this confirmed note to your local preference memory?\n\n\(pending.summary)"
                    : "是否将这条已确认的偏好写入本地偏好记忆？\n\n\(pending.summary)"
            )
        }
        .sheet(isPresented: $appModel.isBlueprintClonePreviewPresented) {
            if let preview = appModel.pendingBlueprintPreview {
                BlueprintClonePreviewView(
                    preview: preview.info,
                    isEnglish: appModel.appLanguage.isEnglish(),
                    onConfirm: {
                        Task { await appModel.commitPendingBlueprintClone() }
                    },
                    onCancel: {
                        appModel.isBlueprintClonePreviewPresented = false
                        appModel.pendingBlueprintPayload = nil
                        appModel.pendingBlueprintPreview = nil
                    }
                )
            }
        }
        .sheet(isPresented: $appModel.isBatchImportPresented) {
            if let islandId = appModel.store.currentIslandId {
                let displayName = appModel.store.currentIslandSummary
                    .map { SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name }
                    ?? islandId
                BatchRecordImportSheet(
                    islandName: displayName,
                    entities: appModel.batchImportEntities,
                    selectedModelName: appModel.modelHub.activeProfile?.modelId,
                    initialState: appModel.savedBatchImportSession,
                    callbacks: appModel.makeBatchImportCallbacks(for: islandId),
                    onSessionChanged: { updated in
                        appModel.savedBatchImportSession = updated
                    },
                    onImported: { count in
                        appModel.savedBatchImportSession = nil
                        appModel.isBatchImportPresented = false
                        Task {
                            await appModel.store.reloadCurrentIsland()
                            await appModel.store.refreshIslandsSummaryOnly()
                            appModel.syncCoordinator?.notifyLocalChange()
                            appModel.store.activeToast = ToastMessage(
                                message: appModel.appLanguage.isEnglish()
                                    ? "Imported \(count) records"
                                    : "已导入 \(count) 条记录",
                                tone: .positive
                            )
                        }
                    }
                ) {
                    if !appModel.returnToBatchImportAfterSettings {
                        appModel.savedBatchImportSession = nil
                    }
                    appModel.isBatchImportPresented = false
                }
                #if os(macOS)
                .frame(minWidth: 720, minHeight: 540)
                #endif
            }
        }
        .sheet(isPresented: $appModel.isIslandImportSheetPresented) {
            if let preview = appModel.pendingIslandImportPreview {
                NavigationStack {
                    Form {
                        Section(appModel.appLanguage.isEnglish() ? "Island Package Preview" : "小岛包导入预览") {
                            LabeledContent(appModel.appLanguage.isEnglish() ? "Name" : "名称", value: preview.islandName)
                            LabeledContent(appModel.appLanguage.isEnglish() ? "Original ID" : "原始 ID", value: preview.originalIslandId)
                            LabeledContent(
                                appModel.appLanguage.isEnglish() ? "Target ID" : "导入后 ID",
                                value: preview.renamedDueToConflict ? "\(preview.resolvedIslandId) (auto-renamed)" : preview.resolvedIslandId
                            )
                            LabeledContent(appModel.appLanguage.isEnglish() ? "Entities" : "实体数", value: "\(preview.entityCount)")
                            LabeledContent(appModel.appLanguage.isEnglish() ? "Views" : "视图数", value: "\(preview.viewCount)")
                        }
                        if !preview.diagnostics.isEmpty {
                            Section(appModel.appLanguage.isEnglish() ? "Validation Errors" : "校验未通过") {
                                ForEach(preview.diagnostics) { diag in
                                    let diagText = "[\(diag.gate) · \(diag.errorCode)] \(diag.path): \(diag.message)"
                                    Text(diagText)
                                        .font(.caption)
                                        .foregroundStyle(.red)
                                }
                            }
                        }
                    }
                    .formStyle(.grouped)
                    .navigationTitle(appModel.appLanguage.isEnglish() ? "Import Island" : "导入小岛")
                    .toolbar {
                        ToolbarItem(placement: .cancellationAction) {
                            Button(appModel.appLanguage.isEnglish() ? "Cancel" : "取消") {
                                appModel.isIslandImportSheetPresented = false
                            }
                        }
                        ToolbarItem(placement: .confirmationAction) {
                            Button(appModel.appLanguage.isEnglish() ? "Import" : "确认导入") {
                                Task { await appModel.commitPendingIslandImport() }
                            }
                            .disabled(!preview.isValid)
                        }
                    }
                }
                #if os(macOS)
                .frame(minWidth: 460, minHeight: 360)
                #endif
            }
        }
        .dropDestination(for: URL.self) { urls, _ in
            guard let url = urls.first else { return false }
            let ext = url.pathExtension.lowercased()
            guard ext == "html" || ext == "json" else { return false }
            let access = url.startAccessingSecurityScopedResource()
            defer { if access { url.stopAccessingSecurityScopedResource() } }
            guard let content = try? String(contentsOf: url, encoding: .utf8) else { return false }
            Task { await appModel.previewImportIslandFileContent(content) }
            return true
        }
        .fileImporter(
            isPresented: $appModel.isIslandImportFilePickerPresented,
            allowedContentTypes: [.html, .json]
        ) { result in
            guard case let .success(url) = result else { return }
            let access = url.startAccessingSecurityScopedResource()
            defer { if access { url.stopAccessingSecurityScopedResource() } }
            guard let content = try? String(contentsOf: url, encoding: .utf8) else { return }
            Task { await appModel.previewImportIslandFileContent(content) }
        }
    }

    private func shareableIslandQuickOutletsBar(
        islandId: String,
        islandName: String,
        arena: ResolvedArena
    ) -> some View {
        let isEnglish = appModel.appLanguage.isEnglish()
        let plainText = IslandPlainTextCardFormatter.format(
            islandId: islandId,
            islandName: islandName,
            arena: arena,
            isEnglish: isEnglish
        )
        return HStack(spacing: DesignTokens.Spacing.sm) {
            Button {
                #if os(macOS)
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(plainText, forType: .string)
                #else
                UIPasteboard.general.string = plainText
                #endif
                appModel.store.activeToast = ToastMessage(
                    message: isEnglish ? "Copied card text" : "已复制卡片文字",
                    tone: .positive
                )
            } label: {
                Label(
                    isEnglish ? "Copy Text" : "复制文字",
                    systemImage: "doc.on.doc"
                )
                .font(.caption.weight(.medium))
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityLabel(isEnglish ? "Copy plain text card" : "复制卡片纯文本")
            .accessibilityHint(isEnglish ? "Copies a clean text summary without internal IDs" : "将当前卡片整理为清晰纯文本并复制到剪贴板")

            Button {
                Task {
                    await appModel.exportCurrentIsland(initialFormat: .htmlFullArchive)
                }
            } label: {
                Label(
                    isEnglish ? "Offline Card" : "导出离线卡片",
                    systemImage: "doc.richtext"
                )
                .font(.caption.weight(.medium))
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityLabel(isEnglish ? "Export single-file offline card" : "导出单文件离线卡片")
            .accessibilityHint(isEnglish ? "Generates a standalone offline HTML card file" : "生成可离线打开的单文件卡片")

            ShareLink(item: plainText, subject: Text(islandName)) {
                Label(
                    isEnglish ? "Share" : "分享",
                    systemImage: "square.and.arrow.up"
                )
                .font(.caption.weight(.medium))
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
            .accessibilityLabel(isEnglish ? "Share card" : "分享卡片")

            Spacer(minLength: 0)
        }
    }

    private func makeQuickCaptureAiProvider() -> OnDeviceLightAiProvider {
        let modelHub = appModel.modelHub
        let fallbackReady: Bool = {
            guard let profile = modelHub.activeProfile else { return false }
            let trimmedModel = profile.modelId.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmedModel.isEmpty else { return false }
            return modelHub.evaluateReadiness(for: profile).isReady
        }()
        return OnDeviceLightAiProvider(
            isEnabled: true,
            timeout: .seconds(12),
            generator: HybridQuickCaptureAiGenerator(
                fallbackLlm: modelHub.httpClient,
                fallbackAvailable: fallbackReady
            )
        )
    }

    /// Sends ONLY the strictly sanitized aggregate payload (`TalkPolishPayload`) — zero notes, `_id`, or attachments.
    private func polishTalkAnswer(_ payload: TalkPolishPayload) async -> String? {
        guard let profile = appModel.modelHub.activeProfile,
              appModel.modelHub.evaluateReadiness(for: profile).isReady,
              let data = try? JSONEncoder().encode(payload),
              let sanitizedJson = String(data: data, encoding: .utf8) else {
            return nil
        }
        let isEn = appModel.appLanguage.isEnglish()
        let systemPrompt = isEn
            ? "Rewrite the provided aggregate statistics JSON into one concise, friendly sentence. Do not invent any numbers."
            : "将提供的脱敏统计汇总 JSON 润色为一句简短自然的话，禁止编造任何数字。"
        do {
            return try await appModel.modelHub.httpClient.complete(
                system: systemPrompt,
                user: sanitizedJson
            )
        } catch {
            return nil
        }
    }

    private func makeDataToIslandCallbacks() -> DataToIslandDropCallbacks {
        let engine = appModel.engineService
        let tzOffset = Int32(TimeZone.current.secondsFromGMT())
        return DataToIslandDropCallbacks(
            preview: { input, themeOverride, primitiveOverride, nameOverride in
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                let preview: HolmDataToIslandDetailedPreview
                switch input {
                case let .bytes(data, format, titleHint):
                    preview = try await engine.previewDataToIsland(
                        rawBytes: data,
                        format: Self.mapBridgeDropFormat(format),
                        titleHint: titleHint,
                        themeOverride: themeOverride,
                        primitiveOverride: primitiveOverride,
                        islandNameOverride: nameOverride,
                        nowMs: nowMs,
                        tzOffsetSecs: tzOffset
                    )
                case let .markdownFolder(folderPath):
                    preview = try await engine.previewMarkdownFolderToIsland(
                        folderPath: folderPath,
                        themeOverride: themeOverride,
                        primitiveOverride: primitiveOverride,
                        islandNameOverride: nameOverride,
                        nowMs: nowMs,
                        tzOffsetSecs: tzOffset
                    )
                }
                return DropDataPreviewPayload(
                    detectedFormat: Self.mapDropFormatFromBridge(preview.detectedFormat),
                    suggestedName: preview.suggestedName,
                    suggestedTheme: preview.suggestedTheme,
                    suggestedPrimitive: preview.suggestedPrimitive,
                    rowCount: preview.rowCount,
                    columnHeaders: preview.columnHeaders,
                    fields: preview.fields.map {
                        DropInferredFieldItem(
                            fieldName: $0.fieldName,
                            displayLabel: $0.displayLabel,
                            fieldTypeLabel: $0.fieldType,
                            sampleValues: $0.sampleValues
                        )
                    },
                    previewRows: preview.previewRows.map {
                        DropPreviewRowItem(rowIndex: $0.rowIndex, displayCells: $0.displayCells)
                    },
                    warnings: preview.warnings
                )
            },
            commit: { input, themeOverride, primitiveOverride, nameOverride in
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                let res: HolmDataToIslandCommitResult
                switch input {
                case let .bytes(data, format, titleHint):
                    res = try await engine.createIslandFromData(
                        rawBytes: data,
                        format: Self.mapBridgeDropFormat(format),
                        titleHint: titleHint,
                        themeOverride: themeOverride,
                        primitiveOverride: primitiveOverride,
                        islandNameOverride: nameOverride,
                        nowMs: nowMs,
                        tzOffsetSecs: tzOffset
                    )
                case let .markdownFolder(folderPath):
                    res = try await engine.createIslandFromMarkdownFolder(
                        folderPath: folderPath,
                        themeOverride: themeOverride,
                        primitiveOverride: primitiveOverride,
                        islandNameOverride: nameOverride,
                        nowMs: nowMs,
                        tzOffsetSecs: tzOffset
                    )
                }
                return DropDataCommitOutcome(
                    islandId: res.islandId,
                    islandName: res.islandName,
                    insertedCount: res.insertedCount,
                    warnings: res.warnings
                )
            }
        )
    }

    private func makeMarkdownSyncCallbacks(islandId: String, entity: String) -> MarkdownSyncCallbacks {
        let engine = appModel.engineService
        return MarkdownSyncCallbacks(
            exportFolder: { folderPath in
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                let report = try await engine.exportIslandToMarkdownFolder(
                    islandId: islandId,
                    entity: entity,
                    folderPath: folderPath,
                    nowMs: nowMs
                )
                return MarkdownSyncSummary(
                    exportedCount: report.exportedCount,
                    importedCount: report.importedCount,
                    updatedCount: report.updatedCount,
                    skippedCount: report.skippedCount,
                    conflictPaths: report.conflictPaths,
                    warnings: report.warnings
                )
            },
            syncFolder: { folderPath, choice in
                let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
                let policy: HolmMarkdownConflictPolicy = switch choice {
                case .preferFile: .preferFile
                case .preferHolm: .preferHolm
                case .skip: .skip
                }
                let report = try await engine.syncIslandWithMarkdownFolder(
                    islandId: islandId,
                    entity: entity,
                    folderPath: folderPath,
                    policy: policy,
                    nowMs: nowMs
                )
                return MarkdownSyncSummary(
                    exportedCount: report.exportedCount,
                    importedCount: report.importedCount,
                    updatedCount: report.updatedCount,
                    skippedCount: report.skippedCount,
                    conflictPaths: report.conflictPaths,
                    warnings: report.warnings
                )
            }
        )
    }

    nonisolated private static func mapBridgeDropFormat(_ format: DropDataSourceFormat) -> HolmDropDataFormat {
        switch format {
        case .auto: .auto
        case .csv: .csv
        case .tsv: .tsv
        case .jsonArray: .jsonArray
        case .markdownFolder: .markdownFolder
        }
    }

    nonisolated private static func mapDropFormatFromBridge(_ format: HolmDropDataFormat) -> DropDataSourceFormat {
        switch format {
        case .auto: .auto
        case .csv: .csv
        case .tsv: .tsv
        case .jsonArray: .jsonArray
        case .markdownFolder: .markdownFolder
        }
    }

    @ViewBuilder
    private var crossIslandGrantsSheet: some View {
        let names = Dictionary(
            uniqueKeysWithValues: appModel.store.islands.map {
                ($0.islandId, SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name)
            }
        )
        CrossIslandGrantsView(
            grants: appModel.crossIslandGrants,
            islandNames: names,
            onToggleGrant: { grant, enabled in
                Task { await appModel.toggleCrossIslandGrant(grant, enabled: enabled) }
            },
            links: appModel.crossIslandLinks,
            loadError: appModel.crossIslandLoadError,
            onSetGrant: { source, target, capability, enabled, note in
                Task {
                    await appModel.setCrossIslandGrant(
                        sourceIslandId: source,
                        targetIslandId: target,
                        capability: capability,
                        enabled: enabled,
                        note: note
                    )
                }
            },
            onAddLinkToCurrentIsland: appModel.store.currentIslandId != nil ? {
                Task { await appModel.startCrossIslandLinkOnCurrentIsland() }
            } : nil,
            onCreateCrossIslandDashboard: {
                Task { await appModel.startCreateCrossIslandOverview() }
            },
            onClose: {
                appModel.isCrossIslandGrantsPresented = false
            }
        )
    }

    @ViewBuilder
    private var storeErrorBanner: some View {
        if let message = appModel.store.errorMessage, !message.isEmpty {
            HStack(alignment: .center, spacing: DesignTokens.Spacing.sm) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .foregroundStyle(.red)
                Text(message)
                    .font(.caption.weight(.medium))
                    .foregroundStyle(.primary)
                    .lineLimit(3)
                Spacer(minLength: 0)
                Button {
                    appModel.store.dismissErrorMessage()
                } label: {
                    Image(systemName: "xmark")
                        .font(.caption2.weight(.semibold))
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
                .accessibilityLabel(appModel.appLanguage.isEnglish() ? "Dismiss error" : "关闭错误提示")
            }
            .padding(.horizontal, DesignTokens.Spacing.md)
            .padding(.vertical, DesignTokens.Spacing.sm)
            .background(Color.red.opacity(0.09))
            .overlay(alignment: .bottom) {
                Divider()
            }
        }
    }

    @ViewBuilder
    private func previewComparisonHeaderBar(isComparingOriginal: Bool, schemaRev: Int64?) -> some View {
        HStack(spacing: DesignTokens.Spacing.sm) {
            previewComparisonPill(
                isComparingOriginal: isComparingOriginal,
                schemaRev: schemaRev
            )
            Text(
                isComparingOriginal
                    ? "正在对照原版视图"
                    : "沙箱真实数据预览 · 未写入原岛"
            )
            .font(.caption)
            .foregroundStyle(.secondary)
            .lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.horizontal, DesignTokens.Spacing.md)
        .frame(minHeight: 32)
        .background(DesignTokens.cardBackground)
    }

    @ViewBuilder
    private func previewComparisonPill(isComparingOriginal: Bool, schemaRev: Int64?) -> some View {
        HStack(spacing: 5) {
            Image(systemName: isComparingOriginal ? "eye.fill" : "theatermasks.fill")
                .font(.caption2)
            Text(isComparingOriginal ? "原版对照 (v\(schemaRev ?? 1))" : "实时预览")
                .font(.caption.weight(.semibold))
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 3)
        .foregroundStyle(isComparingOriginal ? Color.primary : Color.accentColor)
        .background(
            isComparingOriginal
                ? Color.primary.opacity(0.06)
                : Color.accentColor.opacity(0.12),
            in: Capsule()
        )
        .overlay(
            Capsule()
                .strokeBorder(
                    isComparingOriginal ? DesignTokens.subtleBorder : Color.accentColor.opacity(0.28),
                    lineWidth: 1
                )
        )
    }

    @ViewBuilder
    private func pushedDestinationView(_ destination: RouteDestination) -> some View {
        if let pushedArena = appModel.store.arena(for: destination) {
            VStack(spacing: 0) {
                if let assist = editFormAssistInfo(
                    in: pushedArena,
                    fallbackParams: destination.params
                ) {
                    editFormAssistBar(info: assist)
                    Divider()
                }
                ArenaRootView(
                    arena: pushedArena,
                    store: appModel.store,
                    viewId: destination.viewId,
                    accentColor: accentColor,
                    isPreviewMode: false,
                    isShortcutSuppressed: isOverlayShortcutSuppressed
                        || appModel.store.navigationPath.last?.id != destination.id,
                    onRequestAiModify: { irNodeId, suggestedPrompt in
                        requestAiModify(irNodeId: irNodeId, suggestedPrompt: suggestedPrompt)
                    },
                    onFocusRecord: { irNodeId, recordId, displayLabel in
                        focusRecord(irNodeId: irNodeId, recordId: recordId, displayLabel: displayLabel)
                    },
                    pointToEdit: appModel.pointToEdit
                )
            }
            #if os(iOS)
            .scrollDismissesKeyboard(.immediately)
            #endif
            .holmDismissKeyboardOnOutsideTap()
            .holmSmartFormFill(appModel.makeSmartFormFillHandler())
        } else {
            ProgressView("加载页面...")
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    /// Item 95: aligns the layout-editor picker with the real persisted page
    /// `desktop_layout`, the archetype presence and the `layout_explicit`
    /// marker. Reads only `store.arena` (never a ghost/shaper preview).
    private func syncDirectLayoutPageMode() {
        let arena = appModel.store.arena
        appModel.layoutEditorState.syncPageLayout(
            mode: DirectLayoutPageSync.pageMode(from: arena),
            hasArchetype: DirectLayoutPageSync.hasArchetype(from: arena),
            layoutExplicit: DirectLayoutPageSync.layoutExplicit(from: arena)
        )
    }
}

/// Toolbar toggle for Point-to-Edit selection mode (main window, pushed pages and `.sheet` toolbars).
public struct PointToEditToggleButton: View {
    @Bindable public var appModel: HolmAppModel
    public let compact: Bool

    public init(appModel: HolmAppModel, compact: Bool = false) {
        self.appModel = appModel
        self.compact = compact
    }

    private var isDisabled: Bool {
        let canSelectInNewIslandPreview = appModel.shaper.isNewIslandPreviewReady && !appModel.pointToEdit.isPreviewBlocked
        return (appModel.store.currentIslandId == nil && !canSelectInNewIslandPreview)
            || appModel.pointToEdit.isPreviewBlocked
            || appModel.pointToEdit.isModalBlocked
    }

    public var body: some View {
        let isOn = appModel.pointToEdit.isSelectionMode
        Button {
            appModel.pointToEdit.toggleSelectionMode()
        } label: {
            if compact {
                Image(systemName: isOn ? "scope" : "viewfinder")
            } else {
                Label("点选组件", systemImage: isOn ? "scope" : "viewfinder")
            }
        }
        .disabled(isDisabled)
        .accessibilityLabel(isOn ? "退出点选组件" : "点选组件")
        .help(isOn ? "退出点选模式 (Esc)" : "点选任意区块并问或改此块")
    }
}

private extension View {
    @ViewBuilder
    func holmCancelEscapeShortcut(isEnabled: Bool) -> some View {
        if isEnabled {
            self.keyboardShortcut(.cancelAction)
        } else {
            self
        }
    }
}

private struct IslandDirectLayoutAdapter: DirectLayoutEditingEngine, @unchecked Sendable {
    let appModel: HolmAppModel

    func applyLayoutTweak(
        islandId: String,
        viewId: String,
        action: DirectLayoutTweakAction
    ) async throws -> DirectLayoutTweakOutcome {
        let engine = await MainActor.run { appModel.engineService }
        let outcome = try await engine.applyLayoutTweak(
            islandId: islandId,
            viewId: viewId,
            action: action
        )
        await MainActor.run {
            let store = appModel.store
            let isEn = appModel.appLanguage.isEnglish()
            let msg = isEn ? outcome.summaryEn : outcome.summaryZh
            let undoLabel = isEn ? "Undo" : "撤回"
            let prevRevId = outcome.previousRevId
            Task { await store.reloadCurrentIsland() }
            store.showToast(
                ToastMessage(message: msg, tone: .positive),
                actionLabel: undoLabel,
                duration: IslandStore.layoutUndoDuration
            ) {
                _ = try? await engine.rollbackToRevision(islandId: islandId, revId: prevRevId)
                await store.reloadCurrentIsland()
            }
        }
        return outcome
    }

    func undoLayoutTweak(islandId: String, previousRevId: String) async throws {
        let engine = await MainActor.run { appModel.engineService }
        _ = try await engine.rollbackToRevision(islandId: islandId, revId: previousRevId)
        await MainActor.run {
            let store = appModel.store
            Task { await store.reloadCurrentIsland() }
        }
    }
}

private struct V050SheetsModifier: ViewModifier {
    @Bindable var appModel: HolmAppModel
    let dataToIslandCallbacks: DataToIslandDropCallbacks
    let markdownEntity: String
    let makeMarkdownCallbacks: (String, String) -> MarkdownSyncCallbacks

    func body(content: Content) -> some View {
        content
            .sheet(isPresented: $appModel.isThemePacksPresented) {
                themePacksSheet
            }
            .sheet(isPresented: $appModel.isDataToIslandPresented) {
                DataToIslandDropSheet(
                    callbacks: dataToIslandCallbacks,
                    onCreated: { outcome in
                        appModel.isDataToIslandPresented = false
                        Task {
                            await appModel.store.refreshIslandsSummaryOnly()
                            await appModel.selectIsland(outcome.islandId)
                        }
                    },
                    onDismiss: {
                        appModel.isDataToIslandPresented = false
                    }
                )
                #if os(macOS)
                .frame(minWidth: 560, minHeight: 520)
                #endif
            }
            .sheet(isPresented: $appModel.isMarkdownSyncPresented) {
                markdownSyncSheet
            }
    }

    @ViewBuilder
    private var themePacksSheet: some View {
        let islandId = appModel.store.currentIslandId
        let engine = appModel.engineService
        let clearAction: (@Sendable () async throws -> Void)? = islandId.map { targetId in
            { @Sendable in
                _ = try await engine.clearIslandThemePack(islandId: targetId)
                await appModel.store.reloadCurrentIsland()
            }
        }
        ThemePackLibraryView(
            listPacks: { try await engine.listThemePacks() },
            validatePack: { rawJson in try await engine.validateThemePackJson(rawJson: rawJson) },
            importPack: { rawJson, nowMs in try await engine.importThemePack(rawJson: rawJson, nowMs: nowMs) },
            deletePack: { packId in try await engine.deleteThemePack(packId: packId) },
            applyPack: { packId in
                guard let islandId else { return }
                _ = try await engine.applyThemePackToIsland(islandId: islandId, packId: packId)
                await appModel.store.reloadCurrentIsland()
            },
            clearAppliedPack: clearAction,
            onDismiss: { appModel.isThemePacksPresented = false }
        )
        #if os(macOS)
        .frame(minWidth: 520, minHeight: 480)
        #endif
    }

    @ViewBuilder
    private var markdownSyncSheet: some View {
        if let islandId = appModel.store.currentIslandId {
            let displayName = appModel.store.currentIslandSummary
                .map { SeedLocalizationOverlay.localizedSummary($0, language: appModel.appLanguage).name }
                ?? islandId
            MarkdownSyncSheet(
                islandName: displayName,
                callbacks: makeMarkdownCallbacks(islandId, markdownEntity),
                onSynced: { _ in
                    Task { await appModel.store.reloadCurrentIsland() }
                },
                onDismiss: {
                    appModel.isMarkdownSyncPresented = false
                }
            )
            #if os(macOS)
            .frame(minWidth: 500, minHeight: 420)
            #endif
        }
    }
}

/// Explicit blank canvas for a focused new-island draft before its first preview.
///
/// The creation draft has no island row and the store still serves the previous island's
/// Arena while the draft is open (current-island binding is retained for zero-loss switching).
/// This view is therefore the sole canvas content for the creation scope, making the empty
/// draft page unambiguous instead of leaking the previous island's content. It is replaced
/// by the Ghost preview Arena as soon as a preview is ready.
struct NewIslandDraftCanvasView: View {
    @Bindable var appModel: HolmAppModel

    private var isEnglish: Bool { appModel.appLanguage.isEnglish() }
    private var isShaping: Bool { appModel.shaper.isRunning }

    var body: some View {
        ScrollView {
            VStack(spacing: DesignTokens.Spacing.lg) {
                blankDraftPage

                VStack(spacing: DesignTokens.Spacing.sm) {
                    Text(isEnglish ? "New island draft" : "新建小岛草稿")
                        .font(.title2.weight(.semibold))
                        .multilineTextAlignment(.center)

                    Text(
                        isEnglish
                            ? "Describe the island you want in the Shape panel. Its preview will appear on this blank page."
                            : "在塑岛面板中描述你想要的小岛，生成预览后将呈现在这张空白草稿页上。"
                    )
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: 420)

                    if isShaping {
                        HStack(spacing: DesignTokens.Spacing.sm) {
                            ProgressView()
                                .controlSize(.small)
                            Text(isEnglish ? "Shaping your island…" : "正在塑岛…")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                        .padding(.top, DesignTokens.Spacing.xs)
                    }
                }
            }
            .frame(maxWidth: .infinity)
            .padding(.horizontal, DesignTokens.Spacing.xl)
            .padding(.vertical, 56)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .accessibilityIdentifier("newIslandDraft.canvasEmptyState")
    }

    /// A dashed blank page with placeholder lines, signaling "empty draft" rather than
    /// an error or a missing selection.
    private var blankDraftPage: some View {
        VStack(spacing: DesignTokens.Spacing.md) {
            Image(systemName: "square.dashed")
                .font(.system(size: 34, weight: .medium))
                .foregroundStyle(Color.accentColor)
                .accessibilityHidden(true)

            ForEach(0..<3, id: \.self) { index in
                RoundedRectangle(cornerRadius: 4)
                    .fill(DesignTokens.subtleBorder)
                    .frame(width: index == 2 ? 112 : 176, height: 8)
            }
        }
        .frame(width: 240, height: 300)
        .background(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.lg, style: .continuous)
                .fill(DesignTokens.cardBackground)
        )
        .overlay(
            RoundedRectangle(cornerRadius: DesignTokens.Radius.lg, style: .continuous)
                .strokeBorder(
                    DesignTokens.subtleBorder,
                    style: StrokeStyle(lineWidth: 1.5, dash: [7, 5])
                )
        )
        .shadow(color: .black.opacity(0.06), radius: 18, x: 0, y: 8)
        .accessibilityHidden(true)
    }
}
