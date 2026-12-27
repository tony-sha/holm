import SwiftUI

/// Immutable revision timeline enabling lossless Time Machine rollback (via Gate 2 + Gate 3).
public struct TimeMachineView: View {
    @Bindable public var store: IslandStore
    public let onDismiss: (() -> Void)?
    /// When set, concurrent-fork / quarantined revision branches from E2EE sync are listed above the history.
    public let syncCoordinator: SyncCoordinator?

    private struct RollbackCandidate: Identifiable {
        var id: String { revision.revId }
        let revision: RevisionInfo
        let displayVersion: Int64
    }

    private let hasInitialRevisions: Bool
    @State private var revisions: [RevisionInfo]
    @State private var isLoading: Bool
    @State private var errorMessage: String?
    @State private var rollbackCandidate: RollbackCandidate?
    @State private var viewMode: Int = 0
    public let onForkedIsland: (@Sendable (String) async -> Void)?
    /// Effective UI language for display-only copy mapping.
    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    public init(
        store: IslandStore,
        syncCoordinator: SyncCoordinator? = nil,
        initialRevisions: [RevisionInfo]? = nil,
        onForkedIsland: (@Sendable (String) async -> Void)? = nil,
        onDismiss: (() -> Void)? = nil
    ) {
        self.store = store
        self.syncCoordinator = syncCoordinator
        self.hasInitialRevisions = initialRevisions != nil
        self._revisions = State(initialValue: initialRevisions ?? [])
        self._isLoading = State(initialValue: initialRevisions == nil)
        self.onForkedIsland = onForkedIsland
        self.onDismiss = onDismiss
    }

    /// Computes monotonic display version number (`v2`, `v1`, ...) from descending revision list
    /// so non-schema layout/theme patches never produce duplicate `v1` / `v1` labels.
    public static func displayVersion(at index: Int, totalCount: Int) -> Int64 {
        Int64(max(1, totalCount - index))
    }

    /// Adaptive compact sheet height eliminating dead bottom whitespace when only 2-3 revisions exist.
    public static func idealSheetHeight(revisionCount: Int) -> CGFloat {
        min(440, max(220, CGFloat(124 + revisionCount * 78)))
    }

    /// Ensures built-in seed install summaries never leak Chinese into English Time Machine UI.
    public static func localizedSummary(_ raw: String?, isEnglish: Bool) -> String {
        let trimmed = raw?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        if isEnglish && (trimmed == "安装内置小岛" || trimmed == "安装种子小岛") {
            return "Built-in starter workspace"
        }
        return RevisionHistoryCopy.summary(raw, isEnglish: isEnglish)
    }

