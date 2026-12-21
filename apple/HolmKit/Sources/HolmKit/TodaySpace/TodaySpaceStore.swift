import Foundation
import Observation

// MARK: - Today Space Display Models

public struct TodaySpaceMetricSnippet: Sendable, Equatable, Hashable, Identifiable {
    public var id: String { "\(label)::\(value)" }
    public let label: String
    public let value: String
    public let subtitle: String?
    public let tone: SemanticTone
    public let progressRatio: Double?

    public init(
        label: String,
        value: String,
        subtitle: String? = nil,
        tone: SemanticTone = .accent,
        progressRatio: Double? = nil
    ) {
        self.label = label
        self.value = value
        self.subtitle = subtitle
        self.tone = tone
        self.progressRatio = progressRatio
    }
}

public struct TodaySpaceTile: Sendable, Equatable, Identifiable {
    public var id: String { island.islandId }
    public let island: IslandSummary
    public let tileSpan: String
    public let showLiveVector: Bool
    public let isAutoSuggested: Bool
    public let metrics: [TodaySpaceMetricSnippet]
    public let openTodoCount: Int
    public let themeStyle: HolmThemeStyle
    public let isActiveRecently: Bool

    public init(
        island: IslandSummary,
        tileSpan: String = "1",
        showLiveVector: Bool = true,
        isAutoSuggested: Bool = false,
        metrics: [TodaySpaceMetricSnippet] = [],
        openTodoCount: Int = 0,
        themeStyle: HolmThemeStyle = .native,
        isActiveRecently: Bool = false
    ) {
        self.island = island
        self.tileSpan = tileSpan
        self.showLiveVector = showLiveVector
        self.isAutoSuggested = isAutoSuggested
        self.metrics = metrics
        self.openTodoCount = openTodoCount
        self.themeStyle = themeStyle
        self.isActiveRecently = isActiveRecently
    }
}

// MARK: - Observable Today Space Store (100% Local SQLite v8, Zero Network)

@Observable
@MainActor
public final class TodaySpaceStore {
    public static let minRecommendedPins: Int = 2
    public static let maxRecommendedPins: Int = 6
    public static let autoRecommendCount: Int = 3

    public private(set) var pins: [TodaySpacePinModel] = []
    public private(set) var tiles: [TodaySpaceTile] = []
    public private(set) var todayTodos: [AgentTodoModel] = []
    public private(set) var unreadBriefings: [AgentRoutineRunModel] = []
    public private(set) var hasUserClearedPins: Bool = false
    public private(set) var isLoading: Bool = false
    public private(set) var errorMessage: String?

    private let engine: any HolmEngineClient
    private let nowMsProvider: @Sendable () -> Int64
    private let tzOffsetProvider: @Sendable () -> Int32

    public init(
        engine: any HolmEngineClient,
        nowMsProvider: @escaping @Sendable () -> Int64 = { Int64(Date().timeIntervalSince1970 * 1000) },
        tzOffsetProvider: @escaping @Sendable () -> Int32 = { Int32(TimeZone.current.secondsFromGMT()) }
    ) {
        self.engine = engine
        self.nowMsProvider = nowMsProvider
        self.tzOffsetProvider = tzOffsetProvider
    }

    public var isEmpty: Bool {
        tiles.isEmpty
    }

    public var unreadBriefingCount: Int {
        unreadBriefings.count
    }

    public var pinnedIslandIds: Set<String> {
        Set(pins.map(\.islandId))
    }

