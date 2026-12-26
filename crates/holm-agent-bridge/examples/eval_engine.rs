//! Evaluation transport: a stateful JSON-lines stdio server that drives the
//! PRODUCTION agent dispatch path (`dispatch_agent_tool`) against a real
//! file-backed `HolmStorage` SQLite database.
//!
//! The Python golden runner spawns one process per case and exchanges one
//! JSON request/response per line. This is evaluation infrastructure, not part
//! of the shipped App surface; the App uses `holm-ffi` with the same
//! `dispatch_agent_tool` entry point.
//!
//! Protocol (request -> response, one JSON object per line):
//!   {"op":"init","db_path":...,"now_ms":...,"seeds":[{id,name,ir}],
//!    "seed_records":[{island_id,entity,record_id,fields,created_at}]}
//!   {"op":"call","name":...,"args":{...},"ctx":{...}}
//!   {"op":"undo","token":...,"now_ms":...}
//!   {"op":"confirm_preview","preview_id":...,"now_ms":...}
//!   {"op":"amount_guard","user_text":...,"final_text":...,"island_id":...,
//!    "mode":...,"write_committed":...}
//!   {"op":"ping"} / {"op":"shutdown"}
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};

use holm_agent_bridge::{
    dispatch_agent_tool, evaluate_amount_guard, undo_agent_action, AgentToolContext,
    AgentToolState, AgentUndoEntry, AmountGuardRequest,
};
use holm_ir::IslandIr;
use holm_runtime::ir_entity_binding;
use holm_storage::HolmStorage;
use serde_json::{json, Value};

struct Engine {
    storage: Option<HolmStorage>,
    state: AgentToolState,
    /// Chat session created at init so confirmed pin commits persist their
    /// provenance `agent_messages` row against a real FK-valid session.
    session_id: Option<String>,
}

fn reply(line: &mut impl Write, value: Value) {
    let _ = serde_json::to_writer(&mut *line, &value);
    let _ = line.write_all(b"\n");
    let _ = line.flush();
}

fn err_reply(line: &mut impl Write, id: Option<&Value>, message: String) {
    reply(
        line,
        json!({"id": id.cloned(), "ok": false, "error": message}),
    );
}

fn amount_guard_op(req: &Value) -> Result<Value, String> {
    let user_text = req.get("user_text").and_then(Value::as_str).unwrap_or("");
    let final_text = req.get("final_text").and_then(Value::as_str).unwrap_or("");
    let island_id = req.get("island_id").and_then(Value::as_str);
    let mode = req.get("mode").and_then(Value::as_str);
    let write_committed = req
        .get("write_committed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let decision = evaluate_amount_guard(&AmountGuardRequest {
        user_text,
        final_text,
        island_id,
        mode,
        write_committed,
    });
    serde_json::to_value(decision).map_err(|e| format!("serialize guard decision: {e}"))
}

