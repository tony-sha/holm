import SwiftUI

/// Minimal toolbar toggle button entering or leaving the lightweight "调整布局" mode.
public struct DirectLayoutToggleButton: View {
    @Bindable var state: DirectLayoutEditorState
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(state: DirectLayoutEditorState) {
        self.state = state
    }

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    public var body: some View {
        Button {
            HolmReducedMotion.perform(.easeInOut(duration: 0.16), reduceMotion: reduceMotion) {
                state.toggleEditing()
            }
        } label: {
            Label(
                state.isEditing
                    ? (isEnglish ? "Done" : "完成布局")
                    : (isEnglish ? "Adjust layout" : "调整布局"),
                systemImage: state.isEditing ? "checkmark" : "square.grid.2x2"
            )
        }
        .controlSize(.small)
    }
}

/// Custom segmented page-layout control.
///
/// `Picker(.segmented)` suppresses the setter when the tapped segment is the
/// already-selected tag. That made a legacy archetype island whose raw
/// `desktop_layout` is `single_column` impossible to re-assert Single: the
/// picker showed Single selected, tapping it fired nothing, and the
/// `layout_explicit` marker stayed false. This control dispatches
/// `setPageLayout` on EVERY concrete-mode tap, including re-tapping the
/// current mode, so the marker is always persisted.
///
/// The UI-only `.default` segment is shown for every archetype page, including
/// pages currently pinned to a concrete preset. Tapping it while
/// `layout_explicit` is set sends `resetPageLayout`, which clears the marker
/// and restores the authored archetype composition (Item111 F-LAYOUT-01).
public struct DirectLayoutModeSegmentedControl: View {
    @Bindable var state: DirectLayoutEditorState
    let islandId: String
    let viewId: String
    let engine: DirectLayoutEditingEngine

    public init(
        state: DirectLayoutEditorState,
        islandId: String,
        viewId: String = "home",
        engine: DirectLayoutEditingEngine
    ) {
        self.state = state
        self.islandId = islandId
        self.viewId = viewId
        self.engine = engine
    }

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    private var choices: [DirectLayoutModeChoice] {
        state.pageHasArchetype
            ? DirectLayoutModeChoice.allCases
            : [.singleColumn, .twoColumn, .split]
    }

    public var body: some View {
        HStack(spacing: 2) {
            ForEach(choices) { choice in
                let selected = state.layoutChoice == choice
                Button {
                    select(choice)
                } label: {
                    Text(choice.label(isEnglish: isEnglish))
                        .font(.caption2.weight(selected ? .bold : .medium))
                        .lineLimit(1)
                        .minimumScaleFactor(0.75)
                        .padding(.horizontal, 9)
                        .padding(.vertical, 5)
                        .background(
                            selected ? Color.accentColor.opacity(0.16) : Color.clear,
                            in: RoundedRectangle(cornerRadius: 6)
                        )
                        .foregroundStyle(selected ? Color.accentColor : Color.secondary)
                        .contentShape(RoundedRectangle(cornerRadius: 6))
                }
                .buttonStyle(.plain)
                .disabled(state.isApplying)
                .accessibilityLabel(choice.label(isEnglish: isEnglish))
                .accessibilityAddTraits(selected ? [.isSelected] : [])
            }
        }
        .padding(3)
        .background(Color.primary.opacity(0.06), in: RoundedRectangle(cornerRadius: 8))
        .frame(maxWidth: 264)
    }

    private func select(_ choice: DirectLayoutModeChoice) {
        if choice == .default {
            // Already on the authored archetype: nothing to persist.
            guard state.pageLayoutExplicit else { return }
            Task {
                await state.perform(
                    .resetPageLayout,
                    islandId: islandId,
                    viewId: viewId,
                    using: engine,
                    isEnglish: isEnglish
                )
            }
            return
        }
        guard let mode = choice.pageMode else {
            return
        }
        Task {
            await state.perform(
                .setPageLayout(mode),
                islandId: islandId,
                viewId: viewId,
                using: engine,
                isEnglish: isEnglish
            )
        }
    }
}

