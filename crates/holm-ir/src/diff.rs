use crate::ir::{
    ContainerSlot, IslandIr, ThemeBanner, ThemeChartGeometry, ThemeDensity, ThemeDividerStyle,
    ThemeElevationModel, ThemeProgressStyle, ThemeSpec, ThemeStyle, ThemeSurface, ThemeTypography,
    ViewNode,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

/// Change classification for a view tree node keyed by `ir_node_id`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NodeDiffKind {
    Added,
    Modified,
    Moved,
    Removed,
}

/// Diff entry for a single view node, keyed by `ir_node_id`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NodeDiffEntry {
    pub view_id: String,
    pub ir_node_id: String,
    pub kind: NodeDiffKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub old_parent_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub new_parent_id: Option<String>,
}

/// High-level IR section for a human-readable [`ChangeSummaryItem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeScope {
    Meta,
    Theme,
    Schema,
    State,
    Query,
    Action,
    View,
}

/// Human-readable Chinese change summary item shown in the Ghost preview bar.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangeSummaryItem {
    pub scope: ChangeScope,
    pub target_id: String,
    pub kind: NodeDiffKind,
    pub description: String,
}

/// Structural diff between two [`IslandIr`] revisions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IrDiff {
    pub node_diffs: BTreeMap<String, NodeDiffEntry>,
    pub summary_items: Vec<ChangeSummaryItem>,
}

/// Aggregated deterministic counts across [`ChangeScope`] and [`NodeDiffKind`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffSummaryCounts {
    pub added: u32,
    pub modified: u32,
    pub moved: u32,
    pub removed: u32,
    pub schema_changed: u32,
}

/// Computes deterministic [`DiffSummaryCounts`] from a slice of [`ChangeSummaryItem`]s.
#[must_use]
pub fn count_diff_summary(items: &[ChangeSummaryItem]) -> DiffSummaryCounts {
    let mut counts = DiffSummaryCounts::default();
    for item in items {
        match item.kind {
            NodeDiffKind::Added => counts.added = counts.added.saturating_add(1),
            NodeDiffKind::Modified => counts.modified = counts.modified.saturating_add(1),
            NodeDiffKind::Moved => counts.moved = counts.moved.saturating_add(1),
            NodeDiffKind::Removed => counts.removed = counts.removed.saturating_add(1),
        }
        if item.scope == ChangeScope::Schema {
            counts.schema_changed = counts.schema_changed.saturating_add(1);
        }
    }
    counts
}

