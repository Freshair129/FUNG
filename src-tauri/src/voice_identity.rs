//! Voice identity P3a: consent, encrypted enrollment custody, lifecycle,
//! shredding and backup/restore rules (contract `contracts/voice-identity-v1.yaml`,
//! plan `docs/plans/2026-12-03-voice-identity-p3-consent-and-custody.md`).
//!
//! What this module does not do (P3b): no embedding worker, no template
//! commit and no enrollment UI. Profiles (`voice_identity_profiles`) are only
//! read, suspended, revoked, shredded and restored here.
//!
//! Rules this module holds to:
//!
//! * **Feature flag.** `voice_identity` is off by default. With it off every
//!   command except status, revoke and delete is refused with
//!   [`VOICE_IDENTITY_DISABLED`]. Shredding and the startup reconciler run
//!   regardless (contract `lifecycle.flag_off`).
//! * **Plaintext.** Sample PCM only ever lives in [`Zeroizing`] buffers. It is
//!   sealed under its own per-sample `voice_biometric` key before it touches
//!   disk; no plaintext temp file, log line, event or DTO carries it.
//! * **Custody write protocol.** pending custody row -> encrypted temp file ->
//!   atomic rename -> activate (custody + sample + session) in one Genesis
//!   transaction. The startup reconciler shreds orphaned pending rows and
//!   removes leftover temp files.
//! * **Paths.** Voice files live under `<data_root>/meeting-assets/voice/`.
//!   The directory chain is pinned with `scoped_fs` and every file is opened
//!   handle-relative with reparse points refused. Non-Windows builds have no
//!   equivalent guard, so the feature stays off there.
#![allow(dead_code)]

use crate::genesis_adapter::{
    begin_meeting_commit, canonical_data_root, commit_rows, commit_rows_at_frontier, eq,
    find_people_profile, local_owner_collection_scope, people_metadata_key_ref, query, query_all,
    string, upsert, TrustedIdentityContext, VOICE_ASSET_PURPOSES,
};
use crate::meeting_intelligence_schema::{
    self as schema, IdentityAadContext, IdentityEnvelope, IdentityKeyBackend, VoiceKeyBackend,
    CONTRACT_VERSION,
};
use chrono::{DateTime, Utc};
use genesis_block_native::Storage;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use uuid::Uuid;
use zeroize::{Zeroize, Zeroizing};

// ---------------------------------------------------------------------------
// Error codes
// ---------------------------------------------------------------------------

pub(crate) const VOICE_IDENTITY_DISABLED: &str = "VOICE_IDENTITY_DISABLED";
pub(crate) const VOICE_KEY_DESTROY_FAILED: &str = "VOICE_KEY_DESTROY_FAILED";
/// A consent subject could not be read for a reason other than corruption
/// (key unavailable, keystore error). Retryable; nothing was changed.
pub(crate) const VOICE_REVOKE_FAILED: &str = "VOICE_REVOKE_FAILED";
/// The vault's people_metadata key is missing from the keyring. Nothing was
/// changed; restore the original keyring entry (P3a has no override).
pub(crate) const VOICE_KEY_UNAVAILABLE: &str = "VOICE_KEY_UNAVAILABLE";
/// More than one lineage would be revoked without a readable consent in a
/// single person revoke. Nothing was changed.
pub(crate) const VOICE_REVOKE_SUSPECTED_KEY_PROBLEM: &str = "VOICE_REVOKE_SUSPECTED_KEY_PROBLEM";
pub(crate) const VOICE_CONSENT_REQUIRED: &str = "VOICE_CONSENT_REQUIRED";
pub(crate) const VOICE_CONSENT_SUBJECT_MISMATCH: &str = "VOICE_CONSENT_SUBJECT_MISMATCH";
pub(crate) const VOICE_CONSENT_SCOPE_MISMATCH: &str = "VOICE_CONSENT_SCOPE_MISMATCH";
pub(crate) const VOICE_CONSENT_INVALID: &str = "VOICE_CONSENT_INVALID";
pub(crate) const VOICE_ENROLLMENT_NOT_FOUND: &str = "VOICE_ENROLLMENT_NOT_FOUND";
pub(crate) const VOICE_ENROLLMENT_NOT_OPEN: &str = "VOICE_ENROLLMENT_NOT_OPEN";
pub(crate) const VOICE_ENROLLMENT_ALREADY_OPEN: &str = "VOICE_ENROLLMENT_ALREADY_OPEN";
pub(crate) const VOICE_ENROLLMENT_EXPIRED: &str = "VOICE_ENROLLMENT_EXPIRED";
pub(crate) const VOICE_ENROLLMENT_SAMPLE_LIMIT: &str = "VOICE_ENROLLMENT_SAMPLE_LIMIT";
pub(crate) const VOICE_SAMPLE_FORMAT_INVALID: &str = "VOICE_SAMPLE_FORMAT_INVALID";
pub(crate) const VOICE_SAMPLE_NOT_FOUND: &str = "VOICE_SAMPLE_NOT_FOUND";
pub(crate) const VOICE_SAMPLE_UNREADABLE: &str = "VOICE_SAMPLE_UNREADABLE";
pub(crate) const VOICE_PROFILE_NOT_FOUND: &str = "VOICE_PROFILE_NOT_FOUND";
pub(crate) const VOICE_LINEAGE_NOT_FOUND: &str = "VOICE_LINEAGE_NOT_FOUND";
pub(crate) const VOICE_REQUEST_INVALID: &str = "VOICE_REQUEST_INVALID";
pub(crate) const VOICE_IDENTITY_CONFLICT: &str = "VOICE_IDENTITY_CONFLICT";
pub(crate) const VOICE_DELETE_PREVIEW_STALE: &str = "VOICE_DELETE_PREVIEW_STALE";
pub(crate) const VOICE_ASSET_CUSTODY_UNAVAILABLE: &str = "VOICE_ASSET_CUSTODY_UNAVAILABLE";
pub(crate) const VOICE_ASSET_PATH_REJECTED: &str = "VOICE_ASSET_PATH_REJECTED";
pub(crate) const VOICE_PATH_GUARD_UNAVAILABLE: &str = "VOICE_PATH_GUARD_UNAVAILABLE";

// ---------------------------------------------------------------------------
// Feature flag
// ---------------------------------------------------------------------------

/// Environment switch for the `voice_identity` feature flag, following the
/// existing `FUNG_TASK_DISPATCH` / `FUNG_EXTERNAL_MEETING_TOOLS` pattern.
/// Only the exact value `1` turns it on; the default is off.
pub(crate) const FEATURE_ENV: &str = "FUNG_VOICE_IDENTITY";

/// The voice path guard needs Windows handle-relative opens; other platforms
/// keep the feature off until an equivalent guard exists (`custody.paths`).
pub(crate) const fn platform_supported() -> bool {
    cfg!(windows)
}

pub(crate) fn feature_enabled_from_env() -> bool {
    feature_enabled(std::env::var(FEATURE_ENV).ok().as_deref())
}

fn feature_enabled(value: Option<&str>) -> bool {
    platform_supported() && value == Some("1")
}

/// Commands other than status, revoke and delete call this first.
pub(crate) fn require_enabled(enabled: bool) -> Result<(), String> {
    if enabled {
        Ok(())
    } else {
        Err(VOICE_IDENTITY_DISABLED.to_string())
    }
}

// ---------------------------------------------------------------------------
// Vocabulary
// ---------------------------------------------------------------------------

const PURPOSES: [&str; 3] = ["voice.enroll", "voice.match", "voice.reuse"];
const SCOPE_KINDS: [&str; 2] = ["project", "recording"];
const OPEN_SESSION_STATES: [&str; 4] = ["draft", "capturing", "quality_check", "embedding"];
const LIVE_SAMPLE_STATES: [&str; 2] = ["active", "retired"];
const LIVE_PROFILE_STATES: [&str; 3] = ["pending", "active", "suspended"];
const SAMPLE_PURPOSE: &str = "voice_enrollment_sample";
const TEMPLATE_PURPOSE: &str = "voice_template";
/// Sample PCM is model-independent so it can be re-embedded after a model
/// change (OD-02); its AAD therefore names the capture format, not a model.
const SAMPLE_MODEL_CONTEXT: &str = "voice_biometric::capture@1::pcm16le_16k_mono";
const COMPATIBILITY_KEY: &str = "pcm16le_16k_mono_v1";
const SAMPLE_RATE_HZ: u32 = 16_000;
const MAX_SAMPLES_PER_SESSION: usize = 10;
const ENROLLMENT_TTL_MINUTES: i64 = 30;
/// Evidence ref prefix a `voice_match` link carries so revoke can find a
/// lineage's links without decrypting: `voice-match:<lineage-hex>:<digest>`.
/// P4 writes this format; P3a only reads it.
pub(crate) const VOICE_MATCH_EVIDENCE_PREFIX: &str = "voice-match:";

// ---------------------------------------------------------------------------
// Quality check
// ---------------------------------------------------------------------------

/// Simple, documented thresholds for a dedicated enrollment clip (PCM16 LE,
/// 16 kHz, mono). Overlap detection needs the P3b model and is not done here.
pub(crate) mod quality {
    /// Shorter clips do not give an embedding enough speech.
    pub(crate) const MIN_DURATION_MS: u64 = 3_000;
    /// Longer clips are refused to bound memory and custody size.
    pub(crate) const MAX_DURATION_MS: u64 = 30_000;
    /// A clip whose RMS level is below -45 dBFS is treated as silence.
    pub(crate) const MIN_RMS_DBFS: f64 = -45.0;
    /// A sample at or above this magnitude counts as clipped.
    pub(crate) const CLIP_MAGNITUDE: i32 = 32_700;
    /// More than 0.1 % clipped samples rejects the clip.
    pub(crate) const MAX_CLIPPED_RATIO: f64 = 0.001;
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SampleQuality {
    pub(crate) passed: bool,
    pub(crate) duration_ms: u64,
    /// Stable reason codes: `too_short`, `too_long`, `silence`, `clipping`.
    pub(crate) reasons: Vec<&'static str>,
}

/// Duration, silence and clipping only. `pcm` is PCM16 little-endian mono at
/// 16 kHz; an odd byte count is a format error, not a quality failure.
pub(crate) fn check_sample_quality(pcm: &[u8]) -> Result<SampleQuality, String> {
    if pcm.is_empty() || !pcm.len().is_multiple_of(2) {
        return Err(VOICE_SAMPLE_FORMAT_INVALID.to_string());
    }
    let count = (pcm.len() / 2) as u64;
    let duration_ms = count * 1_000 / u64::from(SAMPLE_RATE_HZ);
    let mut reasons = Vec::new();
    if duration_ms < quality::MIN_DURATION_MS {
        reasons.push("too_short");
    }
    if duration_ms > quality::MAX_DURATION_MS {
        reasons.push("too_long");
    }
    let mut sum_squares = 0f64;
    let mut clipped = 0u64;
    // `pcm.len()` is even (checked above); step over little-endian pairs.
    for index in (0..pcm.len()).step_by(2) {
        let value = i16::from_le_bytes([pcm[index], pcm[index + 1]]) as i32;
        sum_squares += f64::from(value) * f64::from(value);
        if value.abs() >= quality::CLIP_MAGNITUDE {
            clipped += 1;
        }
    }
    let rms = (sum_squares / count as f64).sqrt();
    let dbfs = if rms <= 0.0 {
        f64::NEG_INFINITY
    } else {
        20.0 * (rms / 32_768.0).log10()
    };
    if dbfs < quality::MIN_RMS_DBFS {
        reasons.push("silence");
    }
    if clipped as f64 / count as f64 > quality::MAX_CLIPPED_RATIO {
        reasons.push("clipping");
    }
    Ok(SampleQuality {
        passed: reasons.is_empty(),
        duration_ms,
        reasons,
    })
}

// ---------------------------------------------------------------------------
// Voice path guard (custody.paths)
// ---------------------------------------------------------------------------

/// The pinned `<data_root>/meeting-assets/voice` directory. Every ancestor
/// handle stays open for the lifetime of this value, so the chain can be
/// neither renamed nor swapped for a reparse point while a file is written,
/// renamed or deleted inside it.
///
/// Why path-based `rename` and `remove_file` are safe here: the pinned
/// handles are opened without `FILE_SHARE_DELETE`, so no component of
/// `<data_root>/meeting-assets/voice` can be renamed, deleted or replaced by
/// a junction while this value lives; the path therefore still names the
/// pinned directory. The leaf itself is checked first (`symlink_metadata`
/// refuses a reparse point, `open_relative` re-opens it with
/// `OBJ_DONT_REPARSE`), and rename/remove act on the leaf entry, not on
/// whatever a reparse point would lead to.
struct VoiceDir {
    path: PathBuf,
    handles: Vec<std::fs::File>,
}

fn valid_asset_id(asset_id: &str) -> bool {
    asset_id.len() == 32
        && asset_id
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(crate) fn voice_custody_ref(asset_id: &str) -> String {
    format!("meeting-assets/voice/{asset_id}.enc")
}

#[cfg(windows)]
fn open_voice_dir(data_root: &Path) -> Result<VoiceDir, String> {
    let mut handles = crate::scoped_fs::pin_ancestors(data_root)
        .map_err(|_| VOICE_ASSET_PATH_REJECTED.to_string())?;
    let mut current = data_root.to_path_buf();
    for name in ["meeting-assets", "voice"] {
        // Disposition 3 (open-if) creates the directory on first use.
        let file = crate::scoped_fs::open_relative(
            handles.last().ok_or(VOICE_ASSET_PATH_REJECTED)?,
            std::ffi::OsStr::new(name),
            true,
            3,
            false,
        )
        .map_err(|_| VOICE_ASSET_PATH_REJECTED.to_string())?;
        current.push(name);
        let actual = crate::desktop_playback::final_path_from_handle(&file, &current)
            .map_err(|_| VOICE_ASSET_PATH_REJECTED.to_string())?;
        if !crate::desktop_playback::normalized_path_inside(&actual, &current)
            || !crate::desktop_playback::normalized_path_inside(&current, &actual)
        {
            return Err(VOICE_ASSET_PATH_REJECTED.to_string());
        }
        handles.push(file);
    }
    Ok(VoiceDir {
        path: current,
        handles,
    })
}

#[cfg(not(windows))]
fn open_voice_dir(_data_root: &Path) -> Result<VoiceDir, String> {
    Err(VOICE_PATH_GUARD_UNAVAILABLE.to_string())
}

impl VoiceDir {
    fn parent(&self) -> Result<&std::fs::File, String> {
        self.handles
            .last()
            .ok_or_else(|| VOICE_ASSET_PATH_REJECTED.to_string())
    }

    /// Writes `bytes` to a fresh temp file, then renames it to
    /// `<asset_id>.enc`. The final name must not exist yet.
    fn write_atomic(&self, asset_id: &str, bytes: &[u8]) -> Result<(), String> {
        use std::io::Write;
        if !valid_asset_id(asset_id) {
            return Err(VOICE_ASSET_PATH_REJECTED.to_string());
        }
        let final_name = format!("{asset_id}.enc");
        let temp_name = format!("{asset_id}.{}.tmp", Uuid::new_v4().simple());
        if std::fs::symlink_metadata(self.path.join(&final_name)).is_ok() {
            return Err(VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string());
        }
        // Disposition 2 (create) fails if the temp name exists; the handle is
        // opened relative to the pinned directory with reparse points refused.
        let mut file = crate::scoped_fs::open_relative(
            self.parent()?,
            std::ffi::OsStr::new(&temp_name),
            false,
            2,
            true,
        )
        .map_err(|_| VOICE_ASSET_PATH_REJECTED.to_string())?;
        let written = file
            .write_all(bytes)
            .and_then(|_| file.sync_all())
            .map_err(|_| VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string());
        drop(file);
        let temp_path = self.path.join(&temp_name);
        if let Err(error) = written {
            let _ = std::fs::remove_file(&temp_path);
            return Err(error);
        }
        if let Err(_error) = std::fs::rename(&temp_path, self.path.join(&final_name)) {
            let _ = std::fs::remove_file(&temp_path);
            return Err(VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string());
        }
        // The published name must still be a plain file inside the pin.
        crate::scoped_fs::open_relative(
            self.parent()?,
            std::ffi::OsStr::new(&final_name),
            false,
            1,
            false,
        )
        .map(drop)
        .map_err(|_| VOICE_ASSET_PATH_REJECTED.to_string())
    }

    fn read(&self, asset_id: &str, max_bytes: u64) -> Result<Zeroizing<Vec<u8>>, String> {
        use std::io::Read;
        if !valid_asset_id(asset_id) {
            return Err(VOICE_ASSET_PATH_REJECTED.to_string());
        }
        let file = crate::scoped_fs::open_relative(
            self.parent()?,
            std::ffi::OsStr::new(&format!("{asset_id}.enc")),
            false,
            1,
            false,
        )
        .map_err(|_| VOICE_SAMPLE_UNREADABLE.to_string())?;
        let mut bytes = Zeroizing::new(Vec::new());
        file.take(max_bytes.saturating_add(1))
            .read_to_end(&mut bytes)
            .map_err(|_| VOICE_SAMPLE_UNREADABLE.to_string())?;
        if bytes.len() as u64 > max_bytes {
            return Err(VOICE_SAMPLE_UNREADABLE.to_string());
        }
        Ok(bytes)
    }

    /// Removes `<asset_id>.enc` and any temp file of the same asset. A
    /// missing file counts as removed; a reparse point is refused.
    fn delete(&self, asset_id: &str) -> Result<(), String> {
        if !valid_asset_id(asset_id) {
            return Err(VOICE_ASSET_PATH_REJECTED.to_string());
        }
        let entries = std::fs::read_dir(&self.path)
            .map_err(|_| VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string())?;
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            let ours = name == format!("{asset_id}.enc")
                || (name.starts_with(&format!("{asset_id}.")) && name.ends_with(".tmp"));
            if ours {
                self.remove_plain_file(name)?;
            }
        }
        Ok(())
    }

    /// Removes every `<asset>.enc` whose asset id is not in `keep`.
    /// Returns `(removed, refused)`; a refused entry (reparse point or
    /// undeletable) is skipped so the rest of the sweep still runs.
    fn sweep_orphan_files(&self, keep: &std::collections::BTreeSet<String>) -> (usize, usize) {
        let Ok(entries) = std::fs::read_dir(&self.path) else {
            return (0, 1);
        };
        let (mut removed, mut refused) = (0, 0);
        for entry in entries {
            let Ok(entry) = entry else {
                refused += 1;
                continue;
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                refused += 1;
                continue;
            };
            let Some(asset_id) = name.strip_suffix(".enc") else {
                continue;
            };
            if valid_asset_id(asset_id) && !keep.contains(asset_id) {
                match self.remove_plain_file(name) {
                    Ok(()) => removed += 1,
                    Err(_) => refused += 1,
                }
            }
        }
        (removed, refused)
    }

    /// Removes every `*.tmp` left by an interrupted write. Returns
    /// `(removed, refused)` and keeps going past a refused entry; an
    /// unreadable directory or entry counts as refused.
    fn sweep_temp_files(&self) -> (usize, usize) {
        let Ok(entries) = std::fs::read_dir(&self.path) else {
            return (0, 1);
        };
        let (mut removed, mut refused) = (0, 0);
        for entry in entries {
            let Ok(entry) = entry else {
                refused += 1;
                continue;
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else {
                refused += 1;
                continue;
            };
            if name.ends_with(".tmp") {
                match self.remove_plain_file(name) {
                    Ok(()) => removed += 1,
                    Err(_) => refused += 1,
                }
            }
        }
        (removed, refused)
    }

    fn remove_plain_file(&self, name: &str) -> Result<(), String> {
        let path = self.path.join(name);
        match std::fs::symlink_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string()),
            Ok(metadata) => {
                if crate::scoped_fs::is_reparse(&metadata) || !metadata.is_file() {
                    return Err(VOICE_ASSET_PATH_REJECTED.to_string());
                }
            }
        }
        match std::fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(_) => Err(VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string()),
        }
    }
}

