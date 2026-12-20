import Foundation
import Observation
import SwiftUI

/// Receives post-ingest notifications from `SyncCoordinator` on `@MainActor` so the UI store
/// can refresh island lists and active arenas without clobbering active gestures or form drafts.
@MainActor
public protocol SyncHotReloadSink: AnyObject {
    func applySyncReport(_ report: SyncApplyReport) async
}

/// Narrow surface required by `IslandSyncHotReloadAdapter` so hot-reload logic can be
/// unit-tested independently and attached to `IslandStore` without touching `IslandStore.swift`
/// during parallel development.
@MainActor
public protocol SyncHotReloadTarget: AnyObject {
    var currentIslandId: String? { get }
    var isUserInteracting: Bool { get }
    func refreshIslandListFromSync() async
    func refreshCurrentIslandFromSync(schemaUpdated: Bool) async
}

/// Coordinates §3.4 / P1-7 hot-reload semantics:
/// 1. Any remote change (even to other islands or newly created islands) refreshes the island list.
/// 2. Changes to `currentIslandId` reload the active arena (and sheet/pushed subviews), unless
///    `target.isUserInteracting` is `true`, in which case reload is deferred to `pendingSyncRefresh`.
/// 3. `flushPendingRefreshIfIdle()` consumes `pendingSyncRefresh` once gestures/text input end.
@Observable
@MainActor
public final class IslandSyncHotReloadAdapter: SyncHotReloadSink {
    public private(set) var pendingSyncRefresh: Bool = false
    public private(set) var pendingSchemaUpdated: Bool = false
    public private(set) var listRefreshCount: Int = 0
    public private(set) var islandRefreshCount: Int = 0

    @ObservationIgnored public weak var target: (any SyncHotReloadTarget)?

    public init(target: (any SyncHotReloadTarget)? = nil) {
        self.target = target
    }

    public func applySyncReport(_ report: SyncApplyReport) async {
        guard let target else { return }

        if report.hasRemoteChanges {
            await target.refreshIslandListFromSync()
            listRefreshCount += 1
        }

        guard let currentId = target.currentIslandId else { return }
        let isAffected = report.affectedIslandIds.contains(currentId)
            || report.schemaUpdatedIslandIds.contains(currentId)
        guard isAffected else { return }

        let schemaUpdated = report.schemaUpdatedIslandIds.contains(currentId)
        if target.isUserInteracting {
            pendingSyncRefresh = true
            pendingSchemaUpdated = pendingSchemaUpdated || schemaUpdated
            return
        }

        pendingSyncRefresh = false
        pendingSchemaUpdated = false
        await target.refreshCurrentIslandFromSync(schemaUpdated: schemaUpdated)
        islandRefreshCount += 1
    }

    /// Consumes a deferred refresh once `target.isUserInteracting` returns to `false`.
    public func flushPendingRefreshIfIdle() async {
        guard pendingSyncRefresh, let target, !target.isUserInteracting else { return }
        let schemaUpdated = pendingSchemaUpdated
        pendingSyncRefresh = false
        pendingSchemaUpdated = false
        await target.refreshCurrentIslandFromSync(schemaUpdated: schemaUpdated)
        islandRefreshCount += 1
    }
}

// MARK: - Default IslandStore conformance (no edits to IslandStore.swift required during WS-B)

extension IslandStore: SyncHotReloadTarget {
    public func refreshIslandListFromSync() async {
        await loadIslands(selectFirstIfNeeded: false)
    }

    public func refreshCurrentIslandFromSync(schemaUpdated: Bool) async {
        _ = schemaUpdated
        await reloadCurrentIsland()
        await reloadPushedAndSheetArenas()
    }
}

/// SwiftUI helper that automatically flushes deferred sync refreshes when `store.isUserInteracting`
/// transitions from `true` back to `false`.
public struct SyncHotReloadInteractionObserver: ViewModifier {
    @Bindable public var store: IslandStore
    @Bindable public var adapter: IslandSyncHotReloadAdapter

    public init(store: IslandStore, adapter: IslandSyncHotReloadAdapter) {
        self.store = store
        self.adapter = adapter
    }

    public func body(content: Content) -> some View {
        content
            .onChange(of: store.isUserInteracting) { _, isInteracting in
                if !isInteracting {
                    Task { @MainActor in
                        await adapter.flushPendingRefreshIfIdle()
                    }
                }
            }
    }
}

public extension View {
    func syncHotReloadObserver(
        store: IslandStore,
        adapter: IslandSyncHotReloadAdapter
    ) -> some View {
        modifier(SyncHotReloadInteractionObserver(store: store, adapter: adapter))
    }
}
