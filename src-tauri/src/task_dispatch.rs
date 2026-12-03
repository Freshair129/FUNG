//! Sending confirmed meeting tasks to Zuri Mission Control (P3).
//!
//! FUNG calls Zuri's existing `meeting-action-intake.v1` API: a local
//! preview first, then `dry-run`, then `commit` once the person confirms.
//! The request goes only to the destination's registered https host, to two
//! fixed paths, without a proxy or redirects. The API key stays in the OS
//! keyring; GenesisBlockDB holds only the destination settings and the
//! outcome of each send.
//!
//! Contract source: zuri.ai `apps/server/src/modules/project-manager/import/
//! meeting-contracts.js` (`zMeetingActionIntake`, last changed in zuri.ai
//! commit e88c53df6dc5f7b8284848c3186c19c01d4f3509).
//!
//! @req FR-121 — send confirmed tasks to Zuri Mission Control with preview and approval
//! @req FR-123 — per-task send status and duplicate protection
//! @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §6.2, §7, §9
//! @tested src-tauri/src/task_dispatch.rs (mod tests)

use crate::genesis_adapter as ga;
use crate::meeting_tasks::{self, MeetingTask};
use genesis_block_native::{RelationalRowMutation, Storage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::time::Duration;
use uuid::Uuid;

pub(crate) const KIND_ZURI: &str = "zuri";
const CONTRACT: &str = "meeting-action-intake.v1";
const DRY_RUN_PATH: &str = "/api/import/meeting-actions/dry-run";
const COMMIT_PATH: &str = "/api/import/meeting-actions/commit";
pub(crate) const KEYRING_SERVICE: &str = "FUNG";
pub(crate) const REQUEST_TIMEOUT: Duration = Duration::from_secs(20);
/// Zuri gives a commit transaction up to 120 s; waiting less would cut off
/// a commit that is still being saved.
pub(crate) const COMMIT_TIMEOUT: Duration = Duration::from_secs(130);
/// Zuri API access keys start with this prefix.
const ZURI_KEY_PREFIX: &str = "apik_";
/// A commit whose outcome is not known: it may have been saved in Zuri.
pub(crate) const STATUS_UNKNOWN: &str = "unknown";
pub(crate) const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub(crate) const MAX_RESPONSE_BYTES: usize = 1_000_000;
const MAX_ACTIONS: usize = 200;
const MAX_EVIDENCE: usize = 30;
const MAX_REPORTED_ERRORS: usize = 10;
const MAX_REPORTED_TEXT: usize = 300;

const STATUS_CHECKED: &str = "checked";
pub(crate) const STATUS_SENT: &str = "sent";
pub(crate) const STATUS_FAILED: &str = "failed";

pub(crate) const DESTINATION_COLUMNS: &[&str] = &[
    "id",
    "project_id",
    "kind",
    "label",
    "base_url",
    "workspace_code",
    "project_code",
    "workstream_code",
    "source_user_id",
    "credential_account",
    "created_at",
    "updated_at",
];

pub(crate) const DISPATCH_COLUMNS: &[&str] = &[
    "id",
    "project_id",
    "recording_id",
    "task_id",
    "task_revision",
    "target_kind",
    "destination_id",
    "preview_hash",
    "idempotency_key",
    "status",
    "external_ref",
    "external_url",
    "error_code",
    "created_at",
    "finished_at",
];

// ---------------------------------------------------------------------------
// Credentials

/// Where the destination API key lives. Production uses the OS keyring; tests
/// use memory so they never touch the real credential store.
pub(crate) trait CredentialStore {
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    fn set(&self, account: &str, secret: &str) -> Result<(), String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

pub(crate) struct KeyringCredentials;

impl CredentialStore for KeyringCredentials {
    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let entry =
            keyring::Entry::new(KEYRING_SERVICE, account).map_err(|_| "keyring_unavailable")?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("keyring_unavailable".into()),
        }
    }

    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        keyring::Entry::new(KEYRING_SERVICE, account)
            .and_then(|entry| entry.set_password(secret))
            .map_err(|_| "keyring_unavailable".into())
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let entry =
            keyring::Entry::new(KEYRING_SERVICE, account).map_err(|_| "keyring_unavailable")?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("keyring_unavailable".into()),
        }
    }
}

// ---------------------------------------------------------------------------
// Destination settings

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskDestination {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    pub(crate) base_url: String,
    pub(crate) host: String,
    pub(crate) workspace_code: String,
    pub(crate) project_code: Option<String>,
    pub(crate) workstream_code: Option<String>,
    /// The id the Zuri owner binds to a Person (`/api/identity/meeting-bindings`).
    pub(crate) source_user_id: String,
    pub(crate) has_token: bool,
    pub(crate) updated_at: String,
    #[serde(skip)]
    credential_account: String,
    #[serde(skip)]
    created_at: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskDestinationInput {
    #[serde(default)]
    pub(crate) label: Option<String>,
    pub(crate) base_url: String,
    pub(crate) workspace_code: String,
    #[serde(default)]
    pub(crate) project_code: Option<String>,
    #[serde(default)]
    pub(crate) workstream_code: Option<String>,
    /// Only sent when the person types a new key; never returned.
    #[serde(default)]
    pub(crate) token: Option<String>,
}

pub(crate) fn destination_id(project_id: &str) -> String {
    format!("{KIND_ZURI}:{project_id}")
}

pub(crate) fn credential_account(destination_id: &str) -> String {
    format!("task-destinations/{destination_id}")
}

/// Accepts only an `https://` origin with an optional path prefix. No
/// credentials, query or fragment, so nothing can ride along in the URL.
pub(crate) fn validate_base_url(raw: &str) -> Result<(String, String), String> {
    let parsed = url::Url::parse(raw.trim()).map_err(|_| "base_url_invalid".to_string())?;
    if parsed.scheme() != "https" {
        return Err("base_url_not_https".into());
    }
    let host = parsed
        .host_str()
        .filter(|host| !host.is_empty())
        .ok_or_else(|| "base_url_invalid".to_string())?
        .to_ascii_lowercase();
    if !parsed.username().is_empty() || parsed.password().is_some() {
        return Err("base_url_has_credentials".into());
    }
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return Err("base_url_has_query".into());
    }
    let origin = match parsed.port() {
        Some(port) => format!("https://{host}:{port}"),
        None => format!("https://{host}"),
    };
    let path = parsed.path().trim_end_matches('/');
    Ok((format!("{origin}{path}"), host))
}

fn validate_code(
    value: Option<&str>,
    field: &str,
    required: bool,
) -> Result<Option<String>, String> {
    let trimmed = value.map(str::trim).unwrap_or_default();
    if trimmed.is_empty() {
        return if required {
            Err(format!("{field}_required"))
        } else {
            Ok(None)
        };
    }
    let ok = trimmed.len() <= 64
        && trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'));
    if !ok {
        return Err(format!("{field}_invalid"));
    }
    Ok(Some(trimmed.to_owned()))
}

pub(crate) fn validate_token(token: &str) -> Result<String, String> {
    let token = token.trim();
    if token.is_empty()
        || token.len() > 512
        || token
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err("token_invalid".into());
    }
    Ok(token.to_owned())
}

