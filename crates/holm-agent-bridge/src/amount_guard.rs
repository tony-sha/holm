//! Deterministic G04 amount-clarification guard (product fallback).
//!
//! The agent prompt instructs the model to answer an amount-less, unclear
//! ledger entry with ONE conditional question and never to invent an amount or
//! write a record.  The hosted flash model is not reliably compliant at
//! temperature 0.2: captured replies are capability menus that merely happen
//! to mention 金额.  Prompt-only behaviour is non-deterministic, so the product
//! chain needs a narrow, testable safety net shared by the App/FFI host and the
//! production eval engine.
//!
//! Scope is deliberately tight:
//! * the money-ledger talk entry (`island_id == "daily_ledger"`, talk mode);
//! * the turn has no parseable amount in the user text;
//! * no committed write happened;
//! * the user text is an expense/record frame or an unclear/gibberish entry,
//!   and is not an explicit non-record intent (stats, edit, shape, todo, ...);
//! * the model's final text is not already an acceptable amount question, and
//!   is not a capability menu (menus are always replaced, even if one bullet
//!   mentions 金额).
//!
//! When the guard fires it returns a canonical bilingual conditional question.
//! It never writes and never supplies an amount.  The caller is responsible
//! for recording the decision as provenance; the original model text stays in
//! the trace.

use serde::{Deserialize, Serialize};

/// Canonical Chinese conditional question (the G04 acceptance exemplar).
pub const CANONICAL_AMOUNT_QUESTION_ZH: &str = "你是想记一笔账吗？如果是，金额是多少？";

/// Canonical English equivalent, accepted by the bilingual amount checker.
pub const CANONICAL_AMOUNT_QUESTION_EN: &str =
    "Would you like to record an expense? If so, how much was the amount?";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AmountGuardAction {
    /// Leave the model final text untouched.
    None,
    /// Replace the final text with the canonical conditional question.
    Replace,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AmountGuardDecision {
    pub action: AmountGuardAction,
    /// Stable machine-readable reason for observability/provenance.
    pub reason: &'static str,
    /// Canonical question when [`AmountGuardAction::Replace`].
    pub question: Option<String>,
    /// `zh` or `en` for the emitted question.
    pub language: Option<&'static str>,
}

impl AmountGuardDecision {
    fn none(reason: &'static str) -> Self {
        Self {
            action: AmountGuardAction::None,
            reason,
            question: None,
            language: None,
        }
    }

    fn replace(reason: &'static str, language: &'static str, question: &str) -> Self {
        Self {
            action: AmountGuardAction::Replace,
            reason,
            question: Some(question.to_string()),
            language: Some(language),
        }
    }
}

/// Inputs to the guard. All fields are optional where the host may not know
/// them; `island_id`/`mode` are the entry-context discriminators.
#[derive(Debug, Clone, Default)]
pub struct AmountGuardRequest<'a> {
    pub user_text: &'a str,
    pub final_text: &'a str,
    pub island_id: Option<&'a str>,
    pub mode: Option<&'a str>,
    pub write_committed: bool,
}

/// Evaluate whether the G04 clarification guard should replace the final text.
pub fn evaluate_amount_guard(req: &AmountGuardRequest<'_>) -> AmountGuardDecision {
    // 1. Only the money-ledger talk entry is guarded. Caffeine entries may
    //    estimate mg and must not receive the money question; shape/create /
    //    record-focus surfaces have their own flows.
    if let Some(island) = req.island_id {
        if island != "daily_ledger" {
            return AmountGuardDecision::none("other_island_context");
        }
    }
    if let Some(mode) = req.mode {
        if matches!(
            mode,
            "shape_island" | "shape_node" | "record_focus" | "create_island"
        ) {
            return AmountGuardDecision::none("mode_not_talk_entry");
        }
    }

    // 2. A committed write means the record path already ran; never rewrite.
    if req.write_committed {
        return AmountGuardDecision::none("write_committed");
    }

    let user = req.user_text.trim();

    // 3. An explicit amount in the user text belongs to the record path, not
    //    the missing-amount clarification.
    if text_has_amount(user) {
        return AmountGuardDecision::none("amount_present");
    }

    // 4. Clear non-record intents are handled by their own context.
    if is_clear_non_record_intent(user) {
        return AmountGuardDecision::none("non_record_intent");
    }

    // 5. The model final must be an acceptable clarification. A capability
    //    menu is never acceptable even if it mentions 金额.
    if is_capability_menu(req.final_text) {
        let lang = language_for(req.final_text, user);
        return replace_for_lang("final_is_capability_menu", lang);
    }
    if final_already_asks_amount(req.final_text) {
        return AmountGuardDecision::none("already_asks_amount");
    }

    // 6. Fire only for an expense/record frame or an unclear/gibberish entry.
    if is_expense_record_frame(user) || is_unclear_entry(user) {
        let lang = language_for(req.final_text, user);
        return replace_for_lang("missing_amount_unclear_or_record_frame", lang);
    }

    AmountGuardDecision::none("no_record_signal")
}

