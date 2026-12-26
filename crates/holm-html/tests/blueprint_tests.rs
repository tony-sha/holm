use std::collections::BTreeMap;
use std::io::Write;
use std::path::PathBuf;

use data_encoding::BASE64URL_NOPAD;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use holm_html::blueprint::{
    commit_import_blueprint, decompress_bounded, encode_gallery_tier1_link,
    encode_island_blueprint, encode_stored_island_blueprint, load_gallery_template_ir,
    parse_blueprint_input, preview_import_blueprint, render_gallery_template_html, BlueprintTier,
    ParsedBlueprintInput, BLUEPRINT_CLIPBOARD_PREFIX, BLUEPRINT_URI_PREFIX, GALLERY_FIXED_NOW_MS,
    GALLERY_TEMPLATES, MAX_BLUEPRINT_DECOMPRESSED_BYTES, MAX_QR_URI_BYTES,
};
use holm_html::{HtmlError, HtmlLocale};
use holm_ir::{ActionStep, IslandIr, ThemeStyle};
use holm_storage::{HolmStorage, IndexSlotBinding};
use holm_validator::validate_candidate;

fn gallery_templates_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../site/gallery/templates")
}

fn make_minimal_custom_ir(island_id: &str, name: &str, description: &str) -> IslandIr {
    let json = serde_json::json!({
        "ir_version": "0.5",
        "meta": {
            "island_id": island_id,
            "name": name,
            "description": description,
            "icon": "sparkles",
            "accent": "blue",
            "capabilities": ["local_storage"]
        },
        "schema": {
            "entities": {
                "note": {
                    "label": "Notes",
                    "fields": {
                        "title": {
                            "field_type": "text",
                            "required": true
                        }
                    }
                }
            }
        },
        "state": {},
        "queries": {
            "all_notes": {
                "entity": "note",
                "limit": 20
            }
        },
        "views": {
            "home": {
                "id": "home_page",
                "type": "page",
                "title": name,
                "children": [
                    {
                        "id": "list_notes",
                        "type": "list",
                        "data": "queries.all_notes",
                        "item_template": {
                            "id": "row_note",
                            "type": "record_row",
                            "title": "{{item.title}}"
                        },
                        "empty_state": {
                            "id": "empty_notes",
                            "type": "empty_state",
                            "title": "Empty"
                        }
                    }
                ]
            }
        },
        "actions": {}
    });
    serde_json::from_value(json).expect("valid minimal custom IR")
}

#[test]
fn all_catalog_gallery_templates_pass_gates_1_through_4() {
    let catalog_path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../site/gallery/catalog.json");
    let catalog_raw = std::fs::read_to_string(&catalog_path).expect("read catalog.json");
    let catalog_json: serde_json::Value =
        serde_json::from_str(&catalog_raw).expect("parse catalog.json");
    let entries = catalog_json["templates"]
        .as_array()
        .expect("catalog.templates must be an array");

    assert_eq!(
        entries.len(),
        18,
        "expected 18 curated gallery templates (6 starter + 12 classic), found {}",
        entries.len()
    );
    assert_eq!(
        GALLERY_TEMPLATES.len(),
        entries.len(),
        "GALLERY_TEMPLATES must stay in sync with site/gallery/catalog.json"
    );

    let starter_count = GALLERY_TEMPLATES
        .iter()
        .filter(|m| m.tier == holm_html::blueprint::GalleryTemplateTier::Starter)
        .count();
    let classic_count = GALLERY_TEMPLATES
        .iter()
        .filter(|m| m.tier == holm_html::blueprint::GalleryTemplateTier::Classic)
        .count();
    assert_eq!(starter_count, 6);
    assert_eq!(classic_count, 12);

    for (entry, meta) in entries.iter().zip(GALLERY_TEMPLATES.iter()) {
        let slug = entry["slug"].as_str().expect("catalog slug");
        let style_str = entry["style"].as_str().expect("catalog style");
        let tier_str = entry["tier"].as_str().expect("catalog tier");
        let ir_version_str = entry["ir_version"].as_str().expect("catalog ir_version");
        assert_eq!(meta.slug, slug);
        assert_eq!(
            meta.tier.as_str(),
            tier_str,
            "catalog tier mismatch for '{slug}'"
        );
        assert_eq!(
            meta.ir_version, ir_version_str,
            "catalog ir_version mismatch for '{slug}'"
        );
        assert_eq!(
            holm_html::blueprint::parse_theme_style(style_str),
            Some(meta.style),
            "catalog style mismatch for '{slug}'"
        );
        for locale in [HtmlLocale::En, HtmlLocale::ZhHans] {
            let ir = load_gallery_template_ir(meta.slug, locale, None, None)
                .expect("load gallery template IR");
            assert_eq!(
                ir.ir_version, meta.ir_version,
                "ir_version mismatch for '{}' ({:?})",
                meta.slug, locale
            );
            assert_eq!(ir.meta.island_id, meta.slug);
            assert_eq!(ir.theme.as_ref().map(|t| t.style), Some(meta.style));
            let report = validate_candidate(None, &ir, None, GALLERY_FIXED_NOW_MS, 0);
            assert!(
                report.is_valid(),
                "template '{}' ({:?}) failed validation: {:?}",
                meta.slug,
                locale,
                report.errors
            );
        }
    }
}

