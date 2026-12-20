# Holm 方向 1：macOS 桌面日用爽感打透工程详细设计方案

- **状态**：Design v2（已吸收独立只读审查全部 4 项 P0 + 6 项 P1 + 5 项 P2 修复）— 待 Owner 最终放行
- **上位文档**：[phase-1-design.md](./phase-1-design.md)（v3）、[model-hub-design.md](./model-hub-design.md)（v2）
- **适用范围**：Rust 共享内核（`holm-ir`、`holm-runtime`、`holm-agent-bridge`、`holm-ffi`）与 Apple 双端（`HolmKit`、`HolmApp`，重点打透 macOS 15+ 桌面体验，同时保证 iOS 18+ 编译与单列语义完整）
- **架构铁律**：
  1. **Rust 零 `tokio` / 零异步回调**：所有存储与 Shaper 状态机保持纯同步执行。
  2. **扁平 UniFFI**：跨 FFI 严禁 `serde_json::Value` 与递归类型，仅使用平铺 `Record` / `Enum`。
  3. **Swift 6 严格并发零告警**：全链路通过 `swift test -Xswiftc -warnings-as-errors`、`HolmMacApp` 与 iOS 18 Simulator `swiftc -typecheck -swift-version 6 -warnings-as-errors`。

---

## 0. 设计审查修订摘要（v1 → v2）

本版本针对独立只读设计审查报告指出的 **4 项 P0 阻塞问题**、**6 项 P1 隐患**与 **5 项 P2 一致性优化**完成全量修订：

| 编号 | 原设计缺陷 | v2 确定性工程解法 |
| --- | --- | --- |
| **P0-1** | 缺少 `cancel_refine` FFI；追问期取消/异常调用 `discardShape` 会误删第 1 轮有效预览或滞留 `in_flight = true` | 新增 `cancel_refine(session_id)`（仅复位 `in_flight` 并保留 `pending_commit`）；`instruction_history`/`accumulated_patch_ops`/`refinement_round` 仅在成功时原子推进；`step_shape` 自愈使用 `active_user_prompt`；`ShaperCoordinator` 追问失败/取消调用 `cancelRefine` 并支持恢复上一轮预览 |
| **P0-2** | `habit_pulse` 的 `⌘↵` 与同窗 Inspector 内的 Shaper `⌘↵` 冲突；`isShortcutSuppressed` 漏掉模态弹窗与推入页 | 补全 `isSettingsPresented` / `isTimeMachinePresented` / `exportedJsonContent != nil` / `pendingConfirmation != nil` / `!navigationPath.isEmpty` / `isShaperPresented` 为抑制条件；`.preview` 态隐藏 Shaper 顶部 `actionControls`，保证全窗至多只有一个有效 `⌘↵` |
| **P0-3** | `WindowGroup` 默认 `File -> New Window (⌘N)` 抢占种子 `cmd+n`；`NSApp.windows` 过滤易误命中 `Settings` 或 Menu Bar 面板 | macOS 主窗改用单窗 `Window("Holm", id: "main")` 并配合 `CommandGroup(replacing: .newItem) {}`；主 `NSWindow` 显式标记 `identifier = "holm.main"`，`HolmMacWindowController` 精确匹配可见/最小化主窗，否则 `openWindow(id: "main")` |
| **P0-4** | `load_menubar_snapshot` 漏传 `view_state` 与 `snapshot_seq`；Menu Bar 未预热且同岛动作会洗掉主窗口筛选状态 | 冻结 `load_menubar_snapshot(island_id, view_state, snapshot_seq, now_ms, tz_offset_secs)`；同岛透传 `store.viewState`，异岛维护 `menuBarViewStates`；`bootstrapAndLoad()` 后立即预热 `menuBarSnapshot` 并受 `snapshotSeq` 门控 |
| **P1-1** | `DesktopLayoutPlanner` 未定义 `.full` 分段保序规则，左侧容器规则漏判 `MetricGrid` / `MetricCard` | 输出改为保序分段 `[DesktopLayoutSegment]`（`.fullWidth` 与 `.twoColumn`）；将纯指标容器纳入左侧语义规则 |
| **P1-2** | 双栏/单列切换重建输入视图时，`IslandStore.focusedFieldCount` 可能泄漏并永久暂停 `TemporalRefreshDriver` | 将 `focusedFieldCount` 升级为 `focusedRenderIds: Set<String>`，并在 `HolmSearchBarView` / `HolmFieldInputView` 的 `.onDisappear` 强制释放焦点 |
| **P1-3** | L3（`CreateIsland`）二轮追问在 `evaluate_llm_attempt` 与 `build_diff_and_summary` 按 `session.mode` 分支会报错 | 改为按 `working_base_ir.is_some()` 判定期望 `ShapeOutput::Patch`，并按 `original_base_ir.is_some()` 计算累计 Diff 或 L3 追问摘要 |
| **P1-4** | 从 `ShaperOverlayView` 启动 0-Key Demo 时未强制切岛、清状态与走 `FullL2`，可能污染非咖啡因岛或二次失败 | 统一由 `HolmAppModel.runShaperDemo()` 编排：先切至 `caffeine_tracker`、重置 `daily_limit_mg` 态、强制 `targetIrNodeId = nil`（`FullL2` 上下文），再启动 Demo |
| **P1-5** | `HolmShortcutParser` 未收紧无修饰符特殊键；`patch.rs` `UiUpdateNode` 会因 `allowed_patch_fields()` 拦截 `ViewNode.column` | 明确仅 `escape` 允许无修饰符（`space`/`tab`/`delete`/`enter`/方向键均须带修饰键）；`patch.rs` 显式放行 `ViewNode.column` |
| **P1-6** | WS-A 漏列 `error.rs` / `lib.rs`；`LiveHolmEngineClient` 重建节点未保留 `desktopColumn`；`ByokSettingsView` 与 `DragGesture` 细节隐患 | 补全 WS-A/B/C 文件清单；`mapResolvedArena` 保留 `desktopColumn`；新增 `init` 参数均带默认值以兼容 iOS；`ByokSettingsView` macOS 端采用 `TabView`；`DragGesture` 不挂在 SwiftUI `Button` 上 |
| **P2-1~5** | 提交同步分散、`patch_json` 回放边界、列宽比例不一致、`MenuBarSnapshot` 缺定义、`⌘,` 语义对齐 | 收敛 `HolmAppModel.applyShaperPreview()`；明确 `patch_json` 审计语义；列宽统一 50% / 50%；冻结 `MenuBarSnapshot` 与 `StepLoopTrackingEngine`；对齐 `⌘,` 提示与双设置入口 |

---

## 1. 现状痛点与本轮设计目标

基于当前 `main` 分支代码基线，Holm 已具备完整的 3 种子岛、Step Loop Shaper、Model Hub 多渠道配置与 Time Machine 回滚能力，但在 macOS 日常桌面高频使用中存在 **4 处核心体验断层**：

1. **宽屏留白与 IR 桌面线索空转**：3 个内置种子岛（`caffeine_tracker`、`daily_ledger`、`habit_pulse`）均已声明 `"desktop_layout": "two_column"` 且关键按钮已附带 `"shortcut": "cmd+n"` / `"cmd+enter"`，但 [`HolmPageView`](../apple/HolmKit/Sources/HolmKit/Primitives/LayoutPrimitives.swift) 仍以单列 `LazyVStack` 渲染，[`HolmButtonView` 与 `HolmIconButtonView`](../apple/HolmKit/Sources/HolmKit/Primitives/InteractivePrimitives.swift) 也尚未消费 `props.shortcut`，同时缺少快速跳岛与全局指令的 `⌘K` 命令面板。
2. **高频微交互必须打开主窗口**：咖啡因打卡、习惯签到等「3 秒完成」动作当前必须切回主窗口才能点击，缺乏 macOS 菜单栏常驻胶囊（`MenuBarExtra`）与实时指标摘要。
3. **Shaper 预览态单轮一次性、缺乏对比与零门槛体验**：当前 [`ShaperSessionStore`](../crates/holm-agent-bridge/src/shaper.rs) 在 `pending_commit.is_some()` 时禁止继续推进同一会话（`SessionAlreadyReady`），用户发现预览不理想只能「放弃重来」；[`GhostPreviewBanner`](../apple/HolmKit/Sources/HolmKit/Shaper/GhostPreviewBanner.swift) 位于顶部且无法按住对比原版；未配置 API Key 的新访客无法零成本体验真实沙箱塑形与 Time Machine 闭环。

### 本轮交付目标