/// Compact page-level layout bar shown ONLY when `state.isEditing` is active.
/// In normal browse mode it renders `EmptyView()` with zero visual noise.
public struct DirectLayoutToolbarBar: View {
    @Bindable var state: DirectLayoutEditorState
    let islandId: String
    let viewId: String
    let engine: DirectLayoutEditingEngine
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        state: DirectLayoutEditorState,
        islandId: String,
        viewId: String = "home",
        engine: DirectLayoutEditingEngine
    ) {
        self.state = state
        self.islandId = islandId
        self.viewId = viewId
        self.engine = engine
    }

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    public var body: some View {
        if state.isEditing {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 12) {
                    Image(systemName: "slider.horizontal.3")
                        .foregroundStyle(.secondary)
                    Text(isEnglish ? "Layout mode · Instant changes" : "调整布局 · 即时生效，可 5 秒撤回")
                        .font(.caption.weight(.medium))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.tail)

                    Spacer()

                    DirectLayoutModeSegmentedControl(
                        state: state,
                        islandId: islandId,
                        viewId: viewId,
                        engine: engine
                    )
                    // Item 98: explicit Cancel exit. `fixedSize` protects the
                    // mode control from being compressed/truncated on narrow
                    // widths; the explanatory copy above absorbs the shrink.
                    .fixedSize(horizontal: true, vertical: false)

                    Divider()
                        .frame(height: 18)

                    Button {
                        state.exitEditing()
                    } label: {
                        Text(isEnglish ? "Cancel" : "取消")
                            .font(.caption.weight(.semibold))
                            .lineLimit(1)
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .frame(minWidth: 44, minHeight: 44)
                    .contentShape(Rectangle())
                    .accessibilityIdentifier("holm.layoutEditor.cancel")
                    // Rename sheet / delete dialog are modal; the disabled
                    // guard additionally guarantees the bar button cannot be
                    // activated through a presented prompt.
                    .disabled(!state.isCancelEnabled)
                }

                if let error = state.errorMessage {
                    HStack(spacing: 6) {
                        Image(systemName: "exclamationmark.triangle.fill")
                            .foregroundStyle(.orange)
                        Text(error)
                            .font(.caption)
                            .foregroundStyle(.primary)
                        Spacer()
                        Button(isEnglish ? "Dismiss" : "关闭") {
                            state.errorMessage = nil
                        }
                        .font(.caption)
                        .buttonStyle(.borderless)
                    }
                    .padding(8)
                    .background(Color.orange.opacity(0.12), in: RoundedRectangle(cornerRadius: 8))
                }
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 8)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 12))
            .transition(reduceMotion ? .opacity : .move(edge: .top).combined(with: .opacity))
            .sheet(item: $state.pendingRenameBlock) { block in
                DirectLayoutRenameSheet(
                    state: state,
                    block: block,
                    islandId: islandId,
                    viewId: viewId,
                    engine: engine
                )
            }
            .confirmationDialog(
                isEnglish ? "Remove this block?" : "确认移除该区块？",
                isPresented: Binding(
                    get: { state.pendingDeleteBlock != nil },
                    set: { if !$0 { state.pendingDeleteBlock = nil } }
                ),
                titleVisibility: .visible,
                presenting: state.pendingDeleteBlock
            ) { block in
                Button(isEnglish ? "Remove" : "移除", role: .destructive) {
                    Task {
                        await state.perform(
                            .removeNode(nodeId: block.id),
                            islandId: islandId,
                            viewId: viewId,
                            using: engine,
                            isEnglish: isEnglish
                        )
                    }
                }
                Button(isEnglish ? "Cancel" : "取消", role: .cancel) {
                    state.pendingDeleteBlock = nil
                }
            } message: { block in
                Text(
                    isEnglish
                        ? "\"\(block.displayTitle)\" will be removed. You can undo within 5 seconds or restore from History."
                        : "将移除「\(block.displayTitle)」，可在 5 秒内撤回或从版本历史恢复。原有记录和动作流程不会丢失。"
                )
            }
        }
    }
}

