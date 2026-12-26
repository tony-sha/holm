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

    if text.contains(" · ") {
        let translated: Vec<String> = text
            .split(" · ")
            .map(|seg| localize_seed_text(island_id, locale, seg))
            .collect();
        return translated.join(" · ");
    }

    // Interpolated template rules for seed islands (e.g. habit_pulse runtime strings).
    if let Some(rest) = text.strip_prefix("当前计时：") {
        let mapped_habit = exact_seed_en(rest).unwrap_or(rest);
        return format!("Timer: {mapped_habit}");
    }
    if let Some(rest) = text.strip_prefix("参考月度预算 ") {
        return format!("Monthly budget {rest}");
    }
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
    if let Some(inner) = text
        .strip_prefix("共 ")
        .and_then(|s| s.strip_suffix(" 笔支出"))
    {
        return format!("{inner} expenses");
    }
    if let Some(inner) = text
        .strip_prefix("共 ")
        .and_then(|s| s.strip_suffix(" 笔收入"))
    {
        return format!("{inner} income entries");
    }
    if let Some(inner) = text
        .strip_prefix("共 ")
        .and_then(|s| s.strip_suffix(" 笔记录").or_else(|| s.strip_suffix(" 笔")))
    {
        return format!("{inner} entries");
    }
    if let Some(inner) = text.strip_prefix("共 ").and_then(|s| s.strip_suffix(" 杯")) {
        return format!("{inner} cups");
    }
    if let Some(inner) = text.strip_prefix("共 ").and_then(|s| s.strip_suffix(" 次")) {
        return format!("{inner} check-ins");
    }
    if let Some(inner) = text.strip_suffix(" 杯") {
        return format!("{inner} cups");
    }
    if let Some(inner) = text.strip_suffix(" 笔") {
        return format!("{inner} entries");
    }
    if let Some(pct) = text.strip_prefix("占比 ") {
        return format!("{pct} share");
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
        "连续天数统计、弹珠罐积攒、停表计时打卡与近 7 日节律趋势" => {
            Some("Track streaks, fill a pebble jar, time sessions, and follow 7-day rhythms.")
        }

        // Caffeine Tracker v1.0 additions
        "当前体内代谢液面" => Some("Active Caffeine Level"),
        "低于 50mg 更容易安心入睡" => Some("Below 50mg makes restful sleep easier"),
        "今日体内代谢曲线" => Some("Today's Decay Curve"),
        "按 5 小时半衰期估算当前各杯残留，对照 50mg 安心入睡线" => {
            Some("5h half-life estimate vs. the 50mg sleep-safe threshold")
        }
        "当前剩余咖啡因 (mg)" => Some("Active Caffeine (mg)"),
        "50mg 安心入睡线" => Some("50mg sleep-safe line"),

        // Daily Ledger v1.0 additions
        "本月预算水位" => Some("Monthly Budget Level"),
        "本月分类支出分布" => Some("Monthly Spend by Category"),
        "各分类支出金额 (¥)" => Some("Category Spend (¥)"),

        // Habit Pulse v1.0 additions
        "弹珠罐与习惯嫩芽" => Some("Pebble Jar & Sprout"),
        "每次打卡投入一颗矿物色弹珠，摇一摇感受日积月累" => {
            Some("Every check-in drops a mineral pebble into the jar")
        }
        "习惯弹珠罐" => Some("Habit Pebble Jar"),
        "连续习惯嫩芽" => Some("Streak Sprout"),
        "21 天长成稳稳的日常节律" => Some("21 days to grow a steady rhythm"),
        "专注计时打卡" => Some("Focus Timer Check-in"),
        "计时结束后自动为当前习惯记一笔并投石入罐" => {
            Some("Logs the current habit and drops a pebble when finished")
        }
        "晨跑 5km" => Some("5km Morning Run"),
        "拉伸冥想" => Some("Stretch & Meditate"),
        "今日打卡 / 撤销切换" => Some("Check In / Undo Today"),
        "累计完成" => Some("Total Check-ins"),
        "历史打卡记录" => Some("Check-in History"),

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
        "保存账单" => Some("Save Entry"),
        "删除这条记录" => Some("Delete Entry"),
        "删除这笔账单" => Some("Delete Entry"),
        "咖啡因记录" => Some("Caffeine Entries"),
        "杯" => Some("cups"),
        "元" => Some("CNY"),
        "收支流水" => Some("Transactions"),
        "本月暂无支出分类数据" => Some("No expense categories yet this month"),
        "编辑账单" => Some("Edit Transaction"),
        "记账时间" => Some("Time"),
        "金额 (元)" => Some("Amount (CNY)"),
        "项目名称" => Some("Item"),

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
        "本月结余" => Some("Monthly Balance"),
        "分类占比" => Some("Category Breakdown"),
        "支出分类占比" => Some("Expense Breakdown"),
        "收入分类占比" => Some("Income Breakdown"),
        "新增一笔支出后将自动生成分类占比" => {
            Some("Add an expense to see category breakdown.")
        }
        "搜索消费项目、分类或备注" => Some("Search transactions, categories, or notes"),
        "搜索消费项目" => Some("Search transactions"),
        "当前筛选下暂无账单" => Some("No matching transactions"),
        "尝试切换月份、清空搜索词或记一笔新账单" => {
            Some("Try changing the month, clearing search, or adding a new entry.")
        }
        "记一笔" => Some("Add Entry"),
        "收支明细" => Some("Transactions"),
        "全部" => Some("All"),
        "支出" => Some("Expense"),
        "收入" => Some("Income"),
        "新增流水" => Some("Add Transaction"),
        "编辑流水" => Some("Edit Transaction"),
        "删除后本月汇总与分类占比将重新计算。" => {
            Some("Monthly totals and category breakdown will recalculate after deletion.")
        }
        "标题" => Some("Title"),
        "金额" => Some("Amount"),
        "类型" => Some("Kind"),
        "分类" => Some("Category"),
        "日期" => Some("Date"),
        "expense" => Some("Expense"),
        "income" => Some("Income"),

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

        // Item 99 capture pack seed additions
        "+ 自定义" => Some("+ Custom"),
        "自定义饮品" => Some("Custom Drink"),
        "确认记一笔" => Some("Save Entry"),
        "午饭 38 餐饮" => Some("Lunch 38 Dining"),
        "咖啡 28" => Some("Coffee 28"),
        "地铁 6 交通" => Some("Subway 6 Transport"),
        "+ 写新章节" => Some("+ New Chapter"),
        "帮我起标题与分类" => Some("Suggest Title & Category"),
        "+ 新增交接事项" => Some("+ Add Handoff Item"),
        "+ 记录新决定" => Some("+ Log Decision"),
        "相机清洁镜头" => Some("Clean camera lens"),
        "背包涂蜡保养" => Some("Wax backpack care"),
        _ => None,
    }
}
