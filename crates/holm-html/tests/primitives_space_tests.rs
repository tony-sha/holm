pub use holm_html::{package, security};

#[path = "../src/primitives_space.rs"]
mod primitives_space;

use std::collections::BTreeMap;

use holm_html::HtmlLocale;
use holm_ir::{ThemeStyle, Tone};
use holm_runtime::{CoverItem, KanbanColumnMeta, KanbanItem, QuadrantPoint};
use primitives_space::{
    is_safe_jpeg_data_uri, render_cover_shelf_html, render_deterministic_cover_svg,
    render_kanban_board_html, render_quadrant_board_html, SPACE_PRIMITIVES_CSS,
};

#[test]
fn cover_shelf_escapes_xss_and_validates_inline_data_uri() {
    let payload = "<script>alert(1)</script>";
    let valid_id = "b".repeat(64);
    let safe_uri = "data:image/jpeg;base64,/9j/4AAQSkZJRg==";
    let bad_uri = "javascript:alert(1)";

    assert!(is_safe_jpeg_data_uri(safe_uri));
    assert!(!is_safe_jpeg_data_uri(bad_uri));
    assert!(!is_safe_jpeg_data_uri("data:image/svg+xml;base64,PHN2Zz4="));

    let mut thumbs = BTreeMap::new();
    thumbs.insert(valid_id.clone(), safe_uri.to_string());

    let html = render_cover_shelf_html(
        3,
        Some(Tone::Accent),
        &[
            CoverItem {
                record_id: "r1".to_string(),
                title: payload.to_string(),
                subtitle: Some("Author & \"Co\"".to_string()),
                cover_attachment_id: Some(valid_id),
                cover_seed: "seed1".to_string(),
                badge: Some("<b>5.0</b>".to_string()),
                progress: Some(0.65),
                on_tap: None,
            },
            CoverItem {
                record_id: "r2".to_string(),
                title: "黑胶专辑".to_string(),
                subtitle: Some("Miles Davis".to_string()),
                cover_attachment_id: None,
                cover_seed: "vinyl:miles".to_string(),
                badge: None,
                progress: Some(f64::NAN),
                on_tap: None,
            },
        ],
        ThemeStyle::BentoGlass,
        HtmlLocale::ZhHans,
        Some(&thumbs),
        7,
    );

    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;alert(1)&lt;/script&gt;"));
    assert!(html.contains("&lt;b&gt;5.0&lt;/b&gt;"));
    assert!(html.contains(safe_uri));
    assert!(html.contains("aria-valuenow=\"65\""));
    assert!(html.contains("viewBox=\"0 0 180 240\""));
    assert!(SPACE_PRIMITIVES_CSS.contains(".holm-cover-shelf"));

    let empty = render_cover_shelf_html(3, None, &[], ThemeStyle::Native, HtmlLocale::En, None, 1);
    assert!(empty.contains("No covers yet"));
}

#[test]
fn deterministic_cover_svg_is_stable_and_monochrome_safe() {
    let s1 = render_deterministic_cover_svg(
        "Dune",
        Some("Frank Herbert"),
        "Dune:Frank",
        ThemeStyle::EditorialPaper,
        1,
    );
    let s2 = render_deterministic_cover_svg(
        "Dune",
        Some("Frank Herbert"),
        "Dune:Frank",
        ThemeStyle::EditorialPaper,
        1,
    );
    assert_eq!(s1, s2);

    let mono = render_deterministic_cover_svg("Dune", None, "Dune", ThemeStyle::EinkMono, 2);
    assert!(mono.contains("var(--bg-card)"));
    assert!(mono.contains("var(--text-primary)"));
}

#[test]
fn kanban_board_renders_zero_js_column_switcher_and_escapes_xss() {
    let html = render_kanban_board_html(
        &[
            KanbanColumnMeta {
                key: "todo".to_string(),
                label: "想读".to_string(),
                count: 1,
            },
            KanbanColumnMeta {
                key: "done".to_string(),
                label: "已读".to_string(),
                count: 0,
            },
        ],
        &[KanbanItem {
            column_key: "todo".to_string(),
            record_id: "r1".to_string(),
            title: "<img src=x onerror=alert(1)>".to_string(),
            subtitle: Some("Sub".to_string()),
            trailing: Some("4.5★".to_string()),
            on_tap: None,
        }],
        Some(Tone::Accent),
        HtmlLocale::ZhHans,
        3,
    );

    assert!(!html.contains("<script"));
    assert!(!html.contains("<img src=x"));
    assert!(html.contains("&lt;img src=x onerror=alert(1)&gt;"));
    assert!(html.contains("type=\"radio\""));
    assert!(html.contains("暂无条目"));
}

#[test]
fn quadrant_board_renders_responsive_svg_guards_nan_and_escapes_xss() {
    let html = render_quadrant_board_html(
        "情绪<script>",
        &[
            "高能愉悦".to_string(),
            "高能紧绷".to_string(),
            "低能平静".to_string(),
            "低能低落".to_string(),
        ],
        &[QuadrantPoint {
            record_id: "p1".to_string(),
            label: "咖啡<svg/onload=1>".to_string(),
            x_norm: f64::NAN,
            y_norm: 2.5,
            raw_x: f64::INFINITY,
            raw_y: 95.0,
            on_tap: None,
        }],
        Some(Tone::Positive),
        ThemeStyle::CyberTelemetry,
        HtmlLocale::ZhHans,
    );

    assert!(!html.contains("NaN"));
    assert!(!html.contains("inf"));
    assert!(!html.contains("<script>"));
    assert!(html.contains("&lt;script&gt;"));
    assert!(html.contains("咖啡&lt;svg/onload=1&gt;"));
    assert!(html.contains("viewBox=\"0 0 560 380\""));
    assert!(html.contains("<circle"));
}