/// Lightweight inline `⋯` menu attached to a block strictly while `isEditing` is true.
/// Keeps browse mode 100% clean with zero borders, drag handles, or floating chrome.
public struct DirectLayoutBlockOverlay<Content: View>: View {
    @Bindable var state: DirectLayoutEditorState
    let block: DirectLayoutBlockInfo
    let islandId: String
    let viewId: String
    let engine: DirectLayoutEditingEngine
    @ViewBuilder let content: () -> Content

    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    public init(
        state: DirectLayoutEditorState,
        block: DirectLayoutBlockInfo,
        islandId: String,
        viewId: String = "home",
        engine: DirectLayoutEditingEngine,
        @ViewBuilder content: @escaping () -> Content
    ) {
        self.state = state
        self.block = block
        self.islandId = islandId
        self.viewId = viewId
        self.engine = engine
        self.content = content
    }

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    public var body: some View {
        content()
            .overlay(alignment: .topTrailing) {
                if state.isEditing {
                    blockMenu
                        .padding(6)
                        .transition(reduceMotion ? .opacity : .scale(scale: 0.92).combined(with: .opacity))
                }
            }
            .holmMotionAnimation(.easeOut(duration: 0.14), value: state.isEditing)
    }

    private var blockMenu: some View {
        Menu {
            DirectLayoutBlockMenuItems(
                state: state,
                block: block,
                islandId: islandId,
                viewId: viewId,
                engine: engine
            )
        } label: {
            Image(systemName: "ellipsis.circle.fill")
                .font(.title3)
                .symbolRenderingMode(.hierarchical)
                .padding(2)
                .background(.ultraThinMaterial, in: Circle())
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .accessibilityLabel(isEnglish ? "Adjust \(block.displayTitle)" : "调整\(block.displayTitle)")
    }
}

/// The concrete menu items of a block's `⋯` menu, extracted so hosts and
/// deterministic screenshot tests can render the open-menu content without
/// presenting a system popover.
public struct DirectLayoutBlockMenuItems: View {
    @Bindable var state: DirectLayoutEditorState
    public let block: DirectLayoutBlockInfo
    public let islandId: String
    public let viewId: String
    public let engine: DirectLayoutEditingEngine

    public init(
        state: DirectLayoutEditorState,
        block: DirectLayoutBlockInfo,
        islandId: String,
        viewId: String = "home",
        engine: DirectLayoutEditingEngine
    ) {
        self.state = state
        self.block = block
        self.islandId = islandId
        self.viewId = viewId
        self.engine = engine
    }

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    /// Column placement is rejected by the Rust engine in single-column mode,
    /// so the submenu is only offered when the EFFECTIVE branch is the
    /// dual/split planner segments (explicit dual/split, or an archetype-less
    /// dual/split page). It stays hidden for the Default archetype composition
    /// and for a plain single stack.
    /// Internal (not private) so the gating rule has a deterministic unit test.
    var columnPlacementEnabled: Bool {
        block.isTopLevelPageChild && state.columnPlacementAllowed
    }