fn init_engine(eng: &mut Engine, req: &Value) -> Result<Value, String> {
    let db_path = req
        .get("db_path")
        .and_then(Value::as_str)
        .ok_or("init.db_path required")?;
    let now_ms = req.get("now_ms").and_then(Value::as_i64).unwrap_or(0);

    let storage = HolmStorage::open(db_path).map_err(|e| format!("open db: {e}"))?;

    // Seed islands (full canonical IR documents from seeds/*.json).
    if let Some(seeds) = req.get("seeds").and_then(Value::as_array) {
        for seed in seeds {
            let id = seed
                .get("id")
                .and_then(Value::as_str)
                .ok_or("seed.id required")?;
            let ir_val = seed
                .get("ir")
                .ok_or_else(|| format!("seed {id} missing ir"))?;
            let ir_json = serde_json::to_string(ir_val).map_err(|e| e.to_string())?;
            let name = seed
                .get("name")
                .and_then(Value::as_str)
                .map(str::to_string)
                .or_else(|| {
                    ir_val
                        .get("meta")
                        .and_then(|m| m.get("name"))
                        .and_then(Value::as_str)
                        .map(str::to_string)
                })
                .unwrap_or_else(|| id.to_string());
            storage
                .create_island(id, &name, &ir_json, "eval-seed", now_ms)
                .map_err(|e| format!("seed island {id}: {e}"))?;
        }
    }

    // Seed records with stable explicit ids (golden focus ids such as
    // `rec_seed_1`), using the same projection/oplog machinery as product
    // inserts.
    let mut seeded_records = 0usize;
    if let Some(records) = req.get("seed_records").and_then(Value::as_array) {
        for rec in records {
            let island_id = rec
                .get("island_id")
                .and_then(Value::as_str)
                .ok_or("seed_record.island_id required")?;
            let entity = rec
                .get("entity")
                .and_then(Value::as_str)
                .ok_or("seed_record.entity required")?;
            let record_id = rec
                .get("record_id")
                .and_then(Value::as_str)
                .ok_or("seed_record.record_id required")?;
            let fields_val = rec
                .get("fields")
                .and_then(Value::as_object)
                .ok_or("seed_record.fields required")?;
            let created_at = rec
                .get("created_at")
                .and_then(Value::as_i64)
                .unwrap_or(now_ms);

            let head = storage
                .get_head_revision(island_id)
                .map_err(|e| format!("head revision {island_id}: {e}"))?;
            let ir: IslandIr = serde_json::from_str(&head.ir_json)
                .map_err(|e| format!("parse seed ir {island_id}: {e}"))?;
            let binding = ir_entity_binding(&ir, entity);
            let mut payload: BTreeMap<String, Value> = BTreeMap::new();
            for (k, v) in fields_val {
                payload.insert(k.clone(), v.clone());
            }
            storage
                .seed_record_with_id(
                    island_id,
                    entity,
                    record_id,
                    head.schema_rev,
                    payload,
                    &binding,
                    created_at,
                )
                .map_err(|e| format!("seed record {record_id}: {e}"))?;
            seeded_records += 1;
        }
    }

    // A real agent session backs the pin provenance message so the
    // agent_messages -> agent_sessions foreign key is satisfied.
    let session = storage
        .create_agent_session(None, "eval-agent-session", now_ms)
        .map_err(|e| format!("create agent session: {e}"))?;
    let session_id = session.session_id.clone();

    eng.storage = Some(storage);
    eng.state = AgentToolState::new();
    eng.session_id = Some(session_id.clone());
    Ok(json!({"seeded_records": seeded_records, "session_id": session_id}))
}

fn call_tool(eng: &mut Engine, req: &Value) -> Result<Value, String> {
    let storage = eng
        .storage
        .as_ref()
        .ok_or_else(|| "engine not initialized".to_string())?;
    let name = req
        .get("name")
        .and_then(Value::as_str)
        .ok_or("call.name required")?;
    let args = req.get("args").cloned().unwrap_or_else(|| json!({}));
    let args_json = serde_json::to_string(&args).map_err(|e| e.to_string())?;

    let ctx: AgentToolContext = match req.get("ctx") {
        Some(v) => serde_json::from_value(v.clone()).unwrap_or_default(),
        None => AgentToolContext::default(),
    };

    let output = dispatch_agent_tool(storage, &mut eng.state, &ctx, name, &args_json);
    // Expose the exact accepted candidate IR for preview-producing tools so the
    // Python grading adapter can run its pure form/chart attribution on the
    // SAME document the production gates accepted (not the raw model draft).
    let candidate = match output.preview_id.as_deref() {
        Some(pid) => eng.state.pending.get(pid).and_then(|item| match item {
            holm_agent_bridge::agent_tools::AgentPendingItem::SandboxPreview {
                candidate_ir_json,
                is_create,
                ..
            } => serde_json::from_str::<Value>(candidate_ir_json)
                .ok()
                .map(|ir| json!({"ir": ir, "is_create": is_create})),
            holm_agent_bridge::agent_tools::AgentPendingItem::PinMiniWidget { spec } => {
                let ir = serde_json::from_str::<Value>(&spec.candidate_ir_json).ok();
                let payload = serde_json::from_str::<Value>(&spec.payload_json).ok();
                Some(json!({
                    "ir": ir,
                    "is_create": false,
                    "pin_mini_widget": true,
                    "payload": payload,
                }))
            }
            _ => None,
        }),
        None => None,
    };
    Ok(json!({
        "ok": output.ok,
        "tool_name": output.tool_name,
        "side_effect": output.side_effect,
        "payload_json": output.payload_json,
        "undo_token": output.undo_token,
        "preview_id": output.preview_id,
        "error_code": output.error_code,
        "candidate": candidate,
    }))
}