#[test]
fn gallery_templates_html_artifacts_match_deterministic_render() {
    let dir = gallery_templates_dir();
    let update = std::env::var("UPDATE_GALLERY_TEMPLATES").is_ok();
    if update {
        std::fs::create_dir_all(&dir).expect("create templates dir");
    }

    for meta in GALLERY_TEMPLATES {
        for (locale, suffix) in [(HtmlLocale::En, "en"), (HtmlLocale::ZhHans, "zh")] {
            let rendered =
                render_gallery_template_html(meta.slug, locale).expect("render gallery HTML");
            let file_path = dir.join(format!("{}.{suffix}.html", meta.slug));
            if update {
                std::fs::write(&file_path, &rendered.html_content).expect("write template HTML");
            } else {
                let existing = std::fs::read_to_string(&file_path).unwrap_or_else(|e| {
                    panic!(
                        "missing prebuilt gallery artifact {} ({e}); run with UPDATE_GALLERY_TEMPLATES=1",
                        file_path.display()
                    )
                });
                assert_eq!(
                    existing,
                    rendered.html_content,
                    "drift detected in {} — regenerate with UPDATE_GALLERY_TEMPLATES=1",
                    file_path.display()
                );
            }
            assert!(rendered
                .html_content
                .contains("<meta http-equiv=\"Content-Security-Policy\""));
            assert!(rendered.html_content.contains("sha256-"));
            assert!(rendered
                .html_content
                .contains("<script type=\"application/json\" id=\"holm-spec\">"));
            assert_eq!(rendered.included_record_count, 0);
        }
    }
}

#[test]
fn tier1_gallery_link_is_short_and_round_trips() {
    let encoded = encode_gallery_tier1_link("reading_notes", ThemeStyle::EditorialPaper, "brown")
        .expect("encode tier 1");
    assert_eq!(encoded.tier, BlueprintTier::Tier1Gallery);
    let uri = encoded.qr_payload.as_deref().expect("tier 1 QR payload");
    assert!(uri.starts_with("holm://gallery/reading_notes?"));
    assert!(
        uri.len() <= 96,
        "expected ~60B short URI, got {}B",
        uri.len()
    );

    let parsed = parse_blueprint_input(uri).expect("parse tier 1 URI");
    assert_eq!(
        parsed,
        ParsedBlueprintInput::Gallery {
            slug: "reading_notes".to_string(),
            theme_override: Some(ThemeStyle::EditorialPaper),
            accent_override: Some("brown".to_string()),
        }
    );

    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    let preview = preview_import_blueprint(uri, &storage, HtmlLocale::En, GALLERY_FIXED_NOW_MS, 0)
        .expect("preview tier 1");
    assert!(preview.diagnostics.is_empty());
    assert_eq!(preview.resolved_island_id, "reading_notes");
    assert_eq!(preview.theme_style, ThemeStyle::EditorialPaper);
}

