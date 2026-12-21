//! Pure-Rust, zero-network single-file offline HTML export and validated round-trip import for Holm.

pub mod assets;
pub mod blueprint;
pub mod charts;
pub mod error;
pub mod icons;
pub mod package;
pub mod primitives_gamify;
pub mod primitives_media_v5;
pub mod primitives_space;
pub mod primitives_tactile;
pub mod primitives_time;
pub mod primitives_v10;
pub mod render;
pub mod security;
pub mod seed_l10n;

pub use assets::{STATIC_CSS, STATIC_INLINE_JS, STATIC_INLINE_JS_SHA256};
pub use charts::render_chart_html;
pub use error::HtmlError;
pub use icons::render_icon_svg;
pub use package::{
    build_suffixed_island_id, commit_import_island, export_island_package_json,
    export_stored_island_package_json, extract_holm_spec_json, parse_import_payload,
    preview_import_island, resolve_conflict_island_id, HolmIslandPackage, HtmlExportMode,
    HtmlExportOptions, HtmlExportResult, HtmlLocale, ImportPreview, INCLUDED_RECORDS_NOTE,
    MAX_IMPORT_BYTES, MAX_RENAME_ATTEMPTS, PACKAGE_FORMAT, PACKAGE_VERSION,
};
pub use render::{
    export_island_html, export_island_html_from_ir, export_island_html_from_ir_with_media,
};
pub use security::{
    accent_class, base64_encode, build_csp_meta, build_pack_palette_style, csp_script_sha256,
    escape_html, escape_json_for_script, sanitize_finite, sha256_digest, tone_class,
};
pub use seed_l10n::localize_seed_text;
