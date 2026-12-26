use std::collections::{BTreeMap, BTreeSet};

use holm_ir::{
    ActionDef, ActionStep, EntitySpec, FieldSpec, FieldType, HolmValue, IslandIr, IslandMeta,
    QuerySpec, SchemaSpec, StateFieldSpec, ViewNode, ViewNodeKind,
};
use holm_storage::{HolmStorage, MemoryCategory, ShaperMemory};
use serde::{Deserialize, Serialize};

use crate::error::BridgeError;

pub use crate::theme_normalize;

/// Maximum total synthetic records included in a Shaper prompt.
pub const MAX_SYNTHETIC_SAMPLES: usize = 3;

const SYNTHETIC_BASE_TS_MS: i64 = 1_765_950_000_000;

macro_rules! l3_create_example_literal {
    () => {
        r#"{
  "kind": "create_island",
  "ir_version": "0.5",
  "meta": {
    "island_id": "water_tracker",
    "name": "每日饮水",
    "description": "追踪每日饮水量与达标进度",
    "icon": "drop.fill",
    "accent": "cyan",
    "capabilities": ["local_storage"]
  },
  "schema": {
    "entities": {
      "water_log": {
        "label": "饮水记录",
        "fields": {
          "title": {
            "field_type": "text",
            "required": true,
            "index_slot": "text_1"
          },
          "ml": {
            "field_type": "number",
            "required": true,
            "min": 10.0,
            "max": 3000.0,
            "index_slot": "num_1"
          },
          "logged_at": {
            "field_type": "timestamp",
            "required": true,
            "index_slot": "ts_1"
          },
          "note": {
            "field_type": "text",
            "required": false,
            "default": ""
          }
        }
      }
    }
  },
  "state": {
    "daily_goal_ml": {
      "field_type": "number",
      "default": 2000
    }
  },
  "queries": {
    "today_summary": {
      "entity": "water_log",
      "filter": "is_today(logged_at)",
      "aggregate": {
        "total_ml": "round(sum(ml), 0)",
        "cup_count": "count()"
      }
    },
    "today_logs": {
      "entity": "water_log",
      "filter": "is_today(logged_at)",
      "order_by": {
        "expr": "logged_at",
        "direction": "desc"
      },
      "limit": 30
    }
  },
  "views": {
    "home": {
      "id": "water_home_page",
      "type": "page",
      "title": "每日饮水",
      "subtitle": "每日目标 {{state.daily_goal_ml}} ml",
      "desktop_layout": "two_column",
      "toolbar": [
        {
          "id": "tb_add_water",
          "type": "icon_button",
          "icon": "plus",
          "label": "记一杯水",
          "action": {
            "action": "open_create"
          }
        }
      ],
      "children": [
        {
          "id": "water_metrics",
          "type": "metric_grid",
          "columns": 2,
          "children": [
            {
              "id": "card_total_ml",
              "type": "metric_card",
              "label": "今日饮水",
              "value": "{{queries.today_summary.total_ml}} ml",
              "tone": "accent"
            },
            {
              "id": "card_cup_count",
              "type": "metric_card",
              "label": "饮水次数",
              "value": "{{queries.today_summary.cup_count}} 次",
              "tone": "positive"
            }
          ]
        },
        {
          "id": "sec_today_water",
          "type": "section",
          "title": "今日记录",
          "children": [
            {
              "id": "list_today_water",
              "type": "list",
              "data": "queries.today_logs",
              "item_template": {
                "id": "row_today_water",
                "type": "record_row",
                "title": "{{item.title}}",
                "subtitle": "{{item.note}}",
                "trailing": "{{item.ml}} ml"
              },
              "empty_state": {
                "id": "empty_today_water",
                "type": "empty_state",
                "icon": "drop",
                "title": "今日暂无饮水记录",
                "subtitle": "点击右上角 + 记一杯水",
                "action_label": "记一杯",
                "action": {
                  "action": "open_create"
                }
              },
              "on_delete": {
                "action": "delete_log",
                "params": {
                  "record_id": "{{item._id}}"
                }
              }
            }
          ]
        }
      ]
    },
    "create_log": {
      "id": "create_water_page",
      "type": "page",
      "title": "新增饮水记录",
      "children": [
        {
          "id": "form_create_water",
          "type": "form",
          "entity": "water_log",
          "mode": "create",
          "submit_action": "create_log",
          "submit_label": "保存记录",
          "children": [
            {
              "id": "input_water_title",
              "type": "field_input",
              "field": "title",
              "label": "饮品",
              "placeholder": "如 温开水"
            },
            {
              "id": "input_water_ml",
              "type": "field_input",
              "field": "ml",
              "label": "水量 (ml)",
              "placeholder": "10 ~ 3000"
            },
            {
              "id": "input_water_logged_at",
              "type": "field_input",
              "field": "logged_at",
              "label": "时间"
            },
            {
              "id": "input_water_note",
              "type": "field_input",
              "field": "note",
              "label": "备注"
            }
          ]
        }
      ]
    }
  },
  "actions": {
    "open_create": {
      "confirm": null,
      "steps": [
        {
          "op": "navigate",
          "view_id": "create_log",
          "presentation": "sheet"
        }
      ]
    },
    "create_log": {
      "confirm": null,
      "steps": [
        {
          "op": "validate",
          "condition": "len(form.title) > 0",
          "field_id": "input_water_title",
          "message": "请输入饮品名称"
        },
        {
          "op": "insert_record",
          "entity": "water_log",
          "data": {
            "title": "form.title",
            "ml": "form.ml",
            "logged_at": "coalesce(form.logged_at, now())",
            "note": "coalesce(form.note, '')"
          }
        },
        {
          "op": "toast",
          "message": "已记录饮水",
          "tone": "positive"
        },
        {
          "op": "dismiss"
        }
      ]
    },
    "delete_log": {
      "confirm": {
        "title": "确认删除该饮水记录？",
        "destructive": true
      },
      "steps": [
        {
          "op": "delete_record",
          "entity": "water_log",
          "record_id": "args.record_id"
        },
        {
          "op": "toast",
          "message": "已删除记录",
          "tone": "neutral"
        }
      ]
    }
  }
}"#
    };
}

macro_rules! patch_example_literal {
    () => {
        r#"{
  "kind": "patch",
  "summary": "调整体内残留卡片色调并新增抹茶快捷标签",
  "ops": [
    {
      "op": "ui.update_node",
      "view_id": "home",
      "node_id": "card_active_mg",
      "props_patch": {
        "tone": "warning"
      }
    },
    {
      "op": "ui.insert_node",
      "view_id": "home",
      "parent_id": "quick_chips",
      "slot": "children",
      "anchor": {
        "position": "append"
      },
      "node": {
        "id": "chip_matcha",
        "type": "chip_item",
        "label": "抹茶 +60mg",
        "icon": "leaf.fill",
        "action": {
          "action": "quick_add",
          "params": {
            "drink": "抹茶",
            "mg": "60",
            "size_ml": "300"
          }
        }
      }
    }
  ]
}"#
    };
}

/// Complete, minimal L3 `CreateIsland` JSON example embedded verbatim into [`SHAPER_SYSTEM_PROMPT`]
/// and verified by unit tests against Rust serde + Gates 1..=4.
pub const L3_CREATE_EXAMPLE_JSON: &str = l3_create_example_literal!();

/// Complete, minimal L1/L2 `Patch` JSON example embedded verbatim into [`SHAPER_SYSTEM_PROMPT`]
/// and verified by unit tests against Rust serde + Gates 1..=4.
pub const PATCH_EXAMPLE_JSON: &str = patch_example_literal!();

