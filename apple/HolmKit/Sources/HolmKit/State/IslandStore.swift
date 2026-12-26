import Foundation
import Observation

public struct RouteDestination: Identifiable, Hashable, Sendable {
    public var id: String { "\(viewId)#\(params.description)" }
    public let viewId: String
    public let params: [String: HolmValue]

    public init(viewId: String, params: [String: HolmValue] = [:]) {
        self.viewId = viewId
        self.params = params
    }
}

public struct PendingConfirmation: Identifiable, Sendable, Equatable {
    public let id: UUID
    public let spec: ConfirmSpec
    public let invocation: ActionInvocation
    public let formKey: FormDraftKey?
    public let sourceViewId: String
    public let overrideParams: [String: HolmValue]?
    public let extraDraftDefaults: [String: HolmValue]
    public let excludedSystemFields: Set<String>

    public init(
        id: UUID = UUID(),
        spec: ConfirmSpec,
        invocation: ActionInvocation,
        formKey: FormDraftKey? = nil,
        sourceViewId: String = "home",
        overrideParams: [String: HolmValue]? = nil,
        extraDraftDefaults: [String: HolmValue] = [:],
        excludedSystemFields: Set<String> = []
    ) {
        self.id = id
        self.spec = spec
        self.invocation = invocation
        self.formKey = formKey
        self.sourceViewId = sourceViewId
        self.overrideParams = overrideParams
        self.extraDraftDefaults = extraDraftDefaults
        self.excludedSystemFields = excludedSystemFields
    }
}

public struct ToastActionPayload: Equatable, Sendable {
    public let id: UUID
    public let label: String
    public let action: @MainActor @Sendable () async -> Void

    public init(
        id: UUID = UUID(),
        label: String,
        action: @escaping @MainActor @Sendable () async -> Void
    ) {
        self.id = id
        self.label = label
        self.action = action
    }

    public static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.id == rhs.id && lhs.label == rhs.label
    }
}

public struct HapticEvent: Equatable, Sendable {
    public let nonce: UInt64
    public let style: HapticStyle

    public init(nonce: UInt64, style: HapticStyle) {
        self.nonce = nonce
        self.style = style
    }
}

/// Primary MainActor observable store coordinating island state, monotonic `snapshotSeq` gating,
/// 120ms debounced search updates, form drafts, declarative confirmation dialogs, and temporal refresh.
@Observable
@MainActor
public final class IslandStore {
    public private(set) var islands: [IslandSummary] = []
    public private(set) var currentIslandId: String?
    public private(set) var currentViewId: String = "home"
    public private(set) var routeParams: [String: HolmValue] = [:]

    public var navigationPath: [RouteDestination] = [] {
        didSet {
            let activeIds = Set(navigationPath.map(\.id))
            pushedArenas = pushedArenas.filter { activeIds.contains($0.key) }
        }
    }
    public private(set) var pushedArenas: [String: ResolvedArena] = [:]
    public var presentedSheet: RouteDestination?
    public private(set) var sheetArena: ResolvedArena?

    public private(set) var arena: ResolvedArena?
    public private(set) var viewState: [String: HolmValue] = [:]
    public private(set) var latestSnapshotSeq: UInt64?
    /// Optional local media cache backed by `<db_parent>/attachments/` for thumbnails and Lightbox.
    public var localMediaCache: LocalMediaCache?

    public var pendingConfirmation: PendingConfirmation?
    public var activeToast: ToastMessage? {
        didSet {
            if !isUpdatingToastInternally {
                activeToastAction = nil
                toastDismissTask?.cancel()
                if let toast = activeToast {
                    scheduleToastDismiss(after: .seconds(3.0), matching: toast)
                }
            }
        }
    }
    public private(set) var activeToastAction: ToastActionPayload?
    public private(set) var latestHaptic: HapticEvent?

    public private(set) var isLoading: Bool = false
    public private(set) var errorMessage: String?

    public let formDraftStore: FormDraftStore
    private let engine: HolmEngineService
    private let refreshDriver: TemporalRefreshDriver
    private let searchDebounceDuration: Duration

    private var searchDebounceTask: Task<Void, Never>?
    private var toastDismissTask: Task<Void, Never>?
    private var isUpdatingToastInternally: Bool = false
    private var hapticCounter: UInt64 = 0
    private var interactionDepth: Int = 0
    private var focusedRenderIds: Set<String> = []
    private var stateUpdateGeneration: UInt64 = 0
    /// IDs of confirmation requests already dispatched. Each `PendingConfirmation` gets a fresh
    /// `UUID` per staging, so remembering consumed ids makes one dialog's confirm idempotent
    /// against double-tap / re-entrant Tasks (Item113 E-DELETE-01).
    private var consumedConfirmationIDs: Set<UUID> = []

