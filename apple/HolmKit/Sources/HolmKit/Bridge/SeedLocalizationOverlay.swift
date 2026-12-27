import Foundation

/// Non-destructive display-layer localization overlay for the built-in seed islands
/// (6 v1.0 flagship islands + 3 classic starter islands).
///
/// Design constraints (Design v3 §2.4):
/// - Built-in `seeds/*.json` and bundled copies stay byte-identical (Seed Parity CI stays green).
/// - Underlying SQLite keys, canonical enum values (`餐饮`, `居住`, `today`, `steady`, ...), `SegmentedOption.value`,
///   action params, form defaults, and `holm-expr` filter formulas are **never** mutated.
/// - Classic 3 seeds translate only when display language is English (`en`), preserving existing behavior.
/// - Flagship 6 seeds support bidirectional non-destructive display overlay (EN ↔ ZH) for whitelisted
///   titles, descriptions, static labels, and canonical enum values.
/// - Any user-created or Shaper-edited text passes through verbatim.
/// - Provides reverse keyword mapping (`mapSearchQueryForSeed`) so localized queries still match
///   canonical values stored in SQLite.
public enum SeedLocalizationOverlay {
    public static let agentStarterIslandIds: Set<String> = [
        "agent_approvals",
        "eval_cockpit",
        "agent_task_inbox",
        "local_knowledge_cards",
    ]

    public static let classicSeedIslandIds: Set<String> = [
        "caffeine_tracker",
        "daily_ledger",
        "habit_pulse",
    ]

    public static let starterV10IslandIds: Set<String> = [
        "life_lab",
        "weekend_handoff",
        "decision_journal",
        "object_afterlife",
        "temp_rule_lab",
        "user_manual",
    ]

    @available(*, deprecated, renamed: "starterV10IslandIds")
    public static let flagshipSeedIslandIds: Set<String> = starterV10IslandIds

    public static let builtInSeedIslandIds: Set<String> = classicSeedIslandIds
        .union(starterV10IslandIds)
        .union(agentStarterIslandIds)

    /// Ordered default list of the 4 coding-agent starter workspaces (v1.1.1).
    public static let starterSeedOrder: [String] = [
        "agent_approvals",
        "eval_cockpit",
        "agent_task_inbox",
        "local_knowledge_cards",
    ]

    @available(*, deprecated, renamed: "starterSeedOrder")
    public static let flagshipSeedOrder: [String] = [
        "life_lab",
        "weekend_handoff",
        "decision_journal",
        "object_afterlife",
        "temp_rule_lab",
        "user_manual",
    ]

    // MARK: - Canonical Enum Display Mappings (storage stays canonical!)

    /// Canonical Chinese category keys in `daily_ledger.json` -> English display labels.
    public static let dailyLedgerCategoryEN: [String: String] = [
        "餐饮": "Dining",
        "交通": "Transport",
        "居住": "Housing",
        "购物": "Shopping",
        "娱乐": "Entertainment",
        "薪资": "Salary",
        "其他": "Other",
    ]

    /// Canonical `kind` enum values in `daily_ledger.json` -> English display labels.
    public static let dailyLedgerKindEN: [String: String] = [
        "expense": "Expense",
        "income": "Income",
    ]

    /// Canonical `kind` enum values in `daily_ledger.json` -> Chinese display labels.
    /// Storage stays canonical (`expense`/`income`); only display is localized.
    public static let dailyLedgerKindZH: [String: String] = [
        "expense": "支出",
        "income": "收入",
    ]

    /// Item 129 / R4-F03: generic English canonical enum tokens -> Chinese display labels used for
    /// non-built-in (AI-created) islands in zh-Hans. Display only; stored values stay canonical.
    public static let genericEnumDisplayZH: [String: String] = [
        "any": "全年",
        "all": "全部",
        "spring": "春",
        "summer": "夏",
        "autumn": "秋",
        "winter": "冬",
        "high": "高",
        "medium": "中",
        "low": "低",
        "expense": "支出",
        "income": "收入",
        "pending": "待处理",
        "reviewed": "已复盘",
        "in_progress": "进行中",
        "done": "已完成",
        "completed": "已完成",
        "cancelled": "已取消",
        "active": "进行中",
        "archived": "已归档",
        "paused": "已暂停",
        "todo": "待办",
        "doing": "进行中",
        "urgent": "紧急",
        "normal": "普通",
        "daily": "每日",
        "weekly": "每周",
        "monthly": "每月",
        "yearly": "每年",
        "yes": "是",
        "no": "否",
    ]

    /// Canonical preset habit values in `habit_pulse.json` -> English display labels.
    public static let habitPulseHabitEN: [String: String] = [
        "力量训练": "Strength Training",
        "晨跑 5km": "Morning Run 5km",
        "拉伸冥想": "Stretch & Meditate",
    ]

    // MARK: - 6 Flagship 1.0 Canonical Enum Display Tables (EN & ZH)

    public static let flagshipEnumLabels: [String: [String: (en: String, zh: String)]] = [
        "agent_approvals": [
            "claude_code": ("Claude Code", "Claude Code"),
            "codex": ("Codex CLI", "Codex CLI"),
            "cursor": ("Cursor", "Cursor"),
            "canary": ("Canary 10%", "灰度 10%"),
            "staged": ("Staged 50%", "分批 50%"),
            "stable": ("Full Release", "全量发版"),
            "approved": ("Approved", "已批准"),
            "adjusted": ("Param Tuned", "调参通过"),
            "deferred": ("Deferred", "暂缓执行"),
        ],
        "eval_cockpit": [
            "pass": ("SLA Green", "SLA 达标"),
            "fast": ("Sub-80ms", "<80ms 极速"),
            "watch": ("Near SLA", "接近阈值"),
        ],
        "agent_task_inbox": [
            "queued": ("Queued", "待处理"),
            "in_progress": ("In Progress", "进行中"),
            "verified": ("Verified", "已验收"),
            "p0": ("P0", "P0"),
            "p1": ("P1", "P1"),
            "p2": ("P2", "P2"),
        ],
        "local_knowledge_cards": [
            "adr": ("ADR", "架构决策"),
            "protocol": ("A2UI / MCP", "A2UI / MCP"),
            "security": ("Guardrail", "安全门禁"),
            "release": ("Runbook", "发版手册"),
        ],
        "life_lab": [
            "steady": ("Steady", "平稳"),
            "energized": ("Energized", "精力充沛"),
            "tired": ("Tired", "疲惫"),
        ],
        "weekend_handoff": [
            "today": ("Do Today", "今日必处理"),
            "tomorrow": ("Can Wait", "可等明天"),
            "done": ("Handed Off", "已交接"),
            "must": ("Must Do", "务必完成"),
            "normal": ("Routine", "常规照护"),
            "preference": ("Preference", "偏好"),
            "taboo": ("Avoid", "禁忌"),
            "emergency": ("Emergency", "紧急联系"),
        ],
        "decision_journal": [
            "pending": ("Pending Review", "待回看"),
            "reviewed": ("Reviewed", "已复盘"),
        ],
        "object_afterlife": [
            "mint": ("Mint", "完好如新"),
            "patina": ("Patina", "岁月痕迹"),
            "mending": ("Needs Care", "待修整"),
            "retired": ("Retired", "已退役"),
            "clean": ("Clean", "清洁"),
            "oil": ("Oil & Condition", "上油养护"),
            "repair": ("Repair", "修补"),
            "tune": ("Tune", "调校"),
        ],
        "temp_rule_lab": [
            "keep": ("Keep", "保留"),
            "tweak": ("Adjust", "调整"),
            "drop": ("Drop", "废止"),
        ],
        "user_manual": [
            "rhythm": ("Daily Rhythm", "日常节奏"),
            "communication": ("Communication", "沟通方式"),
            "focus": ("Deep Focus", "专注习惯"),
            "recharge": ("Recharge", "恢复能量"),
            "both": ("Everyone", "全部可见"),
            "self": ("Only Me", "仅自己"),
            "partner": ("Collaborators", "给协作者"),
            "inbox": ("Pending Review", "待确认"),
            "confirmed": ("Confirmed", "已确认"),
            "dismissed": ("Dismissed", "已忽略"),
        ],
    ]

