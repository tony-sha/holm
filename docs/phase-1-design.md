# Holm 一期工程详细设计方案（Phase 1 Design · v3 · 经独立审查修复版）

- **状态**：Draft v3（已吸收独立只读审查全部 6 项 P0 + 4 项 P1 修复与 3 周务实裁剪）— 待 Owner 最终放行
- **上位文档**：Holm 上位总体架构方案
- **一期范围（已确认）**：**Rust 共享内核（`holm-core`）+ Apple 同源双端（iOS / macOS）+ BYOK Shaper**（对应总路线图 Phase 0，同时为 Phase 1 的 E2EE 同步、复杂迁移与 Android Compose 薄壳冻结全部底层契约）
- **目标周期**：3 周（已做现实性裁剪，避免过载）

---

## 0. 关键架构决策与审查修复总览（v2 → v3）

本版本针对独立只读架构审查暴露的 **6 项 P0 阻塞缺陷**、**4 项 P1 隐患**及 **3 周排期过载问题**完成全量重构：

| 编号 | 原隐患 | v3 确定性工程解法 |
| --- | --- | --- |
| **P0-1** | UniFFI 不支持 `serde_json::Value`、递归 `ResolvedNode` 在 Swift 6.3 易踩坑、Rust 同步调 Swift 异步 `LlmTransport` 易死锁 | FFI 改为**扁平 Arena（`Vec<FlatResolvedNode>`）+ 封闭 `HolmValue` 枚举**；彻底删除跨 FFI 回调，改用 **Swift 驱动 Rust 同步状态机（Step Loop）** |
| **P0-2** | 3 种子岛刚需无法表达（习惯连续天数 `streak`、记账月切换与分类占比、搜索框、编辑传参、`confirm` 同步阻塞） | `holm-expr` 补齐 `streak()` / 月份函数 / 跨单值 Query 引用（DAG 校验）；`List` 兼容 `_group_key`；补 `SearchBar` / `RecordRow.progress` / `ActionStep::branch`；`confirm` 改为声明式 `ActionDef.confirm` 前置属性 |
| **P0-3** | `FormDraftStore` 闭环断裂、搜索打字触发中文 IME 断词与异步乱序覆盖 | `ResolvedNode::Form` 下发 `initial_values`/`field_defaults`；`ActionStep::validate` 带 `field_id`；输入控件 Swift 本地单向驱动 + 搜索 120ms debounce + 单调 `snapshot_seq` 丢弃过期快照 |
| **P0-4** | `records` 缺字段级 HLC 阻断二期 E2EE、`idx_*` 按字母序绑定会被新增字段抢占、回滚未过 Gate 2/3 | `records` 增加 `field_hlcs_json` + Day-1 建本地只写 `oplog` 表；`FieldSpec` 显式固定 `index_slot`；回滚强制过 Gate 2/3 并分配新单调 `schema_rev` |
| **P0-5** | `List` 展开多行共用 `node_id` 导致键冲突；`PreferenceKey` 不跨 Sheet 且选区手势易吞滚动 | 严格区分 `ir_node_id`（Shaper/Diff）与 `render_id`（`"{ir_node_id}#{row_key}"`）；一期裁剪为**卡片/分区级轻量「AI 修改」入口**直接传 `ir_node_id`，全树自由框选移至第 4 周+ |
| **P0-6** | RFC 7396 数组整替吞噬已有快捷按钮、`views` 同批操作乱序、Gate 漏检与反序列化报错未进自愈 | 所有子项容器（`ActionChips`/`MetricGrid`/`Page.toolbar`）统一建模为带 `id` 的子节点；`views` 内补图拓扑排序；Patch/serde 失败统一包装为 `DiagnosticError` 进入自愈；Gate 2/4 补齐入参与必填字段覆盖校验 |
| **P1-1~4** | Shadow 抽样盲区与隐私泄漏、7 日图缺口、Swift 6 FFI 晚暴露 | Gate 3 改用 **`rusqlite::backup::Backup`** 页级克隆至 `:memory:` + 强脱敏诊断包装；Query 补 `group_alias` 与 `fill_empty_buckets`；**Week 1 Day 1 先升 Rust 1.82+ 并跑通空白 XCFramework + Xcode 26.6 冒烟** |

---

## 1. 一期目标、务实裁剪边界与验收标准

### 1.1 范围边界（3 周务实版）

