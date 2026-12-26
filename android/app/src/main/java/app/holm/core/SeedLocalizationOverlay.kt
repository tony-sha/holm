package app.holm.core

import uniffi.holm_ffi.FfiActionBinding
import uniffi.holm_ffi.FfiConfirmSpec
import uniffi.holm_ffi.FfiFlatNodeKind
import uniffi.holm_ffi.FfiFlatResolvedNode
import uniffi.holm_ffi.FfiIslandSummary
import uniffi.holm_ffi.FfiKanbanColumnMeta
import uniffi.holm_ffi.FfiKanbanItem
import uniffi.holm_ffi.FfiResolvedArena
import uniffi.holm_ffi.FfiSegmentedOption
import uniffi.holm_ffi.FfiThresholdLine

/**
 * Non-destructive display-layer localization overlay for all 9 built-in seed islands
 * (6 v1.0.0 flagship islands + 3 classic starter islands).
 *
 * Design constraints (`docs/v1.0.0-design.md` §2.4):
 * - Underlying SQLite keys, `islandId`, canonical enum values (`餐饮`, `today`, `patina`, ...),
 *   `SegmentedOption.value`, `SearchBar.currentValue`, action bindings, and form defaults are
 *   **never** mutated.
 * - Only exact whitelisted strings and finite runtime prefix/suffix templates are mapped;
 *   user-created or Shaper-edited text passes through verbatim.
 * - Reverse keyword mapping (`mapSearchQueryForSeed`) ensures English queries (e.g. `"Dining"`,
 *   `"Handed Off"`) match canonical stored values in SQLite.
 */
object SeedLocalizationOverlay {
    val classicSeedIslandIds: Set<String> = setOf(
        "caffeine_tracker",
        "daily_ledger",
        "habit_pulse",
    )

    val starterSeedIslandIds: Set<String> = setOf(
        "decision_journal",
        "life_lab",
        "temp_rule_lab",
        "weekend_handoff",
        "object_afterlife",
        "user_manual",
        "caffeine_tracker",
        "daily_ledger",
        "habit_pulse",
    )

    @Deprecated("Use starterSeedIslandIds instead", ReplaceWith("starterSeedIslandIds"))
    val flagshipSeedIslandIds: Set<String> = setOf(
        "life_lab",
        "weekend_handoff",
        "decision_journal",
        "object_afterlife",
        "temp_rule_lab",
        "user_manual",
    )

    val builtInSeedIslandIds: Set<String> = starterSeedIslandIds

    // -----------------------------------------------------------------------
    // Canonical enum display mappings (storage values stay canonical!)
    // -----------------------------------------------------------------------

    val dailyLedgerCategoryEN: Map<String, String> = mapOf(
        "餐饮" to "Dining",
        "交通" to "Transport",
        "居住" to "Housing",
        "购物" to "Shopping",
        "娱乐" to "Entertainment",
        "薪资" to "Salary",
        "其他" to "Other",
    )

    val dailyLedgerKindEN: Map<String, String> = mapOf(
        "expense" to "Expense",
        "income" to "Income",
    )

    // Canonical kind tokens stay `expense`/`income` in storage; Chinese display
    // must render 支出/收入 rather than leaking the raw English token.
    val dailyLedgerKindZH: Map<String, String> = mapOf(
        "expense" to "支出",
        "income" to "收入",
    )

    // Item 129 / R4-F03: generic English enum tokens -> Chinese display labels for
    // non-built-in (AI-created) islands in zh. Display only; stored values stay canonical.
    val genericEnumDisplayZH: Map<String, String> = mapOf(
        "any" to "全年",
        "all" to "全部",
        "spring" to "春",
        "summer" to "夏",
        "autumn" to "秋",
        "winter" to "冬",
        "high" to "高",
        "medium" to "中",
        "low" to "低",
        "expense" to "支出",
        "income" to "收入",
        "pending" to "待处理",
        "reviewed" to "已复盘",
        "in_progress" to "进行中",
        "done" to "已完成",
        "completed" to "已完成",
        "cancelled" to "已取消",
        "active" to "进行中",
        "archived" to "已归档",
        "paused" to "已暂停",
        "todo" to "待办",
        "doing" to "进行中",
        "urgent" to "紧急",
        "normal" to "普通",
        "daily" to "每日",
        "weekly" to "每周",
        "monthly" to "每月",
        "yearly" to "每年",
        "yes" to "是",
        "no" to "否",
    )

    val habitPulseHabitEN: Map<String, String> = mapOf(
        "力量训练" to "Strength Training",
        "晨跑 5km" to "Morning Run 5km",
        "拉伸冥想" to "Stretch & Meditate",
    )

    // Flagship 6 canonical enum mappings (key -> EN / ZH display label)
    val lifeLabFeelingEN: Map<String, String> = mapOf(
        "steady" to "Steady",
        "energized" to "Energized",
        "tired" to "Tired",
    )
    val lifeLabFeelingZH: Map<String, String> = mapOf(
        "steady" to "平稳",
        "energized" to "精力充沛",
        "tired" to "疲惫",
    )

    val weekendHandoffBucketEN: Map<String, String> = mapOf(
        "today" to "Do Today",
        "tomorrow" to "Can Wait",
        "done" to "Handed Off",
    )
    val weekendHandoffBucketZH: Map<String, String> = mapOf(
        "today" to "今日必处理",
        "tomorrow" to "可等明天",
        "done" to "已交接",
    )
    val weekendHandoffPriorityEN: Map<String, String> = mapOf(
        "must" to "Must Do",
        "normal" to "Routine",
    )
    val weekendHandoffPriorityZH: Map<String, String> = mapOf(
        "must" to "务必完成",
        "normal" to "常规照护",
    )
    val weekendHandoffNoteKindEN: Map<String, String> = mapOf(
        "preference" to "Preference",
        "taboo" to "Avoid",
        "emergency" to "Emergency",
    )
    val weekendHandoffNoteKindZH: Map<String, String> = mapOf(
        "preference" to "偏好",
        "taboo" to "禁忌",
        "emergency" to "紧急联系",
    )

    val decisionJournalStatusEN: Map<String, String> = mapOf(
        "pending" to "Pending Review",
        "reviewed" to "Reviewed",
    )
    val decisionJournalStatusZH: Map<String, String> = mapOf(
        "pending" to "待回看",
        "reviewed" to "已复盘",
    )

