//! Confirmed meeting tasks (P1 of the meeting task assignment spec).
//!
//! AI extraction writes action items as `ai_proposed` graph edges. This
//! module is the only writer of the confirmed-task layer: a person reviews a
//! proposal, edits it, assigns it and confirms or rejects it. Everything here
//! is local; nothing in this module opens a network connection.
//!
//! @req FR-118 — review, confirm and reject AI-proposed meeting action items
//! @req FR-119 — assign an owner, due date and priority to a confirmed task
//! @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §4
//! @tested src-tauri/src/meeting_tasks.rs (mod tests)

use crate::genesis_adapter as ga;
use genesis_block_native::{RelationalRowMutation, Storage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeSet, HashMap, HashSet};
use uuid::Uuid;

pub(crate) const STATUS_CONFIRMED: &str = "confirmed";
pub(crate) const STATUS_REJECTED: &str = "rejected";
pub(crate) const STATUS_CANCELLED: &str = "cancelled";

const MAX_TITLE_CHARS: usize = 200;
const MAX_DESCRIPTION_CHARS: usize = 2000;
const MAX_ASSIGNEE_CHARS: usize = 120;
const MAX_SUGGESTIONS: usize = 30;

const TASK_COLUMNS: &[&str] = &[
    "id",
    "project_id",
    "recording_id",
    "source_node_id",
    "title",
    "description",
    "assignee_label",
    "assignee_ref",
    "due_date",
    "priority",
    "status",
    "evidence_segment_ids_json",
    "revision",
    "confirmed_by",
    "confirmed_at",
    "updated_at",
];

const EDGE_COLUMNS: &[&str] = &[
    "id",
    "project_id",
    "source_node_id",
    "target_node_id",
    "predicate",
    "epistemic_status",
    "provenance_json",
    "created_at",
    "updated_at",
];