#[test]
fn tier2_compact_custom_island_encodes_qr_and_round_trips() {
    let ir = make_minimal_custom_ir("tiny_notes", "Tiny Notes", "Minimal note card");
    let encoded = encode_island_blueprint(&ir, None, true).expect("encode compact IR");
    assert_eq!(encoded.tier, BlueprintTier::Tier2CompactQr);
    assert!(encoded.uri_byte_len <= MAX_QR_URI_BYTES);
    let qr_uri = encoded.qr_payload.as_deref().expect("tier 2 QR payload");
    assert!(qr_uri.starts_with(BLUEPRINT_URI_PREFIX));
    assert!(encoded
        .clipboard_payload
        .starts_with(BLUEPRINT_CLIPBOARD_PREFIX));

    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    let preview =
        preview_import_blueprint(qr_uri, &storage, HtmlLocale::En, GALLERY_FIXED_NOW_MS, 0)
            .expect("preview tier 2");
    assert!(preview.diagnostics.is_empty(), "{:?}", preview.diagnostics);
    assert_eq!(preview.resolved_island_id, "tiny_notes");

    let (row, _p) =
        commit_import_blueprint(qr_uri, &storage, HtmlLocale::En, GALLERY_FIXED_NOW_MS, 0)
            .expect("commit tier 2");
    assert_eq!(row.island_id, "tiny_notes");
}

#[test]
fn tier3_complex_islands_honestly_omit_qr_and_use_clipboard() {
    let seeds = [
        (
            "caffeine_tracker",
            include_str!("../../../seeds/caffeine_tracker.json"),
        ),
        (
            "daily_ledger",
            include_str!("../../../seeds/daily_ledger.json"),
        ),
        (
            "habit_pulse",
            include_str!("../../../seeds/habit_pulse.json"),
        ),
    ];

    for (slug, raw) in seeds {
        let ir: IslandIr = serde_json::from_str(raw).expect("parse seed IR");
        let encoded = encode_island_blueprint(&ir, None, true).expect("encode seed");
        assert_eq!(
            encoded.tier,
            BlueprintTier::Tier3Fallback,
            "seed '{slug}' ({} B) should honestly downgrade to Tier 3",
            encoded.uri_byte_len
        );
        assert!(encoded.uri_byte_len > MAX_QR_URI_BYTES);
        assert!(
            encoded.qr_payload.is_none(),
            "Tier 3 MUST NOT emit an unscannable QR code"
        );
        assert!(encoded
            .clipboard_payload
            .starts_with(BLUEPRINT_CLIPBOARD_PREFIX));

        let storage = HolmStorage::open_in_memory().expect("open memory storage");
        let (row, preview) = commit_import_blueprint(
            &encoded.clipboard_payload,
            &storage,
            HtmlLocale::ZhHans,
            GALLERY_FIXED_NOW_MS,
            0,
        )
        .expect("round-trip Tier 3 clipboard payload");
        assert_eq!(row.island_id, slug);
        assert!(preview.diagnostics.is_empty());
    }
}

#[test]
fn sanitizer_redacts_secrets_and_excludes_user_records_and_grants() {
    let storage = HolmStorage::open_in_memory().expect("open memory storage");
    let ir = make_minimal_custom_ir(
        "secret_test",
        "Contact owner@example.com",
        "Token sk-1234567890abcdef and ghp_9876543210abcdef phone 13800138000",
    );
    let ir_json = serde_json::to_string(&ir).unwrap();
    storage
        .create_island("secret_test", "Secret Test", &ir_json, "init", 1_000)
        .unwrap();
    let mut payload = BTreeMap::new();
    payload.insert(
        "title".to_string(),
        serde_json::Value::String("TOP_SECRET_USER_RECORD".to_string()),
    );
    storage
        .insert_record(
            "secret_test",
            "note",
            1,
            payload,
            &IndexSlotBinding::default(),
            1_000,
        )
        .unwrap();

    let encoded =
        encode_stored_island_blueprint(&storage, "secret_test", None, true).expect("encode");
    assert!(encoded.sanitize_report.redacted_strings >= 2);
    assert!(!encoded.island_name.contains("owner@example.com"));

    let parsed = parse_blueprint_input(&encoded.clipboard_payload).expect("parse sanitized");
    let ParsedBlueprintInput::Blueprint { ir: decoded, .. } = parsed else {
        panic!("expected blueprint variant");
    };
    let dumped = serde_json::to_string(&decoded).unwrap();
    assert!(!dumped.contains("owner@example.com"));
    assert!(!dumped.contains("sk-1234567890abcdef"));
    assert!(!dumped.contains("ghp_9876543210abcdef"));
    assert!(!dumped.contains("13800138000"));
    assert!(!dumped.contains("TOP_SECRET_USER_RECORD"));
}