    val objectAfterlifeConditionEN: Map<String, String> = mapOf(
        "mint" to "Mint",
        "patina" to "Patina",
        "mending" to "Needs Care",
        "retired" to "Retired",
    )
    val objectAfterlifeConditionZH: Map<String, String> = mapOf(
        "mint" to "完好如新",
        "patina" to "岁月痕迹",
        "mending" to "待修整",
        "retired" to "已退役",
    )
    val objectAfterlifeCareActionEN: Map<String, String> = mapOf(
        "clean" to "Clean",
        "oil" to "Oil & Condition",
        "repair" to "Repair",
        "tune" to "Tune",
    )
    val objectAfterlifeCareActionZH: Map<String, String> = mapOf(
        "clean" to "清洁",
        "oil" to "上油养护",
        "repair" to "修补",
        "tune" to "调校",
    )

    val tempRuleLabVerdictEN: Map<String, String> = mapOf(
        "keep" to "Keep",
        "tweak" to "Adjust",
        "drop" to "Drop",
    )
    val tempRuleLabVerdictZH: Map<String, String> = mapOf(
        "keep" to "保留",
        "tweak" to "调整",
        "drop" to "废止",
    )

    val userManualChapterEN: Map<String, String> = mapOf(
        "rhythm" to "Daily Rhythm",
        "communication" to "Communication",
        "focus" to "Deep Focus",
        "recharge" to "Recharge",
    )
    val userManualChapterZH: Map<String, String> = mapOf(
        "rhythm" to "日常节奏",
        "communication" to "沟通方式",
        "focus" to "专注习惯",
        "recharge" to "恢复能量",
    )
    val userManualAudienceEN: Map<String, String> = mapOf(
        "both" to "Everyone",
        "self" to "Just Me",
        "partner" to "Collaborators",
    )
    val userManualAudienceZH: Map<String, String> = mapOf(
        "both" to "全部可见",
        "self" to "仅自己",
        "partner" to "给协作者",
    )
    val userManualStatusEN: Map<String, String> = mapOf(
        "inbox" to "Pending Review",
        "confirmed" to "Confirmed",
        "dismissed" to "Dismissed",
    )
    val userManualStatusZH: Map<String, String> = mapOf(
        "inbox" to "待确认",
        "confirmed" to "已确认",
        "dismissed" to "已忽略",
    )

    // -----------------------------------------------------------------------
    // Reverse search entries (display label / synonym -> canonical stored key)
    // -----------------------------------------------------------------------

    private data class ReverseSearchEntry(
        val keyword: String,
        val minPrefixLength: Int?,
        val canonicalValue: String,
    )

    private val dailyLedgerReverseSearch = listOf(
        ReverseSearchEntry("dining", 3, "餐饮"),
        ReverseSearchEntry("transport", 3, "交通"),
        ReverseSearchEntry("housing", 3, "居住"),
        ReverseSearchEntry("shopping", 3, "购物"),
        ReverseSearchEntry("entertainment", 3, "娱乐"),
        ReverseSearchEntry("salary", 3, "薪资"),
        ReverseSearchEntry("other", 3, "其他"),
        ReverseSearchEntry("food", null, "餐饮"),
        ReverseSearchEntry("meal", null, "餐饮"),
        ReverseSearchEntry("transit", null, "交通"),
        ReverseSearchEntry("commute", null, "交通"),
        ReverseSearchEntry("rent", null, "居住"),
        ReverseSearchEntry("misc", null, "其他"),
    )

    private val habitPulseReverseSearch = listOf(
        ReverseSearchEntry("strength training", 5, "力量训练"),
        ReverseSearchEntry("strength", 4, "力量训练"),
        ReverseSearchEntry("morning run 5km", 7, "晨跑 5km"),
        ReverseSearchEntry("morning run", null, "晨跑 5km"),
        ReverseSearchEntry("run", null, "晨跑 5km"),
        ReverseSearchEntry("stretch & meditate", 5, "拉伸冥想"),
        ReverseSearchEntry("stretch", 4, "拉伸冥想"),
        ReverseSearchEntry("meditate", 4, "拉伸冥想"),
    )

    private val lifeLabReverseSearch = listOf(
        ReverseSearchEntry("steady", 3, "steady"),
        ReverseSearchEntry("平稳", null, "steady"),
        ReverseSearchEntry("energized", 4, "energized"),
        ReverseSearchEntry("精力充沛", null, "energized"),
        ReverseSearchEntry("充沛", null, "energized"),
        ReverseSearchEntry("tired", 3, "tired"),
        ReverseSearchEntry("疲惫", null, "tired"),
    )

    private val weekendHandoffReverseSearch = listOf(
        ReverseSearchEntry("do today", 4, "today"),
        ReverseSearchEntry("today", 3, "today"),
        ReverseSearchEntry("今日必处理", null, "today"),
        ReverseSearchEntry("can wait", 4, "tomorrow"),
        ReverseSearchEntry("tomorrow", 3, "tomorrow"),
        ReverseSearchEntry("可等明天", null, "tomorrow"),
        ReverseSearchEntry("handed off", 4, "done"),
        ReverseSearchEntry("done", 3, "done"),
        ReverseSearchEntry("已交接", null, "done"),
        ReverseSearchEntry("must do", 4, "must"),
        ReverseSearchEntry("务必完成", null, "must"),
        ReverseSearchEntry("必做", null, "must"),
        ReverseSearchEntry("routine", 4, "normal"),
        ReverseSearchEntry("常规照护", null, "normal"),
        ReverseSearchEntry("preference", 4, "preference"),
        ReverseSearchEntry("偏好", null, "preference"),
        ReverseSearchEntry("avoid", 3, "taboo"),
        ReverseSearchEntry("taboo", 3, "taboo"),
        ReverseSearchEntry("禁忌", null, "taboo"),
        ReverseSearchEntry("emergency", 4, "emergency"),
        ReverseSearchEntry("紧急联系", null, "emergency"),
        ReverseSearchEntry("紧急", null, "emergency"),
    )

    private val decisionJournalReverseSearch = listOf(
        ReverseSearchEntry("pending review", 4, "pending"),
        ReverseSearchEntry("pending", 3, "pending"),
        ReverseSearchEntry("待回看", null, "pending"),
        ReverseSearchEntry("reviewed", 4, "reviewed"),
        ReverseSearchEntry("已复盘", null, "reviewed"),
    )