/// Stable, token-ratcheted system prompt shared across L1/L2 patching and L3 creation.
///
/// Design v2 §1.3.4 / §3.5: the budget is [`SHAPER_PROMPT_TOKEN_LIMIT`] (`estimate_tokens <=
/// 1_400`). Format drift (fences, `camelCase`, enum casing, quoted numbers, icon aliases) is
/// handled deterministically by [`crate::normalize`], so this prompt keeps only the intent and the
/// minimal IR contract. The full verified JSON examples remain available as
/// [`L3_CREATE_EXAMPLE_JSON`] / [`PATCH_EXAMPLE_JSON`] for tests and targeted heal examples.
pub const SHAPER_SYSTEM_PROMPT: &str = r#"你是 Holm Shaper,把需求转成合法 Holm IR v0.5 ShapeOutput JSON。只输出一个 JSON 对象(可包 ```json)。
kind: L1/L2={"kind":"patch","summary":"摘要","ops":[...]}; L3={"kind":"create_island","ir_version":"0.5","meta":{},"schema":{"entities":{}},"state":{},"queries":{},"views":{"home":{}},"actions":{}}。
边界: 仅超出离线沙箱(扫码/联网/邮件/音视频)时第1轮输出{"kind":"unsupported","reason":"原因","alternatives":[{"label":"替代","prompt":"诉求"}]}(≤3); 原生支持跨岛联动; 原语替代附"degradation_note":"≤160字"。
标识: 名匹配^[a-z][a-z0-9_]{1,47}$,node.id 岛内唯一。meta={island_id,name,description?,icon,accent,capabilities:["local_storage"]}; accent∈amber|emerald|indigo|blue|teal|cyan|mint|green|yellow|orange|red|pink|purple|brown|gray|neutral。icon 取 SF 白名单(plus.circle.fill,trash,pencil,checkmark.circle,star.fill,flame.fill,bolt.fill,calendar,clock,drop.fill,leaf,pills,book,tag,bell,gear,magnifyingglass,chart.bar,cup.and.saucer,mug,figure.run,dumbbell,list.bullet,doc.text,house等)。
schema entities.<e>.fields.<f>={field_type:text|number|timestamp|enum|bool,required,default?,min?,max?,enum_values?(enum必填),index_slot?:ts_1|num_1|text_1}; 新增 required 必给 default; 同实体 ts_1/num_1/text_1 各≤1。state.<k>={field_type,default}(时间戳{"timestamp_ms":数})。queries.<id>={entity,source_island_id?,filter?,group_by?,group_alias?,fill_empty_buckets?{kind:last_n_days,days,field},aggregate?{列:expr},compute?{列:expr},order_by?{expr,direction:asc|desc},limit?}; aggregate 只出 group_alias/聚合列; list 绑明细查询。
actions.<id>={confirm:null|{title,message?,confirm_label?,cancel_label?,destructive?},steps:[...]}禁裸数组。op: validate{condition,field_id?,message}; set_state{key,value}; branch{when,then,else_steps?}(else为else_steps); insert_record{entity,data:{f:expr}}(含无default必填); update_record{entity,record_id,data}; delete_record{entity,record_id}; navigate{view_id,presentation:push|sheet,params?}; navigate_island{target_island_id,view_id?,params?}; insert_cross_island_record{target_island_id,entity,data}; dispatch_island_action{target_island_id,action_id,args?}; dismiss; toast{message,tone?}; haptic{style}。
ViewNode 含 id,type; views 含 home; 嵌套≤12。
布局: page{title,subtitle?,desktop_layout?:single_column|two_column|split,toolbar?[n],children?}; section{title?,subtitle?,children?}; v_stack|h_stack{spacing?,alignment?:leading|center|trailing|top|bottom,children?}。
展示: metric_grid{columns?,children:[metric_card]}; metric_card{label,value,subtitle?,tone?}; chart{chart_type:bar|line|area|pie|horizontal_bar,data:"queries.<id>",x,y,title?,y_label?,threshold_line?:{value:数,label?,tone?},tone?}(pie忽略threshold_line); progress_bar{current:"数/expr",target:"正数/expr",label?,subtitle?,show_percentage?,tone?}(自动clamp); list{data,item_template:n,empty_state:{id,type:empty_state,title,icon?,action?},on_delete?}(禁套List); record_row{title,subtitle?,trailing?,badge?,tone?,progress?,on_tap?}; empty_state{title,icon?,subtitle?,action?,action_label?}; text{content,style?:headline|subheadline|body|caption|monospace,tone?}。
交互: action_chips{children:[chip_item]}; chip_item{label,action,icon?,active?,tone?}; button{label,action,icon?,style?:primary|secondary|destructive|plain,shortcut?,disabled?}; icon_button{icon,label,action,shortcut?,disabled?}; search_bar{state_key,placeholder?}; segmented_control{state_key(text|enum,default∈options.value),label?,options:[{value,label,icon?}](2~6,value唯一)}; form{entity,mode:create|edit,submit_action,record_id?,submit_label?,children:[field_input]}(create含无default必填); field_input{field,label,placeholder?}。ActionBinding={action,params?:{k:"expr/{{t}}"}}; 子页用params.record_id时navigate须传。
expr: round,floor,ceil,abs,pow,min,max,clamp; sum,avg,count,streak(聚合/compute); now,is_today,hours_since,days_since,day,year,month,in_month,format_month; coalesce,len,contains,lower,concat。串用单引号; 跨查询仅GroupContext无环。
props_patch 禁改 id/type/children/toolbar/item_template/empty_state; 增删移用 ui.insert_node/move_node/remove_node/replace_node。op: ui.insert_node{view_id,parent_id,slot:children|toolbar,anchor:{position:prepend|append|before|after,sibling_id?},node}; ui.update_node{view_id,node_id,props_patch}; ui.move_node; ui.replace_node; ui.remove_node{view_id,node_id}; schema.add_entity|add_field|deprecate_field; state.upsert|remove; query.upsert|remove; action.upsert|remove; meta.update; theme.update。禁输出真实记录值; 清空或删实体查询页被闸门拦截。"#;

/// Ancestor breadcrumb summary kept in pruned L1 context so the model knows parent and sibling IDs without full unrelated subtrees.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AncestorStub {
    pub id: String,
    pub node_type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub toolbar_ids: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children_ids: Vec<String>,
}

/// Token-lean structural projection of an [`ActionDef`] carried by the L1 pruned context.
///
/// L1 point-to-edit prompts mutate one node subtree. The target subtree already contains every
/// action *binding* (`action` id + params), and patches are applied on top of the full head IR,
/// so untouched actions are preserved verbatim by the patch engine. The full action body —
/// especially user-facing confirm/toast copy — dominates the `l1_context_tokens <= 1_000` budget
/// but is not needed to emit a node-scoped patch. This brief keeps the step outline and every
/// structural reference (`op` / `entity` / `view_id` / `key` / `when` / `data` / branch shape)
/// while stripping prose. L2 uses [`PackedIrContext::FullL2`], which retains complete
/// [`ActionDef`]s.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActionBrief {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirm_destructive: Option<bool>,
    pub steps: Vec<serde_json::Value>,
}

/// Strictly pruned L1 IR context containing only the target subtree, its ancestor chain,
/// referenced queries/actions/state, and the full `SchemaSpec`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PrunedIrContext {
    pub ir_version: String,
    pub meta: IslandMeta,
    pub target_view_id: String,
    pub selected_ir_node_id: String,
    pub ancestor_path: Vec<AncestorStub>,
    pub target_subtree: ViewNode,
    pub schema: SchemaSpec,
    pub state: BTreeMap<String, StateFieldSpec>,
    pub queries: BTreeMap<String, QuerySpec>,
    pub actions: BTreeMap<String, ActionBrief>,
}

/// Full context payload serialized into `user_prompt` for PatchIsland mode.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "context_level", rename_all = "snake_case")]
pub enum PackedIrContext {
    PrunedL1(Box<PrunedIrContext>),
    FullL2(Box<IslandIr>),
}

/// Prompt context envelope containing zero real user records (only ≤ 3 local synthetic samples).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PromptPayload {
    pub instruction: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub previous_instructions: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ir_context: Option<PackedIrContext>,
    pub synthetic_samples: BTreeMap<String, Vec<BTreeMap<String, HolmValue>>>,
}

/// Builds the privacy-safe [`PackedIrContext`] for `PatchIsland` mode (L1 pruned or L2 full).
///
/// This is split out of [`build_patch_user_prompt`] so the Shaper session can persist the exact
/// serialized context byte size for per-attempt traces (P1-5).
pub fn build_patch_ir_context(
    base_ir: &IslandIr,
    selected_ir_node_id: Option<&str>,
) -> Result<PackedIrContext, BridgeError> {
    Ok(match selected_ir_node_id {
        Some(node_id) => {
            let pruned = prune_ir_for_node(base_ir, node_id)?;
            PackedIrContext::PrunedL1(Box::new(pruned))
        }
        None => PackedIrContext::FullL2(Box::new(base_ir.clone())),
    })
}