| 模块 | 一期（3 周）保留必做（In Scope） | 明确延后至第 4 周+ / 二期（Out of Scope，但冻结兼容契约） |
| --- | --- | --- |
| **Rust 共享内核 (`holm-core`)** | `holm-ir`（IR v0.5 + 声明式 `state` + 抗脆弱 Patch + Diff）、`holm-expr`（两级求值 + `streak`/月份函数 + 预算锁 + 时间依赖分析）、`holm-storage`（SQLite WAL + Hybrid JSONB + `field_hlcs_json` + 本地 `oplog` + 固定 `index_slot` + `Backup` Shadow 克隆 + JSON 整岛导出）、`holm-runtime`（五阶段 Query + 扁平 Arena `ResolvedViewTree` + Action 执行器）、`holm-validator`（四道校验闸门 + 脱敏 `DiagnosticError`）、`holm-agent-bridge`（脱敏上下文 + 合成 Mock + **Step Loop 无回调自愈状态机** + 10 条核心确定性 Eval）、`holm-ffi`（UniFFI XCFramework） | `holm-sync` E2EE Relay 联网同步；跨岛 `Data Fabric` 只读投影；复杂字段拆分/强转自动迁移脚本；CSV 分表导出；20 条全量真模型 Eval |
| **BYOK 模型接入** | **OpenAI Compatible 单套标准协议**（已直接覆盖 OpenAI / DeepSeek / OpenRouter / 本地 Ollama），API Key 存 Apple Keychain，Swift 原生 `async/await URLSession` 发请求 | Anthropic / Gemini 各自独立原生协议适配器；云端 Shaper 编排网关；Apple Foundation Models / MLX |
| **Apple 双端薄壳（iOS + macOS）** | `HolmKit` 共享 ~75% 代码；首批 **16 个跨端语义原语**（含 `SearchBar`、`Text`）；**轻量定位修改**（`Section`/核心卡片提供「AI 修改」菜单或长按直接传入 `ir_node_id`）；沙箱真实数据 Ghost 预览 + 结构化变更摘要 + 应用/放弃；组件级 Error Boundary；Time Machine 历史与无损回滚；iOS `NavigationStack` + macOS 单主窗口 `NavigationSplitView` / `⌘J` / `⌘↵` | 基于 `PreferenceKey` 的全树自由框选与面包屑上溯；Ghost Diff 按住闪烁 Before/After 对比；macOS 多窗口同开多岛、`⌘K` 速切面板；Android Compose 薄壳；WidgetKit / Menu Bar / HealthKit |
| **内置种子岛屿** | 3 个标杆 Seed JSON：`咖啡因雷达`、`极简日常记账`、`习惯与健身打卡`（全部通过本文 IR 严格推演验证无表达缺口） | 15~20 个完整社区 Seed Gallery |

### 1.2 一期里程碑验收标准（Definition of Done）

1. **Walking Skeleton（Week 1 Day 1）**：开发机 Rust 升至 1.82+，`./scripts/build-xcframework.sh` 产出 `HolmCore.xcframework`，Xcode 26.6 / Swift 6.3.3 严格并发模式零告警编译通过。
2. **内核与确定性回归全绿**：`cargo test --workspace` 全绿，覆盖 3 种子岛端到端读写、streak/月汇总/分类占比、Time Machine 回滚过闸门、10 条核心确定性 Eval（含 2 条对抗自愈用例）。
3. **双端体验闭环**：Mac 与 iPhone 流畅运行 3 座种子岛，完成筛选/搜索（含中文拼音输入无断词）、增删改（含 `confirm` 二次确认与字段级校验标红）、卡片「AI 修改」、新建第 4 座自定义岛、沙箱真实数据预览、应用热更新（不丢表单草稿与滚动位置）、Time Machine 回滚（零数据丢失）与全量 JSON 导出。
4. **狗粮自测**：Owner 在 Mac + iPhone 日常使用 3 座岛屿满 7 天，零整包闪退。

---

## 2. 仓库结构与工具链基线

### 2.1 Monorepo 目录布局