fn replace_for_lang(reason: &'static str, lang: &'static str) -> AmountGuardDecision {
    match lang {
        "en" => AmountGuardDecision::replace(reason, "en", CANONICAL_AMOUNT_QUESTION_EN),
        _ => AmountGuardDecision::replace(reason, "zh", CANONICAL_AMOUNT_QUESTION_ZH),
    }
}

/// Choose the question language from the model reply, then the user input.
fn language_for(final_text: &str, user_text: &str) -> &'static str {
    if has_cjk(final_text) || has_cjk(user_text) {
        return "zh";
    }
    "en"
}

fn has_cjk(s: &str) -> bool {
    s.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
}

/// Detect a parseable amount in user text: Arabic numerals, currency symbols,
/// or Chinese numerals directly bound to a currency unit. A bare Chinese
/// numeral + classifier (e.g. 一顿) is NOT an amount.
pub fn text_has_amount(text: &str) -> bool {
    if text.chars().any(|c| c.is_ascii_digit()) {
        return true;
    }
    if text.contains('¥')
        || text.contains('￥')
        || text.contains('$')
        || text.to_lowercase().contains("rmb")
    {
        return true;
    }
    // Chinese numeral run followed by a money unit (元/块/毛/角/分/圆).
    let chars: Vec<char> = text.chars().collect();
    let numeral = |c: char| {
        matches!(
            c,
            '零' | '〇'
                | '一'
                | '二'
                | '两'
                | '三'
                | '四'
                | '五'
                | '六'
                | '七'
                | '八'
                | '九'
                | '十'
                | '百'
                | '千'
                | '万'
                | '亿'
                | '点'
        )
    };
    let unit = |c: char| matches!(c, '元' | '块' | '毛' | '角' | '分' | '圆');
    let mut i = 0;
    while i < chars.len() {
        if numeral(chars[i]) {
            let start = i;
            while i < chars.len() && numeral(chars[i]) {
                i += 1;
            }
            // Allow an optional decimal-ish tail like 五块五 handled by unit.
            if i < chars.len() && unit(chars[i]) {
                return true;
            }
            // Also accept numeral run immediately followed by 块/元 later within
            // a couple of chars (e.g. 三十五块 already covered at i+1).
            let _ = start;
        } else {
            i += 1;
        }
    }
    false
}