    private val objectAfterlifeReverseSearch = listOf(
        ReverseSearchEntry("mint", 3, "mint"),
        ReverseSearchEntry("完好如新", null, "mint"),
        ReverseSearchEntry("如新", null, "mint"),
        ReverseSearchEntry("patina", 3, "patina"),
        ReverseSearchEntry("岁月痕迹", null, "patina"),
        ReverseSearchEntry("包浆", null, "patina"),
        ReverseSearchEntry("needs care", 5, "mending"),
        ReverseSearchEntry("mending", 4, "mending"),
        ReverseSearchEntry("待修整", null, "mending"),
        ReverseSearchEntry("待修", null, "mending"),
        ReverseSearchEntry("retired", 4, "retired"),
        ReverseSearchEntry("已退役", null, "retired"),
        ReverseSearchEntry("退役", null, "retired"),
        ReverseSearchEntry("clean", 3, "clean"),
        ReverseSearchEntry("清洁", null, "clean"),
        ReverseSearchEntry("oil & condition", 5, "oil"),
        ReverseSearchEntry("oil", null, "oil"),
        ReverseSearchEntry("上油养护", null, "oil"),
        ReverseSearchEntry("上油", null, "oil"),
        ReverseSearchEntry("repair", 3, "repair"),
        ReverseSearchEntry("修补", null, "repair"),
        ReverseSearchEntry("tune", 3, "tune"),
        ReverseSearchEntry("调校", null, "tune"),
    )

    private val tempRuleLabReverseSearch = listOf(
        ReverseSearchEntry("keep", 3, "keep"),
        ReverseSearchEntry("保留", null, "keep"),
        ReverseSearchEntry("adjust", 4, "tweak"),
        ReverseSearchEntry("tweak", 3, "tweak"),
        ReverseSearchEntry("调整", null, "tweak"),
        ReverseSearchEntry("drop", 3, "drop"),
        ReverseSearchEntry("废止", null, "drop"),
    )

    private val userManualReverseSearch = listOf(
        ReverseSearchEntry("daily rhythm", 5, "rhythm"),
        ReverseSearchEntry("rhythm", 3, "rhythm"),
        ReverseSearchEntry("日常节奏", null, "rhythm"),
        ReverseSearchEntry("作息与精力", null, "rhythm"),
        ReverseSearchEntry("communication", 4, "communication"),
        ReverseSearchEntry("沟通方式", null, "communication"),
        ReverseSearchEntry("deep focus", 4, "focus"),
        ReverseSearchEntry("focus", 3, "focus"),
        ReverseSearchEntry("专注习惯", null, "focus"),
        ReverseSearchEntry("专注与工作", null, "focus"),
        ReverseSearchEntry("recharge", 4, "recharge"),
        ReverseSearchEntry("恢复能量", null, "recharge"),
        ReverseSearchEntry("恢复与充电", null, "recharge"),
        ReverseSearchEntry("everyone", 4, "both"),
        ReverseSearchEntry("both", 3, "both"),
        ReverseSearchEntry("全部可见", null, "both"),
        ReverseSearchEntry("just me", 4, "self"),
        ReverseSearchEntry("self", 3, "self"),
        ReverseSearchEntry("仅自己", null, "self"),
        ReverseSearchEntry("给自己", null, "self"),
        ReverseSearchEntry("collaborators", 5, "partner"),
        ReverseSearchEntry("partner", 4, "partner"),
        ReverseSearchEntry("给协作者", null, "partner"),
        ReverseSearchEntry("给合作者", null, "partner"),
        ReverseSearchEntry("pending review", 6, "inbox"),
        ReverseSearchEntry("pending", 3, "inbox"),
        ReverseSearchEntry("inbox", 3, "inbox"),
        ReverseSearchEntry("待确认", null, "inbox"),
        ReverseSearchEntry("confirmed", 4, "confirmed"),
        ReverseSearchEntry("已确认", null, "confirmed"),
        ReverseSearchEntry("dismissed", 4, "dismissed"),
        ReverseSearchEntry("已忽略", null, "dismissed"),
    )

    // -----------------------------------------------------------------------
    // Static bilingual copy tables (exact whitelisted strings only)
    // -----------------------------------------------------------------------

    private val commonStaticEN: Map<String, String> = mapOf(
        "删除" to "Delete",
        "取消" to "Cancel",
        "保存" to "Save",
        "保存修改" to "Save Changes",
        "确认" to "Confirm",
        "备注" to "Note",
        "搜索..." to "Search...",
        "全部" to "All",
        "+ 自定义" to "+ Custom",
    )

    private val caffeineStaticEN: Map<String, String> = mapOf(
        "咖啡因雷达" to "Caffeine Radar",
        "实时估算体内咖啡因半衰期残留，追踪每日摄入与近 7 日趋势" to "Estimate real-time caffeine half-life level, daily intake, and 7-day trend",
        "咖啡因记录" to "Caffeine Entry",
        "当前体内残留" to "Active in System",
        "今日累计摄入" to "Today's Intake",
        "近 7 日摄入趋势" to "7-Day Intake Trend",
        "每日上限 400mg" to "Daily limit 400mg",
        "今日记录" to "Today's Entries",
        "今日代谢曲线" to "Today's Decay Curve",
        "50mg 安心入睡线" to "50mg Sleep-Safe Line",
        "咖啡因液面" to "Caffeine Level",
        "记一杯" to "Log Drink",
        "自定义饮品" to "Custom Drink",
        "饮品" to "Drink",
        "如 乌龙茶" to "e.g. Oolong Tea",
        "咖啡因 (mg)" to "Caffeine (mg)",
        "如 60" to "e.g. 60",
    )

    private val dailyLedgerStaticEN: Map<String, String> = mapOf(
        "极简日常记账" to "Daily Ledger",
        "每日账本" to "Daily Ledger",
        "按月翻页收支统计、关键字实时检索与分类占比可视化" to "Monthly income & expense tracking, live search, and category breakdown",
        "本月支出" to "Monthly Expenses",
        "本月收入" to "Monthly Income",
        "支出分类占比" to "Spending by Category",
        "收支明细" to "Transactions",
        "本月预算水位" to "Monthly Budget Level",
        "记一笔" to "Add Entry",
        "确认记一笔" to "Save Entry",
        "午饭 38 餐饮" to "Lunch 38 Dining",
        "咖啡 28" to "Coffee 28",
        "地铁 6 交通" to "Subway 6 Transport",
        "项目名称" to "Item",
        "如 午饭" to "e.g. Lunch",
        "金额 (元)" to "Amount",
        "类型" to "Type",
        "分类" to "Category",
        "支出" to "Expense",
        "收入" to "Income",
    )