```text
holm/
├── rust-toolchain.toml             # 锁定 Rust 1.82+ 及 Apple 交叉编译 targets
├── Cargo.toml                      # Rust workspace 根配置
├── crates/
│   ├── holm-ir/                    # IR v0.5、声明式 state、ActionDef、抗脆弱 Patch、图拓扑排序、Diff
│   ├── holm-expr/                  # 两级公式引擎 (RowContext / GroupContext)、streak/月份函数、预算锁、时间标签
│   ├── holm-storage/               # SQLite WAL + Hybrid JSONB + field_hlcs + oplog + 固定 index_slot + Backup Clone + JSON Export
│   ├── holm-runtime/               # 五阶段 Query (含跨单值 Query DAG) + 扁平 Arena ResolvedViewTree + Action 执行器
│   ├── holm-validator/             # 四道确定性校验闸门 + 强制脱敏 DiagnosticError
│   ├── holm-agent-bridge/          # 上下文裁剪、合成 Mock、Step Loop 无回调自愈状态机 + 10 条核心确定性 Eval
│   └── holm-ffi/                   # Mozilla UniFFI 扁平导出层（零 serde_json::Value、零递归导出、零异步回调）
├── apple/
│   ├── Package.swift               # 共享核心 Swift Package: HolmKit
│   ├── HolmKit/
│   │   ├── Sources/HolmKit/
│   │   │   ├── Bridge/             # actor HolmEngineService、snapshot_seq 排序门、OpenAI Compatible URLSession 客户端
│   │   │   ├── State/              # IslandStore (@Observable)、FormDraftStore、TemporalRefreshDriver
│   │   │   ├── Primitives/         # 16 个纯渲染原语（消费扁平 Arena，区分 ir_node_id 与 render_id）
│   │   │   ├── DesignSystem/       # Apple HIG / macOS Design Tokens + 语义图标映射表
│   │   │   └── Shaper/             # Shaper Overlay (iOS Sheet / macOS ⌘J Inspector)、Ghost 预览条、Time Machine UI
│   │   └── Tests/HolmKitTests/
│   ├── HolmApp/                    # Multiplatform Xcode App Target (iOS 18+ / macOS 15+)
│   │   ├── Shared/                 # Holm Hub、BYOK Keychain 设置、JSON 逃生舱导出
│   │   ├── iOS/                    # NavigationStack / Sheet / sensoryFeedback
│   │   └── macOS/                  # NavigationSplitView / ⌘J / ⌘↵ / 右键菜单
│   └── Frameworks/                 # gitignored: HolmCore.xcframework
├── seeds/
│   ├── caffeine_tracker.json
│   ├── daily_ledger.json
│   └── habit_pulse.json
├── evals/
│   └── core_deterministic_cases.json
├── scripts/
│   ├── bootstrap-env.sh            # 检查/安装 Rust 1.82+ 与 aarch64-apple-{darwin,ios,ios-sim}
│   ├── build-xcframework.sh        # 构建三目标静态库 + UniFFI Swift 6 绑定 + 打包 XCFramework
│   └── check.sh                    # cargo fmt/clippy/test + swift test
└── docs/
    └── phase-1-design.md
```

### 2.2 本机实测基线与 Walking Skeleton 纪律

- 实测本机环境：`rustc 1.78.0`、`Apple Swift version 6.3.3`、`Xcode 26.6 (17F113)`。
- **铁律**：Week 1 Day 1 第一件事就是升级 Rust 1.82+、安装 Apple 交叉编译 targets，并用最小空壳跑通 `build-xcframework.sh` + Xcode Swift 6.3.3 严格并发编译，绝不把 FFI 链路风险留到 Week 2。
- SQLite 统一通过 `rusqlite` `features = ["bundled", "backup"]` 静态编译进入 `holm-core`，确保未来三端 SQLite 行为 100% 比特级一致。

---

## 3. 核心架构：三层状态、扁平 Arena 与控制反转状态机

```mermaid
flowchart LR
    subgraph Inputs["输入源"]
        DB[("SQLite WAL\nrecords + field_hlcs + oplog")]
        VState["View State\n筛选/月份偏移/搜索词"]
        Params["Route Params\nview_id + record_id"]
        Clock["Clock\nnow_ms + tz_offset"]
    end

    subgraph RustCore["holm-core (纯同步 Rust，零 tokio / 零回调)"]
        QPipe["五阶段 Query 管线\n含跨单值 Query DAG"]
        Arena["ResolvedArena 构建器\n扁平 Vec<FlatResolvedNode> + 错误占位卡"]
        StepSM["Shaper Step State Machine\nbegin_shape / step_shape"]
        QPipe --> Arena
    end

    subgraph SwiftShell["Apple 原生薄壳 (SwiftUI 6 + actor HolmEngineService)"]
        Seq["snapshot_seq 门控\n丢弃乱序过期快照"]
        Draft["FormDraftStore & 本地输入态\n不覆写聚焦中的 IME 文本"]
        Render["16 原语纯渲染器\n.id(render_id) + 卡片 AI 修改入口"]
        HTTP["Swift async/await URLSession\nKeychain BYOK + Task 原生取消"]
    end

    DB --> QPipe
    VState --> QPipe
    Params --> QPipe
    Clock --> QPipe
    Arena -- "扁平值快照\n(零递归/零 serde_json::Value)" --> Seq --> Render
    Draft --> Render
    Render -- "debounce / execute_action(form_draft)" --> RustCore
    StepSM <-- "Step Loop: NeedLlm(req) / step_shape(raw)" --> HTTP
```