    /// Bilingual static display copy for the 6 flagship 1.0 seed islands (canonical storage unchanged).
    private static let flagshipStaticPairs: [String: [(zh: String, en: String)]] = [
        "agent_approvals": [
            ("Agent 审批中心", "Agent Approvals"),
            ("面向 Claude Code 与 Codex 的人工审批门禁、灰度参数确认与结构化 MCP 决策台账。", "Human-in-the-loop release gates, rollout parameters, and structured MCP decisions for Claude Code & Codex."),
            ("Agent -> 原生 SwiftUI 面板 -> 人类确认 -> 结构化 JSON 直回终端", "Agent -> Native SwiftUI Panel -> Human -> Structured JSON Return"),
            ("已完成审批", "Resolved Decisions"),
            ("平均确认耗时", "Median Human Turnaround"),
            ("⌘↩ 快捷键秒级回传终端", "⌘↩ instant stdio return"),
            ("防重放与脱敏审计", "Anti-Replay & Redaction"),
            ("本地私有信箱 · 零云端依赖", "Local-only mailbox · 0 cloud"),
            ("全部客户端", "All Agents"),
            ("+ 记录审批", "+ Log Approval"),
            ("保存审批", "Save Approval"),
            ("审批标题", "Decision Title"),
            ("如 批准 v1.1.1 灰度放行", "e.g. Approve v1.1.1 Canary Rollout"),
            ("客户端", "Client"),
            ("通道", "Channel"),
            ("裁决", "Verdict"),
            ("说明", "Summary"),
            ("记录校验结果、灰度保护或调参细节", "Notes on checks, rollout guardrails, or tuned parameters"),
            ("双向 MCP 决策时间轴", "Bidirectional Decision Timeline"),
            ("每次点击确认直接向终端返回强类型 JSON", "Every approval returns typed JSON directly to stdio"),
            ("暂无审批记录", "No decisions yet"),
            ("在 Claude Code 或 Codex 中调用 request_human_decision，或在上方手动记录审批门禁。", "Invoke request_human_decision from Claude Code or Codex, or log a release gate above."),
            ("结构化参数放行台账", "Structured Parameter Audit"),
            ("仅存本地决策台账（不污染同步日志）", "Local-only decision ledger (never synced via oplog)"),
            ("暂无放行记录", "No audit entries"),
            ("已批准或暂缓的 Agent 参数记录将自动汇总在此。", "Approved and deferred agent parameters will appear here automatically."),
            ("请填写审批标题", "Please enter a decision title"),
            ("审批已记录", "Approval logged"),
            ("补丁差异预览", "Patch Diff Preview"),
            ("展示最新审批门禁附带的语法高亮代码差异（支持合并与分栏视图）", "Syntax-highlighted unified or split diff attached to the latest approval gate"),
            ("最新发布补丁差异", "Latest Release Patch Diff"),
            ("在记录审批门禁时附带统一差异补丁，即可在此实时检视代码变更。", "Attach a unified diff when logging an approval gate to inspect changes here."),
            ("结构化决策载荷", "Structured Decision Payload"),
            ("可检索的 JSON 树视图，直连回传给 Claude Code 与 Codex 终端", "Searchable JSON tree returned directly to Claude Code & Codex over stdio"),
            ("决策审计 JSON", "Decision Audit JSON"),
            ("结构化 MCP 决策回传载荷将自动呈现在此。", "Structured MCP JSON return payloads appear here automatically."),
        ],
        "eval_cockpit": [
            ("评测实验舱", "Eval Cockpit"),
            ("实时接收 A2UI 与 MCP 评测数据的原生实验看板：追踪 P95 延迟舒适带、120ms SLA 红线与基线对比。", "Live A2UI & MCP benchmark dashboard tracking P95 latency comfort bands, 120 ms SLA guardrails, and regression diffs."),
            ("已完成评测批次", "Completed Runs"),
            ("平均 P95 延迟", "Mean P95 Latency"),
            ("最佳 P95 记录", "Fastest Run"),
            ("零脚本执行 · 纯原生渲染", "Zero eval() · Pure SwiftUI"),
            ("全部批次", "All Runs"),
            ("SLA 达标", "SLA Green"),
            ("<80ms 极速", "Sub-80ms"),
            ("+ 记录评测批次", "+ Log Eval Run"),
            ("保存批次", "Save Run"),
            ("评测套件名称", "Suite Name"),
            ("如 A2UI v1.0 全链路验证", "e.g. A2UI v1.0 Round-Trip"),
            ("P95 延迟 (ms)", "P95 Latency (ms)"),
            ("通过率 (%)", "Pass Rate (%)"),
            ("评级", "Verdict"),
            ("P95 延迟舒适带与 120ms SLA 红线", "P95 Latency Comfort Band & 120 ms SLA"),
            ("来自 Claude Code 与 Codex 评测任务的本地实时流", "Live stream from Claude Code & Codex benchmark runners"),
            ("P95 校验与原生渲染延迟 (ms)", "P95 Render & Validation Latency (ms)"),
            ("120 ms SLA 红线", "120 ms SLA Ceiling"),
            ("80 ms 理想舒适线", "80 ms Target Band"),
            ("Run #1 基线", "Run #1 Baseline"),
            ("最近评测记录", "Recent Benchmark Ledger"),
            ("Ghost 沙盒改版与时光机回滚全程零丢数", "Preserved 100% across Ghost Preview & Time Machine"),
            ("暂无评测批次", "No benchmark runs yet"),
            ("通过 holm mcp --allow-write 写入评测批次，或在上方手动记一笔。", "Stream benchmark runs via holm mcp --allow-write, or log your first run above."),
            ("请填写评测套件名称", "Please enter a benchmark suite name"),
            ("评测批次已记录", "Eval run logged"),
            ("实时评测运行日志", "Live Benchmark Trace"),
            ("支持按日志级别筛选与分组折叠的最新评测终端输出流", "Collapsible level-filtered runner output from the latest eval run"),
            ("最新评测终端追踪", "Latest Benchmark Trace"),
            ("通过 holm mcp --allow-write 写入评测输出，即可在此查看实时日志流。", "Stream benchmark runner output via holm mcp --allow-write to inspect live logs."),
        ],
        "agent_task_inbox": [
            ("Agent 任务收件箱", "Agent Task Inbox"),
            ("接收编码 Agent 推送的任务收件箱：支持三栏看板、六点拖拽重排优先级与快速本地回写。", "Agent-fed engineering task queue with Kanban lanes, 6-dot drag-to-reorder priority stack, and quick local write-back."),
            ("三栏进度看板 · 六点拖拽调整 Agent 执行优先级 · 快速本地回写", "Kanban lanes · 6-dot drag-to-reorder priority · Quick local write-back"),
            ("写入任务队列", "Queue Task"),
            ("P0 核验 Cask", "P0 Verify Cask"),
            ("P1 MCP 上限", "P1 MCP cap"),
            ("任务描述", "Task Title"),
            ("输入一句话，直接写回本地供 Claude Code 或 Codex 认领…", "Type one line to queue a local task for Claude Code or Codex…"),
            ("状态栏", "Lane"),
            ("优先级", "Priority"),
            ("Agent 协同看板", "Agent Execution Board"),
            ("执行优先级队列（六点手柄拖拽重排）", "Priority Queue (Drag 6-Dot Handle)"),
            ("拖拽即刻更新本地顺序，Agent 下次读取自动按新优先级执行", "Reordering updates local order immediately for your next MCP poll"),
            ("任务队列已清空", "Inbox clear"),
            ("在上方输入一句话新增任务，或由 Claude Code 通过 add_record 推送。", "Queue a task above or let Claude Code push tasks via add_record."),
            ("请填写任务标题", "Please enter a task title"),
            ("任务已加入队列", "Task queued"),
            ("已更新任务状态栏", "Task lane updated"),
        ],
        "local_knowledge_cards": [
            ("本地知识卡片", "Local Knowledge Cards"),
            ("架构决策记录、MCP 运维手册与 ui://holm/islands/local_knowledge_cards 零联网单文件离线 HTML 归档。", "Architecture decisions, MCP runbooks, and zero-network single-file HTML snapshots served over ui://holm/islands/local_knowledge_cards."),
            ("ui://holm/islands/local_knowledge_cards · 零联网单文件离线 HTML 随处可读", "ui://holm/islands/local_knowledge_cards · Zero-Network Single-File Offline HTML"),
            ("本地架构卡片", "Indexed Architecture Cards"),
            ("支持纸墨志浅色与胶片暗房深色", "Editorial Paper & Film Studio themes"),
            ("MCP Apps 资源与离线导出", "MCP Apps URI & Offline Export"),
            ("单文件自包含 HTML · <= 1 MiB 上限", "text/html;profile=mcp-app · <= 1 MiB cap"),
            ("+ 新增知识卡片", "+ Add Knowledge Card"),
            ("保存卡片", "Save Card"),
            ("编号", "Code"),
            ("如 ADR-015", "e.g. ADR-015"),
            ("卡片标题", "Card Title"),
            ("如 确定性 MCP 权限矩阵", "e.g. Deterministic MCP Permission Matrix"),
            ("分类", "Category"),
            ("摘要", "Summary"),
            ("写下简洁的架构不变量或离线运维要点", "Concise architectural invariant or offline runbook summary"),
            ("架构决策与协议演进时间轴", "Architecture & Protocol Timeline"),
            ("100% 本地存储 · 零外部链接与云端字体请求", "100% local storage · zero external URLs or cloud fonts"),
            ("搜索 ADR、协议或 MCP", "Search ADRs, specs, or MCP"),
            ("暂无知识卡片", "No knowledge cards"),
            ("通过 MCP 同步架构决策，或在上方新增卡片。", "Sync ADRs via MCP or add your first card above."),
            ("工程决策摘要", "Engineering Digest"),
            ("供 Claude Code / Codex 通过 query_records 与 ui:// 只读检索", "Readable by Claude Code / Codex via query_records & ui://"),
            ("暂无摘要条目", "No digest notes"),
            ("纯本地离线工程笔记，随时导出为单文件 HTML。", "Local-only engineering notes ready for single-file HTML export."),
            ("请填写卡片标题", "Please enter a card title"),
            ("知识卡片已保存", "Knowledge card saved"),
        ],
        "life_lab": [
            ("生活试验台", "Life Lab · 14-Day Experiment"),
            ("14 天个人生活小试验，记录节奏曲线与到期只读复盘", "A 14-day personal experiment with calm trend bands and a read-only recap"),
            ("23:00 前放下手机 · 14 天", "Screen-Free After 23:00 · 14 Days"),
            ("试验记录", "Experiment Logs"),
            ("打卡印章", "Day Stamps"),
            ("到期只读复盘", "Read-Only Day 14 Recap"),
            ("偏累", "Tired"),
        ],
        "weekend_handoff": [
            ("交接岛", "Weekend Handoff"),
            ("清晰的交接清单、偏好与禁忌卡，可导出离线单页卡片发给照护人", "A clear handoff board with preferences and notes, exportable as an offline card"),
            ("今日必处理", "Do Today"),
            ("可等明天", "Can Wait"),
            ("已交接", "Handed Off"),
            ("偏好与禁忌", "Preferences & Notes"),
            ("离线交接卡", "Offline Handoff Card"),
            ("应急", "Emergency"),
            ("+ 新增交接事项", "+ Add Handoff Item"),
            ("加入看板", "Add to Board"),
            ("事项标题", "Task Title"),
            ("如 晚间换温水与湿粮", "e.g. Evening warm water & wet food"),
            ("照护细节", "Care Details"),
            ("写下剂量、位置或注意事项", "Note amounts, locations, or key reminders"),
            ("分组", "Bucket"),
            ("优先级", "Priority"),
            ("还没有交接事项", "No handoff items yet"),
            ("选一张常见照护场景快速开始，或点击上方新增", "Pick a common handoff card to start quickly, or add one above"),
            ("新增事项", "Add Item"),
            ("早晚换温水与湿粮", "Morning & Evening Water and Wet Food"),
            ("注明食量、水碗位置与储粮罐", "Note portions, bowl spot, and food jar"),
            ("阳台绿植浇水与通风", "Water & Air Out Balcony Plants"),
            ("标明喜阴/喜阳与浇水量", "Note shade/sun preference and watering"),
            ("出门前核对门窗与电源", "Check Windows, Locks & Power"),
            ("交代纱窗锁扣、燃气阀与备用钥匙", "Note window latches, gas valve, and spare key"),
        ],
        "decision_journal": [
            ("选择日志", "Decision Journal"),
            ("记录重要判断与假设，30/90 天到期并排回看结果", "Capture important calls and assumptions, then revisit them 30 or 90 days later"),
            ("整理材料，判断归你", "Context organized; the call is yours"),
            ("当时判断", "Initial Thesis"),
            ("当初怎么想", "Initial Thesis"),
            ("实际结果", "Actual Outcome"),
            ("后来怎么样", "Actual Outcome"),
            ("当时 vs 现在", "Then vs Now"),
            ("当初 vs 现在", "Then vs Now"),
            ("补写结果", "Add Outcome"),
            ("确定性 × 影响度", "Certainty × Impact"),
            ("到期回看", "Due for Review"),
            ("+ 记录新决定", "+ Log Decision"),
            ("存档选择", "Save Decision"),
            ("决定标题", "Decision Title"),
            ("如 拒绝并行接第二个兼职项目", "e.g. Decline a second side project"),
            ("当时判断与理由", "Initial Thesis & Reasoning"),
            ("写下你此刻最真实的预期与前提假设", "Write your candid expectations and assumptions"),
            ("请填写决定标题", "Please enter a decision title"),
            ("选择已安静归档", "Decision archived"),
        ],
        "object_afterlife": [
            ("物品余生", "Object Afterlife"),
            ("记录器物的磨损与保养故事，转赠时可附带离线档案卡", "Track care and wear stories for cherished objects, ready for the next owner"),
            ("器物档案", "Object Archive"),
            ("保养日志", "Care Log"),
            ("离线物品档案卡", "Offline Object Card"),
            ("手动磨豆机", "Hand Coffee Grinder"),
            ("帆布通勤包", "Canvas Commuter Bag"),
            ("胶片相机", "Film Camera"),
            ("铸铁锅", "Cast-Iron Skillet"),
            ("上油", "Oil & Condition"),
            ("修护", "Repair"),
            ("校准", "Tune"),
            ("写入时间轴", "Add to Timeline"),
            ("相机清洁镜头", "Clean camera lens"),
            ("背包涂蜡保养", "Wax backpack care"),
            ("器物名称", "Object Name"),
            ("如 相机 / 帆布包", "e.g. Camera / Canvas Bag"),
            ("保养动作", "Care Action"),
            ("磨损与修护细节", "Wear & Care Details"),
            ("请填写器物名称", "Please enter an object name"),
            ("已写入保养时间轴", "Added to care timeline"),
        ],
        "temp_rule_lab": [
            ("小型规则试行", "Temporary Rule Lab"),
            ("给生活加一条 14 天小规则，用摩擦记录与印章决定保留、调整或废止", "Trial a small 14-day rule with friction notes and stamps before keeping or dropping it"),
            ("午后 3 点后不看工作消息 · 试行 14 天", "No Work Messages After 3 PM · 14-Day Trial"),
            ("试行印章", "Trial Stamps"),
            ("到期复盘结论", "Trial Verdict"),
            ("保留 / 调整 / 废止", "Keep / Adjust / Drop"),
            ("继续", "Keep"),
            ("微调", "Adjust"),
            ("结束", "Drop"),
        ],
        "user_manual": [
            ("个人说明书", "User Manual of Me"),
            ("写给自己与合作者的使用说明，偏好记忆须经你本人确认后才保存", "A calm guide for yourself and collaborators; memories are saved only after your confirmation"),
            ("作息节奏、沟通边界与充电方式 · 默认静音，按需打开", "Energy rhythm, boundaries & recharge · Quiet by default"),
            ("说明书章节", "Manual Chapters"),
            ("导出卡片可发给新合作者或朋友", "Shareable card for collaborators & friends"),
            ("待你确认", "Pending Review"),
            ("未经本人确认不会静默写入记忆", "Nothing saves silently without your confirmation"),
            ("与我协作与相处", "Working With Me"),
            ("慢慢写，随着人生阶段随时更新", "Write gradually and update as life evolves"),
            ("自然偏好记忆收件箱", "Preference Memory Inbox"),
            ("每一条草稿都必须由你点选「确认」或「忽略」，绝不暗自生效", "Every draft awaits your confirmation or dismissal"),
            ("全部", "All"),
            ("给自己", "Just Me"),
            ("给合作者", "Collaborators"),
            ("收件箱很安静", "Inbox is quiet"),
            ("当你发现一条想长期记住的小偏好，随时先暂存在这里", "Capture lasting personal preferences here anytime"),
            ("添一条偏好", "Add Preference"),
            ("日常节奏", "Daily Rhythm"),
            ("作息与精力", "Daily Rhythm"),
            ("沟通方式", "Communication"),
            ("专注习惯", "Deep Focus"),
            ("专注与工作", "Deep Focus"),
            ("恢复能量", "Recharge"),
            ("恢复与充电", "Recharge"),
            ("偏好记忆收件箱", "Memory Inbox"),
            ("确认写入偏好记忆", "Confirm Memory"),
            ("忽略", "Dismiss"),
            ("+ 写新章节", "+ New Chapter"),
            ("帮我起标题与分类", "Suggest Title & Category"),
            ("收入说明书", "Add to Manual"),
            ("章节标题", "Chapter Title"),
            ("如 我在上午最有耐心（留空自动生成）", "e.g. Most patient in the morning (optional)"),
            ("正文", "Body"),
            ("用自然、诚实的几句话介绍你的节奏、边界或沟通方式", "Share your rhythm, boundaries, or communication style in a few honest lines"),
            ("章节主题", "Chapter Topic"),
            ("阅读视角", "Audience"),
            ("说明书还是空白页", "Your manual is still a blank page"),
            ("写下你精力最好的时段、喜欢的沟通方式与真正能充电的事", "Write about your peak hours, preferred communication style, and what truly recharges you"),
            ("写第一章", "Write First Chapter"),
            ("我精力最好的时段", "My Peak Energy Hours"),
            ("上午还是深夜最适合深度工作？", "Morning or late night for deep work?"),
            ("我偏好的沟通与同步方式", "How I Prefer to Communicate"),
            ("先发文字还是直接拉会讨论？", "Async text first or quick call?"),
            ("不被打扰的深度工作习惯", "Uninterrupted Deep Work Habits"),
            ("何时需要静音，如何判断紧急事项？", "When to mute, and what counts as urgent?"),
            ("真正能让我恢复能量的事", "What Truly Recharges Me"),
            ("累了之后最有效的独处或放松方式", "Best solo rest or unwind ritual when drained"),
            ("接收反馈时我希望被怎么说", "How I Like to Receive Feedback"),
            ("先给结论还是先聊背景？", "Lead with the takeaway or start with context?"),
            ("下班与周末的响应边界", "After-Hours & Weekend Boundaries"),
            ("哪些时段默认离线不看消息", "Hours when I stay offline by default"),
        ],
    ]