/// Builds the privacy-safe `user_prompt` for `PatchIsland` mode (L1 pruned or L2 full).
pub fn build_patch_user_prompt(
    base_ir: &IslandIr,
    selected_ir_node_id: Option<&str>,
    instruction: &str,
) -> Result<String, BridgeError> {
    let ir_context = build_patch_ir_context(base_ir, selected_ir_node_id)?;

    let synthetic_samples = generate_synthetic_samples(&base_ir.schema);
    let payload = PromptPayload {
        instruction: instruction.to_string(),
        previous_instructions: Vec::new(),
        ir_context: Some(ir_context),
        synthetic_samples,
    };

    // Compact JSON keeps the deterministic local token estimate (and real prompt tokens) well
    // under the L1 budget; the normalize layer tolerates any formatting drift on the way back.
    let json = serde_json::to_string(&payload)?;
    let theme_hint = if theme_normalize::wants_theme_change(instruction) {
        format!("\n\n{}", theme_normalize::THEME_SELECTION_GUIDE)
    } else {
        String::new()
    };
    let creative_hint = if wants_creative_primitives(instruction) {
        format!("\n\n{CREATIVE_PRIMITIVES_GUIDE}")
    } else {
        String::new()
    };
    let v050_hint = v050_primitives_guide_for(instruction);
    let v050_suffix = if v050_hint.is_empty() {
        String::new()
    } else {
        format!("\n\n{v050_hint}")
    };
    let mut prompt = format!(
        "请根据以下脱敏后的岛屿上下文与合成示例数据（非真实用户记录），输出一个合法的 `ShapeOutput` (`kind: \"patch\"`) JSON：\n\n```json\n{json}\n```{v050_suffix}{theme_hint}{creative_hint}"
    );
    // Keep worst-case stacked hints within the L1 budget (reserve 200 tokens for Shaper Memory).
    // Apply only for pruned L1 prompts; L2 full-IR prompts carry the entire IR context.
    if selected_ir_node_id.is_some() {
        let l1_prompt_cap = TOTAL_L1_INPUT_WITH_MEMORY_TOKENS_MAX
            - estimate_tokens(SHAPER_SYSTEM_PROMPT)
            - SHAPER_MEMORY_TOKEN_LIMIT;
        if estimate_tokens(&prompt) > l1_prompt_cap && !creative_hint.is_empty() {
            prompt = format!(
                "请根据以下脱敏后的岛屿上下文与合成示例数据（非真实用户记录），输出一个合法的 `ShapeOutput` (`kind: \"patch\"`) JSON：\n\n```json\n{json}\n```{v050_suffix}{theme_hint}"
            );
        }
        if estimate_tokens(&prompt) > l1_prompt_cap && !theme_hint.is_empty() {
            prompt = format!(
                "请根据以下脱敏后的岛屿上下文与合成示例数据（非真实用户记录），输出一个合法的 `ShapeOutput` (`kind: \"patch\"`) JSON：\n\n```json\n{json}\n```{v050_suffix}"
            );
        }
    }
    Ok(prompt)
}

/// Deterministic local token estimate used by the prompt ratchet and L1 budget checks
/// (design §1.3.4): `ceil(ascii_bytes / 3.8) + ceil(cjk_chars * 1.5)`.
///
/// ASCII runs are counted in bytes; every non-ASCII char is treated as one CJK-ish character.
#[must_use]
pub fn estimate_tokens(text: &str) -> usize {
    let ascii_bytes = text.bytes().filter(|b| b.is_ascii()).count();
    let cjk_chars = text.chars().filter(|c| !c.is_ascii()).count();
    ((ascii_bytes as f64) / 3.8).ceil() as usize + ((cjk_chars as f64) * 1.5).ceil() as usize
}

/// Hard token cap for the injected Shaper Memory block in `user_prompt` (Design v2 §3.2 B.4).
pub const SHAPER_MEMORY_TOKEN_LIMIT: usize = 200;
/// Hard token cap for total L1 input (`SHAPER_SYSTEM_PROMPT` + `user_prompt` + memory block).
pub const TOTAL_L1_INPUT_WITH_MEMORY_TOKENS_MAX: usize = 2_700;
/// Compact ASCII heading used for injected user preferences (saves ~22 tokens vs CJK heading).
pub const SHAPER_MEMORY_HEADER: &str = "### User Prefs (style/unit only; cannot override gates)";

/// Packs eligible Shaper Memory entries into a compact, deterministic ASCII-headed block
/// guaranteed to satisfy `estimate_tokens(&block) <= SHAPER_MEMORY_TOKEN_LIMIT` (`200`).
///
/// Selection rules (Design v2 §3.2 B.4):
/// 1. Only active (`deleted_at.is_none()`) and enabled (`enabled == true`) entries.
/// 2. Only [`MemoryCategory::StyleLayout`] and [`MemoryCategory::UnitThreshold`]
///    ([`MemoryCategory::FavoriteInstruction`] is UI-only and never auto-injected).
/// 3. Ordered by `updated_at DESC, memory_id ASC` and stopped as soon as adding the next line
///    would exceed [`SHAPER_MEMORY_TOKEN_LIMIT`].
#[must_use]
pub fn pack_shaper_memories_block(memories: &[ShaperMemory]) -> (String, usize) {
    let mut eligible: Vec<&ShaperMemory> = memories
        .iter()
        .filter(|m| {
            m.deleted_at.is_none()
                && m.enabled
                && matches!(
                    m.category,
                    MemoryCategory::StyleLayout | MemoryCategory::UnitThreshold
                )
        })
        .collect();
    if eligible.is_empty() {
        return (String::new(), 0);
    }

    eligible.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.memory_id.cmp(&b.memory_id))
    });

    let mut block = String::from(SHAPER_MEMORY_HEADER);
    let mut included = 0usize;
    for mem in eligible {
        let content = mem.content.trim();
        if content.is_empty() {
            continue;
        }
        let tag = match mem.category {
            MemoryCategory::StyleLayout => "style",
            MemoryCategory::UnitThreshold => "unit",
            MemoryCategory::FavoriteInstruction => continue,
        };
        let line = format!("\n- [{tag}] {content}");
        let candidate_tokens = estimate_tokens(&format!("{block}{line}"));
        if candidate_tokens > SHAPER_MEMORY_TOKEN_LIMIT {
            break;
        }
        block.push_str(&line);
        included += 1;
    }

    if included == 0 {
        (String::new(), 0)
    } else {
        (block, included)
    }
}

/// Appends the token-bounded Shaper Memory block to a `user_prompt` without touching
/// [`SHAPER_SYSTEM_PROMPT`]. Returns `(prompt_with_memory, included_memory_count)`.
#[must_use]
pub fn append_memories_to_user_prompt(
    user_prompt: &str,
    memories: &[ShaperMemory],
) -> (String, usize) {
    let (block, count) = pack_shaper_memories_block(memories);
    if count == 0 {
        (user_prompt.to_string(), 0)
    } else {
        (format!("{user_prompt}\n\n{block}"), count)
    }
}

/// Hard token cap for the injected read-only catalog of other islands in `user_prompt`.
pub const OTHER_ISLANDS_CATALOG_TOKEN_LIMIT: usize = 240;
/// Maximum number of other islands summarized in the cross-island catalog block.
pub const MAX_OTHER_ISLANDS_IN_CATALOG: usize = 8;
/// Maximum number of entities summarized per island in the cross-island catalog block.
pub const MAX_ENTITIES_PER_CATALOG_ISLAND: usize = 3;
/// Maximum number of core field names listed per entity in the cross-island catalog block.
pub const MAX_FIELDS_PER_CATALOG_ENTITY: usize = 6;
/// Compact ASCII heading for the read-only cross-island catalog (schema only; never records).
pub const OTHER_ISLANDS_CATALOG_HEADER: &str = "### Other Islands (read-only schema; no records)";
/// Compact 2-line syntax hint for cross-island queries and actions (injected in `user_prompt` only).
pub const CROSS_ISLAND_SYNTAX_HINT: &str =
    "Cross-island syntax:\n\
     - read query: {\"source_island_id\":\"<id>\",\"entity\":\"<e>\"}\n\
     - action: {\"op\":\"navigate_island\",\"target_island_id\":\"<id>\",\"view_id\":\"home\"} | {\"op\":\"insert_cross_island_record\",\"target_island_id\":\"<id>\",\"entity\":\"<e>\",\"data\":{...}} | {\"op\":\"dispatch_island_action\",\"target_island_id\":\"<id>\",\"action_id\":\"<act>\"}";

/// Schema-only summary of another island in the same local database (ZERO record values).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtherIslandCatalogEntry {
    pub island_id: String,
    pub name: String,
    pub entities: Vec<(String, Vec<String>)>,
}

/// Collects a compact schema-only catalog of other active islands from `storage`.
///
/// Strictly reads `list_islands()` and each island's head revision IR schema — NEVER touches
/// the `records` table or any user data values.
pub fn collect_other_islands_catalog(
    storage: &HolmStorage,
    exclude_island_id: Option<&str>,
) -> Result<Vec<OtherIslandCatalogEntry>, BridgeError> {
    let mut rows = storage.list_islands()?;
    rows.sort_by(|a, b| {
        b.updated_at
            .cmp(&a.updated_at)
            .then_with(|| a.island_id.cmp(&b.island_id))
    });

    let mut entries = Vec::new();
    for row in rows {
        if row.archived_at.is_some() {
            continue;
        }
        if exclude_island_id == Some(row.island_id.as_str()) {
            continue;
        }
        if entries.len() >= MAX_OTHER_ISLANDS_IN_CATALOG {
            break;
        }
        let Ok(head) = storage.get_head_revision(&row.island_id) else {
            continue;
        };
        let Ok(ir) = serde_json::from_str::<IslandIr>(&head.ir_json) else {
            continue;
        };
        let mut entities: Vec<(String, Vec<String>)> = ir
            .schema
            .entities
            .iter()
            .take(MAX_ENTITIES_PER_CATALOG_ISLAND)
            .map(|(entity_name, spec)| {
                let fields: Vec<String> = spec
                    .fields
                    .keys()
                    .take(MAX_FIELDS_PER_CATALOG_ENTITY)
                    .cloned()
                    .collect();
                (entity_name.clone(), fields)
            })
            .collect();
        entities.sort_by(|a, b| a.0.cmp(&b.0));

        entries.push(OtherIslandCatalogEntry {
            island_id: row.island_id,
            name: row.name,
            entities,
        });
    }

    Ok(entries)
}

