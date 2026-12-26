# macOS sidebar creation selection validation

Validated on December 19, 2026, using Xcode 26.6 / Swift 6, based on `main` at `d2f4256`.

The sidebar selection comes from the current island plus the presented Shaper launch request.
The retained island remains the return location while the native list selects the creation row.
The model center is a separate plain button with selection disabled.

## Automated validation

`./scripts/check.sh` passed, including seed parity, Rust formatting, Clippy, the Rust workspace
tests, 84 Swift tests, the macOS app build, the iOS Simulator HolmKit build, and the shared iOS
app typecheck. Swift checks use `-warnings-as-errors` and Swift 6 concurrency checking.

`HolmMacAppSidebarTests` exercises the actual app navigation methods and Shaper coordinator:

- Enter creation, generate, preview, and commit through an isolated, seeded in-memory Rust
  engine; the returned new island ID becomes the selected and displayed island.
- Close during generation, finish in the background, and reopen the retained creation draft.
  Closing restores the prior island's selection and content without discarding the draft.
- Cancel initial generation without leaving creation, and cancel a follow-up without losing
  the previous preview.
- Select the prior island from creation, including during a follow-up; its previous draft
  is fully left behind using the existing cancel/discard operations.
- Open an existing island for editing, including a targeted node edit, and keep it selected.
- Explicitly change between creation and editing without showing the other target's preview.

`HolmNativeSidebarTests` hosts the production `HolmHubListView` in isolated, non-activated
AppKit windows with test data. It uses native `NSOutlineView` selection events to enter
creation and reselect the prior island, verifies exactly one selected row, verifies both
action rows have equal width and height, and checks that presenting the model center does
not change selection. It runs in Aqua and Dark Aqua at widths of 220 and 320 points.

Regenerate the native captures with:

```sh
HOLM_SIDEBAR_SNAPSHOT_DIR="$PWD/build/sidebar-evidence" swift test --package-path apple \
  -Xswiftc -warnings-as-errors --filter HolmNativeSidebarTests
```

These are native offscreen captures of inactive windows. The SVG files embed the captured
PNG pixels unchanged, so all source-controlled file additions can use `apply_patch`.

| Appearance | 220 points | 320 points |
| --- | --- | --- |
| Aqua | ![Aqua, 220 points](light-220.svg) | ![Aqua, 320 points](light-320.svg) |
| Dark Aqua | ![Dark Aqua, 220 points](dark-220.svg) | ![Dark Aqua, 320 points](dark-320.svg) |

## Observed window behavior and remaining manual checks

Before the Mac locked, an isolated `dev.holm.sidebar.e981` app used
`LiveHolmEngineClient.inMemory()`, bundled seed data, and a delayed scripted LLM. Actual
sidebar clicks opened creation; the new row remained selected during generation and the
real Rust sandbox preview. The accessibility tree reported only the creation outline row
as selected, and retained the legacy accessible label `新建自定义小岛 (AI)`. The old island
row was no longer selected. The model center appeared as its own button.

```text
8 outline row 极简日常记账 v1 · 0 条记录
32 outline row (selected) 新建自定义小岛 (AI)
  33 cell (selected) 新建自定义小岛 (AI)
37 button 模型与渠道中心
127 button 取消生成
128 text 正在生成修改方案
```

The screen then locked before a live macOS screenshot could be captured. The reviewer confirmed
the owner was away and directed completion using automated and offscreen checks. Full-window
dark appearance, active/inactive window transitions, divider resizing, keyboard and command
palette interaction, and closing/committing in the actual GUI remain manual follow-up items.
Their shared navigation methods and native list behavior are covered by the tests above;
those manual interactions are not claimed as completed.

All four native offscreen captures (Aqua and Dark Aqua at 220 pt and 320 pt) are preserved in this directory. Local development artifact links from validation were removed prior to open-source publication.
