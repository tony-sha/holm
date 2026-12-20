//! Zero-Knowledge E2EE key management, BIP39 12-word mnemonics, Base32 recovery codes,
//! pairing URIs, and blinded per-island key derivation (design v2 §2.2).

use std::fmt;

use bip39::{Language, Mnemonic};
use data_encoding::{BASE32_NOPAD, BASE64URL_NOPAD};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use sha2::Sha256;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

use crate::error::{Result, SyncError};

type HmacSha256 = Hmac<Sha256>;

const MASTER_SALT: &[u8] = b"holm-sync-v1-master";
const MASTER_INFO: &[u8] = b"master-key-from-bip39-12w";
const ISLAND_SALT: &[u8] = b"holm-sync-v1-island-salt";
const KEY_FINGERPRINT_INFO: &[u8] = b"holm:sync:v1:key-fingerprint";
const ISLAND_TAG_PREFIX: &[u8] = b"holm:sync:v1:island-tag:";
const ISLAND_KEY_INFO_PREFIX: &[u8] = b"holm:sync:v1:island-tag-key:";
const RECOVERY_PREFIX: &str = "HLMK1-";
const PAIRING_PREFIX: &str = "holm://pair/v1?k=";

/// 32-byte Zero-Knowledge E2EE `MasterKey` wiped from memory on drop.
#[derive(Clone, Zeroize, ZeroizeOnDrop)]
pub struct MasterKey([u8; 32]);

impl fmt::Debug for MasterKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MasterKey([REDACTED])")
    }
}

impl MasterKey {
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    pub fn from_slice(slice: &[u8]) -> Result<Self> {
        let arr: [u8; 32] = slice.try_into().map_err(|_| {
            SyncError::InvalidKeyMaterial(format!(
                "master key must be exactly 32 bytes (got {})",
                slice.len()
            ))
        })?;
        Ok(Self(arr))
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Complete key bundle returned upon identity generation, import, or inspection.
#[derive(Debug, Clone)]
pub struct SyncKeyBundle {
    pub master_key: MasterKey,
    pub mnemonic: Option<String>,
    pub recovery_code: String,
    pub pairing_uri: String,
    pub key_fingerprint_hex: String,
}

/// Generate a fresh 12-word English BIP39 identity and derive its 32-byte `MasterKey`.
pub fn generate_identity() -> Result<SyncKeyBundle> {
    let mut entropy = Zeroizing::new([0u8; 16]);
    getrandom::getrandom(entropy.as_mut())
        .map_err(|e| SyncError::RandomFailure(format!("getrandom failed: {e}")))?;

    let mnemonic = Mnemonic::from_entropy(entropy.as_ref())
        .map_err(|e| SyncError::InvalidKeyMaterial(format!("mnemonic generation failed: {e}")))?;
    let master_key = derive_master_key_from_entropy(entropy.as_ref())?;
    let phrase = mnemonic.to_string();
    Ok(build_bundle(master_key, Some(phrase)))
}

/// Import a 12-word BIP39 mnemonic, 71-char `HLMK1-...` Base32 recovery code, or `holm://pair/v1?k=...` URI.
pub fn import_key_material(input: &str) -> Result<SyncKeyBundle> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err(SyncError::InvalidKeyMaterial(
            "key material must not be empty".to_string(),
        ));
    }

    if trimmed.starts_with("holm://") {
        let master_key = parse_pairing_uri(trimmed)?;
        return Ok(build_bundle(master_key, None));
    }

    if trimmed
        .get(..RECOVERY_PREFIX.len())
        .is_some_and(|p| p.eq_ignore_ascii_case(RECOVERY_PREFIX))
    {
        let master_key = parse_recovery_code(trimmed)?;
        return Ok(build_bundle(master_key, None));
    }

    // Try BIP39 12-word English mnemonic.
    let normalized = trimmed
        .split_whitespace()
        .map(|w| w.to_ascii_lowercase())
        .collect::<Vec<_>>()
        .join(" ");
    let mnemonic = Mnemonic::parse_in_normalized(Language::English, &normalized).map_err(|e| {
        SyncError::InvalidKeyMaterial(format!(
            "unrecognized key material (expected 12-word BIP39, HLMK1 recovery code, or holm://pair/v1 URI): {e}"
        ))
    })?;
    let entropy = Zeroizing::new(mnemonic.to_entropy());
    if entropy.len() != 16 {
        return Err(SyncError::InvalidKeyMaterial(format!(
            "BIP39 mnemonic must be 12 words (16-byte entropy, got {} bytes)",
            entropy.len()
        )));
    }
    let master_key = derive_master_key_from_entropy(&entropy)?;
    Ok(build_bundle(master_key, Some(mnemonic.to_string())))
}