    // MARK: - Reverse Search Keyword Tables (English -> canonical Chinese enum)

    private struct ReverseSearchEntry: Sendable {
        let english: String
        let minPrefixLength: Int?
        let canonicalValue: String
    }

    private static let dailyLedgerReverseSearch: [ReverseSearchEntry] = [
        // Primary canonical English labels (safe unambiguous prefix matching allowed)
        ReverseSearchEntry(english: "dining", minPrefixLength: 3, canonicalValue: "餐饮"),
        ReverseSearchEntry(english: "transport", minPrefixLength: 3, canonicalValue: "交通"),
        ReverseSearchEntry(english: "housing", minPrefixLength: 3, canonicalValue: "居住"),
        ReverseSearchEntry(english: "shopping", minPrefixLength: 3, canonicalValue: "购物"),
        ReverseSearchEntry(english: "entertainment", minPrefixLength: 3, canonicalValue: "娱乐"),
        ReverseSearchEntry(english: "salary", minPrefixLength: 3, canonicalValue: "薪资"),
        ReverseSearchEntry(english: "other", minPrefixLength: 3, canonicalValue: "其他"),
        // Helpful exact synonyms (no prefix guessing to avoid false positives)
        ReverseSearchEntry(english: "food", minPrefixLength: nil, canonicalValue: "餐饮"),
        ReverseSearchEntry(english: "meal", minPrefixLength: nil, canonicalValue: "餐饮"),
        ReverseSearchEntry(english: "meals", minPrefixLength: nil, canonicalValue: "餐饮"),
        ReverseSearchEntry(english: "restaurant", minPrefixLength: nil, canonicalValue: "餐饮"),
        ReverseSearchEntry(english: "transit", minPrefixLength: nil, canonicalValue: "交通"),
        ReverseSearchEntry(english: "commute", minPrefixLength: nil, canonicalValue: "交通"),
        ReverseSearchEntry(english: "subway", minPrefixLength: nil, canonicalValue: "交通"),
        ReverseSearchEntry(english: "taxi", minPrefixLength: nil, canonicalValue: "交通"),
        ReverseSearchEntry(english: "rent", minPrefixLength: nil, canonicalValue: "居住"),
        ReverseSearchEntry(english: "utilities", minPrefixLength: nil, canonicalValue: "居住"),
        ReverseSearchEntry(english: "shop", minPrefixLength: nil, canonicalValue: "购物"),
        ReverseSearchEntry(english: "retail", minPrefixLength: nil, canonicalValue: "购物"),
        ReverseSearchEntry(english: "fun", minPrefixLength: nil, canonicalValue: "娱乐"),
        ReverseSearchEntry(english: "leisure", minPrefixLength: nil, canonicalValue: "娱乐"),
        ReverseSearchEntry(english: "movie", minPrefixLength: nil, canonicalValue: "娱乐"),
        ReverseSearchEntry(english: "payroll", minPrefixLength: nil, canonicalValue: "薪资"),
        ReverseSearchEntry(english: "wage", minPrefixLength: nil, canonicalValue: "薪资"),
        ReverseSearchEntry(english: "misc", minPrefixLength: nil, canonicalValue: "其他"),
    ]

