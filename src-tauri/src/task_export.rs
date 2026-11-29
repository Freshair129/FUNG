//! @req FR-120
//! @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §5
//!
//! P2: export confirmed meeting tasks to a file the person chooses.
//!
//! Two formats:
//! - CSV (UTF-8 with BOM, CRLF) so Excel opens Thai text correctly.
//! - Minute of Note `.md`: meeting header, the AI recap, decisions and the
//!   confirmed-task table in one document.
//!
//! Only confirmed tasks are written. AI proposals that nobody reviewed never
//! reach a file, which is why the Minute of Note leaves out the
//! `decisions_actions` recap: that list mixes unreviewed action items with
//! decisions. Decisions come from the graph instead, without disputed ones.
//!
//! No network. Rendering is pure; the command layer picks the path through
//! the native save dialog and calls [`write_export`].

use crate::genesis_adapter as ga;
use crate::meeting_intel;
use crate::meeting_tasks::{self, MeetingTask};
use crate::task_dispatch::{self, SegmentSpans};
use genesis_block_native::Storage;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::path::Path;
use uuid::Uuid;

const UTF8_BOM: &str = "\u{feff}";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExportFormat {
    Csv,
    MinutesMd,
}

impl ExportFormat {
    pub(crate) fn parse(value: &str) -> Result<Self, String> {
        match value {
            "csv" => Ok(Self::Csv),
            "minutes_md" => Ok(Self::MinutesMd),
            _ => Err("unknown_export_format".into()),
        }
    }

    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::MinutesMd => "md",
        }
    }

    pub(crate) fn filter_label(self) -> &'static str {
        match self {
            Self::Csv => "CSV (Excel)",
            Self::MinutesMd => "Markdown",
        }
    }

    fn code(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::MinutesMd => "minutes_md",
        }
    }
}

