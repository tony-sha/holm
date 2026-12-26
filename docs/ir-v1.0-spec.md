# IslandSpec IR v1.0 — Frozen Protocol Specification

- **Status**: Frozen (`v1.0.0`)
- **Primary Version**: `"1.0"` (`IR_VERSION_V1_0`)
- **Legacy Compatible Version**: `"0.5"` (`IR_VERSION_V0_5`)
- **Normative Language**: The key words `MUST`, `MUST NOT`, `REQUIRED`, `SHOULD`, `SHOULD NOT`, and `MAY` in this document are to be interpreted as strict protocol conformance requirements.
- **Canonical Implementation**: `crates/holm-ir`, `crates/holm-storage`, `crates/holm-sync`

This specification defines the long-term backward-compatible contract for `IslandSpec IR v1.0`, the declarative UI, schema, query, action, theme, local isolation, and encrypted sync wire boundary shared by Holm on macOS, iOS, Android, and single-file offline HTML exports.

---

## 1. Version & Compatibility Promise

1. **Recognized `ir_version` values**:
   - Implementations `MUST` accept `"0.5"` (legacy baseline) and `"1.0"` (frozen default).
   - Valid `"0.5"` documents `MUST` continue to deserialize, validate, evaluate, and render without data loss or migration errors across all v1.x releases.
   - New starter seeds and newly generated v1.0 artifacts `SHOULD` emit `"1.0"`.
2. **Permitted Evolutions in v1.x (Minor / Patch)**:
   - Adding optional struct fields annotated with `#[serde(default)]` (and `skip_serializing_if` where appropriate to preserve canonical omission).
   - Appending new non-destructive vector sticker identifiers to the end of `STICKER_WHITELIST` (existing 24 identifiers `MUST NOT` be removed or renamed).
   - Adding backward-compatible enum values only when older v1.x clients possess a deterministic safe fallback.
3. **Forbidden Breaking Changes (Frozen Forever in v1.x)**:
   - Implementations `MUST NOT` rename or delete existing serialized fields.
   - Implementations `MUST NOT` alter existing `#[serde(rename_all = ...)]` or explicit `#[serde(rename = ...)]` rules.
   - Implementations `MUST NOT` change `IndexSlot` (`ts_1`, `num_1`, `text_1`) semantics or physical column bindings.
   - Implementations `MUST NOT` change the flattened `#[serde(flatten)]` + `#[serde(tag = "type", rename_all = "snake_case")]` wire format of `ViewNode` / `ViewNodeKind`.
   - Implementations `MUST NOT` exceed `ViewNodeKind == 38` top-level variants.
   - Implementations `MUST NOT` add new `ActionStep` variants beyond the 13 frozen operations.
   - Implementations `MUST NOT` permit arbitrary HTML, JavaScript, CSS, `url(...)` references, or external network resources in IR payloads, theme packs, or offline HTML exports.

---

## 2. Top-Level Document Structure (`IslandIr`)

Every Island specification is a JSON object conforming to `IslandIr`:

| Field | Required | Type / Format | Default / Omission | Notes |
| --- | --- | --- | --- | --- |
| `ir_version` | Yes | `"0.5"` \| `"1.0"` | — | Protocol version string. |
| `meta` | Yes | `IslandMeta` | — | Identity, icon, accent, capabilities, optional `cover_attachment_id`. |
| `schema` | Yes | `SchemaSpec` | — | Named entity definitions (`entities: map<string, EntitySpec>`). |
| `state` | No | `map<string, StateFieldSpec>` | `{}` | Transient UI view state (never persisted in SQLite `records`). |
| `queries` | No | `map<string, QuerySpec>` | `{}` | Parameterized declarative queries evaluated as a topological DAG. |
| `views` | Yes | `map<string, ViewNode>` | — | Named view trees; root view is typically `"home"`. |
| `actions` | No | `map<string, ActionDef>` | `{}` | Named declarative action pipelines. |
| `integrations` | No | `null` \| `string` \| `object` | omitted | Optional opaque JSON string; deserialization accepts `null`, string, or JSON object (normalized to string). |
| `theme` | No | `ThemeSpec` | omitted | Optional visual preset, 4 morphological axes, and optional `pack_palette`. |
| `reminders` | No | `ReminderSpec[]` | `[]` | Local-only declarative trigger definitions (`recurring_schedule`, `record_date_lead_time`, `local_threshold`). |

