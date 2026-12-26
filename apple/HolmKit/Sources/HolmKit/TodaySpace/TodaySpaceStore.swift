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
    public let themeSpec: HolmThemeSpec
    public let isActiveRecently: Bool
    public let latestExcerptTitle: String?
    public let latestExcerptSubtitle: String?
    public let lastUpdatedShortDate: String?

    public init(
        island: IslandSummary,
        tileSpan: String = "1",
        showLiveVector: Bool = true,
        isAutoSuggested: Bool = false,
        metrics: [TodaySpaceMetricSnippet] = [],
        openTodoCount: Int = 0,
        themeStyle: HolmThemeStyle = .native,
        themeSpec: HolmThemeSpec? = nil,
        isActiveRecently: Bool = false,
        latestExcerptTitle: String? = nil,
        latestExcerptSubtitle: String? = nil,
        lastUpdatedShortDate: String? = nil
    ) {
        self.island = island
        self.tileSpan = tileSpan
        self.showLiveVector = showLiveVector
        self.isAutoSuggested = isAutoSuggested
        self.metrics = metrics
        self.openTodoCount = openTodoCount
        self.themeStyle = themeSpec?.style ?? themeStyle
        self.themeSpec = themeSpec ?? HolmThemeSpec(style: themeStyle)
        self.isActiveRecently = isActiveRecently
        self.latestExcerptTitle = latestExcerptTitle
        self.latestExcerptSubtitle = latestExcerptSubtitle
        self.lastUpdatedShortDate = lastUpdatedShortDate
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

        let fetchedLive = (try? await engine.listIslands()) ?? []
        let liveById = Dictionary(uniqueKeysWithValues: fetchedLive.map { ($0.islandId, $0) })
        let liveIslands: [IslandSummary] = availableIslands.map { summary in
            guard let live = liveById[summary.islandId] else { return summary }
            return IslandSummary(
                islandId: summary.islandId,
                name: summary.name,
                icon: summary.icon,
                accent: summary.accent,
                headRevId: live.headRevId,
                schemaRev: live.schemaRev,
                recordCount: live.recordCount,
                updatedAtMs: live.updatedAtMs,
                description: summary.description
            )
        }
        let islandsById = Dictionary(uniqueKeysWithValues: liveIslands.map { ($0.islandId, $0) })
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
            } else if hasUserClearedPins || liveIslands.isEmpty {
                targetEntries = []
            } else {
                // Read-only recommendation: top 3 recently updated islands (zero DB writes).
                let recommended = liveIslands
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
                let extracted = await fetchLocalOverview(
                    islandId: entry.island.islandId,
                    nowMs: nowMs,
                    tzOffsetSecs: tzOffset
                )
                let isRecent = (nowMs - entry.island.updatedAtMs) < 86_400_000
                let shortDate = Self.formatShortDate(updatedAtMs: entry.island.updatedAtMs, nowMs: nowMs)
                builtTiles.append(
                    TodaySpaceTile(
                        island: entry.island,
                        tileSpan: entry.span,
                        showLiveVector: entry.showVector,
                        isAutoSuggested: entry.isSuggested,
                        metrics: extracted.metrics,
                        openTodoCount: todoCountsByIsland[entry.island.islandId] ?? 0,
                        themeStyle: extracted.themeSpec.style,
                        themeSpec: extracted.themeSpec,
                        isActiveRecently: isRecent,
                        latestExcerptTitle: extracted.excerptTitle,
                        latestExcerptSubtitle: extracted.excerptSubtitle,
                        lastUpdatedShortDate: shortDate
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

    // MARK: - Local Overview Extraction (Read-Only, Zero Cross-Island Escalation)

    private struct LocalOverviewExtraction {
        let metrics: [TodaySpaceMetricSnippet]
        let themeSpec: HolmThemeSpec
        let excerptTitle: String?
        let excerptSubtitle: String?
    }

    private func fetchLocalOverview(
        islandId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async -> LocalOverviewExtraction {
        let fallbackTheme = Self.inferredPaperTheme(for: islandId)
        guard let rawArena = try? await engine.loadIslandSnapshot(
            islandId: islandId,
            viewId: "home",
            params: [:],
            viewState: [:],
            snapshotSeq: 1,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        ) else {
            return LocalOverviewExtraction(metrics: [], themeSpec: fallbackTheme, excerptTitle: nil, excerptSubtitle: nil)
        }

        let arena = SeedLocalizationOverlay.localizedArena(rawArena, islandId: islandId)
        var snippets: [TodaySpaceMetricSnippet] = []
        var excerptTitle: String?
        var excerptSubtitle: String?
        var fallbackExcerptTitle: String?
        var fallbackExcerptSubtitle: String?

        for node in arena.nodes {
            switch node.kind {
            case let .metricCard(props):
                if snippets.count < 3 {
                    snippets.append(
                        TodaySpaceMetricSnippet(
                            label: props.label,
                            value: props.value,
                            subtitle: props.subtitle,
                            tone: props.tone
                        )
                    )
                }
            case let .progressBar(props):
                if snippets.count < 3 {
                    let pct = Int((min(max(props.ratio, 0), 1) * 100).rounded())
                    snippets.append(
                        TodaySpaceMetricSnippet(
                            label: props.label ?? (HolmKitL10n.isEnglish() ? "Progress" : "进度"),
                            value: "\(pct)%",
                            subtitle: props.subtitle,
                            tone: props.tone,
                            progressRatio: min(max(props.ratio, 0), 1)
                        )
                    )
                }
            case let .recordRow(props):
                let trimmed = props.title.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmed.isEmpty {
                    let combined = Self.combineExcerptSubtitle(props.subtitle, props.trailing)
                    let isAggregateShare = (props.subtitle?.contains("占比") == true)
                        || (props.subtitle?.lowercased().contains("share") == true)
                        || (props.trailing?.contains("%") == true && props.subtitle?.isEmpty != false)
                    if isAggregateShare {
                        if fallbackExcerptTitle == nil {
                            fallbackExcerptTitle = trimmed
                            fallbackExcerptSubtitle = combined
                        }
                    } else if excerptTitle == nil {
                        excerptTitle = trimmed
                        excerptSubtitle = combined
                    }
                }
            case let .timeline(props):
                if excerptTitle == nil, let first = props.entries.first {
                    let trimmed = first.title.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !trimmed.isEmpty {
                        excerptTitle = trimmed
                        excerptSubtitle = first.subtitle ?? first.badge
                    }
                }
            case let .kanbanBoard(props):
                if excerptTitle == nil, let first = props.items.first {
                    let trimmed = first.title.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !trimmed.isEmpty {
                        excerptTitle = trimmed
                        excerptSubtitle = Self.combineExcerptSubtitle(first.subtitle, first.trailing)
                    }
                }
            case let .coverShelf(props):
                if excerptTitle == nil, let first = props.items.first {
                    let trimmed = first.title.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !trimmed.isEmpty {
                        excerptTitle = trimmed
                        excerptSubtitle = first.subtitle ?? first.badge
                    }
                }
            default:
                continue
            }
        }
        if excerptTitle == nil {
            excerptTitle = fallbackExcerptTitle
            excerptSubtitle = fallbackExcerptSubtitle
        }

        let resolvedTheme: HolmThemeSpec = {
            if let explicit = rawArena.theme, explicit != .default {
                return explicit
            }
            return fallbackTheme
        }()

        return LocalOverviewExtraction(
            metrics: snippets,
            themeSpec: resolvedTheme,
            excerptTitle: excerptTitle,
            excerptSubtitle: excerptSubtitle
        )
    }

    private static func combineExcerptSubtitle(_ primary: String?, _ secondary: String?) -> String? {
        let parts = [primary, secondary]
            .compactMap { $0?.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    private static func inferredPaperTheme(for islandId: String) -> HolmThemeSpec {
        switch islandId {
        case "user_manual":
            return HolmThemeSpec(style: .washiJournal, typography: .serif, dividerStyle: .doubleRule)
        case "life_lab":
            return HolmThemeSpec(style: .blueprintArch)
        case "weekend_handoff":
            return HolmThemeSpec(style: .bentoGlass, surface: .clean)
        case "decision_journal":
            return HolmThemeSpec(style: .editorialPaper, typography: .serif, dividerStyle: .doubleRule)
        case "object_afterlife":
            return HolmThemeSpec(style: .filmStudio)
        case "temp_rule_lab":
            return HolmThemeSpec(style: .swissBrutal, elevationModel: .hardOffset)
        case "caffeine_tracker":
            return HolmThemeSpec(style: .warmClay)
        case "daily_ledger":
            return HolmThemeSpec(style: .native, typography: .mono, dividerStyle: .hairline)
        case "habit_pulse":
            return HolmThemeSpec(style: .botanicalZen, typography: .serif, dividerStyle: .doubleRule)
        default:
            return .default
        }
    }

    public static func formatShortDate(updatedAtMs: Int64, nowMs: Int64, isEnglish: Bool = HolmKitL10n.isEnglish()) -> String? {
        guard updatedAtMs > 0 else { return nil }
        let date = Date(timeIntervalSince1970: Double(updatedAtMs) / 1000.0)
        let now = Date(timeIntervalSince1970: Double(nowMs) / 1000.0)
        let cal = Calendar.current
        if cal.isDate(date, inSameDayAs: now) {
            let fmt = DateFormatter()
            fmt.dateFormat = "HH:mm"
            return isEnglish ? "Today \(fmt.string(from: date))" : "今天 \(fmt.string(from: date))"
        }
        let fmt = DateFormatter()
        fmt.dateFormat = isEnglish ? "MMM d" : "MM-dd"
        return fmt.string(from: date)
    }
}