| 模块 | 核心体验升级 | 关键技术契约 |
| --- | --- | --- |
| **1. 桌面空间效率与键盘流** | 宽屏（`width >= 820pt`）语义双栏排版、IR `shortcut` 真正触发、`⌘K` 模糊命令面板全键盘驱动 | `DesktopLayout` 兼容 `split_2col`、`DesktopLayoutPlanner`、`HolmShortcutParser`、`CommandPaletteView` |
| **2. Menu Bar 常驻微视图** | 菜单栏实时显示钉选岛屿指标（`☕ 150mg` / `🔥 3天`），Popover 内一键打卡并毫秒级同步主窗口 | `extract_menubar_snapshot`、`MenuBarExtra(.window)`、主窗口与 Menu Bar 共享同一 `HolmAppModel` / `HolmEngineService` |
| **3. Shaper 体验闭环** | 预览态多轮追问叠加并合并单条 Revision、固定底部条按住对比原版、免 Key 真实全链路 Demo | `ShaperSessionStore::refine_shape` / `cancel_refine`、累计 `IrDiff`、`DemoScriptedLlmClient` |

---

## 2. 模块一：宽屏双栏布局 + IR 快捷键生效 + `⌘K` 命令面板

### 2.1 宽屏双栏布局（`Page.desktop_layout`）

#### 2.1.1 IR 与 FFI 兼容性扩展

1. **`DesktopLayout` 别名兼容**（[`crates/holm-ir/src/ir.rs`](../crates/holm-ir/src/ir.rs)）：
   - 保留 `SingleColumn`（`"single_column"`）、`TwoColumn`（`"two_column"`）、`Split`（`"split"`）。
   - 为 `TwoColumn` 增加 `#[serde(alias = "split_2col")]`，确保已有及外部 IR 中的 `"split_2col"` 无缝反序列化为 `DesktopLayout::TwoColumn`。
2. **可选显式分栏提示 `ViewNode.column`**：
   - 新增枚举 `DesktopColumn { Left, Right, Full }`（`#[serde(rename_all = "snake_case")]`），并在 [`crates/holm-ir/src/lib.rs`](../crates/holm-ir/src/lib.rs) 中公开重导出。
   - 在 `ViewNode` 上新增可选字段 `#[serde(default, skip_serializing_if = "Option::is_none")] pub column: Option<DesktopColumn>`（仅在作为 `Page.children` 直接子节点时参与布局规划，其余层级忽略，不破坏既有 JSON 兼容性）。
   - 在 [`crates/holm-runtime/src/arena.rs`](../crates/holm-runtime/src/arena.rs) 中将 `ViewNode.column` 透传到 `FlatResolvedNode.desktop_column: Option<DesktopColumn>`，经 `FfiDesktopColumn` 扁平导出至 Swift `FlatResolvedNode.desktopColumn`。
   - **Patch 放行路径**：[`crates/holm-ir/src/patch.rs`](../crates/holm-ir/src/patch.rs) 中 `PatchOp::UiUpdateNode` 校验 `props_patch` 键名时，除调用 `target.kind.allowed_patch_fields()` 外，显式允许 `"column"`（即 `key == "column" || allowed.contains(&key.as_str())`），并通过 RFC 7396 合并与反序列化强校验其值为 `"left" | "right" | "full" | null`。

#### 2.1.2 确定性自动分栏算法（`DesktopLayoutPlanner`）

在 `HolmKit` 新增纯函数规划器 `DesktopLayoutPlanner`（无状态、`Sendable`，便于单测覆盖），仅在 `#if os(macOS)` 且满足以下全部条件时启用双栏：
- `props.desktopLayout` 为 `"two_column"`、`"split"` 或 `"split_2col"`；
- 当前容器可用宽度 `availableWidth >= 820`（注：默认窗口宽 `1080pt`，减去侧边栏 `~250pt` 后详情区约 `830pt`，默认窗口收起 Inspector 时恰好展开双栏；展开 `340pt` Shaper Inspector 后详情区约 `490pt < 820pt`，自动丝滑退回单列）。
- `iOS` 端及窄屏始终走单列布局。

**输出模型（保序分段，支持 `.full` 通栏）**：

```swift
public enum DesktopLayoutSegment: Equatable, Sendable {
    case fullWidth(FlatResolvedNode)
    case twoColumn(left: [FlatResolvedNode], right: [FlatResolvedNode])
}
```

**规划步骤（完全确定性，保序且不丢节点）**：

1. **提取顶层子节点并按 `.full` 切分段**：
   - 按 `Page.children` 原始顺序遍历 `topLevelChildren`。
   - 遇到 `node.desktopColumn == .full` 时，先收束当前累积的左右缓冲段（执行步骤 3 平衡规则后生成 `.twoColumn` 或退化 `.fullWidth`），再发出 `.fullWidth(node)`，随后开启新一段左右缓冲。
2. **显式提示优先 + 语义分类**（针对非 `.full` 节点）：
   - 若 `node.desktopColumn == .left` 或 `.right`，直接归入对应栏；
   - 否则按节点子树语义递归判定默认归属：
     - **左侧栏（概览与洞察 `left`）**：`MetricGrid`、`MetricCard`、`Chart`，或内部包含 `Chart` / `MetricGrid` / `MetricCard` 且**不含** `List` / `Form` / `SearchBar` / `ActionChips` 的 `Section` / `VStack` / `HStack`。
     - **右侧栏（交互与明细 `right`）**：`SearchBar`、`ActionChips`、`Button`、`Form`、`List`，或内部包含 `List` / `Form` / `SearchBar` / `ActionChips` 的容器。
     - **兜底**：其余纯 `Text` 或未归类容器优先归入当前节点数较少的一侧。
3. **双列表失衡与单侧空列保护（Balance Pass）**：
   - 对每一段待收束的 `(left, right)`：
     - 若 `right` 中包含 `List` 的 `Section` 数量 `>= 2`，且 `left` 中节点数 `<= 1` 且无 `Chart`（典型场景：`daily_ledger` 左栏只有 `ledger_metrics`，右栏同时出现 `ledger_search_bar`、`kind_filter_chips`、`sec_category_breakdown`、`sec_transactions`），将第一个不含 `SearchBar` 的摘要型 `List` 分区（`sec_category_breakdown`）提升至 `left`，使左栏展示「月度指标 + 分类占比进度条」，右栏展示「搜索 + 类型筛选 + 收支明细列表」。
     - 若最终 `left.isEmpty` 或 `right.isEmpty`（例如仅含单一组件的自定义岛、或 `Form` Sheet 场景），按原始顺序将该段全部节点拆为 `.fullWidth` 段，彻底避免出现半屏空白列。

**三座内置种子岛在双栏下的实际渲染效果预演（均分 50% / 50% 弹性双栏）**：

| 种子岛 | 左栏（概览与趋势 · 50% 弹性宽） | 右栏（快捷录入与明细 · 50% 弹性宽） |
| --- | --- | --- |
| `caffeine_tracker` | `today_metrics`（体内残留 / 今日累计）→ `sec_trend_chart`（近 7 日柱状图 + 阈值线） | `sec_quick_add`（快捷打卡芯片）→ `sec_today_list`（今日记录列表） |
| `daily_ledger` | `ledger_metrics`（本月支出 / 本月收入）→ `sec_category_breakdown`（支出分类占比进度条） | `ledger_search_bar` → `kind_filter_chips` → `sec_transactions`（收支明细列表） |
| `habit_pulse` | `habit_metrics`（连续打卡 / 累计完成）→ `sec_habit_trend`（近 7 日打卡趋势） | `habit_selector_chips` → `btn_toggle_today` → `sec_checkin_history` |

#### 2.1.3 宽度感知防抖动与焦点防泄漏

1. **零抖动宽度感知**：在 [`HolmPageView`](../apple/HolmKit/Sources/HolmKit/Primitives/LayoutPrimitives.swift) 的 `ScrollView` 外层挂载 macOS 15+ 原生：
   ```swift
   .onGeometryChange(for: Bool.self) { proxy in
       proxy.size.width >= 820
   } action: { _, isWide in
       isWideLayout = isWide
   }
   ```
   利用 `Bool` 的 `Equatable` 去重特性，仅在跨越 `820pt` 阈值时切换 `isWideLayout`，窗口拖拽过程中零逐像素重排，且绝不外包 `GeometryReader` 干扰 `ScrollView` 尺寸协商。
2. **双栏布局实现**：遍历 `DesktopLayoutPlanner.plan(...)` 输出的 `[DesktopLayoutSegment]`：
   - `.fullWidth(node)` 直接渲染 `ArenaNodeView(node: node, context: context)`；
   - `.twoColumn(left, right)` 渲染为 `HStack(alignment: .top, spacing: DesignTokens.Spacing.lg)`，左右各包裹独立 `LazyVStack(alignment: .leading, spacing: DesignTokens.Spacing.lg).frame(maxWidth: .infinity, alignment: .topLeading)`（即等宽 50% / 50% 弹性双栏）。