### 2.1 `IslandMeta`

| Field | Required | Type | Notes |
| --- | --- | --- | --- |
| `island_id` | Yes | `string` | Stable island identifier. |
| `name` | Yes | `string` | Display name. |
| `description` | No | `string` | Optional summary. |
| `icon` | Yes | `string` | Semantic icon identifier. |
| `accent` | Yes | `string` | Semantic accent token. |
| `capabilities` | No | `string[]` | Defaults to `[]`. |
| `cover_attachment_id` | No | `string` | Optional 64-character lowercase hex SHA-256 attachment ID. `MUST` be stripped when exporting public blueprints or built-in seeds (`None`). |

### 2.2 `SchemaSpec`, `FieldType`, and `IndexSlot`

Each `EntitySpec` contains an optional `label` and `fields: map<string, FieldSpec>`.

- **`FieldType`** (exactly 5 variants, `snake_case`):
  `text`, `number`, `timestamp`, `enum`, `bool`.
- **`IndexSlot`** (explicit SQLite index slot binding, never silently reassigned on evolution):
  - `ts_1` → `records.idx_ts_1` (`INTEGER`)
  - `num_1` → `records.idx_num_1` (`REAL`)
  - `text_1` → `records.idx_text_1` (`TEXT`)
- **`FieldSpec` fields**: `field_type` (required), `required` (default `false`), `default`, `min`, `max`, `enum_values`, `index_slot`, `deprecated_at`.

### 2.3 `QuerySpec`

Evaluated in strict topological DAG order across cross-query references. Fields: `source_island_id` (optional read-only cross-island reference), `fallback_empty_label`, `entity` (required), `filter`, `group_by`, `group_alias`, `fill_empty_buckets` (`{ kind: "last_n_days", days, field? }`), `aggregate` (default `{}`), `compute` (default `{}`), `order_by` (`{ expr, direction: "asc" | "desc" }`), `limit`.

### 2.4 `ActionDef` and Frozen 13 `ActionStep` Operations

Each `ActionDef` contains an optional `confirm: ConfirmSpec` (`title`, `message?`, `confirm_label?`, `cancel_label?`, `destructive`) and `steps: ActionStep[]`.

`ActionStep` uses `#[serde(tag = "op", rename_all = "snake_case")]` and is frozen at exactly **13** operations:

1. `validate` (`condition`, `field_id?`, `message`)
2. `set_state` (`key`, `value`)
3. `branch` (`when`, `then`, `else_steps`)
4. `insert_record` (`entity`, `data`)
5. `update_record` (`entity`, `record_id`, `data`)
6. `delete_record` (`entity`, `record_id`)
7. `navigate` (`view_id`, `presentation: "push" | "sheet"`, `params`)
8. `dismiss`
9. `toast` (`message`, `tone?`)
10. `haptic` (`style: "light" | "medium" | "heavy" | "success" | "warning" | "error"`)
11. `navigate_island` (`target_island_id`, `view_id?`, `params`) — read-only navigation, no write grant required
12. `dispatch_island_action` (`target_island_id`, `action_id`, `args`) — requires explicit local `dispatch_action` grant
13. `insert_cross_island_record` (`target_island_id`, `entity`, `data`) — requires explicit local `write_record` grant

---

## 3. Complete `ViewNode` Envelope & 38 Capped `ViewNodeKind` Variants

Every node in a view tree is a `ViewNode` with common envelope fields flattened alongside `ViewNodeKind`:

| Envelope Field | Required | Type | Notes |
| --- | --- | --- | --- |
| `id` | Yes | `string` | Unique identifier within the view tree. |
| `column` | No | `"left" \| "right" \| "full"` | Desktop column hint for direct children of `page`. |
| `node_style` | No | `NodeStyle` | Orthogonal node styling modifiers (§5). |
| `tone_expr` | No | `string` | Dynamic row/scalar tone expression (§8). |
| `cross_filter` | No | `CrossFilterSpec` | Ephemeral in-memory sibling cross-filter wiring (§8). |
| `type` | Yes | `string` | Discriminator tag from the 38-variant table below. |