/// Formats a deterministic, single-line summary of [`ChangeSummaryItem`]s with zero LLM calls.
///
/// Used by CLI, logs, and unit tests; Apple UI localizes from `FfiDiffSummaryCounts`.
#[must_use]
pub fn format_one_line_summary(items: &[ChangeSummaryItem]) -> String {
    if items.is_empty() {
        return "无变更".to_string();
    }
    if items.len() == 1 {
        let single = items[0]
            .description
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        return single;
    }

    let mut view_counts: BTreeMap<NodeDiffKindKey, usize> = BTreeMap::new();
    let mut scope_counts: BTreeMap<(ScopeBucket, NodeDiffKindKey), usize> = BTreeMap::new();

    for item in items {
        let kind_key = NodeDiffKindKey::from(item.kind);
        match item.scope {
            ChangeScope::View => {
                *view_counts.entry(kind_key).or_insert(0) += 1;
            }
            ChangeScope::Schema => {
                *scope_counts
                    .entry((ScopeBucket::Schema, kind_key))
                    .or_insert(0) += 1;
            }
            ChangeScope::Query => {
                *scope_counts
                    .entry((ScopeBucket::Query, kind_key))
                    .or_insert(0) += 1;
            }
            ChangeScope::Action => {
                *scope_counts
                    .entry((ScopeBucket::Action, kind_key))
                    .or_insert(0) += 1;
            }
            ChangeScope::State => {
                *scope_counts
                    .entry((ScopeBucket::State, kind_key))
                    .or_insert(0) += 1;
            }
            ChangeScope::Meta => {
                *scope_counts
                    .entry((ScopeBucket::Meta, kind_key))
                    .or_insert(0) += 1;
            }
            ChangeScope::Theme => {
                *scope_counts
                    .entry((ScopeBucket::Theme, kind_key))
                    .or_insert(0) += 1;
            }
        }
    }

    let mut parts: Vec<String> = Vec::new();
    for (kind, count) in view_counts {
        parts.push(format!("{} {count} 个组件", kind.verb_zh()));
    }
    for ((bucket, kind), count) in scope_counts {
        parts.push(format!(
            "{} {count} {}",
            kind.verb_zh(),
            bucket.unit_and_label_zh()
        ));
    }

    parts.join(" · ")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum NodeDiffKindKey {
    Added,
    Modified,
    Moved,
    Removed,
}

impl From<NodeDiffKind> for NodeDiffKindKey {
    fn from(kind: NodeDiffKind) -> Self {
        match kind {
            NodeDiffKind::Added => Self::Added,
            NodeDiffKind::Modified => Self::Modified,
            NodeDiffKind::Moved => Self::Moved,
            NodeDiffKind::Removed => Self::Removed,
        }
    }
}

impl NodeDiffKindKey {
    const fn verb_zh(self) -> &'static str {
        match self {
            Self::Added => "新增",
            Self::Modified => "修改",
            Self::Moved => "移动",
            Self::Removed => "移除",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum ScopeBucket {
    Schema,
    Query,
    Action,
    State,
    Theme,
    Meta,
}

impl ScopeBucket {
    const fn unit_and_label_zh(self) -> &'static str {
        match self {
            Self::Schema => "项字段",
            Self::Query => "个查询",
            Self::Action => "个动作",
            Self::State => "项状态",
            Self::Theme => "项主题",
            Self::Meta => "项配置",
        }
    }
}

struct IndexedNode {
    view_id: String,
    parent_id: Option<String>,
    slot: Option<ContainerSlot>,
    index_in_parent: usize,
    props_signature: Value,
    kind_zh: &'static str,
    label: Option<String>,
}

/// Computes a deterministic [`IrDiff`] between `before` and `after`.
#[must_use]
pub fn diff_ir(before: &IslandIr, after: &IslandIr) -> IrDiff {
    let mut node_diffs = BTreeMap::new();
    let mut summary_items = Vec::new();

    diff_meta(before, after, &mut summary_items);
    diff_theme(before, after, &mut summary_items);
    diff_schema(before, after, &mut summary_items);
    diff_state(before, after, &mut summary_items);
    diff_queries(before, after, &mut summary_items);
    diff_actions(before, after, &mut summary_items);
    diff_views(before, after, &mut node_diffs, &mut summary_items);

    IrDiff {
        node_diffs,
        summary_items,
    }
}

fn diff_meta(before: &IslandIr, after: &IslandIr, summary: &mut Vec<ChangeSummaryItem>) {
    if before.meta != after.meta {
        let description = if before.meta.cover_attachment_id != after.meta.cover_attachment_id
            && before.meta.name == after.meta.name
            && before.meta.description == after.meta.description
            && before.meta.icon == after.meta.icon
            && before.meta.accent == after.meta.accent
            && before.meta.capabilities == after.meta.capabilities
        {
            if after.meta.cover_attachment_id.is_some() {
                format!("更新岛屿「{}」专属封面", after.meta.name)
            } else {
                format!("清除岛屿「{}」专属封面", after.meta.name)
            }
        } else {
            format!("更新岛屿「{}」基础配置", after.meta.name)
        };
        summary.push(ChangeSummaryItem {
            scope: ChangeScope::Meta,
            target_id: after.meta.island_id.clone(),
            kind: NodeDiffKind::Modified,
            description,
        });
    }
}

fn theme_style_label_zh(style: ThemeStyle) -> &'static str {
    match style {
        ThemeStyle::Native => "原生极简",
        ThemeStyle::EditorialPaper => "纸墨志",
        ThemeStyle::SwissBrutal => "波普野兽派",
        ThemeStyle::CyberTelemetry => "暗夜遥测",
        ThemeStyle::BentoGlass => "柔光玻璃",
        ThemeStyle::EinkMono => "墨水屏",
        ThemeStyle::WashiJournal => "和纸手账",
        ThemeStyle::RetroArcade => "复古掌机",
        ThemeStyle::FilmStudio => "胶片暗房",
        ThemeStyle::BotanicalZen => "森系茶室",
        ThemeStyle::BlueprintArch => "建筑蓝图",
        ThemeStyle::WarmClay => "温润陶瓷",
    }
}

fn theme_typography_label_zh(t: ThemeTypography) -> &'static str {
    match t {
        ThemeTypography::Auto => "默认字体",
        ThemeTypography::Sans => "无衬线字体",
        ThemeTypography::Serif => "衬线字体",
        ThemeTypography::Mono => "等宽字体",
        ThemeTypography::Rounded => "圆体字体",
    }
}

