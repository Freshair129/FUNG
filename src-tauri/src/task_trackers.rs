//! Sending confirmed meeting tasks to Trello and Notion (P4).
//!
//! Each tracker is a fixed-host, create-only adapter on the same dispatch
//! path as Zuri (`task_dispatch.rs`): a local preview of every field that
//! leaves the machine, one approval, then one create request per task.
//! Neither API takes an idempotency key, so a send whose outcome is unknown
//! (timeout after the request went out, or a 5xx) is recorded as `unknown`
//! and is never retried automatically; the person checks the tracker first.
//!
//! Endpoints (nothing else is reachable):
//! - Trello: `GET /1/boards/{id}` (test + list picker), `POST /1/cards`
//! - Notion: `GET /v1/databases/{id}` and `GET /v1/data_sources/{id}`
//!   (test + data source and property picker), `POST /v1/pages`
//!
//! @req FR-122 — Trello and Notion task destinations
//! @req FR-123 — per-task send status and duplicate protection
//! @spec docs/specs/2026-11-27-meeting-task-assignment-and-dispatch.md §6.1, §7, §9
//! @tested src-tauri/src/task_trackers.rs (mod tests)

use crate::genesis_adapter as ga;
use crate::meeting_tasks::{self, MeetingTask};
use crate::task_dispatch::{
    self, audit, credential_account, short_text, text, validate_token, CredentialStore, HttpReply,
    TaskDispatchStatus, DESTINATION_COLUMNS, MAX_RESPONSE_BYTES, STATUS_FAILED, STATUS_SENT,
    STATUS_UNKNOWN,
};
use genesis_block_native::{RelationalRowMutation, Storage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;

const TRELLO_ORIGIN: &str = "https://api.trello.com";
const NOTION_ORIGIN: &str = "https://api.notion.com";
const TRELLO_CARDS_PATH: &str = "/1/cards";
const TRELLO_BOARDS_PATH: &str = "/1/boards/";
const NOTION_PAGES_PATH: &str = "/v1/pages";
const NOTION_DATABASES_PATH: &str = "/v1/databases/";
const NOTION_DATA_SOURCES_PATH: &str = "/v1/data_sources/";
/// Pinned so a Notion API change cannot silently change what FUNG sends.
/// From 2025-09-03 a database holds one or more data sources and pages are
/// created in a data source; 2022-06-28 fails once a database has two.
pub(crate) const NOTION_VERSION: &str = "2026-03-11";
/// Notion's limit for one rich text `text.content`, in UTF-16 units.
const NOTION_TEXT_LIMIT: usize = 2000;
/// Notion's limit for the items of one rich text array.
const NOTION_RICH_TEXT_ITEMS: usize = 100;
/// The title property's id is always `title`, whatever its name.
const NOTION_TITLE_ID: &str = "title";
const MAX_DATA_SOURCES: usize = 10;
/// §7.2: one approval covers at most 20 tasks.
pub(crate) const MAX_PER_PREVIEW: usize = 20;
const MAX_OPTIONS: usize = 200;
const MAX_PROPERTY_CHARS: usize = 100;
const MAX_LABEL_CHARS: usize = 80;

pub(crate) const STATUS_SENDING: &str = "sending";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TrackerKind {
    Trello,
    Notion,
}

impl TrackerKind {
    pub(crate) fn parse(raw: &str) -> Result<Self, String> {
        match raw {
            "trello" => Ok(Self::Trello),
            "notion" => Ok(Self::Notion),
            _ => Err("tracker_kind_invalid".into()),
        }
    }

    pub(crate) fn code(self) -> &'static str {
        match self {
            Self::Trello => "trello",
            Self::Notion => "notion",
        }
    }

    fn origin(self) -> &'static str {
        match self {
            Self::Trello => TRELLO_ORIGIN,
            Self::Notion => NOTION_ORIGIN,
        }
    }

    fn host(self) -> &'static str {
        self.origin().trim_start_matches("https://")
    }

    fn default_label(self) -> &'static str {
        match self {
            Self::Trello => "Trello",
            Self::Notion => "Notion",
        }
    }

    fn create_url(self) -> String {
        match self {
            Self::Trello => format!("{TRELLO_ORIGIN}{TRELLO_CARDS_PATH}"),
            Self::Notion => format!("{NOTION_ORIGIN}{NOTION_PAGES_PATH}"),
        }
    }

    fn read_url(self, container_id: &str) -> String {
        match self {
            Self::Trello => format!(
                "{TRELLO_ORIGIN}{TRELLO_BOARDS_PATH}{container_id}?fields=name&lists=open&list_fields=name"
            ),
            Self::Notion => format!("{NOTION_ORIGIN}{NOTION_DATABASES_PATH}{container_id}"),
        }
    }

    fn read_prefixes(self) -> &'static [&'static str] {
        match self {
            Self::Trello => &[TRELLO_BOARDS_PATH],
            Self::Notion => &[NOTION_DATABASES_PATH, NOTION_DATA_SOURCES_PATH],
        }
    }

    fn error(self, what: &str) -> String {
        format!("{}_{what}", self.code())
    }
}

/// Only the create endpoint and the read endpoints of each tracker.
pub(crate) fn endpoint_allowed(kind: TrackerKind, method: &str, url: &str) -> bool {
    match method {
        "POST" => url == kind.create_url(),
        "GET" => kind.read_prefixes().iter().any(|path| {
            url.strip_prefix(&format!("{}{path}", kind.origin()))
                .is_some_and(|rest| {
                    let id = rest.split('?').next().unwrap_or_default();
                    !id.is_empty() && id.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '-')
                })
        }),
        _ => false,
    }
}

/// Hosts of Notion links people paste and Notion returns. `app.notion.com`
/// is the link domain since June 2026; the notion.so links still open.
fn notion_link_host(host: &str) -> bool {
    matches!(host, "notion.so" | "www.notion.so" | "app.notion.com")
        || host.ends_with(".notion.site")
}