#[test]
fn cross_island_writes_are_stripped_and_external_grants_ignored() {
    let mut ir = make_minimal_custom_ir("source_hub", "Source Hub", "Links to target");
    let mut data = BTreeMap::new();
    data.insert("title".to_string(), "'hi'".to_string());
    ir.actions.insert(
        "sync_write".to_string(),
        holm_ir::ActionDef {
            confirm: None,
            steps: vec![
                ActionStep::InsertCrossIslandRecord {
                    target_island_id: "target_ledger".to_string(),
                    entity: "note".to_string(),
                    data,
                },
                ActionStep::DispatchIslandAction {
                    target_island_id: "target_ledger".to_string(),
                    action_id: "noop".to_string(),
                    args: BTreeMap::new(),
                },
                ActionStep::NavigateIsland {
                    target_island_id: "target_ledger".to_string(),
                    view_id: None,
                    params: BTreeMap::new(),
                },
            ],
        },
    );

    let encoded = encode_island_blueprint(&ir, None, true).expect("encode with stripping");
    assert_eq!(encoded.sanitize_report.stripped_cross_island_writes, 2);
    assert_eq!(
        encoded.sanitize_report.referenced_island_ids,
        vec!["target_ledger".to_string()]
    );

    // Simulate an untrusted payload trying to smuggle cross_island_grants, records, and sync_key.
    let mut raw_obj = serde_json::to_value(&ir).unwrap();
    let map = raw_obj.as_object_mut().unwrap();
    map.insert(
        "cross_island_grants".to_string(),
        serde_json::json!([{"source_island_id": "source_hub", "target_island_id": "target_ledger", "capability": "write_record"}]),
    );
    map.insert("records".to_string(), serde_json::json!([{"id": "evil"}]));
    map.insert("local_device_id".to_string(), serde_json::json!("dev-999"));
    map.insert("sync_key".to_string(), serde_json::json!("secret-key"));

    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder
        .write_all(&serde_json::to_vec(&raw_obj).unwrap())
        .unwrap();
    let uri = format!(
        "{BLUEPRINT_URI_PREFIX}{}",
        BASE64URL_NOPAD.encode(&encoder.finish().unwrap())
    );

    let storage = HolmStorage::open_in_memory().unwrap();
    let target = make_minimal_custom_ir("target_ledger", "Target Ledger", "Existing local island");
    storage
        .create_island(
            "target_ledger",
            "Target Ledger",
            &serde_json::to_string(&target).unwrap(),
            "init",
            1_000,
        )
        .unwrap();

    let preview = preview_import_blueprint(&uri, &storage, HtmlLocale::En, 2_000, 0)
        .expect("preview untrusted payload");
    assert!(preview.has_cross_island_refs);
    assert_eq!(preview.cross_island_write_count, 2);
    assert_eq!(
        preview.colliding_local_island_ids,
        vec!["target_ledger".to_string()]
    );
    assert!(preview
        .stripped_external_keys
        .contains(&"cross_island_grants".to_string()));
    assert!(preview
        .stripped_external_keys
        .contains(&"records".to_string()));
    assert!(preview
        .stripped_external_keys
        .contains(&"local_device_id".to_string()));
    assert!(preview
        .stripped_external_keys
        .contains(&"sync_key".to_string()));

    // Verify commit never inserts any cross_island_grants row.
    let (_row, _p) = commit_import_blueprint(&uri, &storage, HtmlLocale::En, 2_000, 0)
        .expect("commit validated blueprint");
    let grants = storage
        .list_cross_island_grants(Some("source_hub"))
        .expect("list grants");
    assert!(
        grants.is_empty(),
        "imported blueprint must leave cross_island_grants strictly empty"
    );
}