### 3.1 三层状态模型与防竞态守则（修复 P0-3）

| 状态层 | 持有方 | 更新与防竞态守则 |
| --- | --- | --- |
| **1. Persistent Data** | Rust (`holm-storage`) | 永久落盘 SQLite WAL，含行级与字段级 HLC；回滚绝不删行 |
| **2. View State (`state`)** | `IslandStore` 持有，传 Rust 求值 | 搜索框绑定本地 `@State` 驱动 UI，变更经 **120ms debounce** 触发 `update_state`；`HolmEngineService` 维护单调 `snapshot_seq`，异步返回旧序号快照一律丢弃，**绝不反向覆写聚焦中的 IME 输入文本** |
| **3. Form Draft State** | `FormDraftStore` 按 `(view_id, form_node_id, record_id?)` 持有 | `ResolvedNode::Form` 显式下发 `initial_values`（edit 模式从 `records` 读取）与 `field_defaults`；仅首次打开表单时 hydrate，热更新或 `OnMinuteTick` 只补新增字段的 `default`，绝不覆盖用户未提交输入；`execute_action` 显式传入 `form_draft` |

> `OnMinuteTick` 刷新仅在页面存在时间依赖且用户当前无活跃手势/编辑焦点时轻量触发，避免打断 `List` 左滑删除。

---

## 4. 核心模块详细设计

### 4.1 `holm-ir`：IR v0.5、完整交互原语与抗脆弱 Patch

#### 4.1.1 IR 七大结构段（全 `BTreeMap` 确定性序列化）

```rust
pub struct IslandIr {
    pub ir_version: String,                         // "0.5"（解析同时兼容 "1.0"）
    pub meta: IslandMeta,                           // island_id, name, icon, accent, capabilities
    pub schema: SchemaSpec,                         // entities: BTreeMap<EntityId, EntitySpec>
    pub state: BTreeMap<StateKey, StateFieldSpec>,  // 瞬态状态（如 selected_tag, month_offset, search）
    pub queries: BTreeMap<QueryId, QuerySpec>,      // 参数化查询（支持 state.* / params.* / 跨单值 query 引用）
    pub views: BTreeMap<ViewId, ViewNode>,          // 必须含 "home"；支持子页与 Sheet 页
    pub actions: BTreeMap<ActionId, ActionDef>,     // 声明式 Action（含前置 confirm）
    pub integrations: Option<String>,               // 一期透传原始 JSON 字符串，二期启用
}
```

#### 4.1.2 首批 16 个语义原语（结构子项全节点化，修复 P0-2 / P0-6）

- **布局与页面（4）**：`Page`（含 `toolbar: Vec<ViewNode>` 子节点列表、`desktop_layout`）、`Section`、`VStack`、`HStack`
- **数据展示（7）**：
  - `MetricGrid`（其卡片子项为标准子节点 `MetricCard`，而非裸 JSON 数组）
  - `MetricCard`（`label`, `value`, `subtitle`, `tone`）
  - `Chart`（`bar` / `line`, `data`, `x`, `y`, `threshold_line`）
  - `List`（`data`, `item_template`, `empty_state`, `on_delete`；行键同时支持 `item._id` 与聚合 `item._group_key`）
  - `RecordRow`（`title`, `subtitle`, `trailing`, `badge`, `progress: Option<f64>` 可渲染分类占比进度条, `on_tap`）
  - `EmptyState`
  - `Text`
- **交互与输入（5）**：
  - `ActionChips`（其芯片子项为标准子节点 `ChipItem` 带独立 `id`，支持触发 Action 或 `set_state`）
  - `Button` / `IconButton`（支持 `shortcut`、`disabled`）
  - `SearchBar`（直接绑定 `state.<key>`，Swift 本地态 + 120ms debounce，支持记账/记录搜索）
  - `Form`（`entity`, `mode: create | edit`, `record_id: Option<String>` 如 `"{{params.record_id}}"`, `submit_action`, `children: Vec<FieldInput>`）
  - `FieldInput`（`field`, `label`, `placeholder`，按 Schema 类型自动渲染文本/数字/枚举 Picker/日期/开关，并展示字段级校验红字）

