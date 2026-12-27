//! IR v1.0 freeze regression suite for all 9 built-in starter islands.
//!
//! Covers all 9 `seeds/*.json` (plus bilingual gallery specs for the 6 gallery starter islands).

use std::path::{Path, PathBuf};

use holm_ir::{IslandIr, PageArchetype, ThemeStyle, ViewNode, ViewNodeKind, IR_VERSION_V1_0};

const AGENT_STARTER_SLUGS: &[(&str, PageArchetype, ThemeStyle)] = &[
    (
        "agent_approvals",
        PageArchetype::HeroCockpit,
        ThemeStyle::BlueprintArch,
    ),
    (
        "eval_cockpit",
        PageArchetype::HeroCockpit,
        ThemeStyle::BlueprintArch,
    ),
    (
        "agent_task_inbox",
        PageArchetype::WorkbenchSplit,
        ThemeStyle::BentoGlass,
    ),
    (
        "local_knowledge_cards",
        PageArchetype::EditorialMagazine,
        ThemeStyle::EditorialPaper,
    ),
];

const STARTER_GALLERY_SLUGS: &[(&str, PageArchetype, ThemeStyle)] = &[
    (
        "life_lab",
        PageArchetype::JourneyPath,
        ThemeStyle::BlueprintArch,
    ),
    (
        "weekend_handoff",
        PageArchetype::ArtifactCard,
        ThemeStyle::BentoGlass,
    ),
    (
        "decision_journal",
        PageArchetype::EditorialMagazine,
        ThemeStyle::EditorialPaper,
    ),
    (
        "object_afterlife",
        PageArchetype::EditorialMagazine,
        ThemeStyle::FilmStudio,
    ),
    (
        "temp_rule_lab",
        PageArchetype::ArtifactCard,
        ThemeStyle::SwissBrutal,
    ),
    (
        "user_manual",
        PageArchetype::EditorialMagazine,
        ThemeStyle::WashiJournal,
    ),
];

const CLASSIC_STARTER_SLUGS: &[(&str, PageArchetype, ThemeStyle)] = &[
    (
        "caffeine_tracker",
        PageArchetype::HeroCockpit,
        ThemeStyle::WarmClay,
    ),
    (
        "daily_ledger",
        PageArchetype::WorkbenchSplit,
        ThemeStyle::Native,
    ),
    (
        "habit_pulse",
        PageArchetype::JourneyPath,
        ThemeStyle::BotanicalZen,
    ),
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("repo root")
        .to_path_buf()
}

