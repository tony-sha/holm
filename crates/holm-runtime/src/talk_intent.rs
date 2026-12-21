//! Sub-millisecond offline three-state intent classifier for Holm's unified Talk entry bar.
//!
//! Classifies user input into `Log` (记), `Ask` (问), or `Shape` (塑) with zero network access
//! and zero LLM tokens. Enforces strict safety guardrails so questions or structural requests
//! are never silently written into the database.

use serde::{Deserialize, Serialize};

/// Confidence threshold below which the classifier reports `IntentConfidence::Ambiguous`.
pub const AMBIGUOUS_CONFIDENCE_THRESHOLD: f64 = 0.62;

/// Maximum Unicode scalar values inspected by [`classify_talk_intent`].
pub const MAX_TALK_INPUT_CHARS: usize = 1024;

/// Unified Talk input intent mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TalkMode {
    Log,
    Ask,
    Shape,
}

impl TalkMode {
    #[must_use]
    pub const fn label_zh(self) -> &'static str {
        match self {
            Self::Log => "记",
            Self::Ask => "问",
            Self::Shape => "塑",
        }
    }

    #[must_use]
    pub const fn label_en(self) -> &'static str {
        match self {
            Self::Log => "Log",
            Self::Ask => "Ask",
            Self::Shape => "Shape",
        }
    }
}

/// Confidence bucket emitted by offline talk intent classification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IntentConfidence {
    High,
    Ambiguous,
}

/// Result returned by [`classify_talk_intent`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TalkIntentResult {
    pub mode: TalkMode,
    pub confidence: IntentConfidence,
    /// Score in `[0.0, 1.0]`. Values below [`AMBIGUOUS_CONFIDENCE_THRESHOLD`] yield `Ambiguous`.
    pub score: f64,
    pub reason_zh: String,
    pub reason_en: String,
    pub locked: bool,
}