    private val habitPulseStaticEN: Map<String, String> = mapOf(
        "习惯与健身打卡" to "Habit Pulse",
        "习惯脉搏" to "Habit Pulse",
        "支持连续天数 streak 统计、一键打卡/撤销切换与近 7 日打卡趋势" to "Track streaks, toggle daily check-ins in one tap, and view 7-day trends",
        "连续打卡" to "Streak",
        "累计完成" to "Total Check-ins",
        "历史打卡记录" to "Check-in History",
        "习惯弹珠罐" to "Habit Pebble Jar",
        "成长幼苗" to "Growth Sprout",
        "专注计时" to "Focus Timer",
        "记下打卡" to "Log Check-in",
        "打卡" to "Check In",
        "习惯" to "Habit",
        "如 游泳" to "e.g. Swimming",
        "时长 (分钟)" to "Duration (min)",
    )

    private val lifeLabStaticEN: Map<String, String> = mapOf(
        "生活试验台" to "Life Lab · 14-Day Experiment",
        "用 14 天小试验记录节奏变化，警戒带与目标线一目了然，到期只读复盘不自动改写记录。" to "Run a 14-day personal experiment with safe bands, target lines, and a read-only end review.",
        "试验记录" to "Experiment Log",
        "14 天试验印章" to "14-Day Stamps",
        "只读复盘" to "Read-Only Review",
        "平稳" to "Steady",
        "精力充沛" to "Energized",
        "偏累" to "Tired",
        "疲惫" to "Tired",
    )

    private val weekendHandoffStaticEN: Map<String, String> = mapOf(
        "交接岛" to "Weekend Handoff",
        "三列交接看板配偏好与禁忌卡片，可一键导出离线单文件 HTML 发给家人或照护人。" to "Three-lane handoff board with preference & taboo notes, exportable as an offline HTML card.",
        "今日必处理" to "Do Today",
        "可等明天" to "Can Wait",
        "已交接" to "Handed Off",
        "务必完成" to "Must Do",
        "常规照护" to "Routine",
        "偏好" to "Preference",
        "禁忌" to "Avoid",
        "紧急联系" to "Emergency",
        "应急" to "Emergency",
        "偏好与禁忌" to "Preferences & Taboos",
        "导出离线交接卡" to "Export Offline Handoff Card",
        "+ 新增交接事项" to "+ Add Handoff Item",
        "加入看板" to "Add to Board",
        "事项标题" to "Task Title",
        "如 晚间换温水与湿粮" to "e.g. Refresh warm water & wet food",
        "照护细节" to "Care Notes",
        "写下剂量、位置或注意事项" to "Portions, locations, or special reminders",
        "分组" to "Lane",
        "优先级" to "Priority",
        "建议时间段" to "Time Window",
        "如 傍晚 18:30" to "e.g. 18:30",
        "还没有交接事项" to "No handoff items yet",
        "选一张常见照护场景快速开始，或点击上方新增" to "Pick a common care scenario below or add one above",
        "新增事项" to "Add Item",
        "早晚换温水与湿粮" to "Morning & evening water and wet food",
        "注明食量、水碗位置与储粮罐" to "Note portion sizes, bowl spot, and food bin",
        "阳台绿植浇水与通风" to "Water balcony plants & air out",
        "标明喜阴/喜阳与浇水量" to "Note sun/shade needs and watering amount",
        "出门前核对门窗与电源" to "Check doors, windows & outlets before leaving",
        "交代纱窗锁扣、燃气阀与备用钥匙" to "Note screen latches, gas valve, and spare key",
    )

    private val decisionJournalStaticEN: Map<String, String> = mapOf(
        "选择日志" to "Decision Journal",
        "整理材料，判断归你" to "Context organized; the call is yours",
        "时间轴配确定性×影响度四象限，30/90 天到期并排回看当时判断与实际结果。" to "Timeline and certainty-by-impact quadrant with side-by-side 30/90-day reviews.",
        "当时判断" to "Initial Thesis",
        "实际结果" to "Actual Outcome",
        "到期回看" to "Review Due",
        "当时 vs 现在" to "Then vs Now",
        "到期并排复盘" to "Side-by-Side Review",
        "确定性 × 影响度" to "Certainty × Impact",
        "选择时间轴" to "Decision Timeline",
        "记录新选择" to "New Decision",
        "存档选择" to "Save Decision",
        "保存复盘" to "Save Review",
        "+ 记录新决定" to "+ Log Decision",
        "决定标题" to "Decision Title",
        "如 拒绝并行接第二个兼职项目" to "e.g. Decline taking a second side project",
        "当时判断与理由" to "Initial Thesis & Reasoning",
        "写下你此刻最真实的预期与前提假设" to "Record your honest expectations and key assumptions",
        "待回看" to "Pending Review",
        "已复盘" to "Reviewed",
    )

    private val objectAfterlifeStaticEN: Map<String, String> = mapOf(
        "物品余生" to "Object Afterlife",
        "记录器物磨损、保养周期与故事，可导出零隐私附件 ID 的离线转赠档案卡。" to "Track patina, care cycles, and stories; export an offline handover archive with zero private attachment IDs.",
        "保养记录" to "Care Log",
        "器物档案" to "Object Shelf",
        "转赠档案卡" to "Handover Archive Card",
        "写入时间轴" to "Log Care",
        "相机清洁镜头" to "Clean camera lens",
        "背包涂蜡保养" to "Wax backpack care",
        "器物名称" to "Object Name",
        "如 相机 / 帆布包" to "e.g. Camera / Canvas Bag",
        "保养动作" to "Care Action",
        "磨损与修护细节" to "Wear & Care Notes",
        "完好如新" to "Mint",
        "岁月痕迹" to "Patina",
        "待修整" to "Needs Care",
        "已退役" to "Retired",
        "清洁" to "Clean",
        "上油" to "Oil & Condition",
        "上油养护" to "Oil & Condition",
        "修护" to "Repair",
        "修补" to "Repair",
        "校准" to "Tune",
        "调校" to "Tune",
    )

    private val tempRuleLabStaticEN: Map<String, String> = mapOf(
        "小型规则试行" to "Temporary Rule Lab",
        "用 14 天印章与摩擦笔记试行一条生活规则，到期决定保留、调整或废止。" to "Trial one small rule for 14 days with stamps and friction notes, then keep, tweak, or drop it.",
        "试行进度" to "Trial Progress",
        "摩擦笔记" to "Friction Notes",
        "到期结论" to "Trial Verdict",
        "保留" to "Keep",
        "调整" to "Adjust",
        "废止" to "Drop",
        "继续" to "Keep",
        "微调" to "Adjust",
        "结束" to "Drop",
    )