/// A Zuri API access key (`apik_` + random). Anything else, such as a
/// session cookie, is refused when saved rather than at send time.
fn validate_zuri_key(token: &str) -> Result<String, String> {
    let token = validate_token(token)?;
    if !token.starts_with(ZURI_KEY_PREFIX) || token.len() < ZURI_KEY_PREFIX.len() + 16 {
        return Err("zuri_key_invalid".into());
    }
    Ok(token)
}

pub(crate) fn text(row: &Value, key: &str) -> Option<String> {
    row.get(key).and_then(Value::as_str).map(str::to_owned)
}

fn destination_from_row(row: &Value, has_token: bool) -> Option<TaskDestination> {
    let base_url = text(row, "task_destinations.base_url")?;
    let host = validate_base_url(&base_url).ok()?.1;
    Some(TaskDestination {
        id: text(row, "task_destinations.id")?,
        project_id: text(row, "task_destinations.project_id")?,
        kind: text(row, "task_destinations.kind")?,
        label: text(row, "task_destinations.label")?,
        base_url,
        host,
        workspace_code: text(row, "task_destinations.workspace_code")?,
        project_code: text(row, "task_destinations.project_code"),
        workstream_code: text(row, "task_destinations.workstream_code"),
        source_user_id: text(row, "task_destinations.source_user_id")?,
        has_token,
        updated_at: text(row, "task_destinations.updated_at")?,
        credential_account: text(row, "task_destinations.credential_account")?,
        created_at: text(row, "task_destinations.created_at")?,
    })
}

fn stored_destination(storage: &Storage, project_id: &str) -> Result<Option<Value>, String> {
    let rows = ga::query_all(
        storage,
        "task_destinations",
        DESTINATION_COLUMNS,
        vec![ga::eq(
            "task_destinations",
            "id",
            json!(destination_id(project_id)),
        )],
    )?;
    Ok(rows
        .into_iter()
        .find(|row| text(row, "task_destinations.project_id").as_deref() == Some(project_id)))
}

pub(crate) fn get_destination(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    project_id: &str,
) -> Result<Option<TaskDestination>, String> {
    let Some(row) = stored_destination(storage, project_id)? else {
        return Ok(None);
    };
    let account = text(&row, "task_destinations.credential_account").unwrap_or_default();
    let has_token = credentials.get(&account)?.is_some();
    Ok(destination_from_row(&row, has_token))
}

pub(crate) fn audit(
    project_id: &str,
    event_type: &str,
    payload: Value,
    at: &str,
) -> RelationalRowMutation {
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

pub(crate) fn save_destination(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    project_id: &str,
    input: TaskDestinationInput,
    at: &str,
) -> Result<TaskDestination, String> {
    let (base_url, host) = validate_base_url(&input.base_url)?;
    let workspace_code =
        validate_code(Some(&input.workspace_code), "workspace_code", true)?.unwrap_or_default();
    let project_code = validate_code(input.project_code.as_deref(), "project_code", false)?;
    let workstream_code =
        validate_code(input.workstream_code.as_deref(), "workstream_code", false)?;
    if workstream_code.is_some() && project_code.is_none() {
        return Err("workstream_needs_project".into());
    }
    let label = input
        .label
        .map(|label| label.trim().to_owned())
        .filter(|label| !label.is_empty())
        .unwrap_or_else(|| "Zuri Mission Control".to_owned());
    if label.chars().count() > 80 {
        return Err("label_invalid".into());
    }
    let token = input.token.as_deref().map(validate_zuri_key).transpose()?;

    let id = destination_id(project_id);
    let account = credential_account(&id);
    let existing = stored_destination(storage, project_id)?;
    let source_user_id = existing
        .as_ref()
        .and_then(|row| text(row, "task_destinations.source_user_id"))
        .unwrap_or_else(|| format!("fung-{}", Uuid::new_v4().simple()));
    let created_at = existing
        .as_ref()
        .and_then(|row| text(row, "task_destinations.created_at"))
        .unwrap_or_else(|| at.to_owned());
    if token.is_none() && credentials.get(&account)?.is_none() {
        return Err("token_required".into());
    }
    if let Some(token) = &token {
        credentials.set(&account, token)?;
    }
    ga::commit_rows(
        storage,
        vec![
            ga::upsert(
                "task_destinations",
                json!({
                    "id": id,
                    "project_id": project_id,
                    "kind": KIND_ZURI,
                    "label": label,
                    "base_url": base_url,
                    "workspace_code": workspace_code,
                    "project_code": project_code,
                    "workstream_code": workstream_code,
                    "source_user_id": source_user_id,
                    "credential_account": account,
                    "created_at": created_at,
                    "updated_at": at,
                }),
            ),
            audit(
                project_id,
                "task_destination.saved",
                json!({"destinationId": id, "host": host, "tokenChanged": token.is_some()}),
                at,
            ),
        ],
    )?;
    get_destination(storage, credentials, project_id)?.ok_or_else(|| "destination_not_saved".into())
}

pub(crate) fn delete_destination(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    project_id: &str,
    at: &str,
) -> Result<(), String> {
    let id = destination_id(project_id);
    credentials.delete(&credential_account(&id))?;
    if stored_destination(storage, project_id)?.is_none() {
        return Ok(());
    }
    ga::commit_rows(
        storage,
        vec![
            ga::delete("task_destinations", &id),
            audit(
                project_id,
                "task_destination.removed",
                json!({"destinationId": id}),
                at,
            ),
        ],
    )
}

// ---------------------------------------------------------------------------
// Intake

/// Segment id -> (start_ms, end_ms).
pub(crate) type SegmentSpans = HashMap<String, (i64, i64)>;

/// Everything the intake is built from. Kept separate from storage so the
/// mapping to Zuri's contract is a pure, unit-tested function.
#[derive(Debug, Clone)]
pub(crate) struct IntakeInputs {
    pub(crate) source_user_id: String,
    pub(crate) workspace_code: String,
    pub(crate) project_code: Option<String>,
    pub(crate) workstream_code: Option<String>,
    pub(crate) destination_id: String,
    pub(crate) recording_id: String,
    pub(crate) meeting_title: Option<String>,
    pub(crate) transcript_revision: String,
    pub(crate) tasks: Vec<MeetingTask>,
    pub(crate) segments: SegmentSpans,
}

pub(crate) fn idempotency_key(
    destination_id: &str,
    recording_id: &str,
    tasks: &[MeetingTask],
) -> String {
    let mut parts: Vec<String> = tasks
        .iter()
        .map(|task| format!("{}:{}", task.id, task.revision))
        .collect();
    parts.sort();
    let mut hasher = Sha256::new();
    hasher.update(destination_id.as_bytes());
    hasher.update(b"\n");
    hasher.update(recording_id.as_bytes());
    for part in parts {
        hasher.update(b"\n");
        hasher.update(part.as_bytes());
    }
    format!("fung-{:x}", hasher.finalize())
}

fn assignee_source_id(label: &str) -> String {
    format!("fung-name:{}", label.trim().to_lowercase())
}

/// Builds `meeting-action-intake.v1`. Optional fields are omitted rather
/// than sent as null, because the contract's objects are strict.
pub(crate) fn build_intake(inputs: &IntakeInputs) -> Result<(Value, String), String> {
    if inputs.tasks.is_empty() {
        return Err("nothing_to_send".into());
    }
    if inputs.tasks.len() > MAX_ACTIONS {
        return Err("too_many_tasks".into());
    }
    let key = idempotency_key(&inputs.destination_id, &inputs.recording_id, &inputs.tasks);
    let mut scope = Map::new();
    scope.insert("workspaceCode".into(), json!(inputs.workspace_code));
    if let Some(code) = &inputs.project_code {
        scope.insert("projectCode".into(), json!(code));
    }
    if let Some(code) = &inputs.workstream_code {
        scope.insert("workstreamCode".into(), json!(code));
    }
    let mut meeting = Map::new();
    meeting.insert("meetingId".into(), json!(inputs.recording_id));
    meeting.insert("recordingId".into(), json!(inputs.recording_id));
    meeting.insert(
        "transcriptRevision".into(),
        json!(inputs.transcript_revision),
    );
    if let Some(title) = inputs
        .meeting_title
        .as_deref()
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        meeting.insert("title".into(), json!(title));
    }
    let actions: Vec<Value> = inputs
        .tasks
        .iter()
        .map(|task| {
            let mut action = Map::new();
            action.insert("actionId".into(), json!(task.id));
            action.insert("title".into(), json!(task.title));
            if let Some(description) = &task.description {
                action.insert("description".into(), json!(description));
            }
            if let Some(label) = &task.assignee_label {
                action.insert(
                    "assignee".into(),
                    json!({"sourceUserId": assignee_source_id(label), "displayName": label}),
                );
            }
            if let Some(due) = &task.due_date {
                action.insert("targetAt".into(), json!(due));
            }
            let evidence: Vec<Value> = task
                .evidence_segment_ids
                .iter()
                .take(MAX_EVIDENCE)
                .map(|segment| {
                    let mut item = Map::new();
                    item.insert("type".into(), json!("TIMESTAMP"));
                    item.insert("ref".into(), json!(segment));
                    if let Some((start, end)) = inputs.segments.get(segment) {
                        item.insert("startMs".into(), json!(start.max(&0)));
                        item.insert("endMs".into(), json!(end.max(&0)));
                    }
                    Value::Object(item)
                })
                .collect();
            if !evidence.is_empty() {
                action.insert("evidence".into(), Value::Array(evidence));
            }
            Value::Object(action)
        })
        .collect();
    let intake = json!({
        "schemaVersion": CONTRACT,
        "trace": {"correlationId": key, "idempotencyKey": key},
        "source": {"app": "FUNG", "userId": inputs.source_user_id},
        "scope": Value::Object(scope),
        "meeting": Value::Object(meeting),
        "actions": actions,
    });
    Ok((intake, key))
}