The total count of `ViewNodeKind` variants is permanently capped at **38** (`4 + 3 + 4 + 9 + 3 + 3 + 3 + 4 + 5 = 38`).

| # | Group | Rust Variant | JSON `type` Tag | Key Fields / Sub-Enums |
| --- | --- | --- | --- | --- |
| 1 | Skeleton & Container (4) | `Page` | `page` | `title`, `subtitle?`, `desktop_layout?`, `archetype?`, `toolbar`, `children` |
| 2 | Skeleton & Container | `Section` | `section` | `title?`, `subtitle?`, `variant?` (`card`/`bare`/`notebook`/`terminal`), `children` |
| 3 | Skeleton & Container | `VStack` | `v_stack` | `spacing?`, `alignment?`, `children` |
| 4 | Skeleton & Container | `HStack` | `h_stack` | `spacing?`, `alignment?`, `children` |
| 5 | Metrics & Charts (3) | `MetricGrid` | `metric_grid` | `columns?`, `children` |
| 6 | Metrics & Charts | `MetricCard` | `metric_card` | `label`, `value`, `subtitle?`, `tone?`, `variant?` (`tile`/`hero`/`gauge`/`ring`/`spark`/`ticker`), `target?`, `spark_data?` |
| 7 | Metrics & Charts | `Chart` | `chart` | `chart_type` (`bar`/`line`/`area`/`pie`/`horizontal_bar`), `data`, `x`, `y`, `title?`, `y_label?`, `threshold_line?`, `tone?` |
| 8 | Data Streams & Text (4) | `List` | `list` | `data`, `item_template`, `empty_state`, `on_delete?`, `card_layout?` |
| 9 | Data Streams & Text | `RecordRow` | `record_row` | `title`, `subtitle?`, `trailing?`, `badge?`, `tone?`, `progress?`, `on_tap?`, `variant?` (`list`/`ticket`/`card`/`bubble`/`compact`), `card_layout?` |
| 10 | Data Streams & Text | `EmptyState` | `empty_state` | `icon?`, `title`, `subtitle?`, `action?`, `action_label?` |
| 11 | Data Streams & Text | `Text` | `text` | `content`, `style?` (`headline`/`subheadline`/`body`/`caption`/`monospace`), `tone?` |
| 12 | Interaction & Forms (9) | `ActionChips` | `action_chips` | `children` |
| 13 | Interaction & Forms | `ChipItem` | `chip_item` | `label`, `icon?`, `active?`, `tone?`, `action` |
| 14 | Interaction & Forms | `Button` | `button` | `label`, `icon?`, `style?` (`primary`/`secondary`/`destructive`/`plain`), `shortcut?`, `disabled?`, `action` |
| 15 | Interaction & Forms | `IconButton` | `icon_button` | `icon`, `label`, `shortcut?`, `disabled?`, `action` |
| 16 | Interaction & Forms | `SearchBar` | `search_bar` | `state_key`, `placeholder?` |
| 17 | Interaction & Forms | `ProgressBar` | `progress_bar` | `label?`, `current`, `target`, `subtitle?`, `show_percentage?`, `tone?` |
| 18 | Interaction & Forms | `SegmentedControl` | `segmented_control` | `state_key`, `label?`, `options` (`SegmentedOption[]`) |
| 19 | Interaction & Forms | `Form` | `form` | `entity`, `mode` (`create`/`edit`), `record_id?`, `submit_action`, `submit_label?`, `children` |
| 20 | Interaction & Forms | `FieldInput` | `field_input` | `field`, `label`, `placeholder?` |
| 21 | Time & Rhythm (3) | `HeatmapGrid` | `heatmap_grid` | `data`, `date_field`, `value_field?`, `scale_max?`, `days?`, `title?`, `tone?`, `on_day_tap?` |
| 22 | Time & Rhythm | `LiveTimer` | `live_timer` | `title?`, `mode` (`countdown`/`stopwatch`), `default_seconds`, `preset_seconds?`, `tone?`, `on_complete?` |
| 23 | Time & Rhythm | `Timeline` | `timeline` | `data`, `date_field`, `title`, `subtitle?`, `badge?`, `media_field?`, `tone?`, `on_tap?`, `empty_state?`, `card_layout?` |
| 24 | Space & Showcase (3) | `CoverShelf` | `cover_shelf` | `data`, `title`, `subtitle?`, `cover_field?`, `badge?`, `progress?`, `columns?`, `tone?`, `on_tap?`, `empty_state?`, `card_layout?` |
| 25 | Space & Showcase | `KanbanBoard` | `kanban_board` | `data`, `group_field`, `title`, `subtitle?`, `trailing?`, `tone?`, `on_move`, `on_tap?`, `card_layout?` |
| 26 | Space & Showcase | `QuadrantBoard` | `quadrant_board` | `data`, `x_field`, `y_field`, `label`, `x_min?`, `x_max?`, `y_min?`, `y_max?`, `quadrant_labels?`, `tone?`, `on_tap?` |
| 27 | Gamify & Media v4 (3) | `StampGrid` | `stamp_grid` | `data`, `date_field`, `title?`, `target_count?`, `stamp_icon?`, `tone?`, `on_stamp?` |
| 28 | Gamify & Media v4 | `RandomPicker` | `random_picker` | `data?`, `options?`, `label_field?`, `title?`, `button_label?`, `style?` (`wheel`/`blind_box`), `tone?`, `on_pick?` |
| 29 | Gamify & Media v4 | `MediaGallery` | `media_gallery` | `data`, `media_field`, `caption?`, `date_field?`, `columns?`, `on_tap?`, `on_add?`, `empty_state?` |
| 30 | Rich Media & Tactile v5 (4) | `ImagePinboard` | `image_pinboard` | `data`, `base_media_field?`, `base_attachment_id?`, `x_field`, `y_field`, `label`, `note_field?`, `tone_field?`, `title?`, `on_pin_tap?`, `on_pin_add?` |
| 31 | Rich Media & Tactile v5 | `Filmstrip` | `filmstrip` | `data`, `media_field`, `date_field`, `caption?`, `title?`, `tone?`, `on_tap?` |
| 32 | Rich Media & Tactile v5 | `CompareSlider` | `compare_slider` | `data?`, `media_field?`, `before_media_field?`, `after_media_field?`, `before_label?`, `after_label?`, `date_field?`, `title?`, `allow_export_card?` |
| 33 | Rich Media & Tactile v5 | `TactileDial` | `tactile_dial` | `field?`, `state_key?`, `label`, `min`, `max`, `step`, `unit?`, `tone?`, `on_change?` |
| 34 | IR v1.0 Sealed (5) | `LayoutFrame` | `layout_frame` | `frame_kind` (`bento_grid`/`tabs`/`carousel`/`view_lens`), `columns?`, `state_key?`, `data?`, `tabs`, `lenses` (`ViewLensMode`: `kanban`/`quadrant`/`shelf`/`timeline`/`list`), `snap?`, `card_layout?`, `children` |
| 35 | IR v1.0 Sealed | `VisualPlot` | `visual_plot` | `mark` (`bar`/`line`/`area`/`point`/`arc`/`lollipop`/`band`), `data`, `x`, `y`, `band_low?`, `band_high?`, `reference_lines` (`PlotReferenceLine[]`), `annotations` (`PlotAnnotation`: `peak`/`trough`/`anomaly`/`point_index`), `title?`, `y_label?`, `tone?`, `cross_filter_key?`, `on_select?` |
| 36 | IR v1.0 Sealed | `PebbleJar` | `pebble_jar` | `data`, `label_field`, `value_field?`, `date_field?`, `tone_field?`, `capacity?` (hard cap `MAX_PEBBLES = 60`), `jar_shape?` (`mason`/`flask`/`pill`), `title?`, `shake_enabled?`, `on_pebble_tap?` |
| 37 | IR v1.0 Sealed | `LivingScene` | `living_scene` | `scene_kind` (`live_vector`/`living_diorama`), `vector_preset?` (`liquid_cup`/`sprout_pot`/`budget_orb`), `value_expr?`, `max_expr?`, `secondary_expr?`, `diorama_rules` (`DioramaAspect`: `flourish`/`weather`/`warmth`/`activity`), `title?`, `caption?`, `tone?` |
| 38 | IR v1.0 Sealed | `CreativeCanvas` | `creative_canvas` | `canvas_kind` (`moodboard`/`native_sketch`), `data?`, `media_field?`, `caption_field?`, `x_field?`, `y_field?`, `angle_field?`, `sticker_field?`, `base_attachment_id?`, `title?`, `on_save_sketch?`, `on_move_item?` |