fn undo(eng: &mut Engine, req: &Value) -> Result<Value, String> {
    let storage = eng.storage.as_ref().ok_or("engine not initialized")?;
    let token = req
        .get("token")
        .and_then(Value::as_str)
        .ok_or("undo.token required")?;
    let now_ms = req.get("now_ms").and_then(Value::as_i64).unwrap_or(0);
    let done = undo_agent_action(storage, &mut eng.state, token, now_ms)?;
    Ok(json!({"undone": done}))
}

fn confirm_preview(eng: &mut Engine, req: &Value) -> Result<Value, String> {
    // Minimal eval-side commit mirroring holm-ffi confirm_agent_sandbox_preview
    // for the create/patch paths exercised by the golden cases.
    let storage = eng.storage.as_ref().ok_or("engine not initialized")?;
    let preview_id = req
        .get("preview_id")
        .and_then(Value::as_str)
        .ok_or("confirm_preview.preview_id required")?;
    let now_ms = req.get("now_ms").and_then(Value::as_i64).unwrap_or(0);

    // Clone before the shared storage borrow so the PinMiniWidget arm can
    // thread the init-created session into commit_pin.
    let session_id = eng.session_id.clone();

    let item = eng
        .state
        .pending
        .remove(preview_id)
        .ok_or_else(|| format!("pending preview not found: {preview_id}"))?;
    match item {
        holm_agent_bridge::agent_tools::AgentPendingItem::SandboxPreview {
            island_id,
            summary,
            candidate_ir_json,
            patch_json: _patch_json,
            is_create,
            ..
        } => {
            if is_create {
                let ir: IslandIr = serde_json::from_str(&candidate_ir_json)
                    .map_err(|e| format!("invalid candidate IR: {e}"))?;
                let row = storage
                    .create_island(
                        &ir.meta.island_id,
                        &ir.meta.name,
                        &candidate_ir_json,
                        "agent_loop",
                        now_ms,
                    )
                    .map_err(|e| e.to_string())?;
                Ok(
                    json!({"committed": true, "island_id": row.island_id, "summary": summary, "is_create": true}),
                )
            } else {
                let island_id = island_id.ok_or("missing island_id for patch preview")?;
                let rev = storage
                    .commit_revision(
                        &island_id,
                        None,
                        &candidate_ir_json,
                        _patch_json.as_deref(),
                        &summary,
                        true,
                        now_ms,
                    )
                    .map_err(|e| e.to_string())?;
                Ok(
                    json!({"committed": true, "island_id": island_id, "rev_id": rev.rev_id, "summary": summary, "is_create": false}),
                )
            }
        }
        holm_agent_bridge::AgentPendingItem::BatchConfirm { summary, ops } => {
            // Mirror of holm-ffi `confirm_agent_batch_mutation`: commit the
            // canonicalized batch in one SQLite transaction and record a Batch
            // undo entry. Needed to verify G19's confirm-time side effects.
            let outcome = storage
                .apply_batch_mutations_tx(&ops, now_ms)
                .map_err(|e| e.to_string())?;
            let undo_token = eng.state.insert_undo(AgentUndoEntry::Batch {
                entries: outcome.undo_entries,
            });
            Ok(json!({
                "committed": true,
                "batch": true,
                "summary": summary,
                "undo_token": undo_token,
                "created_ids": outcome.created_ids,
                "updated_ids": outcome.updated_ids,
                "deleted_ids": outcome.deleted_ids,
            }))
        }
        holm_agent_bridge::agent_tools::AgentPendingItem::PinMiniWidget { mut spec } => {
            // Explicit confirmation is the ONLY path that writes the revision,
            // the Today Space pin row and the provenance message.
            if spec.session_id.is_none() {
                spec.session_id = session_id.clone();
            }
            let receipt = holm_agent_bridge::pin_lifecycle::commit_pin(storage, &spec, now_ms)
                .map_err(|e| format!("commit pin: {e}"))?;
            let readback = holm_agent_bridge::pin_lifecycle::readback_pin(
                storage,
                &spec.target_island_id,
                spec.session_id.as_deref(),
            )
            .map_err(|e| format!("readback pin: {e}"))?;
            let receipt_v =
                serde_json::to_value(&receipt).map_err(|e| format!("serialize receipt: {e}"))?;
            let readback_v =
                serde_json::to_value(&readback).map_err(|e| format!("serialize readback: {e}"))?;
            Ok(json!({
                "committed": true,
                "pin_mini_widget": true,
                "receipt": receipt_v,
                "readback": readback_v,
            }))
        }
        other => Err(format!(
            "preview {preview_id} is not a sandbox preview: {other:?}"
        )),
    }
}

