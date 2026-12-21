import SwiftUI

/// Top-level pure renderer for a `ResolvedArena`, wiring toast feedback and declarative `ConfirmSpec` dialogs.
public struct ArenaRootView: View {
    public let arena: ResolvedArena
    @Bindable public var store: IslandStore
    public let viewId: String
    public let accentColor: Color
    public let isPreviewMode: Bool
    /// When `true`, allows Point-to-Edit selection on a New Island (L3) Ghost Preview while keeping
    /// business mutations disabled. Defaults to `false` so legacy Ghost Previews stay inert.
    public let allowPointToEditInPreview: Bool
    public let isShortcutSuppressed: Bool
    public let onRequestAiModify: (@MainActor (_ irNodeId: String, _ suggestedPrompt: String?) -> Void)?
    public let onOpenBatchImport: (@MainActor () -> Void)?
    /// Shared Point-to-Edit state. `nil` (the default) keeps Ghost Preview and legacy call sites inert.
    public let pointToEdit: PointToEditController?

    public init(
        arena: ResolvedArena,
        store: IslandStore,
        viewId: String = "home",
        accentColor: Color = .accentColor,
        isPreviewMode: Bool = false,
        allowPointToEditInPreview: Bool = false,
        isShortcutSuppressed: Bool = false,
        onRequestAiModify: (@MainActor (_ irNodeId: String, _ suggestedPrompt: String?) -> Void)? = nil,
        onOpenBatchImport: (@MainActor () -> Void)? = nil,
        pointToEdit: PointToEditController? = nil
    ) {
        self.arena = arena
        self.store = store
        self.viewId = viewId
        self.accentColor = accentColor
        self.isPreviewMode = isPreviewMode
        self.allowPointToEditInPreview = allowPointToEditInPreview
        self.isShortcutSuppressed = isShortcutSuppressed
        self.onRequestAiModify = onRequestAiModify
        self.onOpenBatchImport = onOpenBatchImport
        self.pointToEdit = pointToEdit
    }

    /// Ghost preview disables selection unless explicitly enabled for a New Island (L3) preview;
    /// otherwise only the topmost container reacts.
    private var isSelectionMode: Bool {
        guard (!isPreviewMode || allowPointToEditInPreview), let pointToEdit else { return false }
        return pointToEdit.isActiveHost(viewId: viewId)
    }

    private var localizedArena: ResolvedArena {
        guard let islandId = store.currentIslandId else { return arena }
        return SeedLocalizationOverlay.localizedArena(arena, islandId: islandId)
    }

    private var context: RenderContext {
        RenderContext(
            arena: localizedArena,
            store: store,
            viewId: viewId,
            accentColor: accentColor,
            isPreviewMode: isPreviewMode,
            allowPointToEditInPreview: allowPointToEditInPreview,
            isShortcutSuppressed: isShortcutSuppressed,
            onRequestAiModify: onRequestAiModify,
            onOpenBatchImport: onOpenBatchImport,
            isSelectionMode: isSelectionMode
        )
    }

    private var confirmPresentedBinding: Binding<Bool> {
        Binding(
            get: { store.pendingConfirmation?.sourceViewId == viewId },
            set: { newValue in
                if !newValue, store.pendingConfirmation?.sourceViewId == viewId {
                    store.cancelPendingAction()
                }
            }
        )
    }

    private var activePendingConfirmation: PendingConfirmation? {
        guard let pending = store.pendingConfirmation, pending.sourceViewId == viewId else {
            return nil
        }
        return pending
    }

    public var body: some View {
        // The host is mounted unconditionally with a constant modifier chain, so toggling selection mode
        // never rebuilds the subtree (ScrollView offset, IME focus and form drafts survive).
        PointToEditHost(
            viewId: viewId,
            controller: (!isPreviewMode || allowPointToEditInPreview) ? pointToEdit : nil,
            accentColor: accentColor,
            isShortcutSuppressed: isShortcutSuppressed,
            onRequestAiModify: onRequestAiModify
        ) {
            arenaContent
        }
        .onChange(of: arena.snapshotSeq) { _, _ in
            reconcileSelection()
        }
    }

    private func reconcileSelection() {
        guard let pointToEdit, !isPreviewMode else { return }
        pointToEdit.reconcile(viewId: viewId, liveRenderIds: Set(arena.nodes.map(\.renderId)))
    }

