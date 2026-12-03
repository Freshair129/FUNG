//! Transcript export: turning stored transcript segments into `.srt`, `.vtt`,
//! plain-text `.txt` and `.json` files beside the recording they describe.
//! All four are rendered from one prepared cue list, so they always agree.
//!
//! `export_artifacts.kind` has accepted `'srt'` and `'vtt'` since the schema
//! was written and the UI has offered an export button for as long, but
//! `export.render` was in the job engine's *inert* list — a button that filed
//! a row nothing would ever run. This module is what makes it real.
//!
//! # Why the formatting is not trivial
//!
//! Both formats are line-oriented and neither escapes anything by default,
//! so transcript text can terminate or reinterpret the structure around it:
//!
//! * **A blank line ends a cue in SRT.** Text containing one splits a cue in
//!   two, and every cue after it in the file shifts — the numbering no longer
//!   matches, and most players stop there. Internal blank lines are collapsed.
//! * **`<` starts markup in VTT.** A transcript reading `a < b` becomes an
//!   unterminated tag. `&`, `<` and `>` are escaped; SRT, which has no markup,
//!   is left alone.
//! * **`-->` inside cue text** is how both formats recognise a timing line.
//!   It is rewritten in the text so a parser cannot mistake it for one.
//! * **Zero-length cues do not display.** faster-whisper can emit `end ==
//!   start` on a very short utterance, and a cue no player shows is a line of
//!   the meeting silently missing from the file.
//!
//! Each of these has a test, because each produces a file that opens fine and
//! is quietly wrong — the failure mode is a viewer who never learns that the
//! last forty minutes are not there.

use std::path::PathBuf;

use serde::Serialize;
#[cfg(test)]
use uuid::Uuid;

use crate::genesis_adapter;

/// The engine's single-read page size. Segment reads go through
/// `genesis_adapter::query_all`, which pages past it; this remains the bound
/// for reads that genuinely want at most one page (speaker names).
const SEGMENT_READ_CAP: u32 = crate::genesis_adapter::ROW_CAP;

/// Shortest cue this will write. A zero-length cue is not displayed by any
/// player, so an utterance whose start and end coincide would vanish from a
/// file that otherwise looks complete.
const MIN_CUE_MS: i64 = 40;

/// One subtitle cue, already resolved and ordered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Cue {
    pub(crate) start_ms: i64,
    pub(crate) end_ms: i64,
    /// `None` for a recording whose segments carry no speaker — every file
    /// import, until diarization runs.
    pub(crate) speaker: Option<String>,
    pub(crate) text: String,
}

/// What a completed render produced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct SubtitleExport {
    pub(crate) srt_path: String,
    pub(crate) vtt_path: String,
    pub(crate) txt_path: String,
    pub(crate) json_path: String,
    pub(crate) cue_count: usize,
}

/// `HH:MM:SS` plus a separated millisecond field. SRT uses a comma, WebVTT a
/// full stop; nothing else differs, so the split is the only parameter.
///
/// Hours are not clamped to two digits: a player that mis-reads `100:00:00`
/// is a better outcome than silently exporting a 100-hour recording as if it
/// were four.
fn timecode(ms: i64, millis_separator: char) -> String {
    let ms = ms.max(0);
    format!(
        "{:02}:{:02}:{:02}{}{:03}",
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60,
        millis_separator,
        ms % 1000
    )
}

/// Collapses everything that could terminate or restructure a cue.
///
/// Applied to both formats: line handling is identical, and only the escaping
/// that follows differs.
fn flatten_cue_text(text: &str) -> String {
    // A literal arrow in the text is how a parser recognises a timing line.
    // Replaced rather than escaped, since neither format defines an escape
    // for it. Joining inserts a space, so it cannot create a new arrow.
    join_lines(text).replace("-->", "→")
}

/// One line per segment: trimmed lines, blank lines dropped, joined with a
/// space. Shared by every format so a segment reads the same in all four.
fn join_lines(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// A speaker label worth printing, or `None` for a missing or blank one.
fn speaker_label(cue: &Cue) -> Option<&str> {
    cue.speaker
        .as_deref()
        .map(str::trim)
        .filter(|speaker| !speaker.is_empty())
}

/// WebVTT cue text is markup: `<` opens a tag and `&` opens an entity.
fn escape_vtt(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Normalises order and durations so both writers see the same cues.
///
/// Sorting is not assumed of the storage engine: `query_relational` makes no
/// ordering guarantee, and a subtitle file whose cues are out of order is
/// rejected outright by some players and silently mis-rendered by others.
fn prepare(mut cues: Vec<Cue>) -> Vec<Cue> {
    cues.retain(|cue| !join_lines(&cue.text).is_empty());
    cues.sort_by_key(|cue| (cue.start_ms, cue.end_ms));
    for cue in &mut cues {
        if cue.end_ms < cue.start_ms + MIN_CUE_MS {
            cue.end_ms = cue.start_ms + MIN_CUE_MS;
        }
    }
    cues
}

/// SubRip. Cues numbered from 1, blank line between each, CRLF-free.
///
/// The speaker, when there is one, is prefixed into the text: SRT has no
/// speaker field, and `Name: text` is the convention players and humans both
/// already read.
pub(crate) fn to_srt(cues: &[Cue]) -> String {
    let cues = prepare(cues.to_vec());
    let mut out = String::new();
    for (index, cue) in cues.iter().enumerate() {
        let text = flatten_cue_text(&cue.text);
        let line = match speaker_label(cue) {
            Some(speaker) => format!("{speaker}: {text}"),
            None => text,
        };
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            index + 1,
            timecode(cue.start_ms, ','),
            timecode(cue.end_ms, ','),
            line
        ));
    }
    out
}

/// WebVTT. Speakers become voice spans, which is the format's own mechanism
/// and lets a player style or filter by speaker instead of treating the name
/// as part of what was said.
pub(crate) fn to_vtt(cues: &[Cue]) -> String {
    let cues = prepare(cues.to_vec());
    let mut out = String::from("WEBVTT\n\n");
    for cue in cues.iter() {
        let text = escape_vtt(&flatten_cue_text(&cue.text));
        let line = match speaker_label(cue) {
            Some(speaker) => format!("<v {}>{}</v>", escape_vtt(speaker), text),
            None => text,
        };
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            timecode(cue.start_ms, '.'),
            timecode(cue.end_ms, '.'),
            line
        ));
    }
    out
}