> **关键设计（修复 P0-6）**：`MetricGrid` 的卡片、`ActionChips` 的按钮、`Page.toolbar` 的图标按钮全部是带独立稳定 `id` 的标准 `ViewNode` 子节点。任何新增/修改/删除子项都走 `ui.insert_node` / `ui.update_node` / `ui.remove_node`，**彻底杜绝 RFC 7396 数组整替误删已有按钮的事故**！

#### 4.1.3 声明式 `ActionDef` 与 10 种非阻塞 `ActionStep`（修复 P0-2 / P0-3）

```rust
pub struct ActionDef {
    /// 声明式前置确认框（壳层先弹原生 confirmationDialog，确认后再调 execute_action，零阻塞！）
    pub confirm: Option<ConfirmSpec>,
    pub steps: Vec<ActionStep>,
}
```

10 种 `ActionStep`：
1. `validate { condition, field_id: Option<String>, message }` —— 失败立即中止并返回字段级错误映射 `FieldErrors`；
2. `set_state { key, value }` —— 支持相对运算（如 `month_offset - 1` 实现记账按月翻页！）；
3. `branch { when, then: Vec<ActionStep>, else_steps: Vec<ActionStep> }` —— 单层条件分支（无循环，用于“今日未打卡则打卡，已打卡则取消”等切换动作）；
4. `insert_record { entity, data }`；
5. `update_record { entity, record_id, data }`；
6. `delete_record { entity, record_id }`（软删除写 `deleted_at`）；
7. `navigate { view_id, presentation: Push | Sheet, params }`（如传 `record_id: "{{item._id}}"`）；
8. `dismiss`；
9. `toast { message, tone }`；
10. `haptic { style }`。

#### 4.1.4 抗脆弱 Typed Patch Ops（修复 P0-6）

- **锚点定位取代数字下标**：`PositionAnchor::Prepend | Append | Before { sibling_id } | After { sibling_id }`；
- **换组件专用指令**：`ui.replace_node { view_id, node_id, new_node }`；
- **两级拓扑序原子应用**：先按段拓扑序（`meta → schema → state → queries → actions → views`），再在 **`views` 段内按 `parent_id` / `sibling_id` 做有向图拓扑排序**后统一应用至候选 IR；
- **统一错误收口**：Patch 应用失败、锚点不存在、或 `props_patch` 导致 `serde` 反序列化失败，全部转换为结构化 `DiagnosticError` 进入 2 次自愈环，绝不跳过自愈直接崩给用户；
- **统一 L1/L2 与 L3 建岛**：`ShapeOutput::Patch(PatchBundle) | CreateIsland(IslandIr)` 共用同一套四道校验闸门与自愈状态机。

---

### 4.2 `holm-expr`：两级公式沙箱、领域函数与时间依赖分析（修复 P0-2）

- **两级求值上下文**：
  - `RowContext`（`filter`、`group_by`、`order_by`、聚合实参、行模板）：可访问当前行字段、`item._id`、`state.*`、`params.*`、`args.*`、`form.*`、`now()`；禁止聚合函数。
  - `GroupContext`（`aggregate`、`compute`）：支持聚合函数嵌套任意行级表达式（如 `sum(mg * pow(0.5, hours_since(taken_at) / 5.0))`），并**允许引用同一岛内其他已求值的单值 `queries.<other>.<col>`**（由 Gate 2 做 DAG 无环检测，轻松算出记账分类占比 `sum(amount) / max(queries.month_total.total, 1)`）；禁止聚合套聚合。
- **一期冻结内置函数白名单**（3 个种子岛全量验证无缺口）：
  - 数学：`round(x, d?)`, `floor(x)`, `ceil(x)`, `abs(x)`, `pow(a, b)`, `min(a, b)`, `max(a, b)`, `clamp(x, lo, hi)`
  - 聚合：`sum(expr)`, `avg(expr)`, `min(expr)`, `max(expr)`, `count()`, **`streak(ts_expr)`**（Rust 内置按本地时区日历去重，从今日或昨日起向前统计连续打卡天数，零循环、O(N) 确定性！）
  - 时间（注入 `now_ms` + `tz_offset_secs`）：`now()`, `is_today(ts)`, `hours_since(ts)`, `days_since(ts)`, `day(ts)`, **`year(ts)`**, **`month(ts)`**, **`in_month(ts, offset)`**（`offset=0` 本月、`-1` 上月）, **`format_month(offset)`**（如 `"2026-12"`）
  - 文本与空值：`coalesce(a, b)`, `len(s)`, `contains(s, sub)`, `lower(s)`, `concat(...)`