/// Classifies a single line of user text into `Log`, `Ask`, or `Shape`.
///
/// Safety guarantees:
/// 1. If `locked_mode` is `Some(mode)`, it is strictly honored and never overridden.
/// 2. Strong question/statistics keywords always route to `Ask` (never direct record creation).
/// 3. Structural/visual edit phrases route to `Shape` (live preview only, never direct record write).
/// 4. Conflicting or low-confidence inputs (`score < 0.62`) return `IntentConfidence::Ambiguous`.
#[must_use]
pub fn classify_talk_intent(raw_input: &str, locked_mode: Option<TalkMode>) -> TalkIntentResult {
    if let Some(mode) = locked_mode {
        let (reason_zh, reason_en) = match mode {
            TalkMode::Log => (
                "已锁定为「记」模式，按记录解析".to_string(),
                "Locked to Log mode".to_string(),
            ),
            TalkMode::Ask => (
                "已锁定为「问」模式，仅做本机查询统计".to_string(),
                "Locked to Ask mode (read-only local query)".to_string(),
            ),
            TalkMode::Shape => (
                "已锁定为「塑」模式，仅打开实时预览".to_string(),
                "Locked to Shape mode (live preview only)".to_string(),
            ),
        };
        return TalkIntentResult {
            mode,
            confidence: IntentConfidence::High,
            score: 1.0,
            reason_zh,
            reason_en,
            locked: true,
        };
    }

    let trimmed = truncate_chars(raw_input.trim(), MAX_TALK_INPUT_CHARS);
    if trimmed.is_empty() {
        return TalkIntentResult {
            mode: TalkMode::Log,
            confidence: IntentConfidence::High,
            score: 1.0,
            reason_zh: "默认记录模式".to_string(),
            reason_en: "Default log mode".to_string(),
            locked: false,
        };
    }

    let lower = trimmed.to_lowercase();
    let has_question_mark = trimmed.contains('?') || trimmed.contains('？');
    let strong_ask = has_strong_ask_signal(trimmed, &lower);
    let shape_signal = has_shape_signal(trimmed, &lower);
    let time_window_cue = has_time_window_cue(trimmed, &lower);
    let log_value_cue = has_log_value_signal(trimmed, &lower);
    let log_keyword_cue = has_log_keyword_signal(trimmed, &lower);
    let strong_log = log_value_cue || log_keyword_cue;

    // 1. Conflicting Shape + Ask signals -> never silently write or auto-shape.
    if shape_signal && strong_ask {
        return make_result(
            TalkMode::Ask,
            0.55,
            "同时包含查询和调整描述，请先确认意图",
            "Contains both question and layout cues — please confirm",
        );
    }

    // 2. Strong question/statistics keywords strictly force Ask (forbid direct record write).
    if strong_ask {
        let score = if has_question_mark || time_window_cue {
            0.96
        } else {
            0.88
        };
        return make_result(
            TalkMode::Ask,
            score,
            "识别为数据提问，仅在本机统计查询",
            "Detected a data question — running local read-only query",
        );
    }

    // 3. Structural / visual modification instructions -> Shape (live preview only).
    if shape_signal {
        if has_question_mark {
            return make_result(
                TalkMode::Shape,
                0.56,
                "包含调整描述与问号，请确认要预览调整还是查询",
                "Looks like a layout question — please confirm before proceeding",
            );
        }
        return make_result(
            TalkMode::Shape,
            0.92,
            "识别为调整小岛结构或外观，将打开实时预览",
            "Detected a layout or theme change — opens live preview",
        );
    }

    // 4. Question mark without strong question/statistics words:
    //    If paired with record-like data (e.g. "咖啡 30?"), surface dual-choice capsule.
    if has_question_mark {
        if strong_log {
            return make_result(
                TalkMode::Ask,
                0.50,
                "既像记录又像提问，请选择保存记录或查询统计",
                "Could be a log entry or a question — please choose",
            );
        }
        let char_count = trimmed.chars().count();
        if char_count <= 8 {
            return make_result(
                TalkMode::Ask,
                0.54,
                "包含问号但意图不够明确，请选择操作",
                "Question mark detected with short input — please confirm",
            );
        }
        return make_result(
            TalkMode::Ask,
            0.74,
            "识别为提问，仅在本机查询",
            "Detected a question — running local query",
        );
    }

    // 5. Clear data-entry signals (value/unit/currency or record keywords).
    if log_value_cue {
        return make_result(
            TalkMode::Log,
            0.90,
            "识别为新增记录",
            "Detected a new entry to log",
        );
    }
    if log_keyword_cue {
        if time_window_cue {
            // e.g. "本月餐饮" or "今天咖啡" without a value or question word.
            return make_result(
                TalkMode::Ask,
                0.48,
                "包含时间范围，可能想查询统计或补记一条",
                "Includes a time range — choose to log or query",
            );
        }
        return make_result(
            TalkMode::Log,
            0.78,
            "识别为快捷记录",
            "Detected a quick log entry",
        );
    }

    // 6. Time window alone (e.g. "本月", "上个月") should never silently save as a record.
    if time_window_cue {
        return make_result(
            TalkMode::Ask,
            0.46,
            "更像是时间范围筛选，请确认要查询还是记录",
            "Looks like a time range — choose to query or log",
        );
    }

    // 7. Ambiguous fallback (< 0.62) -> never silently write.
    make_result(
        TalkMode::Log,
        0.52,
        "语义不够明确，请选择作为记录保存或查询统计",
        "Intent is ambiguous — choose to log or query",
    )
}