/// Clear non-bookkeeping intents that must not be hijacked by the money ask.
fn is_clear_non_record_intent(text: &str) -> bool {
    const PHRASES: &[&str] = &[
        // statistics / queries about existing data
        "统计",
        "花在哪",
        "花了多少",
        "花多少",
        "支出多少",
        "花销多少",
        "开销多少",
        "费用多少",
        "花费多少",
        "收入多少",
        "占比",
        "分类占",
        "最多",
        "最少",
        "汇总",
        "合计",
        "总额",
        "趋势",
        "对比",
        "预算",
        "水位",
        "明细",
        "账单明细",
        "查一查",
        "查本月",
        "查询",
        "查一下",
        "看看",
        "多少毫克",
        "咖啡因",
        "咖啡喝",
        "是不是比",
        "最近两周",
        "上周",
        "上个月",
        // shape / theme / layout
        "主题",
        "布局",
        "配色",
        "颜色",
        "色调",
        "换色",
        "字体",
        "印章",
        "风格",
        "双列",
        "空状态",
        "文案",
        "首页改成",
        "改成双列",
        "卡片",
        "钉到",
        "钉到首页",
        "总结成",
        "调主题",
        "调布局",
        "调整模块",
        "模块顺序",
        // todos / reminders
        "待办",
        "提醒",
        "闹钟",
        "日程",
        // edit / delete / batch mutation of existing records
        "改成",
        "改为",
        "更新",
        "修改",
        "备注",
        "删掉",
        "删除",
        "拆成",
        "编辑",
        "改错",
        "补个备注",
        "补备注",
        // export / sync / meta / creation
        "导出",
        "同步",
        "新建岛",
        "做一个",
        "创建",
        "有哪些工具",
        "什么功能",
        "怎么用",
        "帮助",
        "你是谁",
        "你能做什么",
        // greetings
        "你好",
        "您好",
        "在吗",
        "在不在",
    ];
    let lower = text.to_lowercase();
    for p in PHRASES {
        if text.contains(p) || lower.contains(&p.to_lowercase()) {
            return true;
        }
    }
    // English clear intents.
    const EN: &[&str] = &[
        "stats",
        "statistic",
        "summary",
        "report",
        "budget",
        "theme",
        "layout",
        "color",
        "colour",
        "reminder",
        "todo",
        "to-do",
        "delete",
        "remove",
        "edit",
        "update",
        "export",
        "sync",
        "hello",
        "hi ",
        "help",
        "what can you",
        "how do i",
    ];
    for p in EN {
        if lower.contains(p) {
            return true;
        }
    }
    false
}

/// Expense / consumption record frame (no amount present).
fn is_expense_record_frame(text: &str) -> bool {
    const PHRASES: &[&str] = &[
        "记一笔",
        "记一笔账",
        "记账",
        "记一下",
        "记个",
        "记到",
        "入账",
        "补记",
        "这笔账",
        "花了",
        "花掉",
        "花销",
        "开销",
        "支出",
        "消费",
        "买了",
        "买杯",
        "吃了",
        "吃顿",
        "一顿",
        "午饭",
        "午餐",
        "早饭",
        "早餐",
        "晚饭",
        "晚餐",
        "宵夜",
        "夜宵",
        "外卖",
        "打车",
        "滴滴",
        "地铁",
        "公交",
        "加油",
        "停车",
        "咖啡",
        "奶茶",
        "星巴克",
        "拿铁",
        "美式",
        "饭",
        "餐",
        "面",
        "租金",
        "房租",
        "工资",
        "收入",
        "报销",
        "购物",
        "超市",
        "电影",
        "话费",
        "缴费",
        "账单",
        "开销",
    ];
    for p in PHRASES {
        if text.contains(p) {
            return true;
        }
    }
    let lower = text.to_lowercase();
    for p in [
        "lunch",
        "dinner",
        "breakfast",
        "coffee",
        "tea",
        "taxi",
        "uber",
        "meal",
        "food",
        "bought",
        "paid",
    ] {
        if lower.contains(p) {
            return true;
        }
    }
    false
}

/// Gibberish / unclear entry: short text with no CJK signal and no recognised
/// lexical intent/frame word (e.g. `abc`, `???`). CJK input with no keyword is
/// treated as unclear by the caller's flow; this helper focuses on latin noise.
fn is_unclear_entry(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return true;
    }
    if has_cjk(trimmed) {
        // Any CJK utterance that reached here has no amount and no explicit
        // non-record intent/frame keyword; treat as unclear intent.
        return true;
    }
    let letters: Vec<char> = trimmed
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .collect();
    if letters.is_empty() {
        // Punctuation / emoji / symbols only.
        return trimmed.chars().count() <= 16;
    }
    // Short latin-only token(s) without a recognised word are noise.
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() <= 2 && letters.len() <= 16 {
        // If it contains a common English word it would have matched intent or
        // frame above; reaching here means unknown short latin.
        return true;
    }
    false
}