/// What the person typed. Every field is validated by [`validate_draft`].
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingTaskDraft {
    pub(crate) title: String,
    #[serde(default)]
    pub(crate) description: Option<String>,
    #[serde(default)]
    pub(crate) assignee_label: Option<String>,
    #[serde(default)]
    pub(crate) due_date: Option<String>,
    #[serde(default)]
    pub(crate) priority: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ValidDraft {
    pub(crate) title: String,
    pub(crate) description: Option<String>,
    pub(crate) assignee_label: Option<String>,
    pub(crate) due_date: Option<String>,
    pub(crate) priority: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingTaskProposal {
    pub(crate) source_node_id: String,
    pub(crate) title: String,
    /// The owner the model guessed. Shown as a hint, never filled in.
    pub(crate) owner_hint: Option<String>,
    pub(crate) confidence: Option<f64>,
    pub(crate) evidence_segment_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct MeetingTask {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) recording_id: String,
    pub(crate) source_node_id: Option<String>,
    pub(crate) title: String,
    pub(crate) description: Option<String>,
    pub(crate) assignee_label: Option<String>,
    pub(crate) due_date: Option<String>,
    pub(crate) priority: String,
    pub(crate) status: String,
    pub(crate) evidence_segment_ids: Vec<String>,
    pub(crate) revision: i64,
    pub(crate) confirmed_at: String,
    pub(crate) updated_at: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RecordingMeetingTasks {
    pub(crate) proposals: Vec<MeetingTaskProposal>,
    pub(crate) tasks: Vec<MeetingTask>,
    pub(crate) assignee_suggestions: Vec<String>,
}

/// The task id for a reviewed proposal. Deterministic so a second confirm of
/// the same proposal finds the first row instead of creating a duplicate.
pub(crate) fn task_id_for_proposal(source_node_id: &str) -> String {
    format!("mtask:{source_node_id}")
}

fn meeting_node_id(recording_id: &str) -> String {
    format!("meeting:{recording_id}")
}

fn optional_text(value: Option<String>, field: &str, max: usize) -> Result<Option<String>, String> {
    let Some(value) = value else { return Ok(None) };
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > max {
        return Err(format!("{field} must be at most {max} characters"));
    }
    Ok(Some(trimmed.to_owned()))
}

fn valid_iso_date(value: &str) -> bool {
    value.len() == 10 && chrono::NaiveDate::parse_from_str(value, "%Y-%m-%d").is_ok()
}

/// Checks and normalises a draft. Pure, so the rules are unit-tested.
pub(crate) fn validate_draft(draft: MeetingTaskDraft) -> Result<ValidDraft, String> {
    let title = draft.title.trim().to_owned();
    if title.is_empty() {
        return Err("title is required".into());
    }
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(format!(
            "title must be at most {MAX_TITLE_CHARS} characters"
        ));
    }
    let description = optional_text(draft.description, "description", MAX_DESCRIPTION_CHARS)?;
    let assignee_label = optional_text(draft.assignee_label, "assignee", MAX_ASSIGNEE_CHARS)?;
    let due_date = match draft.due_date.map(|value| value.trim().to_owned()) {
        Some(value) if value.is_empty() => None,
        Some(value) if valid_iso_date(&value) => Some(value),
        Some(_) => return Err("due date must be YYYY-MM-DD".into()),
        None => None,
    };
    let priority = match draft.priority.as_deref().map(str::trim) {
        None | Some("") => "normal".to_owned(),
        Some(value @ ("low" | "normal" | "high")) => value.to_owned(),
        Some(_) => return Err("priority must be low, normal or high".into()),
    };
    Ok(ValidDraft {
        title,
        description,
        assignee_label,
        due_date,
        priority,
    })
}

fn text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn parse_json_value(value: Option<&Value>) -> Value {
    match value {
        Some(Value::String(raw)) => serde_json::from_str(raw).unwrap_or(Value::Null),
        Some(other) => other.clone(),
        None => Value::Null,
    }
}

fn string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

fn task_from_row(row: &Value) -> Option<MeetingTask> {
    Some(MeetingTask {
        id: text(row, "meeting_tasks.id")?,
        project_id: text(row, "meeting_tasks.project_id")?,
        recording_id: text(row, "meeting_tasks.recording_id")?,
        source_node_id: text(row, "meeting_tasks.source_node_id"),
        title: text(row, "meeting_tasks.title")?,
        description: text(row, "meeting_tasks.description"),
        assignee_label: text(row, "meeting_tasks.assignee_label"),
        due_date: text(row, "meeting_tasks.due_date"),
        priority: text(row, "meeting_tasks.priority")?,
        status: text(row, "meeting_tasks.status")?,
        evidence_segment_ids: string_list(&parse_json_value(
            row.get("meeting_tasks.evidence_segment_ids_json"),
        )),
        revision: row.get("meeting_tasks.revision").and_then(Value::as_i64)?,
        confirmed_at: text(row, "meeting_tasks.confirmed_at")?,
        updated_at: text(row, "meeting_tasks.updated_at")?,
    })
}

fn task_row(task: &MeetingTask, confirmed_by: &str) -> Value {
    json!({
        "id": task.id,
        "project_id": task.project_id,
        "recording_id": task.recording_id,
        "source_node_id": task.source_node_id,
        "title": task.title,
        "description": task.description,
        "assignee_label": task.assignee_label,
        "assignee_ref": null,
        "due_date": task.due_date,
        "priority": task.priority,
        "status": task.status,
        "evidence_segment_ids_json": task.evidence_segment_ids,
        "revision": task.revision,
        "confirmed_by": confirmed_by,
        "confirmed_at": task.confirmed_at,
        "updated_at": task.updated_at,
    })
}

fn audit(project_id: &str, event_type: &str, payload: Value, at: &str) -> RelationalRowMutation {
    ga::upsert(
        "audit_events",
        json!({
            "id": Uuid::new_v4().to_string(),
            "project_id": project_id,
            "event_type": event_type,
            "actor": "user",
            "payload_json": payload,
            "created_at": at,
        }),
    )
}

fn ensure_recording_in_project(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<(), String> {
    let rows = ga::query_all(
        storage,
        "recordings",
        &["id", "project_id"],
        vec![ga::eq("recordings", "id", json!(recording_id))],
    )?;
    match rows.first() {
        Some(row) if text(row, "recordings.project_id").as_deref() == Some(project_id) => Ok(()),
        _ => Err("recording not found in this project".into()),
    }
}

fn tasks_for_recording(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<Vec<MeetingTask>, String> {
    let rows = ga::query_all(
        storage,
        "meeting_tasks",
        TASK_COLUMNS,
        vec![ga::eq("meeting_tasks", "recording_id", json!(recording_id))],
    )?;
    Ok(rows
        .iter()
        .filter_map(task_from_row)
        .filter(|task| task.project_id == project_id)
        .collect())
}

fn task_by_id(storage: &Storage, task_id: &str) -> Result<Option<MeetingTask>, String> {
    let rows = ga::query_all(
        storage,
        "meeting_tasks",
        TASK_COLUMNS,
        vec![ga::eq("meeting_tasks", "id", json!(task_id))],
    )?;
    Ok(rows.first().and_then(task_from_row))
}

/// Proposal edges for one recording, keyed by source node id.
fn proposal_edges(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<Vec<Value>, String> {
    let rows = ga::query_all(
        storage,
        "graph_edges",
        EDGE_COLUMNS,
        vec![ga::eq(
            "graph_edges",
            "target_node_id",
            json!(meeting_node_id(recording_id)),
        )],
    )?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            text(row, "graph_edges.project_id").as_deref() == Some(project_id)
                && text(row, "graph_edges.predicate").as_deref() == Some("extracted_from")
        })
        .collect())
}

fn action_item_labels(
    storage: &Storage,
    project_id: &str,
) -> Result<HashMap<String, String>, String> {
    let rows = ga::query_all(
        storage,
        "graph_nodes",
        &["id", "project_id", "label"],
        vec![ga::eq("graph_nodes", "entity_type", json!("action_item"))],
    )?;
    Ok(rows
        .iter()
        .filter(|row| text(row, "graph_nodes.project_id").as_deref() == Some(project_id))
        .filter_map(|row| {
            Some((
                text(row, "graph_nodes.id")?,
                text(row, "graph_nodes.label")?,
            ))
        })
        .collect())
}

/// Source node ids that already have a reviewed row anywhere in the project.
/// Used by the Home task pool so reviewed proposals stop appearing there.
pub(crate) fn reviewed_source_node_ids(storage: &Storage) -> Result<HashSet<String>, String> {
    let rows = ga::query_all(storage, "meeting_tasks", &["id", "source_node_id"], vec![])?;
    Ok(rows
        .iter()
        .filter_map(|row| text(row, "meeting_tasks.source_node_id"))
        .collect())
}

fn is_placeholder_speaker(name: &str) -> bool {
    let lower = name.trim().to_lowercase();
    lower.is_empty()
        || lower.starts_with("speaker_")
        || lower.starts_with("speaker ")
        || lower.starts_with("ผู้พูด")
        || lower.chars().all(|ch| ch.is_ascii_digit())
}

/// Names a person can pick as the assignee: names already used for tasks in
/// the project, then named speakers. Free text is always allowed as well.
fn assignee_suggestions(storage: &Storage, project_id: &str) -> Result<Vec<String>, String> {
    let mut names = BTreeSet::new();
    let tasks = ga::query_all(
        storage,
        "meeting_tasks",
        &["id", "project_id", "assignee_label", "status"],
        vec![ga::eq("meeting_tasks", "project_id", json!(project_id))],
    )?;
    for row in &tasks {
        if text(row, "meeting_tasks.status").as_deref() == Some(STATUS_REJECTED) {
            continue;
        }
        if let Some(name) = text(row, "meeting_tasks.assignee_label") {
            names.insert(name);
        }
    }
    let speakers = ga::query_all(
        storage,
        "speakers",
        &["id", "project_id", "display_name"],
        vec![ga::eq("speakers", "project_id", json!(project_id))],
    )?;
    for row in &speakers {
        if let Some(name) = text(row, "speakers.display_name") {
            if !is_placeholder_speaker(&name) {
                names.insert(name.trim().to_owned());
            }
        }
    }
    Ok(names.into_iter().take(MAX_SUGGESTIONS).collect())
}

/// Everything the review panel needs for one recording.
pub(crate) fn list_for_recording(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<RecordingMeetingTasks, String> {
    ensure_recording_in_project(storage, project_id, recording_id)?;
    let tasks = tasks_for_recording(storage, project_id, recording_id)?;
    let reviewed: HashSet<String> = tasks
        .iter()
        .filter_map(|task| task.source_node_id.clone())
        .collect();
    let labels = action_item_labels(storage, project_id)?;
    let mut proposals = Vec::new();
    for edge in proposal_edges(storage, project_id, recording_id)? {
        if text(&edge, "graph_edges.epistemic_status").as_deref() != Some("ai_proposed") {
            continue;
        }
        let Some(node_id) = text(&edge, "graph_edges.source_node_id") else {
            continue;
        };
        if reviewed.contains(&node_id) {
            continue;
        }
        let Some(title) = labels.get(&node_id) else {
            continue;
        };
        let provenance = parse_json_value(edge.get("graph_edges.provenance_json"));
        proposals.push(MeetingTaskProposal {
            source_node_id: node_id,
            title: title.clone(),
            owner_hint: provenance
                .get("owner")
                .and_then(Value::as_str)
                .map(str::to_owned),
            confidence: provenance.get("confidence").and_then(Value::as_f64),
            evidence_segment_ids: string_list(
                provenance.get("evidenceSegmentIds").unwrap_or(&Value::Null),
            ),
        });
    }
    proposals.sort_by(|left, right| left.title.cmp(&right.title));
    let mut confirmed: Vec<MeetingTask> = tasks
        .into_iter()
        .filter(|task| task.status == STATUS_CONFIRMED)
        .collect();
    confirmed.sort_by(|left, right| {
        left.confirmed_at
            .cmp(&right.confirmed_at)
            .then_with(|| left.id.cmp(&right.id))
    });
    Ok(RecordingMeetingTasks {
        proposals,
        tasks: confirmed,
        assignee_suggestions: assignee_suggestions(storage, project_id)?,
    })
}

/// The proposal edge for `source_node_id`, still waiting for review.
fn pending_proposal_edge(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    source_node_id: &str,
) -> Result<Value, String> {
    proposal_edges(storage, project_id, recording_id)?
        .into_iter()
        .find(|edge| text(edge, "graph_edges.source_node_id").as_deref() == Some(source_node_id))
        .ok_or_else(|| "this AI proposal was not found for the recording".to_string())
}

/// Rewrites the full edge row with a new epistemic status. Every column is
/// carried over because an upsert with a missing column clears it.
fn edge_with_status(edge: &Value, status: &str, at: &str) -> Result<RelationalRowMutation, String> {
    let column = |name: &str| {
        edge.get(format!("graph_edges.{name}"))
            .cloned()
            .ok_or_else(|| format!("proposal edge is missing {name}"))
    };
    Ok(ga::upsert(
        "graph_edges",
        json!({
            "id": column("id")?,
            "project_id": column("project_id")?,
            "source_node_id": column("source_node_id")?,
            "target_node_id": column("target_node_id")?,
            "predicate": column("predicate")?,
            "epistemic_status": status,
            "provenance_json": column("provenance_json")?,
            "created_at": column("created_at")?,
            "updated_at": at,
        }),
    ))
}

fn evidence_from_edge(edge: &Value) -> Vec<String> {
    let provenance = parse_json_value(edge.get("graph_edges.provenance_json"));
    string_list(provenance.get("evidenceSegmentIds").unwrap_or(&Value::Null))
}

/// Confirms an AI proposal as a task. Confirming the same proposal again
/// returns the existing task unchanged.
pub(crate) fn confirm_proposal(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    source_node_id: &str,
    draft: MeetingTaskDraft,
    at: &str,
) -> Result<MeetingTask, String> {
    ensure_recording_in_project(storage, project_id, recording_id)?;
    let task_id = task_id_for_proposal(source_node_id);
    if let Some(existing) = task_by_id(storage, &task_id)? {
        if existing.status == STATUS_CONFIRMED {
            return Ok(existing);
        }
        return Err("this AI proposal was already reviewed".into());
    }
    let draft = validate_draft(draft)?;
    let edge = pending_proposal_edge(storage, project_id, recording_id, source_node_id)?;
    let task = MeetingTask {
        id: task_id,
        project_id: project_id.to_owned(),
        recording_id: recording_id.to_owned(),
        source_node_id: Some(source_node_id.to_owned()),
        title: draft.title,
        description: draft.description,
        assignee_label: draft.assignee_label,
        due_date: draft.due_date,
        priority: draft.priority,
        status: STATUS_CONFIRMED.to_owned(),
        evidence_segment_ids: evidence_from_edge(&edge),
        revision: 1,
        confirmed_at: at.to_owned(),
        updated_at: at.to_owned(),
    };
    ga::commit_rows(
        storage,
        vec![
            ga::upsert("meeting_tasks", task_row(&task, "user")),
            edge_with_status(&edge, "confirmed", at)?,
            audit(
                project_id,
                "meeting_task.confirmed",
                json!({"taskId": task.id, "recordingId": recording_id, "sourceNodeId": source_node_id}),
                at,
            ),
        ],
    )?;
    Ok(task)
}

/// Rejects an AI proposal. It stays out of every list, including after the
/// summary is generated again.
pub(crate) fn reject_proposal(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    source_node_id: &str,
    at: &str,
) -> Result<(), String> {
    ensure_recording_in_project(storage, project_id, recording_id)?;
    let task_id = task_id_for_proposal(source_node_id);
    if let Some(existing) = task_by_id(storage, &task_id)? {
        if existing.status == STATUS_REJECTED {
            return Ok(());
        }
        return Err("this AI proposal was already confirmed".into());
    }
    let edge = pending_proposal_edge(storage, project_id, recording_id, source_node_id)?;
    let labels = action_item_labels(storage, project_id)?;
    let title = labels
        .get(source_node_id)
        .cloned()
        .unwrap_or_else(|| "ข้อเสนอที่ปฏิเสธ".to_owned());
    let record = MeetingTask {
        id: task_id,
        project_id: project_id.to_owned(),
        recording_id: recording_id.to_owned(),
        source_node_id: Some(source_node_id.to_owned()),
        title,
        description: None,
        assignee_label: None,
        due_date: None,
        priority: "normal".to_owned(),
        status: STATUS_REJECTED.to_owned(),
        evidence_segment_ids: evidence_from_edge(&edge),
        revision: 1,
        confirmed_at: at.to_owned(),
        updated_at: at.to_owned(),
    };
    ga::commit_rows(
        storage,
        vec![
            ga::upsert("meeting_tasks", task_row(&record, "user")),
            edge_with_status(&edge, "disputed", at)?,
            audit(
                project_id,
                "meeting_task.rejected",
                json!({"recordingId": recording_id, "sourceNodeId": source_node_id}),
                at,
            ),
        ],
    )
}

/// Adds a task the AI did not propose.
pub(crate) fn create_manual(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    draft: MeetingTaskDraft,
    at: &str,
) -> Result<MeetingTask, String> {
    ensure_recording_in_project(storage, project_id, recording_id)?;
    let draft = validate_draft(draft)?;
    let task = MeetingTask {
        id: format!("mtask:{}", Uuid::new_v4()),
        project_id: project_id.to_owned(),
        recording_id: recording_id.to_owned(),
        source_node_id: None,
        title: draft.title,
        description: draft.description,
        assignee_label: draft.assignee_label,
        due_date: draft.due_date,
        priority: draft.priority,
        status: STATUS_CONFIRMED.to_owned(),
        evidence_segment_ids: Vec::new(),
        revision: 1,
        confirmed_at: at.to_owned(),
        updated_at: at.to_owned(),
    };
    ga::commit_rows(
        storage,
        vec![
            ga::upsert("meeting_tasks", task_row(&task, "user")),
            audit(
                project_id,
                "meeting_task.created",
                json!({"taskId": task.id, "recordingId": recording_id}),
                at,
            ),
        ],
    )?;
    Ok(task)
}

fn editable_task(
    storage: &Storage,
    project_id: &str,
    task_id: &str,
    expected_revision: i64,
) -> Result<MeetingTask, String> {
    let task = task_by_id(storage, task_id)?
        .filter(|task| task.project_id == project_id)
        .ok_or_else(|| "task not found in this project".to_string())?;
    if task.status != STATUS_CONFIRMED {
        return Err("only a confirmed task can be changed".into());
    }
    if task.revision != expected_revision {
        return Err("the task changed since it was opened; reload and try again".into());
    }
    Ok(task)
}

/// Edits a confirmed task. `expected_revision` guards against overwriting a
/// newer edit; each change bumps the revision.
pub(crate) fn update_task(
    storage: &Storage,
    project_id: &str,
    task_id: &str,
    expected_revision: i64,
    draft: MeetingTaskDraft,
    at: &str,
) -> Result<MeetingTask, String> {
    let current = editable_task(storage, project_id, task_id, expected_revision)?;
    let draft = validate_draft(draft)?;
    let mut changed = Vec::new();
    if draft.title != current.title {
        changed.push("title");
    }
    if draft.description != current.description {
        changed.push("description");
    }
    if draft.assignee_label != current.assignee_label {
        changed.push("assignee");
    }
    if draft.due_date != current.due_date {
        changed.push("dueDate");
    }
    if draft.priority != current.priority {
        changed.push("priority");
    }
    if changed.is_empty() {
        return Ok(current);
    }
    let task = MeetingTask {
        title: draft.title,
        description: draft.description,
        assignee_label: draft.assignee_label,
        due_date: draft.due_date,
        priority: draft.priority,
        revision: current.revision + 1,
        updated_at: at.to_owned(),
        ..current
    };
    ga::commit_rows(
        storage,
        vec![
            ga::upsert("meeting_tasks", task_row(&task, "user")),
            audit(
                project_id,
                "meeting_task.updated",
                json!({"taskId": task.id, "revision": task.revision, "changed": changed}),
                at,
            ),
        ],
    )?;
    Ok(task)
}

/// Cancels a confirmed task. The row stays for history.
pub(crate) fn cancel_task(
    storage: &Storage,
    project_id: &str,
    task_id: &str,
    expected_revision: i64,
    at: &str,
) -> Result<MeetingTask, String> {
    let current = editable_task(storage, project_id, task_id, expected_revision)?;
    let task = MeetingTask {
        status: STATUS_CANCELLED.to_owned(),
        revision: current.revision + 1,
        updated_at: at.to_owned(),
        ..current
    };
    ga::commit_rows(
        storage,
        vec![
            ga::upsert("meeting_tasks", task_row(&task, "user")),
            audit(
                project_id,
                "meeting_task.cancelled",
                json!({"taskId": task.id, "revision": task.revision}),
                at,
            ),
        ],
    )?;
    Ok(task)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(title: &str) -> MeetingTaskDraft {
        MeetingTaskDraft {
            title: title.into(),
            ..MeetingTaskDraft::default()
        }
    }

    fn open_storage() -> (std::path::PathBuf, Storage) {
        let path = std::env::temp_dir().join(format!("fung-meeting-tasks-{}", Uuid::new_v4()));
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

    /// One project, one recording, two AI proposals (as graph_build writes them).
    fn seed(storage: &Storage) {
        let provenance = json!({
            "actor": "ai",
            "owner": "Somchai",
            "confidence": 0.8,
            "evidenceSegmentIds": ["s1", "s2"],
        })
        .to_string();
        let mut rows = vec![
            ga::upsert(
                "projects",
                json!({"id":"p1","name":"Weekly","storage_path":"s","active_recording_id":null,"created_at":"t","updated_at":"t"}),
            ),
            ga::upsert(
                "recordings",
                json!({"id":"r1","project_id":"p1","source":"import","input_path":null,"canonical_audio_path":"c","status":"completed","duration_ms":10,"created_at":"t","updated_at":"t"}),
            ),
            ga::upsert(
                "graph_nodes",
                json!({"id":"meeting:r1","project_id":"p1","entity_type":"meeting","entity_id":"r1","label":"Weekly sync","position_x":50.0,"position_y":50.0,"created_at":"t","updated_at":"t"}),
            ),
            ga::upsert(
                "speakers",
                json!({"id":"sp1","project_id":"p1","key":"SPEAKER_00","display_name":"Nok","confidence":null,"created_at":"t","updated_at":"t"}),
            ),
            ga::upsert(
                "speakers",
                json!({"id":"sp2","project_id":"p1","key":"SPEAKER_01","display_name":"SPEAKER_01","confidence":null,"created_at":"t","updated_at":"t"}),
            ),
        ];
        for (node, label) in [("ai:a1", "Send the budget"), ("ai:a2", "Book the room")] {
            rows.push(ga::upsert(
                "graph_nodes",
                json!({"id":node,"project_id":"p1","entity_type":"action_item","entity_id":node,"label":label,"position_x":70.0,"position_y":30.0,"created_at":"t","updated_at":"t"}),
            ));
            rows.push(ga::upsert(
                "graph_edges",
                json!({"id":format!("gxe:r1:{node}"),"project_id":"p1","source_node_id":node,"target_node_id":"meeting:r1","predicate":"extracted_from","epistemic_status":"ai_proposed","provenance_json":provenance,"created_at":"t","updated_at":"t"}),
            ));
        }
        ga::commit_rows(storage, rows).unwrap();
    }

    fn edge_status(storage: &Storage, node: &str) -> String {
        let rows = ga::query_all(
            storage,
            "graph_edges",
            &["id", "epistemic_status", "provenance_json"],
            vec![ga::eq("graph_edges", "source_node_id", json!(node))],
        )
        .unwrap();
        text(&rows[0], "graph_edges.epistemic_status").unwrap()
    }

    #[test]
    fn schema_v18_adds_meeting_tasks() {
        let current = ga::schema_v18();
        assert_eq!(current.schema_version, 18);
        assert_eq!(current.previous_version, Some(17));
        let table = current
            .tables
            .iter()
            .find(|table| table.name == "meeting_tasks")
            .expect("meeting_tasks table");
        for column in TASK_COLUMNS {
            assert!(table.columns.iter().any(|c| c.name == *column), "{column}");
        }
    }

    #[test]
    fn draft_validation_normalises_and_rejects_bad_input() {
        let valid = validate_draft(MeetingTaskDraft {
            title: "  ส่งงบประมาณ  ".into(),
            description: Some("   ".into()),
            assignee_label: Some(" Nok ".into()),
            due_date: Some("2026-12-05".into()),
            priority: None,
        })
        .unwrap();
        assert_eq!(valid.title, "ส่งงบประมาณ");
        assert_eq!(valid.description, None);
        assert_eq!(valid.assignee_label.as_deref(), Some("Nok"));
        assert_eq!(valid.priority, "normal");

        assert!(validate_draft(draft("   ")).is_err());
        assert!(validate_draft(draft(&"ก".repeat(201))).is_err());
        assert!(validate_draft(draft(&"ก".repeat(200))).is_ok());
        for bad in ["2026-13-01", "5/12/2026", "2026-2-1", "tomorrow"] {
            let result = validate_draft(MeetingTaskDraft {
                due_date: Some(bad.into()),
                ..draft("x")
            });
            assert!(result.is_err(), "{bad}");
        }
        assert!(validate_draft(MeetingTaskDraft {
            priority: Some("urgent".into()),
            ..draft("x")
        })
        .is_err());
    }

    #[test]
    fn placeholder_speaker_names_are_not_suggested() {
        assert!(is_placeholder_speaker("SPEAKER_00"));
        assert!(is_placeholder_speaker("Speaker 2"));
        assert!(is_placeholder_speaker("ผู้พูด 1"));
        assert!(!is_placeholder_speaker("Nok"));
    }

    #[test]
    fn listing_shows_proposals_with_hints_and_named_speakers() {
        let (path, storage) = open_storage();
        seed(&storage);
        let listed = list_for_recording(&storage, "p1", "r1").unwrap();
        assert_eq!(listed.tasks, vec![]);
        assert_eq!(listed.proposals.len(), 2);
        assert_eq!(listed.proposals[0].title, "Book the room");
        assert_eq!(listed.proposals[0].owner_hint.as_deref(), Some("Somchai"));
        assert_eq!(listed.proposals[0].evidence_segment_ids, vec!["s1", "s2"]);
        assert_eq!(listed.assignee_suggestions, vec!["Nok"]);
        assert!(list_for_recording(&storage, "other", "r1").is_err());
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn confirming_creates_one_task_and_marks_the_edge_confirmed() {
        let (path, storage) = open_storage();
        seed(&storage);
        let task = confirm_proposal(
            &storage,
            "p1",
            "r1",
            "ai:a1",
            MeetingTaskDraft {
                title: "Send the Q4 budget".into(),
                assignee_label: Some("Nok".into()),
                due_date: Some("2026-12-05".into()),
                priority: Some("high".into()),
                ..MeetingTaskDraft::default()
            },
            "2026-11-29T10:00:00Z",
        )
        .unwrap();
        assert_eq!(task.id, "mtask:ai:a1");
        assert_eq!(task.evidence_segment_ids, vec!["s1", "s2"]);
        assert_eq!(edge_status(&storage, "ai:a1"), "confirmed");

        // A second confirm is a no-op that returns the first task.
        let again =
            confirm_proposal(&storage, "p1", "r1", "ai:a1", draft("other"), "later").unwrap();
        assert_eq!(again, task);

        let listed = list_for_recording(&storage, "p1", "r1").unwrap();
        assert_eq!(listed.tasks, vec![task]);
        assert_eq!(listed.proposals.len(), 1);
        assert_eq!(listed.proposals[0].source_node_id, "ai:a2");
        assert!(reviewed_source_node_ids(&storage)
            .unwrap()
            .contains("ai:a1"));
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn rejected_proposals_stay_hidden_after_extraction_runs_again() {
        let (path, storage) = open_storage();
        seed(&storage);
        reject_proposal(&storage, "p1", "r1", "ai:a2", "2026-11-29T10:00:00Z").unwrap();
        assert_eq!(edge_status(&storage, "ai:a2"), "disputed");
        // Rejecting twice is fine; confirming a rejected proposal is not.
        reject_proposal(&storage, "p1", "r1", "ai:a2", "later").unwrap();
        assert!(confirm_proposal(&storage, "p1", "r1", "ai:a2", draft("x"), "later").is_err());

        // A summary rerun rewrites the same edge back to ai_proposed.
        seed(&storage);
        let listed = list_for_recording(&storage, "p1", "r1").unwrap();
        assert_eq!(
            listed
                .proposals
                .iter()
                .map(|p| p.source_node_id.as_str())
                .collect::<Vec<_>>(),
            vec!["ai:a1"]
        );
        assert!(listed.tasks.is_empty());
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn manual_tasks_edits_and_cancel_bump_the_revision() {
        let (path, storage) = open_storage();
        seed(&storage);
        let task = create_manual(&storage, "p1", "r1", draft("Write the minutes"), "t1").unwrap();
        assert!(task.source_node_id.is_none());
        assert_eq!(task.revision, 1);

        let unchanged = update_task(
            &storage,
            "p1",
            &task.id,
            1,
            draft("Write the minutes"),
            "t2",
        )
        .unwrap();
        assert_eq!(unchanged.revision, 1);

        let edited = update_task(
            &storage,
            "p1",
            &task.id,
            1,
            MeetingTaskDraft {
                assignee_label: Some("Ploy".into()),
                ..draft("Write the minutes")
            },
            "t3",
        )
        .unwrap();
        assert_eq!(edited.revision, 2);
        assert_eq!(edited.assignee_label.as_deref(), Some("Ploy"));

        // A stale revision is refused rather than overwriting the newer edit.
        assert!(update_task(&storage, "p1", &task.id, 1, draft("Old"), "t4").is_err());
        assert!(update_task(&storage, "other", &task.id, 2, draft("x"), "t4").is_err());

        let cancelled = cancel_task(&storage, "p1", &task.id, 2, "t5").unwrap();
        assert_eq!(cancelled.status, STATUS_CANCELLED);
        assert_eq!(cancelled.revision, 3);
        assert!(update_task(&storage, "p1", &task.id, 3, draft("x"), "t6").is_err());

        let listed = list_for_recording(&storage, "p1", "r1").unwrap();
        assert!(listed.tasks.is_empty());
        assert!(listed.assignee_suggestions.contains(&"Ploy".to_owned()));

        let audits =
            ga::query_all(&storage, "audit_events", &["id", "event_type"], vec![]).unwrap();
        let kinds: Vec<String> = audits
            .iter()
            .filter_map(|row| text(row, "audit_events.event_type"))
            .filter(|kind| kind.starts_with("meeting_task."))
            .collect();
        assert_eq!(kinds.len(), 3, "{kinds:?}");
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }
}