/// Returns `true` when the input likely matches a fast deterministic layout/theme command
/// (used by the UI to show the `[ ⚡ 0秒预览 ]` hint).
#[must_use]
pub fn is_deterministic_shape_command(raw_input: &str) -> bool {
    let lower = raw_input.trim().to_lowercase();
    if lower.is_empty() {
        return false;
    }
    const FAST_ZH: &[&str] = &[
        "单列",
        "双列",
        "两列",
        "饼图",
        "折线图",
        "柱状图",
        "条形图",
        "面积图",
        "复古掌机",
        "纸本杂志",
        "瑞士粗野",
        "赛博遥测",
        "墨水屏",
        "和纸手账",
        "胶片暗房",
        "森系茶室",
        "建筑蓝图",
        "暖陶手作",
        "便当玻璃",
        "换成默认",
    ];
    const FAST_EN: &[&str] = &[
        "single column",
        "two column",
        "double column",
        "pie chart",
        "bar chart",
        "line chart",
        "area chart",
        "retro arcade",
        "editorial paper",
        "swiss brutal",
        "cyber telemetry",
        "eink mono",
        "washi journal",
        "film studio",
        "botanical zen",
        "blueprint arch",
        "warm clay",
        "bento glass",
    ];
    FAST_ZH.iter().any(|k| raw_input.contains(k)) || FAST_EN.iter().any(|k| lower.contains(k))
}

fn make_result(mode: TalkMode, score: f64, reason_zh: &str, reason_en: &str) -> TalkIntentResult {
    let clamped = score.clamp(0.0, 1.0);
    let confidence = if clamped < AMBIGUOUS_CONFIDENCE_THRESHOLD {
        IntentConfidence::Ambiguous
    } else {
        IntentConfidence::High
    };
    TalkIntentResult {
        mode,
        confidence,
        score: clamped,
        reason_zh: reason_zh.to_string(),
        reason_en: reason_en.to_string(),
        locked: false,
    }
}

fn truncate_chars(s: &str, max_chars: usize) -> &str {
    match s.char_indices().nth(max_chars) {
        Some((byte_idx, _)) => &s[..byte_idx],
        None => s,
    }
}

fn has_strong_ask_signal(raw: &str, lower: &str) -> bool {
    const ASK_ZH: &[&str] = &[
        "多少",
        "几次",
        "几笔",
        "几条",
        "几个",
        "多久",
        "多长",
        "多高",
        "多低",
        "平均",
        "均值",
        "均价",
        "最高",
        "最低",
        "最大",
        "最小",
        "总计",
        "总共",
        "一共",
        "合计",
        "汇总",
        "统计",
        "排名",
        "排行",
        "最多",
        "最少",
        "最贵",
        "最便宜",
        "占比",
        "比例",
        "趋势",
        "分布",
        "怎么",
        "如何",
        "为什么",
        "为啥",
        "哪个",
        "哪些",
        "哪类",
        "最近一次",
        "上次",
        "有没有",
        "是否",
        "查询",
        "查一下",
        "查下",
        "算一下",
        "算下",
        "帮我算",
        "帮我查",
        "告诉我",
        "花了多少",
        "花了几",
        "消费了多少",
    ];
    if ASK_ZH.iter().any(|k| raw.contains(k)) {
        return true;
    }

    const ASK_EN_PHRASES: &[&str] = &[
        "how many",
        "how much",
        "how long",
        "how often",
        "what is",
        "what's",
        "what was",
        "when did",
        "when was",
        "did i",
        "have i",
        "show me",
        "last time",
        "most common",
        "top category",
        "top categories",
    ];
    if ASK_EN_PHRASES.iter().any(|p| lower.contains(p)) {
        return true;
    }

    const ASK_EN_WORDS: &[&str] = &[
        "total",
        "average",
        "avg",
        "sum",
        "count",
        "max",
        "min",
        "highest",
        "lowest",
        "breakdown",
        "summary",
        "statistics",
        "stats",
        "which",
        "why",
        "report",
        "latest",
    ];
    ASK_EN_WORDS.iter().any(|w| contains_ascii_word(lower, w))
}