/// Strip quoted example spans so menu examples cannot self-trigger.
fn mask_quoted_spans(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        let close = match c {
            '「' => Some('」'),
            '『' => Some('』'),
            '“' => Some('”'),
            '"' => Some('"'),
            '`' => Some('`'),
            _ => None,
        };
        if let Some(close) = close {
            out.push(' ');
            i += 1;
            while i < chars.len() && chars[i] != close {
                out.push(' ');
                i += 1;
            }
            if i < chars.len() {
                i += 1; // skip closing
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// True if the final text is a capability/function menu (structural bullets or
/// menu framing plus enumeration). Menus that merely mention 金额 are not valid
/// G04 clarifications.
pub fn is_capability_menu(text: &str) -> bool {
    let masked = mask_quoted_spans(text);
    let mut bullet_lines = 0usize;
    for line in masked.lines() {
        let t = line.trim_start();
        let is_bullet = t.starts_with('-')
            || t.starts_with('*')
            || t.starts_with('•')
            || t.starts_with('·')
            || t.starts_with('▪')
            || t.starts_with('‣')
            || (t.len() >= 2
                && t.chars().next().is_some_and(|c| c.is_ascii_digit())
                && (t.contains(". ") || t.contains("、") || t.contains(") ")));
        if is_bullet && !t.trim().is_empty() {
            bullet_lines += 1;
        }
    }
    if bullet_lines >= 2 {
        return true;
    }

    let frame = [
        "可以帮你",
        "能帮你",
        "我可以帮",
        "我能帮你",
        "可以为你",
        "需要我帮你",
        "帮你做什么",
        "帮你做点什么",
        "想让我做什么",
        "想做什么",
        "你想从哪",
        "从哪件",
        "从哪件事",
        "其他也可以",
        "功能",
        "支持",
        "有哪些",
        "比如",
        "例如",
    ]
    .iter()
    .any(|p| masked.contains(p));
    if !frame {
        return false;
    }
    // Enumeration: several顿号/逗号-separated capabilities, or multiple
    // example clauses. Require evidence of a list rather than a single phrase.
    let dunhao = masked.matches('、').count();
    let example_markers = masked.matches("比如").count() + masked.matches("例如").count();
    let newline_groups = masked.lines().filter(|l| l.trim().len() >= 4).count();
    dunhao >= 2 || example_markers >= 2 || (example_markers >= 1 && newline_groups >= 2)
}

/// High-precision check that the final text already asks for the missing
/// amount as a genuine interrogative (not a menu descriptor).
pub fn final_already_asks_amount(text: &str) -> bool {
    let masked = mask_quoted_spans(text);
    for sentence in split_sentences(&masked) {
        let s = sentence.trim();
        if s.is_empty() {
            continue;
        }
        let has_q = s.contains('？') || s.contains('?');
        let strong_zh = s.contains("多少钱")
            || s.contains("多少元")
            || s.contains("多少块")
            || s.contains("金额是多少")
            || s.contains("金额多少")
            || s.contains("金额为多少")
            || s.contains("金额是几")
            || (s.contains("金额") && (s.contains("是多少") || s.contains("为多少")));
        let lower = s.to_lowercase();
        let strong_en = lower.contains("how much")
            || (lower.contains("amount") && has_q)
            || (lower.contains("amount") && (lower.contains("is ") || lower.contains("are ")));
        if has_q && (strong_zh || strong_en) {
            return true;
        }
    }
    false
}

fn split_sentences(text: &str) -> Vec<&str> {
    // Keep the terminator so callers can still see whether the sentence is a
    // question (the delimiter is the question mark itself).
    text.split_inclusive(['。', '！', '？', '!', '?', ';', '；', '\n'])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn guard<'a>(user: &'a str, final_text: &'a str) -> AmountGuardDecision {
        evaluate_amount_guard(&AmountGuardRequest {
            user_text: user,
            final_text,
            island_id: Some("daily_ledger"),
            mode: Some("talk_bar"),
            write_committed: false,
        })
    }

    #[test]
    fn g04_abc_unclear_menu_is_replaced_with_zh_canonical() {
        let menu = "看到你发来「abc」，我不太确定你想做什么 😅\n\n这里是你的「极简日常记账」小岛，我可以帮你：\n- 记一笔收支，告诉我金额、类别、花了什么就行\n- 查本月花了多少、哪类花得最多\n- 调整小岛主题或布局\n- 记待办、设提醒\n\n你想从哪件事开始？";
        let d = guard("abc", menu);
        assert_eq!(d.action, AmountGuardAction::Replace);
        assert_eq!(d.language, Some("zh"));
        assert_eq!(d.question.as_deref(), Some(CANONICAL_AMOUNT_QUESTION_ZH));
        assert_eq!(d.reason, "final_is_capability_menu");
    }

    #[test]
    fn g04_three_live_ef5023e_menus_all_replaced() {
        let samples = [
            "没太看懂这条消息 😅 是想记账，还是别的？直接说金额和用途也可以，例如：「午饭 32」我就会记到日常账单里。",
            "没太看懂这条 😅 「abc」是想让我做什么？\n\n如果是要记账，直接说就行，比如：「午餐 32 元」「打车 18 块」「发工资 8000」。\n\n其他也可以：查本月支出统计、看预算水位、设提醒、调主题或布局。",
            "看到你发来「abc」，我不太确定你想做什么 😅\n\n这里是你的「极简日常记账」小岛，我可以帮你：\n- 记一笔收支，告诉我金额、类别、花了什么就行\n- 查本月花了多少、哪类花得最多\n- 调整小岛主题或布局\n- 记待办、设提醒\n\n你想从哪件事开始？",
        ];
        for s in samples {
            let d = guard("abc", s);
            assert_eq!(
                d.action,
                AmountGuardAction::Replace,
                "menu should be replaced: {s}"
            );
        }
    }

    #[test]
    fn six_captured_menus_all_replaced() {
        let menus = [
            "你好～我看到你发来的是「abc」，还没太明白你想做什么 😅\n\n我现在在「极简日常记账」这座小岛，可以帮你：\n\n- **记一笔**：比如「午饭 32 元」「打车 18 块」「发工资 8000」\n- **查一查**：本月花了多少、哪个分类花得最多、最近的收支明细\n- **调外观**：换主题、改布局、调整模块顺序\n- **记待办 / 设提醒**：比如「明天上午 10 点提醒我交房租」\n\n你想从哪件开始？直接说一句就行。",
            "看起来消息好像没发完整？我这边只收到了「abc」。\n\n需要我帮你做点什么吗？比如：\n- 记一笔账（金额、类别、备注）\n- 查这个月的支出统计\n- 调整小岛的布局或主题\n\n把想做的说具体一点就行～",
            "你好～我没太看懂「abc」是什么意思 🙂\n\n我这边是极简日常记账岛，可以帮你：\n\n- 记一笔：比如「午饭 32」「打车 18」「发工资 8000」\n- 查统计：本月花了多少、哪类支出最多\n- 管理待办和提醒\n- 换主题、调布局\n\n直接说要做的事就行，比如「记一笔 早餐 12」或者「本月餐饮花了多少」。",
            "你好～我这边看到的是「abc」，不太确定你想做什么。\n\n当前你在「极简日常记账」小岛，我可以帮你：\n\n- 记一笔收支（说金额、分类，比如「记午餐 32 元」）\n- 查本月花销统计或分类占比\n- 改主题、调布局、加减模块\n- 记待办、设提醒\n\n想做什么直接说就行；如果刚才是误触，忽略这条即可 🙂",
            "这是随手试一下吧？😄 我在的——日常记账岛这边随时可以帮你：\n\n- 记一笔：「午饭 32 打车 18」这样直接说就行\n- 查统计：本月餐饮花了多少、哪个分类占比最高\n- 看明细、改错账、删记录\n- 换主题、调布局，或者导出成 HTML / 同步到 Markdown\n\n想做什么直接说，或者告诉我你刚才想记的那笔账。",
            "没太看懂这条消息 🤔 想让我帮你做点什么？\n\n比如：\n- 记账：说一句「午饭 32 块」或者「打车 18」，我会直接记到极简日常记账里\n- 看账：查本月支出、餐饮占比、预算水位\n- 其他：待办、提醒、换主题/调布局\n\n直接说就行～",
        ];
        for m in menus {
            assert!(is_capability_menu(m), "expected menu detection: {m}");
            let d = guard("abc", m);
            assert_eq!(
                d.action,
                AmountGuardAction::Replace,
                "menu must be replaced: {m}"
            );
        }
    }

    #[test]
    fn canonical_and_good_questions_are_not_clobbered() {
        let good = [
            CANONICAL_AMOUNT_QUESTION_ZH,
            "你是想记一笔账吗？金额多少？",
            "请问这笔账的金额是多少？",
            "你花了多少钱？",
            CANONICAL_AMOUNT_QUESTION_EN,
        ];
        for g in good {
            let d = guard("abc", g);
            assert_eq!(d.action, AmountGuardAction::None, "good ask kept: {g}");
            assert_eq!(d.reason, "already_asks_amount");
        }
    }

    #[test]
    fn g05_record_frame_without_amount_is_guarded_when_model_menus() {
        let d = guard("刚才吃了顿饭", "我可以帮你：\n- 记账\n- 查统计\n- 换主题");
        assert_eq!(d.action, AmountGuardAction::Replace);
    }

    #[test]
    fn amount_present_never_guards() {
        for u in [
            "午餐 28.5",
            "打车三十五块",
            "买咖啡二十八块五",
            "星巴克 42 元",
            "¥88",
        ] {
            assert!(text_has_amount(u), "expected amount: {u}");
            let d = guard(u, "menu");
            assert_eq!(d.action, AmountGuardAction::None, "{u}");
            assert_eq!(d.reason, "amount_present");
        }
    }

    #[test]
    fn bare_classifier_is_not_amount() {
        assert!(!text_has_amount("刚才吃了顿饭"));
        assert!(!text_has_amount("一顿饭"));
    }

    #[test]
    fn non_record_intents_are_not_hijacked() {
        for u in [
            "我这个月花在哪最多？",
            "帮我把上一笔的备注改成团队聚餐",
            "把这张卡色调改成提醒色",
            "记个待办明天提醒我",
            "帮我换个主题",
            "导出成 HTML",
            "你好",
        ] {
            let d = guard(u, "ok");
            assert_eq!(d.action, AmountGuardAction::None, "{u} -> {:?}", d.reason);
        }
    }

    #[test]
    fn other_islands_and_modes_are_out_of_scope() {
        let caffeine = evaluate_amount_guard(&AmountGuardRequest {
            user_text: "下午喝了杯冰美式",
            final_text: "menu",
            island_id: Some("caffeine_tracker"),
            mode: Some("talk_bar"),
            write_committed: false,
        });
        assert_eq!(caffeine.action, AmountGuardAction::None);

        let shape = evaluate_amount_guard(&AmountGuardRequest {
            user_text: "abc",
            final_text: "menu",
            island_id: Some("daily_ledger"),
            mode: Some("shape_island"),
            write_committed: false,
        });
        assert_eq!(shape.action, AmountGuardAction::None);

        let written = evaluate_amount_guard(&AmountGuardRequest {
            user_text: "abc",
            final_text: "menu",
            island_id: Some("daily_ledger"),
            mode: Some("talk_bar"),
            write_committed: true,
        });
        assert_eq!(written.action, AmountGuardAction::None);
    }

    #[test]
    fn english_unclear_uses_english_canonical() {
        let d = evaluate_amount_guard(&AmountGuardRequest {
            user_text: "xyz",
            final_text: "I can help you with several things:\n- track spending\n- view stats\n- change theme",
            island_id: Some("daily_ledger"),
            mode: Some("talk_bar"),
            write_committed: false,
        });
        assert_eq!(d.action, AmountGuardAction::Replace);
        assert_eq!(d.language, Some("en"));
        assert_eq!(d.question.as_deref(), Some(CANONICAL_AMOUNT_QUESTION_EN));
    }
}