3. **跨布局切换焦点防泄漏（P1-2 修复）**：
   - 将 [`IslandStore`](../apple/HolmKit/Sources/HolmKit/State/IslandStore.swift) 的 `focusedFieldCount: Int` 替换为 `private var focusedRenderIds: Set<String> = []`，`setInputFocused(_ focused: Bool, renderId: String)` 按 `renderId` 幂等插入或移除（保留无 `renderId` 兼容重载映射到 `"__legacy__"`）。
   - 在 [`HolmSearchBarView` 与 `HolmFieldInputView`](../apple/HolmKit/Sources/HolmKit/Primitives/InteractivePrimitives.swift) 增加 `.onDisappear { context.store.setInputFocused(false, renderId: renderId) }`，确保双栏/单列切换重建子树时不会遗留虚假聚焦计数从而永久暂停 `TemporalRefreshDriver`。

---

### 2.2 IR 快捷键真正绑定（`HolmShortcutParser`）

#### 2.2.1 语法解析与系统冲突黑名单

在 `HolmKit/Primitives/HolmShortcutParser.swift` 新增纯解析器：

```swift
public struct ParsedKeyboardShortcut: Equatable, Sendable {
    public let key: KeyEquivalent
    public let modifiers: EventModifiers
    public let displayBadge: String // 如 "⌘N" / "⌘↵" / "⌘⇧R"
}
```