fn has_shape_signal(raw: &str, lower: &str) -> bool {
    const SHAPE_ZH: &[&str] = &[
        "加一个",
        "加个",
        "加上",
        "添加一个",
        "添加个",
        "新增一个",
        "增加一个",
        "加一栏",
        "加字段",
        "删掉",
        "删除这个",
        "删除一个",
        "去掉",
        "移除",
        "换成",
        "换个",
        "更换",
        "改成",
        "改为",
        "切换到",
        "切换主题",
        "切换布局",
        "调整布局",
        "改标题",
        "重命名",
        "主题",
        "配色",
        "皮肤",
        "色板",
        "风格",
        "单列",
        "双列",
        "两列",
        "三列",
        "四列",
        "布局",
        "排版",
        "饼图",
        "折线图",
        "柱状图",
        "条形图",
        "面积图",
        "热力图",
        "看板",
        "泳道",
        "书架",
        "封面墙",
        "旋钮",
        "刻度",
        "胶片",
        "对比滑块",
        "打点图",
        "热区",
        "象限图",
        "时间线",
        "日历视图",
        "复古掌机",
        "纸本杂志",
        "瑞士粗野",
        "赛博遥测",
        "墨水屏",
        "和纸手账",
        "胶片暗房",
        "森系茶室",
        "建筑蓝图",
        "暖陶手作",
        "便当玻璃",
        "移到",
        "上移",
        "下移",
        "置顶",
        "新建小岛",
        "建一个小岛",
        "做个小岛",
    ];
    if SHAPE_ZH.iter().any(|k| raw.contains(k)) {
        return true;
    }

    const SHAPE_EN_PHRASES: &[&str] = &[
        "add a ",
        "add an ",
        "add chart",
        "add widget",
        "add section",
        "add field",
        "remove the ",
        "delete the ",
        "switch theme",
        "change theme",
        "switch to ",
        "change to ",
        "turn into ",
        "convert to ",
        "single column",
        "two column",
        "double column",
        "pie chart",
        "bar chart",
        "line chart",
        "area chart",
        "compare slider",
        "retro arcade",
        "editorial paper",
        "swiss brutal",
        "cyber telemetry",
        "eink mono",
        "washi journal",
        "film studio",
        "botanical zen",
        "blueprint arch",
        "warm clay",
        "bento glass",
        "rename section",
        "move section",
    ];
    if SHAPE_EN_PHRASES.iter().any(|p| lower.contains(p)) {
        return true;
    }

    const SHAPE_EN_WORDS: &[&str] = &[
        "theme",
        "palette",
        "layout",
        "heatmap",
        "kanban",
        "filmstrip",
        "pinboard",
        "dial",
    ];
    SHAPE_EN_WORDS.iter().any(|w| contains_ascii_word(lower, w))
}

fn has_time_window_cue(raw: &str, lower: &str) -> bool {
    const TW_ZH: &[&str] = &[
        "今天",
        "今日",
        "昨天",
        "昨日",
        "本周",
        "这周",
        "上周",
        "本月",
        "这个月",
        "这月",
        "上个月",
        "上月",
        "今年",
        "本年",
        "去年",
        "最近",
        "过去",
        "近7天",
        "近30天",
        "近一周",
        "近一个月",
    ];
    if TW_ZH.iter().any(|k| raw.contains(k)) {
        return true;
    }
    const TW_EN: &[&str] = &[
        "today",
        "yesterday",
        "this week",
        "last week",
        "this month",
        "last month",
        "this year",
        "last year",
        "last ",
        "past ",
    ];
    TW_EN.iter().any(|p| {
        if p.ends_with(' ') {
            // Only match "last N days" / "past N days" patterns as time-window cues.
            let mut rest = lower;
            while let Some(idx) = rest.find(p) {
                let after = &rest[idx + p.len()..];
                if after.starts_with(|c: char| c.is_ascii_digit()) {
                    return true;
                }
                rest = after;
            }
            false
        } else {
            lower.contains(p)
        }
    })
}

