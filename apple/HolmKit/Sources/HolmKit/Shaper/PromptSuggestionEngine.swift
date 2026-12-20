import Foundation

/// Display language selector for pure-local Shaper recommendations and status capsules.
public enum SuggestionLanguage: String, Sendable, Equatable {
    case zhHans = "zh-Hans"
    case en
}

/// Coarse record count bucket returned by Rust `get_island_suggestion_context`.
public enum RecordCountBucket: String, Sendable, Equatable {
    case empty
    case low
    case medium
    case high
}

/// Redacted structural + statistical summary of an island (zero real record values).
/// Mirrors `FfiSuggestionContext` (Design v2 §9.2).
public struct IslandSuggestionContext: Sendable, Equatable {
    public let islandId: String
    public let entityCount: Int
    public let recordBucket: RecordCountBucket
    public let hasTimestampField: Bool
    public let hasNumberField: Bool
    public let hasEnumField: Bool
    public let hasChart: Bool
    public let hasSearchBar: Bool
    public let hasSegmentedControl: Bool
    public let hasProgressBar: Bool

    public init(
        islandId: String,
        entityCount: Int,
        recordBucket: RecordCountBucket,
        hasTimestampField: Bool = false,
        hasNumberField: Bool = false,
        hasEnumField: Bool = false,
        hasChart: Bool = false,
        hasSearchBar: Bool = false,
        hasSegmentedControl: Bool = false,
        hasProgressBar: Bool = false
    ) {
        self.islandId = islandId
        self.entityCount = entityCount
        self.recordBucket = recordBucket
        self.hasTimestampField = hasTimestampField
        self.hasNumberField = hasNumberField
        self.hasEnumField = hasEnumField
        self.hasChart = hasChart
        self.hasSearchBar = hasSearchBar
        self.hasSegmentedControl = hasSegmentedControl
        self.hasProgressBar = hasProgressBar
    }
}

/// Dimension categories for L1 additive chips during new-island creation (L3).
public enum PromptDimensionCategory: String, CaseIterable, Sendable, Equatable {
    case timeFrequency
    case metrics
    case visualization
    case inputMode
    case threshold
}

/// One toggleable L1 chip that appends (never overwrites) a requirement fragment to `promptText`.
public struct PromptDimensionChip: Identifiable, Sendable, Equatable {
    public let id: String
    public let category: PromptDimensionCategory
    public let label: String
    public let fragment: String

    public init(
        id: String,
        category: PromptDimensionCategory,
        label: String,
        fragment: String
    ) {
        self.id = id
        self.category = category
        self.label = label
        self.fragment = fragment
    }
}

/// One L2 contextual recommendation derived from redacted island structure and selected node type.
public struct ContextSuggestion: Identifiable, Sendable, Equatable {
    public let id: String
    public let title: String
    public let instruction: String
    public let systemImage: String

    public init(id: String, title: String, instruction: String, systemImage: String) {
        self.id = id
        self.title = title
        self.instruction = instruction
        self.systemImage = systemImage
    }
}

/// One L3 local direction card produced when the user clicks "✨ 帮我细化".
public struct RefineDirectionCard: Identifiable, Sendable, Equatable {
    public let id: String
    public let title: String
    public let subtitle: String
    public let expandedPrompt: String

    public init(id: String, title: String, subtitle: String, expandedPrompt: String) {
        self.id = id
        self.title = title
        self.subtitle = subtitle
        self.expandedPrompt = expandedPrompt
    }
}

/// Lightweight multiple-choice clarification question for L3 local prompt refinement.
public struct RefineQuickQuestion: Identifiable, Sendable, Equatable {
    public let id: String
    public let prompt: String
    public let options: [String]

    public init(id: String, prompt: String, options: [String]) {
        self.id = id
        self.prompt = prompt
        self.options = options
    }
}

/// Pure-local, zero-latency, zero-network three-layer prompt suggestion engine (Design v2 §3.1).
public enum PromptSuggestionEngine: Sendable {
    // MARK: - L1: Additive Dimension Chips (New Island)