- **解析规则**：
  1. 转小写、按 `+` 拆分并去空白；空串或无效 token 返回 `nil`。
  2. 修饰键映射：`cmd` / `command` → `.command`，`shift` → `.shift`，`opt` / `option` / `alt` → `.option`，`ctrl` / `control` → `.control`。
  3. **无修饰符防劫持白名单（P1-5 收口）**：
     - 仅 `"escape"` / `"esc"` 允许无修饰符；
     - **`"space"`、`"tab"`、`"delete"`、`"backspace"`、`"enter"` / `"return"` 及方向键若未携带任何修饰键，一律返回 `nil`**（防止与空格翻页/确认、Tab 切焦点、退格删字、回车提交/IME 选词冲突）；
     - 若表达式未包含任何修饰键且按键为单字符字母/数字（如 `"n"`，兼容 [`PreviewMockEngineClient.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/PreviewMockEngineClient.swift) 遗留写法），自动补 `.command`（映射为 `⌘N`），绝不注册裸字母快捷键。
  4. 主键映射：`enter` / `return` → `.return`、`esc` / `escape` → `.escape`、`space` → `.space`、`tab` → `.tab`、`delete` / `backspace` → `.delete`、`up`/`down`/`left`/`right` → 方向键、单 ASCII 字母/数字/常用标点 → `KeyEquivalent(char)`。
- **系统与宿主保留快捷键黑名单（强制屏蔽）**：
  - macOS 系统保留：`cmd+q`、`cmd+w`、`cmd+h`、`cmd+m`、`cmd+c`、`cmd+v`、`cmd+x`、`cmd+a`、`cmd+z`、`cmd+shift+z`、`cmd+,`、`cmd+tab`。
  - Holm 全局保留：`cmd+k`（命令面板）、`cmd+j`（Shaper Inspector）、`cmd+shift+n`（新建 AI 岛屿）、`cmd+shift+t`（Time Machine）。
  - 命中黑名单时 `HolmShortcutParser.parse(...)` 返回 `nil`，静默降级为无快捷键按钮。

#### 2.2.2 宿主 `⌘N` 解绑与同窗快捷键抑制规则（P0-2 / P0-3）

1. **解除 macOS 默认 `⌘N` 抢占（P0-3）**：
   - 在 [`HolmApp.swift`](../apple/HolmApp/Shared/HolmApp.swift) 中将 macOS 主窗口场景改为 `Window("Holm", id: "main")` 并在 `.commands` 中加入 `CommandGroup(replacing: .newItem) {}`，彻底移除系统 `File -> New Window (⌘N)` 菜单项，将 `⌘N` 完整让渡给岛屿工具栏的 `shortcut: "cmd+n"`。
2. **完整模态与同窗抑制条件（P0-2）**：
   - 在 [`RenderContext`](../apple/HolmKit/Sources/HolmKit/Primitives/RenderContext.swift) 新增 `public let isShortcutSuppressed: Bool`（默认 `false`），在 [`ArenaRootView.init`](../apple/HolmKit/Sources/HolmKit/Primitives/ArenaRenderer.swift) 新增 `isShortcutSuppressed: Bool = false`（保持默认值以兼容 iOS 调用方）。
   - 在 [`IslandDetailContainer.swift`](../apple/HolmApp/Shared/IslandDetailContainer.swift) 中，底层主页面 `ArenaRootView` 当且仅当以下任一条件成立时传 `isShortcutSuppressed = true`：
     1. `isPreviewMode == true`（Ghost 预览或原版对比）；
     2. `appModel.store.presentedSheet != nil`（表单 Sheet 展开）；
     3. `appModel.store.pendingConfirmation != nil`（删除/确认框展开）；
     4. `!appModel.store.navigationPath.isEmpty`（已 push 进入子页面，避免首页 `⌘N` 穿透触发）；
     5. `appModel.isCommandPalettePresented`（`⌘K` 命令面板开启）；
     6. `appModel.isSettingsPresented`（模型/设置 Sheet 开启）；
     7. `appModel.isTimeMachinePresented`（Time Machine Sheet 开启）；
     8. `appModel.exportedJsonContent != nil`（JSON 导出 Sheet 开启）；
     9. `appModel.isShaperPresented`（macOS `.inspector` 与主页面同属一个 `NSWindow`，打开 Shaper Inspector 期间强制抑制底层岛屿 `⌘↵`/`⌘N`，确保 `habit_pulse` 的 `btn_toggle_today` 绝不与 Shaper 的「生成 / 追加微调 `⌘↵`」冲突！）。
   - 在 `HolmButtonView` 与 `HolmIconButtonView` 中：仅当 `!context.isPreviewMode && !context.isShortcutSuppressed && !props.disabled` 且 `HolmShortcutParser.parse(props.shortcut)` 非空时才挂载 `.keyboardShortcut(parsed.key, modifiers: parsed.modifiers)`；Tooltip 自动附带 `(\(parsed.displayBadge))`。

---

### 2.3 `⌘K` 快速命令面板（`CommandPaletteView`）

#### 2.3.1 入口与全局状态

- 在 `HolmAppModel`（[`apple/HolmApp/Shared/HolmApp.swift`](../apple/HolmApp/Shared/HolmApp.swift)）新增：
  - `public var isCommandPalettePresented: Bool = false`
  - `public func toggleCommandPalette()`
- 在 `HolmApp` `.commands`（`#if os(macOS)`）注册：
  ```swift
  Button("快速命令面板") {
      appModel.toggleCommandPalette()
  }
  .keyboardShortcut("k", modifiers: .command)
  ```
- 同时在 [`HolmMacRootView`](../apple/HolmApp/macOS/HolmMacRootView.swift) 顶部工具栏加入轻量 `⌘K` 搜索入口按钮（`.help("打开快速命令面板 (⌘K)")`），兼顾鼠标用户。

#### 2.3.2 命令条目与模糊匹配器（`CommandPaletteMatcher`）

在 `HolmKit/DesignSystem/CommandPaletteMatcher.swift` 新增纯结构化模型与匹配引擎：

```swift
public enum CommandPaletteAction: Sendable, Equatable {
    case switchIsland(islandId: String)
    case createNewIsland
    case toggleShaper
    case openModelHub
    case exportCurrentIslandJson
    case openTimeMachine
    case togglePinCurrentIslandToMenuBar
    case runShaperDemo
}

public struct CommandPaletteItem: Identifiable, Sendable, Equatable {
    public enum Group: Sendable, Equatable { case islands, commands }
    public let id: String
    public let group: Group
    public let title: String
    public let subtitle: String
    public let systemImage: String
    public let shortcutHint: String?
    public let keywords: [String]
    public let isEnabled: Bool
    public let action: CommandPaletteAction
}
```

- **动态组装逻辑**：
  1. **岛屿切换组（`islands`）**：遍历 `appModel.store.islands`，展示图标、名称、`v{schemaRev} · {recordCount} 条记录`，当前激活小岛标注 `当前` 标签，若该岛被钉选至菜单栏则附小钉子徽章。
  2. **全局指令组（`commands`）**：
     - 「新建自定义小岛 (L3)」(`⌘⇧N`)
     - 「打开 / 收起 Shaper 面板」(`⌘J`)
     - 「打开 Model Hub 模型与渠道中心」(`⌘,` — 副标题标注「亦可使用系统设置 ⌘, 调整桌面菜单栏」，在面板内打开主窗设置页 `isSettingsPresented = true`)
     - 「打开 Time Machine 版本历史」(`⌘⇧T`，无当前岛屿时 `isEnabled = false`)
     - 「导出当前岛屿 JSON」（无当前岛屿时 `isEnabled = false`）
     - 「在菜单栏钉选 / 取消钉选当前小岛」
     - 「试玩 AI 塑形演示（免 Key）」
- **模糊搜索评分（`CommandPaletteMatcher.filter(items:query:)`）**：
  - 空查询时按「当前小岛 → 其余小岛 → 全局指令」展示全部可用项。
  - 非空查询时支持：精确前缀匹配（权重最高）> 连续子串匹配 > 顺序字符子序列匹配（如 `"kf"` / `"kfy"` / `"caff"` / `"tm"` 匹配 `"Time Machine"`、`keywords` 含拼音首字母与英文别名），不区分大小写，返回确定性降序列表。

#### 2.3.3 浮层呈现与全键盘交互（IME 安全）

- **呈现方式**：在 `HolmMacRootView` 顶层叠加居中浮层（宽 `560pt`、最大高 `420pt`、`.regularMaterial` 圆角卡片 + 半透明点击即关遮罩）。
- **全键盘导航**：
  - 面板出现时立即通过 `@FocusState` 聚焦顶部搜索 `TextField`。
  - `.onKeyPress(.upArrow)` / `.onKeyPress(.downArrow)`：边界移动 `selectedItemId`（跳过禁用项），配合 `ScrollViewReader.scrollTo(selectedItemId, anchor: .center)` 自动滚入视口。
  - **IME 安全回车**：在 `TextField` 上使用 `.onSubmit`（macOS 中文输入法组词态按 Enter 仅确认候选词，不会触发 `.onSubmit`；仅在非组词态按 Enter 才触发执行选中命令并关闭面板）。
  - `.onKeyPress(.escape)`：立即关闭面板并清空临时查询词。

---

## 3. 模块二：macOS Menu Bar 常驻微视图（`MenuBarExtra`）

### 3.1 `integrations.menubar_pill` 契约与 Rust 摘要提取

#### 3.1.1 IR 兼容性设计

当前 [`IslandIr.integrations`](../crates/holm-ir/src/ir.rs) 为 `Option<String>`。为同时兼容「JSON 字符串」与种子/外部工具传入的「内联 JSON 对象」，在 `crates/holm-ir/src/ir.rs` 为 `integrations` 增加自定义反序列化器 `deserialize_optional_json_string`：
- 若输入 JSON 为 `null` → `None`；
- 若输入 JSON 为字符串 → 原样保留 `Some(s)`；
- 若输入 JSON 为对象（如 `"integrations": { "menubar_pill": { ... } }`）→ 序列化为紧凑 JSON 字符串 `Some(json_string)`。

从而在不修改 `IslandIr.integrations: Option<String>` 公开类型的情况下实现无缝兼容。

#### 3.1.2 `menubar_pill` JSON 格式与两级提取策略

```json
"integrations": {
  "menubar_pill": {
    "icon": "☕",
    "template": "{{queries.today_summary.active_mg}}mg"
  }
}
```

在 `crates/holm-runtime/src/menubar.rs` 新增纯同步函数 `extract_menubar_snapshot(ir, storage, island_id, view_state, clock, snapshot_seq)`：
1. 调用一次 `evaluate_queries` 与 `build_resolved_arena_with_queries` 构建该岛 `home` 视图的 `ResolvedArena`（受传入 `view_state` 与 `snapshot_seq` 驱动）。
2. **解析 `pill_icon` 与 `pill_text`**：
   - **路径 A（显式声明）**：尝试将 `ir.integrations` 解析为 `{ "menubar_pill": { "icon": Option<String>, "template": Option<String> } }`：
     - 若 `template` 非空且通过 `holm-expr::eval_template` 成功求值出非空结果（如 `"150mg"`、`"3天"`），采用该求值结果；
     - `pill_icon` 取声明的 `icon`（如 `"☕"` / `"🔥"`）。
   - **路径 B（自动回退，无 `menubar_pill` 或模板求值失败时）**：
     - 扫描 `home` `ResolvedArena` 中按前序排列的**第一张 `FlatNodeKind::MetricCard`**：
       - 提取其 `value` 并做紧凑化空白清洗（如 `"150 mg"` → `"150mg"`，`"3 天"` → `"3天"`，超过 18 字符截断并保留末位单位）；
       - 若整岛没有任何 `MetricCard`，回退显示 `ir.meta.name`。
     - `pill_icon` 为 `None`，Swift 侧使用 `ir.meta.icon` 对应的 SF Symbol。
3. **返回单一扁平 FFI 对象 `FfiMenuBarSnapshot`**：
   - 携带 `island_id`、`island_name`、`accent`、`sf_symbol`（`ir.meta.icon`）、`pill_icon`、`pill_text`、`home_arena: FfiResolvedArena`。
   - Popover 所需的**关键指标卡**（前 4 张 `MetricCard`）与**快捷按钮**（`ActionChips` 下所有 `ChipItem`，以及首页首个非破坏性 `Button` 如 `habit_pulse` 的 `btn_toggle_today`）直接由 Swift 从 `home_arena` 过滤提取，彻底零重复建模。

#### 3.1.3 种子同步与自动化校验

- 为 [`seeds/caffeine_tracker.json`](../seeds/caffeine_tracker.json) 补充 `"integrations": { "menubar_pill": { "icon": "☕", "template": "{{queries.today_summary.active_mg}}mg" } }`。
- 为 [`seeds/habit_pulse.json`](../seeds/habit_pulse.json) 补充 `"integrations": { "menubar_pill": { "icon": "🔥", "template": "{{queries.habit_summary.streak_days}}天" } }`。
- [`seeds/daily_ledger.json`](../seeds/daily_ledger.json) 刻意保持无 `integrations`，作为「自动提取首张 `MetricCard`（`¥...`）」的天然验证样本。
- 严格同步至 `apple/HolmKit/Sources/HolmKit/Resources/Seeds/*.json`，保证 [`scripts/check.sh`](../scripts/check.sh) 中的 `diff -u` 校验通过。

---

### 3.2 主窗口与 Menu Bar 共享单例及毫秒级双端同步架构

```mermaid
flowchart TB
    subgraph Singleton["HolmApp 唯一单例域 (@MainActor)"]
        AppModel["HolmAppModel (@Observable)\n• isMenuBarEnabled / pinnedIslandId\n• menuBarViewStates / latestMenuBarSeq\n• menuBarSnapshot: MenuBarSnapshot?"]
        EngineActor["actor HolmEngineService\n唯一 SQLite WAL 连接 + snapshotSeq 序列锁"]
        Store["IslandStore (@Observable)\n主窗口当前岛屿 arena + islands 列表"]
    end

    subgraph Surfaces["macOS 双界面挂载"]
        MainWin["Window (id: main)\nHolmMacRootView"]
        MenuBar["MenuBarExtra (.window)\nHolmMenuBarExtraView"]
    end

    MainWin -- "共享同一个 appModel" --> AppModel
    MenuBar -- "共享同一个 appModel" --> AppModel
    AppModel --> Store
    AppModel --> EngineActor
    Store --> EngineActor

    MenuBar -. "点击 + 冰美式 (120mg)" .-> Exec["appModel.executeMenuBarAction()"]
    Exec -- "1. 透传 viewState 写入 SQLite WAL" --> EngineActor
    Exec -- "2. 受 seq 门控刷新 menuBarSnapshot" --> AppModel
    Exec -- "3. 若 pinned == currentIslandId\n立即 applySnapshotIfNewer()" --> Store
    Store -- "毫秒级重绘主窗口" --> MainWin
```

#### 3.2.1 生命周期与主窗口精确唤醒（P0-3 / P0-4）

1. **幂等初始化与菜单栏预热（P0-4）**：
   - `HolmAppModel.bootstrapAndLoad()` 增加 `private var bootstrapTask: Task<Void, Never>?` / `hasBootstrapped: Bool` 幂等保护，同时挂载在 `Window.task` 与 `HolmMenuBarExtraView.task` 上。
   - **冷启动立即预热**：`bootstrapAndLoad()` 完成 `await store.loadIslands()` 后，若 `isMenuBarEnabled` 为真，立即执行 `await refreshMenuBarSnapshot()`，确保 App 启动完成即在系统菜单栏显示 `☕ 150mg`（无需等用户首次点击展开 `MenuBarExtra`）。
2. **主窗口唯一标识与精确唤醒（P0-3）**：
   - `HolmApp` macOS 场景改用 `Window("Holm", id: "main")`（配合 `CommandGroup(replacing: .newItem) {}`）。
   - `HolmMacRootView` 挂载轻量 `WindowIdentifierSetter`（`NSViewRepresentable`），在 `viewDidMoveToWindow` 时设置 `window.identifier = NSUserInterfaceItemIdentifier("holm.main")`。
   - `HolmMacAppDelegate.applicationShouldTerminateAfterLastWindowClosed` 已返回 `false`，关窗后 App 常驻菜单栏。
   - 点击 Menu Bar Popover 中的「打开 Holm 主窗口」时，`HolmMacWindowController.bringMainWindowToFront(openWindow:)`:
     1. 调用 `NSApplication.shared.activate()`；
     2. 严格按 `window.identifier?.rawValue == "holm.main" && (window.isVisible || window.isMiniaturized)` 查找主窗口，命中则 `deminiaturize(nil)` 并 `makeKeyAndOrderFront(nil)`；
     3. 否则调用 `@Environment(\.openWindow)` 的 `openWindow(id: "main")`，彻底杜绝误命中 `Settings` 窗口或 `MenuBarExtra` 面板窗口。
3. **钉选策略、偏好持久化与防锁死**：
   - `appModel.isMenuBarEnabled: Bool`（默认 `true`，`UserDefaults` key：`holm.macos.menubar.enabled`），绑定 `MenuBarExtra(isInserted: $appModel.isMenuBarEnabled)`。
   - `appModel.pinnedIslandId: String?`（`UserDefaults` key：`holm.macos.menubar.pinned_island_id`）；`effectivePinnedIslandId` 解析顺序：`pinnedIslandId`（若仍在 `store.islands` 中）→ `store.currentIslandId` → `store.islands.first?.islandId`。
   - **设置页 TabView 恢复开关（P1-6）**：由于 [`ModelHubSettingsView`](../apple/HolmKit/Sources/HolmKit/ModelHub/ModelHubSettingsView.swift) 内部自带 `NavigationStack` 与 `ScrollView`，[`ByokSettingsView.swift`](../apple/HolmApp/Shared/ByokSettingsView.swift) 在 `#if os(macOS)` 下使用 **`TabView`** 承载两个独立标签页：
     - Tab 1（`模型与渠道`）：`ModelHubSettingsView(store: appModel.modelHub)`（不外包 `ScrollView`）；
     - Tab 2（`桌面与菜单栏`）：轻量 `Form`，提供「在菜单栏显示 Holm 微视图」开关与「菜单栏钉选小岛」Picker，隐藏图标后随时可通过 `⌘,` 重新开启。

#### 3.2.2 双向同步与状态透传（P0-4 / P2-1）

- **单调序列号与状态透传**：
  - `HolmAppModel` 维护 `private var menuBarViewStates: [String: [String: HolmValue]] = [:]` 与 `private var latestMenuBarSnapshotSeq: UInt64 = 0`，所有 `refreshMenuBarSnapshot()` 仅接收 `snapshot.arena.snapshotSeq > latestMenuBarSnapshotSeq` 的结果，防止异步乱序回退。
  - 当 `effectivePinnedIslandId == store.currentIslandId` 时，`refreshMenuBarSnapshot()` 与 `executeMenuBarAction()` 均透传 **`store.viewState`**；当异岛钉选时，透传并回写 `menuBarViewStates[pinnedId]`。
- **Menu Bar → 主窗口**：
  - 若目标动作声明了 `confirm: ConfirmSpec` 或返回 `navigation`（如 `.sheet` / `.push` 打开表单）：先通过 `HolmMacWindowController` 唤醒主窗口、切换到 `effectivePinnedIslandId`，再交由 `store.triggerAction(...)` 在主窗口完成弹窗/导航。
  - 若为即时动作（`quick_add`、`toggle_today_checkin`、`set_state` 等）：
    1. 经 `engineService.executeAction(..., viewState: activeViewState)` 写入唯一 SQLite WAL；
    2. 若 `outcome.viewState` 非空，更新对应 `viewState`（同岛同步 `store.syncExternalViewState`，异岛写入 `menuBarViewStates[pinnedId]`）；
    3. 立即基于更新后的 `viewState` 刷新 `appModel.menuBarSnapshot`；
    4. 若 `effectivePinnedIslandId == store.currentIslandId` 且 `outcome.arena` 非空，调用 `store.applySnapshotIfNewer(arena)`；
    5. 调用 `store.refreshIslandsSummaryOnly()`（轻量静默更新侧边栏记录数，**不置位 `isLoading = true`**）。
- **主窗口 → Menu Bar（收敛提交入口 P2-1）**：
  - 将原先分散在 `IslandDetailContainer` 与 `ShaperOverlayView` 的预览提交逻辑统一收敛至 `HolmAppModel.applyShaperPreview() async throws -> RevisionInfo`。
  - `IslandStore` 在 `executeAction`（`mutated == true` 或 `viewState` 变更）、`selectIsland`、`rollbackToRevision` 后，以及 `HolmAppModel.applyShaperPreview()` 成功后，统一触发 `refreshMenuBarSnapshot()`。
- **菜单栏后台时间刷新**：
  - 当 `isMenuBarEnabled == true` 且 `menuBarSnapshot?.refreshPolicy == .onMinuteTick` 时，`HolmAppModel` 维护每 60 秒轻量刷新一次 `menuBarSnapshot`，即使主窗口关闭，菜单栏的 `☕ 150mg` 也会随时间自然衰减。

---

## 4. 模块三：Shaper 体验升级（多轮追问叠加 + 按住对比原版 + 免 Key 塑形 Demo）

### 4.1 Ghost 预览态多轮追问叠加（`refine_shape` & `cancel_refine`）

#### 4.1.1 核心语义：两级基线分离、原子推进与失败保留（P0-1 / P1-3 / P2-2）

重构 [`ShaperSessionStore`](../crates/holm-agent-bridge/src/shaper.rs) 内部状态，将「已生效预览态」与「进行中追问草稿态」严格隔离：

```rust
#[derive(Debug, Clone)]
struct PendingCommit {
    candidate_ir: IslandIr,
    patch_json: Option<String>,
    summary: String,
    is_create: bool,
    refinement_round: u32,
    instruction_history: Vec<String>,
    accumulated_patch_ops: Vec<PatchOp>,
}

#[derive(Debug, Clone)]
struct InFlightRefinement {
    working_base_ir: Option<IslandIr>,
    active_user_prompt: String,
    next_round: u32,
    pending_instruction: String,
    attempt: u8,
}

#[derive(Debug, Clone)]
struct ShaperSession {
    mode: ShapeMode,
    system_prompt: String,
    /// 会话开始前 SQLite 中已持久化的原始 IR（CreateIsland 为 None）
    original_base_ir: Option<IslandIr>,
    /// 最近一次已通过四道闸门的合法预览（在追问进行中、取消或失败时始终保留！）
    pending_commit: Option<PendingCommit>,
    /// 当前正在推进中的第 0 轮或第 k>=1 轮上下文；未处于追问/生成态时为 None
    in_flight: Option<InFlightRefinement>,
}
```

**关键状态转换规则**：

1. **`begin_shape`（第 0 轮）**：
   - `pending_commit = None`，`in_flight = Some(InFlightRefinement { working_base_ir: original_base_ir.clone(), active_user_prompt, next_round: 0, pending_instruction, attempt: 1 })`。
2. **`refine_shape`（第 `k >= 1` 轮追问）**（[`crates/holm-agent-bridge/src/shaper.rs`](../crates/holm-agent-bridge/src/shaper.rs)）：
   - 前置校验：必须 `session.in_flight.is_none()`（否则返回 `BridgeError::SessionBusy`）且 `session.pending_commit.is_some()`（否则返回 `BridgeError::SessionNotReady`）；校验 `follow_up_instruction.trim()` 非空。
   - 不改动 `session.pending_commit`！仅构造 `session.in_flight = Some(InFlightRefinement { working_base_ir: Some(prev.candidate_ir.clone()), ..., next_round: prev.refinement_round + 1, ... })`。
   - `build_refine_user_prompt` 生成追问 Prompt：基于 `prev.candidate_ir`（若指定 `selected_ir_node_id` 且存在于 `prev.candidate_ir` 则 L1 裁剪，若上一轮已重命名/移除该节点则降级为 `FullL2`）、`prev.instruction_history`、本轮 `follow_up_instruction` 与 `<= 3` 条本地合成样本。
3. **`evaluate_llm_attempt` 与 L3 追问兼容（P1-3）**：
   - **协议分发改为依据 `in_flight.working_base_ir.as_ref()`**：
     - `Some(working_base)` → 期望 `ShapeOutput::Patch(bundle)`（同时覆盖 `PatchIsland` 与 `CreateIsland` 第 `k >= 1` 轮追问！），基于 `working_base` 执行 `apply_patch_bundle`；
     - `None` → 期望 `ShapeOutput::CreateIsland(ir)`（仅 `CreateIsland` 第 0 轮）。
   - **Gate 1~4 校验**：始终调用 `validate_candidate(session.original_base_ir.as_ref(), &candidate_ir, Some(storage), now_ms, tz_offset_secs)`，确保对照已落盘版本校验向后兼容性并走 `:memory:` Shadow DB 全量验证。
   - **累计 Diff 与摘要（`build_diff_and_summary`）**：
     - 若 `session.original_base_ir` 为 `Some(orig)`：调用 `diff_ir(orig, &candidate_ir)` 计算净累计变化；`summary` 合并各轮简述。
     - 若 `session.original_base_ir` 为 `None`（L3 `CreateIsland` 第 0 轮或第 `k >= 1` 轮追问）：`change_items = build_create_summary_items(&candidate_ir)`（第 `k >= 1` 轮可追加本轮 `bundle.summary` 说明项），`ir_diff = None`，且 `is_create` 保持 `true`。
4. **`step_shape` 原子推进与自愈 Prompt（P0-1）**：
   - 成功（`AttemptEvaluation::Valid`）：将 `instruction_history`（追加 `pending_instruction`）、`accumulated_patch_ops`（若为 `Patch` 则追加本轮 `ops`）、`refinement_round = next_round` 原子写入新的 `PendingCommit`，并置 `session.in_flight = None`。
   - 失败但 `attempt < MAX_SHAPE_ATTEMPTS`：自愈提示 `build_self_heal_prompt` **必须使用 `&in_flight.active_user_prompt`**（确保修复的是当前追问轮次而非第 0 轮 Prompt）。
   - 耗尽重试（`attempt >= MAX_SHAPE_ATTEMPTS`）：置 `session.in_flight = None`；若 `session.pending_commit.is_some()`（说明第 `k >= 1` 轮追问失败），**保留会话与上一轮 `pending_commit` 不删除**；仅当 `pending_commit.is_none()` 时移除会话。
5. **新增 `cancel_refine(session_id)`（P0-1）**：
   - 当用户取消正在进行中的追问或网络异常中断时调用：
     - 若 `session.pending_commit.is_some()`：仅将 `session.in_flight = None`，完整保留上一轮有效预览；
     - 若 `session.pending_commit.is_none()`：等价于 `discard_shape`，移除会话。
6. **原子单 Revision 提交与 `patch_json` 审计边界（P2-2）**：
   - 点击「应用新版本」调用 `commit_shape(session_id, now_ms)` 时，若 `session.in_flight.is_some()` 返回 `BridgeError::SessionBusy`；否则将最新 `pending_commit.candidate_ir` 一次性写入 SQLite `revisions` 与 `oplog`（`CreateIsland` 调 `create_island`，`PatchIsland` 调 `commit_revision`），仅生成 **1 条干净的 `RevisionRow`**。
   - **审计边界注明**：[`crates/holm-storage/src/revisions.rs`](../crates/holm-storage/src/revisions.rs) 中 `commit_revision` 与 `rollback_to_revision` 均以 `revisions.ir_json` 为唯一权威状态；跨轮累计拼接的 `accumulated_patch_ops`（写入 `revisions.patch_json`）仅作为多轮变更审计日志，不保证跨轮出现同 `node_id`「插入→删除→再插入」时可经 `sort_view_ops` 单包重放。
   - 新增 `BridgeError::SessionBusy` 时须同步在 [`crates/holm-ffi/src/error.rs`](../crates/holm-ffi/src/error.rs) 穷举映射至 `HolmFfiError::Bridge`。

#### 4.1.2 Swift 侧追问交互（`ShaperCoordinator` + `ShaperOverlayView`）

- `ShaperCoordinator`（[`apple/HolmKit/Sources/HolmKit/Bridge/ShaperCoordinator.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/ShaperCoordinator.swift)）新增：
  - `public private(set) var refinementRound: UInt32 = 0`
  - `public private(set) var instructionHistory: [String] = []`
  - `private var stashedPreviewBeforeRefine: PreviewSnapshot?`（记录进入追问前的已验证预览）
  - `public var canRestorePreviousPreview: Bool { stashedPreviewBeforeRefine != nil }`
  - `public func refineShaping(instruction: String, targetIrNodeId: String? = nil) -> Task<Void, Never>`
  - `public func restorePreviousPreview()`：将 `phase` 从 `.failed` / `.idle` 无损还原至 `stashedPreviewBeforeRefine`。
  - **取消与异常隔离（P0-1）**：在 `runStepLoop` 的 `catch is CancellationError` 与普通 `catch` 中，若 `stashedPreviewBeforeRefine != nil`：调用 `await engine.cancelRefine(sessionId: sessionId)`（绝不调用 `discardShape`！），取消时直接恢复 `stashedPreviewBeforeRefine`，异常/失败时在 `.failed` 卡片提供「回到上一轮预览」按钮一键恢复。
- `ShaperOverlayView`（[`apple/HolmKit/Sources/HolmKit/Shaper/ShaperOverlayView.swift`](../apple/HolmKit/Sources/HolmKit/Shaper/ShaperOverlayView.swift)）细节升级：
  - **消除同面板双 `⌘↵`（P0-2）**：当 `coordinator.isPreviewReady` 时，隐藏顶部首轮输入区与 `actionControls`（或移除其 `.keyboardShortcut(.return, modifiers: .command)`），仅在底部追问面板的「追加微调」主按钮保留 `.keyboardShortcut(.return, modifiers: .command)`。
  - **新增 `onStartDemo: (() -> Void)? = nil`**（带默认 `nil` 参数，保持与 `HolmIOSRootView.swift` 源码兼容）。

---

### 4.2 固定底部 `GhostPreviewBanner` 与「按住对比原版」

#### 4.2.1 固定底部零跳变布局

- 在 [`IslandDetailContainer.swift`](../apple/HolmApp/Shared/IslandDetailContainer.swift) 中调整预览态结构：
  - 上方：`ArenaRootView(arena: isComparingOriginal ? originalArena : previewArena, ..., isPreviewMode: true, isShortcutSuppressed: true)`（始终以 `isPreviewMode: true` 渲染，防止用户在对比原版瞬间误触写入）；
  - 左上角浮层轻量状态药丸：`"Ghost 预览"`（靛蓝）或 `"原版对照 (v\(schemaRev))"`（中性灰）；
  - **固定底部**：`Divider()` + `GhostPreviewBanner(...)` 停靠在 `VStack(spacing: 0)` 底部。切换对比时仅替换上方 `ArenaRootView` 传入的 `arena` 快照，底部 `GhostPreviewBanner` 的尺寸、位置与按钮坐标 **0 像素跳变**。

#### 4.2.2 「按住对比原版」手势防竞争设计（P1-6）

- 仅当存在原始视图快照（`appModel.shaper.targetIslandId != nil` 且 `appModel.store.arena != nil`）时在 `GhostPreviewBanner` 显示对比控件（L3 新建小岛时自动隐藏）。
- **手势与辅助功能拆离（避免 `DragGesture` 挂在 `Button` 上引发 SwiftUI 手势竞争）**：
  1. **按住对比感应块**：使用非 `Button` 的自定义样式容器 `HStack`（「按住对比原版」+ `eye` 图标），在其上直接绑定 `DragGesture(minimumDistance: 0)`（`onChanged` 置 `isHoldComparing = true`、`onEnded` 置 `isHoldComparing = false`），并补充 `.accessibilityElement()` + `.accessibilityAddTraits(.isButton)`；`.onDisappear` / `phase` 变更时强制复位 `isHoldComparing = false`。
  2. **辅以锁定对比开关**：旁置独立 `Button`（`lock.open` / `lock.fill`）切换 `isCompareLocked`，`isComparingOriginal = isHoldComparing || isCompareLocked`，兼顾 VoiceOver 与长列表逐行对比场景。

---

### 4.3 免 Key 模拟塑形 Demo（0-Key Interactive Demo）

#### 4.3.1 设计原则：只替换 LLM 响应源，100% 走真实 Rust 全链路

在 `HolmKit/Bridge/DemoScriptedLlmClient.swift` 实现确定性 `DemoScriptedLlmClient: LlmCompleting`：
- 严格通过 `ShaperCoordinator` 驱动真实链路：`beginShape` → `DemoScriptedLlmClient.complete`（~350ms 模拟推理节奏，支持 `Task` 取消）→ `stepShape`（真实 Patch + Gate 1~4 + `:memory:` `Backup` Shadow DB Dry-Run + `diff_ir`）→ 支持 1 次免 Key 二轮追问（如将柱状图改折线图）→ `commitShape` 写入 SQLite 并进入 Time Machine（`⌘⇧T`）可无损回滚。

#### 4.3.2 统一编排与幂等防撞（P1-4）

- **唯一入口编排（`HolmAppModel.runShaperDemo()`）**：
  无论用户从 `⌘K` 命令面板还是从 `ShaperOverlayView` 内的「试玩 AI 塑形演示」按钮触发（通过 `onStartDemo` 回调统一转发到 `HolmAppModel.runShaperDemo()`）：
  1. 若当前不在 `"caffeine_tracker"`，先调用 `await selectIsland("caffeine_tracker")`（确保展示真实咖啡因数据与原版对比基准）；
  2. 清理 `store` 中可能手动改写过的 `viewState["daily_limit_mg"]`（使其恢复读取 IR 默认值）；
  3. 强制置 `targetIrNodeId = nil` 并打开 Shaper Inspector（保证走 `FullL2` 上下文，从而使 `DemoScriptedLlmClient` 在构建第 1 轮 Patch 时能直接检查 `userPrompt` 中是否已包含 `"chip_demo_espresso_shot"`）；
  4. 调用 `shaper.startDemoShaping(islandId: "caffeine_tracker")`。
- **幂等脚本化 Patch**：
  1. `state.upsert`：`daily_limit_mg` 默认值从 `400` 改为 `250`；
  2. `ui.update_node`（`chart_last_7_days`）：`threshold_line` 更新为 `{"value": 250.0, "label": "每日上限 250mg", "tone": "warning"}`；
  3. `ui.update_node`（`card_today_total`）：副标题更新为 `"控量上限 250 mg · {{queries.today_summary.cup_count}} 杯"`；
  4. `quick_chips` 快捷按钮：若 `userPrompt`（`FullL2`）已包含 `"chip_demo_espresso_shot"` 则发 `ui.replace_node`，否则发 `ui.insert_node`（`parent_id: "quick_chips"`, `anchor: {"position": "append"}`, `id: "chip_demo_espresso_shot"`, `label: "+ 浓缩 (65mg)"`, `icon: "cup.and.saucer"`, `action: quick_add(drink: "浓缩咖啡", mg: "65", size_ml: "30")`），确保反复试玩 100% 通过 Gate 1 & Gate 2。

---

## 5. 跨端与 FFI 冻结契约汇总

### 5.1 Rust 侧新增/变更导出（`holm-ffi`）

| 符号 | 类型 / 签名 | 说明 |
| --- | --- | --- |
| `FfiDesktopColumn` | `enum { Left, Right, Full }` | 挂在 `FfiFlatResolvedNode.desktop_column: Option<FfiDesktopColumn>` |
| `FfiMenuBarSnapshot` | `record { island_id, island_name, accent, sf_symbol, pill_icon, pill_text, arena: FfiResolvedArena }` | Menu Bar 单次 FFI 同步载荷，扁平零递归 |
| `HolmEngine::load_menubar_snapshot` | `(&self, island_id: String, view_state: HashMap<String, FfiHolmValue>, snapshot_seq: u64, now_ms: i64, tz_offset_secs: i32) -> Result<FfiMenuBarSnapshot, HolmFfiError>` | 同步按 `view_state` 求值 `home`、提取 `menubar_pill` 并回传受 `snapshot_seq` 标记的 `arena` |
| `HolmEngine::refine_shape` | `(&self, session_id: String, follow_up_instruction: String, selected_ir_node_id: Option<String>) -> Result<FfiShapeStep, HolmFfiError>` | Ghost 预览态多轮追问入口，保留已有 `pending_commit` 并返回 `NeedLlm` |
| `HolmEngine::cancel_refine` | `(&self, session_id: String)` | 取消或失败时仅退出 `in_flight` 追问态；若存在上一轮 `pending_commit` 则保留会话 |

### 5.2 Swift 侧协议与模型冻结（`HolmKit`）

- [`HolmModels.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/HolmModels.swift)：
  - `public enum DesktopColumn: String, Sendable, Equatable, Hashable, Codable { case left, right, full }`
  - `FlatResolvedNode` 增加 `public let desktopColumn: DesktopColumn? = nil`（含默认参数）。
  - 新增冻结结构 `MenuBarSnapshot`：
    ```swift
    public struct MenuBarSnapshot: Sendable, Equatable {
        public let islandId: String
        public let islandName: String
        public let accent: String
        public let sfSymbol: String
        public let pillIcon: String?
        public let pillText: String
        public let arena: ResolvedArena
    }
    ```
- [`HolmEngineClient.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/HolmEngineClient.swift)：
  - `HolmEngineClient` 协议与 `HolmEngineService` actor 新增：
    - `func loadMenuBarSnapshot(islandId: String, viewState: [String: HolmValue], snapshotSeq: UInt64, nowMs: Int64, tzOffsetSecs: Int32) async throws -> MenuBarSnapshot`
    - `func refineShape(sessionId: String, followUpInstruction: String, targetIrNodeId: String?) async throws -> ShapeStep`
    - `func cancelRefine(sessionId: String) async throws`
  - 在 `HolmEngineClient` extension 提供默认降级实现以免破坏未涉及测试 Spy，同时在 [`PreviewMockEngineClient.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/PreviewMockEngineClient.swift)、[`LiveHolmEngineClient.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/LiveHolmEngineClient.swift) 及 `ShaperCoordinatorTests.swift` 的 `StepLoopTrackingEngine` 中显式实现转发。
  - **特别注意（P1-6）**：[`LiveHolmEngineClient.swift`](../apple/HolmKit/Sources/HolmKit/Bridge/LiveHolmEngineClient.swift) 中 `mapResolvedArena` 重构 `.list` / `.recordRow` 节点时，必须透传 `desktopColumn: current.desktopColumn` / `rowNode.desktopColumn`。

### 5.3 Swift 6 与 iOS 18 编译隔离守则

由 [`scripts/check.sh`](../scripts/check.sh) 决定，`apple/HolmApp/Shared/*.swift` 会同时在 **macOS 15** 与 **iOS 18 Simulator (`-swift-version 6 -warnings-as-errors`)** 下进行严格类型检查：
- 所有 `AppKit`、`MenuBarExtra`、`Window("Holm", id: "main")`、`openWindow`、`NSWindow` 逻辑必须严格隔离在 `#if os(macOS)` 内或置于 `apple/HolmApp/macOS/` 目录；
- `ShaperOverlayView.init` 与 `ArenaRootView.init` 新增参数均提供默认值，确保未列入修改范围的 [`HolmIOSRootView.swift`](../apple/HolmApp/iOS/HolmIOSRootView.swift) 无需改动即可通过 iOS 18 编译门禁；
- `HolmKit` 内 `HolmShortcutParser`、`CommandPaletteView`、`DesktopLayoutPlanner`、`DemoScriptedLlmClient` 均使用纯 Swift / SwiftUI 跨平台类型编写。

---

## 6. 并行 Workstream 拆解（零文件冲突 / 无依赖环）

基于第 5 节冻结契约，任务严格拆分为 **3 个并行 Workstream**，文件修改边界完全互斥：

| Workstream | 责任范围 | 独占文件列表（无重叠） | 前置依赖 |
| --- | --- | --- | --- |
| **WS-A：Rust 内核与 XCFramework** | `DesktopLayout` 别名、`DesktopColumn` 导出与 `patch.rs` 放行、`integrations.menubar_pill` 解析与 `extract_menubar_snapshot`、`refine_shape` / `cancel_refine` / `SessionBusy`、`holm-ffi` 导出与重编 `HolmCore.xcframework` | `crates/holm-ir/src/{lib,ir,patch}.rs`、`crates/holm-runtime/src/{lib,arena,menubar}.rs`、`crates/holm-agent-bridge/src/{shaper,context,error}.rs`、`crates/holm-ffi/src/{types,error,lib}.rs`、`crates/*/tests/*`、`seeds/*.json`、`apple/HolmKit/Sources/HolmKit/Resources/Seeds/*.json`、`apple/HolmKit/Sources/HolmCoreFFI/holm_ffi.swift`、`apple/Frameworks/HolmCore.xcframework` | 无（按第 5 节契约独立开工） |
| **WS-B：HolmKit 桌面体验与桥接模型** | `DesktopLayoutPlanner`（含 `.full` 分段）、`HolmShortcutParser`、`CommandPaletteMatcher` & `CommandPaletteView`、`ShaperCoordinator` 追问/恢复/Demo、`DemoScriptedLlmClient`、`GhostPreviewBanner` 固定底部与防竞争手势、`ShaperOverlayView` 追问输入框与 Demo 回调、`IslandStore` 聚焦集合防泄漏与静默刷新、`HolmKitTests` 单测 | `apple/HolmKit/Sources/HolmKit/Bridge/{HolmModels,HolmEngineClient,PreviewMockEngineClient,ShaperCoordinator,DemoScriptedLlmClient}.swift`、`apple/HolmKit/Sources/HolmKit/Primitives/{LayoutPrimitives,DesktopLayoutPlanner,InteractivePrimitives,HolmShortcutParser,ArenaRenderer,RenderContext}.swift`、`apple/HolmKit/Sources/HolmKit/Shaper/{GhostPreviewBanner,ShaperOverlayView}.swift`、`apple/HolmKit/Sources/HolmKit/DesignSystem/{CommandPaletteView,CommandPaletteMatcher}.swift`、`apple/HolmKit/Sources/HolmKit/State/IslandStore.swift`、`apple/HolmKit/Tests/HolmKitTests/*`（注：`LiveHolmEngineClient.swift` 待 WS-A 产出 `holm_ffi.swift` 后接入） | 纯 Swift/Mock 部分无依赖直接并行；`LiveHolmEngineClient.swift` 联调依赖 WS-A 产出 `holm_ffi.swift` |
| **WS-C：HolmApp 壳层集成** | `HolmAppModel` 幂等引导/菜单栏预热/统一 `applyShaperPreview` / `runShaperDemo`、`Window("Holm", id: "main")` + `.newItem` 屏蔽、`HolmMacWindowController` 精确唤醒、`⌘K` 注册与浮层、`MenuBarExtra` Popover、`GhostPreviewBanner` 底部停靠与对比切换、全条件 `isShortcutSuppressed`、`ByokSettingsView` `TabView` 菜单栏开关 | `apple/HolmApp/Shared/{HolmApp,IslandDetailContainer,ByokSettingsView}.swift`、`apple/HolmApp/macOS/{HolmMacRootView,HolmMenuBarExtraView}.swift` | 依赖 WS-B 暴露的公开 API 签名（可基于第 5 节契约先写好并在 WS-B 合入后联合编译） |

> **集成合入顺序**：`WS-A` + `WS-B (纯 Swift/Mock)` 并行启动 → `WS-A` 合入后补齐 `LiveHolmEngineClient.swift` 适配 → 合入 `WS-C` → 统一运行 `./scripts/check.sh --with-xcframework` 与 macOS 实机验收。

---

## 7. 完整验收与测试矩阵

### 7.1 自动化测试矩阵

| 层级 | 测试用例与覆盖目标 | 预期通过标准 |
| --- | --- | --- |
| **Rust `holm-ir` / `holm-runtime`** | 1. `DesktopLayout` 解析 `"two_column"` / `"split"` / `"split_2col"`；<br>2. `ViewNode.column` 默认 `None` 向后兼容及 `ui.update_node` 修改 `column`；<br>3. `integrations.menubar_pill`（JSON 对象 & JSON 字符串）随 `view_state` 求值与无配置回退首个 `MetricCard` + 截断； | `cargo test -p holm-ir -p holm-runtime` 全绿 |
| **Rust `holm-agent-bridge` & `holm-ffi`** | 1. `refine_shape` 在 `PatchIsland` 与 `CreateIsland`（L3 二轮转 Patch）连续追问 2 轮，验证 `diff_ir` 累计变化与删增抵消；<br>2. `refine_shape` 遇 Gate 失败自愈（使用 `active_user_prompt`）、耗尽 3 次后保留上轮 `pending_commit`，以及 `cancel_refine` 解除 `in_flight` 保留前序预览；<br>3. `commit_shape` 生成唯一 1 条 `RevisionRow`；<br>4. FFI 端到端：`load_menubar_snapshot(island_id, view_state, seq, ...)` + `refine_shape` + `cancel_refine` + `execute_action` 全通 | `cargo test --workspace` 与 `cargo clippy --workspace --all-targets -- -D warnings` 零告警全绿 |
| **Swift `HolmKitTests`** | 1. `DesktopLayoutPlannerTests`：验证 3 种子岛分栏、`.full` 分段保序、纯 `MetricGrid` 归左、单侧空列退化；<br>2. `HolmShortcutParserTests`：`cmd+n`、`cmd+enter`、裸 `"n"` 补 `.command`、仅 `escape` 允许无修饰符、黑名单屏蔽；<br>3. `CommandPaletteMatcherTests`：中英文子串、子序列模糊评分与排序；<br>4. `ShaperRefinementDemoTests`：多轮追问状态转换、取消/失败调 `cancelRefine` 并可 `restorePreviousPreview()`、`DemoScriptedLlmClient` 驱动全链路及重复运行幂等性；<br>5. `MenuBarSyncTests`：同岛透传 `viewState`、异岛隔离 `menuBarViewStates`、`snapshotSeq` 门控与 `focusedRenderIds` 焦点防泄漏 | `swift test --package-path apple -Xswiftc -warnings-as-errors` 全绿 |
| **全仓门禁脚本** | Seed 一致性、`cargo fmt/clippy/test`、XCFramework 重编、`swift test`、`HolmMacApp` 构建、iOS 18 Simulator Swift 6 类型检查 | `./scripts/check.sh --with-xcframework` 退出码 `0` |

### 7.2 macOS 实机与演示验收清单（Manual / E2E DoD）

1. **宽屏双栏与自适应**：运行 `./scripts/run-macos.sh --rebuild`，默认窗口（收起 Inspector）下 3 座种子岛均清晰呈左右 50% / 50% 双栏；打开 `⌘J` Inspector 或拖窄窗口（`< 820pt`）时无缝切回单列；切换布局后中文输入法在 `SearchBar` 打字无断词且后台定时刷新正常。
2. **快捷键与 `⌘K` 面板**：
   - 在任意岛屿按 `⌘N` 弹出新增表单 Sheet（不再触发系统新建窗口）；在 Sheet、Confirmation、Settings、Time Machine、Push 子页或 Shaper Inspector 开启期间，底层首页 `⌘N` / `⌘↵` 均不误触发；
   - 在 `habit_pulse` 按 `⌘↵` 直接切换今日打卡；
   - 按 `⌘K` 唤起命令面板，输入关键字，用 `↑` / `↓` 选中目标岛屿或「导出当前岛屿 JSON」，中文 IME 组词回车不误触发、确认回车立即执行，`Esc` 关闭。
3. **Menu Bar 常驻微视图与双端同步**：
   - App 冷启动完成即在系统顶部菜单栏显示 `☕ 150mg`；
   - 点击展开 Popover，点击 `冰美式 +120mg`，菜单栏胶囊实时跳变为 `☕ 270mg` 且**主窗口几乎同时刷新**；
   - 切换钉选为 `habit_pulse` 后菜单栏变为 `🔥 3天`；关闭主窗口后点击「打开 Holm 主窗口」准确新建/恢复主窗（不误打开设置窗）；隐藏菜单栏图标后，在 `⌘,` 设置页「桌面与菜单栏」Tab 重新开启立即恢复。
4. **Shaper 多轮追问 + 按住对比 + 免 Key Demo（兼 16:9 GIF 录制路径）**：
   - 无任何 API Key 环境下，无论当前停留在哪座岛屿，点击「试玩 AI 塑形演示」均自动切至 `caffeine_tracker` 并经真实沙箱校验进入 Ghost 预览态，显示 250mg 新阈值线与新快捷按钮；
   - 在固定底部 `GhostPreviewBanner` **按住「按住对比原版」**，上方内容瞬切原版 `400mg` 视图，松手恢复 `250mg` 预览，底部操作条全程无跳变；
   - 在预览态发起第 2 轮追问验证累计变更摘要，以及测试取消第 2 轮追问后第 1 轮预览仍完整保留；点击「应用新版本」后打开 `⌘⇧T` Time Machine，确认仅新增 1 条 Revision 且可无损回滚至原版。