    private val userManualStaticEN: Map<String, String> = mapOf(
        "个人说明书" to "User Manual of Me",
        "分章节写下你的节奏、沟通与恢复方式；偏好收件箱仅在你本人确认后才写入记忆。" to "Share how you work, communicate, and recharge; preference notes are saved only after you confirm.",
        "作息节奏、沟通边界与充电方式 · 默认静音，按需打开" to "Energy rhythm, boundaries & recharge · Quiet by default",
        "说明书章节" to "Manual Chapters",
        "导出卡片可发给新合作者或朋友" to "Shareable card for collaborators & friends",
        "待你确认" to "Pending Review",
        "未经本人确认不会静默写入记忆" to "Nothing saves silently without your confirmation",
        "与我协作与相处" to "Working With Me",
        "慢慢写，随着人生阶段随时更新" to "Write gradually and update as life evolves",
        "自然偏好记忆收件箱" to "Preference Memory Inbox",
        "每一条草稿都必须由你点选「确认」或「忽略」，绝不暗自生效" to "Every draft awaits your confirmation or dismissal",
        "全部" to "All",
        "收件箱很安静" to "Inbox is quiet",
        "当你发现一条想长期记住的小偏好，随时先暂存在这里" to "Capture lasting personal preferences here anytime",
        "添一条偏好" to "Add Preference",
        "偏好收件箱" to "Preference Inbox",
        "待确认" to "Pending Review",
        "已确认" to "Confirmed",
        "已忽略" to "Dismissed",
        "确认写入偏好记忆" to "Confirm & Save Preference",
        "日常节奏" to "Daily Rhythm",
        "作息与精力" to "Daily Rhythm",
        "沟通方式" to "Communication",
        "专注习惯" to "Deep Focus",
        "专注与工作" to "Deep Focus",
        "恢复能量" to "Recharge",
        "恢复与充电" to "Recharge",
        "全部可见" to "Everyone",
        "仅自己" to "Just Me",
        "给自己" to "Just Me",
        "给协作者" to "Collaborators",
        "给合作者" to "Collaborators",
        "+ 写新章节" to "+ New Chapter",
        "帮我起标题与分类" to "Suggest Title & Category",
        "收入说明书" to "Save Chapter",
        "章节标题" to "Chapter Title",
        "如 我在上午最有耐心（留空自动生成）" to "e.g. Most patient in the morning (leave blank to auto-title)",
        "如 我在上午最有耐心" to "e.g. Most patient in the morning",
        "正文" to "Body",
        "用自然、诚实的几句话介绍你的节奏、边界或沟通方式" to "Describe your rhythm, boundaries, or communication style",
        "用自然、诚实的几句话介绍自己" to "Write a few honest sentences about how you work",
        "章节主题" to "Chapter Theme",
        "主题" to "Theme",
        "阅读视角" to "Audience",
        "说明书还是空白页" to "Your manual is still blank",
        "写下你精力最好的时段、喜欢的沟通方式与真正能充电的事" to "Capture your peak hours, communication preferences, and what recharges you",
        "写第一章" to "Write First Chapter",
        "我精力最好的时段" to "When my energy peaks",
        "上午还是深夜最适合深度工作？" to "Morning or late night for deep work?",
        "我偏好的沟通与同步方式" to "How I prefer to communicate & sync",
        "先发文字还是直接拉会讨论？" to "Async notes first or a quick call?",
        "不被打扰的深度工作习惯" to "Uninterrupted deep-focus habits",
        "何时需要静音，如何判断紧急事项？" to "When notifications stay muted and what counts as urgent",
        "真正能让我恢复能量的事" to "What truly recharges my energy",
        "累了之后最有效的独处或放松方式" to "Solitude or downtime that restores me after a long day",
        "接收反馈时我希望被怎么说" to "How I prefer to receive feedback",
        "先给结论还是先聊背景？" to "Bottom line first or full context?",
        "下班与周末的响应边界" to "After-hours & weekend boundaries",
        "哪些时段默认离线不看消息" to "Hours when I am offline by default",
    )

    // -----------------------------------------------------------------------
    // Public API
    // -----------------------------------------------------------------------

    fun isBuiltInSeed(islandId: String): Boolean = islandId in builtInSeedIslandIds

    @Suppress("DEPRECATION")
    @Deprecated("Use isBuiltInSeed instead", ReplaceWith("isBuiltInSeed(islandId)"))
    fun isFlagshipSeed(islandId: String): Boolean = islandId in flagshipSeedIslandIds

    fun staticTranslationsEN(islandId: String): Map<String, String> = when (islandId) {
        "caffeine_tracker" -> commonStaticEN + caffeineStaticEN
        "daily_ledger" -> commonStaticEN + dailyLedgerCategoryEN + dailyLedgerStaticEN
        "habit_pulse" -> commonStaticEN + habitPulseHabitEN + habitPulseStaticEN
        "life_lab" -> commonStaticEN + lifeLabFeelingEN + lifeLabStaticEN
        "weekend_handoff" -> commonStaticEN + weekendHandoffBucketEN + weekendHandoffPriorityEN +
            weekendHandoffNoteKindEN + weekendHandoffStaticEN
        "decision_journal" -> commonStaticEN + decisionJournalStatusEN + decisionJournalStaticEN
        "object_afterlife" -> commonStaticEN + objectAfterlifeConditionEN + objectAfterlifeCareActionEN +
            objectAfterlifeStaticEN
        "temp_rule_lab" -> commonStaticEN + tempRuleLabVerdictEN + tempRuleLabStaticEN
        "user_manual" -> commonStaticEN + userManualChapterEN + userManualAudienceEN + userManualStatusEN + userManualStaticEN
        else -> emptyMap()
    }

