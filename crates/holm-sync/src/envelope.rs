//! `SyncEnvelope` binary wire format, AAD binding, inner `codec_byte` + Zip Bomb cap,
//! and XChaCha20-Poly1305 AEAD sealing/opening (design v2 §2.3).

use std::io::{Read, Write};

use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use flate2::read::DeflateDecoder;
use flate2::write::DeflateEncoder;
use flate2::Compression;
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::crypto::{
    compute_island_tag, compute_key_fingerprint, derive_island_sync_key, validate_safe_device_id,
    MasterKey,
};
use crate::error::{Result, SyncBlobFailureKind, SyncError};

pub const ENVELOPE_MAGIC: &[u8; 4] = b"HLM1";
pub const ENVELOPE_VERSION: u8 = 0x01;
pub const BATCH_VERSION: u8 = 1;
pub const BATCH_VERSION_GLOBAL_PREFS: u8 = 2;
pub const CODEC_RAW: u8 = 0x00;
pub const CODEC_DEFLATE: u8 = 0x01;
pub const MAX_DECOMPRESSED_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_OPS_PER_BLOB: usize = 200;
pub const MAX_UNCOMPRESSED_BATCH_BYTES: usize = 512 * 1024;

const MIN_COMPRESS_THRESHOLD: usize = 256;
const POLY1305_TAG_LEN: usize = 16;

/// Single replicated operation inside a [`SyncDeltaBatch`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncOpEnvelope {
    pub op_id: String,
    pub op_kind: String,
    pub hlc_ts: String,
    pub payload_json: String,
}

/// Plaintext batch payload sealed inside a `.holmblob` [`SyncEnvelope`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SyncDeltaBatch {
    pub batch_version: u8,
    pub island_id: String,
    pub device_id: String,
    pub seq: u64,
    pub min_hlc: String,
    pub max_hlc: String,
    pub ops: Vec<SyncOpEnvelope>,
}

/// Canonical length-prefixed AAD binding every unencrypted header field (§2.3).
pub fn build_canonical_aad(
    envelope_version: u8,
    key_fingerprint: &[u8; 8],
    island_tag: &[u8; 16],
    device_id: &str,
    seq: u64,
) -> Vec<u8> {
    let mut aad = Vec::with_capacity(1 + 8 + 16 + 4 + device_id.len() + 8);
    aad.push(envelope_version);
    aad.extend_from_slice(key_fingerprint);
    aad.extend_from_slice(island_tag);
    aad.extend_from_slice(&(device_id.len() as u32).to_be_bytes());
    aad.extend_from_slice(device_id.as_bytes());
    aad.extend_from_slice(&seq.to_be_bytes());
    aad
}

/// Seal a [`SyncDeltaBatch`] into an authenticated, zero-knowledge `.holmblob` byte frame.
pub fn seal_batch(master_key: &MasterKey, batch: &SyncDeltaBatch) -> Result<Vec<u8>> {
    validate_safe_device_id(&batch.device_id)?;
    let json_bytes = serde_json::to_vec(batch)?;

    let mut plaintext = Zeroizing::new(Vec::with_capacity(1 + json_bytes.len()));
    let mut used_deflate = false;
    if json_bytes.len() > MIN_COMPRESS_THRESHOLD {
        let mut encoder = DeflateEncoder::new(Vec::new(), Compression::default());
        if encoder.write_all(&json_bytes).is_ok() {
            if let Ok(compressed) = encoder.finish() {
                if compressed.len() < json_bytes.len() {
                    plaintext.push(CODEC_DEFLATE);
                    plaintext.extend_from_slice(&compressed);
                    used_deflate = true;
                }
            }
        }
    }
    if !used_deflate {
        plaintext.push(CODEC_RAW);
        plaintext.extend_from_slice(&json_bytes);
    }

    let key_fingerprint = compute_key_fingerprint(master_key);
    let island_tag = compute_island_tag(master_key, &batch.island_id);
    let island_key = derive_island_sync_key(master_key, &island_tag);
    let aad = build_canonical_aad(
        ENVELOPE_VERSION,
        &key_fingerprint,
        &island_tag,
        &batch.device_id,
        batch.seq,
    );

    let mut nonce = [0u8; 24];
    getrandom::getrandom(&mut nonce)
        .map_err(|e| SyncError::RandomFailure(format!("nonce getrandom failed: {e}")))?;

    let cipher = XChaCha20Poly1305::new(island_key.as_ref().into());
    let ciphertext = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plaintext.as_ref(),
                aad: &aad,
            },
        )
        .map_err(|e| SyncError::Crypto(format!("XChaCha20-Poly1305 encrypt failed: {e}")))?;

    let dev_bytes = batch.device_id.as_bytes();
    let mut frame = Vec::with_capacity(63 + dev_bytes.len() + ciphertext.len());
    frame.extend_from_slice(ENVELOPE_MAGIC);
    frame.push(ENVELOPE_VERSION);
    frame.extend_from_slice(&key_fingerprint);
    frame.extend_from_slice(&island_tag);
    frame.extend_from_slice(&(dev_bytes.len() as u16).to_be_bytes());
    frame.extend_from_slice(dev_bytes);
    frame.extend_from_slice(&batch.seq.to_be_bytes());
    frame.extend_from_slice(&nonce);
    frame.extend_from_slice(&ciphertext);
    Ok(frame)
}