/// Describe an existing raw 32-byte `MasterKey` (computes recovery code, pairing URI, and fingerprint).
pub fn describe_master_key(master_key_bytes: &[u8]) -> Result<SyncKeyBundle> {
    let master_key = MasterKey::from_slice(master_key_bytes)?;
    Ok(build_bundle(master_key, None))
}

/// 8-byte key fingerprint: `HMAC-SHA256(MasterKey, "holm:sync:v1:key-fingerprint")[0..8]`.
pub fn compute_key_fingerprint(master_key: &MasterKey) -> [u8; 8] {
    let mut mac =
        HmacSha256::new_from_slice(master_key.as_bytes()).expect("HMAC accepts 32-byte key");
    mac.update(KEY_FINGERPRINT_INFO);
    let digest = mac.finalize().into_bytes();
    let mut out = [0u8; 8];
    out.copy_from_slice(&digest[..8]);
    out
}

/// 16-byte blinded island tag: `HMAC-SHA256(MasterKey, "holm:sync:v1:island-tag:" || island_id)[0..16]`.
pub fn compute_island_tag(master_key: &MasterKey, island_id: &str) -> [u8; 16] {
    let mut mac =
        HmacSha256::new_from_slice(master_key.as_bytes()).expect("HMAC accepts 32-byte key");
    mac.update(ISLAND_TAG_PREFIX);
    mac.update(island_id.as_bytes());
    let digest = mac.finalize().into_bytes();
    let mut out = [0u8; 16];
    out.copy_from_slice(&digest[..16]);
    out
}

/// Per-island 32-byte AEAD key:
/// `HKDF-SHA256(ikm = MasterKey, salt = "holm-sync-v1-island-salt", info = "holm:sync:v1:island-tag-key:" || island_tag)`.
pub fn derive_island_sync_key(
    master_key: &MasterKey,
    island_tag: &[u8; 16],
) -> Zeroizing<[u8; 32]> {
    let hk = Hkdf::<Sha256>::new(Some(ISLAND_SALT), master_key.as_bytes());
    let mut info = Vec::with_capacity(ISLAND_KEY_INFO_PREFIX.len() + 16);
    info.extend_from_slice(ISLAND_KEY_INFO_PREFIX);
    info.extend_from_slice(island_tag);
    let mut okm = Zeroizing::new([0u8; 32]);
    hk.expand(&info, okm.as_mut())
        .expect("32-byte HKDF output is valid");
    okm
}

/// Format 32-byte `MasterKey` into the frozen 71-character `HLMK1-XXXXX-...` Base32 recovery code.
pub fn format_recovery_code(master_key: &MasterKey) -> String {
    let crc = crc16_ccitt_false(master_key.as_bytes());
    let mut payload = Zeroizing::new([0u8; 34]);
    payload[..32].copy_from_slice(master_key.as_bytes());
    payload[32..34].copy_from_slice(&crc.to_be_bytes());
    let encoded = BASE32_NOPAD.encode(payload.as_ref());
    debug_assert_eq!(encoded.len(), 55);

    let mut out = String::with_capacity(71);
    out.push_str(RECOVERY_PREFIX);
    for (idx, chunk) in encoded.as_bytes().chunks(5).enumerate() {
        if idx > 0 {
            out.push('-');
        }
        out.push_str(std::str::from_utf8(chunk).expect("Base32 is ASCII"));
    }
    debug_assert_eq!(out.len(), 71);
    out
}

/// Parse a `HLMK1-XXXXX-...` Base32 recovery code and verify its CRC-16/CCITT-FALSE checksum.
pub fn parse_recovery_code(code: &str) -> Result<MasterKey> {
    let upper = code.trim().to_ascii_uppercase();
    let body = upper.strip_prefix(RECOVERY_PREFIX).ok_or_else(|| {
        SyncError::InvalidKeyMaterial("recovery code must start with HLMK1-".into())
    })?;
    let compact: String = body
        .chars()
        .filter(|&c| c != '-' && !c.is_whitespace())
        .collect();
    if compact.len() != 55 {
        return Err(SyncError::InvalidKeyMaterial(format!(
            "recovery code must contain 55 Base32 characters (got {})",
            compact.len()
        )));
    }
    let decoded = Zeroizing::new(BASE32_NOPAD.decode(compact.as_bytes()).map_err(|e| {
        SyncError::InvalidKeyMaterial(format!("invalid Base32 recovery code: {e}"))
    })?);
    if decoded.len() != 34 {
        return Err(SyncError::InvalidKeyMaterial(format!(
            "decoded recovery payload must be 34 bytes (got {})",
            decoded.len()
        )));
    }
    let expected_crc = crc16_ccitt_false(&decoded[..32]);
    let actual_crc = u16::from_be_bytes([decoded[32], decoded[33]]);
    if expected_crc != actual_crc {
        return Err(SyncError::InvalidKeyMaterial(
            "recovery code CRC-16 checksum mismatch".to_string(),
        ));
    }
    MasterKey::from_slice(&decoded[..32])
}