    /**
     * Display-localizes canonical enum values without altering stored SQLite keys.
     */
    fun localizedEnumDisplayValue(
        canonicalValue: String,
        islandId: String,
        isEnglish: Boolean,
    ): String {
        if (!isBuiltInSeed(islandId)) {
            if (isEnglish) return canonicalValue
            return genericEnumDisplayZH[canonicalValue]
                ?: genericEnumDisplayZH[canonicalValue.lowercase()]
                ?: canonicalValue
        }
        return when (islandId) {
            "daily_ledger" -> if (isEnglish) {
                dailyLedgerCategoryEN[canonicalValue] ?: dailyLedgerKindEN[canonicalValue] ?: canonicalValue
            } else {
                // Category keys are already canonical Chinese; only the English
                // `kind` tokens need a Chinese display mapping.
                dailyLedgerKindZH[canonicalValue] ?: canonicalValue
            }
            "habit_pulse" -> if (isEnglish) habitPulseHabitEN[canonicalValue] ?: canonicalValue else canonicalValue
            "life_lab" -> (if (isEnglish) lifeLabFeelingEN else lifeLabFeelingZH)[canonicalValue] ?: canonicalValue
            "weekend_handoff" -> {
                val buckets = if (isEnglish) weekendHandoffBucketEN else weekendHandoffBucketZH
                val priorities = if (isEnglish) weekendHandoffPriorityEN else weekendHandoffPriorityZH
                val kinds = if (isEnglish) weekendHandoffNoteKindEN else weekendHandoffNoteKindZH
                buckets[canonicalValue] ?: priorities[canonicalValue] ?: kinds[canonicalValue] ?: canonicalValue
            }
            "decision_journal" -> (if (isEnglish) decisionJournalStatusEN else decisionJournalStatusZH)[canonicalValue]
                ?: canonicalValue
            "object_afterlife" -> {
                val conds = if (isEnglish) objectAfterlifeConditionEN else objectAfterlifeConditionZH
                val actions = if (isEnglish) objectAfterlifeCareActionEN else objectAfterlifeCareActionZH
                conds[canonicalValue] ?: actions[canonicalValue] ?: canonicalValue
            }
            "temp_rule_lab" -> (if (isEnglish) tempRuleLabVerdictEN else tempRuleLabVerdictZH)[canonicalValue]
                ?: canonicalValue
            "user_manual" -> {
                val chapters = if (isEnglish) userManualChapterEN else userManualChapterZH
                val audiences = if (isEnglish) userManualAudienceEN else userManualAudienceZH
                val statuses = if (isEnglish) userManualStatusEN else userManualStatusZH
                chapters[canonicalValue]
                    ?: audiences[canonicalValue]
                    ?: statuses[canonicalValue]
                    ?: (if (isEnglish) userManualStaticEN[canonicalValue] else null)
                    ?: canonicalValue
            }
            else -> canonicalValue
        }
    }

    /**
     * Display label for an enum option / current enum value in form pickers (Item 99 A10.6):
     * - For built-in seed islands in English (`isEnglish == true`), [SeedLocalizationOverlay] English
     *   labels take priority over Chinese `enumLabels` embedded in seed JSON.
     * - For Chinese mode or non-seed AI islands, FFI `enumLabels` take priority, falling back to
     *   [SeedLocalizationOverlay] (`genericEnumDisplayZH` / built-in tables).
     * - Canonical storage values are never mutated.
     */
    fun enumOptionDisplayLabel(
        canonicalValue: String,
        islandId: String?,
        isEnglish: Boolean,
        enumLabels: Map<String, String> = emptyMap(),
    ): String {
        val id = islandId.orEmpty()
        val ffiLabel = enumLabels[canonicalValue]?.trim()?.takeIf { it.isNotEmpty() }
        if (isEnglish && isBuiltInSeed(id)) {
            val overlayEn = localizedEnumDisplayValue(canonicalValue, id, isEnglish = true)
            if (overlayEn != canonicalValue) return overlayEn
            if (ffiLabel != null) {
                val mappedFfi = mapText(ffiLabel, id, isEnglish = true)
                if (mappedFfi != ffiLabel) return mappedFfi
            }
            return ffiLabel ?: overlayEn
        }
        if (ffiLabel != null) {
            return ffiLabel
        }
        return localizedEnumDisplayValue(canonicalValue, id, isEnglish)
    }

    /**
     * Maps exact whitelisted copy strings and finite runtime templates for built-in seeds.
     * Custom user text and non-seed islands pass through unchanged.
     */
    fun mapText(
        text: String,
        islandId: String,
        isEnglish: Boolean,
    ): String {
        if (text.isEmpty() || !isBuiltInSeed(islandId)) return text
        if (islandId in starterSeedIslandIds && islandId !in classicSeedIslandIds) {
            if (text.contains(" · ")) {
                val parts = text.split(" · ")
                var changed = false
                val mapped = parts.map { part ->
                    val enumTr = localizedEnumDisplayValue(part, islandId, isEnglish)
                    if (enumTr != part) {
                        changed = true
                        enumTr
                    } else {
                        val tplTr = mapFlagshipSimpleTemplate(part, isEnglish)
                        if (tplTr != null) {
                            changed = true
                            tplTr
                        } else {
                            part
                        }
                    }
                }
                if (changed) {
                    return mapped.joinToString(" · ")
                }
            }
            mapFlagshipSimpleTemplate(text, isEnglish)?.let { return it }
        }
        if (!isEnglish) {
            return localizedEnumDisplayValue(text, islandId, isEnglish = false)
        }
        lookupExactEN(text, islandId)?.let { return it }
        mapRuntimeTemplateEN(text, islandId)?.let { return it }
        return text
    }

    /**
     * Reverse-maps display search keywords back to canonical stored SQLite enum values.
     */
    fun mapSearchQueryForSeed(
        islandId: String,
        rawQuery: String,
    ): String {
        val trimmed = rawQuery.trim()
        if (trimmed.isEmpty() || !isBuiltInSeed(islandId)) return rawQuery
        val lowered = trimmed.lowercase()
        val entries = when (islandId) {
            "daily_ledger" -> dailyLedgerReverseSearch
            "habit_pulse" -> habitPulseReverseSearch
            "life_lab" -> lifeLabReverseSearch
            "weekend_handoff" -> weekendHandoffReverseSearch
            "decision_journal" -> decisionJournalReverseSearch
            "object_afterlife" -> objectAfterlifeReverseSearch
            "temp_rule_lab" -> tempRuleLabReverseSearch
            "user_manual" -> userManualReverseSearch
            else -> return rawQuery
        }

        entries.firstOrNull { it.keyword == lowered }?.let { return it.canonicalValue }

        val prefixMatches = entries.mapNotNull { entry ->
            val minLen = entry.minPrefixLength ?: return@mapNotNull null
            if (lowered.length >= minLen && entry.keyword.startsWith(lowered)) {
                entry.canonicalValue
            } else {
                null
            }
        }.toSet()
        if (prefixMatches.size == 1) {
            return prefixMatches.first()
        }
        return rawQuery
    }

    fun localizedSummary(
        summary: FfiIslandSummary,
        isEnglish: Boolean,
    ): FfiIslandSummary {
        if (!isBuiltInSeed(summary.islandId)) return summary
        if (!isEnglish) return summary
        val table = staticTranslationsEN(summary.islandId)
        val mappedName = table[summary.name] ?: summary.name
        val mappedDesc = summary.description?.let { table[it] ?: it }
        return summary.copy(name = mappedName, description = mappedDesc)
    }