/// Returns `true` when `instruction` expresses cross-island intent or mentions another island.
#[must_use]
pub fn wants_cross_island(instruction: &str, other_islands: &[OtherIslandCatalogEntry]) -> bool {
    let lower = instruction.to_lowercase();
    let keywords = [
        "跨岛",
        "联动",
        "其他小岛",
        "其他岛",
        "另一座",
        "另一个岛",
        "所有小岛",
        "今日总览",
        "总览",
        "cross-island",
        "cross island",
        "other island",
        "archipelago",
        "source_island_id",
        "navigate_island",
        "insert_cross_island_record",
        "dispatch_island_action",
    ];
    if keywords.iter().any(|kw| lower.contains(kw)) {
        return true;
    }
    other_islands.iter().any(|entry| {
        let name = entry.name.trim().to_lowercase();
        let id = entry.island_id.trim().to_lowercase();
        (!id.is_empty() && lower.contains(&id)) || (!name.is_empty() && lower.contains(&name))
    })
}

/// Explicit no-mirror / real-source guide appended to cross-island overview prompts (Item120 N6).
///
/// This is static intent guidance: it contains no record values. It is appended verbatim at
/// `begin_shape` and re-appended on every `refine_shape` so the constraint survives refine rounds;
/// self-heal prompts embed the full original active prompt and therefore carry it as well.
pub const CROSS_ISLAND_OVERVIEW_GUIDE: &str = "跨岛总览/汇总实现约束（必须遵守）：\n\
1. 只能读取上方 Other Islands catalog 中真实存在的小岛：每条跨岛查询都必须带 \
\"source_island_id\"，其值逐字使用 catalog 里的真实 island_id；\"entity\" 必须是该岛 catalog \
列出的真实实体名，字段名也必须真实。\n\
2. 严禁在本岛 schema 新建本地镜像实体（local mirror entities，例如 ledger_tx/mirror_*），严禁写入 \
镜像记录（mirror records）来伪造总览；所有汇总数字必须来自源小岛查询的真实结果。\n\
3. 跨岛明细 List 的行字段必须先在该 query 的 \"compute\" 中逐列投影（例如 \
\"compute\":{\"title\":\"title\",\"category\":\"category\",\"amount\":\"amount\"}，列名与源字段同名），\
否则 Gate 2 无法识别 item_template 里的 {{title}}/{{amount}} 等行字段；聚合指标可直接用 \
\"aggregate\"（如 sum(amount)）。\n\
4. 需求含跳转/入口/快捷方式时，动作必须是 \
{\"op\":\"navigate_island\",\"target_island_id\":\"<catalog 中的真实 island_id>\",\"view_id\":\"home\"}，\
target 不得指向本岛。\n\
5. 只读总览不需要任何写授权：禁止 insert_cross_island_record / insert_record 造数，不得编造 \
记录值；页面不得用空态冒充源岛无数据。";

/// Narrow classifier for the Item120 deterministic N6 guard: overview/summary-class create
/// instructions. Matches the fixed design tokens `跨岛总览/跨岛汇总/overview/summary/今日总览`.
#[must_use]
pub fn wants_cross_island_overview(instruction: &str) -> bool {
    let lower = instruction.to_lowercase();
    ["跨岛总览", "跨岛汇总", "今日总览", "overview", "summary"]
        .iter()
        .any(|kw| lower.contains(kw))
}

/// Navigation-intent classifier for the optional Item120 N6 navigation requirement.
/// Matches the fixed design tokens `跳转|入口|快捷|button|jump|link`.
#[must_use]
pub fn wants_cross_island_navigation(instruction: &str) -> bool {
    let lower = instruction.to_lowercase();
    ["跳转", "入口", "快捷", "button", "jump", "link"]
        .iter()
        .any(|kw| lower.contains(kw))
}

/// Packs schema-only summaries of other islands into a compact block guaranteed to stay within
/// [`OTHER_ISLANDS_CATALOG_TOKEN_LIMIT`] tokens.
#[must_use]
pub fn pack_other_islands_catalog_block(
    entries: &[OtherIslandCatalogEntry],
    include_syntax_hint: bool,
) -> (String, usize) {
    if entries.is_empty() {
        return (String::new(), 0);
    }

    let mut block = String::from(OTHER_ISLANDS_CATALOG_HEADER);
    let hint_suffix = if include_syntax_hint {
        format!("\n{CROSS_ISLAND_SYNTAX_HINT}")
    } else {
        String::new()
    };

    let mut included = 0usize;
    for entry in entries {
        let entity_desc = if entry.entities.is_empty() {
            "none".to_string()
        } else {
            entry
                .entities
                .iter()
                .map(|(ename, fields)| {
                    if fields.is_empty() {
                        ename.clone()
                    } else {
                        format!("{ename}({})", fields.join(","))
                    }
                })
                .collect::<Vec<_>>()
                .join("; ")
        };
        let safe_name = entry
            .name
            .replace(['\r', '\n'], " ")
            .replace('"', "'")
            .trim()
            .to_string();
        let line = format!(
            "\n- id={} name=\"{}\" entities={}",
            entry.island_id, safe_name, entity_desc
        );
        let candidate = format!("{block}{line}{hint_suffix}");
        if estimate_tokens(&candidate) > OTHER_ISLANDS_CATALOG_TOKEN_LIMIT {
            break;
        }
        block.push_str(&line);
        included += 1;
    }

    if included == 0 {
        // Still try returning at least the syntax hint if caller explicitly asked for cross-island work.
        if include_syntax_hint {
            let minimal = format!("{OTHER_ISLANDS_CATALOG_HEADER}{hint_suffix}");
            if estimate_tokens(&minimal) <= OTHER_ISLANDS_CATALOG_TOKEN_LIMIT {
                return (minimal, 0);
            }
        }
        return (String::new(), 0);
    }

    if include_syntax_hint {
        block.push_str(&hint_suffix);
    }
    (block, included)
}

/// Appends the read-only other-islands catalog block to a `user_prompt` without touching
/// [`SHAPER_SYSTEM_PROMPT`].
#[must_use]
pub fn append_other_islands_to_user_prompt(user_prompt: &str, catalog_block: &str) -> String {
    if catalog_block.is_empty() {
        user_prompt.to_string()
    } else {
        format!("{user_prompt}\n\n{catalog_block}")
    }
}

/// Committed ratchet baseline for [`SHAPER_SYSTEM_PROMPT`] (design §1.3.4 / P0-1).
///
/// The system prompt token estimate must never exceed this constant unless the baseline itself is
/// deliberately lowered with deletion evidence. The hard budget is [`SHAPER_PROMPT_TOKEN_LIMIT`]
/// (`<= 1_400`); the ratchet baseline records the WS-A post-extension value.
pub const SHAPER_PROMPT_TOKEN_LIMIT: usize = 1_400;
/// WS-A v2 compressed baseline measured with [`estimate_tokens`] (3 primitive docs included,
/// format narratives and embedded full examples moved to the Rust normalize layer / constants).
pub const SHAPER_PROMPT_TOKEN_BASELINE: usize = 1_385;

/// Builds the privacy-safe `user_prompt` for follow-up refinement rounds (`k >= 1`)
/// on the current validated candidate IR.
///
/// Uses L1 subtree pruning when `selected_ir_node_id` still exists in `current_candidate_ir`,
/// falling back gracefully to `FullL2` if an earlier round renamed or removed that node.
pub fn build_refine_user_prompt(
    current_candidate_ir: &IslandIr,
    selected_ir_node_id: Option<&str>,
    instruction_history: &[String],
    follow_up_instruction: &str,
) -> Result<String, BridgeError> {
    let ir_context = match selected_ir_node_id {
        Some(node_id) => match prune_ir_for_node(current_candidate_ir, node_id) {
            Ok(pruned) => PackedIrContext::PrunedL1(Box::new(pruned)),
            Err(BridgeError::TargetNodeNotFound { .. }) => {
                PackedIrContext::FullL2(Box::new(current_candidate_ir.clone()))
            }
            Err(err) => return Err(err),
        },
        None => PackedIrContext::FullL2(Box::new(current_candidate_ir.clone())),
    };

    let synthetic_samples = generate_synthetic_samples(&current_candidate_ir.schema);
    let payload = PromptPayload {
        instruction: follow_up_instruction.to_string(),
        previous_instructions: instruction_history.to_vec(),
        ir_context: Some(ir_context),
        synthetic_samples,
    };

    let json = serde_json::to_string(&payload)?;
    let theme_hint = if theme_normalize::wants_theme_change(follow_up_instruction) {
        format!("\n\n{}", theme_normalize::THEME_SELECTION_GUIDE)
    } else {
        String::new()
    };
    let creative_hint = if wants_creative_primitives(follow_up_instruction) {
        format!("\n\n{CREATIVE_PRIMITIVES_GUIDE}")
    } else {
        String::new()
    };
    Ok(format!(
        "请基于当前预览版 IR 上下文与前序指令历史，叠加完成本轮追问微调需求，并输出一个合法的 `ShapeOutput` (`kind: \"patch\"`) JSON（切勿包含真实用户记录）：\n\n```json\n{json}\n```{theme_hint}{creative_hint}"
    ))
}