fn theme_banner_label_zh(b: ThemeBanner) -> &'static str {
    match b {
        ThemeBanner::None => "无横幅",
        ThemeBanner::Horizon => "地平线横幅",
        ThemeBanner::Grid => "网格横幅",
        ThemeBanner::Dots => "波点横幅",
        ThemeBanner::Wash => "柔光晕染横幅",
    }
}

fn theme_surface_label_zh(s: ThemeSurface) -> &'static str {
    match s {
        ThemeSurface::Auto => "默认材质",
        ThemeSurface::Clean => "纯净材质",
        ThemeSurface::Textured => "纹理材质",
        ThemeSurface::Glass => "毛玻璃材质",
        ThemeSurface::Flat => "扁平材质",
    }
}

fn theme_density_label_zh(d: ThemeDensity) -> &'static str {
    match d {
        ThemeDensity::Comfortable => "舒适密度",
        ThemeDensity::Compact => "紧凑密度",
    }
}

fn theme_progress_style_label_zh(p: ThemeProgressStyle) -> &'static str {
    match p {
        ThemeProgressStyle::Auto => "自动进度条",
        ThemeProgressStyle::BarRounded => "圆角进度条",
        ThemeProgressStyle::BarSharp => "锐利进度条",
        ThemeProgressStyle::Segmented => "分段进度条",
        ThemeProgressStyle::Ticks => "刻度进度条",
        ThemeProgressStyle::InkBrush => "水墨进度条",
    }
}

fn theme_divider_style_label_zh(d: ThemeDividerStyle) -> &'static str {
    match d {
        ThemeDividerStyle::Auto => "自动分割线",
        ThemeDividerStyle::Hairline => "发丝分割线",
        ThemeDividerStyle::Dashed => "虚线分割线",
        ThemeDividerStyle::DoubleRule => "双线分割线",
        ThemeDividerStyle::Dotted => "点线分割线",
        ThemeDividerStyle::Spacer => "留白分割",
    }
}

fn theme_chart_geometry_label_zh(c: ThemeChartGeometry) -> &'static str {
    match c {
        ThemeChartGeometry::Auto => "自动图表几何",
        ThemeChartGeometry::Smooth => "平滑曲线",
        ThemeChartGeometry::Crisp => "锐利折线",
        ThemeChartGeometry::Stepped => "阶梯折线",
        ThemeChartGeometry::Capsule => "胶囊柱形",
        ThemeChartGeometry::Hatched => "斜纹填充",
    }
}

fn theme_elevation_model_label_zh(e: ThemeElevationModel) -> &'static str {
    match e {
        ThemeElevationModel::Auto => "自动层级",
        ThemeElevationModel::Flat => "扁平层级",
        ThemeElevationModel::SoftShadow => "柔和投影",
        ThemeElevationModel::HardOffset => "硬边偏移",
        ThemeElevationModel::Frosted => "磨砂透光",
        ThemeElevationModel::Recessed => "内凹面板",
    }
}