    fun localizedArena(
        arena: FfiResolvedArena,
        islandId: String,
        isEnglish: Boolean,
    ): FfiResolvedArena {
        // Item 129 / R4-F02+F03: zh must also localize enum badges for AI-created islands
        // (`mapText` stays a no-op for non-built-in islands, so only enum display values change).
        if (!isBuiltInSeed(islandId) && isEnglish) return arena
        val localizedNodes = arena.nodes.map { node ->
            node.copy(kind = localizeNodeKind(node.kind, islandId, isEnglish))
        }
        return arena.copy(nodes = localizedNodes)
    }

    // -----------------------------------------------------------------------
    // Private helpers
    // -----------------------------------------------------------------------

    private fun lookupExactEN(text: String, islandId: String): String? {
        commonStaticEN[text]?.let { return it }
        return when (islandId) {
            "caffeine_tracker" -> caffeineStaticEN[text]
            "daily_ledger" -> dailyLedgerCategoryEN[text] ?: dailyLedgerKindEN[text] ?: dailyLedgerStaticEN[text]
            "habit_pulse" -> habitPulseHabitEN[text] ?: habitPulseStaticEN[text]
            "life_lab" -> lifeLabFeelingEN[text] ?: lifeLabStaticEN[text]
            "weekend_handoff" -> weekendHandoffBucketEN[text]
                ?: weekendHandoffPriorityEN[text]
                ?: weekendHandoffNoteKindEN[text]
                ?: weekendHandoffStaticEN[text]
            "decision_journal" -> decisionJournalStatusEN[text] ?: decisionJournalStaticEN[text]
            "object_afterlife" -> objectAfterlifeConditionEN[text]
                ?: objectAfterlifeCareActionEN[text]
                ?: objectAfterlifeStaticEN[text]
            "temp_rule_lab" -> tempRuleLabVerdictEN[text] ?: tempRuleLabStaticEN[text]
            "user_manual" -> userManualChapterEN[text]
                ?: userManualAudienceEN[text]
                ?: userManualStatusEN[text]
                ?: userManualStaticEN[text]
            else -> null
        }
    }

    private fun mapFlagshipSimpleTemplate(text: String, isEnglish: Boolean): String? = if (isEnglish) {
        stripAffixes(text, "第 ", " 天")?.takeIf(::isNumericToken)?.let { "Day $it" }
            ?: stripAffixes(text, "每 ", " 天保养")?.takeIf(::isNumericToken)?.let { "Care every $it days" }
            ?: stripAffixes(text, "", " 章")?.takeIf(::isNumericToken)?.let { "$it ch" }
            ?: stripAffixes(text, "", " 条")?.takeIf(::isNumericToken)?.let { "$it items" }
    } else {
        if (text.startsWith("Day ")) {
            val n = text.removePrefix("Day ")
            if (isNumericToken(n)) "第 $n 天" else null
        } else {
            stripAffixes(text, "Care every ", " days")?.takeIf(::isNumericToken)?.let { "每 $it 天保养" }
        }
    }

    private fun mapRuntimeTemplateEN(text: String, islandId: String): String? = when (islandId) {
        "caffeine_tracker" -> {
            stripAffixes(text, "建议上限 ", " 杯")?.let { inner ->
                val parts = inner.split(" mg · ")
                if (parts.size == 2 && isNumericToken(parts[0]) && isNumericToken(parts[1])) {
                    val unit = if (parts[1] == "1") "cup" else "cups"
                    "Limit ${parts[0]} mg · ${parts[1]} $unit"
                } else {
                    null
                }
            }
        }
        "daily_ledger" -> {
            stripAffixes(text, "共 ", " 笔支出")?.takeIf(::isNumericToken)?.let { n ->
                "$n ${if (n == "1") "expense" else "expenses"}"
            } ?: text.split(" · ", limit = 2).takeIf { it.size == 2 }?.let { (head, tail) ->
                dailyLedgerCategoryEN[head]?.let { mapped ->
                    if (tail.isEmpty()) mapped else "$mapped · $tail"
                }
            }
        }
        "habit_pulse" -> {
            when {
                text.startsWith("当前目标：") -> {
                    val habit = text.removePrefix("当前目标：")
                    "Current goal: ${habitPulseHabitEN[habit] ?: habit}"
                }
                else -> stripAffixes(text, "", " 分钟")?.takeIf(::isNumericToken)?.let { "$it min" }
                    ?: stripAffixes(text, "", " 天")?.takeIf(::isNumericToken)?.let { n ->
                        "$n ${if (n == "1") "day" else "days"}"
                    }
                    ?: stripAffixes(text, "", " 次")?.takeIf(::isNumericToken)?.let { n ->
                        "$n ${if (n == "1") "check-in" else "check-ins"}"
                    }
            }
        }
        else -> null
    }

    private fun stripAffixes(text: String, prefix: String, suffix: String): String? {
        if (!text.startsWith(prefix) || !text.endsWith(suffix) || text.length < prefix.length + suffix.length) {
            return null
        }
        return text.substring(prefix.length, text.length - suffix.length)
    }

    private fun isNumericToken(raw: String): Boolean {
        val t = raw.trim()
        return t.isNotEmpty() && t.all { it in '0'..'9' || it == '.' || it == '-' || it == ',' }
    }

    private fun localizeAction(action: FfiActionBinding, islandId: String, isEnglish: Boolean): FfiActionBinding {
        val confirm = action.confirm ?: return action
        fun tr(s: String): String = mapText(s, islandId, isEnglish)
        return action.copy(
            confirm = FfiConfirmSpec(
                title = tr(confirm.title),
                message = confirm.message?.let(::tr),
                confirmLabel = confirm.confirmLabel?.let(::tr),
                cancelLabel = confirm.cancelLabel?.let(::tr),
                destructive = confirm.destructive,
            ),
        )
    }

