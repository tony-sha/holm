//! Deterministic four-gate validator, `Backup`-based SQLite Shadow Dry-Run, and privacy-sanitized diagnostics for Holm.

pub mod diagnostic;
pub mod gate1;
pub mod gate2;
pub mod gate3;
pub mod gate4;
pub mod primitives_dev;
pub mod primitives_gamify;
pub mod primitives_media_v5;
pub mod primitives_space;
pub mod primitives_tactile;
pub mod primitives_time;
pub mod primitives_v10;

use holm_ir::IslandIr;
use holm_storage::HolmStorage;

pub use diagnostic::{DiagnosticError, ValidationReport};
pub use gate1::{is_valid_identifier, is_whitelisted_accent, is_whitelisted_icon};
pub use gate4::MAX_UI_TREE_DEPTH;

/// Runs all four deterministic validation gates on `candidate_ir`.
///
/// When `storage` is provided and static gates pass, Gate 3 executes a full page-level
/// `rusqlite::backup::Backup` shadow dry-run in `:memory:`.
#[must_use]
pub fn validate_candidate(
    base_ir: Option<&IslandIr>,
    candidate_ir: &IslandIr,
    storage: Option<&HolmStorage>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> ValidationReport {
    let mut errors = Vec::new();

    gate1::run_gate1(candidate_ir, &mut errors);
    gate2::run_gate2(base_ir, candidate_ir, storage, &mut errors);
    gate4::run_gate4(base_ir, candidate_ir, &mut errors);

    // Run Gate 3 Shadow Dry-Run against real storage when static reference/syntax checks succeeded.
    let has_gate1_or_2_errors = errors.iter().any(|e| e.gate <= 2);
    if !has_gate1_or_2_errors {
        if let Some(st) = storage {
            gate3::run_gate3(candidate_ir, st, now_ms, tz_offset_secs, &mut errors);
        }
    }

    ValidationReport::from_errors(errors)
}

/// Validates a synced revision replayed from a peer device using Gates 1..=4 while allowing
/// historical pre-Item129 `FormMode::Edit` nodes that lack `record_id` so existing islands
/// sync cleanly to newly paired devices without quarantine or root-revision drop.
#[must_use]
pub fn validate_synced_revision(
    base_ir: Option<&IslandIr>,
    candidate_ir: &IslandIr,
    storage: Option<&HolmStorage>,
    now_ms: i64,
    tz_offset_secs: i32,
) -> ValidationReport {
    let mut errors = Vec::new();

    gate1::run_gate1(candidate_ir, &mut errors);
    gate2::run_gate2_with_options(
        base_ir,
        candidate_ir,
        storage,
        gate2::Gate2Options {
            allow_legacy_edit_form_without_record_id: true,
        },
        &mut errors,
    );
    gate4::run_gate4(base_ir, candidate_ir, &mut errors);

    let has_gate1_or_2_errors = errors.iter().any(|e| e.gate <= 2);
    if !has_gate1_or_2_errors {
        if let Some(st) = storage {
            gate3::run_gate3(candidate_ir, st, now_ms, tz_offset_secs, &mut errors);
        }
    }

    ValidationReport::from_errors(errors)
}

/// Validates a Time Machine rollback target IR against live storage using Gate 2 + Gate 3.
#[must_use]
pub fn validate_rollback(
    target_ir: &IslandIr,
    storage: &HolmStorage,
    now_ms: i64,
    tz_offset_secs: i32,
) -> ValidationReport {
    let mut errors = Vec::new();

    gate2::run_gate2_with_options(
        None,
        target_ir,
        Some(storage),
        gate2::Gate2Options {
            allow_legacy_edit_form_without_record_id: true,
        },
        &mut errors,
    );

    let has_gate2_errors = errors.iter().any(|e| e.gate == 2);
    if !has_gate2_errors {
        gate3::run_gate3(target_ir, storage, now_ms, tz_offset_secs, &mut errors);
    }

    ValidationReport::from_errors(errors)
}