/// A rendered file, not yet written anywhere.
#[derive(Debug, Clone)]
pub(crate) struct ExportDocument {
    pub(crate) format: ExportFormat,
    pub(crate) suggested_name: String,
    pub(crate) contents: String,
    pub(crate) task_count: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ExportResult {
    pub(crate) path: String,
    pub(crate) task_count: usize,
}

/// What the Minute of Note shows above the task table.
#[derive(Debug, Clone, Default)]
pub(crate) struct MinutesContext {
    pub(crate) project_name: String,
    pub(crate) meeting_title: Option<String>,
    pub(crate) recorded_at: Option<String>,
    pub(crate) duration_ms: Option<i64>,
    pub(crate) story: Option<String>,
    pub(crate) points: Vec<String>,
    pub(crate) decisions: Vec<Decision>,
    pub(crate) exported_at: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Decision {
    pub(crate) label: String,
    pub(crate) evidence_segment_ids: Vec<String>,
}

// ---------------------------------------------------------------------------
// Pure rendering
// ---------------------------------------------------------------------------

fn clock(ms: i64) -> String {
    let ms = ms.max(0);
    format!(
        "{}:{:02}:{:02}",
        ms / 3_600_000,
        (ms / 60_000) % 60,
        (ms / 1000) % 60
    )
}

/// Evidence as time ranges. Segment ids are internal, so a segment that no
/// longer exists is counted rather than printed.
fn evidence_text(ids: &[String], spans: &SegmentSpans) -> String {
    let mut ranges: Vec<(i64, i64)> = ids.iter().filter_map(|id| spans.get(id).copied()).collect();
    ranges.sort();
    let missing = ids.len() - ranges.len();
    let mut parts: Vec<String> = ranges
        .iter()
        .map(|(start, end)| format!("{}–{}", clock(*start), clock(*end)))
        .collect();
    if missing > 0 {
        parts.push(format!("{missing} ช่วงที่ไม่พบใน transcript"));
    }
    parts.join(", ")
}

fn priority_label(priority: &str) -> &'static str {
    match priority {
        "high" => "สำคัญมาก",
        "low" => "ไม่เร่ง",
        _ => "ปกติ",
    }
}

/// One CSV cell, always quoted. A leading `= + - @`, tab or carriage return
/// gets an apostrophe so a spreadsheet shows the text instead of running it
/// as a formula.
fn csv_cell(value: &str) -> String {
    let guarded = match value.chars().next() {
        Some('=' | '+' | '-' | '@' | '\t' | '\r') => format!("'{value}"),
        _ => value.to_owned(),
    };
    format!("\"{}\"", guarded.replace('"', "\"\""))
}

pub(crate) fn render_csv(tasks: &[MeetingTask], spans: &SegmentSpans) -> String {
    let header = [
        "งาน",
        "รายละเอียด",
        "ผู้รับผิดชอบ",
        "กำหนดส่ง",
        "ความสำคัญ",
        "หลักฐาน (เวลาในการประชุม)",
        "รหัสงาน",
        "ฉบับแก้",
    ];
    let mut out = String::from(UTF8_BOM);
    out.push_str(
        &header
            .iter()
            .map(|cell| csv_cell(cell))
            .collect::<Vec<_>>()
            .join(","),
    );
    out.push_str("\r\n");
    for task in tasks {
        let row = [
            task.title.clone(),
            task.description.clone().unwrap_or_default(),
            task.assignee_label.clone().unwrap_or_default(),
            task.due_date.clone().unwrap_or_default(),
            priority_label(&task.priority).to_owned(),
            evidence_text(&task.evidence_segment_ids, spans),
            task.id.clone(),
            task.revision.to_string(),
        ];
        out.push_str(
            &row.iter()
                .map(|cell| csv_cell(cell))
                .collect::<Vec<_>>()
                .join(","),
        );
        out.push_str("\r\n");
    }
    out
}

/// Inline Markdown text: no HTML, no table breaks, one line.
fn md_inline(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' | '|' | '`' | '*' | '_' | '[' | ']' | '#' => {
                out.push('\\');
                out.push(ch);
            }
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '&' => out.push_str("&amp;"),
            '\r' => {}
            '\n' => out.push(' '),
            _ => out.push(ch),
        }
    }
    out.trim().to_owned()
}

fn md_cell(value: &str) -> String {
    let text = md_inline(value);
    if text.is_empty() {
        "—".to_owned()
    } else {
        text
    }
}

pub(crate) fn render_minutes(
    context: &MinutesContext,
    tasks: &[MeetingTask],
    spans: &SegmentSpans,
) -> String {
    let mut out = String::new();
    let title = context
        .meeting_title
        .as_deref()
        .map(str::trim)
        .filter(|title| !title.is_empty())
        .unwrap_or("การประชุม");
    out.push_str(&format!("# Minute of Note — {}\n\n", md_inline(title)));
    out.push_str(&format!(
        "- โปรเจกต์: {}\n",
        md_inline(&context.project_name)
    ));
    if let Some(at) = &context.recorded_at {
        out.push_str(&format!("- วันที่บันทึก: {}\n", md_inline(at)));
    }
    if let Some(duration) = context.duration_ms.filter(|ms| *ms > 0) {
        out.push_str(&format!("- ความยาว: {}\n", clock(duration)));
    }
    out.push_str(&format!(
        "- ส่งออกเมื่อ: {}\n- จัดทำโดย FUNG (ประมวลผลในเครื่อง)\n\n",
        md_inline(&context.exported_at)
    ));

    out.push_str("## สรุปการประชุม\n\n");
    out.push_str("> สรุปส่วนนี้สร้างโดย AI จาก transcript ควรตรวจก่อนนำไปใช้\n\n");
    match context
        .story
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        Some(story) => {
            out.push_str(&md_inline(story));
            out.push_str("\n\n");
        }
        None => out.push_str("ยังไม่มีสรุป\n\n"),
    }
    if !context.points.is_empty() {
        out.push_str("### ประเด็นสำคัญ\n\n");
        for point in &context.points {
            out.push_str(&format!("- {}\n", md_inline(point)));
        }
        out.push('\n');
    }

    out.push_str("## มติที่ประชุม\n\n");
    if context.decisions.is_empty() {
        out.push_str("ไม่พบมติที่บันทึกไว้\n\n");
    } else {
        out.push_str("| # | มติ | หลักฐาน |\n|---|---|---|\n");
        for (index, decision) in context.decisions.iter().enumerate() {
            out.push_str(&format!(
                "| {} | {} | {} |\n",
                index + 1,
                md_cell(&decision.label),
                md_cell(&evidence_text(&decision.evidence_segment_ids, spans))
            ));
        }
        out.push('\n');
    }

    out.push_str("## งานที่ยืนยันแล้ว\n\n");
    if tasks.is_empty() {
        out.push_str("ยังไม่มีงานที่ยืนยัน\n");
    } else {
        out.push_str(
            "| # | งาน | ผู้รับผิดชอบ | กำหนดส่ง | ความสำคัญ | หลักฐาน |\n|---|---|---|---|---|---|\n",
        );
        for (index, task) in tasks.iter().enumerate() {
            let mut name = md_inline(&task.title);
            if let Some(description) = task
                .description
                .as_deref()
                .map(str::trim)
                .filter(|d| !d.is_empty())
            {
                name.push_str(&format!(" — {}", md_inline(description)));
            }
            out.push_str(&format!(
                "| {} | {} | {} | {} | {} | {} |\n",
                index + 1,
                if name.is_empty() { "—".into() } else { name },
                md_cell(task.assignee_label.as_deref().unwrap_or("")),
                md_cell(task.due_date.as_deref().unwrap_or("")),
                priority_label(&task.priority),
                md_cell(&evidence_text(&task.evidence_segment_ids, spans))
            ));
        }
    }
    out
}

fn suggested_name(format: ExportFormat, recording_id: &str) -> String {
    let short: String = recording_id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect();
    let short = if short.is_empty() {
        "meeting".into()
    } else {
        short
    };
    match format {
        ExportFormat::Csv => format!("meeting-tasks-{short}.csv"),
        ExportFormat::MinutesMd => format!("minute-of-note-{short}.md"),
    }
}

// ---------------------------------------------------------------------------
// Storage reads
// ---------------------------------------------------------------------------

fn text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn decisions_for_recording(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<Vec<Decision>, String> {
    let labels: std::collections::HashMap<String, String> = ga::query_all(
        storage,
        "graph_nodes",
        &["id", "project_id", "label"],
        vec![ga::eq("graph_nodes", "entity_type", json!("decision"))],
    )?
    .iter()
    .filter(|row| text(row, "graph_nodes.project_id").as_deref() == Some(project_id))
    .filter_map(|row| {
        Some((
            text(row, "graph_nodes.id")?,
            text(row, "graph_nodes.label")?,
        ))
    })
    .collect();
    let edges = ga::query_all(
        storage,
        "graph_edges",
        &[
            "project_id",
            "source_node_id",
            "predicate",
            "epistemic_status",
            "provenance_json",
        ],
        vec![ga::eq(
            "graph_edges",
            "target_node_id",
            json!(format!("meeting:{recording_id}")),
        )],
    )?;
    let mut decisions = Vec::new();
    for edge in &edges {
        if text(edge, "graph_edges.project_id").as_deref() != Some(project_id)
            || text(edge, "graph_edges.predicate").as_deref() != Some("extracted_from")
            || text(edge, "graph_edges.epistemic_status").as_deref() == Some("disputed")
        {
            continue;
        }
        let Some(label) =
            text(edge, "graph_edges.source_node_id").and_then(|id| labels.get(&id).cloned())
        else {
            continue;
        };
        let provenance = match edge.get("graph_edges.provenance_json") {
            Some(Value::String(raw)) => serde_json::from_str(raw).unwrap_or(Value::Null),
            Some(value) => value.clone(),
            None => Value::Null,
        };
        let evidence = provenance
            .get("evidenceSegmentIds")
            .and_then(Value::as_array)
            .map(|ids| {
                ids.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        decisions.push(Decision {
            label,
            evidence_segment_ids: evidence,
        });
    }
    decisions.sort_by(|a, b| a.label.cmp(&b.label));
    Ok(decisions)
}

fn minutes_context(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    exported_at: &str,
) -> Result<MinutesContext, String> {
    let project = ga::query_all(
        storage,
        "projects",
        &["id", "name"],
        vec![ga::eq("projects", "id", json!(project_id))],
    )?;
    let project_name = project
        .first()
        .and_then(|row| text(row, "projects.name"))
        .ok_or("project not found")?;
    let recording = ga::query_all(
        storage,
        "recordings",
        &["id", "created_at", "duration_ms"],
        vec![ga::eq("recordings", "id", json!(recording_id))],
    )?;
    let recording = recording.first();
    let summaries = meeting_intel::summaries_for_recording(storage, project_id, recording_id)?;
    let current = |kind: &str| {
        summaries
            .rows
            .iter()
            .find(|row| row.kind == kind && !row.superseded)
            .map(|row| row.content.clone())
    };
    let points = current("timeline")
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|point| point.get("point").and_then(Value::as_str))
        .map(str::to_owned)
        .collect();
    Ok(MinutesContext {
        project_name,
        meeting_title: task_dispatch::meeting_title(storage, project_id, recording_id)?,
        recorded_at: recording.and_then(|row| text(row, "recordings.created_at")),
        duration_ms: recording
            .and_then(|row| row.get("recordings.duration_ms"))
            .and_then(Value::as_i64),
        story: current("whole_story"),
        points,
        decisions: decisions_for_recording(storage, project_id, recording_id)?,
        exported_at: exported_at.to_owned(),
    })
}

/// Renders the file for one recording. Reads only; writes nothing.
pub(crate) fn build_export(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    format: ExportFormat,
    exported_at: &str,
) -> Result<ExportDocument, String> {
    let listing = meeting_tasks::list_for_recording(storage, project_id, recording_id)?;
    // `list_for_recording` already returns confirmed tasks only; the filter
    // keeps that guarantee local to this file.
    let tasks: Vec<MeetingTask> = listing
        .tasks
        .into_iter()
        .filter(|task| task.status == "confirmed")
        .collect();
    let (_, spans) = task_dispatch::transcript_revision(storage, recording_id)?;
    let contents = match format {
        ExportFormat::Csv => {
            if tasks.is_empty() {
                return Err("nothing_to_export".into());
            }
            render_csv(&tasks, &spans)
        }
        ExportFormat::MinutesMd => render_minutes(
            &minutes_context(storage, project_id, recording_id, exported_at)?,
            &tasks,
            &spans,
        ),
    };
    Ok(ExportDocument {
        format,
        suggested_name: suggested_name(format, recording_id),
        task_count: tasks.len(),
        contents,
    })
}

/// Writes the document to the path the person chose and records it.
/// The audit keeps a hash and counts, never the file contents.
pub(crate) fn write_export(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    document: &ExportDocument,
    path: &Path,
    at: &str,
) -> Result<ExportResult, String> {
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(str::to_ascii_lowercase);
    if extension.as_deref() != Some(document.format.extension()) {
        return Err("export_wrong_extension".into());
    }
    std::fs::write(path, document.contents.as_bytes())
        .map_err(|error| format!("export_write_failed: {error}"))?;
    let digest = format!("{:x}", Sha256::digest(document.contents.as_bytes()));
    let path_text = path.display().to_string();
    ga::commit_rows(
        storage,
        vec![
            ga::upsert(
                "export_artifacts",
                // The contract enum has no csv or markdown kind; `txt` is what
                // the existing Markdown export uses.
                json!({"id": Uuid::new_v4().to_string(), "project_id": project_id, "kind": "txt", "file_path": path_text, "source_layer_id": null, "created_at": at}),
            ),
            ga::upsert(
                "audit_events",
                json!({
                    "id": Uuid::new_v4().to_string(),
                    "project_id": project_id,
                    "event_type": "meeting_tasks.exported",
                    "actor": "user",
                    "payload_json": {
                        "recordingId": recording_id,
                        "format": document.format.code(),
                        "taskCount": document.task_count,
                        "sha256": digest,
                    },
                    "created_at": at,
                }),
            ),
        ],
    )?;
    Ok(ExportResult {
        path: path_text,
        task_count: document.task_count,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting_tasks::MeetingTaskDraft;
    use std::collections::HashMap;

    fn open_storage() -> (std::path::PathBuf, Storage) {
        let path = std::env::temp_dir().join(format!("fung-task-export-{}", Uuid::new_v4()));
        let storage = Storage::open(genesis_block_native::OpenOptions {
            path: path.join("genesisdb").display().to_string(),
            page_cache_mb: Some(16),
            read_only: Some(false),
            vector_dim: Some(4),
            retention: None,
        })
        .unwrap();
        ga::install(&storage).unwrap();
        (path, storage)
    }

    fn task(title: &str) -> MeetingTask {
        MeetingTask {
            id: format!("mtask:{title}"),
            project_id: "p1".into(),
            recording_id: "r1".into(),
            source_node_id: None,
            title: title.into(),
            description: None,
            assignee_label: Some("นก".into()),
            due_date: Some("2026-12-05".into()),
            priority: "high".into(),
            status: "confirmed".into(),
            evidence_segment_ids: vec!["s1".into(), "gone".into()],
            revision: 2,
            confirmed_at: "t".into(),
            updated_at: "t".into(),
        }
    }

    fn spans() -> SegmentSpans {
        HashMap::from([("s1".to_string(), (61_000, 65_500))])
    }

    #[test]
    fn csv_has_bom_crlf_and_quoted_cells() {
        let mut first = task("ส่งงบ, \"ด่วน\"");
        first.description = Some("บรรทัดแรก\nบรรทัดสอง".into());
        let csv = render_csv(&[first], &spans());
        assert!(csv.starts_with('\u{feff}'));
        let lines: Vec<&str> = csv.trim_start_matches('\u{feff}').split("\r\n").collect();
        assert!(lines[0].starts_with("\"งาน\",\"รายละเอียด\",\"ผู้รับผิดชอบ\""));
        assert!(lines[1].starts_with(
            "\"ส่งงบ, \"\"ด่วน\"\"\",\"บรรทัดแรก\nบรรทัดสอง\",\"นก\",\"2026-12-05\",\"สำคัญมาก\""
        ));
        assert!(csv.contains("0:01:01–0:01:05, 1 ช่วงที่ไม่พบใน transcript"));
        assert!(csv.ends_with("\"mtask:ส่งงบ, \"\"ด่วน\"\"\",\"2\"\r\n"));
    }

    #[test]
    fn csv_cells_never_start_a_formula() {
        for raw in ["=HYPERLINK(\"x\")", "+1", "-2", "@SUM(A1)", "\tx"] {
            let cell = csv_cell(raw);
            assert!(cell.starts_with("\"'"), "{raw} -> {cell}");
        }
        assert_eq!(csv_cell("ปกติ"), "\"ปกติ\"");
    }

    #[test]
    fn minutes_escape_markdown_and_html() {
        let mut hostile = task("<script>x</script> | **bold**");
        hostile.assignee_label = Some("a|b\nc".into());
        let context = MinutesContext {
            project_name: "Weekly".into(),
            meeting_title: Some("# sync".into()),
            story: Some("เรื่อง <b>ย่อ</b>".into()),
            points: vec!["ข้อ [1](javascript:x)".into()],
            decisions: vec![Decision {
                label: "อนุมัติงบ".into(),
                evidence_segment_ids: vec!["s1".into()],
            }],
            exported_at: "2026-11-29".into(),
            ..MinutesContext::default()
        };
        let md = render_minutes(&context, &[hostile], &spans());
        assert!(md.starts_with("# Minute of Note — \\# sync\n"));
        assert!(!md.contains("<script>") && !md.contains("<b>"));
        assert!(md.contains("&lt;script&gt;x&lt;/script&gt; \\| \\*\\*bold\\*\\*"));
        assert!(md.contains("| a\\|b c |"));
        assert!(md.contains("\\[1\\](javascript:x)"));
        assert!(md.contains("| 1 | อนุมัติงบ | 0:01:01–0:01:05 |"));
        let table_rows = md.lines().filter(|line| line.starts_with("| 1 |")).count();
        assert_eq!(table_rows, 2, "one decision row and one task row");
    }

    #[test]
    fn minutes_without_tasks_or_summary_still_render() {
        let md = render_minutes(
            &MinutesContext {
                project_name: "P".into(),
                exported_at: "t".into(),
                ..MinutesContext::default()
            },
            &[],
            &SegmentSpans::new(),
        );
        assert!(md.contains("# Minute of Note — การประชุม"));
        assert!(md.contains("ยังไม่มีสรุป"));
        assert!(md.contains("ไม่พบมติที่บันทึกไว้"));
        assert!(md.contains("ยังไม่มีงานที่ยืนยัน"));
    }

    fn seed(storage: &Storage) {
        let provenance = |ids: &[&str]| json!({"actor":"ai","evidenceSegmentIds":ids}).to_string();
        ga::commit_rows(
            storage,
            vec![
                ga::upsert("projects", json!({"id":"p1","name":"Weekly","storage_path":"s","active_recording_id":null,"created_at":"t","updated_at":"t"})),
                ga::upsert("recordings", json!({"id":"r1","project_id":"p1","source":"import","input_path":null,"canonical_audio_path":"c","status":"completed","duration_ms":3_600_000,"created_at":"2026-11-28T09:00:00Z","updated_at":"t"})),
                ga::upsert("transcript_segments", json!({"id":"s1","project_id":"p1","recording_id":"r1","speaker_id":null,"start_ms":1200,"end_ms":4800,"text":"ส่งงบภายในศุกร์","confidence":0.9,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_nodes", json!({"id":"meeting:r1","project_id":"p1","entity_type":"meeting","entity_id":"r1","label":"Weekly sync","position_x":50.0,"position_y":50.0,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_nodes", json!({"id":"ai:a1","project_id":"p1","entity_type":"action_item","entity_id":"ai:a1","label":"Send the budget","position_x":70.0,"position_y":30.0,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_nodes", json!({"id":"ai:a2","project_id":"p1","entity_type":"action_item","entity_id":"ai:a2","label":"UNREVIEWED proposal","position_x":70.0,"position_y":30.0,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_nodes", json!({"id":"dc:1","project_id":"p1","entity_type":"decision","entity_id":"dc:1","label":"Approve Q1 budget","position_x":70.0,"position_y":30.0,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_nodes", json!({"id":"dc:2","project_id":"p1","entity_type":"decision","entity_id":"dc:2","label":"DISPUTED decision","position_x":70.0,"position_y":30.0,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_edges", json!({"id":"gxe:r1:a1","project_id":"p1","source_node_id":"ai:a1","target_node_id":"meeting:r1","predicate":"extracted_from","epistemic_status":"ai_proposed","provenance_json":provenance(&["s1"]),"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_edges", json!({"id":"gxe:r1:a2","project_id":"p1","source_node_id":"ai:a2","target_node_id":"meeting:r1","predicate":"extracted_from","epistemic_status":"ai_proposed","provenance_json":provenance(&[]),"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_edges", json!({"id":"gxe:r1:d1","project_id":"p1","source_node_id":"dc:1","target_node_id":"meeting:r1","predicate":"extracted_from","epistemic_status":"ai_proposed","provenance_json":provenance(&["s1"]),"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_edges", json!({"id":"gxe:r1:d2","project_id":"p1","source_node_id":"dc:2","target_node_id":"meeting:r1","predicate":"extracted_from","epistemic_status":"disputed","provenance_json":provenance(&[]),"created_at":"t","updated_at":"t"})),
                ga::upsert("model_providers", json!({"id":"x","label":"Ollama","runtime_location":"local","kind":"summary_intent","enabled":true,"config_json":{},"created_at":"t","updated_at":"t"})),
                ga::upsert("model_runs", json!({"id":"run:s1","recording_id":"r1","provider_id":"x","model_name":"m","task_kind":"summary.generate:whole_story","runtime_location":"local","input_ref":"r1","output_ref":"o","parameters_json":{},"created_at":"t"})),
                ga::upsert("model_runs", json!({"id":"run:s2","recording_id":"r1","provider_id":"x","model_name":"m","task_kind":"summary.generate:decisions_actions","runtime_location":"local","input_ref":"r1","output_ref":"o","parameters_json":{},"created_at":"t"})),
                ga::upsert("summaries", json!({"id":"sum:1","project_id":"p1","kind":"whole_story","content":"ทีมคุยเรื่องงบประมาณ","evidence_refs_json":[],"model_run_id":"run:s1","created_at":"t","updated_at":"t"})),
                ga::upsert("summaries", json!({"id":"sum:2","project_id":"p1","kind":"decisions_actions","content":"[{\"item\":\"UNREVIEWED summary item\"}]","evidence_refs_json":[],"model_run_id":"run:s2","created_at":"t","updated_at":"t"})),
            ],
        )
        .unwrap();
        meeting_tasks::confirm_proposal(
            storage,
            "p1",
            "r1",
            "ai:a1",
            MeetingTaskDraft {
                title: "Send the budget".into(),
                assignee_label: Some("Nok".into()),
                due_date: Some("2026-12-05".into()),
                ..MeetingTaskDraft::default()
            },
            "2026-11-29T10:00:00Z",
        )
        .unwrap();
        let cancelled = meeting_tasks::create_manual(
            storage,
            "p1",
            "r1",
            MeetingTaskDraft {
                title: "CANCELLED task".into(),
                ..MeetingTaskDraft::default()
            },
            "2026-11-29T10:01:00Z",
        )
        .unwrap();
        meeting_tasks::cancel_task(storage, "p1", &cancelled.id, cancelled.revision, "t2").unwrap();
    }

    #[test]
    fn exports_hold_confirmed_tasks_only() {
        let (dir, storage) = open_storage();
        seed(&storage);
        for format in [ExportFormat::Csv, ExportFormat::MinutesMd] {
            let document = build_export(&storage, "p1", "r1", format, "2026-11-29").unwrap();
            assert_eq!(document.task_count, 1);
            assert!(document.contents.contains("Send the budget"));
            assert!(document.contents.contains("0:00:01–0:00:04"));
            for absent in ["UNREVIEWED", "CANCELLED", "DISPUTED", "ส่งงบภายในศุกร์"]
            {
                assert!(
                    !document.contents.contains(absent),
                    "{format:?} must not contain {absent}"
                );
            }
        }
        let minutes = build_export(&storage, "p1", "r1", ExportFormat::MinutesMd, "x").unwrap();
        assert!(minutes.contents.contains("# Minute of Note — Weekly sync"));
        assert!(minutes.contents.contains("ทีมคุยเรื่องงบประมาณ"));
        assert!(minutes
            .contents
            .contains("| 1 | Approve Q1 budget | 0:00:01–0:00:04 |"));
        assert!(minutes.contents.contains("- ความยาว: 1:00:00"));
        assert_eq!(minutes.suggested_name, "minute-of-note-r1.md");
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn csv_needs_a_confirmed_task() {
        let (dir, storage) = open_storage();
        ga::commit_rows(
            &storage,
            vec![
                ga::upsert("projects", json!({"id":"p1","name":"Weekly","storage_path":"s","active_recording_id":null,"created_at":"t","updated_at":"t"})),
                ga::upsert("recordings", json!({"id":"r1","project_id":"p1","source":"import","input_path":null,"canonical_audio_path":"c","status":"completed","duration_ms":10,"created_at":"t","updated_at":"t"})),
            ],
        )
        .unwrap();
        assert_eq!(
            build_export(&storage, "p1", "r1", ExportFormat::Csv, "t").unwrap_err(),
            "nothing_to_export"
        );
        assert!(build_export(&storage, "p1", "r1", ExportFormat::MinutesMd, "t").is_ok());
        assert!(build_export(&storage, "p2", "r1", ExportFormat::Csv, "t").is_err());
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn write_records_a_hash_not_the_contents() {
        let (dir, storage) = open_storage();
        seed(&storage);
        let document = build_export(&storage, "p1", "r1", ExportFormat::Csv, "t").unwrap();
        let wrong = dir.join("tasks.txt");
        assert_eq!(
            write_export(&storage, "p1", "r1", &document, &wrong, "t").unwrap_err(),
            "export_wrong_extension"
        );
        assert!(!wrong.exists());
        let target = dir.join("tasks.CSV");
        let result = write_export(&storage, "p1", "r1", &document, &target, "t").unwrap();
        assert_eq!(result.task_count, 1);
        let bytes = std::fs::read(&target).unwrap();
        assert_eq!(&bytes[..3], &[0xEF, 0xBB, 0xBF]);
        let audits = ga::query_all(
            &storage,
            "audit_events",
            &["event_type", "payload_json"],
            vec![ga::eq(
                "audit_events",
                "event_type",
                json!("meeting_tasks.exported"),
            )],
        )
        .unwrap();
        assert_eq!(audits.len(), 1);
        let payload = audits[0]["audit_events.payload_json"].to_string();
        assert!(payload.contains("\"taskCount\":1") && payload.contains("sha256"));
        assert!(!payload.contains("Send the budget"));
        std::fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn unknown_formats_are_refused() {
        assert_eq!(ExportFormat::parse("csv").unwrap(), ExportFormat::Csv);
        assert_eq!(
            ExportFormat::parse("minutes_md").unwrap(),
            ExportFormat::MinutesMd
        );
        assert!(ExportFormat::parse("docx").is_err());
    }
}