### 3.1 Built-in Vector Sticker Whitelist (`STICKER_WHITELIST`, 24 Frozen IDs)

All 24 baseline sticker IDs `MUST` remain valid and unchanged in v1.x (future additions `MAY` only append at the tail):

`sticker_washi_mint`, `sticker_washi_kraft`, `sticker_seal_wax`, `sticker_star_spark`, `sticker_coffee_bean`, `sticker_leaf_pressed`, `sticker_paperclip`, `sticker_pushpin_red`, `sticker_tape_grid`, `sticker_stamp_ok`, `sticker_moon_crescent`, `sticker_sun_sketch`, `sticker_heart_doodle`, `sticker_bolt_ink`, `sticker_book_mini`, `sticker_note_corner`, `sticker_arrow_curl`, `sticker_award_ribbon`, `sticker_drop_dew`, `sticker_flower_daisy`, `sticker_mountain_peak`, `sticker_wave_line`, `sticker_clock_mini`, `sticker_cat_paw`.

### 3.2 `PebbleJar` Resource Cap

- `MAX_PEBBLES = 60`. Implementations `MUST` cap rendered physics bodies at 60 and `MUST` enter a zero-CPU sleeping state after settling under stationary velocity thresholds, respecting reduced-motion preferences.

---

## 4. Five `PageArchetype` Macro Layout Contracts