fn diff_theme(before: &IslandIr, after: &IslandIr, summary: &mut Vec<ChangeSummaryItem>) {
    let default_theme = ThemeSpec::default();
    let old_t = before.theme.as_ref().unwrap_or(&default_theme);
    let new_t = after.theme.as_ref().unwrap_or(&default_theme);
    if old_t == new_t {
        return;
    }

    let mut details = Vec::new();
    if old_t.typography != new_t.typography {
        details.push(theme_typography_label_zh(new_t.typography).to_string());
    }
    if old_t.banner != new_t.banner {
        details.push(theme_banner_label_zh(new_t.banner).to_string());
    }
    if old_t.surface != new_t.surface {
        details.push(theme_surface_label_zh(new_t.surface).to_string());
    }
    if old_t.density != new_t.density {
        details.push(theme_density_label_zh(new_t.density).to_string());
    }
    if old_t.accent != new_t.accent {
        if let Some(accent) = new_t.accent.as_deref() {
            details.push(format!("强调色 {accent}"));
        } else {
            details.push("恢复默认强调色".to_string());
        }
    }
    if old_t.pack_palette != new_t.pack_palette {
        if new_t.pack_palette.is_some() {
            details.push("更新主题包配色".to_string());
        } else {
            details.push("清除旧主题包配色".to_string());
        }
    }
    if old_t.progress_style != new_t.progress_style {
        details.push(theme_progress_style_label_zh(new_t.progress_style).to_string());
    }
    if old_t.divider_style != new_t.divider_style {
        details.push(theme_divider_style_label_zh(new_t.divider_style).to_string());
    }
    if old_t.chart_geometry != new_t.chart_geometry {
        details.push(theme_chart_geometry_label_zh(new_t.chart_geometry).to_string());
    }
    if old_t.elevation_model != new_t.elevation_model {
        details.push(theme_elevation_model_label_zh(new_t.elevation_model).to_string());
    }

    let custom_changed = old_t.custom_design != new_t.custom_design;
    let description = if custom_changed {
        if let Some(custom) = new_t.custom_design.as_ref() {
            let custom_label = custom
                .custom_theme_name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(|name| format!("应用定制主题「{name}」"))
                .unwrap_or_else(|| "应用定制视觉主题".to_string());
            if details.is_empty() {
                custom_label
            } else {
                format!("{custom_label}（{}）", details.join(" · "))
            }
        } else if old_t.style != new_t.style {
            let style_name = theme_style_label_zh(new_t.style);
            if details.is_empty() {
                format!("切换视觉主题为「{style_name}」")
            } else {
                format!("切换视觉主题为「{style_name}」（{}）", details.join(" · "))
            }
        } else {
            details.push("清除定制主题覆写".to_string());
            format!("调整视觉主题（{}）", details.join(" · "))
        }
    } else if old_t.style != new_t.style {
        let style_name = theme_style_label_zh(new_t.style);
        if details.is_empty() {
            format!("切换视觉主题为「{style_name}」")
        } else {
            format!("切换视觉主题为「{style_name}」（{}）", details.join(" · "))
        }
    } else if details.is_empty() {
        "调整视觉主题外观".to_string()
    } else {
        format!("调整视觉主题（{}）", details.join(" · "))
    };

    summary.push(ChangeSummaryItem {
        scope: ChangeScope::Theme,
        target_id: "theme".to_string(),
        kind: NodeDiffKind::Modified,
        description,
    });
}

fn diff_schema(before: &IslandIr, after: &IslandIr, summary: &mut Vec<ChangeSummaryItem>) {
    for (entity_id, after_entity) in &after.schema.entities {
        match before.schema.entities.get(entity_id) {
            None => {
                summary.push(ChangeSummaryItem {
                    scope: ChangeScope::Schema,
                    target_id: entity_id.clone(),
                    kind: NodeDiffKind::Added,
                    description: format!("新增数据实体「{entity_id}」"),
                });
            }
            Some(before_entity) => {
                for (field_name, after_field) in &after_entity.fields {
                    match before_entity.fields.get(field_name) {
                        None => {
                            summary.push(ChangeSummaryItem {
                                scope: ChangeScope::Schema,
                                target_id: format!("{entity_id}.{field_name}"),
                                kind: NodeDiffKind::Added,
                                description: format!(
                                    "在实体「{entity_id}」中新增字段「{field_name}」"
                                ),
                            });
                        }
                        Some(before_field) if before_field != after_field => {
                            let desc = if before_field.deprecated_at.is_none()
                                && after_field.deprecated_at.is_some()
                            {
                                format!("废弃实体「{entity_id}」中的字段「{field_name}」")
                            } else {
                                format!("修改实体「{entity_id}」中的字段「{field_name}」")
                            };
                            summary.push(ChangeSummaryItem {
                                scope: ChangeScope::Schema,
                                target_id: format!("{entity_id}.{field_name}"),
                                kind: NodeDiffKind::Modified,
                                description: desc,
                            });
                        }
                        _ => {}
                    }
                }
                for field_name in before_entity.fields.keys() {
                    if !after_entity.fields.contains_key(field_name) {
                        summary.push(ChangeSummaryItem {
                            scope: ChangeScope::Schema,
                            target_id: format!("{entity_id}.{field_name}"),
                            kind: NodeDiffKind::Removed,
                            description: format!("移除实体「{entity_id}」中的字段「{field_name}」"),
                        });
                    }
                }
            }
        }
    }

    for entity_id in before.schema.entities.keys() {
        if !after.schema.entities.contains_key(entity_id) {
            summary.push(ChangeSummaryItem {
                scope: ChangeScope::Schema,
                target_id: entity_id.clone(),
                kind: NodeDiffKind::Removed,
                description: format!("移除数据实体「{entity_id}」"),
            });
        }
    }
}

