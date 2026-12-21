use holm_agent_bridge::{ShapeMode, ShapeRequest, ShapeStep, ShaperSessionStore};
use holm_ir::{
    ChangeScope, IslandIr, ThemeBanner, ThemePackModePalette, ThemePackPalette, ThemeStyle,
    ThemeTypography,
};
use holm_storage::HolmStorage;

const NOW_MS: i64 = 1_766_200_000_000;
const TZ_OFFSET_SECS: i32 = 8 * 3600;

fn sample_palette() -> ThemePackPalette {
    let mode = ThemePackModePalette {
        bg_surface: "#F5F5F7".to_string(),
        bg_card: "#FFFFFF".to_string(),
        text_primary: "#111111".to_string(),
        text_secondary: "#52525B".to_string(),
        accent: "#1D4ED8".to_string(),
        accent_fg: "#FFFFFF".to_string(),
    };
    ThemePackPalette {
        light: mode,
        dark: ThemePackModePalette {
            bg_surface: "#161A20".to_string(),
            bg_card: "#1E232B".to_string(),
            text_primary: "#F4F4F5".to_string(),
            text_secondary: "#A1A1AA".to_string(),
            accent: "#60A5FA".to_string(),
            accent_fg: "#0B0D10".to_string(),
        },
    }
}

fn seed_rich_island_with_pack_palette() -> (HolmStorage, String) {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    let palette_json = serde_json::to_value(sample_palette()).expect("serialize palette");
    let ir = serde_json::json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": "vinyl_theme_test",
            "name": "黑胶唱片架",
            "icon": "list.bullet",
            "accent": "indigo"
        },
        "theme": {
            "style": "editorial_paper",
            "accent": "indigo",
            "pack_palette": palette_json
        },
        "schema": {
            "entities": {
                "albums": {
                    "fields": {
                        "title": { "field_type": "text", "required": true },
                        "artist": { "field_type": "text", "required": true },
                        "cover_att": { "field_type": "text", "required": false },
                        "played_at": { "field_type": "timestamp", "required": true }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "all_albums": {
                "entity": "albums",
                "aggregate": {},
                "compute": {}
            }
        },
        "actions": {
            "remove_album": {
                "steps": [
                    {
                        "op": "delete_record",
                        "entity": "albums",
                        "record_id": "args.record_id"
                    }
                ]
            },
            "noop_tip": {
                "steps": [
                    { "op": "toast", "message": "已就绪" }
                ]
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": "黑胶唱片架",
                "toolbar": [
                    {
                        "id": "btn_tip",
                        "type": "icon_button",
                        "icon": "plus.circle.fill",
                        "label": "添加",
                        "action": { "action": "noop_tip" }
                    }
                ],
                "children": [
                    {
                        "id": "shelf_covers",
                        "type": "cover_shelf",
                        "data": "queries.all_albums",
                        "cover_field": "cover_att",
                        "title": "{{item.title}}",
                        "subtitle": "{{item.artist}}",
                        "columns": 3
                    },
                    {
                        "id": "gallery_photos",
                        "type": "media_gallery",
                        "data": "queries.all_albums",
                        "media_field": "cover_att",
                        "caption": "{{item.title}}"
                    },
                    {
                        "id": "timeline_plays",
                        "type": "timeline",
                        "data": "queries.all_albums",
                        "date_field": "played_at",
                        "title": "{{item.title}}"
                    },
                    {
                        "id": "list_albums",
                        "type": "list",
                        "data": "queries.all_albums",
                        "item_template": {
                            "id": "row_album",
                            "type": "record_row",
                            "title": "{{item.title}}",
                            "subtitle": "{{item.artist}}",
                            "on_tap": {
                                "action": "remove_album",
                                "params": { "record_id": "{{item._id}}" }
                            }
                        },
                        "empty_state": {
                            "id": "empty_albums",
                            "type": "empty_state",
                            "title": "暂无唱片"
                        }
                    }
                ]
            }
        }
    });
    let ir_str = serde_json::to_string(&ir).expect("serialize island IR");
    let row = storage
        .create_island("vinyl_theme_test", "黑胶唱片架", &ir_str, "seed", NOW_MS)
        .expect("create seed island");
    (storage, row.island_id)
}