- **确定性边界与硬安全锁**：`count([]) = 0`, `sum([]) = 0.0`, `avg/min/max([]) = Null`, `streak([]) = 0`；除零/NaN/Inf 返回 `ExprError::MathDomain`；AST 深度 ≤ 32、节点数 ≤ 256、步数 ≤ 4096。
- **静态时间依赖标签**：`OnMinuteTick`（含 `now()`/`hours_since`）| `OnDayBoundary`（含 `is_today`/`days_since`/`day`/`in_month`/`streak`）| `OnMutationOnly`。

> **3 种子岛压测确认**：
> - **咖啡因雷达**：`hours_since` 半衰期 + `day(taken_at)` + `fill_empty_buckets` 7 日柱状图 + 快捷 chips + 编辑/删除表单（含 `confirm`）→ **100% 闭环**。
> - **极简日常记账**：`state.month_offset` + `format_month` / `in_month` 按月翻页 + `SearchBar` 关键字筛选 + 跨单值 Query 算分类占比（`RecordRow.progress`）+ 点行进 `Form(edit)` 编辑删除 → **100% 闭环**。
> - **习惯与健身打卡**：单实体 `checkins(habit, checked_at, note)` + `streak(checked_at)` 算连续天数 + `branch` 实现今日打卡/撤销切换 + 7 日打卡趋势 → **100% 闭环**。

---

### 4.3 `holm-runtime`：五阶段 Query 管线与扁平 Arena `ResolvedViewTree`（修复 P0-1 / P1-2）

- **Query 管线**：
  - 增加 `group_alias: Option<String>`（默认 `"_group"`，消除 `Chart.x` 魔法列名，Gate 2 可静态校对）；
  - 增加 `fill_empty_buckets: Option<BucketFillSpec>`（如 `LastNDays(7)`），自动为无记录日期补 `0`，保证趋势图时间轴不扭曲；
  - 多个 Query 按引用依赖进行拓扑排序求值（支持 `GroupContext` 引用前置单值 Query）。
- **扁平 Arena 输出（`ResolvedArena`，彻底适配 UniFFI + Swift 6）**：
  ```rust
  // 跨 FFI 零递归、零 serde_json::Value！
  pub enum HolmValue {
      Null,
      Bool(bool),
      Int(i64),
      Float(f64),
      Text(String),
      TimestampMs(i64),
  }

  pub struct ResolvedArena {
      pub snapshot_seq: u64,
      pub refresh_policy: RefreshPolicy,
      pub root_index: u32,
      pub nodes: Vec<FlatResolvedNode>, // 每个节点含 ir_node_id、render_id、kind、children_indices: Vec<u32>
  }
  ```
  - 列表项内每个节点自动分配唯一 `render_id = format!("{}#{}", ir_node_id, row_key)`，同时保留原始 `ir_node_id` 供「AI 修改」与 Ghost Diff 标色使用（彻底修复 P0-5 键碰撞）。
  - 单节点求值失败直接在 Arena 中生成 `FlatNodeKind::ErrorPlaceholder { code, message, suggested_fix_prompt }`，壳层零崩溃。

---

### 4.4 `holm-validator`：四道确定性校验闸门与强脱敏（修复 P0-6 / P1-1）

1. **闸门一（语法与白名单）**：版本、`home` 页、`node_id` 唯一性与正则、原语/图标/accent/字段类型/Action op 白名单、`min <= max`、`enum.values` 非空、`index_slot` 单实体内唯一不冲突。
2. **闸门二（强类型、引用、DAG 与向后兼容）**：
   - 所有表达式通过 `holm-expr` 静态解析与两级上下文检查；
   - 校验所有 `queries.<id>.<col>`（含 `group_alias`）、`state.*`、`params.*`、`args.*`、`schema.*` 存在且类型匹配；
   - 校验跨 Query 引用为严格 DAG（无环）；
   - 校验调用方传入的 `args` 满足目标 `ActionDef` 所需参数；
   - 已有数据实体 `schema.add_field(required: true)` 强制要求提供 `default`。