/// Compact on-demand schema guide for the 9 v0.4.0 creative primitives (strictly <= 180 tokens).
/// Only appended to user prompts when matching keywords appear; never touches `SHAPER_SYSTEM_PROMPT`.
pub const CREATIVE_PRIMITIVES_GUIDE: &str = "原语(title/label传{{f}}):\n\
- heatmap_grid: data,date_field,value_field?,days?,on_day_tap?\n\
- live_timer: mode(countdown|stopwatch),default_seconds,preset_seconds?,on_complete?\n\
- timeline: data,date_field,title,subtitle?,media_field?,on_tap?\n\
- cover_shelf: data,title,cover_field?,columns(2..5)?,on_tap?\n\
- kanban_board: data,group_field(enum),title,on_move\n\
- quadrant_board: data,x_field,y_field,label,quadrant_labels[4]?\n\
- stamp_grid: data,date_field,target_count(1..366)?,on_stamp?\n\
- random_picker: options[]|data+label_field,style(wheel|blind_box)?,on_pick?\n\
- media_gallery: data,media_field,caption?,columns(2..4)?,on_add?";

/// Returns `true` when the user prompt requests one of the 9 v0.4.0 creative interactive primitives.
#[must_use]
pub fn wants_creative_primitives(instruction: &str) -> bool {
    let lower = instruction.to_ascii_lowercase();
    const KEYWORDS: &[&str] = &[
        "热力图",
        "像素年历",
        "像素格",
        "番茄",
        "计时",
        "倒计时",
        "秒表",
        "专注时钟",
        "时间轴",
        "书架",
        "黑胶",
        "唱片",
        "封面墙",
        "看板",
        "泳道",
        "四象限",
        "象限",
        "印章",
        "盖章",
        "打卡墙",
        "抽签",
        "转盘",
        "盲盒",
        "照片",
        "相册",
        "画廊",
        "heatmap",
        "pixel",
        "pomodoro",
        "timer",
        "stopwatch",
        "countdown",
        "timeline",
        "shelf",
        "vinyl",
        "cover_shelf",
        "kanban",
        "swimlane",
        "quadrant",
        "stamp",
        "picker",
        "wheel",
        "blind box",
        "blind_box",
        "photo",
        "gallery",
        "album",
        "media_gallery",
    ];
    KEYWORDS.iter().any(|kw| lower.contains(kw))
}

/// Fine-grained per-primitive schema hint for `ImagePinboard` (~42 est tokens).
pub const V050_GUIDE_IMAGE_PINBOARD: &str =
    "- image_pinboard: data,x_field,y_field,label,base_media_field?,base_attachment_id?,note_field?,tone_field?,title?,on_pin_tap?,on_pin_add?";
/// Fine-grained per-primitive schema hint for `Filmstrip` (~34 est tokens).
pub const V050_GUIDE_FILMSTRIP: &str =
    "- filmstrip: data,media_field,date_field,caption?,title?,tone?,on_tap?";
/// Fine-grained per-primitive schema hint for `CompareSlider` (~44 est tokens).
pub const V050_GUIDE_COMPARE_SLIDER: &str =
    "- compare_slider: data?,media_field?,before_media_field?,after_media_field?,before_label?,after_label?,date_field?,title?,allow_export_card?";
/// Fine-grained per-primitive schema hint for `TactileDial` (~36 est tokens).
pub const V050_GUIDE_TACTILE_DIAL: &str =
    "- tactile_dial: label,min,max,step,field?|state_key?,unit?,tone?,on_change?";

/// Returns a compact, on-demand v0.5.0 primitive schema guide containing ONLY the primitives
/// matched by `instruction` (each 30–50 est tokens; all four combined <= 180 est tokens).
#[must_use]
pub fn v050_primitives_guide_for(instruction: &str) -> String {
    let lower = instruction.to_ascii_lowercase();
    let mut lines: Vec<&'static str> = Vec::new();

    if [
        "pinboard",
        "image_pinboard",
        "图钉",
        "热区",
        "打点",
        "标注板",
        "平面图",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        lines.push(V050_GUIDE_IMAGE_PINBOARD);
    }
    if ["filmstrip", "胶片", "胶卷", "照片条", "时间胶片"]
        .iter()
        .any(|kw| lower.contains(kw))
    {
        lines.push(V050_GUIDE_FILMSTRIP);
    }
    if [
        "compare_slider",
        "compare",
        "对比滑块",
        "前后对比",
        "卷帘对比",
    ]
    .iter()
    .any(|kw| lower.contains(kw))
    {
        lines.push(V050_GUIDE_COMPARE_SLIDER);
    }
    if ["tactile_dial", "dial", "旋钮", "刻度", "滚轮"]
        .iter()
        .any(|kw| lower.contains(kw))
    {
        lines.push(V050_GUIDE_TACTILE_DIAL);
    }

    if lines.is_empty() {
        String::new()
    } else {
        format!("v0.5原语:\n{}", lines.join("\n"))
    }
}

/// Builds the `user_prompt` for `CreateIsland` mode (L3).
pub fn build_create_user_prompt(instruction: &str) -> String {
    let theme_guide = theme_normalize::THEME_SELECTION_GUIDE;
    let creative_hint = if wants_creative_primitives(instruction) {
        format!("\n7. {CREATIVE_PRIMITIVES_GUIDE}")
    } else {
        String::new()
    };
    format!(
        "请根据以下需求从零构建一个完整的 Holm 岛屿 IR v0.5，并输出合法的 `ShapeOutput` (`kind: \"create_island\"`) JSON：\n\n用户需求：{instruction}\n\n要求：\n1. 必须包含 `views.home`，且所有 `ViewNode.id` 全局唯一。\n2. `List` 必须提供非空 `empty_state`，且禁止 `List` 嵌套 `List`。\n3. `Form(create)` 必须覆盖实体所有无 `default` 的必填字段。\n4. 所有表达式与模板必须符合 `holm-expr` 白名单并在 Gate 1~4 一次通过；月份过滤请使用双参数 `in_month(ts, month_offset)`（`month_offset` 为整数偏移，如 `0` 本月、`-1` 上月）。\n5. 动作表达式命名空间硬契约：Form 提交动作读取表单输入**必须**写 `form.<field>`（禁止裸字段名 `title`/`pages`/`amount`）；带参动作读取入参**必须**写 `args.<param>`（如 `args.record_id`）；状态读取**必须**写 `state.<key>`。\n6. {theme_guide}{creative_hint}"
    )
}

/// Extracts only the target node subtree, its ancestor path, referenced queries/actions/state,
/// and the complete `SchemaSpec` for L1 scoped modifications.
pub fn prune_ir_for_node(
    ir: &IslandIr,
    selected_ir_node_id: &str,
) -> Result<PrunedIrContext, BridgeError> {
    let mut found: Option<(&str, Vec<AncestorStub>, ViewNode)> = None;
    for (view_id, root) in &ir.views {
        let mut ancestors = Vec::new();
        if let Some(target) = find_with_ancestors(root, selected_ir_node_id, &mut ancestors) {
            found = Some((view_id.as_str(), ancestors, target.clone()));
            break;
        }
    }

    let Some((target_view_id, ancestor_path, target_subtree)) = found else {
        return Err(BridgeError::TargetNodeNotFound {
            island_id: ir.meta.island_id.clone(),
            node_id: selected_ir_node_id.to_string(),
        });
    };

    let mut ref_queries = BTreeSet::new();
    let mut ref_actions = BTreeSet::new();
    let mut ref_state = BTreeSet::new();

    collect_node_refs(
        &target_subtree,
        &mut ref_queries,
        &mut ref_actions,
        &mut ref_state,
    );

    // Collect actions and any queries/state they reference. The L1 context carries only a
    // token-lean structural brief of each action (full bodies remain in the head IR and in L2).
    let mut actions = BTreeMap::new();
    for aid in &ref_actions {
        if let Some(def) = ir.actions.get(aid) {
            collect_action_refs(def, &mut ref_queries, &mut ref_state);
            actions.insert(aid.clone(), action_brief(def));
        }
    }

    // Transitively resolve cross-query references (`queries.<other>.<col>`).
    let mut queries = BTreeMap::new();
    let mut queue: Vec<String> = ref_queries.iter().cloned().collect();
    let mut visited_queries = BTreeSet::new();
    while let Some(qid) = queue.pop() {
        if !visited_queries.insert(qid.clone()) {
            continue;
        }
        if let Some(qspec) = ir.queries.get(&qid) {
            let mut sub_queries = BTreeSet::new();
            collect_query_refs(qspec, &mut sub_queries, &mut ref_state);
            for sub in sub_queries {
                if !visited_queries.contains(&sub) {
                    queue.push(sub);
                }
            }
            queries.insert(qid, qspec.clone());
        }
    }

    let mut state = BTreeMap::new();
    for key in &ref_state {
        if let Some(spec) = ir.state.get(key) {
            state.insert(key.clone(), spec.clone());
        }
    }

    Ok(PrunedIrContext {
        ir_version: ir.ir_version.clone(),
        meta: ir.meta.clone(),
        target_view_id: target_view_id.to_string(),
        selected_ir_node_id: selected_ir_node_id.to_string(),
        ancestor_path,
        target_subtree,
        schema: ir.schema.clone(),
        state,
        queries,
        actions,
    })
}