    private var arenaContent: some View {
        ZStack(alignment: .bottom) {
            if let root = localizedArena.rootNode {
                ArenaNodeView(node: root, context: context)
            } else {
                ContentUnavailableView(
                    HolmKitL10n.isEnglish() ? "Empty View" : "空视图",
                    systemImage: "exclamationmark.triangle",
                    description: Text(
                        HolmKitL10n.isEnglish()
                            ? "The current snapshot contains no renderable root node."
                            : "当前快照未包含可渲染的根节点。"
                    )
                )
            }

            if let toast = store.activeToast {
                HStack(spacing: DesignTokens.Spacing.sm) {
                    Circle()
                        .fill(DesignTokens.toneColor(toast.tone, accent: accentColor))
                        .frame(width: 8, height: 8)
                    Text(toast.message)
                        .font(.subheadline.weight(.medium))
                        .lineLimit(1)
                    if let actionPayload = store.activeToastAction {
                        Divider()
                            .frame(height: 14)
                        Button(actionPayload.label) {
                            Task {
                                await store.performActiveToastAction()
                            }
                        }
                        .buttonStyle(.plain)
                        .font(.subheadline.weight(.semibold))
                        .foregroundStyle(accentColor)
                    }
                }
                .padding(.horizontal, DesignTokens.Spacing.lg)
                .padding(.vertical, DesignTokens.Spacing.sm)
                .background(.regularMaterial, in: Capsule())
                .shadow(color: .black.opacity(0.12), radius: 8, y: 4)
                .padding(.bottom, DesignTokens.Spacing.lg)
                .transition(.move(edge: .bottom).combined(with: .opacity))
            }
        }
        .animation(.snappy(duration: 0.22), value: store.activeToast)
        .confirmationDialog(
            activePendingConfirmation?.spec.title ?? "",
            isPresented: confirmPresentedBinding,
            titleVisibility: .visible,
            presenting: activePendingConfirmation
        ) { pending in
            Button(
                pending.spec.confirmLabel,
                role: pending.spec.isDestructive ? .destructive : nil
            ) {
                Task {
                    await store.confirmPendingAction()
                }
            }
            Button(pending.spec.cancelLabel, role: .cancel) {
                store.cancelPendingAction()
            }
        } message: { pending in
            Text(pending.spec.message)
        }
    }
}

/// Pure non-evaluating flat-arena node dispatcher. Every rendered view carries `.id(node.renderId)`
/// to prevent SwiftUI identity collisions across list rows while preserving `node.irNodeId` for Shaper.
public struct ArenaNodeView: View {
    public let node: FlatResolvedNode
    public let context: RenderContext

    public init(node: FlatResolvedNode, context: RenderContext) {
        self.node = node
        self.context = context
    }

    public var body: some View {
        renderedBody
            .holmSelectionAnchor(node: node, context: context)
            .id(node.renderId)
    }

    @ViewBuilder
    private var renderedBody: some View {
        switch node.kind {
        case let .page(props):
            HolmPageView(node: node, props: props, context: context)
        case let .section(props):
            HolmSectionView(node: node, props: props, context: context)
        case let .vStack(props):
            HolmVStackView(node: node, props: props, context: context)
        case let .hStack(props):
            HolmHStackView(node: node, props: props, context: context)
        case let .metricGrid(props):
            HolmMetricGridView(node: node, props: props, context: context)
        case let .metricCard(props):
            HolmMetricCardView(node: node, props: props, context: context)
        case let .chart(props):
            HolmChartView(node: node, props: props, context: context)
        case let .list(props):
            HolmListView(node: node, props: props, context: context)
        case let .recordRow(props):
            HolmRecordRowView(node: node, props: props, context: context)
        case let .emptyState(props):
            HolmEmptyStateView(props: props, context: context)
        case let .text(props):
            HolmTextView(props: props, context: context)
        case let .actionChips(props):
            HolmActionChipsView(node: node, props: props, context: context)
        case let .chipItem(props):
            HolmChipItemView(props: props, context: context)
        case let .button(props):
            HolmButtonView(props: props, context: context)
        case let .iconButton(props):
            HolmIconButtonView(props: props, context: context)
        case let .searchBar(props):
            HolmSearchBarView(renderId: node.renderId, props: props, context: context)
        case let .form(props):
            HolmFormView(node: node, props: props, context: context)
        case let .fieldInput(props):
            HolmFieldInputView(
                nodeId: node.irNodeId,
                renderId: node.renderId,
                props: props,
                formKey: FormDraftKey(viewId: context.viewId, formNodeId: "orphan"),
                context: context
            )
        case let .errorPlaceholder(props):
            if CrossIslandDegradationCode.isCrossIslandDegradation(props.code) {
                CrossIslandDegradedCardView(node: node, props: props, context: context)
            } else {
                HolmErrorPlaceholderView(node: node, props: props, context: context)
            }
        case let .progressBar(props):
            HolmProgressBarView(node: node, props: props, context: context)
        case let .segmentedControl(props):
            HolmSegmentedControlView(node: node, props: props, context: context)
        }
    }
}