    /// Loads pinned islands (or read-only top 3 active suggestions), live local metrics,
    /// today's open to-dos, and unread routine briefings.
    public func refresh(availableIslands: [IslandSummary]) async {
        isLoading = true
        defer { isLoading = false }
        errorMessage = nil

        let islandsById = Dictionary(uniqueKeysWithValues: availableIslands.map { ($0.islandId, $0) })
        let nowMs = nowMsProvider()
        let tzOffset = tzOffsetProvider()

        do {
            let loadedPins = try await engine.listTodaySpacePins()
            // Silently ignore any pins whose island was deleted locally or via sync.
            let livePins = loadedPins.filter { islandsById[$0.islandId] != nil }
            pins = livePins

            let loadedTodos = (try? await engine.listAgentTodos(statusFilter: "open", islandId: nil, limit: 20)) ?? []
            todayTodos = loadedTodos

            let loadedUnread = (try? await engine.listAgentRoutineRuns(status: "unread", limit: 12)) ?? []
            unreadBriefings = loadedUnread

            let targetEntries: [(island: IslandSummary, span: String, showVector: Bool, isSuggested: Bool)]
            if !livePins.isEmpty {
                hasUserClearedPins = false
                targetEntries = livePins.prefix(Self.maxRecommendedPins).compactMap { pin in
                    guard let island = islandsById[pin.islandId] else { return nil }
                    return (island, pin.tileSpan, pin.showLiveVector, false)
                }
            } else if hasUserClearedPins || availableIslands.isEmpty {
                targetEntries = []
            } else {
                // Read-only recommendation: top 3 recently updated islands (zero DB writes).
                let recommended = availableIslands
                    .sorted { $0.updatedAtMs > $1.updatedAtMs }
                    .prefix(Self.autoRecommendCount)
                targetEntries = recommended.enumerated().map { idx, island in
                    (island, idx == 0 ? "2" : "1", true, true)
                }
            }

            let todoCountsByIsland = Dictionary(grouping: loadedTodos.compactMap(\.islandId), by: { $0 })
                .mapValues(\.count)

            var builtTiles: [TodaySpaceTile] = []
            builtTiles.reserveCapacity(targetEntries.count)
            for entry in targetEntries {
                let (metrics, themeStyle) = await fetchLocalMetrics(
                    islandId: entry.island.islandId,
                    nowMs: nowMs,
                    tzOffsetSecs: tzOffset
                )
                let isRecent = (nowMs - entry.island.updatedAtMs) < 86_400_000
                builtTiles.append(
                    TodaySpaceTile(
                        island: entry.island,
                        tileSpan: entry.span,
                        showLiveVector: entry.showVector,
                        isAutoSuggested: entry.isSuggested,
                        metrics: metrics,
                        openTodoCount: todoCountsByIsland[entry.island.islandId] ?? 0,
                        themeStyle: themeStyle,
                        isActiveRecently: isRecent
                    )
                )
            }
            tiles = builtTiles
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    /// Gracefully removes deleted islands immediately from the rendered Today Space grid
    /// without waiting for a full reload.
    public func reconcileWithAvailableIslands(_ availableIslands: [IslandSummary]) {
        let validIds = Set(availableIslands.map(\.islandId))
        pins.removeAll { !validIds.contains($0.islandId) }
        tiles.removeAll { !validIds.contains($0.island.islandId) }
        todayTodos.removeAll { todo in
            guard let id = todo.islandId else { return false }
            return !validIds.contains(id)
        }
        unreadBriefings.removeAll { run in
            guard let id = run.islandId else { return false }
            return !validIds.contains(id)
        }
    }

    public func togglePin(island: IslandSummary, availableIslands: [IslandSummary]) async {
        if pinnedIslandIds.contains(island.islandId) {
            await unpin(islandId: island.islandId, availableIslands: availableIslands)
        } else {
            guard pins.count < Self.maxRecommendedPins else { return }
            let nextOrder = Int64(pins.count)
            do {
                _ = try await engine.upsertTodaySpacePin(
                    islandId: island.islandId,
                    sortOrder: nextOrder,
                    tileSpan: pins.isEmpty ? "2" : "1",
                    showLiveVector: true
                )
                hasUserClearedPins = false
                await refresh(availableIslands: availableIslands)
            } catch {
                errorMessage = error.localizedDescription
            }
        }
    }

    public func unpin(islandId: String, availableIslands: [IslandSummary]) async {
        do {
            _ = try await engine.removeTodaySpacePin(islandId: islandId)
            let remaining = pins.filter { $0.islandId != islandId }
            if remaining.isEmpty {
                hasUserClearedPins = true
            }
            await refresh(availableIslands: availableIslands)
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    public func clearAllPins(availableIslands: [IslandSummary]) async {
        for pin in pins {
            _ = try? await engine.removeTodaySpacePin(islandId: pin.islandId)
        }
        pins = []
        tiles = []
        hasUserClearedPins = true
    }

    public func completeTodo(_ todo: AgentTodoModel) async {
        let nowMs = nowMsProvider()
        do {
            let ok = try await engine.updateAgentTodoStatus(
                todoId: todo.todoId,
                status: "done",
                nowMs: nowMs
            )
            if ok {
                todayTodos.removeAll { $0.todoId == todo.todoId }
            }
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    // MARK: - Local Scalar Metric Extraction (Read-Only, Zero Cross-Island Escalation)

    private func fetchLocalMetrics(
        islandId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async -> ([TodaySpaceMetricSnippet], HolmThemeStyle) {
        guard let arena = try? await engine.loadIslandSnapshot(
            islandId: islandId,
            viewId: "home",
            params: [:],
            viewState: [:],
            snapshotSeq: 1,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        ) else {
            return ([], .native)
        }

        var snippets: [TodaySpaceMetricSnippet] = []
        for node in arena.nodes {
            if snippets.count >= 3 { break }
            switch node.kind {
            case let .metricCard(props):
                snippets.append(
                    TodaySpaceMetricSnippet(
                        label: props.label,
                        value: props.value,
                        subtitle: props.subtitle,
                        tone: props.tone
                    )
                )
            case let .progressBar(props):
                let pct = Int((min(max(props.ratio, 0), 1) * 100).rounded())
                snippets.append(
                    TodaySpaceMetricSnippet(
                        label: props.label ?? "进度",
                        value: "\(pct)%",
                        subtitle: props.subtitle,
                        tone: props.tone,
                        progressRatio: min(max(props.ratio, 0), 1)
                    )
                )
            default:
                continue
            }
        }

        let themeStyle = arena.theme?.style ?? .native
        return (snippets, themeStyle)
    }
}
