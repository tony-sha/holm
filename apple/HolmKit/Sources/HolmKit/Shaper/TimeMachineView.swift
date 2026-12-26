import SwiftUI

/// Immutable revision timeline enabling lossless Time Machine rollback (via Gate 2 + Gate 3).
public struct TimeMachineView: View {
    @Bindable public var store: IslandStore
    public let onDismiss: (() -> Void)?
    /// When set, concurrent-fork / quarantined revision branches from E2EE sync are listed above the history.
    public let syncCoordinator: SyncCoordinator?

    @State private var revisions: [RevisionInfo] = []
    @State private var isLoading: Bool = true
    @State private var errorMessage: String?
    @State private var rollbackCandidate: RevisionInfo?
    @State private var viewMode: Int = 0
    public let onForkedIsland: (@Sendable (String) async -> Void)?
    /// Effective UI language for display-only copy mapping.
    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    public init(
        store: IslandStore,
        syncCoordinator: SyncCoordinator? = nil,
        onForkedIsland: (@Sendable (String) async -> Void)? = nil,
        onDismiss: (() -> Void)? = nil
    ) {
        self.store = store
        self.syncCoordinator = syncCoordinator
        self.onForkedIsland = onForkedIsland
        self.onDismiss = onDismiss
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
                    Text(HolmKitL10n.isEnglish() ? "History" : "版本列表").tag(0)
                    Text(HolmKitL10n.isEnglish() ? "Growth Timeline" : "成长年轮").tag(1)
                }
                .pickerStyle(.segmented)
                .padding(.horizontal, DesignTokens.Spacing.md)
                .padding(.vertical, DesignTokens.Spacing.xs)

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
                    ProgressView("加载版本历史...")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let errorMessage {
                    ContentUnavailableView(
                        "加载失败",
                        systemImage: "exclamationmark.triangle",
                        description: Text(errorMessage)
                    )
                } else if revisions.isEmpty, !hasSyncBranches {
                    ContentUnavailableView(
                        "暂无历史版本",
                        systemImage: "clock.arrow.circlepath",
                        description: Text("当前小岛尚无版本记录。")
                    )
                } else {
                    List {
                        if let syncCoordinator {
                            TimeMachineSyncBranchesSection(
                                coordinator: syncCoordinator,
                                islandId: store.currentIslandId,
                                onSelectBranchToRollback: { branchRevId in
                                    selectSyncBranch(branchRevId)
                                }
                            )
                        }

                        ForEach(revisions) { rev in
                            HStack(alignment: .top, spacing: DesignTokens.Spacing.md) {
                                VStack(alignment: .leading, spacing: 4) {
                                    HStack(spacing: DesignTokens.Spacing.xs) {
                                        Text("v\(rev.schemaRev)")
                                            .font(.headline.monospacedDigit())
                                        if rev.isHead {
                                            Text("当前 HEAD")
                                                .font(.caption2.weight(.semibold))
                                                .padding(.horizontal, 6)
                                                .padding(.vertical, 2)
                                                .background(Color.green.opacity(0.16), in: Capsule())
                                                .foregroundStyle(.green)
                                        }
                                    }
                                    Text(RevisionHistoryCopy.summary(rev.summary, isEnglish: isEnglish))
                                        .font(.subheadline)
                                    Text(RevisionHistoryCopy.timestampText(createdAtMs: rev.createdAtMs, isEnglish: isEnglish))
                                        .font(.caption)
                                        .foregroundStyle(.secondary)
                                }

                                Spacer()

                                if !rev.isHead {
                                    Button(isEnglish ? "Roll back" : "回滚至此版本") {
                                        rollbackCandidate = rev
                                    }
                                    .buttonStyle(.bordered)
                                    .controlSize(.small)
                                    .accessibilityLabel(
                                        RevisionHistoryCopy.rollbackAccessibilityLabel(
                                            summary: rev.summary,
                                            schemaRev: rev.schemaRev,
                                            isEnglish: isEnglish
                                        )
                                    )
                                }
                            }
                            .padding(.vertical, 4)
                        }
                    }
                }
            }
            .navigationTitle(HolmKitL10n.isEnglish() ? "Version History" : "版本历史")
            .toolbar {
                if let onDismiss {
                    ToolbarItem(placement: .cancellationAction) {
                        Button("完成") {
                            onDismiss()
                        }
                    }
                }
            }
            .task {
                await reloadRevisions()
            }
            .confirmationDialog(
                isEnglish ? "Confirm lossless rollback?" : "确认无损回滚？",
                isPresented: Binding(
                    get: { rollbackCandidate != nil },
                    set: { if !$0 { rollbackCandidate = nil } }
                ),
                titleVisibility: .visible,
                presenting: rollbackCandidate
            ) { target in
                Button(RevisionHistoryCopy.rollbackActionLabel(schemaRev: target.schemaRev, isEnglish: isEnglish)) {
                    Task {
                        do {
                            _ = try await store.rollbackToRevision(target.revId)
                            await reloadRevisions()
                            onDismiss?()
                        } catch {
                            errorMessage = error.localizedDescription
                        }
                    }
                }
                Button(isEnglish ? "Cancel" : "取消", role: .cancel) {
                    rollbackCandidate = nil
                }
            } message: { target in
                Text(
                    isEnglish
                        ? "A shadow dry run verifies the rollback and appends a new HEAD revision. Existing records are never deleted."
                        : "将通过 Shadow Dry-Run 验证并追加新的 HEAD 版本，现有业务记录一行不删。"
                )
            }
                }
            }
        }
    }

    /// "切换到此分支": HEAD becomes a lossless copy of the chosen fork revision, then the fork is marked resolved.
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