fn diff_state(before: &IslandIr, after: &IslandIr, summary: &mut Vec<ChangeSummaryItem>) {
    for (key, after_spec) in &after.state {
        match before.state.get(key) {
            None => summary.push(ChangeSummaryItem {
                scope: ChangeScope::State,
                target_id: key.clone(),
                kind: NodeDiffKind::Added,
                description: format!("新增页面状态字段「{key}」"),
            }),
            Some(before_spec) if before_spec != after_spec => summary.push(ChangeSummaryItem {
                scope: ChangeScope::State,
                target_id: key.clone(),
                kind: NodeDiffKind::Modified,
                description: format!("更新页面状态字段「{key}」"),
            }),
            _ => {}
        }
    }
    for key in before.state.keys() {
        if !after.state.contains_key(key) {
            summary.push(ChangeSummaryItem {
                scope: ChangeScope::State,
                target_id: key.clone(),
                kind: NodeDiffKind::Removed,
                description: format!("移除页面状态字段「{key}」"),
            });
        }
    }
}

fn diff_queries(before: &IslandIr, after: &IslandIr, summary: &mut Vec<ChangeSummaryItem>) {
    for (qid, after_q) in &after.queries {
        match before.queries.get(qid) {
            None => summary.push(ChangeSummaryItem {
                scope: ChangeScope::Query,
                target_id: qid.clone(),
                kind: NodeDiffKind::Added,
                description: format!("新增数据查询「{qid}」"),
            }),
            Some(before_q) if before_q != after_q => summary.push(ChangeSummaryItem {
                scope: ChangeScope::Query,
                target_id: qid.clone(),
                kind: NodeDiffKind::Modified,
                description: format!("更新数据查询「{qid}」"),
            }),
            _ => {}
        }
    }
    for qid in before.queries.keys() {
        if !after.queries.contains_key(qid) {
            summary.push(ChangeSummaryItem {
                scope: ChangeScope::Query,
                target_id: qid.clone(),
                kind: NodeDiffKind::Removed,
                description: format!("移除数据查询「{qid}」"),
            });
        }
    }
}

fn diff_actions(before: &IslandIr, after: &IslandIr, summary: &mut Vec<ChangeSummaryItem>) {
    for (aid, after_a) in &after.actions {
        match before.actions.get(aid) {
            None => summary.push(ChangeSummaryItem {
                scope: ChangeScope::Action,
                target_id: aid.clone(),
                kind: NodeDiffKind::Added,
                description: format!("新增交互动作「{aid}」"),
            }),
            Some(before_a) if before_a != after_a => summary.push(ChangeSummaryItem {
                scope: ChangeScope::Action,
                target_id: aid.clone(),
                kind: NodeDiffKind::Modified,
                description: format!("更新交互动作「{aid}」"),
            }),
            _ => {}
        }
    }
    for aid in before.actions.keys() {
        if !after.actions.contains_key(aid) {
            summary.push(ChangeSummaryItem {
                scope: ChangeScope::Action,
                target_id: aid.clone(),
                kind: NodeDiffKind::Removed,
                description: format!("移除交互动作「{aid}」"),
            });
        }
    }
}