#[test]
fn zip_bomb_is_blocked_by_streaming_512_kib_limit() {
    // 600 KiB of zeroes compresses to < 1 KiB — classic Zip Bomb!
    let huge = vec![b'A'; 600 * 1024];
    let mut encoder = DeflateEncoder::new(Vec::new(), Compression::best());
    encoder.write_all(&huge).unwrap();
    let compressed = encoder.finish().unwrap();
    assert!(
        compressed.len() < 4_096,
        "sanity check: compressed bomb should be tiny, got {} B",
        compressed.len()
    );

    let err = decompress_bounded(&compressed, MAX_BLUEPRINT_DECOMPRESSED_BYTES)
        .expect_err("must reject payload expanding > 512 KiB");
    match err {
        HtmlError::PayloadTooLarge { actual, max } => {
            assert_eq!(max, MAX_BLUEPRINT_DECOMPRESSED_BYTES);
            assert_eq!(actual, MAX_BLUEPRINT_DECOMPRESSED_BYTES + 1);
        }
        other => panic!("expected PayloadTooLarge, got {other:?}"),
    }

    let uri = format!(
        "{BLUEPRINT_URI_PREFIX}{}",
        BASE64URL_NOPAD.encode(&compressed)
    );
    let err = parse_blueprint_input(&uri).expect_err("URI bomb must be rejected");
    assert!(matches!(err, HtmlError::PayloadTooLarge { .. }));
}

#[test]
fn sanitizer_strips_local_media_paths_and_sha256_refs_from_v040_primitives() {
    use holm_ir::{ViewNode, ViewNodeKind};

    let fake_sha = "a".repeat(64);
    let mut ir = make_minimal_custom_ir("media_test", "Media Test", "Gallery");
    if let ViewNodeKind::Page { children, .. } = &mut ir.views.get_mut("home").unwrap().kind {
        children.push(ViewNode {
            id: "gal_1".to_string(),
            column: None,
            kind: ViewNodeKind::MediaGallery {
                data: "queries.notes".to_string(),
                media_field: format!("attachments/aa/{fake_sha}.jpg"),
                caption: Some(format!("Photo {fake_sha} from /Users/alice/pic.jpg")),
                date_field: None,
                columns: Some(3),
                on_tap: None,
                on_add: None,
                empty_state: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
        children.push(ViewNode {
            id: "tl_1".to_string(),
            column: None,
            kind: ViewNodeKind::Timeline {
                data: "queries.notes".to_string(),
                date_field: "ts".to_string(),
                title: format!("holm-media://{fake_sha}"),
                subtitle: Some("file:///tmp/private.jpg".to_string()),
                badge: None,
                media_field: Some(fake_sha.clone()),
                tone: None,
                on_tap: None,
                empty_state: None,
                card_layout: None,
            },
            cross_filter: None,
            node_style: None,
            tone_expr: None,
        });
    }

    let (clean, _report) = holm_html::blueprint::sanitize_ir_for_blueprint(&ir, true);
    let dumped = serde_json::to_string(&clean).unwrap();
    assert!(!dumped.contains(&fake_sha), "SHA-256 leaked: {dumped}");
    assert!(
        !dumped.contains("attachments/"),
        "local attachment path leaked: {dumped}"
    );
    assert!(
        !dumped.contains("holm-media://"),
        "holm-media:// leaked: {dumped}"
    );
    assert!(!dumped.contains("file://"), "file:// leaked: {dumped}");
    assert!(
        !dumped.contains("/Users/"),
        "local user path leaked: {dumped}"
    );
}