    /// Formats revision timestamps strictly in the active UI locale so English UI never inherits a Chinese host locale.
    public static func localizedTimestamp(createdAtMs: Int64, isEnglish: Bool) -> String {
        guard RevisionHistoryCopy.timestampKind(createdAtMs: createdAtMs) == .valid else {
            return RevisionHistoryCopy.timestampText(createdAtMs: createdAtMs, isEnglish: isEnglish)
        }
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: isEnglish ? "en_US" : "zh_Hans_CN")
        formatter.dateStyle = .medium
        formatter.timeStyle = .short
        return formatter.string(from: Date(timeIntervalSince1970: Double(createdAtMs) / 1000.0))
    }

    private var hasSyncBranches: Bool {
        guard let syncCoordinator, let islandId = store.currentIslandId else { return false }
        return !syncCoordinator.forks(for: islandId).isEmpty
            || !syncCoordinator.quarantined(for: islandId).isEmpty
    }

    public var body: some View {
        NavigationStack {
            VStack(spacing: 0) {
                Picker("", selection: $viewMode) {
                    Text(HolmKitL10n.pick(en: "History", zhHans: "版本列表")).tag(0)
                    Text(HolmKitL10n.pick(en: "Growth Timeline", zhHans: "成长年轮")).tag(1)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, DesignTokens.Spacing.md)
                .padding(.vertical, DesignTokens.Spacing.sm)

                if viewMode == 1, let islandId = store.currentIslandId {
                    let displayName = store.currentIslandSummary?.name ?? islandId
                    EvolutionStoryView(
                        islandId: islandId,
                        islandName: displayName,
                        loadFrames: { id in
                            try await store.listEvolutionFrames(islandId: id)
                        },
                        onForkRevision: { revId, newName, copyRecords in
                            let res = try await store.forkIslandFromRevision(
                                sourceIslandId: islandId,
                                targetRevId: revId,
                                newIslandName: newName.isEmpty ? nil : newName,
                                copyRecords: copyRecords
                            )
                            await onForkedIsland?(res.newIslandId)
                            return res
                        },
                        onDismiss: onDismiss
                    )
                } else {
                    Group {
                        if isLoading {
                            ProgressView(HolmKitL10n.pick(en: "Loading version history…", zhHans: "加载版本历史…"))
                                .frame(maxWidth: .infinity, minHeight: 160)
                        } else if let errorMessage {
                            ContentUnavailableView(
                                HolmKitL10n.pick(en: "Unable to Load History", zhHans: "加载失败"),
                                systemImage: "exclamationmark.triangle",
                                description: Text(errorMessage)
                            )
                        } else if revisions.isEmpty, !hasSyncBranches {
                            ContentUnavailableView(
                                HolmKitL10n.pick(en: "No Versions Yet", zhHans: "暂无历史版本"),
                                systemImage: "clock.arrow.circlepath",
                                description: Text(
                                    HolmKitL10n.pick(
                                        en: "This workspace has no saved revision history yet.",
                                        zhHans: "当前小岛尚无版本记录。"
                                    )
                                )
                            )
                        } else {
                            ScrollView {
                                LazyVStack(spacing: 10) {
                                    if let syncCoordinator, hasSyncBranches {
                                        TimeMachineSyncBranchesSection(
                                            coordinator: syncCoordinator,
                                            islandId: store.currentIslandId,
                                            onSelectBranchToRollback: { branchRevId in
                                                selectSyncBranch(branchRevId)
                                            }
                                        )
                                    }

                                    ForEach(Array(revisions.enumerated()), id: \.element.id) { idx, rev in
                                        let versionNum = Self.displayVersion(at: idx, totalCount: revisions.count)
                                        revisionCard(rev: rev, displayVersion: versionNum)
                                    }
                                }
                                .padding(.horizontal, DesignTokens.Spacing.md)
                                .padding(.vertical, DesignTokens.Spacing.sm)
                            }
                        }
                    }
                    .frame(
                        minHeight: 220,
                        idealHeight: Self.idealSheetHeight(revisionCount: revisions.count),
                        maxHeight: 520
                    )
                }
            }
            .background(DesignTokens.Brand.porcelainCanvas)
            .navigationTitle(HolmKitL10n.pick(en: "Version History", zhHans: "版本历史"))
            .toolbar {
                if let onDismiss {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(HolmKitL10n.pick(en: "Done", zhHans: "完成")) {
                            onDismiss()
                        }
                    }
                }
            }
            .task {
                if !hasInitialRevisions {
                    await reloadRevisions()
                }
            }
            .confirmationDialog(
                HolmKitL10n.pick(en: "Confirm lossless rollback?", zhHans: "确认无损回滚？"),
                isPresented: Binding(
                    get: { rollbackCandidate != nil },
                    set: { if !$0 { rollbackCandidate = nil } }
                ),
                titleVisibility: .visible,
                presenting: rollbackCandidate
            ) { target in
                Button(RevisionHistoryCopy.rollbackActionLabel(schemaRev: target.displayVersion, isEnglish: isEnglish)) {
                    Task {
                        do {
                            _ = try await store.rollbackToRevision(target.revision.revId)
                            await reloadRevisions()
                            onDismiss?()
                        } catch {
                            errorMessage = error.localizedDescription
                        }
                    }
                }
                Button(HolmKitL10n.pick(en: "Cancel", zhHans: "取消"), role: .cancel) {
                    rollbackCandidate = nil
                }
            } message: { _ in
                Text(
                    HolmKitL10n.pick(
                        en: "Holm verifies the target version in a sandbox first and appends a new current version. Existing records are never deleted.",
                        zhHans: "将在安全沙箱中先验证目标版本，并追加新的当前版本，现有业务记录一行不删。"
                    )
                )
            }
        }
        .tint(DesignTokens.Brand.pineAccent)
    }

    private func revisionCard(rev: RevisionInfo, displayVersion: Int64) -> some View {
        HStack(alignment: .center, spacing: DesignTokens.Spacing.md) {
            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: DesignTokens.Spacing.xs) {
                    Text("v\(displayVersion)")
                        .font(.headline.monospacedDigit())
                        .foregroundStyle(DesignTokens.Brand.inkPrimary)
                    if rev.isHead {
                        Text(HolmKitL10n.pick(en: "Current", zhHans: "当前版本"))
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(DesignTokens.Brand.pineMist, in: Capsule())
                            .foregroundStyle(DesignTokens.Brand.pineAccent)
                    }
                }
                Text(Self.localizedSummary(rev.summary, isEnglish: isEnglish))
                    .font(.subheadline)
                    .foregroundStyle(DesignTokens.Brand.inkPrimary)
                Text(Self.localizedTimestamp(createdAtMs: rev.createdAtMs, isEnglish: isEnglish))
                    .font(.caption)
                    .foregroundStyle(DesignTokens.Brand.inkSecondary)
            }

            Spacer(minLength: 8)

            if !rev.isHead {
                Button(HolmKitL10n.pick(en: "Restore", zhHans: "回滚至此版本")) {
                    rollbackCandidate = RollbackCandidate(revision: rev, displayVersion: displayVersion)
                }
                .buttonStyle(.bordered)
                .tint(DesignTokens.Brand.pineAccent)
                .controlSize(.small)
                .accessibilityLabel(
                    RevisionHistoryCopy.rollbackAccessibilityLabel(
                        summary: rev.summary,
                        schemaRev: displayVersion,
                        isEnglish: isEnglish
                    )
                )
            }
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 11)
        .background(DesignTokens.Brand.cardSurface, in: RoundedRectangle(cornerRadius: 10))
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .strokeBorder(
                    rev.isHead ? DesignTokens.Brand.pineAccent.opacity(0.32) : DesignTokens.Brand.hairlineBorder,
                    lineWidth: 1
                )
        )
    }

    /// Switches current active version to a lossless copy of the chosen fork revision and marks the fork resolved.
    private func selectSyncBranch(_ branchRevId: String) {
        Task {
            do {
                _ = try await store.rollbackToRevision(branchRevId)
                if let branch = syncCoordinator?.forkBranches.first(where: { $0.branchRevId == branchRevId }) {
                    try? await syncCoordinator?.resolveFork(branch)
                }
                await reloadRevisions()
                onDismiss?()
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    private func reloadRevisions() async {
        isLoading = true
        errorMessage = nil
        do {
            revisions = try await store.fetchRevisions()
        } catch {
            errorMessage = error.localizedDescription
        }
        isLoading = false
    }
}
