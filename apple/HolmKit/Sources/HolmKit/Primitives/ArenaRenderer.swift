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
    /// Ephemeral Cross-Filter state scoped strictly to this view tree (zero SQLite writes).
    @State private var crossFilterStore = HolmCrossFilterStore()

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
        .onChange(of: store.currentIslandId) { _, _ in
            crossFilterStore.clearAll()
        }
        .environment(\.holmCrossFilterStore, crossFilterStore)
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
            .holmNodeStyle(node.nodeStyle)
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
        case let .heatmapGrid(props, onDayTap):
            HolmHeatmapGridView(
                props: props,
                crossFilter: node.crossFilter,
                onDayTap: onDayTap.map { binding in
                    { @MainActor cell in
                        guard !context.isPreviewMode else { return }
                        var args = binding.args
                        args["date"] = .text(cell.dateIso)
                        Task {
                            await context.store.triggerAction(
                                ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                                overrideViewId: context.viewId
                            )
                        }
                    }
                }
            )
        case let .liveTimer(props, onComplete):
            HolmLiveTimerView(
                props: props,
                onComplete: onComplete.map { binding in
                    { @MainActor elapsedSeconds in
                        guard !context.isPreviewMode else { return }
                        var args = binding.args
                        args["elapsed_seconds"] = .int(Int64(elapsedSeconds))
                        Task {
                            await context.store.triggerAction(
                                ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                                overrideViewId: context.viewId
                            )
                        }
                    }
                }
            )
        case let .timeline(props):
            let cache = context.store.localMediaCache
            HolmTimelineView(
                props: props,
                thumbnailLoader: cache.map { c in { id in c.loadThumbnailData(attachmentId: id) } },
                fullImageLoader: cache.map { c in { id in c.loadFullImageData(attachmentId: id) } }
            )
        case let .coverShelf(props):
            let cache = context.store.localMediaCache
            HolmCoverShelfView(
                columns: props.columns,
                tone: props.tone,
                items: props.items,
                context: context,
                coverImageProvider: cache.map { c in { @Sendable id in c.loadThumbnailImage(attachmentId: id) } }
            )
        case let .kanbanBoard(props):
            HolmKanbanBoardView(
                columns: props.columns,
                items: props.items,
                tone: props.tone,
                onMove: props.onMove,
                groupField: props.groupField,
                context: context
            )
        case let .quadrantBoard(props):
            HolmQuadrantBoardView(
                label: props.label,
                quadrantLabels: props.quadrantLabels,
                tone: props.tone,
                points: props.points,
                context: context,
                crossFilter: node.crossFilter
            )
        case let .stampGrid(props, onStamp):
            HolmStampGridView(
                props: props,
                accentColor: context.accentColor,
                isPreviewMode: context.isPreviewMode,
                onStamp: onStamp.map { binding in
                    { cell in
                        var args = binding.args
                        args["date"] = .text(cell.dateIso)
                        Task {
                            await context.store.triggerAction(
                                ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                                overrideViewId: context.viewId
                            )
                        }
                    }
                }
            )
        case let .randomPicker(props, onPick):
            HolmRandomPickerView(
                props: props,
                accentColor: context.accentColor,
                isPreviewMode: context.isPreviewMode,
                onPick: onPick.map { binding in
                    { candidate in
                        var args = binding.args
                        args["choice"] = .text(candidate.value)
                        args["choice_label"] = .text(candidate.label)
                        Task {
                            await context.store.triggerAction(
                                ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                                overrideViewId: context.viewId
                            )
                        }
                    }
                }
            )
        case let .mediaGallery(props, onAdd):
            let cache = context.store.localMediaCache
            HolmMediaGalleryView(
                props: props,
                accentColor: context.accentColor,
                isPreviewMode: context.isPreviewMode,
                thumbnailLoader: cache.map { c in { id in c.loadThumbnailData(attachmentId: id) } },
                fullImageLoader: cache.map { c in { id in c.loadFullImageData(attachmentId: id) } },
                onAddPhoto: onAdd.map { binding in
                    {
                        Task {
                            await context.store.triggerAction(
                                binding,
                                overrideViewId: context.viewId
                            )
                        }
                    }
                }
            )
        case let .imagePinboard(props):
            let cache = context.store.localMediaCache
            HolmImagePinboardView(
                props: props,
                accentColor: context.accentColor,
                isPreviewMode: context.isPreviewMode,
                imageLoader: cache.map { c in { id in c.loadFullImageData(attachmentId: id) ?? c.loadThumbnailData(attachmentId: id) } },
                onPinTap: { pin in
                    guard !context.isPreviewMode, let binding = pin.onTap else { return }
                    var args = binding.args
                    if args["record_id"] == nil && !pin.recordId.isEmpty {
                        args["record_id"] = .text(pin.recordId)
                    }
                    Task {
                        await context.store.triggerAction(
                            ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                            overrideViewId: context.viewId
                        )
                    }
                },
                onPinAdd: props.onPinAdd.map { binding in
                    { xNorm, yNorm in
                        guard !context.isPreviewMode else { return }
                        var args = binding.args
                        args["x"] = .float(xNorm)
                        args["y"] = .float(yNorm)
                        Task {
                            await context.store.triggerAction(
                                ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                                overrideViewId: context.viewId
                            )
                        }
                    }
                }
            )
        case let .filmstrip(props):
            let cache = context.store.localMediaCache
            HolmFilmstripView(
                props: props,
                accentColor: context.accentColor,
                isPreviewMode: context.isPreviewMode,
                thumbnailLoader: cache.map { c in { id in c.loadThumbnailData(attachmentId: id) } },
                fullImageLoader: cache.map { c in { id in c.loadFullImageData(attachmentId: id) } },
                onTapItem: { item in
                    guard !context.isPreviewMode, let binding = item.onTap else { return }
                    var args = binding.args
                    if args["record_id"] == nil && !item.recordId.isEmpty {
                        args["record_id"] = .text(item.recordId)
                    }
                    Task {
                        await context.store.triggerAction(
                            ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                            overrideViewId: context.viewId
                        )
                    }
                }
            )
        case let .compareSlider(props):
            let cache = context.store.localMediaCache
            HolmCompareSliderView(
                props: props,
                accentColor: context.accentColor,
                isPreviewMode: context.isPreviewMode,
                imageLoader: cache.map { c in { id in c.loadFullImageData(attachmentId: id) ?? c.loadThumbnailData(attachmentId: id) } }
            )
        case let .tactileDial(props, onChange):
            let stateValue: Double? = {
                guard let key = props.stateKey, let val = context.store.viewState[key] else {
                    return nil
                }
                switch val {
                case let .float(d): return d
                case let .int(i): return Double(i)
                default: return nil
                }
            }()
            HolmTactileDialView(
                props: props,
                accentColor: context.accentColor,
                isPreviewMode: context.isPreviewMode,
                externalValue: stateValue,
                onChange: { newValue in
                    guard !context.isPreviewMode else { return }
                    if let key = props.stateKey {
                        Task {
                            await context.store.updateState(
                                key: key,
                                value: .float(newValue),
                                viewId: context.viewId
                            )
                        }
                    }
                    if let binding = onChange {
                        var args = binding.args
                        args["value"] = .float(newValue)
                        Task {
                            await context.store.triggerAction(
                                ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                                overrideViewId: context.viewId
                            )
                        }
                    }
                }
            )
        case let .layoutFrame(props):
            HolmLayoutFrameView(node: node, props: props, context: context)
        case let .visualPlot(props, onSelect):
            HolmVisualPlotView(
                props: props,
                crossFilter: node.crossFilter,
                onSelectPoint: onSelect.map { binding in
                    { @MainActor idx, pt in
                        guard !context.isPreviewMode else { return }
                        var args = binding.args
                        args["index"] = .int(Int64(idx))
                        args["x"] = .text(pt.x)
                        args["y"] = .float(pt.y)
                        Task {
                            await context.store.triggerAction(
                                ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                                overrideViewId: context.viewId
                            )
                        }
                    }
                }
            )
        case let .pebbleJar(props, onPebbleTap):
            if let builder = HolmLivingPrimitiveDelegates.pebbleJarBuilder {
                builder(props, onPebbleTap, context)
            } else {
                PebbleJarView(
                    props: props,
                    accentColor: context.accentColor,
                    onPebbleTap: onPebbleTap.map { binding in
                        { @MainActor pebble in
                            guard !context.isPreviewMode else { return }
                            var args = binding.args
                            args["record_id"] = .text(pebble.recordId)
                            Task {
                                await context.store.triggerAction(
                                    ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                                    overrideViewId: context.viewId
                                )
                            }
                        }
                    }
                )
            }
        case let .livingScene(props):
            if let builder = HolmLivingPrimitiveDelegates.livingSceneBuilder {
                builder(props, context)
            } else if props.sceneKind == "living_diorama" {
                LivingDioramaView(
                    props: props,
                    state: LivingDioramaState(),
                    accentColor: context.accentColor
                )
            } else {
                LiveVectorView(
                    props: props,
                    preset: .liquidCup,
                    value: 0.0,
                    maxValue: 100.0,
                    accentColor: context.accentColor
                )
            }
        case let .creativeCanvas(props, onSaveSketch, onMoveItem):
            if let builder = HolmLivingPrimitiveDelegates.creativeCanvasBuilder {
                builder(props, onSaveSketch, onMoveItem, context)
            } else if props.canvasKind == "native_sketch" {
                let cache = context.store.localMediaCache
                let baseImage = props.baseAttachmentId.flatMap { cache?.loadFullImageData(attachmentId: $0) }
                NativeSketchView(
                    props: props,
                    baseImageData: baseImage,
                    accentColor: context.accentColor,
                    onSave: onSaveSketch.map { binding in
                        { @MainActor _ in
                            guard !context.isPreviewMode else { return }
                            Task {
                                await context.store.triggerAction(
                                    ActionInvocation(actionId: binding.actionId, args: binding.args, confirm: binding.confirm),
                                    overrideViewId: context.viewId
                                )
                            }
                        }
                    }
                )
            } else {
                MoodboardView(
                    props: props,
                    accentColor: context.accentColor,
                    onMoveItem: onMoveItem.map { binding in
                        { @MainActor recordId, xNorm, yNorm in
                            guard !context.isPreviewMode else { return }
                            var args = binding.args
                            args["record_id"] = .text(recordId)
                            args["x"] = .float(xNorm)
                            args["y"] = .float(yNorm)
                            Task {
                                await context.store.triggerAction(
                                    ActionInvocation(actionId: binding.actionId, args: args, confirm: binding.confirm),
                                    overrideViewId: context.viewId
                                )
                            }
                        }
                    }
                )
            }
        }
    }
}

/// Optional delegation seam allowing tests or host overrides to replace WS-C's default wired
/// living primitive views (`PebbleJarView`, `LiveVectorView`, `LivingDioramaView`, `MoodboardView`, `NativeSketchView`).
public enum HolmLivingPrimitiveDelegates {
    @MainActor public static var pebbleJarBuilder: ((PebbleJarProps, ActionInvocation?, RenderContext) -> AnyView)?
    @MainActor public static var livingSceneBuilder: ((LivingSceneProps, RenderContext) -> AnyView)?
    @MainActor public static var creativeCanvasBuilder: ((CreativeCanvasProps, ActionInvocation?, ActionInvocation?, RenderContext) -> AnyView)?
}