fn find_with_ancestors<'a>(
    node: &'a ViewNode,
    target_id: &str,
    ancestors: &mut Vec<AncestorStub>,
) -> Option<&'a ViewNode> {
    if node.id == target_id {
        return Some(node);
    }

    let stub = AncestorStub {
        id: node.id.clone(),
        node_type: node.kind.type_name().to_string(),
        label: node.display_label().map(str::to_owned),
        toolbar_ids: match &node.kind {
            ViewNodeKind::Page { toolbar, .. } => toolbar.iter().map(|n| n.id.clone()).collect(),
            _ => Vec::new(),
        },
        children_ids: node
            .all_child_nodes()
            .into_iter()
            .filter_map(|(slot, c)| {
                if matches!(slot, holm_ir::ContainerSlot::Children) {
                    Some(c.id.clone())
                } else {
                    None
                }
            })
            .collect(),
    };

    ancestors.push(stub);
    for (_, child) in node.all_child_nodes() {
        if let Some(found) = find_with_ancestors(child, target_id, ancestors) {
            return Some(found);
        }
    }
    ancestors.pop();
    None
}

fn collect_node_refs(
    node: &ViewNode,
    queries: &mut BTreeSet<String>,
    actions: &mut BTreeSet<String>,
    state: &mut BTreeSet<String>,
) {
    if let Ok(json_str) = serde_json::to_string(node) {
        extract_prefixed_identifiers(&json_str, "queries.", queries);
        extract_prefixed_identifiers(&json_str, "state.", state);
    }

    let insert_query_ref = |data: &str, out: &mut BTreeSet<String>| {
        if let Some(qid) = data.trim().strip_prefix("queries.") {
            if let Some(head) = qid.split('.').next() {
                if !head.is_empty() {
                    out.insert(head.to_string());
                }
            }
        }
    };

    match &node.kind {
        ViewNodeKind::Chart { data, .. }
        | ViewNodeKind::List { data, .. }
        | ViewNodeKind::HeatmapGrid { data, .. }
        | ViewNodeKind::Timeline { data, .. }
        | ViewNodeKind::CoverShelf { data, .. }
        | ViewNodeKind::KanbanBoard { data, .. }
        | ViewNodeKind::QuadrantBoard { data, .. }
        | ViewNodeKind::StampGrid { data, .. }
        | ViewNodeKind::MediaGallery { data, .. }
        | ViewNodeKind::ImagePinboard { data, .. }
        | ViewNodeKind::Filmstrip { data, .. }
        | ViewNodeKind::VisualPlot { data, .. }
        | ViewNodeKind::PebbleJar { data, .. } => {
            insert_query_ref(data, queries);
        }
        ViewNodeKind::RandomPicker {
            data: Some(data), ..
        }
        | ViewNodeKind::CompareSlider {
            data: Some(data), ..
        }
        | ViewNodeKind::LayoutFrame {
            data: Some(data), ..
        }
        | ViewNodeKind::CreativeCanvas {
            data: Some(data), ..
        } => {
            insert_query_ref(data, queries);
        }
        _ => {}
    }

    match &node.kind {
        ViewNodeKind::RecordRow {
            on_tap: Some(binding),
            ..
        }
        | ViewNodeKind::EmptyState {
            action: Some(binding),
            ..
        }
        | ViewNodeKind::HeatmapGrid {
            on_day_tap: Some(binding),
            ..
        }
        | ViewNodeKind::LiveTimer {
            on_complete: Some(binding),
            ..
        }
        | ViewNodeKind::Timeline {
            on_tap: Some(binding),
            ..
        }
        | ViewNodeKind::CoverShelf {
            on_tap: Some(binding),
            ..
        }
        | ViewNodeKind::QuadrantBoard {
            on_tap: Some(binding),
            ..
        }
        | ViewNodeKind::StampGrid {
            on_stamp: Some(binding),
            ..
        }
        | ViewNodeKind::RandomPicker {
            on_pick: Some(binding),
            ..
        }
        | ViewNodeKind::List {
            on_delete: Some(binding),
            ..
        } => {
            actions.insert(binding.action.clone());
        }
        ViewNodeKind::KanbanBoard {
            on_move, on_tap, ..
        } => {
            actions.insert(on_move.action.clone());
            if let Some(binding) = on_tap {
                actions.insert(binding.action.clone());
            }
        }
        ViewNodeKind::MediaGallery { on_tap, on_add, .. } => {
            if let Some(binding) = on_tap {
                actions.insert(binding.action.clone());
            }
            if let Some(binding) = on_add {
                actions.insert(binding.action.clone());
            }
        }
        ViewNodeKind::ImagePinboard {
            on_pin_tap,
            on_pin_add,
            ..
        } => {
            if let Some(binding) = on_pin_tap {
                actions.insert(binding.action.clone());
            }
            if let Some(binding) = on_pin_add {
                actions.insert(binding.action.clone());
            }
        }
        ViewNodeKind::Filmstrip {
            on_tap: Some(binding),
            ..
        }
        | ViewNodeKind::TactileDial {
            on_change: Some(binding),
            ..
        }
        | ViewNodeKind::VisualPlot {
            on_select: Some(binding),
            ..
        }
        | ViewNodeKind::PebbleJar {
            on_pebble_tap: Some(binding),
            ..
        } => {
            actions.insert(binding.action.clone());
        }
        ViewNodeKind::CreativeCanvas {
            on_save_sketch,
            on_move_item,
            ..
        } => {
            if let Some(binding) = on_save_sketch {
                actions.insert(binding.action.clone());
            }
            if let Some(binding) = on_move_item {
                actions.insert(binding.action.clone());
            }
        }
        ViewNodeKind::LayoutFrame {
            state_key: Some(k), ..
        } => {
            state.insert(k.clone());
        }
        ViewNodeKind::TactileDial {
            state_key: Some(k), ..
        } => {
            state.insert(k.clone());
        }
        ViewNodeKind::ChipItem { action, .. }
        | ViewNodeKind::Button { action, .. }
        | ViewNodeKind::IconButton { action, .. } => {
            actions.insert(action.action.clone());
        }
        ViewNodeKind::SearchBar { state_key, .. }
        | ViewNodeKind::SegmentedControl { state_key, .. } => {
            state.insert(state_key.clone());
        }
        ViewNodeKind::Form { submit_action, .. } => {
            actions.insert(submit_action.clone());
        }
        _ => {}
    }

    for (_, child) in node.all_child_nodes() {
        collect_node_refs(child, queries, actions, state);
    }
}

fn collect_query_refs(
    qspec: &QuerySpec,
    queries: &mut BTreeSet<String>,
    state: &mut BTreeSet<String>,
) {
    if let Ok(json_str) = serde_json::to_string(qspec) {
        extract_prefixed_identifiers(&json_str, "queries.", queries);
        extract_prefixed_identifiers(&json_str, "state.", state);
    }
}

fn collect_action_refs(
    def: &ActionDef,
    queries: &mut BTreeSet<String>,
    state: &mut BTreeSet<String>,
) {
    if let Ok(json_str) = serde_json::to_string(def) {
        extract_prefixed_identifiers(&json_str, "queries.", queries);
        extract_prefixed_identifiers(&json_str, "state.", state);
    }
    for step in &def.steps {
        collect_step_state_refs(step, state);
    }
}

fn collect_step_state_refs(step: &ActionStep, state: &mut BTreeSet<String>) {
    match step {
        ActionStep::SetState { key, .. } => {
            state.insert(key.clone());
        }
        ActionStep::Branch {
            then, else_steps, ..
        } => {
            for s in then.iter().chain(else_steps.iter()) {
                collect_step_state_refs(s, state);
            }
        }
        _ => {}
    }
}

/// Builds the token-lean [`ActionBrief`] for an L1 context (see [`ActionBrief`]).
fn action_brief(def: &ActionDef) -> ActionBrief {
    ActionBrief {
        confirm_destructive: def.confirm.as_ref().map(|c| c.destructive),
        // Feedback-only steps (haptic/toast/dismiss) carry no structural reference and are
        // preserved verbatim from the head IR by the patch engine, so omit them from the brief.
        steps: def.steps.iter().filter_map(compact_step).collect(),
    }
}