/// Parse, authenticate, decrypt, decompress (≤ 8 MiB), and cross-verify a `.holmblob` frame.
pub fn open_envelope(
    bytes: &[u8],
    master_key: &MasterKey,
) -> std::result::Result<SyncDeltaBatch, (SyncBlobFailureKind, String)> {
    // Fixed header prefix up to `device_id_len`: 4 + 1 + 8 + 16 + 2 = 31 bytes.
    if bytes.len() < 31 {
        return Err((
            SyncBlobFailureKind::InvalidFrame,
            "envelope shorter than 31-byte header prefix".to_string(),
        ));
    }
    if &bytes[0..4] != ENVELOPE_MAGIC {
        return Err((
            SyncBlobFailureKind::InvalidFrame,
            "invalid envelope magic (expected HLM1)".to_string(),
        ));
    }
    let version = bytes[4];
    if version != ENVELOPE_VERSION {
        return Err((
            SyncBlobFailureKind::InvalidFrame,
            format!("unsupported envelope version {version}"),
        ));
    }

    let mut header_fp = [0u8; 8];
    header_fp.copy_from_slice(&bytes[5..13]);
    let mut island_tag = [0u8; 16];
    island_tag.copy_from_slice(&bytes[13..29]);

    let dev_len = u16::from_be_bytes([bytes[29], bytes[30]]) as usize;
    if dev_len == 0 || dev_len > 128 {
        return Err((
            SyncBlobFailureKind::InvalidFrame,
            format!("invalid device_id_len {dev_len}"),
        ));
    }
    let header_len = 31 + dev_len + 8 + 24;
    if bytes.len() < header_len + POLY1305_TAG_LEN {
        return Err((
            SyncBlobFailureKind::InvalidFrame,
            "envelope truncated before ciphertext + Poly1305 tag".to_string(),
        ));
    }

    let device_id = std::str::from_utf8(&bytes[31..31 + dev_len]).map_err(|_| {
        (
            SyncBlobFailureKind::InvalidFrame,
            "device_id is not valid UTF-8".to_string(),
        )
    })?;
    if let Err(err) = validate_safe_device_id(device_id) {
        return Err((SyncBlobFailureKind::InvalidFrame, err.to_string()));
    }

    let seq_offset = 31 + dev_len;
    let mut seq_bytes = [0u8; 8];
    seq_bytes.copy_from_slice(&bytes[seq_offset..seq_offset + 8]);
    let seq = u64::from_be_bytes(seq_bytes);

    let nonce_offset = seq_offset + 8;
    let nonce = &bytes[nonce_offset..nonce_offset + 24];
    let ciphertext = &bytes[header_len..];

    let expected_fp = compute_key_fingerprint(master_key);
    if !bool::from(header_fp.ct_eq(&expected_fp)) {
        return Err((
            SyncBlobFailureKind::KeyFingerprintMismatch,
            "envelope key_fingerprint does not match local MasterKey".to_string(),
        ));
    }

    let island_key = derive_island_sync_key(master_key, &island_tag);
    let aad = build_canonical_aad(version, &header_fp, &island_tag, device_id, seq);

    let cipher = XChaCha20Poly1305::new(island_key.as_ref().into());
    let plaintext = Zeroizing::new(
        cipher
            .decrypt(
                XNonce::from_slice(nonce),
                Payload {
                    msg: ciphertext,
                    aad: &aad,
                },
            )
            .map_err(|_| {
                (
                    SyncBlobFailureKind::AuthenticationFailed,
                    "XChaCha20-Poly1305 authentication failed".to_string(),
                )
            })?,
    );

    if plaintext.is_empty() {
        return Err((
            SyncBlobFailureKind::CorruptPayload,
            "decrypted plaintext missing inner codec_byte".to_string(),
        ));
    }

    let codec = plaintext[0];
    let payload_slice = &plaintext[1..];
    let json_bytes: Zeroizing<Vec<u8>> = match codec {
        CODEC_RAW => {
            if payload_slice.len() > MAX_DECOMPRESSED_BYTES {
                return Err((
                    SyncBlobFailureKind::CorruptPayload,
                    "raw payload exceeds MAX_DECOMPRESSED_BYTES".to_string(),
                ));
            }
            Zeroizing::new(payload_slice.to_vec())
        }
        CODEC_DEFLATE => {
            let mut decoder =
                DeflateDecoder::new(payload_slice).take((MAX_DECOMPRESSED_BYTES + 1) as u64);
            let mut out = Zeroizing::new(Vec::new());
            decoder.read_to_end(&mut out).map_err(|e| {
                (
                    SyncBlobFailureKind::CorruptPayload,
                    format!("deflate decompression failed: {e}"),
                )
            })?;
            if out.len() > MAX_DECOMPRESSED_BYTES {
                return Err((
                    SyncBlobFailureKind::CorruptPayload,
                    format!(
                        "decompressed payload exceeds {MAX_DECOMPRESSED_BYTES} bytes limit (zip bomb guard)"
                    ),
                ));
            }
            out
        }
        other => {
            return Err((
                SyncBlobFailureKind::CorruptPayload,
                format!("unknown inner codec byte 0x{other:02x}"),
            ));
        }
    };

    let batch: SyncDeltaBatch = serde_json::from_slice(&json_bytes).map_err(|e| {
        (
            SyncBlobFailureKind::CorruptPayload,
            format!("invalid SyncDeltaBatch JSON: {e}"),
        )
    })?;

    let is_global_prefs = batch.island_id == holm_storage::GLOBAL_PREFS_ISLAND_ID;
    let has_island_delete = batch
        .ops
        .iter()
        .any(|op| op.op_kind == holm_storage::op_kind::ISLAND_DELETE);
    let all_island_delete = !batch.ops.is_empty()
        && batch
            .ops
            .iter()
            .all(|op| op.op_kind == holm_storage::op_kind::ISLAND_DELETE);
    let version_ok = match batch.batch_version {
        BATCH_VERSION => !is_global_prefs && !has_island_delete,
        BATCH_VERSION_GLOBAL_PREFS => is_global_prefs || all_island_delete,
        _ => false,
    };
    if !version_ok {
        return Err((
            SyncBlobFailureKind::CorruptPayload,
            format!(
                "unsupported batch_version {} for island_id '{}'",
                batch.batch_version, batch.island_id
            ),
        ));
    }
    if batch.device_id != device_id {
        return Err((
            SyncBlobFailureKind::CorruptPayload,
            "inner batch.device_id mismatches envelope header".to_string(),
        ));
    }
    if batch.seq != seq {
        return Err((
            SyncBlobFailureKind::CorruptPayload,
            "inner batch.seq mismatches envelope header".to_string(),
        ));
    }
    let expected_tag = compute_island_tag(master_key, &batch.island_id);
    if !bool::from(expected_tag.ct_eq(&island_tag)) {
        return Err((
            SyncBlobFailureKind::CorruptPayload,
            "inner batch.island_id mismatches blinded header island_tag".to_string(),
        ));
    }

    Ok(batch)
}
