//! Backup job boundary: Genesis full export → encrypt → bounded filesystem
//! write, plus clean-target restore with post-restore verification.
//!
//! GenesisBlockDB is the only export/restore authority; this module never
//! opens a Genesis projection directly. Every response DTO carries only
//! non-secret fields, and every failure keeps the previous verified archive
//! and the current local Genesis state untouched.

use crate::backup_archive::{self, ArchiveError};
use crate::backup_payload::{self, AudioInventory, AudioRestoreSummary, AudioRole, PayloadError};
use crate::filesystem_backup::{
    self, FilesystemArchiveRecord, FilesystemBackupError, FilesystemBackupState, FilesystemRoot,
};
use genesis_block_native::{BackupExportRequest, BackupRestoreRequest, Storage};
use serde::Serialize;
use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
#[cfg(test)]
use std::time::Instant;
use tauri_plugin_dialog::DialogExt;
use thiserror::Error;
#[cfg(test)]
use uuid::Uuid;
use zeroize::Zeroizing;

const RESTORE_TARGET_PREFIX: &str = "restore-";
#[cfg(test)]
const RESTORE_INTENT_TTL: Duration = Duration::from_secs(5 * 60);

#[derive(Debug, Error, PartialEq, Eq)]
pub(crate) enum BackupJobError {
    #[error("backup root is unavailable")]
    RootUnavailable,
    #[error("another backup or restore job is already running")]
    JobAlreadyRunning,
    #[error("recovery phrase is invalid")]
    InvalidRecoveryPhrase,
    #[error("genesis export failed")]
    ExportFailed,
    #[error("archive encryption failed")]
    EncryptionFailed,
    #[error("archive authentication failed")]
    AuthenticationFailed,
    #[error("archive write failed: {0}")]
    WriteFailed(FilesystemBackupError),
    #[error("archive is unavailable: {0}")]
    ArchiveUnavailable(FilesystemBackupError),
    #[error("restore target parent is unavailable")]
    RestoreParentUnavailable,
    #[error("restore target already exists")]
    RestoreTargetExists,
    #[error("genesis restore failed")]
    RestoreFailed,
    #[error("post-restore verification failed")]
    VerificationFailed,
    #[error("backup staging failed")]
    StagingFailed,
    #[error("audio inventory could not be read from Genesis: {0}")]
    AudioInventoryFailed(String),
    #[error("backup payload failed: {0}")]
    PayloadFailed(PayloadError),
    #[error("private meeting assets could not be backed up: {0}")]
    PrivateAssetInventoryFailed(String),
    #[error("audio could not be restored into the target: {0}")]
    AudioRestoreFailed(PayloadError),
    #[error("private meeting assets could not be restored into the target: {0}")]
    PrivateAssetRestoreFailed(PayloadError),
    #[error("restored private meeting asset metadata could not be verified: {0}")]
    PrivateAssetVerificationFailed(String),
}

/// Guard that serializes backup/restore jobs and always releases the flag.
pub(crate) struct JobGuard(Arc<AtomicBool>);

impl JobGuard {
    pub(crate) fn acquire(flag: &Arc<AtomicBool>) -> Result<Self, BackupJobError> {
        if flag
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return Err(BackupJobError::JobAlreadyRunning);
        }
        Ok(Self(Arc::clone(flag)))
    }
}

impl Drop for JobGuard {
    fn drop(&mut self) {
        self.0.store(false, Ordering::Release);
    }
}

#[derive(Default)]
pub(crate) struct BackupJobState {
    restore_parent: Arc<Mutex<Option<PathBuf>>>,
    job_running: Arc<AtomicBool>,
    #[cfg(test)]
    restore_intent: Arc<Mutex<Option<RestoreIntent>>>,
}

#[cfg(test)]
struct RestoreIntent {
    id: String,
    archive_id: String,
    target_id: String,
    target: PathBuf,
    expires_at: Instant,
}

impl BackupJobState {
    pub(crate) fn restore_parent(&self) -> Option<PathBuf> {
        self.restore_parent
            .lock()
            .ok()
            .and_then(|parent| parent.clone())
    }
}

#[cfg(test)]
impl BackupJobState {
    pub(crate) fn issue_restore_intent(&self, archive_id: &str) -> Result<String, String> {
        let target = self
            .restore_parent()
            .ok_or_else(|| "restore_target_unavailable".to_owned())?;
        let target_id = sha256_hex(target.to_string_lossy().as_bytes());
        let intent = RestoreIntent {
            id: Uuid::new_v4().to_string(),
            archive_id: archive_id.to_owned(),
            target_id,
            target,
            expires_at: Instant::now() + RESTORE_INTENT_TTL,
        };
        let id = intent.id.clone();
        self.restore_intent
            .lock()
            .map_err(|_| "restore_intent_unavailable".to_owned())?
            .replace(intent);
        Ok(id)
    }