/// Projects one action step to structural JSON, dropping user-facing prose (`message`/
/// confirm copy) and pure feedback steps (haptic/toast/dismiss). Preserves op kind, references,
/// mappings and branch shape.
fn compact_step(step: &ActionStep) -> Option<serde_json::Value> {
    use serde_json::json;
    Some(match step {
        ActionStep::Validate {
            condition,
            field_id,
            ..
        } => {
            let mut v = json!({ "op": "validate", "condition": condition });
            if let Some(field_id) = field_id {
                v["field_id"] = json!(field_id);
            }
            v
        }
        ActionStep::SetState { key, value } => {
            json!({ "op": "set_state", "key": key, "value": value })
        }
        ActionStep::Branch {
            when,
            then,
            else_steps,
        } => json!({
            "op": "branch",
            "when": when,
            "then": then.iter().filter_map(compact_step).collect::<Vec<_>>(),
            "else_steps": else_steps.iter().filter_map(compact_step).collect::<Vec<_>>(),
        }),
        ActionStep::InsertRecord { entity, data } => {
            json!({ "op": "insert_record", "entity": entity, "data": data })
        }
        ActionStep::UpdateRecord {
            entity,
            record_id,
            data,
        } => json!({
            "op": "update_record",
            "entity": entity,
            "record_id": record_id,
            "data": data,
        }),
        ActionStep::DeleteRecord { entity, record_id } => {
            json!({ "op": "delete_record", "entity": entity, "record_id": record_id })
        }
        ActionStep::Navigate {
            view_id,
            presentation,
            params,
        } => json!({
            "op": "navigate",
            "view_id": view_id,
            "presentation": presentation,
            "params": params,
        }),
        ActionStep::NavigateIsland {
            target_island_id,
            view_id,
            params,
        } => {
            let mut v = json!({
                "op": "navigate_island",
                "target_island_id": target_island_id,
                "params": params,
            });
            if let Some(view_id) = view_id {
                v["view_id"] = json!(view_id);
            }
            v
        }
        ActionStep::DispatchIslandAction {
            target_island_id,
            action_id,
            args,
        } => json!({
            "op": "dispatch_island_action",
            "target_island_id": target_island_id,
            "action_id": action_id,
            "args": args,
        }),
        ActionStep::InsertCrossIslandRecord {
            target_island_id,
            entity,
            data,
        } => json!({
            "op": "insert_cross_island_record",
            "target_island_id": target_island_id,
            "entity": entity,
            "data": data,
        }),
        ActionStep::Dismiss | ActionStep::Haptic { .. } | ActionStep::Toast { .. } => {
            return None;
        }
    })
}

fn extract_prefixed_identifiers(text: &str, prefix: &str, out: &mut BTreeSet<String>) {
    let mut rest = text;
    while let Some(idx) = rest.find(prefix) {
        let after = &rest[idx + prefix.len()..];
        let ident: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();
        if !ident.is_empty() {
            out.insert(ident);
        }
        rest = after;
    }
}

/// Generates ≤ 3 deterministic synthetic mock records locally from [`SchemaSpec`] ONLY.
///
/// Strictly never reads SQLite `records` or any real user data.
#[must_use]
pub fn generate_synthetic_samples(
    schema: &SchemaSpec,
) -> BTreeMap<String, Vec<BTreeMap<String, HolmValue>>> {
    let mut result = BTreeMap::new();
    let entity_count = schema.entities.len();
    if entity_count == 0 {
        return result;
    }

    let mut remaining = MAX_SYNTHETIC_SAMPLES;
    for (idx_entity, (entity_id, entity_spec)) in schema.entities.iter().enumerate() {
        if remaining == 0 {
            break;
        }
        let entities_left = entity_count - idx_entity;
        let quota = if entities_left == 1 {
            remaining
        } else {
            // Leave at least 1 slot per remaining entity when possible.
            let max_here = remaining.saturating_sub(entities_left - 1).max(1);
            max_here.min(remaining)
        };

        let rows = (0..quota)
            .map(|row_idx| synthesize_row(entity_id, entity_spec, row_idx))
            .collect();
        remaining -= quota;
        result.insert(entity_id.clone(), rows);
    }

    result
}

fn synthesize_row(
    entity_id: &str,
    entity_spec: &EntitySpec,
    row_idx: usize,
) -> BTreeMap<String, HolmValue> {
    let mut row = BTreeMap::new();
    for (field_name, field_spec) in &entity_spec.fields {
        row.insert(
            field_name.clone(),
            synthesize_field_value(entity_id, field_name, field_spec, row_idx),
        );
    }
    row
}