    public var body: some View {
        if block.canMoveUp {
            Button {
                trigger(.moveUp(nodeId: block.id))
            } label: {
                Label(isEnglish ? "Move up" : "上移", systemImage: "arrow.up")
            }
        }
        if block.canMoveDown {
            Button {
                trigger(.moveDown(nodeId: block.id))
            } label: {
                Label(isEnglish ? "Move down" : "下移", systemImage: "arrow.down")
            }
        }

        if columnPlacementEnabled {
            Menu {
                ForEach(LayoutColumnPlacement.allCases) { placement in
                    Button {
                        trigger(.setNodeColumn(nodeId: block.id, column: placement))
                    } label: {
                        if block.currentColumn == placement {
                            Label(placement.label(isEnglish: isEnglish), systemImage: "checkmark")
                        } else {
                            Text(placement.label(isEnglish: isEnglish))
                        }
                    }
                }
            } label: {
                Label(isEnglish ? "Column placement" : "分栏位置", systemImage: "rectangle.split.2x1")
            }
        }

        if block.supportsRename {
            Button {
                state.beginRename(block)
            } label: {
                Label(isEnglish ? "Rename" : "重命名", systemImage: "pencil")
            }
        }

        if block.supportsGridColumns {
            Menu {
                ForEach(DirectLayoutEditorConstants.supportedGridColumnCounts, id: \.self) { count in
                    Button {
                        trigger(.setGridColumns(nodeId: block.id, columns: count))
                    } label: {
                        let label = isEnglish ? "\(count) columns" : "\(count) 列"
                        if block.currentGridColumns == count {
                            Label(label, systemImage: "checkmark")
                        } else {
                            Text(label)
                        }
                    }
                }
            } label: {
                Label(isEnglish ? "Columns" : "列数", systemImage: "square.grid.3x2")
            }
        }

        if block.supportsChartType {
            Menu {
                ForEach(LayoutChartKind.allCases) { kind in
                    Button {
                        trigger(.setChartType(nodeId: block.id, chartType: kind))
                    } label: {
                        if block.currentChartType == kind {
                            Label(kind.label(isEnglish: isEnglish), systemImage: "checkmark")
                        } else {
                            Text(kind.label(isEnglish: isEnglish))
                        }
                    }
                }
            } label: {
                Label(isEnglish ? "Chart style" : "图表形态", systemImage: "chart.bar")
            }
        }

        Divider()

        Button(role: .destructive) {
            state.requestDelete(block, isEnglish: isEnglish)
        } label: {
            Label(isEnglish ? "Remove block" : "移除区块", systemImage: "trash")
        }
    }

    private func trigger(_ action: DirectLayoutTweakAction) {
        Task {
            await state.perform(
                action,
                islandId: islandId,
                viewId: viewId,
                using: engine,
                isEnglish: isEnglish
            )
        }
    }
}

private struct DirectLayoutRenameSheet: View {
    @Bindable var state: DirectLayoutEditorState
    let block: DirectLayoutBlockInfo
    let islandId: String
    let viewId: String
    let engine: DirectLayoutEditingEngine
    @Environment(\.dismiss) private var dismiss

    @State private var localError: String?

    private var isEnglish: Bool { HolmKitL10n.isEnglish() }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField(
                        isEnglish ? "Block title" : "区块标题",
                        text: $state.renameDraft
                    )
                    if let localError {
                        Text(localError)
                            .font(.caption)
                            .foregroundStyle(.red)
                    }
                } footer: {
                    Text(
                        isEnglish
                            ? "Up to \(DirectLayoutEditorConstants.maxBlockTitleChars) characters."
                            : "最多 \(DirectLayoutEditorConstants.maxBlockTitleChars) 个字符。"
                    )
                }
            }
            .navigationTitle(isEnglish ? "Rename block" : "重命名区块")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(isEnglish ? "Cancel" : "取消") {
                        state.pendingRenameBlock = nil
                        dismiss()
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button(isEnglish ? "Save" : "保存") {
                        switch DirectLayoutEditorState.validateTitle(state.renameDraft, isEnglish: isEnglish) {
                        case let .success(cleanTitle):
                            localError = nil
                            Task {
                                let ok = await state.perform(
                                    .renameNode(nodeId: block.id, newTitle: cleanTitle),
                                    islandId: islandId,
                                    viewId: viewId,
                                    using: engine,
                                    isEnglish: isEnglish
                                )
                                if ok {
                                    state.pendingRenameBlock = nil
                                    dismiss()
                                } else {
                                    localError = state.errorMessage
                                }
                            }
                        case let .failure(msg):
                            localError = msg.text
                        }
                    }
                    .disabled(state.isApplying)
                }
            }
        }
        #if os(macOS)
        .frame(minWidth: 360, minHeight: 180)
        #endif
    }
}