`Page.archetype` selects one of 5 semantic macro layouts (defaults to `hero_cockpit` when omitted):

| `PageArchetype` JSON Value | macOS Wide | iOS Narrow | Android Compose | Offline HTML |
| --- | --- | --- | --- | --- |
| `hero_cockpit` (default) | Cockpit header + optional 2-column grid respecting `DesktopColumn` hints. | Single vertical stack; hero metric leads. | Single scrolling column with sticky header hierarchy. | Centered single-column or responsive 2-column CSS grid. |
| `editorial_magazine` | Wide editorial measure with generous margins, prominent masthead, alternating lead & body flow. | Single reading column with typographic hierarchy. | Single reading column matching editorial spacing. | Constrained reading measure with CSS serif/sans pairing. |
| `artifact_card` | Framed card-object centerpiece suitable for shareable handouts and specs. | Compact edge-inset card stack. | Elevated rounded card frame with `>= 48dp` actions. | Self-contained printable card frame with clean borders. |
| `journey_path` | Sequential progression spine connecting milestones, experiments, or stages. | Vertical timeline-like stage progression. | Vertical connected milestone flow. | Ordered vertical flow with CSS connector rules. |
| `workbench_split` | Dual-pane primary canvas and inspector/list split when width permits. | Graceful collapse to single stacked column (primary first). | Adaptive collapse on compact width, split on expanded. | CSS grid split on wide viewports, stacked below breakpoint. |

---

## 5. Orthogonal `NodeStyle` (6 Enums + `row_span`)

`NodeStyle` attaches orthogonal visual modifiers without introducing new `ViewNodeKind` variants:

| Field | JSON Values | Default | Notes |
| --- | --- | --- | --- |
| `surface` | `inherit`, `card`, `tinted`, `translucent`, `outlined`, `inverted` | `inherit` | Background/container material treatment. |
| `emphasis` | `subtle`, `default`, `elevated`, `hero` | `default` | Visual hierarchy weight. |
| `shape` | `theme_default`, `sharp`, `rounded`, `pill`, `chamfer` | `theme_default` | Corner geometry override. |
| `span` | `"1"`, `"2"`, `"full"` | `"1"` | Column span inside `LayoutFrame(bento_grid)`. |
| `row_span` | `u8` (`Option<u8>`) | omitted | Optional vertical span hint inside `bento_grid`. |
| `pattern` | `none`, `dots`, `grid`, `diagonal`, `paper_grain`, `linen_weave`, `halftone_soft`, `terrazzo_subtle` | `none` | Procedural texture; offline HTML `MUST` use CSS gradients only and `MUST NOT` contain `url(`. |
| `motion` | `none`, `spring`, `float`, `pulse` | `none` | `MUST` be gated by reduced-motion preferences (`HolmReducedMotion` / `rememberHolmReducedMotion()` / `prefers-reduced-motion`). |