    private fun localizeNodeKind(
        kind: FfiFlatNodeKind,
        islandId: String,
        isEnglish: Boolean,
    ): FfiFlatNodeKind {
        fun tr(s: String): String = mapText(s, islandId, isEnglish)
        fun trOpt(s: String?): String? = s?.let(::tr)
        fun trEnum(s: String): String {
            val exact = localizedEnumDisplayValue(s, islandId, isEnglish)
            return if (exact != s) exact else tr(s)
        }

        return when (kind) {
            is FfiFlatNodeKind.Page -> kind.copy(title = tr(kind.title), subtitle = trOpt(kind.subtitle))
            is FfiFlatNodeKind.Section -> kind.copy(title = trOpt(kind.title), subtitle = trOpt(kind.subtitle))
            is FfiFlatNodeKind.MetricCard -> kind.copy(
                label = tr(kind.label),
                value = tr(kind.value),
                subtitle = trOpt(kind.subtitle),
            )
            is FfiFlatNodeKind.Chart -> kind.copy(
                title = trOpt(kind.title),
                yLabel = trOpt(kind.yLabel),
                thresholdLine = kind.thresholdLine?.let {
                    FfiThresholdLine(value = it.value, label = trOpt(it.label), tone = it.tone)
                },
            )
            is FfiFlatNodeKind.ProgressBar -> kind.copy(
                label = trOpt(kind.label),
                subtitle = trOpt(kind.subtitle),
            )
            is FfiFlatNodeKind.SegmentedControl -> kind.copy(
                label = trOpt(kind.label),
                options = kind.options.map { opt ->
                    FfiSegmentedOption(
                        value = opt.value,
                        label = trEnum(opt.label),
                        icon = opt.icon,
                    )
                },
            )
            is FfiFlatNodeKind.RecordRow -> kind.copy(
                title = tr(kind.title),
                subtitle = trOpt(kind.subtitle),
                trailing = trOpt(kind.trailing),
                badge = kind.badge?.let(::trEnum),
                onTap = kind.onTap?.let { localizeAction(it, islandId, isEnglish) },
            )
            is FfiFlatNodeKind.EmptyState -> kind.copy(
                title = tr(kind.title),
                subtitle = trOpt(kind.subtitle),
                actionLabel = trOpt(kind.actionLabel),
                action = kind.action?.let { localizeAction(it, islandId, isEnglish) },
                starterPrompts = kind.starterPrompts.map { sp ->
                    sp.copy(
                        badge = trOpt(sp.badge),
                        title = tr(sp.title),
                        hint = trOpt(sp.hint),
                    )
                },
            )
            is FfiFlatNodeKind.Text -> kind.copy(content = tr(kind.content))
            is FfiFlatNodeKind.ActionChips -> kind.copy(
                customLabel = trOpt(kind.customLabel),
            )
            is FfiFlatNodeKind.ChipItem -> kind.copy(
                label = tr(kind.label),
                action = localizeAction(kind.action, islandId, isEnglish),
            )
            is FfiFlatNodeKind.Button -> kind.copy(
                label = tr(kind.label),
                action = localizeAction(kind.action, islandId, isEnglish),
            )
            is FfiFlatNodeKind.IconButton -> kind.copy(
                label = tr(kind.label),
                action = localizeAction(kind.action, islandId, isEnglish),
            )
            is FfiFlatNodeKind.SearchBar -> kind.copy(placeholder = trOpt(kind.placeholder))
            is FfiFlatNodeKind.Form -> kind.copy(
                submitLabel = trOpt(kind.submitLabel),
                triggerLabel = trOpt(kind.triggerLabel),
                aiAssistLabel = trOpt(kind.aiAssistLabel),
                samplePrompts = kind.samplePrompts.map(::tr),
            )
            is FfiFlatNodeKind.FieldInput -> kind.copy(
                label = tr(kind.label),
                placeholder = trOpt(kind.placeholder),
            )
            is FfiFlatNodeKind.Timeline -> kind.copy(
                entries = kind.entries.map { entry ->
                    val localizedBadge = entry.badge?.let { raw ->
                        val exact = trEnum(raw)
                        if (exact == raw) tr(raw) else exact
                    }
                    uniffi.holm_ffi.FfiTimelineEntry(
                        recordId = entry.recordId,
                        dateLabel = tr(entry.dateLabel),
                        title = tr(entry.title),
                        subtitle = trOpt(entry.subtitle),
                        badge = localizedBadge,
                        attachmentId = entry.attachmentId,
                        onTap = entry.onTap?.let { localizeAction(it, islandId, isEnglish) },
                    )
                },
            )
            is FfiFlatNodeKind.CoverShelf -> kind.copy(
                items = kind.items.map { item ->
                    uniffi.holm_ffi.FfiCoverItem(
                        recordId = item.recordId,
                        title = tr(item.title),
                        subtitle = trOpt(item.subtitle),
                        coverAttachmentId = item.coverAttachmentId,
                        coverSeed = item.coverSeed,
                        badge = item.badge?.let(::trEnum),
                        progress = item.progress,
                        onTap = item.onTap?.let { localizeAction(it, islandId, isEnglish) },
                    )
                },
            )
            is FfiFlatNodeKind.KanbanBoard -> kind.copy(
                columns = kind.columns.map { col ->
                    FfiKanbanColumnMeta(key = col.key, label = trEnum(col.label), count = col.count)
                },
                items = kind.items.map { item ->
                    FfiKanbanItem(
                        columnKey = item.columnKey,
                        recordId = item.recordId,
                        title = tr(item.title),
                        subtitle = trOpt(item.subtitle),
                        trailing = item.trailing?.let(::trEnum),
                        onTap = item.onTap?.let { localizeAction(it, islandId, isEnglish) },
                    )
                },
            )
            is FfiFlatNodeKind.QuadrantBoard -> kind.copy(
                label = tr(kind.label),
                quadrantLabels = kind.quadrantLabels.map(::tr),
            )
            is FfiFlatNodeKind.StampGrid -> kind.copy(title = trOpt(kind.title))
            is FfiFlatNodeKind.VisualPlot -> kind.copy(
                title = trOpt(kind.title),
                yLabel = trOpt(kind.yLabel),
                referenceLines = kind.referenceLines.map { ref ->
                    ref.copy(label = trOpt(ref.label))
                },
                annotations = kind.annotations.map { ann ->
                    ann.copy(label = tr(ann.label))
                },
            )
            is FfiFlatNodeKind.CompareSlider -> kind.copy(
                title = trOpt(kind.title),
                beforeLabel = trOpt(kind.beforeLabel),
                afterLabel = trOpt(kind.afterLabel),
            )
            is FfiFlatNodeKind.TactileDial -> kind.copy(
                label = tr(kind.label),
            )
            is FfiFlatNodeKind.LiveTimer -> kind.copy(
                title = trOpt(kind.title),
            )
            is FfiFlatNodeKind.PebbleJar -> kind.copy(title = trOpt(kind.title))
            is FfiFlatNodeKind.LivingScene -> kind.copy(
                title = trOpt(kind.title),
                caption = trOpt(kind.caption),
            )
            is FfiFlatNodeKind.CreativeCanvas -> kind.copy(title = trOpt(kind.title))
            else -> kind
        }
    }
}