    private static let habitPulseReverseSearch: [ReverseSearchEntry] = [
        ReverseSearchEntry(english: "strength training", minPrefixLength: 5, canonicalValue: "力量训练"),
        ReverseSearchEntry(english: "strength", minPrefixLength: 4, canonicalValue: "力量训练"),
        ReverseSearchEntry(english: "weights", minPrefixLength: nil, canonicalValue: "力量训练"),
        ReverseSearchEntry(english: "morning run 5km", minPrefixLength: 7, canonicalValue: "晨跑 5km"),
        ReverseSearchEntry(english: "morning run", minPrefixLength: nil, canonicalValue: "晨跑 5km"),
        ReverseSearchEntry(english: "running", minPrefixLength: nil, canonicalValue: "晨跑 5km"),
        ReverseSearchEntry(english: "run", minPrefixLength: nil, canonicalValue: "晨跑 5km"),
        ReverseSearchEntry(english: "stretch & meditate", minPrefixLength: 5, canonicalValue: "拉伸冥想"),
        ReverseSearchEntry(english: "stretch", minPrefixLength: 4, canonicalValue: "拉伸冥想"),
        ReverseSearchEntry(english: "meditate", minPrefixLength: 4, canonicalValue: "拉伸冥想"),
        ReverseSearchEntry(english: "meditation", minPrefixLength: 4, canonicalValue: "拉伸冥想"),
        ReverseSearchEntry(english: "yoga", minPrefixLength: nil, canonicalValue: "拉伸冥想"),
    ]

    // MARK: - Exact Static Copy Whitelists (per seed)

    private static let commonStaticEN: [String: String] = [
        "删除": "Delete",
        "取消": "Cancel",
        "保存": "Save",
        "保存修改": "Save Changes",
        "确认": "Confirm",
        "备注": "Note",
        "搜索...": "Search...",
        "+ 自定义": "+ Custom",
    ]

    private static let caffeineStaticEN: [String: String] = [
        "咖啡因雷达": "Caffeine Radar",
        "实时估算体内咖啡因半衰期残留，追踪每日摄入与近 7 日趋势": "Estimate real-time caffeine half-life level, daily intake, and 7-day trend",
        "咖啡因记录": "Caffeine Entry",
        "5 小时半衰期代谢追踪": "5-hour half-life tracker",
        "记录咖啡因": "Log Caffeine",
        "当前体内残留": "Active in System",
        "按 5h 半衰期实时衰减": "Decays with a 5h half-life",
        "今日累计摄入": "Today's Intake",
        "快捷打卡": "Quick Log",
        "浓缩 +65mg": "Espresso +65mg",
        "冰美式 +120mg": "Iced Americano +120mg",
        "热拿铁 +85mg": "Hot Latte +85mg",
        "浓缩咖啡": "Espresso",
        "冰美式": "Iced Americano",
        "热拿铁": "Hot Latte",
        "快捷记录": "Quick log",
        "近 7 日摄入趋势": "7-Day Intake Trend",
        "每日上限 400mg": "Daily limit 400mg",
        "今日记录": "Today's Entries",
        "今日暂未摄入咖啡因": "No caffeine logged today",
        "点击上方快捷标签或右上角 + 快速记录": "Tap a quick chip above or + to log your first cup",
        "记一杯": "Log a Cup",
        "新增咖啡因记录": "New Caffeine Entry",
        "保存记录": "Save Entry",
        "饮品名称": "Drink",
        "如 冰美式 / 乌龙茶": "e.g. Iced Americano / Oolong Tea",
        "如 冰美式": "e.g. Iced Americano",
        "咖啡因含量 (mg)": "Caffeine (mg)",
        "容量 (ml)": "Volume (ml)",
        "默认 240": "Default 240",
        "饮用时间": "Time",
        "可选：门店或感受": "Optional: shop or notes",
        "编辑咖啡因记录": "Edit Caffeine Entry",
        "删除这条记录": "Delete Entry",
        "已记录咖啡因摄入": "Caffeine logged",
        "请输入饮品名称": "Please enter a drink name",
        "咖啡因含量须在 1 到 1000 mg 之间": "Caffeine must be between 1 and 1000 mg",
        "50mg 安心入睡线": "50mg Sleep Threshold",
        "咖啡因代谢曲线": "Caffeine Decay Curve",
        "今日咖啡因液面": "Today's Caffeine Level",
        "已保存记录": "Entry saved",
        "已更新记录": "Entry updated",
        "确认删除这条咖啡因记录？": "Delete this caffeine entry?",
        "删除后当日摄入统计会同步重新计算。": "Today's intake totals will be recalculated.",
        "已删除记录": "Entry deleted",
        "饮品": "Drink",
        "如 乌龙茶": "e.g. Oolong Tea",
        "如 60": "e.g. 60",
        "自定义饮品": "Custom Drink",
        "请输入大于 0 的咖啡因含量": "Please enter caffeine above 0 mg",
        "已记录自定义饮品": "Custom drink logged",
    ]

    private static let dailyLedgerStaticEN: [String: String] = [
        "极简日常记账": "Daily Ledger",
        "按月翻页收支统计、关键字实时检索与分类占比可视化": "Monthly income & expense tracking, live search, and category breakdown",
        "收支流水": "Transaction",
        "上个月": "Previous Month",
        "下个月": "Next Month",
        "记一笔": "Add Entry",
        "本月支出": "Monthly Expenses",
        "本月收入": "Monthly Income",
        "搜索消费项目、分类或备注": "Search items, categories, or notes",
        "全部": "All",
        "支出": "Expenses",
        "收入": "Income",
        "支出分类占比": "Spending by Category",
        "本月暂无支出分类数据": "No expense categories this month",
        "新增一笔支出后将自动生成分类占比": "Add an expense to see the category breakdown",
        "收支明细": "Transactions",
        "当前筛选下暂无账单": "No matching transactions",
        "尝试切换月份、清空搜索词或记一笔新账单": "Try another month, clear your search, or add a transaction",
        "保存账单": "Save Transaction",
        "项目名称": "Title",
        "如 午餐 / 地铁通勤": "e.g. Lunch / Subway",
        "金额 (元)": "Amount",
        "类型": "Type",
        "分类": "Category",
        "记账时间": "Date",
        "可选备注": "Optional note",
        "编辑账单": "Edit Transaction",
        "删除这笔账单": "Delete Transaction",
        "请输入项目名称": "Please enter a title",
        "金额必须大于 0": "Amount must be greater than 0",
        "本月预算水位": "Monthly Budget Level",
        "本月预算球": "Monthly Budget Orb",
        "已记入账本": "Transaction saved",
        "账单已更新": "Transaction updated",
        "确认删除这笔账单？": "Delete this transaction?",
        "删除后本月汇总与分类占比将重新计算。": "Monthly totals and category shares will be recalculated.",
        "已删除账单": "Transaction deleted",
        "确认记一笔": "Confirm Entry",
        "午饭 38 餐饮": "Lunch 38 Dining",
        "咖啡 28": "Coffee 28",
        "地铁 6 交通": "Subway 6 Transport",
        "如 午饭": "e.g. Lunch",
        "请输入大于 0 的有效金额": "Please enter an amount greater than 0",
    ]