---

## 6. Bounded `MicroAtomNode` Composition Contract

`MicroAtomNode` enables bounded custom card compositions on `List`, `RecordRow`, `Timeline`, `CoverShelf`, `KanbanBoard`, and `LayoutFrame`. It uses `#[serde(tag = "atom", rename_all = "snake_case")]`.

- **2 Layout Containers**:
  1. `row` (`spacing?: u8`, `children: MicroAtomNode[]`)
  2. `col` (`spacing?: u8`, `children: MicroAtomNode[]`)
- **6 Leaf Micro-Atoms**:
  1. `micro_text` (`value`, `style?: TextStyle`, `max_lines?: u8`, `tone_expr?`)
  2. `micro_badge` (`label`, `icon?`, `tone_expr?`)
  3. `micro_meter` (`current`, `target`, `kind?: "bar" | "ring" | "dots"`, `tone_expr?`)
  4. `micro_thumb` (`field`, `aspect?: "square" | "portrait" | "landscape"`)
  5. `micro_spark` (`data`, `mark?: "line" | "bar" | "area"`, `tone_expr?`)
  6. `micro_spacer` (`weight?: u8`)
- **Hard Structural Caps**:
  - `MAX_MICRO_ATOM_DEPTH = 3` (root node counts as depth `1`)
  - `MAX_MICRO_ATOM_CHILDREN = 6` direct children per `row` or `col`
  - `MAX_MICRO_ATOM_NODES = 16` total nodes per `card_layout` tree

Implementations `MUST` reject any `card_layout` violating these bounds during validation.

---

## 7. Theme Presets, 4 Morphological Axes & `ThemePackPalette`

### 7.1 `ThemeSpec` Fields

| Field | Values | Default (omitted on serialize) |
| --- | --- | --- |
| `style` | 12 presets below | `native` |
| `accent` | Semantic accent token (`Option<String>`) | omitted |
| `surface` | `auto`, `clean`, `textured`, `glass`, `flat` | `auto` |
| `typography` | `auto`, `sans`, `serif`, `mono`, `rounded` | `auto` |
| `density` | `comfortable`, `compact` | `comfortable` |
| `banner` | `none`, `horizon`, `grid`, `dots`, `wash` | `none` |
| `pack_palette` | `Option<ThemePackPalette>` | omitted |
| `progress_style` | `auto`, `bar_rounded`, `bar_sharp`, `segmented`, `ticks`, `ink_brush` | `auto` |
| `divider_style` | `auto`, `hairline`, `dashed`, `double_rule`, `dotted`, `spacer` | `auto` |
| `chart_geometry` | `auto`, `smooth`, `crisp`, `stepped`, `capsule`, `hatched` | `auto` |
| `elevation_model` | `auto`, `flat`, `soft_shadow`, `hard_offset`, `frosted`, `recessed` | `auto` |

### 7.2 12 Preset `ThemeStyle` Default Morphology Table

When any of the 4 morphological axes is `auto`, `ThemeSpec::resolved_morphology()` `MUST` resolve deterministically to the following non-`auto` tokens:

| `ThemeStyle` | `progress_style` | `divider_style` | `chart_geometry` | `elevation_model` |
| --- | --- | --- | --- | --- |
| `native` | `bar_rounded` | `hairline` | `smooth` | `soft_shadow` |
| `editorial_paper` | `ink_brush` | `double_rule` | `smooth` | `flat` |
| `swiss_brutal` | `bar_sharp` | `double_rule` | `stepped` | `hard_offset` |
| `cyber_telemetry` | `ticks` | `dashed` | `crisp` | `recessed` |
| `bento_glass` | `bar_rounded` | `hairline` | `capsule` | `frosted` |
| `eink_mono` | `segmented` | `dotted` | `hatched` | `flat` |
| `washi_journal` | `ink_brush` | `dashed` | `smooth` | `flat` |
| `retro_arcade` | `segmented` | `dashed` | `stepped` | `hard_offset` |
| `film_studio` | `ticks` | `hairline` | `crisp` | `recessed` |
| `botanical_zen` | `bar_rounded` | `spacer` | `smooth` | `soft_shadow` |
| `blueprint_arch` | `ticks` | `dotted` | `crisp` | `flat` |
| `warm_clay` | `bar_rounded` | `spacer` | `capsule` | `soft_shadow` |