/// Cancel/discard a pending preview. Removes the in-memory pending item only;
/// by construction it performs zero SQLite writes (no revision, no pin, no
/// message). The evaluator uses this to prove cancel leaves no pin/revision.
fn discard_preview(eng: &mut Engine, req: &Value) -> Result<Value, String> {
    let preview_id = req
        .get("preview_id")
        .and_then(Value::as_str)
        .ok_or("discard_preview.preview_id required")?;
    let existed = eng.state.pending.remove(preview_id).is_some();
    Ok(json!({"discarded": existed, "preview_id": preview_id}))
}

/// Independent formal-SQLite readback of a target Today Space pin, its head
/// revision card nodes and the structured provenance message.
fn pin_readback_op(eng: &Engine, req: &Value) -> Result<Value, String> {
    let storage = eng
        .storage
        .as_ref()
        .ok_or_else(|| "engine not initialized".to_string())?;
    let target = req
        .get("target_island_id")
        .and_then(Value::as_str)
        .ok_or("pin_readback.target_island_id required")?;
    let session_id = req
        .get("session_id")
        .and_then(Value::as_str)
        .map(str::to_string)
        .or_else(|| eng.session_id.clone());
    let readback =
        holm_agent_bridge::pin_lifecycle::readback_pin(storage, target, session_id.as_deref())
            .map_err(|e| e.to_string())?;
    serde_json::to_value(readback).map_err(|e| format!("serialize readback: {e}"))
}

fn main() {
    let stdin = std::io::stdin();
    let reader = BufReader::new(stdin.lock());
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    let mut eng = Engine {
        storage: None,
        state: AgentToolState::new(),
        session_id: None,
    };

    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        if line.trim().is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                err_reply(&mut out, None, format!("invalid request JSON: {e}"));
                continue;
            }
        };
        let id = req.get("id");
        let op = req.get("op").and_then(Value::as_str).unwrap_or("");
        let result = match op {
            "ping" => Ok(json!({"pong": true})),
            "init" => init_engine(&mut eng, &req),
            "call" => call_tool(&mut eng, &req),
            "undo" => undo(&mut eng, &req),
            "confirm_preview" => confirm_preview(&mut eng, &req),
            "discard_preview" => discard_preview(&mut eng, &req),
            "pin_readback" => pin_readback_op(&eng, &req),
            "amount_guard" => amount_guard_op(&req),
            "shutdown" => {
                reply(
                    &mut out,
                    json!({"id": id.cloned(), "ok": true, "shutdown": true}),
                );
                break;
            }
            other => Err(format!("unknown op: {other}")),
        };
        match result {
            Ok(payload) => reply(
                &mut out,
                json!({"id": id.cloned(), "ok": true, "result": payload}),
            ),
            Err(message) => err_reply(&mut out, id, message),
        }
    }
}