    private static let habitPulseStaticEN: [String: String] = [
        "习惯与健身打卡": "Habit Pulse",
        "支持连续天数 streak 统计、一键打卡/撤销切换与近 7 日打卡趋势": "Track streaks, toggle daily check-ins in one tap, and view 7-day trends",
        "习惯打卡": "Habit Check-in",
        "自定义打卡": "Custom Check-in",
        "连续打卡": "Streak",
        "累计完成": "Total Check-ins",
        "今日打卡 / 撤销切换": "Check In / Undo Today",
        "近 7 日打卡趋势": "7-Day Check-in Trend",
        "次": "times",
        "历史打卡记录": "Check-in History",
        "点击上方按钮立即完成第一次打卡": "Tap the button above to log your first check-in",
        "立即打卡": "Check In Now",
        "补充打卡记录": "Add Check-in",
        "提交打卡": "Save Check-in",
        "习惯项目": "Habit",
        "如 力量训练 / 晨跑 5km": "e.g. Strength Training / Morning Run 5km",
        "打卡时间": "Time",
        "时长 (分钟)": "Duration (min)",
        "默认 30": "Default 30",
        "训练备注": "Notes",
        "记录组数、配速或状态": "Sets, pace, or how you felt",
        "编辑打卡记录": "Edit Check-in",
        "删除这条打卡": "Delete Check-in",
        "今日完成": "Completed today",
        "已撤销今日打卡": "Today's check-in undone",
        "今日打卡成功！": "Checked in for today!",
        "请输入习惯项目名称": "Please enter a habit name",
        "习惯弹珠罐": "Habit Pebble Jar",
        "成长嫩芽": "Growth Sprout",
        "专注计时": "Focus Timer",
        "已记录打卡": "Check-in saved",
        "打卡记录已更新": "Check-in updated",
        "确认删除这条打卡记录？": "Delete this check-in?",
        "删除后连续天数统计会随之更新。": "Your streak stats will be updated.",
        "已删除打卡记录": "Check-in deleted",
        "打卡": "Check In",
        "习惯": "Habit",
        "如 游泳": "e.g. Swimming",
        "已记录自定义打卡": "Custom check-in saved",
    ]

    // MARK: - Public API

    /// Returns `true` when `islandId` is a built-in seed eligible for the overlay.
    public static func isBuiltInSeed(_ islandId: String) -> Bool {
        builtInSeedIslandIds.contains(islandId)
    }

    /// Returns `true` when `islandId` is one of the 4 coding-agent starter workspaces (v1.1.1).
    public static func isAgentStarterSeed(_ islandId: String) -> Bool {
        agentStarterIslandIds.contains(islandId)
    }

    private static func isBidirectionalSeed(_ islandId: String) -> Bool {
        starterV10IslandIds.contains(islandId) || agentStarterIslandIds.contains(islandId)
    }

    /// Returns `true` when `islandId` is one of the 6 v1.0 starter islands with bidirectional EN/ZH overlay.
    public static func isStarterV10Seed(_ islandId: String) -> Bool {
        starterV10IslandIds.contains(islandId)
    }

    @available(*, deprecated, renamed: "isStarterV10Seed(_:)")
    public static func isFlagshipSeed(_ islandId: String) -> Bool {
        isStarterV10Seed(islandId)
    }

    /// Returns the static English translation map for a built-in seed (useful for export overlays).
    public static func staticTranslationsEN(for islandId: String) -> [String: String] {
        switch islandId {
        case "caffeine_tracker":
            return commonStaticEN.merging(caffeineStaticEN) { _, new in new }
        case "daily_ledger":
            return commonStaticEN
                .merging(dailyLedgerCategoryEN) { _, new in new }
                .merging(dailyLedgerStaticEN) { _, new in new }
        case "habit_pulse":
            return commonStaticEN
                .merging(habitPulseHabitEN) { _, new in new }
                .merging(habitPulseStaticEN) { _, new in new }
        default:
            guard isBidirectionalSeed(islandId) else { return [:] }
            var map = commonStaticEN
            if let pairs = flagshipStaticPairs[islandId] {
                for pair in pairs {
                    map[pair.zh] = pair.en
                }
            }
            if let enums = flagshipEnumLabels[islandId] {
                for (canonical, labels) in enums {
                    map[canonical] = labels.en
                    map[labels.zh] = labels.en
                }
            }
            return map
        }
    }

    /// Returns the static Chinese display translation map for a bidirectional built-in seed.
    public static func staticTranslationsZH(for islandId: String) -> [String: String] {
        guard isBidirectionalSeed(islandId) else { return [:] }
        var map: [String: String] = [:]
        if let pairs = flagshipStaticPairs[islandId] {
            for pair in pairs {
                map[pair.en] = pair.zh
            }
        }
        if let enums = flagshipEnumLabels[islandId] {
            for (canonical, labels) in enums {
                map[canonical] = labels.zh
                map[labels.en] = labels.zh
            }
        }
        return map
    }

    /// Maps an `IslandSummary`'s display name and description without altering `islandId` or stored metadata.
    public static func localizedSummary(
        _ summary: IslandSummary,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> IslandSummary {
        guard isBuiltInSeed(summary.islandId) else {
            return summary
        }
        let isEn = HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages)
        if !isEn && !isBidirectionalSeed(summary.islandId) {
            return summary
        }

        // Only replace if the stored name/description still matches the canonical seed text.
        // If the user renamed the island via Shaper, preserve their custom text verbatim.
        let translations = isEn
            ? staticTranslationsEN(for: summary.islandId)
            : staticTranslationsZH(for: summary.islandId)
        let resolvedName = translations[summary.name] ?? summary.name
        let resolvedDescription = summary.description.map { translations[$0] ?? $0 }

        return IslandSummary(
            islandId: summary.islandId,
            name: resolvedName,
            icon: summary.icon,
            accent: summary.accent,
            headRevId: summary.headRevId,
            schemaRev: summary.schemaRev,
            recordCount: summary.recordCount,
            updatedAtMs: summary.updatedAtMs,
            description: resolvedDescription
        )
    }

    /// Maps a canonical enum value to its display label while keeping storage keys untouched.
    public static func localizedEnumDisplayValue(
        _ canonicalValue: String,
        islandId: String,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> String {
        guard isBuiltInSeed(islandId) else {
            // Item 129 / R4-F03: AI-created islands keep canonical values in English, but show a
            // Chinese label for well-known English enum tokens in zh-Hans.
            let isEnglish = HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages)
            guard !isEnglish else { return canonicalValue }
            return genericEnumDisplayZH[canonicalValue]
                ?? genericEnumDisplayZH[canonicalValue.lowercased()]
                ?? canonicalValue
        }
        let isEn = HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages)

        if let enums = flagshipEnumLabels[islandId] {
            if let direct = enums[canonicalValue] {
                return isEn ? direct.en : direct.zh
            }
            let lowered = canonicalValue.lowercased()
            if let matched = enums.first(where: { $0.value.en.lowercased() == lowered || $0.value.zh == canonicalValue })?.value {
                return isEn ? matched.en : matched.zh
            }
            if isEn, let mappedStatic = staticTranslationsEN(for: islandId)[canonicalValue] {
                return mappedStatic
            }
            return canonicalValue
        }

        guard isEn else {
            // Chinese is the canonical language for category keys, but the ledger
            // `kind` values are English canonical tokens (`expense`/`income`) and
            // must still render as 支出/收入 instead of leaking the raw token.
            if islandId == "daily_ledger" {
                if let kind = dailyLedgerKindZH[canonicalValue] { return kind }
            }
            return canonicalValue
        }