// ---------------------------------------------------------------------------
// Destination settings
//
// Stored in `task_destinations` (schema v19) without a new column:
// `base_url` = the fixed API origin, `workspace_code` = board / database id,
// `project_code` = Trello list id / Notion data source id,
// `workstream_code` = Notion date property.

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrackerDestination {
    pub(crate) id: String,
    pub(crate) project_id: String,
    pub(crate) kind: String,
    pub(crate) label: String,
    pub(crate) host: String,
    /// Trello board id, or Notion database id.
    pub(crate) container_id: String,
    /// Trello list id, or the Notion data source id.
    pub(crate) target: Option<String>,
    /// Notion only: the date property that receives the due date.
    pub(crate) date_property: Option<String>,
    pub(crate) has_credentials: bool,
    /// Has everything a send needs (a list, or a data source).
    pub(crate) ready: bool,
    pub(crate) updated_at: String,
    #[serde(skip)]
    credential_account: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrackerDestinationInput {
    #[serde(default)]
    pub(crate) label: Option<String>,
    /// Board URL or id (Trello), database URL or id (Notion).
    pub(crate) container: String,
    #[serde(default)]
    pub(crate) target: Option<String>,
    #[serde(default)]
    pub(crate) date_property: Option<String>,
    /// Trello only. Sent only when the person types new credentials.
    #[serde(default)]
    pub(crate) api_key: Option<String>,
    #[serde(default)]
    pub(crate) token: Option<String>,
}

pub(crate) fn destination_id(kind: TrackerKind, project_id: &str) -> String {
    format!("{}:{project_id}", kind.code())
}

fn is_hex(value: &str, len: usize) -> bool {
    value.len() == len && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

/// `https://trello.com/b/<shortLink>/<name>`, a short link or a 24-hex id.
pub(crate) fn parse_trello_board(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let candidate = match url::Url::parse(raw) {
        Ok(url) => {
            let host_ok = matches!(url.host_str(), Some("trello.com" | "www.trello.com"));
            if url.scheme() != "https" || !host_ok {
                return Err("trello_board_invalid".into());
            }
            let mut segments = url.path_segments().into_iter().flatten();
            match (segments.next(), segments.next()) {
                (Some("b"), Some(id)) => id.to_owned(),
                _ => return Err("trello_board_invalid".into()),
            }
        }
        Err(_) => raw.to_owned(),
    };
    let short_link = candidate.len() == 8 && candidate.chars().all(|ch| ch.is_ascii_alphanumeric());
    if short_link || is_hex(&candidate, 24) {
        Ok(candidate)
    } else {
        Err("trello_board_invalid".into())
    }
}

pub(crate) fn parse_trello_list(raw: &str) -> Result<String, String> {
    let raw = raw.trim().to_ascii_lowercase();
    if is_hex(&raw, 24) {
        Ok(raw)
    } else {
        Err("trello_list_invalid".into())
    }
}

/// A database URL (`https://www.notion.so/<ws>/<Title>-<32 hex>?v=<view>`)
/// or a bare id, with or without dashes. The `?v=` view id is ignored.
pub(crate) fn parse_notion_database(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let segment = match url::Url::parse(raw) {
        Ok(url) => {
            let host = url.host_str().unwrap_or_default();
            if url.scheme() != "https" || !notion_link_host(host) {
                return Err("notion_database_invalid".into());
            }
            url.path_segments()
                .into_iter()
                .flatten()
                .rfind(|segment| !segment.is_empty())
                .unwrap_or_default()
                .to_owned()
        }
        Err(_) => raw.to_owned(),
    };
    notion_id_tail(&segment).ok_or_else(|| "notion_database_invalid".into())
}

/// A Notion data source id: a UUID, with or without dashes.
pub(crate) fn parse_notion_data_source(raw: &str) -> Result<String, String> {
    let raw = raw.trim();
    let compact = raw.chars().filter(|ch| *ch != '-').count();
    if compact != 32 {
        return Err("notion_data_source_invalid".into());
    }
    notion_id_tail(raw).ok_or_else(|| "notion_data_source_invalid".into())
}

/// The last 32 hex characters (dashes ignored) as a dashed, lowercase UUID.
fn notion_id_tail(segment: &str) -> Option<String> {
    let compact: Vec<char> = segment.chars().filter(|ch| *ch != '-').collect();
    if compact.len() < 32 {
        return None;
    }
    let tail: String = compact[compact.len() - 32..].iter().collect();
    if !is_hex(&tail, 32) {
        return None;
    }
    let tail = tail.to_ascii_lowercase();
    Some(format!(
        "{}-{}-{}-{}-{}",
        &tail[0..8],
        &tail[8..12],
        &tail[12..16],
        &tail[16..20],
        &tail[20..32]
    ))
}

fn property_name(value: Option<&str>, field: &str) -> Result<Option<String>, String> {
    let trimmed = value.map(str::trim).unwrap_or_default();
    if trimmed.is_empty() {
        return Ok(None);
    }
    if trimmed.chars().count() > MAX_PROPERTY_CHARS || trimmed.chars().any(char::is_control) {
        return Err(format!("{field}_invalid"));
    }
    Ok(Some(trimmed.to_owned()))
}

fn destination_from_row(row: &Value, has_credentials: bool) -> Option<TrackerDestination> {
    let kind = TrackerKind::parse(&text(row, "task_destinations.kind")?).ok()?;
    // A Notion destination saved before data sources kept a property name
    // here; it must be tested and saved again.
    let target = text(row, "task_destinations.project_code").filter(|target| match kind {
        TrackerKind::Trello => true,
        TrackerKind::Notion => parse_notion_data_source(target).is_ok(),
    });
    Some(TrackerDestination {
        id: text(row, "task_destinations.id")?,
        project_id: text(row, "task_destinations.project_id")?,
        kind: kind.code().to_owned(),
        label: text(row, "task_destinations.label")?,
        host: kind.host().to_owned(),
        container_id: text(row, "task_destinations.workspace_code")?,
        ready: target.is_some(),
        target,
        date_property: text(row, "task_destinations.workstream_code"),
        has_credentials,
        updated_at: text(row, "task_destinations.updated_at")?,
        credential_account: text(row, "task_destinations.credential_account")?,
    })
}

fn stored_destination(
    storage: &Storage,
    kind: TrackerKind,
    project_id: &str,
) -> Result<Option<Value>, String> {
    let rows = ga::query_all(
        storage,
        "task_destinations",
        DESTINATION_COLUMNS,
        vec![ga::eq(
            "task_destinations",
            "id",
            json!(destination_id(kind, project_id)),
        )],
    )?;
    Ok(rows.into_iter().find(|row| {
        text(row, "task_destinations.project_id").as_deref() == Some(project_id)
            && text(row, "task_destinations.kind").as_deref() == Some(kind.code())
    }))
}

pub(crate) fn get_destination(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    project_id: &str,
    kind: TrackerKind,
) -> Result<Option<TrackerDestination>, String> {
    let Some(row) = stored_destination(storage, kind, project_id)? else {
        return Ok(None);
    };
    let account = text(&row, "task_destinations.credential_account").unwrap_or_default();
    let has_credentials = credentials.get(&account)?.is_some();
    Ok(destination_from_row(&row, has_credentials))
}

/// The secret kept in the keyring: Trello needs its API key and token
/// together (`key:token`; neither contains `:`), Notion one token.
fn new_secret(
    kind: TrackerKind,
    input: &TrackerDestinationInput,
) -> Result<Option<String>, String> {
    let key = input.api_key.as_deref().filter(|v| !v.trim().is_empty());
    let token = input.token.as_deref().filter(|v| !v.trim().is_empty());
    match kind {
        TrackerKind::Trello => match (key, token) {
            (None, None) => Ok(None),
            (Some(key), Some(token)) => {
                let key = validate_token(key).map_err(|_| "trello_key_invalid".to_string())?;
                let token = validate_token(token)?;
                if key.contains(':') || token.contains(':') {
                    return Err("token_invalid".into());
                }
                Ok(Some(format!("{key}:{token}")))
            }
            _ => Err("trello_key_and_token_required".into()),
        },
        TrackerKind::Notion => token.map(validate_token).transpose(),
    }
}

pub(crate) fn save_destination(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    project_id: &str,
    kind: TrackerKind,
    input: TrackerDestinationInput,
    at: &str,
) -> Result<TrackerDestination, String> {
    let (container_id, target, date_property) = match kind {
        TrackerKind::Trello => (
            parse_trello_board(&input.container)?,
            input
                .target
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(parse_trello_list)
                .transpose()?,
            None,
        ),
        TrackerKind::Notion => (
            parse_notion_database(&input.container)?,
            input
                .target
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(parse_notion_data_source)
                .transpose()?,
            property_name(input.date_property.as_deref(), "notion_date_property")?,
        ),
    };
    let label = input
        .label
        .as_deref()
        .map(str::trim)
        .filter(|label| !label.is_empty())
        .unwrap_or(kind.default_label())
        .to_owned();
    if label.chars().count() > MAX_LABEL_CHARS || label.chars().any(char::is_control) {
        return Err("label_invalid".into());
    }
    let secret = new_secret(kind, &input)?;

    let id = destination_id(kind, project_id);
    let account = credential_account(&id);
    let existing = stored_destination(storage, kind, project_id)?;
    let created_at = existing
        .as_ref()
        .and_then(|row| text(row, "task_destinations.created_at"))
        .unwrap_or_else(|| at.to_owned());
    if secret.is_none() && credentials.get(&account)?.is_none() {
        return Err("token_required".into());
    }
    if let Some(secret) = &secret {
        credentials.set(&account, secret)?;
    }
    ga::commit_rows(
        storage,
        vec![
            ga::upsert(
                "task_destinations",
                json!({
                    "id": id,
                    "project_id": project_id,
                    "kind": kind.code(),
                    "label": label,
                    "base_url": kind.origin(),
                    "workspace_code": container_id,
                    "project_code": target,
                    "workstream_code": date_property,
                    "source_user_id": "fung",
                    "credential_account": account,
                    "created_at": created_at,
                    "updated_at": at,
                }),
            ),
            audit(
                project_id,
                "task_destination.saved",
                json!({"destinationId": id, "host": kind.host(), "tokenChanged": secret.is_some()}),
                at,
            ),
        ],
    )?;
    get_destination(storage, credentials, project_id, kind)?
        .ok_or_else(|| "destination_not_saved".into())
}

pub(crate) fn delete_destination(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    project_id: &str,
    kind: TrackerKind,
    at: &str,
) -> Result<(), String> {
    let id = destination_id(kind, project_id);
    credentials.delete(&credential_account(&id))?;
    if stored_destination(storage, kind, project_id)?.is_none() {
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
// Transport

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct OutboundRequest {
    pub(crate) method: &'static str,
    pub(crate) url: String,
    pub(crate) body: Option<Value>,
}

/// Why no usable reply arrived. `NotSent` means the request never left
/// (refused locally or no connection), so a later send cannot duplicate.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SendFailure {
    NotSent(String),
    Unknown(String),
}

/// The one way out. Production uses [`HttpsTrackerTransport`]; tests a fake.
pub(crate) trait TrackerTransport {
    fn send(
        &self,
        kind: TrackerKind,
        secret: &str,
        request: &OutboundRequest,
    ) -> Result<HttpReply, SendFailure>;
}

pub(crate) struct HttpsTrackerTransport;

impl TrackerTransport for HttpsTrackerTransport {
    fn send(
        &self,
        kind: TrackerKind,
        secret: &str,
        request: &OutboundRequest,
    ) -> Result<HttpReply, SendFailure> {
        if !endpoint_allowed(kind, request.method, &request.url) {
            return Err(SendFailure::NotSent("endpoint_not_allowed".into()));
        }
        let client = task_dispatch::pinned_client().map_err(SendFailure::NotSent)?;
        let builder = match request.method {
            "POST" => client.post(&request.url),
            _ => client.get(&request.url),
        };
        let builder = match kind {
            TrackerKind::Trello => {
                let (key, token) = secret
                    .split_once(':')
                    .ok_or_else(|| SendFailure::NotSent("token_missing".into()))?;
                builder.header(
                    reqwest::header::AUTHORIZATION,
                    format!("OAuth oauth_consumer_key=\"{key}\", oauth_token=\"{token}\""),
                )
            }
            TrackerKind::Notion => builder
                .bearer_auth(secret)
                .header("Notion-Version", NOTION_VERSION),
        };
        let builder = match &request.body {
            Some(body) => builder.json(body),
            None => builder,
        };
        let response = builder.send().map_err(|error| {
            if error.is_connect() {
                SendFailure::NotSent(kind.error("unreachable"))
            } else if error.is_timeout() {
                SendFailure::Unknown(kind.error("timeout"))
            } else {
                SendFailure::Unknown(kind.error("unreachable"))
            }
        })?;
        let status = response.status().as_u16();
        if response
            .content_length()
            .is_some_and(|len| len as usize > MAX_RESPONSE_BYTES)
        {
            return Err(SendFailure::Unknown(kind.error("response_too_large")));
        }
        let bytes = response
            .bytes()
            .map_err(|_| SendFailure::Unknown(kind.error("unreachable")))?;
        if bytes.len() > MAX_RESPONSE_BYTES {
            return Err(SendFailure::Unknown(kind.error("response_too_large")));
        }
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Ok(HttpReply { status, body })
    }
}

pub(crate) fn error_code(kind: TrackerKind, status: u16) -> String {
    kind.error(match status {
        300..=399 => "redirected",
        401 => "auth",
        403 => "forbidden",
        404 => "not_found",
        409 => "conflict",
        429 => "rate_limited",
        500..=599 => "server",
        _ => "rejected",
    })
}

// ---------------------------------------------------------------------------
// Test connection: the one read endpoint, also used to pick the list or
// the Notion properties.

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NamedOption {
    pub(crate) id: String,
    pub(crate) name: String,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NotionDataSource {
    pub(crate) id: String,
    pub(crate) name: String,
    /// The name of its title property (every data source has one).
    pub(crate) title_property: Option<String>,
    /// Properties of type `date`.
    pub(crate) date_properties: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrackerOptions {
    pub(crate) container_name: Option<String>,
    /// Trello: the open lists of the board.
    pub(crate) lists: Vec<NamedOption>,
    /// Notion: the database's data sources (at most 10 are read).
    pub(crate) data_sources: Vec<NotionDataSource>,
}

fn plain_title(value: Option<&Value>) -> Option<String> {
    let parts: Vec<String> = value?
        .as_array()?
        .iter()
        .filter_map(|item| item.get("plain_text").and_then(Value::as_str))
        .map(str::to_owned)
        .collect();
    let joined = parts.join("");
    (!joined.trim().is_empty()).then(|| short_text(&joined))
}

pub(crate) fn options_from_reply(kind: TrackerKind, body: &Value) -> TrackerOptions {
    match kind {
        TrackerKind::Trello => TrackerOptions {
            container_name: body.get("name").and_then(Value::as_str).map(short_text),
            lists: body
                .get("lists")
                .and_then(Value::as_array)
                .map(|lists| {
                    lists
                        .iter()
                        .filter_map(|list| {
                            let id = list.get("id").and_then(Value::as_str)?;
                            parse_trello_list(id).ok()?;
                            Some(NamedOption {
                                id: id.to_ascii_lowercase(),
                                name: short_text(
                                    list.get("name").and_then(Value::as_str).unwrap_or(id),
                                ),
                            })
                        })
                        .take(MAX_OPTIONS)
                        .collect()
                })
                .unwrap_or_default(),
            ..TrackerOptions::default()
        },
        TrackerKind::Notion => TrackerOptions {
            container_name: plain_title(body.get("title")),
            ..TrackerOptions::default()
        },
    }
}

/// The data sources listed by `GET /v1/databases/{id}`: (id, name).
pub(crate) fn notion_data_source_ids(body: &Value) -> Vec<(String, String)> {
    body.get("data_sources")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|source| {
            let id = parse_notion_data_source(source.get("id").and_then(Value::as_str)?).ok()?;
            let name = source
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.trim().is_empty())
                .map(short_text)
                .unwrap_or_else(|| id.clone());
            Some((id, name))
        })
        .take(MAX_DATA_SOURCES)
        .collect()
}

/// One data source from `GET /v1/data_sources/{id}`.
pub(crate) fn notion_data_source(id: &str, name: &str, body: &Value) -> NotionDataSource {
    let properties = body.get("properties").and_then(Value::as_object);
    let of_type = |kind: &str| -> Vec<String> {
        let mut names: Vec<String> = properties
            .into_iter()
            .flatten()
            .filter(|(_, property)| property.get("type").and_then(Value::as_str) == Some(kind))
            .map(|(name, _)| name.clone())
            .filter(|name| name.chars().count() <= MAX_PROPERTY_CHARS)
            .take(MAX_OPTIONS)
            .collect();
        names.sort();
        names
    };
    NotionDataSource {
        id: id.to_owned(),
        name: plain_title(body.get("title")).unwrap_or_else(|| name.to_owned()),
        title_property: of_type("title").into_iter().next(),
        date_properties: of_type("date"),
    }
}

fn read(
    transport: &dyn TrackerTransport,
    kind: TrackerKind,
    secret: &str,
    url: String,
) -> Result<Value, String> {
    let request = OutboundRequest {
        method: "GET",
        url,
        body: None,
    };
    match transport.send(kind, secret, &request) {
        Ok(reply) if (200..300).contains(&reply.status) => Ok(reply.body),
        Ok(reply) => Err(error_code(kind, reply.status)),
        Err(SendFailure::NotSent(code) | SendFailure::Unknown(code)) => Err(code),
    }
}

/// Called only when the person presses "ทดสอบการเชื่อมต่อ".
pub(crate) fn fetch_options(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    transport: &dyn TrackerTransport,
    project_id: &str,
    kind: TrackerKind,
    at: &str,
) -> Result<TrackerOptions, String> {
    let destination =
        get_destination(storage, credentials, project_id, kind)?.ok_or("destination_missing")?;
    let secret = credentials
        .get(&destination.credential_account)?
        .ok_or_else(|| "token_missing".to_string())?;
    let mut resolved_board = None;
    let outcome = read(
        transport,
        kind,
        &secret,
        kind.read_url(&destination.container_id),
    )
    .and_then(|body| {
        let mut options = options_from_reply(kind, &body);
        match kind {
            // Keep the board's 24-hex id: Trello documents board ids, not
            // the short link in the board URL.
            TrackerKind::Trello => {
                resolved_board = body
                    .get("id")
                    .and_then(Value::as_str)
                    .map(str::to_ascii_lowercase)
                    .filter(|id| is_hex(id, 24) && *id != destination.container_id);
            }
            TrackerKind::Notion => {
                for (id, name) in notion_data_source_ids(&body) {
                    let url = format!("{NOTION_ORIGIN}{NOTION_DATA_SOURCES_PATH}{id}");
                    let source = read(transport, kind, &secret, url)?;
                    options
                        .data_sources
                        .push(notion_data_source(&id, &name, &source));
                }
                if options.data_sources.is_empty() {
                    return Err("notion_no_data_source".into());
                }
            }
        }
        Ok(options)
    });
    let mut mutations = vec![audit(
        project_id,
        "task_destination.tested",
        json!({"destinationId": destination.id, "ok": outcome.is_ok(), "code": outcome.as_ref().err()}),
        at,
    )];
    if let (Ok(_), Some(board)) = (&outcome, &resolved_board) {
        let row = stored_destination(storage, kind, project_id)?.ok_or("destination_missing")?;
        let mut updated = Map::new();
        for column in DESTINATION_COLUMNS {
            let key = format!("task_destinations.{column}");
            updated.insert(
                (*column).to_owned(),
                row.get(&key).cloned().unwrap_or(Value::Null),
            );
        }
        updated.insert("workspace_code".into(), json!(board));
        mutations.insert(0, ga::upsert("task_destinations", Value::Object(updated)));
    }
    ga::commit_rows(storage, mutations)?;
    outcome
}

// ---------------------------------------------------------------------------
// Payload (§7.3) and the per-tracker request bodies

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct StandardPayload {
    pub(crate) title: String,
    pub(crate) description: Option<String>,
    pub(crate) assignee: Option<String>,
    pub(crate) due_date: Option<String>,
    pub(crate) priority: String,
    /// Project · meeting title · date. No URL into the person's machine.
    pub(crate) source_label: String,
    /// Printed in the card or page so a person can search for it when the
    /// outcome of a send is unknown.
    pub(crate) reference: String,
}

fn priority_text(priority: &str) -> &'static str {
    match priority {
        "high" => "สูง",
        "low" => "ต่ำ",
        _ => "ปกติ",
    }
}

fn detail_lines(payload: &StandardPayload) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(assignee) = &payload.assignee {
        lines.push(format!("ผู้รับผิดชอบ: {assignee}"));
    }
    if let Some(due) = &payload.due_date {
        lines.push(format!("กำหนดส่ง: {due}"));
    }
    lines.push(format!("ความสำคัญ: {}", priority_text(&payload.priority)));
    lines.push(format!("ที่มา: {}", payload.source_label));
    lines.push(format!("รหัสอ้างอิง FUNG: {}", payload.reference));
    lines
}

/// `POST /1/cards`. Assignee and priority go in the description: FUNG does
/// not read Trello members (§11 Q2).
pub(crate) fn trello_card(list_id: &str, payload: &StandardPayload) -> Value {
    let details = detail_lines(payload).join("\n");
    let desc = match &payload.description {
        Some(description) => format!("{description}\n\n{details}"),
        None => details,
    };
    let mut card = Map::new();
    card.insert("idList".into(), json!(list_id));
    card.insert("name".into(), json!(payload.title));
    card.insert("desc".into(), json!(desc));
    card.insert("pos".into(), json!("bottom"));
    if let Some(due) = payload.due_date.as_deref().and_then(trello_due) {
        card.insert("due".into(), json!(due));
    }
    Value::Object(card)
}

/// A task's `YYYY-MM-DD` due date as 17:00 on that day in Thailand
/// (UTC+7), written in UTC. A bare date would be read as midnight UTC.
pub(crate) fn trello_due(date: &str) -> Option<String> {
    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
        .ok()
        .map(|day| format!("{}T10:00:00.000Z", day.format("%Y-%m-%d")))
}

/// Notion caps one `text.content` at 2000 UTF-16 units and a rich text
/// array at 100 items, so long text is split (and anything past that cut).
fn rich_text(content: &str) -> Value {
    let mut chunks: Vec<Value> = Vec::new();
    let mut current = String::new();
    let mut units = 0;
    for ch in content.chars() {
        if units + ch.len_utf16() > NOTION_TEXT_LIMIT {
            chunks.push(json!({"type": "text", "text": {"content": current}}));
            current = String::new();
            units = 0;
        }
        current.push(ch);
        units += ch.len_utf16();
    }
    if !current.is_empty() || chunks.is_empty() {
        chunks.push(json!({"type": "text", "text": {"content": current}}));
    }
    chunks.truncate(NOTION_RICH_TEXT_ITEMS);
    Value::Array(chunks)
}

/// `POST /v1/pages` into a data source. Only the title property (by its
/// fixed id) and the date property, when chosen, are set; everything else
/// goes in the page body so it works with any database layout.
pub(crate) fn notion_page(
    data_source_id: &str,
    date_property: Option<&str>,
    payload: &StandardPayload,
) -> Value {
    let mut properties = Map::new();
    properties.insert(
        NOTION_TITLE_ID.into(),
        json!({"title": rich_text(&payload.title)}),
    );
    if let (Some(property), Some(due)) = (date_property, &payload.due_date) {
        properties.insert(property.into(), json!({"date": {"start": due}}));
    }
    let mut children = Vec::new();
    if let Some(description) = &payload.description {
        children.push(json!({"object": "block", "type": "paragraph", "paragraph": {"rich_text": rich_text(description)}}));
    }
    for line in detail_lines(payload) {
        children.push(json!({"object": "block", "type": "bulleted_list_item", "bulleted_list_item": {"rich_text": rich_text(&line)}}));
    }
    json!({
        "parent": {"type": "data_source_id", "data_source_id": data_source_id},
        "properties": Value::Object(properties),
        "children": children,
    })
}

/// §7.2 item 4: `sha256(task_id, task_revision, destination_id)`.
pub(crate) fn idempotency_key(task_id: &str, revision: i64, destination_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(task_id.as_bytes());
    hasher.update(b"\n");
    hasher.update(revision.to_string().as_bytes());
    hasher.update(b"\n");
    hasher.update(destination_id.as_bytes());
    format!("fung-{:x}", hasher.finalize())
}

fn reference(key: &str) -> String {
    key.chars().take(17).collect()
}

// ---------------------------------------------------------------------------
// Preview and send

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrackerPreviewItem {
    pub(crate) task_id: String,
    pub(crate) task_revision: i64,
    pub(crate) reference: String,
    pub(crate) title: String,
    pub(crate) assignee: Option<String>,
    pub(crate) due_date: Option<String>,
    pub(crate) priority: String,
    /// The exact JSON body that will be sent for this task.
    pub(crate) body: Value,
    #[serde(skip)]
    idempotency_key: String,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrackerPreview {
    pub(crate) destination: TrackerDestination,
    pub(crate) method: String,
    pub(crate) endpoint: String,
    pub(crate) preview_hash: String,
    pub(crate) items: Vec<TrackerPreviewItem>,
    pub(crate) already_sent_task_ids: Vec<String>,
    /// Outcome unknown: left out until the person checks and asks to resend.
    pub(crate) unknown_task_ids: Vec<String>,
    /// Over the 20-task limit; they go in the next preview.
    pub(crate) deferred_task_ids: Vec<String>,
}

fn source_label(storage: &Storage, project_id: &str, recording_id: &str) -> Result<String, String> {
    let project = ga::query_all(
        storage,
        "projects",
        &["id", "name"],
        vec![ga::eq("projects", "id", json!(project_id))],
    )?;
    let recording = ga::query_all(
        storage,
        "recordings",
        &["id", "created_at"],
        vec![ga::eq("recordings", "id", json!(recording_id))],
    )?;
    let mut parts = Vec::new();
    if let Some(name) = project.first().and_then(|row| text(row, "projects.name")) {
        parts.push(name);
    }
    if let Some(title) = task_dispatch::meeting_title(storage, project_id, recording_id)? {
        parts.push(title);
    }
    if let Some(date) = recording
        .first()
        .and_then(|row| text(row, "recordings.created_at"))
        .filter(|at| at.len() >= 10 && at.is_char_boundary(10))
    {
        parts.push(date[..10].to_owned());
    }
    Ok(short_text(&parts.join(" · ")))
}

fn statuses_for(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    kind: TrackerKind,
) -> Result<HashMap<String, TaskDispatchStatus>, String> {
    Ok(
        task_dispatch::dispatch_status(storage, project_id, recording_id)?
            .into_iter()
            .filter(|status| status.target_kind == kind.code())
            .map(|status| (status.task_id.clone(), status))
            .collect(),
    )
}

fn body_for(destination: &TrackerDestination, payload: &StandardPayload) -> Result<Value, String> {
    let target = destination
        .target
        .as_deref()
        .ok_or_else(|| "destination_incomplete".to_string())?;
    Ok(match TrackerKind::parse(&destination.kind)? {
        TrackerKind::Trello => trello_card(target, payload),
        TrackerKind::Notion => notion_page(target, destination.date_property.as_deref(), payload),
    })
}

fn hash_preview(
    destination: &TrackerDestination,
    endpoint: &str,
    items: &[TrackerPreviewItem],
) -> String {
    let mut hasher = Sha256::new();
    for part in [
        destination.id.as_str(),
        endpoint,
        destination.container_id.as_str(),
        destination.target.as_deref().unwrap_or_default(),
        destination.date_property.as_deref().unwrap_or_default(),
    ] {
        hasher.update(part.as_bytes());
        hasher.update(b"\n");
    }
    for item in items {
        hasher.update(item.idempotency_key.as_bytes());
        hasher.update(b"\n");
        hasher.update(item.body.to_string().as_bytes());
        hasher.update(b"\n");
    }
    format!("{:x}", hasher.finalize())
}

/// The local preview. No network. `retry_task_ids` brings back tasks whose
/// last send is `unknown`, after the person has checked the tracker.
pub(crate) fn build_preview(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    project_id: &str,
    recording_id: &str,
    kind: TrackerKind,
    retry_task_ids: &[String],
) -> Result<TrackerPreview, String> {
    let destination =
        get_destination(storage, credentials, project_id, kind)?.ok_or("destination_missing")?;
    if !destination.ready {
        return Err("destination_incomplete".into());
    }
    let tasks: Vec<MeetingTask> =
        meeting_tasks::list_for_recording(storage, project_id, recording_id)?.tasks;
    let statuses = statuses_for(storage, project_id, recording_id, kind)?;
    let label = source_label(storage, project_id, recording_id)?;
    let mut items = Vec::new();
    let mut already_sent = Vec::new();
    let mut unknown = Vec::new();
    let mut deferred = Vec::new();
    for task in tasks {
        let status = statuses.get(&task.id).map(|s| s.status.as_str());
        match status {
            Some(STATUS_SENT) => {
                already_sent.push(task.id);
                continue;
            }
            Some(STATUS_UNKNOWN | STATUS_SENDING) if !retry_task_ids.contains(&task.id) => {
                unknown.push(task.id);
                continue;
            }
            _ => {}
        }
        if items.len() >= MAX_PER_PREVIEW {
            deferred.push(task.id);
            continue;
        }
        let key = idempotency_key(&task.id, task.revision, &destination.id);
        let payload = StandardPayload {
            title: task.title.clone(),
            description: task.description.clone(),
            assignee: task.assignee_label.clone(),
            due_date: task.due_date.clone(),
            priority: task.priority.clone(),
            source_label: label.clone(),
            reference: reference(&key),
        };
        items.push(TrackerPreviewItem {
            body: body_for(&destination, &payload)?,
            task_id: task.id,
            task_revision: task.revision,
            reference: payload.reference,
            title: payload.title,
            assignee: payload.assignee,
            due_date: payload.due_date,
            priority: payload.priority,
            idempotency_key: key,
        });
    }
    // Tasks with an unknown outcome still get a preview, so the person can
    // pick which of them to resend.
    if items.is_empty() && unknown.is_empty() {
        return Err("nothing_to_send".into());
    }
    let endpoint = kind.create_url();
    Ok(TrackerPreview {
        preview_hash: hash_preview(&destination, &endpoint, &items),
        method: "POST".into(),
        endpoint,
        items,
        already_sent_task_ids: already_sent,
        unknown_task_ids: unknown,
        deferred_task_ids: deferred,
        destination,
    })
}

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub(crate) struct TrackerSendOutcome {
    pub(crate) sent: usize,
    pub(crate) failed: usize,
    pub(crate) unknown: usize,
    /// Left unsent because the batch stopped (rate limit, auth, network).
    pub(crate) not_attempted: usize,
    pub(crate) stopped_code: Option<String>,
}

fn dispatch_row_id(kind: TrackerKind, task_id: &str, key: &str) -> String {
    let short: String = key.trim_start_matches("fung-").chars().take(16).collect();
    format!("mdisp:{}:{task_id}:{short}", kind.code())
}

struct ItemResult {
    status: &'static str,
    code: Option<String>,
    external_ref: Option<String>,
    external_url: Option<String>,
    stop: bool,
}

/// Only links back into the tracker itself are kept.
pub(crate) fn trusted_external_url(kind: TrackerKind, raw: &str) -> bool {
    let Ok(url) = url::Url::parse(raw) else {
        return false;
    };
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https"
        && raw.len() <= 500
        && match kind {
            TrackerKind::Trello => host == "trello.com",
            TrackerKind::Notion => notion_link_host(host),
        }
}

fn classify(kind: TrackerKind, result: Result<HttpReply, SendFailure>) -> ItemResult {
    let failed = |code: String, stop: bool| ItemResult {
        status: STATUS_FAILED,
        code: Some(code),
        external_ref: None,
        external_url: None,
        stop,
    };
    match result {
        Ok(reply) if (200..300).contains(&reply.status) => {
            let url_field = match kind {
                TrackerKind::Trello => "shortUrl",
                TrackerKind::Notion => "url",
            };
            ItemResult {
                status: STATUS_SENT,
                code: None,
                external_ref: reply.body.get("id").and_then(Value::as_str).map(short_text),
                external_url: reply
                    .body
                    .get(url_field)
                    .and_then(Value::as_str)
                    .filter(|url| trusted_external_url(kind, url))
                    .map(str::to_owned),
                stop: false,
            }
        }
        // A server error, or a conflict while writing, may or may not have
        // created the card or page.
        Ok(reply) if reply.status >= 500 || reply.status == 409 => ItemResult {
            status: STATUS_UNKNOWN,
            code: Some(error_code(kind, reply.status)),
            external_ref: None,
            external_url: None,
            stop: true,
        },
        Ok(reply) => {
            // These fail for every task of the batch, so stop at the first.
            let stop = matches!(reply.status, 300..=399 | 401 | 403 | 404 | 429);
            failed(error_code(kind, reply.status), stop)
        }
        Err(SendFailure::NotSent(code)) => failed(code, true),
        Err(SendFailure::Unknown(code)) => ItemResult {
            status: STATUS_UNKNOWN,
            code: Some(code),
            external_ref: None,
            external_url: None,
            stop: true,
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn item_row(
    project_id: &str,
    recording_id: &str,
    kind: TrackerKind,
    preview: &TrackerPreview,
    item: &TrackerPreviewItem,
    status: &str,
    result: Option<&ItemResult>,
    created_at: &str,
    at: &str,
) -> RelationalRowMutation {
    ga::upsert(
        "meeting_task_dispatches",
        json!({
            "id": dispatch_row_id(kind, &item.task_id, &item.idempotency_key),
            "project_id": project_id,
            "recording_id": recording_id,
            "task_id": item.task_id,
            "task_revision": item.task_revision,
            "target_kind": kind.code(),
            "destination_id": preview.destination.id,
            "preview_hash": preview.preview_hash,
            "idempotency_key": item.idempotency_key,
            "status": status,
            "external_ref": result.and_then(|r| r.external_ref.clone()),
            "external_url": result.and_then(|r| r.external_url.clone()),
            "error_code": result.and_then(|r| r.code.clone()),
            "created_at": created_at,
            "finished_at": result.map(|_| at),
        }),
    )
}

/// Sends the approved preview, one request per task. Refused if anything
/// changed since the preview (`preview_mismatch`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn send(
    storage: &Storage,
    credentials: &dyn CredentialStore,
    transport: &dyn TrackerTransport,
    project_id: &str,
    recording_id: &str,
    kind: TrackerKind,
    expected_hash: &str,
    retry_task_ids: &[String],
    at: &str,
) -> Result<TrackerSendOutcome, String> {
    let preview = build_preview(
        storage,
        credentials,
        project_id,
        recording_id,
        kind,
        retry_task_ids,
    )?;
    if preview.preview_hash != expected_hash {
        return Err("preview_mismatch".into());
    }
    let secret = credentials
        .get(&preview.destination.credential_account)?
        .ok_or_else(|| "token_missing".to_string())?;
    let existing: HashMap<String, String> =
        task_dispatch::dispatch_rows(storage, project_id, recording_id)?
            .iter()
            .filter_map(|row| {
                Some((
                    text(row, "meeting_task_dispatches.id")?,
                    text(row, "meeting_task_dispatches.created_at")?,
                ))
            })
            .collect();
    let mut outcome = TrackerSendOutcome {
        sent: 0,
        failed: 0,
        unknown: 0,
        not_attempted: 0,
        stopped_code: None,
    };
    for (index, item) in preview.items.iter().enumerate() {
        let row_id = dispatch_row_id(kind, &item.task_id, &item.idempotency_key);
        let created_at = existing.get(&row_id).map(String::as_str).unwrap_or(at);
        // Recorded before the call, so a crash mid-send reads as unknown.
        ga::commit_rows(
            storage,
            vec![item_row(
                project_id,
                recording_id,
                kind,
                &preview,
                item,
                STATUS_SENDING,
                None,
                created_at,
                at,
            )],
        )?;
        let request = OutboundRequest {
            method: "POST",
            url: preview.endpoint.clone(),
            body: Some(item.body.clone()),
        };
        let result = classify(kind, transport.send(kind, &secret, &request));
        match result.status {
            STATUS_SENT => outcome.sent += 1,
            STATUS_UNKNOWN => outcome.unknown += 1,
            _ => outcome.failed += 1,
        }
        ga::commit_rows(
            storage,
            vec![
                item_row(
                    project_id,
                    recording_id,
                    kind,
                    &preview,
                    item,
                    result.status,
                    Some(&result),
                    created_at,
                    at,
                ),
                audit(
                    project_id,
                    &format!("task_dispatch.{}", result.status),
                    json!({
                        "recordingId": recording_id,
                        "taskId": item.task_id,
                        "destinationId": preview.destination.id,
                        "previewHash": preview.preview_hash,
                        "code": result.code,
                    }),
                    at,
                ),
            ],
        )?;
        if result.stop {
            outcome.not_attempted = preview.items.len() - index - 1;
            outcome.stopped_code = result.code.clone();
            break;
        }
    }
    Ok(outcome)
}

/// The stored link to a sent card or page, re-checked before opening.
pub(crate) fn external_url(
    storage: &Storage,
    project_id: &str,
    recording_id: &str,
    task_id: &str,
    kind: TrackerKind,
) -> Result<String, String> {
    statuses_for(storage, project_id, recording_id, kind)?
        .remove(task_id)
        .filter(|status| status.status == STATUS_SENT)
        .and_then(|status| status.external_url)
        .filter(|url| trusted_external_url(kind, url))
        .ok_or_else(|| "external_url_missing".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::meeting_tasks::MeetingTaskDraft;
    use std::cell::RefCell;
    use uuid::Uuid;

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

    type Sent = (TrackerKind, String, OutboundRequest);

    struct FakeTracker {
        requests: RefCell<Vec<Sent>>,
        replies: RefCell<Vec<Result<HttpReply, SendFailure>>>,
    }

    impl FakeTracker {
        fn new(replies: Vec<Result<HttpReply, SendFailure>>) -> Self {
            Self {
                requests: RefCell::new(vec![]),
                replies: RefCell::new(replies),
            }
        }
    }

    impl TrackerTransport for FakeTracker {
        fn send(
            &self,
            kind: TrackerKind,
            secret: &str,
            request: &OutboundRequest,
        ) -> Result<HttpReply, SendFailure> {
            assert!(
                endpoint_allowed(kind, request.method, &request.url),
                "{}",
                request.url
            );
            self.requests
                .borrow_mut()
                .push((kind, secret.into(), request.clone()));
            self.replies.borrow_mut().remove(0)
        }
    }

    fn reply(status: u16, body: Value) -> Result<HttpReply, SendFailure> {
        Ok(HttpReply { status, body })
    }

    const LIST: &str = "5f1e2d3c4b5a69788796a5b4";
    const DB: &str = "1a2b3c4d5e6f708192a3b4c5d6e7f809";
    const DS: &str = "9f8e7d6c-5b4a-3928-1706-f5e4d3c2b1a0";
    const BOARD_ID: &str = "60d5ecb2a1b2c3d4e5f60718";

    fn open_storage() -> Storage {
        let path = std::env::temp_dir().join(format!("fung-task-trackers-{}", Uuid::new_v4()));
        let storage = Storage::open(genesis_block_native::OpenOptions {
            path: path.join("genesisdb").display().to_string(),
            page_cache_mb: Some(16),
            read_only: Some(false),
            vector_dim: Some(4),
            retention: None,
        })
        .unwrap();
        ga::install(&storage).unwrap();
        storage
    }

    fn confirm(storage: &Storage, node: &str, title: &str) -> MeetingTask {
        let provenance = json!({"actor":"ai","evidenceSegmentIds":["s1"]}).to_string();
        ga::commit_rows(
            storage,
            vec![
                ga::upsert("graph_nodes", json!({"id":node,"project_id":"p1","entity_type":"action_item","entity_id":node,"label":title,"position_x":70.0,"position_y":30.0,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_edges", json!({"id":format!("gxe:r1:{node}"),"project_id":"p1","source_node_id":node,"target_node_id":"meeting:r1","predicate":"extracted_from","epistemic_status":"ai_proposed","provenance_json":provenance,"created_at":"t","updated_at":"t"})),
            ],
        )
        .unwrap();
        meeting_tasks::confirm_proposal(
            storage,
            "p1",
            "r1",
            node,
            MeetingTaskDraft {
                title: title.into(),
                description: Some("รวมตัวเลขไตรมาส".into()),
                assignee_label: Some("Nok".into()),
                due_date: Some("2026-12-05".into()),
                priority: Some("high".into()),
            },
            "2026-11-29T10:00:00Z",
        )
        .unwrap()
    }

    fn seed(storage: &Storage, tasks: usize) -> Vec<MeetingTask> {
        ga::commit_rows(
            storage,
            vec![
                ga::upsert("projects", json!({"id":"p1","name":"Weekly","storage_path":"s","active_recording_id":null,"created_at":"t","updated_at":"t"})),
                ga::upsert("recordings", json!({"id":"r1","project_id":"p1","source":"import","input_path":null,"canonical_audio_path":"c","status":"completed","duration_ms":10,"created_at":"2026-11-28T09:00:00Z","updated_at":"t"})),
                ga::upsert("transcript_segments", json!({"id":"s1","project_id":"p1","recording_id":"r1","speaker_id":null,"start_ms":1200,"end_ms":4800,"text":"ส่งงบภายในศุกร์","confidence":0.9,"created_at":"t","updated_at":"t"})),
                ga::upsert("graph_nodes", json!({"id":"meeting:r1","project_id":"p1","entity_type":"meeting","entity_id":"r1","label":"Weekly sync","position_x":50.0,"position_y":50.0,"created_at":"t","updated_at":"t"})),
            ],
        )
        .unwrap();
        (0..tasks)
            .map(|i| confirm(storage, &format!("ai:a{i}"), &format!("Task {i}")))
            .collect()
    }

    fn trello_input(list: Option<&str>) -> TrackerDestinationInput {
        TrackerDestinationInput {
            container: "https://trello.com/b/AbCd1234/team-board".into(),
            target: list.map(str::to_owned),
            api_key: Some("0123456789abcdef0123456789abcdef".into()),
            token: Some("ATTAtoken123".into()),
            ..TrackerDestinationInput::default()
        }
    }

    fn notion_input() -> TrackerDestinationInput {
        TrackerDestinationInput {
            container: format!(
                "https://www.notion.so/acme/Tasks-{DB}?v=ffffffffffffffffffffffffffffffff"
            ),
            target: Some(DS.into()),
            date_property: Some("กำหนดส่ง".into()),
            token: Some("ntn_secret".into()),
            ..TrackerDestinationInput::default()
        }
    }

    #[test]
    fn containers_parse_from_urls_and_ids() {
        assert_eq!(
            parse_trello_board("https://trello.com/b/AbCd1234/x").unwrap(),
            "AbCd1234"
        );
        assert_eq!(parse_trello_board("AbCd1234").unwrap(), "AbCd1234");
        assert_eq!(parse_trello_board(LIST).unwrap(), LIST);
        assert!(parse_trello_board("http://trello.com/b/AbCd1234").is_err());
        assert!(parse_trello_board("https://evil.example/b/AbCd1234").is_err());
        assert!(parse_trello_list("not-a-list").is_err());
        let uuid = "1a2b3c4d-5e6f-7081-92a3-b4c5d6e7f809";
        assert_eq!(parse_notion_database(DB).unwrap(), uuid);
        assert_eq!(parse_notion_database(uuid).unwrap(), uuid);
        // The view id after ?v= must not be taken for the database id.
        assert_eq!(
            parse_notion_database(&notion_input().container).unwrap(),
            uuid
        );
        assert_eq!(
            parse_notion_database(&format!("https://acme.notion.site/งานทีม-{DB}")).unwrap(),
            uuid
        );
        // The link domain Notion uses since June 2026.
        assert_eq!(
            parse_notion_database(&format!("https://app.notion.com/p/{DB}")).unwrap(),
            uuid
        );
        assert_eq!(parse_notion_data_source(&DS.replace('-', "")).unwrap(), DS);
        assert!(parse_notion_data_source("งาน").is_err());
        assert!(parse_notion_data_source(&format!("x{DB}")).is_err());
        assert!(
            parse_notion_database("https://evil.example/x-1a2b3c4d5e6f708192a3b4c5d6e7f809")
                .is_err()
        );
        assert!(parse_notion_database("short").is_err());
    }

    #[test]
    fn only_the_fixed_endpoints_are_allowed() {
        assert!(endpoint_allowed(
            TrackerKind::Trello,
            "POST",
            "https://api.trello.com/1/cards"
        ));
        assert!(endpoint_allowed(
            TrackerKind::Trello,
            "GET",
            &TrackerKind::Trello.read_url("AbCd1234")
        ));
        assert!(endpoint_allowed(
            TrackerKind::Notion,
            "POST",
            "https://api.notion.com/v1/pages"
        ));
        assert!(endpoint_allowed(
            TrackerKind::Notion,
            "GET",
            &TrackerKind::Notion.read_url(DB)
        ));
        assert!(endpoint_allowed(
            TrackerKind::Notion,
            "GET",
            &format!("https://api.notion.com/v1/data_sources/{DS}")
        ));
        for (kind, method, url) in [
            (
                TrackerKind::Notion,
                "GET",
                "https://api.notion.com/v1/users/me",
            ),
            (
                TrackerKind::Trello,
                "GET",
                "https://api.trello.com/v1/data_sources/x",
            ),
            (
                TrackerKind::Trello,
                "POST",
                "https://api.trello.com/1/cards/x/actions",
            ),
            (
                TrackerKind::Trello,
                "DELETE",
                "https://api.trello.com/1/cards",
            ),
            (
                TrackerKind::Trello,
                "GET",
                "https://api.trello.com/1/members/me",
            ),
            (
                TrackerKind::Trello,
                "POST",
                "https://api.notion.com/v1/pages",
            ),
            (
                TrackerKind::Notion,
                "POST",
                "http://api.notion.com/v1/pages",
            ),
            (
                TrackerKind::Notion,
                "GET",
                "https://api.notion.com/v1/databases/../users",
            ),
            (
                TrackerKind::Notion,
                "PATCH",
                "https://api.notion.com/v1/pages",
            ),
        ] {
            assert!(!endpoint_allowed(kind, method, url), "{method} {url}");
        }
    }

    #[test]
    fn trello_needs_key_and_token_together_and_keeps_them_in_the_keyring() {
        let storage = open_storage();
        seed(&storage, 0);
        let credentials = MemoryCredentials::default();
        let mut half = trello_input(None);
        half.api_key = None;
        assert_eq!(
            save_destination(
                &storage,
                &credentials,
                "p1",
                TrackerKind::Trello,
                half,
                "t1"
            )
            .unwrap_err(),
            "trello_key_and_token_required"
        );
        let saved = save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Trello,
            trello_input(None),
            "t1",
        )
        .unwrap();
        assert_eq!(saved.id, "trello:p1");
        assert_eq!(saved.container_id, "AbCd1234");
        assert!(saved.has_credentials && !saved.ready);
        assert_eq!(
            credentials
                .get("task-destinations/trello:p1")
                .unwrap()
                .unwrap(),
            "0123456789abcdef0123456789abcdef:ATTAtoken123"
        );
        // Saving again without credentials keeps the stored ones.
        let mut again = trello_input(Some(LIST));
        again.api_key = None;
        again.token = None;
        let saved = save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Trello,
            again,
            "t2",
        )
        .unwrap();
        assert!(saved.ready && saved.has_credentials);
        // Nothing secret reaches GenesisBlockDB.
        let rows =
            ga::query_all(&storage, "task_destinations", DESTINATION_COLUMNS, vec![]).unwrap();
        assert!(!serde_json::to_string(&rows)
            .unwrap()
            .contains("ATTAtoken123"));
        delete_destination(&storage, &credentials, "p1", TrackerKind::Trello, "t3").unwrap();
        assert!(credentials
            .get("task-destinations/trello:p1")
            .unwrap()
            .is_none());
        assert!(
            get_destination(&storage, &credentials, "p1", TrackerKind::Trello)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn options_come_from_the_one_read_endpoint() {
        let storage = open_storage();
        seed(&storage, 0);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Trello,
            trello_input(None),
            "t1",
        )
        .unwrap();
        let fake = FakeTracker::new(vec![reply(
            200,
            json!({"id":BOARD_ID,"name":"Team","lists":[{"id":LIST,"name":"To do"},{"id":"bad","name":"x"}]}),
        )]);
        let options = fetch_options(
            &storage,
            &credentials,
            &fake,
            "p1",
            TrackerKind::Trello,
            "t2",
        )
        .unwrap();
        assert_eq!(options.container_name.as_deref(), Some("Team"));
        assert_eq!(
            options.lists,
            vec![NamedOption {
                id: LIST.into(),
                name: "To do".into()
            }]
        );
        let (_, secret, request) = &fake.requests.borrow()[0];
        assert_eq!(request.method, "GET");
        assert!(request
            .url
            .starts_with("https://api.trello.com/1/boards/AbCd1234?"));
        assert!(
            !request.url.contains(secret.as_str()),
            "credentials never ride in the URL"
        );

        // The short link in the board URL is replaced by the board's id.
        let saved = get_destination(&storage, &credentials, "p1", TrackerKind::Trello)
            .unwrap()
            .unwrap();
        assert_eq!(saved.container_id, BOARD_ID);
        assert!(saved.has_credentials);

        // Notion: the database lists its data sources, each read on its own.
        save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Notion,
            TrackerDestinationInput {
                target: None,
                ..notion_input()
            },
            "t1",
        )
        .unwrap();
        let notion_fake = FakeTracker::new(vec![
            reply(
                200,
                json!({"object":"database","title":[{"plain_text":"งานทีม"}],"data_sources":[{"id":DS,"name":"Tasks"},{"id":"bad","name":"x"}]}),
            ),
            reply(
                200,
                json!({"object":"data_source","title":[{"plain_text":"งาน"}],"properties":{"ชื่องาน":{"id":"title","type":"title"},"กำหนดส่ง":{"id":"a1","type":"date"},"Done":{"id":"b2","type":"checkbox"}}}),
            ),
        ]);
        let notion = fetch_options(
            &storage,
            &credentials,
            &notion_fake,
            "p1",
            TrackerKind::Notion,
            "t2",
        )
        .unwrap();
        assert_eq!(notion.container_name.as_deref(), Some("งานทีม"));
        assert_eq!(
            notion.data_sources,
            vec![NotionDataSource {
                id: DS.into(),
                name: "งาน".into(),
                title_property: Some("ชื่องาน".into()),
                date_properties: vec!["กำหนดส่ง".into()],
            }]
        );
        let urls: Vec<String> = notion_fake
            .requests
            .borrow()
            .iter()
            .map(|(_, _, request)| request.url.clone())
            .collect();
        assert_eq!(
            urls,
            vec![
                format!(
                    "https://api.notion.com/v1/databases/{}",
                    parse_notion_database(DB).unwrap()
                ),
                format!("https://api.notion.com/v1/data_sources/{DS}"),
            ]
        );
        let empty = FakeTracker::new(vec![reply(200, json!({"data_sources":[]}))]);
        assert_eq!(
            fetch_options(
                &storage,
                &credentials,
                &empty,
                "p1",
                TrackerKind::Notion,
                "t3"
            )
            .unwrap_err(),
            "notion_no_data_source"
        );

        let denied = FakeTracker::new(vec![reply(401, json!({}))]);
        assert_eq!(
            fetch_options(
                &storage,
                &credentials,
                &denied,
                "p1",
                TrackerKind::Trello,
                "t3"
            )
            .unwrap_err(),
            "trello_auth"
        );
    }

    #[test]
    fn bodies_carry_only_the_standard_payload() {
        let payload = StandardPayload {
            title: "Send the budget".into(),
            description: None,
            assignee: Some("Nok".into()),
            due_date: Some("2026-12-05".into()),
            priority: "high".into(),
            source_label: "Weekly · Weekly sync · 2026-11-28".into(),
            reference: "fung-0123456789ab".into(),
        };
        let card = trello_card(LIST, &payload);
        assert_eq!(
            card.as_object()
                .unwrap()
                .keys()
                .cloned()
                .collect::<Vec<_>>(),
            vec!["desc", "due", "idList", "name", "pos"]
        );
        let desc = card["desc"].as_str().unwrap();
        assert!(desc.contains("ผู้รับผิดชอบ: Nok") && desc.contains("ความสำคัญ: สูง"));
        assert!(desc.contains("รหัสอ้างอิง FUNG: fung-0123456789ab"));
        // 17:00 in Thailand, not midnight UTC.
        assert_eq!(card["due"], "2026-12-05T10:00:00.000Z");
        let page = notion_page(DS, Some("กำหนดส่ง"), &payload);
        assert_eq!(
            page["parent"],
            json!({"type":"data_source_id","data_source_id":DS})
        );
        assert_eq!(
            page["properties"]["title"]["title"][0]["text"]["content"],
            "Send the budget"
        );
        assert_eq!(page["properties"]["กำหนดส่ง"]["date"]["start"], "2026-12-05");
        let without_date = notion_page(DS, None, &payload);
        assert_eq!(without_date["properties"].as_object().unwrap().len(), 1);

        // Long text is split at Notion's 2000-unit limit, counting UTF-16.
        let long = format!("{}{}", "ก".repeat(1999), "😀x");
        let parts = rich_text(&long);
        let parts = parts.as_array().unwrap();
        assert_eq!(parts.len(), 2);
        assert_eq!(
            parts[0]["text"]["content"]
                .as_str()
                .unwrap()
                .chars()
                .count(),
            1999
        );
        assert_eq!(parts[1]["text"]["content"], "😀x");
        assert_eq!(
            rich_text(&"a".repeat(2000 * 150)).as_array().unwrap().len(),
            100
        );
        for body in [card.to_string(), page.to_string()] {
            for forbidden in ["ส่งงบภายในศุกร์", "s1", "confidence", "C:\\", "file://"]
            {
                assert!(
                    !body.contains(forbidden),
                    "{forbidden} must not leave the machine"
                );
            }
        }
    }

    #[test]
    fn preview_then_send_one_request_per_task() {
        let storage = open_storage();
        let tasks = seed(&storage, 2);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Trello,
            trello_input(Some(LIST)),
            "t1",
        )
        .unwrap();
        let preview =
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Trello, &[]).unwrap();
        assert_eq!(preview.items.len(), 2);
        assert_eq!(preview.endpoint, "https://api.trello.com/1/cards");
        assert!(preview.items[0].body["desc"]
            .as_str()
            .unwrap()
            .contains("ที่มา: Weekly · Weekly sync · 2026-11-28"));

        let fake = FakeTracker::new(vec![
            reply(
                200,
                json!({"id":"c1","shortUrl":"https://trello.com/c/abc"}),
            ),
            reply(
                200,
                json!({"id":"c2","shortUrl":"https://evil.example/c/x"}),
            ),
        ]);
        let outcome = send(
            &storage,
            &credentials,
            &fake,
            "p1",
            "r1",
            TrackerKind::Trello,
            &preview.preview_hash,
            &[],
            "t2",
        )
        .unwrap();
        assert_eq!((outcome.sent, outcome.failed, outcome.unknown), (2, 0, 0));
        let requests = fake.requests.borrow();
        assert_eq!(requests.len(), 2);
        assert_eq!(requests[0].2.body.as_ref().unwrap(), &preview.items[0].body);

        let statuses = statuses_for(&storage, "p1", "r1", TrackerKind::Trello).unwrap();
        assert_eq!(
            statuses[&tasks[0].id].external_url.as_deref(),
            Some("https://trello.com/c/abc")
        );
        assert_eq!(
            statuses[&tasks[1].id].external_url, None,
            "untrusted links are dropped"
        );
        assert_eq!(
            external_url(&storage, "p1", "r1", &tasks[0].id, TrackerKind::Trello).unwrap(),
            "https://trello.com/c/abc"
        );
        // Sent tasks are never sent again.
        assert_eq!(
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Trello, &[])
                .unwrap_err(),
            "nothing_to_send"
        );
        // A Trello send does not hide the task from the Zuri preview.
        let zuri: Vec<String> = task_dispatch::dispatch_status(&storage, "p1", "r1")
            .unwrap()
            .into_iter()
            .filter(|s| s.target_kind == task_dispatch::KIND_ZURI)
            .map(|s| s.task_id)
            .collect();
        assert!(zuri.is_empty());
    }

    #[test]
    fn an_edit_after_preview_invalidates_it() {
        let storage = open_storage();
        let tasks = seed(&storage, 1);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Notion,
            notion_input(),
            "t1",
        )
        .unwrap();
        let preview =
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Notion, &[]).unwrap();
        meeting_tasks::update_task(
            &storage,
            "p1",
            &tasks[0].id,
            tasks[0].revision,
            MeetingTaskDraft {
                title: "Send the final budget".into(),
                ..MeetingTaskDraft::default()
            },
            "t2",
        )
        .unwrap();
        let fake = FakeTracker::new(vec![]);
        assert_eq!(
            send(
                &storage,
                &credentials,
                &fake,
                "p1",
                "r1",
                TrackerKind::Notion,
                &preview.preview_hash,
                &[],
                "t3"
            )
            .unwrap_err(),
            "preview_mismatch"
        );
        assert!(fake.requests.borrow().is_empty());
    }

    #[test]
    fn unknown_outcomes_are_not_resent_until_the_person_asks() {
        let storage = open_storage();
        let tasks = seed(&storage, 2);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Notion,
            notion_input(),
            "t1",
        )
        .unwrap();
        let preview =
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Notion, &[]).unwrap();
        let fake = FakeTracker::new(vec![Err(SendFailure::Unknown("notion_timeout".into()))]);
        let outcome = send(
            &storage,
            &credentials,
            &fake,
            "p1",
            "r1",
            TrackerKind::Notion,
            &preview.preview_hash,
            &[],
            "t2",
        )
        .unwrap();
        assert_eq!((outcome.unknown, outcome.not_attempted), (1, 1));
        assert_eq!(outcome.stopped_code.as_deref(), Some("notion_timeout"));
        let (_, secret, _) = &fake.requests.borrow()[0];
        assert_eq!(secret, "ntn_secret");

        // The unknown task is held back; the untried one is offered again.
        let next =
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Notion, &[]).unwrap();
        assert_eq!(next.unknown_task_ids, vec![tasks[0].id.clone()]);
        assert_eq!(
            next.items
                .iter()
                .map(|i| i.task_id.clone())
                .collect::<Vec<_>>(),
            vec![tasks[1].id.clone()]
        );
        // After checking Notion, the person asks to resend it.
        let retry = vec![tasks[0].id.clone()];
        let again = build_preview(
            &storage,
            &credentials,
            "p1",
            "r1",
            TrackerKind::Notion,
            &retry,
        )
        .unwrap();
        assert_eq!(again.items.len(), 2);
        let fake = FakeTracker::new(vec![
            reply(
                200,
                json!({"id":"pg1","url":"https://www.notion.so/Task-pg1"}),
            ),
            reply(
                200,
                json!({"id":"pg2","url":"https://www.notion.so/Task-pg2"}),
            ),
        ]);
        let outcome = send(
            &storage,
            &credentials,
            &fake,
            "p1",
            "r1",
            TrackerKind::Notion,
            &again.preview_hash,
            &retry,
            "t3",
        )
        .unwrap();
        assert_eq!(outcome.sent, 2);
        // The retry updated the same row instead of adding a second one.
        let rows = task_dispatch::dispatch_rows(&storage, "p1", "r1").unwrap();
        assert_eq!(rows.len(), 2);
    }

    #[test]
    fn a_rate_limit_stops_the_batch_and_the_rest_can_follow_later() {
        let storage = open_storage();
        seed(&storage, 3);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Trello,
            trello_input(Some(LIST)),
            "t1",
        )
        .unwrap();
        let preview =
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Trello, &[]).unwrap();
        let fake = FakeTracker::new(vec![
            reply(200, json!({"id":"c1","shortUrl":"https://trello.com/c/1"})),
            reply(429, json!({})),
        ]);
        let outcome = send(
            &storage,
            &credentials,
            &fake,
            "p1",
            "r1",
            TrackerKind::Trello,
            &preview.preview_hash,
            &[],
            "t2",
        )
        .unwrap();
        assert_eq!(
            (outcome.sent, outcome.failed, outcome.not_attempted),
            (1, 1, 1)
        );
        assert_eq!(outcome.stopped_code.as_deref(), Some("trello_rate_limited"));
        // A failed (not unknown) task goes back into the next preview.
        let next =
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Trello, &[]).unwrap();
        assert_eq!(next.items.len(), 2);
        assert_eq!(next.already_sent_task_ids.len(), 1);
    }

    #[test]
    fn server_errors_count_as_unknown_and_bad_requests_do_not_stop() {
        assert_eq!(
            classify(TrackerKind::Trello, reply(502, json!({}))).status,
            STATUS_UNKNOWN
        );
        let conflict = classify(TrackerKind::Notion, reply(409, json!({})));
        assert_eq!(
            (conflict.status, conflict.code.as_deref(), conflict.stop),
            (STATUS_UNKNOWN, Some("notion_conflict"), true)
        );
        assert!(trusted_external_url(
            TrackerKind::Notion,
            "https://app.notion.com/p/abc"
        ));
        assert!(!trusted_external_url(
            TrackerKind::Notion,
            "https://app.notion.com.evil.example/p/abc"
        ));
        let bad = classify(
            TrackerKind::Notion,
            reply(400, json!({"code":"validation_error"})),
        );
        assert_eq!(
            (bad.status, bad.code.as_deref(), bad.stop),
            (STATUS_FAILED, Some("notion_rejected"), false)
        );
        let missing = classify(TrackerKind::Notion, reply(404, json!({})));
        assert_eq!(
            (missing.code.as_deref(), missing.stop),
            (Some("notion_not_found"), true)
        );
        let offline = classify(
            TrackerKind::Trello,
            Err(SendFailure::NotSent("trello_unreachable".into())),
        );
        assert_eq!((offline.status, offline.stop), (STATUS_FAILED, true));
    }

    #[test]
    fn a_notion_destination_saved_before_data_sources_must_be_tested_again() {
        let storage = open_storage();
        seed(&storage, 1);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Notion,
            notion_input(),
            "t1",
        )
        .unwrap();
        let row = stored_destination(&storage, TrackerKind::Notion, "p1")
            .unwrap()
            .unwrap();
        let mut old = Map::new();
        for column in DESTINATION_COLUMNS {
            old.insert(
                (*column).to_owned(),
                row[format!("task_destinations.{column}").as_str()].clone(),
            );
        }
        // Before data sources, the title property's name was stored here.
        old.insert("project_code".into(), json!("งาน"));
        ga::commit_rows(
            &storage,
            vec![ga::upsert("task_destinations", Value::Object(old))],
        )
        .unwrap();
        let destination = get_destination(&storage, &credentials, "p1", TrackerKind::Notion)
            .unwrap()
            .unwrap();
        assert!(!destination.ready);
        assert_eq!(
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Notion, &[])
                .unwrap_err(),
            "destination_incomplete"
        );
    }

    #[test]
    fn a_preview_holds_at_most_twenty_tasks() {
        let storage = open_storage();
        seed(&storage, 22);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Trello,
            trello_input(Some(LIST)),
            "t1",
        )
        .unwrap();
        let preview =
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Trello, &[]).unwrap();
        assert_eq!(preview.items.len(), MAX_PER_PREVIEW);
        assert_eq!(preview.deferred_task_ids.len(), 2);
    }

    #[test]
    fn an_incomplete_destination_cannot_preview() {
        let storage = open_storage();
        seed(&storage, 1);
        let credentials = MemoryCredentials::default();
        save_destination(
            &storage,
            &credentials,
            "p1",
            TrackerKind::Trello,
            trello_input(None),
            "t1",
        )
        .unwrap();
        assert_eq!(
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Trello, &[])
                .unwrap_err(),
            "destination_incomplete"
        );
        assert_eq!(
            build_preview(&storage, &credentials, "p1", "r1", TrackerKind::Notion, &[])
                .unwrap_err(),
            "destination_missing"
        );
    }
}