fn diff_views(
    before: &IslandIr,
    after: &IslandIr,
    node_diffs: &mut BTreeMap<String, NodeDiffEntry>,
    summary: &mut Vec<ChangeSummaryItem>,
) {
    let before_idx = index_views(&before.views);
    let after_idx = index_views(&after.views);

    // Identify nodes whose relative sibling order changed within the exact same container.
    let reordered_ids = detect_reordered_siblings(&before_idx, &after_idx);

    for (id, after_node) in &after_idx {
        match before_idx.get(id) {
            None => {
                let entry = NodeDiffEntry {
                    view_id: after_node.view_id.clone(),
                    ir_node_id: id.clone(),
                    kind: NodeDiffKind::Added,
                    old_parent_id: None,
                    new_parent_id: after_node.parent_id.clone(),
                };
                summary.push(ChangeSummaryItem {
                    scope: ChangeScope::View,
                    target_id: id.clone(),
                    kind: NodeDiffKind::Added,
                    description: format_node_summary(
                        "新增",
                        &after_node.view_id,
                        after_node.kind_zh,
                        after_node.label.as_deref(),
                        id,
                    ),
                });
                node_diffs.insert(id.clone(), entry);
            }
            Some(before_node) => {
                let props_changed = before_node.props_signature != after_node.props_signature;
                let container_changed = before_node.view_id != after_node.view_id
                    || before_node.parent_id != after_node.parent_id
                    || before_node.slot != after_node.slot;
                let moved = container_changed || reordered_ids.contains(id);

                if props_changed {
                    let entry = NodeDiffEntry {
                        view_id: after_node.view_id.clone(),
                        ir_node_id: id.clone(),
                        kind: NodeDiffKind::Modified,
                        old_parent_id: before_node.parent_id.clone(),
                        new_parent_id: after_node.parent_id.clone(),
                    };
                    summary.push(ChangeSummaryItem {
                        scope: ChangeScope::View,
                        target_id: id.clone(),
                        kind: NodeDiffKind::Modified,
                        description: format_node_summary(
                            "修改",
                            &after_node.view_id,
                            after_node.kind_zh,
                            after_node.label.as_deref(),
                            id,
                        ),
                    });
                    node_diffs.insert(id.clone(), entry);
                } else if moved {
                    let entry = NodeDiffEntry {
                        view_id: after_node.view_id.clone(),
                        ir_node_id: id.clone(),
                        kind: NodeDiffKind::Moved,
                        old_parent_id: before_node.parent_id.clone(),
                        new_parent_id: after_node.parent_id.clone(),
                    };
                    summary.push(ChangeSummaryItem {
                        scope: ChangeScope::View,
                        target_id: id.clone(),
                        kind: NodeDiffKind::Moved,
                        description: format_node_summary(
                            "移动",
                            &after_node.view_id,
                            after_node.kind_zh,
                            after_node.label.as_deref(),
                            id,
                        ),
                    });
                    node_diffs.insert(id.clone(), entry);
                }
            }
        }
    }

    for (id, before_node) in &before_idx {
        if !after_idx.contains_key(id) {
            let entry = NodeDiffEntry {
                view_id: before_node.view_id.clone(),
                ir_node_id: id.clone(),
                kind: NodeDiffKind::Removed,
                old_parent_id: before_node.parent_id.clone(),
                new_parent_id: None,
            };
            summary.push(ChangeSummaryItem {
                scope: ChangeScope::View,
                target_id: id.clone(),
                kind: NodeDiffKind::Removed,
                description: format_node_summary(
                    "移除",
                    &before_node.view_id,
                    before_node.kind_zh,
                    before_node.label.as_deref(),
                    id,
                ),
            });
            node_diffs.insert(id.clone(), entry);
        }
    }
}

fn format_node_summary(
    verb: &str,
    view_id: &str,
    kind_zh: &str,
    label: Option<&str>,
    id: &str,
) -> String {
    match label.filter(|l| !l.is_empty()) {
        Some(l) => format!("在页面「{view_id}」中{verb}{kind_zh}「{l}」"),
        None => format!("在页面「{view_id}」中{verb}{kind_zh}（{id}）"),
    }
}