        switch islandId {
        case "daily_ledger":
            if let cat = dailyLedgerCategoryEN[canonicalValue] { return cat }
            if let kind = dailyLedgerKindEN[canonicalValue] { return kind }
            return canonicalValue
        case "habit_pulse":
            return habitPulseHabitEN[canonicalValue] ?? canonicalValue
        default:
            return canonicalValue
        }
    }

    /// Maps a display string (static label OR whitelisted runtime interpolated template)
    /// for a built-in seed island. Non-seed islands and non-whitelisted strings pass through unchanged.
    public static func mapText(
        _ text: String,
        islandId: String,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> String {
        guard !text.isEmpty, isBuiltInSeed(islandId) else {
            return text
        }
        let isEn = HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages)

        if isBidirectionalSeed(islandId) {
            let map = isEn ? staticTranslationsEN(for: islandId) : staticTranslationsZH(for: islandId)
            if let mapped = map[text] { return mapped }
            return mapFlagshipTemplate(text, islandId: islandId, isEnglish: isEn) ?? text
        }

        guard isEn else {
            return text
        }

        if let direct = lookupExact(text, islandId: islandId) {
            return direct
        }

        if let templated = mapRuntimeTemplate(text, islandId: islandId) {
            return templated
        }

        return text
    }

    /// Reverse-maps a localized search keyword back to the canonical value stored in SQLite.
    ///
    /// Example: `mapSearchQueryForSeed(islandId: "daily_ledger", rawQuery: "Dining", language: .en)` -> `"餐饮"`.
    /// Example: `mapSearchQueryForSeed(islandId: "weekend_handoff", rawQuery: "Handed Off", language: .en)` -> `"done"`.
    public static func mapSearchQueryForSeed(
        islandId: String,
        rawQuery: String,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> String {
        let trimmed = rawQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, isBuiltInSeed(islandId) else {
            return rawQuery
        }

        if let enums = flagshipEnumLabels[islandId] {
            let lowered = trimmed.lowercased()
            for (canonical, labels) in enums {
                if canonical == lowered || labels.en.lowercased() == lowered || labels.zh == trimmed {
                    return canonical
                }
            }
            if lowered.count >= 3 {
                let matches = enums.compactMap { canonical, labels -> String? in
                    if labels.en.lowercased().hasPrefix(lowered) { return canonical }
                    return nil
                }
                if matches.count == 1 { return matches[0] }
            }
            return rawQuery
        }

        guard HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages) else {
            return rawQuery
        }

        let lowered = trimmed.lowercased()
        let entries: [ReverseSearchEntry]
        switch islandId {
        case "daily_ledger":
            entries = dailyLedgerReverseSearch
        case "habit_pulse":
            entries = habitPulseReverseSearch
        default:
            return rawQuery
        }

        // 1. Exact match first
        if let exact = entries.first(where: { $0.english == lowered }) {
            return exact.canonicalValue
        }

        // 2. Safe unambiguous prefix match (only when a single canonical value matches)
        let prefixMatches = Set(
            entries.compactMap { entry -> String? in
                guard let minLen = entry.minPrefixLength,
                      lowered.count >= minLen,
                      entry.english.hasPrefix(lowered) else {
                    return nil
                }
                return entry.canonicalValue
            }
        )
        if prefixMatches.count == 1, let single = prefixMatches.first {
            return single
        }

        return rawQuery
    }

    /// Returns a display-localized copy of a `MenuBarSnapshot` without touching its `islandId` or underlying arena IDs.
    public static func localizedMenuBarSnapshot(
        _ snapshot: MenuBarSnapshot,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> MenuBarSnapshot {
        guard isBuiltInSeed(snapshot.islandId),
              HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages) else {
            return snapshot
        }

        return MenuBarSnapshot(
            islandId: snapshot.islandId,
            islandName: mapText(snapshot.islandName, islandId: snapshot.islandId, language: .en, defaults: defaults, preferredLanguages: preferredLanguages),
            accent: snapshot.accent,
            sfSymbol: snapshot.sfSymbol,
            pillIcon: snapshot.pillIcon,
            pillText: mapText(snapshot.pillText, islandId: snapshot.islandId, language: .en, defaults: defaults, preferredLanguages: preferredLanguages),
            arena: localizedArena(snapshot.arena, islandId: snapshot.islandId, language: .en, defaults: defaults, preferredLanguages: preferredLanguages)
        )
    }

    /// Produces a display-localized copy of a `ResolvedArena` for a built-in seed.
    ///
    /// Strictly non-destructive: `irNodeId`, `renderId`, `action`, `stateKey`, `SegmentedOption.value`,
    /// `SearchBarProps.currentValue`, `FormProps.initialValues`, `FormProps.fieldDefaults`, and
    /// `RecordRowProps.recordKey` are preserved byte-for-byte.
    public static func localizedArena(
        _ arena: ResolvedArena,
        islandId: String,
        language: AppLanguage? = nil,
        defaults: UserDefaults = .standard,
        preferredLanguages: [String] = Locale.preferredLanguages
    ) -> ResolvedArena {
        let isEn = HolmKitL10n.isEnglish(language: language, defaults: defaults, preferredLanguages: preferredLanguages)
        // Item 129 / R4-F02+F03: in zh-Hans the pass must also run for classic seeds
        // (`daily_ledger`) and AI-created islands so enum badges / Picker labels are localized.
        // `mapText` stays a no-op for those islands in zh-Hans, so only enum display values change
        // (never `EnumOption.value`, `initialValues`, `fieldDefaults` or action args).
        if !isBuiltInSeed(islandId) && isEn {
            return arena
        }
        let resolvedLang: AppLanguage = isEn ? .en : .zhHans

        let localizedNodes = arena.nodes.map { node in
            FlatResolvedNode(
                irNodeId: node.irNodeId,
                renderId: node.renderId,
                kind: localizeNodeKind(node.kind, islandId: islandId, language: resolvedLang),
                childrenIndices: node.childrenIndices,
                diffStatus: node.diffStatus,
                desktopColumn: node.desktopColumn,
                nodeStyle: node.nodeStyle,
                toneExpr: node.toneExpr,
                crossFilter: node.crossFilter
            )
        }

        return ResolvedArena(
            snapshotSeq: arena.snapshotSeq,
            refreshPolicy: arena.refreshPolicy,
            rootIndex: arena.rootIndex,
            nodes: localizedNodes,
            theme: arena.theme
        )
    }

    // MARK: - Private Helpers

    private static func lookupExact(_ text: String, islandId: String) -> String? {
        if let value = commonStaticEN[text] { return value }
        switch islandId {
        case "caffeine_tracker":
            return caffeineStaticEN[text]
        case "daily_ledger":
            if let cat = dailyLedgerCategoryEN[text] { return cat }
            return dailyLedgerStaticEN[text]
        case "habit_pulse":
            if let habit = habitPulseHabitEN[text] { return habit }
            return habitPulseStaticEN[text]
        default:
            return nil
        }
    }

    private static func mapFlagshipTemplate(_ text: String, islandId: String, isEnglish: Bool) -> String? {
        // Localize composite `"<head> · <tail>"` strings supporting suffix (`"第 1 天 · keep"`),
        // prefix (`"pending · 把握 56%"`), and dual (`"today · must"`) enum forms.
        if let enums = flagshipEnumLabels[islandId], text.contains(" · ") {
            let parts = text.components(separatedBy: " · ")
            var changed = false
            let mapped = parts.map { part -> String in
                let lower = part.lowercased()
                if let entry = enums[lower] {
                    changed = true
                    return isEnglish ? entry.en : entry.zh
                }
                if let sub = mapFlagshipSimpleTemplate(part, isEnglish: isEnglish) {
                    changed = true
                    return sub
                }
                return part
            }
            if changed {
                return mapped.joined(separator: " · ")
            }
        }
        return mapFlagshipSimpleTemplate(text, isEnglish: isEnglish)
    }

    private static func mapFlagshipSimpleTemplate(_ text: String, isEnglish: Bool) -> String? {
        if isEnglish {
            if let n = stripAffixes(text, prefix: "第 ", suffix: " 天"), isNumericToken(n) {
                return "Day \(n)"
            }
            if let n = stripAffixes(text, prefix: "每 ", suffix: " 天保养"), isNumericToken(n) {
                return "Care every \(n) days"
            }
            if let n = stripAffixes(text, prefix: "", suffix: " 章"), isNumericToken(n) {
                return "\(n) ch"
            }
            if let n = stripAffixes(text, prefix: "", suffix: " 条"), isNumericToken(n) {
                return "\(n) items"
            }
        } else {
            if text.hasPrefix("Day ") {
                let n = String(text.dropFirst("Day ".count))
                if isNumericToken(n) { return "第 \(n) 天" }
            }
            if let n = stripAffixes(text, prefix: "Care every ", suffix: " days"), isNumericToken(n) {
                return "每 \(n) 天保养"
            }
            if let n = stripAffixes(text, prefix: "", suffix: " shipped via request_human_decision"), isNumericToken(n) {
                return "\(n) 项经原生面板确认放行"
            }
            if let n = stripAffixes(text, prefix: "Pass Rate ", suffix: "%"), isNumericToken(n) {
                return "通过率 \(n)%"
            }
            if let n = stripAffixes(text, prefix: "SLA Budget ", suffix: " ms"), isNumericToken(n) {
                return "SLA 预算红线 \(n) ms"
            }
            if let n = stripAffixes(text, prefix: "A2UI & MCP Live Telemetry · SLA Ceiling ", suffix: " ms · Instant Local Hot-Reload"), isNumericToken(n) {
                return "A2UI 与 MCP 实时评测看板 · SLA 上限 \(n) ms · 本地即时热刷新"
            }
            if let n = stripAffixes(text, prefix: "", suffix: " active items"), isNumericToken(n) {
                return "共 \(n) 项任务"
            }
            if let n = stripAffixes(text, prefix: "", suffix: " verified"), isNumericToken(n) {
                return "已验收 \(n) 项"
            }
            if let n = stripAffixes(text, prefix: "Pass ", suffix: "%"), isNumericToken(n) {
                return "通过率 \(n)%"
            }
        }
        return nil
    }

    private static func mapRuntimeTemplate(_ text: String, islandId: String) -> String? {
        switch islandId {
        case "caffeine_tracker":
            return mapCaffeineTemplate(text)
        case "daily_ledger":
            return mapDailyLedgerTemplate(text)
        case "habit_pulse":
            return mapHabitPulseTemplate(text)
        default:
            return nil
        }
    }

    private static func mapCaffeineTemplate(_ text: String) -> String? {
        // "建议上限 400 mg · 2 杯" -> "Limit 400 mg · 2 cups"
        if let inner = stripAffixes(text, prefix: "建议上限 ", suffix: " 杯") {
            let parts = inner.components(separatedBy: " mg · ")
            if parts.count == 2, isNumericToken(parts[0]), isNumericToken(parts[1]) {
                let countWord = parts[1] == "1" ? "cup" : "cups"
                return "Limit \(parts[0]) mg · \(parts[1]) \(countWord)"
            }
        }
        return nil
    }

    private static func mapDailyLedgerTemplate(_ text: String) -> String? {
        // "共 12 笔支出" -> "12 expenses"
        if let n = stripAffixes(text, prefix: "共 ", suffix: " 笔支出"), isNumericToken(n) {
            let unit = n == "1" ? "expense" : "expenses"
            return "\(n) \(unit)"
        }
        // "3 笔 · 占比 42.5%" -> "3 tx · 42.5%"
        if let inner = stripAffixes(text, prefix: "", suffix: "%") {
            let parts = inner.components(separatedBy: " 笔 · 占比 ")
            if parts.count == 2, isNumericToken(parts[0]), isNumericToken(parts[1]) {
                return "\(parts[0]) tx · \(parts[1])%"
            }
        }
        // "餐饮 · 午饭" or "餐饮 · " -> "Dining · 午饭" / "Dining"
        if let range = text.range(of: " · ") {
            let head = String(text[..<range.lowerBound])
            let tail = String(text[range.upperBound...])
            if let mappedHead = dailyLedgerCategoryEN[head] {
                return tail.isEmpty ? mappedHead : "\(mappedHead) · \(tail)"
            }
        }
        return nil
    }

    private static func mapHabitPulseTemplate(_ text: String) -> String? {
        // "当前目标：力量训练" -> "Current goal: Strength Training"
        if text.hasPrefix("当前目标：") {
            let habit = String(text.dropFirst("当前目标：".count))
            let mapped = habitPulseHabitEN[habit] ?? habit
            return "Current goal: \(mapped)"
        }
        // "还没有「力量训练」打卡记录" -> "No check-ins for “Strength Training” yet"
        if let habit = stripAffixes(text, prefix: "还没有「", suffix: "」打卡记录") {
            let mapped = habitPulseHabitEN[habit] ?? habit
            return "No check-ins for “\(mapped)” yet"
        }
        // "保持节奏，今日已打卡 1 次" -> "Keep it up · 1 check-in today"
        if let n = stripAffixes(text, prefix: "保持节奏，今日已打卡 ", suffix: " 次"), isNumericToken(n) {
            let unit = n == "1" ? "check-in" : "check-ins"
            return "Keep it up · \(n) \(unit) today"
        }
        // "累计投入 90 分钟" -> "90 min logged"
        if let n = stripAffixes(text, prefix: "累计投入 ", suffix: " 分钟"), isNumericToken(n) {
            return "\(n) min logged"
        }
        // "30 分钟" -> "30 min"
        if let n = stripAffixes(text, prefix: "", suffix: " 分钟"), isNumericToken(n) {
            return "\(n) min"
        }
        // "5 天" -> "5 days" / "1 day"
        if let n = stripAffixes(text, prefix: "", suffix: " 天"), isNumericToken(n) {
            let unit = n == "1" ? "day" : "days"
            return "\(n) \(unit)"
        }
        // "5天" -> "5d" (menubar pill)
        if let n = stripAffixes(text, prefix: "", suffix: "天"), isNumericToken(n) {
            return "\(n)d"
        }
        // "12 次" -> "12 check-ins" / "1 check-in"
        if let n = stripAffixes(text, prefix: "", suffix: " 次"), isNumericToken(n) {
            let unit = n == "1" ? "check-in" : "check-ins"
            return "\(n) \(unit)"
        }
        return nil
    }

    private static func stripAffixes(_ text: String, prefix: String, suffix: String) -> String? {
        guard text.hasPrefix(prefix),
              text.hasSuffix(suffix),
              text.count >= prefix.count + suffix.count else {
            return nil
        }
        let start = text.index(text.startIndex, offsetBy: prefix.count)
        let end = text.index(text.endIndex, offsetBy: -suffix.count)
        guard start <= end else { return nil }
        return String(text[start..<end])
    }

    private static func isNumericToken(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespaces)
        guard !trimmed.isEmpty else { return false }
        return trimmed.allSatisfy { ch in
            ch.isASCII && (ch.isNumber || ch == "." || ch == "-" || ch == ",")
        }
    }

    private static func localizeAction(_ action: ActionInvocation, islandId: String, language: AppLanguage) -> ActionInvocation {
        guard let confirm = action.confirm else { return action }
        func tr(_ s: String) -> String { mapText(s, islandId: islandId, language: language) }
        return ActionInvocation(
            actionId: action.actionId,
            args: action.args,
            confirm: ConfirmSpec(
                title: tr(confirm.title),
                message: tr(confirm.message),
                confirmLabel: tr(confirm.confirmLabel),
                cancelLabel: tr(confirm.cancelLabel),
                isDestructive: confirm.isDestructive
            )
        )
    }

    private static func localizeFieldType(
        _ fieldType: FieldInputType,
        enumLabels: [String: String],
        islandId: String,
        language: AppLanguage
    ) -> FieldInputType {
        guard case let .enumOptions(options) = fieldType else { return fieldType }
        let isEn = HolmKitL10n.isEnglish(language: language)
        let localized = options.map { option in
            let displayLabel: String
            if isEn && isBuiltInSeed(islandId) {
                // EN mode on built-in seeds: SeedLocalizationOverlay English takes priority over
                // Chinese JSON `enum_labels`.
                let byValue = localizedEnumDisplayValue(option.value, islandId: islandId, language: language)
                if byValue != option.value {
                    displayLabel = byValue
                } else {
                    let byLabel = localizedEnumDisplayValue(option.label, islandId: islandId, language: language)
                    if byLabel != option.label {
                        displayLabel = byLabel
                    } else {
                        displayLabel = mapText(option.label, islandId: islandId, language: language)
                    }
                }
            } else if !isEn {
                // ZH mode (both built-in seeds and AI-created islands): prefer FFI `enumLabels` first,
                // falling back to `SeedLocalizationOverlay` / generic ZH enum map so zero raw keys leak.
                if let ffiLabel = enumLabels[option.value]?.trimmingCharacters(in: .whitespacesAndNewlines),
                   !ffiLabel.isEmpty {
                    displayLabel = ffiLabel
                } else {
                    displayLabel = localizedEnumDisplayValue(option.label, islandId: islandId, language: language)
                }
            } else {
                // EN mode on non-seed AI islands: honor FFI `enumLabels` verbatim.
                if let ffiLabel = enumLabels[option.value]?.trimmingCharacters(in: .whitespacesAndNewlines),
                   !ffiLabel.isEmpty {
                    displayLabel = ffiLabel
                } else {
                    displayLabel = option.label
                }
            }
            return EnumOption(value: option.value, label: displayLabel)
        }
        return .enumOptions(localized)
    }

    private static func localizeNodeKind(_ kind: FlatNodeKind, islandId: String, language: AppLanguage) -> FlatNodeKind {
        func tr(_ s: String) -> String {
            mapText(s, islandId: islandId, language: language)
        }
        func trOpt(_ s: String?) -> String? {
            s.map(tr)
        }

        switch kind {
        case let .page(p):
            return .page(PageProps(
                title: tr(p.title),
                subtitle: trOpt(p.subtitle),
                desktopLayout: p.desktopLayout,
                toolbarIndices: p.toolbarIndices,
                archetype: p.archetype
            ))
        case let .section(p):
            return .section(SectionProps(
                title: trOpt(p.title),
                subtitle: trOpt(p.subtitle),
                collapsible: p.collapsible,
                aiEditable: p.aiEditable
            ))
        case let .metricCard(p):
            return .metricCard(MetricCardProps(
                label: tr(p.label),
                value: tr(p.value),
                subtitle: trOpt(p.subtitle),
                icon: p.icon,
                tone: p.tone
            ))
        case let .chart(p):
            let threshold = p.thresholdLine.map {
                ChartThreshold(value: $0.value, label: trOpt($0.label), tone: $0.tone)
            }
            return .chart(ChartProps(
                chartType: p.chartType,
                title: trOpt(p.title),
                xLabel: trOpt(p.xLabel),
                yLabel: trOpt(p.yLabel),
                points: p.points,
                thresholdLine: threshold,
                tone: p.tone
            ))
        case let .progressBar(p):
            return .progressBar(ProgressBarProps(
                label: trOpt(p.label),
                current: p.current,
                target: p.target,
                ratio: p.ratio,
                subtitle: trOpt(p.subtitle),
                showPercentage: p.showPercentage,
                tone: p.tone
            ))
        case let .segmentedControl(p):
            // Keep option.value and currentValue untouched (canonical DB keys!).
            let options = p.options.map { option in
                SegmentedOption(
                    value: option.value,
                    label: localizedEnumDisplayValue(option.label, islandId: islandId, language: language),
                    icon: option.icon
                )
            }
            return .segmentedControl(SegmentedControlProps(
                stateKey: p.stateKey,
                label: trOpt(p.label),
                currentValue: p.currentValue,
                options: options
            ))
        case let .recordRow(p):
            let localizedBadge: String?
            if let badge = p.badge {
                localizedBadge = localizedEnumDisplayValue(badge, islandId: islandId, language: language)
            } else {
                localizedBadge = nil
            }
            return .recordRow(RecordRowProps(
                recordKey: p.recordKey,
                title: tr(p.title),
                subtitle: trOpt(p.subtitle),
                trailing: trOpt(p.trailing),
                badge: localizedBadge,
                badgeTone: p.badgeTone,
                progress: p.progress,
                icon: p.icon,
                onTapAction: p.onTapAction.map { localizeAction($0, islandId: islandId, language: language) },
                onDeleteAction: p.onDeleteAction.map { localizeAction($0, islandId: islandId, language: language) }
            ))
        case let .emptyState(p):
            let localizedStarters = p.starterPrompts.map { item in
                PromptStarterItem(
                    id: item.id,
                    badge: trOpt(item.badge),
                    title: tr(item.title),
                    hint: trOpt(item.hint),
                    prefillJson: item.prefillJson,
                    targetFormId: item.targetFormId
                )
            }
            return .emptyState(EmptyStateProps(
                icon: p.icon,
                title: tr(p.title),
                message: tr(p.message),
                actionLabel: trOpt(p.actionLabel),
                action: p.action.map { localizeAction($0, islandId: islandId, language: language) },
                starterPrompts: localizedStarters
            ))
        case let .text(p):
            return .text(TextProps(
                content: tr(p.content),
                style: p.style,
                tone: p.tone
            ))
        case let .actionChips(p):
            return .actionChips(ActionChipsProps(
                scrollable: p.scrollable,
                customLabel: trOpt(p.customLabel),
                customFormNodeIndex: p.customFormNodeIndex
            ))
        case let .chipItem(p):
            return .chipItem(ChipItemProps(
                label: tr(p.label),
                icon: p.icon,
                selected: p.selected,
                tone: p.tone,
                action: localizeAction(p.action, islandId: islandId, language: language)
            ))
        case let .button(p):
            return .button(ButtonProps(
                label: tr(p.label),
                icon: p.icon,
                variant: p.variant,
                shortcut: p.shortcut,
                disabled: p.disabled,
                action: localizeAction(p.action, islandId: islandId, language: language)
            ))
        case let .iconButton(p):
            return .iconButton(IconButtonProps(
                icon: p.icon,
                accessibilityLabel: tr(p.accessibilityLabel),
                shortcut: p.shortcut,
                disabled: p.disabled,
                tone: p.tone,
                action: localizeAction(p.action, islandId: islandId, language: language)
            ))
        case let .searchBar(p):
            // Keep currentValue untouched (canonical query state!).
            return .searchBar(SearchBarProps(
                stateKey: p.stateKey,
                placeholder: tr(p.placeholder),
                currentValue: p.currentValue
            ))
        case let .form(p):
            // Keep entity, recordId, submitActionId, initialValues, fieldDefaults, systemFields untouched.
            return .form(FormProps(
                entity: p.entity,
                mode: p.mode,
                recordId: p.recordId,
                submitActionId: p.submitActionId,
                submitLabel: tr(p.submitLabel),
                initialValues: p.initialValues,
                fieldDefaults: p.fieldDefaults,
                presentation: p.presentation,
                collapsible: p.collapsible,
                triggerLabel: trOpt(p.triggerLabel),
                aiAssistLabel: trOpt(p.aiAssistLabel),
                samplePrompts: p.samplePrompts.map(tr),
                systemFields: p.systemFields
            ))
        case let .fieldInput(p):
            return .fieldInput(FieldInputProps(
                field: p.field,
                label: tr(p.label),
                placeholder: trOpt(p.placeholder),
                fieldType: localizeFieldType(p.fieldType, enumLabels: p.enumLabels, islandId: islandId, language: language),
                required: p.required,
                defaultValue: p.defaultValue,
                min: p.min,
                max: p.max,
                enumLabels: p.enumLabels,
                inputStyle: p.inputStyle,
                role: p.role
            ))
        case let .timeline(p):
            let localizedEntries = p.entries.map { entry in
                let localizedBadge: String? = entry.badge.map { raw in
                    let exact = localizedEnumDisplayValue(raw, islandId: islandId, language: language)
                    return exact == raw ? tr(raw) : exact
                }
                return TimelineEntryModel(
                    recordId: entry.recordId,
                    dateLabel: tr(entry.dateLabel),
                    title: tr(entry.title),
                    subtitle: trOpt(entry.subtitle),
                    badge: localizedBadge,
                    attachmentId: entry.attachmentId
                )
            }
            return .timeline(TimelineProps(
                dateField: p.dateField,
                tone: p.tone,
                entries: localizedEntries,
                emptyTitle: trOpt(p.emptyTitle)
            ))
        case let .coverShelf(p):
            let localizedItems = p.items.map { item in
                CoverItemModel(
                    recordId: item.recordId,
                    title: tr(item.title),
                    subtitle: trOpt(item.subtitle),
                    coverAttachmentId: item.coverAttachmentId,
                    coverSeed: item.coverSeed,
                    badge: item.badge.map { localizedEnumDisplayValue($0, islandId: islandId, language: language) },
                    progress: item.progress,
                    onTap: item.onTap.map { localizeAction($0, islandId: islandId, language: language) }
                )
            }
            return .coverShelf(CoverShelfProps(
                columns: p.columns,
                tone: p.tone,
                isEmpty: p.isEmpty,
                items: localizedItems
            ))
        case let .kanbanBoard(p):
            let localizedColumns = p.columns.map { col in
                KanbanColumnModel(
                    key: col.key,
                    label: localizedEnumDisplayValue(col.label, islandId: islandId, language: language),
                    count: col.count
                )
            }
            let localizedItems = p.items.map { item in
                KanbanItemModel(
                    columnKey: item.columnKey,
                    recordId: item.recordId,
                    title: tr(item.title),
                    subtitle: trOpt(item.subtitle),
                    trailing: item.trailing.map { localizedEnumDisplayValue($0, islandId: islandId, language: language) },
                    onTap: item.onTap.map { localizeAction($0, islandId: islandId, language: language) }
                )
            }
            return .kanbanBoard(KanbanBoardProps(
                groupField: p.groupField,
                tone: p.tone,
                columns: localizedColumns,
                items: localizedItems,
                onMove: localizeAction(p.onMove, islandId: islandId, language: language)
            ))
        case let .visualPlot(p, onSelect):
            let localizedRefs = p.referenceLines.map { ref in
                PlotReferenceLine(value: ref.value, label: trOpt(ref.label), tone: ref.tone, dashed: ref.dashed)
            }
            return .visualPlot(
                VisualPlotProps(
                    mark: p.mark,
                    title: trOpt(p.title),
                    yLabel: trOpt(p.yLabel),
                    tone: p.tone,
                    crossFilterKey: p.crossFilterKey,
                    points: p.points,
                    bandRanges: p.bandRanges,
                    referenceLines: localizedRefs,
                    annotations: p.annotations
                ),
                onSelect: onSelect.map { localizeAction($0, islandId: islandId, language: language) }
            )
        case let .pebbleJar(p, onTap):
            return .pebbleJar(
                PebbleJarProps(
                    title: trOpt(p.title),
                    jarShape: p.jarShape,
                    shakeEnabled: p.shakeEnabled,
                    overflowCount: p.overflowCount,
                    pebbles: p.pebbles.map { pebble in
                        SettledPebbleModel(
                            recordId: pebble.recordId,
                            label: tr(pebble.label),
                            x: pebble.x,
                            y: pebble.y,
                            radius: pebble.radius,
                            rotation: pebble.rotation,
                            tone: pebble.tone
                        )
                    }
                ),
                onPebbleTap: onTap.map { localizeAction($0, islandId: islandId, language: language) }
            )
        case let .livingScene(p):
            return .livingScene(
                LivingSceneProps(
                    sceneKind: p.sceneKind,
                    title: trOpt(p.title),
                    caption: trOpt(p.caption),
                    tone: p.tone,
                    vectorFrame: p.vectorFrame,
                    dioramaState: p.dioramaState
                )
            )
        case let .compareSlider(p):
            return .compareSlider(
                CompareSliderProps(
                    title: trOpt(p.title),
                    beforeLabel: trOpt(p.beforeLabel),
                    afterLabel: trOpt(p.afterLabel),
                    allowExportCard: p.allowExportCard,
                    dualRecordMode: p.dualRecordMode,
                    pairs: p.pairs
                )
            )
        case let .stampGrid(p, onStamp):
            return .stampGrid(
                StampGridProps(
                    title: trOpt(p.title),
                    targetCount: p.targetCount,
                    currentStreak: p.currentStreak,
                    longestStreak: p.longestStreak,
                    stampIcon: p.stampIcon,
                    tone: p.tone,
                    cells: p.cells
                ),
                onStamp: onStamp.map { localizeAction($0, islandId: islandId, language: language) }
            )
        case let .quadrantBoard(p):
            return .quadrantBoard(
                QuadrantBoardProps(
                    label: tr(p.label),
                    quadrantLabels: p.quadrantLabels.map(tr),
                    tone: p.tone,
                    points: p.points
                )
            )
        case let .codeDiff(p):
            return .codeDiff(
                CodeDiffProps(
                    title: trOpt(p.title),
                    filePath: p.filePath,
                    language: p.language,
                    viewMode: p.viewMode,
                    lines: p.lines,
                    additions: p.additions,
                    deletions: p.deletions,
                    totalLines: p.totalLines,
                    truncated: p.truncated,
                    rawDiff: p.rawDiff,
                    emptyMessage: trOpt(p.emptyMessage)
                )
            )
        case let .logStream(p):
            return .logStream(
                LogStreamProps(
                    title: trOpt(p.title),
                    entries: p.entries,
                    defaultCollapsed: p.defaultCollapsed,
                    showLevelFilter: p.showLevelFilter,
                    infoCount: p.infoCount,
                    warnCount: p.warnCount,
                    errorCount: p.errorCount,
                    successCount: p.successCount,
                    truncated: p.truncated,
                    rawLog: p.rawLog,
                    emptyMessage: trOpt(p.emptyMessage)
                )
            )
        case let .jsonTree(p):
            return .jsonTree(
                JsonTreeProps(
                    title: trOpt(p.title),
                    nodes: p.nodes,
                    initialExpandDepth: p.initialExpandDepth,
                    searchable: p.searchable,
                    rootSummary: p.rootSummary,
                    rawJson: p.rawJson,
                    parseError: p.parseError,
                    truncated: p.truncated,
                    emptyMessage: trOpt(p.emptyMessage)
                )
            )
        case let .artifactCanvas(p):
            return .artifactCanvas(
                ArtifactCanvasProps(
                    title: trOpt(p.title),
                    mode: p.mode,
                    items: p.items,
                    checks: p.checks,
                    allowPinAnnotations: p.allowPinAnnotations,
                    emptyMessage: trOpt(p.emptyMessage)
                )
            )
        case let .nodeGraph(p):
            return .nodeGraph(
                NodeGraphProps(
                    title: trOpt(p.title),
                    layout: p.layout,
                    direction: p.direction,
                    nodes: p.nodes,
                    edges: p.edges,
                    layerCount: p.layerCount,
                    selectable: p.selectable,
                    emptyMessage: trOpt(p.emptyMessage)
                )
            )
        case let .intervalTrack(p):
            return .intervalTrack(
                IntervalTrackProps(
                    title: trOpt(p.title),
                    mode: p.mode,
                    totalMs: p.totalMs,
                    unitLabel: p.unitLabel,
                    intervals: p.intervals,
                    emptyMessage: trOpt(p.emptyMessage)
                )
            )
        case .vStack, .hStack, .metricGrid, .list, .errorPlaceholder,
             .heatmapGrid, .liveTimer,
             .randomPicker, .mediaGallery,
             .imagePinboard, .filmstrip, .tactileDial,
             .layoutFrame, .creativeCanvas:
            return kind
        }
    }
}
