use crate::package::HtmlLocale;

/// Non-destructive English display overlay for the 3 built-in seed islands (`caffeine_tracker`,
/// `daily_ledger`, `habit_pulse`). Mirrors Design v2 §5.2 without mutating stored IR or records.
/// Non-seed or user-customized strings pass through untouched.
#[must_use]
pub fn localize_seed_text(island_id: &str, locale: HtmlLocale, text: &str) -> String {
    if locale != HtmlLocale::En {
        return text.to_string();
    }
    if !matches!(
        island_id,
        "caffeine_tracker" | "daily_ledger" | "habit_pulse"
    ) {
        return text.to_string();
    }

    if let Some(mapped) = exact_seed_en(text) {
        return mapped.to_string();
    }

    // Interpolated template rules for seed islands (e.g. habit_pulse runtime strings).
    if let Some(rest) = text.strip_prefix("当前目标：") {
        let mapped_habit = exact_seed_en(rest).unwrap_or(rest);
        return format!("Current goal: {mapped_habit}");
    }
    if let Some(rest) = text.strip_prefix("建议上限 ") {
        return format!("Target limit {rest}");
    }
    if let Some(inner) = text
        .strip_prefix("累计投入 ")
        .and_then(|s| s.strip_suffix(" 分钟"))
    {
        return format!("{inner} min logged");
    }
    if let Some(inner) = text.strip_suffix(" 分钟") {
        return format!("{inner} min");
    }
    if let Some(inner) = text.strip_suffix(" 天") {
        return format!("{inner} days");
    }
    if let Some(inner) = text.strip_suffix(" 杯") {
        return format!("{inner} cups");
    }

    text.to_string()
}

fn exact_seed_en(text: &str) -> Option<&'static str> {
    match text {
        // Seed names & descriptions
        "咖啡因雷达" => Some("Caffeine Radar"),
        "实时估算体内咖啡因半衰期残留，追踪每日摄入与近 7 日趋势" => {
            Some("Estimate active caffeine half-life decay and track 7-day intake trends.")
        }
        "5 小时半衰期代谢追踪" => Some("5-hour half-life decay tracker"),
        "极简日常记账" => Some("Daily Ledger"),
        "按月翻页收支统计、关键字实时检索与分类占比可视化" => {
            Some("Monthly income/expense tracking, live search, and category breakdown.")
        }
        "习惯与健身打卡" => Some("Habit Pulse"),
        "支持连续天数 streak 统计、一键打卡/撤销切换与近 7 日打卡趋势" => {
            Some("Track daily streaks, quick check-ins, and 7-day consistency trends.")
        }

        // Caffeine Tracker
        "当前体内残留" => Some("Active Caffeine"),
        "按 5h 半衰期实时衰减" => Some("5h half-life decay"),
        "今日累计摄入" => Some("Today's Intake"),
        "快捷打卡" => Some("Quick Add"),
        "近 7 日摄入趋势" => Some("7-Day Trend"),
        "今日记录" => Some("Today's Log"),
        "每日上限 400mg" => Some("Daily limit 400mg"),
        "今日暂未摄入咖啡因" => Some("No caffeine logged today"),
        "点击上方快捷标签或右上角 + 快速记录" => {
            Some("Tap a quick chip or + to log a drink.")
        }
        "记一杯" => Some("Log Drink"),
        "记录咖啡因" => Some("Log Caffeine"),
        "浓缩 +65mg" => Some("Espresso +65mg"),
        "冰美式 +120mg" => Some("Iced Americano +120mg"),
        "热拿铁 +85mg" => Some("Latte +85mg"),
        "新增咖啡因记录" => Some("Add Caffeine Entry"),
        "编辑咖啡因记录" => Some("Edit Caffeine Entry"),
        "饮品名称" => Some("Drink"),
        "咖啡因含量 (mg)" => Some("Caffeine (mg)"),
        "容量 (ml)" => Some("Size (ml)"),
        "饮用时间" => Some("Time"),
        "备注" => Some("Note"),
        "保存记录" => Some("Save"),
        "保存修改" => Some("Save Changes"),
        "删除这条记录" => Some("Delete Entry"),

        // Daily Ledger categories & UI
        "餐饮" => Some("Dining"),
        "交通" => Some("Transport"),
        "居住" => Some("Housing"),
        "购物" => Some("Shopping"),
        "娱乐" => Some("Entertainment"),
        "薪资" => Some("Salary"),
        "其他" => Some("Other"),
        "本月支出" => Some("Monthly Expense"),
        "本月收入" => Some("Monthly Income"),
        "分类占比" => Some("Category Breakdown"),
        "收支明细" => Some("Transactions"),
        "全部" => Some("All"),
        "支出" => Some("Expense"),
        "收入" => Some("Income"),
        "新增流水" => Some("Add Transaction"),
        "编辑流水" => Some("Edit Transaction"),
        "标题" => Some("Title"),
        "金额" => Some("Amount"),
        "类型" => Some("Kind"),
        "分类" => Some("Category"),
        "日期" => Some("Date"),

        // Habit Pulse
        "力量训练" => Some("Strength Training"),
        "有氧跑步" => Some("Running"),
        "深度阅读" => Some("Reading"),
        "冥想放松" => Some("Meditation"),
        "连续打卡" => Some("Current Streak"),
        "累计打卡" => Some("Total Check-ins"),
        "今日状态" => Some("Today"),
        "近 7 日打卡趋势" => Some("7-Day Trend"),
        "最近记录" => Some("Recent Check-ins"),
        "自定义打卡" => Some("Custom Check-in"),
        "立即打卡" => Some("Check In"),
        "撤销打卡" => Some("Undo Check-in"),
        "习惯" => Some("Habit"),
        "打卡时间" => Some("Time"),
        "时长 (分钟)" => Some("Duration (min)"),
        _ => None,
    }
}
