//! Source-audio export for the existing durable export queue.
//!
//! Live WAV chunks are stitched directly, imported MP3 files are copied, and
//! other project-owned audio files are converted by the bundled PyAV worker.
//! Missing runtime or codec support is a terminal export error rather than a
//! fabricated WAV/MP3 extension.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::{genesis_adapter, local_api};
use uuid::Uuid;

#[cfg(test)]
use crate::scoped_fs::pin_directory;
use crate::scoped_fs::{is_reparse, open_relative, pin_ancestors};

/// Read size for hashing exports, which can be gigabytes long.
const DIGEST_BUFFER_BYTES: usize = 64 * 1024;

fn digest_locked_file(file: &mut std::fs::File) -> Result<(u64, String), String> {
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    file.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buffer = [0u8; DIGEST_BUFFER_BYTES];
    loop {
        let count = file.read(&mut buffer).map_err(|e| e.to_string())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok((size, format!("{:x}", hash.finalize())))
}

fn routed_manifest_hash(
    source: &crate::completed_source_media::CompletedSource,
) -> Result<String, String> {
    let chunks = source
        .chunks
        .iter()
        .map(|item| (&item.chunk, item.byte_size))
        .collect::<Vec<_>>();
    let encoded = serde_json::to_vec(&(&source.id, source.epoch, source.sample_rate, chunks))
        .map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(encoded)))
}

/// What the exported WAV files will take, checked against the WAV format's
/// own limit so an impossible export fails before it writes anything.
fn routed_export_bytes(
    sources: &[crate::completed_source_media::CompletedSource],
) -> Result<u64, String> {
    let mut total = 0u64;
    for source in sources {
        let frames = source
            .chunks
            .last()
            .ok_or("source export has no chunks")?
            .chunk
            .end_frame;
        let bytes = u64::try_from(frames)
            .ok()
            .and_then(|frames| frames.checked_mul(2))
            .ok_or("source export size invalid")?;
        if bytes > local_api::MAX_WAV_DATA_BYTES {
            return Err("source export is longer than one WAV file can hold (4 GiB)".into());
        }
        total = total
            .checked_add(bytes)
            .ok_or("source export size overflow")?;
    }
    Ok(total)
}

fn routed_artifact_id(project: &str, recording: &str, source: &str, epoch: i64) -> String {
    format!("audio-source:{project}:{recording}:{source}:{epoch}")
}