/// `[hh:mm:ss]` from the cue start, truncated to the second. Hours carry past
/// two digits for the same reason [`timecode`] does.
fn clock(ms: i64) -> String {
    let seconds = ms.max(0) / 1000;
    format!(
        "[{:02}:{:02}:{:02}]",
        seconds / 3600,
        (seconds / 60) % 60,
        seconds % 60
    )
}

/// Optional facts printed above a plain-text transcript. Only what storage
/// actually holds: recordings have no title column, so the project name is
/// labelled as the project's, not passed off as the recording's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TextHeader {
    pub(crate) project_name: Option<String>,
    pub(crate) recorded_at: Option<String>,
}

/// Plain text: an optional header, a blank line, then one
/// `[hh:mm:ss] Speaker: text` line per cue. UTF-8, LF only.
pub(crate) fn to_txt(cues: &[Cue], header: &TextHeader) -> String {
    let cues = prepare(cues.to_vec());
    let mut out = String::new();
    let facts = [
        ("โครงการ", header.project_name.as_deref()),
        ("บันทึกเมื่อ", header.recorded_at.as_deref()),
    ];
    let mut wrote_header = false;
    for (label, value) in facts {
        let value = value.map(join_lines).filter(|value| !value.is_empty());
        if let Some(value) = value {
            out.push_str(&format!("{label}: {value}\n"));
            wrote_header = true;
        }
    }
    if wrote_header {
        out.push('\n');
    }
    for cue in &cues {
        let text = join_lines(&cue.text);
        match speaker_label(cue) {
            Some(speaker) => out.push_str(&format!(
                "{} {}: {}\n",
                clock(cue.start_ms),
                join_lines(speaker),
                text
            )),
            None => out.push_str(&format!("{} {}\n", clock(cue.start_ms), text)),
        }
    }
    out
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonTranscript<'a> {
    version: u32,
    recording_id: &'a str,
    segments: Vec<JsonSegment>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct JsonSegment {
    start_ms: i64,
    end_ms: i64,
    speaker: Option<String>,
    text: String,
}

/// JSON transcript, version 1. Key order follows the struct declarations,
/// so the output is byte-stable for the same cues. Pretty-printed with a
/// trailing LF.
pub(crate) fn to_json(recording_id: &str, cues: &[Cue]) -> Result<String, String> {
    let segments = prepare(cues.to_vec())
        .into_iter()
        .map(|cue| JsonSegment {
            start_ms: cue.start_ms,
            end_ms: cue.end_ms,
            speaker: speaker_label(&cue).map(join_lines),
            text: join_lines(&cue.text),
        })
        .collect();
    let mut out = serde_json::to_string_pretty(&JsonTranscript {
        version: 1,
        recording_id,
        segments,
    })
    .map_err(|error| format!("serialize transcript json failed: {error}"))?;
    out.push('\n');
    Ok(out)
}

/// Reads one recording's segments whole, with speaker names resolved, in
/// playback order.
#[cfg(test)]
pub(crate) fn load_cues(
    storage: &genesis_block_native::Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<Vec<Cue>, String> {
    load_cues_named(storage, project_id, recording_id, None)
}

/// [`load_cues`] where `names` (speaker id to label) wins over the
/// project-level `speakers.display_name`.
pub(crate) fn load_cues_named(
    storage: &genesis_block_native::Storage,
    project_id: &str,
    recording_id: &str,
    names: Option<&std::collections::HashMap<String, String>>,
) -> Result<Vec<Cue>, String> {
    let speaker_names: std::collections::HashMap<String, String> = genesis_adapter::query(
        storage,
        "speakers",
        &["id", "display_name"],
        vec![genesis_adapter::eq(
            "speakers",
            "project_id",
            serde_json::json!(project_id),
        )],
        SEGMENT_READ_CAP,
    )?
    .into_iter()
    .filter_map(|row| {
        Some((
            row.get("speakers.id")?.as_str()?.to_string(),
            row.get("speakers.display_name")?.as_str()?.to_string(),
        ))
    })
    .collect();

    // `query_all` pages past the engine's single-read ceiling, so the file
    // written is always the whole transcript — the truncated-but-silent
    // export this read used to refuse against cannot happen.
    let rows = genesis_adapter::query_all(
        storage,
        "transcript_segments",
        &["id", "speaker_id", "start_ms", "end_ms", "text"],
        vec![genesis_adapter::eq(
            "transcript_segments",
            "recording_id",
            serde_json::json!(recording_id),
        )],
    )?;

    let mut cues: Vec<Cue> = rows
        .into_iter()
        .filter_map(|row| {
            Some(Cue {
                start_ms: row.get("transcript_segments.start_ms")?.as_i64()?,
                end_ms: row.get("transcript_segments.end_ms")?.as_i64()?,
                speaker: row
                    .get("transcript_segments.speaker_id")
                    .and_then(serde_json::Value::as_str)
                    .and_then(|id| {
                        names
                            .and_then(|names| names.get(id))
                            .or_else(|| speaker_names.get(id))
                    })
                    .cloned(),
                text: row
                    .get("transcript_segments.text")?
                    .as_str()
                    .unwrap_or_default()
                    .to_string(),
            })
        })
        .collect();
    // Paged reads come back in primary-key order, which is unrelated to
    // playback order for UUID ids; a subtitle file needs its cues in time.
    cues.sort_by_key(|cue| cue.start_ms);
    Ok(cues)
}

/// Writes `.srt`, `.vtt`, `.txt` and `.json` for one recording and records
/// all four in `export_artifacts`.
///
/// Idempotent: the filenames derive from the recording id, so a second run
/// overwrites the first rather than accumulating `-1`, `-2` copies. That
/// matters because the job engine retries.
#[cfg(test)]
pub(crate) fn render_subtitles(
    storage: &genesis_block_native::Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<SubtitleExport, String> {
    render_subtitles_named(storage, project_id, recording_id, None)
}

/// [`render_subtitles`] with optional per-speaker label overrides (speaker id
/// to label), used only for exports the owner asked to name. Named files get
/// their own `-named` stem so an anonymous export never carries a name and a
/// later anonymous run never silently replaces the named one.
pub(crate) fn render_subtitles_named(
    storage: &genesis_block_native::Storage,
    project_id: &str,
    recording_id: &str,
    names: Option<&std::collections::HashMap<String, String>>,
) -> Result<SubtitleExport, String> {
    let names = names.filter(|names| !names.is_empty());
    let cues = load_cues_named(storage, project_id, recording_id, names)?;
    if cues.is_empty() {
        return Err("ยังไม่มี transcript ของการบันทึกนี้ — ถอดเสียงก่อนจึงจะส่งออกซับไตเติลได้".to_string());
    }

    let storage_path = project_storage_dir(storage, project_id)?;
    let exports_dir = storage_path.join("exports");
    std::fs::create_dir_all(&exports_dir)
        .map_err(|error| format!("create exports dir failed: {error}"))?;

    let stem = format!(
        "transcript-{}{}",
        &recording_id[..8.min(recording_id.len())],
        if names.is_some() { "-named" } else { "" }
    );
    let srt_path = exports_dir.join(format!("{stem}.srt"));
    let vtt_path = exports_dir.join(format!("{stem}.vtt"));
    let txt_path = exports_dir.join(format!("{stem}.txt"));
    let json_path = exports_dir.join(format!("{stem}.json"));
    let header = text_header(storage, project_id, recording_id)?;
    let json = to_json(recording_id, &cues)?;

    // Every file is staged as `<name>.tmp` and renamed into place only once
    // all four have been written, and the artifact rows are committed only
    // after every rename succeeded. A failed write removes the staged temps
    // and leaves the previous files and rows untouched, so a ledger row never
    // points at a missing file. A rename failing partway can leave a mix of
    // new and previous files at the same paths, but every path still exists.
    let outputs = [
        ("srt", &srt_path, to_srt(&cues)),
        ("vtt", &vtt_path, to_vtt(&cues)),
        ("txt", &txt_path, to_txt(&cues, &header)),
        ("json", &json_path, json),
    ];
    let staged: Vec<PathBuf> = outputs
        .iter()
        .map(|(_, path, _)| {
            let mut name = path.as_os_str().to_owned();
            name.push(".tmp");
            PathBuf::from(name)
        })
        .collect();
    let remove_staged = || {
        for temp in &staged {
            let _ = std::fs::remove_file(temp);
        }
    };
    for ((kind, _, body), temp) in outputs.iter().zip(&staged) {
        if let Err(error) = std::fs::write(temp, body) {
            remove_staged();
            return Err(format!("write {kind} failed: {error}"));
        }
    }
    for ((kind, path, _), temp) in outputs.iter().zip(&staged) {
        if let Err(error) = std::fs::rename(temp, path) {
            remove_staged();
            return Err(format!("publish {kind} failed: {error}"));
        }
    }

    // Deterministic ids, following `audio-export:` in `audio_export.rs`: a
    // retry upserts the same four rows instead of adding four more.
    let timestamp = crate::now();
    let rows = outputs
        .iter()
        .map(|(kind, path, _)| {
            genesis_adapter::upsert(
                "export_artifacts",
                serde_json::json!({"id": format!("transcript-export:{project_id}:{stem}:{kind}"), "project_id": project_id, "kind": kind, "file_path": path.display().to_string(), "source_layer_id": null, "created_at": timestamp}),
            )
        })
        .collect();
    genesis_adapter::commit_rows(storage, rows)?;

    Ok(SubtitleExport {
        srt_path: srt_path.display().to_string(),
        vtt_path: vtt_path.display().to_string(),
        txt_path: txt_path.display().to_string(),
        json_path: json_path.display().to_string(),
        cue_count: cues.len(),
    })
}

/// Project name and recording time for the plain-text header, each only when
/// storage has a non-empty value.
fn text_header(
    storage: &genesis_block_native::Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<TextHeader, String> {
    let read = |table: &str, column: &str, id: &str| -> Result<Option<String>, String> {
        Ok(genesis_adapter::query(
            storage,
            table,
            &[column],
            vec![genesis_adapter::eq(table, "id", serde_json::json!(id))],
            1,
        )?
        .first()
        .and_then(|row| row.get(format!("{table}.{column}")))
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string))
    };
    Ok(TextHeader {
        project_name: read("projects", "name", project_id)?,
        recorded_at: read("recordings", "created_at", recording_id)?,
    })
}

/// One row of `export_artifacts`, for the UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportArtifact {
    pub(crate) id: String,
    pub(crate) kind: String,
    pub(crate) file_path: String,
    pub(crate) created_at: String,
}

/// Lists a project's exports from the durable artifact inventory, newest first.
///
/// The inventory can grow across repeated exports and retries, so this read
/// must page just like the transcript readers. `export_artifacts` was already
/// the table for it — it just had no whole-read helper.
fn list_export_artifacts_from_storage(
    storage: &std::sync::Arc<genesis_block_native::Storage>,
    project_id: &str,
) -> Result<Vec<ExportArtifact>, String> {
    crate::capture_source_custody::with_source_custody_gate(|| {
        let frontier = storage.txn_frontier();
        let mut artifacts: Vec<ExportArtifact> = genesis_adapter::query_all(
            storage,
            "export_artifacts",
            &["id", "kind", "file_path", "created_at"],
            vec![genesis_adapter::eq(
                "export_artifacts",
                "project_id",
                serde_json::json!(project_id),
            )],
        )?
        .into_iter()
        .filter_map(|row| {
            Some(ExportArtifact {
                id: row.get("export_artifacts.id")?.as_str()?.to_string(),
                kind: row.get("export_artifacts.kind")?.as_str()?.to_string(),
                file_path: row.get("export_artifacts.file_path")?.as_str()?.to_string(),
                created_at: row
                    .get("export_artifacts.created_at")?
                    .as_str()?
                    .to_string(),
            })
        })
        .collect();
        let bindings = genesis_adapter::query_all(
            storage,
            "source_export_bindings",
            &[
                "id",
                "project_id",
                "recording_id",
                "source_id",
                "capture_epoch",
            ],
            vec![genesis_adapter::eq(
                "source_export_bindings",
                "project_id",
                serde_json::json!(project_id),
            )],
        )?;
        let mut bound = std::collections::HashMap::new();
        let mut leases = std::collections::HashMap::new();
        for row in bindings {
            let id = genesis_adapter::string(&row, "source_export_bindings.id")?;
            let recording = genesis_adapter::string(&row, "source_export_bindings.recording_id")?;
            let source = genesis_adapter::string(&row, "source_export_bindings.source_id")?;
            let epoch = genesis_adapter::integer(&row, "source_export_bindings.capture_epoch")?;
            if genesis_adapter::string(&row, "source_export_bindings.project_id")? != project_id
                || bound.contains_key(&id)
                || !artifacts.iter().any(|artifact| artifact.id == id)
            {
                return Err("source export binding is inconsistent".into());
            }
            let sources = genesis_adapter::query(
                storage,
                "capture_sources",
                &["project_id", "recording_id", "capture_epoch", "state"],
                vec![genesis_adapter::eq(
                    "capture_sources",
                    "id",
                    serde_json::json!(source),
                )],
                1,
            )?;
            let source_row = sources
                .first()
                .ok_or("source export binding references missing source")?;
            if genesis_adapter::string(source_row, "capture_sources.project_id")? != project_id
                || genesis_adapter::string(source_row, "capture_sources.recording_id")? != recording
                || genesis_adapter::integer(source_row, "capture_sources.capture_epoch")? != epoch
            {
                return Err("source export binding identity changed".into());
            }
            let recordings = genesis_adapter::query(
                storage,
                "recordings",
                &["project_id", "status", "source"],
                vec![genesis_adapter::eq(
                    "recordings",
                    "id",
                    serde_json::json!(recording),
                )],
                1,
            )?;
            let recording_row = recordings
                .first()
                .ok_or("source export recording missing")?;
            if genesis_adapter::string(recording_row, "recordings.project_id")? != project_id
                || genesis_adapter::string(recording_row, "recordings.source")? != "routed_endpoint"
            {
                return Err("source export recording identity changed".into());
            }
            let hidden = genesis_adapter::string(source_row, "capture_sources.state")?
                == "quarantined"
                || genesis_adapter::string(recording_row, "recordings.status")? == "partial";
            if !hidden {
                if !leases.contains_key(&recording) {
                    leases.insert(
                        recording.clone(),
                        crate::source_playback_lease::SourcePlaybackLease::register(
                            std::sync::Arc::clone(storage),
                            &recording,
                        )?,
                    );
                }
                let lease = leases
                    .get(&recording)
                    .ok_or("source export lease missing")?;
                crate::capture_source_custody::require_capture_source_access(storage, &recording)?;
                if !lease.is_available() {
                    return Err("source export revoked".into());
                }
            }
            bound.insert(id, hidden);
        }
        for artifact in &artifacts {
            if artifact.id.starts_with("audio-source:") && !bound.contains_key(&artifact.id) {
                return Err("source export artifact lacks provenance binding".into());
            }
        }
        artifacts.retain(|artifact| !bound.get(&artifact.id).copied().unwrap_or(false));
        if storage.txn_frontier() != frontier {
            return Err("source export inventory changed during read".into());
        }
        // Newest first: the query engine guarantees no order, and the only thing
        // a user wants after an export is the one that just ran.
        artifacts.sort_by(|left, right| right.created_at.cmp(&left.created_at));
        Ok(artifacts)
    })
}

/// Lists a project's exports, newest first.
///
/// Without this the feature is only half-delivered: the job completes, the
/// files exist, and nothing in the app can say where. `export_artifacts` was
/// already the table for it — it just had no reader.
#[tauri::command]
pub(crate) fn list_export_artifacts(
    project_id: String,
    state: tauri::State<'_, crate::AppState>,
) -> crate::AppResult<Vec<ExportArtifact>> {
    list_export_artifacts_from_storage(&state.genesis, &project_id)
        .map_err(crate::AppError::Genesis)
}

/// The project's own storage root. Duplicated from `lib.rs` rather than
/// shared because that one returns `AppResult`, and every other function here
/// speaks the handler's `Result<_, String>`.
fn project_storage_dir(
    storage: &genesis_block_native::Storage,
    project_id: &str,
) -> Result<PathBuf, String> {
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
    .first()
    .and_then(|row| row.get("projects.storage_path"))
    .and_then(serde_json::Value::as_str)
    .map(PathBuf::from)
    .ok_or_else(|| format!("project {project_id} has no storage path"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn source_export_listing_hides_quarantined_and_fails_closed_on_uncertain_denial() {
        let f = crate::completed_source_media::tests::Fixture::new(true);
        crate::audio_export::render_routed_source_audio_channels(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
        )
        .unwrap();
        assert_eq!(
            list_export_artifacts_from_storage(&f.storage, &f.project)
                .unwrap()
                .len(),
            2
        );
        let stale = crate::capture_source_custody::begin_source_commit(
            &f.storage,
            &uuid::Uuid::new_v4().to_string(),
            "t",
        )
        .unwrap();
        genesis_adapter::commit_rows(&f.storage, vec![genesis_adapter::upsert("audit_events", serde_json::json!({
            "id":uuid::Uuid::new_v4().to_string(),"project_id":f.project,"event_type":"test_stale_frontier",
            "actor":"test","payload_json":{},"created_at":"t"
        }))]).unwrap();
        assert!(crate::capture_source_custody::quarantine_capture_source(
            &f.storage,
            &stale,
            &f.regs[0].id,
            "uncertain"
        )
        .is_err());
        assert!(
            list_export_artifacts_from_storage(&f.storage, &f.project).is_err(),
            "runtime denial must block disclosure even if durable quarantine did not commit"
        );
    }

    #[cfg(windows)]
    #[test]
    fn source_export_listing_omits_durably_quarantined_recording() {
        let f = crate::completed_source_media::tests::Fixture::new(true);
        crate::audio_export::render_routed_source_audio_channels(
            &f.storage,
            f.temp.path(),
            &f.project,
            &f.recording,
        )
        .unwrap();
        let attempt = crate::capture_source_custody::begin_source_commit(
            &f.storage,
            &uuid::Uuid::new_v4().to_string(),
            "t",
        )
        .unwrap();
        crate::capture_source_custody::quarantine_capture_source(
            &f.storage,
            &attempt,
            &f.regs[0].id,
            "fault",
        )
        .unwrap();
        assert!(list_export_artifacts_from_storage(&f.storage, &f.project)
            .unwrap()
            .is_empty());
    }

    fn cue(start_ms: i64, end_ms: i64, text: &str) -> Cue {
        Cue {
            start_ms,
            end_ms,
            speaker: None,
            text: text.to_string(),
        }
    }

    #[test]
    fn srt_and_vtt_differ_only_where_the_formats_do() {
        let cues = vec![cue(0, 1500, "สวัสดีครับ"), cue(1500, 3200, "เริ่มประชุม")];

        // SRT: numbered, comma before milliseconds, no header.
        assert_eq!(
            to_srt(&cues),
            "1\n00:00:00,000 --> 00:00:01,500\nสวัสดีครับ\n\n\
             2\n00:00:01,500 --> 00:00:03,200\nเริ่มประชุม\n\n"
        );
        // VTT: header, full stop before milliseconds, no cue numbers.
        assert_eq!(
            to_vtt(&cues),
            "WEBVTT\n\n00:00:00.000 --> 00:00:01.500\nสวัสดีครับ\n\n\
             00:00:01.500 --> 00:00:03.200\nเริ่มประชุม\n\n"
        );
    }

    #[test]
    fn hours_are_carried_not_wrapped() {
        // 3h 04m 05.006s. A recording past the hour mark is exactly the case
        // FUNG exists for, so the hour field has to be real.
        let rendered = to_srt(&[cue(11_045_006, 11_046_000, "ท้ายประชุม")]);
        assert!(
            rendered.contains("03:04:05,006 --> 03:04:06,000"),
            "{rendered}"
        );
    }

    #[test]
    fn a_blank_line_inside_a_cue_cannot_split_it() {
        // The defect this guards: in SRT a blank line ends the cue, so the
        // rest of this text would become cue "2"'s body, the real cue 2 would
        // be misread, and most players stop at the malformed entry. The file
        // still opens.
        let rendered = to_srt(&[
            cue(0, 1000, "บรรทัดแรก\n\nบรรทัดสอง"),
            cue(1000, 2000, "ต่อไป"),
        ]);
        assert_eq!(
            rendered,
            "1\n00:00:00,000 --> 00:00:01,000\nบรรทัดแรก บรรทัดสอง\n\n\
             2\n00:00:01,000 --> 00:00:02,000\nต่อไป\n\n"
        );
        // Exactly two cues, so the numbering still describes the file.
        assert_eq!(rendered.matches(" --> ").count(), 2);
    }

    #[test]
    fn markup_characters_are_escaped_in_vtt_and_left_alone_in_srt() {
        let cues = vec![cue(0, 1000, "ถ้า a < b && c > d")];
        assert!(to_vtt(&cues).contains("a &lt; b &amp;&amp; c &gt; d"));
        // SRT has no markup; escaping there would put entities on screen.
        assert!(to_srt(&cues).contains("a < b && c > d"));
    }

    #[test]
    fn an_arrow_in_the_text_cannot_be_read_as_a_timing_line() {
        for rendered in [
            to_srt(&[cue(0, 1000, "ขั้นตอน A --> B")]),
            to_vtt(&[cue(0, 1000, "ขั้นตอน A --> B")]),
        ] {
            // One arrow only: the real timing line.
            assert_eq!(rendered.matches("-->").count(), 1, "{rendered}");
            assert!(rendered.contains("ขั้นตอน A → B"), "{rendered}");
        }
    }

    #[test]
    fn a_zero_length_segment_still_displays() {
        // faster-whisper emits these on very short utterances. A cue with no
        // duration is shown by nothing, so the line would be missing from a
        // file that otherwise looks complete.
        let rendered = to_srt(&[cue(5000, 5000, "ครับ")]);
        assert!(
            rendered.contains("00:00:05,000 --> 00:00:05,040"),
            "{rendered}"
        );
    }

    #[test]
    fn cues_are_ordered_by_time_not_by_whatever_the_query_returned() {
        // `query_relational` makes no ordering guarantee.
        let rendered = to_srt(&[cue(9000, 9500, "ท้าย"), cue(1000, 1500, "ต้น")]);
        assert!(
            rendered.find("ต้น").unwrap() < rendered.find("ท้าย").unwrap(),
            "{rendered}"
        );
        assert!(rendered.starts_with("1\n00:00:01,000"), "{rendered}");
    }

    #[test]
    fn empty_segments_are_dropped_without_disturbing_the_numbering() {
        let rendered = to_srt(&[
            cue(0, 1000, "หนึ่ง"),
            cue(1000, 2000, "   \n  "),
            cue(2000, 3000, "สอง"),
        ]);
        assert!(rendered.contains("1\n00:00:00,000"));
        assert!(rendered.contains("2\n00:00:02,000"));
        assert_eq!(rendered.matches(" --> ").count(), 2);
    }

    #[test]
    fn speakers_use_each_formats_own_mechanism() {
        let cues = vec![Cue {
            start_ms: 0,
            end_ms: 1000,
            speaker: Some("เรา".to_string()),
            text: "ตกลงครับ".to_string(),
        }];
        // SRT has no speaker field; the convention is a prefix.
        assert!(to_srt(&cues).contains("เรา: ตกลงครับ"));
        // VTT does have one, so the name is not part of what was said.
        assert!(to_vtt(&cues).contains("<v เรา>ตกลงครับ</v>"));
    }

    #[test]
    fn a_speakerless_recording_gets_no_stray_separator() {
        // Every file import has `speaker_id: null` until diarization runs,
        // so this is the common case, not the edge one.
        let rendered = to_srt(&[cue(0, 1000, "ข้อความ")]);
        assert!(rendered.contains("\nข้อความ\n"), "{rendered}");
        assert!(!rendered.contains(": ข้อความ"), "{rendered}");
    }

    fn open_storage() -> (std::path::PathBuf, genesis_block_native::Storage) {
        let path = std::env::temp_dir().join(format!("fung-export-test-{}", Uuid::new_v4()));
        let storage = genesis_block_native::Storage::open(genesis_block_native::OpenOptions {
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

    /// A project with `segment_count` segments on recording `r1`, stored under
    /// a real temp directory so the writer has somewhere to write.
    fn seed(
        storage: &genesis_block_native::Storage,
        storage_path: &std::path::Path,
        segment_count: i64,
    ) {
        let mut rows = vec![
            genesis_adapter::upsert(
                "projects",
                serde_json::json!({"id":"p1","name":"m","storage_path":storage_path.display().to_string(),"active_recording_id":null,"created_at":"t","updated_at":"t"}),
            ),
            genesis_adapter::upsert(
                "recordings",
                serde_json::json!({"id":"r1","project_id":"p1","source":"import","input_path":null,"canonical_audio_path":"c","status":"completed","duration_ms":0,"created_at":"t","updated_at":"t"}),
            ),
        ];
        for index in 0..segment_count {
            rows.push(genesis_adapter::upsert(
                "transcript_segments",
                serde_json::json!({
                    "id": format!("s{index}"), "project_id": "p1", "recording_id": "r1",
                    "speaker_id": null, "start_ms": index * 1000, "end_ms": index * 1000 + 900,
                    "text": format!("บรรทัด {index}"), "confidence": 0.9,
                    "created_at": "t", "updated_at": "t",
                }),
            ));
        }
        genesis_adapter::commit_rows(storage, rows).unwrap();
    }

    fn seed_named_speaker(storage: &genesis_block_native::Storage) {
        genesis_adapter::commit_rows(
            storage,
            vec![
                genesis_adapter::upsert(
                    "speakers",
                    serde_json::json!({
                        "id": "sp-1", "project_id": "p1", "key": "sp-1",
                        "display_name": "Speaker 1", "confidence": null,
                        "created_at": "t", "updated_at": "t",
                    }),
                ),
                genesis_adapter::upsert(
                    "transcript_segments",
                    serde_json::json!({
                        "id": "s0", "project_id": "p1", "recording_id": "r1",
                        "speaker_id": "sp-1", "start_ms": 0, "end_ms": 900,
                        "text": "hello", "confidence": 0.9,
                        "created_at": "t", "updated_at": "t",
                    }),
                ),
            ],
        )
        .unwrap();
    }

    #[test]
    fn named_cues_override_the_project_speaker_name_only_when_asked() {
        let (path, storage) = open_storage();
        let project_dir = path.join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        seed(&storage, &project_dir, 0);
        seed_named_speaker(&storage);
        let names = std::collections::HashMap::from([("sp-1".to_string(), "Alice".to_string())]);

        let plain = load_cues(&storage, "p1", "r1").unwrap();
        assert_eq!(plain[0].speaker.as_deref(), Some("Speaker 1"));
        let unnamed = load_cues_named(&storage, "p1", "r1", None).unwrap();
        assert_eq!(unnamed[0].speaker.as_deref(), Some("Speaker 1"));
        let named = load_cues_named(&storage, "p1", "r1", Some(&names)).unwrap();
        assert_eq!(named[0].speaker.as_deref(), Some("Alice"));

        let export = render_subtitles_named(&storage, "p1", "r1", Some(&names)).unwrap();
        assert!(std::fs::read_to_string(&export.srt_path)
            .unwrap()
            .contains("Alice: hello"));
        let export = render_subtitles(&storage, "p1", "r1").unwrap();
        assert!(std::fs::read_to_string(&export.srt_path)
            .unwrap()
            .contains("Speaker 1: hello"));

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn rendering_writes_both_files_and_records_both_artifacts() {
        let (path, storage) = open_storage();
        let project_dir = path.join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        seed(&storage, &project_dir, 3);

        let export = render_subtitles(&storage, "p1", "r1").unwrap();
        assert_eq!(export.cue_count, 3);

        let srt = std::fs::read_to_string(&export.srt_path).unwrap();
        let vtt = std::fs::read_to_string(&export.vtt_path).unwrap();
        assert!(
            srt.starts_with("1\n00:00:00,000 --> 00:00:00,900\nบรรทัด 0"),
            "{srt}"
        );
        assert!(
            vtt.starts_with("WEBVTT\n\n00:00:00.000 --> 00:00:00.900\n"),
            "{vtt}"
        );

        let artifacts = genesis_adapter::query(
            &storage,
            "export_artifacts",
            &["kind", "file_path"],
            vec![genesis_adapter::eq(
                "export_artifacts",
                "project_id",
                serde_json::json!("p1"),
            )],
            10,
        )
        .unwrap();
        let mut kinds: Vec<String> = artifacts
            .iter()
            .filter_map(|row| Some(row.get("export_artifacts.kind")?.as_str()?.to_string()))
            .collect();
        kinds.sort();
        assert_eq!(kinds, vec!["json", "srt", "txt", "vtt"]);

        // Every registered path is a file this run wrote, beside the others.
        let mut paths: Vec<String> = artifacts
            .iter()
            .filter_map(|row| Some(row.get("export_artifacts.file_path")?.as_str()?.to_string()))
            .collect();
        paths.sort();
        let mut expected = vec![
            export.json_path.clone(),
            export.srt_path.clone(),
            export.txt_path.clone(),
            export.vtt_path.clone(),
        ];
        expected.sort();
        assert_eq!(paths, expected);
        assert!(
            export.txt_path.ends_with("transcript-r1.txt"),
            "{}",
            export.txt_path
        );
        assert!(
            export.json_path.ends_with("transcript-r1.json"),
            "{}",
            export.json_path
        );

        let txt = std::fs::read_to_string(&export.txt_path).unwrap();
        assert_eq!(
            txt,
            "โครงการ: m\nบันทึกเมื่อ: t\n\n[00:00:00] บรรทัด 0\n[00:00:01] บรรทัด 1\n[00:00:02] บรรทัด 2\n"
        );
        let json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&export.json_path).unwrap()).unwrap();
        assert_eq!(json["recordingId"], "r1");
        assert_eq!(json["segments"].as_array().unwrap().len(), 3);

        // The listing the Review panel reads carries the new kinds too.
        let storage = std::sync::Arc::new(storage);
        let mut listed: Vec<String> = list_export_artifacts_from_storage(&storage, "p1")
            .unwrap()
            .into_iter()
            .map(|artifact| artifact.kind)
            .collect();
        listed.sort();
        assert_eq!(listed, vec!["json", "srt", "txt", "vtt"]);

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn a_retry_overwrites_its_own_output_instead_of_accumulating() {
        // The job engine retries. Two runs must leave two files, not four.
        let (path, storage) = open_storage();
        let project_dir = path.join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        seed(&storage, &project_dir, 2);

        let first = render_subtitles(&storage, "p1", "r1").unwrap();
        let read_all = |export: &SubtitleExport| {
            [
                &export.srt_path,
                &export.vtt_path,
                &export.txt_path,
                &export.json_path,
            ]
            .map(|file| std::fs::read(file).unwrap())
        };
        let first_bytes = read_all(&first);
        let second = render_subtitles(&storage, "p1", "r1").unwrap();
        assert_eq!(first, second);
        // Same cues, same bytes: nothing in the files depends on run time.
        assert_eq!(first_bytes, read_all(&second));

        // Deterministic ids: the retry upserted the same four rows.
        let mut ids: Vec<String> = genesis_adapter::query_all(
            &storage,
            "export_artifacts",
            &["id"],
            vec![genesis_adapter::eq(
                "export_artifacts",
                "project_id",
                serde_json::json!("p1"),
            )],
        )
        .unwrap()
        .iter()
        .filter_map(|row| Some(row.get("export_artifacts.id")?.as_str()?.to_string()))
        .collect();
        ids.sort();
        assert_eq!(
            ids,
            vec![
                "transcript-export:p1:transcript-r1:json",
                "transcript-export:p1:transcript-r1:srt",
                "transcript-export:p1:transcript-r1:txt",
                "transcript-export:p1:transcript-r1:vtt",
            ]
        );

        let written: Vec<_> = std::fs::read_dir(project_dir.join("exports"))
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.file_name().to_string_lossy().to_string())
            .collect();
        // Four files and no leftover `.tmp` staging files.
        assert_eq!(written.len(), 4, "{written:?}");
        assert!(
            written.iter().all(|name| !name.ends_with(".tmp")),
            "{written:?}"
        );

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn anonymous_text_and_json_never_carry_confirmed_names() {
        // Mirrors the named-subtitle rule: confirmed names reach only the
        // `-named` files of a run that asked for them, and an anonymous run
        // afterwards neither carries nor replaces them.
        let (path, storage) = open_storage();
        let project_dir = path.join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        seed(&storage, &project_dir, 0);
        seed_named_speaker(&storage);
        let names = std::collections::HashMap::from([("sp-1".to_string(), "Alice".to_string())]);

        let named = render_subtitles_named(&storage, "p1", "r1", Some(&names)).unwrap();
        let anonymous = render_subtitles(&storage, "p1", "r1").unwrap();
        // An empty name map is the same as no opt-in.
        let empty = std::collections::HashMap::new();
        let unopted = render_subtitles_named(&storage, "p1", "r1", Some(&empty)).unwrap();
        assert_eq!(unopted.txt_path, anonymous.txt_path);

        assert!(named.txt_path.ends_with("transcript-r1-named.txt"));
        assert!(named.json_path.ends_with("transcript-r1-named.json"));
        assert_ne!(named.txt_path, anonymous.txt_path);
        assert_ne!(named.json_path, anonymous.json_path);

        for file in [&anonymous.txt_path, &anonymous.json_path] {
            let body = std::fs::read_to_string(file).unwrap();
            assert!(!body.contains("Alice"), "{file}: {body}");
            assert!(body.contains("Speaker 1"), "{file}: {body}");
        }
        assert!(std::fs::read_to_string(&named.txt_path)
            .unwrap()
            .contains("[00:00:00] Alice: hello"));
        let named_json: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(&named.json_path).unwrap()).unwrap();
        assert_eq!(named_json["segments"][0]["speaker"], "Alice");

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn anonymous_headers_and_labels_never_carry_a_confirmed_name() {
        // The project name and the project-level speaker name are set; the
        // confirmed person name exists only for the opted-in named run.
        let (path, storage) = open_storage();
        let project_dir = path.join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        seed(&storage, &project_dir, 0);
        seed_named_speaker(&storage);
        genesis_adapter::commit_rows(
            &storage,
            vec![
                genesis_adapter::upsert(
                    "projects",
                    serde_json::json!({"id":"p1","name":"ประชุมทีมขาย","storage_path":project_dir.display().to_string(),"active_recording_id":null,"created_at":"t","updated_at":"t"}),
                ),
                genesis_adapter::upsert(
                    "speakers",
                    serde_json::json!({
                        "id": "sp-1", "project_id": "p1", "key": "sp-1",
                        "display_name": "ผู้พูด 1", "confidence": null,
                        "created_at": "t", "updated_at": "t",
                    }),
                ),
            ],
        )
        .unwrap();
        let names = std::collections::HashMap::from([("sp-1".to_string(), "Alice".to_string())]);

        let anonymous_before = render_subtitles(&storage, "p1", "r1").unwrap();
        let named = render_subtitles_named(&storage, "p1", "r1", Some(&names)).unwrap();
        let anonymous_after = render_subtitles(&storage, "p1", "r1").unwrap();
        assert_eq!(anonymous_before, anonymous_after);

        let txt = std::fs::read_to_string(&anonymous_after.txt_path).unwrap();
        assert_eq!(
            txt,
            "โครงการ: ประชุมทีมขาย
บันทึกเมื่อ: t

[00:00:00] ผู้พูด 1: hello
"
        );
        let json = std::fs::read_to_string(&anonymous_after.json_path).unwrap();
        assert!(!json.contains("Alice"), "{json}");
        let json: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(json["segments"][0]["speaker"], "ผู้พูด 1");

        // The named run carries the name only in its own files, header unchanged.
        assert_eq!(
            std::fs::read_to_string(&named.txt_path).unwrap(),
            "โครงการ: ประชุมทีมขาย
บันทึกเมื่อ: t

[00:00:00] Alice: hello
"
        );

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn clock_truncates_to_the_second_and_carries_hours() {
        assert_eq!(clock(0), "[00:00:00]");
        assert_eq!(clock(999), "[00:00:00]");
        assert_eq!(clock(61_500), "[00:01:01]");
        assert_eq!(clock(11_045_006), "[03:04:05]");
        assert_eq!(clock(360_000_000), "[100:00:00]");
        assert_eq!(clock(-5), "[00:00:00]");
    }

    #[test]
    fn txt_is_one_line_per_segment_in_time_order() {
        let cues = vec![
            Cue {
                start_ms: 61_000,
                end_ms: 62_000,
                speaker: Some("  Speaker 2 ".to_string()),
                text: "บรรทัดแรก\n\n  บรรทัดสอง ".to_string(),
            },
            cue(1_000, 1_500, "สวัสดีครับ"),
            cue(2_000, 2_500, "  \n "),
            cue(3_000, 3_500, "a < b && c > d --> \"q\""),
        ];
        assert_eq!(
            to_txt(&cues, &TextHeader::default()),
            "[00:00:01] สวัสดีครับ\n\
             [00:00:03] a < b && c > d --> \"q\"\n\
             [00:01:01] Speaker 2: บรรทัดแรก บรรทัดสอง\n"
        );
        assert!(!to_txt(&cues, &TextHeader::default()).contains('\r'));
    }

    #[test]
    fn txt_header_lists_only_facts_that_exist() {
        let cues = vec![cue(0, 1000, "ข้อความ")];
        let both = TextHeader {
            project_name: Some("ประชุมทีม".to_string()),
            recorded_at: Some("2026-12-03T09:00:00+00:00".to_string()),
        };
        assert_eq!(
            to_txt(&cues, &both),
            "โครงการ: ประชุมทีม\nบันทึกเมื่อ: 2026-12-03T09:00:00+00:00\n\n[00:00:00] ข้อความ\n"
        );
        let blank_name = TextHeader {
            project_name: Some("  ".to_string()),
            recorded_at: None,
        };
        assert_eq!(to_txt(&cues, &blank_name), "[00:00:00] ข้อความ\n");
    }

    #[test]
    fn json_has_a_stable_shape_and_escapes_through_the_encoder() {
        let cues = vec![
            Cue {
                start_ms: 5_000,
                end_ms: 5_000,
                speaker: Some("เรา".to_string()),
                text: "ครับ".to_string(),
            },
            cue(0, 900, "บรรทัด\nสอง \"quoted\" \\ <tag> -->"),
        ];
        let rendered = to_json("r1", &cues).unwrap();
        assert_eq!(
            rendered,
            "{\n  \"version\": 1,\n  \"recordingId\": \"r1\",\n  \"segments\": [\n    \
             {\n      \"startMs\": 0,\n      \"endMs\": 900,\n      \"speaker\": null,\n      \
             \"text\": \"บรรทัด สอง \\\"quoted\\\" \\\\ <tag> -->\"\n    },\n    \
             {\n      \"startMs\": 5000,\n      \"endMs\": 5040,\n      \"speaker\": \"เรา\",\n      \
             \"text\": \"ครับ\"\n    }\n  ]\n}\n"
        );
        // Round-trips to the original text, unescaped.
        let parsed: serde_json::Value = serde_json::from_str(&rendered).unwrap();
        assert_eq!(
            parsed["segments"][0]["text"],
            "บรรทัด สอง \"quoted\" \\ <tag> -->"
        );
        // Same input, same bytes.
        assert_eq!(rendered, to_json("r1", &cues).unwrap());
    }

    #[test]
    fn an_empty_transcript_renders_empty_txt_and_json() {
        assert_eq!(to_txt(&[], &TextHeader::default()), "");
        assert_eq!(
            to_json("r1", &[]).unwrap(),
            "{\n  \"version\": 1,\n  \"recordingId\": \"r1\",\n  \"segments\": []\n}\n"
        );
    }

    #[test]
    fn all_four_formats_agree_on_cues_and_corrected_text() {
        let cues = vec![
            cue(4_000, 4_000, "แก้ไขแล้ว\nสองบรรทัด"),
            cue(1_000, 2_000, "ต้น"),
            cue(3_000, 3_500, " "),
        ];
        let srt = to_srt(&cues);
        let vtt = to_vtt(&cues);
        let txt = to_txt(&cues, &TextHeader::default());
        let json: serde_json::Value = serde_json::from_str(&to_json("r", &cues).unwrap()).unwrap();
        let segments = json["segments"].as_array().unwrap();
        assert_eq!(srt.matches(" --> ").count(), 2);
        assert_eq!(vtt.matches(" --> ").count(), 2);
        assert_eq!(txt.lines().count(), 2);
        assert_eq!(segments.len(), 2);
        for rendered in [&srt, &vtt, &txt] {
            assert!(rendered.contains("แก้ไขแล้ว สองบรรทัด"), "{rendered}");
            assert!(rendered.find("ต้น").unwrap() < rendered.find("แก้ไขแล้ว").unwrap());
        }
        assert_eq!(segments[1]["text"], "แก้ไขแล้ว สองบรรทัด");
        // The minimum-duration stretch applied to SRT/VTT shows in JSON too.
        assert!(srt.contains("00:00:04,000 --> 00:00:04,040"));
        assert_eq!(segments[1]["endMs"], 4_040);
    }

    #[test]
    fn a_recording_past_the_read_ceiling_is_exported_whole() {
        // This used to refuse, because a subtitle file that stops at cue
        // 1000 looks like a recording that ended there. The engine now takes
        // an offset, so the export pages instead: every cue lands, tail
        // included, in playback order.
        let (path, storage) = open_storage();
        let project_dir = path.join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        let total = SEGMENT_READ_CAP as i64 + 200;
        seed(&storage, &project_dir, total);

        let export = render_subtitles(&storage, "p1", "r1").unwrap();
        assert_eq!(export.cue_count, total as usize);

        let srt = std::fs::read_to_string(&export.srt_path).unwrap();
        // The last cue is the one that used to vanish.
        assert!(
            srt.contains(&format!("บรรทัด {}", total - 1)),
            "srt tail missing"
        );
        assert!(srt.trim_end().ends_with(&format!("บรรทัด {}", total - 1)));

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn a_recording_with_no_transcript_is_refused_with_a_next_step() {
        let (path, storage) = open_storage();
        let project_dir = path.join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        seed(&storage, &project_dir, 0);

        let error = render_subtitles(&storage, "p1", "r1").unwrap_err();
        assert!(error.contains("ถอดเสียงก่อน"), "{error}");

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn listing_artifacts_pages_past_the_read_ceiling_and_keeps_project_scope() {
        let (path, storage) = open_storage();
        let project_dir = path.join("project");
        std::fs::create_dir_all(&project_dir).unwrap();
        seed(&storage, &project_dir, 0);
        genesis_adapter::commit_rows(
            &storage,
            vec![genesis_adapter::upsert(
                "projects",
                serde_json::json!({
                    "id": "other-project",
                    "name": "Other",
                    "storage_path": path.join("other").display().to_string(),
                    "active_recording_id": null,
                    "created_at": "t",
                    "updated_at": "t",
                }),
            )],
        )
        .unwrap();

        let total = SEGMENT_READ_CAP as usize + 5;
        let mut batch = Vec::new();
        for index in 0..total {
            batch.push(genesis_adapter::upsert(
                "export_artifacts",
                serde_json::json!({
                    "id": format!("artifact-{index:04}"),
                    "project_id": "p1",
                    "kind": "srt",
                    "file_path": format!("project/exports/{index}.srt"),
                    "source_layer_id": null,
                    "created_at": format!("2026-01-01T00:{index:04}Z"),
                }),
            ));
            if batch.len() == 500 {
                genesis_adapter::commit_rows(&storage, std::mem::take(&mut batch)).unwrap();
            }
        }
        if !batch.is_empty() {
            genesis_adapter::commit_rows(&storage, batch).unwrap();
        }
        genesis_adapter::commit_rows(
            &storage,
            vec![genesis_adapter::upsert(
                "export_artifacts",
                serde_json::json!({
                    "id": "other-artifact",
                    "project_id": "other-project",
                    "kind": "vtt",
                    "file_path": "other/exports/one.vtt",
                    "source_layer_id": null,
                    "created_at": "2026-01-02T00:0000Z",
                }),
            )],
        )
        .unwrap();

        let storage = std::sync::Arc::new(storage);
        let artifacts = list_export_artifacts_from_storage(&storage, "p1").unwrap();
        assert_eq!(artifacts.len(), total);
        assert_eq!(
            artifacts.first().map(|artifact| artifact.id.as_str()),
            Some("artifact-1004")
        );
        assert_eq!(
            artifacts.last().map(|artifact| artifact.id.as_str()),
            Some("artifact-0000")
        );
        assert!(artifacts
            .iter()
            .all(|artifact| !artifact.id.as_str().contains("other")));

        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn an_empty_transcript_produces_a_valid_but_empty_vtt() {
        // The header alone is a valid WebVTT file. `render_subtitles` refuses
        // before reaching here, but the formatter must not produce garbage
        // for any caller.
        assert_eq!(to_vtt(&[]), "WEBVTT\n\n");
        assert_eq!(to_srt(&[]), "");
    }
}