#[test]
fn shaper_restyle_all_three_formats_emit_only_theme_diff_and_update_arena_theme() {
    let cases = [
        (
            "top_level_theme",
            r#"{"kind":"patch","summary":"换成复古掌机主题","theme":{"style":"retro_arcade","font":"mono","banner":"grid"},"ops":[]}"#,
        ),
        (
            "explicit_theme_update_op",
            r#"{"kind":"patch","summary":"换成复古掌机主题","ops":[{"op":"theme.update","patch":{"style":"retro_arcade","typography":"mono","banner":"grid"}}]}"#,
        ),
        (
            "meta_update_nested_theme",
            r#"{"kind":"patch","summary":"换成复古掌机主题","ops":[{"op":"meta.update","patch":{"theme":{"style":"retro_arcade","font":"mono","banner":"grid"}}}]}"#,
        ),
    ];

    for (label, raw_output) in cases {
        let (storage, island_id) = seed_rich_island_with_pack_palette();
        let store = ShaperSessionStore::new();
        let begin = store
            .begin_shape(
                &storage,
                ShapeRequest {
                    mode: ShapeMode::PatchIsland {
                        island_id: island_id.clone(),
                        selected_ir_node_id: None,
                    },
                    instruction: "换成复古掌机主题".to_string(),
                },
            )
            .expect("begin patch shape");
        let session_id = match begin {
            ShapeStep::NeedLlm { session_id, .. } => session_id,
            other => panic!("{label}: expected NeedLlm, got {other:?}"),
        };

        let step = store
            .step_shape(
                &storage,
                &session_id,
                raw_output,
                NOW_MS + 100,
                TZ_OFFSET_SECS,
            )
            .expect("step patch shape");
        match step {
            ShapeStep::ReadyForPreview {
                change_items,
                preview_arena,
                ..
            } => {
                // 1. Strictly 1 Theme change item and ZERO spurious view diffs.
                assert_eq!(
                    change_items.len(),
                    1,
                    "{label}: expected exactly 1 diff item (Theme only), got: {change_items:?}"
                );
                assert_eq!(change_items[0].scope, ChangeScope::Theme, "{label}");
                assert!(
                    change_items[0].description.contains("复古掌机"),
                    "{label}: expected retro_arcade label in description, got '{}'",
                    change_items[0].description
                );

                // 2. Preview arena carries the new ThemeSpec and clears stale pack_palette.
                let arena_theme = preview_arena
                    .theme
                    .as_ref()
                    .unwrap_or_else(|| panic!("{label}: preview_arena.theme must be populated"));
                assert_eq!(arena_theme.style, ThemeStyle::RetroArcade, "{label}");
                assert_eq!(arena_theme.typography, ThemeTypography::Mono, "{label}");
                assert_eq!(arena_theme.banner, ThemeBanner::Grid, "{label}");
                assert_eq!(
                    arena_theme.pack_palette, None,
                    "{label}: switching preset style must clear stale pack_palette"
                );
            }
            other => panic!("{label}: expected ReadyForPreview, got {other:?}"),
        }

        // 3. Commit persists the updated ThemeSpec cleanly in SQLite head revision.
        store
            .commit_shape(&storage, &session_id, NOW_MS + 200)
            .expect("commit theme patch");
        let head = storage
            .get_head_revision(&island_id)
            .expect("read head revision");
        let committed: IslandIr = serde_json::from_str(&head.ir_json).expect("parse committed IR");
        let committed_theme = committed.theme.expect("committed IR must have theme");
        assert_eq!(committed_theme.style, ThemeStyle::RetroArcade, "{label}");
        assert_eq!(committed_theme.typography, ThemeTypography::Mono, "{label}");
        assert_eq!(committed_theme.banner, ThemeBanner::Grid, "{label}");
        assert_eq!(committed_theme.pack_palette, None, "{label}");
    }
}