    public static func dimensionChips(
        language: SuggestionLanguage = .zhHans
    ) -> [PromptDimensionChip] {
        switch language {
        case .zhHans:
            return [
                PromptDimensionChip(
                    id: "freq_daily",
                    category: .timeFrequency,
                    label: "每日追踪",
                    fragment: "按每日维度汇总追踪"
                ),
                PromptDimensionChip(
                    id: "freq_weekly",
                    category: .timeFrequency,
                    label: "每周回顾",
                    fragment: "包含近 7 天与每周统计"
                ),
                PromptDimensionChip(
                    id: "metric_summary",
                    category: .metrics,
                    label: "顶部汇总卡",
                    fragment: "顶部展示今日合计与次数指标卡"
                ),
                PromptDimensionChip(
                    id: "viz_trend_bar",
                    category: .visualization,
                    label: "趋势柱状图",
                    fragment: "增加近 7 日趋势柱状图"
                ),
                PromptDimensionChip(
                    id: "input_quick_chips",
                    category: .inputMode,
                    label: "快捷录入芯片",
                    fragment: "提供常用项一键快捷录入按钮"
                ),
                PromptDimensionChip(
                    id: "input_category_filter",
                    category: .inputMode,
                    label: "分类筛选",
                    fragment: "支持按分类分段筛选与关键字搜索"
                ),
                PromptDimensionChip(
                    id: "threshold_goal",
                    category: .threshold,
                    label: "目标进度条",
                    fragment: "设置每日目标并显示进度条与警戒线"
                ),
            ]
        case .en:
            return [
                PromptDimensionChip(
                    id: "freq_daily",
                    category: .timeFrequency,
                    label: "Daily",
                    fragment: "summarize by day"
                ),
                PromptDimensionChip(
                    id: "freq_weekly",
                    category: .timeFrequency,
                    label: "Weekly",
                    fragment: "include 7-day rolling summary"
                ),
                PromptDimensionChip(
                    id: "metric_summary",
                    category: .metrics,
                    label: "KPI Cards",
                    fragment: "show top metric cards for total and count"
                ),
                PromptDimensionChip(
                    id: "viz_trend_bar",
                    category: .visualization,
                    label: "Trend Chart",
                    fragment: "add a 7-day trend bar chart"
                ),
                PromptDimensionChip(
                    id: "input_quick_chips",
                    category: .inputMode,
                    label: "Quick Chips",
                    fragment: "add one-tap quick log chips"
                ),
                PromptDimensionChip(
                    id: "input_category_filter",
                    category: .inputMode,
                    label: "Filter & Search",
                    fragment: "add segmented category filter and search bar"
                ),
                PromptDimensionChip(
                    id: "threshold_goal",
                    category: .threshold,
                    label: "Goal & Limit",
                    fragment: "add a daily goal progress bar and threshold line"
                ),
            ]
        }
    }

    public static func isChipSelected(_ chip: PromptDimensionChip, in currentPrompt: String) -> Bool {
        currentPrompt.contains(chip.fragment)
    }

    /// Toggles `chip` inside `currentPrompt` by appending its fragment (never overwriting user text)
    /// or cleanly removing it when already present.
    public static func toggleDimensionChip(
        _ chip: PromptDimensionChip,
        in currentPrompt: String,
        language: SuggestionLanguage = .zhHans
    ) -> String {
        let separator = language == .zhHans ? "、" : ", "
        let trimmed = currentPrompt.trimmingCharacters(in: .whitespacesAndNewlines)

        if trimmed.contains(chip.fragment) {
            let parts = trimmed
                .replacingOccurrences(of: "，", with: separator)
                .components(separatedBy: separator)
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty && $0 != chip.fragment }
            return parts.joined(separator: separator)
        }