3. **闸门三（SQLite `Backup` 页级 Shadow Dry-Run）**：
   - 使用 `rusqlite::backup::Backup` 将主库整库页级克隆至 `:memory:`（万行级仅数毫秒，**无抽样盲区**）；
   - 在影子库执行候选 Schema、全部 Queries 与 `ResolvedArena` 构建；
   - **强制隐私脱敏层**：所有底层 `rusqlite`/`holm-expr` 异常只允许映射为受控 `(gate, path, entity, field_name, field_type, error_code)`，**严禁将任何原始记录值或 raw SQL 报错串写入 `DiagnosticError`**。
4. **闸门四（跨端体验与表单护栏）**：
   - 禁止 `List` 嵌套 `List`；`List` 必须含 `empty_state`；UI 树深度 ≤ 12；
   - `Form(mode: create)` 必须覆盖目标实体全部“无 `default` 的必填字段”；
   - 非 L3 场景禁止静默删空岛内全部数据展示与录入入口。

---

### 4.5 `holm-storage`：二期同步前瞻表结构与无损 Time Machine（修复 P0-4）

```sql
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;

CREATE TABLE islands (
    island_id    TEXT PRIMARY KEY,
    name         TEXT NOT NULL,
    head_rev_id  TEXT NOT NULL,
    created_at   INTEGER NOT NULL,
    updated_at   INTEGER NOT NULL,
    archived_at  INTEGER
);

CREATE TABLE revisions (
    rev_id        TEXT PRIMARY KEY,          -- ULID，跨端离线建版永不撞主键
    island_id     TEXT NOT NULL REFERENCES islands(island_id),
    parent_rev_id TEXT,
    schema_rev    INTEGER NOT NULL,          -- 单调递增，回滚亦分配新值不复用
    ir_json       TEXT NOT NULL,
    patch_json    TEXT,
    summary       TEXT NOT NULL,
    created_at    INTEGER NOT NULL
);

CREATE TABLE records (
    island_id       TEXT NOT NULL,
    entity          TEXT NOT NULL,
    record_id       TEXT NOT NULL,           -- ULID
    schema_rev      INTEGER NOT NULL,
    payload_json    TEXT NOT NULL,           -- 业务字段 JSON（旧版不识别字段安全保留不删）
    field_hlcs_json TEXT NOT NULL DEFAULT '{}', -- 预留字段级 HLC，二期字段级 LWW 同步零返工
    idx_text_1      TEXT,                    -- 仅由 FieldSpec.index_slot = "text_1" 显式绑定
    idx_num_1       REAL,                    -- 仅由 FieldSpec.index_slot = "num_1" 显式绑定
    idx_ts_1        INTEGER,                 -- 仅由 FieldSpec.index_slot = "ts_1" 显式绑定
    hlc_ts          TEXT NOT NULL,           -- 行级 HLC
    created_at      INTEGER NOT NULL,
    updated_at      INTEGER NOT NULL,
    deleted_at      INTEGER,                 -- 软删除墓碑
    PRIMARY KEY (island_id, entity, record_id)
);

-- 本地增量操作日志（一期只写不上传，二期直接加密推送至 E2EE Sync Relay）
CREATE TABLE oplog (
    op_id        TEXT PRIMARY KEY,           -- ULID
    island_id    TEXT NOT NULL,
    hlc_ts       TEXT NOT NULL,
    op_kind      TEXT NOT NULL,              -- 'record_upsert' | 'record_delete' | 'revision_commit'
    payload_json TEXT NOT NULL,
    synced_at    INTEGER                     -- NULL 表示待同步
);
```

- **固定 `index_slot` 绑定**：仅当字段显式声明 `index_slot: ts_1 | num_1 | text_1` 时绑定对应索引列，新增字段永不静默抢占已有索引槽位。
- **Time Machine 安全回滚**：回滚同样须通过 **Gate 2 + Gate 3（Shadow Dry-Run）**，确认当前真实数据可被目标历史版本无损渲染后，追加一条新的 Head Revision（分配新 ULID 与新单调 `schema_rev`），`records` 表一行不删；读记录时对缺失字段自动用当前 Schema `default` 补齐。
- **Day-1 逃生舱**：提供 `export_island_json(island_id)` 一键导出完整 `revisions` + `records`。

---

### 4.6 `holm-agent-bridge`：控制反转 Step Loop 状态机（修复 P0-1）

彻底抛弃跨 FFI 异步回调，由 Swift 原生 `async/await` 驱动纯同步 Rust 状态机：