/// Deletes a voice file wherever the platform allows. Without the Windows
/// guard no voice file can have been written, so only "nothing there" is
/// accepted; anything else stays for a guarded build to remove.
fn delete_voice_file(data_root: &Path, asset_id: &str) -> Result<(), String> {
    match open_voice_dir(data_root) {
        Ok(directory) => directory.delete(asset_id),
        Err(error) if error == VOICE_PATH_GUARD_UNAVAILABLE => {
            let path = data_root
                .join("meeting-assets")
                .join("voice")
                .join(format!("{asset_id}.enc"));
            match std::fs::symlink_metadata(path) {
                Err(missing) if missing.kind() == std::io::ErrorKind::NotFound => Ok(()),
                _ => Err(error),
            }
        }
        Err(error) => Err(error),
    }
}

/// Voice file format: `FVI1`, a little-endian u32 header length, the
/// IdentityEnvelope v1 fields except the ciphertext as JSON, then the raw
/// ciphertext. It avoids a JSON byte array four times the size of the audio.
const VOICE_FILE_MAGIC: &[u8; 4] = b"FVI1";
const MAX_VOICE_FILE_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Serialize, Deserialize)]
struct VoiceFileHeader {
    version: u8,
    key_ref: String,
    nonce: Vec<u8>,
    aad_sha256: String,
}

fn encode_voice_file(envelope: &IdentityEnvelope) -> Result<Vec<u8>, String> {
    let header = serde_json::to_vec(&VoiceFileHeader {
        version: envelope.version,
        key_ref: envelope.key_ref.clone(),
        nonce: envelope.nonce.clone(),
        aad_sha256: envelope.aad_sha256.clone(),
    })
    .map_err(|_| VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string())?;
    let length =
        u32::try_from(header.len()).map_err(|_| VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string())?;
    let mut bytes = Vec::with_capacity(8 + header.len() + envelope.ciphertext.len());
    bytes.extend_from_slice(VOICE_FILE_MAGIC);
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&header);
    bytes.extend_from_slice(&envelope.ciphertext);
    Ok(bytes)
}

fn decode_voice_file(bytes: &[u8]) -> Result<IdentityEnvelope, String> {
    let malformed = || VOICE_SAMPLE_UNREADABLE.to_string();
    if bytes.len() < 8 || &bytes[..4] != VOICE_FILE_MAGIC {
        return Err(malformed());
    }
    let length = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) as usize;
    let header_end = 8usize.checked_add(length).ok_or_else(malformed)?;
    if header_end > bytes.len() || length > 4096 {
        return Err(malformed());
    }
    let header: VoiceFileHeader =
        serde_json::from_slice(&bytes[8..header_end]).map_err(|_| malformed())?;
    Ok(IdentityEnvelope {
        version: header.version,
        key_ref: header.key_ref,
        nonce: header.nonce,
        aad_sha256: header.aad_sha256,
        ciphertext: bytes[header_end..].to_vec(),
    })
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

// ---------------------------------------------------------------------------
// Row access
// ---------------------------------------------------------------------------

pub(crate) const CONSENT_COLUMNS: &[&str] = &[
    "id",
    "consent_id",
    "consent_revision",
    "vault_id",
    "project_id",
    "purpose",
    "scope_kind",
    "scope_ref",
    "policy_version",
    "state",
    "subject_ref_ciphertext_json",
    "subject_profile_lineage_id",
    "evidence_ciphertext_ref",
    "actor_ref_ciphertext_json",
    "granted_at",
    "expires_at",
    "revoked_at",
    "restored_suspended",
    "contract_version",
    "created_at",
    "updated_at",
];

pub(crate) const SESSION_COLUMNS: &[&str] = &[
    "id",
    "vault_id",
    "project_id",
    "lineage_id",
    "person_ref_ciphertext_json",
    "consent_id",
    "state",
    "input_manifest_sha256",
    "execution_manifest_json",
    "checkpoint_json",
    "expires_at",
    "revision",
    "contract_version",
    "created_at",
    "updated_at",
];

pub(crate) const SAMPLE_COLUMNS: &[&str] = &[
    "id",
    "vault_id",
    "project_id",
    "enrollment_id",
    "lineage_id",
    "source_kind",
    "source_ref_ciphertext_json",
    "quality_json",
    "compatibility_key",
    "asset_id",
    "key_ref",
    "state",
    "revision",
    "contract_version",
    "created_at",
    "updated_at",
];

pub(crate) const PROFILE_COLUMNS: &[&str] = &[
    "id",
    "vault_id",
    "project_id",
    "lineage_id",
    "profile_revision",
    "person_ref_ciphertext_json",
    "enroll_consent_id",
    "state",
    "model_id",
    "model_revision",
    "model_sha256",
    "preprocessing_id",
    "dimension",
    "template_asset_id",
    "key_ref",
    "sample_ids_ciphertext_json",
    "suspended_reason",
    "contract_version",
    "created_at",
    "updated_at",
];

const CUSTODY_COLUMNS: &[&str] = &[
    "id",
    "project_id",
    "vault_id",
    "owner_scope",
    "purpose",
    "entity_id",
    "entity_revision",
    "custody_ref",
    "key_ref",
    "ciphertext_sha256",
    "ciphertext_bytes",
    "state",
    "retention_json",
    "contract_version",
    "created_at",
    "updated_at",
];

const LINK_COLUMNS: &[&str] = &[
    "id",
    "project_id",
    "recording_id",
    "meeting_session_id",
    "speaker_id",
    "vault_id",
    "person_ref_ciphertext_ref",
    "person_ref_ciphertext_sha256",
    "person_ref_ciphertext_json",
    "person_ref_key_ref",
    "match_source",
    "status",
    "match_score",
    "threshold_policy_id",
    "model_run_id",
    "evidence_ciphertext_ref",
    "evidence_ciphertext_sha256",
    "reviewer_ref_ciphertext_ref",
    "actor_ref_ciphertext_ref",
    "expected_revision",
    "supersedes_id",
    "d8_policy_revision",
    "revision",
    "locked_at",
    "revoked_at",
    "contract_version",
    "created_at",
    "updated_at",
];

const ROSTER_COLUMNS: &[&str] = &[
    "id",
    "vault_id",
    "project_id",
    "recording_id",
    "person_ref_ciphertext_ref",
    "person_ref_ciphertext_sha256",
    "person_ref_ciphertext_json",
    "role_alias_ciphertext_ref",
    "match_enabled",
    "consent_ref_ciphertext_ref",
    "revision",
    "contract_version",
    "created_at",
    "updated_at",
];