    /// Optional coordinator hook invoked after mutations, viewState changes, island switches, or rollbacks.
    public var onDidChangeIslandState: (@MainActor (_ islandId: String) -> Void)?
    public var onActionSucceeded: (@MainActor (_ islandId: String, _ actionId: String, _ args: [String: HolmValue]) -> Void)?
    /// Invoked after a form/action inserts a single record so coordinators can schedule follow-ups (e.g. Decision Journal check-ins).
    public var onFormRecordInserted: (@MainActor (_ islandId: String, _ entity: String, _ recordId: String, _ formDraft: [String: HolmValue]) -> Void)?
    /// Optional coordinator hook invoked after islands are reordered.
    public var onDidChangeIslandOrder: (@MainActor () -> Void)?

    /// Invoked (on the main actor) after any local write that must be replicated by E2EE sync
    /// (a mutating action or a Time Machine rollback). Wired to `SyncCoordinator.notifyLocalChange()`.
    public var onLocalMutated: (@MainActor () -> Void)?
    /// Invoked after a gesture or text-field interaction ends, so deferred sync hot-reloads can flush.
    public var onInteractionEnded: (@MainActor () -> Void)?
    /// Invoked when an action emits `ActionStep::NavigateIsland` (read-only cross-island jump).
    public var onCrossIslandNavigate: (@MainActor (_ target: CrossIslandNavigationTarget) -> Void)?
    /// Invoked when a cross-island write/dispatch step requires explicit user authorization.
    public var onCrossIslandGrantRequired: (@MainActor (_ request: CrossIslandGrantRequest) -> Void)?

    public init(
        engine: HolmEngineService,
        formDraftStore: FormDraftStore? = nil,
        refreshDriver: TemporalRefreshDriver? = nil,
        searchDebounceDuration: Duration = .milliseconds(120)
    ) {
        self.engine = engine
        self.formDraftStore = formDraftStore ?? FormDraftStore()
        self.refreshDriver = refreshDriver ?? TemporalRefreshDriver()
        self.searchDebounceDuration = searchDebounceDuration
    }

    public var isUserInteracting: Bool {
        interactionDepth > 0 || !focusedRenderIds.isEmpty
    }

    public var focusedInputCount: Int {
        focusedRenderIds.count
    }

    public var currentIslandSummary: IslandSummary? {
        guard let currentIslandId else { return nil }
        return islands.first { $0.islandId == currentIslandId }
    }

    public func beginGestureInteraction() {
        interactionDepth += 1
    }

    public func endGestureInteraction() {
        interactionDepth = max(0, interactionDepth - 1)
        onInteractionEnded?()
    }

    public func setInputFocused(_ focused: Bool, renderId: String) {
        if focused {
            focusedRenderIds.insert(renderId)
        } else {
            focusedRenderIds.remove(renderId)
            onInteractionEnded?()
        }
    }

    public func setInputFocused(_ focused: Bool) {
        setInputFocused(focused, renderId: "__legacy__")
    }

    // MARK: - Monotonic Snapshot Gate

    /// Applies an incoming `ResolvedArena` only if its `snapshotSeq` is strictly newer
    /// than the latest accepted sequence number, preventing out-of-order async overwrites.
    @discardableResult
    public func applySnapshotIfNewer(_ candidate: ResolvedArena) -> Bool {
        if let latest = latestSnapshotSeq, candidate.snapshotSeq <= latest {
            return false
        }
        latestSnapshotSeq = candidate.snapshotSeq
        arena = candidate
        syncRefreshPolicy(candidate.refreshPolicy)
        return true
    }

    // MARK: - Lifecycle & Navigation