/// Format `holm://pair/v1?k=<base64url_no_pad(master_key)>`.
pub fn format_pairing_uri(master_key: &MasterKey) -> String {
    format!(
        "{PAIRING_PREFIX}{}",
        BASE64URL_NOPAD.encode(master_key.as_bytes())
    )
}

/// Parse `holm://pair/v1?k=<base64url_no_pad>`.
pub fn parse_pairing_uri(uri: &str) -> Result<MasterKey> {
    let trimmed = uri.trim();
    let rest = trimmed
        .strip_prefix("holm://pair/v1?")
        .ok_or_else(|| SyncError::InvalidKeyMaterial("invalid pairing URI scheme/path".into()))?;
    let k_val = rest
        .split('&')
        .find_map(|pair| pair.strip_prefix("k="))
        .ok_or_else(|| SyncError::InvalidKeyMaterial("pairing URI missing k parameter".into()))?;
    let decoded = Zeroizing::new(BASE64URL_NOPAD.decode(k_val.as_bytes()).map_err(|e| {
        SyncError::InvalidKeyMaterial(format!("invalid base64url key in pairing URI: {e}"))
    })?);
    MasterKey::from_slice(&decoded)
}

/// CRC-16/CCITT-FALSE: `poly = 0x1021`, `init = 0xFFFF`, `refin = false`, `refout = false`, `xorout = 0x0000`.
pub fn crc16_ccitt_false(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Validate `device_id`: length `1..=128`, strictly `[A-Za-z0-9_.-]`, no leading `.`, no `..`.
pub fn validate_safe_device_id(device_id: &str) -> Result<()> {
    if device_id.is_empty() || device_id.len() > 128 {
        return Err(SyncError::InvalidInput(format!(
            "device_id length must be 1..=128 (got {})",
            device_id.len()
        )));
    }
    if device_id.starts_with('.') || device_id.contains("..") {
        return Err(SyncError::InvalidInput(
            "device_id must not start with '.' or contain '..'".to_string(),
        ));
    }
    if !device_id.bytes().all(is_safe_ident_byte) {
        return Err(SyncError::InvalidInput(
            "device_id may only contain [A-Za-z0-9_.-]".to_string(),
        ));
    }
    Ok(())
}

/// Validate `.holmblob` filename: length `<= 255`, strictly `[A-Za-z0-9_.-]`, ends with `.holmblob`,
/// no leading `.`, no `..`.
pub fn validate_safe_blob_name(name: &str) -> Result<()> {
    const SUFFIX: &str = ".holmblob";
    if name.len() <= SUFFIX.len() || name.len() > 255 {
        return Err(SyncError::InvalidInput(format!(
            "blob name length invalid: '{}'",
            name
        )));
    }
    if name.starts_with('.') || name.contains("..") || !name.ends_with(SUFFIX) {
        return Err(SyncError::InvalidInput(format!(
            "unsafe or invalid blob name: '{}'",
            name
        )));
    }
    if !name.bytes().all(is_safe_ident_byte) {
        return Err(SyncError::InvalidInput(format!(
            "blob name contains disallowed characters: '{}'",
            name
        )));
    }
    Ok(())
}

fn is_safe_ident_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-')
}

fn derive_master_key_from_entropy(entropy: &[u8]) -> Result<MasterKey> {
    let hk = Hkdf::<Sha256>::new(Some(MASTER_SALT), entropy);
    let mut okm = Zeroizing::new([0u8; 32]);
    hk.expand(MASTER_INFO, okm.as_mut())
        .map_err(|e| SyncError::Crypto(format!("HKDF expand failed: {e}")))?;
    Ok(MasterKey::from_bytes(*okm))
}

fn build_bundle(master_key: MasterKey, mnemonic: Option<String>) -> SyncKeyBundle {
    let recovery_code = format_recovery_code(&master_key);
    let pairing_uri = format_pairing_uri(&master_key);
    let fp = compute_key_fingerprint(&master_key);
    let mut fp_hex = String::with_capacity(16);
    for b in fp {
        fp_hex.push_str(&format!("{b:02x}"));
    }
    SyncKeyBundle {
        master_key,
        mnemonic,
        recovery_code,
        pairing_uri,
        key_fingerprint_hex: fp_hex,
    }
}