/// Detects numeric values or currency/unit hints that look like data entries,
/// carefully ignoring numbers attached to time-window phrases (e.g. "近7天", "2026年").
fn has_log_value_signal(raw: &str, lower: &str) -> bool {
    if raw.contains('¥') || raw.contains('$') || raw.contains('€') || raw.contains('£') {
        return true;
    }

    let bytes = lower.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_digit() || bytes[i] == b'.') {
                i += 1;
            }
            let num_str = &lower[start..i];
            let before = &raw[..start];
            let after = &raw[i..];
            let after_lower = &lower[i..];

            let is_time_prefix = before.ends_with('近')
                || before.ends_with("最近")
                || before.ends_with("过去")
                || before.ends_with("last ")
                || before.ends_with("past ");
            let is_time_suffix = after.starts_with('天')
                || after.starts_with('日')
                || after.starts_with('周')
                || after.starts_with('月')
                || after.starts_with('年')
                || after_lower.starts_with(" day")
                || after_lower.starts_with("days")
                || after_lower.starts_with(" week")
                || after_lower.starts_with("weeks")
                || after_lower.starts_with(" month")
                || after_lower.starts_with("months")
                || after_lower.starts_with(" year");
            let is_clock_time = after.starts_with(':')
                || before.ends_with(':')
                || num_str.len() == 4 && num_str.starts_with("20") && after.starts_with('-');

            if !is_time_prefix && !is_time_suffix && !is_clock_time {
                return true;
            }
            continue;
        }
        i += 1;
    }

    const UNIT_ZH: &[&str] = &["元", "块", "分钟", "公里", "毫克", "毫升", "页", "千卡"];
    UNIT_ZH.iter().any(|u| raw.contains(u))
}

fn has_log_keyword_signal(raw: &str, lower: &str) -> bool {
    const LOG_ZH: &[&str] = &[
        "午饭",
        "午餐",
        "晚饭",
        "晚餐",
        "早饭",
        "早餐",
        "夜宵",
        "外卖",
        "牛肉面",
        "咖啡",
        "美式",
        "拿铁",
        "卡布奇诺",
        "奶茶",
        "抹茶",
        "跑步",
        "晨跑",
        "慢跑",
        "游泳",
        "健身",
        "训练",
        "散步",
        "骑行",
        "瑜伽",
        "读书",
        "看书",
        "阅读",
        "打卡",
        "买了",
        "吃了",
        "喝了",
        "睡了",
        "记一笔",
        "记录一下",
    ];
    if LOG_ZH.iter().any(|k| raw.contains(k)) {
        return true;
    }
    const LOG_EN: &[&str] = &[
        "lunch",
        "dinner",
        "breakfast",
        "coffee",
        "latte",
        "espresso",
        "matcha",
        "tea",
        "run",
        "ran",
        "swim",
        "workout",
        "gym",
        "walk",
        "read",
        "bought",
        "spent",
        "paid",
        "ate",
        "drank",
        "slept",
    ];
    LOG_EN.iter().any(|w| contains_ascii_word(lower, w))
}