fn synthesize_field_value(
    entity_id: &str,
    field_name: &str,
    spec: &FieldSpec,
    row_idx: usize,
) -> HolmValue {
    match spec.field_type {
        FieldType::Text => {
            if let Some(HolmValue::Text(def)) = &spec.default {
                if !def.is_empty() && row_idx == 0 {
                    return HolmValue::Text(def.clone());
                }
            }
            HolmValue::Text(format!("mock_{entity_id}_{field_name}_{}", row_idx + 1))
        }
        FieldType::Number => {
            let min = spec.min.unwrap_or(1.0);
            let max = spec.max.unwrap_or(min + 100.0);
            let (lo, hi) = if min <= max { (min, max) } else { (max, min) };
            let factor = match row_idx {
                0 => 0.25,
                1 => 0.50,
                _ => 0.75,
            };
            let val = ((lo + (hi - lo) * factor) * 100.0).round() / 100.0;
            HolmValue::Float(val.clamp(lo, hi))
        }
        FieldType::Timestamp => {
            HolmValue::TimestampMs(SYNTHETIC_BASE_TS_MS - (row_idx as i64) * 3_600_000)
        }
        FieldType::Enum => {
            if let Some(values) = &spec.enum_values {
                if !values.is_empty() {
                    let picked = &values[row_idx % values.len()];
                    return HolmValue::Text(picked.clone());
                }
            }
            if let Some(HolmValue::Text(def)) = &spec.default {
                HolmValue::Text(def.clone())
            } else {
                HolmValue::Text("option_1".to_string())
            }
        }
        FieldType::Bool => HolmValue::Bool(row_idx.is_multiple_of(2)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn make_memory(
        id: &str,
        category: MemoryCategory,
        content: &str,
        enabled: bool,
        updated_at: i64,
        deleted_at: Option<i64>,
    ) -> ShaperMemory {
        ShaperMemory {
            memory_id: id.to_string(),
            category,
            key_slug: format!("k.{id}"),
            content: content.to_string(),
            enabled,
            hlc_ts: format!("{:016}-0000-test", updated_at.max(0)),
            field_hlcs: BTreeMap::new(),
            created_at: updated_at,
            updated_at,
            deleted_at,
            deleted_hlc: deleted_at.map(|ts| format!("{:016}-0000-test", ts.max(0))),
        }
    }

    #[test]
    fn memory_block_filters_sorts_and_caps_at_200_tokens() {
        let mut memories = vec![
            make_memory(
                "fav",
                MemoryCategory::FavoriteInstruction,
                "Should never be auto-injected",
                true,
                9_999,
                None,
            ),
            make_memory(
                "disabled",
                MemoryCategory::StyleLayout,
                "Disabled preference",
                false,
                9_998,
                None,
            ),
            make_memory(
                "deleted",
                MemoryCategory::UnitThreshold,
                "Deleted preference",
                true,
                9_997,
                Some(10_000),
            ),
            make_memory(
                "b",
                MemoryCategory::UnitThreshold,
                "Water unit ml, daily goal 2000ml",
                true,
                5_000,
                None,
            ),
            make_memory(
                "a",
                MemoryCategory::StyleLayout,
                "Prefer compact 2-column grid layout",
                true,
                5_000,
                None,
            ),
            make_memory(
                "newest",
                MemoryCategory::StyleLayout,
                "Use line chart for trends",
                true,
                6_000,
                None,
            ),
        ];
        // Add extra long entries to trigger the 200-token cap deterministically.
        for i in 0..20 {
            memories.push(make_memory(
                &format!("overflow_{i:02}"),
                MemoryCategory::StyleLayout,
                "Prefer calm Apple-native typography and crisp tabular numbers across all metric cards and charts",
                true,
                1_000 + i,
                None,
            ));
        }

        let (block, included) = pack_shaper_memories_block(&memories);
        assert!(included >= 3, "expected at least top 3 prefs to fit");
        assert!(block.starts_with(SHAPER_MEMORY_HEADER));
        assert!(!block.contains("Should never be auto-injected"));
        assert!(!block.contains("Disabled preference"));
        assert!(!block.contains("Deleted preference"));

        let pos_newest = block.find("Use line chart for trends").unwrap();
        let pos_a = block.find("Prefer compact 2-column grid layout").unwrap();
        let pos_b = block.find("Water unit ml").unwrap();
        assert!(pos_newest < pos_a && pos_a < pos_b);

        let tokens = estimate_tokens(&block);
        assert!(
            tokens <= SHAPER_MEMORY_TOKEN_LIMIT,
            "memory block {tokens} tokens exceeds limit {SHAPER_MEMORY_TOKEN_LIMIT}"
        );
    }

    #[test]
    fn empty_or_ineligible_memories_produce_zero_token_overhead() {
        let memories = vec![
            make_memory(
                "fav",
                MemoryCategory::FavoriteInstruction,
                "Quick shortcut",
                true,
                100,
                None,
            ),
            make_memory(
                "off",
                MemoryCategory::StyleLayout,
                "Turned off",
                false,
                200,
                None,
            ),
        ];
        let (block, count) = pack_shaper_memories_block(&memories);
        assert_eq!(count, 0);
        assert!(block.is_empty());

        let (prompt, injected) = append_memories_to_user_prompt("base prompt", &memories);
        assert_eq!(injected, 0);
        assert_eq!(prompt, "base prompt");
    }

    #[test]
    fn l1_prompt_budget_ratchet_without_and_with_memory() {
        let sys_tokens = estimate_tokens(SHAPER_SYSTEM_PROMPT);
        assert!(
            sys_tokens <= SHAPER_PROMPT_TOKEN_BASELINE,
            "system prompt {sys_tokens} > baseline {SHAPER_PROMPT_TOKEN_BASELINE}"
        );

        let saturated_memories: Vec<ShaperMemory> = (0..15)
            .map(|i| {
                make_memory(
                    &format!("m_{i:02}"),
                    if i % 2 == 0 {
                        MemoryCategory::StyleLayout
                    } else {
                        MemoryCategory::UnitThreshold
                    },
                    "Prefer compact 2-column cards with tabular numbers and concise labels",
                    true,
                    10_000 - i,
                    None,
                )
            })
            .collect();
        let (mem_block, mem_count) = pack_shaper_memories_block(&saturated_memories);
        assert!(mem_count > 0);
        assert!(estimate_tokens(&mem_block) <= SHAPER_MEMORY_TOKEN_LIMIT);

        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let cases = [
            ("caffeine_tracker", "card_active_mg"),
            ("daily_ledger", "card_month_expense"),
            ("habit_pulse", "list_checkins"),
        ];
        for (seed, node_id) in cases {
            let raw = std::fs::read_to_string(
                manifest_dir
                    .join("../../seeds")
                    .join(format!("{seed}.json")),
            )
            .expect("read seed");
            let ir: IslandIr = serde_json::from_str(&raw).expect("parse seed");
            let ctx = build_patch_ir_context(&ir, Some(node_id)).expect("prune L1");
            let ctx_tokens = estimate_tokens(&serde_json::to_string(&ctx).unwrap());
            assert!(
                ctx_tokens <= 1_000,
                "{seed}/{node_id} ctx {ctx_tokens} > 1000"
            );

            let base_prompt =
                build_patch_user_prompt(&ir, Some(node_id), "调整色调为警告色").expect("prompt");
            let base_total = sys_tokens + estimate_tokens(&base_prompt);
            assert!(
                base_total <= 2_500,
                "{seed}/{node_id} base total {base_total} > 2500"
            );

            let (with_mem_prompt, _) =
                append_memories_to_user_prompt(&base_prompt, &saturated_memories);
            let mem_total = sys_tokens + estimate_tokens(&with_mem_prompt);
            assert!(
                mem_total <= TOTAL_L1_INPUT_WITH_MEMORY_TOKENS_MAX,
                "{seed}/{node_id} total with memory {mem_total} > {TOTAL_L1_INPUT_WITH_MEMORY_TOKENS_MAX}"
            );
        }
    }

    #[test]
    fn theme_guide_is_on_demand_only_and_system_prompt_stays_at_baseline() {
        assert!(estimate_tokens(SHAPER_SYSTEM_PROMPT) <= SHAPER_PROMPT_TOKEN_BASELINE);

        let create_prompt = build_create_user_prompt("做一个读书笔记小岛");
        assert!(create_prompt.contains("editorial_paper"));
        assert!(create_prompt.contains("swiss_brutal"));
        assert!(create_prompt.contains("cyber_telemetry"));
        assert!(create_prompt.contains("bento_glass"));
        assert!(create_prompt.contains("eink_mono"));

        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let raw = std::fs::read_to_string(manifest_dir.join("../../seeds/caffeine_tracker.json"))
            .expect("read seed");
        let ir: IslandIr = serde_json::from_str(&raw).expect("parse seed");

        let normal_patch = build_patch_user_prompt(&ir, Some("card_active_mg"), "调整色调为警告色")
            .expect("normal");
        assert!(!normal_patch.contains("swiss_brutal"));

        let restyle_patch =
            build_patch_user_prompt(&ir, None, "改成波普野兽派风格").expect("restyle");
        assert!(restyle_patch.contains("swiss_brutal"));
    }

    #[test]
    fn creative_primitives_guide_is_compact_on_demand_and_keeps_system_prompt_unchanged() {
        assert!(estimate_tokens(SHAPER_SYSTEM_PROMPT) <= SHAPER_PROMPT_TOKEN_BASELINE);
        let guide_tokens = estimate_tokens(CREATIVE_PRIMITIVES_GUIDE);
        assert!(
            guide_tokens <= 180,
            "CREATIVE_PRIMITIVES_GUIDE is {guide_tokens} tokens (limit 180)"
        );
        assert!(wants_creative_primitives("做一个番茄专注时钟"));
        assert!(wants_creative_primitives("加一个心情热力图和印章墙"));
        assert!(wants_creative_primitives(
            "add a vinyl cover shelf and kanban board"
        ));
        assert!(wants_creative_primitives("今天吃什么盲盒转盘"));
        assert!(wants_creative_primitives("local photo gallery album"));
        assert!(!wants_creative_primitives("把标题字号改大一点"));

        let plain_create = build_create_user_prompt("做一个极简记账小岛");
        assert!(!plain_create.contains("heatmap_grid:"));
        let rich_create = build_create_user_prompt("做一个带热力图和番茄计时的习惯小岛");
        assert!(rich_create.contains("heatmap_grid:"));
        assert!(rich_create.contains("live_timer:"));
    }

    #[test]
    fn tc_v050_44_v050_primitives_guide_on_demand_and_worst_case_budget() {
        let sys_tokens = estimate_tokens(SHAPER_SYSTEM_PROMPT);
        assert!(
            sys_tokens <= SHAPER_PROMPT_TOKEN_BASELINE,
            "SHAPER_SYSTEM_PROMPT grew: {sys_tokens} > {SHAPER_PROMPT_TOKEN_BASELINE}"
        );

        let all_four = v050_primitives_guide_for("图钉标注板 时间胶片 前后对比滑块 刻度旋钮");
        let all_four_tokens = estimate_tokens(&all_four);
        assert!(
            all_four_tokens <= 180,
            "combined v0.5 primitives guide {all_four_tokens} > 180"
        );
        assert!(all_four.contains("image_pinboard:"));
        assert!(all_four.contains("filmstrip:"));
        assert!(all_four.contains("compare_slider:"));
        assert!(all_four.contains("tactile_dial:"));

        for (prompt, expected_key) in [
            ("加一个平面图打点", "image_pinboard:"),
            ("加一个时间胶片", "filmstrip:"),
            ("加一个前后对比滑块", "compare_slider:"),
            ("加一个刻度旋钮", "tactile_dial:"),
        ] {
            let guide = v050_primitives_guide_for(prompt);
            let tok = estimate_tokens(&guide);
            assert!(guide.contains(expected_key));
            assert!(
                tok <= 55,
                "single guide for {expected_key} was {tok} tokens (> 55)"
            );
        }
        assert!(v050_primitives_guide_for("把标题改大").is_empty());

        // Worst-case stacked L1 input: saturated memory + theme keyword + v0.4 creative + v0.5 primitive.
        let saturated_memories: Vec<ShaperMemory> = (0..15)
            .map(|i| {
                make_memory(
                    &format!("m_{i:02}"),
                    if i % 2 == 0 {
                        MemoryCategory::StyleLayout
                    } else {
                        MemoryCategory::UnitThreshold
                    },
                    "Prefer compact 2-column cards with tabular numbers and concise labels",
                    true,
                    10_000 - i,
                    None,
                )
            })
            .collect();
        let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let raw = std::fs::read_to_string(manifest_dir.join("../../seeds/caffeine_tracker.json"))
            .expect("read seed");
        let ir: IslandIr = serde_json::from_str(&raw).expect("parse seed");
        let worst_instruction = "改成复古掌机风格并加一个热力图和前后对比滑块";
        let patch_prompt = build_patch_user_prompt(&ir, Some("card_active_mg"), worst_instruction)
            .expect("build worst-case patch prompt");
        assert!(patch_prompt.contains("compare_slider:"));
        let (with_mem, _) = append_memories_to_user_prompt(&patch_prompt, &saturated_memories);
        let total = sys_tokens + estimate_tokens(&with_mem);
        assert!(
            total <= TOTAL_L1_INPUT_WITH_MEMORY_TOKENS_MAX,
            "TC-V050-44 worst-case total {total} > {TOTAL_L1_INPUT_WITH_MEMORY_TOKENS_MAX}"
        );
    }
}