        if trimmed.isEmpty {
            return chip.fragment
        }
        let hasTrailingSep = trimmed.hasSuffix("、") || trimmed.hasSuffix(",") || trimmed.hasSuffix("，")
        return hasTrailingSep ? "\(trimmed)\(chip.fragment)" : "\(trimmed)\(separator)\(chip.fragment)"
    }

    // MARK: - L2: Contextual Recommendations (Existing Island / Point-to-Edit)

    /// Generates 3–5 targeted recommendations from redacted island features and optional selected node type.
    public static func contextSuggestions(
        context: IslandSuggestionContext,
        selectedNodeType: String? = nil,
        language: SuggestionLanguage = .zhHans
    ) -> [ContextSuggestion] {
        var result: [ContextSuggestion] = []
        let isEn = language == .en

        func add(_ id: String, _ titleZh: String, _ titleEn: String, _ instZh: String, _ instEn: String, _ icon: String) {
            guard !result.contains(where: { $0.id == id }) else { return }
            result.append(
                ContextSuggestion(
                    id: id,
                    title: isEn ? titleEn : titleZh,
                    instruction: isEn ? instEn : instZh,
                    systemImage: icon
                )
            )
        }

        // Selected node-type recommendations first (Point-to-Edit L1).
        switch selectedNodeType?.lowercased() {
        case "metric_card":
            add(
                "node_metric_progress",
                "改为进度条并设目标",
                "Convert to goal progress bar",
                "将该指标卡改为进度条并设定合理目标值与百分比显示",
                "Convert this metric card into a progress bar with a target value and percentage",
                "chart.bar.fill"
            )
            add(
                "node_metric_subtitle",
                "补充对比副标题",
                "Add comparison subtitle",
                "为该指标卡增加简洁的对比说明副标题并保持数字等宽对齐",
                "Add a concise comparison subtitle to this metric card with tabular digits",
                "text.badge.plus"
            )
        case "chart":
            add(
                "node_chart_threshold",
                "加阈值警示线",
                "Add threshold line",
                "为当前图表增加清晰的阈值警示线并标注参考值",
                "Add a threshold warning line with a clear reference label to this chart",
                "chart.line.uptrend.xyaxis"
            )
            add(
                "node_chart_line",
                "切换折线图样式",
                "Switch to line chart",
                "将当前图表切换为折线图，保持数据源和坐标轴不变",
                "Switch this chart to a line chart while keeping the same data source and axes",
                "waveform.path.ecg"
            )
        case "list":
            add(
                "node_list_search",
                "增加顶部搜索栏",
                "Add search bar",
                "在列表上方增加搜索栏支持按标题关键字实时筛选",
                "Add a search bar above this list to filter rows by keyword",
                "magnifyingglass"
            )
            add(
                "node_list_compact",
                "紧凑单行展示",
                "Compact row layout",
                "精简列表行次要副标题并改为更紧凑的展示样式",
                "Simplify secondary row text for a more compact list layout",
                "list.bullet"
            )
        case "form":
            add(
                "node_form_simplify",
                "精简非必填字段",
                "Simplify optional fields",
                "精简表单中的冗余说明与非必填输入项，保留全部必填校验",
                "Simplify optional inputs and verbose hints while keeping required validations",
                "slider.horizontal.3"
            )
        default:
            break
        }

        // Island-level redacted structural & statistical recommendations.
        if context.recordBucket == .empty {
            add(
                "ctx_empty_quick_chips",
                "添加快捷示例操作",
                "Add quick log chips",
                "在首页增加 3 个常用快捷操作芯片，方便一键录入第一条记录",
                "Add 3 quick action chips on home to make logging the first entry effortless",
                "bolt.fill"
            )
        }
        if context.hasNumberField && context.hasTimestampField && !context.hasChart {
            add(
                "ctx_add_7d_chart",
                "增加近 7 日趋势柱状图",
                "Add 7-day trend chart",
                "基于现有数值与时间字段增加近 7 日趋势柱状图",
                "Add a 7-day trend bar chart using the existing numeric and timestamp fields",
                "chart.bar"
            )
        }
        if context.hasEnumField && !context.hasSegmentedControl {
            add(
                "ctx_add_segmented",
                "增加分类分段筛选",
                "Add category filter",
                "基于现有枚举字段增加分段筛选控件以快速切换分类",
                "Add a segmented control based on the existing enum field for quick filtering",
                "rectangle.split.3x1"
            )
        }
        if context.hasNumberField && !context.hasProgressBar {
            add(
                "ctx_add_progress",
                "增加目标进度条",
                "Add goal progress bar",
                "增加目标进度条直观显示当前累计与目标值的完成比例",
                "Add a progress bar showing completion against a configurable target value",
                "gauge.with.dots.needle.33percent"
            )
        }
        if !context.hasSearchBar {
            add(
                "ctx_add_search",
                "增加关键字搜索栏",
                "Add keyword search",
                "在页面增加轻量搜索栏支持快速查找记录",
                "Add a lightweight search bar to quickly filter entries",
                "magnifyingglass"
            )
        }

        // Fallback polish suggestions to guarantee at least 3 useful recommendations.
        add(
            "ctx_polish_compact",
            "优化为紧凑双列布局",
            "Compact two-column layout",
            "优化首页为更紧凑克制的双列卡片布局并突出关键指标",
            "Refine the home layout into a compact two-column card grid highlighting key metrics",
            "rectangle.grid.2x2"
        )
        add(
            "ctx_polish_summary",
            "增加今日汇总指标卡",
            "Add today summary KPI",
            "在首页顶部补充简洁的今日汇总指标卡与次数统计",
            "Add concise today summary metric cards at the top of the home view",
            "square.grid.2x2"
        )
        add(
            "ctx_polish_labels",
            "精简冗余说明文字",
            "Tighten verbose copy",
            "简化次要提示与说明文案，让界面更清爽易读",
            "Shorten secondary labels and hints for a calmer, more scannable view",
            "textformat"
        )

        return Array(result.prefix(5))
    }

    // MARK: - L3: Local-First "✨ 帮我细化"

    /// Returns `true` when the prompt is short/ambiguous and benefits from guided refinement.
    public static func isPromptVague(_ prompt: String) -> Bool {
        let trimmed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            return true
        }
        if trimmed.count <= 12 {
            return true
        }
        let lower = trimmed.lowercased()
        let concreteHints = [
            "图表", "柱状", "折线", "进度", "汇总", "统计", "搜索", "筛选", "表单", "字段", "按钮", "卡片", "阈值", "目标", "列表", "导出",
            "chart", "bar", "line", "progress", "summary", "metric", "search", "filter", "form", "field", "button", "card", "threshold", "goal", "list",
        ]
        return !concreteHints.contains { lower.contains($0) }
    }

    /// Pure-local direction cards offered before any optional LLM refinement call.
    public static func localRefineDirections(
        for prompt: String,
        language: SuggestionLanguage = .zhHans
    ) -> [RefineDirectionCard] {
        let seed = prompt.trimmingCharacters(in: .whitespacesAndNewlines)
        switch language {
        case .zhHans:
            let subject = seed.isEmpty ? "个人追踪小岛" : seed
            return [
                RefineDirectionCard(
                    id: "dir_minimal_log",
                    title: "极简打卡型",
                    subtitle: "顶部汇总 + 一键快捷按钮 + 今日流水",
                    expandedPrompt: "构建\(subject)：顶部 2 张今日汇总指标卡，提供常用项快捷录入芯片，下方展示今日记录列表与空态引导"
                ),
                RefineDirectionCard(
                    id: "dir_trend_insight",
                    title: "趋势洞察型",
                    subtitle: "7 日柱状图 + 目标进度条 + 阈值警戒",
                    expandedPrompt: "构建\(subject)：包含今日与近 7 天统计、趋势柱状图、可配置每日目标进度条及阈值警示线"
                ),
                RefineDirectionCard(
                    id: "dir_organized_ledger",
                    title: "分类检索型",
                    subtitle: "分段筛选 + 搜索栏 + 完整录入表单",
                    expandedPrompt: "构建\(subject)：支持按分类分段筛选与关键字搜索，提供完整的新增/编辑表单与分组汇总视图"
                ),
            ]
        case .en:
            let subject = seed.isEmpty ? "a personal tracker" : seed
            return [
                RefineDirectionCard(
                    id: "dir_minimal_log",
                    title: "Minimal Logger",
                    subtitle: "Top KPIs + quick chips + today's list",
                    expandedPrompt: "Build \(subject) with 2 top summary metric cards, one-tap quick log chips, and today's record list with a clear empty state"
                ),
                RefineDirectionCard(
                    id: "dir_trend_insight",
                    title: "Trend & Goal",
                    subtitle: "7-day bar chart + progress bar + limit line",
                    expandedPrompt: "Build \(subject) with today and 7-day summaries, a trend bar chart, a configurable daily goal progress bar, and a threshold line"
                ),
                RefineDirectionCard(
                    id: "dir_organized_ledger",
                    title: "Categorized Ledger",
                    subtitle: "Segmented filter + search + full form",
                    expandedPrompt: "Build \(subject) with a segmented category filter, keyword search bar, structured create/edit form, and summary breakdown"
                ),
            ]
        }
    }

    /// Two lightweight quick-select questions for guided refinement.
    public static func localRefineQuestions(
        for prompt: String,
        language: SuggestionLanguage = .zhHans
    ) -> [RefineQuickQuestion] {
        _ = prompt
        switch language {
        case .zhHans:
            return [
                RefineQuickQuestion(
                    id: "q_frequency",
                    prompt: "追踪频率？",
                    options: ["每日多次", "每日一次", "每周回顾"]
                ),
                RefineQuickQuestion(
                    id: "q_goal",
                    prompt: "是否需要目标进度与趋势图？",
                    options: ["需要进度条 + 趋势图", "仅需简洁汇总卡", "需要分类筛选"]
                ),
            ]
        case .en:
            return [
                RefineQuickQuestion(
                    id: "q_frequency",
                    prompt: "Tracking frequency?",
                    options: ["Multiple times daily", "Once a day", "Weekly review"]
                ),
                RefineQuickQuestion(
                    id: "q_goal",
                    prompt: "Need goals or charts?",
                    options: ["Goal bar + trend chart", "Simple KPI cards only", "Category filter"]
                ),
            ]
        }
    }

    /// Composes a structured requirement string from a base prompt plus optional chosen direction/answers.
    public static func composeRefinedPrompt(
        basePrompt: String,
        direction: RefineDirectionCard? = nil,
        answers: [String: String] = [:],
        language: SuggestionLanguage = .zhHans
    ) -> String {
        if let direction {
            if answers.isEmpty {
                return direction.expandedPrompt
            }
            let extra = answers.keys.sorted().compactMap { answers[$0] }.filter { !$0.isEmpty }
            if extra.isEmpty {
                return direction.expandedPrompt
            }
            let sep = language == .zhHans ? "；" : "; "
            let suffix = language == .zhHans ? "附加偏好：" : "Preferences: "
            return "\(direction.expandedPrompt)\(sep)\(suffix)\(extra.joined(separator: language == .zhHans ? "、" : ", "))"
        }

        let trimmed = basePrompt.trimmingCharacters(in: .whitespacesAndNewlines)
        let extra = answers.keys.sorted().compactMap { answers[$0] }.filter { !$0.isEmpty }
        guard !extra.isEmpty else { return trimmed }

        if language == .zhHans {
            let head = trimmed.isEmpty ? "构建本地小岛" : trimmed
            return "\(head)，要求：\(extra.joined(separator: "、"))"
        } else {
            let head = trimmed.isEmpty ? "Build a local island" : trimmed
            return "\(head); include: \(extra.joined(separator: ", "))"
        }
    }
}