/// Binds the exact bytes that will leave the machine to their destination.
/// `serde_json::Map` is ordered by key here, so `to_string` is canonical.
pub(crate) fn preview_hash(base_url: &str, intake: &Value) -> String {
    let mut hasher = Sha256::new();
    hasher.update(base_url.as_bytes());
    hasher.update(b"\n");
    hasher.update(intake.to_string().as_bytes());
    format!("{:x}", hasher.finalize())
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DispatchPreview {
    pub(crate) destination: TaskDestination,
    pub(crate) preview_hash: String,
    pub(crate) idempotency_key: String,
    /// The exact JSON body that `dry-run` and `commit` will send.
    pub(crate) intake: Value,
    pub(crate) task_ids: Vec<String>,
    /// Confirmed tasks that already reached this destination.
    pub(crate) already_sent_task_ids: Vec<String>,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TaskDispatchStatus {
    pub(crate) task_id: String,
    /// `zuri`, `trello` or `notion`: one status per task and destination kind.
    pub(crate) target_kind: String,
    pub(crate) task_revision: i64,
    pub(crate) status: String,
    pub(crate) external_ref: Option<String>,
    pub(crate) external_url: Option<String>,
    pub(crate) error_code: Option<String>,
    pub(crate) finished_at: Option<String>,
}

pub(crate) fn dispatch_rows(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<Vec<Value>, String> {
    let rows = ga::query_all(
        storage,
        "meeting_task_dispatches",
        DISPATCH_COLUMNS,
        vec![ga::eq(
            "meeting_task_dispatches",
            "recording_id",
            json!(recording_id),
        )],
    )?;
    Ok(rows
        .into_iter()
        .filter(|row| {
            text(row, "meeting_task_dispatches.project_id").as_deref() == Some(project_id)
        })
        .collect())
}

/// The latest send state per task and destination kind for one recording.
pub(crate) fn dispatch_status(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<Vec<TaskDispatchStatus>, String> {
    let mut latest: HashMap<(String, String), (String, TaskDispatchStatus)> = HashMap::new();
    for row in dispatch_rows(storage, project_id, recording_id)? {
        let Some(task_id) = text(&row, "meeting_task_dispatches.task_id") else {
            continue;
        };
        let target_kind = text(&row, "meeting_task_dispatches.target_kind").unwrap_or_default();
        let status = TaskDispatchStatus {
            task_id: task_id.clone(),
            target_kind: target_kind.clone(),
            task_revision: row
                .get("meeting_task_dispatches.task_revision")
                .and_then(Value::as_i64)
                .unwrap_or_default(),
            status: text(&row, "meeting_task_dispatches.status").unwrap_or_default(),
            external_ref: text(&row, "meeting_task_dispatches.external_ref"),
            external_url: text(&row, "meeting_task_dispatches.external_url"),
            error_code: text(&row, "meeting_task_dispatches.error_code"),
            finished_at: text(&row, "meeting_task_dispatches.finished_at"),
        };
        // A send that reached the destination outranks any later check or failure.
        let rank = |s: &TaskDispatchStatus| if s.status == STATUS_SENT { 1 } else { 0 };
        let order = format!(
            "{}{}",
            rank(&status),
            status
                .finished_at
                .clone()
                .or_else(|| text(&row, "meeting_task_dispatches.created_at"))
                .unwrap_or_default()
        );
        let key = (task_id, target_kind);
        match latest.get(&key) {
            Some((existing, _)) if existing >= &order => {}
            _ => {
                latest.insert(key, (order, status));
            }
        }
    }
    let mut statuses: Vec<TaskDispatchStatus> =
        latest.into_values().map(|(_, status)| status).collect();
    statuses.sort_by(|a, b| (&a.task_id, &a.target_kind).cmp(&(&b.task_id, &b.target_kind)));
    Ok(statuses)
}

pub(crate) fn transcript_revision(
    storage: &Storage,
    recording_id: &str,
) -> Result<(String, SegmentSpans), String> {
    let rows = ga::query_all(
        storage,
        "transcript_segments",
        &["id", "start_ms", "end_ms", "updated_at"],
        vec![ga::eq(
            "transcript_segments",
            "recording_id",
            json!(recording_id),
        )],
    )?;
    let mut parts = Vec::new();
    let mut segments = HashMap::new();
    for row in &rows {
        let Some(id) = text(row, "transcript_segments.id") else {
            continue;
        };
        let start = row
            .get("transcript_segments.start_ms")
            .and_then(Value::as_i64)
            .unwrap_or_default();
        let end = row
            .get("transcript_segments.end_ms")
            .and_then(Value::as_i64)
            .unwrap_or_default();
        parts.push(format!(
            "{id}:{}",
            text(row, "transcript_segments.updated_at").unwrap_or_default()
        ));
        segments.insert(id, (start, end));
    }
    parts.sort();
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update(b"\n");
    }
    let digest = format!("{:x}", hasher.finalize());
    Ok((format!("fung-seg-{}", &digest[..16]), segments))
}

pub(crate) fn meeting_title(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
) -> Result<Option<String>, String> {
    let rows = ga::query_all(
        storage,
        "graph_nodes",
        &["id", "project_id", "label"],
        vec![ga::eq(
            "graph_nodes",
            "id",
            json!(format!("meeting:{recording_id}")),
        )],
    )?;
    Ok(rows
        .iter()
        .find(|row| text(row, "graph_nodes.project_id").as_deref() == Some(project_id))
        .and_then(|row| text(row, "graph_nodes.label")))
}

/// The local preview. No network: this is what the person reads before
/// anything leaves the machine.
pub(crate) fn build_preview(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    project_id: &str,
    recording_id: &str,
) -> Result<DispatchPreview, String> {
    let destination =
        get_destination(storage, credentials, project_id)?.ok_or("destination_missing")?;
    let listing = meeting_tasks::list_for_recording(storage, project_id, recording_id)?;
    let sent: Vec<String> = dispatch_status(storage, project_id, recording_id)?
        .into_iter()
        .filter(|status| status.status == STATUS_SENT && status.target_kind == KIND_ZURI)
        .map(|status| status.task_id)
        .collect();
    let (pending, already_sent): (Vec<MeetingTask>, Vec<MeetingTask>) = listing
        .tasks
        .into_iter()
        .partition(|task| !sent.contains(&task.id));
    let (transcript_revision, segments) = transcript_revision(storage, recording_id)?;
    let inputs = IntakeInputs {
        source_user_id: destination.source_user_id.clone(),
        workspace_code: destination.workspace_code.clone(),
        project_code: destination.project_code.clone(),
        workstream_code: destination.workstream_code.clone(),
        destination_id: destination.id.clone(),
        recording_id: recording_id.to_owned(),
        meeting_title: meeting_title(storage, project_id, recording_id)?,
        transcript_revision,
        tasks: pending.clone(),
        segments,
    };
    let (intake, key) = build_intake(&inputs)?;
    Ok(DispatchPreview {
        preview_hash: preview_hash(&destination.base_url, &intake),
        idempotency_key: key,
        intake,
        task_ids: pending.iter().map(|task| task.id.clone()).collect(),
        already_sent_task_ids: already_sent.iter().map(|task| task.id.clone()).collect(),
        destination,
    })
}

// ---------------------------------------------------------------------------
// Transport

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct HttpReply {
    pub(crate) status: u16,
    pub(crate) body: Value,
}

/// The one way out. Production uses [`HttpsTransport`]; tests use a fake.
pub(crate) trait ZuriTransport {
    /// Returns an error code (`zuri_timeout`, `zuri_unreachable`, ...) when no
    /// HTTP reply arrived.
    fn post(&self, url: &str, token: &str, body: &Value) -> Result<HttpReply, String>;
}

pub(crate) struct HttpsTransport;

/// The client every task destination uses: https only, no proxy, no redirects.
pub(crate) fn pinned_client() -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .https_only(true)
        .redirect(reqwest::redirect::Policy::none())
        .no_proxy()
        .connect_timeout(CONNECT_TIMEOUT)
        .timeout(REQUEST_TIMEOUT)
        .build()
        .map_err(|_| "client_unavailable".to_string())
}

impl ZuriTransport for HttpsTransport {
    fn post(&self, url: &str, token: &str, body: &Value) -> Result<HttpReply, String> {
        if !url.starts_with("https://") {
            return Err("base_url_not_https".into());
        }
        let timeout = if url.ends_with(COMMIT_PATH) {
            COMMIT_TIMEOUT
        } else {
            REQUEST_TIMEOUT
        };
        let client = reqwest::blocking::Client::builder()
            .https_only(true)
            .redirect(reqwest::redirect::Policy::none())
            .no_proxy()
            .connect_timeout(CONNECT_TIMEOUT)
            .timeout(timeout)
            .build()
            .map_err(|_| "zuri_client".to_string())?;
        let response = client
            .post(url)
            .bearer_auth(token)
            .json(body)
            .send()
            .map_err(|error| {
                if error.is_connect() {
                    // Never reached Zuri: nothing can have been saved.
                    "zuri_unreachable".to_string()
                } else if error.is_timeout() {
                    "zuri_timeout".to_string()
                } else {
                    "zuri_no_reply".to_string()
                }
            })?;
        let status = response.status().as_u16();
        if response
            .content_length()
            .is_some_and(|len| len as usize > MAX_RESPONSE_BYTES)
        {
            return Err("zuri_response_too_large".into());
        }
        let bytes = response.bytes().map_err(|_| "zuri_no_reply".to_string())?;
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err("zuri_response_too_large".into());
        }
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Ok(HttpReply { status, body })
    }
}

/// Maps a non-2xx reply to an error code. Zuri's error body carries only a
/// message, so the message text tells the 403/404 cases apart.
pub(crate) fn error_code_for(reply: &HttpReply) -> String {
    let message = reply
        .body
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_lowercase();
    let code = match reply.status {
        300..=399 => "zuri_redirected",
        401 => "zuri_auth",
        403 if message.contains("identity is not linked") => "zuri_identity_not_linked",
        403 if message.contains("business-scoped") => "zuri_mode",
        403 | 404 if message.contains("workspace") => "zuri_target",
        404 if message.contains("project") || message.contains("workstream") => "zuri_scope",
        400 if message.contains("scope") => "zuri_scope",
        400 if message.contains("no item subtype") => "zuri_mode",
        400 => "zuri_contract",
        403 => "zuri_forbidden",
        429 => "zuri_rate_limited",
        500..=599 => "zuri_server",
        _ => "zuri_rejected",
    };
    code.to_owned()
}

pub(crate) fn short_text(value: &str) -> String {
    let mut out: String = value
        .chars()
        .filter(|ch| !ch.is_control())
        .take(MAX_REPORTED_TEXT)
        .collect();
    if value.chars().count() > MAX_REPORTED_TEXT {
        out.push('…');
    }
    out
}

fn reported_strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .take(MAX_REPORTED_ERRORS)
                .filter_map(|item| match item {
                    Value::String(text) => Some(short_text(text)),
                    Value::Object(map) => map
                        .get("message")
                        .or_else(|| map.get("code"))
                        .and_then(Value::as_str)
                        .map(short_text),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default()
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DispatchWarning {
    pub(crate) code: String,
    pub(crate) message: String,
}

fn warnings_from(body: &Value) -> Vec<DispatchWarning> {
    body.get("warnings")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .take(MAX_REPORTED_ERRORS)
                .map(|item| DispatchWarning {
                    code: item
                        .get("code")
                        .and_then(Value::as_str)
                        .map(short_text)
                        .unwrap_or_default(),
                    message: item
                        .get("message")
                        .and_then(Value::as_str)
                        .map(short_text)
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Dry run and commit

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DryRunOutcome {
    pub(crate) valid: bool,
    pub(crate) warnings: Vec<DispatchWarning>,
    pub(crate) errors: Vec<String>,
    pub(crate) task_count: usize,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CommitOutcome {
    pub(crate) committed: bool,
    pub(crate) replay: bool,
    pub(crate) external_ref: Option<String>,
    pub(crate) errors: Vec<String>,
    pub(crate) task_count: usize,
}

fn checked_preview(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    project_id: &str,
    recording_id: &str,
    expected_hash: &str,
) -> Result<(DispatchPreview, String), String> {
    let preview = build_preview(storage, credentials, project_id, recording_id)?;
    if preview.preview_hash != expected_hash {
        return Err("preview_mismatch".into());
    }
    let token = credentials
        .get(&preview.destination.credential_account)?
        .ok_or_else(|| "token_missing".to_string())?;
    Ok((preview, token))
}

fn dispatch_row_id(task_id: &str, preview_hash: &str) -> String {
    format!(
        "mdisp:{}:{}",
        task_id,
        &preview_hash[..16.min(preview_hash.len())]
    )
}

#[allow(clippy::too_many_arguments)]
fn dispatch_mutations(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    preview: &DispatchPreview,
    status: &str,
    external_ref: Option<&str>,
    error_code: Option<&str>,
    at: &str,
) -> Result<Vec<RelationalRowMutation>, String> {
    let revisions: HashMap<String, i64> =
        meeting_tasks::list_for_recording(storage, project_id, recording_id)?
            .tasks
            .into_iter()
            .map(|task| (task.id, task.revision))
            .collect();
    let existing: HashMap<String, String> = dispatch_rows(storage, project_id, recording_id)?
        .iter()
        .filter_map(|row| {
            Some((
                text(row, "meeting_task_dispatches.id")?,
                text(row, "meeting_task_dispatches.created_at")?,
            ))
        })
        .collect();
    let finished = (status != STATUS_CHECKED).then_some(at);
    Ok(preview
        .task_ids
        .iter()
        .map(|task_id| {
            let id = dispatch_row_id(task_id, &preview.preview_hash);
            let created_at = existing.get(&id).cloned().unwrap_or_else(|| at.to_owned());
            ga::upsert(
                "meeting_task_dispatches",
                json!({
                    "id": id,
                    "project_id": project_id,
                    "recording_id": recording_id,
                    "task_id": task_id,
                    "task_revision": revisions.get(task_id).copied().unwrap_or(1),
                    "target_kind": KIND_ZURI,
                    "destination_id": preview.destination.id,
                    "preview_hash": preview.preview_hash,
                    "idempotency_key": preview.idempotency_key,
                    "status": status,
                    "external_ref": external_ref,
                    "external_url": null,
                    "error_code": error_code,
                    "created_at": created_at,
                    "finished_at": finished,
                }),
            )
        })
        .collect())
}

fn endpoint(base_url: &str, path: &str) -> String {
    format!("{base_url}{path}")
}

/// Sends the previewed intake to Zuri's `dry-run`. Nothing is saved in Zuri.
pub(crate) fn dry_run(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    transport: &dyn ZuriTransport,
    project_id: &str,
    recording_id: &str,
    expected_hash: &str,
    at: &str,
) -> Result<DryRunOutcome, String> {
    let (preview, token) = checked_preview(
        storage,
        credentials,
        project_id,
        recording_id,
        expected_hash,
    )?;
    let reply = transport.post(
        &endpoint(&preview.destination.base_url, DRY_RUN_PATH),
        &token,
        &json!({"intake": preview.intake}),
    )?;
    if !(200..300).contains(&reply.status) {
        let code = error_code_for(&reply);
        ga::commit_rows(
            storage,
            vec![audit(
                project_id,
                "task_dispatch.dry_run_failed",
                json!({"recordingId": recording_id, "previewHash": preview.preview_hash, "status": reply.status, "code": code}),
                at,
            )],
        )?;
        return Err(code);
    }
    let valid = reply
        .body
        .get("valid")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let outcome = DryRunOutcome {
        valid,
        warnings: warnings_from(&reply.body),
        errors: reported_strings(reply.body.get("errors")),
        task_count: preview.task_ids.len(),
    };
    let mut mutations = vec![audit(
        project_id,
        "task_dispatch.dry_run",
        json!({"recordingId": recording_id, "previewHash": preview.preview_hash, "valid": valid, "taskCount": outcome.task_count}),
        at,
    )];
    if valid {
        mutations.extend(dispatch_mutations(
            storage,
            project_id,
            recording_id,
            &preview,
            STATUS_CHECKED,
            None,
            None,
            at,
        )?);
    }
    ga::commit_rows(storage, mutations)?;
    Ok(outcome)
}

/// Transport errors that mean the commit never reached Zuri.
fn commit_not_sent(code: &str) -> bool {
    matches!(
        code,
        "zuri_unreachable" | "zuri_client" | "base_url_not_https"
    )
}

#[allow(clippy::too_many_arguments)]
fn record_commit_end(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    preview: &DispatchPreview,
    status: &str,
    http_status: Option<u16>,
    code: &str,
    at: &str,
) -> Result<(), String> {
    let mut mutations = dispatch_mutations(
        storage,
        project_id,
        recording_id,
        preview,
        status,
        None,
        Some(code),
        at,
    )?;
    mutations.push(audit(
        project_id,
        &format!("task_dispatch.{status}"),
        json!({"recordingId": recording_id, "previewHash": preview.preview_hash, "status": http_status, "code": code}),
        at,
    ));
    ga::commit_rows(storage, mutations)
}

/// Sends the same intake to `commit`. Refused unless this exact preview
/// passed `dry-run` first. A commit whose outcome is unknown (timeout, no
/// reply, a 5xx) is recorded as `unknown`: the tasks are previewed again,
/// and the next commit reuses the same idempotency key.
pub(crate) fn commit(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    transport: &dyn ZuriTransport,
    project_id: &str,
    recording_id: &str,
    expected_hash: &str,
    at: &str,
) -> Result<CommitOutcome, String> {
    let (preview, token) = checked_preview(
        storage,
        credentials,
        project_id,
        recording_id,
        expected_hash,
    )?;
    let rows = dispatch_rows(storage, project_id, recording_id)?;
    let checked = preview.task_ids.iter().all(|task_id| {
        let id = dispatch_row_id(task_id, &preview.preview_hash);
        rows.iter().any(|row| {
            text(row, "meeting_task_dispatches.id").as_deref() == Some(id.as_str())
                && text(row, "meeting_task_dispatches.status").as_deref() == Some(STATUS_CHECKED)
        })
    });
    if !checked {
        return Err("dry_run_required".into());
    }
    let reply = match transport.post(
        &endpoint(&preview.destination.base_url, COMMIT_PATH),
        &token,
        &json!({"intake": preview.intake}),
    ) {
        Ok(reply) => reply,
        // Refused before anything left: the rows stay checked.
        Err(code) if commit_not_sent(&code) => return Err(code),
        // The commit went out and no reply was read: Zuri may have saved it.
        Err(code) => {
            record_commit_end(
                storage,
                project_id,
                recording_id,
                &preview,
                STATUS_UNKNOWN,
                None,
                &code,
                at,
            )?;
            return Err(code);
        }
    };
    if !(200..300).contains(&reply.status) {
        let code = error_code_for(&reply);
        // A server error after the commit arrived may still have saved it.
        let status = if reply.status >= 500 {
            STATUS_UNKNOWN
        } else {
            STATUS_FAILED
        };
        record_commit_end(
            storage,
            project_id,
            recording_id,
            &preview,
            status,
            Some(reply.status),
            &code,
            at,
        )?;
        return Err(code);
    }
    let committed = reply
        .body
        .get("committed")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let replay = reply
        .body
        .get("replay")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let errors = reported_strings(reply.body.get("errors"));
    let external_ref = reply
        .body
        .get("executionRunId")
        .or_else(|| reply.body.get("projectCode"))
        .and_then(Value::as_str)
        .map(short_text);
    let outcome = CommitOutcome {
        committed,
        replay,
        external_ref: external_ref.clone(),
        errors: errors.clone(),
        task_count: preview.task_ids.len(),
    };
    let (status, error_code) = if committed {
        (STATUS_SENT, None)
    } else if errors.iter().any(|error| error.contains("Idempotency key")) {
        // Zuri keeps a receipt only for a commit it saved, so this key was
        // committed before. Zuri also stamps each plan with the time, so a
        // plain resend of the same tasks lands here: check Zuri, do not
        // count it as failed.
        (STATUS_UNKNOWN, Some("zuri_idempotency_conflict"))
    } else {
        (STATUS_FAILED, Some("zuri_rejected"))
    };
    let mut mutations = dispatch_mutations(
        storage,
        project_id,
        recording_id,
        &preview,
        status,
        external_ref.as_deref(),
        error_code,
        at,
    )?;
    mutations.push(audit(
        project_id,
        &format!("task_dispatch.{status}"),
        json!({"recordingId": recording_id, "previewHash": preview.preview_hash, "replay": replay, "taskCount": outcome.task_count, "code": error_code}),
        at,
    ));
    ga::commit_rows(storage, mutations)?;
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting_tasks::MeetingTaskDraft;
    use std::cell::RefCell;
    use std::collections::BTreeSet;

    #[derive(Default)]
    struct MemoryCredentials(RefCell<HashMap<String, String>>);

    impl CredentialStore for MemoryCredentials {
        fn get(&self, account: &str) -> Result<Option<String>, String> {
            Ok(self.0.borrow().get(account).cloned())
        }
        fn set(&self, account: &str, secret: &str) -> Result<(), String> {
            self.0.borrow_mut().insert(account.into(), secret.into());
            Ok(())
        }
        fn delete(&self, account: &str) -> Result<(), String> {
            self.0.borrow_mut().remove(account);
            Ok(())
        }
    }

    /// Records every request and answers from a queue.
    struct FakeZuri {
        requests: RefCell<Vec<(String, String, Value)>>,
        replies: RefCell<Vec<Result<HttpReply, String>>>,
    }

    impl FakeZuri {
        fn new(replies: Vec<Result<HttpReply, String>>) -> Self {
            Self {
                requests: RefCell::new(vec![]),
                replies: RefCell::new(replies),
            }
        }
    }

    impl ZuriTransport for FakeZuri {
        fn post(&self, url: &str, token: &str, body: &Value) -> Result<HttpReply, String> {
            self.requests
                .borrow_mut()
                .push((url.into(), token.into(), body.clone()));
            self.replies.borrow_mut().remove(0)
        }
    }

    fn ok(body: Value) -> Result<HttpReply, String> {
        Ok(HttpReply { status: 200, body })
    }

    fn open_storage() -> (std::path::PathBuf, Storage) {
        let path = std::env::temp_dir().join(format!("fung-task-dispatch-{}", Uuid::new_v4()));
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

    fn seed(storage: &Storage) -> MeetingTask {
        let provenance = json!({"actor":"ai","evidenceSegmentIds":["s1"]}).to_string();
        ga::commit_rows(
            storage,
            vec![
                ga::upsert("projects", json!({"id":"p1","name":"Weekly","storage_path":"s","active_recording_id":null,"created_at":"t","updated_at":"t"})),
                ga::upsert("recordings", json!({"id":"r1","project_id":"p1","source":"import","input_path":null,"canonical_audio_path":"c","status":"completed","duration_ms":10,"created_at":"t","updated_at":"t"})),
                ga::upsert("transcript_segments", json!({"id":"s1","project_id":"p1","recording_id":"r1","speaker_id":null,"start_ms":1200,"end_ms":4800,"text":"ส่งงบภายในศุกร์","confidence":0.9,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_nodes", json!({"id":"meeting:r1","project_id":"p1","entity_type":"meeting","entity_id":"r1","label":"Weekly sync","position_x":50.0,"position_y":50.0,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_nodes", json!({"id":"ai:a1","project_id":"p1","entity_type":"action_item","entity_id":"ai:a1","label":"Send the budget","position_x":70.0,"position_y":30.0,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_edges", json!({"id":"gxe:r1:a1","project_id":"p1","source_node_id":"ai:a1","target_node_id":"meeting:r1","predicate":"extracted_from","epistemic_status":"ai_proposed","provenance_json":provenance,"created_at":"t","updated_at":"t"})),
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
                priority: Some("high".into()),
                ..MeetingTaskDraft::default()
            },
            "2026-11-29T10:00:00Z",
        )
        .unwrap()
    }

    fn input(token: Option<&str>) -> TaskDestinationInput {
        TaskDestinationInput {
            label: None,
            base_url: "https://zuri.example.com/".into(),
            workspace_code: "WS-1".into(),
            project_code: Some("PRJ-7".into()),
            workstream_code: None,
            token: token.map(str::to_owned),
        }
    }

    fn keys(value: &Value) -> BTreeSet<String> {
        value.as_object().unwrap().keys().cloned().collect()
    }

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn base_url_must_be_plain_https() {
        assert_eq!(
            validate_base_url("https://Zuri.Example.com/app/").unwrap(),
            (
                "https://zuri.example.com/app".into(),
                "zuri.example.com".into()
            )
        );
        assert_eq!(
            validate_base_url("https://zuri.example.com:8443")
                .unwrap()
                .0,
            "https://zuri.example.com:8443"
        );
        assert_eq!(
            validate_base_url("http://zuri.example.com").unwrap_err(),
            "base_url_not_https"
        );
        assert_eq!(
            validate_base_url("https://u:p@zuri.example.com").unwrap_err(),
            "base_url_has_credentials"
        );
        assert_eq!(
            validate_base_url("https://zuri.example.com/?x=1").unwrap_err(),
            "base_url_has_query"
        );
        assert_eq!(
            validate_base_url("https://zuri.example.com/#f").unwrap_err(),
            "base_url_has_query"
        );
        assert!(validate_base_url("not a url").is_err());
    }

    #[test]
    fn destination_keeps_the_token_in_the_credential_store_only() {
        let (path, storage) = open_storage();
        seed(&storage);
        let credentials = MemoryCredentials::default();
        assert_eq!(
            save_destination(&storage, &credentials, "p1", input(None), "t").unwrap_err(),
            "token_required"
        );
        let saved = save_destination(
            &storage,
            &credentials,
            "p1",
            input(Some("apik_secret0123456789")),
            "t1",
        )
        .unwrap();
        assert!(saved.has_token);
        assert_eq!(saved.base_url, "https://zuri.example.com");
        assert!(saved.source_user_id.starts_with("fung-"));
        let rows =
            ga::query_all(&storage, "task_destinations", DESTINATION_COLUMNS, vec![]).unwrap();
        assert!(!rows[0].to_string().contains("apik_secret0123456789"));
        let audits =
            ga::query_all(&storage, "audit_events", &["id", "payload_json"], vec![]).unwrap();
        assert!(audits
            .iter()
            .all(|row| !row.to_string().contains("apik_secret0123456789")));

        // Saving again without a token keeps the key and the source user id.
        let again = save_destination(&storage, &credentials, "p1", input(None), "t2").unwrap();
        assert_eq!(again.source_user_id, saved.source_user_id);
        assert!(again.has_token);

        let mut bad = input(None);
        bad.workstream_code = Some("WS".into());
        bad.project_code = None;
        assert_eq!(
            save_destination(&storage, &credentials, "p1", bad, "t").unwrap_err(),
            "workstream_needs_project"
        );

        delete_destination(&storage, &credentials, "p1", "t3").unwrap();
        assert!(get_destination(&storage, &credentials, "p1")
            .unwrap()
            .is_none());
        assert!(credentials.0.borrow().is_empty());
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn intake_matches_the_strict_zuri_contract() {
        let (path, storage) = open_storage();
        let task = seed(&storage);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            input(Some("apik_0123456789abcdefXY")),
            "t",
        )
        .unwrap();
        let preview = build_preview(&storage, &credentials, "p1", "r1").unwrap();
        let intake = &preview.intake;

        // Every object in meeting-action-intake.v1 is `.strict()`: no extra keys.
        assert_eq!(
            keys(intake),
            set(&[
                "schemaVersion",
                "trace",
                "source",
                "scope",
                "meeting",
                "actions"
            ])
        );
        assert_eq!(intake["schemaVersion"], CONTRACT);
        assert_eq!(
            keys(&intake["trace"]),
            set(&["correlationId", "idempotencyKey"])
        );
        assert_eq!(keys(&intake["source"]), set(&["app", "userId"]));
        assert_eq!(intake["source"]["app"], "FUNG");
        assert_eq!(
            keys(&intake["scope"]),
            set(&["workspaceCode", "projectCode"])
        );
        assert_eq!(
            keys(&intake["meeting"]),
            set(&["meetingId", "recordingId", "transcriptRevision", "title"])
        );
        let action = &intake["actions"][0];
        assert_eq!(
            keys(action),
            set(&["actionId", "title", "assignee", "targetAt", "evidence"])
        );
        assert_eq!(action["actionId"], task.id);
        assert_eq!(action["targetAt"], "2026-12-05");
        assert_eq!(
            keys(&action["assignee"]),
            set(&["sourceUserId", "displayName"])
        );
        assert_eq!(action["assignee"]["displayName"], "Nok");
        assert_eq!(
            action["evidence"][0],
            json!({"type":"TIMESTAMP","ref":"s1","startMs":1200,"endMs":4800})
        );

        // Nothing local or transcript-derived leaks into the body.
        let body = intake.to_string();
        for absent in [
            "ส่งงบภายในศุกร์",
            "priority",
            "high",
            "confidence",
            "null",
            "canonical_audio_path",
        ] {
            assert!(!body.contains(absent), "{absent} must not be sent");
        }
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn idempotency_key_follows_task_revisions() {
        let (path, storage) = open_storage();
        let task = seed(&storage);
        let a = idempotency_key("zuri:p1", "r1", std::slice::from_ref(&task));
        let mut edited = task.clone();
        edited.revision = 2;
        assert_ne!(a, idempotency_key("zuri:p1", "r1", &[edited]));
        assert_ne!(
            a,
            idempotency_key("zuri:p2", "r1", std::slice::from_ref(&task))
        );
        assert_eq!(a, idempotency_key("zuri:p1", "r1", &[task]));
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn dry_run_then_commit_sends_the_same_bytes_once() {
        let (path, storage) = open_storage();
        seed(&storage);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            input(Some("apik_0123456789abcdefXY")),
            "t",
        )
        .unwrap();
        let preview = build_preview(&storage, &credentials, "p1", "r1").unwrap();
        let zuri = FakeZuri::new(vec![
            ok(
                json!({"valid": true, "errors": [], "warnings": [{"code":"ASSIGNEE_UNRESOLVED","message":"Nok is not linked"}]}),
            ),
            ok(json!({"committed": true, "executionRunId": "run-9", "projectCode": "PRJ-7"})),
        ]);

        // Commit before a dry run is refused without a request.
        assert_eq!(
            commit(
                &storage,
                &credentials,
                &zuri,
                "p1",
                "r1",
                &preview.preview_hash,
                "t"
            )
            .unwrap_err(),
            "dry_run_required"
        );
        assert!(zuri.requests.borrow().is_empty());

        let checked = dry_run(
            &storage,
            &credentials,
            &zuri,
            "p1",
            "r1",
            &preview.preview_hash,
            "t1",
        )
        .unwrap();
        assert!(checked.valid);
        assert_eq!(checked.warnings[0].code, "ASSIGNEE_UNRESOLVED");
        let sent = commit(
            &storage,
            &credentials,
            &zuri,
            "p1",
            "r1",
            &preview.preview_hash,
            "t2",
        )
        .unwrap();
        assert!(sent.committed);
        assert_eq!(sent.external_ref.as_deref(), Some("run-9"));

        let requests = zuri.requests.borrow();
        assert_eq!(
            requests[0].0,
            "https://zuri.example.com/api/import/meeting-actions/dry-run"
        );
        assert_eq!(
            requests[1].0,
            "https://zuri.example.com/api/import/meeting-actions/commit"
        );
        assert_eq!(requests[0].1, "apik_0123456789abcdefXY");
        assert_eq!(
            requests[0].2, requests[1].2,
            "commit must send the bytes that passed dry-run"
        );
        assert_eq!(keys(&requests[1].2), set(&["intake"]));
        drop(requests);

        let status = dispatch_status(&storage, "p1", "r1").unwrap();
        assert_eq!(status[0].status, STATUS_SENT);
        // A sent task is not offered again.
        assert_eq!(
            build_preview(&storage, &credentials, "p1", "r1").unwrap_err(),
            "nothing_to_send"
        );
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn edits_after_preview_and_failures_are_handled_safely() {
        let (path, storage) = open_storage();
        let task = seed(&storage);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            input(Some("apik_0123456789abcdefXY")),
            "t",
        )
        .unwrap();
        let preview = build_preview(&storage, &credentials, "p1", "r1").unwrap();

        // Editing the task changes the bytes, so the old preview is refused.
        meeting_tasks::update_task(
            &storage,
            "p1",
            &task.id,
            task.revision,
            MeetingTaskDraft {
                title: "Send the final budget".into(),
                ..MeetingTaskDraft::default()
            },
            "t1",
        )
        .unwrap();
        let zuri = FakeZuri::new(vec![]);
        assert_eq!(
            dry_run(
                &storage,
                &credentials,
                &zuri,
                "p1",
                "r1",
                &preview.preview_hash,
                "t"
            )
            .unwrap_err(),
            "preview_mismatch"
        );
        assert!(zuri.requests.borrow().is_empty());

        // A timeout during commit leaves the checked rows, so a retry with the
        // same key is safe; a replay then counts as sent.
        let fresh = build_preview(&storage, &credentials, "p1", "r1").unwrap();
        let zuri = FakeZuri::new(vec![
            ok(json!({"valid": true})),
            Err("zuri_timeout".into()),
            ok(json!({"valid": true})),
            ok(json!({"committed": true, "replay": true, "executionRunId": "run-1"})),
        ]);
        dry_run(
            &storage,
            &credentials,
            &zuri,
            "p1",
            "r1",
            &fresh.preview_hash,
            "t2",
        )
        .unwrap();
        assert_eq!(
            commit(
                &storage,
                &credentials,
                &zuri,
                "p1",
                "r1",
                &fresh.preview_hash,
                "t3"
            )
            .unwrap_err(),
            "zuri_timeout"
        );
        // The commit may have been saved: recorded as unknown, not failed,
        // and it must be checked with Zuri again before the next commit.
        let status = dispatch_status(&storage, "p1", "r1").unwrap();
        assert!(
            status
                .iter()
                .all(|s| s.status == STATUS_UNKNOWN
                    && s.error_code.as_deref() == Some("zuri_timeout"))
        );
        assert_eq!(
            build_preview(&storage, &credentials, "p1", "r1")
                .unwrap()
                .preview_hash,
            fresh.preview_hash,
            "unknown tasks are previewed again with the same key"
        );
        assert_eq!(
            commit(
                &storage,
                &credentials,
                &zuri,
                "p1",
                "r1",
                &fresh.preview_hash,
                "t3"
            )
            .unwrap_err(),
            "dry_run_required"
        );
        dry_run(
            &storage,
            &credentials,
            &zuri,
            "p1",
            "r1",
            &fresh.preview_hash,
            "t3",
        )
        .unwrap();
        let replayed = commit(
            &storage,
            &credentials,
            &zuri,
            "p1",
            "r1",
            &fresh.preview_hash,
            "t4",
        )
        .unwrap();
        assert!(replayed.replay && replayed.committed);
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn zuri_errors_map_to_codes() {
        let reply = |status: u16, error: &str| HttpReply {
            status,
            body: json!({"error": error}),
        };
        assert_eq!(
            error_code_for(&reply(401, "Authentication required")),
            "zuri_auth"
        );
        assert_eq!(
            error_code_for(&reply(
                403,
                "Meeting source identity is not linked to an active member (MISSING)"
            )),
            "zuri_identity_not_linked"
        );
        assert_eq!(
            error_code_for(&reply(404, "Workspace not found")),
            "zuri_target"
        );
        assert_eq!(
            error_code_for(&reply(404, "Project not found")),
            "zuri_scope"
        );
        assert_eq!(
            error_code_for(&reply(
                400,
                "scope.workspaceCode does not match the target workspace"
            )),
            "zuri_scope"
        );
        assert_eq!(
            error_code_for(&reply(
                403,
                "Meeting actions require a Business-scoped workspace"
            )),
            "zuri_mode"
        );
        assert_eq!(
            error_code_for(&reply(400, "actions.0.title: Required")),
            "zuri_contract"
        );
        assert_eq!(
            error_code_for(&reply(429, "slow down")),
            "zuri_rate_limited"
        );
        assert_eq!(error_code_for(&reply(502, "")), "zuri_server");
        assert_eq!(error_code_for(&reply(302, "")), "zuri_redirected");
    }

    #[test]
    fn a_rejected_commit_records_the_failure() {
        let (path, storage) = open_storage();
        seed(&storage);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            input(Some("apik_0123456789abcdefXY")),
            "t",
        )
        .unwrap();
        let preview = build_preview(&storage, &credentials, "p1", "r1").unwrap();
        let zuri = FakeZuri::new(vec![
            ok(json!({"valid": true})),
            Ok(HttpReply {
                status: 403,
                body: json!({"error": "Meeting source identity is not linked to an active member (MISSING)"}),
            }),
        ]);
        dry_run(
            &storage,
            &credentials,
            &zuri,
            "p1",
            "r1",
            &preview.preview_hash,
            "t1",
        )
        .unwrap();
        assert_eq!(
            commit(
                &storage,
                &credentials,
                &zuri,
                "p1",
                "r1",
                &preview.preview_hash,
                "t2"
            )
            .unwrap_err(),
            "zuri_identity_not_linked"
        );
        let status = dispatch_status(&storage, "p1", "r1").unwrap();
        assert_eq!(status[0].status, STATUS_FAILED);
        assert_eq!(
            status[0].error_code.as_deref(),
            Some("zuri_identity_not_linked")
        );
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn a_commit_that_may_have_been_saved_is_unknown_not_failed() {
        let (path, storage) = open_storage();
        seed(&storage);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            input(Some("apik_0123456789abcdefXY")),
            "t",
        )
        .unwrap();
        let preview = build_preview(&storage, &credentials, "p1", "r1").unwrap();
        let conflict = json!({"committed": false, "errors": ["Idempotency key \"fung-1\" was already used with a different payload"]});
        let cases: Vec<(Result<HttpReply, String>, &str)> = vec![
            (
                Ok(HttpReply {
                    status: 503,
                    body: json!({"error": "SESSION_UNAVAILABLE"}),
                }),
                "zuri_server",
            ),
            (Err("zuri_no_reply".into()), "zuri_no_reply"),
            (ok(conflict), "zuri_idempotency_conflict"),
        ];
        for (index, (reply, code)) in cases.into_iter().enumerate() {
            let zuri = FakeZuri::new(vec![ok(json!({"valid": true})), reply]);
            let at = format!("t{index}");
            dry_run(
                &storage,
                &credentials,
                &zuri,
                "p1",
                "r1",
                &preview.preview_hash,
                &at,
            )
            .unwrap();
            let _ = commit(
                &storage,
                &credentials,
                &zuri,
                "p1",
                "r1",
                &preview.preview_hash,
                &at,
            );
            let status = dispatch_status(&storage, "p1", "r1").unwrap();
            assert_eq!(
                (status[0].status.as_str(), status[0].error_code.as_deref()),
                (STATUS_UNKNOWN, Some(code)),
                "{code}"
            );
        }

        // Never reached Zuri: the rows stay checked and a commit can follow.
        let zuri = FakeZuri::new(vec![
            ok(json!({"valid": true})),
            Err("zuri_unreachable".into()),
        ]);
        dry_run(
            &storage,
            &credentials,
            &zuri,
            "p1",
            "r1",
            &preview.preview_hash,
            "t9",
        )
        .unwrap();
        assert_eq!(
            commit(
                &storage,
                &credentials,
                &zuri,
                "p1",
                "r1",
                &preview.preview_hash,
                "t9"
            )
            .unwrap_err(),
            "zuri_unreachable"
        );
        assert_eq!(
            dispatch_status(&storage, "p1", "r1").unwrap()[0].status,
            STATUS_CHECKED
        );
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn only_zuri_api_keys_are_saved() {
        let (path, storage) = open_storage();
        seed(&storage);
        let credentials = MemoryCredentials::default();
        for bad in [
            "session=abc123",
            "apik_short",
            "Bearer apik_0123456789abcdefXY",
        ] {
            assert!(
                save_destination(&storage, &credentials, "p1", input(Some(bad)), "t").is_err(),
                "{bad}"
            );
        }
        assert_eq!(
            save_destination(
                &storage,
                &credentials,
                "p1",
                input(Some("session=abc123")),
                "t"
            )
            .unwrap_err(),
            "zuri_key_invalid"
        );
        drop(storage);
        let _ = std::fs::remove_dir_all(path);
    }
}