    /// Consume the native archive/target-bound intent once in the test contract.
    pub(crate) fn consume_restore_intent(
        &self,
        intent_id: &str,
        archive_id: &str,
    ) -> Result<PathBuf, String> {
        let target = self
            .restore_parent()
            .ok_or_else(|| "restore_target_unavailable".to_owned())?;
        let target_id = sha256_hex(target.to_string_lossy().as_bytes());
        let mut guard = self
            .restore_intent
            .lock()
            .map_err(|_| "restore_intent_unavailable".to_owned())?;
        let valid = guard.as_ref().is_some_and(|intent| {
            intent.id == intent_id
                && intent.archive_id == archive_id
                && intent.target_id == target_id
                && Instant::now() < intent.expires_at
        });
        if !valid {
            return Err("restore_intent_invalid".to_owned());
        }
        let target = guard
            .as_ref()
            .map(|intent| intent.target.clone())
            .ok_or_else(|| "restore_intent_invalid".to_owned())?;
        *guard = None;
        Ok(target)
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum BackupTerminalState {
    Unavailable,
    NoVerifiedArchive,
    Verified,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupStatus {
    terminal_state: BackupTerminalState,
    archive: Option<FilesystemArchiveRecord>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum RestoreParentTerminalState {
    Unavailable,
    Selected,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RestoreParentStatus {
    terminal_state: RestoreParentTerminalState,
    selected_target_id: Option<String>,
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RestoreResult {
    archive_id: String,
    restored_bundle_sha256: String,
    /// What the restore actually put on disk beside the ledger. A caller that
    /// only reads `terminal_state` would present an audio-less restore as a
    /// whole project.
    audio: AudioRestoreSummary,
    private_meeting_assets: Option<PrivateMeetingAssetsRestoreSummary>,
    terminal_state: String,
}

/// What one completed backup wrote, including how much source audio it
/// carried.
///
/// The archive record alone cannot answer "is my audio in here?", and a UI
/// that only shows the record would let a database-only archive read as a
/// complete project backup. The audio summary travels with it so every
/// surface reports the same truth.
#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct BackupRunReport {
    pub(crate) record: FilesystemArchiveRecord,
    pub(crate) audio: AudioBackupSummary,
    pub(crate) private_meeting_assets: PrivateMeetingAssetsBackupSummary,
}

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PrivateMeetingAssetsBackupSummary {
    pub(crate) encrypted_asset_count: usize,
    pub(crate) recovery_package_created: bool,
    /// Active voice custody rows left out of the archive (contract
    /// `voice-identity-v1` `backup.default`): voice keys and files are never
    /// backed up, so a new machine needs fresh enrollment.
    pub(crate) excluded_voice_assets: usize,
}

use crate::backup_payload::PrivateMeetingAssetsRestoreSummary;

#[derive(Debug, Default, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AudioBackupSummary {
    pub(crate) stored_file_count: usize,
    pub(crate) stored_byte_count: u64,
    /// Files the ledger references that this archive could not carry, because
    /// they were unreadable or had already changed since capture.
    pub(crate) omitted_file_count: usize,
}

/// Reads every audio file the ledger references, in one pass over
/// `audio_chunks` plus the `recordings` rows that carry whole-file sources.
///
/// Chunks are the durable capture unit; `canonical_audio_path` covers imports,
/// which have no chunk rows and would otherwise contribute nothing. Both are
/// deduplicated by absolute source path, so a recording whose canonical path
/// is also a chunk path is packed once.
fn collect_audio_inventory(storage: &Storage) -> Result<AudioInventory, BackupJobError> {
    let text = |row: &serde_json::Value, key: &str| -> Option<String> {
        row.get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .filter(|value| !value.is_empty())
    };

    let recording_rows = crate::genesis_adapter::query_all(
        storage,
        "recordings",
        &["id", "canonical_audio_path"],
        vec![],
    )
    .map_err(BackupJobError::AudioInventoryFailed)?;

    let mut inventory = AudioInventory::default();
    let mut claimed_paths: HashSet<String> = HashSet::new();
    let mut seen_sources: HashSet<String> = HashSet::new();

    let mut absorb = |source_path: String,
                      recording_id: &str,
                      role: AudioRole,
                      expected: Option<String>,
                      inventory: &mut AudioInventory| {
        // One file can be named by both a chunk row and a canonical path;
        // pack it once.
        if !seen_sources.insert(source_path.clone()) {
            return;
        }
        let relative =
            backup_payload::relative_path_for(recording_id, role, &source_path, &mut claimed_paths);
        match backup_payload::stage_audio_file(
            &source_path,
            recording_id,
            role,
            expected.as_deref(),
            relative,
        ) {
            Ok(staged) => inventory.staged.push(staged),
            Err(entry) => inventory.omitted.push(entry),
        }
    };

    for recording in &recording_rows {
        let Some(recording_id) = text(recording, "recordings.id") else {
            continue;
        };

        // Still read per recording to keep each paged read small, but
        // `query_all` pages past the engine ceiling, so a long recording is
        // inventoried whole instead of failing the backup.
        let chunk_rows = crate::genesis_adapter::query_all(
            storage,
            "audio_chunks",
            &["file_path", "checksum"],
            vec![crate::genesis_adapter::eq(
                "audio_chunks",
                "recording_id",
                serde_json::json!(recording_id),
            )],
        )
        .map_err(BackupJobError::AudioInventoryFailed)?;
        for chunk in &chunk_rows {
            let Some(file_path) = text(chunk, "audio_chunks.file_path") else {
                continue;
            };
            let checksum = text(chunk, "audio_chunks.checksum");
            absorb(
                file_path,
                &recording_id,
                AudioRole::Chunk,
                checksum,
                &mut inventory,
            );
        }

        // Live captures store a session *directory* in `canonical_audio_path`
        // and keep their audio in chunk rows; imports store the source file
        // itself and have no chunks. Only a real file belongs in the archive.
        let Some(canonical) = text(recording, "recordings.canonical_audio_path") else {
            continue;
        };
        if Path::new(&canonical).is_file() {
            absorb(
                canonical,
                &recording_id,
                AudioRole::Canonical,
                None,
                &mut inventory,
            );
        }
    }

    Ok(inventory)
}

/// Export the full Genesis snapshot, pack it together with every audio file
/// the ledger references, encrypt the result under the recovery phrase, and
/// write the archive beneath the bounded root. The archive is `verified` only
/// after the committed bytes match the manifest digest (enforced by the
/// filesystem adapter). The plaintext only ever exists inside `work_dir`,
/// which must be outside the selected backup root, and is removed before
/// returning.
///
/// `source_manifest_digest` stays the *Genesis bundle* digest even though the
/// encrypted payload is now a container, so the post-restore identity check in
/// [`run_restore_job`] keeps comparing like with like across archive
/// generations.
#[allow(dead_code)] // Compatibility entry point for local backups without an owner session.
pub(crate) fn run_backup_job(
    storage: &Storage,
    root: &FilesystemRoot,
    work_dir: &Path,
    archive_id: &str,
    created_at: &str,
    recovery_phrase: &str,
) -> Result<BackupRunReport, BackupJobError> {
    run_backup_job_with_owner(
        storage,
        root,
        work_dir,
        archive_id,
        created_at,
        recovery_phrase,
        None,
    )
}

pub(crate) fn run_backup_job_with_owner(
    storage: &Storage,
    root: &FilesystemRoot,
    work_dir: &Path,
    archive_id: &str,
    created_at: &str,
    recovery_phrase: &str,
    owner_session: Option<&crate::genesis_adapter::NativeOwnerUnlockSession>,
) -> Result<BackupRunReport, BackupJobError> {
    if work_dir.starts_with(root.owned_root()) {
        return Err(BackupJobError::StagingFailed);
    }
    fs::create_dir_all(work_dir).map_err(|_| BackupJobError::StagingFailed)?;
    let bundle_path = work_dir.join(format!("{archive_id}.genesis"));
    if bundle_path.exists() {
        return Err(BackupJobError::StagingFailed);
    }

    let export_result = storage
        .export_backup(BackupExportRequest {
            destination: bundle_path.clone(),
        })
        .map_err(|_| BackupJobError::ExportFailed);
    let report = export_result.and_then(|bundle| {
        let bundle_bytes =
            Zeroizing::new(fs::read(&bundle_path).map_err(|_| BackupJobError::StagingFailed)?);
        let inventory = collect_audio_inventory(storage)?;
        let audio = AudioBackupSummary {
            stored_file_count: inventory.stored_count(),
            stored_byte_count: inventory.stored_bytes(),
            omitted_file_count: inventory.omitted_count(),
        };
        let (private_assets, excluded_voice_assets) =
            crate::genesis_adapter::export_private_meeting_assets_for_backup_counted(
                storage,
                owner_session,
                archive_id,
                recovery_phrase,
            )
            .map_err(BackupJobError::PrivateAssetInventoryFailed)?;
        let private_summary = PrivateMeetingAssetsBackupSummary {
            encrypted_asset_count: private_assets
                .as_ref()
                .map(|bundle| bundle.assets.len())
                .unwrap_or_default(),
            recovery_package_created: private_assets.is_some(),
            excluded_voice_assets,
        };
        let plaintext = Zeroizing::new(
            backup_payload::pack_with_private_meeting_assets(
                &bundle_bytes,
                &inventory,
                private_assets.as_ref(),
            )
            .map_err(BackupJobError::PayloadFailed)?,
        );
        drop(inventory);
        let envelope = backup_archive::encrypt_archive(
            archive_id,
            &bundle.sha256,
            created_at,
            &plaintext,
            recovery_phrase,
        )
        .map_err(|error| match error {
            ArchiveError::InvalidRecoveryPhrase => BackupJobError::InvalidRecoveryPhrase,
            _ => BackupJobError::EncryptionFailed,
        })?;
        let record = filesystem_backup::write_encrypted_archive_at_root(root, &envelope)
            .map_err(BackupJobError::WriteFailed)?;
        Ok(BackupRunReport {
            record,
            audio,
            private_meeting_assets: private_summary,
        })
    });
    // Always remove the plaintext bundle, success or failure.
    let _ = fs::remove_file(&bundle_path);
    report
}

/// Read, authenticate, and decrypt an archive, then invoke Genesis restore
/// into a clean `restore-<archive-id>` target that must not exist beforehand.
/// The restored bundle digest must match the source manifest digest recorded
/// at backup time; on any failure the current local state is untouched and a
/// partially created target is removed rather than reported as restored.
#[allow(dead_code)] // Compatibility entry point for local restores without an owner session.
pub(crate) fn run_restore_job(
    root: &FilesystemRoot,
    restore_parent: &Path,
    work_dir: &Path,
    archive_id: &str,
    recovery_phrase: &str,
) -> Result<RestoreResult, BackupJobError> {
    run_restore_job_with_owner(
        root,
        restore_parent,
        work_dir,
        archive_id,
        recovery_phrase,
        None,
        None,
    )
}

pub(crate) fn run_restore_job_with_owner(
    root: &FilesystemRoot,
    restore_parent: &Path,
    work_dir: &Path,
    archive_id: &str,
    recovery_phrase: &str,
    current_storage: Option<&Storage>,
    owner_session: Option<&crate::genesis_adapter::NativeOwnerUnlockSession>,
) -> Result<RestoreResult, BackupJobError> {
    let parent_metadata = fs::symlink_metadata(restore_parent)
        .map_err(|_| BackupJobError::RestoreParentUnavailable)?;
    if parent_metadata.file_type().is_symlink() || !parent_metadata.is_dir() {
        return Err(BackupJobError::RestoreParentUnavailable);
    }
    let restore_parent =
        fs::canonicalize(restore_parent).map_err(|_| BackupJobError::RestoreParentUnavailable)?;
    // Plaintext must never land beneath the encrypted-only backup root.
    if restore_parent.starts_with(root.owned_root()) || work_dir.starts_with(root.owned_root()) {
        return Err(BackupJobError::RestoreParentUnavailable);
    }

    let envelope = filesystem_backup::read_archive_envelope_at_root(root, archive_id)
        .map_err(BackupJobError::ArchiveUnavailable)?;
    run_restore_job_from_envelope_with_owner(
        envelope,
        &restore_parent,
        work_dir,
        recovery_phrase,
        current_storage,
        owner_session,
    )
}

/// Restore an already authenticated transport envelope into the selected
/// clean target. External transports must validate the archive manifest and
/// digest before calling this function; this boundary only accepts the
/// decrypted payload and keeps the existing restore-side safety checks.
#[allow(dead_code)] // External envelope ingress stays dormant until a transport is configured.
pub(crate) fn run_restore_job_from_envelope(
    envelope: backup_archive::ArchiveEnvelope,
    restore_parent: &Path,
    work_dir: &Path,
    recovery_phrase: &str,
) -> Result<RestoreResult, BackupJobError> {
    run_restore_job_from_envelope_with_owner(
        envelope,
        restore_parent,
        work_dir,
        recovery_phrase,
        None,
        None,
    )
}

pub(crate) fn run_restore_job_from_envelope_with_owner(
    envelope: backup_archive::ArchiveEnvelope,
    restore_parent: &Path,
    work_dir: &Path,
    recovery_phrase: &str,
    current_storage: Option<&Storage>,
    owner_session: Option<&crate::genesis_adapter::NativeOwnerUnlockSession>,
) -> Result<RestoreResult, BackupJobError> {
    let parent_metadata = fs::symlink_metadata(restore_parent)
        .map_err(|_| BackupJobError::RestoreParentUnavailable)?;
    if parent_metadata.file_type().is_symlink() || !parent_metadata.is_dir() {
        return Err(BackupJobError::RestoreParentUnavailable);
    }
    let restore_parent =
        fs::canonicalize(restore_parent).map_err(|_| BackupJobError::RestoreParentUnavailable)?;
    let archive_id = envelope.manifest.archive_id.as_str();
    if archive_id.is_empty()
        || archive_id.len() > 128
        || !archive_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return Err(BackupJobError::ArchiveUnavailable(
            FilesystemBackupError::InvalidArchiveId,
        ));
    }
    let expected_bundle_digest = envelope.manifest.source_manifest_digest.clone();

    // Authenticate and decrypt fully before any restore-side mutation.
    let plaintext = Zeroizing::new(
        backup_archive::decrypt_archive(&envelope, recovery_phrase).map_err(
            |error| match error {
                ArchiveError::InvalidRecoveryPhrase => BackupJobError::InvalidRecoveryPhrase,
                _ => BackupJobError::AuthenticationFailed,
            },
        )?,
    );

    let target_root = restore_parent.join(format!("{RESTORE_TARGET_PREFIX}{archive_id}"));
    if target_root.exists() {
        return Err(BackupJobError::RestoreTargetExists);
    }

    // Split the container before touching the restore target. A malformed or
    // digest-mismatched payload must fail here, while nothing has been
    // created on disk yet.
    let payload = backup_payload::unpack(&plaintext).map_err(BackupJobError::PayloadFailed)?;

    fs::create_dir_all(work_dir).map_err(|_| BackupJobError::StagingFailed)?;
    let bundle_path = work_dir.join(format!("{archive_id}.restore.genesis"));
    if bundle_path.exists() {
        return Err(BackupJobError::StagingFailed);
    }
    let restore_result = fs::write(&bundle_path, payload.genesis_bundle.as_slice())
        .map_err(|_| BackupJobError::StagingFailed)
        .and_then(|_| {
            Storage::restore_backup(BackupRestoreRequest {
                bundle_path: bundle_path.clone(),
                target_root: target_root.clone(),
                expected_sha256: expected_bundle_digest.clone(),
            })
            .map_err(|_| BackupJobError::RestoreFailed)
        })
        .and_then(|restored| {
            if restored.sha256 != expected_bundle_digest {
                return Err(BackupJobError::VerificationFailed);
            }
            let restored_storage = Storage::open(genesis_block_native::OpenOptions {
                path: target_root.display().to_string(),
                page_cache_mb: None,
                read_only: None,
                vector_dim: None,
                retention: None,
            })
            .map_err(|_| BackupJobError::VerificationFailed)?;
            // Voice custody, profiles, consents and the roster flag follow
            // the contract's restore rules before anything else reads the
            // restored ledger. No voice key or file is ever restored.
            crate::voice_identity::apply_restore_rules(&restored_storage)
                .map_err(BackupJobError::PrivateAssetVerificationFailed)?;
            // Reconcile the restored ledger now, not only at its first start.
            // Keys the live ledger still uses stay protected: the restore
            // target is not adopted yet, and the keyring is shared. Without
            // the live ledger, or if its key set cannot be read, nothing is
            // shredded here and the restored ledger's own startup reconcile
            // finishes the job.
            if let Some(Ok(protected)) =
                current_storage.map(crate::voice_identity::live_voice_key_refs)
            {
                if let Err(error) = crate::voice_identity::reconcile_with_protected(
                    &restored_storage,
                    &crate::meeting_intelligence_schema::OsVoiceBiometricKeyBackend,
                    &protected,
                ) {
                    crate::logging::log_line!("[voice] post-restore reconcile failed: {error}");
                }
            }
            let restored_private_storage = payload
                .private_meeting_assets
                .is_some()
                .then_some(restored_storage);
            if let (Some(storage), Some(bundle)) = (
                restored_private_storage.as_ref(),
                payload.private_meeting_assets.as_ref(),
            ) {
                crate::genesis_adapter::validate_restored_private_meeting_assets(storage, bundle)
                    .map_err(BackupJobError::PrivateAssetVerificationFailed)?;
            }
            // Audio lands only after the ledger it belongs to has been
            // restored and proven identical, so a half-written target is
            // never reported as a restore.
            let audio = backup_payload::extract_audio(&target_root, &payload)
                .map_err(BackupJobError::AudioRestoreFailed)?;
            let private_meeting_assets = if payload.private_meeting_assets.is_some() {
                let mut summary =
                    backup_payload::extract_private_meeting_assets(&target_root, &payload)
                        .map_err(BackupJobError::PrivateAssetRestoreFailed)?;
                if let (Some(storage), Some(session), Some(bundle)) = (
                    current_storage,
                    owner_session,
                    payload.private_meeting_assets.as_ref(),
                ) {
                    summary.owner_key_verified =
                        crate::genesis_adapter::verify_recovered_private_meeting_key(
                            storage,
                            restored_private_storage
                                .as_ref()
                                .ok_or(BackupJobError::VerificationFailed)?,
                            session,
                            archive_id,
                            recovery_phrase,
                            bundle,
                        )
                        .map_err(BackupJobError::PrivateAssetInventoryFailed)?;
                }
                Some(summary)
            } else {
                None
            };
            backup_payload::write_audio_manifest(&target_root, &payload)
                .map_err(BackupJobError::AudioRestoreFailed)?;
            Ok(RestoreResult {
                archive_id: archive_id.to_owned(),
                restored_bundle_sha256: restored.sha256,
                audio,
                private_meeting_assets,
                terminal_state: "restored".to_owned(),
            })
        });
    let _ = fs::remove_file(&bundle_path);
    if restore_result.is_err() {
        // The target was created by this failed job only; the source archive
        // and current local Genesis state are never touched here.
        let _ = fs::remove_dir_all(&target_root);
    }
    restore_result
}

fn status_for_root(root: Option<FilesystemRoot>) -> BackupStatus {
    let Some(root) = root else {
        return BackupStatus {
            terminal_state: BackupTerminalState::Unavailable,
            archive: None,
        };
    };
    let mut records = filesystem_backup::list_archive_records_at_root(&root);
    match records.first_mut() {
        Some(_) => BackupStatus {
            terminal_state: BackupTerminalState::Verified,
            archive: Some(records.remove(0)),
        },
        None => BackupStatus {
            terminal_state: BackupTerminalState::NoVerifiedArchive,
            archive: None,
        },
    }
}

fn new_archive_id() -> String {
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%SZ");
    format!("fung-{stamp}-{}", uuid::Uuid::new_v4().simple())
}

#[tauri::command]
pub(crate) fn backup_status(fs_state: tauri::State<'_, FilesystemBackupState>) -> BackupStatus {
    status_for_root(fs_state.current_root())
}

#[tauri::command]
pub(crate) fn backup_list_archives(
    fs_state: tauri::State<'_, FilesystemBackupState>,
) -> Vec<FilesystemArchiveRecord> {
    fs_state
        .current_root()
        .map(|root| filesystem_backup::list_archive_records_at_root(&root))
        .unwrap_or_default()
}

/// Generate the 24-word recovery phrase for the setup acknowledgement flow.
/// The phrase is returned once for display; it is never persisted, logged, or
/// embedded in any status/manifest DTO.
#[tauri::command]
pub(crate) fn backup_generate_recovery_phrase() -> Result<String, String> {
    backup_archive::generate_recovery_phrase().map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) async fn backup_run(
    recovery_phrase: String,
    app_state: tauri::State<'_, crate::AppState>,
    fs_state: tauri::State<'_, FilesystemBackupState>,
    job_state: tauri::State<'_, BackupJobState>,
) -> Result<BackupRunReport, String> {
    let recovery_phrase = Zeroizing::new(recovery_phrase);
    let guard = JobGuard::acquire(&job_state.job_running).map_err(|error| error.to_string())?;
    let root = fs_state
        .current_root()
        .ok_or_else(|| BackupJobError::RootUnavailable.to_string())?;
    let storage = Arc::clone(&app_state.genesis);
    let owner_session = app_state
        .meeting_owner_session
        .lock()
        .map_err(|_| "local owner session is unavailable".to_string())?
        .as_ref()
        .cloned();
    let work_dir = app_state.data_root.join("backup-staging");
    let archive_id = new_archive_id();
    let created_at = crate::now();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let record = run_backup_job_with_owner(
            &storage,
            &root,
            &work_dir,
            &archive_id,
            &created_at,
            &recovery_phrase,
            owner_session.as_ref(),
        );
        drop(guard);
        record
    })
    .await
    .map_err(|_| BackupJobError::StagingFailed.to_string())?;
    result.map_err(|error| error.to_string())
}

#[tauri::command]
pub(crate) async fn backup_restore(
    archive_id: String,
    recovery_phrase: String,
    app_state: tauri::State<'_, crate::AppState>,
    fs_state: tauri::State<'_, FilesystemBackupState>,
    job_state: tauri::State<'_, BackupJobState>,
) -> Result<RestoreResult, String> {
    let recovery_phrase = Zeroizing::new(recovery_phrase);
    let guard = JobGuard::acquire(&job_state.job_running).map_err(|error| error.to_string())?;
    let root = fs_state
        .current_root()
        .ok_or_else(|| BackupJobError::RootUnavailable.to_string())?;
    let restore_parent = job_state
        .restore_parent()
        .ok_or_else(|| BackupJobError::RestoreParentUnavailable.to_string())?;
    let owner_session = app_state
        .meeting_owner_session
        .lock()
        .map_err(|_| "local owner session is unavailable".to_string())?
        .as_ref()
        .cloned();
    let storage = Arc::clone(&app_state.genesis);
    let work_dir = app_state.data_root.join("backup-staging");
    let result = tauri::async_runtime::spawn_blocking(move || {
        let outcome = run_restore_job_with_owner(
            &root,
            &restore_parent,
            &work_dir,
            &archive_id,
            &recovery_phrase,
            Some(&storage),
            owner_session.as_ref(),
        );
        drop(guard);
        outcome
    })
    .await
    .map_err(|_| BackupJobError::StagingFailed.to_string())?;
    result.map_err(|error| error.to_string())
}

/// Open the native folder picker for the clean restore parent. Only an opaque
/// identifier reaches the web caller; the path stays in native state.
#[tauri::command]
pub(crate) async fn backup_restore_select_target(
    app: tauri::AppHandle,
    job_state: tauri::State<'_, BackupJobState>,
) -> Result<RestoreParentStatus, String> {
    let current_parent = Arc::clone(&job_state.restore_parent);
    // The dialog plugin has no folder picker on mobile, so there the command
    // resolves as "nothing selected" — the same outcome as cancelling the
    // picker on desktop — instead of failing to compile against a method
    // that only exists for desktop targets.
    #[cfg(desktop)]
    let selected = {
        let (sender, receiver) = std::sync::mpsc::channel();
        app.dialog().file().pick_folder(move |selection| {
            let path = selection.and_then(|file_path| file_path.into_path().ok());
            let _ = sender.send(path);
        });
        tauri::async_runtime::spawn_blocking(move || {
            receiver
                .recv_timeout(Duration::from_secs(300))
                .ok()
                .flatten()
        })
        .await
        .ok()
        .flatten()
    };
    #[cfg(mobile)]
    let selected: Option<std::path::PathBuf> = {
        let _ = &app;
        None
    };

    let validated = selected.and_then(|path| {
        let metadata = fs::symlink_metadata(&path).ok()?;
        if metadata.file_type().is_symlink() || !metadata.is_dir() {
            return None;
        }
        fs::canonicalize(&path).ok()
    });
    let Ok(mut current) = current_parent.lock() else {
        return Ok(unavailable_restore_parent_status());
    };
    match validated {
        Some(parent) => {
            let target_id = sha256_hex(parent.to_string_lossy().as_bytes());
            *current = Some(parent);
            #[cfg(test)]
            if let Ok(mut intent) = job_state.restore_intent.lock() {
                *intent = None;
            }
            Ok(RestoreParentStatus {
                terminal_state: RestoreParentTerminalState::Selected,
                selected_target_id: Some(target_id),
            })
        }
        None => {
            *current = None;
            Ok(unavailable_restore_parent_status())
        }
    }
}

fn unavailable_restore_parent_status() -> RestoreParentStatus {
    RestoreParentStatus {
        terminal_state: RestoreParentTerminalState::Unavailable,
        selected_target_id: None,
    }
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use genesis_block_native::OpenOptions;
    use serde_json::json;
    use tempfile::TempDir;

    fn test_phrase() -> String {
        bip39::Mnemonic::from_entropy(&[7u8; 32])
            .unwrap()
            .to_string()
    }

    /// Bytes the fixture chunk holds on disk. Real content, so the round trip
    /// proves audio survives rather than proving a row survives.
    const FIXTURE_AUDIO: &[u8] = b"RIFF....fixture capture chunk bytes....WAVEfmt ";

    fn open_fixture_storage(parent: &TempDir) -> Storage {
        let path = parent.path().join("source-genesis");
        let storage = Storage::open(OpenOptions {
            path: path.display().to_string(),
            page_cache_mb: Some(16),
            read_only: Some(false),
            vector_dim: Some(4),
            retention: None,
        })
        .unwrap();
        crate::genesis_adapter::install(&storage).unwrap();
        let timestamp = "2026-08-19T00:00:00Z".to_string();
        for id in ["job-note-a", "job-note-b"] {
            crate::genesis_adapter::commit_note(
                &storage,
                &crate::mobile::MobileNoteInput {
                    id: id.to_string(),
                    title: id.to_string(),
                    body: "Phase 4 backup job fixture".to_string(),
                    project_id: "job-project".to_string(),
                    created_at: timestamp.clone(),
                    updated_at: timestamp.clone(),
                    evidence_label: Some("fixture".to_string()),
                },
                "projects/job-project",
            )
            .unwrap();
        }
        crate::genesis_adapter::commit_relation(
            &storage,
            "job-project",
            &crate::mobile::GraphEdgeInput {
                id: "job-edge-a-b".to_string(),
                source_id: "job-note-a".to_string(),
                target_id: "job-note-b".to_string(),
                predicate: "supports".to_string(),
                status: "confirmed".to_string(),
            },
            &timestamp,
        )
        .unwrap();
        let recording = crate::genesis_adapter::start_capture(
            &storage,
            "job-project",
            "projects/job-project",
            "job-recording",
            "projects/job-project/job-recording/manifest.json",
            &timestamp,
        )
        .unwrap();
        // A real file at a real absolute path: `collect_audio_inventory` reads
        // from disk, so a fabricated path would only ever exercise the
        // omitted-file branch.
        let audio_dir = parent.path().join("source-audio");
        std::fs::create_dir_all(&audio_dir).unwrap();
        let audio_path = audio_dir.join("segment-000001.wav");
        std::fs::write(&audio_path, FIXTURE_AUDIO).unwrap();
        crate::genesis_adapter::append_capture_chunk(
            &storage,
            &recording,
            crate::genesis_adapter::AudioChunk {
                id: "job-audio-chunk",
                file_path: &audio_path.display().to_string(),
                start_ms: 0,
                end_ms: 1_000,
                byte_size: FIXTURE_AUDIO.len() as i64,
                checksum: &crate::backup_payload::sha256_hex(FIXTURE_AUDIO),
                timestamp: &timestamp,
            },
        )
        .unwrap();
        storage
    }

    struct JobFixture {
        _source_parent: TempDir,
        _selected: TempDir,
        work: TempDir,
        restore_parent: TempDir,
        storage: Storage,
        root: FilesystemRoot,
    }

    fn job_fixture() -> JobFixture {
        let source_parent = tempfile::tempdir().unwrap();
        let storage = open_fixture_storage(&source_parent);
        let selected = tempfile::tempdir().unwrap();
        let root = filesystem_backup::prepare_root(selected.path()).unwrap();
        JobFixture {
            _source_parent: source_parent,
            _selected: selected,
            work: tempfile::tempdir().unwrap(),
            restore_parent: tempfile::tempdir().unwrap(),
            storage,
            root,
        }
    }

    #[test]
    fn backup_job_exports_encrypts_writes_and_restores_into_clean_target() {
        let fixture = job_fixture();
        let phrase = test_phrase();
        let source_frontier = fixture.storage.stable_frontier();

        let report = run_backup_job(
            &fixture.storage,
            &fixture.root,
            fixture.work.path(),
            "job-archive-1",
            "2026-08-19T00:10:00Z",
            &phrase,
        )
        .unwrap();
        assert_eq!(report.record.terminal_state, "verified");
        assert_eq!(report.record.archive_id, "job-archive-1");
        // The archive carried the chunk bytes, not merely its row.
        assert_eq!(
            report.audio,
            AudioBackupSummary {
                stored_file_count: 1,
                stored_byte_count: FIXTURE_AUDIO.len() as u64,
                omitted_file_count: 0,
            }
        );
        // The plaintext staging bundle must be gone after the job.
        assert!(!fixture.work.path().join("job-archive-1.genesis").exists());
        // Status truth: the verified archive is discoverable from disk alone.
        let status = status_for_root(Some(fixture.root.clone()));
        assert_eq!(status.terminal_state, BackupTerminalState::Verified);

        let restore = run_restore_job(
            &fixture.root,
            fixture.restore_parent.path(),
            fixture.work.path(),
            "job-archive-1",
            &phrase,
        )
        .unwrap();
        assert_eq!(restore.terminal_state, "restored");
        assert_eq!(restore.audio.restored_file_count, 1);
        assert_eq!(restore.audio.omitted_file_count, 0);

        // Deep post-restore verification: the clean target reproduces the
        // fixture notes, graph relation, and audio-chunk metadata.
        let restored_path = std::fs::canonicalize(fixture.restore_parent.path())
            .unwrap()
            .join("restore-job-archive-1");
        let restored = Storage::open(OpenOptions {
            path: restored_path.display().to_string(),
            page_cache_mb: Some(16),
            read_only: Some(false),
            vector_dim: Some(4),
            retention: None,
        })
        .unwrap();
        assert!(
            restored.stable_frontier() >= source_frontier,
            "restore may append a local generation-publication frame"
        );
        assert!(restored.node_view("job-note-a").is_some());
        assert!(restored.node_view("job-note-b").is_some());
        let edges = crate::genesis_adapter::query(
            &restored,
            "graph_edges",
            &["id"],
            vec![crate::genesis_adapter::eq(
                "graph_edges",
                "project_id",
                json!("job-project"),
            )],
            10,
        )
        .unwrap();
        assert_eq!(edges.len(), 1);
        let chunks = crate::genesis_adapter::query(
            &restored,
            "audio_chunks",
            &["id", "checksum"],
            vec![crate::genesis_adapter::eq(
                "audio_chunks",
                "recording_id",
                json!("job-recording"),
            )],
            10,
        )
        .unwrap();
        assert_eq!(chunks.len(), 1);
        assert_eq!(
            chunks[0]["audio_chunks.checksum"],
            json!(crate::backup_payload::sha256_hex(FIXTURE_AUDIO))
        );

        // The point of the whole change: source audio is present on the
        // restored machine, byte-identical, not merely described by a row.
        let restored_audio = restored_path.join("audio/job-recording/chunks/segment-000001.wav");
        assert!(
            restored_audio.is_file(),
            "restored target must contain the capture chunk, not just its metadata"
        );
        assert_eq!(std::fs::read(&restored_audio).unwrap(), FIXTURE_AUDIO);

        // The manifest beside it maps every archived file back to its original
        // path, so a person recovering a project can relink by hand.
        let manifest: serde_json::Value = serde_json::from_slice(
            &std::fs::read(restored_path.join("audio-manifest.json")).unwrap(),
        )
        .unwrap();
        assert_eq!(manifest.as_array().unwrap().len(), 1);
        assert_eq!(
            manifest[0]["relativePath"],
            json!("audio/job-recording/chunks/segment-000001.wav")
        );
    }

    fn fixture_chunk_path(storage: &Storage) -> String {
        crate::genesis_adapter::query(storage, "audio_chunks", &["file_path"], vec![], 10).unwrap()
            [0]["audio_chunks.file_path"]
            .as_str()
            .unwrap()
            .to_string()
    }

    #[test]
    fn a_backup_reports_audio_the_ledger_references_but_disk_no_longer_holds() {
        // Truthfulness over convenience: one unreadable chunk must not fail
        // every future backup, and must not be silently dropped either.
        let fixture = job_fixture();
        std::fs::remove_file(fixture_chunk_path(&fixture.storage)).unwrap();

        let report = run_backup_job(
            &fixture.storage,
            &fixture.root,
            fixture.work.path(),
            "job-archive-missing",
            "2026-08-19T00:50:00Z",
            &test_phrase(),
        )
        .unwrap();
        assert_eq!(
            report.audio,
            AudioBackupSummary {
                stored_file_count: 0,
                stored_byte_count: 0,
                omitted_file_count: 1,
            }
        );

        // The restore repeats the same account rather than reporting a clean
        // recovery of a project whose audio was already gone.
        let restore = run_restore_job(
            &fixture.root,
            fixture.restore_parent.path(),
            fixture.work.path(),
            "job-archive-missing",
            &test_phrase(),
        )
        .unwrap();
        assert_eq!(restore.audio.restored_file_count, 0);
        assert_eq!(restore.audio.omitted_file_count, 1);
    }

    #[test]
    fn audio_changed_since_capture_is_omitted_rather_than_stored_under_a_false_digest() {
        let fixture = job_fixture();
        std::fs::write(
            fixture_chunk_path(&fixture.storage),
            b"replaced after capture",
        )
        .unwrap();

        let report = run_backup_job(
            &fixture.storage,
            &fixture.root,
            fixture.work.path(),
            "job-archive-tampered",
            "2026-08-19T00:55:00Z",
            &test_phrase(),
        )
        .unwrap();
        assert_eq!(report.audio.stored_file_count, 0);
        assert_eq!(report.audio.omitted_file_count, 1);
    }

    #[test]
    fn restore_failures_preserve_state_and_never_leave_a_partial_target() {
        let fixture = job_fixture();
        let phrase = test_phrase();
        run_backup_job(
            &fixture.storage,
            &fixture.root,
            fixture.work.path(),
            "job-archive-2",
            "2026-08-19T00:20:00Z",
            &phrase,
        )
        .unwrap();

        // Wrong secret fails before any restore-side mutation.
        let wrong_phrase = bip39::Mnemonic::from_entropy(&[9u8; 32])
            .unwrap()
            .to_string();
        assert_eq!(
            run_restore_job(
                &fixture.root,
                fixture.restore_parent.path(),
                fixture.work.path(),
                "job-archive-2",
                &wrong_phrase,
            ),
            Err(BackupJobError::AuthenticationFailed)
        );
        let target = std::fs::canonicalize(fixture.restore_parent.path())
            .unwrap()
            .join("restore-job-archive-2");
        assert!(!target.exists());

        // Missing archive is reported truthfully.
        assert!(matches!(
            run_restore_job(
                &fixture.root,
                fixture.restore_parent.path(),
                fixture.work.path(),
                "missing-archive",
                &phrase,
            ),
            Err(BackupJobError::ArchiveUnavailable(
                FilesystemBackupError::ArchiveNotFound
            ))
        ));

        // Tampered archive bytes are rejected by the filesystem digest check.
        let archive_path = std::fs::canonicalize(fixture.root.selected_root())
            .unwrap()
            .join("FUNG-DEV-TEST")
            .join("archives")
            .join("job-archive-2.fungbk");
        let mut bytes = fs::read(&archive_path).unwrap();
        let last = bytes.len() - 1;
        bytes[last] ^= 1;
        fs::write(&archive_path, &bytes).unwrap();
        assert!(matches!(
            run_restore_job(
                &fixture.root,
                fixture.restore_parent.path(),
                fixture.work.path(),
                "job-archive-2",
                &phrase,
            ),
            Err(BackupJobError::ArchiveUnavailable(
                FilesystemBackupError::DigestMismatch
            ))
        ));
        assert!(!target.exists());

        // Refuse in-place overwrite: an existing target is never replaced.
        fs::create_dir_all(&target).unwrap();
        fs::write(target.join("existing.txt"), b"keep me").unwrap();
        bytes[last] ^= 1; // untamper
        fs::write(&archive_path, &bytes).unwrap();
        assert_eq!(
            run_restore_job(
                &fixture.root,
                fixture.restore_parent.path(),
                fixture.work.path(),
                "job-archive-2",
                &phrase,
            ),
            Err(BackupJobError::RestoreTargetExists)
        );
        assert_eq!(fs::read(target.join("existing.txt")).unwrap(), b"keep me");
    }

    #[test]
    fn failed_backup_keeps_previous_verified_archive() {
        let fixture = job_fixture();
        let phrase = test_phrase();
        let first = run_backup_job(
            &fixture.storage,
            &fixture.root,
            fixture.work.path(),
            "job-archive-3",
            "2026-08-19T00:30:00Z",
            &phrase,
        )
        .unwrap();

        // Invalid recovery phrase: no archive is created, the previous one stays.
        assert_eq!(
            run_backup_job(
                &fixture.storage,
                &fixture.root,
                fixture.work.path(),
                "job-archive-4",
                "2026-08-19T00:31:00Z",
                "not a valid phrase",
            ),
            Err(BackupJobError::InvalidRecoveryPhrase)
        );
        let records = filesystem_backup::list_archive_records_at_root(&fixture.root);
        assert_eq!(records.len(), 1);
        assert_eq!(records[0], first.record);
        // No plaintext bundle remains in staging after a failed job.
        assert!(!fixture.work.path().join("job-archive-4.genesis").exists());
    }

    #[test]
    fn backup_job_refuses_plaintext_staging_beneath_the_encrypted_root() {
        let fixture = job_fixture();
        let inside_root = fixture.root.owned_root().join("staging");
        assert_eq!(
            run_backup_job(
                &fixture.storage,
                &fixture.root,
                &inside_root,
                "job-archive-5",
                "2026-08-19T00:40:00Z",
                &test_phrase(),
            ),
            Err(BackupJobError::StagingFailed)
        );
    }

    #[test]
    fn status_without_root_is_fail_closed_and_serializes_no_secret_material() {
        let status = status_for_root(None);
        assert_eq!(status.terminal_state, BackupTerminalState::Unavailable);
        assert!(status.archive.is_none());
        assert_eq!(
            serde_json::to_value(status).unwrap(),
            json!({
                "terminalState": "unavailable",
                "archive": null,
            })
        );
    }

    #[test]
    fn backup_status_boundary_has_no_secret_response_fields() {
        let source =
            std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/backup.rs")).unwrap();

        for prohibited_field in [
            ["recovery", "Secret"].concat(),
            ["data", "Key"].concat(),
            ["provider", "Token"].concat(),
        ] {
            assert!(
                !source.contains(&prohibited_field),
                "backup status must not add {prohibited_field}"
            );
        }
    }

    #[test]
    fn job_guard_serializes_backup_and_restore_jobs() {
        let flag = Arc::new(AtomicBool::new(false));
        let guard = JobGuard::acquire(&flag).unwrap();
        assert_eq!(
            JobGuard::acquire(&flag).map(|_| ()),
            Err(BackupJobError::JobAlreadyRunning)
        );
        drop(guard);
        assert!(JobGuard::acquire(&flag).is_ok());
    }

    #[test]
    fn restore_intent_is_bound_to_target_archive_and_consumed_once() {
        let state = BackupJobState::default();
        let first_parent = tempfile::tempdir().unwrap();
        let second_parent = tempfile::tempdir().unwrap();
        let first_parent = std::fs::canonicalize(first_parent.path()).unwrap();
        let second_parent = std::fs::canonicalize(second_parent.path()).unwrap();
        *state.restore_parent.lock().unwrap() = Some(first_parent.clone());

        let intent_id = state.issue_restore_intent("archive-a").unwrap();
        *state.restore_parent.lock().unwrap() = Some(second_parent);
        assert_eq!(
            state.consume_restore_intent(&intent_id, "archive-a"),
            Err("restore_intent_invalid".to_owned())
        );

        *state.restore_parent.lock().unwrap() = Some(first_parent.clone());
        assert_eq!(
            state.consume_restore_intent(&intent_id, "archive-a"),
            Ok(first_parent)
        );
        assert_eq!(
            state.consume_restore_intent(&intent_id, "archive-a"),
            Err("restore_intent_invalid".to_owned())
        );
    }
}