fn contains_64_hex_token(text: &str) -> bool {
    let mut run = 0usize;
    for b in text.bytes() {
        if b.is_ascii_hexdigit() && !b.is_ascii_uppercase() {
            run += 1;
            if run == 64 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn assert_home_archetype(ir: &IslandIr, expected: PageArchetype, label: &str) {
    let home = ir
        .views
        .get("home")
        .unwrap_or_else(|| panic!("{label}: missing 'home' view"));
    match &home.kind {
        ViewNodeKind::Page { archetype, .. } => {
            assert_eq!(
                *archetype,
                Some(expected),
                "{label}: unexpected home archetype"
            );
        }
        other => panic!("{label}: home view is not a Page: {other:?}"),
    }
}

fn count_nodes(node: &ViewNode) -> usize {
    let mut total = 1usize;
    match &node.kind {
        ViewNodeKind::Page {
            toolbar, children, ..
        } => {
            for child in toolbar.iter().chain(children.iter()) {
                total += count_nodes(child);
            }
        }
        ViewNodeKind::Section { children, .. }
        | ViewNodeKind::VStack { children, .. }
        | ViewNodeKind::HStack { children, .. }
        | ViewNodeKind::MetricGrid { children, .. }
        | ViewNodeKind::ActionChips { children, .. }
        | ViewNodeKind::Form { children, .. } => {
            for child in children {
                total += count_nodes(child);
            }
        }
        ViewNodeKind::List {
            item_template,
            empty_state,
            ..
        } => {
            total += count_nodes(item_template);
            total += count_nodes(empty_state);
        }
        ViewNodeKind::LayoutFrame { children, .. } => {
            for child in children {
                total += count_nodes(child);
            }
        }
        _ => {}
    }
    total
}

#[test]
fn freeze_flagship_six_seeds_bilingual() {
    let root = repo_root();

    for &(slug, expected_archetype, expected_style) in AGENT_STARTER_SLUGS
        .iter()
        .chain(STARTER_GALLERY_SLUGS.iter())
        .chain(CLASSIC_STARTER_SLUGS.iter())
    {
        let seed_path = root.join(format!("seeds/{slug}.json"));
        let apple_path = root.join(format!(
            "apple/HolmKit/Sources/HolmKit/Resources/Seeds/{slug}.json"
        ));
        let android_path = root.join(format!("android/app/src/main/assets/seeds/{slug}.json"));

        let seed_raw = std::fs::read_to_string(&seed_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", seed_path.display()));
        let apple_raw = std::fs::read_to_string(&apple_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", apple_path.display()));
        let android_raw = std::fs::read_to_string(&android_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", android_path.display()));

        assert_eq!(seed_raw, apple_raw, "{slug}: Apple seed mirror drifted");
        assert_eq!(seed_raw, android_raw, "{slug}: Android seed mirror drifted");
        assert!(
            !contains_64_hex_token(&seed_raw),
            "{slug}: seed must not contain real 64-hex attachment IDs"
        );

        let seed_ir: IslandIr = serde_json::from_str(&seed_raw)
            .unwrap_or_else(|e| panic!("{slug}: failed to deserialize seed IR: {e}"));
        assert_eq!(seed_ir.ir_version, IR_VERSION_V1_0);
        assert_eq!(seed_ir.meta.island_id, slug);
        assert!(
            seed_ir.meta.cover_attachment_id.is_none(),
            "{slug}: cover_attachment_id must be None"
        );
        assert_eq!(
            seed_ir.theme.as_ref().map(|t| t.style),
            Some(expected_style),
            "{slug}: unexpected theme style"
        );
        assert_home_archetype(&seed_ir, expected_archetype, slug);

        // Verify deterministic serde roundtrip preserves identical structure and key fields.
        let roundtrip_json =
            serde_json::to_string(&seed_ir).unwrap_or_else(|e| panic!("{slug}: re-serialize: {e}"));
        let roundtrip_ir: IslandIr = serde_json::from_str(&roundtrip_json)
            .unwrap_or_else(|e| panic!("{slug}: re-deserialize: {e}"));
        assert_eq!(seed_ir, roundtrip_ir, "{slug}: IR roundtrip mismatch");
        assert!(
            count_nodes(seed_ir.views.get("home").expect("home view")) >= 5,
            "{slug}: home view unexpectedly sparse"
        );
    }

    // Verify both EN and ZH gallery specs for the 6 starter gallery templates.
    for &(slug, expected_archetype, expected_style) in STARTER_GALLERY_SLUGS {
        for locale in ["en", "zh"] {
            let spec_path = root.join(format!("site/gallery/specs/{slug}.{locale}.json"));
            let spec_raw = std::fs::read_to_string(&spec_path)
                .unwrap_or_else(|e| panic!("failed to read {}: {e}", spec_path.display()));
            assert!(
                !contains_64_hex_token(&spec_raw),
                "{slug}.{locale}: gallery spec must not contain 64-hex attachment IDs"
            );
            let spec_ir: IslandIr = serde_json::from_str(&spec_raw)
                .unwrap_or_else(|e| panic!("{slug}.{locale}: deserialize failed: {e}"));
            assert_eq!(spec_ir.ir_version, IR_VERSION_V1_0);
            assert_eq!(spec_ir.meta.island_id, slug);
            assert!(spec_ir.meta.cover_attachment_id.is_none());
            assert_eq!(
                spec_ir.theme.as_ref().map(|t| t.style),
                Some(expected_style)
            );
            assert_home_archetype(&spec_ir, expected_archetype, &format!("{slug}.{locale}"));

            let spec_rt_json = serde_json::to_string(&spec_ir)
                .unwrap_or_else(|e| panic!("{slug}.{locale}: re-serialize: {e}"));
            let spec_rt: IslandIr = serde_json::from_str(&spec_rt_json)
                .unwrap_or_else(|e| panic!("{slug}.{locale}: re-deserialize: {e}"));
            assert_eq!(
                spec_ir, spec_rt,
                "{slug}.{locale}: gallery spec roundtrip mismatch"
            );
        }
    }
}

#[test]
fn freeze_all_nine_starter_seeds_v10_source_roundtrip() {
    let root = repo_root();
    for &(slug, expected_archetype, expected_style) in AGENT_STARTER_SLUGS
        .iter()
        .chain(STARTER_GALLERY_SLUGS.iter())
        .chain(CLASSIC_STARTER_SLUGS.iter())
    {
        let seed_path = root.join(format!("seeds/{slug}.json"));
        let seed_raw = std::fs::read_to_string(&seed_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", seed_path.display()));
        assert!(!contains_64_hex_token(&seed_raw));
        let seed_ir: IslandIr = serde_json::from_str(&seed_raw)
            .unwrap_or_else(|e| panic!("{slug}: failed to deserialize seed IR: {e}"));
        assert_eq!(seed_ir.ir_version, IR_VERSION_V1_0);
        assert_eq!(seed_ir.meta.island_id, slug);
        assert!(seed_ir.meta.cover_attachment_id.is_none());
        assert_eq!(
            seed_ir.theme.as_ref().map(|t| t.style),
            Some(expected_style)
        );
        assert_home_archetype(&seed_ir, expected_archetype, slug);
        let rt: IslandIr = serde_json::from_str(&serde_json::to_string(&seed_ir).unwrap()).unwrap();
        assert_eq!(seed_ir, rt);
    }
}