fn reuse_routed_exports(
    storage: &std::sync::Arc<genesis_block_native::Storage>,
    data_root: &Path,
    export_root: &Path,
    manifest: &crate::completed_source_media::Manifest,
    lease: &crate::source_playback_lease::SourcePlaybackLease,
) -> Result<Option<Vec<AudioExport>>, String> {
    use crate::{capture_source_custody as custody, completed_source_media as media};
    use std::sync::atomic::AtomicBool;
    let cancel = AtomicBool::new(false);
    let mut existing = Vec::new();
    let mut any_found = false;
    let mut manifest_changed = false;
    for source in &manifest.sources {
        let id = routed_artifact_id(
            &manifest.project_id,
            &manifest.recording_id,
            &source.id,
            source.epoch,
        );
        let binding = genesis_adapter::query(
            storage,
            "source_export_bindings",
            &[
                "project_id",
                "recording_id",
                "source_id",
                "capture_epoch",
                "source_manifest_hash",
                "checksum",
                "byte_size",
            ],
            vec![genesis_adapter::eq(
                "source_export_bindings",
                "id",
                serde_json::json!(id),
            )],
            1,
        )?;
        let Some(binding) = binding.first() else {
            existing.push(None);
            continue;
        };
        any_found = true;
        if genesis_adapter::string(binding, "source_export_bindings.project_id")?
            != manifest.project_id
            || genesis_adapter::string(binding, "source_export_bindings.recording_id")?
                != manifest.recording_id
            || genesis_adapter::string(binding, "source_export_bindings.source_id")? != source.id
            || genesis_adapter::integer(binding, "source_export_bindings.capture_epoch")?
                != source.epoch
        {
            return Err("source export reuse binding changed".into());
        }
        if genesis_adapter::string(binding, "source_export_bindings.source_manifest_hash")?
            != routed_manifest_hash(source)?
        {
            manifest_changed = true;
        }
        let artifacts = genesis_adapter::query(
            storage,
            "export_artifacts",
            &["project_id", "kind", "file_path"],
            vec![genesis_adapter::eq(
                "export_artifacts",
                "id",
                serde_json::json!(id),
            )],
            1,
        )?;
        let artifact = artifacts.first().ok_or("source export artifact missing")?;
        if genesis_adapter::string(artifact, "export_artifacts.project_id")? != manifest.project_id
            || genesis_adapter::string(artifact, "export_artifacts.kind")? != "wav"
        {
            return Err("source export artifact identity changed".into());
        }
        existing.push(Some((
            genesis_adapter::string(artifact, "export_artifacts.file_path")?,
            genesis_adapter::integer(binding, "source_export_bindings.byte_size")?,
            genesis_adapter::string(binding, "source_export_bindings.checksum")?,
        )));
    }
    if !any_found {
        return Ok(None);
    }
    if existing.iter().any(Option::is_none) {
        return Err("incomplete source export provenance".into());
    }
    if manifest_changed {
        return Ok(None);
    }
    let canonical_root = std::fs::canonicalize(export_root).map_err(|e| e.to_string())?;
    let mut handles = Vec::new();
    let mut held_source_files = Vec::new();
    let mut pinned_parents = Vec::new();
    let mut exports = Vec::new();
    for (source, item) in manifest.sources.iter().zip(existing) {
        let (path, size, checksum) = item.ok_or("source export binding missing")?;
        // Verify the current source bytes as well as the cached output; a
        // stable metadata hash alone cannot detect on-disk replacement.
        for chunk in &source.chunks {
            if held_source_files.len()
                >= crate::capture_source_custody::MAX_CAPTURE_SOURCE_FILE_HANDLES
            {
                return Err("source export file handle limit".into());
            }
            let reader = media::open_verified_chunk(
                storage,
                data_root,
                manifest,
                &source.id,
                source.epoch,
                chunk.chunk.sequence,
                &cancel,
            )?;
            if !lease.is_available() {
                return Err("source export revoked".into());
            }
            held_source_files.push(reader.into_inner().into_inner());
        }
        let path = PathBuf::from(path);
        let parent = path.parent().ok_or("source export path missing parent")?;
        let parent_meta = std::fs::symlink_metadata(parent).map_err(|e| e.to_string())?;
        if is_reparse(&parent_meta) || !parent_meta.is_dir() {
            return Err("source export parent invalid".into());
        }
        let parents = pin_ancestors(parent)?;
        let parent_real = std::fs::canonicalize(parent).map_err(|e| e.to_string())?;
        if !crate::desktop_playback::normalized_path_inside(&parent_real, &canonical_root) {
            return Err("source export parent escaped custody".into());
        }
        let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
        if is_reparse(&meta) || !meta.is_file() {
            return Err("source export path invalid".into());
        }
        let mut file = open_relative(
            parents.last().ok_or("missing export parent")?,
            path.file_name().ok_or("missing export filename")?,
            false,
            1,
            false,
        )?;
        pinned_parents.extend(parents);
        let actual =
            crate::desktop_playback::final_path_from_handle(&file, &path).map_err(|e| e.code)?;
        if !crate::desktop_playback::normalized_path_inside(&actual, &parent_real)
            || i64::try_from(file.metadata().map_err(|e| e.to_string())?.len()).ok() != Some(size)
        {
            return Err("source export file identity changed".into());
        }
        let mut hash = Sha256::new();
        let mut buffer = [0u8; DIGEST_BUFFER_BYTES];
        loop {
            let n = file.read(&mut buffer).map_err(|e| e.to_string())?;
            if n == 0 {
                break;
            }
            hash.update(&buffer[..n]);
        }
        if format!("{:x}", hash.finalize()) != checksum {
            return Err("source export bytes changed".into());
        }
        handles.push(file);
        exports.push(AudioExport {
            kind: "wav",
            file_path: path.display().to_string(),
        });
    }
    custody::with_source_custody_gate(|| {
        if !lease.is_available()
            || custody::require_capture_source_access(storage, &manifest.recording_id)?
                != manifest.frontier
        {
            return Err("source custody changed during export reuse".into());
        }
        Ok(Some(exports))
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct AudioExport {
    pub(crate) kind: &'static str,
    pub(crate) file_path: String,
}

pub(crate) fn render_routed_source_audio_channels(
    storage: &std::sync::Arc<genesis_block_native::Storage>,
    data_root: &Path,
    project_id: &str,
    recording_id: &str,
) -> Result<Vec<AudioExport>, String> {
    render_routed_source_audio_channels_with_hooks(
        storage,
        data_root,
        project_id,
        recording_id,
        || Ok(()),
        || Ok(()),
    )
}

fn render_routed_source_audio_channels_with_hooks<F, B>(
    storage: &std::sync::Arc<genesis_block_native::Storage>,
    data_root: &Path,
    project_id: &str,
    recording_id: &str,
    before_publish: F,
    before_commit: B,
) -> Result<Vec<AudioExport>, String>
where
    F: FnOnce() -> Result<(), String>,
    B: FnOnce() -> Result<(), String>,
{
    use crate::{capture_source_custody as custody, completed_source_media as media};
    use genesis_block_native::{BatchInput, GenesisTransaction, RelationalMutationGroup};
    use std::sync::atomic::AtomicBool;

    // Register before admission so a quarantine with uncertain persistence
    // denies this attempt even if the visible source row still says completed.
    let lease = crate::source_playback_lease::SourcePlaybackLease::register(
        std::sync::Arc::clone(storage),
        recording_id,
    )?;
    let manifest = media::completed_manifest(storage, project_id, recording_id)?;
    if !lease.is_available() {
        return Err("source export revoked".into());
    }
    let project = genesis_adapter::query(
        storage,
        "projects",
        &["storage_path"],
        vec![genesis_adapter::eq(
            "projects",
            "id",
            serde_json::json!(project_id),
        )],
        1,
    )?
    .into_iter()
    .next()
    .ok_or("project missing")?;
    let root = crate::desktop_playback::project_custody_root(
        data_root,
        &genesis_adapter::string(&project, "projects.storage_path")?,
    )
    .map_err(|e| e.code)?;
    let mut directory_handles = pin_ancestors(&root)?;
    let exports_dir = root.join("exports");
    let exports_handle = open_relative(
        directory_handles.last().ok_or("missing project root")?,
        std::ffi::OsStr::new("exports"),
        true,
        3,
        false,
    )?;
    let meta = exports_handle.metadata().map_err(|e| e.to_string())?;
    directory_handles.push(exports_handle);
    let canonical = std::fs::canonicalize(&exports_dir).map_err(|e| e.to_string())?;
    if is_reparse(&meta)
        || !meta.is_dir()
        || !crate::desktop_playback::normalized_path_inside(&canonical, &root)
    {
        return Err("source export directory is outside project custody".into());
    }
    if let Some(existing) = reuse_routed_exports(storage, data_root, &canonical, &manifest, &lease)?
    {
        return Ok(existing);
    }
    crate::disk_guard::ensure_room_for(&exports_dir, routed_export_bytes(&manifest.sources)?)?;
    // The unique directory is unpublished until the metadata transaction.
    // It remains at this path throughout; rename would invalidate pinning.
    let staging_path = exports_dir.join(format!("source-set-{}", Uuid::new_v4()));
    let set_handle = open_relative(
        directory_handles.last().ok_or("missing exports handle")?,
        staging_path.file_name().ok_or("missing source set name")?,
        true,
        2,
        false,
    )?;
    directory_handles.push(set_handle);
    // An uncommitted stage is deliberately retained on failure: deleting by
    // path after a reparse swap could delete somebody else's file.
    let outcome = (|| -> Result<Vec<AudioExport>, String> {
        let cancel = AtomicBool::new(false);
        let mut prepared = Vec::new();
        let mut held_source_files = Vec::new();
        let mut locked_outputs = Vec::new();
        for source in &manifest.sources {
            if !lease.is_available() {
                return Err("source export revoked".into());
            }
            let last = source
                .chunks
                .last()
                .ok_or("source export has no chunks")?
                .chunk
                .end_frame;
            let filename = format!("source-{}-epoch-{}.wav", source.id, source.epoch);
            let destination = staging_path.join(&filename);
            let mut file = open_relative(
                directory_handles
                    .last()
                    .ok_or("missing source set handle")?,
                std::ffi::OsStr::new(&filename),
                false,
                2,
                true,
            )?;
            let actual = crate::desktop_playback::final_path_from_handle(&file, &destination)
                .map_err(|e| e.code)?;
            if !crate::desktop_playback::normalized_path_inside(&actual, &destination)
                || !crate::desktop_playback::normalized_path_inside(&destination, &actual)
            {
                return Err("source export file identity changed before write".into());
            }
            let spec = hound::WavSpec {
                channels: 1,
                sample_rate: source.sample_rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            };
            let mut writer = hound::WavWriter::new(
                std::io::BufWriter::new(file.try_clone().map_err(|e| e.to_string())?),
                spec,
            )
            .map_err(|e| e.to_string())?;
            let mut expected_frame = 0i64;
            let mut written_frames = 0u64;
            for descriptor in &source.chunks {
                let c = &descriptor.chunk;
                if c.start_frame != expected_frame || c.end_frame <= c.start_frame {
                    return Err("source export has unproven or missing coverage".into());
                }
                if held_source_files.len()
                    >= crate::capture_source_custody::MAX_CAPTURE_SOURCE_FILE_HANDLES
                {
                    return Err("source export file handle limit".into());
                }
                let mut reader = media::open_verified_chunk(
                    storage,
                    data_root,
                    &manifest,
                    &source.id,
                    source.epoch,
                    c.sequence,
                    &cancel,
                )?;
                if !lease.is_available() {
                    return Err("source export revoked".into());
                }
                for sample in reader.samples::<i16>() {
                    written_frames = written_frames
                        .checked_add(1)
                        .ok_or("source export size overflow")?;
                    if written_frames
                        > u64::try_from(last).map_err(|_| "source export size invalid")?
                    {
                        return Err("source export exceeds declared frames".into());
                    }
                    writer
                        .write_sample(sample.map_err(|e| e.to_string())?)
                        .map_err(|e| e.to_string())?;
                }
                held_source_files.push(reader.into_inner().into_inner());
                expected_frame = c.end_frame;
            }
            if expected_frame <= 0
                || written_frames
                    != u64::try_from(expected_frame).map_err(|_| "source export size invalid")?
            {
                return Err("source export has unproven or missing coverage".into());
            }
            writer.finalize().map_err(|e| e.to_string())?;
            let (size, checksum) = digest_locked_file(&mut file)?;
            prepared.push((source.id.clone(), source.epoch, filename, size, checksum));
            locked_outputs.push(file);
        }
        if prepared.is_empty() {
            return Err("source export has no sources".into());
        }
        let published = staging_path.clone();
        before_publish()?;
        let result = custody::with_source_custody_gate(|| {
            if !lease.is_available() {
                return Err("source export revoked".into());
            }
            if custody::require_capture_source_access(storage, recording_id)? != manifest.frontier {
                return Err("source custody changed during export".into());
            }
            let published_root = std::fs::canonicalize(&published).map_err(|e| e.to_string())?;
            if !crate::desktop_playback::normalized_path_inside(&published_root, &canonical) {
                return Err("published source export escaped custody".into());
            }
            // Keep deny-write/delete handles alive through the DB commit so bytes
            // verified for publication cannot be replaced by another handle.
            for ((_, _, filename, size, checksum), file) in
                prepared.iter().zip(locked_outputs.iter_mut())
            {
                let path = published.join(filename);
                let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
                if is_reparse(&meta) || !meta.is_file() {
                    return Err("source export path changed".into());
                }
                let final_path = crate::desktop_playback::final_path_from_handle(file, &path)
                    .map_err(|e| e.code)?;
                if !crate::desktop_playback::normalized_path_inside(&final_path, &path)
                    || !crate::desktop_playback::normalized_path_inside(&path, &final_path)
                    || !crate::desktop_playback::normalized_path_inside(
                        &final_path,
                        &published_root,
                    )
                {
                    return Err("source export path escaped custody".into());
                }
                if digest_locked_file(file)? != (*size, checksum.clone()) {
                    return Err("source export bytes changed".into());
                }
            }
            let now = crate::now();
            let frontier =
                i64::try_from(manifest.frontier).map_err(|_| "source frontier overflow")?;
            let mut mutations = Vec::new();
            let mut exports = Vec::new();
            for (id, epoch, filename, size, checksum) in &prepared {
                let artifact_id = routed_artifact_id(project_id, recording_id, id, *epoch);
                let source = manifest
                    .sources
                    .iter()
                    .find(|source| source.id == *id && source.epoch == *epoch)
                    .ok_or("source export manifest changed")?;
                let path = published.join(filename).display().to_string();
                mutations.push(genesis_adapter::upsert(
                    "export_artifacts",
                    serde_json::json!({
                        "id":artifact_id,"project_id":project_id,"kind":"wav","file_path":path,
                        "source_layer_id":null,"created_at":now,
                    }),
                ));
                mutations.push(genesis_adapter::upsert("source_export_bindings", serde_json::json!({
                "id":artifact_id,"project_id":project_id,"recording_id":recording_id,
                    "source_id":id,"capture_epoch":epoch,"source_manifest_hash":routed_manifest_hash(source)?,"checksum":checksum,
                "byte_size":i64::try_from(*size).map_err(|_| "source export size overflow")?,
                "source_frontier":frontier,"created_at":now,
            })));
                exports.push(AudioExport {
                    kind: "wav",
                    file_path: path,
                });
            }
            before_commit()?;
            storage
                .commit_transaction(GenesisTransaction {
                    transaction_id: Uuid::new_v4().to_string(),
                    expected_frontier: Some(manifest.frontier),
                    relational: vec![RelationalMutationGroup {
                        namespace: genesis_adapter::NAMESPACE.into(),
                        mutations,
                    }],
                    graph: BatchInput {
                        nodes: vec![],
                        edges: vec![],
                    },
                    vectors: vec![],
                })
                .map_err(|e| e.to_string())?;
            Ok(exports)
        });
        // On uncertain DB commit do not delete the set: the transaction may
        // have committed. Unpublished sets require later safe reconciliation.
        result.map_err(|error| {
            format!(
                "{error}; retained source export set: {}",
                published.display()
            )
        })
    })();
    outcome.map_err(|error| {
        format!(
            "{error}; unpublished stage may be retained at {}",
            staging_path.display()
        )
    })
}

pub(crate) fn render_source_audio_channels(
    storage: &genesis_block_native::Storage,
    runtime: &crate::WhisperRuntime,
    project_id: &str,
    recording_id: &str,
) -> Result<Vec<AudioExport>, String> {
    render_source_audio_channels_with_commit(
        storage,
        runtime,
        project_id,
        recording_id,
        genesis_adapter::commit_rows,
    )
}

fn render_source_audio_channels_with_commit<F>(
    storage: &genesis_block_native::Storage,
    runtime: &crate::WhisperRuntime,
    project_id: &str,
    recording_id: &str,
    commit: F,
) -> Result<Vec<AudioExport>, String>
where
    F: FnOnce(
        &genesis_block_native::Storage,
        Vec<genesis_block_native::RelationalRowMutation>,
    ) -> Result<(), String>,
{
    render_source_audio_channels_with_hooks(
        storage,
        runtime,
        project_id,
        recording_id,
        commit,
        || Ok(()),
    )
}

fn render_source_audio_channels_with_hooks<F, B>(
    storage: &genesis_block_native::Storage,
    runtime: &crate::WhisperRuntime,
    project_id: &str,
    recording_id: &str,
    commit: F,
    before_prepare: B,
) -> Result<Vec<AudioExport>, String>
where
    F: FnOnce(
        &genesis_block_native::Storage,
        Vec<genesis_block_native::RelationalRowMutation>,
    ) -> Result<(), String>,
    B: FnOnce() -> Result<(), String>,
{
    let snapshot = source_channels(storage, project_id, recording_id)?;
    before_prepare()?;
    let exports_dir = snapshot.root.join("exports");
    std::fs::create_dir_all(&exports_dir)
        .map_err(|error| format!("create exports dir failed: {error}"))?;
    let source_bytes = snapshot.chunks.iter().map(|chunk| chunk.bytes).sum();
    crate::disk_guard::ensure_room_for(&exports_dir, source_bytes)?;
    let mut staging = ExportStage(
        exports_dir.join(format!(".audio-stage-{}", Uuid::new_v4())),
        false,
    );
    std::fs::create_dir(&staging.0)
        .map_err(|error| format!("create audio stage failed: {error}"))?;
    let multichannel = snapshot.channels.len() > 1;
    let stem: String = recording_id
        .chars()
        .take(8)
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '-' || character == '_' {
                character
            } else {
                '_'
            }
        })
        .collect();
    let mut prepared = Vec::new();
    for channel in &snapshot.channels {
        let mime = snapshot_mime(&snapshot, channel)?;
        let kind = if mime == "audio/wav" { "wav" } else { "mp3" };
        if multichannel && kind != "wav" {
            return Err(
                "multichannel source export ต้องเป็น WAV แยกช่อง; ไม่รวม/แปลงเสียงโดยปริยาย".into(),
            );
        }
        let filename = if multichannel {
            format!("audio-{stem}-{channel}.{kind}")
        } else {
            format!("audio-{stem}.{kind}")
        };
        let candidate = staging.0.join(&filename);
        if channel != "file" {
            stitch_snapshot_channel(&snapshot, channel, &candidate)?;
        } else {
            let source = snapshot_import_path(&snapshot)?;
            if matches!(mime, "audio/wav" | "audio/mpeg") {
                std::fs::copy(&source, &candidate)
                    .map_err(|error| format!("write audio stage failed: {error}"))?;
            } else {
                if snapshot.source == "desktop" || snapshot.source == "microphone" {
                    return Err("ไม่สามารถ transcode live capture ที่ไม่มี source file เดียวได้".into());
                }
                let limit = crate::disk_guard::writable_bytes(&candidate)
                    .unwrap_or(u64::MAX)
                    .min(MAX_TRANSCODE_BYTES);
                transcode_source(runtime, &source, &candidate, kind, limit)?;
            }
        }
        let (size, checksum) = digest_file(&candidate)?;
        prepared.push(PreparedAudio {
            channel: channel.clone(),
            kind,
            filename,
            size,
            checksum,
        });
    }
    // Repair/recovery may legitimately alter even a completed recording. Never
    // publish a set prepared from one ledger version as if it were the new one.
    if source_channels(storage, project_id, recording_id)? != snapshot {
        return Err(
            "audio source snapshot changed during export; retry after repair/recovery completes"
                .into(),
        );
    }
    let mut legacy_rollback = None;
    let published_dir = if multichannel {
        let mut hash = Sha256::new();
        hash.update((project_id.len() as u64).to_le_bytes());
        hash.update(project_id.as_bytes());
        hash.update((recording_id.len() as u64).to_le_bytes());
        hash.update(recording_id.as_bytes());
        for audio in &prepared {
            hash.update([0]);
            hash.update(audio.channel.as_bytes());
            hash.update([0]);
            hash.update(audio.kind.as_bytes());
            hash.update(audio.size.to_le_bytes());
            hash.update(audio.checksum.as_bytes());
        }
        let published = exports_dir.join(format!("audio-set-{:x}", hash.finalize()));
        if published.exists() {
            // An interrupted DB commit may leave the complete immutable set.
            // Reuse only verified bytes, never silently trust a damaged set.
            for audio in &prepared {
                let existing = published.join(&audio.filename);
                if std::fs::symlink_metadata(&existing)
                    .map_err(|error| error.to_string())?
                    .file_type()
                    .is_symlink()
                    || digest_file(&existing)? != (audio.size, audio.checksum.clone())
                {
                    return Err(
                        "existing audio export set does not match its content identity".into(),
                    );
                }
            }
        } else {
            std::fs::rename(&staging.0, &published)
                .map_err(|error| format!("publish audio set failed: {error}"))?;
        }
        published
    } else {
        let audio = prepared.first().ok_or("no source audio channels")?;
        let target = exports_dir.join(&audio.filename);
        let expected_id = format!("audio-export:{project_id}:{recording_id}:{}", audio.kind);
        let canonical_target = target.canonicalize().ok();
        for row in genesis_adapter::query_all(
            storage,
            "export_artifacts",
            &["id", "file_path"],
            vec![genesis_adapter::eq(
                "export_artifacts",
                "project_id",
                serde_json::json!(project_id),
            )],
        )? {
            let other_id = genesis_adapter::string(&row, "export_artifacts.id")?;
            let other_path =
                PathBuf::from(genesis_adapter::string(&row, "export_artifacts.file_path")?);
            let same_path = other_path == target
                || canonical_target
                    .as_ref()
                    .is_some_and(|path| other_path.canonicalize().ok().as_ref() == Some(path));
            if other_id != expected_id && same_path {
                return Err(
                    "legacy audio filename belongs to another export artifact; refusing overwrite"
                        .into(),
                );
            }
        }
        let previous = if target.exists() {
            if std::fs::symlink_metadata(&target)
                .map_err(|error| error.to_string())?
                .file_type()
                .is_symlink()
            {
                return Err("legacy audio export is a symbolic link".into());
            }
            let backup = staging.0.join("previous-export");
            std::fs::copy(&target, &backup)
                .map_err(|error| format!("backup previous export failed: {error}"))?;
            Some(backup)
        } else {
            None
        };
        std::fs::rename(staging.0.join(&audio.filename), &target)
            .map_err(|error| format!("publish audio export failed: {error}"))?;
        legacy_rollback = Some((target, previous));
        exports_dir
    };
    let metadata_result = (|| {
        let timestamp = crate::now();
        let mut mutations = Vec::new();
        let mut exports = Vec::new();
        for audio in prepared {
            let path = published_dir.join(audio.filename);
            let id = if multichannel {
                format!(
                    "audio-export:{project_id}:{recording_id}:{}:{}",
                    audio.channel, audio.kind
                )
            } else {
                format!("audio-export:{project_id}:{recording_id}:{}", audio.kind)
            };
            mutations.push(genesis_adapter::upsert("export_artifacts", serde_json::json!({
            "id":id, "project_id":project_id, "kind":audio.kind, "file_path":path.display().to_string(),
            "source_layer_id":null, "created_at":timestamp,
        })));
            exports.push(AudioExport {
                kind: audio.kind,
                file_path: path.display().to_string(),
            });
        }
        if multichannel {
            for kind in ["wav", "mp3"] {
                let legacy_id = format!("audio-export:{project_id}:{recording_id}:{kind}");
                if !genesis_adapter::query(
                    storage,
                    "export_artifacts",
                    &["id"],
                    vec![genesis_adapter::eq(
                        "export_artifacts",
                        "id",
                        serde_json::json!(legacy_id),
                    )],
                    1,
                )?
                .is_empty()
                {
                    mutations.push(genesis_adapter::delete("export_artifacts", &legacy_id));
                }
            }
        }
        commit(storage, mutations)?;
        Ok(exports)
    })();
    if let Err(error) = metadata_result {
        if let Some((target, previous)) = legacy_rollback {
            let rollback = if let Some(previous) = previous {
                std::fs::rename(previous, &target)
            } else {
                std::fs::remove_file(&target)
            };
            if let Err(rollback_error) = rollback {
                staging.1 = true;
                return Err(format!(
                    "{error}; audio rollback failed: {rollback_error}; recovery stage: {}",
                    staging.0.display()
                ));
            }
        }
        return Err(error);
    }
    metadata_result
}

/// The transcoder's own ceiling (`MAX_OUTPUT_BYTES` in `transcode_audio.py`).
const MAX_TRANSCODE_BYTES: u64 = u32::MAX as u64;

struct ExportStage(PathBuf, bool);
impl Drop for ExportStage {
    fn drop(&mut self) {
        if !self.1 {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

struct PreparedAudio {
    channel: String,
    kind: &'static str,
    filename: String,
    size: u64,
    checksum: String,
}

#[derive(Debug, PartialEq, Eq)]
struct SourceSnapshot {
    root: PathBuf,
    source: String,
    channels: Vec<String>,
    chunks: Vec<ValidatedChunk>,
}

#[derive(Debug, PartialEq, Eq)]
struct ValidatedChunk {
    id: String,
    ordinal: u32,
    path: String,
    start: i64,
    end: i64,
    bytes: u64,
    checksum: String,
}

fn snapshot_import_path(snapshot: &SourceSnapshot) -> Result<PathBuf, String> {
    let chunk = snapshot
        .chunks
        .iter()
        .find(|chunk| local_api::channel_of(&chunk.path) == "file")
        .ok_or("snapshot has no imported source")?;
    crate::audio_custody::resolve_chunk_path(&snapshot.root, &chunk.path)
        .ok_or_else(|| "validated source audio is no longer in project custody".into())
}

fn snapshot_mime(snapshot: &SourceSnapshot, channel: &str) -> Result<&'static str, String> {
    if channel == "file" {
        Ok(local_api::mime_for(&snapshot_import_path(snapshot)?))
    } else {
        Ok("audio/wav")
    }
}

/// Writes one live channel straight to `target`, chunk by chunk.
fn stitch_snapshot_channel(
    snapshot: &SourceSnapshot,
    channel: &str,
    target: &Path,
) -> Result<(), String> {
    let chunks = snapshot
        .chunks
        .iter()
        .filter(|chunk| local_api::channel_of(&chunk.path) == channel)
        .map(|chunk| (chunk.ordinal, chunk.path.clone()))
        .collect::<Vec<_>>();
    let mut file = std::fs::File::create(target)
        .map_err(|error| format!("write audio stage failed: {error}"))?;
    let missing = local_api::stitch_wav_into(
        &snapshot.root,
        &chunks,
        &mut file,
        local_api::MAX_WAV_DATA_BYTES,
    )
    .map_err(|error| format!("เตรียมไฟล์เสียงช่อง {channel} ส่งออกไม่สำเร็จ: {error:?}"))?;
    if missing > 0 {
        return Err(format!(
            "ไฟล์เสียงช่อง {channel} ยังไม่ครบ — หาย {missing} chunk"
        ));
    }
    Ok(())
}

fn digest_file(path: &Path) -> Result<(u64, String), String> {
    let mut file =
        std::fs::File::open(path).map_err(|error| format!("read export file failed: {error}"))?;
    let size = file.metadata().map_err(|error| error.to_string())?.len();
    let mut hash = Sha256::new();
    let mut buffer = [0u8; DIGEST_BUFFER_BYTES];
    loop {
        let count = file.read(&mut buffer).map_err(|error| error.to_string())?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
    }
    Ok((size, format!("{:x}", hash.finalize())))
}

fn source_channels(
    storage: &genesis_block_native::Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<SourceSnapshot, String> {
    let recording = crate::routed_media_access::require_legacy_media_source(storage, recording_id)?;
    if genesis_adapter::string(&recording, "recordings.project_id")? != project_id {
        return Err("การบันทึกไม่ได้อยู่ในโปรเจกต์นี้".into());
    }
    if genesis_adapter::string(&recording, "recordings.status")? != "completed" {
        return Err(
            "audio source is still changing; stop and finish the recording before exporting".into(),
        );
    }
    let source = genesis_adapter::string(&recording, "recordings.source")?;
    let project = project_row(storage, project_id)?;
    let root = PathBuf::from(genesis_adapter::string(&project, "projects.storage_path")?);
    let rows = genesis_adapter::query_all(
        storage,
        "audio_chunks",
        &[
            "id",
            "file_path",
            "sequence_no",
            "start_ms",
            "end_ms",
            "checksum",
        ],
        vec![genesis_adapter::eq(
            "audio_chunks",
            "recording_id",
            serde_json::json!(recording_id),
        )],
    )?;
    let mut paths = Vec::new();
    let mut chunks = Vec::new();
    let mut timelines = std::collections::BTreeMap::<&str, Vec<(u32, i64, i64)>>::new();
    for row in rows {
        let path = genesis_adapter::string(&row, "audio_chunks.file_path")?;
        let resolved = crate::audio_custody::resolve_chunk_path(&root, &path).ok_or_else(|| {
            format!("source audio chunk is missing or outside project custody: {path}")
        })?;
        let size = std::fs::metadata(&resolved)
            .map_err(|error| error.to_string())?
            .len();
        let channel = local_api::channel_of(&path);
        let start = genesis_adapter::integer(&row, "audio_chunks.start_ms")?;
        let end = genesis_adapter::integer(&row, "audio_chunks.end_ms")?;
        let ordinal = local_api::chunk_ordinal(&path)
            .unwrap_or(genesis_adapter::integer(&row, "audio_chunks.sequence_no")?.max(0) as u32);
        if channel != "file" {
            if start < 0 || end <= start {
                return Err(format!(
                    "audio timeline {channel} has invalid interval {start}..{end}"
                ));
            }
            let wav = hound::WavReader::open(&resolved)
                .map_err(|error| format!("read source WAV failed: {error}"))?;
            let rate = u128::from(wav.spec().sample_rate);
            let actual = u128::from(wav.duration()) * 1000;
            let declared = (end - start) as u128 * rate;
            if rate == 0 || actual.abs_diff(declared) > rate {
                return Err(format!("audio timeline {channel} duration does not match source PCM (allowing 1 ms ledger rounding)"));
            }
            timelines
                .entry(channel)
                .or_default()
                .push((ordinal, start, end));
        }
        chunks.push(ValidatedChunk {
            id: genesis_adapter::string(&row, "audio_chunks.id")?,
            ordinal,
            path: path.clone(),
            start,
            end,
            bytes: size,
            checksum: genesis_adapter::string(&row, "audio_chunks.checksum")?,
        });
        paths.push(path);
    }
    for (channel, mut intervals) in timelines {
        intervals.sort_by_key(|interval| interval.0);
        let mut expected = 0;
        let mut previous_ordinal = None;
        for (ordinal, start, end) in intervals {
            if start != expected || end <= start || previous_ordinal == Some(ordinal) {
                return Err(format!("audio timeline {channel} is noncontiguous or malformed at {start}..{end}; source gaps must not be compressed"));
            }
            expected = end;
            previous_ordinal = Some(ordinal);
        }
    }
    let channels = local_api::channels_of(&paths);
    if channels.is_empty() {
        return Err("recording has no audio channels".into());
    }
    chunks.sort_by(|left, right| {
        (left.ordinal, &left.path, &left.id).cmp(&(right.ordinal, &right.path, &right.id))
    });
    Ok(SourceSnapshot {
        root,
        source,
        channels,
        chunks,
    })
}

/// Exports the selected recording's locally playable source audio when it is
/// already WAV or MP3. The existing `export.render` job owns this call, so
/// audio and subtitle artifacts share the same durable retry boundary.
#[cfg(test)]
pub(crate) fn render_source_audio(
    storage: &genesis_block_native::Storage,
    runtime: &crate::WhisperRuntime,
    project_id: &str,
    recording_id: &str,
) -> Result<Option<AudioExport>, String> {
    if source_channels(storage, project_id, recording_id)?
        .channels
        .len()
        != 1
    {
        return Err("use the all-channel renderer for a multichannel recording".into());
    }
    render_source_audio_channels(storage, runtime, project_id, recording_id)
        .map(|exports| exports.into_iter().next())
}

fn project_row(
    storage: &genesis_block_native::Storage,
    project_id: &str,
) -> Result<serde_json::Value, String> {
    genesis_adapter::query(
        storage,
        "projects",
        &["storage_path"],
        vec![genesis_adapter::eq(
            "projects",
            "id",
            serde_json::json!(project_id),
        )],
        1,
    )?
    .into_iter()
    .next()
    .ok_or_else(|| format!("ไม่พบโปรเจกต์ {project_id}"))
}

fn transcode_source(
    runtime: &crate::WhisperRuntime,
    source_path: &std::path::Path,
    output_path: &std::path::Path,
    output_format: &str,
    output_limit: u64,
) -> Result<(), String> {
    let script = runtime
        .script
        .parent()
        .map(|parent| parent.join("transcode_audio.py"))
        .ok_or_else(|| "ไม่พบโฟลเดอร์ของ FUNG Python worker".to_string())?;
    let input = source_path.to_string_lossy().into_owned();
    let output = output_path.to_string_lossy().into_owned();
    let output_limit = output_limit.to_string();
    let args = [
        "--input",
        input.as_str(),
        "--output",
        output.as_str(),
        "--format",
        output_format,
        "--max-output-bytes",
        output_limit.as_str(),
    ];
    crate::run_python_worker(runtime, &script, &args, None, None, |_| {}).map(|_| ())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use genesis_block_native::{OpenOptions, Storage};
    use std::path::{Path, PathBuf};

    #[cfg(windows)]
    #[test]
    fn completed_routed_export_keeps_each_source_and_epoch_distinct() {
        let f = crate::completed_source_media::tests::Fixture::new(true);
        let exports = render_routed_source_audio_channels(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
        )
        .expect("completed routed sources should export separately");
        assert_eq!(exports.len(), 2);
        let mut samples = Vec::new();
        for export in exports {
            let mut wav = hound::WavReader::open(&export.file_path).unwrap();
            samples.push(wav.samples::<i16>().collect::<Result<Vec<_>, _>>().unwrap());
        }
        samples.sort();
        assert_eq!(samples, vec![vec![111], vec![222]]);
        let bindings = genesis_adapter::query_all(
            &f.storage,
            "source_export_bindings",
            &[
                "recording_id",
                "source_id",
                "capture_epoch",
                "checksum",
                "byte_size",
            ],
            vec![],
        )
        .unwrap();
        assert_eq!(bindings.len(), 2);
        for registration in &f.regs {
            assert!(bindings
                .iter()
                .any(
                    |row| row["source_export_bindings.recording_id"] == f.recording
                        && row["source_export_bindings.source_id"] == registration.id
                        && row["source_export_bindings.capture_epoch"] == registration.epoch
                ));
        }
    }

    #[cfg(windows)]
    #[test]
    fn completed_routed_export_retry_reuses_verified_files_without_new_stage() {
        let f = crate::completed_source_media::tests::Fixture::new(true);
        let first = render_routed_source_audio_channels(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
        )
        .unwrap();
        let dir = f
            .temp
            .path()
            .join("projects")
            .join("fixture")
            .join("exports");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let again = render_routed_source_audio_channels(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
        )
        .unwrap();
        assert_eq!(again, first);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn routed_export_quarantine_before_publication_fails_closed() {
        let f = crate::completed_source_media::tests::Fixture::new(true);
        let result = render_routed_source_audio_channels_with_hooks(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
            || {
                let attempt = crate::capture_source_custody::begin_source_commit(
                    &f.storage,
                    &Uuid::new_v4().to_string(),
                    "t",
                )?;
                crate::capture_source_custody::quarantine_capture_source(
                    &f.storage,
                    &attempt,
                    &f.regs[0].id,
                    "test-fault",
                )
            },
            || Ok(()),
        );
        assert!(result.is_err());
        assert!(
            genesis_adapter::query_all(&f.storage, "export_artifacts", &["id"], vec![])
                .unwrap()
                .is_empty()
        );
        let exports = f
            .temp
            .path()
            .join("projects")
            .join("fixture")
            .join("exports");
        let entries = std::fs::read_dir(exports)
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(entries.len(), 1);
        assert!(entries[0]
            .file_name()
            .to_string_lossy()
            .starts_with("source-set-"));
    }

    #[cfg(windows)]
    #[test]
    fn routed_export_keeps_source_file_locked_through_publication() {
        let f = crate::completed_source_media::tests::Fixture::new(true);
        let result = render_routed_source_audio_channels_with_hooks(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
            || {
                assert!(
                    std::fs::write(&f.paths[0], b"replacement").is_err(),
                    "verified input handle must deny write before publication"
                );
                Ok(())
            },
            || Ok(()),
        )
        .unwrap();
        assert_eq!(result.len(), 2);
    }

    #[cfg(windows)]
    #[test]
    fn routed_export_pins_ancestor_and_set_until_commit() {
        let f = crate::completed_source_media::tests::Fixture::new(true);
        let project = f.temp.path().join("projects").join("fixture");
        let exports = project.join("exports");
        let renamed_project = project.with_file_name("renamed-fixture");
        let renamed_exports = project.join("renamed-exports");
        let result = render_routed_source_audio_channels_with_hooks(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
            || {
                assert!(
                    std::fs::rename(&project, &renamed_project).is_err(),
                    "project ancestor must be pinned"
                );
                assert!(
                    std::fs::rename(&exports, &renamed_exports).is_err(),
                    "exports ancestor must be pinned"
                );
                let set = std::fs::read_dir(&exports)
                    .unwrap()
                    .next()
                    .unwrap()
                    .unwrap()
                    .path();
                assert!(
                    std::fs::rename(&set, exports.join("renamed-set")).is_err(),
                    "unpublished set must be pinned"
                );
                let output = std::fs::read_dir(&set)
                    .unwrap()
                    .next()
                    .unwrap()
                    .unwrap()
                    .path();
                assert!(
                    std::fs::write(&output, b"replacement").is_err(),
                    "output must deny competing writers"
                );
                assert!(
                    std::fs::remove_file(&output).is_err(),
                    "output must deny deletion through commit"
                );
                Ok(())
            },
            || Ok(()),
        )
        .unwrap();
        assert_eq!(result.len(), 2);
        // Prove the test filesystem did not already forbid ordinary directory
        // rename independent of our pins; restore immediately after checking.
        std::fs::rename(&project, &renamed_project).unwrap();
        std::fs::rename(&renamed_project, &project).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn routed_export_directory_pin_rejects_reparse_point() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        let link = dir.path().join("link");
        std::fs::create_dir(&target).unwrap();
        // Directory junction creation does not require symlink privilege.
        // Paths are passed as environment values, never interpolated as code.
        let status = std::process::Command::new("powershell.exe")
            .args(["-NoProfile", "-NonInteractive", "-Command", "New-Item -ItemType Junction -Path $env:FUNG_TEST_LINK -Target $env:FUNG_TEST_TARGET | Out-Null"])
            .env("FUNG_TEST_LINK", &link)
            .env("FUNG_TEST_TARGET", &target)
            .status().expect("launch PowerShell for junction fixture");
        assert!(status.success(), "junction fixture creation must succeed");
        assert!(is_reparse(&std::fs::symlink_metadata(&link).unwrap()));
        assert!(pin_directory(&link).is_err());
        let parent = pin_directory(dir.path()).unwrap();
        assert!(open_relative(&parent, std::ffi::OsStr::new("link"), true, 1, false).is_err());
        // Exercise an already-converted parent handle, not pathname traversal.
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::{
            FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ,
            FILE_SHARE_WRITE,
        };
        let converted = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(&link)
            .unwrap();
        assert!(open_relative(
            &converted,
            std::ffi::OsStr::new("unexpected.wav"),
            false,
            2,
            true
        )
        .is_err());
        assert!(!target.join("unexpected.wav").exists());
    }

    #[cfg(windows)]
    #[test]
    fn routed_export_stale_commit_retains_set_and_retry_reconciles() {
        let f = crate::completed_source_media::tests::Fixture::new(true);
        let result = render_routed_source_audio_channels_with_hooks(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
            || Ok(()),
            || {
                genesis_adapter::commit_rows(
                    &f.storage,
                    vec![genesis_adapter::upsert(
                        "audit_events",
                        serde_json::json!({
                            "id":Uuid::new_v4().to_string(),"project_id":f.project,"event_type":"test_concurrent_change",
                            "actor":"test","payload_json":{},"created_at":"t"
                        }),
                    )],
                )
            },
        );
        assert!(result.is_err());
        assert!(
            genesis_adapter::query_all(&f.storage, "export_artifacts", &["id"], vec![])
                .unwrap()
                .is_empty()
        );
        let exports = render_routed_source_audio_channels(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
        )
        .unwrap();
        assert_eq!(exports.len(), 2);
    }

    fn open_storage() -> (PathBuf, Storage) {
        let path = std::env::temp_dir().join(format!("fung-audio-export-test-{}", Uuid::new_v4()));
        let storage = Storage::open(OpenOptions {
            path: path.display().to_string(),
            page_cache_mb: Some(16),
            read_only: Some(false),
            vector_dim: Some(4),
            retention: None,
        })
        .unwrap();
        genesis_adapter::install(&storage).unwrap();
        (path, storage)
    }

    fn test_runtime() -> crate::WhisperRuntime {
        crate::WhisperRuntime {
            python: PathBuf::from("python-that-does-not-exist"),
            script: PathBuf::from("scripts/transcribe.py"),
            cuda_bin: PathBuf::new(),
        }
    }

    fn write_wav(path: &Path) {
        write_wav_values(path, &[0, 100, -100, 50]);
    }

    fn write_wav_values(path: &Path, values: &[i16]) {
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 16_000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut writer = hound::WavWriter::create(path, spec).unwrap();
        for sample in values {
            writer.write_sample(*sample).unwrap();
        }
        writer.finalize().unwrap();
    }

    /// A mono WAV of any length without writing it sample by sample: only the
    /// header and the first sample are written, the rest reads as silence.
    pub(crate) fn write_long_wav(path: &Path, rate: u32, first_sample: i16, frames: u32) {
        use std::io::Write;
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: rate,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut header = std::io::Cursor::new(Vec::new());
        hound::WavWriter::new(&mut header, spec)
            .unwrap()
            .finalize()
            .unwrap();
        let mut bytes = header.into_inner();
        let data = frames * 2;
        let size_field = bytes.len() - 4;
        let riff = (bytes.len() as u32 - 8) + data;
        bytes[4..8].copy_from_slice(&riff.to_le_bytes());
        bytes[size_field..].copy_from_slice(&data.to_le_bytes());
        let total = bytes.len() as u64 + u64::from(data);
        bytes.extend_from_slice(&first_sample.to_le_bytes());
        let mut file = std::fs::File::create(path).unwrap();
        file.write_all(&bytes).unwrap();
        file.set_len(total).unwrap();
    }

    /// A finished live capture of two 48 kHz channels in 8-second chunks. The
    /// first sample of every chunk is its ordinal.
    fn seed_long_capture(storage: &Storage, project_path: &Path, minutes: u32) {
        const CHUNK_SECONDS: u32 = 8;
        const RATE: u32 = 48_000;
        let chunks_dir = project_path.join("live/r1/chunks");
        std::fs::create_dir_all(&chunks_dir).unwrap();
        genesis_adapter::commit_rows(storage, vec![
            genesis_adapter::upsert("projects", serde_json::json!({"id":"p1","name":"Meeting","storage_path":project_path.display().to_string(),"active_recording_id":"r1","created_at":"t","updated_at":"t"})),
            genesis_adapter::upsert("recordings", serde_json::json!({"id":"r1","project_id":"p1","source":"desktop","input_path":null,"canonical_audio_path":chunks_dir.display().to_string(),"status":"completed","duration_ms":minutes * 60_000,"created_at":"t","updated_at":"t"})),
        ]).unwrap();
        let mut rows = Vec::new();
        for (lane, channel) in ["mic", "system"].into_iter().enumerate() {
            for index in 0..minutes * 60 / CHUNK_SECONDS {
                let path = chunks_dir.join(format!("{channel}-{:05}.wav", index + 1));
                write_long_wav(&path, RATE, index as i16 + 1, CHUNK_SECONDS * RATE);
                rows.push(genesis_adapter::upsert("audio_chunks", serde_json::json!({
                    "id":format!("{channel}-{index}"),"recording_id":"r1","sequence_no":index * 2 + lane as u32 + 1,
                    "file_path":path.display().to_string(),"start_ms":index * CHUNK_SECONDS * 1000,
                    "end_ms":(index + 1) * CHUNK_SECONDS * 1000,"byte_size":std::fs::metadata(&path).unwrap().len(),
                    "checksum":"fixture","created_at":"t","transcribed_at":"t"
                })));
            }
        }
        for batch in rows.chunks(200) {
            genesis_adapter::commit_rows(storage, batch.to_vec()).unwrap();
        }
    }

    fn assert_long_capture_exports(minutes: u32) {
        let (path, storage) = open_storage();
        seed_long_capture(&storage, &path.join("project"), minutes);
        let started = std::time::Instant::now();
        let exports = render_source_audio_channels(&storage, &test_runtime(), "p1", "r1");
        eprintln!("{minutes} min x 2 channels: {:?}", started.elapsed());
        let exports = exports.unwrap();
        assert_eq!(exports.len(), 2);
        for export in &exports {
            let mut wav = hound::WavReader::open(&export.file_path).unwrap();
            assert_eq!(wav.duration(), minutes * 60 * 48_000);
            for index in [0, 1, minutes * 60 / 8 - 1] {
                wav.seek(index * 8 * 48_000).unwrap();
                let sample = wav.samples::<i16>().next().unwrap().unwrap();
                assert_eq!(sample, index as i16 + 1, "chunk {index} is out of place");
            }
        }
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    #[ignore = "writes about 1.4 GB; run explicitly for CAP-04 evidence"]
    fn a_60_minute_two_channel_capture_exports() {
        assert_long_capture_exports(60);
    }

    #[test]
    #[ignore = "writes about 4.2 GB; run explicitly for CAP-04 evidence"]
    fn a_3_hour_two_channel_capture_exports() {
        assert_long_capture_exports(180);
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "writes about 2.1 GB; run explicitly for CAP-04 evidence"]
    fn a_1_hour_three_source_routed_capture_exports() {
        const MINUTE: i64 = 60 * 48_000;
        // Two-second chunks, as routed capture writes them: the number of
        // chunks, not only the bytes, is what a long meeting stresses.
        let f = crate::completed_source_media::tests::Fixture::build(3, 1800, 96_000, true);
        let started = std::time::Instant::now();
        crate::capture_source_custody::require_capture_source_access(&f.storage, &f.recording)
            .unwrap();
        eprintln!("one full ledger validation: {:?}", started.elapsed());
        let started = std::time::Instant::now();
        let exports = render_routed_source_audio_channels(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
        );
        eprintln!("60 min x 3 routed sources: {:?}", started.elapsed());
        let exports = exports.unwrap();
        assert_eq!(exports.len(), 3);
        let mut names = Vec::new();
        for export in &exports {
            let mut wav = hound::WavReader::open(&export.file_path).unwrap();
            assert_eq!(i64::from(wav.duration()), 60 * MINUTE);
            wav.seek(59 * MINUTE as u32).unwrap();
            names.push(wav.samples::<i16>().next().unwrap().unwrap());
        }
        names.sort();
        assert_eq!(names, [111, 222, 333]);
    }

    fn update_fixture_interval(storage: &Storage, source: &Path, start: i64, end: i64) {
        genesis_adapter::commit_rows(storage, vec![genesis_adapter::upsert("audio_chunks", serde_json::json!({
            "id":"c1", "recording_id":"r1", "sequence_no":1, "file_path":source.display().to_string(),
            "start_ms":start, "end_ms":end, "byte_size":std::fs::metadata(source).unwrap().len(),
            "checksum":"fixture", "created_at":"created", "transcribed_at":"transcribed",
        }))]).unwrap();
    }

    fn seed_wav(storage: &Storage, project_path: &Path) -> PathBuf {
        let source = project_path
            .join("live")
            .join("r1")
            .join("chunks")
            .join("mic-00001.wav");
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        write_wav(&source);
        genesis_adapter::commit_rows(
            storage,
            vec![
                genesis_adapter::upsert(
                    "projects",
                    serde_json::json!({
                        "id": "p1",
                        "name": "Meeting",
                        "storage_path": project_path.display().to_string(),
                        "active_recording_id": "r1",
                        "created_at": "project-created",
                        "updated_at": "project-updated",
                    }),
                ),
                genesis_adapter::upsert(
                    "recordings",
                    serde_json::json!({
                        "id": "r1",
                        "project_id": "p1",
                        "source": "desktop",
                        "input_path": null,
                        "canonical_audio_path": source.display().to_string(),
                        "status": "completed",
                        "duration_ms": 1,
                        "created_at": "recording-created",
                        "updated_at": "recording-updated",
                    }),
                ),
                genesis_adapter::upsert(
                    "audio_chunks",
                    serde_json::json!({
                        "id": "c1",
                        "recording_id": "r1",
                        "sequence_no": 1,
                        "file_path": source.display().to_string(),
                        "start_ms": 0,
                        "end_ms": 1,
                        "byte_size": std::fs::metadata(&source).unwrap().len(),
                        "checksum": "fixture",
                        "created_at": "chunk-created",
                        "transcribed_at": "chunk-transcribed",
                    }),
                ),
            ],
        )
        .unwrap();
        source
    }

    fn seed_import(
        storage: &Storage,
        project_path: &Path,
        file_name: &str,
        bytes: &[u8],
    ) -> PathBuf {
        let source = project_path.join("imports").join("r1").join(file_name);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(&source, bytes).unwrap();
        genesis_adapter::commit_rows(
            storage,
            vec![
                genesis_adapter::upsert(
                    "projects",
                    serde_json::json!({
                        "id": "p1",
                        "name": "Meeting",
                        "storage_path": project_path.display().to_string(),
                        "active_recording_id": "r1",
                        "created_at": "project-created",
                        "updated_at": "project-updated",
                    }),
                ),
                genesis_adapter::upsert(
                    "recordings",
                    serde_json::json!({
                        "id": "r1",
                        "project_id": "p1",
                        "source": "import",
                        "input_path": null,
                        "canonical_audio_path": source.display().to_string(),
                        "status": "completed",
                        "duration_ms": 1,
                        "created_at": "recording-created",
                        "updated_at": "recording-updated",
                    }),
                ),
                genesis_adapter::upsert(
                    "audio_chunks",
                    serde_json::json!({
                        "id": "c1",
                        "recording_id": "r1",
                        "sequence_no": 1,
                        "file_path": source.display().to_string(),
                        "start_ms": 0,
                        "end_ms": 1,
                        "byte_size": bytes.len(),
                        "checksum": "fixture",
                        "created_at": "chunk-created",
                        "transcribed_at": "chunk-transcribed",
                    }),
                ),
            ],
        )
        .unwrap();
        source
    }

    #[test]
    fn completed_capture_exports_while_asr_job_remains_running_and_decode_is_bounded() {
        let (path, storage) = open_storage();
        let project_path = path.join("project");
        let source = seed_wav(&storage, &project_path);
        genesis_adapter::commit_rows(&storage, vec![genesis_adapter::upsert("jobs", serde_json::json!({
            "id":"asr-job","project_id":"p1","type":"recording.capture","status":"running","progress":0,
            "input_refs_json":["r1"],"output_refs_json":[],"provider_id":null,"error_code":null,"error_message":null,
            "attempt_no":1,"started_at":"t","finished_at":null,"created_at":"t","updated_at":"t"
        }))]).unwrap();
        let bounded = local_api::stitch_wav_into(
            &project_path,
            &[(1, source.display().to_string())],
            &mut std::io::Cursor::new(Vec::new()),
            6,
        );
        assert!(
            matches!(bounded, Err(local_api::AudioError::Unsupported(message)) if message.contains("4 GiB"))
        );
        let exports = render_source_audio_channels(&storage, &test_runtime(), "p1", "r1").unwrap();
        assert_eq!(exports.len(), 1);
        assert!(Path::new(&exports[0].file_path).is_file());
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn active_capture_and_between_phase_source_mutation_cannot_publish_partial_exports() {
        for mode in 0..3 {
            let (path, storage) = open_storage();
            let project_path = path.join("project");
            let source = seed_wav(&storage, &project_path);
            if mode == 0 {
                genesis_adapter::commit_rows(&storage, vec![genesis_adapter::upsert("recordings", serde_json::json!({"id":"r1","project_id":"p1","source":"desktop","input_path":null,"canonical_audio_path":source.display().to_string(),"status":"recording","duration_ms":1,"created_at":"created","updated_at":"updated"}))]).unwrap();
            }
            let called = std::cell::Cell::new(false);
            let result = render_source_audio_channels_with_hooks(
                &storage,
                &test_runtime(),
                "p1",
                "r1",
                genesis_adapter::commit_rows,
                || {
                    called.set(true);
                    let new_path = source.with_file_name(if mode == 2 {
                        "mic-00001-repaired.wav"
                    } else {
                        "system-00001.wav"
                    });
                    write_wav_values(&new_path, &[2000, -2000, 3000, -3000]);
                    genesis_adapter::commit_rows(
                        &storage,
                        vec![genesis_adapter::upsert(
                            "audio_chunks",
                            serde_json::json!({"id":if mode==2 {"c1"}else{"c2"},"recording_id":"r1","sequence_no":if mode==2 {1}else{2},"file_path":new_path.display().to_string(),"start_ms":0,"end_ms":1,"byte_size":52,"checksum":"fixture","created_at":"created","transcribed_at":null}),
                        )],
                    )
                },
            );
            assert!(
                result.is_err(),
                "active or changed source must not publish a misleading set"
            );
            if mode == 0 {
                assert!(!called.get(), "active capture must fail before preparation");
            }
            assert!(
                genesis_adapter::query_all(&storage, "export_artifacts", &["id"], vec![])
                    .unwrap()
                    .is_empty()
            );
            drop(storage);
            let _ = std::fs::remove_dir_all(path);
        }
    }

    #[test]
    fn multichannel_metadata_failure_reuses_complete_set_and_preserves_legacy_until_commit() {
        let (path, storage) = open_storage();
        let project_path = path.join("project");
        seed_wav(&storage, &project_path);
        let legacy = render_source_audio_channels(&storage, &test_runtime(), "p1", "r1").unwrap();
        let legacy_bytes = std::fs::read(&legacy[0].file_path).unwrap();
        let system = project_path.join("live/r1/chunks/system-00001.wav");
        write_wav_values(&system, &[1234, -1234, 2345, -2345]);
        genesis_adapter::commit_rows(&storage, vec![
            genesis_adapter::upsert("audio_chunks", serde_json::json!({"id":"c2","recording_id":"r1","sequence_no":2,"file_path":system.display().to_string(),"start_ms":0,"end_ms":1,"byte_size":52,"checksum":"fixture","created_at":"created","transcribed_at":null})),
            genesis_adapter::upsert("export_artifacts", serde_json::json!({"id":"audio-export:p1:other:wav","project_id":"p1","kind":"wav","file_path":"unrelated.wav","source_layer_id":null,"created_at":"created"})),
        ]).unwrap();
        let failed = render_source_audio_channels_with_commit(
            &storage,
            &test_runtime(),
            "p1",
            "r1",
            |_, _| Err("injected metadata commit failure".into()),
        );
        assert!(failed.unwrap_err().contains("injected"));
        let rows =
            genesis_adapter::query_all(&storage, "export_artifacts", &["id"], vec![]).unwrap();
        assert_eq!(rows.len(), 2); // previous legacy + unrelated, no partial new set
        assert!(rows
            .iter()
            .any(|row| row["export_artifacts.id"] == "audio-export:p1:r1:wav"));
        let entries_before = std::fs::read_dir(project_path.join("exports"))
            .unwrap()
            .count();
        let exports = render_source_audio_channels(&storage, &test_runtime(), "p1", "r1").unwrap();
        assert_eq!(exports.len(), 2);
        assert_eq!(
            std::fs::read_dir(project_path.join("exports"))
                .unwrap()
                .count(),
            entries_before
        );
        assert_eq!(std::fs::read(&legacy[0].file_path).unwrap(), legacy_bytes);
        let rows =
            genesis_adapter::query_all(&storage, "export_artifacts", &["id"], vec![]).unwrap();
        assert_eq!(rows.len(), 3);
        assert!(!rows
            .iter()
            .any(|row| row["export_artifacts.id"] == "audio-export:p1:r1:wav"));
        assert!(rows
            .iter()
            .any(|row| row["export_artifacts.id"] == "audio-export:p1:other:wav"));
        let intact = std::fs::read(&exports[1].file_path).unwrap();
        std::fs::write(&exports[0].file_path, b"tampered").unwrap();
        assert!(
            render_source_audio_channels(&storage, &test_runtime(), "p1", "r1")
                .unwrap_err()
                .contains("content identity")
        );
        assert_eq!(std::fs::read(&exports[1].file_path).unwrap(), intact);
        assert_eq!(
            genesis_adapter::query_all(&storage, "export_artifacts", &["id"], vec![])
                .unwrap()
                .len(),
            3
        );
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn a_full_disk_and_a_publication_failure_are_honest_before_artifact_commit() {
        for disk_full in [false, true] {
            let (path, storage) = open_storage();
            let project_path = path.join("project");
            let source = seed_wav(&storage, &project_path);
            let mut _free = None;
            if disk_full {
                // One byte short of the source plus the reserve.
                let needed = std::fs::metadata(source).unwrap().len();
                _free = Some(crate::disk_guard::test_override::set(
                    &project_path,
                    needed + crate::disk_guard::MIN_FREE_BYTES_TO_CONTINUE - 1,
                ));
            } else {
                std::fs::write(project_path.join("exports"), b"unrelated existing file").unwrap();
            }
            let error =
                render_source_audio_channels(&storage, &test_runtime(), "p1", "r1").unwrap_err();
            if disk_full {
                assert!(error.contains("พื้นที่ดิสก์ไม่พอ"), "{error}");
            } else {
                assert_eq!(
                    std::fs::read(project_path.join("exports")).unwrap(),
                    b"unrelated existing file"
                );
            }
            assert!(
                genesis_adapter::query_all(&storage, "export_artifacts", &["id"], vec![])
                    .unwrap()
                    .is_empty()
            );
            drop(storage);
            let _ = std::fs::remove_dir_all(path);
        }
    }

    #[test]
    fn normal_fractional_millisecond_pcm_duration_is_not_rejected() {
        let (path, storage) = open_storage();
        let project_path = path.join("project");
        let source = seed_wav(&storage, &project_path);
        let spec = hound::WavSpec {
            channels: 1,
            sample_rate: 48000,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut wav = hound::WavWriter::create(&source, spec).unwrap();
        for _ in 0..256_772 {
            wav.write_sample(50i16).unwrap();
        }
        wav.finalize().unwrap();
        update_fixture_interval(&storage, &source, 0, 5349);
        let exports = render_source_audio_channels(&storage, &test_runtime(), "p1", "r1").unwrap();
        assert_eq!(
            hound::WavReader::open(&exports[0].file_path)
                .unwrap()
                .duration(),
            256_772
        );
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn export_rejects_live_timeline_gaps_and_initial_offsets() {
        for mode in 0..5 {
            let (path, storage) = open_storage();
            let project_path = path.join("project");
            let source = seed_wav(&storage, &project_path);
            if mode != 0 && mode != 4 {
                let (start, end) = match mode {
                    1 => (2000, 2001),
                    2 => (0, 0),
                    _ => (0, 1000),
                };
                update_fixture_interval(&storage, &source, start, end);
            } else {
                let second = source.with_file_name("mic-00002.wav");
                write_wav(&second);
                let start = if mode == 0 { 3000 } else { 0 };
                genesis_adapter::commit_rows(&storage, vec![genesis_adapter::upsert("audio_chunks", serde_json::json!({"id":"c2", "recording_id":"r1", "sequence_no":2, "file_path":second.display().to_string(), "start_ms":start, "end_ms":start+1, "byte_size":52,"checksum":"fixture","created_at":"created","transcribed_at":null}))]).unwrap();
            }
            let error =
                render_source_audio_channels(&storage, &test_runtime(), "p1", "r1").unwrap_err();
            assert!(error.contains("timeline"), "{error}");
            assert!(
                genesis_adapter::query_all(&storage, "export_artifacts", &["id"], vec![])
                    .unwrap()
                    .is_empty()
            );
            drop(storage);
            let _ = std::fs::remove_dir_all(path);
        }
    }

    #[test]
    fn failed_legacy_metadata_commit_preserves_previous_file_and_identity() {
        let (path, storage) = open_storage();
        let project_path = path.join("project");
        let source = seed_wav(&storage, &project_path);
        let previous = render_source_audio_channels(&storage, &test_runtime(), "p1", "r1").unwrap();
        let bytes = std::fs::read(&previous[0].file_path).unwrap();
        write_wav_values(&source, &[1234, -1234, 2345, -2345]);
        let failed = render_source_audio_channels_with_commit(
            &storage,
            &test_runtime(),
            "p1",
            "r1",
            |_, _| Err("injected metadata commit failure".into()),
        );
        assert!(failed.is_err());
        assert_eq!(std::fs::read(&previous[0].file_path).unwrap(), bytes);
        assert_eq!(
            genesis_adapter::query_all(&storage, "export_artifacts", &["id"], vec![])
                .unwrap()
                .len(),
            1
        );
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn multichannel_export_preserves_both_sources_and_retries_without_duplicate_artifacts() {
        let (path, storage) = open_storage();
        let project_path = path.join("project");
        seed_wav(&storage, &project_path);
        let system = project_path.join("live/r1/chunks/system-00001.wav");
        write_wav_values(&system, &[0, 2000, -2000, 1000]);
        genesis_adapter::commit_rows(
            &storage,
            vec![genesis_adapter::upsert(
                "audio_chunks",
                serde_json::json!({"id":"c2", "recording_id":"r1", "sequence_no":2,
                "file_path":system.display().to_string(), "start_ms":0, "end_ms":1,
                "byte_size":std::fs::metadata(&system).unwrap().len(), "checksum":"fixture",
                "created_at":"chunk-created", "transcribed_at":"chunk-transcribed"}),
            )],
        )
        .unwrap();
        let runtime = test_runtime();
        let exports = render_source_audio_channels(&storage, &runtime, "p1", "r1").unwrap();
        assert_eq!(
            exports.len(),
            2,
            "both microphone and system audio must survive export"
        );
        assert!(exports
            .iter()
            .any(|export| export.file_path.ends_with("-mic.wav")));
        assert!(exports
            .iter()
            .any(|export| export.file_path.ends_with("-system.wav")));
        for export in &exports {
            let source = if export.file_path.ends_with("-system.wav") {
                system.clone()
            } else {
                system.with_file_name("mic-00001.wav")
            };
            assert_eq!(
                std::fs::read(&export.file_path).unwrap(),
                std::fs::read(source).unwrap()
            );
        }
        assert_eq!(
            render_source_audio_channels(&storage, &runtime, "p1", "r1").unwrap(),
            exports
        );
        let artifacts =
            genesis_adapter::query_all(&storage, "export_artifacts", &["id"], vec![]).unwrap();
        assert_eq!(artifacts.len(), 2);
        assert!(artifacts
            .iter()
            .any(|row| row["export_artifacts.id"] == "audio-export:p1:r1:mic:wav"));
        assert!(artifacts
            .iter()
            .any(|row| row["export_artifacts.id"] == "audio-export:p1:r1:system:wav"));
        assert_eq!(
            std::fs::read_dir(project_path.join("exports"))
                .unwrap()
                .count(),
            1
        );
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn missing_second_channel_does_not_publish_the_first_channel() {
        let (path, storage) = open_storage();
        let project_path = path.join("project");
        seed_wav(&storage, &project_path);
        genesis_adapter::commit_rows(&storage, vec![genesis_adapter::upsert("audio_chunks",
            serde_json::json!({"id":"c2", "recording_id":"r1", "sequence_no":2,
                "file_path":project_path.join("live/r1/chunks/system-00001.wav").display().to_string(),
                "start_ms":0, "end_ms":1, "byte_size":52, "checksum":"fixture",
                "created_at":"chunk-created", "transcribed_at":null}))]).unwrap();
        assert!(render_source_audio_channels(&storage, &test_runtime(), "p1", "r1").is_err());
        assert!(
            genesis_adapter::query_all(&storage, "export_artifacts", &["id"], vec![])
                .unwrap()
                .is_empty()
        );
        assert!(!project_path.join("exports").exists());
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn live_wav_chunks_export_once_and_record_a_wav_artifact() {
        let (path, storage) = open_storage();
        let project_path = path.join("project");
        let source = seed_wav(&storage, &project_path);

        let runtime = test_runtime();
        let export = render_source_audio(&storage, &runtime, "p1", "r1")
            .unwrap()
            .unwrap();
        assert_eq!(export.kind, "wav");
        assert_eq!(
            std::fs::read(&export.file_path).unwrap(),
            std::fs::read(source).unwrap()
        );

        let artifact = genesis_adapter::query(
            &storage,
            "export_artifacts",
            &["kind", "file_path"],
            vec![genesis_adapter::eq(
                "export_artifacts",
                "id",
                serde_json::json!("audio-export:p1:r1:wav"),
            )],
            1,
        )
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(artifact["export_artifacts.kind"], "wav");
        assert_eq!(artifact["export_artifacts.file_path"], export.file_path);

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn unsupported_source_format_fails_without_runtime_and_does_not_fabricate_an_extension() {
        let (path, storage) = open_storage();
        let project_path = path.join("project");
        let _source = seed_import(&storage, &project_path, "meeting.m4a", b"not-decoded-audio");

        let runtime = test_runtime();
        let error = render_source_audio(&storage, &runtime, "p1", "r1").unwrap_err();
        assert!(error.contains("FUNG Python runtime is missing"));
        assert!(
            genesis_adapter::query(&storage, "export_artifacts", &["id"], vec![], 10,)
                .unwrap()
                .is_empty()
        );

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn imported_mp3_is_copied_and_recorded_as_an_mp3_artifact() {
        let (path, storage) = open_storage();
        let project_path = path.join("project");
        let source = seed_import(&storage, &project_path, "meeting.mp3", b"fixture-mp3");

        let runtime = test_runtime();
        let export = render_source_audio(&storage, &runtime, "p1", "r1")
            .unwrap()
            .unwrap();
        assert_eq!(export.kind, "mp3");
        assert_eq!(
            std::fs::read(&export.file_path).unwrap(),
            std::fs::read(source).unwrap()
        );

        let artifact = genesis_adapter::query(
            &storage,
            "export_artifacts",
            &["kind", "file_path"],
            vec![genesis_adapter::eq(
                "export_artifacts",
                "id",
                serde_json::json!("audio-export:p1:r1:mp3"),
            )],
            1,
        )
        .unwrap()
        .pop()
        .unwrap();
        assert_eq!(artifact["export_artifacts.kind"], "mp3");
        assert_eq!(artifact["export_artifacts.file_path"], export.file_path);

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }
}