    public func loadIslands(
        selectFirstIfNeeded: Bool = true,
        reconcileSelection: Bool = true
    ) async {
        isLoading = true
        errorMessage = nil
        defer { isLoading = false }

        do {
            let list = try await engine.listIslands()
            islands = list
            if selectFirstIfNeeded, currentIslandId == nil, let first = list.first {
                await selectIsland(first.islandId)
            } else if reconcileSelection,
                      let current = currentIslandId,
                      !list.contains(where: { $0.islandId == current }) {
                if let first = list.first {
                    await selectIsland(first.islandId)
                } else {
                    currentIslandId = nil
                    arena = nil
                }
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    public func selectIsland(_ islandId: String) async {
        searchDebounceTask?.cancel()
        currentIslandId = islandId
        currentViewId = "home"
        routeParams = [:]
        navigationPath = []
        pushedArenas = [:]
        presentedSheet = nil
        sheetArena = nil
        viewState = [:]
        pendingConfirmation = nil
        await reloadCurrentIsland()
        if self.currentIslandId == islandId {
            onDidChangeIslandState?(islandId)
        }
    }

    public func clearSelectionForEmptyIslands() {
        searchDebounceTask?.cancel()
        currentIslandId = nil
        currentViewId = "home"
        routeParams = [:]
        navigationPath = []
        pushedArenas = [:]
        presentedSheet = nil
        sheetArena = nil
        arena = nil
        viewState = [:]
        pendingConfirmation = nil
        errorMessage = nil
    }

    public func syncExternalViewState(_ nextViewState: [String: HolmValue]) {
        viewState = nextViewState
    }

    public func refreshIslandsSummaryOnly() async {
        do {
            let updatedIslands = try await engine.listIslands()
            islands = updatedIslands
        } catch {
            // Silent background refresh intentionally does not toggle isLoading or overwrite errorMessage.
        }
    }

    /// Reorders islands locally (optimistic) and persists via Phase-0 `reorderIslands` FFI.
    /// Rolls back cleanly if persistence fails.
    @discardableResult
    public func reorderIslands(orderedIslandIds: [String]) async -> Bool {
        let previous = islands
        let next = Self.applyIslandOrder(orderedIslandIds: orderedIslandIds, to: previous)
        guard next != previous else { return true }
        islands = next
        do {
            try await engine.reorderIslands(orderedIslandIds: next.map(\.islandId))
            onDidChangeIslandOrder?()
            return true
        } catch {
            islands = previous
            errorMessage = error.localizedDescription
            return false
        }
    }

    /// Moves islands from SwiftUI `.onMove` offsets and persists the resulting order.
    @discardableResult
    public func moveIslands(fromOffsets source: IndexSet, toOffset destination: Int) async -> Bool {
        guard !source.isEmpty else { return true }
        var reordered = islands
        let moving = source.sorted().compactMap { idx -> IslandSummary? in
            reordered.indices.contains(idx) ? reordered[idx] : nil
        }
        for idx in source.sorted(by: >) where reordered.indices.contains(idx) {
            reordered.remove(at: idx)
        }
        let adjustedDestination = max(
            0,
            min(destination - source.filter { $0 < destination }.count, reordered.count)
        )
        reordered.insert(contentsOf: moving, at: adjustedDestination)
        return await reorderIslands(orderedIslandIds: reordered.map(\.islandId))
    }

    /// Matches Rust `reorder_islands` semantics: requested existing IDs first, remaining in prior order.
    public static func applyIslandOrder(
        orderedIslandIds: [String],
        to current: [IslandSummary]
    ) -> [IslandSummary] {
        var remaining = Dictionary(uniqueKeysWithValues: current.map { ($0.islandId, $0) })
        var result: [IslandSummary] = []
        result.reserveCapacity(current.count)
        for id in orderedIslandIds {
            if let item = remaining.removeValue(forKey: id) {
                result.append(item)
            }
        }
        for item in current where remaining[item.islandId] != nil {
            result.append(item)
        }
        return result
    }

    /// Atomically persists a full-set record reorder for a `sortable` list (Item 99 A9).
    /// Returns `true` on success and reloads the current island; shows an error toast and returns `false` on failure.
    @discardableResult
    public func reorderRecords(
        entity: String,
        sortField: String,
        orderedRecordIds: [String],
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000)
    ) async -> Bool {
        guard let islandId = currentIslandId else { return false }
        do {
            let outcome = try await engine.reorderRecords(
                islandId: islandId,
                entity: entity,
                sortField: sortField,
                orderedRecordIds: orderedRecordIds,
                nowMs: nowMs
            )
            if outcome.mutated {
                notifyLocalMutated()
            }
            guard self.currentIslandId == islandId else { return true }
            await reloadCurrentIsland()
            if outcome.mutated {
                onDidChangeIslandState?(islandId)
            }
            if let toast = outcome.toast {
                showToast(toast, duration: .seconds(2.5))
            }
            if let haptic = outcome.haptic {
                emitHaptic(haptic)
            }
            return true
        } catch {
            if self.currentIslandId == islandId {
                showToast(ToastMessage(message: error.localizedDescription, tone: .critical))
            }
            return false
        }
    }

    /// Invokes Rust `extractSmartFormOffline` directly through the active engine client when no
    /// host `SmartFormFillHandler` is injected (e.g., standalone canvas or offline tests).
    public func extractSmartFormOffline(
        entity: String,
        currentValues: [String: HolmValue],
        rawText: String,
        nowMs: Int64 = Int64(Date().timeIntervalSince1970 * 1000),
        tzOffsetSecs: Int32 = Int32(TimeZone.current.secondsFromGMT())
    ) async -> SmartFormFillOutput? {
        guard let islandId = currentIslandId else { return nil }
        let currentJson = SmartFormFillOutput.encodeValuesJson(currentValues)
        guard let result = try? await engine.client.extractSmartFormOffline(
            islandId: islandId,
            entity: entity,
            currentValuesJson: currentJson,
            rawText: rawText,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        ) else {
            return nil
        }
        return SmartFormFillOutput.decode(from: result)
    }

    /// Strips engine-managed system fields (e.g., `order_idx`, `created_at`, `updated_at`) from a form draft
    /// prior to submission so edit forms can never clobber freshly reordered or server-managed values.
    public static func sanitizedFormDraft(
        _ draft: [String: HolmValue],
        systemFields: Set<String>
    ) -> [String: HolmValue] {
        guard !systemFields.isEmpty else { return draft }
        return draft.filter { !systemFields.contains($0.key) }
    }

    public func arena(for destination: RouteDestination) -> ResolvedArena? {
        pushedArenas[destination.id]
    }

    private func effectiveEngineViewState(for islandId: String) -> [String: HolmValue] {
        guard SeedLocalizationOverlay.isBuiltInSeed(islandId),
              HolmKitL10n.isEnglish() else {
            return viewState
        }
        var mapped = viewState
        for (key, value) in viewState {
            if case let .text(raw) = value {
                let canonical = SeedLocalizationOverlay.mapSearchQueryForSeed(
                    islandId: islandId,
                    rawQuery: raw
                )
                if canonical != raw {
                    mapped[key] = .text(canonical)
                }
            }
        }
        return mapped
    }

    public func reloadCurrentIsland() async {
        guard let islandId = currentIslandId else { return }
        isLoading = arena == nil
        errorMessage = nil
        defer { isLoading = false }

        do {
            let snapshot = try await engine.loadIslandSnapshot(
                islandId: islandId,
                viewId: currentViewId,
                params: routeParams,
                viewState: effectiveEngineViewState(for: islandId)
            )
            guard self.currentIslandId == islandId else { return }
            _ = applySnapshotIfNewer(snapshot)
            let updatedIslands = try await engine.listIslands()
            guard self.currentIslandId == islandId else { return }
            islands = updatedIslands
        } catch {
            if self.currentIslandId == islandId {
                // Item118 N1: a failed island-switch/reload must not leave the
                // previous island arena/canvas mounted while the sidebar already
                // highlights `islandId` (sidebar A / center B split-brain). Drop
                // the stale arena and its seq gate; the error banner remains.
                arena = nil
                latestSnapshotSeq = nil
                errorMessage = error.localizedDescription
            }
        }
    }

    public func loadSheetView(_ destination: RouteDestination) async {
        guard let islandId = currentIslandId else { return }
        presentedSheet = destination
        do {
            let loaded = try await engine.loadIslandSnapshot(
                islandId: islandId,
                viewId: destination.viewId,
                params: destination.params,
                viewState: effectiveEngineViewState(for: islandId)
            )
            guard self.currentIslandId == islandId, self.presentedSheet == destination else { return }
            sheetArena = loaded
        } catch {
            if self.currentIslandId == islandId {
                errorMessage = error.localizedDescription
            }
        }
    }

    public func dismissSheet() {
        presentedSheet = nil
        sheetArena = nil
    }

    /// Refreshes every pushed sub-view arena (`pushedArenas[dest.id]`) and the presented sheet after a
    /// remote sync changed the island. Views that no longer exist in the new head schema are pruned:
    /// the navigation stack is truncated at the first removed destination and a removed sheet is dismissed.
    public func reloadPushedAndSheetArenas() async {
        guard let islandId = currentIslandId else { return }

        let destinations = navigationPath
        var refreshed: [String: ResolvedArena] = [:]
        var firstRemovedIndex: Int?
        for (index, destination) in destinations.enumerated() {
            do {
                refreshed[destination.id] = try await engine.loadIslandSnapshot(
                    islandId: islandId,
                    viewId: destination.viewId,
                    params: destination.params,
                    viewState: viewState
                )
            } catch HolmEngineError.viewNotFound {
                firstRemovedIndex = index
                break
            } catch {
                // Transient failure: keep the stale arena rather than tearing down navigation.
                continue
            }
        }

        var sheetRefreshed: ResolvedArena?
        var sheetRemoved = false
        let sheetDestination = presentedSheet
        if let sheetDestination {
            do {
                sheetRefreshed = try await engine.loadIslandSnapshot(
                    islandId: islandId,
                    viewId: sheetDestination.viewId,
                    params: sheetDestination.params,
                    viewState: viewState
                )
            } catch HolmEngineError.viewNotFound {
                sheetRemoved = true
            } catch {
                // keep stale sheet arena
            }
        }

        guard self.currentIslandId == islandId else { return }

        // Apply refreshed arenas only for destinations still on the stack.
        let activeIds = Set(navigationPath.map(\.id))
        for (id, arena) in refreshed where activeIds.contains(id) {
            pushedArenas[id] = arena
        }
        if let firstRemovedIndex, destinations.indices.contains(firstRemovedIndex) {
            let removedIds = Set(destinations[firstRemovedIndex...].map(\.id))
            if let cutoff = navigationPath.firstIndex(where: { removedIds.contains($0.id) }) {
                navigationPath.removeSubrange(cutoff...)
            }
            activeToast = ToastMessage(message: "当前页面已在远端新版中移除", tone: .warning)
        }

        if let sheetDestination, presentedSheet == sheetDestination {
            if sheetRemoved {
                dismissSheet()
                activeToast = ToastMessage(message: "当前表单视图已在远端新版中移除", tone: .warning)
            } else if let sheetRefreshed {
                sheetArena = sheetRefreshed
            }
        }
    }

    // MARK: - Search Debounce (120ms, IME-safe)

    /// Schedules a debounced view-state update (default 120ms). Repeated keystrokes cancel
    /// prior pending tasks so only the settled query reaches Rust.
    @discardableResult
    public func scheduleSearchUpdate(stateKey: String, query: String, viewId: String? = nil) -> Task<Void, Never> {
        searchDebounceTask?.cancel()
        let duration = searchDebounceDuration
        let task = Task { @MainActor [weak self] in
            do {
                try await Task.sleep(for: duration)
                try Task.checkCancellation()
                guard let self else { return }
                await self.updateState(key: stateKey, value: .text(query), viewId: viewId)
            } catch {
                // Cancelled due to newer keystroke
            }
        }
        searchDebounceTask = task
        return task
    }

    public func updateState(key: String, value: HolmValue, viewId: String? = nil) async {
        viewState[key] = value
        stateUpdateGeneration &+= 1
        let generation = stateUpdateGeneration
        guard let islandId = currentIslandId else { return }
        let targetViewId = viewId ?? currentViewId
        let sheet = presentedSheet.flatMap { $0.viewId == targetViewId ? $0 : nil }
        let pushed = navigationPath.last { $0.viewId == targetViewId }
        let params = sheet?.params ?? pushed?.params ?? routeParams
        do {
            let snapshot = try await engine.loadIslandSnapshot(
                islandId: islandId,
                viewId: targetViewId,
                params: params,
                viewState: effectiveEngineViewState(for: islandId)
            )
            guard self.currentIslandId == islandId, generation == stateUpdateGeneration else { return }
            if let sheet {
                guard presentedSheet == sheet else { return }
                if snapshot.snapshotSeq > (sheetArena?.snapshotSeq ?? 0) {
                    sheetArena = snapshot
                }
            } else if let pushed {
                guard navigationPath.contains(pushed) else { return }
                if snapshot.snapshotSeq > (pushedArenas[pushed.id]?.snapshotSeq ?? 0) {
                    pushedArenas[pushed.id] = snapshot
                }
            } else if targetViewId == currentViewId {
                _ = applySnapshotIfNewer(snapshot)
            }
            onDidChangeIslandState?(islandId)
        } catch {
            if self.currentIslandId == islandId {
                errorMessage = error.localizedDescription
            }
        }
    }

    // MARK: - Action Execution & Confirm Gate

    /// Triggers an `ActionInvocation`. If `confirm` is declared, stages `pendingConfirmation`
    /// for `.confirmationDialog` on the originating `viewId` and waits for user approval before calling `executeAction`.
    public func triggerAction(
        _ invocation: ActionInvocation,
        formKey: FormDraftKey? = nil,
        overrideViewId: String? = nil,
        overrideParams: [String: HolmValue]? = nil,
        extraDraftDefaults: [String: HolmValue] = [:],
        excludedSystemFields: Set<String> = []
    ) async {
        let sourceViewId = overrideViewId ?? currentViewId
        let effectiveOverrideParams = overrideParams ?? (
            sourceViewId == presentedSheet?.viewId ? presentedSheet?.params : nil
        )
        if let spec = invocation.confirm {
            pendingConfirmation = PendingConfirmation(
                spec: spec,
                invocation: invocation,
                formKey: formKey,
                sourceViewId: sourceViewId,
                overrideParams: effectiveOverrideParams,
                extraDraftDefaults: extraDraftDefaults,
                excludedSystemFields: excludedSystemFields
            )
            return
        }
        await performAction(
            invocation,
            formKey: formKey,
            overrideViewId: overrideViewId,
            overrideParams: effectiveOverrideParams,
            extraDraftDefaults: extraDraftDefaults,
            excludedSystemFields: excludedSystemFields
        )
    }

    public func confirmPendingAction() async {
        guard let pending = pendingConfirmation else { return }
        await confirmPendingAction(pending)
    }

    /// Confirms a specific staged request captured from the dialog's `presenting` value.
    ///
    /// The SwiftUI `confirmationDialog` dismiss binding writes `isPresented = false` and the
    /// custom binding forwards that to `cancelPendingAction()` (nilling `pendingConfirmation`)
    /// before the confirm button's `Task` runs. Re-reading `pendingConfirmation` inside that
    /// Task therefore races to nil and silently no-ops (Item113 E-DELETE-01: delete dialog
    /// appeared but the record was never deleted). Callers MUST pass the value they captured
    /// in the dialog action closure; execution does not depend on the live store property.
    public func confirmPendingAction(_ pending: PendingConfirmation) async {
        if consumedConfirmationIDs.contains(pending.id) { return }
        consumedConfirmationIDs.insert(pending.id)

        // Only clear the live staging slot when it still points at this same request; a newer
        // confirmation must not be dropped by a stale confirm Task.
        if pendingConfirmation?.id == pending.id {
            pendingConfirmation = nil
        }
        let overrideView: String? = pending.sourceViewId == currentViewId ? nil : pending.sourceViewId
        await performAction(
            pending.invocation,
            formKey: pending.formKey,
            overrideViewId: overrideView,
            overrideParams: pending.overrideParams,
            extraDraftDefaults: pending.extraDraftDefaults,
            excludedSystemFields: pending.excludedSystemFields
        )
    }

    public func cancelPendingAction() {
        pendingConfirmation = nil
    }

    /// Routes local mutations (main view, rollback, menu bar actions) through a single callback path.
    public func notifyLocalMutated() {
        onLocalMutated?()
    }

    /// Executes an action outside the active detail view (for example from the macOS Menu Bar),
    /// ensuring mutations trigger the exact same `onLocalMutated` sync path as regular actions.
    public func executeAction(
        _ invocation: ActionInvocation,
        islandId: String,
        viewId: String = "home",
        params: [String: HolmValue] = [:],
        viewState: [String: HolmValue],
        formDraft: [String: HolmValue] = [:]
    ) async throws -> ActionOutcome {
        let outcome = try await engine.executeAction(
            islandId: islandId,
            actionId: invocation.actionId,
            args: invocation.args,
            formDraft: formDraft,
            viewId: viewId,
            params: params,
            viewState: viewState
        )
        if outcome.mutated {
            notifyLocalMutated()
        }
        return outcome
    }

    public func submitForm(form: FormProps, viewId: String, formNodeId: String) async {
        let key = FormDraftKey(viewId: viewId, formNodeId: formNodeId, recordId: form.recordId)
        var params = routeParams
        let resolvedRecordId: String? = form.recordId
            ?? presentedSheet?.params["record_id"]?.stringValue
            ?? navigationPath.last?.params["record_id"]?.stringValue
            ?? routeParams["record_id"]?.stringValue
        if let resolvedRecordId, !resolvedRecordId.isEmpty {
            params["record_id"] = .text(resolvedRecordId)
        }
        let confirmSpec: ConfirmSpec? = if let islandId = currentIslandId {
            try? await engine.getActionConfirm(islandId: islandId, actionId: form.submitActionId)
        } else {
            nil
        }
        var args: [String: HolmValue] = [:]
        var extraDraftDefaults: [String: HolmValue] = [:]
        if form.mode == .edit, let resolvedRecordId, !resolvedRecordId.isEmpty {
            args["record_id"] = .text(resolvedRecordId)
            extraDraftDefaults["_id"] = .text(resolvedRecordId)
        }
        let invocation = ActionInvocation(actionId: form.submitActionId, args: args, confirm: confirmSpec)
        await triggerAction(
            invocation,
            formKey: key,
            overrideViewId: viewId,
            overrideParams: params,
            extraDraftDefaults: extraDraftDefaults,
            excludedSystemFields: Set(form.systemFields)
        )
    }

    public func dismissErrorMessage() {
        errorMessage = nil
    }

    private func performAction(
        _ invocation: ActionInvocation,
        formKey: FormDraftKey?,
        overrideViewId: String?,
        overrideParams: [String: HolmValue]?,
        extraDraftDefaults: [String: HolmValue] = [:],
        excludedSystemFields: Set<String> = []
    ) async {
        guard let islandId = currentIslandId else { return }
        var draft = Self.sanitizedFormDraft(
            formKey.map { formDraftStore.draft(for: $0) } ?? [:],
            systemFields: excludedSystemFields
        )
        for (field, value) in extraDraftDefaults where draft[field] == nil && !excludedSystemFields.contains(field) {
            draft[field] = value
        }
        let effectiveViewId = overrideViewId ?? currentViewId
        let effectiveParams = overrideParams ?? routeParams

        do {
            let outcome = try await engine.executeAction(
                islandId: islandId,
                actionId: invocation.actionId,
                args: invocation.args,
                formDraft: draft,
                viewId: effectiveViewId,
                params: effectiveParams,
                viewState: viewState
            )
            if outcome.mutated {
                notifyLocalMutated()
            }
            if outcome.succeeded {
                onActionSucceeded?(islandId, invocation.actionId, invocation.args)
                if outcome.insertedRecords.count == 1, let inserted = outcome.insertedRecords.first {
                    onFormRecordInserted?(islandId, inserted.entityId, inserted.recordId, draft)
                }
            }
            guard self.currentIslandId == islandId else { return }

            for step in outcome.crossIslandOutcomes {
                if case let .grantRequired(capability, fieldNames, actionId, message) = step.status {
                    let sourceName = islands.first(where: { $0.islandId == islandId })?.name ?? islandId
                    let targetName = islands.first(where: { $0.islandId == step.targetIslandId })?.name ?? step.targetIslandId
                    onCrossIslandGrantRequired?(
                        CrossIslandGrantRequest(
                            sourceIslandId: islandId,
                            sourceIslandName: sourceName,
                            targetIslandId: step.targetIslandId,
                            targetIslandName: targetName,
                            capability: capability,
                            targetEntityOrAction: actionId ?? step.targetEntityOrAction,
                            fieldNames: fieldNames,
                            message: message
                        )
                    )
                }
            }
            if let crossNav = outcome.crossIslandNav {
                onCrossIslandNavigate?(crossNav)
            }

            if let updatedState = outcome.viewState {
                viewState = updatedState
            }

            if !outcome.fieldErrors.isEmpty {
                if let formKey {
                    formDraftStore.setFieldErrors(outcome.fieldErrors, for: formKey)
                }
            } else if !outcome.succeeded {
                if outcome.toast == nil {
                    let fallback = HolmKitL10n.isEnglish()
                        ? "Couldn't save this change. Please check your input and try again."
                        : "保存失败，请检查输入后重试。"
                    errorMessage = fallback
                    if let formKey {
                        formDraftStore.setFieldErrors(
                            [FieldError(field: "_form", message: fallback)],
                            for: formKey
                        )
                    }
                    showToast(
                        ToastMessage(message: fallback, tone: .critical),
                        duration: .seconds(4)
                    )
                }
            } else {
                errorMessage = nil
                if let formKey {
                    formDraftStore.clearDraft(for: formKey)
                }
            }

            if let updatedArena = outcome.arena {
                if effectiveViewId == currentViewId {
                    _ = applySnapshotIfNewer(updatedArena)
                } else if let sheet = presentedSheet, effectiveViewId == sheet.viewId, outcome.navigation == nil {
                    sheetArena = updatedArena
                } else if let topDest = navigationPath.last, effectiveViewId == topDest.viewId, outcome.navigation == nil {
                    pushedArenas[topDest.id] = updatedArena
                }
            }

            if let nav = outcome.navigation {
                await handleNavigation(nav, for: islandId)
                if case .dismiss = nav, outcome.mutated || effectiveViewId != currentViewId {
                    await reloadCurrentIsland()
                }
            } else if outcome.mutated, effectiveViewId != currentViewId {
                await reloadCurrentIsland()
            }

            guard self.currentIslandId == islandId else { return }

            if outcome.succeeded,
               outcome.mutated,
               !outcome.hadDelete,
               outcome.insertedRecords.count == 1,
               let insertedRef = outcome.insertedRecords.first {
                let message = outcome.toast?.message ?? (
                    HolmKitL10n.isEnglish()
                        ? "Entry saved"
                        : "已记录"
                )
                let undoLabel = HolmKitL10n.isEnglish() ? "Undo" : "撤回"
                showToast(
                    ToastMessage(message: message, tone: outcome.toast?.tone ?? .positive),
                    actionLabel: undoLabel,
                    duration: .seconds(4)
                ) { [weak self] in
                    guard let self else { return }
                    await self.undoInsertedRecord(insertedRef, islandId: islandId)
                }
            } else if let toast = outcome.toast {
                showToast(toast)
            }

            if let haptic = outcome.haptic {
                emitHaptic(haptic)
            }

            let updatedIslands = try await engine.listIslands()
            guard self.currentIslandId == islandId else { return }
            islands = updatedIslands
            if outcome.mutated || outcome.viewState != nil {
                onDidChangeIslandState?(islandId)
            }
        } catch {
            if self.currentIslandId == islandId {
                errorMessage = error.localizedDescription
                if let formKey {
                    formDraftStore.setFieldErrors(
                        [FieldError(field: "_form", message: error.localizedDescription)],
                        for: formKey
                    )
                }
            }
        }
    }

    /// Loads and pushes a route destination onto the current island's navigation stack.
    public func pushDestination(_ destination: RouteDestination) async {
        guard let islandId = currentIslandId else { return }
        await handleNavigation(.push(viewId: destination.viewId, params: destination.params), for: islandId)
    }

    private func handleNavigation(_ nav: NavigationEffect, for islandId: String) async {
        switch nav {
        case let .push(viewId, params):
            let destination = RouteDestination(viewId: viewId, params: params)
            do {
                let pushedArena = try await engine.loadIslandSnapshot(
                    islandId: islandId,
                    viewId: viewId,
                    params: params,
                    viewState: viewState
                )
                guard self.currentIslandId == islandId else { return }
                pushedArenas[destination.id] = pushedArena
                navigationPath.append(destination)
            } catch {
                if self.currentIslandId == islandId {
                    errorMessage = error.localizedDescription
                }
            }
        case let .sheet(viewId, params):
            await loadSheetView(RouteDestination(viewId: viewId, params: params))
        case .dismiss:
            if presentedSheet != nil {
                dismissSheet()
            } else if !navigationPath.isEmpty {
                let removed = navigationPath.removeLast()
                pushedArenas[removed.id] = nil
            }
        }
    }

    // MARK: - Time Machine & JSON Export

    public func fetchRevisions(for islandId: String? = nil) async throws -> [RevisionInfo] {
        guard let targetId = islandId ?? currentIslandId else { return [] }
        return try await engine.listRevisions(islandId: targetId)
    }

    @discardableResult
    public func rollbackToRevision(_ revId: String, for targetIslandId: String? = nil) async throws -> RevisionInfo {
        guard let islandId = targetIslandId ?? currentIslandId else {
            throw HolmEngineError.islandNotFound("none")
        }
        let rev = try await engine.rollbackToRevision(islandId: islandId, revId: revId)
        notifyLocalMutated()
        if currentIslandId == islandId {
            await reloadCurrentIsland()
        } else {
            await refreshIslandsSummaryOnly()
        }
        onDidChangeIslandState?(islandId)
        showToast(
            ToastMessage(
                message: HolmKitL10n.isEnglish()
                    ? "Rolled back to v\(rev.schemaRev)"
                    : "已安全回滚至 v\(rev.schemaRev)",
                tone: .positive
            )
        )
        emitHaptic(.success)
        return rev
    }

    public func exportCurrentIslandJson() async throws -> String {
        guard let islandId = currentIslandId else {
            throw HolmEngineError.islandNotFound("none")
        }
        return try await engine.exportIslandJson(islandId: islandId)
    }

    // MARK: - Helpers

    private func syncRefreshPolicy(_ policy: RefreshPolicy) {
        refreshDriver.updatePolicy(
            policy,
            shouldSkip: { [weak self] in
                self?.isUserInteracting ?? true
            },
            onRefresh: { [weak self] in
                await self?.reloadCurrentIsland()
            }
        )
    }

    /// Contracted undo toast duration for deterministic 0-second layout tweaks (v0.5.0 §4.2 / INV-9).
    public static let layoutUndoDuration: Duration = .seconds(5.0)

    public func showToast(
        _ toast: ToastMessage,
        actionLabel: String? = nil,
        duration: Duration = .seconds(4.0),
        action: (@MainActor @Sendable () async -> Void)? = nil
    ) {
        toastDismissTask?.cancel()
        isUpdatingToastInternally = true
        activeToast = toast
        if let actionLabel, let action {
            activeToastAction = ToastActionPayload(label: actionLabel, action: action)
        } else {
            activeToastAction = nil
        }
        isUpdatingToastInternally = false
        scheduleToastDismiss(after: duration, matching: toast)
    }

    public func performActiveToastAction() async {
        guard let payload = activeToastAction else { return }
        dismissToast()
        await payload.action()
    }

    public func dismissToast() {
        toastDismissTask?.cancel()
        isUpdatingToastInternally = true
        activeToast = nil
        activeToastAction = nil
        isUpdatingToastInternally = false
    }

    private func scheduleToastDismiss(after duration: Duration, matching toast: ToastMessage) {
        toastDismissTask = Task { @MainActor [weak self] in
            try? await Task.sleep(for: duration)
            guard !Task.isCancelled, let self, self.activeToast == toast else { return }
            self.dismissToast()
        }
    }

    private func undoInsertedRecord(_ insertedRef: InsertedRecordRef, islandId: String) async {
        do {
            try await engine.deleteRecord(
                islandId: islandId,
                entityId: insertedRef.entityId,
                recordId: insertedRef.recordId
            )
            notifyLocalMutated()
            if currentIslandId == islandId {
                await reloadCurrentIsland()
            } else {
                await refreshIslandsSummaryOnly()
            }
            onDidChangeIslandState?(islandId)
            showToast(
                ToastMessage(
                    message: HolmKitL10n.isEnglish() ? "Entry undone" : "已撤回刚才的记录",
                    tone: .neutral
                ),
                duration: .seconds(2)
            )
        } catch {
            showToast(ToastMessage(message: error.localizedDescription, tone: .critical))
        }
    }

    public func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord] {
        try await engine.listEvolutionFrames(islandId: islandId)
    }

    public func forkIslandFromRevision(
        sourceIslandId: String,
        targetRevId: String,
        newIslandName: String?,
        copyRecords: Bool
    ) async throws -> ForkIslandResultModel {
        try await engine.forkIslandFromRevision(
            sourceIslandId: sourceIslandId,
            targetRevId: targetRevId,
            newIslandName: newIslandName,
            copyRecords: copyRecords
        )
    }

    private func emitHaptic(_ style: HapticStyle) {
        hapticCounter += 1
        latestHaptic = HapticEvent(nonce: hapticCounter, style: style)
    }
}