fn index_views(views: &BTreeMap<String, ViewNode>) -> BTreeMap<String, IndexedNode> {
    let mut index = BTreeMap::new();
    for (view_id, root) in views {
        index_node(view_id, None, None, 0, root, &mut index);
    }
    index
}

fn index_node(
    view_id: &str,
    parent_id: Option<String>,
    slot: Option<ContainerSlot>,
    index_in_parent: usize,
    node: &ViewNode,
    out: &mut BTreeMap<String, IndexedNode>,
) {
    out.insert(
        node.id.clone(),
        IndexedNode {
            view_id: view_id.to_owned(),
            parent_id,
            slot,
            index_in_parent,
            props_signature: strip_structural_children(node),
            kind_zh: node.kind.display_name_zh(),
            label: node.display_label().map(str::to_owned),
        },
    );

    let mut slot_counters: HashMap<ContainerSlot, usize> = HashMap::new();
    for (child_slot, child) in node.all_child_nodes() {
        let counter = slot_counters.entry(child_slot).or_insert(0);
        let idx = *counter;
        *counter += 1;
        index_node(
            view_id,
            Some(node.id.clone()),
            Some(child_slot),
            idx,
            child,
            out,
        );
    }
}

fn strip_structural_children(node: &ViewNode) -> Value {
    let mut val = serde_json::to_value(node).unwrap_or(Value::Null);
    if let Value::Object(ref mut map) = val {
        map.remove("children");
        map.remove("toolbar");
        map.remove("item_template");
        map.remove("empty_state");
    }
    val
}

/// Finds surviving siblings whose relative ordering changed inside the same `(view_id, parent_id, slot)`.
fn detect_reordered_siblings(
    before: &BTreeMap<String, IndexedNode>,
    after: &BTreeMap<String, IndexedNode>,
) -> HashSet<String> {
    type ContainerKey = (String, Option<String>, Option<ContainerSlot>);

    let mut groups: HashMap<ContainerKey, Vec<(usize, usize, String)>> = HashMap::new();

    for (id, after_node) in after {
        let Some(before_node) = before.get(id) else {
            continue;
        };
        if before_node.view_id == after_node.view_id
            && before_node.parent_id == after_node.parent_id
            && before_node.slot == after_node.slot
        {
            groups
                .entry((
                    after_node.view_id.clone(),
                    after_node.parent_id.clone(),
                    after_node.slot,
                ))
                .or_default()
                .push((
                    after_node.index_in_parent,
                    before_node.index_in_parent,
                    id.clone(),
                ));
        }
    }

    let mut moved = HashSet::new();
    for mut items in groups.into_values() {
        if items.len() <= 1 {
            continue;
        }
        items.sort_by_key(|(after_idx, _, _)| *after_idx);
        let before_positions: Vec<usize> = items.iter().map(|(_, b, _)| *b).collect();
        let lis_indices = longest_increasing_subsequence_indices(&before_positions);
        let lis_set: HashSet<usize> = lis_indices.into_iter().collect();

        for (pos, (_, _, id)) in items.into_iter().enumerate() {
            if !lis_set.contains(&pos) {
                moved.insert(id);
            }
        }
    }
    moved
}

fn longest_increasing_subsequence_indices(seq: &[usize]) -> Vec<usize> {
    let n = seq.len();
    if n == 0 {
        return Vec::new();
    }
    let mut dp = vec![1usize; n];
    let mut prev = vec![None::<usize>; n];
    let mut best_len = 1usize;
    let mut best_end = 0usize;

    for i in 0..n {
        for j in 0..i {
            if seq[j] < seq[i] && dp[j] + 1 > dp[i] {
                dp[i] = dp[j] + 1;
                prev[i] = Some(j);
            }
        }
        if dp[i] > best_len {
            best_len = dp[i];
            best_end = i;
        }
    }

    let mut result = Vec::with_capacity(best_len);
    let mut cur = Some(best_end);
    while let Some(i) = cur {
        result.push(i);
        cur = prev[i];
    }
    result.reverse();
    result
}