/// A queried row as a plain object (`table.column` keys stripped to
/// `column`), ready to be modified and upserted whole.
fn plain_row(table: &str, row: &Value) -> serde_json::Map<String, Value> {
    let prefix = format!("{table}.");
    row.as_object()
        .map(|object| {
            object
                .iter()
                .map(|(key, value)| {
                    (
                        key.strip_prefix(&prefix).unwrap_or(key).to_string(),
                        value.clone(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn field<'a>(row: &'a serde_json::Map<String, Value>, column: &str) -> Option<&'a str> {
    row.get(column).and_then(Value::as_str)
}

fn field_i64(row: &serde_json::Map<String, Value>, column: &str) -> i64 {
    row.get(column).and_then(Value::as_i64).unwrap_or_default()
}

fn rows_of(
    storage: &Storage,
    table: &str,
    columns: &[&str],
    filters: Vec<genesis_block_native::RelationalFilter>,
) -> Result<Vec<serde_json::Map<String, Value>>, String> {
    Ok(query_all(storage, table, columns, filters)?
        .iter()
        .map(|row| plain_row(table, row))
        .collect())
}

/// Whether this ledger has the schema_v20 voice tables (a restored pre-v20
/// bundle does not).
pub(crate) fn voice_tables_present(storage: &Storage) -> bool {
    table_present(storage, "voice_consents")
}

/// Whether a table is registered in this ledger (a restored bundle may come
/// from an older schema).
fn table_present(storage: &Storage, table: &str) -> bool {
    query(storage, table, &["id"], vec![], 1).is_ok()
}

fn timestamp(now: DateTime<Utc>) -> String {
    now.to_rfc3339()
}

fn parse_time(value: &str) -> Option<DateTime<Utc>> {
    DateTime::parse_from_rfc3339(value)
        .ok()
        .map(|time| time.with_timezone(&Utc))
}

fn new_opaque_id() -> String {
    Uuid::new_v4().simple().to_string()
}

fn valid_opaque_id(value: &str) -> bool {
    value.len() == 32
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn require_opaque_id(value: &str) -> Result<(), String> {
    if valid_opaque_id(value) {
        Ok(())
    } else {
        Err(VOICE_REQUEST_INVALID.to_string())
    }
}

/// Voice lifecycle writes are compare-and-set against the whole-ledger
/// frontier, so an unrelated commit between read and write loses the race.
/// Revoke, delete, cancel and suspend therefore redo read + commit up to this
/// many times before reporting `VOICE_IDENTITY_CONFLICT`.
///
/// The Tauri commands run these while holding the `meeting_owner_session`
/// mutex, so the backoff blocks other owner-session commands too. The bound
/// is 50 + 100 + 200 + 400 = 750 ms of sleep per voice operation, plus the
/// five read/commit passes themselves.
const MAX_COMMIT_ATTEMPTS: usize = 5;

fn retry_on_conflict<T>(mut operation: impl FnMut() -> Result<T, String>) -> Result<T, String> {
    let mut attempt = 1;
    loop {
        match operation() {
            Err(error) if error == VOICE_IDENTITY_CONFLICT && attempt < MAX_COMMIT_ATTEMPTS => {
                // 50, 100, 200, 400 ms between the five attempts.
                std::thread::sleep(std::time::Duration::from_millis(50 << (attempt - 1)));
                attempt += 1;
            }
            other => return other,
        }
    }
}

#[cfg(test)]
pub(crate) type CommitHook = Box<dyn FnOnce(&Storage)>;

#[cfg(test)]
thread_local! {
    /// Test hook run once right before the next voice compare-and-set commit,
    /// to interleave an unrelated write.
    pub(crate) static BEFORE_VOICE_COMMIT: std::cell::RefCell<Option<CommitHook>> =
        std::cell::RefCell::new(None);
}

fn commit_voice(
    storage: &Storage,
    expected_frontier: u64,
    mutations: Vec<genesis_block_native::RelationalRowMutation>,
) -> Result<(), String> {
    #[cfg(test)]
    if let Some(hook) = BEFORE_VOICE_COMMIT.with(|hook| hook.borrow_mut().take()) {
        hook(storage);
    }
    commit_rows_at_frontier(storage, expected_frontier, mutations).map_err(map_conflict)
}

fn map_conflict(error: String) -> String {
    if error.contains("expected frontier conflict") {
        VOICE_IDENTITY_CONFLICT.to_string()
    } else {
        error
    }
}

// ---------------------------------------------------------------------------
// Sealed metadata (people_metadata key)
// ---------------------------------------------------------------------------

fn metadata_context(
    trusted: &TrustedIdentityContext,
    entity_id: &str,
    revision: i64,
    kind: &str,
) -> IdentityAadContext {
    IdentityAadContext {
        account_ref: trusted.account_ref.clone(),
        scope: format!(
            "{}::voice_metadata",
            local_owner_collection_scope(&trusted.vault_id)
        ),
        vault_id: trusted.vault_id.clone(),
        entity_id: entity_id.to_string(),
        revision,
        model_context: format!("voice_metadata::{kind}"),
    }
}

fn seal_metadata(
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    entity_id: &str,
    revision: i64,
    kind: &str,
    value: &Value,
) -> Result<String, String> {
    let key_ref = people_metadata_key_ref(&trusted.vault_id)?;
    let plaintext = Zeroizing::new(
        serde_json::to_vec(value).map_err(|_| "VOICE_METADATA_SERIALIZATION_FAILED")?,
    );
    let context = metadata_context(trusted, entity_id, revision, kind);
    let envelope = schema::seal_voice_metadata(&plaintext, &context, &key_ref, backend)?;
    serde_json::to_string(&envelope).map_err(|_| "VOICE_METADATA_SERIALIZATION_FAILED".into())
}

fn open_metadata(
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    envelope_json: &str,
    entity_id: &str,
    revision: i64,
    kind: &str,
) -> Result<Zeroizing<Vec<u8>>, String> {
    let envelope: IdentityEnvelope =
        serde_json::from_str(envelope_json).map_err(|_| "VOICE_METADATA_MALFORMED".to_string())?;
    let context = metadata_context(trusted, entity_id, revision, kind);
    schema::open_voice_metadata(&envelope, &context, backend)
}

/// The consent subject is sealed once, at the consent's first revision, and
/// copied unchanged to later revisions of the same consent id.
fn seal_consent_subject(
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    consent_id: &str,
    profile_id: &str,
) -> Result<String, String> {
    seal_metadata(
        trusted,
        backend,
        consent_id,
        1,
        "consent_subject",
        &json!({ "profile_id": profile_id }),
    )
}

fn open_consent_subject(
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    consent: &serde_json::Map<String, Value>,
) -> Result<String, String> {
    let consent_id = field(consent, "consent_id").ok_or(VOICE_CONSENT_INVALID)?;
    let envelope = field(consent, "subject_ref_ciphertext_json").ok_or(VOICE_CONSENT_INVALID)?;
    let plaintext = open_metadata(trusted, backend, envelope, consent_id, 1, "consent_subject")?;
    let value: Value =
        serde_json::from_slice(&plaintext).map_err(|_| VOICE_CONSENT_INVALID.to_string())?;
    value
        .get("profile_id")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .ok_or_else(|| VOICE_CONSENT_INVALID.to_string())
}

enum SubjectRead {
    Readable(String),
    /// The stored envelope or its payload cannot be parsed: corrupt on its
    /// own, whatever the key.
    Malformed,
    /// The envelope parsed but did not authenticate (AEAD or AAD check).
    /// Every key a vault ever has shares one key ref, so this cannot be told
    /// apart from a wrong key and is never treated as corruption.
    AuthFailed,
}

/// Opens a consent subject and classifies a failure. A missing people key is
/// `VOICE_KEY_UNAVAILABLE`; any other key or keystore error is
/// `VOICE_REVOKE_FAILED`. Neither is ever treated as corruption.
fn read_consent_subject(
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    consent: &serde_json::Map<String, Value>,
) -> Result<SubjectRead, String> {
    const MALFORMED: [&str; 5] = [
        "VOICE_METADATA_MALFORMED",
        "identity key must use the people_metadata namespace",
        "identity key reference must be opaque",
        "identity envelope is malformed",
        VOICE_CONSENT_INVALID,
    ];
    const AUTH_FAILED: [&str; 2] = [
        "identity AAD context mismatch",
        "identity authentication failed",
    ];
    match open_consent_subject(trusted, backend, consent) {
        Ok(subject) => Ok(SubjectRead::Readable(subject)),
        Err(error) if MALFORMED.contains(&error.as_str()) => Ok(SubjectRead::Malformed),
        Err(error) if AUTH_FAILED.contains(&error.as_str()) => Ok(SubjectRead::AuthFailed),
        Err(error) if error == "identity key is unavailable" => {
            Err(VOICE_KEY_UNAVAILABLE.to_string())
        }
        Err(_) => Err(VOICE_REVOKE_FAILED.to_string()),
    }
}

fn seal_actor(
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    entity_id: &str,
    revision: i64,
) -> Result<String, String> {
    seal_metadata(
        trusted,
        backend,
        entity_id,
        revision,
        "actor",
        &json!({
            "owner_principal_ref": trusted.owner_principal_ref,
            "account_ref": trusted.account_ref,
        }),
    )
}

// ---------------------------------------------------------------------------
// Consents (T5)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VoiceConsentGrantRequest {
    pub(crate) project_id: String,
    pub(crate) profile_id: String,
    pub(crate) purpose: String,
    pub(crate) scope_kind: String,
    pub(crate) scope_ref: String,
    pub(crate) policy_version: String,
    #[serde(default)]
    pub(crate) expires_at: Option<String>,
}

/// A consent as the UI may see it: opaque ids, states and times only.
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VoiceConsentView {
    pub(crate) consent_id: String,
    pub(crate) consent_revision: i64,
    pub(crate) purpose: String,
    pub(crate) scope_kind: String,
    /// `active`, `expired`, `revoked` or `restored_suspended`.
    pub(crate) effective_state: String,
    pub(crate) lineage_id: Option<String>,
    pub(crate) expires_at: Option<String>,
}

/// The latest revision of every consent of the vault.
fn latest_consents(
    storage: &Storage,
    vault_id: &str,
) -> Result<Vec<serde_json::Map<String, Value>>, String> {
    let mut latest = std::collections::BTreeMap::<String, serde_json::Map<String, Value>>::new();
    for row in rows_of(
        storage,
        "voice_consents",
        CONSENT_COLUMNS,
        vec![eq("voice_consents", "vault_id", json!(vault_id))],
    )? {
        let Some(consent_id) = field(&row, "consent_id").map(str::to_owned) else {
            continue;
        };
        let revision = field_i64(&row, "consent_revision");
        if latest
            .get(&consent_id)
            .is_none_or(|current| field_i64(current, "consent_revision") < revision)
        {
            latest.insert(consent_id, row);
        }
    }
    Ok(latest.into_values().collect())
}

fn latest_consent(
    storage: &Storage,
    vault_id: &str,
    consent_id: &str,
) -> Result<Option<serde_json::Map<String, Value>>, String> {
    Ok(rows_of(
        storage,
        "voice_consents",
        CONSENT_COLUMNS,
        vec![
            eq("voice_consents", "vault_id", json!(vault_id)),
            eq("voice_consents", "consent_id", json!(consent_id)),
        ],
    )?
    .into_iter()
    .max_by_key(|row| field_i64(row, "consent_revision")))
}

/// Expiry is derived here at read time; it is never a stored state.
fn effective_consent_state(consent: &serde_json::Map<String, Value>, now: DateTime<Utc>) -> String {
    if field(consent, "state") != Some("active") {
        return "revoked".to_string();
    }
    if consent
        .get("restored_suspended")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return "restored_suspended".to_string();
    }
    if field(consent, "expires_at")
        .and_then(parse_time)
        .is_some_and(|expires_at| expires_at <= now)
    {
        return "expired".to_string();
    }
    "active".to_string()
}

fn consent_view(consent: &serde_json::Map<String, Value>, now: DateTime<Utc>) -> VoiceConsentView {
    VoiceConsentView {
        consent_id: field(consent, "consent_id").unwrap_or_default().to_string(),
        consent_revision: field_i64(consent, "consent_revision"),
        purpose: field(consent, "purpose").unwrap_or_default().to_string(),
        scope_kind: field(consent, "scope_kind").unwrap_or_default().to_string(),
        effective_state: effective_consent_state(consent, now),
        lineage_id: field(consent, "subject_profile_lineage_id").map(str::to_owned),
        expires_at: field(consent, "expires_at").map(str::to_owned),
    }
}

/// The open lineage of a profile: the lineage bound to an active consent
/// whose subject is this profile. Revoked lineages are terminal and never
/// returned, so re-enrollment after a revoke starts a new lineage.
fn open_lineage_for_profile(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    profile_id: &str,
    now: DateTime<Utc>,
) -> Result<Option<String>, String> {
    for consent in latest_consents(storage, &trusted.vault_id)? {
        let Some(lineage) = field(&consent, "subject_profile_lineage_id") else {
            continue;
        };
        if effective_consent_state(&consent, now) != "active" {
            continue;
        }
        if open_consent_subject(trusted, backend, &consent)
            .ok()
            .as_deref()
            == Some(profile_id)
        {
            return Ok(Some(lineage.to_string()));
        }
    }
    Ok(None)
}

fn require_project(storage: &Storage, project_id: &str) -> Result<(), String> {
    if project_id.is_empty()
        || query(
            storage,
            "projects",
            &["id"],
            vec![eq("projects", "id", json!(project_id))],
            1,
        )?
        .is_empty()
    {
        return Err(VOICE_REQUEST_INVALID.to_string());
    }
    Ok(())
}

fn require_active_people_profile(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    profile_id: &str,
) -> Result<(), String> {
    let profile = find_people_profile(storage, trusted, profile_id)?
        .ok_or_else(|| "PEOPLE_PROFILE_NOT_FOUND".to_string())?;
    if string(&profile, "participant_profiles.status")? != "active" {
        return Err("PEOPLE_PROFILE_NOT_ACTIVE".to_string());
    }
    Ok(())
}

/// Records one immutable consent grant (revision 1 of a new consent id).
/// Recording permission is not voice consent; this is the only way a voice
/// consent comes into being.
pub(crate) fn grant_consent_inner(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    request: &VoiceConsentGrantRequest,
    now: DateTime<Utc>,
) -> Result<VoiceConsentView, String> {
    if !PURPOSES.contains(&request.purpose.as_str())
        || !SCOPE_KINDS.contains(&request.scope_kind.as_str())
        || request.policy_version.is_empty()
        || request.policy_version.len() > 64
        || request.policy_version.chars().any(char::is_control)
    {
        return Err(VOICE_REQUEST_INVALID.to_string());
    }
    let expires_at = match request.expires_at.as_deref() {
        Some(raw) => {
            let parsed = parse_time(raw).ok_or(VOICE_REQUEST_INVALID)?;
            if parsed <= now {
                return Err(VOICE_REQUEST_INVALID.to_string());
            }
            Some(parsed.to_rfc3339())
        }
        None => None,
    };
    require_project(storage, &request.project_id)?;
    match request.scope_kind.as_str() {
        "project" if request.scope_ref == request.project_id => {}
        "recording"
            if !query(
                storage,
                "recordings",
                &["id"],
                vec![
                    eq("recordings", "id", json!(&request.scope_ref)),
                    eq("recordings", "project_id", json!(&request.project_id)),
                ],
                1,
            )?
            .is_empty() => {}
        _ => return Err(VOICE_CONSENT_SCOPE_MISMATCH.to_string()),
    }
    // Enrollment consent is always for a whole project.
    if request.purpose == "voice.enroll" && request.scope_kind != "project" {
        return Err(VOICE_CONSENT_SCOPE_MISMATCH.to_string());
    }
    require_active_people_profile(storage, trusted, &request.profile_id)?;
    let lineage = open_lineage_for_profile(storage, trusted, backend, &request.profile_id, now)?;
    let consent_id = new_opaque_id();
    let stamp = timestamp(now);
    let row = json!({
        "id": format!("{consent_id}:1"),
        "consent_id": consent_id,
        "consent_revision": 1,
        "vault_id": trusted.vault_id,
        "project_id": request.project_id,
        "purpose": request.purpose,
        "scope_kind": request.scope_kind,
        "scope_ref": request.scope_ref,
        "policy_version": request.policy_version,
        "state": "active",
        "subject_ref_ciphertext_json":
            seal_consent_subject(trusted, backend, &consent_id, &request.profile_id)?,
        "subject_profile_lineage_id": lineage,
        "evidence_ciphertext_ref": null,
        "actor_ref_ciphertext_json": seal_actor(trusted, backend, &consent_id, 1)?,
        "granted_at": stamp,
        "expires_at": expires_at,
        "revoked_at": null,
        "restored_suspended": false,
        "contract_version": CONTRACT_VERSION,
        "created_at": stamp,
        "updated_at": stamp,
    });
    commit_rows(storage, vec![upsert("voice_consents", row.clone())])?;
    Ok(consent_view(&plain_row("voice_consents", &row), now))
}

/// The next immutable revision of a consent: same subject envelope, a new
/// actor envelope, and the given changes.
fn next_consent_revision(
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    current: &serde_json::Map<String, Value>,
    now: DateTime<Utc>,
    change: impl FnOnce(&mut serde_json::Map<String, Value>),
) -> Result<Value, String> {
    let consent_id = field(current, "consent_id").ok_or(VOICE_CONSENT_INVALID)?;
    let revision = field_i64(current, "consent_revision")
        .checked_add(1)
        .ok_or(VOICE_CONSENT_INVALID)?;
    let mut next = current.clone();
    next.insert("id".into(), json!(format!("{consent_id}:{revision}")));
    next.insert("consent_revision".into(), json!(revision));
    next.insert(
        "actor_ref_ciphertext_json".into(),
        json!(seal_actor(trusted, backend, consent_id, revision)?),
    );
    next.insert("created_at".into(), json!(timestamp(now)));
    next.insert("updated_at".into(), json!(timestamp(now)));
    change(&mut next);
    Ok(Value::Object(next))
}

// ---------------------------------------------------------------------------
// Enrollment sessions and samples (T6)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VoiceEnrollmentStartRequest {
    pub(crate) project_id: String,
    pub(crate) profile_id: String,
    pub(crate) consent_id: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VoiceEnrollmentAddSampleRequest {
    pub(crate) enrollment_id: String,
    /// PCM16 little-endian, mono, base64. Zeroized on drop.
    pub(crate) pcm16_base64: String,
    pub(crate) sample_rate_hz: u32,
}

impl Drop for VoiceEnrollmentAddSampleRequest {
    fn drop(&mut self) {
        self.pcm16_base64.zeroize();
    }
}

impl VoiceEnrollmentAddSampleRequest {
    /// Decodes the clip straight into a zeroizing buffer.
    pub(crate) fn decode_pcm(&self) -> Result<Zeroizing<Vec<u8>>, String> {
        use base64::Engine;
        if self.sample_rate_hz != SAMPLE_RATE_HZ {
            return Err(VOICE_SAMPLE_FORMAT_INVALID.to_string());
        }
        // Base64 of the longest accepted clip, plus slack for padding.
        let max_encoded = (quality::MAX_DURATION_MS as usize * 32).div_ceil(3) * 4 + 8;
        if self.pcm16_base64.len() > max_encoded * 2 {
            return Err(VOICE_SAMPLE_FORMAT_INVALID.to_string());
        }
        let mut decoded = Zeroizing::new(Vec::new());
        base64::engine::general_purpose::STANDARD
            .decode_vec(self.pcm16_base64.as_bytes(), &mut decoded)
            .map_err(|_| VOICE_SAMPLE_FORMAT_INVALID.to_string())?;
        Ok(decoded)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VoiceEnrollmentRef {
    pub(crate) enrollment_id: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VoiceEnrollmentView {
    pub(crate) enrollment_id: String,
    pub(crate) lineage_id: String,
    pub(crate) state: String,
    pub(crate) sample_count: usize,
    pub(crate) expires_at: String,
    pub(crate) revision: i64,
}

#[derive(Clone, Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VoiceSampleOutcome {
    pub(crate) enrollment: VoiceEnrollmentView,
    /// `None` when the clip failed the quality check and nothing was stored.
    pub(crate) sample_id: Option<String>,
    pub(crate) quality: SampleQuality,
}

fn load_session(
    storage: &Storage,
    vault_id: &str,
    enrollment_id: &str,
) -> Result<serde_json::Map<String, Value>, String> {
    require_opaque_id(enrollment_id)?;
    rows_of(
        storage,
        "voice_enrollment_sessions",
        SESSION_COLUMNS,
        vec![
            eq("voice_enrollment_sessions", "id", json!(enrollment_id)),
            eq("voice_enrollment_sessions", "vault_id", json!(vault_id)),
        ],
    )?
    .into_iter()
    .next()
    .ok_or_else(|| VOICE_ENROLLMENT_NOT_FOUND.to_string())
}

fn session_samples(
    storage: &Storage,
    enrollment_id: &str,
) -> Result<Vec<serde_json::Map<String, Value>>, String> {
    rows_of(
        storage,
        "voice_identity_samples",
        SAMPLE_COLUMNS,
        vec![eq(
            "voice_identity_samples",
            "enrollment_id",
            json!(enrollment_id),
        )],
    )
}

fn session_view(
    session: &serde_json::Map<String, Value>,
    samples: &[serde_json::Map<String, Value>],
) -> VoiceEnrollmentView {
    VoiceEnrollmentView {
        enrollment_id: field(session, "id").unwrap_or_default().to_string(),
        lineage_id: field(session, "lineage_id").unwrap_or_default().to_string(),
        state: field(session, "state").unwrap_or_default().to_string(),
        sample_count: samples
            .iter()
            .filter(|sample| field(sample, "state") == Some("active"))
            .count(),
        expires_at: field(session, "expires_at").unwrap_or_default().to_string(),
        revision: field_i64(session, "revision"),
    }
}

fn with_session_state(
    session: &serde_json::Map<String, Value>,
    state: &str,
    now: DateTime<Utc>,
) -> Value {
    let mut next = session.clone();
    next.insert("state".into(), json!(state));
    next.insert("revision".into(), json!(field_i64(session, "revision") + 1));
    next.insert("updated_at".into(), json!(timestamp(now)));
    Value::Object(next)
}

/// Starts an enrollment session. Needs an active `voice.enroll` consent for
/// the same profile and project. The lineage is reserved here (and bound to
/// the consent as its next revision) so sample keys exist before any template.
pub(crate) fn start_enrollment_inner(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    voice_keys: &dyn VoiceKeyBackend,
    request: &VoiceEnrollmentStartRequest,
    now: DateTime<Utc>,
) -> Result<VoiceEnrollmentView, String> {
    require_opaque_id(&request.consent_id)?;
    // Abandoned sessions of this vault are closed and their clips shredded
    // first. A shred that fails here stays destroy_pending for the reconciler.
    expire_stale_sessions(storage, voice_keys, Some(&trusted.vault_id), now)?;
    let attempt = begin_meeting_commit(
        storage,
        &format!("voice-enrollment-start::{}", Uuid::new_v4()),
        &timestamp(now),
    )?;
    let consent = latest_consent(storage, &trusted.vault_id, &request.consent_id)?
        .ok_or_else(|| VOICE_CONSENT_REQUIRED.to_string())?;
    if field(&consent, "purpose") != Some("voice.enroll")
        || effective_consent_state(&consent, now) != "active"
    {
        return Err(VOICE_CONSENT_REQUIRED.to_string());
    }
    if field(&consent, "project_id") != Some(request.project_id.as_str())
        || field(&consent, "scope_kind") != Some("project")
        || field(&consent, "scope_ref") != Some(request.project_id.as_str())
    {
        return Err(VOICE_CONSENT_SCOPE_MISMATCH.to_string());
    }
    if open_consent_subject(trusted, backend, &consent)? != request.profile_id {
        return Err(VOICE_CONSENT_SUBJECT_MISMATCH.to_string());
    }
    require_active_people_profile(storage, trusted, &request.profile_id)?;
    let mut mutations = Vec::new();
    let lineage_id = match field(&consent, "subject_profile_lineage_id") {
        Some(lineage) => lineage.to_string(),
        None => {
            let lineage = new_opaque_id();
            let bound = lineage.clone();
            mutations.push(upsert(
                "voice_consents",
                next_consent_revision(trusted, backend, &consent, now, |next| {
                    next.insert("subject_profile_lineage_id".into(), json!(bound));
                })?,
            ));
            lineage
        }
    };
    let open_session = rows_of(
        storage,
        "voice_enrollment_sessions",
        SESSION_COLUMNS,
        vec![
            eq(
                "voice_enrollment_sessions",
                "vault_id",
                json!(&trusted.vault_id),
            ),
            eq(
                "voice_enrollment_sessions",
                "lineage_id",
                json!(&lineage_id),
            ),
        ],
    )?
    .into_iter()
    .any(|session| {
        OPEN_SESSION_STATES.contains(&field(&session, "state").unwrap_or_default())
            && field(&session, "expires_at")
                .and_then(parse_time)
                .is_some_and(|expires_at| expires_at > now)
    });
    if open_session {
        return Err(VOICE_ENROLLMENT_ALREADY_OPEN.to_string());
    }
    let enrollment_id = new_opaque_id();
    let stamp = timestamp(now);
    let session = json!({
        "id": enrollment_id,
        "vault_id": trusted.vault_id,
        "project_id": request.project_id,
        "lineage_id": lineage_id,
        "person_ref_ciphertext_json": seal_metadata(
            trusted,
            backend,
            &enrollment_id,
            1,
            "enrollment_person",
            &json!({ "profile_id": request.profile_id }),
        )?,
        "consent_id": request.consent_id,
        "state": "draft",
        "input_manifest_sha256": null,
        "execution_manifest_json": null,
        "checkpoint_json": null,
        "expires_at": timestamp(now + chrono::Duration::minutes(ENROLLMENT_TTL_MINUTES)),
        "revision": 1,
        "contract_version": CONTRACT_VERSION,
        "created_at": stamp,
        "updated_at": stamp,
    });
    mutations.push(upsert("voice_enrollment_sessions", session.clone()));
    commit_voice(storage, attempt.expected_frontier, mutations).map_err(map_conflict)?;
    Ok(session_view(
        &plain_row("voice_enrollment_sessions", &session),
        &[],
    ))
}

fn sample_aad(
    trusted: &TrustedIdentityContext,
    sample_id: &str,
    revision: i64,
) -> IdentityAadContext {
    IdentityAadContext {
        account_ref: trusted.account_ref.clone(),
        scope: "voice_sample".to_string(),
        vault_id: trusted.vault_id.clone(),
        entity_id: sample_id.to_string(),
        revision,
        model_context: SAMPLE_MODEL_CONTEXT.to_string(),
    }
}

/// Ids and time shared by the pending and the active custody row of one
/// enrollment sample.
struct SampleCustody<'a> {
    project_id: &'a str,
    asset_id: &'a str,
    sample_id: &'a str,
    key_ref: &'a str,
    stamp: &'a str,
}

fn sample_custody_row(
    trusted: &TrustedIdentityContext,
    ids: &SampleCustody<'_>,
    state: &str,
    ciphertext_sha256: &str,
    ciphertext_bytes: i64,
    retention: Value,
) -> Value {
    json!({
        "id": ids.asset_id,
        "project_id": ids.project_id,
        "vault_id": trusted.vault_id,
        "owner_scope": local_owner_collection_scope(&trusted.vault_id),
        "purpose": SAMPLE_PURPOSE,
        "entity_id": ids.sample_id,
        "entity_revision": 1,
        "custody_ref": voice_custody_ref(ids.asset_id),
        "key_ref": ids.key_ref,
        "ciphertext_sha256": ciphertext_sha256,
        "ciphertext_bytes": ciphertext_bytes,
        "state": state,
        "retention_json": retention,
        "contract_version": CONTRACT_VERSION,
        "created_at": ids.stamp,
        "updated_at": ids.stamp,
    })
}

/// Adds one `dedicated_capture` clip. A clip that fails the quality check
/// is reported and not stored. An accepted clip follows the custody write
/// protocol: pending custody row, fresh per-sample key, sealed temp file,
/// atomic rename, then one transaction that activates custody and sample.
pub(crate) fn add_sample_inner(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    voice_keys: &dyn VoiceKeyBackend,
    enrollment_id: &str,
    pcm: &[u8],
    now: DateTime<Utc>,
) -> Result<VoiceSampleOutcome, String> {
    let data_root = canonical_data_root(storage)?;
    let session = load_session(storage, &trusted.vault_id, enrollment_id)?;
    if !["draft", "capturing"].contains(&field(&session, "state").unwrap_or_default()) {
        return Err(VOICE_ENROLLMENT_NOT_OPEN.to_string());
    }
    if field(&session, "expires_at")
        .and_then(parse_time)
        .is_none_or(|expires_at| expires_at <= now)
    {
        let _ = close_enrollment_inner(storage, trusted, voice_keys, enrollment_id, "expired", now);
        return Err(VOICE_ENROLLMENT_EXPIRED.to_string());
    }
    let consent_id = field(&session, "consent_id")
        .unwrap_or_default()
        .to_string();
    let consent_active = latest_consent(storage, &trusted.vault_id, &consent_id)?
        .is_some_and(|consent| effective_consent_state(&consent, now) == "active");
    if !consent_active {
        return Err(VOICE_CONSENT_REQUIRED.to_string());
    }
    let samples = session_samples(storage, enrollment_id)?;
    let quality = check_sample_quality(pcm)?;
    if !quality.passed {
        return Ok(VoiceSampleOutcome {
            enrollment: session_view(&session, &samples),
            sample_id: None,
            quality,
        });
    }
    if samples
        .iter()
        .filter(|sample| field(sample, "state") == Some("active"))
        .count()
        >= MAX_SAMPLES_PER_SESSION
    {
        return Err(VOICE_ENROLLMENT_SAMPLE_LIMIT.to_string());
    }
    let project_id = field(&session, "project_id")
        .unwrap_or_default()
        .to_string();
    let lineage_id = field(&session, "lineage_id")
        .unwrap_or_default()
        .to_string();
    let sample_id = new_opaque_id();
    let asset_id = new_opaque_id();
    let key_ref = schema::voice_sample_key_ref(&trusted.vault_id, &lineage_id, &sample_id)?;
    let stamp = timestamp(now);

    let custody_ids = SampleCustody {
        project_id: &project_id,
        asset_id: &asset_id,
        sample_id: &sample_id,
        key_ref: &key_ref,
        stamp: &stamp,
    };

    // 1. Pending custody row first, so a crash at any later step leaves a row
    //    the startup reconciler can find and shred.
    commit_rows(
        storage,
        vec![upsert(
            "meeting_private_assets",
            sample_custody_row(
                trusted,
                &custody_ids,
                "pending",
                &"0".repeat(64),
                0,
                json!({ "write_protocol": "pending" }),
            ),
        )],
    )?;
    let abandon = |error: String| -> String {
        let _ = shred_custody(storage, voice_keys, &data_root, &asset_id);
        error
    };

    // 2. Fresh key, sealed bytes, temp file and atomic rename.
    let sealed = (|| -> Result<(String, i64, Value), String> {
        let key = voice_keys.create_key(&key_ref)?;
        let envelope =
            schema::seal_voice_biometric(pcm, &sample_aad(trusted, &sample_id, 1), &key_ref, &key)?;
        drop(key);
        let bytes = encode_voice_file(&envelope)?;
        open_voice_dir(&data_root)?.write_atomic(&asset_id, &bytes)?;
        let length = i64::try_from(envelope.ciphertext.len())
            .map_err(|_| VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string())?;
        Ok((
            sha256_hex(&envelope.ciphertext),
            length,
            json!({
                "format_version": envelope.version,
                "nonce": envelope.nonce,
                "aad_sha256": envelope.aad_sha256,
            }),
        ))
    })();
    let (ciphertext_sha256, ciphertext_bytes, retention) = sealed.map_err(abandon)?;

    // 3. Activate custody, sample and session in one compare-and-set commit.
    let attempt = begin_meeting_commit(
        storage,
        &format!("voice-sample-activate::{asset_id}"),
        &stamp,
    )
    .map_err(abandon)?;
    let current = load_session(storage, &trusted.vault_id, enrollment_id).map_err(abandon)?;
    if field_i64(&current, "revision") != field_i64(&session, "revision")
        || field(&current, "state") != field(&session, "state")
    {
        return Err(abandon(VOICE_IDENTITY_CONFLICT.to_string()));
    }
    let quality_json = json!({
        "version": 1,
        "passed": true,
        "duration_ms": quality.duration_ms,
    });
    let sample = json!({
        "id": sample_id,
        "vault_id": trusted.vault_id,
        "project_id": project_id,
        "enrollment_id": enrollment_id,
        "lineage_id": lineage_id,
        "source_kind": "dedicated_capture",
        "source_ref_ciphertext_json": seal_metadata(
            trusted,
            backend,
            &sample_id,
            1,
            "sample_source",
            &json!({ "source_kind": "dedicated_capture", "captured_at": stamp }),
        )
        .map_err(abandon)?,
        "quality_json": quality_json,
        "compatibility_key": COMPATIBILITY_KEY,
        "asset_id": asset_id,
        "key_ref": key_ref,
        "state": "active",
        "revision": 1,
        "contract_version": CONTRACT_VERSION,
        "created_at": stamp,
        "updated_at": stamp,
    });
    let next_session = with_session_state(&session, "capturing", now);
    commit_voice(
        storage,
        attempt.expected_frontier,
        vec![
            upsert(
                "meeting_private_assets",
                sample_custody_row(
                    trusted,
                    &custody_ids,
                    "active",
                    &ciphertext_sha256,
                    ciphertext_bytes,
                    retention,
                ),
            ),
            upsert("voice_identity_samples", sample.clone()),
            upsert("voice_enrollment_sessions", next_session.clone()),
        ],
    )
    .map_err(map_conflict)
    .map_err(abandon)?;
    let mut all_samples = samples;
    all_samples.push(plain_row("voice_identity_samples", &sample));
    Ok(VoiceSampleOutcome {
        enrollment: session_view(
            &plain_row("voice_enrollment_sessions", &next_session),
            &all_samples,
        ),
        sample_id: Some(sample_id),
        quality,
    })
}

/// Decrypts one active sample into a zeroizing buffer. Rows in
/// `destroy_pending` or `destroyed` are never readable.
pub(crate) fn read_sample_pcm(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    voice_keys: &dyn VoiceKeyBackend,
    sample_id: &str,
) -> Result<Zeroizing<Vec<u8>>, String> {
    require_opaque_id(sample_id)?;
    let sample = rows_of(
        storage,
        "voice_identity_samples",
        SAMPLE_COLUMNS,
        vec![
            eq("voice_identity_samples", "id", json!(sample_id)),
            eq(
                "voice_identity_samples",
                "vault_id",
                json!(&trusted.vault_id),
            ),
        ],
    )?
    .into_iter()
    .next()
    .ok_or_else(|| VOICE_SAMPLE_NOT_FOUND.to_string())?;
    if field(&sample, "state") != Some("active") {
        return Err(VOICE_SAMPLE_UNREADABLE.to_string());
    }
    let asset_id = field(&sample, "asset_id").ok_or(VOICE_SAMPLE_UNREADABLE)?;
    let custody = custody_by_id(storage, asset_id)?.ok_or(VOICE_SAMPLE_UNREADABLE)?;
    if field(&custody, "state") != Some("active") {
        return Err(VOICE_SAMPLE_UNREADABLE.to_string());
    }
    let key_ref = field(&sample, "key_ref").ok_or(VOICE_SAMPLE_UNREADABLE)?;
    let key = voice_keys
        .get_key(key_ref)?
        .ok_or_else(|| VOICE_SAMPLE_UNREADABLE.to_string())?;
    let bytes =
        open_voice_dir(&canonical_data_root(storage)?)?.read(asset_id, MAX_VOICE_FILE_BYTES)?;
    let envelope = decode_voice_file(&bytes)?;
    if envelope.key_ref != key_ref
        || sha256_hex(&envelope.ciphertext)
            != field(&custody, "ciphertext_sha256").unwrap_or_default()
    {
        return Err(VOICE_SAMPLE_UNREADABLE.to_string());
    }
    schema::open_voice_biometric(
        &envelope,
        &sample_aad(trusted, sample_id, field_i64(&sample, "revision")),
        &key,
    )
    .map_err(|_| VOICE_SAMPLE_UNREADABLE.to_string())
}

/// What cancel, expiry, revoke and delete hand back to the command layer.
/// `enrollment_ids` lets the caller cancel pending enrollment jobs.
/// `shred_failed > 0` means the state change is committed but a key or file
/// could not be destroyed yet; the reconciler retries it and the command
/// reports `VOICE_KEY_DESTROY_FAILED`.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VoiceLifecycleOutcome {
    pub(crate) lineage_id: Option<String>,
    pub(crate) consents_revoked: usize,
    pub(crate) enrollments_cancelled: usize,
    pub(crate) samples_destroyed: usize,
    pub(crate) profiles_revoked: usize,
    pub(crate) profiles_suspended: usize,
    pub(crate) links_revoked: usize,
    pub(crate) links_evidence_cleared: usize,
    pub(crate) shred_failed: usize,
    /// Live consents whose sealed subject could not be opened during a
    /// person revoke; their lineage (or the consent) was revoked anyway.
    pub(crate) undecryptable_consents_revoked: usize,
    /// Stale sessions that could not be closed this pass (counted, skipped).
    pub(crate) sessions_failed: usize,
    #[serde(skip)]
    pub(crate) enrollment_ids: Vec<String>,
}

impl VoiceLifecycleOutcome {
    pub(crate) fn into_result(self) -> Result<Self, String> {
        if self.shred_failed > 0 {
            Err(VOICE_KEY_DESTROY_FAILED.to_string())
        } else {
            Ok(self)
        }
    }
}

/// Custody row of a sample, by sample id.
fn custody_for_entity(
    storage: &Storage,
    purpose: &str,
    entity_id: &str,
) -> Result<Vec<serde_json::Map<String, Value>>, String> {
    rows_of(
        storage,
        "meeting_private_assets",
        CUSTODY_COLUMNS,
        vec![
            eq("meeting_private_assets", "purpose", json!(purpose)),
            eq("meeting_private_assets", "entity_id", json!(entity_id)),
        ],
    )
}

fn custody_by_id(
    storage: &Storage,
    asset_id: &str,
) -> Result<Option<serde_json::Map<String, Value>>, String> {
    Ok(rows_of(
        storage,
        "meeting_private_assets",
        CUSTODY_COLUMNS,
        vec![eq("meeting_private_assets", "id", json!(asset_id))],
    )?
    .into_iter()
    .next())
}

fn with_state(row: &serde_json::Map<String, Value>, state: &str, now: DateTime<Utc>) -> Value {
    let mut next = row.clone();
    next.insert("state".into(), json!(state));
    if next.contains_key("revision") {
        next.insert("revision".into(), json!(field_i64(row, "revision") + 1));
    }
    next.insert("updated_at".into(), json!(timestamp(now)));
    Value::Object(next)
}

/// Mutations that move one sample and its custody to `destroy_pending`.
/// Returns the custody ids to shred afterwards.
fn retire_sample_mutations(
    storage: &Storage,
    sample: &serde_json::Map<String, Value>,
    now: DateTime<Utc>,
    mutations: &mut Vec<genesis_block_native::RelationalRowMutation>,
) -> Result<Vec<String>, String> {
    let sample_id = field(sample, "id").unwrap_or_default();
    mutations.push(upsert(
        "voice_identity_samples",
        with_state(sample, "destroy_pending", now),
    ));
    let mut custody_ids = Vec::new();
    for custody in custody_for_entity(storage, SAMPLE_PURPOSE, sample_id)? {
        if matches!(field(&custody, "state"), Some("active" | "pending")) {
            mutations.push(upsert(
                "meeting_private_assets",
                with_state(&custody, "destroy_pending", now),
            ));
        }
        if field(&custody, "state") != Some("destroyed") {
            custody_ids.push(field(&custody, "id").unwrap_or_default().to_string());
        }
    }
    Ok(custody_ids)
}

/// Cancels (or expires) an open enrollment session and shreds its samples.
pub(crate) fn close_enrollment_inner(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    voice_keys: &dyn VoiceKeyBackend,
    enrollment_id: &str,
    final_state: &str,
    now: DateTime<Utc>,
) -> Result<VoiceLifecycleOutcome, String> {
    retry_on_conflict(|| {
        close_enrollment_once(
            storage,
            &trusted.vault_id,
            voice_keys,
            enrollment_id,
            final_state,
            now,
        )
    })
}

fn close_enrollment_once(
    storage: &Storage,
    vault_id: &str,
    voice_keys: &dyn VoiceKeyBackend,
    enrollment_id: &str,
    final_state: &str,
    now: DateTime<Utc>,
) -> Result<VoiceLifecycleOutcome, String> {
    let attempt = begin_meeting_commit(
        storage,
        &format!("voice-enrollment-close::{}", Uuid::new_v4()),
        &timestamp(now),
    )?;
    let session = load_session(storage, vault_id, enrollment_id)?;
    let mut outcome = VoiceLifecycleOutcome {
        lineage_id: field(&session, "lineage_id").map(str::to_owned),
        enrollment_ids: vec![enrollment_id.to_string()],
        ..Default::default()
    };
    let mut mutations = Vec::new();
    if OPEN_SESSION_STATES.contains(&field(&session, "state").unwrap_or_default()) {
        mutations.push(upsert(
            "voice_enrollment_sessions",
            with_session_state(&session, final_state, now),
        ));
        outcome.enrollments_cancelled = 1;
    }
    let mut custody_ids = Vec::new();
    for sample in session_samples(storage, enrollment_id)? {
        if LIVE_SAMPLE_STATES.contains(&field(&sample, "state").unwrap_or_default()) {
            custody_ids.extend(retire_sample_mutations(
                storage,
                &sample,
                now,
                &mut mutations,
            )?);
            outcome.samples_destroyed += 1;
        } else if field(&sample, "state") == Some("destroy_pending") {
            for custody in custody_for_entity(
                storage,
                SAMPLE_PURPOSE,
                field(&sample, "id").unwrap_or_default(),
            )? {
                custody_ids.push(field(&custody, "id").unwrap_or_default().to_string());
            }
        }
    }
    if !mutations.is_empty() {
        commit_voice(storage, attempt.expected_frontier, mutations).map_err(map_conflict)?;
    }
    let data_root = canonical_data_root(storage)?;
    for custody_id in custody_ids {
        if shred_custody(storage, voice_keys, &data_root, &custody_id).is_err() {
            outcome.shred_failed += 1;
        }
    }
    Ok(outcome)
}

/// Closes every open enrollment session that is past `expires_at` (as
/// `expired`) or whose enrollment consent no longer counts as active (as
/// `cancelled`), and shreds its samples. Runs at startup for every vault and
/// before each enrollment start for the owner's vault, so abandoned clips do
/// not outlive their session.
pub(crate) fn expire_stale_sessions(
    storage: &Storage,
    voice_keys: &dyn VoiceKeyBackend,
    vault_id: Option<&str>,
    now: DateTime<Utc>,
) -> Result<VoiceLifecycleOutcome, String> {
    let mut total = VoiceLifecycleOutcome::default();
    if !voice_tables_present(storage) {
        return Ok(total);
    }
    let filters = vault_id
        .map(|vault| vec![eq("voice_enrollment_sessions", "vault_id", json!(vault))])
        .unwrap_or_default();
    for session in rows_of(
        storage,
        "voice_enrollment_sessions",
        SESSION_COLUMNS,
        filters,
    )? {
        if !OPEN_SESSION_STATES.contains(&field(&session, "state").unwrap_or_default()) {
            continue;
        }
        let session_vault = field(&session, "vault_id").unwrap_or_default().to_string();
        let expired = field(&session, "expires_at")
            .and_then(parse_time)
            .is_none_or(|expires_at| expires_at <= now);
        // One session that cannot be read or closed is counted and skipped;
        // it must not keep every other stale session alive.
        let consent_active = match latest_consent(
            storage,
            &session_vault,
            field(&session, "consent_id").unwrap_or_default(),
        ) {
            Ok(consent) => {
                consent.is_some_and(|consent| effective_consent_state(&consent, now) == "active")
            }
            Err(_) => {
                total.sessions_failed += 1;
                continue;
            }
        };
        if !expired && consent_active {
            continue;
        }
        let final_state = if expired { "expired" } else { "cancelled" };
        let enrollment_id = field(&session, "id").unwrap_or_default().to_string();
        let Ok(outcome) = retry_on_conflict(|| {
            close_enrollment_once(
                storage,
                &session_vault,
                voice_keys,
                &enrollment_id,
                final_state,
                now,
            )
        }) else {
            total.sessions_failed += 1;
            continue;
        };
        total.enrollments_cancelled += outcome.enrollments_cancelled;
        total.samples_destroyed += outcome.samples_destroyed;
        total.shred_failed += outcome.shred_failed;
        total.enrollment_ids.extend(outcome.enrollment_ids);
    }
    Ok(total)
}

// ---------------------------------------------------------------------------
// Shredding (T3)
// ---------------------------------------------------------------------------

/// destroy_pending -> delete the key -> delete the `.enc` file -> destroyed.
/// A `pending` custody row (an interrupted write) is shredded the same way.
/// The owning sample or profile revision in `destroy_pending` becomes
/// `destroyed` in the same commit. Until this succeeds the row stays
/// `destroy_pending` and is never readable.
fn shred_custody(
    storage: &Storage,
    voice_keys: &dyn VoiceKeyBackend,
    data_root: &Path,
    asset_id: &str,
) -> Result<(), String> {
    let custody = custody_by_id(storage, asset_id)?.ok_or(VOICE_ASSET_CUSTODY_UNAVAILABLE)?;
    let purpose = field(&custody, "purpose").unwrap_or_default();
    if !VOICE_ASSET_PURPOSES.contains(&purpose) {
        return Err(VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string());
    }
    let state = field(&custody, "state").unwrap_or_default();
    let key_already_shredded = custody
        .get("retention_json")
        .and_then(|retention| retention.get("key_shredded"))
        .and_then(Value::as_bool)
        == Some(true);
    if state == "destroyed" && key_already_shredded {
        return Ok(());
    }
    if !matches!(
        state,
        "pending" | "active" | "destroy_pending" | "destroyed"
    ) {
        return Err(VOICE_ASSET_CUSTODY_UNAVAILABLE.to_string());
    }
    if let Some(key_ref) = field(&custody, "key_ref") {
        voice_keys
            .delete_key(key_ref)
            .map_err(|_| VOICE_KEY_DESTROY_FAILED.to_string())?;
    }
    delete_voice_file(data_root, asset_id).map_err(|_| VOICE_KEY_DESTROY_FAILED.to_string())?;
    let now = Utc::now();
    let mut next = custody.clone();
    next.insert("state".into(), json!("destroyed"));
    next.insert("retention_json".into(), json!({ "key_shredded": true }));
    next.insert("updated_at".into(), json!(timestamp(now)));
    let mut mutations = vec![upsert("meeting_private_assets", Value::Object(next))];
    let entity_id = field(&custody, "entity_id").unwrap_or_default();
    let (table, columns) = if purpose == SAMPLE_PURPOSE {
        ("voice_identity_samples", SAMPLE_COLUMNS)
    } else {
        ("voice_identity_profiles", PROFILE_COLUMNS)
    };
    for row in rows_of(
        storage,
        table,
        columns,
        vec![eq(table, "id", json!(entity_id))],
    )? {
        if field(&row, "state") == Some("destroy_pending") {
            mutations.push(upsert(table, with_state(&row, "destroyed", now)));
        }
    }
    commit_rows(storage, mutations)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ReconcileReport {
    pub(crate) shredded: usize,
    pub(crate) failed: usize,
    pub(crate) temp_files_removed: usize,
    /// `.enc` files with no pending or active custody row.
    pub(crate) orphan_files_removed: usize,
    /// Open sessions closed because they expired or lost their consent.
    pub(crate) sessions_expired: usize,
    /// Restored tombstones whose key another (live) ledger still uses; they
    /// stay `key_shredded: false` and are shredded when this ledger starts.
    pub(crate) deferred: usize,
    /// Directory entries the sweeps refused to remove (reparse points or
    /// undeletable files); the rest of the sweep still ran.
    pub(crate) refused_entries: usize,
    /// Why closing stale sessions failed, if it did; shredding still ran.
    pub(crate) expire_error: Option<String>,
    /// Stale sessions that could not be closed this pass.
    pub(crate) sessions_failed: usize,
}

/// Voice key refs a ledger still needs: custody rows in `pending` or
/// `active`. A post-restore reconcile must not delete these from the shared
/// keyring while that ledger is still the one in use.
pub(crate) fn live_voice_key_refs(
    storage: &Storage,
) -> Result<std::collections::BTreeSet<String>, String> {
    let mut refs = std::collections::BTreeSet::new();
    if !voice_tables_present(storage) {
        return Ok(refs);
    }
    for purpose in VOICE_ASSET_PURPOSES {
        for custody in rows_of(
            storage,
            "meeting_private_assets",
            CUSTODY_COLUMNS,
            vec![eq("meeting_private_assets", "purpose", json!(purpose))],
        )? {
            if matches!(field(&custody, "state"), Some("pending" | "active")) {
                if let Some(key_ref) = field(&custody, "key_ref") {
                    refs.insert(key_ref.to_string());
                }
            }
        }
    }
    Ok(refs)
}

/// Startup reconciler. Runs whether or not the feature flag is on. Retries
/// every voice custody row in `pending` (an interrupted write) or
/// `destroy_pending`, finishes key shredding for restored tombstones
/// (`destroyed` with `key_shredded: false`), and removes leftover temp files.
pub(crate) fn reconcile_at_startup(
    storage: &Storage,
    voice_keys: &dyn VoiceKeyBackend,
) -> Result<ReconcileReport, String> {
    reconcile_with_protected(storage, voice_keys, &Default::default())
}

/// [`reconcile_at_startup`] that leaves alone any key in `protected`. The
/// restore flow runs it on the freshly restored ledger with the live
/// ledger's key refs protected.
pub(crate) fn reconcile_with_protected(
    storage: &Storage,
    voice_keys: &dyn VoiceKeyBackend,
    protected: &std::collections::BTreeSet<String>,
) -> Result<ReconcileReport, String> {
    let mut report = ReconcileReport::default();
    if !voice_tables_present(storage) {
        return Ok(report);
    }
    let now = Utc::now();
    match expire_stale_sessions(storage, voice_keys, None, now) {
        Ok(expired) => {
            report.sessions_expired = expired.enrollments_cancelled;
            report.sessions_failed = expired.sessions_failed;
        }
        // A stuck session must not stop the shredding below.
        // Only a stable error code is kept; raw storage text is never logged.
        Err(error) => {
            let is_code = !error.is_empty()
                && error
                    .bytes()
                    .all(|byte| byte.is_ascii_uppercase() || byte == b'_');
            report.expire_error = Some(if is_code {
                error
            } else {
                "VOICE_SESSION_EXPIRY_FAILED".to_string()
            });
        }
    }
    let data_root = canonical_data_root(storage)?;
    for purpose in VOICE_ASSET_PURPOSES {
        for custody in rows_of(
            storage,
            "meeting_private_assets",
            CUSTODY_COLUMNS,
            vec![eq("meeting_private_assets", "purpose", json!(purpose))],
        )? {
            let state = field(&custody, "state").unwrap_or_default();
            let tombstone_with_key = state == "destroyed"
                && custody
                    .get("retention_json")
                    .and_then(|retention| retention.get("key_shredded"))
                    .and_then(Value::as_bool)
                    == Some(false);
            if !(matches!(state, "pending" | "destroy_pending") || tombstone_with_key) {
                continue;
            }
            if field(&custody, "key_ref").is_some_and(|key_ref| protected.contains(key_ref)) {
                report.deferred += 1;
                continue;
            }
            match shred_custody(
                storage,
                voice_keys,
                &data_root,
                field(&custody, "id").unwrap_or_default(),
            ) {
                Ok(()) => report.shredded += 1,
                Err(_) => report.failed += 1,
            }
        }
    }
    // Only sweep a voice directory that exists; the reconciler never creates
    // one (a restored target or a ledger without voice data stays untouched).
    let voice_dir_exists =
        std::fs::symlink_metadata(data_root.join("meeting-assets").join("voice")).is_ok();
    if let Some(directory) = voice_dir_exists
        .then(|| open_voice_dir(&data_root).ok())
        .flatten()
    {
        let (removed, refused) = directory.sweep_temp_files();
        report.temp_files_removed = removed;
        report.refused_entries += refused;
        // Every write creates its pending custody row before its file, so a
        // `.enc` without a pending/active row is left over from a crash or a
        // failed delete and is never readable.
        let mut keep = std::collections::BTreeSet::new();
        for purpose in VOICE_ASSET_PURPOSES {
            for custody in rows_of(
                storage,
                "meeting_private_assets",
                CUSTODY_COLUMNS,
                vec![eq("meeting_private_assets", "purpose", json!(purpose))],
            )? {
                if matches!(field(&custody, "state"), Some("pending" | "active")) {
                    keep.insert(field(&custody, "id").unwrap_or_default().to_string());
                }
            }
        }
        let (removed, refused) = directory.sweep_orphan_files(&keep);
        report.orphan_files_removed = removed;
        report.refused_entries += refused;
    }
    Ok(report)
}

// ---------------------------------------------------------------------------
// Revoke, suspend, delete (T7)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VoiceRevokeRequest {
    #[serde(default)]
    pub(crate) lineage_id: Option<String>,
    #[serde(default)]
    pub(crate) consent_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VoiceLineageRef {
    pub(crate) lineage_id: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VoiceDeleteTarget {
    #[serde(default)]
    pub(crate) lineage_id: Option<String>,
    #[serde(default)]
    pub(crate) sample_id: Option<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(crate) struct VoiceDeleteCommitRequest {
    pub(crate) target: VoiceDeleteTarget,
    pub(crate) preview_token: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VoiceDeletePreview {
    pub(crate) consents: usize,
    pub(crate) enrollments: usize,
    pub(crate) samples: usize,
    pub(crate) profiles: usize,
    pub(crate) voice_match_links: usize,
    /// Commit must echo this; it changes whenever the affected set changes.
    pub(crate) preview_token: String,
}

fn lineage_rows(
    storage: &Storage,
    vault_id: &str,
    table: &str,
    columns: &[&str],
    lineage_id: &str,
) -> Result<Vec<serde_json::Map<String, Value>>, String> {
    rows_of(
        storage,
        table,
        columns,
        vec![
            eq(table, "vault_id", json!(vault_id)),
            eq(table, "lineage_id", json!(lineage_id)),
        ],
    )
}

fn lineage_links(
    storage: &Storage,
    vault_id: &str,
    lineage_id: &str,
) -> Result<Vec<serde_json::Map<String, Value>>, String> {
    let prefix = format!("{VOICE_MATCH_EVIDENCE_PREFIX}{lineage_id}:");
    Ok(rows_of(
        storage,
        "speaker_identity_links",
        LINK_COLUMNS,
        vec![
            eq("speaker_identity_links", "vault_id", json!(vault_id)),
            eq(
                "speaker_identity_links",
                "match_source",
                json!("voice_match"),
            ),
        ],
    )?
    .into_iter()
    .filter(|link| {
        field(link, "evidence_ciphertext_ref").is_some_and(|evidence| evidence.starts_with(&prefix))
    })
    .collect())
}

/// Revokes a whole lineage per contract `lifecycle.revoke`: every consent of
/// the lineage gets a revoked revision, open enrollment sessions are
/// cancelled, every live sample and template revision goes to
/// `destroy_pending` and is shredded, pending `voice_match` links become
/// `revoked`, and confirmed links keep the user's name but lose the voice
/// evidence reference. Manual links are never touched.
///
/// Given a `voice.match` / `voice.reuse` consent, or an enrollment consent
/// not bound to a lineage yet, just that consent is revoked.
pub(crate) fn revoke_inner(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    voice_keys: &dyn VoiceKeyBackend,
    request: &VoiceRevokeRequest,
    now: DateTime<Utc>,
) -> Result<VoiceLifecycleOutcome, String> {
    retry_on_conflict(|| revoke_once(storage, trusted, backend, voice_keys, request, now))
}

fn revoke_once(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    voice_keys: &dyn VoiceKeyBackend,
    request: &VoiceRevokeRequest,
    now: DateTime<Utc>,
) -> Result<VoiceLifecycleOutcome, String> {
    let attempt = begin_meeting_commit(
        storage,
        &format!("voice-revoke::{}", Uuid::new_v4()),
        &timestamp(now),
    )?;
    let (lineage_id, single_consent) = match (&request.lineage_id, &request.consent_id) {
        (Some(lineage), None) => {
            require_opaque_id(lineage)?;
            (Some(lineage.clone()), None)
        }
        (None, Some(consent_id)) => {
            require_opaque_id(consent_id)?;
            let consent = latest_consent(storage, &trusted.vault_id, consent_id)?
                .ok_or_else(|| VOICE_CONSENT_INVALID.to_string())?;
            // Only the enrollment consent stands for the lineage; revoking
            // a match or reuse consent revokes just that consent.
            match (
                field(&consent, "purpose"),
                field(&consent, "subject_profile_lineage_id"),
            ) {
                (Some("voice.enroll"), Some(lineage)) => (Some(lineage.to_string()), None),
                _ => (None, Some(consent)),
            }
        }
        _ => return Err(VOICE_REQUEST_INVALID.to_string()),
    };
    let mut outcome = VoiceLifecycleOutcome {
        lineage_id: lineage_id.clone(),
        ..Default::default()
    };
    let mut mutations = Vec::new();
    let stamp = timestamp(now);
    let revoke_consent = |consent: &serde_json::Map<String, Value>| {
        next_consent_revision(trusted, backend, consent, now, |next| {
            next.insert("state".into(), json!("revoked"));
            next.insert("revoked_at".into(), json!(stamp.clone()));
        })
    };
    if let Some(consent) = single_consent {
        if field(&consent, "state") == Some("active") {
            mutations.push(upsert("voice_consents", revoke_consent(&consent)?));
            outcome.consents_revoked = 1;
        }
        if !mutations.is_empty() {
            commit_voice(storage, attempt.expected_frontier, mutations).map_err(map_conflict)?;
        }
        return Ok(outcome);
    }
    let lineage_id = lineage_id.ok_or(VOICE_REQUEST_INVALID)?;
    let vault_id = trusted.vault_id.as_str();
    let consents = latest_consents(storage, vault_id)?
        .into_iter()
        .filter(|consent| field(consent, "subject_profile_lineage_id") == Some(lineage_id.as_str()))
        .collect::<Vec<_>>();
    let sessions = lineage_rows(
        storage,
        vault_id,
        "voice_enrollment_sessions",
        SESSION_COLUMNS,
        &lineage_id,
    )?;
    let samples = lineage_rows(
        storage,
        vault_id,
        "voice_identity_samples",
        SAMPLE_COLUMNS,
        &lineage_id,
    )?;
    let profiles = lineage_rows(
        storage,
        vault_id,
        "voice_identity_profiles",
        PROFILE_COLUMNS,
        &lineage_id,
    )?;
    if consents.is_empty() && sessions.is_empty() && samples.is_empty() && profiles.is_empty() {
        return Err(VOICE_LINEAGE_NOT_FOUND.to_string());
    }
    for consent in &consents {
        if field(consent, "state") == Some("active") {
            mutations.push(upsert("voice_consents", revoke_consent(consent)?));
            outcome.consents_revoked += 1;
        }
    }
    for session in &sessions {
        if OPEN_SESSION_STATES.contains(&field(session, "state").unwrap_or_default()) {
            mutations.push(upsert(
                "voice_enrollment_sessions",
                with_session_state(session, "cancelled", now),
            ));
            outcome.enrollments_cancelled += 1;
        }
        outcome
            .enrollment_ids
            .push(field(session, "id").unwrap_or_default().to_string());
    }
    let mut custody_ids = Vec::new();
    for sample in &samples {
        match field(sample, "state").unwrap_or_default() {
            state if LIVE_SAMPLE_STATES.contains(&state) => {
                custody_ids.extend(retire_sample_mutations(
                    storage,
                    sample,
                    now,
                    &mut mutations,
                )?);
                outcome.samples_destroyed += 1;
            }
            "destroy_pending" => {
                for custody in custody_for_entity(
                    storage,
                    SAMPLE_PURPOSE,
                    field(sample, "id").unwrap_or_default(),
                )? {
                    custody_ids.push(field(&custody, "id").unwrap_or_default().to_string());
                }
            }
            _ => {}
        }
    }
    for profile in &profiles {
        let state = field(profile, "state").unwrap_or_default();
        if LIVE_PROFILE_STATES.contains(&state) {
            let mut next = profile.clone();
            next.insert("state".into(), json!("revoked"));
            next.insert("updated_at".into(), json!(stamp));
            mutations.push(upsert("voice_identity_profiles", Value::Object(next)));
            outcome.profiles_revoked += 1;
        }
        if state != "destroyed" {
            for custody in custody_for_entity(
                storage,
                TEMPLATE_PURPOSE,
                field(profile, "id").unwrap_or_default(),
            )? {
                match field(&custody, "state") {
                    Some("active" | "pending") => {
                        mutations.push(upsert(
                            "meeting_private_assets",
                            with_state(&custody, "destroy_pending", now),
                        ));
                        custody_ids.push(field(&custody, "id").unwrap_or_default().to_string());
                    }
                    Some("destroy_pending") => {
                        custody_ids.push(field(&custody, "id").unwrap_or_default().to_string());
                    }
                    _ => {}
                }
            }
        }
    }
    for link in lineage_links(storage, vault_id, &lineage_id)? {
        let mut next = link.clone();
        match field(&link, "status") {
            Some("pending_review") => {
                // A proposal carries no user decision: it is revoked and its
                // voice-derived person ref and evidence are dropped.
                for column in [
                    "person_ref_ciphertext_ref",
                    "person_ref_ciphertext_sha256",
                    "person_ref_ciphertext_json",
                    "person_ref_key_ref",
                    "evidence_ciphertext_ref",
                    "evidence_ciphertext_sha256",
                    "match_score",
                ] {
                    next.insert(column.into(), Value::Null);
                }
                next.insert("status".into(), json!("revoked"));
                next.insert("revoked_at".into(), json!(stamp));
                next.insert("revision".into(), json!(field_i64(&link, "revision") + 1));
                next.insert(
                    "expected_revision".into(),
                    json!(field_i64(&link, "revision")),
                );
                next.insert("updated_at".into(), json!(stamp));
                mutations.push(upsert("speaker_identity_links", Value::Object(next)));
                outcome.links_revoked += 1;
            }
            Some("confirmed") => {
                // The user's decision and sealed name stay exactly as they
                // are (same revision, so the name still opens); only the
                // voice evidence reference is removed.
                next.insert("evidence_ciphertext_ref".into(), Value::Null);
                next.insert("evidence_ciphertext_sha256".into(), Value::Null);
                next.insert("updated_at".into(), json!(stamp));
                mutations.push(upsert("speaker_identity_links", Value::Object(next)));
                outcome.links_evidence_cleared += 1;
            }
            _ => {}
        }
    }
    if !mutations.is_empty() {
        commit_voice(storage, attempt.expected_frontier, mutations).map_err(map_conflict)?;
    }
    let data_root = canonical_data_root(storage)?;
    for custody_id in custody_ids {
        if shred_custody(storage, voice_keys, &data_root, &custody_id).is_err() {
            outcome.shred_failed += 1;
        }
    }
    Ok(outcome)
}

/// Pauses the current profile revision of a lineage (`suspended(user_paused)`).
pub(crate) fn suspend_inner(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    request: &VoiceLineageRef,
    now: DateTime<Utc>,
) -> Result<VoiceLifecycleOutcome, String> {
    retry_on_conflict(|| suspend_once(storage, trusted, request, now))
}

fn suspend_once(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    request: &VoiceLineageRef,
    now: DateTime<Utc>,
) -> Result<VoiceLifecycleOutcome, String> {
    require_opaque_id(&request.lineage_id)?;
    let attempt = begin_meeting_commit(
        storage,
        &format!("voice-suspend::{}", Uuid::new_v4()),
        &timestamp(now),
    )?;
    let active = lineage_rows(
        storage,
        &trusted.vault_id,
        "voice_identity_profiles",
        PROFILE_COLUMNS,
        &request.lineage_id,
    )?
    .into_iter()
    .filter(|profile| field(profile, "state") == Some("active"))
    .collect::<Vec<_>>();
    if active.is_empty() {
        return Err(VOICE_PROFILE_NOT_FOUND.to_string());
    }
    let mutations = active
        .iter()
        .map(|profile| {
            let mut next = profile.clone();
            next.insert("state".into(), json!("suspended"));
            next.insert("suspended_reason".into(), json!("user_paused"));
            next.insert("updated_at".into(), json!(timestamp(now)));
            upsert("voice_identity_profiles", Value::Object(next))
        })
        .collect();
    commit_voice(storage, attempt.expected_frontier, mutations).map_err(map_conflict)?;
    Ok(VoiceLifecycleOutcome {
        lineage_id: Some(request.lineage_id.clone()),
        profiles_suspended: active.len(),
        ..Default::default()
    })
}

fn validate_delete_target(target: &VoiceDeleteTarget) -> Result<(), String> {
    match (&target.lineage_id, &target.sample_id) {
        (Some(lineage), None) => require_opaque_id(lineage),
        (None, Some(sample)) => require_opaque_id(sample),
        _ => Err(VOICE_REQUEST_INVALID.to_string()),
    }
}

fn load_sample(
    storage: &Storage,
    vault_id: &str,
    sample_id: &str,
) -> Result<serde_json::Map<String, Value>, String> {
    rows_of(
        storage,
        "voice_identity_samples",
        SAMPLE_COLUMNS,
        vec![
            eq("voice_identity_samples", "id", json!(sample_id)),
            eq("voice_identity_samples", "vault_id", json!(vault_id)),
        ],
    )?
    .into_iter()
    .next()
    .ok_or_else(|| VOICE_SAMPLE_NOT_FOUND.to_string())
}

/// What a delete would touch, with a token bound to the exact row set.
pub(crate) fn delete_preview_inner(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    target: &VoiceDeleteTarget,
) -> Result<VoiceDeletePreview, String> {
    validate_delete_target(target)?;
    let vault_id = trusted.vault_id.as_str();
    let mut digest = Sha256::new();
    let mut touch = |table: &str, row: &serde_json::Map<String, Value>| {
        digest.update(table.as_bytes());
        digest.update(field(row, "id").unwrap_or_default().as_bytes());
        digest.update(
            field(row, "state")
                .or(field(row, "status"))
                .unwrap_or_default()
                .as_bytes(),
        );
        digest.update(field_i64(row, "revision").to_le_bytes());
        digest.update(field_i64(row, "consent_revision").to_le_bytes());
    };
    let preview = if let Some(sample_id) = target.sample_id.as_deref() {
        let sample = load_sample(storage, vault_id, sample_id)?;
        touch("sample", &sample);
        VoiceDeletePreview {
            consents: 0,
            enrollments: 0,
            samples: usize::from(
                LIVE_SAMPLE_STATES.contains(&field(&sample, "state").unwrap_or_default()),
            ),
            profiles: 0,
            voice_match_links: 0,
            preview_token: String::new(),
        }
    } else {
        let lineage_id = target.lineage_id.as_deref().unwrap_or_default();
        let consents = latest_consents(storage, vault_id)?
            .into_iter()
            .filter(|consent| field(consent, "subject_profile_lineage_id") == Some(lineage_id))
            .collect::<Vec<_>>();
        let sessions = lineage_rows(
            storage,
            vault_id,
            "voice_enrollment_sessions",
            SESSION_COLUMNS,
            lineage_id,
        )?;
        let samples = lineage_rows(
            storage,
            vault_id,
            "voice_identity_samples",
            SAMPLE_COLUMNS,
            lineage_id,
        )?;
        let profiles = lineage_rows(
            storage,
            vault_id,
            "voice_identity_profiles",
            PROFILE_COLUMNS,
            lineage_id,
        )?;
        let links = lineage_links(storage, vault_id, lineage_id)?;
        if consents.is_empty() && sessions.is_empty() && samples.is_empty() && profiles.is_empty() {
            return Err(VOICE_LINEAGE_NOT_FOUND.to_string());
        }
        for (table, rows) in [
            ("consent", &consents),
            ("session", &sessions),
            ("sample", &samples),
            ("profile", &profiles),
            ("link", &links),
        ] {
            let mut sorted = rows.iter().collect::<Vec<_>>();
            sorted.sort_by_key(|row| field(row, "id").unwrap_or_default().to_string());
            for row in sorted {
                touch(table, row);
            }
        }
        VoiceDeletePreview {
            consents: consents
                .iter()
                .filter(|consent| field(consent, "state") == Some("active"))
                .count(),
            enrollments: sessions
                .iter()
                .filter(|session| {
                    OPEN_SESSION_STATES.contains(&field(session, "state").unwrap_or_default())
                })
                .count(),
            samples: samples
                .iter()
                .filter(|sample| {
                    LIVE_SAMPLE_STATES.contains(&field(sample, "state").unwrap_or_default())
                })
                .count(),
            profiles: profiles
                .iter()
                .filter(|profile| {
                    LIVE_PROFILE_STATES.contains(&field(profile, "state").unwrap_or_default())
                })
                .count(),
            voice_match_links: links.len(),
            preview_token: String::new(),
        }
    };
    Ok(VoiceDeletePreview {
        preview_token: format!("{:x}", digest.finalize())[..32].to_string(),
        ..preview
    })
}

/// Deletes what [`delete_preview_inner`] described, if nothing changed in
/// between. A lineage delete is the full revoke cascade. A sample delete
/// shreds that sample and every live template revision built from the
/// lineage's samples; see [`delete_sample_once`].
pub(crate) fn delete_commit_inner(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    voice_keys: &dyn VoiceKeyBackend,
    request: &VoiceDeleteCommitRequest,
    now: DateTime<Utc>,
) -> Result<VoiceLifecycleOutcome, String> {
    let preview = delete_preview_inner(storage, trusted, &request.target)?;
    if preview.preview_token != request.preview_token {
        return Err(VOICE_DELETE_PREVIEW_STALE.to_string());
    }
    if let Some(lineage_id) = request.target.lineage_id.as_deref() {
        return revoke_inner(
            storage,
            trusted,
            backend,
            voice_keys,
            &VoiceRevokeRequest {
                lineage_id: Some(lineage_id.to_string()),
                consent_id: None,
            },
            now,
        );
    }
    let sample_id = request
        .target
        .sample_id
        .as_deref()
        .ok_or(VOICE_REQUEST_INVALID)?;
    retry_on_conflict(|| delete_sample_once(storage, trusted, voice_keys, sample_id, now))
}

/// Deletes one sample. Every live template revision of its lineage still
/// carries that sample's embedding, so each one is shredded with its
/// custody: older revisions go to `destroy_pending` -> `destroyed`, and the
/// newest stays as the lineage's `suspended(needs_reenrollment)` record with
/// its template destroyed. P3b may instead rebuild a new revision from the
/// remaining samples.
fn delete_sample_once(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    voice_keys: &dyn VoiceKeyBackend,
    sample_id: &str,
    now: DateTime<Utc>,
) -> Result<VoiceLifecycleOutcome, String> {
    let attempt = begin_meeting_commit(
        storage,
        &format!("voice-sample-delete::{}", Uuid::new_v4()),
        &timestamp(now),
    )?;
    let sample = load_sample(storage, &trusted.vault_id, sample_id)?;
    let lineage_id = field(&sample, "lineage_id").unwrap_or_default().to_string();
    let mut outcome = VoiceLifecycleOutcome {
        lineage_id: Some(lineage_id.clone()),
        ..Default::default()
    };
    let mut mutations = Vec::new();
    let mut custody_ids = Vec::new();
    match field(&sample, "state").unwrap_or_default() {
        state if LIVE_SAMPLE_STATES.contains(&state) => {
            custody_ids = retire_sample_mutations(storage, &sample, now, &mut mutations)?;
            outcome.samples_destroyed = 1;
        }
        "destroy_pending" => {
            for custody in custody_for_entity(storage, SAMPLE_PURPOSE, sample_id)? {
                custody_ids.push(field(&custody, "id").unwrap_or_default().to_string());
            }
        }
        _ => {}
    }
    if !mutations.is_empty() {
        let live = lineage_rows(
            storage,
            &trusted.vault_id,
            "voice_identity_profiles",
            PROFILE_COLUMNS,
            &lineage_id,
        )?
        .into_iter()
        .filter(|profile| {
            LIVE_PROFILE_STATES.contains(&field(profile, "state").unwrap_or_default())
        })
        .collect::<Vec<_>>();
        let newest = live
            .iter()
            .map(|profile| field_i64(profile, "profile_revision"))
            .max();
        for profile in &live {
            let mut next = profile.clone();
            if Some(field_i64(profile, "profile_revision")) == newest {
                next.insert("state".into(), json!("suspended"));
                next.insert("suspended_reason".into(), json!("needs_reenrollment"));
                outcome.profiles_suspended += 1;
            } else {
                next.insert("state".into(), json!("destroy_pending"));
            }
            next.insert("updated_at".into(), json!(timestamp(now)));
            mutations.push(upsert("voice_identity_profiles", Value::Object(next)));
            for custody in custody_for_entity(
                storage,
                TEMPLATE_PURPOSE,
                field(profile, "id").unwrap_or_default(),
            )? {
                match field(&custody, "state") {
                    Some("active" | "pending") => {
                        mutations.push(upsert(
                            "meeting_private_assets",
                            with_state(&custody, "destroy_pending", now),
                        ));
                        custody_ids.push(field(&custody, "id").unwrap_or_default().to_string());
                    }
                    Some("destroy_pending") => {
                        custody_ids.push(field(&custody, "id").unwrap_or_default().to_string());
                    }
                    _ => {}
                }
            }
        }
        commit_voice(storage, attempt.expected_frontier, mutations)?;
    }
    let data_root = canonical_data_root(storage)?;
    for custody_id in custody_ids {
        if shred_custody(storage, voice_keys, &data_root, &custody_id).is_err() {
            outcome.shred_failed += 1;
        }
    }
    Ok(outcome)
}

/// Revokes every voice lineage of a People profile before the person is
/// archived or deleted (contract `lifecycle.delete_person`). Lineages are
/// found through the consents whose sealed subject is this profile; an
/// enrollment consent not yet bound to a lineage is revoked on its own.
pub(crate) fn revoke_person_voice(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    backend: &dyn IdentityKeyBackend,
    voice_keys: &dyn VoiceKeyBackend,
    profile_id: &str,
    now: DateTime<Utc>,
) -> Result<VoiceLifecycleOutcome, String> {
    let mut total = VoiceLifecycleOutcome::default();
    if !voice_tables_present(storage) {
        return Ok(total);
    }
    // Read every consent first and change nothing until the whole picture is
    // known. A key problem (missing key, keystore error, or any failed
    // authentication) fails closed; only a structurally malformed envelope
    // or payload counts as corruption.
    let mut readable_subjects =
        std::collections::BTreeMap::<String, std::collections::BTreeSet<String>>::new();
    let mut corrupt_lineages = std::collections::BTreeSet::<String>::new();
    let mut corrupt_singles = Vec::new();
    let mut lineages = std::collections::BTreeSet::new();
    let mut single = Vec::new();
    for consent in latest_consents(storage, &trusted.vault_id)? {
        let lineage = field(&consent, "subject_profile_lineage_id").map(str::to_owned);
        let consent_id = field(&consent, "consent_id")
            .unwrap_or_default()
            .to_string();
        let active = field(&consent, "state") == Some("active");
        let corrupt = match read_consent_subject(trusted, backend, &consent)? {
            SubjectRead::Readable(subject) => {
                match lineage {
                    Some(lineage) => {
                        readable_subjects
                            .entry(lineage)
                            .or_default()
                            .insert(subject);
                    }
                    None if subject == profile_id && active => single.push(consent_id),
                    None => {}
                }
                continue;
            }
            SubjectRead::Malformed => true,
            // A wrong key (e.g. a fresh key minted under the same vault ref
            // after a restore on a new machine) and a tampered row look the
            // same. Never guess: fail closed before any write.
            SubjectRead::AuthFailed => {
                return Err(VOICE_REVOKE_SUSPECTED_KEY_PROBLEM.to_string());
            }
        };
        if corrupt {
            match lineage {
                // Attributed below, through the lineage's other consents.
                Some(lineage) => {
                    corrupt_lineages.insert(lineage);
                }
                // An unbound damaged consent can only ever be revoked.
                None if active => corrupt_singles.push(consent_id),
                None => {}
            }
        }
    }
    for (lineage, subjects) in &readable_subjects {
        if subjects.contains(profile_id) {
            lineages.insert(lineage.clone());
        }
    }
    // A damaged consent never condemns a lineage that another consent still
    // attributes. Only a lineage with no readable consent at all, which still
    // holds live data, is revoked: that data can never pass the consent gate
    // again, so keeping it would hold biometric data with no readable consent.
    let mut over_revoke = Vec::new();
    for lineage in corrupt_lineages {
        if readable_subjects.contains_key(&lineage) || lineages.contains(&lineage) {
            continue;
        }
        if lineage_holds_live_data(storage, &trusted.vault_id, &lineage)? {
            over_revoke.push(lineage);
        }
    }
    // Safety valve: more than one over-revoke target of any kind (lineage or
    // unbound consent) in one call points to a systemic key or storage
    // problem, not isolated corruption. Nothing has been written yet.
    if over_revoke.len() + corrupt_singles.len() > 1 {
        return Err(VOICE_REVOKE_SUSPECTED_KEY_PROBLEM.to_string());
    }
    let undecryptable = over_revoke.len() + corrupt_singles.len();
    lineages.extend(over_revoke);
    single.extend(corrupt_singles);
    let requests = lineages
        .into_iter()
        .map(|lineage| VoiceRevokeRequest {
            lineage_id: Some(lineage),
            consent_id: None,
        })
        .chain(single.into_iter().map(|consent| VoiceRevokeRequest {
            lineage_id: None,
            consent_id: Some(consent),
        }));
    for request in requests {
        let outcome = revoke_inner(storage, trusted, backend, voice_keys, &request, now)?;
        total.consents_revoked += outcome.consents_revoked;
        total.enrollments_cancelled += outcome.enrollments_cancelled;
        total.samples_destroyed += outcome.samples_destroyed;
        total.profiles_revoked += outcome.profiles_revoked;
        total.links_revoked += outcome.links_revoked;
        total.links_evidence_cleared += outcome.links_evidence_cleared;
        total.shred_failed += outcome.shred_failed;
        total.enrollment_ids.extend(outcome.enrollment_ids);
    }
    total.undecryptable_consents_revoked = undecryptable;
    Ok(total)
}

/// What the People archive command returns, so the UI can say when voice
/// data was revoked without a readable consent.
#[derive(Clone, Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PersonArchiveVoiceResult {
    pub(crate) voice_consents_revoked: usize,
    pub(crate) voice_samples_destroyed: usize,
    pub(crate) undecryptable_consents_revoked: usize,
}

impl From<&VoiceLifecycleOutcome> for PersonArchiveVoiceResult {
    fn from(outcome: &VoiceLifecycleOutcome) -> Self {
        Self {
            voice_consents_revoked: outcome.consents_revoked,
            voice_samples_destroyed: outcome.samples_destroyed,
            undecryptable_consents_revoked: outcome.undecryptable_consents_revoked,
        }
    }
}

/// Whether a lineage still holds anything a revoke would act on: an open
/// session, a pending or confirmed voice_match link with its evidence, a
/// sample or profile revision not yet destroyed, or a custody row of those
/// not yet destroyed.
fn lineage_holds_live_data(
    storage: &Storage,
    vault_id: &str,
    lineage_id: &str,
) -> Result<bool, String> {
    if lineage_rows(
        storage,
        vault_id,
        "voice_enrollment_sessions",
        SESSION_COLUMNS,
        lineage_id,
    )?
    .iter()
    .any(|session| OPEN_SESSION_STATES.contains(&field(session, "state").unwrap_or_default()))
    {
        return Ok(true);
    }
    // Voice-derived links still carrying this lineage's evidence.
    if lineage_links(storage, vault_id, lineage_id)?
        .iter()
        .any(|link| matches!(field(link, "status"), Some("pending_review" | "confirmed")))
    {
        return Ok(true);
    }
    for (table, columns, purpose) in [
        ("voice_identity_samples", SAMPLE_COLUMNS, SAMPLE_PURPOSE),
        ("voice_identity_profiles", PROFILE_COLUMNS, TEMPLATE_PURPOSE),
    ] {
        for row in lineage_rows(storage, vault_id, table, columns, lineage_id)? {
            if !matches!(field(&row, "state"), Some("destroyed" | "revoked")) {
                return Ok(true);
            }
            let entity = field(&row, "id").unwrap_or_default();
            if custody_for_entity(storage, purpose, entity)?
                .iter()
                .any(|custody| field(custody, "state") != Some("destroyed"))
            {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

// ---------------------------------------------------------------------------
// Status (T10)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VoiceIdentityStatus {
    pub(crate) feature_enabled: bool,
    pub(crate) platform_supported: bool,
    pub(crate) consents_active: usize,
    pub(crate) enrollments_open: usize,
    pub(crate) profiles_active: usize,
    pub(crate) profiles_suspended: usize,
    pub(crate) shred_pending: usize,
}

pub(crate) fn status_inner(
    storage: &Storage,
    trusted: &TrustedIdentityContext,
    feature_enabled: bool,
    now: DateTime<Utc>,
) -> Result<VoiceIdentityStatus, String> {
    let vault_id = trusted.vault_id.as_str();
    let by_vault = |table: &str, columns: &[&str]| {
        rows_of(
            storage,
            table,
            columns,
            vec![eq(table, "vault_id", json!(vault_id))],
        )
    };
    let profiles = by_vault("voice_identity_profiles", PROFILE_COLUMNS)?;
    let sessions = by_vault("voice_enrollment_sessions", SESSION_COLUMNS)?;
    let mut shred_pending = 0;
    for purpose in VOICE_ASSET_PURPOSES {
        shred_pending += rows_of(
            storage,
            "meeting_private_assets",
            CUSTODY_COLUMNS,
            vec![
                eq("meeting_private_assets", "vault_id", json!(vault_id)),
                eq("meeting_private_assets", "purpose", json!(purpose)),
                eq("meeting_private_assets", "state", json!("destroy_pending")),
            ],
        )?
        .len();
    }
    Ok(VoiceIdentityStatus {
        feature_enabled,
        platform_supported: platform_supported(),
        consents_active: latest_consents(storage, vault_id)?
            .iter()
            .filter(|consent| effective_consent_state(consent, now) == "active")
            .count(),
        enrollments_open: sessions
            .iter()
            .filter(|session| {
                OPEN_SESSION_STATES.contains(&field(session, "state").unwrap_or_default())
                    && field(session, "expires_at")
                        .and_then(parse_time)
                        .is_some_and(|expires_at| expires_at > now)
            })
            .count(),
        profiles_active: profiles
            .iter()
            .filter(|profile| field(profile, "state") == Some("active"))
            .count(),
        profiles_suspended: profiles
            .iter()
            .filter(|profile| field(profile, "state") == Some("suspended"))
            .count(),
        shred_pending,
    })
}

// ---------------------------------------------------------------------------
// Restore rules (T9)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct RestoreReport {
    pub(crate) custody_tombstoned: usize,
    pub(crate) samples_destroyed: usize,
    pub(crate) profiles_suspended: usize,
    pub(crate) consents_suspended: usize,
    pub(crate) enrollments_cancelled: usize,
    pub(crate) roster_match_disabled: usize,
}

/// Applies contract `backup.restore` to a freshly restored ledger. No key or
/// file is read or restored; the rules only rewrite rows:
///
/// * voice custody rows become `destroyed` tombstones with
///   `key_shredded: false`, so the reconciler shreds any same-host keyring
///   entry instead of ever reusing it;
/// * live samples become `destroyed` (their files never travel);
/// * every profile becomes `suspended(needs_reenrollment)` unless it is
///   `revoked` or `destroyed`; a retired `destroy_pending` revision becomes
///   `destroyed`; restore never moves a profile out of `revoked`;
/// * every consent row is `restored_suspended = true` and stops counting as
///   active, so re-enrollment needs a fresh `voice.enroll` consent;
/// * open enrollment sessions are cancelled (their samples are gone);
/// * every `recording_participants.match_enabled` is reset to `false`.
pub(crate) fn apply_restore_rules(storage: &Storage) -> Result<RestoreReport, String> {
    let mut report = RestoreReport::default();
    let now = Utc::now();
    let stamp = timestamp(now);
    let mut mutations = Vec::new();
    let roster = if table_present(storage, "recording_participants") {
        rows_of(storage, "recording_participants", ROSTER_COLUMNS, vec![])?
    } else {
        Vec::new()
    };
    for row in roster {
        if row.get("match_enabled").and_then(Value::as_bool) != Some(false) {
            let mut next = row.clone();
            next.insert("match_enabled".into(), json!(false));
            next.insert("updated_at".into(), json!(stamp));
            mutations.push(upsert("recording_participants", Value::Object(next)));
            report.roster_match_disabled += 1;
        }
    }
    if voice_tables_present(storage) {
        for purpose in VOICE_ASSET_PURPOSES {
            for custody in rows_of(
                storage,
                "meeting_private_assets",
                CUSTODY_COLUMNS,
                vec![eq("meeting_private_assets", "purpose", json!(purpose))],
            )? {
                let shredded = custody
                    .get("retention_json")
                    .and_then(|retention| retention.get("key_shredded"))
                    .and_then(Value::as_bool)
                    == Some(true);
                if field(&custody, "state") == Some("destroyed") && shredded {
                    continue;
                }
                let mut next = custody.clone();
                next.insert("state".into(), json!("destroyed"));
                next.insert(
                    "retention_json".into(),
                    json!({ "key_shredded": false, "restored_tombstone": true }),
                );
                next.insert("updated_at".into(), json!(stamp));
                mutations.push(upsert("meeting_private_assets", Value::Object(next)));
                report.custody_tombstoned += 1;
            }
        }
        for sample in rows_of(storage, "voice_identity_samples", SAMPLE_COLUMNS, vec![])? {
            if field(&sample, "state") != Some("destroyed") {
                mutations.push(upsert(
                    "voice_identity_samples",
                    with_state(&sample, "destroyed", now),
                ));
                report.samples_destroyed += 1;
            }
        }
        for profile in rows_of(storage, "voice_identity_profiles", PROFILE_COLUMNS, vec![])? {
            let mut next = profile.clone();
            match field(&profile, "state").unwrap_or_default() {
                "revoked" | "destroyed" => continue,
                "destroy_pending" => {
                    next.insert("state".into(), json!("destroyed"));
                }
                _ => {
                    next.insert("state".into(), json!("suspended"));
                    next.insert("suspended_reason".into(), json!("needs_reenrollment"));
                    report.profiles_suspended += 1;
                }
            }
            next.insert("updated_at".into(), json!(stamp));
            mutations.push(upsert("voice_identity_profiles", Value::Object(next)));
        }
        for consent in rows_of(storage, "voice_consents", CONSENT_COLUMNS, vec![])? {
            if consent.get("restored_suspended").and_then(Value::as_bool) != Some(true) {
                let mut next = consent.clone();
                next.insert("restored_suspended".into(), json!(true));
                next.insert("updated_at".into(), json!(stamp));
                mutations.push(upsert("voice_consents", Value::Object(next)));
                report.consents_suspended += 1;
            }
        }
        for session in rows_of(
            storage,
            "voice_enrollment_sessions",
            SESSION_COLUMNS,
            vec![],
        )? {
            if OPEN_SESSION_STATES.contains(&field(&session, "state").unwrap_or_default()) {
                mutations.push(upsert(
                    "voice_enrollment_sessions",
                    with_session_state(&session, "cancelled", now),
                ));
                report.enrollments_cancelled += 1;
            }
        }
    }
    for chunk in mutations.chunks(500) {
        commit_rows(storage, chunk.to_vec())?;
    }
    Ok(report)
}

#[cfg(test)]
#[path = "voice_identity_tests.rs"]
mod tests;
