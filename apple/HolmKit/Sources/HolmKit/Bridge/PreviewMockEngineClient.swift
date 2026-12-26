import Foundation

/// Stateful in-memory mock engine implementing `HolmEngineClient` for SwiftUI Previews,
/// standalone `HolmApp` exploration, and `HolmKitTests`.
public actor PreviewMockEngineClient: HolmEngineClient {
    private struct IntakeRecord: Sendable, Codable {
        let id: String
        var drink: String
        var mg: Int
        var category: String
        var takenAtMs: Int64
        var note: String
    }

    private struct ExpenseRecord: Sendable, Codable {
        let id: String
        var title: String
        var amount: Double
        var category: String
        var spentAtMs: Int64
        var note: String
    }

    private struct CheckinRecord: Sendable, Codable {
        let id: String
        var habit: String
        var durationMin: Int
        var checkedAtMs: Int64
        var note: String
    }

    private struct CustomIslandRecord: Sendable, Codable {
        let id: String
        var title: String
        var detail: String
        var createdAtMs: Int64
    }

    private struct ShapeSession: Sendable {
        let sessionId: String
        let islandId: String?
        let targetIrNodeId: String?
        var instructionHistory: [String]
        var refinementRound: UInt32
        var hasPendingCommit: Bool
        var pendingSummary: String?
        var pendingChanges: [ChangeSummaryItem] = []
        var inFlightInstruction: String?
        var inFlightTargetIrNodeId: String?
        var inFlightRound: UInt32
        var attempt: UInt8
        var isCreateIsland: Bool { islandId == nil }
    }

    private var seqCounter: UInt64 = 0
    private var islands: [IslandSummary]
    private var revisionsByIsland: [String: [RevisionInfo]]
    private let initialSeedIslands: [IslandSummary]
    private let initialSeedRevisions: [String: [RevisionInfo]]
    private var caffeineRecords: [IntakeRecord]
    private var ledgerRecords: [ExpenseRecord]
    private var habitRecords: [CheckinRecord]
    private var customRecordsByIsland: [String: [CustomIslandRecord]] = [:]
    private var customIslandBannerByIsland: [String: String] = [:]
    private var shapeSessions: [String: ShapeSession] = [:]
    private var agentSessions: [String: AgentSessionModel] = [:]
    private var agentMessagesBySession: [String: [AgentMessageModel]] = [:]
    private var agentTodos: [String: AgentTodoModel] = [:]
    private var agentRoutines: [String: AgentRoutineModel] = [:]
    private var agentRoutineRuns: [String: AgentRoutineRunModel] = [:]
    private var todaySpacePins: [String: TodaySpacePinModel] = [:]
    private var caffeineHalfLifeBanner: String?
    private var ledgerBudgetWarningThreshold: Double?

    public init(referenceDate: Date = Date()) {
        let nowMs = Int64(referenceDate.timeIntervalSince1970 * 1000)
        let hourMs: Int64 = 3_600_000
        let dayMs: Int64 = 86_400_000

        self.caffeineRecords = [
            IntakeRecord(
                id: "caf_1",
                drink: "手冲美式",
                mg: 150,
                category: "coffee",
                takenAtMs: nowMs - 2 * hourMs,
                note: "早晨提神"
            ),
            IntakeRecord(
                id: "caf_2",
                drink: "冰拿铁",
                mg: 100,
                category: "coffee",
                takenAtMs: nowMs - 5 * hourMs,
                note: "午后会议"
            ),
            IntakeRecord(
                id: "caf_3",
                drink: "宇治抹茶",
                mg: 60,
                category: "tea",
                takenAtMs: nowMs - dayMs - 3 * hourMs,
                note: "昨日下午"
            ),
        ]

        self.ledgerRecords = [
            ExpenseRecord(
                id: "exp_1",
                title: "精品咖啡与早餐",
                amount: 46.0,
                category: "餐饮",
                spentAtMs: nowMs - 3 * hourMs,
                note: "楼下烘焙店"
            ),
            ExpenseRecord(
                id: "exp_2",
                title: "地铁通勤月卡充值",
                amount: 180.0,
                category: "交通",
                spentAtMs: nowMs - dayMs,
                note: "12 月通勤"
            ),
            ExpenseRecord(
                id: "exp_3",
                title: "晚餐轻食沙拉",
                amount: 58.0,
                category: "餐饮",
                spentAtMs: nowMs - 2 * dayMs,
                note: "加班餐"
            ),
            ExpenseRecord(
                id: "exp_4",
                title: "居家日用品补充",
                amount: 124.5,
                category: "居家",
                spentAtMs: nowMs - 4 * dayMs,
                note: "洗护与纸巾"
            ),
            ExpenseRecord(
                id: "exp_5",
                title: "周末电影票",
                amount: 72.0,
                category: "娱乐",
                spentAtMs: nowMs - 6 * dayMs,
                note: "IMAX 场次"
            ),
        ]

        self.habitRecords = [
            CheckinRecord(
                id: "hab_1",
                habit: "力量训练 30 分钟",
                durationMin: 35,
                checkedAtMs: nowMs - dayMs,
                note: "上肢推拉"
            ),
            CheckinRecord(
                id: "hab_2",
                habit: "力量训练 30 分钟",
                durationMin: 30,
                checkedAtMs: nowMs - 2 * dayMs,
                note: "核心与拉伸"
            ),
            CheckinRecord(
                id: "hab_3",
                habit: "力量训练 30 分钟",
                durationMin: 40,
                checkedAtMs: nowMs - 3 * dayMs,
                note: "慢跑 5km"
            ),
        ]

        self.islands = [
            IslandSummary(
                islandId: "caffeine_tracker",
                name: "咖啡因雷达",
                icon: "coffee_cup",
                accent: "amber",
                headRevId: "rev_caf_002",
                schemaRev: 2,
                recordCount: 3,
                updatedAtMs: nowMs,
                description: "半衰期实时残留估算、7 日摄入趋势与安全阈值监控"
            ),
            IslandSummary(
                islandId: "daily_ledger",
                name: "极简日常记账",
                icon: "wallet",
                accent: "emerald",
                headRevId: "rev_led_002",
                schemaRev: 2,
                recordCount: 5,
                updatedAtMs: nowMs - 60_000,
                description: "按月翻页、分类占比进度条与实时搜索筛选"
            ),
            IslandSummary(
                islandId: "habit_pulse",
                name: "习惯与健身打卡",
                icon: "flame",
                accent: "indigo",
                headRevId: "rev_hab_001",
                schemaRev: 1,
                recordCount: 3,
                updatedAtMs: nowMs - 120_000,
                description: "连续天数 Streak 追踪、一键打卡切换与 7 日坚持曲线"
            ),
        ]

        self.revisionsByIsland = [
            "caffeine_tracker": [
                RevisionInfo(
                    revId: "rev_caf_002",
                    parentRevId: "rev_caf_001",
                    schemaRev: 2,
                    summary: "增加 400mg 安全警戒线与 7 日柱状图",
                    createdAtMs: nowMs - 3_600_000,
                    isHead: true
                ),
                RevisionInfo(
                    revId: "rev_caf_001",
                    parentRevId: nil,
                    schemaRev: 1,
                    summary: "初始化咖啡因雷达种子岛",
                    createdAtMs: nowMs - 86_400_000,
                    isHead: false
                ),
            ],
            "daily_ledger": [
                RevisionInfo(
                    revId: "rev_led_002",
                    parentRevId: "rev_led_001",
                    schemaRev: 2,
                    summary: "新增分类占比进度条与关键字搜索栏",
                    createdAtMs: nowMs - 7_200_000,
                    isHead: true
                ),
                RevisionInfo(
                    revId: "rev_led_001",
                    parentRevId: nil,
                    schemaRev: 1,
                    summary: "初始化极简日常记账种子岛",
                    createdAtMs: nowMs - 172_800_000,
                    isHead: false
                ),
            ],
            "habit_pulse": [
                RevisionInfo(
                    revId: "rev_hab_001",
                    parentRevId: nil,
                    schemaRev: 1,
                    summary: "初始化习惯与健身打卡种子岛",
                    createdAtMs: nowMs - 259_200_000,
                    isHead: true
                ),
            ],
        ]
        self.initialSeedIslands = self.islands
        self.initialSeedRevisions = self.revisionsByIsland
    }

    // MARK: - HolmEngineClient

    public func listIslands() async throws -> [IslandSummary] {
        refreshIslandRecordCounts()
        return islands
    }

    public func loadIslandSnapshot(
        islandId: String,
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64 = 0,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena {
        guard islands.contains(where: { $0.islandId == islandId }) else {
            throw HolmEngineError.islandNotFound(islandId)
        }
        let arena = try buildArena(
            islandId: islandId,
            viewId: viewId,
            params: params,
            viewState: viewState,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs,
            previewBanner: nil
        )
        return snapshotSeq > 0 ? arena.withSnapshotSeq(snapshotSeq) : arena
    }

    public func loadMenuBarSnapshot(
        islandId: String,
        viewState: [String: HolmValue],
        snapshotSeq: UInt64 = 0,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> MenuBarSnapshot {
        guard let summary = islands.first(where: { $0.islandId == islandId }) else {
            throw HolmEngineError.islandNotFound(islandId)
        }
        let rawArena = try buildArena(
            islandId: islandId,
            viewId: "home",
            params: [:],
            viewState: viewState,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs,
            previewBanner: nil
        )
        let arena = snapshotSeq > 0 ? rawArena.withSnapshotSeq(snapshotSeq) : rawArena

        let pillIcon: String?
        let rawPillText: String
        switch islandId {
        case "caffeine_tracker":
            pillIcon = "☕"
            rawPillText = metricCardValue(in: arena, irNodeId: "metric_active") ?? summary.name
        case "habit_pulse":
            pillIcon = "🔥"
            rawPillText = metricCardValue(in: arena, irNodeId: "hab_metric_streak") ?? summary.name
        default:
            pillIcon = nil
            rawPillText = firstMetricCardValue(in: arena) ?? summary.name
        }

        return MenuBarSnapshot(
            islandId: islandId,
            islandName: summary.name,
            accent: summary.accent,
            sfSymbol: IconRegistry.symbolName(for: summary.icon),
            pillIcon: pillIcon,
            pillText: compactMenuBarPillText(rawPillText),
            arena: arena
        )
    }

    public func executeAction(
        islandId: String,
        actionId: String,
        args: [String: HolmValue],
        formDraft: [String: HolmValue],
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        snapshotSeq: UInt64 = 0,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ActionOutcome {
        let outcome = try executeActionCore(
            islandId: islandId,
            actionId: actionId,
            args: args,
            formDraft: formDraft,
            viewId: viewId,
            params: params,
            viewState: viewState,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
        guard snapshotSeq > 0, let arena = outcome.arena else {
            return outcome
        }
        return ActionOutcome(
            succeeded: outcome.succeeded,
            arena: arena.withSnapshotSeq(snapshotSeq),
            fieldErrors: outcome.fieldErrors,
            navigation: outcome.navigation,
            toast: outcome.toast,
            haptic: outcome.haptic,
            viewState: outcome.viewState,
            mutated: outcome.mutated
        )
    }

    private func executeActionCore(
        islandId: String,
        actionId: String,
        args: [String: HolmValue],
        formDraft: [String: HolmValue],
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) throws -> ActionOutcome {
        guard islands.contains(where: { $0.islandId == islandId }) else {
            throw HolmEngineError.islandNotFound(islandId)
        }

        var nextViewState = viewState

        switch (islandId, actionId) {
        case (_, "set_state"):
            if let key = args["key"]?.stringValue {
                if let delta = args["delta"]?.intValue {
                    let current = nextViewState[key]?.intValue ?? 0
                    nextViewState[key] = .int(current + delta)
                } else if let value = args["value"] {
                    nextViewState[key] = value
                }
            }
            let arena = try buildArena(
                islandId: islandId,
                viewId: viewId,
                params: params,
                viewState: nextViewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: nil
            )
            return ActionOutcome(arena: arena, haptic: .light, viewState: nextViewState)

        case (_, "open_sheet"):
            let targetView = args["view_id"]?.stringValue ?? "add"
            var nextParams: [String: HolmValue] = [:]
            if let recordId = args["record_id"] {
                nextParams["record_id"] = recordId
            }
            return ActionOutcome(navigation: .sheet(viewId: targetView, params: nextParams))

        // MARK: Caffeine Tracker Actions
        case ("caffeine_tracker", "quick_add"):
            let drink = args["drink"]?.stringValue ?? "浓缩咖啡"
            let mg = Int(args["mg"]?.intValue ?? 75)
            let category = args["category"]?.stringValue ?? "coffee"
            let record = IntakeRecord(
                id: "caf_\(UUID().uuidString.prefix(8))",
                drink: drink,
                mg: mg,
                category: category,
                takenAtMs: nowMs,
                note: "快捷记录"
            )
            caffeineRecords.insert(record, at: 0)
            let arena = try buildArena(
                islandId: islandId,
                viewId: viewId,
                params: params,
                viewState: nextViewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: nil
            )
            return ActionOutcome(
                arena: arena,
                toast: ToastMessage(message: "已记录 \(drink) (+\(mg)mg)", tone: .positive),
                haptic: .success,
                viewState: nextViewState,
                mutated: true,
                insertedRecords: [InsertedRecordRef(entityId: "entry", recordId: record.id)]
            )

        case ("caffeine_tracker", "save_intake"):
            let drink = (formDraft["drink"]?.stringValue ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let mg = Int(formDraft["mg"]?.intValue ?? 0)
            var errors: [FieldError] = []
            if drink.isEmpty {
                errors.append(FieldError(field: "drink", message: "饮品名称不能为空"))
            }
            if mg <= 0 || mg > 1200 {
                errors.append(FieldError(field: "mg", message: "咖啡因含量需在 1 ~ 1200 mg 之间"))
            }
            if !errors.isEmpty {
                return ActionOutcome(fieldErrors: errors, haptic: .error)
            }
            let category = formDraft["category"]?.stringValue ?? "coffee"
            let takenAtMs = formDraft["taken_at"]?.intValue ?? nowMs
            let note = formDraft["note"]?.stringValue ?? ""
            var inserted: [InsertedRecordRef] = []
            if let editId = params["record_id"]?.stringValue,
               let idx = caffeineRecords.firstIndex(where: { $0.id == editId }) {
                caffeineRecords[idx].drink = drink
                caffeineRecords[idx].mg = mg
                caffeineRecords[idx].category = category
                caffeineRecords[idx].takenAtMs = takenAtMs
                caffeineRecords[idx].note = note
            } else {
                let newId = "caf_\(UUID().uuidString.prefix(8))"
                caffeineRecords.insert(
                    IntakeRecord(
                        id: newId,
                        drink: drink,
                        mg: mg,
                        category: category,
                        takenAtMs: takenAtMs,
                        note: note
                    ),
                    at: 0
                )
                inserted = [InsertedRecordRef(entityId: "entry", recordId: newId)]
            }
            let arena = try buildArena(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: nextViewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: nil
            )
            return ActionOutcome(
                arena: arena,
                navigation: .dismiss,
                toast: ToastMessage(message: "已保存咖啡因记录", tone: .positive),
                haptic: .success,
                viewState: nextViewState,
                mutated: true,
                insertedRecords: inserted
            )

        case ("caffeine_tracker", "delete_intake"):
            if let id = args["record_id"]?.stringValue ?? params["record_id"]?.stringValue {
                caffeineRecords.removeAll { $0.id == id }
            }
            let arena = try buildArena(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: nextViewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: nil
            )
            return ActionOutcome(
                arena: arena,
                navigation: viewId == "home" ? nil : .dismiss,
                toast: ToastMessage(message: "记录已删除", tone: .neutral),
                haptic: .warning,
                viewState: nextViewState,
                mutated: true,
                hadDelete: true
            )

        // MARK: Daily Ledger Actions
        case ("daily_ledger", "save_expense"):
            let title = (formDraft["title"]?.stringValue ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let amount = formDraft["amount"]?.doubleValue ?? 0
            var errors: [FieldError] = []
            if title.isEmpty {
                errors.append(FieldError(field: "title", message: "请输入消费项目"))
            }
            if amount <= 0 {
                errors.append(FieldError(field: "amount", message: "金额必须大于 0"))
            }
            if !errors.isEmpty {
                return ActionOutcome(fieldErrors: errors, haptic: .error)
            }
            let category = formDraft["category"]?.stringValue ?? "餐饮"
            let spentAtMs = formDraft["spent_at"]?.intValue ?? nowMs
            let note = formDraft["note"]?.stringValue ?? ""
            if let editId = params["record_id"]?.stringValue,
               let idx = ledgerRecords.firstIndex(where: { $0.id == editId }) {
                ledgerRecords[idx].title = title
                ledgerRecords[idx].amount = amount
                ledgerRecords[idx].category = category
                ledgerRecords[idx].spentAtMs = spentAtMs
                ledgerRecords[idx].note = note
            } else {
                ledgerRecords.insert(
                    ExpenseRecord(
                        id: "exp_\(UUID().uuidString.prefix(8))",
                        title: title,
                        amount: amount,
                        category: category,
                        spentAtMs: spentAtMs,
                        note: note
                    ),
                    at: 0
                )
            }
            let arena = try buildArena(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: nextViewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: nil
            )
            return ActionOutcome(
                arena: arena,
                navigation: .dismiss,
                toast: ToastMessage(message: "已保存账单", tone: .positive),
                haptic: .success,
                viewState: nextViewState
            )

        case ("daily_ledger", "delete_expense"):
            if let id = args["record_id"]?.stringValue ?? params["record_id"]?.stringValue {
                ledgerRecords.removeAll { $0.id == id }
            }
            let arena = try buildArena(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: nextViewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: nil
            )
            return ActionOutcome(
                arena: arena,
                navigation: viewId == "home" ? nil : .dismiss,
                toast: ToastMessage(message: "账单已删除", tone: .neutral),
                haptic: .warning,
                viewState: nextViewState
            )

        // MARK: Habit Pulse Actions
        case ("habit_pulse", "toggle_today_checkin"):
            let todayStart = startOfDayMs(for: nowMs, tzOffsetSecs: tzOffsetSecs)
            let tomorrowStart = todayStart + 86_400_000
            let toastMsg: String
            let haptic: HapticStyle
            if let idx = habitRecords.firstIndex(where: { $0.checkedAtMs >= todayStart && $0.checkedAtMs < tomorrowStart }) {
                habitRecords.remove(at: idx)
                toastMsg = "已撤销今日打卡"
                haptic = .light
            } else {
                habitRecords.insert(
                    CheckinRecord(
                        id: "hab_\(UUID().uuidString.prefix(8))",
                        habit: "力量训练 30 分钟",
                        durationMin: 30,
                        checkedAtMs: nowMs,
                        note: "今日达成"
                    ),
                    at: 0
                )
                toastMsg = "今日打卡成功，连续势能 +1"
                haptic = .success
            }
            let arena = try buildArena(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: nextViewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: nil
            )
            return ActionOutcome(
                arena: arena,
                toast: ToastMessage(message: toastMsg, tone: .positive),
                haptic: haptic,
                viewState: nextViewState
            )

        case ("habit_pulse", "save_checkin"):
            let habit = formDraft["habit"]?.stringValue ?? "力量训练 30 分钟"
            let duration = Int(formDraft["duration_min"]?.intValue ?? 0)
            if duration <= 0 {
                return ActionOutcome(
                    fieldErrors: [FieldError(field: "duration_min", message: "训练时长必须大于 0 分钟")],
                    haptic: .error
                )
            }
            let note = formDraft["note"]?.stringValue ?? ""
            habitRecords.insert(
                CheckinRecord(
                    id: "hab_\(UUID().uuidString.prefix(8))",
                    habit: habit,
                    durationMin: duration,
                    checkedAtMs: nowMs,
                    note: note
                ),
                at: 0
            )
            let arena = try buildArena(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: nextViewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: nil
            )
            return ActionOutcome(
                arena: arena,
                navigation: .dismiss,
                toast: ToastMessage(message: "打卡已记录", tone: .positive),
                haptic: .success,
                viewState: nextViewState
            )

        case ("habit_pulse", "delete_checkin"):
            if let id = args["record_id"]?.stringValue {
                habitRecords.removeAll { $0.id == id }
            }
            let arena = try buildArena(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: nextViewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: nil
            )
            return ActionOutcome(
                arena: arena,
                toast: ToastMessage(message: "打卡记录已移除", tone: .neutral),
                haptic: .warning,
                viewState: nextViewState
            )

        // MARK: Custom Shaper-created Islands
        case (_, "save_custom_item"):
            let title = (formDraft["title"]?.stringValue ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            if title.isEmpty {
                return ActionOutcome(
                    fieldErrors: [FieldError(field: "title", message: "标题不能为空")],
                    haptic: .error
                )
            }
            let detail = formDraft["detail"]?.stringValue ?? ""
            var list = customRecordsByIsland[islandId] ?? []
            list.insert(
                CustomIslandRecord(
                    id: "cus_\(UUID().uuidString.prefix(8))",
                    title: title,
                    detail: detail,
                    createdAtMs: nowMs
                ),
                at: 0
            )
            customRecordsByIsland[islandId] = list
            let arena = try buildArena(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: nextViewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: nil
            )
            return ActionOutcome(
                arena: arena,
                navigation: .dismiss,
                toast: ToastMessage(message: "已添加条目", tone: .positive),
                haptic: .success,
                viewState: nextViewState
            )

        default:
            throw HolmEngineError.actionNotFound(actionId)
        }
    }

    public func beginShape(
        islandId: String?,
        targetIrNodeId: String?,
        userInstruction: String
    ) async throws -> ShapeStep {
        if let islandId, !islands.contains(where: { $0.islandId == islandId }) {
            throw HolmEngineError.islandNotFound(islandId)
        }
        let sessionId = "shape_\(UUID().uuidString.prefix(8))"
        let session = ShapeSession(
            sessionId: sessionId,
            islandId: islandId,
            targetIrNodeId: targetIrNodeId,
            instructionHistory: [],
            refinementRound: 0,
            hasPendingCommit: false,
            pendingSummary: nil,
            pendingChanges: [],
            inFlightInstruction: userInstruction,
            inFlightTargetIrNodeId: targetIrNodeId,
            inFlightRound: 0,
            attempt: 1
        )
        shapeSessions[sessionId] = session

        let scopeText = targetIrNodeId.map { "局部节点：\($0)" } ?? (islandId == nil ? "新建小岛 (L3)" : "全岛改造")
        return .needLlm(
            sessionId: sessionId,
            attempt: 1,
            stageLabel: "正在生成修改方案",
            systemPrompt: "You are Holm Shaper. Output a valid Typed PatchBundle or IslandIr JSON.",
            userPrompt: "[\(scopeText)] 用户需求：\(userInstruction)"
        )
    }

    public func refineShape(
        sessionId: String,
        followUpInstruction: String,
        targetIrNodeId: String?
    ) async throws -> ShapeStep {
        guard var session = shapeSessions[sessionId] else {
            throw HolmEngineError.shapeSessionNotFound(sessionId)
        }
        guard session.inFlightInstruction == nil else {
            throw HolmEngineError.coreFailure("SessionBusy: 当前会话正在生成中")
        }
        guard session.hasPendingCommit else {
            throw HolmEngineError.invalidInput("当前会话尚未进入预览态，无法追问")
        }
        let trimmed = followUpInstruction.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            throw HolmEngineError.invalidInput("追问指令不能为空")
        }

        let nextRound = session.refinementRound + 1
        let effectiveTarget = targetIrNodeId ?? session.targetIrNodeId
        session.inFlightInstruction = trimmed
        session.inFlightTargetIrNodeId = effectiveTarget
        session.inFlightRound = nextRound
        session.attempt = 1
        shapeSessions[sessionId] = session

        let scopeText = effectiveTarget.map { "局部节点：\($0)" } ?? (session.isCreateIsland ? "新岛追问" : "全岛演进")
        let historyText = session.instructionHistory.joined(separator: "；")
        return .needLlm(
            sessionId: sessionId,
            attempt: 1,
            stageLabel: "正在基于预览追加微调 (第 \(nextRound) 轮)",
            systemPrompt: "You are Holm Shaper. Output a valid Typed PatchBundle JSON building upon the current candidate IR.",
            userPrompt: "[\(scopeText)] 历史指令：[\(historyText)]；第 \(nextRound) 轮追问：\(trimmed)"
        )
    }

    public func stepShape(sessionId: String, rawLlmOutput: String) async throws -> ShapeStep {
        guard var session = shapeSessions[sessionId] else {
            throw HolmEngineError.shapeSessionNotFound(sessionId)
        }
        guard let activeInstruction = session.inFlightInstruction else {
            throw HolmEngineError.invalidInput("当前会话没有进行中的生成轮次")
        }

        let normalized = rawLlmOutput.trimmingCharacters(in: .whitespacesAndNewlines)
        let shouldFailAttempt = normalized.contains("INVALID_PATCH") || normalized.isEmpty

        if shouldFailAttempt {
            let diagnostic = DiagnosticError(
                gate: "Gate2",
                path: "queries.invalid_expr",
                entity: session.islandId,
                fieldName: "amount",
                fieldType: "float",
                errorCode: "EXPR_INVALID_REF",
                message: "表达式引用了不存在的查询字段或格式不合法"
            )
            if session.attempt >= 6 {
                session.inFlightInstruction = nil
                session.inFlightTargetIrNodeId = nil
                session.attempt = 1
                if session.hasPendingCommit {
                    // Preserve previous valid pending preview when a follow-up refinement exhausts retries.
                    shapeSessions[sessionId] = session
                } else {
                    shapeSessions.removeValue(forKey: sessionId)
                }
                return .failed(
                    message: "自动修复 5 次后仍未通过校验闸门",
                    diagnostics: [diagnostic]
                )
            }
            session.attempt += 1
            shapeSessions[sessionId] = session
            let retryNumber = session.attempt - 1
            return .needLlm(
                sessionId: sessionId,
                attempt: session.attempt,
                stageLabel: "正在自动修复校验问题 (\(retryNumber)/5)",
                systemPrompt: "Fix the diagnostic errors and output a valid Holm PatchBundle JSON.",
                userPrompt: "Active instruction: \(activeInstruction)\nDiagnostic [\(diagnostic.gate)/\(diagnostic.errorCode)]: \(diagnostic.message)"
            )
        }

        let activeTarget = session.inFlightTargetIrNodeId ?? session.targetIrNodeId
        session.instructionHistory.append(activeInstruction)
        session.refinementRound = session.inFlightRound
        session.hasPendingCommit = true
        session.inFlightInstruction = nil
        session.inFlightTargetIrNodeId = nil
        session.attempt = 1

        let combinedInstruction = session.instructionHistory.joined(separator: " → ")
        let summary: String
        if session.isCreateIsland {
            let baseTitle = derivedIslandTitle(from: session.instructionHistory.first ?? activeInstruction)
            if session.refinementRound == 0 {
                summary = "新建小岛「\(baseTitle)」并通过 4 道静态闸门"
            } else {
                summary = "新建小岛「\(baseTitle)」· 累计 \(session.refinementRound + 1) 轮演进：\(combinedInstruction)"
            }
        } else {
            summary = "基于指令「\(combinedInstruction)」完成演进（Shadow Dry-Run 通过）"
        }

        var changeItems = session.pendingChanges
        if session.isCreateIsland && session.refinementRound == 0 {
            changeItems = [
                ChangeSummaryItem(
                    id: "chg_create_schema",
                    kind: .schemaChanged,
                    title: "新增数据实体 items",
                    detail: "包含 title (text)、detail (text)、created_at (timestamp)"
                ),
                ChangeSummaryItem(
                    id: "chg_create_home",
                    kind: .added,
                    title: "生成首页视图与录入表单",
                    detail: "MetricGrid + List + Form(create)"
                ),
            ]
        } else if session.refinementRound == 0 {
            changeItems = [
                ChangeSummaryItem(
                    id: "chg_patch_node_0",
                    kind: .modified,
                    title: activeTarget.map { "增强组件 \($0)" } ?? "增强首页视图结构",
                    detail: "注入实时状态提示卡片：\(activeInstruction)",
                    targetIrNodeId: activeTarget
                ),
            ]
        } else {
            changeItems.append(
                ChangeSummaryItem(
                    id: "chg_patch_node_\(session.refinementRound)",
                    kind: .modified,
                    title: activeTarget.map { "追问微调 \($0) (第 \(session.refinementRound) 轮)" } ?? "追问增强首页视图 (第 \(session.refinementRound) 轮)",
                    detail: activeInstruction,
                    targetIrNodeId: activeTarget
                )
            )
        }

        session.pendingSummary = summary
        session.pendingChanges = changeItems
        shapeSessions[sessionId] = session

        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let tz = Int32(TimeZone.current.secondsFromGMT())
        let previewArena: ResolvedArena
        if let islandId = session.islandId {
            previewArena = try buildArena(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: [:],
                nowMs: nowMs,
                tzOffsetSecs: tz,
                previewBanner: "Shaper 预览：\(combinedInstruction)"
            )
        } else {
            previewArena = buildCustomIslandArena(
                islandId: "preview_custom",
                name: derivedIslandTitle(from: session.instructionHistory.first ?? activeInstruction),
                records: [
                    CustomIslandRecord(
                        id: "mock_1",
                        title: "示例记录（端侧合成样本）",
                        detail: combinedInstruction,
                        createdAtMs: nowMs
                    ),
                ],
                viewId: "home",
                banner: "新岛沙箱预览"
            )
        }

        return .readyForPreview(
            sessionId: sessionId,
            summary: summary,
            changeItems: changeItems,
            diffCounts: DiffSummaryCounts(
                added: UInt32(changeItems.filter { $0.kind == .added }.count),
                modified: UInt32(changeItems.filter { $0.kind == .modified }.count),
                moved: 0,
                removed: UInt32(changeItems.filter { $0.kind == .removed }.count),
                schemaChanged: UInt32(changeItems.filter { $0.kind == .schemaChanged }.count)
            ),
            previewArena: previewArena,
            degradationNote: nil
        )
    }

    public func commitShape(sessionId: String) async throws -> RevisionInfo {
        guard let session = shapeSessions[sessionId] else {
            throw HolmEngineError.shapeSessionNotFound(sessionId)
        }
        guard session.inFlightInstruction == nil else {
            throw HolmEngineError.coreFailure("SessionBusy: 追问尚在进行中，无法提交")
        }
        shapeSessions.removeValue(forKey: sessionId)

        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let combinedInstruction = session.instructionHistory.joined(separator: " → ")
        let summary = session.pendingSummary ?? combinedInstruction

        if let islandId = session.islandId,
           let islandIdx = islands.firstIndex(where: { $0.islandId == islandId }) {
            let current = islands[islandIdx]
            let newSchemaRev = current.schemaRev + 1
            let newRevId = "rev_\(UUID().uuidString.prefix(8))"
            let newRev = RevisionInfo(
                revId: newRevId,
                parentRevId: current.headRevId,
                schemaRev: newSchemaRev,
                summary: summary,
                createdAtMs: nowMs,
                isHead: true
            )

            var history = revisionsByIsland[islandId] ?? []
            history = history.map {
                RevisionInfo(
                    revId: $0.revId,
                    parentRevId: $0.parentRevId,
                    schemaRev: $0.schemaRev,
                    summary: $0.summary,
                    createdAtMs: $0.createdAtMs,
                    isHead: false
                )
            }
            history.insert(newRev, at: 0)
            revisionsByIsland[islandId] = history

            islands[islandIdx] = IslandSummary(
                islandId: current.islandId,
                name: current.name,
                icon: current.icon,
                accent: current.accent,
                headRevId: newRevId,
                schemaRev: newSchemaRev,
                recordCount: current.recordCount,
                updatedAtMs: nowMs,
                description: current.description
            )

            if islandId == "caffeine_tracker" {
                caffeineHalfLifeBanner = combinedInstruction
            } else if islandId == "daily_ledger" {
                ledgerBudgetWarningThreshold = 800
            } else {
                customIslandBannerByIsland[islandId] = combinedInstruction
            }
            return newRev
        } else {
            let newIslandId = "custom_\(UUID().uuidString.prefix(6).lowercased())"
            let name = derivedIslandTitle(from: session.instructionHistory.first ?? summary)
            let newRevId = "rev_\(UUID().uuidString.prefix(8))"
            let rev = RevisionInfo(
                revId: newRevId,
                parentRevId: nil,
                schemaRev: 1,
                summary: summary,
                createdAtMs: nowMs,
                isHead: true
            )
            let island = IslandSummary(
                islandId: newIslandId,
                name: name,
                icon: "sparkles",
                accent: "sky",
                headRevId: newRevId,
                schemaRev: 1,
                recordCount: 0,
                updatedAtMs: nowMs,
                description: combinedInstruction
            )
            islands.append(island)
            revisionsByIsland[newIslandId] = [rev]
            customRecordsByIsland[newIslandId] = []
            customIslandBannerByIsland[newIslandId] = combinedInstruction
            return rev
        }
    }

    public func discardShape(sessionId: String) async throws {
        shapeSessions.removeValue(forKey: sessionId)
    }

    public func cancelRefine(sessionId: String) async throws {
        guard var session = shapeSessions[sessionId] else { return }
        if session.hasPendingCommit {
            session.inFlightInstruction = nil
            session.inFlightTargetIrNodeId = nil
            session.attempt = 1
            shapeSessions[sessionId] = session
        } else {
            shapeSessions.removeValue(forKey: sessionId)
        }
    }

    public func listRevisions(islandId: String) async throws -> [RevisionInfo] {
        guard let list = revisionsByIsland[islandId] else {
            throw HolmEngineError.islandNotFound(islandId)
        }
        return list
    }

    public func rollbackToRevision(islandId: String, revId: String) async throws -> RevisionInfo {
        guard let islandIdx = islands.firstIndex(where: { $0.islandId == islandId }),
              let history = revisionsByIsland[islandId],
              let target = history.first(where: { $0.revId == revId }) else {
            throw HolmEngineError.revisionNotFound(revId)
        }

        let current = islands[islandIdx]
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        // Per v3 §4.5: rollback allocates a brand-new monotonic schemaRev & revId and never deletes records.
        let newSchemaRev = (history.map(\.schemaRev).max() ?? current.schemaRev) + 1
        let newRevId = "rev_\(UUID().uuidString.prefix(8))"
        let newRev = RevisionInfo(
            revId: newRevId,
            parentRevId: current.headRevId,
            schemaRev: newSchemaRev,
            summary: "回滚至 v\(target.schemaRev)：\(target.summary)",
            createdAtMs: nowMs,
            isHead: true
        )

        var updatedHistory = history.map {
            RevisionInfo(
                revId: $0.revId,
                parentRevId: $0.parentRevId,
                schemaRev: $0.schemaRev,
                summary: $0.summary,
                createdAtMs: $0.createdAtMs,
                isHead: false
            )
        }
        updatedHistory.insert(newRev, at: 0)
        revisionsByIsland[islandId] = updatedHistory

        islands[islandIdx] = IslandSummary(
            islandId: current.islandId,
            name: current.name,
            icon: current.icon,
            accent: current.accent,
            headRevId: newRevId,
            schemaRev: newSchemaRev,
            recordCount: current.recordCount,
            updatedAtMs: nowMs,
            description: current.description
        )
        return newRev
    }

    public func exportIslandJson(islandId: String) async throws -> String {
        guard let island = islands.first(where: { $0.islandId == islandId }) else {
            throw HolmEngineError.islandNotFound(islandId)
        }
        let revisions = revisionsByIsland[islandId] ?? []

        struct ExportBundle<R: Codable>: Codable {
            let exportedAtMs: Int64
            let island: IslandSummary
            let revisions: [RevisionInfo]
            let records: [R]
        }

        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)

        let data: Data
        switch islandId {
        case "caffeine_tracker":
            data = try encoder.encode(ExportBundle(exportedAtMs: nowMs, island: island, revisions: revisions, records: caffeineRecords))
        case "daily_ledger":
            data = try encoder.encode(ExportBundle(exportedAtMs: nowMs, island: island, revisions: revisions, records: ledgerRecords))
        case "habit_pulse":
            data = try encoder.encode(ExportBundle(exportedAtMs: nowMs, island: island, revisions: revisions, records: habitRecords))
        default:
            data = try encoder.encode(
                ExportBundle(
                    exportedAtMs: nowMs,
                    island: island,
                    revisions: revisions,
                    records: customRecordsByIsland[islandId] ?? []
                )
            )
        }
        return String(decoding: data, as: UTF8.self)
    }

    private var deletedIslandTombstones: Set<String> = []
    private var starterIslandsSeededOnce: Bool = false

    public func deleteIsland(islandId: String, nowMs: Int64) async throws {
        guard let idx = islands.firstIndex(where: { $0.islandId == islandId }) else {
            throw HolmEngineError.islandNotFound(islandId)
        }
        islands.remove(at: idx)
        deletedIslandTombstones.insert(islandId)
        revisionsByIsland.removeValue(forKey: islandId)
        customRecordsByIsland.removeValue(forKey: islandId)
        customIslandBannerByIsland.removeValue(forKey: islandId)
        shapeSessions = shapeSessions.filter { $0.value.islandId != islandId }
        // Cascade island-scoped routines, runs, and Today Space pins while keeping global routines intact.
        let removedRoutineIds = Set(agentRoutines.values.filter { $0.islandId == islandId }.map(\.routineId))
        for rid in removedRoutineIds {
            agentRoutines.removeValue(forKey: rid)
        }
        agentRoutineRuns = agentRoutineRuns.filter { $0.value.islandId != islandId && !removedRoutineIds.contains($0.value.routineId) }
        todaySpacePins.removeValue(forKey: islandId)
        switch islandId {
        case "caffeine_tracker":
            caffeineRecords.removeAll()
            caffeineHalfLifeBanner = nil
        case "daily_ledger":
            ledgerRecords.removeAll()
            ledgerBudgetWarningThreshold = nil
        case "habit_pulse":
            habitRecords.removeAll()
        default:
            break
        }
    }

    public func reorderIslands(orderedIslandIds: [String]) async throws {
        var seen = Set<String>()
        let byId = Dictionary(uniqueKeysWithValues: islands.map { ($0.islandId, $0) })
        var reordered: [IslandSummary] = []
        reordered.reserveCapacity(islands.count)
        for id in orderedIslandIds {
            if let item = byId[id], seen.insert(id).inserted {
                reordered.append(item)
            }
        }
        for item in islands where seen.insert(item.islandId).inserted {
            reordered.append(item)
        }
        islands = reordered
    }

    public func deleteRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {
        switch islandId {
        case "caffeine_tracker":
            caffeineRecords.removeAll { $0.id == recordId }
        case "daily_ledger":
            ledgerRecords.removeAll { $0.id == recordId }
        case "habit_pulse":
            habitRecords.removeAll { $0.id == recordId }
        default:
            customRecordsByIsland[islandId]?.removeAll { $0.id == recordId }
        }
        refreshIslandRecordCounts()
    }

    public func restoreDeletedRecord(islandId: String, entityId: String, recordId: String, nowMs: Int64) async throws {}

    public func classifyTalkIntent(islandId: String, rawInput: String, lockedMode: TalkMode?) async throws -> TalkIntentResult {
        TalkIntentResult(mode: lockedMode ?? .log, confidence: .high, score: 1.0, reasonZh: "默认记录模式", reasonEn: "Default log mode", locked: lockedMode != nil)
    }

    public func answerLocalDataQuestion(islandId: String, rawQuestion: String, nowMs: Int64, tzOffsetSecs: Int32) async throws -> LocalQaAnswer {
        LocalQaAnswer(headlineZh: "暂未找到相关记录", headlineEn: "No matching records found yet", primaryValue: nil, unit: nil, matchedCount: 0, timeWindowLabel: "全部时间", breakdown: [], sourceQuerySummary: "mock")
    }

    public func getMcpIslandPermission(islandId: String) async throws -> McpIslandPermissionRecord {
        McpIslandPermissionRecord(islandId: islandId, canRead: true, canWriteData: false, canShapeIsland: false, updatedAt: 0, note: nil)
    }

    public func listMcpIslandPermissions() async throws -> [McpIslandPermissionRecord] { [] }

    public func setMcpIslandPermission(islandId: String, canRead: Bool, canWriteData: Bool, canShapeIsland: Bool, updatedAt: Int64, note: String?) async throws -> McpIslandPermissionRecord {
        McpIslandPermissionRecord(islandId: islandId, canRead: canRead, canWriteData: canWriteData, canShapeIsland: canShapeIsland, updatedAt: updatedAt, note: note)
    }

    public func listMcpAuditLogs(islandId: String?, limit: UInt32) async throws -> [McpAuditLogRecord] { [] }

    public func validateThemePackJson(rawJson: String) async throws -> ThemePackValidationResult {
        ThemePackValidationResult(valid: false, packId: nil, errorDetails: ["preview mock"])
    }

    public func importThemePack(rawJson: String, nowMs: Int64) async throws -> StoredThemePackRecord {
        throw HolmEngineError.invalidInput("preview mock does not support importing theme packs")
    }

    public func listThemePacks() async throws -> [StoredThemePackRecord] { [] }

    public func deleteThemePack(packId: String) async throws -> Bool { false }

    public func listEvolutionFrames(islandId: String) async throws -> [EvolutionFrameRecord] { [] }

    public func extractDominantColor(rgba32x32: Data, defaultAccentHex: String, einkMode: Bool) async throws -> ExtractedPaletteRecord {
        ExtractedPaletteRecord(accentHex: einkMode ? "#222222" : defaultAccentHex, foregroundHex: "#FFFFFF", surfaceTintHex: einkMode ? "#F5F5F5" : "#F4F6FA", fellBackToDefault: true, grayscaleDegraded: einkMode)
    }

    public func exportIslandToMarkdownFolder(islandId: String, entity: String, folderPath: String, nowMs: Int64) async throws -> HolmMarkdownSyncReport {
        HolmMarkdownSyncReport(exportedCount: 0, importedCount: 0, updatedCount: 0, skippedCount: 0, conflictPaths: [], warnings: [])
    }

    public func syncIslandWithMarkdownFolder(islandId: String, entity: String, folderPath: String, policy: HolmMarkdownConflictPolicy, nowMs: Int64) async throws -> HolmMarkdownSyncReport {
        HolmMarkdownSyncReport(exportedCount: 0, importedCount: 0, updatedCount: 0, skippedCount: 0, conflictPaths: [], warnings: [])
    }

    public func previewDataToIsland(rawBytes: Data, format: HolmDropDataFormat, titleHint: String?, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandDetailedPreview {
        HolmDataToIslandDetailedPreview(
            detectedFormat: format,
            suggestedName: islandNameOverride ?? titleHint ?? "新小岛",
            suggestedTheme: themeOverride ?? "native",
            suggestedPrimitive: primitiveOverride ?? "list",
            rowCount: 0,
            columnHeaders: [],
            fields: [],
            previewRows: [],
            draftIrJson: "{}",
            warnings: []
        )
    }

    public func previewMarkdownFolderToIsland(folderPath: String, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandDetailedPreview {
        HolmDataToIslandDetailedPreview(
            detectedFormat: .markdownFolder,
            suggestedName: islandNameOverride ?? "笔记小岛",
            suggestedTheme: themeOverride ?? "editorial_paper",
            suggestedPrimitive: primitiveOverride ?? "list",
            rowCount: 0,
            columnHeaders: [],
            fields: [],
            previewRows: [],
            draftIrJson: "{}",
            warnings: []
        )
    }

    public func createIslandFromData(rawBytes: Data, format: HolmDropDataFormat, titleHint: String?, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandCommitResult {
        throw HolmEngineError.invalidInput("preview mock does not support creating islands from data")
    }

    public func createIslandFromMarkdownFolder(folderPath: String, themeOverride: String?, primitiveOverride: String?, islandNameOverride: String?, nowMs: Int64, tzOffsetSecs: Int32) async throws -> HolmDataToIslandCommitResult {
        throw HolmEngineError.invalidInput("preview mock does not support creating islands from Markdown folders")
    }

    public func applyLayoutTweak(islandId: String, viewId: String, action: DirectLayoutTweakAction, nowMs: Int64, tzOffsetSecs: Int32) async throws -> DirectLayoutTweakOutcome {
        throw HolmEngineError.invalidInput("preview mock does not support layout tweaks")
    }

    public func forkIslandFromRevision(sourceIslandId: String, targetRevId: String, newIslandName: String?, copyRecords: Bool, nowMs: Int64) async throws -> ForkIslandResultModel {
        throw HolmEngineError.invalidInput("preview mock does not support branching islands")
    }

    public func exportThemePackJson(packId: String) async throws -> String {
        throw HolmEngineError.invalidInput("preview mock does not support exporting theme packs")
    }

    public func applyThemePackToIsland(islandId: String, packId: String, nowMs: Int64) async throws -> RevisionInfo {
        throw HolmEngineError.invalidInput("preview mock does not support applying theme packs")
    }

    public func clearIslandThemePack(islandId: String, nowMs: Int64) async throws -> RevisionInfo {
        throw HolmEngineError.invalidInput("preview mock does not support clearing theme packs")
    }

    public func restoreBuiltInSeeds() async throws -> [String] {
        var restored: [String] = []
        for seed in initialSeedIslands {
            if !islands.contains(where: { $0.islandId == seed.islandId }) {
                islands.append(seed)
                if let revs = initialSeedRevisions[seed.islandId] {
                    revisionsByIsland[seed.islandId] = revs
                }
                restored.append(seed.islandId)
            }
        }
        starterIslandsSeededOnce = true
        refreshIslandRecordCounts()
        return restored
    }

    public func seedMissingStarterIslandsOnce() async throws -> [String] {
        guard !starterIslandsSeededOnce else { return [] }
        var installed: [String] = []
        for seed in initialSeedIslands {
            if deletedIslandTombstones.contains(seed.islandId) {
                continue
            }
            if !islands.contains(where: { $0.islandId == seed.islandId }) {
                islands.append(seed)
                if let revs = initialSeedRevisions[seed.islandId] {
                    revisionsByIsland[seed.islandId] = revs
                }
                installed.append(seed.islandId)
            }
        }
        starterIslandsSeededOnce = true
        refreshIslandRecordCounts()
        return installed
    }

    // MARK: - v0.3.0 Stateful Mocks (Archipelago / Reminders / Theme / Blueprints)

    private var themesByIsland: [String: HolmThemeSpec] = [:]
    private var grantsByKey: [String: CrossIslandGrantRecord] = [:]
    private var reminderPrefsByScope: [String: IslandReminderPrefs] = [:]
    private var reminderFireLog: [ReminderFireLogRecord] = []

    public func listCrossIslandGrants(sourceIslandId: String?) async throws -> [CrossIslandGrantRecord] {
        let all = Array(grantsByKey.values).sorted { $0.id < $1.id }
        guard let sourceIslandId else { return all }
        return all.filter { $0.sourceIslandId == sourceIslandId }
    }

    public func setCrossIslandGrant(
        sourceIslandId: String,
        targetIslandId: String,
        capability: CrossIslandCapability,
        enabled: Bool,
        note: String?
    ) async throws {
        guard sourceIslandId != targetIslandId else {
            throw HolmEngineError.invalidInput("不能向小岛自身授予跨岛写权限")
        }
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let key = "\(sourceIslandId)->\(targetIslandId):\(capability.rawValue)"
        let existing = grantsByKey[key]
        grantsByKey[key] = CrossIslandGrantRecord(
            sourceIslandId: sourceIslandId,
            targetIslandId: targetIslandId,
            capability: capability,
            grantedAtMs: existing?.grantedAtMs ?? nowMs,
            revokedAtMs: enabled ? nil : nowMs,
            note: note ?? existing?.note
        )
    }

    public func listIslandSchemaSummary(islandId: String) async throws -> IslandSchemaBrief {
        guard let island = islands.first(where: { $0.islandId == islandId }) else {
            throw HolmEngineError.islandNotFound(islandId)
        }
        return IslandSchemaBrief(islandId: island.islandId, name: island.name)
    }

    public func computeReminderSchedule(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        horizonDays: UInt32
    ) async throws -> [ScheduledReminder] { [] }

    public func evaluateThresholdReminders(
        islandId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> [TriggeredReminder] { [] }

    public func getReminderPrefs(scopeId: String) async throws -> IslandReminderPrefs {
        reminderPrefsByScope[scopeId] ?? IslandReminderPrefs(scopeId: scopeId, enabled: true)
    }

    public func setReminderPrefs(
        scopeId: String,
        enabled: Bool,
        quietStartMin: Int32?,
        quietEndMin: Int32?,
        nowMs: Int64
    ) async throws {
        reminderPrefsByScope[scopeId] = IslandReminderPrefs(
            scopeId: scopeId,
            enabled: enabled,
            quietStartMin: quietStartMin,
            quietEndMin: quietEndMin,
            updatedAtMs: nowMs
        )
    }

    public func listIslandReminders(islandId: String) async throws -> [ReminderSpecSummary] { [] }

    public func listReminderFireLog(islandId: String, limit: UInt32) async throws -> [ReminderFireLogRecord] {
        Array(reminderFireLog.filter { $0.islandId == islandId }.prefix(Int(limit)))
    }

    public func recordReminderFired(
        dedupKey: String,
        islandId: String,
        reminderId: String,
        firedAtMs: Int64,
        windowBucket: String
    ) async throws -> Bool {
        if reminderFireLog.contains(where: { $0.dedupKey == dedupKey }) {
            return false
        }
        reminderFireLog.insert(
            ReminderFireLogRecord(
                dedupKey: dedupKey,
                islandId: islandId,
                reminderId: reminderId,
                firedAtMs: firedAtMs,
                windowBucket: windowBucket
            ),
            at: 0
        )
        return true
    }

    public func listGalleryTemplates() async throws -> [GalleryTemplateInfo] {
        [
            GalleryTemplateInfo(slug: "caffeine_rhythm", style: "bento_glass", accent: "amber", zhName: "咖啡因追踪", enName: "Caffeine Rhythm"),
            GalleryTemplateInfo(slug: "reading_notes", style: "editorial_paper", accent: "brown", zhName: "纸墨读书志", enName: "Reading Notes"),
            GalleryTemplateInfo(slug: "monthly_budget", style: "swiss_brutal", accent: "orange", zhName: "波普月度预算", enName: "Monthly Budget"),
            GalleryTemplateInfo(slug: "fitness_pr", style: "cyber_telemetry", accent: "cyan", zhName: "暗夜健身 PR", enName: "Fitness PR"),
            GalleryTemplateInfo(slug: "minimal_habits", style: "eink_mono", accent: "gray", zhName: "墨水极简习惯", enName: "Minimal Habits"),
            GalleryTemplateInfo(slug: "sub_manager", style: "native", accent: "blue", zhName: "订阅管家", enName: "Subscription Manager"),
        ]
    }

    public func encodeIslandBlueprint(
        islandId: String,
        gallerySlug: String?,
        stripCrossIslandWrites: Bool
    ) async throws -> EncodedBlueprintBundle {
        guard let island = islands.first(where: { $0.islandId == islandId }) else {
            throw HolmEngineError.islandNotFound(islandId)
        }
        let slug = gallerySlug ?? islandId
        let link = "holm://gallery?slug=\(slug)"
        let theme = themesByIsland[islandId] ?? .default
        let style = BlueprintThemeStyle(rawValue: theme.style.rawValue) ?? .native
        return EncodedBlueprintBundle(
            tier: gallerySlug != nil ? .tier1Gallery : .tier2CompactQr,
            islandId: island.islandId,
            islandName: island.name,
            themeStyle: style,
            accent: theme.accent ?? island.accent,
            qrPayload: link,
            clipboardPayload: link,
            uriByteLen: UInt64(link.utf8.count),
            compressedByteLen: UInt64(link.utf8.count),
            uncompressedByteLen: UInt64(link.utf8.count)
        )
    }

    public func previewImportBlueprint(
        payload: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> BlueprintImportPreviewResult {
        throw HolmEngineError.coreFailure("预览模式暂不支持解析外部蓝图")
    }

    public func commitImportBlueprint(
        payload: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> IslandSummary {
        throw HolmEngineError.coreFailure("预览模式暂不支持克隆外部蓝图")
    }

    public func renderAgentSandboxPreview(
        previewId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) async throws -> ResolvedArena {
        if let islandId = shapeSessions[previewId]?.islandId,
           islands.contains(where: { $0.islandId == islandId }) {
            return try buildArena(
                islandId: islandId,
                viewId: "home",
                params: [:],
                viewState: [:],
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: "沙盒预览"
            )
        }
        if let firstIsland = islands.first {
            return try buildArena(
                islandId: firstIsland.islandId,
                viewId: "home",
                params: [:],
                viewState: [:],
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: "沙盒预览"
            )
        }
        return buildCustomIslandArena(
            islandId: "preview_sandbox",
            name: "沙盒预览",
            records: [],
            viewId: "home",
            banner: "沙盒预览"
        )
    }

    public func getIslandTheme(islandId: String) async throws -> HolmThemeSpec {
        themesByIsland[islandId] ?? .default
    }

    public func setIslandTheme(
        islandId: String,
        theme: HolmThemeSpec,
        nowMs: Int64
    ) async throws -> RevisionInfo {
        guard let island = islands.first(where: { $0.islandId == islandId }) else {
            throw HolmEngineError.islandNotFound(islandId)
        }
        themesByIsland[islandId] = theme
        let rev = RevisionInfo(
            revId: "rev_theme_\(nowMs)",
            islandId: islandId,
            parentRevId: island.headRevId,
            schemaRev: island.schemaRev,
            summary: "更新主题为 \(theme.style.rawValue)",
            createdAtMs: nowMs,
            isHead: true
        )
        var revs = revisionsByIsland[islandId] ?? []
        revs.insert(rev, at: 0)
        revisionsByIsland[islandId] = revs
        return rev
    }

    // MARK: - Arena Builders

    private func nextSeq() -> UInt64 {
        seqCounter += 1
        return seqCounter
    }

    private func refreshIslandRecordCounts() {
        islands = islands.map { island in
            let count: Int
            switch island.islandId {
            case "caffeine_tracker":
                count = caffeineRecords.count
            case "daily_ledger":
                count = ledgerRecords.count
            case "habit_pulse":
                count = habitRecords.count
            default:
                count = customRecordsByIsland[island.islandId]?.count ?? 0
            }
            return IslandSummary(
                islandId: island.islandId,
                name: island.name,
                icon: island.icon,
                accent: island.accent,
                headRevId: island.headRevId,
                schemaRev: island.schemaRev,
                recordCount: count,
                updatedAtMs: island.updatedAtMs,
                description: island.description
            )
        }
    }

    private func buildArena(
        islandId: String,
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        nowMs: Int64,
        tzOffsetSecs: Int32,
        previewBanner: String?
    ) throws -> ResolvedArena {
        switch islandId {
        case "caffeine_tracker":
            return try buildCaffeineArena(
                viewId: viewId,
                params: params,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: previewBanner ?? caffeineHalfLifeBanner
            )
        case "daily_ledger":
            return try buildLedgerArena(
                viewId: viewId,
                params: params,
                viewState: viewState,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: previewBanner
            )
        case "habit_pulse":
            return try buildHabitArena(
                viewId: viewId,
                nowMs: nowMs,
                tzOffsetSecs: tzOffsetSecs,
                previewBanner: previewBanner
            )
        default:
            guard let summary = islands.first(where: { $0.islandId == islandId }) else {
                throw HolmEngineError.islandNotFound(islandId)
            }
            return buildCustomIslandArena(
                islandId: islandId,
                name: summary.name,
                records: customRecordsByIsland[islandId] ?? [],
                viewId: viewId,
                banner: previewBanner ?? customIslandBannerByIsland[islandId]
            )
        }
    }

    private func buildCaffeineArena(
        viewId: String,
        params: [String: HolmValue],
        nowMs: Int64,
        tzOffsetSecs: Int32,
        previewBanner: String?
    ) throws -> ResolvedArena {
        var builder = ArenaBuilder(snapshotSeq: nextSeq(), refreshPolicy: .onMinuteTick)

        if viewId == "add_intake" || viewId == "edit_intake" {
            let recordId = params["record_id"]?.stringValue
            let existing = recordId.flatMap { id in caffeineRecords.first(where: { $0.id == id }) }
            let isEdit = viewId == "edit_intake" && existing != nil

            let fieldDefaults: [String: HolmValue] = [
                "drink": .text(""),
                "mg": .int(100),
                "category": .text("coffee"),
                "taken_at": .timestampMs(nowMs),
                "note": .text(""),
            ]
            let initialValues: [String: HolmValue]
            if let existing {
                initialValues = [
                    "drink": .text(existing.drink),
                    "mg": .int(Int64(existing.mg)),
                    "category": .text(existing.category),
                    "taken_at": .timestampMs(existing.takenAtMs),
                    "note": .text(existing.note),
                ]
            } else {
                initialValues = [:]
            }

            let fields = [
                builder.append(
                    irNodeId: "f_drink",
                    renderId: "f_drink",
                    kind: .fieldInput(FieldInputProps(field: "drink", label: "饮品名称", placeholder: "例如：冰美式", fieldType: .text, required: true))
                ),
                builder.append(
                    irNodeId: "f_mg",
                    renderId: "f_mg",
                    kind: .fieldInput(FieldInputProps(field: "mg", label: "咖啡因含量 (mg)", placeholder: "100", fieldType: .integer, required: true, defaultValue: .int(100)))
                ),
                builder.append(
                    irNodeId: "f_category",
                    renderId: "f_category",
                    kind: .fieldInput(FieldInputProps(
                        field: "category",
                        label: "类别",
                        fieldType: .enumOptions([
                            EnumOption(value: "coffee", label: "咖啡"),
                            EnumOption(value: "tea", label: "茶饮"),
                            EnumOption(value: "energy", label: "功能饮料"),
                        ]),
                        defaultValue: .text("coffee")
                    ))
                ),
                builder.append(
                    irNodeId: "f_taken_at",
                    renderId: "f_taken_at",
                    kind: .fieldInput(FieldInputProps(field: "taken_at", label: "饮用时间", fieldType: .datetime, defaultValue: .timestampMs(nowMs)))
                ),
                builder.append(
                    irNodeId: "f_note",
                    renderId: "f_note",
                    kind: .fieldInput(FieldInputProps(field: "note", label: "备注", placeholder: "可选", fieldType: .text))
                ),
            ]

            let formIdx = builder.append(
                irNodeId: "intake_form",
                renderId: "intake_form",
                kind: .form(FormProps(
                    entity: "intakes",
                    mode: isEdit ? .edit : .create,
                    recordId: existing?.id,
                    submitActionId: "save_intake",
                    submitLabel: isEdit ? "更新记录" : "保存摄入",
                    initialValues: initialValues,
                    fieldDefaults: fieldDefaults
                )),
                children: fields
            )

            var bodyChildren = [formIdx]
            if let existing {
                let deleteBtn = builder.append(
                    irNodeId: "btn_delete_intake",
                    renderId: "btn_delete_intake",
                    kind: .button(ButtonProps(
                        label: "删除该记录",
                        icon: "trash",
                        variant: .destructive,
                        action: ActionInvocation(
                            actionId: "delete_intake",
                            args: ["record_id": .text(existing.id)],
                            confirm: ConfirmSpec(
                                title: "删除咖啡因记录？",
                                message: "将软删除「\(existing.drink)」，可在 Time Machine 或导出中恢复。",
                                confirmLabel: "删除",
                                cancelLabel: "取消",
                                isDestructive: true
                            )
                        )
                    ))
                )
                bodyChildren.append(deleteBtn)
            }

            let root = builder.append(
                irNodeId: "page_form",
                renderId: "page_form",
                kind: .page(PageProps(title: isEdit ? "编辑记录" : "记一杯咖啡")),
                children: bodyChildren
            )
            return builder.build(rootIndex: root)
        }

        guard viewId == "home" else {
            throw HolmEngineError.viewNotFound(viewId)
        }

        let todayStart = startOfDayMs(for: nowMs, tzOffsetSecs: tzOffsetSecs)
        let todayMg = caffeineRecords
            .filter { $0.takenAtMs >= todayStart }
            .reduce(0) { $0 + $1.mg }
        let activeMg = caffeineRecords.reduce(0.0) { acc, item in
            let hours = max(0.0, Double(nowMs - item.takenAtMs) / 3_600_000.0)
            guard hours < 48 else { return acc }
            return acc + Double(item.mg) * pow(0.5, hours / 5.0)
        }
        let remainingBudget = max(0, 400 - todayMg)

        var sectionNodes: [UInt32] = []

        if let previewBanner {
            let bannerText = builder.append(
                irNodeId: "shaper_note_text",
                renderId: "shaper_note_text",
                kind: .text(TextProps(content: previewBanner, style: .footnote, tone: .accent))
            )
            sectionNodes.append(
                builder.append(
                    irNodeId: "sec_shaper_banner",
                    renderId: "sec_shaper_banner",
                    kind: .section(SectionProps(title: "AI 演进增强", aiEditable: false)),
                    children: [bannerText]
                )
            )
        }

        let m1 = builder.append(
            irNodeId: "metric_active",
            renderId: "metric_active",
            kind: .metricCard(MetricCardProps(
                label: "当前体内残留",
                value: "\(Int(activeMg.rounded())) mg",
                subtitle: "按 5h 半衰期实时估算",
                icon: "coffee_cup",
                tone: activeMg > 200 ? .warning : .accent
            ))
        )
        let m2 = builder.append(
            irNodeId: "metric_today",
            renderId: "metric_today",
            kind: .metricCard(MetricCardProps(
                label: "今日已摄入",
                value: "\(todayMg) mg",
                subtitle: "安全上限 400 mg",
                icon: "flame",
                tone: todayMg > 400 ? .critical : .positive
            ))
        )
        let m3 = builder.append(
            irNodeId: "metric_budget",
            renderId: "metric_budget",
            kind: .metricCard(MetricCardProps(
                label: "今日余量",
                value: "\(remainingBudget) mg",
                subtitle: remainingBudget == 0 ? "已达每日建议上限" : "大约还可喝 \(max(1, remainingBudget / 100)) 杯",
                icon: "check",
                tone: remainingBudget == 0 ? .warning : .neutral
            ))
        )
        let grid = builder.append(
            irNodeId: "metrics_grid",
            renderId: "metrics_grid",
            kind: .metricGrid(MetricGridProps(columns: 3)),
            children: [m1, m2, m3]
        )
        sectionNodes.append(
            builder.append(
                irNodeId: "sec_metrics",
                renderId: "sec_metrics",
                kind: .section(SectionProps(title: "实时咖啡因雷达", subtitle: "每分钟自动衰减重算")),
                children: [grid]
            )
        )

        let chipDefs: [(String, String, Int, String)] = [
            ("chip_espresso", "浓缩 +75mg", 75, "coffee"),
            ("chip_americano", "美式 +150mg", 150, "coffee"),
            ("chip_latte", "拿铁 +100mg", 100, "coffee"),
            ("chip_matcha", "抹茶 +60mg", 60, "tea"),
        ]
        let chipIndices = chipDefs.map { id, label, mg, cat in
            builder.append(
                irNodeId: id,
                renderId: id,
                kind: .chipItem(ChipItemProps(
                    label: label,
                    icon: "coffee_cup",
                    tone: .accent,
                    action: ActionInvocation(
                        actionId: "quick_add",
                        args: [
                            "drink": .text(label.components(separatedBy: " ").first ?? label),
                            "mg": .int(Int64(mg)),
                            "category": .text(cat),
                        ]
                    )
                ))
            )
        }
        let chips = builder.append(
            irNodeId: "quick_chips",
            renderId: "quick_chips",
            kind: .actionChips(ActionChipsProps(scrollable: true)),
            children: chipIndices
        )
        sectionNodes.append(
            builder.append(
                irNodeId: "sec_quick",
                renderId: "sec_quick",
                kind: .section(SectionProps(title: "一键快记")),
                children: [chips]
            )
        )

        let chartPoints = last7DayBuckets(nowMs: nowMs, tzOffsetSecs: tzOffsetSecs) { dayStart, dayEnd in
            Double(caffeineRecords.filter { $0.takenAtMs >= dayStart && $0.takenAtMs < dayEnd }.reduce(0) { $0 + $1.mg })
        }
        let chart = builder.append(
            irNodeId: "caffeine_7d_chart",
            renderId: "caffeine_7d_chart",
            kind: .chart(ChartProps(
                chartType: .bar,
                title: "近 7 日摄入趋势 (mg)",
                yLabel: "mg",
                points: chartPoints,
                thresholdLine: ChartThreshold(value: 400, label: "400mg 警戒线", tone: .warning),
                tone: .accent
            ))
        )
        sectionNodes.append(
            builder.append(
                irNodeId: "sec_chart",
                renderId: "sec_chart",
                kind: .section(SectionProps(title: "趋势洞察")),
                children: [chart]
            )
        )

        let emptyIdx = builder.append(
            irNodeId: "caffeine_empty",
            renderId: "caffeine_empty",
            kind: .emptyState(EmptyStateProps(
                icon: "coffee_cup",
                title: "暂无摄入记录",
                message: "点击上方快捷芯片或右上角 + 记下今天的第一杯。",
                actionLabel: "记一杯",
                action: ActionInvocation(actionId: "open_sheet", args: ["view_id": .text("add_intake")])
            ))
        )
        let rowIndices = caffeineRecords.map { rec in
            builder.append(
                irNodeId: "caffeine_row",
                renderId: "caffeine_row#\(rec.id)",
                kind: .recordRow(RecordRowProps(
                    recordKey: rec.id,
                    title: rec.drink,
                    subtitle: formatRelativeTime(ms: rec.takenAtMs, nowMs: nowMs) + (rec.note.isEmpty ? "" : " · \(rec.note)"),
                    trailing: "\(rec.mg) mg",
                    badge: rec.category == "tea" ? "茶饮" : "咖啡",
                    badgeTone: .accent,
                    icon: "coffee_cup",
                    onTapAction: ActionInvocation(
                        actionId: "open_sheet",
                        args: ["view_id": .text("edit_intake"), "record_id": .text(rec.id)]
                    ),
                    onDeleteAction: ActionInvocation(
                        actionId: "delete_intake",
                        args: ["record_id": .text(rec.id)],
                        confirm: ConfirmSpec(
                            title: "确认删除「\(rec.drink)」？",
                            message: "删除后将重新计算体内残留咖啡因。",
                            confirmLabel: "删除",
                            cancelLabel: "取消",
                            isDestructive: true
                        )
                    )
                ))
            )
        }
        let listIdx = builder.append(
            irNodeId: "caffeine_list",
            renderId: "caffeine_list",
            kind: .list(ListProps(emptyStateIndex: emptyIdx, onDeleteActionId: "delete_intake")),
            children: rowIndices
        )
        sectionNodes.append(
            builder.append(
                irNodeId: "sec_history",
                renderId: "sec_history",
                kind: .section(SectionProps(title: "摄入明细", subtitle: "点击行可编辑，左滑或右键删除")),
                children: [listIdx]
            )
        )

        let addToolbar = builder.append(
            irNodeId: "tb_add_caffeine",
            renderId: "tb_add_caffeine",
            kind: .iconButton(IconButtonProps(
                icon: "add",
                accessibilityLabel: "新增咖啡因记录",
                shortcut: "n",
                action: ActionInvocation(actionId: "open_sheet", args: ["view_id": .text("add_intake")])
            ))
        )

        let root = builder.append(
            irNodeId: "page_home",
            renderId: "page_home",
            kind: .page(PageProps(title: "咖啡因雷达", subtitle: "半衰期实时追踪", desktopLayout: "split", toolbarIndices: [addToolbar])),
            children: sectionNodes
        )
        return builder.build(rootIndex: root)
    }

    private func buildLedgerArena(
        viewId: String,
        params: [String: HolmValue],
        viewState: [String: HolmValue],
        nowMs: Int64,
        tzOffsetSecs: Int32,
        previewBanner: String?
    ) throws -> ResolvedArena {
        var builder = ArenaBuilder(snapshotSeq: nextSeq(), refreshPolicy: .onMutationOnly)

        if viewId == "add_expense" || viewId == "edit_expense" {
            let recordId = params["record_id"]?.stringValue
            let existing = recordId.flatMap { id in ledgerRecords.first(where: { $0.id == id }) }
            let isEdit = viewId == "edit_expense" && existing != nil

            let fieldDefaults: [String: HolmValue] = [
                "title": .text(""),
                "amount": .float(0),
                "category": .text("餐饮"),
                "spent_at": .timestampMs(nowMs),
                "note": .text(""),
            ]
            let initialValues: [String: HolmValue]
            if let existing {
                initialValues = [
                    "title": .text(existing.title),
                    "amount": .float(existing.amount),
                    "category": .text(existing.category),
                    "spent_at": .timestampMs(existing.spentAtMs),
                    "note": .text(existing.note),
                ]
            } else {
                initialValues = [:]
            }

            let fields = [
                builder.append(
                    irNodeId: "f_exp_title",
                    renderId: "f_exp_title",
                    kind: .fieldInput(FieldInputProps(field: "title", label: "消费项目", placeholder: "例如：午间简餐", fieldType: .text, required: true))
                ),
                builder.append(
                    irNodeId: "f_exp_amount",
                    renderId: "f_exp_amount",
                    kind: .fieldInput(FieldInputProps(field: "amount", label: "金额 (¥)", placeholder: "0.00", fieldType: .number, required: true))
                ),
                builder.append(
                    irNodeId: "f_exp_cat",
                    renderId: "f_exp_cat",
                    kind: .fieldInput(FieldInputProps(
                        field: "category",
                        label: "分类",
                        fieldType: .enumOptions([
                            EnumOption(value: "餐饮", label: "餐饮"),
                            EnumOption(value: "交通", label: "交通"),
                            EnumOption(value: "居家", label: "居家"),
                            EnumOption(value: "娱乐", label: "娱乐"),
                        ]),
                        defaultValue: .text("餐饮")
                    ))
                ),
                builder.append(
                    irNodeId: "f_exp_date",
                    renderId: "f_exp_date",
                    kind: .fieldInput(FieldInputProps(field: "spent_at", label: "消费日期", fieldType: .date, defaultValue: .timestampMs(nowMs)))
                ),
                builder.append(
                    irNodeId: "f_exp_note",
                    renderId: "f_exp_note",
                    kind: .fieldInput(FieldInputProps(field: "note", label: "备注", placeholder: "可选", fieldType: .text))
                ),
            ]

            let formIdx = builder.append(
                irNodeId: "expense_form",
                renderId: "expense_form",
                kind: .form(FormProps(
                    entity: "expenses",
                    mode: isEdit ? .edit : .create,
                    recordId: existing?.id,
                    submitActionId: "save_expense",
                    submitLabel: isEdit ? "更新账单" : "记一笔",
                    initialValues: initialValues,
                    fieldDefaults: fieldDefaults
                )),
                children: fields
            )
            var children = [formIdx]
            if let existing {
                let deleteBtn = builder.append(
                    irNodeId: "btn_delete_exp",
                    renderId: "btn_delete_exp",
                    kind: .button(ButtonProps(
                        label: "删除该账单",
                        icon: "trash",
                        variant: .destructive,
                        action: ActionInvocation(
                            actionId: "delete_expense",
                            args: ["record_id": .text(existing.id)],
                            confirm: ConfirmSpec(
                                title: "确认删除账单？",
                                message: "将删除「\(existing.title)」(¥\(String(format: "%.2f", existing.amount)))。",
                                confirmLabel: "删除",
                                cancelLabel: "取消",
                                isDestructive: true
                            )
                        )
                    ))
                )
                children.append(deleteBtn)
            }
            let root = builder.append(
                irNodeId: "page_expense_form",
                renderId: "page_expense_form",
                kind: .page(PageProps(title: isEdit ? "编辑账单" : "新增消费")),
                children: children
            )
            return builder.build(rootIndex: root)
        }

        guard viewId == "home" else {
            throw HolmEngineError.viewNotFound(viewId)
        }

        let monthOffset = Int(viewState["month_offset"]?.intValue ?? 0)
        let selectedCategory = viewState["selected_category"]?.stringValue ?? "全部"
        let searchQuery = (viewState["search"]?.stringValue ?? "").trimmingCharacters(in: .whitespacesAndNewlines)

        let (monthLabel, monthFiltered) = filterByMonthOffset(
            records: ledgerRecords,
            offset: monthOffset,
            nowMs: nowMs,
            tzOffsetSecs: tzOffsetSecs
        )
        let monthTotal = monthFiltered.reduce(0.0) { $0 + $1.amount }
        let filteredRecords = monthFiltered.filter { rec in
            let matchesCategory = (selectedCategory == "全部") || (rec.category == selectedCategory)
            let matchesSearch = searchQuery.isEmpty
                || rec.title.localizedCaseInsensitiveContains(searchQuery)
                || rec.category.localizedCaseInsensitiveContains(searchQuery)
                || rec.note.localizedCaseInsensitiveContains(searchQuery)
            return matchesCategory && matchesSearch
        }

        var sections: [UInt32] = []
        if let previewBanner {
            let textIdx = builder.append(
                irNodeId: "ledger_banner_txt",
                renderId: "ledger_banner_txt",
                kind: .text(TextProps(content: previewBanner, style: .footnote, tone: .accent))
            )
            sections.append(
                builder.append(
                    irNodeId: "sec_ledger_banner",
                    renderId: "sec_ledger_banner",
                    kind: .section(SectionProps(title: "AI 演进增强", aiEditable: false)),
                    children: [textIdx]
                )
            )
        }

        let prevMonthBtn = builder.append(
            irNodeId: "btn_prev_month",
            renderId: "btn_prev_month",
            kind: .iconButton(IconButtonProps(
                icon: "chevron_left",
                accessibilityLabel: "上个月",
                action: ActionInvocation(actionId: "set_state", args: ["key": .text("month_offset"), "delta": .int(-1)])
            ))
        )
        let monthTitle = builder.append(
            irNodeId: "txt_month_label",
            renderId: "txt_month_label",
            kind: .text(TextProps(content: monthLabel, style: .headline, tone: .neutral))
        )
        let nextMonthBtn = builder.append(
            irNodeId: "btn_next_month",
            renderId: "btn_next_month",
            kind: .iconButton(IconButtonProps(
                icon: "chevron_right",
                accessibilityLabel: "下个月",
                disabled: monthOffset >= 0,
                action: ActionInvocation(actionId: "set_state", args: ["key": .text("month_offset"), "delta": .int(1)])
            ))
        )
        let monthSwitcher = builder.append(
            irNodeId: "month_switcher",
            renderId: "month_switcher",
            kind: .hStack(StackProps(spacing: 12, alignment: .center)),
            children: [prevMonthBtn, monthTitle, nextMonthBtn]
        )

        let searchIdx = builder.append(
            irNodeId: "ledger_search",
            renderId: "ledger_search",
            kind: .searchBar(SearchBarProps(stateKey: "search", placeholder: "搜索消费项目、分类或备注", currentValue: viewState["search"]?.stringValue ?? ""))
        )

        let cats = ["全部", "餐饮", "交通", "居家", "娱乐"]
        let catChipIndices = cats.map { cat in
            builder.append(
                irNodeId: "chip_cat_\(cat)",
                renderId: "chip_cat_\(cat)",
                kind: .chipItem(ChipItemProps(
                    label: cat,
                    selected: selectedCategory == cat,
                    tone: .positive,
                    action: ActionInvocation(actionId: "set_state", args: ["key": .text("selected_category"), "value": .text(cat)])
                ))
            )
        }
        let catChips = builder.append(
            irNodeId: "ledger_cat_chips",
            renderId: "ledger_cat_chips",
            kind: .actionChips(ActionChipsProps(scrollable: true)),
            children: catChipIndices
        )
        let filterStack = builder.append(
            irNodeId: "ledger_filter_stack",
            renderId: "ledger_filter_stack",
            kind: .vStack(StackProps(spacing: 10, alignment: .leading)),
            children: [monthSwitcher, searchIdx, catChips]
        )
        sections.append(
            builder.append(
                irNodeId: "sec_ledger_filters",
                renderId: "sec_ledger_filters",
                kind: .section(SectionProps(title: "账期与筛选")),
                children: [filterStack]
            )
        )

        let overBudget = ledgerBudgetWarningThreshold.map { monthTotal > $0 } ?? false
        let m1 = builder.append(
            irNodeId: "led_metric_total",
            renderId: "led_metric_total",
            kind: .metricCard(MetricCardProps(
                label: "本月支出",
                value: String(format: "¥%.2f", monthTotal),
                subtitle: overBudget ? "已超出预算提醒线" : "\(monthFiltered.count) 笔消费",
                icon: "wallet",
                tone: overBudget ? .warning : .positive
            ))
        )
        let m2 = builder.append(
            irNodeId: "led_metric_filtered",
            renderId: "led_metric_filtered",
            kind: .metricCard(MetricCardProps(
                label: "当前筛选",
                value: String(format: "¥%.2f", filteredRecords.reduce(0.0) { $0 + $1.amount }),
                subtitle: "\(filteredRecords.count) 笔命中",
                icon: "filter",
                tone: .neutral
            ))
        )
        let grid = builder.append(
            irNodeId: "ledger_metrics",
            renderId: "ledger_metrics",
            kind: .metricGrid(MetricGridProps(columns: 2)),
            children: [m1, m2]
        )
        sections.append(
            builder.append(
                irNodeId: "sec_ledger_metrics",
                renderId: "sec_ledger_metrics",
                kind: .section(SectionProps(title: "月度汇总")),
                children: [grid]
            )
        )

        // Category breakdown with RecordRow.progress
        let grouped = Dictionary(grouping: monthFiltered, by: \.category)
            .map { (cat, items) -> (String, Double, Int) in
                (cat, items.reduce(0.0) { $0 + $1.amount }, items.count)
            }
            .sorted { $0.1 > $1.1 }

        let catEmpty = builder.append(
            irNodeId: "cat_empty",
            renderId: "cat_empty",
            kind: .emptyState(EmptyStateProps(icon: "chart", title: "本月暂无消费", message: "切换月份或记一笔新账单。"))
        )
        let catRows = grouped.map { cat, subtotal, count in
            let ratio = monthTotal > 0 ? subtotal / monthTotal : 0
            return builder.append(
                irNodeId: "cat_row",
                renderId: "cat_row#\(cat)",
                kind: .recordRow(RecordRowProps(
                    recordKey: cat,
                    title: cat,
                    subtitle: "\(count) 笔 · 占比 \(Int((ratio * 100).rounded()))%",
                    trailing: String(format: "¥%.2f", subtotal),
                    progress: ratio,
                    icon: "tag"
                ))
            )
        }
        let catList = builder.append(
            irNodeId: "ledger_cat_list",
            renderId: "ledger_cat_list",
            kind: .list(ListProps(emptyStateIndex: catEmpty)),
            children: catRows
        )
        var categoryChildren: [UInt32] = []
        if !grouped.isEmpty {
            // Pie <-> horizontal bar switcher bound to `viewState["cat_chart_mode"]`.
            let chartMode = viewState["cat_chart_mode"]?.stringValue == "bar" ? "bar" : "pie"
            categoryChildren.append(
                builder.append(
                    irNodeId: "ledger_cat_mode",
                    renderId: "ledger_cat_mode",
                    kind: .segmentedControl(SegmentedControlProps(
                        stateKey: "cat_chart_mode",
                        label: "占比视图",
                        currentValue: chartMode,
                        options: [
                            SegmentedOption(value: "pie", label: "饼图"),
                            SegmentedOption(value: "bar", label: "条形"),
                        ]
                    ))
                )
            )
            categoryChildren.append(
                builder.append(
                    irNodeId: "ledger_cat_chart",
                    renderId: "ledger_cat_chart",
                    kind: .chart(ChartProps(
                        chartType: chartMode == "bar" ? .horizontalBar : .pie,
                        title: "分类支出",
                        xLabel: "分类",
                        yLabel: "金额 (¥)",
                        points: grouped.map { ChartPoint(x: $0.0, y: $0.1) },
                        tone: .positive
                    ))
                )
            )
        }
        categoryChildren.append(catList)
        sections.append(
            builder.append(
                irNodeId: "sec_ledger_categories",
                renderId: "sec_ledger_categories",
                kind: .section(SectionProps(title: "分类占比")),
                children: categoryChildren
            )
        )

        let expEmpty = builder.append(
            irNodeId: "exp_empty",
            renderId: "exp_empty",
            kind: .emptyState(EmptyStateProps(
                icon: "wallet",
                title: "未找到匹配账单",
                message: "可清空搜索词或点击右上角记一笔。",
                actionLabel: "记一笔",
                action: ActionInvocation(actionId: "open_sheet", args: ["view_id": .text("add_expense")])
            ))
        )
        let expRows = filteredRecords.map { rec in
            builder.append(
                irNodeId: "exp_row",
                renderId: "exp_row#\(rec.id)",
                kind: .recordRow(RecordRowProps(
                    recordKey: rec.id,
                    title: rec.title,
                    subtitle: formatDateShort(ms: rec.spentAtMs) + (rec.note.isEmpty ? "" : " · \(rec.note)"),
                    trailing: String(format: "-¥%.2f", rec.amount),
                    badge: rec.category,
                    badgeTone: .positive,
                    icon: "wallet",
                    onTapAction: ActionInvocation(
                        actionId: "open_sheet",
                        args: ["view_id": .text("edit_expense"), "record_id": .text(rec.id)]
                    ),
                    onDeleteAction: ActionInvocation(
                        actionId: "delete_expense",
                        args: ["record_id": .text(rec.id)],
                        confirm: ConfirmSpec(
                            title: "删除「\(rec.title)」？",
                            message: "删除后本月总支出将同步重算。",
                            confirmLabel: "删除",
                            cancelLabel: "取消",
                            isDestructive: true
                        )
                    )
                ))
            )
        }
        let expList = builder.append(
            irNodeId: "ledger_exp_list",
            renderId: "ledger_exp_list",
            kind: .list(ListProps(emptyStateIndex: expEmpty, onDeleteActionId: "delete_expense")),
            children: expRows
        )
        sections.append(
            builder.append(
                irNodeId: "sec_ledger_list",
                renderId: "sec_ledger_list",
                kind: .section(SectionProps(title: "账单明细")),
                children: [expList]
            )
        )

        let addToolbar = builder.append(
            irNodeId: "tb_add_expense",
            renderId: "tb_add_expense",
            kind: .iconButton(IconButtonProps(
                icon: "add",
                accessibilityLabel: "记一笔",
                shortcut: "n",
                action: ActionInvocation(actionId: "open_sheet", args: ["view_id": .text("add_expense")])
            ))
        )
        let root = builder.append(
            irNodeId: "page_ledger",
            renderId: "page_ledger",
            kind: .page(PageProps(title: "极简日常记账", subtitle: monthLabel, desktopLayout: "split", toolbarIndices: [addToolbar])),
            children: sections
        )
        return builder.build(rootIndex: root)
    }

    private func buildHabitArena(
        viewId: String,
        nowMs: Int64,
        tzOffsetSecs: Int32,
        previewBanner: String?
    ) throws -> ResolvedArena {
        var builder = ArenaBuilder(snapshotSeq: nextSeq(), refreshPolicy: .onDayBoundary)

        if viewId == "add_checkin" {
            let fields = [
                builder.append(
                    irNodeId: "f_habit_name",
                    renderId: "f_habit_name",
                    kind: .fieldInput(FieldInputProps(
                        field: "habit",
                        label: "习惯项目",
                        fieldType: .enumOptions([
                            EnumOption(value: "力量训练 30 分钟", label: "力量训练 30 分钟"),
                            EnumOption(value: "户外慢跑 5km", label: "户外慢跑 5km"),
                            EnumOption(value: "冥想与拉伸", label: "冥想与拉伸"),
                        ]),
                        required: true,
                        defaultValue: .text("力量训练 30 分钟")
                    ))
                ),
                builder.append(
                    irNodeId: "f_habit_dur",
                    renderId: "f_habit_dur",
                    kind: .fieldInput(FieldInputProps(field: "duration_min", label: "时长（分钟）", placeholder: "30", fieldType: .integer, required: true, defaultValue: .int(30)))
                ),
                builder.append(
                    irNodeId: "f_habit_note",
                    renderId: "f_habit_note",
                    kind: .fieldInput(FieldInputProps(field: "note", label: "今日感受", placeholder: "状态记录", fieldType: .text))
                ),
            ]
            let formIdx = builder.append(
                irNodeId: "habit_form",
                renderId: "habit_form",
                kind: .form(FormProps(
                    entity: "checkins",
                    mode: .create,
                    submitActionId: "save_checkin",
                    submitLabel: "完成打卡",
                    fieldDefaults: [
                        "habit": .text("力量训练 30 分钟"),
                        "duration_min": .int(30),
                        "note": .text(""),
                    ]
                )),
                children: fields
            )
            let root = builder.append(
                irNodeId: "page_habit_form",
                renderId: "page_habit_form",
                kind: .page(PageProps(title: "详细打卡记录")),
                children: [formIdx]
            )
            return builder.build(rootIndex: root)
        }

        guard viewId == "home" else {
            throw HolmEngineError.viewNotFound(viewId)
        }

        let todayStart = startOfDayMs(for: nowMs, tzOffsetSecs: tzOffsetSecs)
        let tomorrowStart = todayStart + 86_400_000
        let isTodayChecked = habitRecords.contains { $0.checkedAtMs >= todayStart && $0.checkedAtMs < tomorrowStart }
        let streak = computeStreak(nowMs: nowMs, tzOffsetSecs: tzOffsetSecs)
        let weekStart = todayStart - 6 * 86_400_000
        let weekCount = habitRecords.filter { $0.checkedAtMs >= weekStart }.count

        var sections: [UInt32] = []
        if let previewBanner {
            let bannerText = builder.append(
                irNodeId: "hab_banner_txt",
                renderId: "hab_banner_txt",
                kind: .text(TextProps(content: previewBanner, style: .footnote, tone: .accent))
            )
            sections.append(
                builder.append(
                    irNodeId: "sec_hab_banner",
                    renderId: "sec_hab_banner",
                    kind: .section(SectionProps(title: "AI 演进增强", aiEditable: false)),
                    children: [bannerText]
                )
            )
        }

        let m1 = builder.append(
            irNodeId: "hab_metric_streak",
            renderId: "hab_metric_streak",
            kind: .metricCard(MetricCardProps(label: "当前连续", value: "\(streak) 天", subtitle: isTodayChecked ? "今日已完成" : "今日待打卡", icon: "flame", tone: streak >= 3 ? .positive : .accent))
        )
        let m2 = builder.append(
            irNodeId: "hab_metric_week",
            renderId: "hab_metric_week",
            kind: .metricCard(MetricCardProps(label: "近 7 日", value: "\(weekCount) 次", subtitle: "目标 5 次/周", icon: "calendar", tone: .neutral))
        )
        let m3 = builder.append(
            irNodeId: "hab_metric_total",
            renderId: "hab_metric_total",
            kind: .metricCard(MetricCardProps(label: "累计打卡", value: "\(habitRecords.count) 次", subtitle: "持续积累", icon: "check", tone: .positive))
        )
        let grid = builder.append(
            irNodeId: "hab_metrics_grid",
            renderId: "hab_metrics_grid",
            kind: .metricGrid(MetricGridProps(columns: 3)),
            children: [m1, m2, m3]
        )
        let toggleBtn = builder.append(
            irNodeId: "btn_toggle_checkin",
            renderId: "btn_toggle_checkin",
            kind: .button(ButtonProps(
                label: isTodayChecked ? "撤销今日打卡" : "今日一键打卡",
                icon: isTodayChecked ? "check" : "flame",
                variant: isTodayChecked ? .secondary : .primary,
                action: ActionInvocation(actionId: "toggle_today_checkin")
            ))
        )
        let weekGoal = 5.0
        let weekProgress = builder.append(
            irNodeId: "hab_week_progress",
            renderId: "hab_week_progress",
            kind: .progressBar(ProgressBarProps(
                label: "本周目标",
                current: Double(weekCount),
                target: weekGoal,
                ratio: min(1, Double(weekCount) / weekGoal),
                subtitle: "近 7 日已完成 \(weekCount) / 5 次",
                showPercentage: true,
                tone: weekCount >= 5 ? .positive : .accent
            ))
        )
        let heroStack = builder.append(
            irNodeId: "hab_hero_stack",
            renderId: "hab_hero_stack",
            kind: .vStack(StackProps(spacing: 12, alignment: .leading)),
            children: [grid, weekProgress, toggleBtn]
        )
        sections.append(
            builder.append(
                irNodeId: "sec_hab_hero",
                renderId: "sec_hab_hero",
                kind: .section(SectionProps(title: "势能总览", subtitle: "按本地日历自动计算 Streak")),
                children: [heroStack]
            )
        )

        let points = last7DayBuckets(nowMs: nowMs, tzOffsetSecs: tzOffsetSecs) { dayStart, dayEnd in
            let minutes = habitRecords
                .filter { $0.checkedAtMs >= dayStart && $0.checkedAtMs < dayEnd }
                .reduce(0) { $0 + $1.durationMin }
            return Double(minutes)
        }
        let chart = builder.append(
            irNodeId: "hab_chart",
            renderId: "hab_chart",
            kind: .chart(ChartProps(
                chartType: .line,
                title: "近 7 日训练时长 (分钟)",
                yLabel: "分钟",
                points: points,
                thresholdLine: ChartThreshold(value: 30, label: "30 分钟目标", tone: .positive),
                tone: .accent
            ))
        )
        sections.append(
            builder.append(
                irNodeId: "sec_hab_chart",
                renderId: "sec_hab_chart",
                kind: .section(SectionProps(title: "坚持曲线")),
                children: [chart]
            )
        )

        let emptyIdx = builder.append(
            irNodeId: "hab_empty",
            renderId: "hab_empty",
            kind: .emptyState(EmptyStateProps(icon: "flame", title: "还没有打卡记录", message: "点击上方按钮开始第 1 天！"))
        )
        let rows = habitRecords.map { rec in
            builder.append(
                irNodeId: "hab_row",
                renderId: "hab_row#\(rec.id)",
                kind: .recordRow(RecordRowProps(
                    recordKey: rec.id,
                    title: rec.habit,
                    subtitle: formatDateShort(ms: rec.checkedAtMs) + (rec.note.isEmpty ? "" : " · \(rec.note)"),
                    trailing: "\(rec.durationMin) 分钟",
                    badge: "已完成",
                    badgeTone: .positive,
                    icon: "fitness",
                    onDeleteAction: ActionInvocation(
                        actionId: "delete_checkin",
                        args: ["record_id": .text(rec.id)],
                        confirm: ConfirmSpec(
                            title: "撤销该次打卡？",
                            message: "撤销后连续天数将同步重算。",
                            confirmLabel: "撤销",
                            cancelLabel: "保留",
                            isDestructive: true
                        )
                    )
                ))
            )
        }
        let listIdx = builder.append(
            irNodeId: "hab_list",
            renderId: "hab_list",
            kind: .list(ListProps(emptyStateIndex: emptyIdx, onDeleteActionId: "delete_checkin")),
            children: rows
        )
        sections.append(
            builder.append(
                irNodeId: "sec_hab_list",
                renderId: "sec_hab_list",
                kind: .section(SectionProps(title: "打卡日记")),
                children: [listIdx]
            )
        )

        let addToolbar = builder.append(
            irNodeId: "tb_add_habit",
            renderId: "tb_add_habit",
            kind: .iconButton(IconButtonProps(
                icon: "add",
                accessibilityLabel: "新增详细打卡",
                shortcut: "n",
                action: ActionInvocation(actionId: "open_sheet", args: ["view_id": .text("add_checkin")])
            ))
        )
        let root = builder.append(
            irNodeId: "page_habit",
            renderId: "page_habit",
            kind: .page(PageProps(title: "习惯与健身打卡", subtitle: "每日势能累积", desktopLayout: "split", toolbarIndices: [addToolbar])),
            children: sections
        )
        return builder.build(rootIndex: root)
    }

    private func buildCustomIslandArena(
        islandId: String,
        name: String,
        records: [CustomIslandRecord],
        viewId: String,
        banner: String?
    ) -> ResolvedArena {
        var builder = ArenaBuilder(snapshotSeq: nextSeq(), refreshPolicy: .onMutationOnly)
        if viewId == "add_item" {
            let fields = [
                builder.append(
                    irNodeId: "f_custom_title",
                    renderId: "f_custom_title",
                    kind: .fieldInput(FieldInputProps(field: "title", label: "名称", placeholder: "输入条目名称", fieldType: .text, required: true))
                ),
                builder.append(
                    irNodeId: "f_custom_detail",
                    renderId: "f_custom_detail",
                    kind: .fieldInput(FieldInputProps(field: "detail", label: "备注", placeholder: "补充细节", fieldType: .text))
                ),
            ]
            let formIdx = builder.append(
                irNodeId: "custom_form",
                renderId: "custom_form",
                kind: .form(FormProps(entity: "items", mode: .create, submitActionId: "save_custom_item", submitLabel: "保存")),
                children: fields
            )
            let root = builder.append(
                irNodeId: "page_custom_form",
                renderId: "page_custom_form",
                kind: .page(PageProps(title: "新增记录")),
                children: [formIdx]
            )
            return builder.build(rootIndex: root)
        }

        let card = builder.append(
            irNodeId: "custom_metric_count",
            renderId: "custom_metric_count",
            kind: .metricCard(MetricCardProps(label: "记录总数", value: "\(records.count)", subtitle: banner ?? "由 Shaper 生成", icon: "sparkles", tone: .accent))
        )
        let grid = builder.append(
            irNodeId: "custom_grid",
            renderId: "custom_grid",
            kind: .metricGrid(MetricGridProps(columns: 1)),
            children: [card]
        )
        let secOverview = builder.append(
            irNodeId: "sec_custom_overview",
            renderId: "sec_custom_overview",
            kind: .section(SectionProps(title: "概览")),
            children: [grid]
        )
        let emptyIdx = builder.append(
            irNodeId: "custom_empty",
            renderId: "custom_empty",
            kind: .emptyState(EmptyStateProps(
                icon: "sparkles",
                title: "小岛已就绪",
                message: "点击右上角 + 添加第一条记录。",
                actionLabel: "新增记录",
                action: ActionInvocation(actionId: "open_sheet", args: ["view_id": .text("add_item")])
            ))
        )
        let rows = records.map { rec in
            builder.append(
                irNodeId: "custom_row",
                renderId: "custom_row#\(rec.id)",
                kind: .recordRow(RecordRowProps(
                    recordKey: rec.id,
                    title: rec.title,
                    subtitle: rec.detail.isEmpty ? formatDateShort(ms: rec.createdAtMs) : rec.detail,
                    icon: "sparkles"
                ))
            )
        }
        let listIdx = builder.append(
            irNodeId: "custom_list",
            renderId: "custom_list",
            kind: .list(ListProps(emptyStateIndex: emptyIdx)),
            children: rows
        )
        let secList = builder.append(
            irNodeId: "sec_custom_list",
            renderId: "sec_custom_list",
            kind: .section(SectionProps(title: "条目列表")),
            children: [listIdx]
        )
        let tb = builder.append(
            irNodeId: "tb_add_custom",
            renderId: "tb_add_custom",
            kind: .iconButton(IconButtonProps(
                icon: "add",
                accessibilityLabel: "新增记录",
                action: ActionInvocation(actionId: "open_sheet", args: ["view_id": .text("add_item")])
            ))
        )
        let root = builder.append(
            irNodeId: "page_\(islandId)",
            renderId: "page_\(islandId)",
            kind: .page(PageProps(title: name, subtitle: banner, toolbarIndices: [tb])),
            children: [secOverview, secList]
        )
        return builder.build(rootIndex: root)
    }

    // MARK: - Helpers

    private func startOfDayMs(for ms: Int64, tzOffsetSecs: Int32) -> Int64 {
        let localSecs = (ms / 1000) + Int64(tzOffsetSecs)
        let dayStartLocalSecs = localSecs - (localSecs % 86_400 + 86_400) % 86_400
        return (dayStartLocalSecs - Int64(tzOffsetSecs)) * 1000
    }

    private func last7DayBuckets(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        valueForRange: (Int64, Int64) -> Double
    ) -> [ChartPoint] {
        let todayStart = startOfDayMs(for: nowMs, tzOffsetSecs: tzOffsetSecs)
        let formatter = DateFormatter()
        formatter.dateFormat = "MM/dd"
        formatter.timeZone = TimeZone(secondsFromGMT: Int(tzOffsetSecs))

        return (0..<7).reversed().map { daysAgo in
            let start = todayStart - Int64(daysAgo) * 86_400_000
            let end = start + 86_400_000
            let label = formatter.string(from: Date(timeIntervalSince1970: Double(start) / 1000.0))
            return ChartPoint(x: label, y: valueForRange(start, end))
        }
    }

    private func filterByMonthOffset(
        records: [ExpenseRecord],
        offset: Int,
        nowMs: Int64,
        tzOffsetSecs: Int32
    ) -> (String, [ExpenseRecord]) {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = TimeZone(secondsFromGMT: Int(tzOffsetSecs)) ?? .current
        let nowDate = Date(timeIntervalSince1970: Double(nowMs) / 1000.0)
        let targetDate = calendar.date(byAdding: .month, value: offset, to: nowDate) ?? nowDate
        let comps = calendar.dateComponents([.year, .month], from: targetDate)
        let label = String(format: "%04d-%02d", comps.year ?? 2026, comps.month ?? 1)
        let filtered = records.filter { rec in
            let d = Date(timeIntervalSince1970: Double(rec.spentAtMs) / 1000.0)
            let dc = calendar.dateComponents([.year, .month], from: d)
            return dc.year == comps.year && dc.month == comps.month
        }
        return (label, filtered)
    }

    private func computeStreak(nowMs: Int64, tzOffsetSecs: Int32) -> Int {
        let dayMs: Int64 = 86_400_000
        let todayStart = startOfDayMs(for: nowMs, tzOffsetSecs: tzOffsetSecs)
        let checkedDays = Set(habitRecords.map { startOfDayMs(for: $0.checkedAtMs, tzOffsetSecs: tzOffsetSecs) })
        var cursor = checkedDays.contains(todayStart) ? todayStart : (todayStart - dayMs)
        var streak = 0
        while checkedDays.contains(cursor) {
            streak += 1
            cursor -= dayMs
        }
        return streak
    }

    private func formatRelativeTime(ms: Int64, nowMs: Int64) -> String {
        let diffSecs = max(0, (nowMs - ms) / 1000)
        if diffSecs < 60 { return "刚刚" }
        if diffSecs < 3600 { return "\(diffSecs / 60) 分钟前" }
        if diffSecs < 86_400 { return "\(diffSecs / 3600) 小时前" }
        return "\(diffSecs / 86_400) 天前"
    }

    private func formatDateShort(ms: Int64) -> String {
        let formatter = DateFormatter()
        formatter.dateFormat = "MM/dd HH:mm"
        return formatter.string(from: Date(timeIntervalSince1970: Double(ms) / 1000.0))
    }

    private func derivedIslandTitle(from instruction: String) -> String {
        let trimmed = instruction.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty { return "自定义小岛" }
        return String(trimmed.prefix(12))
    }

    private func metricCardValue(in arena: ResolvedArena, irNodeId: String) -> String? {
        for node in arena.nodes where node.irNodeId == irNodeId {
            if case let .metricCard(props) = node.kind {
                return props.value
            }
        }
        return nil
    }

    private func firstMetricCardValue(in arena: ResolvedArena) -> String? {
        for node in arena.nodes {
            if case let .metricCard(props) = node.kind {
                return props.value
            }
        }
        return nil
    }

    private func compactMenuBarPillText(_ raw: String) -> String {
        let compacted = raw.replacingOccurrences(of: " ", with: "")
        if compacted.count <= 18 {
            return compacted
        }
        return String(compacted.prefix(18))
    }

    // MARK: - v0.5.0 Agent Loop Preview Storage

    public func createAgentSession(
        islandId: String?,
        title: String,
        nowMs: Int64
    ) async throws -> AgentSessionModel {
        let sessionId = "preview_sess_\(UUID().uuidString.prefix(8))"
        for (key, existing) in agentSessions where existing.islandId == islandId && existing.isActive {
            agentSessions[key] = AgentSessionModel(
                sessionId: existing.sessionId,
                islandId: existing.islandId,
                title: existing.title,
                compactSummary: existing.compactSummary,
                isActive: false,
                createdAt: existing.createdAt,
                updatedAt: nowMs
            )
        }
        let session = AgentSessionModel(
            sessionId: sessionId,
            islandId: islandId,
            title: title,
            compactSummary: nil,
            isActive: true,
            createdAt: nowMs,
            updatedAt: nowMs
        )
        agentSessions[sessionId] = session
        agentMessagesBySession[sessionId] = []
        return session
    }

    public func getActiveAgentSession(islandId: String?) async throws -> AgentSessionModel? {
        agentSessions.values
            .filter { $0.islandId == islandId && $0.isActive }
            .sorted { $0.updatedAt > $1.updatedAt }
            .first
    }

    public func listAgentSessions(islandId: String?, limit: UInt32) async throws -> [AgentSessionModel] {
        let filtered = agentSessions.values.filter { islandId == nil || $0.islandId == islandId }
        return Array(filtered.sorted { $0.updatedAt > $1.updatedAt }.prefix(Int(limit)))
    }

    public func deleteAgentSession(sessionId: String) async throws -> Bool {
        agentMessagesBySession.removeValue(forKey: sessionId)
        return agentSessions.removeValue(forKey: sessionId) != nil
    }

    public func appendAgentMessage(
        sessionId: String,
        role: String,
        contentText: String,
        toolCallsJson: String?,
        toolCallId: String?,
        toolName: String?,
        uiMetaJson: String?,
        nowMs: Int64
    ) async throws -> AgentMessageModel {
        var list = agentMessagesBySession[sessionId] ?? []
        let msg = AgentMessageModel(
            messageId: "preview_msg_\(UUID().uuidString.prefix(8))",
            sessionId: sessionId,
            seq: Int64(list.count + 1),
            role: role,
            contentText: contentText,
            toolCallsJson: toolCallsJson,
            toolCallId: toolCallId,
            toolName: toolName,
            uiMetaJson: uiMetaJson,
            isCompacted: false,
            createdAt: nowMs
        )
        list.append(msg)
        agentMessagesBySession[sessionId] = list
        if let existing = agentSessions[sessionId] {
            agentSessions[sessionId] = AgentSessionModel(
                sessionId: existing.sessionId,
                islandId: existing.islandId,
                title: existing.title,
                compactSummary: existing.compactSummary,
                isActive: existing.isActive,
                createdAt: existing.createdAt,
                updatedAt: nowMs
            )
        }
        return msg
    }

    public func listAgentMessages(sessionId: String) async throws -> [AgentMessageModel] {
        agentMessagesBySession[sessionId] ?? []
    }

    public func listAgentTodos(
        statusFilter: String?,
        islandId: String?,
        limit: UInt32
    ) async throws -> [AgentTodoModel] {
        let filtered = agentTodos.values.filter { todo in
            let statusOk = statusFilter == nil || statusFilter == "all" || todo.status == statusFilter
            let islandOk = islandId == nil || todo.islandId == islandId
            return statusOk && islandOk
        }
        return Array(filtered.sorted { $0.updatedAt > $1.updatedAt }.prefix(Int(limit)))
    }

    public func createAgentTodo(
        title: String,
        note: String?,
        islandId: String?,
        dueAtMs: Int64?,
        nowMs: Int64
    ) async throws -> AgentTodoModel {
        let todo = AgentTodoModel(
            todoId: "preview_todo_\(UUID().uuidString.prefix(8))",
            title: title,
            note: note,
            islandId: islandId,
            dueAtMs: dueAtMs,
            status: "open",
            createdAt: nowMs,
            updatedAt: nowMs,
            completedAt: nil
        )
        agentTodos[todo.todoId] = todo
        return todo
    }

    public func updateAgentTodoStatus(
        todoId: String,
        status: String,
        nowMs: Int64
    ) async throws -> Bool {
        guard let existing = agentTodos[todoId] else { return false }
        agentTodos[todoId] = AgentTodoModel(
            todoId: existing.todoId,
            title: existing.title,
            note: existing.note,
            islandId: existing.islandId,
            dueAtMs: existing.dueAtMs,
            status: status,
            createdAt: existing.createdAt,
            updatedAt: nowMs,
            completedAt: status == "done" ? nowMs : nil
        )
        return true
    }

    // MARK: - v0.6.0 Local Read-Only Agent Routines & Today Space Pins

    private static let readonlyRoutineToolAllowlist: Set<String> = [
        "list_islands",
        "get_island_schema",
        "query_records",
        "aggregate_records",
        "get_recent_activity",
        "list_todos",
    ]

    public func listAgentRoutines(
        islandId: String? = nil,
        enabledOnly: Bool = false
    ) async throws -> [AgentRoutineModel] {
        agentRoutines.values
            .filter { row in
                if let islandId, row.islandId != islandId { return false }
                if enabledOnly && !row.enabled { return false }
                return true
            }
            .sorted { ($0.updatedAt, $0.routineId) > ($1.updatedAt, $1.routineId) }
    }

    public func upsertAgentRoutine(_ input: UpsertAgentRoutineInput) async throws -> AgentRoutineModel {
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let existing = agentRoutines[input.routineId]
        let row = AgentRoutineModel(
            routineId: input.routineId,
            islandId: input.islandId,
            title: input.title,
            promptText: input.promptText,
            triggerKind: input.triggerKind,
            triggerJson: input.triggerJson,
            cooldownBucket: input.cooldownBucket,
            lastFiredKey: existing?.lastFiredKey,
            enabled: input.enabled,
            readOnly: true,
            createdAt: existing?.createdAt ?? nowMs,
            updatedAt: nowMs
        )
        agentRoutines[row.routineId] = row
        return row
    }

    public func setAgentRoutineEnabled(routineId: String, enabled: Bool) async throws -> Bool {
        guard let existing = agentRoutines[routineId] else { return false }
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        agentRoutines[routineId] = AgentRoutineModel(
            routineId: existing.routineId,
            islandId: existing.islandId,
            title: existing.title,
            promptText: existing.promptText,
            triggerKind: existing.triggerKind,
            triggerJson: existing.triggerJson,
            cooldownBucket: existing.cooldownBucket,
            lastFiredKey: existing.lastFiredKey,
            enabled: enabled,
            readOnly: true,
            createdAt: existing.createdAt,
            updatedAt: nowMs
        )
        return true
    }

    public func deleteAgentRoutine(routineId: String) async throws -> Bool {
        guard agentRoutines.removeValue(forKey: routineId) != nil else { return false }
        agentRoutineRuns = agentRoutineRuns.filter { $0.value.routineId != routineId }
        return true
    }

    public func listAgentRoutineRuns(
        status: String? = nil,
        limit: UInt32 = 50
    ) async throws -> [AgentRoutineRunModel] {
        let filtered = agentRoutineRuns.values
            .filter { row in
                guard let status else { return true }
                return row.status == status
            }
            .sorted { ($0.createdAt, $0.runId) > ($1.createdAt, $1.runId) }
        return Array(filtered.prefix(Int(limit)))
    }

    public func updateAgentRoutineRunStatus(runId: String, status: String) async throws -> Bool {
        let allowed: Set<String> = ["unread", "read", "dismissed", "pinned"]
        guard allowed.contains(status), let existing = agentRoutineRuns[runId] else { return false }
        agentRoutineRuns[runId] = AgentRoutineRunModel(
            runId: existing.runId,
            routineId: existing.routineId,
            islandId: existing.islandId,
            dedupKey: existing.dedupKey,
            status: status,
            title: existing.title,
            summaryMarkdown: existing.summaryMarkdown,
            widgetJson: existing.widgetJson,
            engineMode: existing.engineMode,
            createdAt: existing.createdAt
        )
        return true
    }

    public func evaluateDueRoutines(
        nowMs: Int64,
        tzOffsetSecs: Int32,
        locale: String
    ) async throws -> [AgentRoutineRunModel] {
        let isEnglish = locale.lowercased().hasPrefix("en")
        var created: [AgentRoutineRunModel] = []
        for (routineId, routine) in agentRoutines where routine.enabled && routine.cooldownBucket == "once" {
            guard let data = routine.triggerJson.data(using: .utf8),
                  let spec = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
                  let dueAtMs = (spec["due_at_ms"] as? NSNumber)?.int64Value,
                  dueAtMs > 0
            else {
                continue
            }
            let snoozeCount = max(0, (spec["snooze_count"] as? NSNumber)?.intValue ?? 0)
            let expectedKey = snoozeCount == 0 ? "once" : "once:s\(snoozeCount)"
            if routine.lastFiredKey == expectedKey {
                continue
            }
            guard nowMs >= dueAtMs else { continue }
            let dedupKey = "routine:\(routineId):\(expectedKey)"
            if agentRoutineRuns.values.contains(where: { $0.dedupKey == dedupKey }) {
                continue
            }
            let kind = (spec["kind"] as? String) ?? ""
            let decisionTitle = (spec["decision_title"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
            let originalThesis = (spec["original_thesis"] as? String)?.trimmingCharacters(in: .whitespacesAndNewlines)
            let title: String
            let summary: String
            if kind == "decision_checkin" {
                let resolvedTitle = (decisionTitle?.isEmpty == false) ? decisionTitle! : routine.title
                title = isEnglish ? "Check-in: \(resolvedTitle)" : "回访选择：\(resolvedTitle)"
                if let thesis = originalThesis, !thesis.isEmpty {
                    summary = isEnglish
                        ? "You wrote: \"\(thesis)\". Looking back now, would you still make the same call?"
                        : "当时你写下：「\(thesis)」。现在回头看，你还会这样选吗？"
                } else {
                    summary = isEnglish
                        ? "Looking back now, would you still make the same call?"
                        : "现在回头看，你还会这样选吗？"
                }
            } else {
                title = routine.title
                summary = routine.promptText.isEmpty ? routine.title : routine.promptText
            }
            let run = AgentRoutineRunModel(
                runId: "run_\(UUID().uuidString.replacingOccurrences(of: "-", with: "").prefix(12))",
                routineId: routineId,
                islandId: routine.islandId,
                dedupKey: dedupKey,
                status: "unread",
                title: title,
                summaryMarkdown: summary,
                widgetJson: nil,
                engineMode: "offline_template",
                createdAt: nowMs
            )
            agentRoutineRuns[run.runId] = run
            agentRoutines[routineId] = AgentRoutineModel(
                routineId: routine.routineId,
                islandId: routine.islandId,
                title: routine.title,
                promptText: routine.promptText,
                triggerKind: routine.triggerKind,
                triggerJson: routine.triggerJson,
                cooldownBucket: routine.cooldownBucket,
                lastFiredKey: expectedKey,
                enabled: routine.enabled,
                readOnly: routine.readOnly,
                createdAt: routine.createdAt,
                updatedAt: nowMs
            )
            created.append(run)
        }
        return created
    }

    public func dispatchReadonlyRoutineToolCall(
        context: AgentToolContextModel,
        toolName: String,
        argsJson: String
    ) async throws -> AgentToolOutputModel {
        guard Self.readonlyRoutineToolAllowlist.contains(toolName) else {
            return AgentToolOutputModel(
                ok: false,
                toolName: toolName,
                sideEffect: .read,
                payloadJson: "{}",
                errorCode: "ROUTINE_TOOL_FORBIDDEN"
            )
        }
        return AgentToolOutputModel(
            ok: true,
            toolName: toolName,
            sideEffect: .read,
            payloadJson: "{\"islands\":\(islands.count)}"
        )
    }

    public func listTodaySpacePins() async throws -> [TodaySpacePinModel] {
        todaySpacePins.values.sorted {
            if $0.sortOrder != $1.sortOrder { return $0.sortOrder < $1.sortOrder }
            return $0.pinnedAt < $1.pinnedAt
        }
    }

    public func upsertTodaySpacePin(
        islandId: String,
        sortOrder: Int64,
        tileSpan: String,
        showLiveVector: Bool
    ) async throws -> TodaySpacePinModel {
        let clampedSpan: String = ["1", "2", "full"].contains(tileSpan) ? tileSpan : "1"
        let nowMs = Int64(Date().timeIntervalSince1970 * 1000)
        let pin = TodaySpacePinModel(
            islandId: islandId,
            sortOrder: sortOrder,
            tileSpan: clampedSpan,
            showLiveVector: showLiveVector,
            pinnedAt: todaySpacePins[islandId]?.pinnedAt ?? nowMs
        )
        todaySpacePins[islandId] = pin
        return pin
    }

    public func removeTodaySpacePin(islandId: String) async throws -> Bool {
        todaySpacePins.removeValue(forKey: islandId) != nil
    }
}

private struct ArenaBuilder {
    let snapshotSeq: UInt64
    let refreshPolicy: RefreshPolicy
    private var nodes: [FlatResolvedNode] = []

    init(snapshotSeq: UInt64, refreshPolicy: RefreshPolicy) {
        self.snapshotSeq = snapshotSeq
        self.refreshPolicy = refreshPolicy
    }

    mutating func append(
        irNodeId: String,
        renderId: String,
        kind: FlatNodeKind,
        children: [UInt32] = []
    ) -> UInt32 {
        let idx = UInt32(nodes.count)
        nodes.append(
            FlatResolvedNode(
                irNodeId: irNodeId,
                renderId: renderId,
                kind: kind,
                childrenIndices: children
            )
        )
        return idx
    }

    func build(rootIndex: UInt32) -> ResolvedArena {
        ResolvedArena(
            snapshotSeq: snapshotSeq,
            refreshPolicy: refreshPolicy,
            rootIndex: rootIndex,
            nodes: nodes
        )
    }
}