### 7.3 Closed Community Theme Pack Schema (`holm.theme-pack/v1`)

- `schema_version`: `MUST` equal `"holm.theme-pack/v1"`.
- `MAX_THEME_PACK_BYTES = 16,384` (16 KiB raw JSON ceiling).
- `pack_id`: `MUST` match `^[a-z][a-z0-9_]{1,47}$`.
- `name`, `name_en`, `author`: `MUST` be non-blank.
- `ThemePack`, `ThemePackPalette`, and `ThemePackModePalette` all enforce `#[serde(deny_unknown_fields)]`.
- Fixed 6 slots per mode (`light` and `dark`): `bg_surface`, `bg_card`, `text_primary`, `text_secondary`, `accent`, `accent_fg`.
- Every color value `MUST` be a strict 7-byte ASCII `#RRGGBB` hex string (no alpha, no named colors, no `url(`, no CSS expressions).
- **8 Mandatory WCAG AA Contrast Pairs (`>= 4.5:1`)** — enforced in both `light` and `dark` modes:
  1. `text_primary` on `bg_card`
  2. `text_primary` on `bg_surface`
  3. `text_secondary` on `bg_card`
  4. `accent_fg` on `accent`

---

## 8. `tone_expr` & `CrossFilterSpec` Security Boundaries

### 8.1 `tone_expr`

- `MAX_TONE_EXPR_LEN = 256` bytes. Expressions exceeding 256 bytes `MUST` be rejected.
- Row-level `tone_expr` (on `MicroText`, `MicroBadge`, `MicroMeter`, `MicroSpark`, and row-bound nodes) `MUST NOT` invoke aggregation functions.
- `Tone::from_expr_str` defines the canonical case-insensitive trimmed mapping:
  - `"neutral"` → `Tone::Neutral`
  - `"accent"` → `Tone::Accent`
  - `"positive"` → `Tone::Positive`
  - `"warning"` → `Tone::Warning`
  - `"critical"` | `"danger"` → `Tone::Danger`
  - Any other string → `None` (safe fallback without error or injection).

### 8.2 `CrossFilterSpec`

`CrossFilterSpec` uses `#[serde(tag = "role", rename_all = "snake_case")]` and is strictly ephemeral in-memory state (zero SQLite writes, zero `oplog` entries):

- `{ "role": "source", "channel": "<string>", "value_field": "<string>" }`
- `{ "role": "target", "channel": "<string>", "match_field": "<string>" }`

In offline single-file HTML exports, cross-filtering `MUST` compare values using `getAttribute` equality checks and `MUST NOT` construct dynamic CSS selector strings from record data.

---

## 9. SQLite v8 Local-Only Table Isolation Promise

`SCHEMA_VERSION = 8`. The following **10 tables** introduced in schema migrations v6, v7, and v8 are permanently **local-only**:

| Schema Version | Table Name | Purpose |
| --- | --- | --- |
| v6 | `mcp_island_permissions` | Per-island MCP read/write/shape permission gates. |
| v6 | `mcp_audit_log` | Rolling local MCP tool invocation audit log (`MAX_MCP_AUDIT_LOG_ROWS = 5,000`). |
| v6 | `theme_packs` | Locally imported `holm.theme-pack/v1` palettes. |
| v7 | `agent_sessions` | Local agent conversation sessions. |
| v7 | `agent_messages` | Local agent conversation messages (`MAX_AGENT_UI_META_BYTES = 65,536`). |
| v7 | `agent_todos` | Local assistant todos. |
| v7 | `agent_one_shot_reminders` | Local one-shot assistant reminders. |
| v8 | `agent_routines` | Proactive read-only agent routines (`CHECK (read_only = 1)`). |
| v8 | `agent_routine_runs` | Local routine run inbox (`widget_json <= 8,192 B`, zero 64-hex attachment IDs). |
| v8 | `today_space_pins` | Today Space pinned island ordering and display hints. |