fn contains_ascii_word(haystack: &str, word: &str) -> bool {
    let h = haystack.as_bytes();
    let w = word.as_bytes();
    if w.is_empty() || w.len() > h.len() {
        return false;
    }
    let mut start = 0;
    while let Some(rel) = haystack[start..].find(word) {
        let pos = start + rel;
        let end = pos + w.len();
        let left_ok = pos == 0 || !h[pos - 1].is_ascii_alphanumeric();
        let right_ok = end == h.len() || !h[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        start = pos + 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn tc_v050_01_03_04_07_08_intent_classification() {
        // TC-V050-01: plain log input
        let r1 = classify_talk_intent("午饭牛肉面 38", None);
        assert_eq!(r1.mode, TalkMode::Log);
        assert_eq!(r1.confidence, IntentConfidence::High);
        assert!(!r1.locked);

        // TC-V050-03: ask with question + stat word
        let r3 = classify_talk_intent("这个月餐饮花了多少？", None);
        assert_eq!(r3.mode, TalkMode::Ask);
        assert_eq!(r3.confidence, IntentConfidence::High);
        assert!(!r3.locked);

        // TC-V050-04: locked Ask must never be overridden by log-like text
        let r4 = classify_talk_intent("咖啡 28", Some(TalkMode::Ask));
        assert_eq!(r4.mode, TalkMode::Ask);
        assert_eq!(r4.confidence, IntentConfidence::High);
        assert!(r4.locked);

        // TC-V050-07: shape instruction
        let r7 = classify_talk_intent("加一个饼图并换成复古掌机主题", None);
        assert_eq!(r7.mode, TalkMode::Shape);
        assert_eq!(r7.confidence, IntentConfidence::High);
        assert!(is_deterministic_shape_command(
            "加一个饼图并换成复古掌机主题"
        ));

        // TC-V050-08: ambiguous "咖啡 30?"
        let r8 = classify_talk_intent("咖啡 30?", None);
        assert_eq!(r8.confidence, IntentConfidence::Ambiguous);
        assert!(r8.score < AMBIGUOUS_CONFIDENCE_THRESHOLD);
    }

    #[test]
    fn strong_question_and_stat_words_forbid_log() {
        let cases = [
            "上个月游泳几次？",
            "近7天平均多少",
            "本周总计",
            "最高记录",
            "最低是多少",
            "汇总一下餐饮",
            "统计这个月",
            "怎么这么贵",
            "为什么",
            "how many coffees this week",
            "how much did i spend",
            "total spending this month",
            "average caffeine",
            "sum of lunch",
        ];
        for text in cases {
            let res = classify_talk_intent(text, None);
            assert_eq!(
                res.mode,
                TalkMode::Ask,
                "expected Ask for '{text}': {res:?}"
            );
        }
    }

    #[test]
    fn locked_modes_are_never_overridden() {
        assert_eq!(
            classify_talk_intent("这个月花了多少？", Some(TalkMode::Log)).mode,
            TalkMode::Log
        );
        assert_eq!(
            classify_talk_intent("午饭牛肉面 38", Some(TalkMode::Shape)).mode,
            TalkMode::Shape
        );
    }

    #[test]
    fn english_and_empty_and_zero_jargon_checks() {
        assert_eq!(classify_talk_intent("", None).mode, TalkMode::Log);
        assert_eq!(
            classify_talk_intent("Iced latte 120mg", None).mode,
            TalkMode::Log
        );
        assert_eq!(
            classify_talk_intent("switch theme to retro arcade", None).mode,
            TalkMode::Shape
        );
        assert_eq!(
            classify_talk_intent("add a pie chart", None).mode,
            TalkMode::Shape
        );

        let forbidden = ["IR", "SQLite", "DB", "Schema", "_id", "AST", "Gate"];
        for sample in ["午饭 38", "本月花了多少？", "咖啡 30?", "加一个饼图"] {
            let res = classify_talk_intent(sample, None);
            for term in forbidden {
                assert!(
                    !res.reason_zh.contains(term),
                    "leaked {term} in {}",
                    res.reason_zh
                );
                assert!(
                    !res.reason_en.contains(term),
                    "leaked {term} in {}",
                    res.reason_en
                );
            }
        }
    }

    #[test]
    fn classification_runs_well_under_half_millisecond() {
        let samples = [
            "午饭牛肉面 38",
            "这个月餐饮花了多少？",
            "加一个饼图并换成复古掌机主题",
            "咖啡 30?",
            "Iced latte 120mg",
        ];
        let start = Instant::now();
        let iters = 1_000;
        for i in 0..iters {
            let _ = classify_talk_intent(samples[i % samples.len()], None);
        }
        let avg_us = start.elapsed().as_micros() as f64 / iters as f64;
        assert!(
            avg_us < 500.0,
            "average classify_talk_intent latency {avg_us:.1}us exceeded 500us budget"
        );
    }
}