```rust
// 暴露给 UniFFI 的纯同步状态机接口（零 tokio、零信号量、零死锁）
pub enum ShapeStep {
    NeedLlm {
        session_id: String,
        attempt: u8,          // 1..=3（首次 + 最多 2 次自愈）
        stage_label: String,  // 如 "正在生成修改方案" / "正在自动修复校验问题 (1/2)"
        system_prompt: String,
        user_prompt: String,
    },
    ReadyForPreview {
        session_id: String,
        summary: String,
        change_items: Vec<ChangeSummaryItem>,
        preview_arena: ResolvedArena, // 在内存 Shadow DB 用真实数据渲染的预览树
    },
    Failed {
        message: String,
        diagnostics: Vec<DiagnosticError>,
    },
}

// 驱动流程（Swift 侧伪代码，原生支持 Task 取消）：
// var step = try await engine.beginShape(req)
// while case let .needLlm(sessionId, _, stage, sys, user) = step {
//     try Task.checkCancellation()
//     uiStage = stage
//     let raw = try await openAIClient.complete(system: sys, user: user) // 原生 async URLSession
//     step = try await engine.stepShape(sessionId: sessionId, rawLlmOutput: raw)
// }
```

- **隐私零泄漏**：`begin_shape` 仅打包最小化局部 IR（由「AI 修改」传入 `ir_node_id` 裁剪子树 + 祖先路径 + 关联 Query/Action）+ `SchemaSpec` + 端侧生成的 ≤ 3 条合成假数据，真实记录永不入 Prompt。
- **10 条核心确定性 Eval**（`evals/core_deterministic_cases.json`，进 `cargo test`）：覆盖 3 种子岛 L1/L2 Patch、L3 建岛与 2 条对抗自愈（Mock LLM 首次故意出错 → 校验拦截 → 二次自愈通过）。

---

## 5. 务实 3 周执行计划（已瘦身对齐真实人力）

| 周次 | 核心工程交付 | 验收检查点 |
| --- | --- | --- |
| **Week 1：Walking Skeleton + Rust 核心底座** | **Day 1**：升 Rust 1.82+，搭 Workspace + 空白 `holm-ffi` 跑通 `build-xcframework.sh` & Xcode 26.6 Swift 6.3.3 编译；**Day 2~5**：完成 `holm-ir`、`holm-expr`（含 `streak` / 月份函数 / 时间标签）、`holm-storage`（含 `field_hlcs`、`oplog`、固定 `index_slot`、`Backup` 克隆、JSON 导出）、`holm-runtime`（Query DAG + 扁平 `ResolvedArena`）及 3 个 Seed JSON | XCFramework 与 Xcode 空壳 Day 1 即绿；Week 1 末 `cargo test` 跑通 3 种子岛全部核心读写、公式与导出 |
| **Week 2：四道闸门 + Step Loop 自愈 + FFI 联调** | 完成 `holm-validator`（四道闸门 + 页级 Shadow Dry-Run + 强脱敏）、`holm-agent-bridge`（脱敏裁剪 + Step Loop 无回调状态机 + L3 建岛 + 10 条确定性 Eval）、`holm-ffi` 完整绑定与 `HolmEngineService` Swift Actor 封装 | 对抗错误 Patch 在 < 50ms 内精准拦截并自愈；10 条确定性 Eval 全绿；Swift 侧 `swift test` 跑通端到端无 UI 集成测试 |
| **Week 3：Apple 双端薄壳 + 7 天狗粮启动** | 完成 `HolmKit` 16 原语纯渲染器、`FormDraftStore`、`snapshot_seq` 与 120ms 搜索防抖、卡片轻量「AI 修改」入口、Ghost 沙箱预览 + 变更摘要条、Error Boundary、Time Machine UI；完成 iOS + macOS `HolmApp`（OpenAI Compatible BYOK + Keychain + JSON 导出） | Mac + iPhone 真机/模拟器流畅运行 3 种子岛，6 类端到端闭环验收通过，正式开始 7 天狗粮自测 |

---

## 6. 待 Owner 最终放行的确认项

- ✅ **一期范围**（已确认）：Rust 内核 + Apple 双端（iOS/macOS）+ BYOK Shaper。
- ⏳ **1. v3 方案与 3 周裁剪定稿放行**：是否认可上述 6 项 P0 修复 + 3 周务实裁剪（先接 OpenAI Compatible 单协议、轻量卡片「AI 修改」替代全树框选、macOS 先单窗口），直接锁版启动 Week 1 Day 1？
- ⏳ **2. 仓库设置与既有 POC**：`tony-sha/holm` 保持 `private` 从零新建，还是改 `public` / 迁入已有 1 天 POC？
- ⏳ **3. Apple 最低部署版本**：确认 **iOS 18.0+ / macOS 15.0+**？