*(For completeness, earlier local-only tables from v4 and v5 — `cross_island_grants`, `reminder_fire_log`, `island_reminder_prefs`, `media_attachments`, and `attachment_refs` — likewise remain excluded from `oplog` and E2EE sync blobs.)*

**Isolation Guarantees**:

1. Writes to any of these 10 tables `MUST NOT` insert rows into `oplog`.
2. None of their columns or contents `MUST` ever appear inside sealed `.holmblob` plaintext batches.
3. Island deletion (`delete_island_with_orphans` / sync `island_delete`) cascades only island-scoped rows and `MUST` preserve global rows where `island_id IS NULL`.
4. `HolmStorage::open_read_only` opening legacy v1–v7 databases `MUST` guard missing tables via `table_has_column` and return empty results rather than SQL errors.

---

## 10. Sync `batch_version = 1 / 2` Wire Protocol Stability Promise

Encrypted sync frames (`.holmblob`) use the authenticated binary envelope format `HLM1`.

### 10.1 Binary Envelope Layout

| Offset / Size | Field | Description |
| --- | --- | --- |
| `0..4` (4 B) | `magic` | ASCII `b"HLM1"` (`ENVELOPE_MAGIC`). |
| `4` (1 B) | `envelope_version` | `0x01` (`ENVELOPE_VERSION`). |
| `5..13` (8 B) | `key_fingerprint` | Truncated key fingerprint; verified in constant time (`subtle::ConstantTimeEq`). |
| `13..29` (16 B) | `island_tag` | Keyed blind tag derived from `MasterKey` and `island_id` (plaintext `island_id` never appears in header or filename). |
| `29..31` (2 B) | `device_id_len` | Big-endian `u16` (`1..=128`). |
| `31..31+L` (L B) | `device_id` | UTF-8 validated safe device identifier. |
| `+8` (8 B) | `seq` | Big-endian `u64` monotonic per-device sequence number. |
| `+24` (24 B) | `nonce` | Fresh 24-byte CSPRNG `XNonce`. |
| Remainder | `ciphertext` | `XChaCha20-Poly1305` ciphertext including 16-byte Poly1305 tag. |

### 10.2 Canonical Length-Prefixed AAD

`build_canonical_aad` binds every unencrypted header field as:

```text
envelope_version (1 B)
  || key_fingerprint (8 B)
  || island_tag (16 B)
  || device_id_len (4 B, big-endian u32)
  || device_id (UTF-8 bytes)
  || seq (8 B, big-endian u64)
```

### 10.3 Inner Payload Framing & Safety Limits

The decrypted plaintext begins with a 1-byte `codec_byte`:

- `0x00` (`CODEC_RAW`): uncompressed UTF-8 JSON bytes of `SyncDeltaBatch`.
- `0x01` (`CODEC_DEFLATE`): raw DEFLATE stream decompressing to `SyncDeltaBatch` JSON.

Safety limits:
- `MAX_DECOMPRESSED_BYTES = 8 * 1024 * 1024` (8 MiB zip-bomb guard).
- `MAX_OPS_PER_BLOB = 200`.
- `MAX_UNCOMPRESSED_BATCH_BYTES = 512 * 1024` (512 KiB).

### 10.4 `batch_version` Scope Enforcement & Bidirectional Compatibility

`SyncDeltaBatch` carries `{ batch_version, island_id, device_id, seq, min_hlc, max_hlc, ops }`. `open_envelope` `MUST` enforce:

| `batch_version` | Constant | Permitted Scope |
| --- | --- | --- |
| `1` | `BATCH_VERSION` | Regular island operations (`island_id != GLOBAL_PREFS_ISLAND_ID` and no `island_delete` op). |
| `2` | `BATCH_VERSION_GLOBAL_PREFS` | Global preferences (`GLOBAL_PREFS_ISLAND_ID`) **or** batches consisting exclusively of `island_delete` tombstones. |

Any mismatch between `batch_version` and payload scope, or between header `device_id` / `seq` / `island_tag` and inner batch fields, `MUST` be rejected as `SyncBlobFailureKind::CorruptPayload`.

All v1.x implementations `MUST` retain bidirectional decoding support for both `batch_version = 1` and `batch_version = 2` frames without plaintext fallback.
